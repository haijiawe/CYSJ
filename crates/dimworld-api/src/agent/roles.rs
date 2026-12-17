//! Agent 工作区级模型配置。
//!
//! 每个工作区（通用 Agent、设定师、导演等）都能保存模型、思路强度和活动上下文预算；
//! 没有单独保存时回落到进程级全局模型。配置只影响 Agent 运行，
//! 不改角色卡、演员模型或会话设置。

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{ApiError, ApiState};

const SETTINGS_FILE: &str = "agent-roles.json";
const MAX_MODEL_CHARS: usize = 200;
const MAX_CONTEXT_TOKENS: usize = 2_000_000;
const MIN_CONTEXT_TOKENS: usize = 1_024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct AgentRoleProfile {
    #[serde(default)]
    pub(crate) model: Option<String>,
    #[serde(default)]
    pub(crate) reasoning_effort: Option<String>,
    #[serde(default)]
    pub(crate) max_context: Option<usize>,
}

impl AgentRoleProfile {
    fn clean(mut self) -> Result<Self, ApiError> {
        self.model = self
            .model
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        if self
            .model
            .as_ref()
            .is_some_and(|value| value.chars().count() > MAX_MODEL_CHARS)
        {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("模型名最多 {MAX_MODEL_CHARS} 个字符"),
            ));
        }

        self.reasoning_effort = self
            .reasoning_effort
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| !value.is_empty());
        if let Some(effort) = self.reasoning_effort.as_deref()
            && !matches!(effort, "none" | "low" | "medium" | "high" | "xhigh" | "max")
        {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "思路强度只能是 none / low / medium / high / xhigh / max",
            ));
        }

        self.max_context = self.max_context.and_then(|value| {
            (value > 0).then_some(value.clamp(MIN_CONTEXT_TOKENS, MAX_CONTEXT_TOKENS))
        });
        Ok(self)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct AgentRoleSettings {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    roles: BTreeMap<String, AgentRoleProfile>,
}

#[derive(Debug, Serialize)]
struct AgentRoleView {
    id: String,
    name: String,
    global: bool,
    model: Option<String>,
    reasoning_effort: Option<String>,
    max_context: Option<usize>,
    effective_model: String,
    source: String,
}

fn settings_path(state: &ApiState) -> PathBuf {
    state.engine.store.root().join(SETTINGS_FILE)
}

fn load_settings(state: &ApiState) -> Result<AgentRoleSettings, ApiError> {
    let path = settings_path(state);
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(AgentRoleSettings {
                version: 1,
                roles: BTreeMap::new(),
            });
        }
        Err(err) => {
            return Err(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("读取 Agent 角色设置失败：{err}"),
            ));
        }
    };
    let mut settings: AgentRoleSettings = serde_json::from_str(&raw).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Agent 角色设置不是合法 JSON（{}）：{err}", path.display()),
        )
    })?;
    if settings.version == 0 {
        settings.version = 1;
    }
    Ok(settings)
}

fn save_settings(state: &ApiState, settings: &AgentRoleSettings) -> Result<(), ApiError> {
    let path = settings_path(state);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("创建 Agent 设置目录失败：{err}"),
            )
        })?;
    }
    let bytes = serde_json::to_vec_pretty(settings).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("序列化 Agent 角色设置失败：{err}"),
        )
    })?;
    fs::write(&path, bytes).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入 Agent 角色设置失败（{}）：{err}", path.display()),
        )
    })
}

fn role_id(raw: &str) -> Result<String, ApiError> {
    let id = raw.trim().to_ascii_lowercase();
    if id.is_empty()
        || id.len() > 40
        || !id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "角色 id 不合法"));
    }
    Ok(id)
}

fn role_name(id: &str) -> String {
    match id {
        "agent" => "通用 Agent".to_string(),
        "creator" => "设定师".to_string(),
        "director" => "导演".to_string(),
        "watch" => "项目值守".to_string(),
        "event" => "事件 Agent".to_string(),
        "team" => "多 Agent 会诊".to_string(),
        other => other.to_string(),
    }
}

const BUILTIN_ROLE_IDS: &[&str] = &["agent", "creator", "director", "watch", "event", "team"];

