//! 用户可增删改的模型服务商。
//!
//! 文件只落在数据目录，API Key 不回传给前端；路由本身在
//! [`ProviderRouter`] 里按 `<provider>/<model>` 前缀分发。默认网关仍然由
//! CLI 启动参数决定，不能在这个页面删除。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use dimworld_llm::{
    ModelCatalogEntry, ModelPort, ProviderKind, ProviderRouter, RetryPolicy, RetryingModel,
    create_provider,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{ApiError, ApiState};

const PROVIDERS_FILE: &str = "providers.json";
const MAX_PROVIDERS: usize = 32;
const MAX_MODELS: usize = 500;
const MAX_NAME_CHARS: usize = 80;
const MAX_MODEL_CHARS: usize = 200;

/// 这个文件里存着明文的 API Key，落盘后立刻收紧权限：
/// Unix 设 0600（只有运行用户可读写），Windows 去掉继承、只留给当前账户。
/// 收紧失败不影响功能，只记一条警告——密钥已经在盘上，宁可留下可读也不写坏。
fn restrict_key_file(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(err) = fs::set_permissions(path, fs::Permissions::from_mode(0o600)) {
            tracing::warn!(path = %path.display(), error = %err, "服务商配置权限收紧失败");
        }
    }
    #[cfg(windows)]
    {
        let user = std::env::var("USERNAME").unwrap_or_default();
        if user.is_empty() {
            tracing::warn!(path = %path.display(), "读不到当前用户名，跳过服务商配置权限收紧");
            return;
        }
        let grant = format!("{user}:F");
        let outcome = std::process::Command::new("icacls")
            .arg(path)
            .arg("/grant:r")
            .arg(&grant)
            .arg("/inheritance:r")
            .output();
        match outcome {
            Ok(output) if output.status.success() => {}
            Ok(output) => tracing::warn!(
                path = %path.display(),
                status = ?output.status.code(),
                "icacls 收紧服务商配置权限失败"
            ),
            Err(err) => {
                tracing::warn!(path = %path.display(), error = %err, "调用 icacls 失败")
            }
        }
    }
    #[cfg(all(not(unix), not(windows)))]
    {
        let _ = path;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProviderModel {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_length: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u64>,
    #[serde(default)]
    pub reasoning: bool,
    #[serde(default)]
    pub reasoning_levels: Vec<String>,
    #[serde(default)]
    pub tool_call: bool,
}

impl ProviderModel {
    fn clean(mut self) -> Result<Self, ApiError> {
        self.id = self.id.trim().to_string();
        if self.id.is_empty() {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "模型 id 不能为空"));
        }
        if self.id.chars().count() > MAX_MODEL_CHARS {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("模型 id 最多 {MAX_MODEL_CHARS} 个字符"),
            ));
        }
        self.display_name = self
            .display_name
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        self.reasoning_levels = self
            .reasoning_levels
            .into_iter()
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| {
                matches!(
                    value.as_str(),
                    "none" | "low" | "medium" | "high" | "xhigh" | "max"
                )
            })
            .collect();
        self.reasoning_levels.sort();
        self.reasoning_levels.dedup();
        if !self.reasoning_levels.is_empty() {
            self.reasoning = true;
        }
        Ok(self)
    }

    fn catalog_entry(&self) -> ModelCatalogEntry {
        ModelCatalogEntry {
            id: self.id.clone(),
            display_name: self.display_name.clone(),
            owned_by: None,
            context_length: self.context_length,
            context_window: None,
            max_input_tokens: None,
            max_output_tokens: self.max_output_tokens,
            created: None,
            created_at: None,
            object: None,
            model_type: None,
            magpie_label: None,
            reasoning: self.reasoning,
            reasoning_levels: self.reasoning_levels.clone(),
            tool_call: self.tool_call,
            supported_parameters: Vec::new(),
            input_modalities: Vec::new(),
            output_modalities: Vec::new(),
            native_endpoints: Vec::new(),
            pricing: Default::default(),
        }
    }

    fn from_catalog(entry: ModelCatalogEntry) -> Self {
        Self {
            id: entry.id,
            display_name: entry.display_name,
            context_length: entry
                .context_length
                .or(entry.context_window)
                .or(entry.max_input_tokens),
            max_output_tokens: entry.max_output_tokens,
            reasoning: entry.reasoning,
            reasoning_levels: entry.reasoning_levels,
            tool_call: entry.tool_call,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProviderRecord {
    id: String,
    name: String,
    protocol: String,
    base_url: String,
    #[serde(default)]
    api_key: String,
    #[serde(default)]
    models: Vec<ProviderModel>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ProviderFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    providers: Vec<ProviderRecord>,
    /// 备用模型链，按顺序尝试；只在还没出字时切换。
    #[serde(default)]
    fallbacks: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ProviderInput {
    #[serde(default)]
    id: Option<String>,
    name: String,
    protocol: String,
    base_url: String,
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    clear_api_key: bool,
    #[serde(default)]
    models: Vec<ProviderModel>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderView {
    pub id: String,
    pub name: String,
    pub protocol: String,
    pub base_url: String,
    pub model_count: usize,
    pub has_key: bool,
    pub builtin: bool,
    pub models: Vec<ProviderModel>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderListResponse {
    pub default: ProviderView,
    pub providers: Vec<ProviderView>,
    pub protocols: Vec<String>,
    pub fallbacks: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct FallbackInput {
    #[serde(default)]
    pub models: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ProbeInput {
    protocol: String,
    base_url: String,
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    provider_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProbeResponse {
    pub models: Vec<ProviderModel>,
}

pub struct ProviderRegistry {
    router: Arc<ProviderRouter>,
    path: PathBuf,
    default_id: String,
    default_base: String,
    retry: RetryPolicy,
    store: RwLock<ProviderFile>,
}

impl ProviderRegistry {
    /// 打开数据目录里的服务商文件，并把已保存的服务商装进运行时路由。
    /// 文件损坏不会阻止服务启动：回退到空列表，错误写日志，用户可在界面重建。
    pub fn open(
        data_dir: &Path,
        router: Arc<ProviderRouter>,
        default_id: impl Into<String>,
        default_base: impl Into<String>,
        retry: RetryPolicy,
    ) -> Self {
        let path = data_dir.join(PROVIDERS_FILE);
        let store = match fs::read_to_string(&path) {
            Ok(raw) => serde_json::from_str::<ProviderFile>(&raw).unwrap_or_else(|err| {
                tracing::warn!(path = %path.display(), error = %err, "服务商配置不是合法 JSON，按空列表启动");
                ProviderFile::default()
            }),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => ProviderFile::default(),
            Err(err) => {
                tracing::warn!(path = %path.display(), error = %err, "读取服务商配置失败，按空列表启动");
                ProviderFile::default()
            }
        };
        let registry = Self {
            router,
            path,
            default_id: default_id.into(),
            default_base: default_base.into(),
            retry,
            store: RwLock::new(store),
        };
        registry.sync_all();
        registry.apply_fallbacks();
        registry
    }

    /// 文件里的备用链 + 环境变量追加；环境变量方便临时排障，不用改配置。
    fn apply_fallbacks(&self) {
        let mut models = self
            .store
            .read()
            .map(|store| store.fallbacks.clone())
            .unwrap_or_default();
        models.extend(env_fallbacks());
        self.router.set_fallbacks(models);
    }

    pub(crate) fn fallbacks(&self) -> Vec<String> {
        self.store
            .read()
            .map(|store| store.fallbacks.clone())
            .unwrap_or_default()
    }

    pub(crate) fn set_fallbacks(&self, models: Vec<String>) -> Result<Vec<String>, ApiError> {
        let mut next = self
            .store
            .read()
            .map(|store| store.clone())
            .unwrap_or_default();
        next.fallbacks = models;
        self.save(&next)?;
        if let Ok(mut store) = self.store.write() {
            *store = next;
        }
        self.apply_fallbacks();
        Ok(self.fallbacks())
    }

    fn sync_all(&self) {
        let records = self
            .store
            .read()
            .map(|store| store.providers.clone())
            .unwrap_or_default();
        let mut override_default: Option<ProviderRecord> = None;
        for record in &records {
            self.sync_record(record);
            if record.id == self.default_id {
                override_default = Some(record.clone());
            }
        }
        // 设置页改过「内置网关」的地址时，启动就把默认口换成保存的那条。
        if let Some(record) = override_default {
            self.router.set_default(self.default_port(&record));
        }
    }

    /// 默认口也包一层重试，和启动时 cli 构造的 default port 保持一致。
    fn default_port(&self, record: &ProviderRecord) -> Arc<dyn ModelPort> {
        let port = create_provider(&record.protocol, &record.base_url, &record.api_key);
        Arc::new(RetryingModel::new(port, self.retry))
    }

    fn sync_record(&self, record: &ProviderRecord) {
        let port: Arc<dyn ModelPort> =
            create_provider(&record.protocol, &record.base_url, &record.api_key);
        self.router.install(record.id.clone(), port);
        self.router.install_catalog(
            record.id.clone(),
            record
                .models
                .iter()
                .map(ProviderModel::catalog_entry)
                .collect(),
        );
    }

    fn save(&self, next: &ProviderFile) -> Result<(), ApiError> {
        let raw = serde_json::to_string_pretty(next)
            .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, raw).map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("写入服务商配置失败：{err}"),
            )
        })?;
        restrict_key_file(&tmp);
        fs::rename(&tmp, &self.path).map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("替换服务商配置失败：{err}"),
            )
        })
    }

    fn view(&self, record: &ProviderRecord) -> ProviderView {
        ProviderView {
            id: record.id.clone(),
            name: record.name.clone(),
            protocol: record.protocol.clone(),
            base_url: record.base_url.clone(),
            model_count: record.models.len(),
            has_key: !record.api_key.trim().is_empty(),
            builtin: false,
            models: record.models.clone(),
        }
    }

    pub(crate) fn list(&self) -> ProviderListResponse {
        let store = self
            .store
            .read()
            .map(|store| store.clone())
            .unwrap_or_default();
        let override_default = store
            .providers
            .iter()
            .find(|record| record.id == self.default_id);
        let default = match override_default {
            Some(record) => ProviderView {
                id: record.id.clone(),
                name: record.name.clone(),
                protocol: record.protocol.clone(),
                base_url: record.base_url.clone(),
                model_count: record.models.len(),
                has_key: !record.api_key.trim().is_empty(),
                builtin: true,
                models: record.models.clone(),
            },
            None => ProviderView {
                id: self.default_id.clone(),
                name: "内置网关".to_string(),
                protocol: "openai-compatible".to_string(),
                base_url: self.default_base.clone(),
                model_count: 0,
                has_key: true,
                builtin: true,
                models: Vec::new(),
            },
        };
        let providers = store
            .providers
            .iter()
            .filter(|record| record.id != self.default_id)
            .map(|record| self.view(record))
            .collect();
        ProviderListResponse {
            default,
            providers,
            protocols: [
                "openai-compatible",
                "text-completion",
                "anthropic",
                "gemini",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            fallbacks: self.fallbacks(),
        }
    }

    fn get_record(&self, id: &str) -> Option<ProviderRecord> {
        self.store
            .read()
            .ok()?
            .providers
            .iter()
            .find(|record| record.id == id)
            .cloned()
    }

    fn validate(
        input: &ProviderInput,
        editing: Option<&ProviderRecord>,
    ) -> Result<ProviderRecord, ApiError> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "服务商名称不能为空"));
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("服务商名称最多 {MAX_NAME_CHARS} 个字符"),
            ));
        }
        let kind = ProviderKind::from_id(input.protocol.trim()).ok_or_else(|| {
            ApiError::new(
                StatusCode::BAD_REQUEST,
                "协议只能是 openai-compatible / text-completion / anthropic / gemini",
            )
        })?;
        let base_url = input.base_url.trim().trim_end_matches('/').to_string();
        if base_url.is_empty() {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "Base URL 不能为空"));
        }
        if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "Base URL 必须以 http:// 或 https:// 开头",
            ));
        }
        let mut models = input.models.clone();
        if models.len() > MAX_MODELS {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("单个服务商最多 {MAX_MODELS} 个模型"),
            ));
        }
        for model in &mut models {
            *model = model.clone().clean()?;
        }
        let mut seen = std::collections::BTreeSet::new();
        models.retain(|model| seen.insert(model.id.clone()));

        let id = editing
            .map(|record| record.id.clone())
            .or_else(|| input.id.clone())
            .map(|value| slug(&value))
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| {
                let from_name = slug(name);
                if from_name.is_empty() {
                    "provider".to_string()
                } else {
                    from_name
                }
            });
        if id.is_empty() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "服务商 id 不能为空，请用字母或数字命名",
            ));
        }
        let api_key = if input.clear_api_key {
            String::new()
        } else if let Some(key) = input
            .api_key
            .as_ref()
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
        {
            key.to_string()
        } else {
            editing
                .map(|record| record.api_key.clone())
                .unwrap_or_default()
        };
        Ok(ProviderRecord {
            id,
            name: name.to_string(),
            protocol: kind.id().to_string(),
            base_url,
            api_key,
            models,
        })
    }

    fn unique_id(&self, base: &str, editing: Option<&str>) -> String {
        let mut candidate = base.to_string();
        let mut index = 2;
        loop {
            let clash = candidate == self.default_id
                || self
                    .store
                    .read()
                    .map(|store| {
                        store.providers.iter().any(|record| {
                            record.id == candidate && Some(record.id.as_str()) != editing
                        })
                    })
                    .unwrap_or(false);
            if !clash {
                return candidate;
            }
            candidate = format!("{base}-{index}");
            index += 1;
        }
    }

    pub(crate) fn create(&self, input: ProviderInput) -> Result<ProviderView, ApiError> {
        let mut record = Self::validate(&input, None)?;
        if self
            .store
            .read()
            .map(|store| store.providers.len() >= MAX_PROVIDERS)
            .unwrap_or(false)
        {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("最多保存 {MAX_PROVIDERS} 个服务商"),
            ));
        }
        record.id = self.unique_id(&record.id, None);
        let mut next = self
            .store
            .read()
            .map(|store| store.clone())
            .unwrap_or_default();
        next.version = 1;
        next.providers.push(record.clone());
        self.save(&next)?;
        *self.store.write().map_err(|_| {
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "服务商配置锁不可用")
        })? = next;
        self.sync_record(&record);
        Ok(self.view(&record))
    }

    pub(crate) fn update(&self, id: &str, input: ProviderInput) -> Result<ProviderView, ApiError> {
        let existing = match self.get_record(id) {
            Some(record) => record,
            // 「内置网关」没有落盘记录时，用启动参数给它起一个基底，第一次
            // 编辑就把覆盖写进文件，之后启动走覆盖。
            None if id == self.default_id => ProviderRecord {
                id: self.default_id.clone(),
                name: "内置网关".to_string(),
                protocol: "openai-compatible".to_string(),
                base_url: self.default_base.clone(),
                api_key: String::new(),
                models: Vec::new(),
            },
            None => return Err(ApiError::new(StatusCode::NOT_FOUND, "服务商不存在")),
        };
        let mut record = Self::validate(&input, Some(&existing))?;
        record.id = existing.id;
        let mut next = self
            .store
            .read()
            .map(|store| store.clone())
            .unwrap_or_default();
        match next.providers.iter_mut().find(|item| item.id == id) {
            Some(slot) => *slot = record.clone(),
            None => {
                if next.providers.len() >= MAX_PROVIDERS {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        format!("最多保存 {MAX_PROVIDERS} 个服务商"),
                    ));
                }
                next.providers.push(record.clone());
            }
        }
        self.save(&next)?;
        *self.store.write().map_err(|_| {
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "服务商配置锁不可用")
        })? = next;
        self.sync_record(&record);
        if record.id == self.default_id {
            self.router.set_default(self.default_port(&record));
        }
        Ok(self.view(&record))
    }

    pub(crate) fn remove(&self, id: &str) -> Result<(), ApiError> {
        if id == self.default_id {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "内置网关不能删除；要换地址直接编辑它",
            ));
        }
        if self.get_record(id).is_none() {
            return Err(ApiError::new(StatusCode::NOT_FOUND, "服务商不存在"));
        }
        let mut next = self
            .store
            .read()
            .map(|store| store.clone())
            .unwrap_or_default();
        next.providers.retain(|record| record.id != id);
        self.save(&next)?;
        *self.store.write().map_err(|_| {
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "服务商配置锁不可用")
        })? = next;
        self.router.remove(id);
        Ok(())
    }

    pub(crate) async fn probe(&self, input: &ProbeInput) -> Result<Vec<ProviderModel>, ApiError> {
        let kind = ProviderKind::from_id(input.protocol.trim())
            .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "未知的服务商协议"))?;
        let base_url = input.base_url.trim().trim_end_matches('/');
        if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "Base URL 不合法"));
        }
        let key = input
            .api_key
            .as_ref()
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .or_else(|| {
                input
                    .provider_id
                    .as_deref()
                    .and_then(|id| self.get_record(id))
                    .map(|record| record.api_key)
            })
            .unwrap_or_default();
        let port = create_provider(kind.id(), base_url, &key);
        Ok(port
            .list_models()
            .await
            .map_err(|err| ApiError::new(StatusCode::BAD_GATEWAY, err.to_string()))?
            .into_iter()
            .map(ProviderModel::from_catalog)
            .collect())
    }
}

