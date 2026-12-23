//! 向量索引构建、增量更新与全量重建。

use super::*;

pub(crate) fn first_stale_index(
    index: &dimworld_services::VectorIndex,
    chat: &ChatFile,
    covered: usize,
    include_private: bool,
) -> Option<usize> {
    let current_chunks: Vec<Vec<String>> = chat
        .messages
        .iter()
        .take(covered)
        .map(|message| dimworld_services::chunk_text(message.active_text().trim(), 240))
        .collect();
    let mut indexed: std::collections::BTreeMap<usize, std::collections::BTreeSet<usize>> =
        std::collections::BTreeMap::new();
    let mut stale_from: Option<usize> = None;
    let mut mark = |message_index: usize| {
        stale_from = Some(stale_from.map_or(message_index, |current| current.min(message_index)));
    };
    for entry in &index.entries {
        let Some(message_index) = entry
            .metadata
            .get("message_index")
            .and_then(serde_json::Value::as_u64)
        else {
            return Some(0);
        };
        let message_index = message_index as usize;
        let Some(chunk_index) = entry
            .metadata
            .get("chunk_index")
            .and_then(serde_json::Value::as_u64)
        else {
            mark(message_index);
            continue;
        };
        indexed
            .entry(message_index)
            .or_default()
            .insert(chunk_index as usize);
        let expected = current_chunks
            .get(message_index)
            .and_then(|chunks| chunks.get(chunk_index as usize));
        if expected.map(String::as_str) != Some(entry.text.as_str()) {
            mark(message_index);
        }
    }
    for (message_index, chunks) in current_chunks.iter().enumerate() {
        let message = &chat.messages[message_index];
        let should_index = !message.is_system
            && (include_private || message.extra.get("visible_to").is_none())
            && !message.active_text().trim().is_empty();
        let expected = if should_index { chunks.len() } else { 0 };
        let actual = indexed
            .get(&message_index)
            .map_or(0, std::collections::BTreeSet::len);
        if actual != expected {
            mark(message_index);
        }
    }
    stale_from
}

pub(crate) async fn index_vectors(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
) -> Result<Json<VectorIndexResponse>, ApiError> {
    require_extension(&state, "vectors")?;
    let started_at = std::time::Instant::now();
    let (entries, model) = index_chat_vectors(&state, &character, &chat_id).await?;
    tracing::info!(
        character = character.as_str(),
        chat = chat_id.as_str(),
        entries,
        model = model.as_str(),
        elapsed_ms = started_at.elapsed().as_millis() as u64,
        "单聊向量索引重建完成"
    );
    Ok(Json(VectorIndexResponse {
        ok: true,
        entries,
        model,
    }))
}

/// 重建一个单聊会话的聊天向量索引。自动索引与手动按钮共用。
pub(crate) async fn index_chat_vectors(
    state: &ApiState,
    character: &str,
    chat_id: &str,
) -> Result<(usize, String), ApiError> {
    let chat = state
        .engine
        .store
        .load_chat(character, chat_id)
        .map_err(ApiError::from_store)?;
    index_chat_file_vectors(state, character, chat_id, &chat, true, false).await
}

