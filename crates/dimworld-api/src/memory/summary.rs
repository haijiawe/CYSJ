//! 记忆摘要请求与上下文/群聊摘要生成。

use super::*;

#[derive(Debug, Deserialize)]
pub(crate) struct ContextRequest {
    #[serde(default)]
    pub(super) user_input: String,
    #[serde(default)]
    pub(super) author_note: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct SummarizeMemoryRequest {
    #[serde(default = "default_keep_recent")]
    keep_recent: usize,
}

pub(crate) fn default_keep_recent() -> usize {
    6
}

pub(crate) async fn summarize_memory(
    State(state): State<Arc<ApiState>>,
    Path((character, chat)): Path<(String, String)>,
    Json(body): Json<SummarizeMemoryRequest>,
) -> Result<Json<SummarizeResponse>, ApiError> {
    // 手动摘要也是一次模型调用：先过日 token 配额，避免绕过限额。
    enforce_token_quota(&state).await?;
    if body.keep_recent > 50 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "keep_recent 不能超过 50",
        ));
    }
    let result = state
        .engine
        .summarize_memory(&character, &chat, body.keep_recent)
        .await
        .map_err(ApiError::from_engine)?;
    if let Some(usage) = result.usage {
        crate::record_generation_usage_tokens_for(
            &state.engine,
            &state.engine.config.model,
            "memory_summary",
            &character,
            &chat,
            usage.prompt_tokens,
            usage.completion_tokens,
            usage.cached_tokens,
        )
        .await;
    }
    Ok(Json(SummarizeResponse {
        summary: result.summary,
        covered_messages: result.covered_messages,
        total_messages: result.total_messages,
        keep_recent: result.keep_recent,
    }))
}

#[derive(Debug, Deserialize)]
pub(crate) struct GroupSummarizeMemoryRequest {
    #[serde(default = "default_keep_recent")]
    keep_recent: usize,
    member_id: Option<String>,
}

pub(crate) async fn summarize_group_memory(
    State(state): State<Arc<ApiState>>,
    Path((group_id, chat_id)): Path<(String, String)>,
    Json(body): Json<GroupSummarizeMemoryRequest>,
) -> Result<Json<GroupSummarizeResponse>, ApiError> {
    enforce_token_quota(&state).await?;
    if body.keep_recent > 50 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "keep_recent 不能超过 50",
        ));
    }
    let group = state
        .engine
        .store
        .load_group(&group_id)
        .map_err(ApiError::from_store)?;
    let member_id = body
        .member_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    if let Some(member) = member_id
        && !group.contains_member(member)
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "摘要成员不在这个群聊里",
        ));
    }
    let result = state
        .engine
        .summarize_group_memory(&group_id, &chat_id, body.keep_recent, member_id)
        .await
        .map_err(ApiError::from_engine)?;
    if let Some(usage) = result.usage {
        crate::record_generation_usage_tokens_for(
            &state.engine,
            &state.engine.config.model,
            "memory_summary",
            member_id.unwrap_or(group_id.as_str()),
            &chat_id,
            usage.prompt_tokens,
            usage.completion_tokens,
            usage.cached_tokens,
        )
        .await;
    }
    let scope = match member_id {
        Some(member) => MemoryScope::GroupMember {
            group_id: group_id.clone(),
            character_id: member.to_string(),
        },
        None => MemoryScope::Group {
            group_id: group_id.clone(),
        },
    };
    let supersedes: Vec<String> = state
        .engine
        .store
        .load_memory(&scope)
        .unwrap_or_default()
        .into_iter()
        .filter(|record| record.kind == MemoryKind::Summary)
        .map(|record| record.id)
        .collect();
    let mut record = MemoryRecord {
        scope,
        subject: member_id.map(|id| format!("character:{id}")),
        kind: MemoryKind::Summary,
        text: result.summary.clone(),
        importance: 90,
        confidence: 0.85,
        visibility: if member_id.is_some() {
            MemoryVisibility::Private
        } else {
            MemoryVisibility::Shared
        },
        tags: vec!["自动摘要".into()],
        source: MemorySource {
            chat_kind: "group".into(),
            group_id: Some(group_id.clone()),
            chat_id: chat_id.clone(),
            speaker_id: member_id.map(str::to_string),
            ..Default::default()
        },
        supersedes,
        ..Default::default()
    };
    record.audit(
        "summarize",
        Some("memory-agent".into()),
        Some("会话摘要".into()),
    );
    let saved = state
        .engine
        .store
        .save_memory_record(&record)
        .map_err(ApiError::from_store)?;
    Ok(Json(GroupSummarizeResponse {
        summary: result.summary,
        covered_messages: result.covered_messages,
        total_messages: result.total_messages,
        keep_recent: result.keep_recent,
        memory: Some(saved),
    }))
}
