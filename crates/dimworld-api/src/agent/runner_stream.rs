//! Agent 流式事件转发与 SSE 入口。

use super::*;

pub(crate) async fn forward_events(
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
