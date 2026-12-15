//! 通用 Agent HTTP 入口与内置工具。
//!
//! 工具暴露角色扮演域数据读写、受控记忆、纯函数、已配置的媒体能力，以及
//! 显式授权后才可用的联网搜索、网页读取、工作区文件和命令工具。
//! 真正的权限边界由 `dimworld-agent` 的 `ToolPermission` + `AgentPolicy` 控制。

use std::sync::Arc;

use crate::agent_general::Workspace;
use async_trait::async_trait;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use dimworld_agent::context::ContextError;
use dimworld_agent::{
    AgentHistoryMessage, AgentRun, AgentToolProfile, FileAgentRunStore, Hooks, RunStoreError, Tool,
    ToolCapability, ToolContext, ToolError, ToolPermission, ToolSpec,
};
use dimworld_contract::OkResponse;
use dimworld_services::{
    ImageEditRequest, ImageRequest, OcrRequest, TranscriptionRequest, TtsRequest,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::agent_approval::DecideApprovalError;
use crate::{ApiError, ApiState};

pub(crate) mod attachments;
pub(crate) mod board;
pub(crate) mod events;
pub(crate) mod providers;
pub(crate) mod roles;
pub(crate) mod watch;
pub(crate) use events::{EventContext, list_events, save_events, spawn_event_agents};
pub use providers::ProviderRegistry;
pub(crate) use roles::{AgentRoleProfile, list_roles, resolve_agent_role_profile, save_role};
pub use watch::{WatchService, spawn_watch_worker};

mod context;
mod goal;
mod mcp;
mod runner;
mod team;
mod tools;

pub use context::*;
pub use goal::*;
pub use mcp::*;
pub use runner::*;
pub use team::*;
use tools::*;

#[derive(Debug, Deserialize)]
pub struct RunAgentRequest {
    pub goal: String,
    #[serde(default)]
    pub system: Option<String>,
    #[serde(default)]
    pub allow_write: Option<bool>,
    #[serde(default)]
    pub max_steps: Option<usize>,
    #[serde(default)]
    pub max_tool_calls: Option<usize>,
    /// 单步模型输出预算。推理型模型会把一部分预算用在 reasoning 上；
    /// 默认 900 对普通 JSON 决策够用，项目值守等长上下文任务可显式放宽。
    #[serde(default)]
    pub max_output_tokens: Option<u32>,
    #[serde(default)]
    pub allow_network: Option<bool>,
    #[serde(default)]
    pub allow_process: Option<bool>,
    #[serde(default)]
    pub allow_filesystem: Option<bool>,
    #[serde(default)]
    pub auto_repair: Option<bool>,
    #[serde(default)]
    pub max_repair_attempts: Option<usize>,
    #[serde(default)]
    pub denied_tools: Vec<String>,
    #[serde(default)]
    pub profile: Option<AgentToolProfile>,
    #[serde(default)]
    pub history: Vec<AgentHistoryMessage>,
    #[serde(default)]
    pub actor_id: Option<String>,
    #[serde(default)]
    pub chat_id: Option<String>,
    /// 工作区角色 id。`agent` 或空值使用全局模型；`creator` 读取角色级设置。
    #[serde(default)]
    pub role: Option<String>,
    /// 输入框里带上的附件 id；服务端按 id 反查真实路径后写进 system。
    #[serde(default)]
    pub attachments: Vec<attachments::AttachmentRefInput>,
}

#[derive(Debug, Deserialize)]
pub struct ForkAgentRunRequest {
    /// 从哪个 checkpoint 分叉；空表示最新。分支只落在 checkpoint 上。
    #[serde(default)]
    pub at_seq: Option<u64>,
}

/// 一段对话里的全部执行线。正常只有一条；分叉过会有多条，按开始时间倒序。
pub async fn get_session(
    State(state): State<Arc<ApiState>>,
    Path(session_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let store = agent_run_store(&state);
    let wanted = session_id.clone();
    let runs = tokio::task::spawn_blocking(move || store.runs_in_session(&wanted, 50))
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("读取会话轨迹失败: {err}"),
            )
        })?
        .map_err(run_store_error)?;
    if runs.is_empty() {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "会话不存在"));
    }
    let runs: Vec<Value> = runs
        .into_iter()
        .map(|run| {
            json!({
                "run_id": run.id,
                "session_id": run.session().to_string(),
                "goal": run.goal,
                "status": run.status,
                "steps": run.steps.len(),
                "tool_calls": run.tool_calls,
                "started_at_ms": run.started_at_ms,
                "finished_at_ms": run.finished_at_ms,
                "answer": run.answer.map(|answer| clip_text(&answer, 400)),
            })
        })
        .collect();
    Ok(Json(json!({
        "session_id": session_id,
        "count": runs.len(),
        "runs": runs,
    })))
}

