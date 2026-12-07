//! 创作域 Agent 工具。
//!
//! 这些工具补的是“能改设定、能查一致性、能整理记忆”的缺口：世界书和角色卡
//! 只开放文本字段，所有写操作都支持 `dry_run` 预览；小说工具只改项目 JSON
//! 里真实存在的 `chapters` 和 `draft.outline`，不凭空造字段。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use async_trait::async_trait;
use dimworld_agent::{Tool, ToolContext, ToolError, ToolPermission, ToolSpec};
use dimworld_domain::{MemoryRecord, MemoryScope, WorldInfoBook, WorldInfoEntry};
use dimworld_store::{Store, current_time_ms};
use serde_json::{Map, Value, json};

fn optional_text(arguments: &Value, key: &str) -> Option<String> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn required_text(arguments: &Value, key: &str) -> Result<String, ToolError> {
    optional_text(arguments, key)
        .ok_or_else(|| ToolError::InvalidArguments(format!("缺少 {key}，且不能为空")))
}

fn optional_bool(arguments: &Value, key: &str, default: bool) -> bool {
    arguments
        .get(key)
        .and_then(Value::as_bool)
        .unwrap_or(default)
}

fn required_object<'a>(
    arguments: &'a Value,
    key: &str,
) -> Result<&'a Map<String, Value>, ToolError> {
    arguments
        .get(key)
        .and_then(Value::as_object)
        .ok_or_else(|| ToolError::InvalidArguments(format!("{key} 必须是对象")))
}

fn string_list(value: &Value, field: &str) -> Result<Vec<String>, ToolError> {
    let Some(items) = value.as_array() else {
        return Err(ToolError::InvalidArguments(format!(
            "{field} 必须是字符串数组"
        )));
    };
    items
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_string)
                .ok_or_else(|| ToolError::InvalidArguments(format!("{field} 必须是字符串数组")))
        })
        .collect()
}

fn merge_json(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(base), Value::Object(patch)) => {
            for (key, value) in patch {
                if value.is_null() {
                    base.remove(key);
                } else {
                    merge_json(base.entry(key.clone()).or_insert(Value::Null), value);
                }
            }
        }
        (base, patch) => *base = patch.clone(),
    }
}

fn changed_fields(before: &Value, after: &Value) -> Vec<String> {
    let mut fields = BTreeSet::new();
    if let (Some(before), Some(after)) = (before.as_object(), after.as_object()) {
        for key in before.keys().chain(after.keys()) {
            if before.get(key) != after.get(key) {
                fields.insert(key.clone());
            }
        }
    }
    fields.into_iter().collect()
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push('…');
    out
}

fn snippet(text: &str, needle: &str, max_chars: usize) -> String {
    let lower = text.to_lowercase();
    let needle = needle.to_lowercase();
    let byte_index = lower.find(&needle);
    let total = text.chars().count();
    let start_char = byte_index
        .map(|index| text[..index].chars().count())
        .unwrap_or(0)
        .saturating_sub(max_chars / 4);
    let end_char = (start_char + max_chars).min(total);
    let mut out: String = text
        .chars()
        .skip(start_char)
        .take(end_char - start_char)
        .collect();
    out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if start_char > 0 {
        out.insert(0, '…');
    }
    if end_char < total {
        out.push('…');
    }
    out
}

fn score_text(text: &str, terms: &[String], weight: u64) -> u64 {
    let lower = text.to_lowercase();
    terms
        .iter()
        .map(|term| lower.matches(term).count() as u64 * weight)
        .sum()
}

fn query_terms(query: &str) -> Vec<String> {
    let lower = query.to_lowercase();
    let mut terms: Vec<String> = lower
        .split_whitespace()
        .map(str::trim)
        .filter(|term| !term.is_empty())
        .map(str::to_string)
        .collect();
    if terms.is_empty() && !lower.trim().is_empty() {
        terms.push(lower.trim().to_string());
    }
    terms
}

/// 没有显式 world、且配置的默认世界不存在时，跨全部世界书检索。
/// 文件名就是前端 `/api/worlds` 暴露的世界名；排序保证结果稳定。
fn world_names(store: &Store) -> Result<Vec<String>, ToolError> {
    let mut names = Vec::new();
    for entry in
        std::fs::read_dir(store.worlds_dir()).map_err(|err| ToolError::Failed(err.to_string()))?
    {
        let path = entry
            .map_err(|err| ToolError::Failed(err.to_string()))?
            .path();
        if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            && let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
        {
            names.push(stem.to_string());
        }
    }
    names.sort();
    Ok(names)
}

fn memory_text(record: &MemoryRecord) -> String {
    let mut parts = vec![record.text.clone()];
    if !record.tags.is_empty() {
        parts.push(record.tags.join(" "));
    }
    if let Some(subject) = &record.subject {
        parts.push(subject.clone());
    }
    parts.join("\n")
}

fn normalized_memory_text(text: &str) -> String {
    text.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

fn available_memory_scopes(context: &ToolContext) -> Result<Vec<MemoryScope>, ToolError> {
    let mut scopes = Vec::new();
    if let Some(actor) = context
        .actor_id
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        scopes.push(MemoryScope::Character {
            character_id: actor.to_string(),
        });
        if let Some(chat) = context.chat_id.as_deref().filter(|value| !value.is_empty()) {
            scopes.push(MemoryScope::Chat {
                character_id: actor.to_string(),
                chat_id: chat.to_string(),
            });
        }
    }
    if scopes.is_empty() {
        scopes.push(MemoryScope::Global);
    }
    Ok(scopes)
}

fn selected_memory_scopes(
    scope: &str,
    context: &ToolContext,
) -> Result<Vec<MemoryScope>, ToolError> {
    match scope {
        "current" => available_memory_scopes(context),
        "global" => Ok(vec![MemoryScope::Global]),
        "character" => {
            let actor = context
                .actor_id
                .as_deref()
                .filter(|value| !value.is_empty())
                .ok_or_else(|| ToolError::InvalidArguments("当前运行没有角色上下文".into()))?;
            Ok(vec![MemoryScope::Character {
                character_id: actor.to_string(),
            }])
        }
        "chat" => {
            let actor = context
                .actor_id
                .as_deref()
                .filter(|value| !value.is_empty())
                .ok_or_else(|| ToolError::InvalidArguments("当前运行没有角色上下文".into()))?;
            let chat = context
                .chat_id
                .as_deref()
                .filter(|value| !value.is_empty())
                .ok_or_else(|| ToolError::InvalidArguments("当前运行没有会话上下文".into()))?;
            Ok(vec![MemoryScope::Chat {
                character_id: actor.to_string(),
                chat_id: chat.to_string(),
            }])
        }
        other => Err(ToolError::InvalidArguments(format!(
            "scope 只支持 current/global/character/chat，收到 {other}"
        ))),
    }
}

fn memory_scope_records(
    store: &Store,
    scopes: &[MemoryScope],
) -> Result<Vec<(MemoryScope, Vec<MemoryRecord>)>, ToolError> {
    let mut out = Vec::new();
    for scope in scopes {
        let records = store
            .load_memory(scope)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        out.push((scope.clone(), records));
    }
    Ok(out)
}

fn json_string(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "{}".into())
}

// ---------------------------------------------------------------------------
// worldbook.patch
// ---------------------------------------------------------------------------

struct WorldbookPatchTool {
    store: Store,
    default_world: String,
}

