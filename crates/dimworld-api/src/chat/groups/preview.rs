//! 群聊上下文预览接口：只构建 prompt 与记忆命中，不调用模型。

use super::*;

/// 群聊 prompt 调试：只构建上下文，不写消息、不调用模型。返回这一轮
/// 实际选中的发言者、群/成员/世界记忆和激活的世界书条目。
/// 调试接口，和 `context_preview` 同理：`stats` 是提示词编译的中间结果。
pub(crate) async fn group_context_preview(
    State(state): State<Arc<ApiState>>,
    Path((group_id, chat_id)): Path<(String, String)>,
    Query(query): Query<ContextPreviewQuery>,
    Json(request): Json<GroupGenerateRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let group = state
        .engine
        .store
        .load_group(&group_id)
        .map_err(ApiError::from_store)?;
    // 预览只读尾巴：真实生成也只用最近的若干条，没必要整份读再序列化。
    let window = query.tail.unwrap_or(2000).clamp(1, 2000);
    let page = state
        .engine
        .store
        .load_group_chat_tail(&group_id, &chat_id, window)
        .map_err(ApiError::from_store)?;
    let total = page.total;
    let offset = page.offset;
    let shown = page.messages.len();
    let mut chat = ChatFile {
        header: page.header,
        messages: page.messages,
        timing_len_hint: None,
    };
    backfill_group_speakers(&state, &group, &mut chat);
    let rules = state
        .engine
        .store
        .load_regex_rules()
        .map_err(ApiError::from_store)?;
    let user_input = if request.continue_group {
        String::new()
    } else {
        apply_regex_rules(&rules, request.user_input.trim(), RegexTarget::UserInput)
    };
    let resolved = resolve_group_turn(
        &state,
        &group,
        &chat,
        request
            .speaker_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty()),
        request.private_to.as_deref(),
        &user_input,
        request.continue_group,
    )?;
    let user_input =
        apply_character_regex_scripts(&resolved.speaker, &user_input, RegexTarget::UserInput);
    let memory =
        recall_group_memory_bundle(&state, &group, &chat_id, &resolved.speaker_id, &user_input)
            .await;
    let build = state
        .engine
        .build_group_context_with_memory(GroupContextInput {
            group: &group,
            speaker_id: &resolved.speaker_id,
            chat: &chat,
            user_input: &user_input,
            author_note: None,
            continue_mode: request.continue_group,
            generation_type: if request.continue_group {
                "continue"
            } else {
                "normal"
            },
            extra_memory: &[],
            vectorized_world_info: &[],
            memory: Some(&memory),
            present_ids: None,
        })
        .map_err(ApiError::from_engine)?;
    let entries = state
        .engine
        .group_world_info(&group, &resolved.speaker_id)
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
        "speaker_id": resolved.speaker_id,
        "speaker_name": state
            .engine
            .store
            .load_actor(&resolved.speaker_id)
            .ok()
            .map(|actor| actor.display_name.trim().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| resolved.speaker.name.clone()),
        "private_to": resolved.private_to,
        "stats": build.plan.stats,
        "budget_tokens": build.plan.budget_tokens,
        "activated_world_info": activated,
        "preview_window": {
            "total": total,
            "offset": offset,
            "shown": shown,
            "truncated": offset > 0,
        },
        "memory": memory_hits_json(&state, &build.memory),
        "settings": {
            "temperature": build.settings.temperature,
            "top_p": build.settings.top_p,
            "max_tokens": build.settings.max_tokens,
        }
    })))
}
