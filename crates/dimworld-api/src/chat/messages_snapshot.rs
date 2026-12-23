//! 会话回滚与快照管理。

use super::*;

pub(crate) async fn rollback_chat(
    State(state): State<Arc<ApiState>>,
    Path((character, chat)): Path<(String, String)>,
    Json(body): Json<RollbackRequest>,
) -> Result<Json<MessageWriteResponse>, ApiError> {
    ensure_chat_idle(&state, &character, &chat)?;
    let chat_id = chat.clone();
    let index = resolve_request_index(
        &state,
        &character,
        &chat_id,
        body.message_index,
        body.message_id.as_deref(),
    )?;
    let chat = state
        .engine
        .store
        .rollback_chat(&character, &chat_id, index)
        .map_err(ApiError::from_store)?;
    invalidate_chat_vectors(&state, &character, &chat_id);
    Ok(Json(MessageWriteResponse::removed(&chat)))
}

/// 列出这条会话留下的快照（删除、回滚、导入、恢复前都会自动留一份）。
pub(crate) async fn list_chat_snapshots(
    State(state): State<Arc<ApiState>>,
    Path((character, chat)): Path<(String, String)>,
) -> Result<Json<Vec<dimworld_store::ChatSnapshotInfo>>, ApiError> {
    let items = state
        .engine
        .store
        .list_chat_snapshots(&character, &chat)
        .map_err(ApiError::from_store)?;
    Ok(Json(items))
}

/// 用某份快照覆盖回会话。覆盖前会先给当前状态留一份快照，所以恢复也能反悔。
pub(crate) async fn restore_chat_snapshot(
    State(state): State<Arc<ApiState>>,
    Path((character, chat, snapshot)): Path<(String, String, String)>,
) -> Result<Json<ChatFile>, ApiError> {
    ensure_chat_idle(&state, &character, &chat)?;
    let chat_id = chat.clone();
    let chat = state
        .engine
        .store
        .restore_chat_snapshot(&character, &chat_id, &snapshot)
        .map_err(ApiError::from_store)?;
    invalidate_chat_vectors(&state, &character, &chat_id);
    Ok(Json(chat))
}
