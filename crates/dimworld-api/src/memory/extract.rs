//! 记忆抽取请求、转写、规范化、去重、信念更新与抽取处理。

use super::*;

#[derive(Debug, Deserialize, Default)]
pub(crate) struct ExtractMemoryRequest {
    #[serde(default)]
    pub(crate) limit: Option<usize>,
    pub(crate) member_id: Option<String>,
    pub(crate) scope_type: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct MemoryTranscript {
    text: String,
    message_from: Option<usize>,
    message_to: Option<usize>,
    message_count: usize,
}

#[path = "extract_support.rs"]
mod support;
pub(crate) use support::*;

impl MemoryTranscript {
    #[cfg(test)]
    pub(crate) fn text(&self) -> &str {
        &self.text
    }
}

pub(super) async fn apply_belief_updates(
    state: &Arc<ApiState>,
    scope: &MemoryScope,
    records: &[MemoryRecord],
    aliases: &[(String, String)],
) -> Result<(), ApiError> {
    let MemoryScope::Chat {
        character_id,
        chat_id,
    } = scope
    else {
        return Ok(());
    };
    let relationships: Vec<&MemoryRecord> = records
        .iter()
        .filter(|record| {
            record.kind == MemoryKind::Relationship && record.status == MemoryStatus::Active
        })
        .collect();
    if relationships.is_empty() {
        return Ok(());
    }
    // 抽取是后台/旁路任务，写回前必须抢生成租约并重读会话：抽取期间
    // 会话可能已经追加了新消息，直接用旧快照保存会把它们覆盖掉。
    // 短暂重试避免和同轮其它后台写回的毫秒级临界区撞车。
    let lease = crate::acquire_generation_lease(
        state,
        "chat",
        character_id,
        chat_id,
        std::time::Duration::from_millis(1500),
    )
    .await;
    if lease.is_none() {
        tracing::debug!(chat = %chat_id, "记忆写回角色认知跳过：会话正在生成");
        return Ok(());
    }
    let mut chat = state
        .engine
        .store
        .load_chat(character_id, chat_id)
        .map_err(ApiError::from_store)?;
    let mut beliefs = chat.actor_beliefs();
    let mut changed = false;
    for record in relationships {
        // 记忆抽取的 subject 是“这条记忆属于谁”，关系事实通常属于角色自己；
        // belief 需要的是“角色对谁”，所以关系主体是角色时从正文里找别名反推目标。
        let target_id = relationship_target_id(
            &record.text,
            record.subject.as_deref(),
            character_id,
            aliases,
        );
        if target_id == *character_id {
            continue;
        }
        let marker = format!("自动抽取:{}", record.id);
        let attitude = clip_memory_text(&record.text, 400);
        let delta = belief_trust_delta(&record.text, record.confidence);
        if let Some(existing) = beliefs
            .iter_mut()
            .find(|belief| belief.actor_id == *character_id && belief.target_id == target_id)
        {
            if existing.notes.contains(&marker) {
                continue;
            }
            existing.attitude = attitude;
            existing.trust = (existing.trust + delta).clamp(-100, 100);
            existing.notes = clip_memory_text(
                &format!("{}；{} {}", existing.notes, marker, record.text),
                1000,
            );
            changed = true;
        } else {
            beliefs.push(dimworld_domain::ActorBelief {
                actor_id: character_id.clone(),
                target_id: target_id.to_string(),
                attitude,
                trust: delta.clamp(-30, 30),
                knows: Vec::new(),
                notes: format!("{marker} {}", record.text),
            });
            changed = true;
        }
    }
    if changed {
        crate::relationship::commit_beliefs(
            &mut chat,
            &beliefs,
            "memory_extract",
            dimworld_store::current_time_ms(),
        );
        state
            .engine
            .store
            .save_chat(character_id, chat_id, &chat)
            .map_err(ApiError::from_store)?;
    }
    Ok(())
}

pub(crate) async fn save_extracted_facts(
    state: &Arc<ApiState>,
    scope: &MemoryScope,
    facts: &[dimworld_core::ExtractedFact],
    source: MemorySource,
    subject_aliases: &[(String, String)],
) -> Result<Vec<MemoryRecord>, ApiError> {
    let mut records = state
        .engine
        .store
        .load_memory(scope)
        .map_err(ApiError::from_store)?;
    let now = current_time_ms();
    let private = matches!(scope, MemoryScope::GroupMember { .. })
        || matches!(scope, MemoryScope::Character { .. });
    let mut saved = Vec::new();
    for fact in facts {
        let key = normalize_memory_text(&fact.text);
        if key.is_empty() {
            continue;
        }
        let existing = records.iter_mut().find(|record| {
            let record_key = normalize_memory_text(&record.text);
            record_key == key
                || (record.kind == fact.kind && memory_texts_near_duplicate(&record_key, &key))
        });
        if let Some(record) = existing {
            record.importance = record.importance.max(fact.importance);
            record.confidence = record.confidence.max(fact.confidence);
            record.updated_at_ms = now;
            if !record.tags.iter().any(|tag| tag == "自动抽取") {
                record.tags.push("自动抽取".into());
            }
            record.audit(
                "confirm",
                Some("memory-agent".into()),
                Some("抽取到同义事实，提升置信度".into()),
            );
            let updated = record.clone();
            let saved_record = state
                .engine
                .store
                .save_memory_record(&updated)
                .map_err(ApiError::from_store)?;
            saved.push(saved_record);
            continue;
        }
        let valid_supersedes: Vec<String> = fact
            .supersedes
            .iter()
            .filter(|id| records.iter().any(|record| &record.id == *id))
            .cloned()
            .collect();
        for old_id in &valid_supersedes {
            if let Some(old) = records.iter_mut().find(|record| &record.id == old_id) {
                old.status = MemoryStatus::Superseded;
                old.updated_at_ms = now;
                old.audit(
                    "supersede",
                    Some("memory-agent".into()),
                    Some(fact.text.clone()),
                );
            }
        }
        let mut record = MemoryRecord {
            scope: scope.clone(),
            subject: canonical_memory_subject(fact.subject.as_deref(), subject_aliases),
            kind: fact.kind,
            text: fact.text.clone(),
            importance: fact.importance,
            confidence: fact.confidence,
            visibility: if private {
                MemoryVisibility::Private
            } else {
                MemoryVisibility::Shared
            },
            tags: vec!["自动抽取".into()],
            source: source.clone(),
            in_world_time: fact
                .in_world_time
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string),
            created_at_ms: now,
            updated_at_ms: now,
            supersedes: valid_supersedes.clone(),
            ..Default::default()
        };
        record.audit(
            "extract",
            Some("memory-agent".into()),
            Some(format!("来源 {:?}", source.chat_kind)),
        );
        let saved_record = state
            .engine
            .store
            .save_memory_record(&record)
            .map_err(ApiError::from_store)?;
        for old_id in &valid_supersedes {
            if let Some(old) = records.iter().find(|record| &record.id == old_id).cloned() {
                state
                    .engine
                    .store
                    .save_memory_record(&old)
                    .map_err(ApiError::from_store)?;
            }
        }
        records.push(saved_record.clone());
        saved.push(saved_record);
    }
    if !saved.is_empty() {
        if let Err(err) = apply_belief_updates(state, scope, &saved, subject_aliases).await {
            tracing::warn!(error = %err.message, "自动更新角色认知失败");
        }
        crate::hooks::emit(
            "memory_extracted",
            serde_json::json!({
                "chat_kind": source.chat_kind,
                "chat": source.chat_id,
                "owner": scope.owner_key(),
                "count": saved.len(),
                "texts": saved.iter().map(|record| record.text.clone()).collect::<Vec<_>>(),
            }),
        );
    }
    Ok(saved)
}