fn role_view(
    state: &ApiState,
    id: &str,
    profile: Option<&AgentRoleProfile>,
    global: bool,
) -> AgentRoleView {
    let effective_model = profile
        .and_then(|profile| profile.model.clone())
        .unwrap_or_else(|| {
            if id == "director" {
                crate::ensemble::actor_model()
            } else {
                state.engine.config.model.clone()
            }
        });
    let source = if profile.and_then(|profile| profile.model.as_ref()).is_some() {
        "role".to_string()
    } else if global {
        "global".to_string()
    } else {
        "fallback".to_string()
    };
    AgentRoleView {
        id: id.to_string(),
        name: role_name(id),
        // 现在每个工作区都能保存模型覆盖；global 仅表示“没有覆盖时回落到全局”。
        global: false,
        model: profile.and_then(|profile| profile.model.clone()),
        reasoning_effort: profile.and_then(|profile| profile.reasoning_effort.clone()),
        max_context: profile.and_then(|profile| profile.max_context),
        effective_model,
        source,
    }
}

fn role_payload(state: &ApiState, settings: &AgentRoleSettings) -> Value {
    let mut roles = Vec::new();
    // 通用 Agent 也允许保存一次运行用的模型覆盖；没有保存时回落到进程级全局模型。
    for id in BUILTIN_ROLE_IDS {
        roles.push(role_view(
            state,
            id,
            settings.roles.get(*id),
            *id == "agent",
        ));
    }
    for id in settings.roles.keys() {
        if !BUILTIN_ROLE_IDS.contains(&id.as_str()) {
            roles.push(role_view(state, id, settings.roles.get(id), false));
        }
    }
    json!({
        "global": {
            "model": state.engine.config.model,
            "max_context": Value::Null,
        },
        "roles": roles,
    })
}

/// 读取工作区级配置；任何 id 没有保存过时返回默认值，由调用方回退到全局模型。
pub(crate) fn resolve_agent_role_profile(
    state: &ApiState,
    role: Option<&str>,
) -> Result<AgentRoleProfile, ApiError> {
    let Some(role) = role.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(AgentRoleProfile::default());
    };
    let id = role_id(role)?;
    let settings = load_settings(state)?;
    Ok(settings.roles.get(&id).cloned().unwrap_or_default())
}

pub(crate) async fn list_roles(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<Value>, ApiError> {
    let settings = load_settings(&state)?;
    Ok(Json(role_payload(&state, &settings)))
}

pub(crate) async fn save_role(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<AgentRoleProfile>,
) -> Result<Json<Value>, ApiError> {
    let id = role_id(&id)?;
    let profile = body.clean()?;
    let mut settings = load_settings(&state)?;
    settings.version = 1;
    settings.roles.insert(id.clone(), profile);
    save_settings(&state, &settings)?;
    let settings = load_settings(&state)?;
    Ok(Json(role_payload(&state, &settings)))
}

#[cfg(test)]
mod tests {
    use super::{AgentRoleProfile, role_id};

    #[test]
    fn role_profile_normalizes_empty_values() {
        let profile = AgentRoleProfile {
            model: Some("  ".into()),
            reasoning_effort: Some(" HIGH ".into()),
            max_context: Some(0),
        }
        .clean()
        .expect("valid profile");
        assert_eq!(profile.model, None);
        assert_eq!(profile.reasoning_effort.as_deref(), Some("high"));
        assert_eq!(profile.max_context, None);
    }

    #[test]
    fn role_profile_rejects_unknown_effort() {
        let err = AgentRoleProfile {
            reasoning_effort: Some("ultra".into()),
            ..AgentRoleProfile::default()
        }
        .clean()
        .expect_err("unknown effort");
        assert!(err.message().contains("思路强度"));
    }

    #[test]
    fn role_id_rejects_path_like_values() {
        assert!(role_id("../creator").is_err());
        assert_eq!(role_id("creator").unwrap(), "creator");
    }

    #[test]
    fn role_name_keeps_builtin_agent_labels() {
        assert_eq!(super::role_name("director"), "导演");
        assert_eq!(super::role_name("watch"), "项目值守");
        assert_eq!(super::role_name("event"), "事件 Agent");
        assert_eq!(super::role_name("team"), "多 Agent 会诊");
    }
}
