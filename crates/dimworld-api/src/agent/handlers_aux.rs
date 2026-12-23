//! Agent 钩子查看接口与运行时错误映射。

use super::*;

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

pub(crate) fn run_store_error(err: RunStoreError) -> ApiError {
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
