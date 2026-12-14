//! 通用 Agent HTTP 入口与内置工具。
//!
//! 工具暴露角色扮演域数据读写、受控记忆、纯函数、已配置的媒体能力，以及
//! 显式授权后才可用的联网搜索、网页读取、工作区文件和命令工具。
//! 真正的权限边界由 `dimworld-agent` 的 `ToolPermission` + `AgentPolicy` 控制。

use std::convert::Infallible;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::agent_general::Workspace;
use async_trait::async_trait;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderName, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use axum::response::sse::{Event, KeepAlive, Sse};
use dimworld_agent::context::{ContextError, MAX_SUMMARY_BYTES};
use dimworld_agent::{
    AgentCancellation, AgentError, AgentEvent, AgentHistoryMessage, AgentPolicy, AgentRun,
    AgentRunLimits, AgentRunRequest, AgentRuntime, AgentStatus, AgentSteer, AgentTeam,
    AgentToolProfile, ApprovalGate, ApprovalRequest, CompactionConfig, CompactionEvent,
    CompactionRequest, ContextCompactor, DEFAULT_CONTEXT_BUDGET_TOKENS, FileAgentRunStore, Goal,
    GoalAction, GoalEvent,
    GoalStatus, Hooks, LayeredPlanner, ProcessBackend, RunStoreError, SandboxPolicy, SubagentBackend,
    SubagentPool, TeamMember, Tool, ToolCapability, ToolContext, ToolError, ToolPermission,
    ToolRegistry, ToolSpec, install_subagent, install_subagent_with_backend,
};
use dimworld_contract::OkResponse;
use dimworld_domain::{
    MemoryKind, MemoryRecord, MemoryScope, MemorySource, MemoryVisibility, SceneState,
};
use dimworld_llm::{ChatDelta, ChatRequest, InMessage};
use dimworld_services::{
    ImageEditRequest, ImageRequest, OcrRequest, TranscriptionRequest, TtsRequest,
};
use dimworld_store::Store;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::agent_approval::{DecideApprovalError, PendingAgentApproval};
use crate::{AgentApprovalHub, ApiError, ApiState, QuotaReservation, reserve_token_quota_for};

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

pub async fn run(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<RunAgentRequest>,
) -> Result<Json<AgentRun>, ApiError> {
    let prepared = prepare_run(&state, body, false).await?;
    let PreparedAgentRun {
        runtime,
        request,
        run_id,
        cancellation,
        quota,
    } = prepared;
    let _guard = register_agent_cancellation(&state, &run_id, cancellation);
    let _steer_guard = request
        .steer
        .clone()
        .map(|steer| register_agent_steer(&state, &run_id, steer));
    let quota = quota;
    let run_store = agent_run_store(&state);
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
    Ok(Json(run))
}

/// 把运行层的审批请求送到当前进程的审批信箱。只有流式运行会挂接它，
/// 因为需要一个仍然打开的 SSE 连接来展示 `approval_required`。
struct HttpApprovalGate {
    hub: Arc<AgentApprovalHub>,
}

#[async_trait]
impl ApprovalGate for HttpApprovalGate {
    async fn approve(&self, request: &ApprovalRequest) -> Result<bool, String> {
        self.hub
            .request(PendingAgentApproval {
                approval_id: uuid::Uuid::new_v4().to_string(),
                run_id: request.run_id.clone(),
                tool: request.tool.clone(),
                arguments: request.arguments.clone(),
                step: request.step,
                actor_id: request.actor_id.clone(),
                chat_id: request.chat_id.clone(),
                requested_at_ms: approval_now_ms(),
            })
            .await
    }
}

fn approval_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default()
}

/// 把运行事件与审批请求合流到同一条 SSE。审批请求来自独立信箱，
/// 不能塞进 `AgentEvent`，否则运行层要反向依赖 HTTP。
async fn forward_events(
    mut event_rx: mpsc::UnboundedReceiver<AgentEvent>,
    mut approval_rx: broadcast::Receiver<PendingAgentApproval>,
    tx: &mpsc::Sender<Result<Event, Infallible>>,
    run_store: &FileAgentRunStore,
    run_id: &str,
    cancellation: &AgentCancellation,
    hub: &AgentApprovalHub,
) -> (bool, Option<AgentEvent>) {
    let mut client_gone = false;
    let mut finished_event = None;
    let mut approvals_open = true;

    loop {
        tokio::select! {
            event = event_rx.recv() => {
                let Some(event) = event else { break };
                let event = match event {
                    AgentEvent::Checkpoint { run } => {
                        save_agent_run_owned(run_store, run).await;
                        continue;
                    }
                    AgentEvent::HookRewrite {
                        run_id,
                        step,
                        phase,
                        hooks,
                    } => {
                        if let Ok(journal) = run_store.journal_for(&run_id) {
                            if let Err(err) = journal.append_hook(
                                &run_id,
                                step,
                                &phase,
                                &hooks,
                                "rewritten",
                            ) {
                                tracing::warn!(
                                    run_id = %run_id,
                                    error = %err,
                                    "钩子审计落盘失败"
                                );
                            }
                        }
                        AgentEvent::HookRewrite {
                            run_id,
                            step,
                            phase,
                            hooks,
                        }
                    }
                    AgentEvent::Compaction {
                        run_id,
                        at_step,
                        event,
                    } => {
                        persist_compaction(run_store, &run_id, at_step, &event);
                        AgentEvent::Compaction {
                            run_id,
                            at_step,
                            event,
                        }
                    }
                    other => other,
                };
                if matches!(&event, AgentEvent::Finished { .. }) {
                    finished_event = Some(event);
                    continue;
                }
                if client_gone {
                    continue;
                }
                let data = serde_json::to_string(&event).unwrap_or_else(|_| "{}".into());
                if tx.send(Ok(Event::default().data(data))).await.is_err() {
                    client_gone = true;
                    // 页面已经断开：没人再看这一轮，直接取消运行，别让模型和工具白跑。
                    cancellation.cancel();
                }
            }
            approval = approval_rx.recv(), if approvals_open => {
                match approval {
                    Ok(request) => {
                        if request.run_id != run_id {
                            continue;
                        }
                        if client_gone {
                            // 页面已经断开，没人能点批准；按拒绝处理，避免运行挂到 deadline。
                            let _ = hub.decide(run_id, &request.approval_id, false);
                            continue;
                        }
                        let data = json!({
                            "type": "approval_required",
                            "approval_id": &request.approval_id,
                            "run_id": &request.run_id,
                            "tool": &request.tool,
                            "arguments": &request.arguments,
                            "step": request.step,
                            "actor_id": &request.actor_id,
                            "chat_id": &request.chat_id,
                            "requested_at_ms": request.requested_at_ms,
                        })
                        .to_string();
                        if tx.send(Ok(Event::default().data(data))).await.is_err() {
                            client_gone = true;
                            let _ = hub.decide(run_id, &request.approval_id, false);
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        tracing::warn!(run_id = %run_id, skipped, "Agent 审批事件订阅落后，已跳过部分事件");
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        approvals_open = false;
                    }
                }
            }
            // 浏览器断开时响应体会被丢弃，closed() 立刻返回；此时没有谁能点批准，
            // 主动拒绝所有待审批，避免运行一直挂到审批 deadline。
            _ = tx.closed(), if !client_gone => {
                client_gone = true;
                for pending in hub.list(run_id) {
                    let _ = hub.decide(run_id, &pending.approval_id, false);
                }
                break;
            }
        }
    }

    (client_gone, finished_event)
}

/// SSE 版本：运行事件实时推送，结束后仍落盘并按实际 usage 结算。
pub async fn run_stream(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<RunAgentRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let prepared = prepare_run(&state, body, true).await?;
    // 把 run id 放进响应头：前端在收到第一条 SSE 事件之前就能取消刚提交的运行。
    let run_id_for_header = prepared.run_id.clone();
    let run_store = agent_run_store(&state);
    let approvals = Arc::clone(&state.agent_approvals);
    // 先订阅再启动 runner，避免第一条审批请求在订阅建立前被广播丢掉。
    let approval_rx = approvals.subscribe();
    let guard =
        register_agent_cancellation(&state, &prepared.run_id, prepared.cancellation.clone());
    let steer_guard = prepared
        .request
        .steer
        .clone()
        .map(|steer| register_agent_steer(&state, &prepared.run_id, steer));
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    tokio::spawn(async move {
        let _guard = guard;
        let _steer_guard = steer_guard;
        let PreparedAgentRun {
            runtime,
            request,
            run_id,
            cancellation,
            quota,
            ..
        } = prepared;
        let (event_tx, event_rx) = mpsc::unbounded_channel::<AgentEvent>();
        let runner =
            tokio::spawn(async move { runtime.run_with_events(request, Some(event_tx)).await });

        let (client_gone, finished_event) = forward_events(
            event_rx,
            approval_rx,
            &tx,
            &run_store,
            &run_id,
            &cancellation,
            &approvals,
        )
        .await;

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
                let quota = quota;
                quota.settle_agent().await;
                return;
            }
        };

        save_agent_run(&run_store, &run).await;
        let quota = quota;
        quota.record_actual(run.usage.total());
        quota.settle_agent().await;

        if !client_gone && let Some(event) = finished_event {
            let data = serde_json::to_string(&event).unwrap_or_else(|_| "{}".into());
            let _ = tx.send(Ok(Event::default().data(data))).await;
        }
    });
    Ok((
        [(
            HeaderName::from_static("x-agent-run-id"),
            HeaderValue::from_str(&run_id_for_header)
                .unwrap_or_else(|_| HeaderValue::from_static("")),
        )],
        Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()),
    ))
}

async fn save_agent_run(store: &FileAgentRunStore, run: &AgentRun) {
    save_agent_run_owned(store, run.clone()).await;
}

async fn save_agent_run_owned(store: &FileAgentRunStore, run: AgentRun) {
    let store = store.clone();
    let run_id = run.id.clone();
    // checkpoint 事件已经把完整轨迹的所有权交出来，这里直接移入阻塞任务，
    // 不再为了传引用多深拷贝一遍 steps / observation。
    let stored = run;
    match tokio::task::spawn_blocking(move || store.save(&stored)).await {
        Ok(Ok(())) => {}
        Ok(Err(err)) => tracing::warn!(run_id = %run_id, error = %err, "agent run 落盘失败"),
        Err(err) => tracing::warn!(run_id = %run_id, error = %err, "agent run 落盘任务失败"),
    }
}

