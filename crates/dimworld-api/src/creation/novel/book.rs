//! 故事圣经构建、章节合并与世界书条目写入。

use super::text::sha256_hex_bytes;
use super::*;

#[path = "book_build.rs"]
mod build;
pub(crate) use build::*;

pub(super) fn next_chapter_index(
    store: &dimworld_store::Store,
    world: &str,
    project_id: Option<&str>,
) -> Result<u32, ApiError> {
    let mut max_index = 0u32;
    if let Some(project_id) = project_id
        && let Ok(project) = store.load_novel_project(project_id)
        && let Some(chapters) = project.get("chapters").and_then(Value::as_array)
    {
        for chapter in chapters {
            if let Some(index) = chapter.get("index").and_then(Value::as_u64) {
                max_index = max_index.max(index as u32);
            }
        }
    }
    for group in store.list_groups().map_err(ApiError::from_store)? {
        if group.world_id.as_deref() != Some(world) {
            continue;
        }
        if let Some(index) = group
            .metadata
            .pointer("/novel/chapter_index")
            .and_then(Value::as_u64)
        {
            max_index = max_index.max(index as u32);
        }
    }
    Ok(max_index.saturating_add(1).max(1))
}

pub(super) fn draft_source_hash(draft: &Value) -> String {
    let mut copy = draft.clone();
    if let Some(object) = copy.as_object_mut() {
        object.remove("meta");
    }
    let bytes = serde_json::to_vec(&copy).unwrap_or_default();
    sha256_hex_bytes(&bytes)
}

/// 追加章节时只合并“本章新增/变化”的世界书，不复制故事导语；同名同
/// 类型条目把新内容追加到旧条目，避免一个概念散成多条互相打架。
pub(super) fn merge_chapter_book(
    book: &mut WorldInfoBook,
    draft: &Value,
    chapter_index: u32,
    source_hash: &str,
) -> Result<(), ApiError> {
    let chapter_book = build_book(draft);
    let mut next_uid = book
        .entries
        .keys()
        .filter_map(|key| key.parse::<u64>().ok())
        .max()
        .unwrap_or(999)
        .saturating_add(1);
    for entry in chapter_book.entries.values() {
        if entry.comment == "故事导语" {
            continue;
        }
        let mut candidate = entry.clone();
        candidate.uid = next_uid;
        next_uid = next_uid.saturating_add(1);
        if candidate.comment == "主线大纲" {
            candidate.comment = format!("第{chapter_index}章·主线大纲");
            candidate.order = 10;
        }
        let candidate_kind = candidate
            .extensions
            .pointer("/novel/kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if let Some(existing) = book.entries.values_mut().find(|existing| {
            existing.comment == candidate.comment
                && existing
                    .extensions
                    .pointer("/novel/kind")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    == candidate_kind
        }) {
            if existing.content.trim() != candidate.content.trim() {
                existing.content.push_str(&format!(
                    "\n\n【第{chapter_index}章补充】{}",
                    candidate.content.trim()
                ));
                if let Some(evidence) = candidate
                    .extensions
                    .pointer("/novel/evidence")
                    .and_then(Value::as_str)
                    && !evidence.trim().is_empty()
                {
                    existing.extensions["novel"]["evidence"] =
                        json!(format!("{evidence}（第{chapter_index}章）"));
                }
            }
            existing.constant |= candidate.constant;
            existing.extensions["novel"]["last_chapter"] = json!(chapter_index);
            continue;
        }
        if book
            .entries
            .values()
            .any(|existing| existing.comment == candidate.comment)
        {
            candidate.comment = format!("{}·第{}章", candidate.comment, chapter_index);
        }
        candidate.extensions["novel"]["chapter"] = json!(chapter_index);
        candidate.extensions["novel"]["source_hash"] = json!(source_hash);
        book.entries.insert(candidate.uid.to_string(), candidate);
    }
    enforce_constant_cap(book);
    Ok(())
}

