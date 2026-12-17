//! 本场对话沉淀与下一场建议。

use super::book::{array_field, enforce_constant_cap, string_field};
use super::*;

/// 本场沉淀第一步：只分析当前群会话，返回“有证据的新事实”候选，不写世界书。
pub(crate) async fn distill_scene(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<NovelDistillRequest>,
) -> Result<Json<Value>, ApiError> {
    let store = &state.engine.store;
    let group = store.load_group(&id).map_err(ApiError::from_store)?;
    if group.metadata.pointer("/novel").is_none() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "这个场景不是小说导入生成的，不能做本场沉淀",
        ));
    }
    let world = group
        .world_id
        .clone()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "当前场景没有绑定世界"))?;
    let chats = store.list_group_chats(&id).map_err(ApiError::from_store)?;
    let chat_id = body
        .chat_id
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| chats.first().cloned())
        .ok_or_else(|| {
            ApiError::new(StatusCode::BAD_REQUEST, "当前场景还没有会话，先开演再沉淀")
        })?;
    let chat = store
        .load_group_chat(&id, &chat_id)
        .map_err(ApiError::from_store)?;
    let transcript = novel_scene_transcript(&chat, 32, 12_000);
    if transcript.trim().is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "这一场还没有可沉淀的对话",
        ));
    }
    let book = store.load_world(&world).map_err(ApiError::from_store)?;
    let existing: Vec<String> = book
        .entries
        .values()
        .take(30)
        .map(|entry| format!("{}：{}", entry.comment, clip_text(&entry.content, 100)))
        .collect();
    let messages = novel_distill_messages(&group, &world, &existing, &transcript);
    let parsed = run_json_stage(
        &state,
        messages,
        4096,
        0.2,
        Duration::from_secs(180),
        "本场沉淀",
    )
    .await
    .ok_or_else(|| ApiError::new(StatusCode::BAD_GATEWAY, "沉淀分析没有返回可用 JSON"))?;
    let (entries, dropped) = normalize_fact_entries(&parsed);
    Ok(Json(json!({
        "world": world,
        "chat_id": chat_id,
        "entries": entries,
        "count": entries.len(),
        "dropped": dropped,
    })))
}

/// 本场沉淀第二步：用户确认后，把候选事实合并进世界书。
pub(crate) async fn apply_scene_facts(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<NovelFactApplyRequest>,
) -> Result<Json<Value>, ApiError> {
    let store = &state.engine.store;
    let mut group = store.load_group(&id).map_err(ApiError::from_store)?;
    if group.metadata.pointer("/novel").is_none() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "这个场景不是小说导入生成的，不能回写世界书",
        ));
    }
    let world = group
        .world_id
        .clone()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "当前场景没有绑定世界"))?;
    let mut book = store.load_world(&world).map_err(ApiError::from_store)?;
    let now = current_time_ms();
    let chapter = group
        .metadata
        .pointer("/novel/chapter_index")
        .cloned()
        .unwrap_or(Value::Null);
    let mut added = 0;
    let mut updated = 0;
    for mut item in body.entries.into_iter().take(12) {
        item.content = item.content.trim().to_string();
        item.evidence = item.evidence.trim().to_string();
        item.comment = item.comment.trim().to_string();
        if item.content.is_empty() || item.evidence.is_empty() {
            continue;
        }
        if item.comment.is_empty() {
            item.comment = clip_text(&item.content, 24);
        }
        item.keys = item
            .keys
            .into_iter()
            .map(|key| key.trim().to_string())
            .filter(|key| !key.is_empty())
            .collect();
        if item.keys.is_empty() {
            item.keys.push(item.comment.clone());
        }
        let kind = if item.kind.trim().is_empty() {
            "event".to_string()
        } else {
            item.kind.trim().to_string()
        };
        if let Some(existing) = book
            .entries
            .values_mut()
            .find(|entry| entry.comment == item.comment)
        {
            if !existing.content.contains(&item.content) {
                existing.content = format!(
                    "{}\n【本场补充】{}",
                    existing.content.trim_end(),
                    item.content
                );
            }
            existing.extensions["novel"]["last_scene"] = json!(group.id);
            existing.extensions["novel"]["last_evidence"] = json!(item.evidence);
            existing.extensions["novel"]["updated_at_ms"] = json!(now);
            updated += 1;
            continue;
        }
        let uid = next_world_uid(&book);
        let mut entry = WorldInfoEntry {
            uid,
            key: item.keys,
            comment: item.comment.clone(),
            content: item.content.clone(),
            constant: item.constant,
            order: item.priority.unwrap_or(60).clamp(0, 100) * 10,
            position: json!(0),
            depth: 4,
            probability: 100,
            use_probability: true,
            ..Default::default()
        };
        entry.extensions = json!({
            "novel": {
                "kind": kind,
                "evidence": item.evidence,
                "priority": item.priority.unwrap_or(60).clamp(0, 100),
                "fact": true,
                "source_scene": group.id,
                "chapter_index": chapter,
                "added_at_ms": now
            }
        });
        book.entries.insert(uid.to_string(), entry);
        added += 1;
    }
    if added == 0 && updated == 0 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "没有可写入的事实：每条都需要 content、evidence 和触发词",
        ));
    }
    enforce_constant_cap(&mut book);
    store
        .save_world(&world, &book)
        .map_err(ApiError::from_store)?;
    group.metadata["novel"]["facts_synced_at_ms"] = json!(now);
    if let Some(message_count) = body.message_count {
        group.metadata["novel"]["facts_synced_message_count"] = json!(message_count);
    }
    store.save_group(&group).map_err(ApiError::from_store)?;
    Ok(Json(json!({
        "ok": true,
        "world": world,
        "added": added,
        "updated": updated,
        "total": book.entries.len(),
        "message_count": group.metadata["novel"]
            .get("facts_synced_message_count")
            .cloned()
            .unwrap_or(Value::Null),
    })))
}