pub async fn list_runs(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<ListRunsQuery>,
) -> Result<Json<Value>, ApiError> {
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let offset = query.offset.unwrap_or(0);
    let store = agent_run_store(&state);
    let (runs, total) = tokio::task::spawn_blocking(move || {
        let runs = store.list_page(limit, offset)?;
        let total = store.count()?;
        Ok::<_, RunStoreError>((runs, total))
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取运行轨迹失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    Ok(Json(json!({
        "count": runs.len(),
        "total": total,
        "limit": limit,
        "offset": offset,
        "runs": runs,
    })))
}

#[derive(Debug, Deserialize)]
pub struct SearchRunsQuery {
    pub q: String,
    #[serde(default)]
    pub limit: Option<usize>,
}

/// 跨运行检索：目标、答复、每步的思考/动作/观察/错误。
pub async fn search_runs(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<SearchRunsQuery>,
) -> Result<Json<Value>, ApiError> {
    let needle = query.q.trim().to_string();
    if needle.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "q 不能为空"));
    }
    let limit = query.limit.unwrap_or(20).clamp(1, 50);
    let store = agent_run_store(&state);
    let hits = tokio::task::spawn_blocking(move || store.search(&needle, limit))
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("检索运行轨迹失败: {err}"),
            )
        })?
        .map_err(run_store_error)?;
    Ok(Json(json!({
        "query": query.q,
        "count": hits.len(),
        "hits": hits,
    })))
}

/// 子代理家谱：从根 run 沿日志里的 sibling 目录递归，返回每个 child 的
/// 名字、父子关系、状态和步数。同一条谱系只出现一次。
pub async fn subagent_tree(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let store = agent_run_store(&state);
    let root = id.clone();
    let nodes = tokio::task::spawn_blocking(move || {
        let mut nodes = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut queue = std::collections::VecDeque::new();
        let mut root_exists = false;
        queue.push_back((root.clone(), None::<String>, None::<String>, None::<String>));
        while let Some((run_id, parent, name, label)) = queue.pop_front() {
            if !seen.insert(run_id.clone()) {
                continue;
            }
            let run = store.get(&run_id)?;
            if parent.is_none() {
                root_exists = run.is_some();
            }
            nodes.push(json!({
                "run_id": run_id.clone(),
                "session_id": run.as_ref().map(|run| run.session().to_string()),
                "parent_run_id": parent,
                "name": name,
                "label": label,
                "status": run.as_ref().map(|run| run.status),
                "goal": run.as_ref().map(|run| run.goal.clone()),
                "steps": run.as_ref().map(|run| run.steps.len()),
                "tool_calls": run.as_ref().map(|run| run.tool_calls),
            }));
            let journal = store.journal_for(&run_id)?;
            for entry in journal.subagent_catalog()? {
                queue.push_back((
                    entry.child_run_id,
                    Some(run_id.clone()),
                    Some(entry.name),
                    entry.label,
                ));
            }
        }
        Ok::<_, RunStoreError>((root_exists, nodes))
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取子代理家谱失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    let (root_exists, nodes) = nodes;
    if !root_exists {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "运行不存在"));
    }
    Ok(Json(json!({
        "root": id,
        "count": nodes.len(),
        "nodes": nodes,
    })))
}

