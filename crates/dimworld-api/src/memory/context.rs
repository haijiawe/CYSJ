//! 上下文预览、记忆召回入口与后台自动维护。

use super::*;

/// `/context` 的查询参数：预览读多少条尾巴。
///
/// 真实生成只用得上最近的若干条（被 `max_context` 的 token 预算卡住），
/// 没必要为了看一眼预览把一万条会话整份读出来再序列化。
#[derive(Debug, Deserialize)]
pub(crate) struct ContextPreviewQuery {
    /// 预览窗口上限，默认 2000 条；会话比它短时就是整份，与真实生成一致。
    pub(crate) tail: Option<usize>,
}

/// 调试接口：`stats` 跟着提示词分段策略走，字段随版本变，所以刻意保持
/// `Value`——把它钉死等于每次调 prompt 都要改一次契约。
pub(crate) async fn context_preview(
    State(state): State<Arc<ApiState>>,
    Path((character, chat)): Path<(String, String)>,
    Query(query): Query<ContextPreviewQuery>,
    Json(body): Json<ContextRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let window = query.tail.unwrap_or(2000).clamp(1, 2000);
    let page = state
        .engine
        .store
        .load_chat_tail(&character, &chat, window)
        .map_err(ApiError::from_store)?;
    let total = page.total;
    let offset = page.offset;
    let shown = page.messages.len();
    let chat_file = ChatFile {
        header: page.header,
        messages: page.messages,
        timing_len_hint: None,
    };
    let memory = recall_memory_bundle(&state, &character, &chat, &body.user_input).await;
    let build = state
        .engine
        .build_context_from_chat_memory(ChatContextInput {
            character_id: &character,
            chat: &chat_file,
            user_input: &body.user_input,
            author_note: body.author_note.as_deref(),
            continue_mode: false,
            generation_type: "normal",
            memory: &memory,
            extra_memory: &[],
            vectorized_world_info: &[],
        })
        .map_err(ApiError::from_engine)?;
    let entries = state
        .engine
        .world_info(&character)
        .map_err(ApiError::from_engine)?;
    let activated: Vec<_> = build
        .plan
        .activated_world_info
        .iter()
        .filter_map(|uid| {
            entries.iter().find(|entry| entry.uid == *uid).map(|entry| {
                json!({
                    "uid": entry.uid,
                    "label": if entry.comment.trim().is_empty() {
                        entry.key.first().cloned().unwrap_or_else(|| format!("条目 {uid}"))
                    } else {
                        entry.comment.clone()
                    },
                })
            })
        })
        .collect();
    Ok(Json(json!({
        "stats": build.plan.stats,
        "budget_tokens": build.plan.budget_tokens,
        "activated_world_info": activated,
        "messages": build.plan.messages,
        "preview_window": {
            "total": total,
            "offset": offset,
            "shown": shown,
            "truncated": offset > 0,
        },
        "memory": memory_hits_json(&state, &build.memory),
        "vector_memory": memory.chat.iter().filter(|hit| hit.reason.contains("语义")).map(|hit| hit.record.text.clone()).collect::<Vec<_>>(),
        "settings": {
            "temperature": build.settings.temperature,
            "top_p": build.settings.top_p,
            "max_tokens": build.settings.max_tokens,
        }
    })))
}

/// 生成前检索本会话的向量记忆，复用调用方已经算好的查询向量。索引不存在、
/// 未配置嵌入或检索失败时返回空，不让记忆层把聊天打挂。
pub(crate) fn recall_memory_with_vector(
    state: &ApiState,
    character: &str,
    chat_id: &str,
    query_vector: &[f32],
) -> Vec<crate::recall::SemanticCandidate> {
    if query_vector.is_empty() {
        return Vec::new();
    }
    let chat = match state.engine.store.load_chat_header(character, chat_id) {
        Ok(header) => ChatFile {
            header,
            messages: Vec::new(),
            timing_len_hint: None,
        },
        Err(_) => return Vec::new(),
    };
    if !chat.settings().vector_memory_enabled.unwrap_or(true) {
        return Vec::new();
    }
    let (count, _) = match state.services.vectors.status(character, chat_id) {
        Ok(status) => status,
        Err(_) => return Vec::new(),
    };
    if count == 0 {
        return Vec::new();
    }
    match state
        .services
        .vectors
        .search_with_skipped(character, chat_id, query_vector, 4)
    {
        Ok((hits, skipped)) => {
            if skipped > 0 {
                tracing::warn!(
                    character = %character,
                    chat = %chat_id,
                    skipped,
                    query_dim = query_vector.len(),
                    "角色向量索引存在维度不一致的条目（已跳过）；切换 embedding 模型或来源后需要重建该角色索引"
                );
            }
            hits.into_iter()
                .map(|hit| crate::recall::SemanticCandidate {
                    text: hit.text,
                    score: hit.score,
                })
                .collect()
        }
        Err(_) => Vec::new(),
    }
}

pub(crate) fn recall_group_chat_memory_with_vector(
    state: &ApiState,
    group_id: &str,
    chat_id: &str,
    query_vector: &[f32],
) -> Vec<crate::recall::SemanticCandidate> {
    if query_vector.is_empty() {
        return Vec::new();
    }
    let chat = match state.engine.store.load_group_chat_header(group_id, chat_id) {
        Ok(header) => ChatFile {
            header,
            messages: Vec::new(),
            timing_len_hint: None,
        },
        Err(_) => return Vec::new(),
    };
    if !chat.settings().vector_memory_enabled.unwrap_or(true) {
        return Vec::new();
    }
    let namespace = group_vector_namespace(group_id);
    let (count, _) = match state.services.vectors.status(&namespace, chat_id) {
        Ok(status) => status,
        Err(_) => return Vec::new(),
    };
    if count == 0 {
        return Vec::new();
    }
    match state
        .services
        .vectors
        .search_with_skipped(&namespace, chat_id, query_vector, 4)
    {
        Ok((hits, skipped)) => {
            if skipped > 0 {
                tracing::warn!(
                    group = %group_id,
                    chat = %chat_id,
                    skipped,
                    query_dim = query_vector.len(),
                    "群向量索引存在维度不一致的条目（已跳过）；切换 embedding 模型或来源后需要重建该群索引"
                );
            }
            hits.into_iter()
                .map(|hit| crate::recall::SemanticCandidate {
                    text: hit.text,
                    score: hit.score,
                })
                .collect()
        }
        Err(_) => Vec::new(),
    }
}

#[path = "context_maintenance.rs"]
mod maintenance;
pub(crate) use maintenance::*;