pub(crate) async fn index_chat_file_vectors(
    state: &ApiState,
    namespace: &str,
    chat_id: &str,
    chat: &ChatFile,
    include_private: bool,
    incremental: bool,
) -> Result<(usize, String), ApiError> {
    let service = state
        .services
        .embedding
        .as_ref()
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "未配置嵌入服务"))?;
    // 增量模式只补“上次索引之后”的新消息：自动索引每轮都会跑，
    // 全量重建会把 embedding 成本推成 O(n²)（100 轮 ≈ 1 万次）。
    // `take` 把缓存里的索引直接移出来，`make_mut` 在独占时零拷贝。
    let mut shared = if incremental {
        state
            .services
            .vectors
            .take(namespace, chat_id)
            .unwrap_or_else(|_| std::sync::Arc::new(dimworld_services::VectorIndex::default()))
    } else {
        std::sync::Arc::new(dimworld_services::VectorIndex::default())
    };
    let index = std::sync::Arc::make_mut(&mut shared);
    // 只有「纯追加」才走 append 落盘；任何删除或换模型都必须整份重写，
    // 否则文件里会留下已经不在索引里的行。
    let mut rewrite = !incremental;
    let mut start = 0usize;
    if incremental
        && index.model == state.services.embedding_model
        && let Some(max_index) = index
            .entries
            .iter()
            .filter_map(|entry| entry.metadata.get("message_index"))
            .filter_map(serde_json::Value::as_u64)
            .max()
    {
        // 索引可能比会话长：重生成和删消息都会把历史截短。
        // 超出会话长度的条目必须删掉，否则会一直召回已经不存在的消息。
        // 起点按「索引覆盖到哪里」和「会话现在有多长」取小值。
        let covered = ((max_index as usize) + 1).min(chat.messages.len());
        start = covered;
        let before = index.entries.len();
        index.entries.retain(|entry| {
            entry
                .metadata
                .get("message_index")
                .and_then(serde_json::Value::as_u64)
                .is_some_and(|value| (value as usize) < covered)
        });
        if index.entries.len() != before {
            rewrite = true;
        }
        // 光是长度变短还不够：中间删一条会把后续消息整体前移，旧索引
        // 仍然指在原来的下标上。逐块比对当前正文，从第一个不一致处重排，
        // 这样旧版本留下的脏索引、或者清理失败的索引也不会一直少召回。
        if let Some(stale) = first_stale_index(index, chat, covered, include_private) {
            start = stale;
            rewrite = true;
            index.entries.retain(|entry| {
                entry
                    .metadata
                    .get("message_index")
                    .and_then(serde_json::Value::as_u64)
                    .is_some_and(|value| (value as usize) < stale)
            });
        }
    }
    if !incremental || index.model != state.services.embedding_model {
        index.entries.clear();
        rewrite = true;
    }
    let base_len = index.entries.len();
    let mut texts = Vec::new();
    let mut metas = Vec::new();
    for (index, message) in chat.messages.iter().enumerate().skip(start) {
        let text = message.active_text().trim();
        if text.is_empty() || message.is_system {
            continue;
        }
        // 群向量会被所有成员共享；悄悄话不进入共享索引，避免私密内容被其他成员召回。
        if !include_private && message.extra.get("visible_to").is_some() {
            continue;
        }
        for (chunk_index, chunk) in dimworld_services::chunk_text(text, 240)
            .into_iter()
            .enumerate()
        {
            texts.push(chunk.clone());
            metas.push(json!({
                "message_index": index,
                "chunk_index": chunk_index,
                "name": message.name,
                "is_user": message.is_user,
            }));
        }
    }
    let model = state.services.embedding_model.clone();
    if texts.is_empty() {
        if !index.entries.is_empty() {
            let total = index.entries.len();
            // 没有新消息：内容没变，只把索引放回缓存，不重写文件。
            state.services.vectors.remember(namespace, chat_id, shared);
            return Ok((total, model));
        }
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "聊天里没有可索引的消息",
        ));
    }
    let vectors = service
        .embed(EmbeddingRequest {
            texts: texts.clone(),
            model: None,
        })
        .await
        .map_err(ApiError::from_service)?;
    if vectors.len() != texts.len() {
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "嵌入返回条数与输入不一致",
        ));
    }
    index.model = model.clone();
    index.entries.reserve(texts.len());
    for (slot, (text, vector)) in texts.into_iter().zip(vectors).enumerate() {
        let meta = metas.get(slot).cloned().unwrap_or_else(|| json!({}));
        let id = format!("m{}-c{}", meta["message_index"], meta["chunk_index"]);
        index.entries.push(VectorEntry {
            id,
            text,
            vector,
            metadata: meta,
        });
    }
    let total = index.entries.len();
    let store = &state.services.vectors;
    if rewrite {
        store
            .save_shared(namespace, chat_id, shared)
            .map_err(ApiError::from_service)?;
    } else {
        store
            .append_shared(namespace, chat_id, &shared, &shared.entries[base_len..])
            .map_err(ApiError::from_service)?;
    }
    Ok((total, model))
}

pub(crate) fn group_vector_namespace(group_id: &str) -> String {
    format!("group-{group_id}")
}