#[async_trait]
impl Tool for WorldbookPatchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "worldbook.patch",
            "修改世界书条目：按 operations 逐条 upsert 或 delete，支持 dry_run 预览和逐字段合并；未提供的字段保持原值。写操作需要审批。",
            json!({
                "type": "object",
                "properties": {
                    "world": {"type": "string", "description": "世界名；省略时使用当前世界"},
                    "create_world": {"type": "boolean", "description": "世界不存在时是否创建，默认 false"},
                    "dry_run": {"type": "boolean", "description": "只预览 diff，不保存"},
                    "operations": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 50,
                        "items": {
                            "type": "object",
                            "properties": {
                                "op": {"type": "string", "enum": ["upsert", "delete"]},
                                "id": {"type": "string", "description": "条目 id；upsert 省略时新建"},
                                "entry": {
                                    "type": "object",
                                    "description": "要合并进条目的字段，如 key/content/comment/disable"
                                }
                            },
                            "required": ["op"]
                        }
                    }
                },
                "required": ["operations"]
            }),
            ToolPermission::Write,
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let world =
            optional_text(&arguments, "world").unwrap_or_else(|| self.default_world.clone());
        let dry_run = optional_bool(&arguments, "dry_run", false);
        let create_world = optional_bool(&arguments, "create_world", false);
        let exists = self.store.world_exists(&world);
        if !exists && !create_world {
            return Err(ToolError::Failed(format!(
                "世界书 {world} 不存在；确需新建请传 create_world=true"
            )));
        }
        let mut book = if exists {
            self.store
                .load_world(&world)
                .map_err(|err| ToolError::Failed(err.to_string()))?
        } else {
            WorldInfoBook::default()
        };
        let before_count = book.entries.len();
        let operations = arguments
            .get("operations")
            .and_then(Value::as_array)
            .filter(|items| !items.is_empty())
            .ok_or_else(|| ToolError::InvalidArguments("operations 必须是非空数组".into()))?;
        if operations.len() > 50 {
            return Err(ToolError::InvalidArguments(
                "一次最多 50 个 operation".into(),
            ));
        }

        let mut next_id = book
            .entries
            .keys()
            .filter_map(|key| key.parse::<u64>().ok())
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let mut next_uid = book
            .entries
            .values()
            .map(|entry| entry.uid)
            .max()
            .unwrap_or(1000)
            .saturating_add(1);
        let mut changes = Vec::new();

        for operation in operations {
            let op = required_text(operation, "op")?;
            match op.as_str() {
                "upsert" => {
                    let patch = operation
                        .get("entry")
                        .and_then(Value::as_object)
                        .ok_or_else(|| {
                            ToolError::InvalidArguments("upsert 需要 entry 对象".into())
                        })?;
                    let requested_id = optional_text(operation, "id");
                    let id = match requested_id {
                        Some(id) => id,
                        None => {
                            while book.entries.contains_key(&next_id.to_string()) {
                                next_id += 1;
                            }
                            let id = next_id.to_string();
                            next_id += 1;
                            id
                        }
                    };
                    let before = book
                        .entries
                        .get(&id)
                        .map(|entry| serde_json::to_value(entry).unwrap_or(Value::Null));
                    let mut merged = before.clone().unwrap_or_else(|| json!({}));
                    merge_json(&mut merged, &Value::Object(patch.clone()));
                    let mut parsed: WorldInfoEntry =
                        serde_json::from_value(merged).map_err(|err| {
                            ToolError::InvalidArguments(format!(
                                "条目 {id} 合并后字段不合法: {err}"
                            ))
                        })?;
                    if before.is_none() && parsed.uid == 0 {
                        parsed.uid = next_uid;
                        next_uid += 1;
                    }
                    if let Some((other_id, _)) = book
                        .entries
                        .iter()
                        .find(|(other_id, entry)| *other_id != &id && entry.uid == parsed.uid)
                    {
                        return Err(ToolError::InvalidArguments(format!(
                            "条目 {id} 的 uid {} 与 {other_id} 重复",
                            parsed.uid
                        )));
                    }
                    let after = serde_json::to_value(&parsed).unwrap_or(Value::Null);
                    let fields = changed_fields(&before.clone().unwrap_or(Value::Null), &after);
                    book.entries.insert(id.clone(), parsed);
                    changes.push(json!({
                        "op": "upsert",
                        "id": id,
                        "created": before.is_none(),
                        "changed_fields": fields,
                        "before": before,
                        "after": after
                    }));
                }
                "delete" => {
                    let id = required_text(operation, "id")?;
                    let before = book
                        .entries
                        .remove(&id)
                        .map(|entry| serde_json::to_value(entry).unwrap_or(Value::Null))
                        .ok_or_else(|| {
                            ToolError::InvalidArguments(format!("要删除的世界书条目 {id} 不存在"))
                        })?;
                    changes.push(json!({
                        "op": "delete",
                        "id": id,
                        "before": before,
                        "after": Value::Null
                    }));
                }
                other => {
                    return Err(ToolError::InvalidArguments(format!(
                        "不支持的 op: {other}，只支持 upsert/delete"
                    )));
                }
            }
        }

        let after_count = book.entries.len();
        let saved = !dry_run && !changes.is_empty();
        if saved {
            self.store
                .save_world(&world, &book)
                .map_err(|err| ToolError::Failed(err.to_string()))?;
        }
        Ok(json!({
            "world": world,
            "dry_run": dry_run,
            "saved": saved,
            "before_count": before_count,
            "after_count": after_count,
            "changes": changes
        }))
    }
}

// ---------------------------------------------------------------------------
// character.patch
// ---------------------------------------------------------------------------

const CHARACTER_TEXT_FIELDS: &[&str] = &[
    "name",
    "description",
    "personality",
    "scenario",
    "first_mes",
    "mes_example",
    "creator_notes",
    "system_prompt",
    "post_history_instructions",
];

const CHARACTER_LIST_FIELDS: &[&str] = &["tags", "alternate_greetings", "group_only_greetings"];

struct CharacterPatchTool {
    store: Store,
}

