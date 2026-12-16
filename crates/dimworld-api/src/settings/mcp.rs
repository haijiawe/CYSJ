//! MCP server 运行时增删、配置维护与单 server 探测。
//!
//! 这里不直接改工具注册表，而是先改配置文件、在临时文件上完成一次真实连接，
//! 连接成功后才原子替换配置和工具。这样新增一个坏 server 不会破坏当前进程里
//! 已经可用的 MCP 工具。

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex as StdMutex};
use std::time::{Duration, Instant, SystemTime};

use axum::Json;
use axum::extract::{Path as RoutePath, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Html;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;
use url::Url;

use crate::{ApiError, ApiState, McpRuntimeStatus, PendingMcpOAuth};

static CONFIG_LOCK: Mutex<()> = Mutex::const_new(());
static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// resources/prompts 的进程内连接缓存。stdio server 每次重连都要拉子进程，
/// 这里按“配置路径 + server 名 + 配置修改时间”复用已经握手的客户端。
struct CachedMcpClient {
    client: Arc<dimworld_agent::McpClient>,
    modified: Option<SystemTime>,
}

static CLIENT_CACHE: LazyLock<StdMutex<HashMap<String, CachedMcpClient>>> =
    LazyLock::new(|| StdMutex::new(HashMap::new()));

/// 一个进程内 + 进程外的配置写锁。进程内先由 `CONFIG_LOCK` 串行化，
/// 进程外再用配置文件旁的 `.lock` 文件做短临界区，避免两个 dimworld
/// 实例同时改同一份配置时互相覆盖。
struct ConfigWriteLock {
    _file: File,
}

/// 新增或更新一个 MCP server。请求体就是 server 配置本身，必须带非空 `name`。
pub async fn upsert_server(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let _guard = CONFIG_LOCK.lock().await;
    let path = config_path(&state)?;
    let _file_lock = acquire_config_write_lock(&path).await?;
    let mut root = read_config(&path)?;
    let (name, server) = normalize_server(body)?;
    upsert_server_value(&mut root, &name, server)?;
    let (tools, connected, backup) = preview_commit_and_apply(&state, &path, &root).await?;
    Ok(Json(json!({
        "ok": true,
        "applied": true,
        "path": path.display().to_string(),
        "server": name,
        "tools": tools,
        "connected": connected,
        "failures": [],
        "backup": backup,
    })))
}

/// 删除一个 MCP server。按名称同时清理 `servers` 数组和 `mcpServers` 对象；
/// 数组里没有显式 `name` 的条目可用加载器生成的 `server-N` 删除。
pub async fn delete_server(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
) -> Result<Json<Value>, ApiError> {
    let _guard = CONFIG_LOCK.lock().await;
    let path = config_path(&state)?;
    let _file_lock = acquire_config_write_lock(&path).await?;
    let mut root = read_config(&path)?;
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err(bad_request("MCP server 名称不能为空"));
    }
    if !remove_server_value(&mut root, &name)? {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("MCP server 不存在: {name}"),
        ));
    }
    let (tools, connected, backup) = preview_commit_and_apply(&state, &path, &root).await?;
    Ok(Json(json!({
        "ok": true,
        "applied": true,
        "path": path.display().to_string(),
        "server": name,
        "tools": tools,
        "connected": connected,
        "failures": [],
        "backup": backup,
    })))
}

/// 读取一个 server 的完整配置。只给已经通过 API 鉴权的本机管理页使用。
pub async fn get_server(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
) -> Result<Json<Value>, ApiError> {
    let path = config_path(&state)?;
    let root = read_config(&path)?;
    let Some((effective, server)) = find_server_value(&root, name.trim())? else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("MCP server 不存在: {name}"),
        ));
    };
    Ok(Json(json!({
        "ok": true,
        "path": path.display().to_string(),
        "name": effective,
        "server": server,
    })))
}

/// 更新一个 server；改名必须没有同名冲突，改名时会先删旧名再写新名。
pub async fn put_server(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let _guard = CONFIG_LOCK.lock().await;
    let path = config_path(&state)?;
    let _file_lock = acquire_config_write_lock(&path).await?;
    let mut root = read_config(&path)?;
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err(bad_request("MCP server 名称不能为空"));
    }
    let Some((old_name, _)) = find_server_value(&root, &name)? else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("MCP server 不存在: {name}"),
        ));
    };
    let (new_name, server) = normalize_server(body)?;
    if new_name != old_name && find_server_value(&root, &new_name)?.is_some() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            format!("MCP server 名称已存在: {new_name}"),
        ));
    }
    if new_name != old_name {
        remove_server_value(&mut root, &old_name)?;
    }
    upsert_server_value(&mut root, &new_name, server)?;
    let (tools, connected, backup) = preview_commit_and_apply(&state, &path, &root).await?;
    Ok(Json(json!({
        "ok": true,
        "applied": true,
        "path": path.display().to_string(),
        "server": new_name,
        "tools": tools,
        "connected": connected,
        "failures": [],
        "backup": backup,
    })))
}

/// 局部更新字段，当前主要用于前端“启用/停用”开关。
pub async fn patch_server(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
    Json(patch): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let patch = patch
        .as_object()
        .ok_or_else(|| bad_request("MCP server patch 必须是 JSON 对象"))?;
    if patch.contains_key("name") {
        return Err(bad_request("改名请用编辑表单，patch 不允许改 name"));
    }
    let _guard = CONFIG_LOCK.lock().await;
    let path = config_path(&state)?;
    let _file_lock = acquire_config_write_lock(&path).await?;
    let mut root = read_config(&path)?;
    let name = name.trim().to_string();
    let Some((effective, mut server)) = find_server_value(&root, &name)? else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("MCP server 不存在: {name}"),
        ));
    };
    let object = server
        .as_object_mut()
        .ok_or_else(|| bad_request("MCP server 配置不是 JSON 对象"))?;
    for (key, value) in patch {
        if value.is_null() {
            object.remove(key);
        } else {
            object.insert(key.clone(), value.clone());
        }
    }
    if let Some(enabled) = object.get("enabled")
        && !enabled.is_boolean()
    {
        return Err(bad_request("MCP server 的 enabled 必须是布尔值"));
    }
    upsert_server_value(&mut root, &effective, server)?;
    let (tools, connected, backup) = preview_commit_and_apply(&state, &path, &root).await?;
    Ok(Json(json!({
        "ok": true,
        "applied": true,
        "path": path.display().to_string(),
        "server": effective,
        "tools": tools,
        "connected": connected,
        "failures": [],
        "backup": backup,
    })))
}

/// 用一份临时配置试连一个 server，不写实际配置、不替换工具。
pub async fn test_server(
    State(_state): State<Arc<ApiState>>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let (name, server) = normalize_server(body)?;
    let (tools, connected, failures) = test_server_value(&name, server).await?;
    Ok(Json(json!({
        "ok": failures.is_empty(),
        "server": name,
        "tools": tools,
        "connected": connected,
        "failures": failures,
    })))
}

/// 按名称试连当前配置里的一个 server。
pub async fn test_named_server(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
) -> Result<Json<Value>, ApiError> {
    let path = config_path(&state)?;
    if let Err(err) = refresh_oauth_tokens_for_server(&path, name.trim()).await {
        tracing::warn!(server = %name, error = err.message(), "MCP OAuth 刷新写回失败，继续测试");
    }
    let root = read_config(&path)?;
    let Some((effective, server)) = find_server_value(&root, name.trim())? else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("MCP server 不存在: {name}"),
        ));
    };
    let (tools, connected, failures) = test_server_value(&effective, server).await?;
    Ok(Json(json!({
        "ok": failures.is_empty(),
        "server": effective,
        "tools": tools,
        "connected": connected,
        "failures": failures,
    })))
}

/// 导入一份完整配置（`servers` 数组或 `mcpServers` 对象），全部连上才替换。
pub async fn import_config(
    State(state): State<Arc<ApiState>>,
    Json(root): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let _guard = CONFIG_LOCK.lock().await;
    let path = config_path(&state)?;
    let _file_lock = acquire_config_write_lock(&path).await?;
    let root = normalize_import_root(root)?;
    let (tools, connected, backup) = preview_commit_and_apply(&state, &path, &root).await?;
    Ok(Json(json!({
        "ok": true,
        "applied": true,
        "path": path.display().to_string(),
        "tools": tools,
        "connected": connected,
        "failures": [],
        "backup": backup,
    })))
}

