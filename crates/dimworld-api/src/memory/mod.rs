//! 记忆：抽取、去重、CRUD、按 scope 召回、上下文预览，以及后台自动维护。

use super::*;
use crate::scene;
use dimworld_contract::{MemoryGraphEdge, MemoryGraphNode};

#[derive(Debug, Deserialize)]
pub(crate) struct ContextRequest {
    #[serde(default)]
    user_input: String,
    #[serde(default)]
    author_note: Option<String>,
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

impl MemoryTranscript {
    #[cfg(test)]
    pub(crate) fn text(&self) -> &str {
        &self.text
    }
}

fn message_present_for(message: &ChatMessage, member_id: &str) -> bool {
    message
        .extra
        .get("present")
        .and_then(serde_json::Value::as_array)
        .map(|present| {
            present
                .iter()
                .any(|value| value.as_str() == Some(member_id))
        })
        .unwrap_or(true)
}

/// 低声话只进入能听见它的人的记忆：成员抽取按 earshot 判断，
/// 群级抽取只收公开消息，避免悄悄话被摘要成所有人都知道的事实。
fn message_in_earshot(message: &ChatMessage, member: Option<&str>) -> bool {
    let Some(earshot) = message
        .extra
        .get("dimworld_earshot")
        .and_then(Value::as_array)
    else {
        return true;
    };
    let Some(member) = member else {
        return false;
    };
    earshot
        .iter()
        .filter_map(Value::as_str)
        .any(|id| id == member)
}

pub(crate) fn memory_transcript(
    chat: &ChatFile,
    user_name: &str,
    visible_to: Option<&str>,
    limit: usize,
) -> MemoryTranscript {
    let mut lines: Vec<(usize, String)> = chat
        .messages
        .iter()
        .enumerate()
        .filter(|(_, message)| !message.is_system && !message.active_text().trim().is_empty())
        .filter(|(_, message)| match visible_to {
            Some(member) => {
                message.is_visible_to(member)
                    && message_present_for(message, member)
                    && message_in_earshot(message, Some(member))
            }
            None => {
                message.is_visible_to("")
                    && message_present_for(message, "")
                    && message_in_earshot(message, None)
            }
        })
        .map(|(index, message)| {
            let speaker = if message.is_user {
                user_name
            } else {
                message.name.as_str()
            };
            (
                index,
                format!("{speaker}：{}", message.active_text().trim()),
            )
        })
        .collect();
    if lines.len() > limit {
        lines = lines.split_off(lines.len() - limit);
    }
    MemoryTranscript {
        message_from: lines.first().map(|(index, _)| *index),
        message_to: lines.last().map(|(index, _)| *index),
        message_count: lines.len(),
        text: lines
            .into_iter()
            .map(|(_, line)| line)
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

pub(crate) fn normalize_memory_text(text: &str) -> String {
    text.chars()
        .filter(|ch| !ch.is_whitespace())
        .filter(|ch| !ch.is_ascii_punctuation())
        .filter(|ch| !"，。！？、；：…—“”‘’（）【】《》".contains(*ch))
        .flat_map(char::to_lowercase)
        .collect()
}

pub(crate) fn truncate_memory_text(text: &str, max_chars: usize) -> String {
    let mut out: String = text.trim().chars().take(max_chars).collect();
    if text.trim().chars().count() > max_chars {
        out.push('…');
    }
    out.replace('\n', " ")
}

/// 把模型自由填写的 subject 归一到稳定 id。别名表由调用方按当前
/// 会话/群成员构造，避免同一个主体在记忆库里分裂成多条。
pub(crate) fn canonical_memory_subject(
    raw: Option<&str>,
    aliases: &[(String, String)],
) -> Option<String> {
    let raw = raw?.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("null") {
        return None;
    }
    let lower = raw.to_lowercase();
    if matches!(
        lower.as_str(),
        "user" | "player" | "旅行者" | "用户" | "我" | "玩家"
    ) {
        return Some("user".into());
    }
    for (alias, canonical) in aliases {
        let alias_lower = alias.trim().to_lowercase();
        if alias_lower.is_empty() {
            continue;
        }
        if lower == alias_lower
            || lower == format!("character:{alias_lower}")
            || lower == format!("group:{alias_lower}")
            || lower == format!("world:{alias_lower}")
        {
            return Some(canonical.clone());
        }
    }
    // 已经是标准前缀但 id 大小写不一致时，按别名表修正。
    if let Some(id) = lower.strip_prefix("character:")
        && let Some((_, canonical)) = aliases.iter().find(|(alias, _)| alias.to_lowercase() == id)
    {
        return Some(canonical.clone());
    }
    Some(raw.to_string())
}

pub(crate) fn alias_hint(aliases: &[(String, String)]) -> String {
    if aliases.is_empty() {
        return String::new();
    }
    let mut parts = Vec::new();
    for (alias, canonical) in aliases.iter().take(24) {
        if alias.trim().is_empty() || alias == canonical {
            continue;
        }
        parts.push(format!("{alias}={canonical}"));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("\n主体别名：{}。", parts.join("，"))
    }
}

pub(crate) fn known_memory_hint(records: &[MemoryRecord], aliases: &[(String, String)]) -> String {
    if records.is_empty() {
        return String::new();
    }
    let mut known: Vec<_> = records.iter().collect();
    // 最多给模型 30 条旧记忆；优先最近更新的，避免 prompt 被旧库撑爆。
    known.sort_by_key(|record| std::cmp::Reverse(record.updated_at_ms));
    let mut out = String::from(
        "\n\n已知记忆（若新事实明确否定/替换其中一条，把它加入 supersedes；只填真实存在的 id）：",
    );
    out.push_str(&alias_hint(aliases));
    for record in known.into_iter().take(30) {
        out.push_str(&format!(
            "\n- id={} kind={} subject={} text={}",
            record.id,
            serde_json::to_value(record.kind)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_else(|| "fact".into()),
            record.subject.as_deref().unwrap_or("null"),
            truncate_memory_text(&record.text, 160)
        ));
    }
    out
}

/// 抽取结果常把同一句话换个语序/加个虚词；长约 8 字以上、bigram 重合度
/// 达到 80% 时视为同一条，避免每抽取一次就多一条近似记忆。
pub(crate) fn memory_texts_near_duplicate(left: &str, right: &str) -> bool {
    if left == right {
        return true;
    }
    let left_chars: Vec<char> = left.chars().collect();
    let right_chars: Vec<char> = right.chars().collect();
    if left_chars.len().min(right_chars.len()) < 8 {
        return false;
    }
    let left_grams: std::collections::HashSet<(char, char)> = left_chars
        .windows(2)
        .map(|pair| (pair[0], pair[1]))
        .collect();
    let right_grams: std::collections::HashSet<(char, char)> = right_chars
        .windows(2)
        .map(|pair| (pair[0], pair[1]))
        .collect();
    let intersection = left_grams.intersection(&right_grams).count();
    let union = left_grams.union(&right_grams).count();
    union > 0 && intersection as f32 / union as f32 >= 0.8
}

fn clip_memory_text(value: &str, max_chars: usize) -> String {
    value.trim().chars().take(max_chars).collect()
}

fn belief_trust_delta(text: &str, confidence: f32) -> i32 {
    let positive = [
        "信任", "亲近", "好感", "喜欢", "盟友", "合作", "认可", "尊敬", "救",
    ];
    let negative = [
        "戒备", "敌意", "恨", "杀", "背叛", "威胁", "骗", "偷", "抢", "伤",
    ];
    let mut raw = 0i32;
    for word in positive {
        if text.contains(word) {
            raw += 6;
        }
    }
    for word in negative {
        if text.contains(word) {
            raw -= 8;
        }
    }
    (raw as f32 * confidence.clamp(0.0, 1.0)).round() as i32
}

/// 自动抽取到“关系”类事实后，把角色对目标的信任和态度写回聊天 header。
/// 只更新单聊；群聊的关系边容易把“谁对谁”搞混，先不静默改群认知。
fn relationship_target_id(
    record_text: &str,
    subject: Option<&str>,
    character_id: &str,
    aliases: &[(String, String)],
) -> String {
    let subject = subject.unwrap_or("user");
    let subject_id = if subject == "user" {
        "user"
    } else if let Some(id) = subject.strip_prefix("character:") {
        id
    } else {
        subject
    };
    if subject_id != character_id {
        return subject_id.to_string();
    }
    let self_alias = format!("character:{character_id}");
    aliases
        .iter()
        .filter(|(name, id)| id != character_id && id != &self_alias && !name.trim().is_empty())
        .find(|(name, _)| record_text.contains(name))
        .map(|(_, id)| id.clone())
        .unwrap_or_else(|| "user".to_string())
}

fn apply_belief_updates(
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
        chat.set_actor_beliefs(&beliefs);
        state
            .engine
            .store
            .save_chat(character_id, chat_id, &chat)
            .map_err(ApiError::from_store)?;
    }
    Ok(())
}

pub(crate) fn save_extracted_facts(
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
        if let Err(err) = apply_belief_updates(state, scope, &saved, subject_aliases) {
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

pub(crate) async fn extract_chat_memory(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
    Json(body): Json<ExtractMemoryRequest>,
) -> Result<Json<ExtractMemoryResponse>, ApiError> {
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
    let facts = state
        .engine
        .extract_memory_facts(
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
    let source = MemorySource {
        chat_kind: "chat".into(),
        character_id: Some(character.clone()),
        chat_id: chat_id.clone(),
        message_from: transcript.message_from,
        message_to: transcript.message_to,
        ..Default::default()
    };
    let saved = save_extracted_facts(&state, &scope, &facts, source, &aliases)?;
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
    let facts = state
        .engine
        .extract_memory_facts(&transcript.text, &context_hint)
        .await
        .map_err(ApiError::from_engine)?;
    let source = MemorySource {
        chat_kind: "group".into(),
        group_id: Some(group_id.clone()),
        chat_id: chat_id.clone(),
        speaker_id: member.map(str::to_string),
        message_from: transcript.message_from,
        message_to: transcript.message_to,
        ..Default::default()
    };
    let saved = save_extracted_facts(&state, &scope, &facts, source, &aliases)?;
    Ok(Json(ExtractMemoryResponse {
        facts: facts_json(facts),
        count: saved.len(),
        records: saved,
        transcript_messages: transcript.message_count,
    }))
}

// ---------------------------------------------------------------------------
// 记忆库 API
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub(crate) struct MemoryListQuery {
    scope_type: String,
    character_id: Option<String>,
    chat_id: Option<String>,
    group_id: Option<String>,
    world_id: Option<String>,
    subject: Option<String>,
    q: Option<String>,
    limit: Option<usize>,
    /// 可选状态过滤：active / superseded / archived；不传则返回全部。
    status: Option<String>,
    /// 后台记忆总览：列出所有角色 / 最近会话 / 群 / 世界的作用域，而不只当前上下文。
    all: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct MemoryArchiveRequest {
    scope: MemoryScope,
    id: String,
    #[serde(default = "default_archive_state")]
    archived: bool,
    #[serde(default)]
    reason: Option<String>,
}

fn default_archive_state() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub(crate) struct MemoryRecallRequest {
    scope: MemoryScope,
    #[serde(default)]
    query: String,
    subject: Option<String>,
    limit: Option<usize>,
    /// 可选：按某个角色/阵营的访问边界过滤；后台总览不传时返回全部。
    actor_id: Option<String>,
    faction: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct MemoryDeleteRequest {
    scope: MemoryScope,
    id: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct MemoryPurgeRequest {
    scope: MemoryScope,
    id: String,
    #[serde(default)]
    reason: Option<String>,
}

pub(crate) fn scope_from_query(query: &MemoryListQuery) -> Result<MemoryScope, ApiError> {
    let required = |value: &Option<String>, name: &str| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(ToOwned::to_owned)
            .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("缺少 {name}")))
    };
    match query.scope_type.as_str() {
        "global" => Ok(MemoryScope::Global),
        "character" => Ok(MemoryScope::Character {
            character_id: required(&query.character_id, "character_id")?,
        }),
        "chat" => Ok(MemoryScope::Chat {
            character_id: required(&query.character_id, "character_id")?,
            chat_id: required(&query.chat_id, "chat_id")?,
        }),
        "group" => Ok(MemoryScope::Group {
            group_id: required(&query.group_id, "group_id")?,
        }),
        "group_member" => Ok(MemoryScope::GroupMember {
            group_id: required(&query.group_id, "group_id")?,
            character_id: required(&query.character_id, "character_id")?,
        }),
        "world" => Ok(MemoryScope::World {
            world_id: required(&query.world_id, "world_id")?,
        }),
        other => Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            format!("未知记忆 scope: {other}"),
        )),
    }
}

pub(crate) fn filter_memory_records(
    mut records: Vec<MemoryRecord>,
    subject: Option<&str>,
    q: Option<&str>,
    status: Option<&str>,
    limit: usize,
) -> Vec<MemoryRecord> {
    records.retain(|record| {
        if let Some(status) = status.map(str::trim).filter(|s| !s.is_empty()) {
            let matches = match status {
                "active" => record.status == MemoryStatus::Active,
                "superseded" => record.status == MemoryStatus::Superseded,
                "archived" => record.status == MemoryStatus::Archived,
                _ => true,
            };
            if !matches {
                return false;
            }
        }
        if let Some(subject) = subject.map(str::trim).filter(|s| !s.is_empty())
            && record.subject.as_deref() != Some(subject)
            && !record
                .subject
                .as_deref()
                .is_some_and(|value| value.contains(subject))
        {
            return false;
        }
        if let Some(q) = q.map(str::trim).filter(|s| !s.is_empty())
            && !record.text.to_lowercase().contains(&q.to_lowercase())
        {
            return false;
        }
        true
    });
    records.into_iter().take(limit).collect()
}

/// 生成上下文必须按“当前说话者”过滤，不能只按 scope 过滤：
/// 同一个群共享 scope 里可能有 faction/character-only 记录。
pub(crate) fn visible_memory_records(
    records: Vec<MemoryRecord>,
    actor_id: &str,
    faction: Option<&str>,
) -> Vec<MemoryRecord> {
    records
        .into_iter()
        .filter(|record| record.is_visible_to(actor_id, faction))
        .collect()
}

/// 事实的字段定义在 `dimworld-core`，契约层不引 core（会把 engine 拖进前端依赖），
/// 所以这里统一转成 JSON 再交出去。
pub(crate) fn facts_json(facts: Vec<ExtractedFact>) -> Vec<serde_json::Value> {
    facts
        .into_iter()
        .filter_map(|fact| serde_json::to_value(fact).ok())
        .collect()
}

pub(crate) async fn list_memory(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<MemoryListQuery>,
) -> Result<Json<MemoryListResponse>, ApiError> {
    let scope = scope_from_query(&query)?;
    // 单聊旧摘要第一次被打开记忆页时迁移，不要求用户手动点一次按钮。
    if let MemoryScope::Chat {
        character_id,
        chat_id,
    } = &scope
        && let Ok(chat) = state.engine.store.load_chat(character_id, chat_id)
        && let Some(summary) = chat.settings().memory_summary
    {
        let _ = state
            .engine
            .store
            .import_chat_summary(character_id, chat_id, &summary);
    }
    let records = state
        .engine
        .store
        .load_memory(&scope)
        .map_err(ApiError::from_store)?;
    let records = filter_memory_records(
        records,
        query.subject.as_deref(),
        query.q.as_deref(),
        query.status.as_deref(),
        query.limit.unwrap_or(100).min(500),
    );
    let owner = scope.owner_key();
    Ok(Json(MemoryListResponse {
        scope,
        owner,
        records,
    }))
}

pub(crate) async fn memory_graph(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<MemoryListQuery>,
) -> Result<Json<MemoryGraphResponse>, ApiError> {
    let scope = scope_from_query(&query)?;
    let records = state
        .engine
        .store
        .load_memory(&scope)
        .map_err(ApiError::from_store)?;
    let status = query.status.as_deref().unwrap_or("active");
    let records = filter_memory_records(
        records,
        query.subject.as_deref(),
        query.q.as_deref(),
        Some(status),
        query.limit.unwrap_or(100).min(500),
    );
    let root_label = match &scope {
        MemoryScope::Character { character_id } | MemoryScope::Chat { character_id, .. } => state
            .engine
            .store
            .load_character(character_id)
            .map(|card| card.name)
            .unwrap_or_else(|_| character_id.clone()),
        MemoryScope::Group { group_id } => state
            .engine
            .store
            .load_group(group_id)
            .map(|group| group.name)
            .unwrap_or_else(|_| group_id.clone()),
        MemoryScope::GroupMember {
            group_id,
            character_id,
        } => format!("{group_id} / {character_id}"),
        MemoryScope::World { world_id } => world_id.clone(),
        MemoryScope::Global => "全局".into(),
    };
    let root_subject = match &scope {
        MemoryScope::Character { character_id } | MemoryScope::Chat { character_id, .. } => {
            Some(format!("character:{character_id}"))
        }
        MemoryScope::Group { group_id } => Some(format!("group:{group_id}")),
        _ => None,
    };
    Ok(Json(build_memory_graph(
        scope,
        root_label,
        root_subject.as_deref(),
        records,
    )))
}

fn graph_kind(record: &MemoryRecord) -> &'static str {
    match &record.kind {
        MemoryKind::Relationship => "relationship",
        MemoryKind::Promise => "task",
        MemoryKind::Event => "event",
        MemoryKind::WorldState => "state",
        MemoryKind::Fact | MemoryKind::Preference | MemoryKind::Secret | MemoryKind::Summary => {
            if graph_is_item(record) {
                "item"
            } else {
                "fact"
            }
        }
    }
}

fn graph_kind_label(kind: &str) -> &'static str {
    match kind {
        "relationship" => "关系",
        "task" => "任务",
        "item" => "物品",
        "event" => "事件",
        "state" => "状态",
        _ => "事实",
    }
}

fn graph_is_item(record: &MemoryRecord) -> bool {
    if record
        .tags
        .iter()
        .any(|tag| matches!(tag.as_str(), "物品" | "道具" | "item"))
    {
        return true;
    }
    const ITEM_WORDS: &[&str] = &[
        "灵石",
        "丹药",
        "伤药",
        "药膏",
        "令牌",
        "符",
        "剑",
        "刀",
        "匕首",
        "硬币",
        "铜钱",
        "银两",
        "地图",
        "钥匙",
        "储物袋",
        "法宝",
        "玉佩",
        "玉简",
        "书",
        "卷轴",
        "酒",
        "茶",
    ];
    ITEM_WORDS.iter().any(|word| record.text.contains(word))
}

fn graph_label(value: &str, max_chars: usize) -> String {
    let text = value.trim();
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push('…');
    out
}

fn graph_subject_label(subject: &str) -> String {
    match subject {
        "user" => "用户".into(),
        value => value
            .strip_prefix("character:")
            .or_else(|| value.strip_prefix("group:"))
            .or_else(|| value.strip_prefix("world:"))
            .unwrap_or(value)
            .to_string(),
    }
}

fn build_memory_graph(
    scope: MemoryScope,
    root_label: String,
    root_subject: Option<&str>,
    records: Vec<MemoryRecord>,
) -> MemoryGraphResponse {
    let mut nodes = vec![MemoryGraphNode {
        id: "root".into(),
        label: root_label,
        kind: "character".into(),
        detail: scope.owner_key(),
        importance: 100,
        record_id: None,
    }];
    let mut edges = Vec::new();
    let mut counts = std::collections::BTreeMap::new();
    let mut seen_subjects = std::collections::BTreeSet::new();
    for record in records {
        let kind = graph_kind(&record);
        *counts.entry(kind.to_string()).or_insert(0) += 1;
        let node_id = format!("memory:{}", record.id);
        nodes.push(MemoryGraphNode {
            id: node_id.clone(),
            label: graph_label(&record.text, 44),
            kind: kind.into(),
            detail: record.text.clone(),
            importance: record.importance,
            record_id: Some(record.id.clone()),
        });
        edges.push(MemoryGraphEdge {
            source: "root".into(),
            target: node_id.clone(),
            label: graph_kind_label(kind).into(),
            kind: kind.into(),
        });
        if let Some(subject) = record
            .subject
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            && root_subject != Some(subject)
        {
            let subject_id = format!("subject:{subject}");
            if seen_subjects.insert(subject_id.clone()) {
                nodes.push(MemoryGraphNode {
                    id: subject_id.clone(),
                    label: graph_subject_label(subject),
                    kind: "entity".into(),
                    detail: subject.to_string(),
                    importance: 60,
                    record_id: None,
                });
            }
            edges.push(MemoryGraphEdge {
                source: subject_id.clone(),
                target: node_id,
                label: "关于".into(),
                kind: "subject".into(),
            });
            if kind == "relationship" {
                edges.push(MemoryGraphEdge {
                    source: "root".into(),
                    target: subject_id,
                    label: graph_label(&record.text, 22),
                    kind: "relationship".into(),
                });
            }
        }
    }
    let owner = scope.owner_key();
    MemoryGraphResponse {
        scope,
        owner,
        nodes,
        edges,
        counts,
    }
}

pub(crate) async fn create_memory(
    State(state): State<Arc<ApiState>>,
    Json(mut record): Json<MemoryRecord>,
) -> Result<Json<MemoryRecordResponse>, ApiError> {
    validate_memory_record(&record)?;
    record.id.clear();
    record.status = MemoryStatus::Active;
    record.audit.clear();
    record.audit("create", Some("api".into()), None);
    let saved = state
        .engine
        .store
        .save_memory_record(&record)
        .map_err(ApiError::from_store)?;
    Ok(Json(MemoryRecordResponse { record: saved }))
}

pub(crate) async fn update_memory(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(mut record): Json<MemoryRecord>,
) -> Result<Json<MemoryRecordResponse>, ApiError> {
    validate_memory_record(&record)?;
    record.id = id.clone();
    let existing = state
        .engine
        .store
        .load_memory(&record.scope)
        .map_err(ApiError::from_store)?
        .into_iter()
        .find(|item| item.id == id);
    if let Some(existing) = existing {
        record.created_at_ms = existing.created_at_ms;
        record.audit = existing.audit;
    }
    record.audit("update", Some("api".into()), None);
    let saved = state
        .engine
        .store
        .save_memory_record(&record)
        .map_err(ApiError::from_store)?;
    Ok(Json(MemoryRecordResponse { record: saved }))
}

/// 软归档：保留记录和审计，不物理删除，召回时自动跳过。
pub(crate) async fn archive_memory(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<MemoryArchiveRequest>,
) -> Result<Json<MemoryRecordResponse>, ApiError> {
    let mut record = state
        .engine
        .store
        .load_memory(&body.scope)
        .map_err(ApiError::from_store)?
        .into_iter()
        .find(|item| item.id == body.id)
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "记忆不存在"))?;
    record.status = if body.archived {
        MemoryStatus::Archived
    } else {
        MemoryStatus::Active
    };
    record.audit(
        if body.archived { "archive" } else { "restore" },
        Some("api".into()),
        body.reason,
    );
    let saved = state
        .engine
        .store
        .save_memory_record(&record)
        .map_err(ApiError::from_store)?;
    Ok(Json(MemoryRecordResponse { record: saved }))
}

