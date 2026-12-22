//! 事件订阅 Agent。
//!
//! 这是“常驻 Agent”的最小真实形态：用户保存一条订阅，聊天完成后由服务端
//! 事件触发一次 Agent run，用的是同一套角色模型/思考强度配置和 run 轨迹。
//! 它不是后台常驻进程，也不执行任意第三方代码；生命周期由事件驱动。

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{ApiError, ApiState};

use super::{
    AgentToolProfile, RunAgentRequest, agent_run_store, drive_run, prepare_run, save_agent_run,
};

const EVENT_FILE: &str = "agent-events.json";
const MAX_EVENTS: usize = 32;
const MAX_GOAL_CHARS: usize = 4_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct EventAgent {
    pub id: String,
    pub label: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 目前支持 chat.done / chat.user。
    pub event: String,
    /// 触发时执行的 goal 模板，支持 {{text}} {{chat_id}} {{actor_id}} {{user_input}}。
    pub goal: String,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub system: Option<String>,
    #[serde(default)]
    pub chat_id: Option<String>,
    #[serde(default)]
    pub actor_id: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default)]
pub(crate) struct EventContext {
    pub text: String,
    pub user_input: String,
    pub chat_id: String,
    pub actor_id: String,
}

fn events_path(state: &ApiState) -> PathBuf {
    state.engine.store.root().join(EVENT_FILE)
}

fn load_events(state: &ApiState) -> Vec<EventAgent> {
    let raw = match fs::read_to_string(events_path(state)) {
        Ok(raw) => raw,
        Err(_) => return Vec::new(),
    };
    let mut events: Vec<EventAgent> = serde_json::from_str(&raw).unwrap_or_default();
    events.truncate(MAX_EVENTS);
    events
}

fn clean_event(mut event: EventAgent) -> Result<EventAgent, ApiError> {
    event.id = event.id.trim().to_string();
    event.label = event.label.trim().to_string();
    event.event = event.event.trim().to_ascii_lowercase();
    event.goal = event.goal.trim().to_string();
    if event.id.is_empty()
        || !event
            .id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "事件 Agent id 只能包含字母、数字、- 和 _",
        ));
    }
    if !matches!(event.event.as_str(), "chat.done" | "chat.user") {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "事件类型目前只支持 chat.done / chat.user",
        ));
    }
    if event.goal.is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "事件 Agent goal 不能为空",
        ));
    }
    if event.goal.chars().count() > MAX_GOAL_CHARS {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            format!("事件 Agent goal 最多 {MAX_GOAL_CHARS} 字"),
        ));
    }
    if event.label.is_empty() {
        event.label = event.id.clone();
    }
    Ok(event)
}

pub async fn list_events(State(state): State<Arc<ApiState>>) -> Json<Value> {
    Json(json!({ "events": load_events(&state) }))
}

pub async fn save_events(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<Vec<EventAgent>>,
) -> Result<Json<Value>, ApiError> {
    if body.len() > MAX_EVENTS {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            format!("事件 Agent 最多 {MAX_EVENTS} 条"),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    let mut events = Vec::with_capacity(body.len());
    for event in body {
        let event = clean_event(event)?;
        if !seen.insert(event.id.clone()) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("事件 Agent id 重复：{}", event.id),
            ));
        }
        events.push(event);
    }
    let path = events_path(&state);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("创建事件 Agent 目录失败：{err}"),
            )
        })?;
    }
    let raw = serde_json::to_vec_pretty(&events).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("序列化事件 Agent 失败：{err}"),
        )
    })?;
    fs::write(&path, raw).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入事件 Agent 失败：{err}"),
        )
    })?;
    Ok(Json(json!({ "events": events })))
}

fn render_goal(template: &str, context: &EventContext) -> String {
    template
        .replace("{{text}}", &context.text)
        .replace("{{user_input}}", &context.user_input)
        .replace("{{chat_id}}", &context.chat_id)
        .replace("{{actor_id}}", &context.actor_id)
}