/// 压缩事件按四段落盘。日志是“到底压掉了什么”的唯一证据，失败也要留。
fn persist_compaction(
    store: &FileAgentRunStore,
    run_id: &str,
    at_step: usize,
    event: &CompactionEvent,
) {
    if let Ok(journal) = store.journal_for(run_id)
        && let Err(err) = journal.append_compaction(run_id, at_step, event)
    {
        tracing::warn!(run_id = %run_id, error = %err, "压缩事件落盘失败");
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
        match event {
            AgentEvent::Checkpoint { run } => save_agent_run_owned(&run_store, run).await,
            AgentEvent::HookRewrite {
                run_id,
                step,
                phase,
                hooks,
            } => {
                if let Ok(journal) = run_store.journal_for(&run_id)
                    && let Err(err) =
                        journal.append_hook(&run_id, step, &phase, &hooks, "rewritten")
                {
                    tracing::warn!(run_id = %run_id, error = %err, "钩子审计落盘失败");
                }
            }
            AgentEvent::Compaction {
                run_id,
                at_step,
                event,
            } => persist_compaction(&run_store, &run_id, at_step, &event),
            _ => {}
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
        match event {
            AgentEvent::Checkpoint { run } => save_agent_run_owned(&run_store, run).await,
            AgentEvent::HookRewrite {
                run_id,
                step,
                phase,
                hooks,
            } => {
                if let Ok(journal) = run_store.journal_for(&run_id)
                    && let Err(err) =
                        journal.append_hook(&run_id, step, &phase, &hooks, "rewritten")
                {
                    tracing::warn!(run_id = %run_id, error = %err, "钩子审计落盘失败");
                }
            }
            AgentEvent::Compaction {
                run_id,
                at_step,
                event,
            } => persist_compaction(&run_store, &run_id, at_step, &event),
            _ => {}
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

fn image_backend_facts(
    image_local: bool,
    image_cloud: bool,
    image_free: bool,
    default: &str,
    image_model: &str,
) -> String {
    let local_text = if image_local { "可用" } else { "未配置" };
    let cloud_text = if image_cloud {
        if image_free {
            "可用（免费云端）"
        } else {
            "可用"
        }
    } else {
        "未配置"
    };
    let free_text = if image_free {
        let model = image_model.trim().to_ascii_lowercase();
        let label = match model.as_str() {
            "sana" | "pollinations/sana" => "Pollinations SANA".to_string(),
            "turbo" | "pollinations/turbo" => "Pollinations Turbo".to_string(),
            "" => "服务端未暴露模型名".to_string(),
            other if other.starts_with("pollinations/") => format!("Pollinations（{other}）"),
            _ => format!("`{}`", image_model.trim()),
        };
        format!(
            "已启用（{label}，无需 API Key；匿名层约 15 秒 1 张，可能带 pollinations.ai 水印，画质有限；仅支持文生图）"
        )
    } else {
        "未启用".to_string()
    };
    let cloud_label = if image_cloud && image_free {
        "免费云端"
    } else {
        "云端"
    };
    let model_text = match (image_cloud, image_model.trim()) {
        (false, _) => "未配置".to_string(),
        (true, "") => "服务端未暴露模型名".to_string(),
        (true, model) if model.starts_with("workbuddy/") => {
            format!("`{model}`（服务端只暴露别名，未提供厂商元数据；不能据此确认具体厂商或底座）")
        }
        (true, model) => {
            format!("`{model}`（服务端只暴露别名；未提供厂商元数据时不要猜厂商或底座）")
        }
    };
    let default_text = match default.trim().to_ascii_lowercase().as_str() {
        "local" => "local（强制本地）",
        "cloud" => "cloud（强制云端）",
        _ => "auto（优先本地，失败回退云端）",
    };
    let actual = match (image_local, image_cloud) {
        (true, true) => match default.trim().to_ascii_lowercase().as_str() {
            "local" => format!("本地优先；也可以显式要求 cloud（当前为{cloud_label}）"),
            "cloud" => format!("{cloud_label}优先；也可以显式要求 local"),
            _ => format!("优先本地，失败回退{cloud_label}"),
        },
        (true, false) => {
            if default.eq_ignore_ascii_case("cloud") {
                "配置默认 cloud，但云端未配置；默认请求会失败，需要显式 local".into()
            } else if default.eq_ignore_ascii_case("local") {
                "当前只有本地可用；云端未配置，默认就是本地".into()
            } else {
                "当前只有本地可用；云端未配置，auto 会直接走本地".into()
            }
        }
        (false, true) => {
            if default.eq_ignore_ascii_case("local") {
                format!(
                    "配置默认 local，但本地未配置；默认请求会失败，需要显式 cloud（当前为{cloud_label}）"
                )
            } else if default.eq_ignore_ascii_case("cloud") {
                format!("当前只有{cloud_label}可用；本地未配置，默认就是云端")
            } else {
                format!("当前只有{cloud_label}可用；本地未配置，auto 会直接走云端")
            }
        }
        (false, false) => "当前没有可用的图像后端".into(),
    };
    format!(
        "图像后端事实（运行时只读，不要改写）：\n\
         - 本地图像后端：{local_text}\n\
         - 云端图像 API：{cloud_text}\n\
         - 云端图像模型：{model_text}\n\
         - 免费云端生图：{free_text}\n\
         - 配置默认：{default_text}\n\
         - 当前实际：{actual}\n\
         用户问生图方式时，先用一句人话说清当前实际可用方式，再说明 auto / local / cloud 的区别；不要把未配置的后端说成可用，也不要只报工具名。用户问“云端用的是什么模型 / 是谁的模型”时，只按上面的“云端图像模型”回答；如果事实里写了“未提供厂商元数据”，就明确说无法确认厂商/底座，不要根据前缀猜。只回答图像模型，不要主动描述或猜测你自己的对话模型、参数规模或版本。用户问“免费生图 / 去哪里搞生图”时，如果免费云端可用就直接说当前已可用；否则告诉用户可以打开 https://pollinations.ai 直接免费生成，或去 https://bigmodel.cn 注册后使用免费的 CogView-3-Flash；也可以提魔搭 ModelScope：网页版 https://modelscope.cn/aigc 可直接免费生成，API-Inference 需要 SDK Token 并绑定阿里云实名，免费但有动态限流，可选 Qwen-Image / FLUX。生成或改图完成后，按 observation.backend 说明本次是本地还是云端出的图；免费云端只支持文生图，image.edit 需要本地或付费云端。\n"
    )
}

fn agent_system_with_image_facts(
    services: &crate::MediaServices,
    user_system: Option<String>,
) -> Option<String> {
    let user_system = user_system.filter(|value| !value.trim().is_empty());
    if services.image.is_none() {
        return user_system.map(|value| value.trim().to_string());
    }
    let facts = image_backend_facts(
        services.image_local,
        services.image_cloud,
        services.image_free,
        &services.image_default,
        &services.image_model,
    );
    Some(match user_system {
        Some(value) => format!("{}\n\n{facts}", value.trim()),
        None => facts,
    })
}

struct PreparedAgentRun {
    runtime: AgentRuntime,
    request: AgentRunRequest,
    run_id: String,
    cancellation: AgentCancellation,
    quota: QuotaReservation,
}

struct AgentCancellationGuard {
    state: Arc<ApiState>,
    run_id: String,
}

impl Drop for AgentCancellationGuard {
    fn drop(&mut self) {
        if let Ok(mut registry) = self.state.agent_cancellations.lock() {
            registry.remove(&self.run_id);
        }
    }
}

/// 在运行开始前登记取消令牌。守卫在运行结束（包括错误路径）时移除，
/// 避免进程内注册表无限增长。
fn register_agent_cancellation(
    state: &Arc<ApiState>,
    run_id: &str,
    cancellation: AgentCancellation,
) -> AgentCancellationGuard {
    state
        .agent_cancellations
        .lock()
        .expect("agent cancellation registry poisoned")
        .insert(run_id.to_string(), cancellation);
    AgentCancellationGuard {
        state: Arc::clone(state),
        run_id: run_id.to_string(),
    }
}

/// 插话收件箱的守卫：运行结束后把收件箱从注册表摘掉，避免迟到请求
/// 往已经没人读的队列里塞消息。
struct AgentSteerGuard {
    state: Arc<ApiState>,
    run_id: String,
}

impl Drop for AgentSteerGuard {
    fn drop(&mut self) {
        if let Ok(mut registry) = self.state.agent_steers.lock() {
            registry.remove(&self.run_id);
        }
    }
}

fn register_agent_steer(state: &Arc<ApiState>, run_id: &str, steer: AgentSteer) -> AgentSteerGuard {
    state
        .agent_steers
        .lock()
        .expect("agent steer registry poisoned")
        .insert(run_id.to_string(), steer);
    AgentSteerGuard {
        state: Arc::clone(state),
        run_id: run_id.to_string(),
    }
}

async fn prepare_run(
    state: &Arc<ApiState>,
    mut body: RunAgentRequest,
    interactive_approval: bool,
) -> Result<PreparedAgentRun, ApiError> {
    let attachment_refs = std::mem::take(&mut body.attachments);
    let mut resolved_attachments = Vec::new();
    for item in attachment_refs {
        let Some(id) = item.id.as_deref().map(str::trim).filter(|v| !v.is_empty()) else {
            continue;
        };
        let view = attachments::lookup_attachment(state, id).await?;
        if resolved_attachments
            .iter()
            .any(|existing: &attachments::AttachmentView| existing.id == view.id)
        {
            continue;
        }
        resolved_attachments.push(view);
        if resolved_attachments.len() >= attachments::MAX_ATTACHMENTS_PER_RUN {
            break;
        }
    }
    let goal = body.goal.trim();
    if goal.is_empty() && resolved_attachments.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "goal 不能为空"));
    }
    if goal.chars().count() > 8_000 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "goal 过长，最多 8000 字",
        ));
    }
    // 只有附件没有文字时，补一句中性的默认目标：用户真实意图仍由附件承载，
    // 但模型需要一个可执行的动作，而不是空指令。
    let goal_text = if goal.is_empty() {
        "请查看我附上的文件，说明你看到的要点，并提出下一步。".to_string()
    } else {
        goal.to_string()
    };
    let mut history = Vec::new();
    for message in body.history {
        let role = message.role.trim();
        if role != "user" && role != "assistant" {
            continue;
        }
        let content = message.content.trim();
        if content.is_empty() {
            continue;
        }
        history.push(AgentHistoryMessage {
            role: role.to_string(),
            content: content.chars().take(6_000).collect(),
        });
    }
    if history.len() > 12 {
        history.drain(..history.len() - 12);
    }
    // 后台续期之外再加一道运行前检查：用户刚好处在两次轮询之间发起
    // run 时，也能先换掉过期 token 再构建工具注册表。
    if let Err(err) = crate::refresh_mcp_runtime_tokens(state).await {
        tracing::warn!(error = %err, "Agent 启动前刷新 MCP OAuth 失败，继续用现有工具");
    }

    let max_steps = body.max_steps.unwrap_or(6).clamp(1, 24);
    let max_tool_calls = body.max_tool_calls.unwrap_or(6).clamp(0, 24);
    let max_output_tokens = body.max_output_tokens.unwrap_or(900).clamp(256, 4_096);
    let auto_repair = body.auto_repair.unwrap_or(false);
    let max_repair_attempts = body.max_repair_attempts.unwrap_or(3).clamp(1, 8);
    let tool_profile = body.profile.unwrap_or_default();
    let policy = AgentPolicy {
        max_steps,
        max_tool_calls,
        max_parse_errors: 2,
        allow_write: body.allow_write.unwrap_or(false),
        allowed_tools: Vec::new(),
        denied_tools: body.denied_tools,
        sandbox: SandboxPolicy {
            allow_network: body.allow_network.unwrap_or(false),
            allow_process: body.allow_process.unwrap_or(false),
            allow_filesystem: body.allow_filesystem.unwrap_or(false),
        },
        timeout_ms: 300_000,
        auto_repair,
        max_repair_attempts,
        tool_profile,
        // 工具多的时候只把核心工具和搜索结果给模型，省提示词也省走神。
        dynamic_tools: matches!(
            tool_profile,
            AgentToolProfile::All | AgentToolProfile::General | AgentToolProfile::Engineering
        ),
        // 能写就先落计划：先 todo.write，再动文件。
        plan_first: body.allow_write.unwrap_or(false),
        ..AgentPolicy::default()
    };
    let estimated = (max_output_tokens as u64).saturating_mul(max_steps as u64);
    let quota = reserve_token_quota_for(state, estimated).await?;
    let run_id = uuid::Uuid::new_v4().to_string();
    let cancellation = AgentCancellation::new();

    let mut registry = filter_registry_by_profile(build_registry(state)?, tool_profile)?;
    let role_profile = resolve_agent_role_profile(state, body.role.as_deref())?;
    let model_name = role_profile
        .model
        .clone()
        .unwrap_or_else(|| state.engine.config.model.clone());
    // D01：把这次运行所处的机器、工具链、提交和工具数量落一份环境快照。
    {
        let data_root = state.engine.store.root().to_path_buf();
        let workspace = state.agent_workspace.clone();
        let run_id_for_env = run_id.clone();
        let model_for_env = model_name.clone();
        let profile_label = tool_profile.as_str().to_string();
        let tool_count = registry.specs().len();
        tokio::task::spawn_blocking(move || {
            let snapshot = env::EnvironmentSnapshot {
                run_id: &run_id_for_env,
                workspace: &workspace,
                model: &model_for_env,
                tool_profile: &profile_label,
                tool_count,
            };
            if let Some(path) = env::write(&data_root, snapshot) {
                tracing::debug!(path = %path.display(), "environment.json 已写入");
            }
        });
    }
    let planner = LayeredPlanner::new(Arc::clone(&state.engine.model), model_name.clone())
        .with_limits(max_output_tokens, 0.2)
        .with_reasoning_effort(role_profile.reasoning_effort.clone())
        .with_context_budget(role_profile.max_context);
    if tool_profile == AgentToolProfile::All {
        // 只有全量画像装配子代理；角色扮演、值守等窄画像不把递归委托
        // 放进模型手里，避免一个日常对话突然开出一棵收费子树。
        let child_planner = LayeredPlanner::new(Arc::clone(&state.engine.model), model_name)
            .with_limits(max_output_tokens, 0.2)
            .with_reasoning_effort(role_profile.reasoning_effort.clone())
            .with_context_budget(role_profile.max_context);
        let pool = SubagentPool::new(2, 2);
        let store = agent_run_store(state);
        let backend_program = std::env::var("DIMWORLD_SUBAGENT_BACKEND")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let backend_args = std::env::var("DIMWORLD_SUBAGENT_BACKEND_ARGS")
            .ok()
            .map(|value| {
                value
                    .split(';')
                    .map(str::trim)
                    .filter(|arg| !arg.is_empty())
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        match backend_program {
            Some(program) => {
                let backend: Arc<dyn SubagentBackend> =
                    Arc::new(ProcessBackend::new(program, backend_args));
                install_subagent_with_backend(
                    &mut registry,
                    Arc::new(child_planner),
                    policy.clone(),
                    pool,
                    Some(store),
                    backend,
                )
            }
            None => install_subagent(
                &mut registry,
                Arc::new(child_planner),
                policy.clone(),
                pool,
                Some(store),
            ),
        }
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("装配子代理失败: {err}"),
            )
        })?;
    }
    let agent_hooks = state
        .agent_hooks
        .read()
        .map(|hooks| hooks.clone())
        .unwrap_or_else(|_| Hooks::none());
    let runtime = with_kernel_guards(
        state,
        AgentRuntime::new(Arc::new(planner), Arc::new(registry), policy)
            .with_hooks(agent_hooks)
            .with_cancellation(cancellation.clone()),
        &role_profile,
    );
    // 流式运行把写工具审批交给浏览器；非流式运行没有承接方，不挂 gate。
    let runtime = if interactive_approval {
        runtime
            .with_approval_gate(Arc::new(HttpApprovalGate {
                hub: Arc::clone(&state.agent_approvals),
            }))
            .with_stop_on_denied(tool_profile == AgentToolProfile::WatchWrite)
    } else {
        runtime
    };
    let system = agent_system_with_image_facts(&state.services, body.system);
    let system = match attachments::attachments_system_block(&resolved_attachments) {
        Some(block) => Some(match system {
            Some(value) => format!("{value}\n\n{block}"),
            None => block,
        }),
        None => system,
    };
    Ok(PreparedAgentRun {
        runtime,
        request: AgentRunRequest {
            goal: goal_text,
            system,
            history,
            actor_id: body.actor_id,
            chat_id: body.chat_id,
            run_id: Some(run_id.clone()),
            steer: Some(AgentSteer::default()),
        },
        run_id,
        cancellation,
        quota,
    })
}

#[derive(Debug, Deserialize)]
pub struct ListRunsQuery {
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub offset: Option<usize>,
}