#[async_trait]
impl Tool for CharacterPatchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "character.patch",
            "修改角色卡的白名单文本字段（人设、说话风格、场景、开场白、示例对话、标签等）；不开放 id、头像、raw 和底层二进制。支持 dry_run 预览。写操作需要审批。",
            json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "角色 id；省略时使用当前角色"},
                    "dry_run": {"type": "boolean", "description": "只预览变更，不保存"},
                    "patch": {
                        "type": "object",
                        "description": "只提交要改的字段",
                        "properties": {
                            "name": {"type": "string"},
                            "description": {"type": "string"},
                            "personality": {"type": "string"},
                            "scenario": {"type": "string"},
                            "first_mes": {"type": "string"},
                            "mes_example": {"type": "string"},
                            "creator_notes": {"type": "string"},
                            "system_prompt": {"type": "string"},
                            "post_history_instructions": {"type": "string"},
                            "tags": {"type": "array", "items": {"type": "string"}},
                            "alternate_greetings": {"type": "array", "items": {"type": "string"}},
                            "group_only_greetings": {"type": "array", "items": {"type": "string"}},
                            "voice": {"type": ["string", "null"]}
                        },
                        "additionalProperties": false
                    }
                },
                "required": ["patch"]
            }),
            ToolPermission::Write,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let id = optional_text(&arguments, "id")
            .or_else(|| context.actor_id.clone())
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                ToolError::InvalidArguments("缺少角色 id，且当前运行没有角色上下文".into())
            })?;
        let dry_run = optional_bool(&arguments, "dry_run", false);
        let patch = required_object(&arguments, "patch")?;
        if patch.is_empty() {
            return Err(ToolError::InvalidArguments("patch 不能为空".into()));
        }
        let mut card = self
            .store
            .load_character(&id)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let before = serde_json::to_value(&card).unwrap_or(Value::Null);
        let mut changed = Vec::new();

        for (key, value) in patch {
            if CHARACTER_TEXT_FIELDS.contains(&key.as_str()) {
                let text = value
                    .as_str()
                    .ok_or_else(|| ToolError::InvalidArguments(format!("{key} 必须是字符串")))?;
                if key == "name" && text.trim().is_empty() {
                    return Err(ToolError::InvalidArguments("name 不能为空".into()));
                }
                let slot = match key.as_str() {
                    "name" => &mut card.name,
                    "description" => &mut card.description,
                    "personality" => &mut card.personality,
                    "scenario" => &mut card.scenario,
                    "first_mes" => &mut card.first_mes,
                    "mes_example" => &mut card.mes_example,
                    "creator_notes" => &mut card.creator_notes,
                    "system_prompt" => &mut card.system_prompt,
                    "post_history_instructions" => &mut card.post_history_instructions,
                    _ => unreachable!(),
                };
                if *slot != text {
                    *slot = text.to_string();
                    changed.push(key.clone());
                }
            } else if CHARACTER_LIST_FIELDS.contains(&key.as_str()) {
                let items = string_list(value, key)?;
                let slot = match key.as_str() {
                    "tags" => &mut card.tags,
                    "alternate_greetings" => &mut card.alternate_greetings,
                    "group_only_greetings" => &mut card.group_only_greetings,
                    _ => unreachable!(),
                };
                if *slot != items {
                    *slot = items;
                    changed.push(key.clone());
                }
            } else if key == "voice" {
                let voice = match value {
                    Value::Null => None,
                    Value::String(text) if text.trim().is_empty() => None,
                    Value::String(text) => Some(text.clone()),
                    _ => {
                        return Err(ToolError::InvalidArguments(
                            "voice 必须是字符串或 null".into(),
                        ));
                    }
                };
                if card.voice != voice {
                    card.voice = voice;
                    changed.push(key.clone());
                }
            } else {
                return Err(ToolError::InvalidArguments(format!(
                    "字段 {key} 不在角色卡白名单内"
                )));
            }
        }

        let after = serde_json::to_value(&card).unwrap_or(Value::Null);
        let saved = !dry_run && !changed.is_empty();
        if saved {
            self.store
                .save_character_json(&card)
                .map_err(|err| ToolError::Failed(err.to_string()))?;
        }
        let before_fields = changed
            .iter()
            .map(|field| {
                (
                    field.clone(),
                    before.get(field).cloned().unwrap_or(Value::Null),
                )
            })
            .collect::<Map<_, _>>();
        let after_fields = changed
            .iter()
            .map(|field| {
                (
                    field.clone(),
                    after.get(field).cloned().unwrap_or(Value::Null),
                )
            })
            .collect::<Map<_, _>>();
        Ok(json!({
            "id": id,
            "dry_run": dry_run,
            "saved": saved,
            "changed_fields": changed,
            "before": before_fields,
            "after": after_fields
        }))
    }
}

// ---------------------------------------------------------------------------
// story.check
// ---------------------------------------------------------------------------

struct StoryCheckTool {
    store: Store,
    default_world: String,
}

