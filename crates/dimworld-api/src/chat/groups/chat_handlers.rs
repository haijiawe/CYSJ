//! 群会话保存、设置读取/保存、重命名与删除。

use super::*;

pub(crate) async fn save_group_chat(
    State(state): State<Arc<ApiState>>,
    Path((id, chat_id)): Path<(String, String)>,
    Json(chat): Json<ChatFile>,
) -> Result<Json<ChatWriteResponse>, ApiError> {
    ensure_group_chat_idle(&state, &id, &chat_id)?;
    // 同单聊：只有「新输入的名字被 safe_id 改写后又撞上已有会话」才拦。
    let canonical = safe_id(&chat_id);
    if canonical != chat_id && state.engine.store.group_chat_exists(&id, &chat_id) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            format!(
                "群会话「{canonical}」已存在；ID 里的符号落盘时会被去掉，换个名字或直接用「{canonical}」"
            ),
        ));
    }
    state
        .engine
        .store
        .snapshot_group_chat(&id, &chat_id)
        .map_err(ApiError::from_store)?;
    state
        .engine
        .store
        .save_group_chat(&id, &chat_id, &chat)
        .map_err(ApiError::from_store)?;
    invalidate_group_chat_vectors(&state, &id, &chat_id);
    Ok(Json(ChatWriteResponse {
        ok: true,
        messages: chat.messages.len(),
    }))
}

pub(crate) async fn get_group_chat_settings(
    State(state): State<Arc<ApiState>>,
    Path((id, chat_id)): Path<(String, String)>,
) -> Result<Json<ChatSettings>, ApiError> {
    let chat = state
        .engine
        .store
        .load_group_chat(&id, &chat_id)
        .map_err(ApiError::from_store)?;
    Ok(Json(chat.settings()))
}

pub(crate) async fn save_group_chat_settings(
    State(state): State<Arc<ApiState>>,
    Path((id, chat_id)): Path<(String, String)>,
    Json(settings): Json<ChatSettings>,
) -> Result<Json<ChatSettings>, ApiError> {
    ensure_group_chat_idle(&state, &id, &chat_id)?;
    let mut chat = state
        .engine
        .store
        .load_group_chat(&id, &chat_id)
        .map_err(ApiError::from_store)?;
    let mut settings = settings;
    if settings.variables.is_none() {
        settings.variables = chat.settings().variables;
    }
    validate_chat_settings(&settings)?;
    chat.set_settings(&settings);
    state
        .engine
        .store
        .save_group_chat(&id, &chat_id, &chat)
        .map_err(ApiError::from_store)?;
    Ok(Json(settings))
}

pub(crate) async fn rename_group_chat(
    State(state): State<Arc<ApiState>>,
    Path((id, chat)): Path<(String, String)>,
    Json(body): Json<RenameRequest>,
) -> Result<Json<ChatIdResponse>, ApiError> {
    ensure_group_chat_idle(&state, &id, &chat)?;
    let new_id = state
        .engine
        .store
        .rename_group_chat(&id, &chat, &body.name)
        .map_err(ApiError::from_store)?;
    Ok(Json(ChatIdResponse {
        ok: true,
        chat_id: new_id,
    }))
}

pub(crate) async fn delete_group_chat(
    State(state): State<Arc<ApiState>>,
    Path((id, chat)): Path<(String, String)>,
) -> Result<Json<OkResponse>, ApiError> {
    ensure_group_chat_idle(&state, &id, &chat)?;
    if !state.engine.store.group_chat_exists(&id, &chat) {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("群会话 {chat} 不存在"),
        ));
    }
    let namespace = group_vector_namespace(&id);
    state
        .services
        .vectors
        .clear(&namespace, &chat)
        .map_err(ApiError::from_service)?;
    state
        .engine
        .store
        .delete_group_chat(&id, &chat)
        .map_err(ApiError::from_store)?;
    Ok(Json(OkResponse::default()))
}
