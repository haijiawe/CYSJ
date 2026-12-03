//! 向量索引与时间轴：建索引、按语义检索、查看索引状态。

use super::*;

fn vector_hit_summary(hit: dimworld_services::VectorHit) -> VectorHitSummary {
    VectorHitSummary {
        id: hit.id,
        text: hit.text,
        score: hit.score,
        metadata: hit.metadata,
    }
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

pub(crate) async fn group_vector_status(
    State(state): State<Arc<ApiState>>,
    Path((group_id, chat_id)): Path<(String, String)>,
) -> Result<Json<VectorIndexState>, ApiError> {
    require_extension(&state, "vectors")?;
    let namespace = group_vector_namespace(&group_id);
    let (entries, model) = state
        .services
        .vectors
        .status(&namespace, &chat_id)
        .map_err(ApiError::from_service)?;
    Ok(Json(VectorIndexState { entries, model }))
}

#[derive(Debug, Deserialize)]
pub(crate) struct VectorSearchBody {
    query: String,
    #[serde(default = "default_top_k")]
    top_k: usize,
}

pub(crate) fn default_top_k() -> usize {
    4
}

pub(crate) async fn search_vectors(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
    Json(body): Json<VectorSearchBody>,
) -> Result<Json<VectorHitsResponse>, ApiError> {
    require_extension(&state, "vectors")?;
    let service = state
        .services
        .embedding
        .as_ref()
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "未配置嵌入服务"))?;
    if body.query.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "查询不能为空"));
    }
    let vectors = service
        .embed(EmbeddingRequest {
            texts: vec![body.query.clone()],
            model: None,
        })
        .await
        .map_err(ApiError::from_service)?;
    let Some(query) = vectors.into_iter().next() else {
        return Err(ApiError::new(StatusCode::BAD_GATEWAY, "嵌入返回为空"));
    };
    let hits = state
        .services
        .vectors
        .search(&character, &chat_id, &query, body.top_k)
        .map_err(ApiError::from_service)?;
    Ok(Json(VectorHitsResponse {
        hits: hits.into_iter().map(vector_hit_summary).collect(),
    }))
}

pub(crate) async fn search_group_vectors(
    State(state): State<Arc<ApiState>>,
    Path((group_id, chat_id)): Path<(String, String)>,
    Json(body): Json<VectorSearchBody>,
) -> Result<Json<VectorHitsResponse>, ApiError> {
    require_extension(&state, "vectors")?;
    let service = state
        .services
        .embedding
        .as_ref()
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "未配置嵌入服务"))?;
    if body.query.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "查询不能为空"));
    }
    let vectors = service
        .embed(EmbeddingRequest {
            texts: vec![body.query.clone()],
            model: None,
        })
        .await
        .map_err(ApiError::from_service)?;
    let Some(query) = vectors.into_iter().next() else {
        return Err(ApiError::new(StatusCode::BAD_GATEWAY, "嵌入返回为空"));
    };
    let namespace = group_vector_namespace(&group_id);
    let hits = state
        .services
        .vectors
        .search(&namespace, &chat_id, &query, body.top_k)
        .map_err(ApiError::from_service)?;
    Ok(Json(VectorHitsResponse {
        hits: hits.into_iter().map(vector_hit_summary).collect(),
    }))
}

/// 故事内时间轴：把消息按「第几天」压成区间，让前端能画时间线、
/// 也让「昨天」这类查询有地方落。
pub(crate) async fn chat_timeline(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
) -> Result<Json<TimelineResponse>, ApiError> {
    let chat = state
        .engine
        .store
        .load_chat(&character, &chat_id)
        .map_err(ApiError::from_store)?;
    let days: Vec<TimelineDay> = dimworld_core::story_time::timeline(&chat.messages)
        .into_iter()
        .map(|slice| {
            let preview: String = chat.messages[slice.from]
                .active_text()
                .chars()
                .take(40)
                .collect();
            TimelineDay {
                day: slice.day,
                from: slice.from,
                to: slice.to,
                count: slice.to - slice.from + 1,
                preview,
            }
        })
        .collect();
    Ok(Json(TimelineResponse {
        character_id: character,
        chat_id,
        current_day: dimworld_core::story_time::current_day(&chat.messages),
        total: chat.messages.len(),
        days,
    }))
}

pub(crate) async fn vector_status(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
) -> Result<Json<VectorStatus>, ApiError> {
    require_extension(&state, "vectors")?;
    let (entries, model) = state
        .services
        .vectors
        .status(&character, &chat_id)
        .map_err(ApiError::from_service)?;
    Ok(Json(VectorStatus {
        entries,
        model,
        embedding_configured: state.services.embedding.is_some(),
    }))
}