#[async_trait]
impl Tool for StoryCheckTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "story.check",
            "只读检查世界书、角色卡和当前场景的结构性一致性问题：空正文、空触发词、重复 key、场景在场角色不存在、角色必填字段为空。返回严重级别和证据，不做模型语义判断。",
            json!({
                "type": "object",
                "properties": {
                    "world": {"type": "string", "description": "世界名；省略时使用当前世界"},
                    "character_id": {"type": "string", "description": "额外检查的角色；场景检查使用当前会话"},
                    "chat_id": {"type": "string", "description": "额外检查的会话；显式提供时覆盖当前会话"},
                    "max_issues": {"type": "integer", "minimum": 1, "maximum": 100}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let world =
            optional_text(&arguments, "world").unwrap_or_else(|| self.default_world.clone());
        let max_issues = arguments
            .get("max_issues")
            .and_then(Value::as_u64)
            .unwrap_or(60)
            .clamp(1, 100) as usize;
        let mut issues: Vec<Value> = Vec::new();
        let mut checked = json!({});

        if self.store.world_exists(&world) {
            let book = self
                .store
                .load_world(&world)
                .map_err(|err| ToolError::Failed(err.to_string()))?;
            checked["world"] = json!(world.clone());
            checked["world_entries"] = json!(book.entries.len());
            let mut key_owners: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for (id, entry) in &book.entries {
                if !entry.disable && entry.content.trim().is_empty() {
                    issues.push(json!({
                        "code": "worldbook.empty_content",
                        "severity": "warning",
                        "message": "启用的世界书条目正文为空",
                        "evidence": {"world": world, "entry": id, "key": entry.key}
                    }));
                }
                if !entry.constant
                    && entry
                        .key
                        .iter()
                        .chain(entry.keysecondary.iter())
                        .all(|key| key.trim().is_empty())
                {
                    issues.push(json!({
                        "code": "worldbook.empty_keys",
                        "severity": "warning",
                        "message": "非常驻条目没有任何触发词",
                        "evidence": {"world": world, "entry": id, "constant": entry.constant}
                    }));
                }
                for key in &entry.key {
                    let normalized = key.trim().to_lowercase();
                    if !normalized.is_empty() {
                        key_owners.entry(normalized).or_default().push(id.clone());
                    }
                }
            }
            for (key, ids) in key_owners {
                if ids.len() > 1 {
                    issues.push(json!({
                        "code": "worldbook.duplicate_key",
                        "severity": "warning",
                        "message": "同一触发词被多个世界书条目使用",
                        "evidence": {"world": world, "key": key, "entries": ids}
                    }));
                }
            }
        } else {
            issues.push(json!({
                "code": "worldbook.missing",
                "severity": "error",
                "message": "当前世界书不存在",
                "evidence": {"world": world}
            }));
        }

        let character_id = optional_text(&arguments, "character_id")
            .or_else(|| context.actor_id.clone())
            .filter(|value| !value.trim().is_empty());
        if let Some(id) = character_id.as_deref() {
            checked["character"] = json!(id);
            match self.store.load_character(id) {
                Ok(card) => {
                    if card.name.trim().is_empty() {
                        issues.push(json!({
                            "code": "character.empty_name",
                            "severity": "error",
                            "message": "角色卡缺少名字",
                            "evidence": {"character": id}
                        }));
                    }
                    if card.description.trim().is_empty() && card.personality.trim().is_empty() {
                        issues.push(json!({
                            "code": "character.empty_persona",
                            "severity": "warning",
                            "message": "角色卡描述和人格都为空",
                            "evidence": {"character": id}
                        }));
                    }
                }
                Err(err) => issues.push(json!({
                    "code": "character.missing",
                    "severity": "error",
                    "message": "角色卡不存在或无法读取",
                    "evidence": {"character": id, "error": err.to_string()}
                })),
            }
        }

        let chat_character = context.actor_id.clone();
        let chat_id = optional_text(&arguments, "chat_id")
            .or_else(|| context.chat_id.clone())
            .filter(|value| !value.trim().is_empty());
        if let (Some(character), Some(chat_id)) = (chat_character.as_deref(), chat_id.as_deref()) {
            if self.store.chat_exists(character, chat_id) {
                let chat = self
                    .store
                    .load_chat(character, chat_id)
                    .map_err(|err| ToolError::Failed(err.to_string()))?;
                let scene = chat.scene_state().unwrap_or_default();
                checked["scene"] = json!({
                    "character": character,
                    "chat": chat_id,
                    "present": scene.present
                });
                for present in &scene.present {
                    if present.trim().is_empty() {
                        continue;
                    }
                    if self.store.load_character(present).is_err() {
                        issues.push(json!({
                            "code": "scene.missing_character",
                            "severity": "error",
                            "message": "场景在场角色在角色库中不存在",
                            "evidence": {"chat": chat_id, "character": present}
                        }));
                    }
                }
                if scene.location.trim().is_empty() && !scene.recent_events.is_empty() {
                    issues.push(json!({
                        "code": "scene.missing_location",
                        "severity": "info",
                        "message": "场景已有近期事件但没有地点",
                        "evidence": {"chat": chat_id}
                    }));
                }
            } else {
                checked["scene"] = json!({"chat": chat_id, "exists": false});
            }
        }

        issues.truncate(max_issues);
        let errors = issues
            .iter()
            .filter(|issue| issue.get("severity").and_then(Value::as_str) == Some("error"))
            .count();
        let warnings = issues
            .iter()
            .filter(|issue| issue.get("severity").and_then(Value::as_str) == Some("warning"))
            .count();
        Ok(json!({
            "ok": errors == 0,
            "checked": checked,
            "counts": {"error": errors, "warning": warnings, "total": issues.len()},
            "issues": issues
        }))
    }
}

// ---------------------------------------------------------------------------
// rag.search
// ---------------------------------------------------------------------------

struct RagSearchTool {
    store: Store,
    default_world: String,
}

#[async_trait]
impl Tool for RagSearchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "rag.search",
            "跨世界书、聊天、记忆和小说项目做统一检索，返回片段、来源和 citation。使用词面子串匹配，不伪装成语义向量检索。只读。",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "检索词"},
                    "sources": {
                        "type": "array",
                        "items": {"type": "string", "enum": ["worldbook", "chat", "memory", "novel"]},
                        "description": "默认全部"
                    },
                    "world": {"type": "string", "description": "世界书范围；省略时使用当前世界"},
                    "character_id": {"type": "string", "description": "聊天/记忆范围的角色"},
                    "chat_id": {"type": "string", "description": "聊天范围的具体会话"},
                    "project_id": {"type": "string", "description": "小说项目范围"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 20}
                },
                "required": ["query"]
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let query = required_text(&arguments, "query")?;
        let terms = query_terms(&query);
        if terms.is_empty() {
            return Err(ToolError::InvalidArguments("query 不能为空".into()));
        }
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(8)
            .clamp(1, 20) as usize;
        let sources = arguments
            .get("sources")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|| {
                vec![
                    "worldbook".into(),
                    "chat".into(),
                    "memory".into(),
                    "novel".into(),
                ]
            });
        for source in &sources {
            if !matches!(source.as_str(), "worldbook" | "chat" | "memory" | "novel") {
                return Err(ToolError::InvalidArguments(format!(
                    "不支持的 source: {source}"
                )));
            }
        }

        let mut hits: Vec<Value> = Vec::new();

        if sources.iter().any(|source| source == "worldbook") {
            // 显式 world 必须存在，避免拼错世界名后静默返回 0 命中。
            // 未显式指定时优先当前世界；当前世界不存在（例如服务端默认世界
            // 与数据目录不一致）则跨全部世界书检索，而不是假装没有内容。
            let worlds = if let Some(world) = optional_text(&arguments, "world") {
                if !self.store.world_exists(&world) {
                    return Err(ToolError::InvalidArguments(format!(
                        "世界书 {world} 不存在"
                    )));
                }
                vec![world]
            } else if self.store.world_exists(&self.default_world) {
                vec![self.default_world.clone()]
            } else {
                world_names(&self.store)?
            };
            for world in worlds {
                let book = self
                    .store
                    .load_world(&world)
                    .map_err(|err| ToolError::Failed(err.to_string()))?;
                for (id, entry) in book.entries {
                    let title = if entry.comment.trim().is_empty() {
                        entry.key.join("、")
                    } else {
                        entry.comment.clone()
                    };
                    let mut score = score_text(&entry.content, &terms, 1);
                    score += score_text(&entry.key.join(" "), &terms, 3);
                    score += score_text(&title, &terms, 2);
                    if score == 0 {
                        continue;
                    }
                    hits.push(json!({
                        "source": "worldbook",
                        "id": id,
                        "title": title,
                        "snippet": snippet(&entry.content, &query, 180),
                        "score": score,
                        "citation": format!("worldbook:{world}/{id}"),
                        "world": world
                    }));
                }
            }
        }

        if sources.iter().any(|source| source == "chat") {
            let character_filter =
                optional_text(&arguments, "character_id").or_else(|| context.actor_id.clone());
            let chat_filter =
                optional_text(&arguments, "chat_id").or_else(|| context.chat_id.clone());
            let chat_hits = self
                .store
                .search_chats(&query, 40)
                .map_err(|err| ToolError::Failed(err.to_string()))?;
            for hit in chat_hits {
                if let Some(character) = character_filter.as_deref()
                    && hit.character_id.as_deref() != Some(character)
                {
                    continue;
                }
                if let Some(chat) = chat_filter.as_deref()
                    && hit.chat_id != chat
                {
                    continue;
                }
                hits.push(json!({
                    "source": "chat",
                    "id": format!("{}#{}", hit.chat_id, hit.message_index),
                    "title": format!("{} / {}", hit.owner_name, hit.title),
                    "snippet": hit.snippet,
                    "score": 2 + hit.matched_messages as u64,
                    "citation": format!("chat:{}:{}#{}", hit.character_id.as_deref().unwrap_or("group"), hit.chat_id, hit.message_index),
                    "character_id": hit.character_id,
                    "chat_id": hit.chat_id
                }));
            }
        }

        if sources.iter().any(|source| source == "memory") {
            let search_context = ToolContext {
                run_id: context.run_id.clone(),
                step: context.step,
                actor_id: optional_text(&arguments, "character_id")
                    .or_else(|| context.actor_id.clone()),
                chat_id: optional_text(&arguments, "chat_id").or_else(|| context.chat_id.clone()),
            };
            let mut scopes = vec![MemoryScope::Global];
            scopes.extend(available_memory_scopes(&search_context)?);
            scopes.dedup();
            for (scope, records) in memory_scope_records(&self.store, &scopes)? {
                for record in records {
                    let text = memory_text(&record);
                    let score = score_text(&text, &terms, 1);
                    if score == 0 {
                        continue;
                    }
                    hits.push(json!({
                        "source": "memory",
                        "id": record.id,
                        "title": record.text.chars().take(40).collect::<String>(),
                        "snippet": snippet(&text, &query, 180),
                        "score": score + record.normalized_importance() as u64 / 20,
                        "citation": format!("memory:{}:{}", scope.owner_key(), record.id),
                        "scope": scope.owner_key(),
                        "kind": record.kind
                    }));
                }
            }
        }

        if sources.iter().any(|source| source == "novel") {
            let project_filter = optional_text(&arguments, "project_id");
            let projects = self
                .store
                .list_novel_projects()
                .map_err(|err| ToolError::Failed(err.to_string()))?;
            for project in projects {
                let project_id = project
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                if project_filter.as_deref().is_some_and(|id| id != project_id) {
                    continue;
                }
                let title = project
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("未命名小说");
                let mut score = score_text(title, &terms, 3);
                if score == 0 {
                    score += score_text(
                        &json_string(&project.get("adopted_world").cloned().unwrap_or(Value::Null)),
                        &terms,
                        2,
                    );
                }
                let outline = project
                    .pointer("/draft/outline")
                    .cloned()
                    .unwrap_or(Value::Null);
                let outline_text = json_string(&outline);
                score += score_text(&outline_text, &terms, 2);
                if let Some(chapters) = project.get("chapters").and_then(Value::as_array) {
                    for chapter in chapters {
                        let mut chapter_score = 0;
                        let index = chapter
                            .get("index")
                            .and_then(Value::as_u64)
                            .unwrap_or_default();
                        let chapter_title = chapter
                            .get("title")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        chapter_score += score_text(chapter_title, &terms, 3);
                        chapter_score += score_text(
                            &json_string(chapter.get("starter").unwrap_or(&Value::Null)),
                            &terms,
                            1,
                        );
                        if chapter_score == 0 {
                            continue;
                        }
                        hits.push(json!({
                            "source": "novel",
                            "id": format!("{project_id}/chapter/{index}"),
                            "title": format!("{title} / 第{index}章 {chapter_title}"),
                            "snippet": snippet(&json_string(chapter), &query, 180),
                            "score": chapter_score,
                            "citation": format!("novel:{project_id}/chapter:{index}"),
                            "project_id": project_id,
                            "chapter_index": index
                        }));
                    }
                }
                if score > 0 {
                    hits.push(json!({
                        "source": "novel",
                        "id": project_id.clone(),
                        "title": title,
                        "snippet": snippet(&outline_text, &query, 180),
                        "score": score,
                        "citation": format!("novel:{project_id}"),
                        "project_id": project_id,
                        "chapter_index": Value::Null
                    }));
                }
            }
        }

        hits.sort_by(|left, right| {
            right
                .get("score")
                .and_then(Value::as_u64)
                .cmp(&left.get("score").and_then(Value::as_u64))
                .then_with(|| {
                    left.get("source")
                        .and_then(Value::as_str)
                        .cmp(&right.get("source").and_then(Value::as_str))
                })
        });
        hits.truncate(limit);
        Ok(json!({
            "query": query,
            "sources": sources,
            "count": hits.len(),
            "hits": hits,
            "method": "lexical_substring"
        }))
    }
}