/// 导出完整配置。包含 command/url/headers/env/oauth；只给已鉴权的本机管理页。
/// 返回的就是可直接再导入的根配置，不额外包 `ok`/`path`。
pub async fn export_config(State(state): State<Arc<ApiState>>) -> Result<Json<Value>, ApiError> {
    let path = config_path(&state)?;
    let root = read_config(&path)?;
    Ok(Json(root))
}

/// 退出或切换配置文件路径。路径不存在时可显式 `create` 一份空配置。
pub async fn set_config_path(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<SetConfigBody>,
) -> Result<Json<Value>, ApiError> {
    let Some(raw_path) = body
        .path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
    else {
        save_persisted_mcp_config(state.engine.store.root(), None).map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("清除 MCP 配置路径记录失败: {err}"),
            )
        })?;
        *state
            .mcp_config_path
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        state
            .mcp_tools
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
        *state
            .mcp_status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = McpRuntimeStatus::default();
        clear_mcp_client_cache();
        return Ok(Json(
            json!({"ok": true, "configured": false, "tools": 0, "servers": []}),
        ));
    };

    let path = PathBuf::from(raw_path);
    if !path.is_absolute() {
        return Err(bad_request("MCP 配置路径必须是绝对路径"));
    }
    if !path.exists() {
        if !body.create.unwrap_or(false) {
            return Err(bad_request(format!(
                "MCP 配置文件不存在: {}",
                path.display()
            )));
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("创建 MCP 配置目录失败: {err}"),
                )
            })?;
        }
        let empty = serde_json::to_vec_pretty(&json!({"servers": []})).expect("空配置可序列化");
        fs::write(&path, empty).map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("创建 MCP 配置失败: {err}"),
            )
        })?;
    } else {
        read_config(&path)?;
    }

    // 切换前的旧 token 先在锁外刷新写回；失败只记日志，真正连接时仍有
    // client credentials 兜底。
    if let Err(err) = refresh_all_oauth_tokens(&path).await {
        tracing::warn!(path = %path.display(), error = err.message(), "MCP OAuth 刷新写回失败");
    }

    let _guard = CONFIG_LOCK.lock().await;
    let report = dimworld_agent::load_mcp_config(&path)
        .await
        .map_err(|err| bad_request(format!("MCP 配置加载失败: {err}")))?;
    save_persisted_mcp_config(state.engine.store.root(), Some(&path)).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("保存 MCP 配置路径记录失败: {err}"),
        )
    })?;
    let tools = report.tools.len();
    *state
        .mcp_config_path
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(path.clone());
    *state
        .mcp_tools
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = report.tools;
    *state
        .mcp_status
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = McpRuntimeStatus::new(
        report.connected.clone(),
        report.failures.clone(),
        Some(dimworld_store::current_time_ms()),
    );
    clear_mcp_client_cache();
    Ok(Json(json!({
        "ok": true,
        "configured": true,
        "path": path.display().to_string(),
        "tools": tools,
        "connected": report.connected,
        "failures": report.failures,
        "servers": server_summaries(&path).unwrap_or_default(),
    })))
}

/// 配置备份列表。
pub async fn list_backups(State(state): State<Arc<ApiState>>) -> Result<Json<Value>, ApiError> {
    let path = config_path(&state)?;
    Ok(Json(json!({
        "ok": true,
        "path": path.display().to_string(),
        "backups": backup_list(&path)?,
    })))
}

/// 从备份恢复。恢复前会先给当前配置再做一份备份。
pub async fn restore_backup(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
) -> Result<Json<Value>, ApiError> {
    let _guard = CONFIG_LOCK.lock().await;
    let path = config_path(&state)?;
    let _file_lock = acquire_config_write_lock(&path).await?;
    let backup_path = backup_path(&path, &name)?;
    if !backup_path.is_file() {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("MCP 配置备份不存在: {name}"),
        ));
    }
    let text = fs::read_to_string(&backup_path).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取 MCP 配置备份失败: {err}"),
        )
    })?;
    let root: Value = serde_json::from_str(&text)
        .map_err(|err| bad_request(format!("MCP 配置备份 JSON 无效: {err}")))?;
    validate_config_root(&root)?;
    let (tools, connected, backup) = preview_commit_and_apply(&state, &path, &root).await?;
    Ok(Json(json!({
        "ok": true,
        "applied": true,
        "path": path.display().to_string(),
        "restored": name,
        "backup": backup,
        "tools": tools,
        "connected": connected,
        "failures": [],
    })))
}