pub(crate) async fn delete_memory(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<MemoryDeleteRequest>,
) -> Result<Json<OkResponse>, ApiError> {
    let removed = state
        .engine
        .store
        .delete_memory(&body.scope, &body.id)
        .map_err(ApiError::from_store)?;
    if !removed {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "记忆不存在"));
    }
    Ok(Json(OkResponse::default()))
}

/// 隐私删除：不仅移除记录，还从同 scope 的覆盖链里清掉 id。
/// 只影响这条记录本身；已生成的摘要文本不会被猜测性改写。
pub(crate) async fn purge_memory(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<MemoryPurgeRequest>,
) -> Result<Json<OkResponse>, ApiError> {
    let removed = state
        .engine
        .store
        .purge_memory(&body.scope, &body.id)
        .map_err(ApiError::from_store)?;
    if !removed {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "记忆不存在"));
    }
    tracing::info!(
        scope = body.scope.owner_key(),
        id = body.id.as_str(),
        reason = body.reason.as_deref().unwrap_or(""),
        "记忆已隐私删除"
    );
    Ok(Json(OkResponse::default()))
}

pub(crate) async fn recall_memory_api(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<MemoryRecallRequest>,
) -> Result<Json<RecallResponse>, ApiError> {
    let records = state
        .engine
        .store
        .load_memory(&body.scope)
        .map_err(ApiError::from_store)?;
    let records = match body
        .actor_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(actor_id) => visible_memory_records(records, actor_id, body.faction.as_deref()),
        None => records,
    };
    let hits = rank_memory_records(
        records,
        &body.query,
        body.subject.as_deref(),
        body.limit.unwrap_or(8).clamp(1, 30),
    );
    Ok(Json(RecallResponse {
        scope: body.scope,
        hits,
    }))
}