#[derive(Debug, Deserialize, Default, Clone)]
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
    pub actor_id: Option<String>,
    #[serde(default)]
    pub chat_id: Option<String>,
    /// 工作区角色 id；恢复时沿用同一套模型、思路强度和上下文预算。
    #[serde(default)]
    pub role: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ForkAgentRunRequest {
    /// 从哪个 checkpoint 分叉；空表示最新。分支只落在 checkpoint 上。
    #[serde(default)]
    pub at_seq: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct CompressContextRequest {
    /// 闭区间起点（含），对应运行日志里的 `seq`。
    pub from_seq: u64,
    /// 闭区间终点（含），且不能超过日志当前末尾。
    pub to_seq: u64,
    pub summary: String,
    #[serde(default)]
    pub messages: usize,
}

#[derive(Debug, Deserialize)]
pub struct ContextSearchQuery {
    #[serde(default)]
    pub q: String,
}

#[derive(Debug, Serialize)]
pub struct ContextRestore {
    block: dimworld_agent::context::Block,
    runs: Vec<AgentRun>,
    steers: Vec<String>,
}

struct PreparedResume {
    runtime: AgentRuntime,
    request: AgentRunRequest,
    prior: AgentRun,
    prior_usage: u64,
    cancellation: AgentCancellation,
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
    interactive_approval: bool,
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

    // checkpoint 不携带压缩笔记（避免崩在摘要中途时笔记和原文各丢一次）。
    // 恢复时从日志重建：只认已经写完 summary 的区间。
    if let Ok(journal) = run_store.journal_for(&prior.id) {
        match journal.context_progress() {
            Ok((note, compacted)) => {
                if let Some(note) = note {
                    prior.context_note = Some(note);
                }
                prior.compacted_steps = prior.compacted_steps.max(compacted);
            }
            Err(err) => tracing::warn!(run_id = %prior.id, error = %err, "重建压缩进度失败"),
        }
    }

    let prior_limits = prior.limits.unwrap_or(AgentRunLimits {
        max_steps: 6,
        max_tool_calls: 6,
        allow_write: false,
        allow_network: false,
        allow_process: false,
        allow_filesystem: false,
        auto_repair: false,
        max_repair_attempts: 3,
        tool_profile: AgentToolProfile::All,
    });
    let max_steps = body
        .max_steps
        .unwrap_or(prior_limits.max_steps)
        .clamp(1, 24);
    let max_tool_calls = body
        .max_tool_calls
        .unwrap_or(prior_limits.max_tool_calls)
        .clamp(0, 24);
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
    let allow_network = body.allow_network.unwrap_or(prior_limits.allow_network);
    let allow_process = body.allow_process.unwrap_or(prior_limits.allow_process);
    let allow_filesystem = body
        .allow_filesystem
        .unwrap_or(prior_limits.allow_filesystem);
    let auto_repair = body.auto_repair.unwrap_or(prior_limits.auto_repair);
    let max_repair_attempts = body
        .max_repair_attempts
        .unwrap_or(prior_limits.max_repair_attempts)
        .clamp(1, 8);
    let tool_profile = body.profile.unwrap_or(prior_limits.tool_profile);
    // 恢复运行时以轨迹里的 limits 为准；这里把本次请求覆盖后的预算写回快照，
    // 否则 runtime 会继续沿用旧 max_steps / max_tool_calls，API 的覆盖参数就失效了。
    prior.limits = Some(AgentRunLimits {
        max_steps,
        max_tool_calls,
        allow_write,
        allow_network,
        allow_process,
        allow_filesystem,
        auto_repair,
        max_repair_attempts,
        tool_profile,
    });
    let quota = reserve_token_quota_for(state, estimated).await?;

    let policy = AgentPolicy {
        max_steps,
        max_tool_calls,
        max_parse_errors: 2,
        allow_write,
        allowed_tools: Vec::new(),
        denied_tools: body.denied_tools,
        sandbox: SandboxPolicy {
            allow_network,
            allow_process,
            allow_filesystem,
        },
        timeout_ms: 300_000,
        auto_repair,
        max_repair_attempts,
        tool_profile,
        // 工具多的时候只把核心工具和搜索结果给模型，省提示词也省走神。
        dynamic_tools: matches!(
            tool_profile,
            AgentToolProfile::All | AgentToolProfile::General | AgentToolProfile::Engineering
        ),
        // 能写就先落计划：先 todo.write，再动文件。
        plan_first: body.allow_write.unwrap_or(false),
        ..AgentPolicy::default()
    };
    let mut registry = match filter_registry_by_profile(build_registry(state)?, tool_profile) {
        Ok(registry) => registry,
        Err(err) => {
            quota.settle_agent().await;
            return Err(err);
        }
    };
    let role_profile = resolve_agent_role_profile(state, body.role.as_deref())?;
    let model_name = role_profile
        .model
        .clone()
        .unwrap_or_else(|| state.engine.config.model.clone());
    let planner = LayeredPlanner::new(Arc::clone(&state.engine.model), model_name.clone())
        .with_limits(900, 0.2)
        .with_reasoning_effort(role_profile.reasoning_effort.clone())
        .with_context_budget(role_profile.max_context);
    if tool_profile == AgentToolProfile::All {
        let child_planner = LayeredPlanner::new(Arc::clone(&state.engine.model), model_name)
            .with_limits(900, 0.2)
            .with_reasoning_effort(role_profile.reasoning_effort.clone())
            .with_context_budget(role_profile.max_context);
        if let Err(err) = install_subagent(
            &mut registry,
            Arc::new(child_planner),
            policy.clone(),
            SubagentPool::new(2, 2),
            Some(agent_run_store(state)),
        ) {
            quota.settle_agent().await;
            return Err(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("装配子代理失败: {err}"),
            ));
        }
    }
    let cancellation = AgentCancellation::new();
    let agent_hooks = state
        .agent_hooks
        .read()
        .map(|hooks| hooks.clone())
        .unwrap_or_else(|_| Hooks::none());
    let runtime = with_kernel_guards(
        state,
        AgentRuntime::new(Arc::new(planner), Arc::new(registry), policy)
            .with_hooks(agent_hooks)
            .with_cancellation(cancellation.clone()),
        &role_profile,
    );
    let runtime = if interactive_approval {
        runtime
            .with_approval_gate(Arc::new(HttpApprovalGate {
                hub: Arc::clone(&state.agent_approvals),
            }))
            .with_stop_on_denied(tool_profile == AgentToolProfile::WatchWrite)
    } else {
        runtime
    };
    let system = agent_system_with_image_facts(&state.services, body.system);
    // 进程重启会丢掉内存里的插话队列；从日志补回最后 checkpoint 之后的部分。
    let pending_steers = {
        let store = agent_run_store(state);
        let run_id = id.to_string();
        tokio::task::spawn_blocking(move || {
            let journal = store.journal_for(&run_id)?;
            journal.pending_steers()
        })
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("读取待投递插话失败: {err}"),
            )
        })?
        .map_err(run_store_error)?
    };
    let steer = AgentSteer::default();
    for text in pending_steers {
        steer.push(text);
    }
    let request = AgentRunRequest {
        goal: prior.goal.clone(),
        system,
        history: Vec::new(),
        actor_id: body.actor_id,
        chat_id: body.chat_id,
        run_id: None,
        steer: Some(steer),
    };
    Ok(PreparedResume {
        runtime,
        request,
        prior,
        prior_usage,
        cancellation,
        quota,
    })
}

/// 为“已完成轨迹追加一轮”准备运行时。和目标驱动器、子代理冷续跑共用
/// `AgentRuntime::continue_run`：旧答复会作为 assistant 历史，步骤和用量继续累计。
async fn prepare_continue(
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
    if !prior.status.is_success() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            format!(
                "轨迹状态是 {:?}，只有 completed 轨迹可以追加一轮",
                prior.status
            ),
        ));
    }
    let prior_limits = prior.limits.unwrap_or(AgentRunLimits {
        max_steps: 6,
        max_tool_calls: 6,
        allow_write: false,
        allow_network: false,
        allow_process: false,
        allow_filesystem: false,
        auto_repair: false,
        max_repair_attempts: 3,
        tool_profile: AgentToolProfile::All,
    });
    let max_steps = body
        .max_steps
        .unwrap_or(prior_limits.max_steps)
        .clamp(1, 24);
    let max_tool_calls = body
        .max_tool_calls
        .unwrap_or(prior_limits.max_tool_calls)
        .clamp(0, 24);
    let estimated = 900u64.saturating_mul(max_steps as u64);
    let prior_usage = prior.usage.total();
    let allow_write = body.allow_write.unwrap_or(prior_limits.allow_write);
    let allow_network = body.allow_network.unwrap_or(prior_limits.allow_network);
    let allow_process = body.allow_process.unwrap_or(prior_limits.allow_process);
    let allow_filesystem = body
        .allow_filesystem
        .unwrap_or(prior_limits.allow_filesystem);
    let auto_repair = body.auto_repair.unwrap_or(prior_limits.auto_repair);
    let max_repair_attempts = body
        .max_repair_attempts
        .unwrap_or(prior_limits.max_repair_attempts)
        .clamp(1, 8);
    let tool_profile = body.profile.unwrap_or(prior_limits.tool_profile);
    // 新的一轮要有完整预算，不能拿上一轮已经消耗过的步数/工具次数直接撞墙。
    // `continue_run` 会再抬高 max_steps；这里先把工具次数按累计值抬高。
    let max_tool_calls_total = prior.tool_calls.saturating_add(max_tool_calls);
    prior.limits = Some(AgentRunLimits {
        max_steps,
        max_tool_calls: max_tool_calls_total,
        allow_write,
        allow_network,
        allow_process,
        allow_filesystem,
        auto_repair,
        max_repair_attempts,
        tool_profile,
    });
    let quota = reserve_token_quota_for(state, estimated).await?;
    let policy = AgentPolicy {
        max_steps,
        max_tool_calls,
        max_parse_errors: 2,
        allow_write,
        allowed_tools: Vec::new(),
        denied_tools: body.denied_tools,
        sandbox: SandboxPolicy {
            allow_network,
            allow_process,
            allow_filesystem,
        },
        timeout_ms: 300_000,
        auto_repair,
        max_repair_attempts,
        tool_profile,
        // 工具多的时候只把核心工具和搜索结果给模型，省提示词也省走神。
        dynamic_tools: matches!(
            tool_profile,
            AgentToolProfile::All | AgentToolProfile::General | AgentToolProfile::Engineering
        ),
        // 能写就先落计划：先 todo.write，再动文件。
        plan_first: body.allow_write.unwrap_or(false),
        ..AgentPolicy::default()
    };
    let mut registry = match filter_registry_by_profile(build_registry(state)?, tool_profile) {
        Ok(registry) => registry,
        Err(err) => {
            quota.settle_agent().await;
            return Err(err);
        }
    };
    let role_profile = resolve_agent_role_profile(state, body.role.as_deref())?;
    let model_name = role_profile
        .model
        .clone()
        .unwrap_or_else(|| state.engine.config.model.clone());
    let planner = LayeredPlanner::new(Arc::clone(&state.engine.model), model_name.clone())
        .with_limits(900, 0.2)
        .with_reasoning_effort(role_profile.reasoning_effort.clone())
        .with_context_budget(role_profile.max_context);
    if tool_profile == AgentToolProfile::All {
        let child_planner = LayeredPlanner::new(Arc::clone(&state.engine.model), model_name)
            .with_limits(900, 0.2)
            .with_reasoning_effort(role_profile.reasoning_effort.clone())
            .with_context_budget(role_profile.max_context);
        if let Err(err) = install_subagent(
            &mut registry,
            Arc::new(child_planner),
            policy.clone(),
            SubagentPool::new(2, 2),
            Some(agent_run_store(state)),
        ) {
            quota.settle_agent().await;
            return Err(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("装配子代理失败: {err}"),
            ));
        }
    }
    let cancellation = AgentCancellation::new();
    let agent_hooks = state
        .agent_hooks
        .read()
        .map(|hooks| hooks.clone())
        .unwrap_or_else(|_| Hooks::none());
    let runtime = with_kernel_guards(
        state,
        AgentRuntime::new(Arc::new(planner), Arc::new(registry), policy)
            .with_hooks(agent_hooks)
            .with_cancellation(cancellation.clone()),
        &role_profile,
    );
    let system = agent_system_with_image_facts(&state.services, body.system);
    // 续跑前补投最后一份 checkpoint 之后还没被消费的插话。插话走 steer 收件箱，
    // 由运行层在第一步并入历史，顺序排在上一轮答复之后。
    let steer = AgentSteer::default();
    if let Ok(journal) = run_store.journal_for(&prior.id) {
        match journal.pending_steers() {
            Ok(pending) => {
                for text in pending {
                    steer.push(text);
                }
            }
            Err(err) => tracing::warn!(run_id = %prior.id, error = %err, "读取待投递插话失败"),
        }
    }
    let request = AgentRunRequest {
        goal: prior.goal.clone(),
        system,
        history: Vec::new(),
        actor_id: body.actor_id,
        chat_id: body.chat_id,
        run_id: None,
        steer: Some(steer),
    };
    Ok(PreparedResume {
        runtime,
        request,
        prior,
        prior_usage,
        cancellation,
        quota,
    })
}

async fn drive_continue(
    runtime: AgentRuntime,
    request: AgentRunRequest,
    prior: AgentRun,
    run_store: FileAgentRunStore,
) -> Result<AgentRun, ApiError> {
    let (event_tx, mut event_rx) = mpsc::unbounded_channel::<AgentEvent>();
    let runner = tokio::spawn(async move {
        runtime
            .continue_run_with_events(request, prior, Some(event_tx))
            .await
    });
    while let Some(event) = event_rx.recv().await {
        match event {
            AgentEvent::Checkpoint { run } => save_agent_run_owned(&run_store, run).await,
            AgentEvent::HookRewrite {
                run_id,
                step,
                phase,
                hooks,
            } => {
                if let Ok(journal) = run_store.journal_for(&run_id)
                    && let Err(err) =
                        journal.append_hook(&run_id, step, &phase, &hooks, "rewritten")
                {
                    tracing::warn!(run_id = %run_id, error = %err, "钩子审计落盘失败");
                }
            }
            AgentEvent::Compaction {
                run_id,
                at_step,
                event,
            } => persist_compaction(&run_store, &run_id, at_step, &event),
            _ => {}
        }
    }
    runner
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Agent 续跑任务异常: {err}"),
            )
        })?
        .map_err(agent_resume_error)
}

pub async fn resume_run(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<ResumeAgentRequest>,
) -> Result<Json<AgentRun>, ApiError> {
    let _lease = acquire_resume_lease(&state, &id).await?;
    let prepared = prepare_resume(&state, &id, body, false).await?;
    let PreparedResume {
        runtime,
        request,
        prior,
        prior_usage,
        cancellation,
        quota,
    } = prepared;
    let _guard = register_agent_cancellation(&state, &id, cancellation);
    let _steer_guard = request
        .steer
        .clone()
        .map(|steer| register_agent_steer(&state, &id, steer));
    let quota = quota;
    let run_store = agent_run_store(&state);
    let run = match drive_resume(runtime, request, prior, run_store.clone()).await {
        Ok(run) => run,
        Err(err) => {
            quota.settle_agent().await;
            return Err(err);
        }
    };
    save_agent_run(&run_store, &run).await;
    quota.record_actual(run.usage.total().saturating_sub(prior_usage));
    quota.settle_agent().await;
    Ok(Json(run))
}