/// 记忆抽取的模型调用入账：优先记 `memory_model`，没单独配置时用全局模型。
async fn record_memory_extract_usage(
    state: &ApiState,
    character: &str,
    chat_id: &str,
    usage: Option<dimworld_llm::ChatUsage>,
) {
    let Some(usage) = usage else {
        return;
    };
    let model = state
        .engine
        .config
        .memory_model
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| state.engine.config.model.clone());
    crate::record_generation_usage_tokens_for(
        &state.engine,
        &model,
        "memory_extract",
        character,
        chat_id,
        usage.prompt_tokens,
        usage.completion_tokens,
        usage.cached_tokens,
    )
    .await;
}

pub(crate) async fn extract_chat_memory(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
    Json(body): Json<ExtractMemoryRequest>,
) -> Result<Json<ExtractMemoryResponse>, ApiError> {
    // 抽取是一次模型调用：先过日 token 配额，超限直接 429，避免后台/手动抽取绕过限额。
    enforce_token_quota(&state).await?;
    let card = state
        .engine
        .store
        .load_character(&character)
        .map_err(ApiError::from_store)?;
    let chat = state
        .engine
        .store
        .load_chat(&character, &chat_id)
        .map_err(ApiError::from_store)?;
    let limit = body.limit.unwrap_or(40).clamp(10, 100);
    let user_name = chat
        .header
        .get("user_name")
        .and_then(|value| value.as_str())
        .unwrap_or("User");
    let scope_type = body.scope_type.as_deref().unwrap_or("chat");
    let scope = match scope_type {
        "character" => MemoryScope::Character {
            character_id: character.clone(),
        },
        _ => MemoryScope::Chat {
            character_id: character.clone(),
            chat_id: chat_id.clone(),
        },
    };
    let aliases = vec![
        (user_name.to_string(), "user".to_string()),
        (card.name.clone(), format!("character:{}", card.id)),
        (card.id.clone(), format!("character:{}", card.id)),
        ("用户".to_string(), "user".to_string()),
    ];
    let known = state.engine.store.load_memory(&scope).unwrap_or_default();
    let transcript = memory_transcript(&chat, user_name, None, limit);
    let (facts, usage) = state
        .engine
        .extract_memory_facts_with_usage(
            &transcript.text,
            &format!(
                "单人聊天：角色 {}（{}），用户 {}。{}",
                card.name,
                card.id,
                user_name,
                known_memory_hint(&known, &aliases)
            ),
        )
        .await
        .map_err(ApiError::from_engine)?;
    record_memory_extract_usage(&state, &character, &chat_id, usage).await;
    let source = MemorySource {
        chat_kind: "chat".into(),
        character_id: Some(character.clone()),
        chat_id: chat_id.clone(),
        message_from: transcript.message_from,
        message_to: transcript.message_to,
        ..Default::default()
    };
    let saved = save_extracted_facts(&state, &scope, &facts, source, &aliases).await?;
    Ok(Json(ExtractMemoryResponse {
        facts: facts_json(facts),
        count: saved.len(),
        records: saved,
        transcript_messages: transcript.message_count,
    }))
}

