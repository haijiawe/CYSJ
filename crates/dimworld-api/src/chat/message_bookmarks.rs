//! 会话消息书签：列表、添加与删除。

use super::*;

#[derive(Debug, Deserialize)]
pub(crate) struct NewBookmark {
    #[serde(default)]
    message_index: Option<usize>,
    /// 也可以给消息 id：书签跟着消息走，后面删了别的消息也不会指错。
    #[serde(default)]
    message_id: Option<String>,
    #[serde(default)]
    label: String,
}

pub(crate) fn bookmark_list(chat: &dimworld_domain::ChatFile) -> Vec<serde_json::Value> {
    chat.header
        .get("chat_metadata")
        .and_then(|v| v.get("dimworld_bookmarks"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
}

pub(crate) async fn list_bookmarks(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
) -> Result<Json<BookmarksResponse>, ApiError> {
    let chat = state
        .engine
        .store
        .load_chat(&character, &chat_id)
        .map_err(ApiError::from_store)?;
    Ok(Json(BookmarksResponse {
        bookmarks: bookmark_list(&chat),
    }))
}

pub(crate) async fn add_bookmark(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
    Json(body): Json<NewBookmark>,
) -> Result<Json<BookmarksResponse>, ApiError> {
    ensure_chat_idle(&state, &character, &chat_id)?;
    let index = resolve_request_index(
        &state,
        &character,
        &chat_id,
        body.message_index,
        body.message_id.as_deref(),
    )?;
    let mut chat = state
        .engine
        .store
        .load_chat(&character, &chat_id)
        .map_err(ApiError::from_store)?;
    let message = chat
        .messages
        .get(index)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "书签指向的消息不存在"))?;
    let preview: String = message
        .active_text()
        .trim()
        .chars()
        .take(80)
        .collect::<String>();
    let id = format!(
        "bm-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    let entry = json!({
        "id": id,
        "message_index": index,
        "message_id": message.resolve_id(index),
        "label": if body.label.trim().is_empty() { preview.clone() } else { body.label.trim().to_string() },
        "preview": preview,
        "created_at": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    });
    if !chat.header.is_object() {
        chat.header = json!({ "chat_metadata": {} });
    }
    let metadata = chat.header.as_object_mut().and_then(|h| {
        h.entry("chat_metadata")
            .or_insert_with(|| json!({}))
            .as_object_mut()
    });
    let Some(metadata) = metadata else {
        return Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "聊天 header 结构无效",
        ));
    };
    let list = metadata
        .entry("dimworld_bookmarks")
        .or_insert_with(|| json!([]));
    if !list.is_array() {
        *list = json!([]);
    }
    list.as_array_mut().expect("数组").push(entry);
    state
        .engine
        .store
        .save_chat(&character, &chat_id, &chat)
        .map_err(ApiError::from_store)?;
    Ok(Json(BookmarksResponse {
        bookmarks: bookmark_list(&chat),
    }))
}

pub(crate) async fn remove_bookmark(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id, bookmark)): Path<(String, String, String)>,
) -> Result<Json<BookmarksResponse>, ApiError> {
    ensure_chat_idle(&state, &character, &chat_id)?;
    let mut chat = state
        .engine
        .store
        .load_chat(&character, &chat_id)
        .map_err(ApiError::from_store)?;
    if !chat.header.is_object() {
        chat.header = json!({ "chat_metadata": {} });
    }
    if let Some(list) = chat
        .header
        .get_mut("chat_metadata")
        .and_then(|m| m.get_mut("dimworld_bookmarks"))
        .and_then(|v| v.as_array_mut())
    {
        list.retain(|item| item.get("id").and_then(|id| id.as_str()) != Some(bookmark.as_str()));
    }
    state
        .engine
        .store
        .save_chat(&character, &chat_id, &chat)
        .map_err(ApiError::from_store)?;
    Ok(Json(BookmarksResponse {
        bookmarks: bookmark_list(&chat),
    }))
}
