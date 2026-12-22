//! 会话消息：改写、批量改、删除、旁白、swipe、书签，以及会话与世界书的读写和分支。

use super::*;

/// 生成期间禁止改动会话正文/设置：流式收尾会基于生成开始时的整份会话回写，
/// 中途编辑、删除或回滚会被旧快照覆盖。所有改会话的接口统一先过这道闸。
pub(crate) fn ensure_chat_idle(
    state: &ApiState,
    character: &str,
    chat_id: &str,
) -> Result<(), ApiError> {
    if state
        .engine
        .store
        .generation_active("chat", character, chat_id)
        .map_err(ApiError::from_store)?
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "这个会话正在生成，请等当前回复完成后再试",
        ));
    }
    Ok(())
}

pub(crate) fn ensure_group_chat_idle(
    state: &ApiState,
    group_id: &str,
    chat_id: &str,
) -> Result<(), ApiError> {
    if state
        .engine
        .store
        .generation_active("group", group_id, chat_id)
        .map_err(ApiError::from_store)?
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "这个群聊正在生成，请等当前回复完成后再试",
        ));
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
pub(crate) struct MessageUpdate {
    mes: String,
    #[serde(default)]
    hidden: Option<bool>,
}

/// 编辑保存时这条消息对应的正则作用域（沿用既有约定 updateMessage）：
/// 用户消息走 `user_input`，旁白走 `slash_command`，其余角色消息走 `assistant`；
/// 系统消息是舞台元数据，不跑正则。
pub(crate) fn edit_regex_target(message: &ChatMessage) -> Option<RegexTarget> {
    if message
        .extra
        .get("narrator")
        .and_then(|value| value.as_bool())
        == Some(true)
    {
        return Some(RegexTarget::SlashCommand);
    }
    if message.is_system {
        return None;
    }
    Some(if message.is_user {
        RegexTarget::UserInput
    } else {
        RegexTarget::Assistant
    })
}

/// 用户编辑并保存消息正文时重跑正则（只跑 `run_on_edit = true` 的规则/脚本）。
pub(crate) fn apply_message_edit_regex(
    rules: &[RegexRule],
    card: Option<&CharacterCard>,
    message: &ChatMessage,
    text: &str,
) -> String {
    let Some(target) = edit_regex_target(message) else {
        return text.to_string();
    };
    apply_edit_regex(rules, card, text, target)
}

/// 单条消息改动的回执：只回改动的这一条和改动后的总条数。
///
/// 以前这些接口一律回整份 `ChatFile`，前端改一个字就要收一份完整会话，
/// 一万条以上光传输和序列化就几百毫秒。现在前端就地更新列表，不必再重拉。
#[derive(Debug, Serialize)]
pub(crate) struct MessageWriteResponse {
    ok: bool,
    total: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<ChatMessage>,
}

impl MessageWriteResponse {
    /// 改动没碰消息列表本身（改正文、改 swipes、切候选项）。
    fn touched(chat: &ChatFile, index: usize) -> Self {
        Self {
            ok: true,
            total: chat.messages.len(),
            message: chat.messages.get(index).cloned(),
        }
    }

    /// 删掉一条之后，`index` 位置上已经是下一条，所以两边都只回条数。
    fn removed(chat: &ChatFile) -> Self {
        Self::removed_total(chat.messages.len())
    }

    /// 已经知道删完剩多少条时用这个，省掉把整份会话读回来的开销。
    pub(crate) fn removed_total(total: usize) -> Self {
        Self {
            ok: true,
            total,
            message: None,
        }
    }

    /// 只改了一条：给前端那一条本身，让它就地替换。
    pub(crate) fn one(message: ChatMessage, total: usize) -> Self {
        Self {
            ok: true,
            total,
            message: Some(message),
        }
    }
}

/// 路径里的 `{index}` 既可以是下标（`3`），也可以是消息 id（uuid 或旧数据的
/// `idx-3`）。纯数字一律当下标，保持老客户端不变；其余按 id 查，查不到 404。
pub(crate) fn resolve_message_index(
    state: &ApiState,
    character: &str,
    chat_id: &str,
    raw: &str,
) -> Result<usize, ApiError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "消息定位不能为空"));
    }
    if let Ok(index) = raw.parse::<usize>() {
        return Ok(index);
    }
    state
        .engine
        .store
        .message_index_by_id(character, chat_id, raw)
        .map_err(ApiError::from_store)?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, format!("没有这条消息: {raw}")))
}