fn slug(value: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in value.trim().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 40 {
            break;
        }
    }
    out.trim_matches('-').to_string()
}

pub(crate) async fn list_providers(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<ProviderListResponse>, ApiError> {
    Ok(Json(registry(&state)?.list()))
}

fn env_fallbacks() -> Vec<String> {
    std::env::var("DIMWORLD_LLM_FALLBACKS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .map(str::to_string)
        .collect()
}

pub(crate) async fn get_fallbacks(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<Value>, ApiError> {
    let registry = registry(&state)?;
    Ok(Json(json!({
        "models": registry.fallbacks(),
        "env": env_fallbacks(),
    })))
}

pub(crate) async fn set_fallbacks_route(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<FallbackInput>,
) -> Result<Json<Value>, ApiError> {
    let models = registry(&state)?.set_fallbacks(body.models)?;
    Ok(Json(json!({"ok": true, "models": models})))
}

pub(crate) async fn create_provider_route(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<ProviderInput>,
) -> Result<Json<ProviderView>, ApiError> {
    Ok(Json(registry(&state)?.create(body)?))
}

pub(crate) async fn update_provider_route(
    State(state): State<Arc<ApiState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<ProviderInput>,
) -> Result<Json<ProviderView>, ApiError> {
    Ok(Json(registry(&state)?.update(&id, body)?))
}

pub(crate) async fn delete_provider_route(
    State(state): State<Arc<ApiState>>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    registry(&state)?.remove(&id)?;
    Ok(Json(serde_json::json!({"ok": true})))
}

pub(crate) async fn probe_provider_route(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<ProbeInput>,
) -> Result<Json<ProbeResponse>, ApiError> {
    Ok(Json(ProbeResponse {
        models: registry(&state)?.probe(&body).await?,
    }))
}

fn registry(state: &ApiState) -> Result<&Arc<ProviderRegistry>, ApiError> {
    state
        .providers
        .as_ref()
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "当前进程没有服务商注册表"))
}
