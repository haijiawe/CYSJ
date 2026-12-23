//! 项目值守 HTTP 接口。

use super::*;

pub async fn list_tasks(
    State(state): State<Arc<ApiState>>,
    axum::extract::Query(query): axum::extract::Query<ListWatchTasksQuery>,
) -> Result<Json<Value>, ApiError> {
    let limit = query.limit.unwrap_or(MAX_TASKS).clamp(1, MAX_TASKS);
    let tasks = state.watch.list().map_err(watch_error)?;
    let active = tasks.iter().filter(|task| task.status.is_active()).count();
    let queued = tasks
        .iter()
        .filter(|task| task.status == WatchStatus::Queued)
        .count();
    Ok(Json(json!({
        "tasks": tasks.into_iter().take(limit).collect::<Vec<_>>(),
        "active": active,
        "queued": queued,
        "workspace": state.agent_workspace.display().to_string(),
        "max_tasks": MAX_TASKS,
        "read_only": false,
        "write_approval": true,
        "modes": ["read", "write"],
    })))
}

pub async fn create_task(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<CreateWatchTaskRequest>,
) -> Result<Json<Value>, ApiError> {
    let task = state
        .watch
        .create(&body.goal, body.mode, body.context.as_deref())
        .map_err(watch_error)?;
    let read_only = !task.mode.is_write();
    Ok(Json(json!({
        "task": task,
        "read_only": read_only,
        "write_approval": true,
    })))
}

pub async fn get_task(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let task = state.watch.get(&id).map_err(watch_error)?;
    let preview_workspace =
        crate::agent_general::Workspace::new(state.agent_workspace.clone()).ok();
    let approvals = task
        .run_id
        .as_deref()
        .map(|run_id| state.agent_approvals.list(run_id))
        .unwrap_or_default()
        .into_iter()
        .map(|approval| {
            let mut value = serde_json::to_value(&approval).unwrap_or_else(|_| json!({}));
            if let Some(object) = value.as_object_mut() {
                object.insert(
                    "preview".into(),
                    approval_preview(
                        preview_workspace.as_ref(),
                        &approval.tool,
                        &approval.arguments,
                    ),
                );
            }
            value
        })
        .collect::<Vec<_>>();
    let run = if let Some(run_id) = task.run_id.as_deref() {
        let run_id = run_id.to_string();
        state
            .blocking(move |state| {
                agent_run_store(state).get(&run_id).map_err(|err| {
                    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string())
                })
            })
            .await
            .ok()
            .flatten()
    } else {
        None
    };
    let read_only = !task.mode.is_write();
    Ok(Json(json!({
        "task": task,
        "run": run,
        "workspace": state.agent_workspace.display().to_string(),
        "read_only": read_only,
        "write_approval": true,
        "approvals": approvals,
    })))
}

pub async fn cancel_task(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let task = state.watch.cancel(&id).map_err(watch_error)?;
    let read_only = !task.mode.is_write();
    Ok(Json(json!({
        "task": task,
        "read_only": read_only,
        "write_approval": true,
    })))
}
