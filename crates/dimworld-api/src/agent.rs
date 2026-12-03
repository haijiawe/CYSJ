//! 通用 Agent HTTP 入口与内置工具。
//!
//! 工具只暴露本地数据读取、受控记忆写入和纯函数能力；shell、浏览器、文件系统不在这里注册。
//! 真正的权限边界由 `dimworld-agent` 的 `ToolPermission` + `AgentPolicy` 控制。

use std::convert::Infallible;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::sse::{Event, KeepAlive, Sse};
use dimworld_agent::{
    AgentError, AgentEvent, AgentPolicy, AgentRun, AgentRunLimits, AgentRunRequest, AgentRuntime,
    FileAgentRunStore, JsonModelPlanner, RunStoreError, Tool, ToolContext, ToolError, ToolRegistry,
    ToolSpec,
};
use dimworld_domain::{MemoryKind, MemoryRecord, MemoryScope, MemorySource, MemoryVisibility};
use dimworld_store::Store;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::{ApiError, ApiState, QuotaReservation, reserve_token_quota_for};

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
    #[serde(default)]
    pub actor_id: Option<String>,
    #[serde(default)]
    pub chat_id: Option<String>,
}

pub async fn run(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<RunAgentRequest>,
) -> Result<Json<AgentRun>, ApiError> {
    let prepared = prepare_run(&state, body).await?;
    let PreparedAgentRun {
        runtime,
        request,
        quota,
    } = prepared;
    let mut quota = quota;
    let run_store = agent_run_store(&state);
    let run = match drive_run(runtime, request, run_store.clone()).await {
        Ok(run) => run,
        Err(err) => {
            quota.settle().await;
            return Err(err);
        }
    };
    save_agent_run(&run_store, &run).await;
    quota.record_actual(run.usage.total());
    quota.settle().await;
    Ok(Json(run))
}

/// SSE 版本：运行事件实时推送，结束后仍落盘并按实际 usage 结算。
pub async fn run_stream(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<RunAgentRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let prepared = prepare_run(&state, body).await?;
    let run_store = agent_run_store(&state);
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    tokio::spawn(async move {
        let PreparedAgentRun {
            runtime,
            request,
            quota,
        } = prepared;
        let (event_tx, mut event_rx) = mpsc::unbounded_channel::<AgentEvent>();
        let runner =
            tokio::spawn(async move { runtime.run_with_events(request, Some(event_tx)).await });

        let mut client_gone = false;
        let mut finished_event = None;
        while let Some(event) = event_rx.recv().await {
            if let AgentEvent::Checkpoint { run } = &event {
                save_agent_run(&run_store, run).await;
                continue;
            }
            if client_gone {
                continue;
            }
            // finished 事件等落盘和结算完成后再发，客户端收到后立刻查轨迹也能查到。
            if matches!(&event, AgentEvent::Finished { .. }) {
                finished_event = Some(event);
                continue;
            }
            let data = serde_json::to_string(&event).unwrap_or_else(|_| "{}".into());
            if tx.send(Ok(Event::default().data(data))).await.is_err() {
                client_gone = true;
            }
        }

        let run = match runner.await {
            Ok(run) => run,
            Err(err) => {
                tracing::warn!(error = %err, "agent run 任务异常结束");
                let _ = tx
                    .send(Ok(Event::default().data(
                        json!({"type": "error", "message": format!("运行任务异常: {err}")})
                            .to_string(),
                    )))
                    .await;
                let mut quota = quota;
                quota.settle().await;
                return;
            }
        };

        save_agent_run(&run_store, &run).await;
        let mut quota = quota;
        quota.record_actual(run.usage.total());
        quota.settle().await;

        if !client_gone && let Some(event) = finished_event {
            let data = serde_json::to_string(&event).unwrap_or_else(|_| "{}".into());
            let _ = tx.send(Ok(Event::default().data(data))).await;
        }
    });
    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}

async fn save_agent_run(store: &FileAgentRunStore, run: &AgentRun) {
    let store = store.clone();
    let stored = run.clone();
    let run_id = run.id.clone();
    match tokio::task::spawn_blocking(move || store.save(&stored)).await {
        Ok(Ok(())) => {}
        Ok(Err(err)) => tracing::warn!(run_id = %run_id, error = %err, "agent run 落盘失败"),
        Err(err) => tracing::warn!(run_id = %run_id, error = %err, "agent run 落盘任务失败"),
    }
}