/// SSE 版本：从 `running` 轨迹继续运行，事件实时推送，结束后仍落盘并只结算新增 usage。
pub async fn resume_run_stream(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<ResumeAgentRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let lease = acquire_resume_lease(&state, &id).await?;
    // 同 run_stream：续跑也把 run id 放进响应头，前端可立即取消。
    let id_for_header = id.clone();
    let prepared = prepare_resume(&state, &id, body, true).await?;
    let approvals = Arc::clone(&state.agent_approvals);
    let approval_rx = approvals.subscribe();
    let guard = register_agent_cancellation(&state, &id, prepared.cancellation.clone());
    let steer_guard = prepared
        .request
        .steer
        .clone()
        .map(|steer| register_agent_steer(&state, &id, steer));
    let run_store = agent_run_store(&state);
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    tokio::spawn(async move {
        let _lease = lease;
        let _guard = guard;
        let _steer_guard = steer_guard;
        let PreparedResume {
            runtime,
            request,
            prior,
            prior_usage,
            cancellation,
            quota,
            ..
        } = prepared;
        let run_id = request.run_id.clone().unwrap_or_else(|| id.clone());
        let (event_tx, event_rx) = mpsc::unbounded_channel::<AgentEvent>();
        let runner = tokio::spawn(async move {
            runtime
                .resume_with_events(request, prior, Some(event_tx))
                .await
        });

        let (client_gone, finished_event) = forward_events(
            event_rx,
            approval_rx,
            &tx,
            &run_store,
            &run_id,
            &cancellation,
            &approvals,
        )
        .await;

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
                let quota = quota;
                quota.settle_agent().await;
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
                let quota = quota;
                quota.settle_agent().await;
                return;
            }
        };

        save_agent_run(&run_store, &run).await;
        let quota = quota;
        quota.record_actual(run.usage.total().saturating_sub(prior_usage));
        quota.settle_agent().await;

        if !client_gone && let Some(event) = finished_event {
            let data = serde_json::to_string(&event).unwrap_or_else(|_| "{}".into());
            let _ = tx.send(Ok(Event::default().data(data))).await;
        }
    });
    Ok((
        [(
            HeaderName::from_static("x-agent-run-id"),
            HeaderValue::from_str(&id_for_header).unwrap_or_else(|_| HeaderValue::from_static("")),
        )],
        Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()),
    ))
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

async fn read_goal(store: FileAgentRunStore, id: String) -> Result<Option<Goal>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&id)?;
        journal.goal_state()
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取目标失败: {err}"),
        )
    })?
    .map_err(run_store_error)
}

pub async fn get_goal(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<GoalView>, ApiError> {
    let goal = read_goal(agent_run_store(&state), id).await?;
    Ok(Json(goal_view(goal)))
}

pub async fn create_goal(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<CreateGoalRequest>,
) -> Result<Json<GoalView>, ApiError> {
    let goal = Goal::new(uuid::Uuid::new_v4().to_string(), body.text, body.max_rounds)
        .map_err(|err| ApiError::new(StatusCode::BAD_REQUEST, err))?;
    let store = agent_run_store(&state);
    let event = GoalEvent::created(goal.clone());
    let run_id = id.clone();
    tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&run_id)?;
        journal.append_goal(&run_id, event)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入目标失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    Ok(Json(goal_view(Some(goal))))
}

pub async fn continue_goal(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Query(query): Query<GoalRevisionQuery>,
) -> Result<Json<GoalView>, ApiError> {
    let store = agent_run_store(&state);
    let current = read_goal(store.clone(), id.clone())
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "这条运行还没有目标"))?;
    current
        .check_revision(query.revision)
        .map_err(|err| ApiError::new(StatusCode::CONFLICT, err))?;
    let next = current
        .continued()
        .map_err(|err| ApiError::new(StatusCode::CONFLICT, err))?;
    let event = GoalEvent::continued(next.clone());
    let run_id = id.clone();
    tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&run_id)?;
        journal.append_goal(&run_id, event)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入目标继续失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    Ok(Json(goal_view(Some(next))))
}

pub async fn end_goal(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<EndGoalRequest>,
) -> Result<Json<GoalView>, ApiError> {
    let store = agent_run_store(&state);
    let current = read_goal(store.clone(), id.clone())
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "这条运行还没有目标"))?;
    current
        .check_revision(body.expected_revision)
        .map_err(|err| ApiError::new(StatusCode::CONFLICT, err))?;
    let ended = current
        .ended(body.status, body.reason.clone())
        .map_err(|err| ApiError::new(StatusCode::BAD_REQUEST, err))?;
    let event = GoalEvent::ended(ended.clone(), body.reason);
    let run_id = id.clone();
    tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&run_id)?;
        journal.append_goal(&run_id, event)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入目标结束失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    Ok(Json(goal_view(Some(ended))))
}

async fn append_goal_event(
    state: &Arc<ApiState>,
    id: &str,
    event: GoalEvent,
) -> Result<(), ApiError> {
    let store = agent_run_store(state);
    let run_id = id.to_string();
    tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&run_id)?;
        journal.append_goal(&run_id, event)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入目标事件失败: {err}"),
        )
    })?
    .map_err(run_store_error)
    .map(|_| ())
}

async fn end_goal_with(
    state: &Arc<ApiState>,
    id: &str,
    status: GoalStatus,
    reason: Option<String>,
) -> Result<Option<Goal>, ApiError> {
    let store = agent_run_store(state);
    let Some(current) = read_goal(store.clone(), id.to_string()).await? else {
        return Ok(None);
    };
    if !current.is_open() {
        return Ok(Some(current));
    }
    let ended = current
        .ended(status, reason.clone())
        .map_err(|err| ApiError::new(StatusCode::CONFLICT, err))?;
    append_goal_event(state, id, GoalEvent::ended(ended.clone(), reason)).await?;
    Ok(Some(ended))
}

#[derive(Debug, Deserialize, Default)]
pub struct DriveGoalRequest {
    /// 本次最多再跑几轮；默认跑到目标自己的 max_rounds。
    #[serde(default)]
    pub max_rounds: Option<usize>,
    /// 可选乐观锁：驱动开始前校验版本，避免两个循环各跑一遍同一轮。
    #[serde(default)]
    pub expected_revision: Option<u64>,
    #[serde(flatten)]
    pub run: ResumeAgentRequest,
}

/// `continue_goal` 的查询参数。不带 `revision` 时不校验，兼容旧前端。
#[derive(Debug, Default, Deserialize)]
pub struct GoalRevisionQuery {
    #[serde(default)]
    pub revision: Option<u64>,
}

#[derive(Debug, Serialize)]
struct GoalDriveRound {
    round: usize,
    run_id: String,
    status: AgentStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    answer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// 目标自动驱动器：每轮先写 `continued`，再在同一 run id 上冷续跑一整轮。
/// 跑满目标上界标 exhausted；任一轮失败或没跑完就标 blocked，不把失败藏成“还在进行”。
pub async fn drive_goal(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<DriveGoalRequest>,
) -> Result<Json<Value>, ApiError> {
    let store = agent_run_store(&state);
    let goal = read_goal(store.clone(), id.clone())
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "这条运行还没有目标"))?;
    goal.check_revision(body.expected_revision)
        .map_err(|err| ApiError::new(StatusCode::CONFLICT, err))?;
    if !goal.is_open() {
        return Ok(Json(json!({
            "goal": goal,
            "next_action": goal.next_action(),
            "rounds": [],
            "stopped": "already_closed",
            "error": null
        })));
    }
    let cap = body.max_rounds.unwrap_or(goal.max_rounds).clamp(1, 32);
    // 同一 run 的恢复、续跑、目标驱动只能有一个执行者。
    let _lease = acquire_resume_lease(&state, &id).await?;
    let mut rounds: Vec<GoalDriveRound> = Vec::new();
    let mut stopped = "rounds_exhausted".to_string();
    let mut failure: Option<String> = None;

    for _ in 0..cap {
        let Some(current) = read_goal(store.clone(), id.clone()).await? else {
            stopped = "goal_missing".into();
            break;
        };
        match current.next_action() {
            GoalAction::Stop { reason } => {
                stopped = format!("{reason:?}").to_ascii_lowercase();
                break;
            }
            GoalAction::Continue { .. } => {}
        }
        let Some(next) = current
            .continued()
            .ok()
        else {
            stopped = "goal_closed".into();
            break;
        };
        append_goal_event(
            &state,
            &id,
            GoalEvent::continued(next.clone()),
        )
        .await?;

        let prepared = match prepare_continue(&state, &id, body.run.clone()).await {
            Ok(prepared) => prepared,
            Err(err) => {
                failure = Some(err.message.clone());
                end_goal_with(&state, &id, GoalStatus::Blocked, failure.clone()).await?;
                stopped = "blocked".into();
                break;
            }
        };
        let PreparedResume {
            runtime,
            request,
            prior,
            prior_usage,
            cancellation,
            quota,
        } = prepared;
        let _guard = register_agent_cancellation(&state, &id, cancellation);
        let _steer_guard = request
            .steer
            .clone()
            .map(|steer| register_agent_steer(&state, &id, steer));
        let run = match drive_continue(runtime, request, prior, store.clone()).await {
            Ok(run) => run,
            Err(err) => {
                failure = Some(err.message.clone());
                quota.settle_agent().await;
                end_goal_with(&state, &id, GoalStatus::Blocked, failure.clone()).await?;
                stopped = "blocked".into();
                break;
            }
        };
        save_agent_run(&store, &run).await;
        quota
            .record_actual(run.usage.total().saturating_sub(prior_usage));
        quota.settle_agent().await;
        if !run.status.is_success() {
            failure = Some(
                run.error
                    .clone()
                    .unwrap_or_else(|| format!("本轮状态是 {:?}", run.status)),
            );
            rounds.push(GoalDriveRound {
                round: next.rounds,
                run_id: run.id.clone(),
                status: run.status,
                answer: None,
                error: failure.clone(),
            });
            end_goal_with(&state, &id, GoalStatus::Blocked, failure.clone()).await?;
            stopped = "blocked".into();
            break;
        }
        rounds.push(GoalDriveRound {
            round: next.rounds,
            run_id: run.id.clone(),
            status: run.status,
            answer: run.answer.clone(),
            error: None,
        });
    }

    let mut final_goal = read_goal(store, id.clone()).await?;
    if let Some(goal) = final_goal.as_ref()
        && goal.is_open()
        && goal.rounds >= goal.max_rounds
    {
        final_goal =
            end_goal_with(&state, &id, GoalStatus::Exhausted, Some("跑满 max_rounds".into()))
                .await?;
        stopped = "exhausted".into();
    }
    let view = goal_view(final_goal);
    Ok(Json(json!({
        "goal": view.goal,
        "next_action": view.next_action,
        "rounds": rounds,
        "stopped": stopped,
        "error": failure
    })))
}

/// 列出这条运行已经登记的压缩块。摘要可以进模型，块 id 用来取回原文。
pub async fn list_context(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Vec<dimworld_agent::context::Block>>, ApiError> {
    let store = agent_run_store(&state);
    let blocks = tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&id)?;
        journal
            .context_ledger()
            .map(|ledger| ledger.blocks().to_vec())
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取上下文块失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    Ok(Json(blocks))
}

#[derive(Debug, Deserialize)]
pub struct CreateGoalRequest {
    pub text: String,
    #[serde(default = "default_goal_rounds")]
    pub max_rounds: usize,
}

fn default_goal_rounds() -> usize {
    4
}

#[derive(Debug, Deserialize)]
pub struct EndGoalRequest {
    pub status: GoalStatus,
    #[serde(default)]
    pub reason: Option<String>,
    /// 可选乐观锁：调用方带上读到的版本，别人先改过就返回 409。
    #[serde(default)]
    pub expected_revision: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct GoalView {
    pub goal: Option<Goal>,
    pub next_action: Option<GoalAction>,
}

fn goal_view(goal: Option<Goal>) -> GoalView {
    GoalView {
        next_action: goal.as_ref().map(Goal::next_action),
        goal,
    }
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

/// 把一段已经闭合的日志区间压成可寻址块。`to_seq` 不能超过当前日志末尾。
pub async fn compress_context(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<CompressContextRequest>,
) -> Result<Json<dimworld_agent::context::Block>, ApiError> {
    if body.summary.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "摘要不能为空"));
    }
    if body.summary.len() > MAX_SUMMARY_BYTES {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            format!("摘要超过 {MAX_SUMMARY_BYTES} 字节"),
        ));
    }
    let store = agent_run_store(&state);
    let from = body.from_seq;
    let to = body.to_seq;
    let summary = body.summary;
    let messages = body.messages;
    let block = tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&id)?;
        journal.append_context(&id, from, to, &summary, messages)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入上下文块失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    Ok(Json(block))
}

pub async fn search_context(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Query(query): Query<ContextSearchQuery>,
) -> Result<Json<Vec<dimworld_agent::context::Hit>>, ApiError> {
    let store = agent_run_store(&state);
    let hits = tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&id)?;
        journal
            .context_ledger()
            .map(|ledger| ledger.search(&query.q))
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("检索上下文块失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    Ok(Json(hits))
}

/// 按块 id 取回原文。返回块覆盖范围内的 checkpoint 和插话，而不是让模型
/// 相信一段被压缩过的摘要；原文仍在 journal 里。
pub async fn get_context_block(
    State(state): State<Arc<ApiState>>,
    Path((id, block_id)): Path<(String, String)>,
) -> Result<Json<ContextRestore>, ApiError> {
    let store = agent_run_store(&state);
    let restored = tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&id)?;
        let block = journal.context_block(&block_id)?;
        let Some(block) = block else {
            return Ok::<Option<ContextRestore>, RunStoreError>(None);
        };
        let events = journal.read_events()?;
        let runs = events
            .iter()
            .filter(|event| block.covers(event.seq))
            .filter_map(|event| event.run.clone())
            .collect();
        let steers = events
            .iter()
            .filter(|event| block.covers(event.seq))
            .filter_map(|event| event.text.clone())
            .collect();
        Ok(Some(ContextRestore {
            block,
            runs,
            steers,
        }))
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("恢复上下文块失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    match restored {
        Some(restored) => Ok(Json(restored)),
        None => Err(ApiError::new(StatusCode::NOT_FOUND, "上下文块不存在")),
    }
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