pub(super) fn novel_distill_messages(
    group: &Group,
    world: &str,
    existing: &[String],
    transcript: &str,
) -> Vec<InMessage> {
    let system = "你是文本世界的场记，只整理已经发生的事实。输出必须是 JSON，不要写解释。";
    let shape = json!({
        "entries": [{
            "comment": "条目名，优先复用已有世界书的 comment",
            "keys": ["触发词1", "触发词2"],
            "content": "只写这一场新增的事实，一到三句",
            "kind": "event|place|rule|item|faction|history|conflict|term",
            "evidence": "对话里的原句或直接概括，必须能指回原句",
            "priority": 60,
            "constant": false
        }]
    })
    .to_string();
    let user = format!(
        "世界：{world}\n当前场景：{}\n场景入口：{}\n场景出口：{}\n\n\
         已有世界书（不要重复，只写补充）：\n{}\n\n\
         本场对话：\n{transcript}\n\n\
         输出 JSON 形状：\n{shape}\n\n\
         规则：\n\
         1. 只提取对话中明确发生、能被原句支持的新事实；猜测、气氛和角色心理都不要写。\n\
         2. 每条必须填 evidence，引用对话原句或直接概括原句；没有证据的条目直接不要输出。\n\
         3. comment 尽量复用已有世界书条目；是补充时 comment 用原条目名，content 只写新增部分。\n\
         4. 最多 8 条；没有新事实就输出 {{\"entries\":[]}}。\n\
         5. 只输出 JSON。",
        group
            .scene_name
            .clone()
            .unwrap_or_else(|| group.name.clone()),
        group
            .metadata
            .pointer("/novel/entry")
            .and_then(Value::as_str)
            .unwrap_or(""),
        group
            .metadata
            .pointer("/novel/exit")
            .and_then(Value::as_str)
            .unwrap_or(""),
        if existing.is_empty() {
            "（暂无）".to_string()
        } else {
            existing.join("\n")
        }
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

pub(super) fn normalize_fact_entries(value: &Value) -> (Vec<Value>, usize) {
    let rows = value
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut entries = Vec::new();
    let mut dropped = 0;
    for row in rows.into_iter().take(12) {
        let content = string_field(&row, "content").trim().to_string();
        let evidence = string_field(&row, "evidence").trim().to_string();
        if content.is_empty() || evidence.is_empty() {
            dropped += 1;
            continue;
        }
        let comment = string_field(&row, "comment").trim().to_string();
        let mut keys = array_field(&row, "keys")
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>();
        if keys.is_empty() {
            keys.push(if comment.is_empty() {
                clip_text(&content, 16)
            } else {
                comment.clone()
            });
        }
        entries.push(json!({
            "comment": if comment.is_empty() { clip_text(&content, 24) } else { comment },
            "keys": keys,
            "content": content,
            "kind": string_field(&row, "kind"),
            "evidence": evidence,
            "priority": row.get("priority").and_then(Value::as_i64).unwrap_or(60).clamp(0, 100),
            "constant": row.get("constant").and_then(Value::as_bool).unwrap_or(false),
        }));
        if entries.len() >= 8 {
            break;
        }
    }
    (entries, dropped)
}

pub(super) fn novel_scene_transcript(chat: &ChatFile, limit: usize, max_chars: usize) -> String {
    let mut rows: Vec<String> = chat
        .messages
        .iter()
        .rev()
        .filter(|message| {
            !message.is_system
                && !message.is_hidden()
                && message.extra.get("visibility").and_then(Value::as_str) != Some("private")
                && !message.mes.trim().is_empty()
        })
        .take(limit)
        .map(|message| {
            let who = if message.is_user {
                "用户"
            } else {
                message.name.as_str()
            };
            format!("{who}：{}", message.mes.trim())
        })
        .collect();
    rows.reverse();
    let mut out = String::new();
    for row in rows {
        if out.chars().count() + row.chars().count() > max_chars {
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&row);
    }
    out
}

pub(super) fn clip_text(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push('…');
    }
    out
}

pub(super) fn next_world_uid(book: &WorldInfoBook) -> u64 {
    book.entries
        .keys()
        .filter_map(|key| key.parse::<u64>().ok())
        .max()
        .unwrap_or(999)
        .saturating_add(1)
}

/// 小说场景推进：把当前场景标成“已走完”，返回同一世界按章节/场景顺序
/// 排好的下一场。只提示，不自动替用户改剧情或切世界。
pub(crate) async fn next_novel_scene(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let store = &state.engine.store;
    let mut current = store.load_group(&id).map_err(ApiError::from_store)?;
    if current.metadata.pointer("/novel").is_none() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "这个场景不是小说导入生成的，没有章节顺序可推进",
        ));
    }
    let world = current
        .world_id
        .clone()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "当前场景没有绑定世界"))?;
    let mut groups: Vec<Group> = store
        .list_groups()
        .map_err(ApiError::from_store)?
        .into_iter()
        .filter(|group| group.world_id.as_deref() == Some(world.as_str()))
        .filter(|group| group.metadata.pointer("/novel").is_some())
        .collect();
    groups.sort_by_key(novel_scene_key);
    let position = groups
        .iter()
        .position(|group| group.id == id)
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "当前场景不在小说场景表里"))?;
    current.metadata["novel"]["completed_at_ms"] = json!(current_time_ms());
    store.save_group(&current).map_err(ApiError::from_store)?;
    let next = groups.get(position + 1).map(novel_scene_row);
    Ok(Json(json!({
        "world": world,
        "current": novel_scene_row(&current),
        "next": next,
        "position": position + 1,
        "total": groups.len(),
    })))
}