/// 开始一次 interactive authorization code 授权。返回浏览器应打开的授权 URL；
/// 回调地址默认取当前请求的 Host，也可以由前端显式传入。
pub async fn start_oauth(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
    headers: HeaderMap,
    Json(body): Json<OAuthStartBody>,
) -> Result<Json<Value>, ApiError> {
    let path = config_path(&state)?;
    let root = read_config(&path)?;
    let Some((effective, server)) = find_server_value(&root, name.trim())? else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("MCP server 不存在: {name}"),
        ));
    };
    let oauth = server
        .get("oauth")
        .and_then(Value::as_object)
        .ok_or_else(|| bad_request("该 MCP server 没有 oauth 配置"))?;
    let read_text = |key: &str| {
        oauth
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let client_id =
        read_text("client_id").ok_or_else(|| bad_request("MCP OAuth 缺少 client_id"))?;
    let mut authorization_url = read_text("authorization_url");
    let mut token_url = read_text("token_url");
    // RFC 9728：配置里没写端点时，从 server 的 URL 反查受保护资源元数据，
    // 再顺着 authorization_servers 拿到授权服务器元数据。发现的端点会写回
    // 配置，因为回调阶段只读配置、拿不到这次请求里的内存值。
    if authorization_url.is_none() || token_url.is_none() {
        let resource = server
            .get("url")
            .or_else(|| server.get("endpoint"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .ok_or_else(|| bad_request("MCP OAuth 缺少端点，且该 server 没有 url 可供自动发现"))?;
        let endpoints = discover_oauth_endpoints(resource)
            .await
            .map_err(|err| bad_request(format!("OAuth 端点发现失败: {err}")))?;
        authorization_url = authorization_url.or_else(|| Some(endpoints.authorization_url.clone()));
        token_url = token_url.or_else(|| Some(endpoints.token_url.clone()));
        persist_oauth_endpoints(&state, &effective, &endpoints).await?;
    }
    let authorization_url = authorization_url
        .ok_or_else(|| bad_request("MCP OAuth 缺少 authorization_url，自动发现也没有结果"))?;
    let mut url = Url::parse(&authorization_url)
        .map_err(|err| bad_request(format!("MCP authorization_url 无效: {err}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(bad_request("MCP authorization_url 只允许 http/https"));
    }
    if token_url.is_none() {
        return Err(bad_request("MCP OAuth 缺少 token_url，自动发现也没有结果"));
    }
    let redirect_uri = body
        .redirect_uri
        .as_deref()
        .map(str::trim)
        .filter(|uri| !uri.is_empty())
        .map(str::to_string)
        .or_else(|| {
            oauth
                .get("redirect_uri")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|uri| !uri.is_empty())
                .map(str::to_string)
        })
        .or_else(|| default_redirect_uri(&headers))
        .ok_or_else(|| bad_request("无法推断 OAuth 回调地址，请显式传入 redirect_uri"))?;

    let state_token = uuid::Uuid::new_v4().simple().to_string();
    let verifier = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let code_challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let created_ms = dimworld_store::current_time_ms();
    {
        let mut pending = state
            .mcp_oauth_pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        pending.retain(|_, entry| created_ms.saturating_sub(entry.created_ms) < 10 * 60 * 1000);
        pending.insert(
            state_token.clone(),
            PendingMcpOAuth {
                server: effective.clone(),
                verifier: verifier.clone(),
                redirect_uri: redirect_uri.clone(),
                created_ms,
            },
        );
    }

    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("state", &state_token)
        .append_pair("code_challenge", &code_challenge)
        .append_pair("code_challenge_method", "S256");
    if let Some(scope) = oauth
        .get("scope")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|scope| !scope.is_empty())
    {
        url.query_pairs_mut().append_pair("scope", scope);
    }

    Ok(Json(json!({
        "ok": true,
        "server": effective,
        "authorization_url": url.to_string(),
        "redirect_uri": redirect_uri,
        "state": state_token,
        "pkce": "S256",
    })))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthEndpoints {
    pub authorization_url: String,
    pub token_url: String,
}

/// RFC 9728 的资源元数据 → RFC 8414 的授权服务器元数据，两跳都只认官方路径。
///
/// 路径变体两种写法都要试：`/.well-known/oauth-protected-resource/mcp` 是
/// RFC 9728 对带路径资源的写法，而根路径就是不带后缀的那个。
pub async fn discover_oauth_endpoints(resource: &str) -> Result<OAuthEndpoints, String> {
    let resource_url = Url::parse(resource).map_err(|err| format!("MCP server url 无效: {err}"))?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|err| format!("创建 HTTP 客户端失败: {err}"))?;
    let resource_meta = fetch_json_first(
        &client,
        well_known_urls(&resource_url, "oauth-protected-resource"),
    )
    .await?;
    let issuer = resource_issuer(&resource_meta)?;
    let issuer_url =
        Url::parse(issuer).map_err(|err| format!("authorization_servers 无效: {err}"))?;
    let auth_meta = fetch_json_first(
        &client,
        well_known_urls(&issuer_url, "oauth-authorization-server"),
    )
    .await?;
    let authorization_url = auth_meta
        .get("authorization_endpoint")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .ok_or_else(|| "授权服务器元数据缺少 authorization_endpoint".to_string())?;
    let token_url = auth_meta
        .get("token_endpoint")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .ok_or_else(|| "授权服务器元数据缺少 token_endpoint".to_string())?;
    Ok(OAuthEndpoints {
        authorization_url: authorization_url.to_string(),
        token_url: token_url.to_string(),
    })
}

fn resource_issuer(metadata: &Value) -> Result<&str, String> {
    metadata
        .get("authorization_servers")
        .and_then(Value::as_array)
        .and_then(|servers| servers.first())
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|issuer| !issuer.is_empty())
        .ok_or_else(|| "资源元数据缺少 authorization_servers".to_string())
}

pub(crate) fn well_known_urls(base: &Url, name: &str) -> Vec<Url> {
    let mut candidates = Vec::new();
    let path = base.path().trim_end_matches('/');
    if let Ok(mut url) = base.join(&format!("/.well-known/{name}{path}")) {
        url.set_query(None);
        url.set_fragment(None);
        candidates.push(url);
    }
    if !path.is_empty()
        && let Ok(mut url) = base.join(&format!("/.well-known/{name}"))
    {
        url.set_query(None);
        url.set_fragment(None);
        if !candidates.contains(&url) {
            candidates.push(url);
        }
    }
    candidates
}

async fn fetch_json_first(client: &reqwest::Client, urls: Vec<Url>) -> Result<Value, String> {
    let mut errors = Vec::new();
    for url in urls {
        match client
            .get(url.clone())
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
        {
            Ok(response) if response.status().is_success() => {
                return response
                    .json::<Value>()
                    .await
                    .map_err(|err| format!("{url} 返回的不是合法 JSON: {err}"));
            }
            Ok(response) => errors.push(format!("{url} 返回 {}", response.status())),
            Err(err) => errors.push(format!("{url} 请求失败: {err}")),
        }
    }
    Err(errors.join("；"))
}

async fn persist_oauth_endpoints(
    state: &Arc<ApiState>,
    name: &str,
    endpoints: &OAuthEndpoints,
) -> Result<(), ApiError> {
    let _guard = CONFIG_LOCK.lock().await;
    let path = config_path(state)?;
    let _file_lock = acquire_config_write_lock(&path).await?;
    let mut root = read_config(&path)?;
    let Some((effective, mut server)) = find_server_value(&root, name)? else {
        return Ok(());
    };
    let Some(oauth) = server.get_mut("oauth").and_then(Value::as_object_mut) else {
        return Ok(());
    };
    oauth.insert(
        "authorization_url".into(),
        Value::String(endpoints.authorization_url.clone()),
    );
    oauth.insert(
        "token_url".into(),
        Value::String(endpoints.token_url.clone()),
    );
    upsert_server_value(&mut root, &effective, server)?;
    write_config_atomic(&path, &root)?;
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct OAuthStartBody {
    #[serde(default)]
    pub redirect_uri: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct OAuthCallbackQuery {
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub error_description: Option<String>,
}

/// 浏览器 OAuth 回调。这个路由不经过 `/api` 鉴权层，靠一次性 state 防伪；
/// 换到的 token 会写回该 server 的 `oauth` 对象并立即尝试重载。
pub async fn oauth_callback(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<OAuthCallbackQuery>,
) -> Html<String> {
    let Some(state_token) = query.state.as_deref().filter(|state| !state.is_empty()) else {
        return oauth_page(false, "OAuth 回调失败", "缺少 state 参数。");
    };
    let pending = state
        .mcp_oauth_pending
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(state_token);
    let Some(pending) = pending else {
        return oauth_page(
            false,
            "OAuth 回调已失效",
            "state 不存在或已经使用过，请回到 MCP 面板重新发起授权。",
        );
    };
    if let Some(error) = query.error.as_deref().filter(|error| !error.is_empty()) {
        let detail = query
            .error_description
            .as_deref()
            .filter(|detail| !detail.is_empty())
            .unwrap_or(error);
        return oauth_page(false, "OAuth 授权被拒绝", detail);
    }
    let Some(code) = query.code.as_deref().filter(|code| !code.is_empty()) else {
        return oauth_page(false, "OAuth 回调失败", "回调缺少 code 参数。");
    };

    let path = match config_path(&state) {
        Ok(path) => path,
        Err(err) => return oauth_page(false, "OAuth 回调失败", err.message()),
    };
    let root = match read_config(&path) {
        Ok(root) => root,
        Err(err) => return oauth_page(false, "OAuth 回调失败", err.message()),
    };
    let Some((effective, server)) = (match find_server_value(&root, &pending.server) {
        Ok(value) => value,
        Err(err) => return oauth_page(false, "OAuth 回调失败", err.message()),
    }) else {
        return oauth_page(
            false,
            "OAuth 回调失败",
            &format!("MCP server 已不存在: {}", pending.server),
        );
    };
    let oauth = match oauth_config(&server, &pending.redirect_uri) {
        Ok(oauth) => oauth,
        Err(err) => return oauth_page(false, "OAuth 回调失败", err.message()),
    };
    let tokens = match dimworld_agent::exchange_mcp_authorization_code(
        &oauth,
        code,
        &pending.verifier,
        &pending.redirect_uri,
    )
    .await
    {
        Ok(tokens) => tokens,
        Err(err) => {
            return oauth_page(
                false,
                "OAuth 换取 token 失败",
                &format!("{err}。授权码可能已过期，请重新发起授权。"),
            );
        }
    };

    let _guard = CONFIG_LOCK.lock().await;
    let _file_lock = match acquire_config_write_lock(&path).await {
        Ok(lock) => lock,
        Err(err) => return oauth_page(false, "OAuth 回调失败", err.message()),
    };
    let mut root = match read_config(&path) {
        Ok(root) => root,
        Err(err) => return oauth_page(false, "OAuth 回调失败", err.message()),
    };
    let Some((effective, mut server)) = (match find_server_value(&root, &effective) {
        Ok(value) => value,
        Err(err) => return oauth_page(false, "OAuth 回调失败", err.message()),
    }) else {
        return oauth_page(false, "OAuth 回调失败", "MCP server 在授权期间被删除。");
    };
    let Some(oauth_object) = server.get_mut("oauth").and_then(Value::as_object_mut) else {
        return oauth_page(false, "OAuth 回调失败", "MCP server 的 oauth 配置已丢失。");
    };
    oauth_object.insert(
        "access_token".into(),
        Value::String(tokens.access_token.clone()),
    );
    if let Some(refresh_token) = tokens.refresh_token {
        oauth_object.insert("refresh_token".into(), Value::String(refresh_token));
    }
    if let Some(expires_at_ms) = tokens.expires_at_ms {
        oauth_object.insert("expires_at_ms".into(), json!(expires_at_ms));
    }
    if let Err(err) = upsert_server_value(&mut root, &effective, server) {
        return oauth_page(false, "OAuth 回调失败", err.message());
    }
    if let Err(err) = write_config_atomic(&path, &root) {
        return oauth_page(false, "OAuth 回调失败", err.message());
    }
    drop(_file_lock);
    drop(_guard);

    // token 已经落盘；连接失败不回滚，只提示用户可以在面板里重试。
    let reload_note = match dimworld_agent::load_mcp_config(&path).await {
        Ok(report) => {
            let note = if report.failures.is_empty() {
                None
            } else {
                Some(format!(
                    "授权已保存，但 server 连接仍失败：{}",
                    report.failures.join("；")
                ))
            };
            if report.failures.is_empty() {
                *state
                    .mcp_tools
                    .write()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = report.tools;
            }
            *state
                .mcp_status
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = McpRuntimeStatus::new(
                report.connected,
                report.failures,
                Some(dimworld_store::current_time_ms()),
            );
            note
        }
        Err(err) => Some(format!("授权已保存，但配置重载失败：{err}")),
    };
    let message = match reload_note {
        Some(note) => format!("{} 已授权。{note}", effective),
        None => format!("{} 已授权，MCP 工具已经重载。", effective),
    };
    oauth_page(true, "OAuth 授权完成", &message)
}

fn default_redirect_uri(headers: &HeaderMap) -> Option<String> {
    let host = headers
        .get(axum::http::header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|host| !host.is_empty())?;
    Some(format!("http://{host}/oauth/mcp/callback"))
}

fn oauth_config(
    server: &Value,
    redirect_uri: &str,
) -> Result<dimworld_agent::McpOAuthConfig, ApiError> {
    let oauth = server
        .get("oauth")
        .and_then(Value::as_object)
        .ok_or_else(|| bad_request("该 MCP server 没有 oauth 配置"))?;
    let string = |key: &str| {
        oauth
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let mut config = dimworld_agent::McpOAuthConfig::new(
        string("token_url"),
        string("client_id"),
        string("client_secret"),
    );
    config.scope = string("scope");
    config.authorization_url = string("authorization_url");
    config.redirect_uri = redirect_uri.to_string();
    config.access_token = string("access_token");
    config.refresh_token = string("refresh_token");
    config.expires_at_ms = oauth.get("expires_at_ms").and_then(Value::as_u64);
    Ok(config)
}

fn oauth_page(ok: bool, title: &str, message: &str) -> Html<String> {
    let accent = if ok { "#7ee0b8" } else { "#ff9a9a" };
    let body = format!(
        r#"<!doctype html><html lang="zh-CN"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title}</title></head>
<body style="margin:0;background:#12131a;color:#e8e6f0;font:15px/1.7 system-ui,'Segoe UI',sans-serif">
<main style="max-width:560px;margin:12vh auto;padding:32px;border:1px solid rgba(255,255,255,.12);border-radius:18px;background:rgba(255,255,255,.04)">
<div style="width:10px;height:10px;border-radius:50%;background:{accent};margin-bottom:18px"></div>
<h1 style="font-size:22px;margin:0 0 10px">{title}</h1>
<p style="margin:0 0 22px;color:#b9b5c9">{message}</p>
<a href="/agent.html" style="color:{accent}">返回 Agent 工作台</a>
<script>if ({ok}) setTimeout(function () {{ try {{ window.close(); }} catch (e) {{}} }}, 1200);</script>
</main></body></html>"#,
        title = html_escape(title),
        message = html_escape(message),
        ok = ok,
    );
    Html(body)
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn write_config_atomic(path: &Path, root: &Value) -> Result<Option<String>, ApiError> {
    validate_config_root(root)?;
    let backup = backup_config(path)?;
    let bytes = serde_json::to_vec_pretty(root).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("序列化 MCP 配置失败: {err}"),
        )
    })?;
    let temp = temp_path(path);
    fs::write(&temp, bytes).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入 MCP 临时配置失败: {err}"),
        )
    })?;
    if let Err(err) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("替换 MCP 配置失败: {err}"),
        ));
    }
    clear_mcp_client_cache();
    Ok(backup)
}