pub(crate) async fn memory_overview(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<MemoryListQuery>,
) -> Result<Json<MemoryOverviewResponse>, ApiError> {
    state
        .blocking(move |state| {
            let mut scopes = vec![(MemoryScope::Global, "全局".to_string())];
            if query.all {
                let characters = state
                    .engine
                    .store
                    .list_characters()
                    .map_err(ApiError::from_store)?;
                for card in &characters {
                    scopes.push((
                        MemoryScope::Character {
                            character_id: card.id.clone(),
                        },
                        format!("角色 · {}", card.name),
                    ));
                    for chat_id in state
                        .engine
                        .store
                        .list_chats(&card.id)
                        .map_err(ApiError::from_store)?
                    {
                        scopes.push((
                            MemoryScope::Chat {
                                character_id: card.id.clone(),
                                chat_id: chat_id.clone(),
                            },
                            format!("会话 · {} / {chat_id}", card.name),
                        ));
                    }
                }
                for group in state
                    .engine
                    .store
                    .list_groups()
                    .map_err(ApiError::from_store)?
                {
                    for member in &group.members {
                        let name = characters
                            .iter()
                            .find(|card| card.id == *member)
                            .map(|card| card.name.as_str())
                            .unwrap_or(member);
                        scopes.push((
                            MemoryScope::GroupMember {
                                group_id: group.id.clone(),
                                character_id: member.clone(),
                            },
                            format!("成员 · {name} @ {}", group.name),
                        ));
                    }
                    scopes.push((
                        MemoryScope::Group {
                            group_id: group.id.clone(),
                        },
                        format!("群 · {}", group.name),
                    ));
                }
                let mut worlds = Vec::new();
                for entry in std::fs::read_dir(state.engine.store.worlds_dir()).map_err(|e| {
                    ApiError::new(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("读取世界书目录失败: {e}"),
                    )
                })? {
                    let path = entry
                        .map_err(|e| {
                            ApiError::new(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                format!("读取世界书目录失败: {e}"),
                            )
                        })?
                        .path();
                    if path
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                        && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                    {
                        worlds.push(stem.to_string());
                    }
                }
                worlds.sort();
                for world in worlds {
                    scopes.push((
                        MemoryScope::World {
                            world_id: world.clone(),
                        },
                        format!("世界 · {world}"),
                    ));
                }
            } else {
                if let Some(character_id) = query
                    .character_id
                    .as_deref()
                    .filter(|v| !v.trim().is_empty())
                {
                    scopes.push((
                        MemoryScope::Character {
                            character_id: character_id.into(),
                        },
                        "角色".into(),
                    ));
                    if let Some(chat_id) = query.chat_id.as_deref().filter(|v| !v.trim().is_empty())
                    {
                        scopes.push((
                            MemoryScope::Chat {
                                character_id: character_id.into(),
                                chat_id: chat_id.into(),
                            },
                            "本会话".into(),
                        ));
                    }
                    if let Some(group_id) =
                        query.group_id.as_deref().filter(|v| !v.trim().is_empty())
                    {
                        scopes.push((
                            MemoryScope::GroupMember {
                                group_id: group_id.into(),
                                character_id: character_id.into(),
                            },
                            "成员私有".into(),
                        ));
                    }
                }
                if let Some(group_id) = query.group_id.as_deref().filter(|v| !v.trim().is_empty()) {
                    scopes.push((
                        MemoryScope::Group {
                            group_id: group_id.into(),
                        },
                        "群共享".into(),
                    ));
                }
                if let Some(world_id) = query.world_id.as_deref().filter(|v| !v.trim().is_empty()) {
                    scopes.push((
                        MemoryScope::World {
                            world_id: world_id.into(),
                        },
                        "世界".into(),
                    ));
                }
            }
            let mut out: Vec<MemoryScopeSummary> = Vec::new();
            for (scope, label) in scopes {
                let records = state
                    .engine
                    .store
                    .load_memory(&scope)
                    .map_err(ApiError::from_store)?;
                let tokens = records
                    .iter()
                    .map(|record| state.engine.count_tokens(&record.text))
                    .sum::<usize>();
                out.push(MemoryScopeSummary {
                    owner: scope.owner_key(),
                    scope,
                    label,
                    count: records.len(),
                    tokens,
                });
            }
            Ok(Json(MemoryOverviewResponse { scopes: out }))
        })
        .await
}