pub(super) fn novel_scene_key(group: &Group) -> (u64, u64, String) {
    let novel = &group.metadata["novel"];
    (
        novel
            .get("chapter_index")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        novel
            .get("scene_index")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        group.name.clone(),
    )
}

pub(super) fn novel_scene_row(group: &Group) -> Value {
    let novel = &group.metadata["novel"];
    json!({
        "id": group.id.clone(),
        "name": group.name.clone(),
        "title": group.scene_name.clone().unwrap_or_else(|| group.name.clone()),
        "world": group.world_id.clone(),
        "members": group.members.clone(),
        "chapter_index": novel.get("chapter_index").cloned().unwrap_or(Value::Null),
        "chapter_title": novel.get("chapter_title").cloned().unwrap_or(Value::Null),
        "scene_index": novel.get("scene_index").cloned().unwrap_or(Value::Null),
        "place": novel.get("place").cloned().unwrap_or(Value::Null),
        "entry": novel.get("entry").cloned().unwrap_or(Value::Null),
        "exit": novel.get("exit").cloned().unwrap_or(Value::Null),
        "goal": novel.get("goal").cloned().unwrap_or(Value::Null),
        "suggestion": novel_scene_suggestion(group),
        "completed_at_ms": novel.get("completed_at_ms").cloned().unwrap_or(Value::Null),
    })
}

/// 根据下一场已有的地点、目标、入场/退场条件拼出可直接开演的剧情提示。
/// 只复用导入时确定的设定，不让模型临时改剧情。
pub(super) fn novel_scene_suggestion(group: &Group) -> String {
    let novel = &group.metadata["novel"];
    let text = |key: &str| {
        novel
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let title = group
        .scene_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(group.name.as_str());
    let mut parts = vec![format!("进入「{title}」。")];
    if let Some(place) = text("place") {
        parts.push(format!("地点：{place}。"));
    }
    if let Some(goal) = text("goal") {
        parts.push(format!("本场目标：{goal}"));
    }
    if let Some(entry) = text("entry") {
        parts.push(format!("开场切入：{entry}。"));
    }
    if let Some(exit) = text("exit") {
        parts.push(format!("结束信号：{exit}。"));
    }
    parts.join("")
}