/// 列出某个 server 的资源。复用进程内已经握手的客户端，配置变化后自动失效。
pub async fn list_resources(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
) -> Result<Json<Value>, ApiError> {
    let client = open_server(&state, &name).await?;
    let result = client.list_resources().await;
    if result.is_err() {
        drop_cached_server(&state, &name);
    }
    let result = result.map_err(mcp_gateway_error)?;
    Ok(Json(json!({"ok": true, "server": name, "result": result})))
}

/// 某个 server 已经收到的主动通知。以前这类消息在请求循环里被直接丢弃，
/// 工具清单变了也没人知道；现在至少能查到“变了”。
pub async fn server_notifications(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
) -> Result<Json<Value>, ApiError> {
    let client = open_server(&state, &name).await?;
    let notifications = client.notifications();
    Ok(Json(json!({
        "ok": true,
        "server": name,
        "tools_changed": client.tools_changed(),
        "count": notifications.len(),
        "notifications": notifications,
    })))
}

#[derive(Debug, Deserialize, Default)]
pub struct RefreshMcpQuery {
    /// 刷新成功后是否把通知箱清空。默认保留，便于调用方先看再消费。
    #[serde(default)]
    pub consume: Option<bool>,
}

/// 重新拉取某个 server 的工具清单。通知只是信号，这里才真的换掉旧清单。
pub async fn refresh_server_tools(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
    Query(query): Query<RefreshMcpQuery>,
) -> Result<Json<Value>, ApiError> {
    let client = open_server(&state, &name).await?;
    let tools = client.refresh().await;
    if tools.is_err() {
        drop_cached_server(&state, &name);
    }
    let tools = tools.map_err(mcp_gateway_error)?;
    if query.consume.unwrap_or(false) {
        let consumed = client.take_notifications().len();
        return Ok(Json(json!({
            "ok": true,
            "server": name,
            "count": tools.len(),
            "tools": tools,
            "consumed_notifications": consumed,
        })));
    }
    Ok(Json(json!({
        "ok": true,
        "server": name,
        "count": tools.len(),
        "tools": tools,
    })))
}

/// 读取某个 server 的一个资源。
pub async fn read_resource(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
    Json(body): Json<ResourceReadBody>,
) -> Result<Json<Value>, ApiError> {
    let uri = body.uri.trim();
    if uri.is_empty() {
        return Err(bad_request("资源 uri 不能为空"));
    }
    let client = open_server(&state, &name).await?;
    let result = client.read_resource(uri).await;
    if result.is_err() {
        drop_cached_server(&state, &name);
    }
    let result = result.map_err(mcp_gateway_error)?;
    Ok(Json(
        json!({"ok": true, "server": name, "uri": uri, "result": result}),
    ))
}

/// 列出某个 server 的提示词。
pub async fn list_prompts(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
) -> Result<Json<Value>, ApiError> {
    let client = open_server(&state, &name).await?;
    let result = client.list_prompts().await;
    if result.is_err() {
        drop_cached_server(&state, &name);
    }
    let result = result.map_err(mcp_gateway_error)?;
    Ok(Json(json!({"ok": true, "server": name, "result": result})))
}

/// 取某个 server 的一个提示词。
pub async fn get_prompt(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
    Json(body): Json<PromptGetBody>,
) -> Result<Json<Value>, ApiError> {
    let prompt_name = body.name.trim();
    if prompt_name.is_empty() {
        return Err(bad_request("提示词 name 不能为空"));
    }
    let arguments = body.arguments.unwrap_or_else(|| json!({}));
    if !arguments.is_object() {
        return Err(bad_request("提示词 arguments 必须是 JSON 对象"));
    }
    let client = open_server(&state, &name).await?;
    let result = client.get_prompt(prompt_name, arguments).await;
    if result.is_err() {
        drop_cached_server(&state, &name);
    }
    let result = result.map_err(mcp_gateway_error)?;
    Ok(Json(json!({
        "ok": true,
        "server": name,
        "name": prompt_name,
        "result": result,
    })))
}

#[derive(Debug, Deserialize)]
pub struct ResourceReadBody {
    pub uri: String,
}

#[derive(Debug, Deserialize)]
pub struct PromptGetBody {
    pub name: String,
    #[serde(default)]
    pub arguments: Option<Value>,
}

async fn open_server(
    state: &ApiState,
    name: &str,
) -> Result<Arc<dimworld_agent::McpClient>, ApiError> {
    let path = config_path(state)?;
    let name = name.trim();
    if let Some(client) = cached_client(&path, name) {
        return Ok(client);
    }
    // 过期 token 先刷新并写回配置；失败不阻塞连接，现有加载器还会回退
    // client credentials，最终错误由真正连接 server 的那一步给出。
    if let Err(err) = refresh_oauth_tokens_for_server(&path, name).await {
        tracing::warn!(
            server = name,
            error = err.message(),
            "MCP OAuth 刷新写回失败，继续连接"
        );
    }
    let modified = config_modified(&path);
    let client = Arc::new(
        dimworld_agent::connect_configured_server(&path, name)
            .await
            .map_err(|err| ApiError::new(StatusCode::BAD_GATEWAY, err.to_string()))?,
    );
    // 连接期间配置被改写时不缓存，避免把旧配置的进程当成新配置复用。
    if config_modified(&path) == modified {
        cache_client(&path, name, Arc::clone(&client), modified);
    }
    Ok(client)
}

