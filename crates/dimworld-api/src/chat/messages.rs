//! 会话消息：改写、批量改、删除、旁白、swipe、书签，以及会话与世界书的读写和分支。

use super::*;

#[derive(Debug, Deserialize)]
pub(crate) struct MessageUpdate {
    mes: String,
    #[serde(default)]
    hidden: Option<bool>,
}

/// 手改某条消息的故事内时间。`day` 传 null 表示清掉标记、让它重新参与规则打标。
///
/// 只改这一条：不联动平移后面的消息。联动看似方便，但用户改一条的意图
/// 通常是「这条被判错了」，而不是「整段剧情往后挪一天」。
pub(crate) async fn set_message_story_day(
    State(state): State<Arc<ApiState>>,
    Path((character, chat, index)): Path<(String, String, usize)>,
    Json(body): Json<StoryDayUpdate>,
) -> Result<Json<ChatFile>, ApiError> {
    let chat = state
        .engine
        .store
        .update_message(&character, &chat, index, |message| match body.day {
            Some(day) => dimworld_core::story_time::set_story_day(message, day),
            None => dimworld_core::story_time::clear_story_day(message),
        })
        .map_err(ApiError::from_store)?;
    Ok(Json(chat))
}

#[derive(Debug, Deserialize)]
pub(crate) struct StoryDayUpdate {
    day: Option<f64>,
}

pub(crate) async fn update_message(
    State(state): State<Arc<ApiState>>,
    Path((character, chat, index)): Path<(String, String, usize)>,
    Json(body): Json<MessageUpdate>,
) -> Result<Json<ChatFile>, ApiError> {
    let chat_id = chat.clone();
    let chat = state
        .engine
        .store
        .update_message(&character, &chat_id, index, |message| {
            message.mes = body.mes.clone();
            if let Some(slot) = message.swipes.get_mut(message.swipe_id) {
                *slot = body.mes.clone();
            }
            if let Some(hidden) = body.hidden {
                message.set_hidden(hidden);
            }
            message.set_emotion_from_text();
        })
        .map_err(ApiError::from_store)?;
    invalidate_chat_vectors(&state, &character, &chat_id);
    Ok(Json(chat))
}

#[derive(Debug, Deserialize)]
pub(crate) struct BatchMessageUpdate {
    index: usize,
    mes: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct BatchMessageEdits {
    updates: Vec<BatchMessageUpdate>,
}

/// 批量替换消息正文。只改文本、不改条数，因此不会挪动记忆里的消息边界；
/// 需要删楼的场景仍走单条删除。
pub(crate) async fn batch_update_messages(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
    Json(body): Json<BatchMessageEdits>,
) -> Result<Json<ChatFile>, ApiError> {
    if body.updates.is_empty() || body.updates.len() > 200 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "批量编辑一次需要 1–200 条消息",
        ));
    }
    let mut chat = state
        .engine
        .store
        .load_chat(&character, &chat_id)
        .map_err(ApiError::from_store)?;
    for update in &body.updates {
        if update.index >= chat.messages.len() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("消息下标越界: {}", update.index),
            ));
        }
    }
    state
        .engine
        .store
        .snapshot_chat(&character, &chat_id)
        .map_err(ApiError::from_store)?;
    for update in &body.updates {
        let Some(message) = chat.messages.get_mut(update.index) else {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("消息下标越界: {}", update.index),
            ));
        };
        message.mes = update.mes.clone();
        if let Some(slot) = message.swipes.get_mut(message.swipe_id) {
            *slot = update.mes.clone();
        }
        message.set_emotion_from_text();
    }
    state
        .engine
        .store
        .save_chat(&character, &chat_id, &chat)
        .map_err(ApiError::from_store)?;
    invalidate_chat_vectors(&state, &character, &chat_id);
    Ok(Json(chat))
}

pub(crate) async fn delete_message(
    State(state): State<Arc<ApiState>>,
    Path((character, chat, index)): Path<(String, String, usize)>,
) -> Result<Json<ChatFile>, ApiError> {
    let chat_id = chat.clone();
    let chat = state
        .engine
        .store
        .delete_message(&character, &chat_id, index)
        .map_err(ApiError::from_store)?;
    invalidate_chat_vectors(&state, &character, &chat_id);
    Ok(Json(chat))
}

#[derive(Debug, Deserialize)]
pub(crate) struct SystemMessageRequest {
    text: String,
    #[serde(default)]
    name: Option<String>,
    /// 群聊悄悄话：非空时只对这些角色 id 可见。
    #[serde(default)]
    visible_to: Vec<String>,
    #[serde(default)]
    private: bool,
}

