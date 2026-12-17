//! 群消息编辑、删除与群会话回滚。

use super::*;

/// 群聊一条消息的改动请求，字段与单聊 `MessageUpdate` 一致。
#[derive(Debug, Deserialize)]
pub(crate) struct GroupMessageUpdate {
    mes: String,
    #[serde(default)]
    hidden: Option<bool>,
}

/// 群聊路径里的消息定位：数字下标，或旧数据的 `idx-N`。群消息没有 uuid 索引，
/// 前端一直按窗口下标操作。
pub(super) fn group_message_index(raw: &str) -> Result<usize, ApiError> {
    let raw = raw.trim();
    let digits = raw.strip_prefix("idx-").unwrap_or(raw);
    digits
        .parse::<usize>()
        .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, format!("消息定位看不懂：{raw}")))
}

/// 改群聊的一条消息。只回改动的那条和总条数，前端就地替换，不用重拉窗口。
pub(crate) async fn update_group_message(
    State(state): State<Arc<ApiState>>,
    Path((id, chat_id, index)): Path<(String, String, String)>,
    Json(body): Json<GroupMessageUpdate>,
) -> Result<Json<MessageWriteResponse>, ApiError> {
    ensure_group_chat_idle(&state, &id, &chat_id)?;
    let index = group_message_index(&index)?;
    let rules = state
        .engine
        .store
        .load_regex_rules()
        .map_err(ApiError::from_store)?;
    let speaker_card = state
        .engine
        .store
        .load_group_chat(&id, &chat_id)
        .ok()
        .and_then(|chat| {
            chat.messages
                .get(index)
                .and_then(|message| message.speaker_id())
                .map(ToOwned::to_owned)
        })
        .and_then(|speaker_id| load_optional_character(&state.engine.store, &speaker_id));
    let (message, total) = state
        .engine
        .store
        .update_group_message_one(&id, &chat_id, index, |message| {
            let edited =
                apply_message_edit_regex(&rules, speaker_card.as_ref(), message, &body.mes);
            message.mes = edited.clone();
            if let Some(slot) = message.swipes.get_mut(message.swipe_id) {
                *slot = edited;
            }
            if let Some(hidden) = body.hidden {
                message.set_hidden(hidden);
            }
            message.set_emotion_from_text();
        })
        .map_err(ApiError::from_store)?;
    invalidate_group_chat_vectors(&state, &id, &chat_id);
    Ok(Json(MessageWriteResponse::one(message, total)))
}

/// 删群聊的一条，只回删完剩多少条。
pub(crate) async fn delete_group_message(
    State(state): State<Arc<ApiState>>,
    Path((id, chat_id, index)): Path<(String, String, String)>,
) -> Result<Json<MessageWriteResponse>, ApiError> {
    ensure_group_chat_idle(&state, &id, &chat_id)?;
    let index = group_message_index(&index)?;
    let total = state
        .engine
        .store
        .delete_group_message(&id, &chat_id, index)
        .map_err(ApiError::from_store)?;
    invalidate_group_chat_vectors(&state, &id, &chat_id);
    Ok(Json(MessageWriteResponse::removed_total(total)))
}

/// 群聊专用回滚请求：只认下标（前端拿的就是窗口里的绝对下标）。
#[derive(Debug, Deserialize)]
pub(crate) struct GroupRollbackRequest {
    message_index: usize,
}

/// 群聊就地回滚到某条（含），后面的从会话里截掉。截之前 store 会留快照。
pub(crate) async fn rollback_group_chat(
    State(state): State<Arc<ApiState>>,
    Path((id, chat_id)): Path<(String, String)>,
    Json(body): Json<GroupRollbackRequest>,
) -> Result<Json<MessageWriteResponse>, ApiError> {
    ensure_group_chat_idle(&state, &id, &chat_id)?;
    let total = state
        .engine
        .store
        .rollback_group_chat(&id, &chat_id, body.message_index)
        .map_err(ApiError::from_store)?;
    invalidate_group_chat_vectors(&state, &id, &chat_id);
    Ok(Json(MessageWriteResponse::removed_total(total)))
}
