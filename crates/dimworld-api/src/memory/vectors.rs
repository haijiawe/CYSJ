//! 向量索引与时间轴：建索引、按语义检索、查看索引状态。

use super::*;

#[path = "vectors_index.rs"]
mod index;
pub(crate) use index::*;
fn vector_hit_summary(hit: dimworld_services::VectorHit) -> VectorHitSummary {
    VectorHitSummary {
        id: hit.id,
        text: hit.text,
        score: hit.score,
        metadata: hit.metadata,
    }
}

/// 消息正文变了，旧向量就不再可信。清掉比重建便宜，也不会在嵌入服务
/// 不可用时把一次编辑请求变成 503；下一轮生成或手动重建会补回来。
pub(crate) fn invalidate_chat_vectors(state: &ApiState, character: &str, chat_id: &str) {
    if let Err(err) = state.services.vectors.clear(character, chat_id) {
        tracing::warn!(
            character,
            chat = chat_id,
            error = %err,
            "清理聊天向量索引失败，搜索端会按当前消息再过滤"
        );
    }
}

pub(crate) fn invalidate_group_chat_vectors(state: &ApiState, group_id: &str, chat_id: &str) {

    let namespace = group_vector_namespace(group_id);
    if let Err(err) = state.services.vectors.clear(&namespace, chat_id) {
        tracing::warn!(
            group = group_id,
            chat = chat_id,
            error = %err,
            "清理群会话向量索引失败，搜索端会按当前消息再过滤"
        );
    }
}

/// 搜索结果必须仍然对应当前会话里的消息：
/// 消息被删、索引下标越界、正文被改，都不能把旧句当成当前事实返回。
/// 群聊共享索引还要再挡一次 `visible_to`，避免索引残留把悄悄话带给全员。
fn vector_hit_matches_chat(
    chat: &ChatFile,
    hit: &dimworld_services::VectorHit,
    include_private: bool,
) -> bool {
    let Some(index) = hit.metadata.get("message_index").and_then(Value::as_u64) else {
        return false;
    };
    let Some(message) = chat.messages.get(index as usize) else {
        return false;
    };
    if !include_private && message.extra.get("visible_to").is_some() {
        return false;
    }
    let text = message.active_text();
    !text.is_empty() && text.contains(hit.text.as_str())
}

/// 找到第一条与当前正文不一致的索引条目。中间删消息会让后续下标整体前移，
/// 只看长度不够；从第一个不一致处重排，才能补回被前移覆盖的内容。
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
    let chat = state
        .engine
        .store
        .load_chat(&character, &chat_id)
        .map_err(ApiError::from_store)?;
    let (hits, skipped) = state
        .services
        .vectors
        .search_with_skipped(&character, &chat_id, &query, body.top_k)
        .map_err(ApiError::from_service)?;
    if skipped > 0 {
        tracing::warn!(
            character = %character,
            chat = %chat_id,
            skipped,
            query_dim = query.len(),
            "向量索引存在维度不一致的条目（已跳过）；切换 embedding 模型或来源后需要重建该会话索引"
        );
    }
    Ok(Json(VectorHitsResponse {
        hits: hits
            .into_iter()
            .filter(|hit| vector_hit_matches_chat(&chat, hit, true))
            .map(vector_hit_summary)
            .collect(),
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
    let chat = state
        .engine
        .store
        .load_group_chat(&group_id, &chat_id)
        .map_err(ApiError::from_store)?;
    let namespace = group_vector_namespace(&group_id);
    let (hits, skipped) = state
        .services
        .vectors
        .search_with_skipped(&namespace, &chat_id, &query, body.top_k)
        .map_err(ApiError::from_service)?;
    if skipped > 0 {
        tracing::warn!(
            group = %group_id,
            chat = %chat_id,
            skipped,
            query_dim = query.len(),
            "群向量索引存在维度不一致的条目（已跳过）；切换 embedding 模型或来源后需要重建该群索引"
        );
    }
    Ok(Json(VectorHitsResponse {
        hits: hits
            .into_iter()
            .filter(|hit| vector_hit_matches_chat(&chat, hit, false))
            .map(vector_hit_summary)
            .collect(),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(index: usize, text: &str) -> dimworld_services::VectorHit {
        dimworld_services::VectorHit {
            id: format!("m{index}-c0"),
            text: text.to_string(),
            score: 1.0,
            metadata: serde_json::json!({ "message_index": index }),
        }
    }

    fn entry(index: usize, text: &str) -> dimworld_services::VectorEntry {
        dimworld_services::VectorEntry {
            id: format!("m{index}-c0"),
            text: text.to_string(),
            vector: vec![0.0],
            metadata: serde_json::json!({
                "message_index": index,
                "chunk_index": 0,
            }),
        }
    }

    #[test]
    fn incremental_index_rebuilds_from_first_shifted_message() {
        let mut chat = ChatFile {
            messages: vec![
                ChatMessage::user("Traveler", "第一条"),
                ChatMessage::assistant("Serena", "第二条"),
                ChatMessage::assistant("Serena", "第三条"),
            ],
            ..Default::default()
        };
        let mut index = dimworld_services::VectorIndex::default();
        index.entries.push(entry(0, "第一条"));
        index.entries.push(entry(1, "第二条"));
        index.entries.push(entry(2, "第三条"));
        assert_eq!(first_stale_index(&index, &chat, 3, true), None);

        chat.messages[2].mes.push_str("（追加内容）");
        assert_eq!(first_stale_index(&index, &chat, 3, true), Some(2));
        chat.messages[2].mes = "第三条".into();

        chat.messages.remove(1);
        assert_eq!(first_stale_index(&index, &chat, 2, true), Some(1));

        chat.messages[0].mes = "改过的第一条".into();
        assert_eq!(first_stale_index(&index, &chat, 2, true), Some(0));
    }

    #[test]
    fn vector_hit_must_match_current_message_text() {
        let chat = ChatFile {
            messages: vec![ChatMessage {
                mes: "现在的正文".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(!vector_hit_matches_chat(
            &chat,
            &hit(0, "编辑前的旧正文"),
            true
        ));
        assert!(vector_hit_matches_chat(&chat, &hit(0, "现在的正文"), true));
        assert!(!vector_hit_matches_chat(&chat, &hit(5, "越界消息"), true));

        let private = ChatFile {
            messages: vec![ChatMessage {
                mes: "只给一个人看的悄悄话".into(),
                extra: serde_json::json!({ "visible_to": "lyra" }),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(!vector_hit_matches_chat(
            &private,
            &hit(0, "只给一个人看的悄悄话"),
            false
        ));
        assert!(vector_hit_matches_chat(
            &private,
            &hit(0, "只给一个人看的悄悄话"),
            true
        ));
    }
}