pub(crate) fn validate_memory_record(record: &MemoryRecord) -> Result<(), ApiError> {
    if record.text.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "记忆内容不能为空"));
    }
    if record.text.chars().count() > 4000 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "单条记忆不能超过 4000 字符",
        ));
    }
    if record.importance > 100 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "importance 必须在 0..=100",
        ));
    }
    if !(0.0..=1.0).contains(&record.confidence) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "confidence 必须在 0..=1",
        ));
    }
    if record.visible_to.len() > 50 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "visible_to 最多 50 项",
        ));
    }
    if record
        .visible_to
        .iter()
        .any(|value| value.trim().is_empty() || value.chars().count() > 200)
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "visible_to 每项必须是非空且不超过 200 字符",
        ));
    }
    Ok(())
}

pub(crate) fn memory_hits_json(state: &ApiState, bundle: &MemoryBundle) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    for hits in [
        &bundle.global,
        &bundle.character,
        &bundle.chat,
        &bundle.group,
        &bundle.group_member,
        &bundle.world,
    ] {
        for hit in hits {
            out.push(json!({
                "scope": hit.record.scope,
                "owner": hit.record.owner_key(),
                "subject": hit.record.subject,
                "kind": hit.record.kind,
                "text": hit.record.text,
                "score": hit.score,
                "reason": hit.reason,
                "tokens": state.engine.count_tokens(&hit.record.text),
            }));
        }
    }
    out
}