/// 非流式运行也消费内部事件，把每步 checkpoint 落盘。
async fn drive_run(
    runtime: AgentRuntime,
    request: AgentRunRequest,
    run_store: FileAgentRunStore,
) -> Result<AgentRun, ApiError> {
    let (event_tx, mut event_rx) = mpsc::unbounded_channel::<AgentEvent>();
    let runner =
        tokio::spawn(async move { runtime.run_with_events(request, Some(event_tx)).await });
    while let Some(event) = event_rx.recv().await {
        if let AgentEvent::Checkpoint { run } = event {
            save_agent_run(&run_store, &run).await;
        }
    }
    runner.await.map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Agent 运行任务异常: {err}"),
        )
    })
}

async fn drive_resume(
    runtime: AgentRuntime,
    request: AgentRunRequest,
    prior: AgentRun,
    run_store: FileAgentRunStore,
) -> Result<AgentRun, ApiError> {
    let (event_tx, mut event_rx) = mpsc::unbounded_channel::<AgentEvent>();
    let runner = tokio::spawn(async move {
        runtime
            .resume_with_events(request, prior, Some(event_tx))
            .await
    });
    while let Some(event) = event_rx.recv().await {
        if let AgentEvent::Checkpoint { run } = event {
            save_agent_run(&run_store, &run).await;
        }
    }
    runner
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Agent 恢复任务异常: {err}"),
            )
        })?
        .map_err(agent_resume_error)
}

struct PreparedAgentRun {
    runtime: AgentRuntime,
    request: AgentRunRequest,
    quota: QuotaReservation,
}

async fn prepare_run(
    state: &Arc<ApiState>,
    body: RunAgentRequest,
) -> Result<PreparedAgentRun, ApiError> {
    let goal = body.goal.trim();
    if goal.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "goal 不能为空"));
    }
    if goal.chars().count() > 8_000 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "goal 过长，最多 8000 字",
        ));
    }

    let max_steps = body.max_steps.unwrap_or(6).clamp(1, 12);
    let max_tool_calls = body.max_tool_calls.unwrap_or(6).clamp(0, 12);
    let policy = AgentPolicy {
        max_steps,
        max_tool_calls,
        max_parse_errors: 2,
        allow_write: body.allow_write.unwrap_or(false),
        allowed_tools: Vec::new(),
        denied_tools: Vec::new(),
        sandbox: Default::default(),
        timeout_ms: 120_000,
    };
    let estimated = 900u64.saturating_mul(max_steps as u64);
    let quota = reserve_token_quota_for(state, estimated).await?;

    let registry = build_registry(state)?;
    let planner = JsonModelPlanner::new(
        Arc::clone(&state.engine.model),
        state.engine.config.model.clone(),
    )
    .with_limits(900, 0.2);
    let runtime = AgentRuntime::new(Arc::new(planner), Arc::new(registry), policy);
    let system = body
        .system
        .filter(|value| !value.trim().is_empty())
        .map(|value| value.trim().to_string());
    Ok(PreparedAgentRun {
        runtime,
        request: AgentRunRequest {
            goal: goal.to_string(),
            system,
            actor_id: body.actor_id,
            chat_id: body.chat_id,
            run_id: None,
        },
        quota,
    })
}

#[derive(Debug, Deserialize)]
pub struct ListRunsQuery {
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub struct ResumeAgentRequest {
    #[serde(default)]
    pub system: Option<String>,
    #[serde(default)]
    pub allow_write: Option<bool>,
    #[serde(default)]
    pub max_steps: Option<usize>,
    #[serde(default)]
    pub max_tool_calls: Option<usize>,
    #[serde(default)]
    pub actor_id: Option<String>,
    #[serde(default)]
    pub chat_id: Option<String>,
}

struct PreparedResume {
    runtime: AgentRuntime,
    request: AgentRunRequest,
    prior: AgentRun,
    prior_usage: u64,
    quota: QuotaReservation,
}

/// 同一 run 的恢复只能有一个执行者。锁文件由操作系统在进程退出时释放，
/// 既挡住同进程的并发请求，也挡住另一个进程对同一轨迹的重复恢复。
async fn acquire_resume_lease(
    state: &Arc<ApiState>,
    id: &str,
) -> Result<dimworld_store::ChatGenerationLease, ApiError> {
    let lease_id = id.to_string();
    state
        .blocking(move |state| {
            state
                .engine
                .store
                .try_lock_generation("agent_resume", &lease_id, "run")
                .map_err(ApiError::from_store)
        })
        .await?
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                format!("agent run {id} 正在恢复，请等当前恢复完成后再试"),
            )
        })
}