struct ChatSearchTool {
    store: Store,
}

#[async_trait]
impl Tool for ChatSearchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "chat.search",
            "在当前数据目录里搜索单聊/群聊正文；query 为空时返回最近会话。",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "要搜索的正文关键词，可留空"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 20}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let query = arguments
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(8)
            .clamp(1, 20) as usize;
        let hits = if query.is_empty() {
            self.store.recent_chats(limit)
        } else {
            self.store.search_chats(&query, limit)
        }
        .map_err(|err| ToolError::Failed(err.to_string()))?;
        Ok(json!({"query": query, "count": hits.len(), "hits": hits}))
    }
}

struct MemorySearchTool {
    store: Store,
}

#[async_trait]
impl Tool for MemorySearchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "memory.search",
            "搜索全局、当前角色和当前会话的长期记忆；只读。",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "记忆关键词；留空返回高重要度记忆"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 20}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let query = arguments
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(8)
            .clamp(1, 20) as usize;
        let mut scopes = vec![MemoryScope::Global];
        if let Some(actor_id) = context.actor_id.as_deref().filter(|id| !id.is_empty()) {
            scopes.push(MemoryScope::Character {
                character_id: actor_id.to_string(),
            });
            if let Some(chat_id) = context.chat_id.as_deref().filter(|id| !id.is_empty()) {
                scopes.push(MemoryScope::Chat {
                    character_id: actor_id.to_string(),
                    chat_id: chat_id.to_string(),
                });
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut records = Vec::new();
        for scope in scopes {
            let items = self
                .store
                .load_memory(&scope)
                .map_err(|err| ToolError::Failed(err.to_string()))?;
            for item in items {
                if !seen.insert(item.id.clone()) {
                    continue;
                }
                let haystack = format!("{} {}", item.text, item.tags.join(" ")).to_lowercase();
                if query.is_empty() || haystack.contains(&query) {
                    records.push(item);
                }
            }
        }
        records.sort_by(|left, right| {
            right
                .importance
                .cmp(&left.importance)
                .then(right.updated_at_ms.cmp(&left.updated_at_ms))
        });
        records.truncate(limit);
        Ok(json!({"query": query, "count": records.len(), "records": records}))
    }
}

struct MemoryWriteTool {
    store: Store,
}

#[async_trait]
impl Tool for MemoryWriteTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "memory.write",
            "把一条明确的长期记忆写入当前会话/角色/全局记忆；写操作需要 allow_write。",
            json!({
                "type": "object",
                "properties": {
                    "text": {"type": "string", "description": "要记住的事实，尽量短而明确"},
                    "kind": {"type": "string", "enum": ["fact", "event", "relationship", "promise", "preference", "secret", "world_state", "summary"]},
                    "importance": {"type": "integer", "minimum": 0, "maximum": 100},
                    "subject": {"type": "string", "description": "可选：这条记忆关于谁"}
                },
                "required": ["text"]
            }),
            ToolPermission::Write,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let text = arguments
            .get("text")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| ToolError::InvalidArguments("text 不能为空".into()))?;
        let kind = arguments
            .get("kind")
            .and_then(Value::as_str)
            .map(memory_kind_from_str)
            .unwrap_or(MemoryKind::Fact);
        let importance = arguments
            .get("importance")
            .and_then(Value::as_u64)
            .unwrap_or(60)
            .min(100) as u8;
        let subject = arguments
            .get("subject")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let (scope, source) = match (
            context.actor_id.as_deref().filter(|id| !id.is_empty()),
            context.chat_id.as_deref().filter(|id| !id.is_empty()),
        ) {
            (Some(actor_id), Some(chat_id)) => (
                MemoryScope::Chat {
                    character_id: actor_id.to_string(),
                    chat_id: chat_id.to_string(),
                },
                MemorySource {
                    chat_kind: "chat".into(),
                    character_id: Some(actor_id.to_string()),
                    chat_id: chat_id.to_string(),
                    ..Default::default()
                },
            ),
            (Some(actor_id), None) => (
                MemoryScope::Character {
                    character_id: actor_id.to_string(),
                },
                MemorySource {
                    chat_kind: "character".into(),
                    character_id: Some(actor_id.to_string()),
                    ..Default::default()
                },
            ),
            _ => (MemoryScope::Global, MemorySource::default()),
        };
        let saved = self
            .store
            .save_memory_record(&MemoryRecord {
                scope,
                subject,
                kind,
                text: text.to_string(),
                importance,
                confidence: 0.8,
                visibility: MemoryVisibility::Shared,
                source,
                ..Default::default()
            })
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        Ok(json!({
            "id": saved.id,
            "scope": saved.scope,
            "kind": saved.kind,
            "text": saved.text
        }))
    }
}

fn memory_kind_from_str(value: &str) -> MemoryKind {
    match value {
        "event" => MemoryKind::Event,
        "relationship" => MemoryKind::Relationship,
        "promise" => MemoryKind::Promise,
        "preference" => MemoryKind::Preference,
        "secret" => MemoryKind::Secret,
        "world_state" => MemoryKind::WorldState,
        "summary" => MemoryKind::Summary,
        _ => MemoryKind::Fact,
    }
}

/// 当规划提示词为控制上下文而截断 observation 时，模型可以按步号取回完整输出。
/// 只读当前 run，且 step 从 1 开始；不能跨 run 访问。
struct ObservationReadTool {
    store: FileAgentRunStore,
}

#[async_trait]
impl Tool for ObservationReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "observation.read",
            "读取当前运行某一步的完整工具 observation。只有规划提示词提示“输出已截断”时才需要调用；step 从 1 开始。",
            json!({
                "type": "object",
                "properties": {
                    "step": {"type": "integer", "minimum": 1, "description": "步骤号，从 1 开始"}
                },
                "required": ["step"]
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        if context.run_id.trim().is_empty() {
            return Err(ToolError::Failed(
                "当前运行没有 run_id，无法读取轨迹".into(),
            ));
        }
        let step = arguments
            .get("step")
            .and_then(Value::as_u64)
            .filter(|step| *step >= 1)
            .ok_or_else(|| ToolError::InvalidArguments("step 必须是大于等于 1 的整数".into()))?
            as usize;
        let store = self.store.clone();
        let run_id = context.run_id.clone();
        let run = tokio::task::spawn_blocking(move || store.get(&run_id))
            .await
            .map_err(|err| ToolError::Failed(format!("读取运行轨迹任务失败: {err}")))?
            .map_err(|err| ToolError::Failed(err.to_string()))?
            .ok_or_else(|| ToolError::Failed("当前运行轨迹尚未落盘，请稍后重试".into()))?;
        let step_data = run
            .steps
            .iter()
            .find(|step_data| step_data.index + 1 == step)
            .ok_or_else(|| ToolError::Failed(format!("第 {step} 步不存在")))?;
        Ok(json!({
            "step": step,
            "action": step_data.action,
            "observation": step_data.observation,
            "error": step_data.error,
        }))
    }
}

struct ContextSearchTool {
    store: FileAgentRunStore,
}

#[async_trait]
impl Tool for ContextSearchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "context.search",
            "搜索当前运行已登记的上下文压缩块摘要；命中的 id 可用 context.restore 取回原文。",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "摘要关键词；空表示列出全部块"}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        if context.run_id.trim().is_empty() {
            return Err(ToolError::Failed(
                "当前运行没有 run_id，无法检索上下文".into(),
            ));
        }
        let query = arguments
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let store = self.store.clone();
        let run_id = context.run_id.clone();
        let search_query = query.clone();
        let hits = tokio::task::spawn_blocking(move || {
            let journal = store.journal_for(&run_id)?;
            journal
                .context_ledger()
                .map(|ledger| ledger.search(&search_query))
        })
        .await
        .map_err(|err| ToolError::Failed(format!("检索上下文任务失败: {err}")))?
        .map_err(|err| ToolError::Failed(err.to_string()))?;
        Ok(json!({"query": query, "count": hits.len(), "hits": hits}))
    }
}

struct ContextRestoreTool {
    store: FileAgentRunStore,
}

#[async_trait]
impl Tool for ContextRestoreTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "context.restore",
            "按块 id 取回被压缩区间的 checkpoint 与插话原文；原文来自只追加日志，不是摘要。",
            json!({
                "type": "object",
                "properties": {
                    "block_id": {"type": "string", "description": "context.search 返回的块 id"}
                },
                "required": ["block_id"]
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        if context.run_id.trim().is_empty() {
            return Err(ToolError::Failed(
                "当前运行没有 run_id，无法恢复上下文".into(),
            ));
        }
        let block_id = arguments
            .get("block_id")
            .and_then(Value::as_str)
            .filter(|id| !id.trim().is_empty())
            .ok_or_else(|| ToolError::InvalidArguments("block_id 不能为空".into()))?
            .to_string();
        let store = self.store.clone();
        let run_id = context.run_id.clone();
        let lookup_id = block_id.clone();
        let restored = tokio::task::spawn_blocking(move || {
            let journal = store.journal_for(&run_id)?;
            let block = journal.context_block(&lookup_id)?;
            let Some(block) = block else {
                return Ok::<Option<Value>, RunStoreError>(None);
            };
            let events = journal.read_events()?;
            let runs = events
                .iter()
                .filter(|event| block.covers(event.seq))
                .filter_map(|event| event.run.clone())
                .collect::<Vec<_>>();
            let steers = events
                .iter()
                .filter(|event| block.covers(event.seq))
                .filter_map(|event| event.text.clone())
                .collect::<Vec<_>>();
            Ok(Some(
                json!({"block": block, "runs": runs, "steers": steers}),
            ))
        })
        .await
        .map_err(|err| ToolError::Failed(format!("恢复上下文任务失败: {err}")))?
        .map_err(|err| ToolError::Failed(err.to_string()))?;
        restored.ok_or_else(|| ToolError::Failed(format!("上下文块不存在: {block_id}")))
    }
}

struct DiceRollTool;
#[async_trait]
impl Tool for DiceRollTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "dice.roll",
            "掷骰子。支持多颗、多面，返回每颗点数和总和。",
            json!({
                "type": "object",
                "properties": {
                    "sides": {"type": "integer", "minimum": 2, "maximum": 1000},
                    "count": {"type": "integer", "minimum": 1, "maximum": 20}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let sides = arguments
            .get("sides")
            .and_then(Value::as_u64)
            .unwrap_or(20)
            .clamp(2, 1000);
        let count = arguments
            .get("count")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .clamp(1, 20) as usize;
        let mut seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        let mut rolls = Vec::with_capacity(count);
        for _ in 0..count {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            rolls.push(seed % sides + 1);
        }
        let total: u64 = rolls.iter().sum();
        Ok(json!({
            "notation": format!("{count}d{sides}"),
            "rolls": rolls,
            "total": total
        }))
    }
}

fn agent_run_store(state: &ApiState) -> FileAgentRunStore {
    FileAgentRunStore::new(state.engine.store.root().join("agent_runs"))
}

/// 稳定上下文预算：默认 32k，可被角色设置或环境变量覆盖。
/// 刻意不默认 1M——大窗口只是把“什么时候该忘”推迟到更贵的一步。
fn agent_context_budget(max_context: Option<usize>) -> usize {
    std::env::var("DIMWORLD_AGENT_CONTEXT_TOKENS")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|tokens| *tokens >= 2_048)
        .or(max_context)
        .unwrap_or(DEFAULT_CONTEXT_BUDGET_TOKENS)
}

/// 用同一条模型连接做记忆整理。摘要失败不吞掉：运行层会收到 Err 并写
/// `summary-error`，原文仍然在日志和轨迹里。
struct LlmContextCompactor {
    model: Arc<dyn dimworld_llm::ModelPort>,
    model_name: String,
}

#[async_trait::async_trait]
impl ContextCompactor for LlmContextCompactor {
    async fn summarize(&self, request: &CompactionRequest) -> Result<String, String> {
        let mut transcript = String::new();
        if let Some(note) = request.prior_note.as_deref().filter(|note| !note.trim().is_empty()) {
            transcript.push_str("【之前已经整理过的笔记】\n");
            transcript.push_str(note.trim());
            transcript.push_str("\n\n");
        }
        for step in &request.steps {
            transcript.push_str(&format!("第 {} 步：", step.index + 1));
            if let Some(thought) = step.thought.as_deref().filter(|text| !text.trim().is_empty()) {
                transcript.push_str(&format!("（想法）{}\n", clip_text(thought, 300)));
            }
            match &step.action {
                dimworld_agent::AgentAction::Tool { name, arguments } => {
                    transcript.push_str(&format!("调用 {name} {}\n", clip_text(&arguments.to_string(), 400)));
                }
                dimworld_agent::AgentAction::Finish { answer } => {
                    transcript.push_str(&format!("给出答复：{}\n", clip_text(answer, 400)));
                }
                dimworld_agent::AgentAction::Invalid { message } => {
                    transcript.push_str(&format!("无效决策：{}\n", clip_text(message, 200)));
                }
                dimworld_agent::AgentAction::Denied { name, reason } => {
                    transcript.push_str(&format!("被拒绝 {name}：{}\n", clip_text(reason, 200)));
                }
                dimworld_agent::AgentAction::ToolBatch { calls } => {
                    let names = calls
                        .iter()
                        .map(|call| call.name.as_str())
                        .collect::<Vec<_>>()
                        .join("、");
                    transcript.push_str(&format!("并行调用 {names}\n"));
                }
            }
            if let Some(observation) = step.observation.as_ref() {
                transcript.push_str(&format!(
                    "结果：{}\n",
                    clip_text(&observation.to_string(), 1_200)
                ));
            }
            if let Some(error) = step.error.as_deref() {
                transcript.push_str(&format!("错误：{}\n", clip_text(error, 300)));
            }
            transcript.push('\n');
        }
        if transcript.trim().is_empty() {
            return Err("没有可压缩的步骤".into());
        }
        let user = format!(
            "目标：\n{}\n\n需要整理的时间段：第 {} 步到第 {} 步\n\n{}\n请把这些步骤压成一段给后续对话使用的笔记。",
            request.goal.trim(),
            request.from_step + 1,
            request.to_step,
            transcript
        );
        let chat = ChatRequest {
            model: self.model_name.clone(),
            messages: vec![
                InMessage::new(
                    "system",
                    "你是长期记忆整理器。把给定时段压成 300–600 字的中文笔记，只保留后续还会用到的事实：\
                     人物与称呼、地点、承诺与约定、未解决的冲突、关键物件、数字与专有名词、已经失败的尝试。\
                     不要编造，不要评价文风，不要复述原句。用陈述句分条写，每条一行。",
                ),
                InMessage::new("user", user),
            ],
            max_tokens: Some(900),
            temperature: 0.2,
            ..ChatRequest::default()
        };
        let mut stream = self.model.stream_chat(chat).await.map_err(|err| err.to_string())?;
        let mut content = String::new();
        while let Some(chunk) = stream.next().await {
            match chunk.map_err(|err| err.to_string())? {
                ChatDelta::Content(text) => content.push_str(&text),
                ChatDelta::Reasoning(_) | ChatDelta::ToolCall(_) | ChatDelta::Usage(_) => {}
            }
        }
        let content = content.trim();
        if content.is_empty() {
            return Err("摘要模型返回空内容".into());
        }
        Ok(content.to_string())
    }
}