pub async fn delete_run(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    if state
        .agent_cancellations
        .lock()
        .map_err(|_| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "取消注册表不可用"))?
        .contains_key(&id)
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "该运行仍在进行中，先取消再删除",
        ));
    }
    let store = agent_run_store(&state);
    let deleted = tokio::task::spawn_blocking(move || store.delete(&id))
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("删除运行轨迹失败: {err}"),
            )
        })?
        .map_err(run_store_error)?;
    if !deleted {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "agent run 不存在"));
    }
    Ok(Json(OkResponse::default()))
}

pub async fn get_run(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<AgentRun>, ApiError> {
    let store = agent_run_store(&state);
    let run = tokio::task::spawn_blocking(move || store.get(&id))
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("读取运行轨迹失败: {err}"),
            )
        })?
        .map_err(run_store_error)?;
    match run {
        Some(run) => Ok(Json(run)),
        None => Err(ApiError::new(StatusCode::NOT_FOUND, "agent run 不存在")),
    }
}

/// 从已有运行的分叉点复制一条新的 running 轨迹。新 run 还没真正跑，
/// 客户端可以随后调用 `/resume` 从这里继续，或只在分支上做只读对比。
pub async fn fork_run(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<ForkAgentRunRequest>,
) -> Result<Json<AgentRun>, ApiError> {
    let store = agent_run_store(&state);
    let new_id = uuid::Uuid::new_v4().to_string();
    let at_seq = body.at_seq;
    let forked = tokio::task::spawn_blocking(move || store.fork(&id, &new_id, at_seq))
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("分叉运行轨迹失败: {err}"),
            )
        })?
        .map_err(run_store_error)?;
    Ok(Json(forked))
}

/// 当前进程装配的 Agent 钩子。只返回名字和相位，不含参数与闭包。
pub async fn get_agent_hooks(State(state): State<Arc<ApiState>>) -> Json<serde_json::Value> {
    let hooks = state
        .agent_hooks
        .read()
        .map(|hooks| hooks.clone())
        .unwrap_or_else(|_| Hooks::none());
    Json(json!({
        "count": hooks.len(),
        "names": hooks.names(),
        "phases": dimworld_agent::HOOK_PHASES,
        "kinds": dimworld_agent::HOOK_KINDS,
    }))
}

/// 列出这条运行的钩子审计。只返回相位、钩子名和结果，不含改写前后正文。
pub async fn list_hooks(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Vec<dimworld_agent::HookAudit>>, ApiError> {
    let store = agent_run_store(&state);
    let audits = tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&id)?;
        journal.hook_audits()
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取钩子审计失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    Ok(Json(audits))
}

fn run_store_error(err: RunStoreError) -> ApiError {
    let status = match err {
        RunStoreError::InvalidId(_) => StatusCode::BAD_REQUEST,
        RunStoreError::AlreadyExists(_) => StatusCode::CONFLICT,
        RunStoreError::NoCheckpoint(_) => StatusCode::NOT_FOUND,
        RunStoreError::Context(ContextError::Overlap { .. }) => StatusCode::CONFLICT,
        RunStoreError::Context(_) => StatusCode::BAD_REQUEST,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    ApiError::new(status, err.to_string())
}

pub async fn cancel_run(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let cancellation = state
        .agent_cancellations
        .lock()
        .map_err(|_| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "取消注册表不可用"))?
        .get(&id)
        .cloned();
    let Some(cancellation) = cancellation else {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "该运行不在当前进程中，无法取消；请等进程重启后恢复或忽略",
        ));
    };
    cancellation.cancel();
    let store = agent_run_store(&state);
    let run_id = id.clone();
    let _ = tokio::task::spawn_blocking(move || store.get(&run_id)).await;
    Ok(Json(json!({"id": id, "cancelled": true})))
}

#[derive(Debug, Deserialize)]
pub struct SteerRunRequest {
    pub text: String,
}