pub(crate) fn cap_memory_bundle(
    engine: &Engine,
    bundle: MemoryBundle,
    max_tokens: usize,
) -> MemoryBundle {
    let mut out = MemoryBundle::default();
    let mut remaining = max_tokens;
    let take = |hits: &Vec<MemoryHit>, out: &mut Vec<MemoryHit>, remaining: &mut usize| {
        for hit in hits {
            let tokens = engine.count_tokens(&hit.record.text);
            if tokens > *remaining {
                break;
            }
            *remaining = remaining.saturating_sub(tokens);
            out.push(hit.clone());
        }
    };
    take(&bundle.global, &mut out.global, &mut remaining);
    take(&bundle.character, &mut out.character, &mut remaining);
    take(&bundle.chat, &mut out.chat, &mut remaining);
    take(&bundle.group, &mut out.group, &mut remaining);
    take(&bundle.group_member, &mut out.group_member, &mut remaining);
    take(&bundle.world, &mut out.world, &mut remaining);
    out
}

pub(crate) async fn recall_memory_bundle(
    state: &ApiState,
    character_id: &str,
    chat_id: &str,
    query: &str,
) -> MemoryBundle {
    let mut bundle = MemoryBundle::default();
    let limit = 6usize;
    let viewer = load_optional_actor(&state.engine.store, character_id);
    let faction = viewer.as_ref().and_then(|actor| actor.faction.as_deref());

    if let Ok(records) = state.engine.store.load_memory(&MemoryScope::Global) {
        bundle.global = rank_memory_records(
            visible_memory_records(records, character_id, faction),
            query,
            None,
            limit,
        );
    }
    let character_scope = MemoryScope::Character {
        character_id: character_id.to_string(),
    };
    if let Ok(records) = state.engine.store.load_memory(&character_scope) {
        bundle.character = rank_memory_records(
            visible_memory_records(records, character_id, faction),
            query,
            None,
            limit,
        );
    }
    // 单聊角色如果挂了 actor.world_id，也召回世界记忆；没有挂就不跨世界串记忆。
    if let Some(world_id) = viewer
        .as_ref()
        .and_then(|actor| actor.world_id.as_deref())
        .filter(|v| !v.trim().is_empty())
    {
        let world_scope = MemoryScope::World {
            world_id: world_id.to_string(),
        };
        if let Ok(records) = state.engine.store.load_memory(&world_scope) {
            bundle.world = rank_memory_records(
                visible_memory_records(records, character_id, faction),
                query,
                None,
                limit,
            );
        }
    }
    let chat_scope = MemoryScope::Chat {
        character_id: character_id.to_string(),
        chat_id: chat_id.to_string(),
    };
    // `memory_summary` 只存在 header 的 settings 里：读 header 就够，
    // 四十万条的会话整份读一遍要好几秒。
    if let Ok(header) = state.engine.store.load_chat_header(character_id, chat_id)
        && let Some(summary) = (ChatFile {
            header,
            messages: Vec::new(),
            timing_len_hint: None,
        })
        .settings()
        .memory_summary
    {
        let _ = state
            .engine
            .store
            .import_chat_summary(character_id, chat_id, &summary);
    }
    if let Ok(records) = state.engine.store.load_memory(&chat_scope) {
        bundle.chat = rank_memory_records(
            visible_memory_records(records, character_id, faction),
            query,
            None,
            limit,
        );
    }

    // 兼容现有聊天向量索引：命中转成 chat scope 的临时记忆，UI 能看到来源。
    let vector_hits = recall_memory(state, character_id, chat_id, query).await;
    let now = current_time_ms();
    for (index, text) in vector_hits.into_iter().enumerate() {
        bundle.chat.push(MemoryHit {
            record: MemoryRecord {
                id: format!("vector-{index}"),
                scope: chat_scope.clone(),
                kind: MemoryKind::Fact,
                text,
                importance: 50,
                confidence: 0.8,
                visibility: MemoryVisibility::Shared,
                source: MemorySource {
                    chat_kind: "chat".into(),
                    character_id: Some(character_id.to_string()),
                    chat_id: chat_id.to_string(),
                    ..Default::default()
                },
                created_at_ms: now,
                updated_at_ms: now,
                ..Default::default()
            },
            score: 0.55,
            reason: "向量".into(),
        });
    }

    let budget = (state.engine.config.max_context * 15 / 100).clamp(600, 2048);
    cap_memory_bundle(&state.engine, bundle, budget)
}