fn clip_text(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let clipped: String = text.chars().take(max_chars).collect();
    format!("{clipped}…")
}

/// 给 runtime 装上 P0 内核护栏：自动压缩 + 大输出落盘。
fn with_kernel_guards(
    state: &ApiState,
    runtime: AgentRuntime,
    role_profile: &AgentRoleProfile,
) -> AgentRuntime {
    let budget = agent_context_budget(role_profile.max_context);
    let model_name = role_profile
        .model
        .clone()
        .unwrap_or_else(|| state.engine.config.model.clone());
    let compactor = Arc::new(LlmContextCompactor {
        model: Arc::clone(&state.engine.model),
        model_name,
    });
    runtime
        .with_compaction(CompactionConfig::new(budget), compactor)
        .with_spill_dir(state.engine.store.root().join("agent_spill"))
}

fn context_character_chat(context: &ToolContext) -> Result<(String, String), ToolError> {
    let character = context
        .actor_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ToolError::InvalidArguments("当前运行没有角色上下文，请从具体角色会话里发起".into())
        })?;
    let chat = context
        .chat_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ToolError::InvalidArguments("当前运行没有会话上下文，请从具体会话里发起".into())
        })?;
    Ok((character.to_string(), chat.to_string()))
}

fn optional_text_arg(arguments: &Value, key: &str) -> Option<String> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn text_list_arg(arguments: &Value, key: &str) -> Result<Option<Vec<String>>, ToolError> {
    let Some(value) = arguments.get(key) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(Some(Vec::new()));
    }
    let Some(items) = value.as_array() else {
        return Err(ToolError::InvalidArguments(format!(
            "{key} 必须是字符串数组"
        )));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(text) = item.as_str() else {
            return Err(ToolError::InvalidArguments(format!(
                "{key} 必须是字符串数组"
            )));
        };
        let text = text.trim();
        if !text.is_empty() {
            out.push(text.to_string());
        }
    }
    Ok(Some(out))
}

/// 读取世界书条目。世界名由调用方指定，缺省使用当前世界；只读。
struct WorldBookReadTool {
    store: Store,
    default_world: String,
}

#[async_trait]
impl Tool for WorldBookReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "worldbook.read",
            "读取当前世界或指定世界的世界书条目，可按关键词过滤；只读，不会修改世界书。",
            json!({
                "type": "object",
                "properties": {
                    "world": {"type": "string", "description": "世界名；省略时读取当前世界"},
                    "query": {"type": "string", "description": "在关键词、备注和正文里过滤"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 30},
                    "include_disabled": {"type": "boolean", "description": "是否包含已禁用条目，默认 false"}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let world =
            optional_text_arg(&arguments, "world").unwrap_or_else(|| self.default_world.clone());
        if !self.store.world_exists(&world) {
            return Err(ToolError::Failed(format!("世界书 {world} 不存在")));
        }
        let query = optional_text_arg(&arguments, "query").map(|value| value.to_lowercase());
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(12)
            .clamp(1, 30) as usize;
        let include_disabled = arguments
            .get("include_disabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let book = self
            .store
            .load_world(&world)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let total = book.entries.len();
        let mut entries: Vec<_> = book
            .entries
            .into_iter()
            .filter(|(_, entry)| include_disabled || !entry.disable)
            .filter(|(_, entry)| {
                let Some(query) = query.as_deref() else {
                    return true;
                };
                entry.key.join(" ").to_lowercase().contains(query)
                    || entry.keysecondary.join(" ").to_lowercase().contains(query)
                    || entry.comment.to_lowercase().contains(query)
                    || entry.content.to_lowercase().contains(query)
            })
            .collect();
        let matched = entries.len();
        entries.sort_by(|left, right| {
            left.1
                .order
                .cmp(&right.1.order)
                .then_with(|| left.0.cmp(&right.0))
        });
        entries.truncate(limit);
        let entries: Vec<Value> = entries
            .into_iter()
            .map(|(id, entry)| json!({"id": id, "entry": entry}))
            .collect();
        Ok(json!({
            "world": world,
            "total": total,
            "matched": matched,
            "count": entries.len(),
            "entries": entries
        }))
    }
}

/// 读取角色卡。角色 id 缺省取当前运行的角色；只读。
struct CharacterReadTool {
    store: Store,
}

#[async_trait]
impl Tool for CharacterReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "character.read",
            "读取角色的完整角色卡（人设、开场白、示例对话、系统提示等）；只读。",
            json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "角色 id；省略时读取当前角色"}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let id = optional_text_arg(&arguments, "id")
            .or_else(|| context.actor_id.clone())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                ToolError::InvalidArguments("缺少角色 id，且当前运行没有角色上下文".into())
            })?;
        let card = self
            .store
            .load_character(&id)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        Ok(json!({"id": id, "character": card}))
    }
}

/// 读取当前会话的场景快照。场景是聊天 header 的一部分，不占聊天正文。
struct SceneReadTool {
    store: Store,
}

#[async_trait]
impl Tool for SceneReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "scene.read",
            "读取当前会话的场景状态（故事日、时段、地点、在场角色、近期事件、备注、已排期的世界节拍）；只读。",
            json!({"type": "object", "properties": {}}),
            ToolPermission::Read,
        )
    }

    async fn call(&self, _arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let (character, chat_id) = context_character_chat(context)?;
        let chat = self
            .store
            .load_chat(&character, &chat_id)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let scene = chat.scene_state().unwrap_or_default();
        let story_time = chat.settings().story_time_enabled;
        Ok(json!({
            "character": character,
            "chat": chat_id,
            "exists": self.store.chat_exists(&character, &chat_id),
            "scene": scene,
            "story_time": if story_time { json!(scene.story_time_label()) } else { Value::Null },
            "pending_beats": if story_time { crate::director::pending_beats_view(&chat) } else { Vec::<Value>::new() },
            "rendered": scene.render_with_time(story_time),
            "empty": scene.is_empty()
        }))
    }
}

/// 更新当前会话的场景快照。只做局部覆盖，未提供的字段保持原值。
struct SceneUpdateTool {
    store: Store,
}

#[async_trait]
impl Tool for SceneUpdateTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "scene.update",
            "更新当前会话的场景状态。未提供的字段保持原值；day 传 null 清除，字符串传空串清除，数组传 [] 清除。advance_minutes 推进故事时钟（换场、等待、睡一觉都该用），返回推进前后的时间标签。写操作需要 allow_write。",
            json!({
                "type": "object",
                "properties": {
                    "day": {"type": ["number", "null"], "description": "故事内天数；null 表示清除"},
                    "time_of_day": {"type": "string", "description": "时段，如“清晨”“午夜前”"},
                    "weather": {"type": "string", "description": "当前地点的天气短句，如“细雨转急”“起了白雾”；空串清除，换地点时会自动恢复当地天气"},
                    "advance_minutes": {"type": "integer", "minimum": 1, "maximum": 44640, "description": "故事时钟向前推进多少分钟；跨午夜会自动涨一天"},
                    "location": {"type": "string", "description": "当前地点"},
                    "present": {"type": "array", "items": {"type": "string"}, "description": "在场角色 id；传 [] 清空"},
                    "recent_events": {"type": "array", "items": {"type": "string"}, "description": "近期事件；传 [] 清空"},
                    "append_event": {"type": "string", "description": "追加一条近期事件，保留最近 20 条"},
                    "notes": {"type": "string", "description": "场景备注"},
                    "reset": {"type": "boolean", "description": "先清空整个场景，再应用本次字段"}
                }
            }),
            ToolPermission::Write,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let (character, chat_id) = context_character_chat(context)?;
        if !self.store.chat_exists(&character, &chat_id) {
            return Err(ToolError::Failed(format!(
                "会话 {character}/{chat_id} 不存在，不能更新场景"
            )));
        }
        let mut chat = self
            .store
            .load_chat(&character, &chat_id)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let mut scene = if arguments
            .get("reset")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            SceneState::default()
        } else {
            chat.scene_state().unwrap_or_default()
        };
        if let Some(value) = arguments.get("day") {
            if value.is_null() {
                scene.day = None;
            } else if let Some(day) = value.as_f64() {
                scene.day = Some(day);
            } else {
                return Err(ToolError::InvalidArguments("day 必须是数字或 null".into()));
            }
        }
        if arguments.get("time_of_day").is_some() {
            scene.time_of_day = optional_text_arg(&arguments, "time_of_day").unwrap_or_default();
        }
        if arguments.get("location").is_some() {
            scene.location = optional_text_arg(&arguments, "location").unwrap_or_default();
            // 换地点先恢复当地天气，再允许本调用用 weather 覆盖它。
            scene.adopt_location_weather();
        }
        if arguments.get("weather").is_some() {
            let weather = optional_text_arg(&arguments, "weather").unwrap_or_default();
            if weather.trim().is_empty() {
                scene.clear_weather_at(&scene.location.clone());
            } else {
                let place = scene.location.clone();
                scene.set_weather_at(&place, &weather);
            }
        }
        if let Some(present) = text_list_arg(&arguments, "present")? {
            scene.present = present;
        }
        if let Some(events) = text_list_arg(&arguments, "recent_events")? {
            scene.recent_events = events;
        }
        if let Some(event) = optional_text_arg(&arguments, "append_event") {
            scene.recent_events.push(event);
            let keep_from = scene.recent_events.len().saturating_sub(20);
            scene.recent_events.drain(..keep_from);
        }
        if arguments.get("notes").is_some() {
            scene.notes = optional_text_arg(&arguments, "notes").unwrap_or_default();
        }
        // 手工写了 day/time_of_day 时以文字为准重建时钟；只给 advance_minutes
        // 时才按分钟推进。两件事都做时先对齐文字，再往前推。
        let story_time = chat.settings().story_time_enabled;
        if story_time && (arguments.get("day").is_some() || arguments.get("time_of_day").is_some()) {
            scene.clock_minutes = 0;
            let clock = scene.story_clock();
            let provided_text = arguments.get("time_of_day").is_some();
            scene.set_story_clock(clock);
            // 作者写的“午夜前”“天快亮”比标准时段更有味道，能认出来就保留原文。
            if provided_text {
                scene.time_of_day = optional_text_arg(&arguments, "time_of_day").unwrap_or_default();
            }
        }
        let clock_shift = if !story_time {
            None
        } else {
            match arguments.get("advance_minutes") {
                None | Some(Value::Null) => None,
                Some(value) => {
                    let minutes = value.as_u64().ok_or_else(|| {
                        ToolError::InvalidArguments("advance_minutes 必须是正整数".into())
                    })?;
                    if minutes == 0 || minutes > 44_640 {
                        return Err(ToolError::InvalidArguments(
                            "advance_minutes 必须在 1 到 44640（31 天）之间".into(),
                        ));
                    }
                    Some(scene.advance_story_clock(minutes as u32))
                }
            }
        };
        scene.updated_at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_millis() as u64)
            .unwrap_or_default();
        chat.set_scene_state(&scene);
        // 时间被推过某个世界节拍时当场触发；触发文本已写进 scene.recent_events。
        let fired_beats = crate::director::drain_due_beats(&mut chat);
        let scene = chat.scene_state().unwrap_or(scene);
        self.store
            .save_chat(&character, &chat_id, &chat)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        Ok(json!({
            "updated": true,
            "character": character,
            "chat": chat_id,
            "scene": scene,
            "story_time": if story_time { json!(scene.story_time_label()) } else { Value::Null },
            "clock_shift": clock_shift,
            "fired_beats": fired_beats,
            "rendered": scene.render_with_time(story_time),
            "empty": scene.is_empty()
        }))
    }
}

/// 生成摘要候选，不写回聊天。需要落库时交给 memory.write。
struct SummaryCreateTool {
    state: Arc<ApiState>,
}

#[async_trait]
impl Tool for SummaryCreateTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "summary.create",
            "把当前会话较早的消息压缩成一段长期摘要候选；只返回候选文本，不写回聊天。需要保存时再用 memory.write。",
            json!({
                "type": "object",
                "properties": {
                    "keep_recent": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 50,
                        "description": "保留最近多少条消息不进摘要，默认 6"
                    }
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let (character, chat_id) = context_character_chat(context)?;
        let keep_recent = arguments
            .get("keep_recent")
            .and_then(Value::as_u64)
            .unwrap_or(6)
            .clamp(1, 50) as usize;
        let summary = self
            .state
            .engine
            .summarize_memory(&character, &chat_id, keep_recent)
            .await
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        Ok(json!({
            "character": character,
            "chat": chat_id,
            "summary": summary.summary,
            "covered_messages": summary.covered_messages,
            "total_messages": summary.total_messages,
            "keep_recent": summary.keep_recent,
            "saved": false,
            "note": "摘要只是候选，未写回聊天；需要保存时调用 memory.write"
        }))
    }
}