/// 运行中插话：把一条新消息塞进正在跑的那一轮，运行层下一步就会看见。
/// 和排队不同，这是改当前这一轮的方向，不是等它结束再开一轮。
pub async fn steer_run(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<SteerRunRequest>,
) -> Result<Json<Value>, ApiError> {
    let text = body.text.trim();
    if text.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "插话内容不能为空"));
    }
    if text.chars().count() > 4000 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "插话最多 4000 字，长内容请等这一轮结束后再发",
        ));
    }
    let steer = state
        .agent_steers
        .lock()
        .map_err(|_| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "插话注册表不可用"))?
        .get(&id)
        .cloned();
    let Some(steer) = steer else {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "这一轮已经结束了，插话没送进去；想继续就发一条新的",
        ));
    };
    // 先落日志再进内存队列：进程在下一步之前崩溃，恢复时还能把这条插话补投。
    let store = agent_run_store(&state);
    let run_id = id.clone();
    let text = text.to_string();
    let persisted = text.clone();
    tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&run_id)?;
        journal.append_steer(&run_id, &persisted)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("插话落盘失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    let pending = steer.push(text);
    Ok(Json(json!({"id": id, "steered": true, "pending": pending})))
}

fn agent_run_store(state: &ApiState) -> FileAgentRunStore {
    FileAgentRunStore::new(state.engine.store.root().join("agent_runs"))
}

fn clip_text(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let clipped: String = text.chars().take(max_chars).collect();
    format!("{clipped}…")
}

mod env;
pub(crate) mod jobs;
mod media;
pub(crate) use media::*;

fn agent_config_error(err: dimworld_agent::AgentError) -> ApiError {
    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string())
}

fn is_builtin_tool(name: &str) -> bool {
    matches!(
        name,
        "chat.search"
            | "memory.search"
            | "memory.write"
            | "dice.roll"
            | "observation.read"
            | "worldbook.read"
            | "character.read"
            | "scene.read"
            | "scene.update"
            | "summary.create"
            | "worldbook.patch"
            | "character.patch"
            | "story.check"
            | "rag.search"
            | "memory.consolidate"
            | "chapter.read"
            | "chapter.patch"
            | "outline.patch"
            | "image.generate"
            | "image.edit"
            | "tts.speak"
            | "translate"
            | "asr.transcribe"
            | "ocr.extract"
            | "browser.open"
            | "browser.snapshot"
            | "browser.click"
            | "browser.type"
            | "browser.scroll"
            | "browser.screenshot"
            | "browser.close"
            | "web.search"
            | "web.fetch"
            | "file.list"
            | "file.read"
            | "file.write"
            | "file.edit"
            | "file.glob"
            | "file.grep"
            | "file.delete"
            | "file.move"
            | "file.patch"
            | "file.rollback"
            | "code.search"
            | "code.index"
            | "code.diagnostics"
            | "test.run"
            | "git.status"
            | "git.diff"
            | "git.log"
            | "shell.run"
            | "context.search"
            | "context.restore"
    )
}

#[derive(Debug, Deserialize)]
pub struct ApprovalDecision {
    pub approve: bool,
}

pub async fn list_approvals(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let approvals = state.agent_approvals.list(&id);
    Ok(Json(
        json!({"run_id": id, "count": approvals.len(), "approvals": approvals}),
    ))
}

pub async fn decide_approval(
    State(state): State<Arc<ApiState>>,
    Path((run_id, approval_id)): Path<(String, String)>,
    Json(body): Json<ApprovalDecision>,
) -> Result<Json<Value>, ApiError> {
    match state
        .agent_approvals
        .decide(&run_id, &approval_id, body.approve)
    {
        Ok(approval) => Ok(Json(json!({
            "run_id": approval.run_id,
            "approval_id": approval.approval_id,
            "approve": body.approve,
        }))),
        Err(err) => {
            let (status, message) = match err {
                DecideApprovalError::NotFound => {
                    (StatusCode::NOT_FOUND, "审批请求不存在或已经结束")
                }
                DecideApprovalError::RunMismatch => {
                    (StatusCode::CONFLICT, "审批请求不属于这个 run")
                }
                DecideApprovalError::AlreadyDecided => (StatusCode::CONFLICT, "审批请求已经处理过"),
                DecideApprovalError::RunGone => {
                    (StatusCode::CONFLICT, "运行已经结束，审批没有再送达")
                }
                DecideApprovalError::Unavailable => {
                    (StatusCode::INTERNAL_SERVER_ERROR, "审批信箱不可用")
                }
            };
            Err(ApiError::new(status, message))
        }
    }
}

#[cfg(test)]
mod tests;