pub(crate) async fn recall_group_memory_bundle(
    state: &ApiState,
    group: &Group,
    chat_id: &str,
    speaker_id: &str,
    query: &str,
) -> MemoryBundle {
    let mut bundle = MemoryBundle::default();
    let limit = 6usize;
    let actor = load_optional_actor(&state.engine.store, speaker_id);
    let faction = actor.as_ref().and_then(|actor| actor.faction.as_deref());
    let policy = actor
        .as_ref()
        .map(|actor| actor.memory_policy.clone())
        .unwrap_or_default();
    if policy.allow_global
        && let Ok(records) = state.engine.store.load_memory(&MemoryScope::Global)
    {
        bundle.global = rank_memory_records(
            visible_memory_records(records, speaker_id, faction),
            query,
            None,
            limit,
        );
    }
    let character_scope = MemoryScope::Character {
        character_id: speaker_id.to_string(),
    };
    if policy.allow_character
        && let Ok(records) = state.engine.store.load_memory(&character_scope)
    {
        bundle.character = rank_memory_records(
            visible_memory_records(records, speaker_id, faction),
            query,
            None,
            limit,
        );
    }
    let group_scope = MemoryScope::Group {
        group_id: group.id.clone(),
    };
    if policy.allow_group_shared
        && let Ok(records) = state.engine.store.load_memory(&group_scope)
    {
        bundle.group = rank_memory_records(
            visible_memory_records(records, speaker_id, faction),
            query,
            None,
            limit,
        );
    }
    let member_scope = MemoryScope::GroupMember {
        group_id: group.id.clone(),
        character_id: speaker_id.to_string(),
    };
    if policy.allow_group_private
        && let Ok(records) = state.engine.store.load_memory(&member_scope)
    {
        bundle.group_member = rank_memory_records(
            visible_memory_records(records, speaker_id, faction),
            query,
            None,
            limit,
        );
    }
    if let Some(world_id) = group.world_id.as_deref().filter(|v| !v.trim().is_empty()) {
        let world_scope = MemoryScope::World {
            world_id: world_id.to_string(),
        };
        if let Ok(records) = state.engine.store.load_memory(&world_scope) {
            bundle.world = rank_memory_records(
                visible_memory_records(records, speaker_id, faction),
                query,
                None,
                limit,
            );
        }
    }
    // 群聊向量索引属于群共享记忆，只有导演/舞台层能看；演员策略关闭时
    // 不能把命中塞进演员的 memory 块。
    if policy.allow_group_shared {
        let vector_hits = recall_group_chat_memory(state, &group.id, chat_id, query).await;
        let now = current_time_ms();
        for (index, text) in vector_hits.into_iter().enumerate() {
            bundle.chat.push(MemoryHit {
                record: MemoryRecord {
                    id: format!("group-vector-{index}"),
                    scope: group_scope.clone(),
                    kind: MemoryKind::Fact,
                    text,
                    importance: 50,
                    confidence: 0.8,
                    visibility: MemoryVisibility::Shared,
                    source: MemorySource {
                        chat_kind: "group".into(),
                        character_id: None,
                        chat_id: chat_id.to_string(),
                        ..Default::default()
                    },
                    created_at_ms: now,
                    updated_at_ms: now,
                    ..Default::default()
                },
                score: 0.55,
                reason: "向量".into(),
            });
        }
    }

    let budget = (state.engine.config.max_context * 18 / 100).clamp(700, 2200);
    cap_memory_bundle(&state.engine, bundle, budget)
}

/// 调试接口：`stats` 跟着提示词分段策略走，字段随版本变，所以刻意保持
/// `Value`——把它钉死等于每次调 prompt 都要改一次契约。
/// `/context` 的查询参数：预览读多少条尾巴。
///
/// 真实生成只用得上最近的若干条（被 `max_context` 的 token 预算卡住），
/// 没必要为了看一眼预览把一万条会话整份读出来再序列化。
#[derive(Debug, Deserialize)]
pub(crate) struct ContextPreviewQuery {
    /// 预览窗口上限，默认 2000 条；会话比它短时就是整份，与真实生成一致。
    pub(crate) tail: Option<usize>,
}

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
        "vector_memory": memory.chat.iter().filter(|hit| hit.reason == "向量").map(|hit| hit.record.text.clone()).collect::<Vec<_>>(),
        "settings": {
            "temperature": build.settings.temperature,
            "top_p": build.settings.top_p,
            "max_tokens": build.settings.max_tokens,
        }
    })))
}