/// body 里既能传 `message_index` 也能传 `message_id`；两个都没给是 400。
pub(crate) fn resolve_request_index(
    state: &ApiState,
    character: &str,
    chat_id: &str,
    index: Option<usize>,
    id: Option<&str>,
) -> Result<usize, ApiError> {
    if let Some(id) = id.map(str::trim).filter(|id| !id.is_empty()) {
        return resolve_message_index(state, character, chat_id, id);
    }
    index.ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "需要 message_index 或 message_id"))
}

/// 手改某条消息的故事内时间。`day` 传 null 表示清掉标记、让它重新参与规则打标。
///
/// 只改这一条：不联动平移后面的消息。联动看似方便，但用户改一条的意图
/// 通常是「这条被判错了」，而不是「整段剧情往后挪一天」。
pub(crate) async fn set_message_story_day(
    State(state): State<Arc<ApiState>>,
    Path((character, chat, index)): Path<(String, String, String)>,
    Json(body): Json<StoryDayUpdate>,
) -> Result<Json<ChatFile>, ApiError> {
    ensure_chat_idle(&state, &character, &chat)?;
    let index = resolve_message_index(&state, &character, &chat, &index)?;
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
    Path((character, chat, index)): Path<(String, String, String)>,
    Json(body): Json<MessageUpdate>,
) -> Result<Json<MessageWriteResponse>, ApiError> {
    ensure_chat_idle(&state, &character, &chat)?;
    let chat_id = chat.clone();
    let index = resolve_message_index(&state, &character, &chat_id, &index)?;
    let rules = state
        .engine
        .store
        .load_regex_rules()
        .map_err(ApiError::from_store)?;
    let card = load_optional_character(&state.engine.store, &character);
    let (message, total) = state
        .engine
        .store
        .update_message_one(&character, &chat_id, index, |message| {
            let edited = apply_message_edit_regex(&rules, card.as_ref(), message, &body.mes);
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
    invalidate_chat_vectors(&state, &character, &chat_id);
    Ok(Json(MessageWriteResponse::one(message, total)))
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
    ensure_chat_idle(&state, &character, &chat_id)?;
    if body.updates.is_empty() || body.updates.len() > 200 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "批量编辑一次需要 1–200 条消息",
        ));
    }
    let updates = body.updates;
    let character_for_save = character.clone();
    let chat_id_for_save = chat_id.clone();
    let chat = state
        .blocking(move |state| {
            let store = &state.engine.store;
            let mut chat = store
                .load_chat(&character_for_save, &chat_id_for_save)
                .map_err(ApiError::from_store)?;
            for update in &updates {
                if update.index >= chat.messages.len() {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        format!("消息下标越界: {}", update.index),
                    ));
                }
            }
            store
                .snapshot_chat(&character_for_save, &chat_id_for_save)
                .map_err(ApiError::from_store)?;
            let rules = store.load_regex_rules().map_err(ApiError::from_store)?;
            let card = load_optional_character(store, &character_for_save);
            for update in &updates {
                let Some(message) = chat.messages.get_mut(update.index) else {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        format!("消息下标越界: {}", update.index),
                    ));
                };
                let edited = apply_message_edit_regex(&rules, card.as_ref(), message, &update.mes);
                message.mes = edited.clone();
                if let Some(slot) = message.swipes.get_mut(message.swipe_id) {
                    *slot = edited;
                }
                message.set_emotion_from_text();
            }
            store
                .save_chat(&character_for_save, &chat_id_for_save, &chat)
                .map_err(ApiError::from_store)?;
            Ok(chat)
        })
        .await?;
    invalidate_chat_vectors(&state, &character, &chat_id);
    Ok(Json(chat))
}

pub(crate) async fn delete_message(
    State(state): State<Arc<ApiState>>,
    Path((character, chat, index)): Path<(String, String, String)>,
) -> Result<Json<MessageWriteResponse>, ApiError> {
    ensure_chat_idle(&state, &character, &chat)?;
    let chat_id = chat.clone();
    let index = resolve_message_index(&state, &character, &chat_id, &index)?;
    let chat = state
        .engine
        .store
        .delete_message(&character, &chat_id, index)
        .map_err(ApiError::from_store)?;
    invalidate_chat_vectors(&state, &character, &chat_id);
    Ok(Json(MessageWriteResponse::removed(&chat)))
}

#[derive(Debug, Deserialize)]
pub(crate) struct RollbackRequest {
    /// 保留到第几条（0 起算，含这条）。等价于既有规则"回到这个检查点"。
    #[serde(default)]
    message_index: Option<usize>,
    /// 也可以直接给消息 id（uuid 或旧数据的 `idx-N`），比下标抗插入删除。
    #[serde(default)]
    message_id: Option<String>,
}