pub(crate) async fn append_system_message(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
    Json(body): Json<SystemMessageRequest>,
) -> Result<Json<ChatFile>, ApiError> {
    if body.text.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "旁白正文不能为空"));
    }
    let mut chat = state
        .engine
        .store
        .load_chat(&character, &chat_id)
        .map_err(ApiError::from_store)?;
    let mut message = ChatMessage::system(
        body.name.unwrap_or_else(|| "System".into()),
        body.text.trim(),
    );
    message.set_visibility(body.private, &body.visible_to);
    chat.messages.push(message);
    state
        .engine
        .store
        .save_chat(&character, &chat_id, &chat)
        .map_err(ApiError::from_store)?;
    Ok(Json(chat))
}

pub(crate) async fn append_group_system_message(
    State(state): State<Arc<ApiState>>,
    Path((group_id, chat_id)): Path<(String, String)>,
    Json(body): Json<SystemMessageRequest>,
) -> Result<Json<ChatFile>, ApiError> {
    if body.text.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "旁白正文不能为空"));
    }
    let mut chat = state
        .engine
        .store
        .load_group_chat(&group_id, &chat_id)
        .map_err(ApiError::from_store)?;
    let mut message = ChatMessage::system(
        body.name.unwrap_or_else(|| "System".into()),
        body.text.trim(),
    );
    message.set_visibility(body.private, &body.visible_to);
    chat.messages.push(message);
    state
        .engine
        .store
        .save_group_chat(&group_id, &chat_id, &chat)
        .map_err(ApiError::from_store)?;
    Ok(Json(chat))
}

#[derive(Debug, Deserialize)]
pub(crate) struct SwipeUpdate {
    swipe_id: usize,
}

pub(crate) async fn set_swipe(
    State(state): State<Arc<ApiState>>,
    Path((character, chat, index)): Path<(String, String, usize)>,
    Json(body): Json<SwipeUpdate>,
) -> Result<Json<ChatFile>, ApiError> {
    let chat_id = chat.clone();
    let chat = state
        .engine
        .store
        .update_message(&character, &chat_id, index, |message| {
            if let Some(text) = message.swipes.get(body.swipe_id).cloned() {
                message.swipe_id = body.swipe_id;
                message.mes = text;
                message.set_emotion_from_text();
            }
        })
        .map_err(ApiError::from_store)?;
    invalidate_chat_vectors(&state, &character, &chat_id);
    Ok(Json(chat))
}

#[derive(Debug, Deserialize)]
pub(crate) struct NewSwipe {
    text: String,
}

pub(crate) async fn add_swipe(
    State(state): State<Arc<ApiState>>,
    Path((character, chat, index)): Path<(String, String, usize)>,
    Json(body): Json<NewSwipe>,
) -> Result<Json<ChatFile>, ApiError> {
    if body.text.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "swipe 正文不能为空"));
    }
    let chat_id = chat.clone();
    let chat = state
        .engine
        .store
        .update_message(&character, &chat_id, index, |message| {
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
    Ok(Json(chat))
}

pub(crate) async fn delete_swipe(
    State(state): State<Arc<ApiState>>,
    Path((character, chat, index, swipe)): Path<(String, String, usize, usize)>,
) -> Result<Json<ChatFile>, ApiError> {
    let chat_id = chat.clone();
    let chat = state
        .engine
        .store
        .update_message(&character, &chat_id, index, |message| {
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
    Ok(Json(chat))
}

#[derive(Debug, Deserialize)]
pub(crate) struct NewBookmark {
    message_index: usize,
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
    let mut chat = state
        .engine
        .store
        .load_chat(&character, &chat_id)
        .map_err(ApiError::from_store)?;
    let message = chat
        .messages
        .get(body.message_index)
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
        "message_index": body.message_index,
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

pub(crate) async fn get_chat(
    State(state): State<Arc<ApiState>>,
    Path((character, chat)): Path<(String, String)>,
) -> Result<Json<ChatFile>, ApiError> {
    let chat = state
        .engine
        .store
        .load_chat(&character, &chat)
        .map_err(ApiError::from_store)?;
    Ok(Json(chat))
}

pub(crate) async fn save_chat(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
    Json(chat): Json<ChatFile>,
) -> Result<Json<ChatWriteResponse>, ApiError> {
    // 会话 ID 会过 safe_id：符号被丢掉、空格变下划线。前端回写的是磁盘上的
    // 名字，所以走进下面这个分支的一定是「人刚输入的新名字」——如果它清洗后
    // 撞上一个已存在的会话，就是在覆盖别人的记录，报冲突而不是闷头写。
    let canonical = safe_id(&chat_id);
    if canonical != chat_id && state.engine.store.chat_exists(&character, &chat_id) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            format!(
                "会话「{canonical}」已存在；ID 里的符号落盘时会被去掉，换个名字或直接用「{canonical}」"
            ),
        ));
    }
    state
        .engine
        .store
        .snapshot_chat(&character, &chat_id)
        .map_err(ApiError::from_store)?;
    state
        .engine
        .store
        .save_chat(&character, &chat_id, &chat)
        .map_err(ApiError::from_store)?;
    invalidate_chat_vectors(&state, &character, &chat_id);
    Ok(Json(ChatWriteResponse {
        ok: true,
        messages: chat.messages.len(),
    }))
}

#[derive(Debug, Deserialize)]
pub(crate) struct RenameRequest {
    #[serde(default)]
    pub(crate) name: String,
}

pub(crate) async fn rename_chat(
    State(state): State<Arc<ApiState>>,
    Path((character, chat)): Path<(String, String)>,
    Json(body): Json<RenameRequest>,
) -> Result<Json<ChatIdResponse>, ApiError> {
    let new_id = state
        .engine
        .store
        .rename_chat(&character, &chat, &body.name)
        .map_err(ApiError::from_store)?;
    Ok(Json(ChatIdResponse {
        ok: true,
        chat_id: new_id,
    }))
}

pub(crate) async fn delete_chat(
    State(state): State<Arc<ApiState>>,
    Path((character, chat)): Path<(String, String)>,
) -> Result<Json<OkResponse>, ApiError> {
    state
        .engine
        .store
        .delete_chat(&character, &chat)
        .map_err(ApiError::from_store)?;
    Ok(Json(OkResponse::default()))
}

pub(crate) async fn get_world(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
) -> Result<Json<WorldInfoBook>, ApiError> {
    let book = state
        .engine
        .store
        .load_world(&name)
        .map_err(ApiError::from_store)?;
    Ok(Json(book))
}

pub(crate) async fn create_world(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
    Json(book): Json<WorldInfoBook>,
) -> Result<Json<WorldCreatedResponse>, ApiError> {
    // 同预设：POST 是新建，撞名要报错；PUT 才是覆盖。
    if state.engine.store.world_exists(&name) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            format!(
                "世界书「{}」已存在（名称里的符号落盘时会被去掉），换个名字或直接保存",
                safe_id(&name)
            ),
        ));
    }
    state
        .engine
        .store
        .save_world(&name, &book)
        .map_err(ApiError::from_store)?;
    Ok(Json(WorldCreatedResponse {
        ok: true,
        name: safe_id(&name),
        entries: book.entries.len(),
    }))
}