mod env;
pub(crate) mod jobs;
mod media;
pub(crate) use media::*;

struct BrowserTool {
    state: Arc<ApiState>,
    workspace: Workspace,
    action: &'static str,
}

#[async_trait]
impl Tool for BrowserTool {
    fn spec(&self) -> ToolSpec {
        let (description, schema, permission, capabilities) = match self.action {
            "open" => (
                "在受控的无头 Chrome 中打开网页，返回标题、正文摘要和可交互元素；用户可在 /browser 页面看到同一会话，后续可用 browser.click / browser.type / browser.scroll 继续操作。",
                json!({
                    "type": "object",
                    "properties": {"url": {"type": "string", "description": "要打开的 http/https 地址"}},
                    "required": ["url"]
                }),
                ToolPermission::Read,
                vec![ToolCapability::Network, ToolCapability::Process],
            ),
            "snapshot" => (
                "读取当前无头 Chrome 页面：标题、地址、正文摘要和带 CSS selector 的按钮/链接/输入框。",
                json!({"type": "object", "properties": {}}),
                ToolPermission::Read,
                vec![ToolCapability::Network, ToolCapability::Process],
            ),
            "click" => (
                "点击当前页面中匹配 CSS selector 的元素，返回点击后的地址。",
                json!({
                    "type": "object",
                    "properties": {"selector": {"type": "string", "description": "CSS selector"}},
                    "required": ["selector"]
                }),
                ToolPermission::Write,
                vec![ToolCapability::Network, ToolCapability::Process],
            ),
            "type" => (
                "聚焦 CSS selector 对应的输入框并填入文本；submit=true 时提交所在表单。",
                json!({
                    "type": "object",
                    "properties": {
                        "selector": {"type": "string", "description": "CSS selector"},
                        "text": {"type": "string", "description": "要填入的文本"},
                        "submit": {"type": "boolean", "description": "是否提交表单，默认 false"}
                    },
                    "required": ["selector", "text"]
                }),
                ToolPermission::Write,
                vec![ToolCapability::Network, ToolCapability::Process],
            ),
            "scroll" => (
                "纵向滚动当前页面一屏；dy 为正向下、为负向上，省略时默认向下 600 像素。",
                json!({
                    "type": "object",
                    "properties": {
                        "dy": {"type": "number", "description": "滚动像素，正数向下，负数向上，默认 600"},
                        "x": {"type": "number", "description": "可选，滚轮位置 CSS 像素 X；省略时页面中心"},
                        "y": {"type": "number", "description": "可选，滚轮位置 CSS 像素 Y；省略时页面中心"}
                    }
                }),
                ToolPermission::Read,
                vec![ToolCapability::Network, ToolCapability::Process],
            ),
            "screenshot" => (
                "截取当前页面可视区域，保存到 Agent 工作区；path 省略时自动写入 browser/ 目录。",
                json!({
                    "type": "object",
                    "properties": {"path": {"type": "string", "description": "可选，相对 Agent 工作区的 png 路径"}}
                }),
                ToolPermission::Write,
                vec![
                    ToolCapability::Network,
                    ToolCapability::Process,
                    ToolCapability::Filesystem,
                ],
            ),
            _ => (
                "关闭当前无头 Chrome 浏览器。",
                json!({"type": "object", "properties": {}}),
                ToolPermission::Write,
                vec![ToolCapability::Process],
            ),
        };
        ToolSpec::new(
            format!("browser.{}", self.action),
            description,
            schema,
            permission,
        )
        .with_capabilities(capabilities)
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        crate::system::require_extension(&self.state, "browser")
            .map_err(|err| ToolError::Failed(err.message().to_string()))?;
        let service = self
            .state
            .services
            .browser
            .as_ref()
            .ok_or_else(|| ToolError::Failed("未配置浏览器自动化".into()))?;
        if self.action != "open" && self.action != "close" {
            guard_browser_current_page(&self.state, service.as_ref(), false).await?;
        }
        let mut request = dimworld_services::BrowserRequest {
            action: self.action.to_string(),
            ..Default::default()
        };
        match self.action {
            "open" => {
                let url = optional_text_arg(&arguments, "url")
                    .ok_or_else(|| ToolError::InvalidArguments("url 不能为空".into()))?;
                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    return Err(ToolError::InvalidArguments(
                        "browser.open 只接受 http/https 地址".into(),
                    ));
                }
                // 与 web.fetch 共用同一套公网地址校验。这里不继承页面内置
                // 浏览器的本地调试开关：Agent 看到的网页内容不可信，不能
                // 让它借浏览器读取回环、私网或带凭据的地址。
                let parsed = url::Url::parse(&url)
                    .map_err(|error| ToolError::InvalidArguments(format!("无效地址：{error}")))?;
                crate::agent_general::ensure_public_url(&parsed).await?;
                request.url = Some(url);
            }
            "click" | "type" => {
                request.selector = Some(
                    optional_text_arg(&arguments, "selector")
                        .ok_or_else(|| ToolError::InvalidArguments("selector 不能为空".into()))?,
                );
                if self.action == "type" {
                    request.text = Some(
                        optional_text_arg(&arguments, "text")
                            .ok_or_else(|| ToolError::InvalidArguments("text 不能为空".into()))?,
                    );
                    request.submit = arguments
                        .get("submit")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                }
            }
            "scroll" => {
                request.dy = Some(
                    arguments
                        .get("dy")
                        .and_then(Value::as_f64)
                        .filter(|value| value.is_finite() && *value != 0.0)
                        .unwrap_or(600.0),
                );
                if let (Some(x), Some(y)) = (
                    arguments
                        .get("x")
                        .and_then(Value::as_f64)
                        .filter(|value| value.is_finite()),
                    arguments
                        .get("y")
                        .and_then(Value::as_f64)
                        .filter(|value| value.is_finite()),
                ) {
                    request.x = Some(x);
                    request.y = Some(y);
                }
            }
            "screenshot" => {
                let path = if let Some(raw) = optional_text_arg(&arguments, "path") {
                    let path = self.workspace.resolve(&raw, true)?;
                    if path.extension().and_then(|value| value.to_str()) != Some("png") {
                        return Err(ToolError::InvalidArguments(
                            "screenshot 路径必须以 .png 结尾".into(),
                        ));
                    }
                    path
                } else {
                    let dir = self.workspace.root.join("browser");
                    std::fs::create_dir_all(&dir)
                        .map_err(|err| ToolError::Failed(format!("创建截图目录失败: {err}")))?;
                    dir.join(format!("{}.png", uuid::Uuid::new_v4()))
                };
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|err| ToolError::Failed(format!("创建截图目录失败: {err}")))?;
                }
                request.path = Some(path);
            }
            _ => {}
        }
        let result = service
            .run(request)
            .await
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let mut value = result.value;
        guard_browser_result(&self.state, service.as_ref(), &value, false).await?;
        if self.action == "screenshot" {
            let display = value
                .get("path")
                .and_then(Value::as_str)
                .map(|path| self.workspace.display(std::path::Path::new(path)));
            if let (Some(display), Some(object)) = (display, value.as_object_mut()) {
                object.insert("path".into(), Value::String(display));
            }
        }
        Ok(value)
    }
}

fn workspace_file(workspace: &Workspace, raw: &str) -> Result<std::path::PathBuf, ToolError> {
    let path = workspace.resolve(raw, false)?;
    let metadata = std::fs::metadata(&path)
        .map_err(|err| ToolError::Failed(format!("读取文件信息失败: {err}")))?;
    if !metadata.is_file() {
        return Err(ToolError::InvalidArguments("path 必须是文件".into()));
    }
    Ok(path)
}

fn build_registry(state: &Arc<ApiState>) -> Result<ToolRegistry, ApiError> {
    let mut registry = ToolRegistry::new();
    let mcp_tools = state
        .mcp_tools
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for tool in state.agent_tools.iter().chain(mcp_tools.iter()) {
        registry
            .register(Arc::clone(tool))
            .map_err(agent_config_error)?;
    }
    drop(mcp_tools);
    let store = state.engine.store.clone();
    let media_workspace = Workspace::new(state.agent_workspace.clone())
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err))?;
    let mut builtins: Vec<Arc<dyn Tool>> = vec![
        Arc::new(ObservationReadTool {
            store: agent_run_store(state),
        }),
        Arc::new(ContextSearchTool {
            store: agent_run_store(state),
        }),
        Arc::new(ContextRestoreTool {
            store: agent_run_store(state),
        }),
        Arc::new(ChatSearchTool {
            store: store.clone(),
        }),
        Arc::new(MemorySearchTool {
            store: store.clone(),
        }),
        Arc::new(MemoryWriteTool {
            store: store.clone(),
        }),
        Arc::new(WorldBookReadTool {
            store: store.clone(),
            default_world: state.engine.config.world_name.clone(),
        }),
        Arc::new(CharacterReadTool {
            store: store.clone(),
        }),
        Arc::new(SceneReadTool {
            store: store.clone(),
        }),
        Arc::new(SceneUpdateTool {
            store: store.clone(),
        }),
        Arc::new(SummaryCreateTool {
            state: Arc::clone(state),
        }),
        Arc::new(DiceRollTool),
    ];
    builtins.extend(crate::agent_creator::creator_tools(
        store.clone(),
        state.engine.config.world_name.clone(),
    ));
    builtins.extend(
        crate::agent_general::general_tools(&state.agent_workspace)
            .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err))?,
    );
    builtins.extend(
        crate::agent_coding::coding_tools(&state.agent_workspace)
            .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err))?,
    );
    // 媒体工具只在服务端真的配置了端口时出现，避免目录里挂一堆必然 503 的空工具。
    if state.services.image.is_some() && state.extensions.is_enabled("image") {
        builtins.push(Arc::new(ImageGenerateTool {
            state: Arc::clone(state),
        }));
    }
    if state.services.tts.is_some() && state.extensions.is_enabled("tts") {
        builtins.push(Arc::new(TtsSpeakTool {
            state: Arc::clone(state),
        }));
    }
    if state.extensions.is_enabled("translate") {
        builtins.push(Arc::new(TranslateTool {
            state: Arc::clone(state),
        }));
    }
    if state.services.image.is_some() && state.extensions.is_enabled("image") {
        builtins.push(Arc::new(ImageEditTool {
            state: Arc::clone(state),
            workspace: media_workspace.clone(),
        }));
    }
    if state.services.transcription.is_some() && state.extensions.is_enabled("asr") {
        builtins.push(Arc::new(AsrTranscribeTool {
            state: Arc::clone(state),
            workspace: media_workspace.clone(),
        }));
    }
    if state.services.ocr.is_some() && state.extensions.is_enabled("ocr") {
        builtins.push(Arc::new(OcrExtractTool {
            state: Arc::clone(state),
            workspace: media_workspace.clone(),
        }));
    }
    if state.services.browser.is_some() && state.extensions.is_enabled("browser") {
        for action in [
            "open",
            "snapshot",
            "click",
            "type",
            "scroll",
            "screenshot",
            "close",
        ] {
            builtins.push(Arc::new(BrowserTool {
                state: Arc::clone(state),
                workspace: media_workspace.clone(),
                action,
            }));
        }
    }
    for tool in builtins {
        let name = tool.spec().name;
        if registry.contains(&name) {
            continue;
        }
        registry.register(tool).map_err(agent_config_error)?;
    }
    Ok(registry)
}

fn agent_config_error(err: dimworld_agent::AgentError) -> ApiError {
    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string())
}

fn profile_allows(profile: AgentToolProfile, name: &str) -> bool {
    if !is_builtin_tool(name) {
        // Watch 是项目值守，不能因为 MCP/动态工具不在内建清单里就放行；
        // 否则外部工具可能绕过文件/命令限制。其他画像仍保留动态工具。
        return !matches!(
            profile,
            AgentToolProfile::Watch | AgentToolProfile::WatchWrite
        );
    }
    match profile {
        AgentToolProfile::All => true,
        AgentToolProfile::Roleplay => matches!(
            name,
            "chat.search"
                | "memory.search"
                | "memory.write"
                | "worldbook.read"
                | "character.read"
                | "scene.read"
                | "scene.update"
                | "summary.create"
                | "dice.roll"
                | "observation.read"
                | "context.search"
                | "context.restore"
                | "rag.search"
        ),
        AgentToolProfile::Creator => matches!(
            name,
            "chat.search"
                | "memory.search"
                | "memory.write"
                | "memory.consolidate"
                | "worldbook.read"
                | "worldbook.patch"
                | "character.read"
                | "character.patch"
                | "scene.read"
                | "story.check"
                | "rag.search"
                | "chapter.read"
                | "chapter.patch"
                | "outline.patch"
                | "summary.create"
                | "dice.roll"
                | "observation.read"
                | "context.search"
                | "context.restore"
                | "image.generate"
                | "image.edit"
                | "tts.speak"
                | "translate"
                | "asr.transcribe"
                | "ocr.extract"
        ),
        AgentToolProfile::Engineering => matches!(
            name,
            "file.list"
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
                | "browser.open"
                | "browser.snapshot"
                | "browser.click"
                | "browser.type"
                | "browser.scroll"
                | "browser.screenshot"
                | "browser.close"
                | "observation.read"
                | "context.search"
                | "context.restore"
        ),
        AgentToolProfile::General => matches!(
            name,
            "chat.search"
                | "memory.search"
                | "memory.write"
                | "worldbook.read"
                | "character.read"
                | "scene.read"
                | "rag.search"
                | "summary.create"
                | "dice.roll"
                | "observation.read"
                | "context.search"
                | "context.restore"
                | "web.search"
                | "web.fetch"
                | "file.list"
                | "file.read"
                | "file.glob"
                | "file.grep"
                | "translate"
                | "image.generate"
                | "image.edit"
                | "tts.speak"
                | "asr.transcribe"
                | "ocr.extract"
                | "browser.open"
                | "browser.snapshot"
                | "browser.click"
                | "browser.type"
                | "browser.scroll"
                | "browser.screenshot"
                | "browser.close"
        ),
        AgentToolProfile::Watch => matches!(
            name,
            "file.list"
                | "file.read"
                | "file.glob"
                | "file.grep"
                | "code.search"
                | "code.index"
                | "git.status"
                | "git.diff"
                | "git.log"
                | "web.search"
                | "web.fetch"
                | "observation.read"
                | "context.search"
                | "context.restore"
        ),
        AgentToolProfile::WatchWrite => matches!(
            name,
            "file.list"
                | "file.read"
                | "file.glob"
                | "file.grep"
                | "file.write"
                | "file.edit"
                | "file.patch"
                | "file.rollback"
                | "file.delete"
                | "file.move"
                | "code.search"
                | "code.index"
                | "code.diagnostics"
                | "test.run"
                | "shell.run"
                | "git.status"
                | "git.diff"
                | "git.log"
                | "web.search"
                | "web.fetch"
                | "observation.read"
                | "context.search"
                | "context.restore"
        ),
    }
}