fn cache_key(path: &Path, name: &str) -> String {
    format!("{}\u{1f}{name}", path.display())
}

fn config_modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
}

fn cached_client(path: &Path, name: &str) -> Option<Arc<dimworld_agent::McpClient>> {
    let key = cache_key(path, name);
    let modified = config_modified(path);
    let mut cache = CLIENT_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match cache.get(&key) {
        Some(entry) if entry.modified == modified => Some(Arc::clone(&entry.client)),
        Some(_) => {
            cache.remove(&key);
            None
        }
        None => None,
    }
}

fn cache_client(
    path: &Path,
    name: &str,
    client: Arc<dimworld_agent::McpClient>,
    modified: Option<SystemTime>,
) {
    let key = cache_key(path, name);
    let mut cache = CLIENT_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if cache.len() >= 32
        && !cache.contains_key(&key)
        && let Some(oldest) = cache.keys().next().cloned()
    {
        cache.remove(&oldest);
    }
    cache.insert(key, CachedMcpClient { client, modified });
}

fn drop_cached_server(state: &ApiState, name: &str) {
    if let Ok(path) = config_path(state) {
        evict_cached_client(&path, name.trim());
    }
}

fn evict_cached_client(path: &Path, name: &str) {
    let key = cache_key(path, name);
    let removed = CLIENT_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(&key);
    drop(removed);
}

/// 配置写入、路径切换或恢复备份后清空全部按需连接，避免继续用旧凭据/旧进程。
pub fn clear_mcp_client_cache() {
    let old = {
        let mut cache = CLIENT_CACHE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::take(&mut *cache)
    };
    drop(old);
}

fn mcp_gateway_error(err: dimworld_agent::McpError) -> ApiError {
    ApiError::new(
        StatusCode::BAD_GATEWAY,
        format!("MCP server 调用失败: {err}"),
    )
}

#[derive(Debug, Deserialize)]
pub struct SetConfigBody {
    pub path: Option<String>,
    pub create: Option<bool>,
}

fn config_path(state: &ApiState) -> Result<PathBuf, ApiError> {
    state
        .mcp_config_path
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::BAD_REQUEST,
                "启动时未配置 --mcp-config，无法增删 MCP server",
            )
        })
}

const MCP_POINTER_FILE: &str = "mcp-config-path.json";

fn pointer_path(data_dir: &Path) -> PathBuf {
    data_dir.join(MCP_POINTER_FILE)
}

/// 读取数据目录里记住的 MCP 配置路径。文件不存在、格式坏、路径失效时返回
/// `None`，让启动流程回到“未配置”，而不是因为一个旧指针起不来。
pub fn load_persisted_mcp_config(data_dir: &Path) -> Option<PathBuf> {
    let file = pointer_path(data_dir);
    let text = fs::read_to_string(&file).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let raw = value.get("path")?.as_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    let path = PathBuf::from(raw);
    if !path.is_absolute() {
        tracing::warn!(path = %raw, "忽略非绝对路径的 MCP 配置指针");
        return None;
    }
    if !path.is_file() {
        tracing::warn!(path = %raw, "记住的 MCP 配置文件已不存在，按未配置启动");
        return None;
    }
    Some(path)
}

/// 把当前 MCP 配置路径写进数据目录；`None` 表示清除记住的路径。
pub fn save_persisted_mcp_config(data_dir: &Path, path: Option<&Path>) -> std::io::Result<()> {
    let file = pointer_path(data_dir);
    match path {
        Some(path) => {
            if !path.is_absolute() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "MCP 配置路径必须是绝对路径",
                ));
            }
            fs::create_dir_all(data_dir)?;
            let body = serde_json::to_vec_pretty(&json!({"path": path.display().to_string()}))
                .map_err(std::io::Error::other)?;
            let temp = temp_path(&file);
            fs::write(&temp, body)?;
            if let Err(err) = fs::rename(&temp, &file) {
                let _ = fs::remove_file(&temp);
                return Err(err);
            }
        }
        None => match fs::remove_file(&file) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        },
    }
    Ok(())
}

fn read_config(path: &Path) -> Result<Value, ApiError> {
    let text = fs::read_to_string(path).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取 MCP 配置失败: {err}"),
        )
    })?;
    let root: Value = serde_json::from_str(&text)
        .map_err(|err| bad_request(format!("MCP 配置 JSON 无效: {err}")))?;
    validate_config_root(&root)?;
    Ok(root)
}

fn validate_config_root(root: &Value) -> Result<(), ApiError> {
    let object = root
        .as_object()
        .ok_or_else(|| bad_request("MCP 配置根节点必须是 JSON 对象"))?;
    if let Some(servers) = object.get("servers")
        && !servers.is_array()
    {
        return Err(bad_request("MCP 配置的 servers 必须是数组"));
    }
    if let Some(servers) = object.get("mcpServers")
        && !servers.is_object()
    {
        return Err(bad_request("MCP 配置的 mcpServers 必须是对象"));
    }
    Ok(())
}

/// 导入根配置。接受 `servers` 数组、`mcpServers` 对象，以及旧版导出接口
/// 包了一层 `{config: ...}` 的形态；其余对象一律拒绝，避免把空对象或
/// 任意 JSON 误写成“没有 server 的合法配置”而清空现有配置。
fn normalize_import_root(root: Value) -> Result<Value, ApiError> {
    let has_shape = |value: &Value| {
        value.as_object().is_some_and(|object| {
            object.contains_key("servers") || object.contains_key("mcpServers")
        })
    };
    let root = if has_shape(&root) {
        root
    } else if let Some(inner) = root.get("config").filter(|value| has_shape(value)) {
        inner.clone()
    } else {
        return Err(bad_request(
            "MCP 配置必须包含 servers 数组或 mcpServers 对象",
        ));
    };
    validate_config_root(&root)?;
    Ok(root)
}

/// 校验并规范化请求体，返回 server 名称和完整配置。写入配置时会用同一个
/// 名称覆盖 body 里的 `name`，避免配置与请求不一致。
fn normalize_server(body: Value) -> Result<(String, Value), ApiError> {
    let mut server = body;
    let object = server
        .as_object_mut()
        .ok_or_else(|| bad_request("MCP server 配置必须是 JSON 对象"))?;
    let name = object
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| bad_request("MCP server 配置缺少非空 name"))?
        .to_string();
    object.insert("name".into(), Value::String(name.clone()));
    if let Some(enabled) = object.get("enabled")
        && !enabled.is_boolean()
    {
        return Err(bad_request("MCP server 的 enabled 必须是布尔值"));
    }
    if let Some(args) = object.get("args")
        && !args.is_array()
    {
        return Err(bad_request("MCP server 的 args 必须是数组"));
    }
    if let Some(capabilities) = object.get("capabilities")
        && !capabilities.is_array()
    {
        return Err(bad_request("MCP server 的 capabilities 必须是数组"));
    }
    Ok((name, server))
}

fn upsert_server_value(root: &mut Value, name: &str, server: Value) -> Result<(), ApiError> {
    validate_config_root(root)?;
    let object = root
        .as_object_mut()
        .ok_or_else(|| bad_request("MCP 配置根节点必须是 JSON 对象"))?;
    let in_servers = object
        .get("servers")
        .and_then(Value::as_array)
        .map(|servers| {
            servers
                .iter()
                .filter(|server| server.get("name").and_then(Value::as_str) == Some(name))
                .count()
        })
        .unwrap_or(0);
    let in_mcp_servers = object
        .get("mcpServers")
        .and_then(Value::as_object)
        .map(|servers| {
            servers
                .iter()
                .filter(|(key, server)| {
                    key.as_str() == name
                        || server.get("name").and_then(Value::as_str).map(str::trim) == Some(name)
                })
                .count()
        })
        .unwrap_or(0);
    if in_servers + in_mcp_servers > 1 {
        return Err(bad_request(format!(
            "MCP server 名称在 servers 和 mcpServers 中重复: {name}"
        )));
    }

    if in_servers == 1 {
        let Some(Value::Array(servers)) = object.get_mut("servers") else {
            unreachable!("servers 已确认是数组");
        };
        let slot = servers
            .iter_mut()
            .find(|server| server.get("name").and_then(Value::as_str) == Some(name))
            .expect("servers 已确认包含同名 server");
        *slot = server;
        return Ok(());
    }
    if in_mcp_servers == 1 {
        let Some(Value::Object(servers)) = object.get_mut("mcpServers") else {
            unreachable!("mcpServers 已确认是对象");
        };
        let slot = servers
            .iter_mut()
            .find(|(key, server)| {
                key.as_str() == name
                    || server.get("name").and_then(Value::as_str).map(str::trim) == Some(name)
            })
            .map(|(_, server)| server)
            .expect("mcpServers 已确认包含同名 server");
        *slot = server;
        return Ok(());
    }

    if let Some(Value::Array(servers)) = object.get_mut("servers") {
        servers.push(server);
        return Ok(());
    }
    if let Some(Value::Object(servers)) = object.get_mut("mcpServers") {
        servers.insert(name.to_string(), server);
        return Ok(());
    }
    object.insert("servers".into(), Value::Array(vec![server]));
    Ok(())
}