pub(super) fn enforce_constant_cap(book: &mut WorldInfoBook) {
    let mut constants: Vec<(String, i64)> = book
        .entries
        .iter()
        .filter(|(_, entry)| entry.constant)
        .map(|(key, entry)| (key.clone(), entry.order))
        .collect();
    constants.sort_by_key(|(_, order)| std::cmp::Reverse(*order));
    for (key, _) in constants.into_iter().skip(3) {
        if let Some(entry) = book.entries.get_mut(&key) {
            entry.constant = false;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn record_novel_chapter(
    store: &dimworld_store::Store,
    project_id: &str,
    result: &Value,
    world: &str,
    chapter_index: u32,
    title: &str,
    source_hash: &str,
    source_chars: u64,
    world_before: Option<&dimworld_domain::WorldInfoBook>,
    created_groups: &[String],
    created_characters: &[String],
    created_actors: &[String],
    actor_world_before: &[(String, Option<String>)],
) -> Result<(), dimworld_store::StoreError> {
    let now = current_time_ms();
    let mut project = store
        .load_novel_project(project_id)
        .unwrap_or_else(|_| json!({ "id": project_id, "created_at_ms": now }));
    let existing_created = project
        .get("created_at_ms")
        .and_then(Value::as_u64)
        .unwrap_or(now);
    let scene_ids: Vec<Value> = result
        .get("scenes")
        .and_then(Value::as_array)
        .map(|scenes| {
            scenes
                .iter()
                .filter_map(|scene| scene.get("id").and_then(Value::as_str))
                .map(|id| json!(id))
                .collect()
        })
        .unwrap_or_default();
    let undo_world_before = match world_before {
        Some(book) => serde_json::to_value(book)?,
        None => Value::Null,
    };
    let chapter = json!({
        "index": chapter_index,
        "title": title,
        "source_hash": source_hash,
        "source_chars": source_chars,
        "world": world,
        "starter": result.get("starter").cloned().unwrap_or(Value::Null),
        "scene_ids": scene_ids,
        "imported_at_ms": now,
        "undo": {
            "append": world_before.is_some(),
            "world_before": undo_world_before,
            "created_groups": created_groups,
            "created_characters": created_characters,
            "created_actors": created_actors,
            "actor_world_before": actor_world_before.iter().map(|(id, world)| json!({
                "id": id,
                "world_id": world,
            })).collect::<Vec<Value>>(),
        },
    });
    let mut chapters = project
        .get("chapters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    chapters.retain(|item| {
        item.get("index").and_then(Value::as_u64) != Some(chapter_index as u64)
            && item.get("source_hash").and_then(Value::as_str) != Some(source_hash)
    });
    chapters.push(chapter);
    chapters.sort_by_key(|item| item.get("index").and_then(Value::as_u64).unwrap_or(0));
    project["id"] = json!(project_id);
    if project
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
    {
        project["title"] = json!(title);
    }
    project["adopted_world"] = json!(world);
    project["chapters"] = Value::Array(chapters);
    project["source_chars"] = json!(source_chars);
    project["source_hash"] = json!(source_hash);
    project["created_at_ms"] = json!(existing_created);
    project["updated_at_ms"] = json!(now);
    store.save_novel_project(project_id, &project)
}

pub(super) fn insert_entry(
    book: &mut WorldInfoBook,
    order: &mut i64,
    keys: &[String],
    comment: &str,
    content: &str,
    constant: bool,
) {
    if content.trim().is_empty() {
        return;
    }
    *order += 10;
    let uid = 1000 + book.entries.len() as u64;
    let entry = WorldInfoEntry {
        uid,
        key: keys.to_vec(),
        comment: comment.to_string(),
        content: content.to_string(),
        constant,
        order: *order,
        position: json!(0),
        depth: 4,
        probability: 100,
        use_probability: true,
        ..Default::default()
    };
    book.entries.insert(uid.to_string(), entry);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn insert_world_entry(
    book: &mut WorldInfoBook,
    keys: &[String],
    secondary: &[String],
    comment: &str,
    content: &str,
    constant: bool,
    priority: i64,
    kind: &str,
    evidence: &str,
    index: usize,
) {
    if content.trim().is_empty() {
        return;
    }
    let uid = 1000 + book.entries.len() as u64;
    let mut entry = WorldInfoEntry {
        uid,
        key: keys.to_vec(),
        keysecondary: secondary.to_vec(),
        comment: comment.to_string(),
        content: content.to_string(),
        constant,
        selective: !secondary.is_empty(),
        order: priority.clamp(0, 100) * 10 + index as i64,
        position: json!(0),
        depth: 4,
        probability: 100,
        use_probability: true,
        ..Default::default()
    };
    entry.extensions = json!({
        "novel": {
            "kind": kind,
            "evidence": evidence,
            "priority": priority.clamp(0, 100)
        }
    });
    book.entries.insert(uid.to_string(), entry);
}

pub(super) fn unique_world_name(store: &dimworld_store::Store, base: &str) -> String {
    let clean = safe_id(base);
    let stem = if clean.is_empty() {
        "小说世界".to_string()
    } else {
        clean
    };
    let mut name = stem.clone();
    let mut index = 2;
    while store.world_exists(&name) {
        name = format!("{}-{}", stem, index);
        index += 1;
    }
    name
}

pub(super) fn unique_group_name(store: &dimworld_store::Store, base: &str, index: usize) -> String {
    let clean = safe_id(base);
    let stem = if clean.is_empty() {
        format!("小说场景-{}", index + 1)
    } else {
        clean
    };
    let mut name = stem.clone();
    let mut suffix = 2;
    while store.load_group(&safe_id(&name)).is_ok() {
        name = format!("{}-{}", stem, suffix);
        suffix += 1;
    }
    name
}

pub(super) fn unique_character_name(used: &mut HashSet<String>, base: &str) -> String {
    let name = if base.trim().is_empty() {
        "未命名角色".to_string()
    } else {
        base.trim().to_string()
    };
    if used.insert(name.clone()) {
        return name;
    }
    let mut index = 2;
    loop {
        let candidate = format!("{name}·{}", index);
        if used.insert(candidate.clone()) {
            return candidate;
        }
        index += 1;
    }
}

pub(super) fn string_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

pub(super) fn array_field<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

pub(super) fn string_list(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}
