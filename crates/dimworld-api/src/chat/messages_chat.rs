//! 会话读取、保存、重命名、删除与分支。

use super::*;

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
