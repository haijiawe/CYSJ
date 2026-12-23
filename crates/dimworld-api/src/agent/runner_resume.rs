//! Agent 恢复与续跑 HTTP 入口。

use super::*;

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

pub(crate) fn agent_resume_error(err: AgentError) -> ApiError {
    let status = match err {
        AgentError::NotResumable(_) => StatusCode::CONFLICT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    ApiError::new(status, err.to_string())
}
