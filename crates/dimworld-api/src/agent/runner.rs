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

#[path = "runner_runtime.rs"]
mod runtime;
pub(super) use runtime::*;

#[path = "runner_prepare.rs"]
mod prepare;
pub use prepare::*;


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