async fn prepare_resume(
    state: &Arc<ApiState>,
    id: &str,
    body: ResumeAgentRequest,
) -> Result<PreparedResume, ApiError> {
    let run_store = agent_run_store(state);
    let load_store = run_store.clone();
    let run_id = id.to_string();
    let mut prior = tokio::task::spawn_blocking(move || load_store.get(&run_id))
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("读取运行轨迹失败: {err}"),
            )
        })?
        .map_err(run_store_error)?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "agent run 不存在"))?;
    if !prior.status.is_running() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            format!("轨迹状态是 {:?}，只有 running 轨迹可以恢复", prior.status),
        ));
    }

    let prior_limits = prior.limits.unwrap_or(AgentRunLimits {
        max_steps: 6,
        max_tool_calls: 6,
        allow_write: false,
        allow_network: false,
        allow_process: false,
        allow_filesystem: false,
    });
    let max_steps = body
        .max_steps
        .unwrap_or(prior_limits.max_steps)
        .clamp(1, 12);
    let max_tool_calls = body
        .max_tool_calls
        .unwrap_or(prior_limits.max_tool_calls)
        .clamp(0, 12);
    if prior.steps.len() >= max_steps {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            format!(
                "已执行 {} 步，没有剩余步数；可显式传更大的 max_steps 再恢复",
                prior.steps.len()
            ),
        ));
    }
    let remaining_steps = max_steps - prior.steps.len();
    let estimated = 900u64.saturating_mul(remaining_steps as u64);
    let prior_usage = prior.usage.total();
    let allow_write = body.allow_write.unwrap_or(prior_limits.allow_write);
    // 恢复运行时以轨迹里的 limits 为准；这里把本次请求覆盖后的预算写回快照，
    // 否则 runtime 会继续沿用旧 max_steps / max_tool_calls，API 的覆盖参数就失效了。
    prior.limits = Some(AgentRunLimits {
        max_steps,
        max_tool_calls,
        allow_write,
        allow_network: false,
        allow_process: false,
        allow_filesystem: false,
    });
    let mut quota = reserve_token_quota_for(state, estimated).await?;

    let policy = AgentPolicy {
        max_steps,
        max_tool_calls,
        max_parse_errors: 2,
        allow_write,
        allowed_tools: Vec::new(),
        denied_tools: Vec::new(),
        sandbox: Default::default(),
        timeout_ms: 120_000,
    };
    let registry = match build_registry(state) {
        Ok(registry) => registry,
        Err(err) => {
            quota.settle().await;
            return Err(err);
        }
    };
    let planner = JsonModelPlanner::new(
        Arc::clone(&state.engine.model),
        state.engine.config.model.clone(),
    )
    .with_limits(900, 0.2);
    let runtime = AgentRuntime::new(Arc::new(planner), Arc::new(registry), policy);
    let system = body
        .system
        .filter(|value| !value.trim().is_empty())
        .map(|value| value.trim().to_string());
    let request = AgentRunRequest {
        goal: prior.goal.clone(),
        system,
        actor_id: body.actor_id,
        chat_id: body.chat_id,
        run_id: None,
    };
    Ok(PreparedResume {
        runtime,
        request,
        prior,
        prior_usage,
        quota,
    })
}

pub async fn resume_run(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<ResumeAgentRequest>,
) -> Result<Json<AgentRun>, ApiError> {
    let _lease = acquire_resume_lease(&state, &id).await?;
    let prepared = prepare_resume(&state, &id, body).await?;
    let PreparedResume {
        runtime,
        request,
        prior,
        prior_usage,
        quota,
    } = prepared;
    let mut quota = quota;
    let run_store = agent_run_store(&state);
    let run = match drive_resume(runtime, request, prior, run_store.clone()).await {
        Ok(run) => run,
        Err(err) => {
            quota.settle().await;
            return Err(err);
        }
    };
    save_agent_run(&run_store, &run).await;
    quota.record_actual(run.usage.total().saturating_sub(prior_usage));
    quota.settle().await;
    Ok(Json(run))
}