pub(crate) async fn index_group_vectors(
    State(state): State<Arc<ApiState>>,
    Path((group_id, chat_id)): Path<(String, String)>,
) -> Result<Json<GroupVectorIndexResponse>, ApiError> {
    require_extension(&state, "vectors")?;
    let chat = state
        .engine
        .store
        .load_group_chat(&group_id, &chat_id)
        .map_err(ApiError::from_store)?;
    let namespace = group_vector_namespace(&group_id);
    let (entries, model) =
        index_chat_file_vectors(&state, &namespace, &chat_id, &chat, false, false).await?;
    Ok(Json(GroupVectorIndexResponse {
        entries,
        model,
        indexed_messages: chat.messages.len(),
    }))
}

/// 全部会话向量索引重建结果：用于切换 embedding 模型/来源后一次性刷新，
/// 不再要求用户逐个打开会话点重建。
#[derive(Debug, serde::Serialize)]
pub(crate) struct ReindexAllVectorsResponse {
    chats: usize,
    groups: usize,
    entries: usize,
    skipped: usize,
    failed: Vec<String>,
}

/// 重建所有单聊与群聊的共享向量索引。单个会话失败不影响其他会话，
/// 失败原因收集在 `failed` 里返回，便于前端提示。
pub(crate) async fn reindex_all_vectors(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<ReindexAllVectorsResponse>, ApiError> {
    require_extension(&state, "vectors")?;
    if state.services.embedding.is_none() {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "未配置嵌入服务",
        ));
    }
    let mut chats = 0usize;
    let mut groups = 0usize;
    let mut entries = 0usize;
    let mut skipped = 0usize;
    let mut failed = Vec::new();

    let characters = state
        .engine
        .store
        .list_characters()
        .map_err(ApiError::from_store)?;
    for character in characters {
        let chat_ids = match state.engine.store.list_chats(&character.id) {
            Ok(ids) => ids,
            Err(err) => {
                failed.push(format!("角色 {} 的会话列表读取失败：{err}", character.id));
                continue;
            }
        };
        for chat_id in chat_ids {
            match index_chat_vectors(&state, &character.id, &chat_id).await {
                Ok((count, _model)) => {
                    if count == 0 {
                        skipped += 1;
                    } else {
                        chats += 1;
                        entries += count;
                    }
                }
                Err(err) => {
                    let message = err.message().to_string();
                    if message.contains("没有可索引的消息") {
                        skipped += 1;
                    } else {
                        failed.push(format!("{}/{}：{message}", character.id, chat_id));
                    }
                }
            }
        }
    }

    let groups_list = state
        .engine
        .store
        .list_groups()
        .map_err(ApiError::from_store)?;
    for group in groups_list {
        let chat_ids = match state.engine.store.list_group_chats(&group.id) {
            Ok(ids) => ids,
            Err(err) => {
                failed.push(format!("群 {} 的会话列表读取失败：{err}", group.id));
                continue;
            }
        };
        let namespace = group_vector_namespace(&group.id);
        for chat_id in chat_ids {
            let chat = match state.engine.store.load_group_chat(&group.id, &chat_id) {
                Ok(chat) => chat,
                Err(err) => {
                    failed.push(format!("群 {}/{}：{err}", group.id, chat_id));
                    continue;
                }
            };
            match index_chat_file_vectors(&state, &namespace, &chat_id, &chat, false, false).await {
                Ok((count, _model)) => {
                    if count == 0 {
                        skipped += 1;
                    } else {
                        groups += 1;
                        entries += count;
                    }
                }
                Err(err) => {
                    let message = err.message().to_string();
                    if message.contains("没有可索引的消息") {
                        skipped += 1;
                    } else {
                        failed.push(format!("群 {}/{}：{message}", group.id, chat_id));
                    }
                }
            }
        }
    }

    tracing::info!(
        chats,
        groups,
        entries,
        skipped,
        failed = failed.len(),
        "全部会话向量索引重建完成"
    );
    Ok(Json(ReindexAllVectorsResponse {
        chats,
        groups,
        entries,
        skipped,
        failed,
    }))
}
