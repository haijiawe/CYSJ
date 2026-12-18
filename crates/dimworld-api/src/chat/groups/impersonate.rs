//! 群聊 impersonate 生成。

use super::*;

pub(super) fn select_group_impersonate_index(len: usize, seed: u64) -> usize {
    if len == 0 { 0 } else { (seed as usize) % len }
}

/// 群聊 impersonate：沿用既有约定 `generateGroupWrapper` 的 `activateImpersonate` —
/// 从群成员里随机挑一个作为当前角色，用群聊上下文 + impersonation 控制提示生成玩家草稿。
/// 结果不写进群聊记录、不推进变量/时间轴，只随 SSE done 回给前端。
#[allow(clippy::too_many_arguments)]
pub(super) async fn generate_group_impersonate(
    state: Arc<ApiState>,
    group_id: String,
    chat_id: String,
    group: Group,
    chat: ChatFile,
    rules: Vec<RegexRule>,
    request: GroupGenerateRequest,
    generation_lease: dimworld_store::ChatGenerationLease,
    started_at: std::time::Instant,
) -> Result<Response, ApiError> {
    if group.members.is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "这个群聊还没有成员，无法代写",
        ));
    }
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let start = select_group_impersonate_index(group.members.len(), seed);
    let mut chosen: Option<(String, CharacterCard)> = None;
    for offset in 0..group.members.len() {
        let member_id = &group.members[(start + offset) % group.members.len()];
        if let Ok(card) = state.engine.store.load_character(member_id) {
            chosen = Some((member_id.clone(), card));
            break;
        }
    }
    let Some((speaker_id, speaker)) = chosen else {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "群聊成员的角色卡都无法读取，无法代写",
        ));
    };
    let instruction = request
        .impersonate_instruction
        .as_deref()
        .map(str::trim)
        .unwrap_or("");
    let query = if instruction.is_empty() {
        chat.messages
            .last()
            .map(|message| message.active_text().to_string())
            .unwrap_or_default()
    } else {
        instruction.to_string()
    };
    let memory = recall_group_memory_bundle(&state, &group, &chat_id, &speaker_id, &query).await;
    let build = state
        .engine
        .build_group_context_with_memory(GroupContextInput {
            group: &group,
            speaker_id: &speaker_id,
            chat: &chat,
            user_input: instruction,
            author_note: None,
            continue_mode: false,
            generation_type: "impersonate",
            extra_memory: &[],
            vectorized_world_info: &[],
            memory: Some(&memory),
            present_ids: None,
        })
        .map_err(ApiError::from_engine)?;
    let prompt_tokens = build.plan.stats.total_tokens;
    let estimated = (prompt_tokens as u64).saturating_add(1_024);
    let quota = reserve_token_quota_for(&state, estimated).await?;
    let mut chat_request = state.engine.chat_request_for(&build);
    let engine = state.engine.clone();
    let user_name = build.settings.user_name.clone();
    let mut wrong_names: Vec<String> = Vec::new();
    for member in &group.members {
        if let Ok(card) = engine.store.load_character(member)
            && !card.name.trim().is_empty()
        {
            wrong_names.push(card.name.trim().to_string());
        }
    }
    if !wrong_names.iter().any(|name| name == speaker.name.trim()) {
        wrong_names.push(speaker.name.trim().to_string());
    }
    let activated_world_info = build.plan.activated_world_info.clone();
    let message_count = chat.messages.len();
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    tokio::spawn(async move {
        let _generation_lease = generation_lease;
        let mut attempt: i32 = 0;
        let (reply, text) = loop {
            attempt += 1;
            let mut stream = match engine.model.stream_chat(chat_request.clone()).await {
                Ok(stream) => stream,
                Err(err) => {
                    send_event(
                        &tx,
                        StreamEvent::Error {
                            message: err.to_string(),
                        },
                    )
                    .await;
                    return;
                }
            };
            let Some(reply) = pump(&mut stream, &tx).await else {
                return;
            };
            let cleaned = finalize_impersonation_text_with_names(
                &rules,
                &speaker,
                &user_name,
                &wrong_names,
                &reply.text,
            );
            if !cleaned.trim().is_empty() {
                break (reply, cleaned);
            }
            if attempt <= 1 {
                let previous = chat_request.max_tokens.unwrap_or(1024);
                chat_request.max_tokens = Some(previous.saturating_mul(4).min(16_384));
                tracing::warn!(
                    attempt,
                    reasoning_chars = reply.reasoning.chars().count(),
                    next_max_tokens = chat_request.max_tokens.unwrap_or_default(),
                    "群聊代写只返回推理或空正文，自动重试一次"
                );
                continue;
            }
            let message = if reply.reasoning.trim().is_empty() {
                "模型没有写出代写内容，请重试"
            } else {
                "模型只返回了推理、没有代写正文；请重试"
            };
            send_event(
                &tx,
                StreamEvent::Error {
                    message: message.into(),
                },
            )
            .await;
            return;
        };
        let Reply { usage, .. } = reply;
        let (prompt_used, completion_used, cached_used) = match usage {
            Some(usage) => (
                usage.prompt_tokens,
                usage.completion_tokens,
                usage.cached_tokens,
            ),
            None => (prompt_tokens as u64, engine.count_tokens(&text) as u64, 0),
        };
        record_generation_usage_tokens(
            &engine,
            "group",
            &speaker_id,
            &chat_id,
            prompt_used,
            completion_used,
            cached_used,
        )
        .await;
        quota.record_actual(prompt_used.saturating_add(completion_used));
        quota.settle().await;
        tracing::info!(
            group = group_id.as_str(),
            chat = chat_id.as_str(),
            speaker = speaker_id.as_str(),
            elapsed_ms = started_at.elapsed().as_millis() as u64,
            prompt_tokens = prompt_used,
            completion_tokens = completion_used,
            cached_tokens = cached_used,
            output_chars = text.chars().count(),
            "群聊代写完成"
        );
        send_event(
            &tx,
            StreamEvent::Done {
                text,
                message_count,
                activated_world_info,
            },
        )
        .await;
    });
    Ok(Sse::new(ReceiverStream::new(rx))
        .keep_alive(KeepAlive::default())
        .into_response())
}