fn find_server_value(root: &Value, name: &str) -> Result<Option<(String, Value)>, ApiError> {
    let object = root
        .as_object()
        .ok_or_else(|| bad_request("MCP 配置根节点必须是 JSON 对象"))?;
    if let Some(servers) = object.get("servers") {
        let servers = servers
            .as_array()
            .ok_or_else(|| bad_request("MCP 配置的 servers 必须是数组"))?;
        for (index, server) in servers.iter().enumerate() {
            let effective = server_name(server, Some(index + 1));
            if effective == name {
                return Ok(Some((effective, server.clone())));
            }
        }
    }
    if let Some(servers) = object.get("mcpServers") {
        let servers = servers
            .as_object()
            .ok_or_else(|| bad_request("MCP 配置的 mcpServers 必须是对象"))?;
        for (key, server) in servers {
            let explicit = server
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty());
            let effective = explicit.unwrap_or(key);
            if effective == name {
                return Ok(Some((effective.to_string(), server.clone())));
            }
        }
    }
    Ok(None)
}

fn oauth_config_from_value(value: &Value) -> Option<dimworld_agent::McpOAuthConfig> {
    let object = value.as_object()?;
    let text = |key: &str| {
        object
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    Some(dimworld_agent::McpOAuthConfig {
        token_url: text("token_url"),
        client_id: text("client_id"),
        client_secret: text("client_secret"),
        scope: text("scope"),
        authorization_url: text("authorization_url"),
        redirect_uri: text("redirect_uri"),
        access_token: text("access_token"),
        refresh_token: text("refresh_token"),
        expires_at_ms: object.get("expires_at_ms").and_then(Value::as_u64),
    })
}

fn apply_oauth_tokens(value: &mut Value, tokens: &dimworld_agent::McpOAuthTokens) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    object.insert("access_token".into(), json!(tokens.access_token));
    if let Some(refresh_token) = &tokens.refresh_token {
        object.insert("refresh_token".into(), json!(refresh_token));
    }
    if let Some(expires_at_ms) = tokens.expires_at_ms {
        object.insert("expires_at_ms".into(), json!(expires_at_ms));
    }
}

fn oauth_candidates(
    root: &Value,
    only: Option<&str>,
) -> Result<Vec<(String, dimworld_agent::McpOAuthConfig)>, ApiError> {
    let object = root
        .as_object()
        .ok_or_else(|| bad_request("MCP 配置根节点必须是 JSON 对象"))?;
    let mut candidates = Vec::new();
    let mut push = |name: String, server: &Value| {
        if only.is_some_and(|wanted| wanted != name) {
            return;
        }
        if !server
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true)
        {
            return;
        }
        let Some(oauth) = server.get("oauth") else {
            return;
        };
        let Some(config) = oauth_config_from_value(oauth) else {
            return;
        };
        if config.refresh_token.trim().is_empty()
            || dimworld_agent::mcp_oauth_token_is_fresh(&config)
        {
            return;
        }
        candidates.push((name, config));
    };
    if let Some(servers) = object.get("servers") {
        let servers = servers
            .as_array()
            .ok_or_else(|| bad_request("MCP 配置的 servers 必须是数组"))?;
        for (index, server) in servers.iter().enumerate() {
            push(server_name(server, Some(index + 1)), server);
        }
    }
    if let Some(servers) = object.get("mcpServers") {
        let servers = servers
            .as_object()
            .ok_or_else(|| bad_request("MCP 配置的 mcpServers 必须是对象"))?;
        for (key, server) in servers {
            let explicit = server
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty());
            push(explicit.unwrap_or(key).to_string(), server);
        }
    }
    Ok(candidates)
}

async fn refresh_config_oauth_tokens_inner(
    path: &Path,
    only: Option<&str>,
) -> Result<usize, ApiError> {
    let root = read_config(path)?;
    let candidates = oauth_candidates(&root, only)?;
    if candidates.is_empty() {
        return Ok(0);
    }
    let mut updates = Vec::new();
    for (name, config) in candidates {
        match dimworld_agent::refresh_mcp_oauth_token(&config).await {
            Ok(tokens) => updates.push((name, tokens)),
            Err(err) => {
                if only.is_some() {
                    return Err(ApiError::new(
                        StatusCode::BAD_GATEWAY,
                        format!("MCP OAuth 刷新 token 失败: {err}"),
                    ));
                }
                tracing::warn!(server = %name, error = %err, "MCP OAuth 刷新 token 失败，继续用旧 token");
            }
        }
    }
    if updates.is_empty() {
        return Ok(0);
    }
    let mut root = read_config(path)?;
    let mut refreshed = 0;
    for (name, tokens) in updates {
        let Some((effective, mut server)) = find_server_value(&root, &name)? else {
            continue;
        };
        let Some(oauth) = server.get_mut("oauth") else {
            continue;
        };
        apply_oauth_tokens(oauth, &tokens);
        upsert_server_value(&mut root, &effective, server)?;
        refreshed += 1;
    }
    if refreshed > 0 {
        write_config_atomic(path, &root)?;
        clear_mcp_client_cache();
    }
    Ok(refreshed)
}

/// 刷新一份配置里所有已过期、且带 refresh token 的 server，并把轮换后的
/// access/refresh/expires 写回配置。返回实际写回的 server 数。
pub(crate) async fn refresh_all_oauth_tokens(path: &Path) -> Result<usize, ApiError> {
    let _guard = CONFIG_LOCK.lock().await;
    let _file_lock = acquire_config_write_lock(path).await?;
    refresh_config_oauth_tokens_inner(path, None).await
}

/// 刷新一个 server 的 OAuth token 并写回；缓存未命中、准备重连时调用。
async fn refresh_oauth_tokens_for_server(path: &Path, name: &str) -> Result<usize, ApiError> {
    let _guard = CONFIG_LOCK.lock().await;
    let _file_lock = acquire_config_write_lock(path).await?;
    refresh_config_oauth_tokens_inner(path, Some(name)).await
}

fn remove_server_value(root: &mut Value, name: &str) -> Result<bool, ApiError> {
    let object = root
        .as_object_mut()
        .ok_or_else(|| bad_request("MCP 配置根节点必须是 JSON 对象"))?;
    let mut removed = false;
    if let Some(servers) = object.get_mut("servers") {
        let servers = servers
            .as_array_mut()
            .ok_or_else(|| bad_request("MCP 配置的 servers 必须是数组"))?;
        let mut kept = Vec::with_capacity(servers.len());
        for (index, server) in std::mem::take(servers).into_iter().enumerate() {
            if server_name(&server, Some(index + 1)) == name {
                removed = true;
            } else {
                kept.push(server);
            }
        }
        *servers = kept;
    }
    if let Some(servers) = object.get_mut("mcpServers") {
        let servers = servers
            .as_object_mut()
            .ok_or_else(|| bad_request("MCP 配置的 mcpServers 必须是对象"))?;
        let before = servers.len();
        servers.retain(|_, server| {
            server.get("name").and_then(Value::as_str).map(str::trim) != Some(name)
        });
        removed |= servers.len() != before;
        removed |= servers.remove(name).is_some();
    }
    Ok(removed)
}

/// 给状态接口用的安全摘要：只暴露名称、传输方式、权限、前缀和 OAuth 是否存在，
/// 不返回 command/url/headers/env/oauth/token 等可能含凭据的字段。
pub(crate) fn server_summaries(path: &Path) -> Result<Vec<Value>, String> {
    let root = read_config(path).map_err(|err| err.message().to_string())?;
    let object = root.as_object().ok_or("MCP 配置根节点必须是 JSON 对象")?;
    let mut summaries = Vec::new();
    if let Some(servers) = object.get("servers") {
        let servers = servers.as_array().ok_or("MCP 配置的 servers 必须是数组")?;
        for (index, server) in servers.iter().enumerate() {
            summaries.push(server_summary(server, Some(index + 1)));
        }
    }
    if let Some(servers) = object.get("mcpServers") {
        let servers = servers
            .as_object()
            .ok_or("MCP 配置的 mcpServers 必须是对象")?;
        for (name, server) in servers {
            summaries.push(server_summary_with_key(server, name));
        }
    }
    Ok(summaries)
}