/// 生成前检索本会话的向量记忆。索引不存在、未配置嵌入或检索失败时返回空，
/// 不让记忆层把聊天打挂。
pub(crate) async fn recall_memory(
    state: &ApiState,
    character: &str,
    chat_id: &str,
    query: &str,
) -> Vec<String> {
    let query = query.trim();
    if query.is_empty() {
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
    let Some(embedding) = state.services.embedding.as_ref() else {
        return Vec::new();
    };
    let (count, _) = match state.services.vectors.status(character, chat_id) {
        Ok(status) => status,
        Err(_) => return Vec::new(),
    };
    if count == 0 {
        return Vec::new();
    }
    let vectors = match embedding
        .embed(EmbeddingRequest {
            texts: vec![query.to_string()],
            model: None,
        })
        .await
    {
        Ok(mut vectors) if !vectors.is_empty() => vectors.remove(0),
        _ => return Vec::new(),
    };
    state
        .services
        .vectors
        .search(character, chat_id, &vectors, 4)
        .map(|hits| hits.into_iter().map(|hit| hit.text).collect())
        .unwrap_or_default()
}

pub(crate) async fn recall_group_chat_memory(
    state: &ApiState,
    group_id: &str,
    chat_id: &str,
    query: &str,
) -> Vec<String> {
    let query = query.trim();
    if query.is_empty() {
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
    let Some(embedding) = state.services.embedding.as_ref() else {
        return Vec::new();
    };
    let namespace = group_vector_namespace(group_id);
    let (count, _) = match state.services.vectors.status(&namespace, chat_id) {
        Ok(status) => status,
        Err(_) => return Vec::new(),
    };
    if count == 0 {
        return Vec::new();
    }
    let vectors = match embedding
        .embed(EmbeddingRequest {
            texts: vec![query.to_string()],
            model: None,
        })
        .await
    {
        Ok(mut vectors) if !vectors.is_empty() => vectors.remove(0),
        _ => return Vec::new(),
    };
    state
        .services
        .vectors
        .search(&namespace, chat_id, &vectors, 4)
        .map(|hits| hits.into_iter().map(|hit| hit.text).collect())
        .unwrap_or_default()
}

/// 自动摘要的默认比例在 `EngineConfig` 里：512K 窗口在 70% 触发，
/// 保留最近 15% 原文，新增 25% 后才再次压缩；这里只做 clamp 兜底。
fn plan_auto_summary(
    token_costs: &[usize],
    covered: usize,
    threshold: usize,
    max_context: usize,
    trigger_ratio: f64,
    keep_ratio: f64,
    min_new_ratio: f64,
) -> Option<usize> {
    if threshold == 0 || max_context == 0 {
        return None;
    }
    let total = token_costs.len();
    if total < threshold + 2 || total.saturating_sub(covered) < threshold {
        return None;
    }
    let used: usize = token_costs.iter().sum();
    let trigger = (max_context as f64 * trigger_ratio.clamp(0.1, 0.95)) as usize;
    if used < trigger {
        return None;
    }
    let new_since_last: usize = token_costs
        .get(covered.min(total)..)
        .unwrap_or_default()
        .iter()
        .sum();
    let min_new = (max_context as f64 * min_new_ratio.clamp(0.05, 0.9)) as usize;
    if new_since_last < min_new {
        return None;
    }
    // 保留最近一段完整原文，按 token 而不是按条数算；长回复不该把
    // 预算一口气吃光，短回复也不该只留两三条。
    let keep_budget = (max_context as f64 * keep_ratio.clamp(0.05, 0.5)).max(600.0) as usize;
    let mut keep = 0usize;
    let mut kept_tokens = 0usize;
    for cost in token_costs.iter().rev() {
        kept_tokens += *cost;
        keep += 1;
        if kept_tokens >= keep_budget {
            break;
        }
    }
    Some(keep.clamp(6, 200))
}

/// 生成完成后按会话设置做自动摘要和增量向量索引。失败只记日志，不影响回复。
pub(crate) fn spawn_auto_memory_maintenance(
    state: Arc<ApiState>,
    character: String,
    chat_id: String,
) {
    tokio::spawn(async move {
        let chat = match state.engine.store.load_chat(&character, &chat_id) {
            Ok(chat) => chat,
            Err(_) => return,
        };
        let mut settings = chat.settings();
        let total = chat
            .messages
            .iter()
            .filter(|m| !m.is_system && !m.active_text().trim().is_empty())
            .count();
        let token_costs: Vec<usize> = chat
            .messages
            .iter()
            .filter(|m| !m.is_system && !m.active_text().trim().is_empty())
            .map(|m| state.engine.count_tokens(m.active_text()) + 4)
            .collect();
        // 0 表示用户显式关闭；未设置时默认 16 条，但只有上下文用到
        // 75% 才会真正压缩，平时保留完整原文。
        let threshold = settings.auto_summarize_after.unwrap_or(16);
        if let Some(keep_recent) = plan_auto_summary(
            &token_costs,
            chat.auto_summary_count(),
            threshold,
            state.engine.config.max_context,
            state.engine.config.summary_trigger_ratio as f64,
            state.engine.config.summary_keep_ratio as f64,
            state.engine.config.summary_min_new_ratio as f64,
        ) {
            match state
                .engine
                .summarize_memory(&character, &chat_id, keep_recent)
                .await
            {
                Ok(result) => {
                    if let Ok(mut latest) = state.engine.store.load_chat(&character, &chat_id) {
                        let mut latest_settings = latest.settings();
                        latest_settings.memory_summary = Some(result.summary);
                        latest.set_settings(&latest_settings);
                        latest.set_auto_summary_count(total);
                        if let Err(err) =
                            state.engine.store.save_chat(&character, &chat_id, &latest)
                        {
                            tracing::warn!(
                                error = %err,
                                character,
                                chat = chat_id,
                                "自动摘要写入失败"
                            );
                        }
                        settings = latest_settings;
                    }
                }
                Err(dimworld_core::EngineError::NotEnoughHistory) => {}
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        character,
                        chat = chat_id,
                        "自动摘要失败"
                    );
                }
            }
        }
        if settings.auto_vector_index.unwrap_or(true)
            && state.services.embedding.is_some()
            && let Err(err) = index_chat_vectors(&state, &character, &chat_id).await
        {
            tracing::warn!(
                error = %err.message,
                character,
                chat = chat_id,
                "自动向量索引失败"
            );
        }
    });
}

