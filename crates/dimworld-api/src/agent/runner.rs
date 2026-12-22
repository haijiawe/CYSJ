//! `runner` 段：从 `mod.rs` 切出来的独立模块。

use std::convert::Infallible;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderName, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use axum::response::sse::{Event, KeepAlive, Sse};
use dimworld_agent::{
    AgentCancellation, AgentError, AgentEvent, AgentHistoryMessage, AgentPolicy, AgentRun,
    AgentRunLimits, AgentRunRequest, AgentRuntime, AgentSteer, AgentToolProfile, ApprovalGate,
    ApprovalRequest, CompactionEvent, FileAgentRunStore, Hooks, LayeredPlanner, ProcessBackend,
    SandboxPolicy, SubagentBackend, SubagentPool, install_subagent, install_subagent_with_backend,
};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::broadcast;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::agent_approval::PendingAgentApproval;
use crate::{AgentApprovalHub, ApiError, ApiState, QuotaReservation, reserve_token_quota_for};

use super::*;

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
        _slot,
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
pub(super) struct HttpApprovalGate {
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

pub(super) fn approval_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default()
}

/// 把运行事件与审批请求合流到同一条 SSE。审批请求来自独立信箱，
/// 不能塞进 `AgentEvent`，否则运行层要反向依赖 HTTP。
pub(super) async fn forward_events(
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
                        if let Ok(journal) = run_store.journal_for(&run_id)
                            && let Err(err) = journal.append_hook(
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
            _slot,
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

pub(super) async fn save_agent_run(store: &FileAgentRunStore, run: &AgentRun) {
    save_agent_run_owned(store, run.clone()).await;
}

pub(super) async fn save_agent_run_owned(store: &FileAgentRunStore, run: AgentRun) {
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
pub(super) fn persist_compaction(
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
pub(super) async fn drive_run(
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

pub(super) async fn drive_resume(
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

pub(super) fn image_backend_facts(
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

pub(super) fn agent_system_with_image_facts(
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

pub(super) struct PreparedAgentRun {
    pub(super) runtime: AgentRuntime,
    pub(super) request: AgentRunRequest,
    pub(super) run_id: String,
    pub(super) cancellation: AgentCancellation,
    pub(super) quota: QuotaReservation,
    /// 同时运行的 Agent 任务名额；随这次运行一起存活，drop 即归还。
    pub(super) _slot: tokio::sync::OwnedSemaphorePermit,
}

/// 同时运行的 Agent 任务上限（含前台 run/stream/resume 与后台事件/值守）。
/// 默认 8，可用 `DIMWORLD_MAX_CONCURRENT_AGENT_RUNS` 覆盖；测试里默认不设限，
/// 免得并行测试互相排队。名额满了在 `acquire_agent_run_slot` 里排队等待。
fn agent_run_slots() -> &'static Arc<tokio::sync::Semaphore> {
    static SLOTS: std::sync::OnceLock<Arc<tokio::sync::Semaphore>> = std::sync::OnceLock::new();
    SLOTS.get_or_init(|| {
        let configured = std::env::var("DIMWORLD_MAX_CONCURRENT_AGENT_RUNS")
            .ok()
            .and_then(|value| value.trim().parse::<usize>().ok())
            .filter(|value| *value > 0);
        #[cfg(test)]
        let limit = configured.unwrap_or(1024);
        #[cfg(not(test))]
        let limit = configured.unwrap_or(8);
        Arc::new(tokio::sync::Semaphore::new(limit))
    })
}

pub(super) async fn acquire_agent_run_slot() -> tokio::sync::OwnedSemaphorePermit {
    Arc::clone(agent_run_slots())
        .acquire_owned()
        .await
        .expect("Agent 并发名额信号量不会关闭")
}

pub(super) struct AgentCancellationGuard {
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
pub(super) fn register_agent_cancellation(
    state: &Arc<ApiState>,
    run_id: &str,
    cancellation: AgentCancellation,
) -> AgentCancellationGuard {
    state
        .agent_cancellations
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(run_id.to_string(), cancellation);
    AgentCancellationGuard {
        state: Arc::clone(state),
        run_id: run_id.to_string(),
    }
}

/// 插话收件箱的守卫：运行结束后把收件箱从注册表摘掉，避免迟到请求
/// 往已经没人读的队列里塞消息。
pub(super) struct AgentSteerGuard {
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

pub(super) fn register_agent_steer(
    state: &Arc<ApiState>,
    run_id: &str,
    steer: AgentSteer,
) -> AgentSteerGuard {
    state
        .agent_steers
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(run_id.to_string(), steer);
    AgentSteerGuard {
        state: Arc::clone(state),
        run_id: run_id.to_string(),
    }
}

pub(super) async fn prepare_run(
    state: &Arc<ApiState>,
    mut body: RunAgentRequest,
    interactive_approval: bool,
) -> Result<PreparedAgentRun, ApiError> {
    // 先拿并发名额再做事：名额满时在这里排队，而不是无上限地同时起跑。
    let slot = acquire_agent_run_slot().await;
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
            session_id: None,
            steer: Some(AgentSteer::default()),
        },
        run_id,
        cancellation,
        quota,
        _slot: slot,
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

pub(super) struct PreparedResume {
    pub(super) runtime: AgentRuntime,
    pub(super) request: AgentRunRequest,
    pub(super) prior: AgentRun,
    pub(super) prior_usage: u64,
    pub(super) cancellation: AgentCancellation,
    pub(super) quota: QuotaReservation,
    /// 同时运行的 Agent 任务名额；随这次续跑一起存活，drop 即归还。
    pub(super) _slot: tokio::sync::OwnedSemaphorePermit,
}

/// 同一 run 的恢复只能有一个执行者。锁文件由操作系统在进程退出时释放，
/// 既挡住同进程的并发请求，也挡住另一个进程对同一轨迹的重复恢复。
pub(super) async fn acquire_resume_lease(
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

pub(super) async fn prepare_resume(
    state: &Arc<ApiState>,
    id: &str,
    body: ResumeAgentRequest,
    interactive_approval: bool,
) -> Result<PreparedResume, ApiError> {
    let slot = acquire_agent_run_slot().await;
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
        session_id: Some(prior.session().to_string()),
        steer: Some(steer),
    };
    Ok(PreparedResume {
        runtime,
        request,
        prior,
        prior_usage,
        cancellation,
        quota,
        _slot: slot,
    })
}

/// 为“已完成轨迹追加一轮”准备运行时。和目标驱动器、子代理冷续跑共用
/// `AgentRuntime::continue_run`：旧答复会作为 assistant 历史，步骤和用量继续累计。
pub(super) async fn prepare_continue(
    state: &Arc<ApiState>,
    id: &str,
    body: ResumeAgentRequest,
) -> Result<PreparedResume, ApiError> {
    let slot = acquire_agent_run_slot().await;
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
        session_id: Some(prior.session().to_string()),
        steer: Some(steer),
    };
    Ok(PreparedResume {
        runtime,
        request,
        prior,
        prior_usage,
        cancellation,
        quota,
        _slot: slot,
    })
}

pub(super) async fn drive_continue(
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
        _slot,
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
            _slot,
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

pub(super) fn agent_resume_error(err: AgentError) -> ApiError {
    let status = match err {
        AgentError::NotResumable(_) => StatusCode::CONFLICT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    ApiError::new(status, err.to_string())
}