fn server_summary(server: &Value, index: Option<usize>) -> Value {
    server_summary_inner(server, index.map(|index| format!("server-{index}")), None)
}

fn server_summary_with_key(server: &Value, key: &str) -> Value {
    server_summary_inner(server, None, Some(key))
}

fn server_summary_inner(
    server: &Value,
    fallback_name: Option<String>,
    fallback_key: Option<&str>,
) -> Value {
    let object = server.as_object();
    let name = object
        .and_then(|object| object.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .or(fallback_name)
        .or_else(|| fallback_key.map(str::to_string))
        .unwrap_or_default();
    let transport = object
        .and_then(|object| object.get("transport").or_else(|| object.get("type")))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|transport| !transport.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let has_url = object
                .and_then(|object| object.get("url"))
                .and_then(Value::as_str)
                .is_some_and(|url| !url.trim().is_empty());
            if has_url {
                "http".into()
            } else {
                "stdio".into()
            }
        });
    let oauth = object.and_then(|object| object.get("oauth"));
    json!({
        "name": name,
        "enabled": object
            .and_then(|object| object.get("enabled"))
            .and_then(Value::as_bool)
            .unwrap_or(true),
        "transport": transport,
        "permission": object
            .and_then(|object| object.get("permission"))
            .and_then(Value::as_str)
            .unwrap_or("read"),
        "tool_prefix": object
            .and_then(|object| object.get("tool_prefix"))
            .and_then(Value::as_str)
            .unwrap_or(""),
        "oauth": oauth.is_some_and(Value::is_object),
        "oauth_authorized": oauth
            .and_then(|oauth| oauth.get("access_token"))
            .and_then(Value::as_str)
            .is_some_and(|token| !token.trim().is_empty()),
    })
}

fn server_name(server: &Value, index: Option<usize>) -> String {
    server
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .or_else(|| index.map(|index| format!("server-{index}")))
        .unwrap_or_default()
}

async fn preview_commit_and_apply(
    state: &Arc<ApiState>,
    path: &Path,
    root: &Value,
) -> Result<(usize, Vec<String>, Option<String>), ApiError> {
    validate_config_root(root)?;
    let backup = backup_config(path)?;
    let bytes = serde_json::to_vec_pretty(root).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("序列化 MCP 配置失败: {err}"),
        )
    })?;
    let temp = temp_path(path);
    if let Err(err) = fs::write(&temp, &bytes) {
        return Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入 MCP 临时配置失败: {err}"),
        ));
    }
    let report = match dimworld_agent::load_mcp_config(&temp).await {
        Ok(report) => report,
        Err(err) => {
            let _ = fs::remove_file(&temp);
            return Err(bad_request(format!("MCP 配置校验失败: {err}")));
        }
    };
    if !report.failures.is_empty() {
        let _ = fs::remove_file(&temp);
        return Err(bad_request(format!(
            "MCP server 连接失败: {}",
            report.failures.join("；")
        )));
    }
    if let Err(err) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("替换 MCP 配置失败: {err}"),
        ));
    }

    clear_mcp_client_cache();
    let tools = report.tools.len();
    let connected = report.connected;
    *state
        .mcp_tools
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = report.tools;
    *state
        .mcp_status
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = McpRuntimeStatus::new(
        connected.clone(),
        Vec::new(),
        Some(dimworld_store::current_time_ms()),
    );
    Ok((tools, connected, backup))
}

async fn test_server_value(
    name: &str,
    server: Value,
) -> Result<(usize, Vec<String>, Vec<String>), ApiError> {
    let root = json!({"servers": [server]});
    let bytes = serde_json::to_vec_pretty(&root).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("序列化测试 MCP 配置失败: {err}"),
        )
    })?;
    let dir = std::env::temp_dir().join(format!("dimworld-mcp-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("创建测试 MCP 配置目录失败: {err}"),
        )
    })?;
    let path = dir.join("mcp.json");
    if let Err(err) = fs::write(&path, bytes) {
        let _ = fs::remove_dir_all(&dir);
        return Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入测试 MCP 配置失败: {err}"),
        ));
    }
    let report = dimworld_agent::load_mcp_config(&path).await;
    let _ = fs::remove_dir_all(&dir);
    let report = report.map_err(|err| bad_request(format!("MCP server {name} 测试失败: {err}")))?;
    Ok((report.tools.len(), report.connected, report.failures))
}

fn temp_path(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("mcp.json");
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".{name}.{}.{}.tmp", std::process::id(), seq))
}

fn lock_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("mcp.json")
        .to_string();
    name.push_str(".lock");
    path.parent().unwrap_or_else(|| Path::new(".")).join(name)
}

async fn acquire_config_write_lock(path: &Path) -> Result<ConfigWriteLock, ApiError> {
    let lock = lock_path(path);
    tokio::task::spawn_blocking(move || {
        if let Some(parent) = lock.parent() {
            fs::create_dir_all(parent).map_err(|err| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("创建 MCP 锁目录失败: {err}"),
                )
            })?;
        }
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock)
            .map_err(|err| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("打开 MCP 锁文件失败: {err}"),
                )
            })?;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(ConfigWriteLock { _file: file }),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(TryLockError::WouldBlock) => {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "MCP 配置正被另一个进程修改，请稍后重试",
                    ));
                }
                Err(TryLockError::Error(err)) => {
                    return Err(ApiError::new(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("锁定 MCP 配置失败: {err}"),
                    ));
                }
            }
        }
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("MCP 配置锁任务失败: {err}"),
        )
    })?
}

fn backup_dir(path: &Path) -> PathBuf {
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("mcp");
    path.parent()
        .unwrap_or_else(|| Path::new("."))
        .join("mcp-backups")
        .join(stem)
}

fn backup_path(path: &Path, name: &str) -> Result<PathBuf, ApiError> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name == "." || name == ".." {
        return Err(bad_request("MCP 备份名称不合法"));
    }
    Ok(backup_dir(path).join(name))
}

fn backup_config(path: &Path) -> Result<Option<String>, ApiError> {
    if !path.is_file() {
        return Ok(None);
    }
    let dir = backup_dir(path);
    fs::create_dir_all(&dir).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("创建 MCP 备份目录失败: {err}"),
        )
    })?;
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("mcp");
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = format!(
        "{}-{:013}-{seq:03}.json",
        stem,
        dimworld_store::current_time_ms()
    );
    let target = dir.join(&name);
    fs::copy(path, &target).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("备份 MCP 配置失败: {err}"),
        )
    })?;
    prune_backups(&dir);
    Ok(Some(name))
}

fn prune_backups(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            (path.extension().and_then(|ext| ext.to_str()) == Some("json"))
                .then(|| entry.file_name().to_string_lossy().into_owned())
        })
        .collect();
    names.sort();
    while names.len() > 20 {
        let oldest = names.remove(0);
        let _ = fs::remove_file(dir.join(oldest));
    }
}

fn backup_list(path: &Path) -> Result<Vec<Value>, ApiError> {
    let dir = backup_dir(path);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut backups = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取 MCP 备份目录失败: {err}"),
        )
    })? {
        let entry = entry.map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("读取 MCP 备份失败: {err}"),
            )
        })?;
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let modified_ms = entry
            .metadata()
            .ok()
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis() as u64);
        backups.push(json!({
            "name": entry.file_name().to_string_lossy(),
            "bytes": entry.metadata().map(|metadata| metadata.len()).unwrap_or(0),
            "modified_ms": modified_ms,
        }));
    }
    backups.sort_by(|a, b| {
        b["name"]
            .as_str()
            .unwrap_or("")
            .cmp(a["name"].as_str().unwrap_or(""))
    });
    Ok(backups)
}