pub(crate) async fn extract_group_memory(
    State(state): State<Arc<ApiState>>,
    Path((group_id, chat_id)): Path<(String, String)>,
    Json(body): Json<ExtractMemoryRequest>,
) -> Result<Json<ExtractMemoryResponse>, ApiError> {
    enforce_token_quota(&state).await?;
    let group = state
        .engine
        .store
        .load_group(&group_id)
        .map_err(ApiError::from_store)?;
    let chat = state
        .engine
        .store
        .load_group_chat(&group_id, &chat_id)
        .map_err(ApiError::from_store)?;
    let member = body
        .member_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    if let Some(member) = member
        && !group.contains_member(member)
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "抽取成员不在这个群聊里",
        ));
    }
    let limit = body.limit.unwrap_or(40).clamp(10, 100);
    let user_name = chat
        .header
        .get("user_name")
        .and_then(|value| value.as_str())
        .unwrap_or("User");
    let transcript = memory_transcript(&chat, user_name, member, limit);
    let scope = match member {
        Some(id) => MemoryScope::GroupMember {
            group_id: group_id.clone(),
            character_id: id.to_string(),
        },
        None => MemoryScope::Group {
            group_id: group_id.clone(),
        },
    };
    let mut aliases = vec![
        (user_name.to_string(), "user".to_string()),
        (group.name.clone(), format!("group:{}", group.id)),
        (group.id.clone(), format!("group:{}", group.id)),
        ("用户".to_string(), "user".to_string()),
    ];
    for member_id in &group.members {
        if let Ok(card) = state.engine.store.load_character(member_id) {
            aliases.push((card.name.clone(), format!("character:{}", card.id)));
            aliases.push((card.id.clone(), format!("character:{}", card.id)));
        }
    }
    let known = state.engine.store.load_memory(&scope).unwrap_or_default();
    let mut context_hint = match member {
        Some(id) => format!(
            "群聊 {}（{}），抽取成员 {} 能看到的消息（含悄悄话）；只写这个成员知道的。",
            group.name, group_id, id
        ),
        None => format!(
            "群聊 {}（{}），只抽取公开消息；不要包含任何悄悄话或私密信息。",
            group.name, group_id
        ),
    };
    context_hint.push_str(&known_memory_hint(&known, &aliases));
    let (facts, usage) = state
        .engine
        .extract_memory_facts_with_usage(&transcript.text, &context_hint)
        .await
        .map_err(ApiError::from_engine)?;
    record_memory_extract_usage(
        &state,
        member
            .map(|id| id.to_string())
            .as_deref()
            .unwrap_or(&group_id),
        &chat_id,
        usage,
    )
    .await;
    let source = MemorySource {
        chat_kind: "group".into(),
        group_id: Some(group_id.clone()),
        chat_id: chat_id.clone(),
        speaker_id: member.map(str::to_string),
        message_from: transcript.message_from,
        message_to: transcript.message_to,
        ..Default::default()
    };
    let saved = save_extracted_facts(&state, &scope, &facts, source, &aliases).await?;
    Ok(Json(ExtractMemoryResponse {
        facts: facts_json(facts),
        count: saved.len(),
        records: saved,
        transcript_messages: transcript.message_count,
    }))
}