pub(crate) async fn save_world(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
    Json(book): Json<WorldInfoBook>,
) -> Result<Json<WorldSavedResponse>, ApiError> {
    state
        .engine
        .store
        .save_world(&name, &book)
        .map_err(ApiError::from_store)?;
    Ok(Json(WorldSavedResponse {
        ok: true,
        entries: book.entries.len(),
    }))
}

pub(crate) async fn delete_world(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    state
        .engine
        .store
        .delete_world(&name)
        .map_err(ApiError::from_store)?;
    state
        .engine
        .store
        .delete_world_memory(&name)
        .map_err(ApiError::from_store)?;
    Ok(Json(OkResponse::default()))
}

pub(crate) async fn export_world(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
) -> Result<Response, ApiError> {
    let book = state
        .engine
        .store
        .load_world(&name)
        .map_err(ApiError::from_store)?;
    let bytes = serde_json::to_vec_pretty(&book)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    Ok((
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        bytes,
    )
        .into_response())
}

pub(crate) async fn export_group(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let group = state
        .engine
        .store
        .load_group(&id)
        .map_err(ApiError::from_store)?;
    let value = serde_json::to_value(&group)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    let bytes = serde_json::to_vec_pretty(&value)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    Ok((
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        bytes,
    )
        .into_response())
}

pub(crate) async fn export_preset(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
) -> Result<Response, ApiError> {
    let preset = state
        .engine
        .store
        .load_preset(&name)
        .map_err(ApiError::from_store)?;
    let value = serde_json::to_value(&preset)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    let bytes = serde_json::to_vec_pretty(&value)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    Ok((
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        bytes,
    )
        .into_response())
}

pub(crate) async fn list_worlds(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(state.engine.store.worlds_dir())
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    {
        let path = entry
            .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
            .path();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        {
            let entries = state
                .engine
                .store
                .load_world(stem)
                .map(|book| book.entries.len())
                .unwrap_or(0);
            out.push(json!({ "name": stem, "entries": entries }));
        }
    }
    out.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// 分支
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub(crate) struct BranchRequest {
    message_index: usize,
    #[serde(default)]
    name: Option<String>,
}

pub(crate) async fn branch_chat(
    State(state): State<Arc<ApiState>>,
    Path((character, chat)): Path<(String, String)>,
    Json(body): Json<BranchRequest>,
) -> Result<Json<BranchChatResponse>, ApiError> {
    require_extension(&state, "branch")?;
    let branch_id = state
        .engine
        .store
        .create_branch(&character, &chat, body.message_index, body.name.as_deref())
        .map_err(ApiError::from_store)?;
    Ok(Json(BranchChatResponse {
        ok: true,
        chat_id: branch_id,
        source_chat: chat,
        message_index: body.message_index,
    }))
}