fn bad_request(message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn well_known_urls_try_path_variant_then_root() {
        let base = Url::parse("https://mcp.example.com/mcp/v1").unwrap();
        let urls = well_known_urls(&base, "oauth-protected-resource");
        assert_eq!(
            urls.iter().map(|url| url.as_str()).collect::<Vec<_>>(),
            vec![
                "https://mcp.example.com/.well-known/oauth-protected-resource/mcp/v1",
                "https://mcp.example.com/.well-known/oauth-protected-resource",
            ]
        );
        let root = Url::parse("https://mcp.example.com/").unwrap();
        let urls = well_known_urls(&root, "oauth-authorization-server");
        assert_eq!(urls.len(), 1);
        assert_eq!(
            urls[0].as_str(),
            "https://mcp.example.com/.well-known/oauth-authorization-server"
        );
    }

    #[test]
    fn resource_metadata_issuer_is_the_first_authorization_server() {
        let meta = json!({"resource": "https://mcp.example.com/mcp",
            "authorization_servers": ["https://auth.example.com", "https://backup.example.com"]});
        assert_eq!(resource_issuer(&meta).unwrap(), "https://auth.example.com");
        assert!(resource_issuer(&json!({"authorization_servers": []})).is_err());
        assert!(resource_issuer(&json!({})).is_err());
    }

    #[test]
    fn upsert_updates_existing_server_and_appends_new_one() {
        let mut root = json!({
            "servers": [
                {"name": "old", "command": "old.exe"},
                {"name": "keep", "command": "keep.exe"}
            ]
        });
        upsert_server_value(
            &mut root,
            "old",
            json!({"name": "old", "command": "new.exe"}),
        )
        .unwrap();
        upsert_server_value(
            &mut root,
            "new",
            json!({"name": "new", "command": "new.exe"}),
        )
        .unwrap();
        let servers = root["servers"].as_array().unwrap();
        assert_eq!(servers.len(), 3);
        assert_eq!(servers[0]["command"], "new.exe");
        assert_eq!(servers[2], json!({"name": "new", "command": "new.exe"}));
    }

    #[test]
    fn upsert_and_remove_work_with_mcp_servers_object() {
        let mut root = json!({
            "mcpServers": {"old": {"command": "old.exe"}}
        });
        upsert_server_value(
            &mut root,
            "old",
            json!({"name": "old", "command": "new.exe"}),
        )
        .unwrap();
        upsert_server_value(
            &mut root,
            "new",
            json!({"name": "new", "command": "new.exe"}),
        )
        .unwrap();
        assert_eq!(root["mcpServers"]["old"]["command"], "new.exe");
        assert!(root["mcpServers"].get("new").is_some());
        assert!(remove_server_value(&mut root, "new").unwrap());
        assert!(!remove_server_value(&mut root, "new").unwrap());
        assert!(root["mcpServers"].get("new").is_none());
    }

    #[test]
    fn duplicate_name_across_shapes_is_rejected() {
        let mut root = json!({
            "servers": [{"name": "same"}],
            "mcpServers": {"same": {}}
        });
        assert!(upsert_server_value(&mut root, "same", json!({"name": "same"})).is_err());
    }

    #[test]
    fn mcp_servers_key_and_explicit_name_are_both_matched() {
        let mut root = json!({"mcpServers": {"key-name": {"name": "explicit"}}});
        upsert_server_value(
            &mut root,
            "explicit",
            json!({"name": "explicit", "command": "new.exe"}),
        )
        .unwrap();
        assert_eq!(root["mcpServers"]["key-name"]["command"], "new.exe");
        assert!(remove_server_value(&mut root, "explicit").unwrap());
        assert!(root["mcpServers"].as_object().unwrap().is_empty());
    }

    #[test]
    fn normalize_requires_name_and_boolean_enabled() {
        assert_eq!(normalize_server(json!({"name": "ok"})).unwrap().0, "ok");
        assert!(normalize_server(json!({"command": "x"})).is_err());
        assert!(normalize_server(json!({"name": "x", "enabled": "yes"})).is_err());
    }

    #[test]
    fn unnamed_servers_can_be_found_and_removed_by_generated_name() {
        let mut root = json!({"servers": [{"command": "a.exe"}, {"name": "named"}]});
        assert!(find_server_value(&root, "server-1").unwrap().is_some());
        assert!(remove_server_value(&mut root, "server-1").unwrap());
        assert_eq!(root["servers"].as_array().unwrap().len(), 1);
        assert_eq!(root["servers"][0]["name"], "named");
    }

    #[test]
    fn server_summaries_expose_oauth_without_tokens() {
        let root = json!({
            "servers": [{
                "name": "remote",
                "url": "https://example.com/mcp",
                "oauth": {"token_url": "https://example.com/token", "access_token": "secret"}
            }]
        });
        let value = server_summary(&root["servers"][0], Some(1));
        assert_eq!(value["oauth"], true);
        assert_eq!(value["oauth_authorized"], true);
        assert!(value.get("token_url").is_none());
        assert!(value.get("access_token").is_none());
    }

    #[test]
    fn import_normalizes_wrapped_export_and_rejects_unknown_root() {
        let wrapped = json!({
            "ok": true,
            "path": "mcp.json",
            "config": {"servers": [{"name": "probe", "command": "probe.exe"}]}
        });
        let root = normalize_import_root(wrapped).unwrap();
        assert_eq!(root["servers"][0]["name"], "probe");

        assert!(normalize_import_root(json!({"servers": "bad"})).is_err());
        assert!(normalize_import_root(json!({"ok": true})).is_err());
    }

    #[test]
    fn persisted_config_path_roundtrips_and_clears() {
        let dir =
            std::env::temp_dir().join(format!("dimworld-mcp-pointer-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let config = dir.join("mcp.json");
        fs::write(&config, r#"{"servers":[]}"#).unwrap();

        assert!(load_persisted_mcp_config(&dir).is_none());
        save_persisted_mcp_config(&dir, Some(&config)).unwrap();
        assert_eq!(load_persisted_mcp_config(&dir), Some(config.clone()));
        assert!(pointer_path(&dir).is_file());

        save_persisted_mcp_config(&dir, None).unwrap();
        assert!(load_persisted_mcp_config(&dir).is_none());
        assert!(!pointer_path(&dir).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn persisted_pointer_ignores_missing_or_relative_config() {
        let dir = std::env::temp_dir().join(format!(
            "dimworld-mcp-pointer-missing-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("missing.json");
        save_persisted_mcp_config(&dir, Some(&missing)).unwrap();
        assert!(load_persisted_mcp_config(&dir).is_none());

        fs::write(pointer_path(&dir), r#"{"path":"relative/mcp.json"}"#).unwrap();
        assert!(load_persisted_mcp_config(&dir).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn oauth_candidates_only_take_expired_refreshable_enabled_servers() {
        let root = json!({
            "servers": [
                {
                    "name": "expired",
                    "enabled": true,
                    "oauth": {
                        "token_url": "http://127.0.0.1/token",
                        "client_id": "cid",
                        "access_token": "old",
                        "refresh_token": "r1",
                        "expires_at_ms": 1
                    }
                },
                {
                    "name": "fresh",
                    "oauth": {
                        "token_url": "http://127.0.0.1/token",
                        "client_id": "cid",
                        "access_token": "new",
                        "refresh_token": "r2"
                    }
                },
                {
                    "name": "disabled",
                    "enabled": false,
                    "oauth": {
                        "token_url": "http://127.0.0.1/token",
                        "client_id": "cid",
                        "access_token": "old",
                        "refresh_token": "r3",
                        "expires_at_ms": 1
                    }
                }
            ]
        });
        let all = oauth_candidates(&root, None).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].0, "expired");
        assert_eq!(all[0].1.refresh_token, "r1");

        assert!(oauth_candidates(&root, Some("fresh")).unwrap().is_empty());
        assert_eq!(oauth_candidates(&root, Some("expired")).unwrap().len(), 1);
    }

    #[test]
    fn oauth_token_writeback_keeps_old_refresh_when_response_omits_it() {
        let mut oauth = json!({
            "access_token": "old",
            "refresh_token": "keep-me",
            "expires_at_ms": 1
        });
        apply_oauth_tokens(
            &mut oauth,
            &dimworld_agent::McpOAuthTokens {
                access_token: "new-access".into(),
                refresh_token: None,
                expires_at_ms: Some(1234),
            },
        );
        assert_eq!(oauth["access_token"], "new-access");
        assert_eq!(oauth["refresh_token"], "keep-me");
        assert_eq!(oauth["expires_at_ms"], 1234);

        apply_oauth_tokens(
            &mut oauth,
            &dimworld_agent::McpOAuthTokens {
                access_token: "rotated-access".into(),
                refresh_token: Some("rotated-refresh".into()),
                expires_at_ms: None,
            },
        );
        assert_eq!(oauth["access_token"], "rotated-access");
        assert_eq!(oauth["refresh_token"], "rotated-refresh");
        assert_eq!(oauth["expires_at_ms"], 1234);
    }
}
