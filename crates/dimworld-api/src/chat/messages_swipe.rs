//! 消息候选回复（轮盘）管理。

use super::*;

pub(crate) async fn set_swipe(
    State(state): State<Arc<ApiState>>,
    Path((character, chat, index)): Path<(String, String, String)>,
    Json(body): Json<SwipeUpdate>,
) -> Result<Json<MessageWriteResponse>, ApiError> {
    ensure_chat_idle(&state, &character, &chat)?;
    let chat_id = chat.clone();
    let index = resolve_message_index(&state, &character, &chat_id, &index)?;
    let (message, total) = state
        .engine
        .store
        .update_message_one(&character, &chat_id, index, |message| {
            if let Some(text) = message.swipes.get(body.swipe_id).cloned() {
                message.swipe_id = body.swipe_id;
                message.mes = text;
                message.set_emotion_from_text();
            }
        })
        .map_err(ApiError::from_store)?;
    invalidate_chat_vectors(&state, &character, &chat_id);
    Ok(Json(MessageWriteResponse::one(message, total)))
}

#[derive(Debug, Deserialize)]
pub(crate) struct NewSwipe {
    text: String,
}

pub(crate) async fn add_swipe(
    State(state): State<Arc<ApiState>>,
    Path((character, chat, index)): Path<(String, String, String)>,
    Json(body): Json<NewSwipe>,
) -> Result<Json<MessageWriteResponse>, ApiError> {
    ensure_chat_idle(&state, &character, &chat)?;
    if body.text.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "swipe 正文不能为空"));
    }
    let chat_id = chat.clone();
    let index = resolve_message_index(&state, &character, &chat_id, &index)?;
    let (message, total) = state
        .engine
        .store
        .update_message_one(&character, &chat_id, index, |message| {
            if message.swipes.is_empty() {
                message.swipes.push(message.mes.clone());
            }
            message.swipes.push(body.text.clone());
            message.swipe_id = message.swipes.len() - 1;
            message.mes = body.text.clone();
            message.set_emotion_from_text();
        })
        .map_err(ApiError::from_store)?;
    invalidate_chat_vectors(&state, &character, &chat_id);
    Ok(Json(MessageWriteResponse::one(message, total)))
}

pub(crate) async fn delete_swipe(
    State(state): State<Arc<ApiState>>,
    Path((character, chat, index, swipe)): Path<(String, String, String, usize)>,
) -> Result<Json<MessageWriteResponse>, ApiError> {
    ensure_chat_idle(&state, &character, &chat)?;
    let chat_id = chat.clone();
    let index = resolve_message_index(&state, &character, &chat_id, &index)?;
    let (message, total) = state
        .engine
        .store
        .update_message_one(&character, &chat_id, index, |message| {
            if message.swipes.len() <= 1 || swipe >= message.swipes.len() {
                return;
            }
            message.swipes.remove(swipe);
            if message.swipe_id >= message.swipes.len() {
                message.swipe_id = message.swipes.len() - 1;
            } else if message.swipe_id > swipe {
                message.swipe_id -= 1;
            }
            if let Some(text) = message.swipes.get(message.swipe_id).cloned() {
                message.mes = text;
                message.set_emotion_from_text();
            }
        })
        .map_err(ApiError::from_store)?;
    invalidate_chat_vectors(&state, &character, &chat_id);
    Ok(Json(MessageWriteResponse::one(message, total)))
}


/// 会话分页参数。都不给时保持老行为（整份返回）。
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ChatPageQuery {
    pub(crate) offset: Option<usize>,
    pub(crate) limit: Option<usize>,
    /// 只要最后 N 条。首屏用这个：一次请求就拿到最近的几百条，
    /// 不必先问总数再翻到尾部。
    pub(crate) tail: Option<usize>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ChatPageResponse {
    pub(crate) header: serde_json::Value,
    /// 整份会话有多少条，前端据此算滚动高度。
    pub(crate) total: usize,
    pub(crate) offset: usize,
    pub(crate) messages: Vec<dimworld_domain::ChatMessage>,
}