// ---------------------------------------------------------------------------
// memory.consolidate
// ---------------------------------------------------------------------------

struct MemoryConsolidateTool {
    store: Store,
}

#[async_trait]
impl Tool for MemoryConsolidateTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "memory.consolidate",
            "整理记忆：dedupe 合并同作用域重复文本，compact 按重要度和时间保留上限，forget 按 id 遗忘。支持 dry_run 预览。写操作需要审批。",
            json!({
                "type": "object",
                "properties": {
                    "mode": {"type": "string", "enum": ["dedupe", "compact", "forget"]},
                    "scope": {"type": "string", "enum": ["current", "global", "character", "chat"], "description": "默认 current"},
                    "keep": {"type": "integer", "minimum": 1, "maximum": 500, "description": "compact 每个作用域保留多少条，默认 50"},
                    "ids": {"type": "array", "items": {"type": "string"}, "description": "forget 模式要删除的记忆 id"},
                    "dry_run": {"type": "boolean", "description": "只预览，不删除"}
                },
                "required": ["mode"]
            }),
            ToolPermission::Write,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let mode = required_text(&arguments, "mode")?;
        let scope_name = optional_text(&arguments, "scope").unwrap_or_else(|| "current".into());
        let dry_run = optional_bool(&arguments, "dry_run", false);
        let keep = arguments
            .get("keep")
            .and_then(Value::as_u64)
            .unwrap_or(50)
            .clamp(1, 500) as usize;
        let scopes = selected_memory_scopes(&scope_name, context)?;
        let grouped = memory_scope_records(&self.store, &scopes)?;
        let before = grouped
            .iter()
            .map(|(_, records)| records.len())
            .sum::<usize>();
        let mut removed: Vec<Value> = Vec::new();
        let mut kept_ids: BTreeSet<String> = BTreeSet::new();

        if mode == "forget" {
            let ids = arguments
                .get("ids")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if ids.is_empty() {
                return Err(ToolError::InvalidArguments(
                    "forget 模式需要非空 ids 数组".into(),
                ));
            }
            for (scope, records) in &grouped {
                for record in records {
                    if ids.iter().any(|id| id == &record.id) {
                        removed.push(json!({
                            "scope": scope.owner_key(),
                            "id": record.id,
                            "text": truncate_chars(&record.text, 80),
                            "reason": "explicit_forget"
                        }));
                    } else {
                        kept_ids.insert(record.id.clone());
                    }
                }
            }
        } else {
            for (scope, records) in &grouped {
                let mut by_text: BTreeMap<String, Vec<&MemoryRecord>> = BTreeMap::new();
                for record in records {
                    by_text
                        .entry(normalized_memory_text(&record.text))
                        .or_default()
                        .push(record);
                }
                let mut candidates: Vec<&MemoryRecord> = Vec::new();
                for mut same_text in by_text.into_values() {
                    same_text.sort_by(|left, right| {
                        right
                            .normalized_importance()
                            .cmp(&left.normalized_importance())
                            .then_with(|| right.updated_at_ms.cmp(&left.updated_at_ms))
                            .then_with(|| left.id.cmp(&right.id))
                    });
                    let keep_record = same_text[0];
                    candidates.push(keep_record);
                    for duplicate in same_text.iter().skip(1) {
                        removed.push(json!({
                            "scope": scope.owner_key(),
                            "id": duplicate.id,
                            "text": truncate_chars(&duplicate.text, 80),
                            "reason": "duplicate_text",
                            "kept_id": keep_record.id
                        }));
                    }
                }
                if mode == "compact" && candidates.len() > keep {
                    candidates.sort_by(|left, right| {
                        right
                            .normalized_importance()
                            .cmp(&left.normalized_importance())
                            .then_with(|| right.updated_at_ms.cmp(&left.updated_at_ms))
                    });
                    for dropped in candidates.iter().skip(keep) {
                        removed.push(json!({
                            "scope": scope.owner_key(),
                            "id": dropped.id,
                            "text": truncate_chars(&dropped.text, 80),
                            "reason": "compact_over_limit"
                        }));
                    }
                    candidates.truncate(keep);
                }
                for record in candidates {
                    kept_ids.insert(record.id.clone());
                }
            }
        }

        let mut deleted = 0usize;
        if !dry_run {
            for item in &removed {
                let scope = scopes
                    .iter()
                    .find(|scope| scope.owner_key() == item["scope"].as_str().unwrap_or_default());
                if let (Some(scope), Some(id)) = (scope, item["id"].as_str())
                    && self
                        .store
                        .delete_memory(scope, id)
                        .map_err(|err| ToolError::Failed(err.to_string()))?
                {
                    deleted += 1;
                }
            }
        }
        Ok(json!({
            "mode": mode,
            "scope": scope_name,
            "dry_run": dry_run,
            "keep": keep,
            "before": before,
            "after": if dry_run { before.saturating_sub(removed.len()) } else { before.saturating_sub(deleted) },
            "removed_count": removed.len(),
            "deleted_count": deleted,
            "kept_ids": kept_ids,
            "removed": removed
        }))
    }
}

// ---------------------------------------------------------------------------
// chapter.read / chapter.patch / outline.patch
// ---------------------------------------------------------------------------

struct ChapterReadTool {
    store: Store,
}