/// SSE 版本：从 `running` 轨迹继续运行，事件实时推送，结束后仍落盘并只结算新增 usage。
pub async fn resume_run_stream(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<ResumeAgentRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let lease = acquire_resume_lease(&state, &id).await?;
    let prepared = prepare_resume(&state, &id, body).await?;
    let run_store = agent_run_store(&state);
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    tokio::spawn(async move {
        let _lease = lease;
        let PreparedResume {
            runtime,
            request,
            prior,
            prior_usage,
            quota,
        } = prepared;
        let (event_tx, mut event_rx) = mpsc::unbounded_channel::<AgentEvent>();
        let runner = tokio::spawn(async move {
            runtime
                .resume_with_events(request, prior, Some(event_tx))
                .await
        });

        let mut client_gone = false;
        let mut finished_event = None;
        while let Some(event) = event_rx.recv().await {
            if let AgentEvent::Checkpoint { run } = &event {
                save_agent_run(&run_store, run).await;
                continue;
            }
            if client_gone {
                continue;
            }
            // finished 等落盘和结算完成后再发，客户端收到后立刻查轨迹也能查到。
            if matches!(&event, AgentEvent::Finished { .. }) {
                finished_event = Some(event);
                continue;
            }
            let data = serde_json::to_string(&event).unwrap_or_else(|_| "{}".into());
            if tx.send(Ok(Event::default().data(data))).await.is_err() {
                client_gone = true;
            }
        }

        let run = match runner.await {
            Ok(run) => run,
            Err(err) => {
                tracing::warn!(error = %err, "agent resume 任务异常结束");
                let _ = tx
                    .send(Ok(Event::default().data(
                        json!({"type": "error", "message": format!("恢复任务异常: {err}")})
                            .to_string(),
                    )))
                    .await;
                let mut quota = quota;
                quota.settle().await;
                return;
            }
        };

        let run = match run {
            Ok(run) => run,
            Err(err) => {
                let api_err = agent_resume_error(err);
                let _ = tx
                    .send(Ok(Event::default().data(
                        json!({"type": "error", "message": api_err.message}).to_string(),
                    )))
                    .await;
                let mut quota = quota;
                quota.settle().await;
                return;
            }
        };

        save_agent_run(&run_store, &run).await;
        let mut quota = quota;
        quota.record_actual(run.usage.total().saturating_sub(prior_usage));
        quota.settle().await;

        if !client_gone && let Some(event) = finished_event {
            let data = serde_json::to_string(&event).unwrap_or_else(|_| "{}".into());
            let _ = tx.send(Ok(Event::default().data(data))).await;
        }
    });
    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}

fn agent_resume_error(err: AgentError) -> ApiError {
    let status = match err {
        AgentError::NotResumable(_) => StatusCode::CONFLICT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    ApiError::new(status, err.to_string())
}

pub async fn list_runs(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<ListRunsQuery>,
) -> Result<Json<Value>, ApiError> {
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let store = agent_run_store(&state);
    let runs = tokio::task::spawn_blocking(move || store.list(limit))
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("读取运行轨迹失败: {err}"),
            )
        })?
        .map_err(run_store_error)?;
    Ok(Json(json!({"count": runs.len(), "runs": runs})))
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

fn run_store_error(err: RunStoreError) -> ApiError {
    let status = match err {
        RunStoreError::InvalidId(_) => StatusCode::BAD_REQUEST,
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

fn agent_run_store(state: &ApiState) -> FileAgentRunStore {
    FileAgentRunStore::new(state.engine.store.root().join("agent_runs"))
}

fn build_registry(state: &ApiState) -> Result<ToolRegistry, ApiError> {
    let mut registry = ToolRegistry::new();
    for tool in &state.agent_tools {
        registry
            .register(Arc::clone(tool))
            .map_err(agent_config_error)?;
    }
    Ok(registry)
}

fn agent_config_error(err: dimworld_agent::AgentError) -> ApiError {
    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string())
}

pub async fn list_tools(State(state): State<Arc<ApiState>>) -> Result<Json<Value>, ApiError> {
    let registry = build_registry(&state)?;
    let specs: Vec<_> = registry.specs();
    Ok(Json(json!({"count": specs.len(), "tools": specs})))
}

fn is_builtin_tool(name: &str) -> bool {
    matches!(name, "chat.search" | "memory.search" | "memory.write" | "dice.roll")
}