/// 群聊生成完成后的自动维护：按群会话设置做共享摘要和群向量索引。
/// 与单聊隔离，使用 `group-<id>` 命名空间保存向量，避免和角色向量串目录。
pub(crate) fn spawn_group_auto_memory_maintenance(
    state: Arc<ApiState>,
    group_id: String,
    chat_id: String,
) {
    tokio::spawn(async move {
        let chat = match state.engine.store.load_group_chat(&group_id, &chat_id) {
            Ok(chat) => chat,
            Err(_) => return,
        };
        let settings = chat.settings();
        let threshold = settings.auto_summarize_after.unwrap_or(16);
        // 有地点分线时，记忆摘要必须按地点拆开：B 地点的人不能从群摘要里
        // 读到玩家在 A 地点做了什么。没有地点状态的老会话仍走原来的群摘要。
        let scene_scope = chat.scene_state();
        let mut locations: Vec<String> = Vec::new();
        if let Some(scene) = &scene_scope {
            for location in std::iter::once(&scene.location).chain(scene.actor_locations.values()) {
                let location = location.trim();
                if !location.is_empty()
                    && !locations
                        .iter()
                        .any(|known| scene::same_place(known, location))
                {
                    locations.push(location.to_string());
                }
            }
            for message in &chat.messages {
                if let Some(location) = scene::message_location(message)
                    && !locations
                        .iter()
                        .any(|known| scene::same_place(known, location))
                {
                    locations.push(location.to_string());
                }
            }
        }
        if locations.is_empty() {
            let token_costs: Vec<usize> = chat
                .messages
                .iter()
                .filter(|m| !m.is_system && !m.active_text().trim().is_empty())
                .map(|m| state.engine.count_tokens(m.active_text()) + 4)
                .collect();
            // 与单聊同一条触发线：默认 16 条只是最小间隔，上下文到 75% 才压缩。
            if let Some(keep_recent) = plan_auto_summary(
                &token_costs,
                chat.auto_summary_count(),
                threshold,
                state.engine.config.max_context,
                state.engine.config.summary_trigger_ratio as f64,
                state.engine.config.summary_keep_ratio as f64,
                state.engine.config.summary_min_new_ratio as f64,
            ) {
                match state
                    .engine
                    .summarize_group_memory(&group_id, &chat_id, keep_recent, None)
                    .await
                {
                    Ok(result) => {
                        if let Ok(mut latest) =
                            state.engine.store.load_group_chat(&group_id, &chat_id)
                        {
                            let mut latest_settings = latest.settings();
                            latest_settings.memory_summary = Some(result.summary);
                            latest.set_settings(&latest_settings);
                            latest.set_auto_summary_count(result.total_messages);
                            if let Err(err) = state
                                .engine
                                .store
                                .save_group_chat(&group_id, &chat_id, &latest)
                            {
                                tracing::warn!(
                                    error = %err,
                                    group = group_id,
                                    chat = chat_id,
                                    "群自动摘要写回失败"
                                );
                            }
                        }
                    }
                    Err(err) => {
                        tracing::warn!(
                            error = %err,
                            group = group_id,
                            chat = chat_id,
                            "群自动摘要失败"
                        );
                    }
                }
            }
        } else {
            let mut latest = match state.engine.store.load_group_chat(&group_id, &chat_id) {
                Ok(chat) => chat,
                Err(_) => return,
            };
            let mut latest_scene = latest.scene_state().unwrap_or_default();
            let mut changed = false;
            for location in &locations {
                let token_costs: Vec<usize> = chat
                    .messages
                    .iter()
                    .filter(|m| !m.is_system && !m.active_text().trim().is_empty())
                    .filter(|m| scene::message_visible_at_location(m, location))
                    .map(|m| state.engine.count_tokens(m.active_text()) + 4)
                    .collect();
                let covered = latest_scene.location_summary_count(location);
                let Some(keep_recent) = plan_auto_summary(
                    &token_costs,
                    covered,
                    threshold,
                    state.engine.config.max_context,
                    state.engine.config.summary_trigger_ratio as f64,
                    state.engine.config.summary_keep_ratio as f64,
                    state.engine.config.summary_min_new_ratio as f64,
                ) else {
                    continue;
                };
                match state
                    .engine
                    .summarize_group_memory_at(&group_id, &chat_id, keep_recent, location)
                    .await
                {
                    Ok(result) => {
                        latest_scene.set_location_summary(
                            location,
                            &result.summary,
                            result.total_messages,
                        );
                        changed = true;
                    }
                    Err(err) => {
                        tracing::warn!(
                            error = %err,
                            group = group_id,
                            chat = chat_id,
                            location = %location,
                            "分地点摘要失败"
                        );
                    }
                }
            }
            if changed {
                latest.set_scene_state(&latest_scene);
                if let Err(err) = state
                    .engine
                    .store
                    .save_group_chat(&group_id, &chat_id, &latest)
                {
                    tracing::warn!(
                        error = %err,
                        group = group_id,
                        chat = chat_id,
                        "分地点摘要写回失败"
                    );
                }
            }
        }
        if settings.auto_vector_index.unwrap_or(true) && state.services.embedding.is_some() {
            let namespace = group_vector_namespace(&group_id);
            let latest = match state.engine.store.load_group_chat(&group_id, &chat_id) {
                Ok(chat) => chat,
                Err(_) => return,
            };
            if let Err(err) =
                index_chat_file_vectors(&state, &namespace, &chat_id, &latest, false, true).await
            {
                tracing::warn!(
                    error = %err.message,
                    group = group_id,
                    chat = chat_id,
                    "群自动向量索引失败"
                );
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, kind: MemoryKind, text: &str, subject: Option<&str>) -> MemoryRecord {
        MemoryRecord {
            id: id.into(),
            scope: MemoryScope::Chat {
                character_id: "shen".into(),
                chat_id: "c1".into(),
            },
            kind,
            text: text.into(),
            subject: subject.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn graph_groups_relationship_tasks_items_and_events() {
        let graph = build_memory_graph(
            MemoryScope::Chat {
                character_id: "shen".into(),
                chat_id: "c1".into(),
            },
            "沈照微".into(),
            Some("character:shen"),
            vec![
                record(
                    "m1",
                    MemoryKind::Relationship,
                    "沈照微对沈砚之保持戒备",
                    Some("user"),
                ),
                record(
                    "m2",
                    MemoryKind::Promise,
                    "腊月二十归还三枚灵石",
                    Some("user"),
                ),
                record("m3", MemoryKind::Event, "丹房炸炉", None),
                record(
                    "m4",
                    MemoryKind::Fact,
                    "沈砚之随身带着一枚旧硬币",
                    Some("user"),
                ),
            ],
        );
        assert_eq!(graph.counts.get("relationship"), Some(&1));
        assert_eq!(graph.counts.get("task"), Some(&1));
        assert_eq!(graph.counts.get("event"), Some(&1));
        assert_eq!(graph.counts.get("item"), Some(&1));
        assert_eq!(graph.nodes.len(), 6); // root + 用户 + 4 条记忆
        assert!(graph.edges.iter().any(|edge| edge.kind == "relationship"));
    }

    #[test]
    fn trust_delta_reads_sentiment_and_confidence() {
        assert_eq!(belief_trust_delta("她开始信任他", 0.5), 3);
        assert_eq!(belief_trust_delta("她仍然戒备，甚至带着敌意", 1.0), -16);
        assert_eq!(belief_trust_delta("她记下了三枚灵石", 1.0), 0);
    }

    #[test]
    fn relationship_target_falls_back_to_alias_in_text() {
        let aliases = vec![
            ("沈照微".to_string(), "character:shen".to_string()),
            ("试炼者".to_string(), "user".to_string()),
            ("用户".to_string(), "user".to_string()),
        ];
        assert_eq!(
            relationship_target_id(
                "沈照微欠试炼者一条命",
                Some("character:shen"),
                "shen",
                &aliases
            ),
            "user"
        );
        assert_eq!(
            relationship_target_id("沈照微警惕沈砚之", Some("user"), "shen", &aliases),
            "user"
        );
        assert_eq!(
            relationship_target_id("沈照微只是记着", Some("character:shen"), "shen", &aliases),
            "user"
        );
        assert_eq!(
            relationship_target_id(
                "沈照微警惕沈砚之",
                Some("character:other"),
                "shen",
                &aliases
            ),
            "other"
        );
    }

    #[test]
    fn auto_summary_waits_until_the_context_is_almost_full() {
        let tokens = vec![150usize; 60];
        assert_eq!(
            plan_auto_summary(&tokens, 0, 16, 524_288, 0.70, 0.15, 0.25),
            None
        );
        // 60 条、每条 150 token，只用了 9K，远没到 512K 的 70%；
        // 同样的历史在旧 8K 窗口里已经该压缩了。
        // 8K 窗口的 15% 约 1.2K，按 150 token/条约留 9 条。
        assert_eq!(
            plan_auto_summary(&tokens, 0, 16, 8_192, 0.70, 0.15, 0.25),
            Some(9)
        );
    }

    #[test]
    fn auto_summary_keeps_a_recent_window_by_tokens() {
        let tokens = vec![800usize; 500];
        let keep =
            plan_auto_summary(&tokens, 0, 16, 524_288, 0.70, 0.15, 0.25).expect("should compress");
        // 512K 的 15% 约 78K，按 800 token/条约留 98 条。
        assert!((92..=104).contains(&keep), "keep={keep}");
        assert_eq!(
            plan_auto_summary(&tokens, 395, 16, 524_288, 0.70, 0.15, 0.25),
            None
        );
        // 压缩后只新增 105 条（84K）还不够 25% 窗口，不重复压缩。
        assert_eq!(
            plan_auto_summary(&tokens, 350, 16, 524_288, 0.70, 0.15, 0.25),
            None
        );
    }
}