fn project_chapters(project: &Value) -> Vec<Value> {
    project
        .get("chapters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

#[async_trait]
impl Tool for ChapterReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "chapter.read",
            "读取小说项目：不传 project_id 时列出项目摘要；传入时返回章节元数据、项目大纲和可选草稿。只读。",
            json!({
                "type": "object",
                "properties": {
                    "project_id": {"type": "string", "description": "小说项目 id；省略时列出项目"},
                    "include_draft": {"type": "boolean", "description": "是否附带 draft，默认 false"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 50}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let Some(project_id) = optional_text(&arguments, "project_id") else {
            let limit = arguments
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(20)
                .clamp(1, 50) as usize;
            let projects = self
                .store
                .list_novel_projects()
                .map_err(|err| ToolError::Failed(err.to_string()))?;
            let items: Vec<Value> = projects
                .into_iter()
                .take(limit)
                .map(|project| {
                    json!({
                        "id": project.get("id").cloned().unwrap_or(Value::Null),
                        "title": project.get("title").cloned().unwrap_or(Value::Null),
                        "adopted_world": project.get("adopted_world").cloned().unwrap_or(Value::Null),
                        "chapter_count": project_chapters(&project).len(),
                        "updated_at_ms": project.get("updated_at_ms").cloned().unwrap_or(Value::Null)
                    })
                })
                .collect();
            return Ok(json!({"count": items.len(), "projects": items}));
        };
        let project = self
            .store
            .load_novel_project(&project_id)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let include_draft = optional_bool(&arguments, "include_draft", false);
        let draft = project.get("draft").cloned().unwrap_or(Value::Null);
        Ok(json!({
            "project_id": project_id,
            "title": project.get("title").cloned().unwrap_or(Value::Null),
            "adopted_world": project.get("adopted_world").cloned().unwrap_or(Value::Null),
            "chapters": project_chapters(&project),
            "outline": draft.get("outline").cloned().unwrap_or(Value::Null),
            "draft_world": draft.pointer("/world/book_name").cloned().unwrap_or(Value::Null),
            "scene_count": draft.get("scenes").and_then(Value::as_array).map(Vec::len).unwrap_or(0),
            "character_count": draft.get("characters").and_then(Value::as_array).map(Vec::len).unwrap_or(0),
            "updated_at_ms": project.get("updated_at_ms").cloned().unwrap_or(Value::Null),
            "draft": if include_draft { draft } else { Value::Null },
            "context": {"actor_id": context.actor_id, "chat_id": context.chat_id}
        }))
    }
}

struct ChapterPatchTool {
    store: Store,
}

#[async_trait]
impl Tool for ChapterPatchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "chapter.patch",
            "修改小说项目某章的元数据（title/world/starter/scene_ids），支持 dry_run 和 expected_updated_at_ms 并发校验。章节正文不在项目 JSON 的 chapters 里，不要用它伪造正文。写操作需要审批。",
            json!({
                "type": "object",
                "properties": {
                    "project_id": {"type": "string"},
                    "chapter_index": {"type": "integer", "minimum": 0},
                    "patch": {
                        "type": "object",
                        "properties": {
                            "title": {"type": "string"},
                            "world": {"type": "string"},
                            "starter": {},
                            "scene_ids": {"type": "array", "items": {"type": "string"}}
                        },
                        "additionalProperties": false
                    },
                    "expected_updated_at_ms": {"type": "integer", "minimum": 0},
                    "dry_run": {"type": "boolean"}
                },
                "required": ["project_id", "chapter_index", "patch"]
            }),
            ToolPermission::Write,
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let project_id = required_text(&arguments, "project_id")?;
        let chapter_index = arguments
            .get("chapter_index")
            .and_then(Value::as_u64)
            .ok_or_else(|| ToolError::InvalidArguments("chapter_index 必须是非负整数".into()))?;
        let patch = required_object(&arguments, "patch")?;
        if patch.is_empty() {
            return Err(ToolError::InvalidArguments("patch 不能为空".into()));
        }
        let dry_run = optional_bool(&arguments, "dry_run", false);
        let mut project = self
            .store
            .load_novel_project(&project_id)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        if let Some(expected) = arguments
            .get("expected_updated_at_ms")
            .and_then(Value::as_u64)
        {
            let actual = project
                .get("updated_at_ms")
                .and_then(Value::as_u64)
                .unwrap_or_default();
            if expected != actual {
                return Err(ToolError::Failed(format!(
                    "项目已变化：expected_updated_at_ms={expected}，实际={actual}"
                )));
            }
        }
        let mut chapters = project_chapters(&project);
        let position = chapters
            .iter()
            .position(|chapter| chapter.get("index").and_then(Value::as_u64) == Some(chapter_index))
            .ok_or_else(|| ToolError::InvalidArguments(format!("第 {chapter_index} 章不存在")))?;
        let before = chapters[position].clone();
        let mut chapter = before.clone();
        for (key, value) in patch {
            match key.as_str() {
                "title" | "world" => {
                    let text = value.as_str().ok_or_else(|| {
                        ToolError::InvalidArguments(format!("{key} 必须是字符串"))
                    })?;
                    chapter[key.as_str()] = json!(text);
                }
                "scene_ids" => {
                    chapter[key.as_str()] = json!(string_list(value, key)?);
                }
                "starter" => {
                    if !value.is_object() && !value.is_null() {
                        return Err(ToolError::InvalidArguments(
                            "starter 必须是对象或 null".into(),
                        ));
                    }
                    chapter[key.as_str()] = value.clone();
                }
                other => {
                    return Err(ToolError::InvalidArguments(format!(
                        "chapter.patch 不开放字段 {other}"
                    )));
                }
            }
        }
        let fields = changed_fields(&before, &chapter);
        chapters[position] = chapter.clone();
        project["chapters"] = Value::Array(chapters);
        project["updated_at_ms"] = json!(current_time_ms());
        let saved = !dry_run && !fields.is_empty();
        if saved {
            self.store
                .save_novel_project(&project_id, &project)
                .map_err(|err| ToolError::Failed(err.to_string()))?;
        }
        Ok(json!({
            "project_id": project_id,
            "chapter_index": chapter_index,
            "dry_run": dry_run,
            "saved": saved,
            "changed_fields": fields,
            "before": before,
            "after": chapter
        }))
    }
}

struct OutlinePatchTool {
    store: Store,
}

fn outline_array(project: &Value) -> Vec<Value> {
    project
        .pointer("/draft/outline")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

#[async_trait]
impl Tool for OutlinePatchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "outline.patch",
            "修改小说项目 draft.outline：replace 整体替换，append 追加，upsert 按 index 覆盖，delete 删除。支持 dry_run 和 expected_updated_at_ms。写操作需要审批。",
            json!({
                "type": "object",
                "properties": {
                    "project_id": {"type": "string"},
                    "dry_run": {"type": "boolean"},
                    "expected_updated_at_ms": {"type": "integer", "minimum": 0},
                    "operations": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 50,
                        "items": {
                            "type": "object",
                            "properties": {
                                "op": {"type": "string", "enum": ["replace", "append", "upsert", "delete"]},
                                "outline": {"type": "array", "items": {"type": "object"}},
                                "index": {"type": "integer", "minimum": 0},
                                "act": {"type": "object"}
                            },
                            "required": ["op"]
                        }
                    }
                },
                "required": ["project_id", "operations"]
            }),
            ToolPermission::Write,
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let project_id = required_text(&arguments, "project_id")?;
        let dry_run = optional_bool(&arguments, "dry_run", false);
        let mut project = self
            .store
            .load_novel_project(&project_id)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        if let Some(expected) = arguments
            .get("expected_updated_at_ms")
            .and_then(Value::as_u64)
        {
            let actual = project
                .get("updated_at_ms")
                .and_then(Value::as_u64)
                .unwrap_or_default();
            if expected != actual {
                return Err(ToolError::Failed(format!(
                    "项目已变化：expected_updated_at_ms={expected}，实际={actual}"
                )));
            }
        }
        let before = outline_array(&project);
        let mut outline = before.clone();
        let operations = arguments
            .get("operations")
            .and_then(Value::as_array)
            .filter(|items| !items.is_empty())
            .ok_or_else(|| ToolError::InvalidArguments("operations 必须是非空数组".into()))?;
        let mut changes = Vec::new();
        for operation in operations {
            let op = required_text(operation, "op")?;
            match op.as_str() {
                "replace" => {
                    let items = operation
                        .get("outline")
                        .and_then(Value::as_array)
                        .ok_or_else(|| {
                            ToolError::InvalidArguments("replace 需要 outline 数组".into())
                        })?;
                    if items.iter().any(|item| !item.is_object()) {
                        return Err(ToolError::InvalidArguments(
                            "outline 的元素必须是对象".into(),
                        ));
                    }
                    outline = items.clone();
                    changes.push(json!({"op": "replace", "count": outline.len()}));
                }
                "append" => {
                    let act = operation
                        .get("act")
                        .and_then(Value::as_object)
                        .ok_or_else(|| {
                            ToolError::InvalidArguments("append 需要 act 对象".into())
                        })?;
                    outline.push(Value::Object(act.clone()));
                    changes.push(json!({"op": "append", "index": outline.len() - 1}));
                }
                "upsert" => {
                    let index = operation
                        .get("index")
                        .and_then(Value::as_u64)
                        .ok_or_else(|| ToolError::InvalidArguments("upsert 需要 index".into()))?
                        as usize;
                    let act = operation
                        .get("act")
                        .and_then(Value::as_object)
                        .ok_or_else(|| {
                            ToolError::InvalidArguments("upsert 需要 act 对象".into())
                        })?;
                    if index < outline.len() {
                        outline[index] = Value::Object(act.clone());
                    } else if index == outline.len() {
                        outline.push(Value::Object(act.clone()));
                    } else {
                        return Err(ToolError::InvalidArguments(format!(
                            "upsert index {index} 超过当前大纲长度 {}",
                            outline.len()
                        )));
                    }
                    changes.push(json!({"op": "upsert", "index": index}));
                }
                "delete" => {
                    let index = operation
                        .get("index")
                        .and_then(Value::as_u64)
                        .ok_or_else(|| ToolError::InvalidArguments("delete 需要 index".into()))?
                        as usize;
                    if index >= outline.len() {
                        return Err(ToolError::InvalidArguments(format!(
                            "delete index {index} 超过当前大纲长度 {}",
                            outline.len()
                        )));
                    }
                    outline.remove(index);
                    changes.push(json!({"op": "delete", "index": index}));
                }
                other => {
                    return Err(ToolError::InvalidArguments(format!("不支持的 op: {other}")));
                }
            }
            if outline.len() > 200 {
                return Err(ToolError::InvalidArguments("大纲最多 200 条".into()));
            }
        }
        let changed = before != outline;
        let saved = !dry_run && changed;
        if saved {
            let previous_draft = project.get("draft").cloned().unwrap_or(Value::Null);
            let mut draft = previous_draft.clone();
            if !draft.is_object() {
                draft = json!({});
            }
            draft["outline"] = Value::Array(outline.clone());
            let now = current_time_ms();
            if previous_draft != draft {
                let mut versions = project
                    .get("versions")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                versions.push(json!({
                    "saved_at_ms": now,
                    "note": "Agent outline.patch",
                    "draft": previous_draft
                }));
                while versions.len() > 8 {
                    versions.remove(0);
                }
                project["versions"] = Value::Array(versions);
            }
            project["draft"] = draft;
            project["updated_at_ms"] = json!(now);
            self.store
                .save_novel_project(&project_id, &project)
                .map_err(|err| ToolError::Failed(err.to_string()))?;
        }
        Ok(json!({
            "project_id": project_id,
            "dry_run": dry_run,
            "saved": saved,
            "changed": changed,
            "changes": changes,
            "before": before,
            "after": outline
        }))
    }
}