fn filter_registry_by_profile(
    registry: ToolRegistry,
    profile: AgentToolProfile,
) -> Result<ToolRegistry, ApiError> {
    if profile == AgentToolProfile::All {
        return Ok(registry);
    }
    let mut filtered = ToolRegistry::new();
    for spec in registry.specs() {
        if !profile_allows(profile, &spec.name) {
            continue;
        }
        let tool = registry
            .get(&spec.name)
            .cloned()
            .ok_or_else(|| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "工具目录不一致"))?;
        filtered.register(tool).map_err(agent_config_error)?;
    }
    Ok(filtered)
}

#[derive(Debug, Deserialize, Default)]
pub struct ListToolsQuery {
    #[serde(default)]
    pub profile: Option<AgentToolProfile>,
}

#[derive(Debug, Deserialize)]
pub struct TeamRoleRequest {
    pub name: String,
    pub system: String,
}

#[derive(Debug, Deserialize)]
pub struct RunAgentTeamRequest {
    pub goal: String,
    #[serde(default)]
    pub roles: Vec<TeamRoleRequest>,
    #[serde(default)]
    pub max_steps: Option<usize>,
    #[serde(default)]
    pub concurrency: Option<usize>,
    #[serde(default)]
    pub profile: Option<AgentToolProfile>,
    #[serde(default = "default_team_synthesis")]
    pub synthesize: bool,
}

fn default_team_synthesis() -> bool {
    true
}

fn read_only_registry(registry: ToolRegistry) -> Result<ToolRegistry, ApiError> {
    let mut filtered = ToolRegistry::new();
    for spec in registry.specs() {
        if spec.permission.is_write() {
            continue;
        }
        let tool = registry
            .get(&spec.name)
            .cloned()
            .ok_or_else(|| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "工具目录不一致"))?;
        filtered.register(tool).map_err(agent_config_error)?;
    }
    Ok(filtered)
}

/// 多 Agent 并行会诊：成员各自只读执行，再由主模型综合成一份答复。
pub async fn run_agent_team(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<RunAgentTeamRequest>,
) -> Result<Json<Value>, ApiError> {
    let goal = body.goal.trim().to_string();
    if goal.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "goal 不能为空"));
    }
    if goal.chars().count() > 20_000 {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "goal 过长"));
    }
    let roles = if body.roles.is_empty() {
        vec![
            TeamRoleRequest {
                name: "规划者".into(),
                system: "你负责拆解目标：列出约束、信息缺口、可选路径和可执行步骤。优先使用只读工具核对事实，不要编造。".into(),
            },
            TeamRoleRequest {
                name: "执行者".into(),
                system: "你负责落地：调用可用的只读工具收集证据，给出具体、可验证的结果和操作步骤。".into(),
            },
            TeamRoleRequest {
                name: "审查者".into(),
                system: "你负责挑错：检查事实、边界、风险和遗漏，指出哪些结论证据不足，并给出修正建议。".into(),
            },
        ]
    } else {
        body.roles
    };
    if roles.len() > 5 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "多 Agent 会诊最多 5 名成员",
        ));
    }
    for role in &roles {
        if role.name.trim().is_empty() || role.system.trim().is_empty() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "每位成员都需要 name 和 system",
            ));
        }
    }
    let max_steps = body.max_steps.unwrap_or(5).clamp(1, 12);
    let max_tool_calls = (max_steps * 2).min(12);
    let profile = body.profile.unwrap_or(AgentToolProfile::General);
    let registry = read_only_registry(filter_registry_by_profile(
        build_registry(&state)?,
        profile,
    )?)?;
    let registry = Arc::new(registry);
    let policy = AgentPolicy {
        max_steps,
        max_tool_calls,
        max_parse_errors: 2,
        allow_write: false,
        allowed_tools: Vec::new(),
        denied_tools: Vec::new(),
        sandbox: SandboxPolicy {
            allow_network: true,
            allow_process: false,
            allow_filesystem: true,
        },
        timeout_ms: 180_000,
        auto_repair: false,
        max_repair_attempts: 1,
        tool_profile: profile,
        ..AgentPolicy::default()
    };
    let mut members = Vec::with_capacity(roles.len());
    for role in &roles {
        let planner = LayeredPlanner::new(
            Arc::clone(&state.engine.model),
            state.engine.config.model.clone(),
        )
        .with_limits(900, 0.2);
        members.push(
            TeamMember::new(
                role.name.trim(),
                Arc::new(planner),
                Arc::clone(&registry),
                policy.clone(),
            )
            .with_system(role.system.clone()),
        );
    }
    let team = AgentTeam::new(members)
        .map_err(|err| ApiError::new(StatusCode::BAD_REQUEST, err.to_string()))?
        .with_concurrency(
            body.concurrency
                .unwrap_or(roles.len())
                .clamp(1, roles.len()),
        );
    let estimated = 900u64
        .saturating_mul(max_steps as u64)
        .saturating_mul(roles.len() as u64);
    let quota = reserve_token_quota_for(&state, estimated).await?;
    let run = team.run(goal.clone()).await;
    let mut answer = run.answer.clone();
    let mut synthesis_error = None;
    if body.synthesize && run.completed() > 0 {
        let opinions = run
            .members
            .iter()
            .filter_map(|member| {
                member
                    .run
                    .answer
                    .as_deref()
                    .map(|text| format!("【{}】\n{text}", member.name))
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        let request = ChatRequest {
            model: state.engine.config.model.clone(),
            messages: vec![
                InMessage::new(
                    "system",
                    "你是多 Agent 会诊的主编。综合成员意见，保留分歧和证据缺口，输出一份直接可用的结论；不要复述过程，不要编造成员没给出的事实。",
                ),
                InMessage::new(
                    "user",
                    format!("目标：\n{goal}\n\n成员意见：\n{opinions}\n\n请综合成一份结论。"),
                ),
            ],
            temperature: 0.2,
            top_p: 0.9,
            max_tokens: Some(1200),
            frequency_penalty: 0.0,
            presence_penalty: 0.0,
            top_k: None,
            min_p: 0.0,
            repetition_penalty: 1.0,
            dynatemp_range: 0.0,
            dynatemp_exponent: 1.0,
            logit_bias: std::collections::BTreeMap::new(),
            reasoning_effort: None,
            stop: Vec::new(),
            tools: Vec::new(),
        };
        match state.engine.model.stream_chat(request).await {
            Ok(mut stream) => {
                let mut text = String::new();
                while let Some(chunk) = stream.next().await {
                    match chunk {
                        Ok(ChatDelta::Content(piece)) => text.push_str(&piece),
                        Ok(_) => {}
                        Err(error) => {
                            synthesis_error = Some(error.to_string());
                            break;
                        }
                    }
                }
                if !text.trim().is_empty() {
                    answer = text.trim().to_string();
                }
            }
            Err(error) => synthesis_error = Some(error.to_string()),
        }
    }
    let usage: u64 = run
        .members
        .iter()
        .map(|member| member.run.usage.prompt_tokens + member.run.usage.completion_tokens)
        .sum();
    quota.record_actual(usage);
    quota.settle_agent().await;
    let members = run
        .members
        .iter()
        .map(|member| {
            json!({
                "name": member.name,
                "status": member.run.status,
                "answer": member.run.answer,
                "steps": member.run.steps.len(),
                "tool_calls": member.run.tool_calls,
                "error": member.run.error,
                "usage": member.run.usage,
            })
        })
        .collect::<Vec<_>>();
    Ok(Json(json!({
        "goal": goal,
        "answer": answer,
        "members": members,
        "completed": run.completed(),
        "synthesis_error": synthesis_error,
        "usage": usage,
    })))
}

pub async fn list_tools(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<ListToolsQuery>,
) -> Result<Json<Value>, ApiError> {
    let profile = query.profile.unwrap_or_default();
    let all_registry = build_registry(&state)?;
    let all_count = all_registry.len();
    let registry = filter_registry_by_profile(all_registry, profile)?;
    let mcp_tools = state
        .mcp_tools
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut tools = Vec::new();
    for spec in registry.specs() {
        let source = if state
            .agent_tools
            .iter()
            .chain(mcp_tools.iter())
            .any(|tool| tool.spec().name == spec.name)
        {
            "host"
        } else if is_builtin_tool(&spec.name) {
            "builtin"
        } else {
            "host"
        };
        tools.push(json!({
            "name": spec.name,
            "description": spec.description,
            "permission": spec.permission,
            "capabilities": spec.capabilities,
            "source": source,
        }));
    }
    Ok(Json(json!({
        "count": tools.len(),
        "all_count": all_count,
        "profile": profile.as_str(),
        "tools": tools,
        "workspace": state.agent_workspace.display().to_string(),
        "draft_workspace": state
            .engine
            .store
            .root()
            .join("agent-workspace")
            .display()
            .to_string(),
    })))
}

/// 当前 MCP 运行时状态。只读，不触发重连；配置文件读取放到阻塞线程池。
pub async fn mcp_status(State(state): State<Arc<ApiState>>) -> Json<Value> {
    let tool_count = state.mcp_tools.read().map(|tools| tools.len()).unwrap_or(0);
    let status = state
        .mcp_status
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let config_path = state
        .mcp_config_path
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let (mut servers, config_error) = match config_path {
        Some(ref path) => {
            let path_for_task = path.clone();
            match tokio::task::spawn_blocking(move || {
                crate::mcp_admin::server_summaries(&path_for_task)
            })
            .await
            {
                Ok(Ok(servers)) => (servers, None),
                Ok(Err(error)) => (Vec::new(), Some(error)),
                Err(error) => (Vec::new(), Some(format!("读取 MCP 配置任务失败: {error}"))),
            }
        }
        None => (Vec::new(), None),
    };
    enrich_server_status(&mut servers, &status);
    Json(json!({
        "configured": config_path.is_some(),
        "path": config_path.as_ref().map(|path| path.display().to_string()),
        "tools": tool_count,
        "host_tools": state.agent_tools.len(),
        "servers": servers,
        "config_error": config_error,
        "connected": status.connected,
        "failures": status.failures,
        "last_loaded_ms": status.last_loaded_ms,
    }))
}

fn enrich_server_status(servers: &mut [Value], status: &crate::McpRuntimeStatus) {
    for server in servers {
        let Some(object) = server.as_object_mut() else {
            continue;
        };
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let connected = status.connected.iter().find(|entry| {
            let entry_name = entry
                .split_once(" (")
                .map(|(name, _)| name)
                .unwrap_or(entry);
            entry_name == name
        });
        let last_error = status.failures.iter().find_map(|entry| {
            let (entry_name, error) = entry.split_once(": ").unwrap_or((entry.as_str(), ""));
            (entry_name == name).then(|| error.to_string())
        });
        let tool_count = connected
            .and_then(|entry| entry.split_once(" (").map(|(_, tail)| tail))
            .and_then(|tail| tail.split_once(" 个工具").map(|(count, _)| count))
            .and_then(|count| count.parse::<u64>().ok())
            .unwrap_or(0);
        object.insert("connected".into(), Value::Bool(connected.is_some()));
        object.insert("tool_count".into(), json!(tool_count));
        object.insert(
            "last_error".into(),
            last_error.map(Value::String).unwrap_or(Value::Null),
        );
    }
}

/// 按启动时的 `--mcp-config` 重新加载并整体替换 MCP 工具。
///
/// 只接受服务启动时配置的路径，不接受请求方传路径。只有所有 server 都连接成功
/// 才整体替换；任一失败则保留旧工具，避免一次网络抖动把所有 MCP 能力清空。
pub async fn mcp_reload(State(state): State<Arc<ApiState>>) -> Result<Json<Value>, ApiError> {
    Ok(Json(reload_mcp_runtime(&state).await?))
}

/// 重新读取当前 MCP 配置并整体替换运行时工具；HTTP handler 与后台
/// OAuth 续期任务共用这一段。
pub(crate) async fn reload_mcp_runtime(state: &Arc<ApiState>) -> Result<Value, ApiError> {
    let path = state
        .mcp_config_path
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let Some(path) = path else {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "启动时未配置 --mcp-config，无法重载 MCP",
        ));
    };
    if let Err(err) = crate::mcp_admin::refresh_all_oauth_tokens(&path).await {
        tracing::warn!(path = %path.display(), error = err.message(), "MCP OAuth 刷新写回失败，继续重载");
    }
    // 重载意味着重新建立 MCP 连接，resources/prompts 的旧按需连接也一并丢掉。
    crate::mcp_admin::clear_mcp_client_cache();
    let report = dimworld_agent::load_mcp_config(&path)
        .await
        .map_err(|err| ApiError::new(StatusCode::BAD_REQUEST, err.to_string()))?;
    let connected = report.connected.clone();
    let failures = report.failures.clone();
    let loaded_tools = report.tools.len();
    let applied = failures.is_empty();
    let current_tools = if applied {
        let mut tools = state
            .mcp_tools
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *tools = report.tools;
        loaded_tools
    } else {
        state.mcp_tools.read().map(|tools| tools.len()).unwrap_or(0)
    };
    if applied {
        let mut status = state
            .mcp_status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *status = crate::McpRuntimeStatus::new(
            connected.clone(),
            Vec::new(),
            Some(dimworld_store::current_time_ms()),
        );
    }
    Ok(json!({
        "ok": applied,
        "applied": applied,
        "path": path.display().to_string(),
        "tools": current_tools,
        "loaded_tools": loaded_tools,
        "connected": connected,
        "failures": failures,
    }))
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