/// 原位回滚到某条消息：后面的消息直接从当前会话里截掉，不新建会话。
/// 与 `branch` 互补——分支留旧线，回滚就地覆盖；覆盖前 store 会留快照。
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
) -> Result<Json<MessageWriteResponse>, ApiError> {
    ensure_chat_idle(&state, &character, &chat_id)?;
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
    let index = chat.messages.len() - 1;
    state
        .engine
        .store
        .save_chat(&character, &chat_id, &chat)
        .map_err(ApiError::from_store)?;
    Ok(Json(MessageWriteResponse::touched(&chat, index)))
}

pub(crate) async fn append_group_system_message(
    State(state): State<Arc<ApiState>>,
    Path((group_id, chat_id)): Path<(String, String)>,
    Json(body): Json<SystemMessageRequest>,
) -> Result<Json<ChatFile>, ApiError> {
    ensure_group_chat_idle(&state, &group_id, &chat_id)?;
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

pub(crate) async fn get_chat(
    State(state): State<Arc<ApiState>>,
    Path((character, chat)): Path<(String, String)>,
    Query(page): Query<ChatPageQuery>,
) -> Result<Response, ApiError> {
    // 读整份会话（或分页）可能命中迁移/解析大文件，统一扔到 blocking 池。
    state
        .blocking(move |state| {
            let store = &state.engine.store;
            if let Some(tail) = page.tail {
                let page = store
                    .load_chat_tail(&character, &chat, tail)
                    .map_err(ApiError::from_store)?;
                return Ok(Json(ChatPageResponse {
                    header: page.header,
                    total: page.total,
                    offset: page.offset,
                    messages: page.messages,
                })
                .into_response());
            }
            if page.offset.is_some() || page.limit.is_some() {
                let offset = page.offset.unwrap_or(0);
                let limit = page.limit.unwrap_or(200);
                let page = store
                    .load_chat_page(&character, &chat, offset, limit)
                    .map_err(ApiError::from_store)?;
                return Ok(Json(ChatPageResponse {
                    header: page.header,
                    total: page.total,
                    offset: page.offset,
                    messages: page.messages,
                })
                .into_response());
            }
            let chat = store
                .load_chat(&character, &chat)
                .map_err(ApiError::from_store)?;
            Ok(Json(chat).into_response())
        })
        .await
}

pub(crate) async fn save_chat(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
    Json(chat): Json<ChatFile>,
) -> Result<Json<ChatWriteResponse>, ApiError> {
    ensure_chat_idle(&state, &character, &chat_id)?;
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
    let message_count = chat.messages.len();
    let save_id = chat_id.clone();
    let save_character = character.clone();
    state
        .blocking(move |state| {
            state
                .engine
                .store
                .snapshot_chat(&save_character, &save_id)
                .map_err(ApiError::from_store)?;
            state
                .engine
                .store
                .save_chat(&save_character, &save_id, &chat)
                .map_err(ApiError::from_store)
        })
        .await?;
    invalidate_chat_vectors(&state, &character, &chat_id);
    Ok(Json(ChatWriteResponse {
        ok: true,
        messages: message_count,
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
    ensure_chat_idle(&state, &character, &chat)?;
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
    ensure_chat_idle(&state, &character, &chat)?;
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
            let (entries, profile) = state
                .engine
                .store
                .load_world(stem)
                .map(|book| (book.entries.len(), book.profile))
                .unwrap_or_default();
            out.push(json!({
                "name": stem,
                "entries": entries,
                "genre": profile.genre,
                "summary": profile.summary,
                "era": profile.era,
                "tone": profile.tone,
                "tags": profile.tags,
                "custom_fields": profile.custom_fields,
            }));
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
    #[serde(default)]
    message_index: Option<usize>,
    /// 也可以直接给消息 id，分叉点按 id 认，不受后面增删消息影响。
    #[serde(default)]
    message_id: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

pub(crate) async fn branch_chat(
    State(state): State<Arc<ApiState>>,
    Path((character, chat)): Path<(String, String)>,
    Json(body): Json<BranchRequest>,
) -> Result<Json<BranchChatResponse>, ApiError> {
    require_extension(&state, "branch")?;
    let index = resolve_request_index(
        &state,
        &character,
        &chat,
        body.message_index,
        body.message_id.as_deref(),
    )?;
    let branch_id = state
        .engine
        .store
        .create_branch(&character, &chat, index, body.name.as_deref())
        .map_err(ApiError::from_store)?;
    Ok(Json(BranchChatResponse {
        ok: true,
        chat_id: branch_id,
        source_chat: chat,
        message_index: index,
    }))
}