// ---------------------------------------------------------------------------
// 注册入口
// ---------------------------------------------------------------------------

pub(crate) fn creator_tools(store: Store, default_world: String) -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(WorldbookPatchTool {
            store: store.clone(),
            default_world: default_world.clone(),
        }),
        Arc::new(CharacterPatchTool {
            store: store.clone(),
        }),
        Arc::new(StoryCheckTool {
            store: store.clone(),
            default_world: default_world.clone(),
        }),
        Arc::new(RagSearchTool {
            store: store.clone(),
            default_world,
        }),
        Arc::new(MemoryConsolidateTool {
            store: store.clone(),
        }),
        Arc::new(ChapterReadTool {
            store: store.clone(),
        }),
        Arc::new(ChapterPatchTool {
            store: store.clone(),
        }),
        Arc::new(OutlinePatchTool { store }),
    ]
}

// ---------------------------------------------------------------------------
// 测试
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use dimworld_domain::{
        CharacterCard, ChatFile, MemoryKind, MemoryRecord, MemoryScope, SceneState,
    };

    fn new_store(label: &str) -> (Store, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "dimworld-creator-{label}-{}-{}",
            std::process::id(),
            current_time_ms()
        ));
        let store = Store::new(&dir).expect("创建测试存储");
        (store, dir)
    }

    fn context(actor: &str, chat: &str) -> ToolContext {
        ToolContext {
            run_id: "test-run".into(),
            step: 0,
            actor_id: Some(actor.into()),
            chat_id: Some(chat.into()),
        }
    }

    async fn call(tool: &dyn Tool, arguments: Value, context: &ToolContext) -> Value {
        tool.call(arguments, context).await.expect("工具应成功")
    }

    #[tokio::test]
    async fn worldbook_patch_dry_run_then_merge_and_delete() {
        let (store, dir) = new_store("worldbook-patch");
        let mut book = WorldInfoBook::default();
        book.entries.insert(
            "0".into(),
            WorldInfoEntry {
                key: vec!["星港".into()],
                content: "旧正文".into(),
                comment: "港口".into(),
                ..Default::default()
            },
        );
        store.save_world("夜航", &book).unwrap();
        let tool = WorldbookPatchTool {
            store: store.clone(),
            default_world: "夜航".into(),
        };
        let dry = call(
            &tool,
            json!({
                "dry_run": true,
                "operations": [{"op": "upsert", "id": "0", "entry": {"content": "新正文"}}]
            }),
            &ToolContext::default(),
        )
        .await;
        assert_eq!(dry["saved"], json!(false));
        assert_eq!(dry["changes"][0]["changed_fields"], json!(["content"]));
        assert_eq!(
            store.load_world("夜航").unwrap().entries["0"].content,
            "旧正文"
        );

        let saved = call(
            &tool,
            json!({
                "operations": [
                    {"op": "upsert", "id": "0", "entry": {"content": "新正文"}},
                    {"op": "upsert", "entry": {"key": ["雾港"], "content": "新建条目"}}
                ]
            }),
            &ToolContext::default(),
        )
        .await;
        assert_eq!(saved["saved"], json!(true));
        assert_eq!(saved["after_count"], json!(2));
        let book = store.load_world("夜航").unwrap();
        assert_eq!(book.entries["0"].content, "新正文");
        assert_eq!(book.entries["0"].key, vec!["星港".to_string()]);

        let deleted = call(
            &tool,
            json!({"operations": [{"op": "delete", "id": "1"}]}),
            &ToolContext::default(),
        )
        .await;
        assert_eq!(deleted["after_count"], json!(1));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn character_patch_only_changes_whitelisted_fields() {
        let (store, dir) = new_store("character-patch");
        let card = store
            .save_character_json(&CharacterCard {
                name: "阿澈".into(),
                description: "旧描述".into(),
                tags: vec!["领航员".into()],
                ..Default::default()
            })
            .unwrap();
        let tool = CharacterPatchTool {
            store: store.clone(),
        };
        let result = call(
            &tool,
            json!({"patch": {"description": "新描述", "personality": "冷静", "tags": ["领航员", "夜航"]}}),
            &ToolContext {
                actor_id: Some(card.id.clone()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(result["saved"], json!(true));
        assert_eq!(
            result["changed_fields"],
            json!(["description", "personality", "tags"])
        );
        let loaded = store.load_character(&card.id).unwrap();
        assert_eq!(loaded.description, "新描述");
        assert_eq!(loaded.personality, "冷静");
        assert_eq!(loaded.tags, vec!["领航员".to_string(), "夜航".to_string()]);

        let rejected = tool
            .call(
                json!({"id": card.id, "patch": {"avatar": "x"}}),
                &ToolContext::default(),
            )
            .await
            .expect_err("头像字段必须被拒绝");
        assert!(matches!(rejected, ToolError::InvalidArguments(_)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn story_check_finds_empty_worldbook_and_missing_scene_character() {
        let (store, dir) = new_store("story-check");
        let mut book = WorldInfoBook::default();
        book.entries.insert(
            "0".into(),
            WorldInfoEntry {
                key: vec!["星港".into()],
                content: "".into(),
                ..Default::default()
            },
        );
        store.save_world("夜航", &book).unwrap();
        let actor = store
            .save_character_json(&CharacterCard {
                name: "阿澈".into(),
                description: "领航员".into(),
                personality: "冷静".into(),
                ..Default::default()
            })
            .unwrap();
        let mut chat = ChatFile {
            header: json!({"chat_metadata": {}}),
            messages: Vec::new(),
            timing_len_hint: None,
        };
        chat.set_scene_state(&SceneState {
            present: vec!["missing-role".into()],
            ..Default::default()
        });
        store.save_chat(&actor.id, "chat-1", &chat).unwrap();
        let tool = StoryCheckTool {
            store: store.clone(),
            default_world: "夜航".into(),
        };
        let result = call(&tool, json!({}), &context(&actor.id, "chat-1")).await;
        assert_eq!(result["ok"], json!(false));
        let codes: Vec<&str> = result["issues"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|issue| issue["code"].as_str())
            .collect();
        assert!(codes.contains(&"worldbook.empty_content"));
        assert!(codes.contains(&"scene.missing_character"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn rag_search_returns_worldbook_memory_and_novel_citations() {
        let (store, dir) = new_store("rag-search");
        let mut book = WorldInfoBook::default();
        book.entries.insert(
            "0".into(),
            WorldInfoEntry {
                key: vec!["星港".into()],
                content: "星港是北境最大的港口。".into(),
                ..Default::default()
            },
        );
        store.save_world("夜航", &book).unwrap();
        let actor = store
            .save_character_json(&CharacterCard {
                name: "阿澈".into(),
                ..Default::default()
            })
            .unwrap();
        store
            .save_memory_record(&MemoryRecord {
                id: "m1".into(),
                scope: MemoryScope::Character {
                    character_id: actor.id.clone(),
                },
                kind: MemoryKind::Fact,
                text: "星港的灯塔每晚亮起。".into(),
                importance: 80,
                ..Default::default()
            })
            .unwrap();
        store
            .save_novel_project(
                "novel-1",
                &json!({
                    "id": "novel-1",
                    "title": "夜航故事",
                    "chapters": [{"index": 1, "title": "星港来信"}],
                    "draft": {"outline": [{"act": "抵达星港"}]}
                }),
            )
            .unwrap();
        let tool = RagSearchTool {
            store: store.clone(),
            default_world: "夜航".into(),
        };
        let result = call(
            &tool,
            json!({"query": "星港", "character_id": actor.id}),
            &ToolContext::default(),
        )
        .await;
        let sources: Vec<&str> = result["hits"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|hit| hit["source"].as_str())
            .collect();
        assert!(sources.contains(&"worldbook"));
        assert!(sources.contains(&"memory"));
        assert!(sources.contains(&"novel"));
        assert!(
            result["hits"]
                .as_array()
                .unwrap()
                .iter()
                .all(|hit| hit["citation"].as_str().is_some())
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn rag_search_falls_back_to_all_worlds_when_default_missing() {
        let (store, dir) = new_store("rag-search-fallback");
        let mut book = WorldInfoBook::default();
        book.entries.insert(
            "0".into(),
            WorldInfoEntry {
                key: vec!["太玄剑宗".into()],
                content: "太玄剑宗是正道魁首，山门在云海之上。".into(),
                ..Default::default()
            },
        );
        store.save_world("修仙时代", &book).unwrap();
        let tool = RagSearchTool {
            store: store.clone(),
            default_world: "不存在的世界".into(),
        };
        let result = call(
            &tool,
            json!({"query": "太玄剑宗", "sources": ["worldbook"]}),
            &ToolContext::default(),
        )
        .await;
        assert_eq!(result["count"], json!(1), "{result}");
        assert_eq!(result["hits"][0]["world"], json!("修仙时代"));
        assert_eq!(result["hits"][0]["citation"], json!("worldbook:修仙时代/0"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn memory_consolidate_dedupes_and_compacts() {
        let (store, dir) = new_store("memory-consolidate");
        let actor = "actor-1";
        let scope = MemoryScope::Character {
            character_id: actor.into(),
        };
        for (id, text, importance) in [
            ("a", "星港的灯塔亮着。", 20),
            ("b", "星港的灯塔亮着。", 90),
            ("c", "阿澈是领航员。", 30),
        ] {
            store
                .save_memory_record(&MemoryRecord {
                    id: id.into(),
                    scope: scope.clone(),
                    text: text.into(),
                    importance,
                    ..Default::default()
                })
                .unwrap();
        }
        let tool = MemoryConsolidateTool {
            store: store.clone(),
        };
        let dry = call(
            &tool,
            json!({"mode": "dedupe", "scope": "character", "dry_run": true}),
            &ToolContext {
                actor_id: Some(actor.into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(dry["removed_count"], json!(1));
        assert_eq!(store.load_memory(&scope).unwrap().len(), 3);
        let saved = call(
            &tool,
            json!({"mode": "compact", "scope": "character", "keep": 1}),
            &ToolContext {
                actor_id: Some(actor.into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(saved["deleted_count"], json!(2));
        let left = store.load_memory(&scope).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, "b");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn creator_tool_permissions_are_explicit() {
        let (store, dir) = new_store("creator-permissions");
        let tools = creator_tools(store, "夜航".into());
        let permissions: BTreeMap<String, ToolPermission> = tools
            .iter()
            .map(|tool| {
                let spec = tool.spec();
                (spec.name, spec.permission)
            })
            .collect();
        for name in [
            "worldbook.patch",
            "character.patch",
            "memory.consolidate",
            "chapter.patch",
            "outline.patch",
        ] {
            assert_eq!(
                permissions[name],
                ToolPermission::Write,
                "{name} 必须逐次审批"
            );
        }
        for name in ["story.check", "rag.search", "chapter.read"] {
            assert_eq!(permissions[name], ToolPermission::Read, "{name} 必须只读");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn chapter_and_outline_patch_write_only_real_project_fields() {
        let (store, dir) = new_store("novel-patch");
        store
            .save_novel_project(
                "novel-1",
                &json!({
                    "id": "novel-1",
                    "title": "夜航",
                    "updated_at_ms": 10,
                    "chapters": [{"index": 1, "title": "旧章名", "world": "夜航", "starter": {"text": "旧"}, "scene_ids": []}],
                    "draft": {"outline": [{"act": "第一幕"}]}
                }),
            )
            .unwrap();
        let chapter_tool = ChapterPatchTool {
            store: store.clone(),
        };
        let chapter = call(
            &chapter_tool,
            json!({
                "project_id": "novel-1",
                "chapter_index": 1,
                "expected_updated_at_ms": 10,
                "patch": {"title": "新章名", "starter": {"text": "新"}}
            }),
            &ToolContext::default(),
        )
        .await;
        assert_eq!(chapter["saved"], json!(true));
        let project = store.load_novel_project("novel-1").unwrap();
        assert_eq!(project["chapters"][0]["title"], json!("新章名"));
        assert_eq!(project["chapters"][0]["starter"]["text"], json!("新"));
        let updated = project["updated_at_ms"].as_u64().unwrap();

        let outline_tool = OutlinePatchTool {
            store: store.clone(),
        };
        let outline = call(
            &outline_tool,
            json!({
                "project_id": "novel-1",
                "expected_updated_at_ms": updated,
                "operations": [{"op": "append", "act": {"act": "第二幕"}}]
            }),
            &ToolContext::default(),
        )
        .await;
        assert_eq!(outline["saved"], json!(true));
        let project = store.load_novel_project("novel-1").unwrap();
        assert_eq!(project["draft"]["outline"][1]["act"], json!("第二幕"));
        assert!(
            project["versions"]
                .as_array()
                .is_some_and(|items| !items.is_empty())
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