/// 聊天完成后调用。只负责把命中的订阅排进后台，不阻塞当前 SSE。
pub(crate) fn spawn_event_agents(state: Arc<ApiState>, event_name: &str, context: EventContext) {
    let events = load_events(&state);
    for event in events
        .into_iter()
        .filter(|event| event.enabled && event.event.eq_ignore_ascii_case(event_name))
    {
        let state = Arc::clone(&state);
        let context = context.clone();
        tokio::spawn(async move {
            if let Err(err) = run_event_agent(&state, event, context).await {
                tracing::warn!(error = %err.message, "事件 Agent 执行失败");
            }
        });
    }
}

async fn run_event_agent(
    state: &Arc<ApiState>,
    event: EventAgent,
    context: EventContext,
) -> Result<(), ApiError> {
    let goal = render_goal(&event.goal, &context);
    if goal.trim().is_empty() {
        return Ok(());
    }
    // 和 /api/agent/run 的 goal 上限保持一致，避免长回复把事件 Agent 卡在 400。
    let goal: String = goal.chars().take(8_000).collect();
    let request = RunAgentRequest {
        goal,
        system: event.system.clone(),
        allow_write: Some(false),
        max_steps: Some(6),
        max_tool_calls: Some(8),
        max_output_tokens: None,
        allow_network: Some(false),
        allow_process: Some(false),
        allow_filesystem: Some(false),
        auto_repair: Some(false),
        max_repair_attempts: None,
        denied_tools: Vec::new(),
        profile: Some(AgentToolProfile::All),
        history: Vec::new(),
        attachments: Vec::new(),
        actor_id: event
            .actor_id
            .clone()
            .or_else(|| Some(context.actor_id.clone())),
        chat_id: event
            .chat_id
            .clone()
            .or_else(|| Some(context.chat_id.clone())),
        // 订阅里显式指定角色就沿用它；没写或留空时使用内置「事件 Agent」工作区配置。
        role: event
            .role
            .clone()
            .map(|role| role.trim().to_string())
            .filter(|role| !role.is_empty())
            .or_else(|| Some("event".into())),
    };
    let prepared = prepare_run(state, request, false).await?;
    let super::PreparedAgentRun {
        runtime,
        request,
        run_id,
        quota,
        _slot,
        ..
    } = prepared;
    let _guard = super::register_agent_cancellation(state, &run_id, {
        // 与前台 run 共用取消注册表；事件 Agent 没有前端取消入口，但保留
        // 一个可被进程内统一取消的令牌。
        dimworld_agent::AgentCancellation::new()
    });
    let run_store = agent_run_store(state);
    let run = match drive_run(runtime, request, run_store.clone()).await {
        Ok(run) => run,
        Err(err) => {
            quota.settle_agent().await;
            return Err(err);
        }
    };
    save_agent_run(&run_store, &run).await;
    quota.record_actual(run.usage.total());
    quota.settle_agent().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event() -> EventAgent {
        EventAgent {
            id: "summary".into(),
            label: "总结".into(),
            enabled: true,
            event: "chat.done".into(),
            goal: "总结这段：{{text}}".into(),
            role: None,
            system: None,
            chat_id: None,
            actor_id: None,
        }
    }

    #[test]
    fn goal_template_replaces_event_context() {
        let context = EventContext {
            text: "门外有人".into(),
            user_input: "谁".into(),
            chat_id: "chat-1".into(),
            actor_id: "lyra".into(),
        };
        assert_eq!(
            render_goal(
                "{{actor_id}}/{{chat_id}}: {{user_input}} -> {{text}}",
                &context
            ),
            "lyra/chat-1: 谁 -> 门外有人"
        );
    }

    #[test]
    fn clean_event_rejects_unknown_event_and_empty_goal() {
        let mut unknown = event();
        unknown.event = "chat.unknown".into();
        assert!(clean_event(unknown).is_err());
        let mut empty = event();
        empty.goal = "  ".into();
        assert!(clean_event(empty).is_err());
        let cleaned = clean_event(event()).expect("合法订阅");
        assert_eq!(cleaned.event, "chat.done");
    }
}
