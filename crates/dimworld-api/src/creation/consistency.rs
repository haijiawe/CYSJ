//! 创作者一致性助手：只读检查世界书、角色、小说草稿、活跃记忆与待检文本，
//! 返回分级问题与证据。纯规则，不调用模型；不修改任何数据。
//!
//! `POST /api/creator/consistency/check` 的入参：
//! `{ world?, characters?, project_id?, text?, max_issues? }`

use crate::{ApiError, ApiState};
use axum::{Json, extract::State};
use dimworld_contract::{ConsistencyCheckResponse, ConsistencyCounts, ConsistencyIssue};
use dimworld_domain::{MemoryRecord, MemoryScope, WorldInfoBook};
use dimworld_store::current_time_ms;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const DEFAULT_MAX_ISSUES: usize = 80;
const MAX_TEXT_SCAN_CHARS: usize = 200_000;
const NEGATIONS: &[&str] = &[
    "没有",
    "并非",
    "不是",
    "从未",
    "不存在",
    "不再",
    "并不",
    "未曾",
    "毫无",
    "从不",
    "绝不",
    "不可能",
    "没再",
];

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ConsistencyCheckRequest {
    /// 世界书名；省略时不检查世界书。
    #[serde(default)]
    pub(crate) world: Option<String>,
    /// 追加检查的角色 id 列表；省略时只检查挂在该世界下的角色。
    #[serde(default)]
    pub(crate) characters: Option<Vec<String>>,
    /// 小说项目 id；检查草稿里的世界书条目、角色与场景文本。
    #[serde(default)]
    pub(crate) project_id: Option<String>,
    /// 额外检查的文本；省略时用项目场景开场白拼接。
    #[serde(default)]
    pub(crate) text: Option<String>,
    #[serde(default)]
    pub(crate) max_issues: Option<usize>,
}

#[derive(Debug, Clone)]
struct EntryInput {
    id: String,
    keys: Vec<String>,
    secondary_keys: Vec<String>,
    content: String,
    disabled: bool,
    constant: bool,
}

impl EntryInput {
    fn primary_keys(&self) -> impl Iterator<Item = &str> {
        self.keys
            .iter()
            .map(String::as_str)
            .filter(|key| !key.trim().is_empty())
    }

    fn all_keys(&self) -> impl Iterator<Item = &str> {
        self.keys
            .iter()
            .chain(self.secondary_keys.iter())
            .map(String::as_str)
            .filter(|key| !key.trim().is_empty())
    }
}

#[derive(Debug, Clone, Default)]
struct CharacterInput {
    id: String,
    name: String,
    description: String,
    personality: String,
}

fn issue(code: &str, severity: &str, message: &str, evidence: Value) -> ConsistencyIssue {
    ConsistencyIssue {
        code: code.to_string(),
        severity: severity.to_string(),
        message: message.to_string(),
        evidence,
    }
}

fn text_grams(text: &str) -> HashSet<(char, char)> {
    let chars: Vec<char> = text
        .trim()
        .chars()
        .filter(|ch| {
            !ch.is_whitespace()
                && !ch.is_ascii_punctuation()
                && !"，。！？；：、（）《》“”‘’…—".contains(*ch)
        })
        .collect();
    chars.windows(2).map(|pair| (pair[0], pair[1])).collect()
}

fn text_similarity(left: &str, right: &str) -> f32 {
    if left.trim() == right.trim() {
        return 1.0;
    }
    let left_trim = left.trim();
    let right_trim = right.trim();
    if left_trim.chars().count() < 4 || right_trim.chars().count() < 4 {
        return 0.0;
    }
    let left_grams = text_grams(left_trim);
    let right_grams = text_grams(right_trim);
    if left_grams.is_empty() || right_grams.is_empty() {
        return 0.0;
    }
    let shared = left_grams.intersection(&right_grams).count();
    let union = left_grams.union(&right_grams).count();
    shared as f32 / union as f32
}

fn has_negation(text: &str) -> bool {
    NEGATIONS.iter().any(|word| text.contains(word))
}

fn round2(value: f32) -> f64 {
    ((f64::from(value) * 100.0).round()) / 100.0
}

fn entries_from_book(book: &WorldInfoBook) -> Vec<EntryInput> {
    book.entries
        .iter()
        .map(|(id, entry)| EntryInput {
            id: id.clone(),
            keys: entry.key.clone(),
            secondary_keys: entry.keysecondary.clone(),
            content: entry.content.clone(),
            disabled: entry.disable,
            constant: entry.constant,
        })
        .collect()
}

fn value_string(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string()
}

fn value_string_list(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(ToOwned::to_owned)
            .collect(),
        Some(Value::String(text)) => text
            .split([',', '，', '\n'])
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(ToOwned::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn draft_entries(draft: &Value) -> Vec<EntryInput> {
    let rows = draft
        .get("world")
        .and_then(|world| world.get("entries"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            let comment = value_string(row.get("comment"));
            let keys = value_string_list(row.get("keys").or_else(|| row.get("key")));
            let label = if !comment.is_empty() {
                comment
            } else if let Some(first) = keys.first() {
                first.clone()
            } else {
                format!("条目 {}", index + 1)
            };
            EntryInput {
                id: label,
                keys,
                secondary_keys: value_string_list(
                    row.get("secondary_keys")
                        .or_else(|| row.get("secondary_key")),
                ),
                content: value_string(row.get("content")),
                disabled: row
                    .get("disable")
                    .or_else(|| row.get("disabled"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    || row
                        .get("enabled")
                        .and_then(Value::as_bool)
                        .is_some_and(|enabled| !enabled),
                constant: row
                    .get("constant")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            }
        })
        .collect()
}

fn draft_characters(draft: &Value) -> Vec<CharacterInput> {
    draft
        .get("characters")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .enumerate()
                .map(|(index, row)| CharacterInput {
                    id: format!("draft-{}", index + 1),
                    name: value_string(row.get("name")),
                    description: value_string(row.get("description")),
                    personality: value_string(row.get("personality")),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn draft_scene_text(draft: &Value) -> String {
    draft
        .get("scenes")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    ["opening", "summary", "text", "content"]
                        .iter()
                        .map(|field| value_string(row.get(*field)))
                        .find(|text| !text.trim().is_empty())
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

fn check_world_entries(
    entries: &[EntryInput],
    world_label: &str,
    issues: &mut Vec<ConsistencyIssue>,
) {
    if entries.is_empty() {
        issues.push(issue(
            "worldbook.no_entries",
            "warning",
            "世界书还没有条目",
            json!({ "world": world_label }),
        ));
        return;
    }
    let mut key_owners: HashMap<String, Vec<String>> = HashMap::new();
    for entry in entries {
        if entry.disabled {
            continue;
        }
        if entry.content.trim().is_empty() {
            issues.push(issue(
                "worldbook.empty_content",
                "warning",
                "启用的世界书条目正文为空",
                json!({ "world": world_label, "entry": entry.id, "keys": entry.keys }),
            ));
        }
        if !entry.constant
            && entry
                .keys
                .iter()
                .chain(entry.secondary_keys.iter())
                .all(|key| key.trim().is_empty())
        {
            issues.push(issue(
                "worldbook.empty_keys",
                "warning",
                "非常驻条目没有任何触发词",
                json!({ "world": world_label, "entry": entry.id, "constant": entry.constant }),
            ));
        }
        for key in entry.all_keys() {
            let normalized = key.trim().to_lowercase();
            if !normalized.is_empty() {
                key_owners
                    .entry(normalized)
                    .or_default()
                    .push(entry.id.clone());
            }
        }
    }
    for (key, mut ids) in key_owners {
        ids.sort();
        ids.dedup();
        if ids.len() > 1 {
            issues.push(issue(
                "worldbook.duplicate_key",
                "warning",
                "同一触发词被多个世界书条目使用",
                json!({ "world": world_label, "key": key, "entries": ids }),
            ));
        }
    }

    let active: Vec<&EntryInput> = entries
        .iter()
        .filter(|entry| !entry.disabled && !entry.content.trim().is_empty())
        .collect();
    for i in 0..active.len() {
        for j in (i + 1)..active.len() {
            let left = active[i];
            let right = active[j];
            // 1) 短触发词包含在另一条目的长触发词里：同一句话会同时激活两条。
            let mut shadow: Option<(String, String)> = None;
            'shadow: for left_key in left.primary_keys() {
                let a = left_key.trim().to_lowercase();
                if a.chars().count() < 2 {
                    continue;
                }
                for right_key in right.primary_keys() {
                    let b = right_key.trim().to_lowercase();
                    if b.chars().count() < 2 || a == b {
                        continue;
                    }
                    if b.contains(&a) || a.contains(&b) {
                        shadow = Some((a.clone(), b.clone()));
                        break 'shadow;
                    }
                }
            }
            if let Some((a, b)) = shadow {
                issues.push(issue(
                    "worldbook.key_shadowing",
                    "warning",
                    "两个条目的触发词互相包含，容易同时误触发",
                    json!({
                        "world": world_label,
                        "entries": [left.id, right.id],
                        "keys": [a, b]
                    }),
                ));
            }
            // 2) 正文高度相似 / 近似但一处否定一处肯定：可能是重复设定或前后矛盾。
            if left.content.trim().chars().count() < 20 || right.content.trim().chars().count() < 20
            {
                continue;
            }
            let similarity = text_similarity(&left.content, &right.content);
            if similarity >= 0.72 {
                issues.push(issue(
                    "worldbook.duplicate_content",
                    "warning",
                    "两个条目的正文高度相似，建议合并或改写",
                    json!({
                        "world": world_label,
                        "entries": [left.id, right.id],
                        "similarity": round2(similarity)
                    }),
                ));
            } else if similarity >= 0.45
                && has_negation(&left.content) != has_negation(&right.content)
            {
                issues.push(issue(
                    "worldbook.possible_conflict",
                    "warning",
                    "两个条目措辞相近但一个含否定表述，可能前后矛盾",
                    json!({
                        "world": world_label,
                        "entries": [left.id, right.id],
                        "similarity": round2(similarity)
                    }),
                ));
            }
        }
    }
}

fn check_characters(characters: &[CharacterInput], issues: &mut Vec<ConsistencyIssue>) {
    let mut by_name: HashMap<String, Vec<String>> = HashMap::new();
    for character in characters {
        let name = character.name.trim();
        if name.is_empty() {
            issues.push(issue(
                "character.empty_name",
                "error",
                "角色缺少名字",
                json!({ "character": character.id }),
            ));
        } else {
            by_name
                .entry(name.to_lowercase())
                .or_default()
                .push(character.id.clone());
        }
        if character.description.trim().is_empty() && character.personality.trim().is_empty() {
            issues.push(issue(
                "character.empty_persona",
                "warning",
                "角色描述和性格都为空，演起来容易没有依据",
                json!({ "character": character.id, "name": name }),
            ));
        }
        let personality_len = character.personality.trim().chars().count();
        if personality_len > 600 {
            issues.push(issue(
                "character.personality_too_long",
                "warning",
                "角色性格超过 600 字，建议把经历挪到描述里",
                json!({ "character": character.id, "name": name, "chars": personality_len }),
            ));
        }
        if character.description.trim().chars().count() >= 40
            && personality_len >= 30
            && text_similarity(&character.description, &character.personality) >= 0.6
        {
            issues.push(issue(
                "character.profile_repetition",
                "warning",
                "角色性格与描述大面积重复，建议改写成短行为倾向",
                json!({ "character": character.id, "name": name }),
            ));
        }
    }
    for (lower_name, mut ids) in by_name {
        ids.sort();
        ids.dedup();
        if ids.len() > 1 {
            issues.push(issue(
                "character.duplicate_name",
                "warning",
                "存在同名角色，群聊和点名时容易混淆",
                json!({ "name": lower_name, "characters": ids }),
            ));
        }
    }
}

fn check_scope_memories(
    records: &[MemoryRecord],
    scope_label: &str,
    issues: &mut Vec<ConsistencyIssue>,
) {
    let now = current_time_ms();
    let superseded: HashSet<&str> = records
        .iter()
        .flat_map(|record| record.supersedes.iter().map(String::as_str))
        .collect();
    let active: Vec<&MemoryRecord> = records
        .iter()
        .filter(|record| record.is_effective_at(now))
        .filter(|record| !superseded.contains(record.id.as_str()))
        .filter(|record| !record.text.trim().is_empty())
        .collect();
    for i in 0..active.len() {
        for j in (i + 1)..active.len() {
            let left = active[i];
            let right = active[j];
            if left.subject != right.subject || left.kind != right.kind {
                continue;
            }
            let similarity = text_similarity(&left.text, &right.text);
            if similarity >= 0.62 {
                issues.push(issue(
                    "memory.duplicate",
                    "warning",
                    "同一主体下有两条高度相似的活跃记忆，建议合并或归档旧的一条",
                    json!({
                        "scope": scope_label,
                        "ids": [left.id, right.id],
                        "subject": left.subject,
                        "kind": left.kind,
                        "similarity": round2(similarity)
                    }),
                ));
            } else if similarity >= 0.40 && has_negation(&left.text) != has_negation(&right.text) {
                issues.push(issue(
                    "memory.contradiction",
                    "warning",
                    "两条活跃记忆措辞相近但一条含否定，可能互相矛盾",
                    json!({
                        "scope": scope_label,
                        "ids": [left.id, right.id],
                        "subject": left.subject,
                        "kind": left.kind,
                        "similarity": round2(similarity),
                        "texts": [left.text, right.text]
                    }),
                ));
            }
        }
    }
}

fn needle_positions(haystack: &[char], needle: &[char]) -> Vec<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for start in 0..=haystack.len() - needle.len() {
        if haystack[start..start + needle.len()] == *needle {
            out.push(start);
            if out.len() >= 3 {
                break;
            }
        }
    }
    out
}

fn window_snippet(chars: &[char], center: usize, radius: usize) -> String {
    let start = center.saturating_sub(radius);
    let end = (center + radius).min(chars.len());
    let mut snippet = String::new();
    if start > 0 {
        snippet.push('…');
    }
    snippet.extend(&chars[start..end]);
    if end < chars.len() {
        snippet.push('…');
    }
    snippet
}

fn check_text_against_entries(
    text: &str,
    entries: &[EntryInput],
    issues: &mut Vec<ConsistencyIssue>,
) {
    let hay: Vec<char> = text
        .chars()
        .take(MAX_TEXT_SCAN_CHARS)
        .collect::<String>()
        .to_lowercase()
        .chars()
        .collect();
    if hay.is_empty() {
        return;
    }
    for entry in entries.iter().filter(|entry| !entry.disabled) {
        if entry.content.trim().is_empty() {
            continue;
        }
        let entry_negative = has_negation(&entry.content);
        let mut found: Option<(String, String)> = None;
        'keys: for key in entry.keys.iter().map(String::as_str) {
            let key_trim = key.trim();
            if key_trim.chars().count() < 2 {
                continue;
            }
            let needle: Vec<char> = key_trim.to_lowercase().chars().collect();
            for position in needle_positions(&hay, &needle) {
                let start = position.saturating_sub(24);
                let end = (position + needle.len() + 24).min(hay.len());
                let window: String = hay[start..end].iter().collect();
                if has_negation(&window) && !entry_negative {
                    let snippet = window_snippet(&hay, position, 24);
                    found = Some((key_trim.to_string(), snippet));
                    break 'keys;
                }
            }
        }
        if let Some((key, snippet)) = found {
            issues.push(issue(
                "text.possible_contradiction",
                "warning",
                "文本在触发词附近出现否定表述，可能与世界书条目矛盾，请人工核对",
                json!({
                    "entry": entry.id,
                    "key": key,
                    "snippet": snippet
                }),
            ));
        }
    }
}

fn count_issues(issues: &[ConsistencyIssue]) -> ConsistencyCounts {
    let mut counts = ConsistencyCounts {
        total: issues.len(),
        ..Default::default()
    };
    for item in issues {
        match item.severity.as_str() {
            "error" => counts.error += 1,
            "warning" => counts.warning += 1,
            _ => counts.info += 1,
        }
    }
    counts
}

pub(crate) async fn consistency_check(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<ConsistencyCheckRequest>,
) -> Result<Json<ConsistencyCheckResponse>, ApiError> {
    let max_issues = body.max_issues.unwrap_or(DEFAULT_MAX_ISSUES).clamp(1, 200);
    let mut issues: Vec<ConsistencyIssue> = Vec::new();
    let mut checked = Map::new();
    let mut entries: Vec<EntryInput> = Vec::new();

    let world = body
        .world
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);
    if let Some(world) = world.as_deref() {
        checked.insert("world".into(), json!(world));
        if state.engine.store.world_exists(world) {
            let book = state
                .engine
                .store
                .load_world(world)
                .map_err(ApiError::from_store)?;
            let converted = entries_from_book(&book);
            checked.insert("world_entries".into(), json!(converted.len()));
            check_world_entries(&converted, world, &mut issues);
            entries.extend(converted);
        } else {
            issues.push(issue(
                "worldbook.missing",
                "error",
                "指定的世界书不存在",
                json!({ "world": world }),
            ));
        }
    }

    let mut draft_text = String::new();
    if let Some(project_id) = body
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        checked.insert("project_id".into(), json!(project_id));
        match state.engine.store.load_novel_project(project_id) {
            Ok(project) => {
                let draft = project.get("draft").cloned().unwrap_or(Value::Null);
                let draft_entries = draft_entries(&draft);
                checked.insert("project_entries".into(), json!(draft_entries.len()));
                check_world_entries(&draft_entries, project_id, &mut issues);
                entries.extend(draft_entries);
                let mut characters = draft_characters(&draft);
                checked.insert("project_characters".into(), json!(characters.len()));
                check_characters(&characters, &mut issues);
                characters.clear();
                draft_text = draft_scene_text(&draft);
            }
            Err(err) => issues.push(issue(
                "project.missing",
                "error",
                "小说项目不存在或无法读取",
                json!({ "project_id": project_id, "error": err.to_string() }),
            )),
        }
    }

    let requested_characters: Vec<String> = body
        .characters
        .unwrap_or_default()
        .into_iter()
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
        .collect();
    let mut characters: Vec<CharacterInput> = Vec::new();
    let mut store_character_ids: Vec<String> = Vec::new();
    if !requested_characters.is_empty() {
        for id in &requested_characters {
            match state.engine.store.load_character(id) {
                Ok(card) => {
                    store_character_ids.push(card.id.clone());
                    characters.push(CharacterInput {
                        id: card.id,
                        name: card.name,
                        description: card.description,
                        personality: card.personality,
                    });
                }
                Err(err) => issues.push(issue(
                    "character.missing",
                    "error",
                    "角色卡不存在或无法读取",
                    json!({ "character": id, "error": err.to_string() }),
                )),
            }
        }
    } else if let Some(world) = world.as_deref() {
        // 未显式指定角色时，自动带上挂在该世界下的角色（ActorProfile.world_id）。
        if let Ok(all) = state.engine.store.list_characters() {
            for card in all {
                let actor = state.engine.store.load_actor(&card.id).ok();
                if actor.as_ref().and_then(|actor| actor.world_id.as_deref()) == Some(world) {
                    store_character_ids.push(card.id.clone());
                    characters.push(CharacterInput {
                        id: card.id,
                        name: card.name,
                        description: card.description,
                        personality: card.personality,
                    });
                }
            }
        }
    }
    checked.insert("characters".into(), json!(characters.len()));
    check_characters(&characters, &mut issues);

    // 活跃记忆检查：全局 + 世界 + 相关角色。
    let mut scopes: Vec<(String, MemoryScope)> = vec![("global".into(), MemoryScope::Global)];
    if let Some(world) = world.as_deref() {
        scopes.push((
            format!("world:{world}"),
            MemoryScope::World {
                world_id: world.to_string(),
            },
        ));
    }
    let mut seen_character_scopes: HashSet<String> = HashSet::new();
    for id in &store_character_ids {
        if seen_character_scopes.insert(id.clone()) {
            scopes.push((
                format!("character:{id}"),
                MemoryScope::Character {
                    character_id: id.clone(),
                },
            ));
        }
    }
    let mut memory_count = 0usize;
    for (label, scope) in &scopes {
        if let Ok(records) = state.engine.store.load_memory(scope) {
            memory_count += records.len();
            check_scope_memories(&records, label, &mut issues);
        }
    }
    checked.insert("memories".into(), json!(memory_count));

    let text = body
        .text
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            let trimmed = draft_text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        });
    if let Some(text) = text.as_deref() {
        checked.insert("text_chars".into(), json!(text.chars().count()));
        check_text_against_entries(text, &entries, &mut issues);
    }

    let total_before_truncate = issues.len();
    issues.truncate(max_issues);
    let counts = count_issues(&issues);
    checked.insert(
        "issues_before_truncation".into(),
        json!(total_before_truncate),
    );
    Ok(Json(ConsistencyCheckResponse {
        ok: counts.error == 0,
        checked: Value::Object(checked),
        counts,
        issues,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimworld_domain::{MemoryKind, MemoryStatus};

    fn entry(id: &str, key: &str, content: &str) -> EntryInput {
        EntryInput {
            id: id.into(),
            keys: vec![key.into()],
            secondary_keys: Vec::new(),
            content: content.into(),
            disabled: false,
            constant: false,
        }
    }

    #[test]
    fn world_entries_flag_duplicates_shadowing_and_conflicts() {
        let entries = vec![
            entry("a", "钟楼", "钟楼每天黄昏开放，顶层挂着一口青铜老钟。"),
            EntryInput {
                content: String::new(),
                ..entry("b", "钟楼", "x")
            },
            entry(
                "c",
                "钟楼钥匙",
                "钟楼钥匙由老神父保管，平日挂在教堂侧门的木柜里。",
            ),
            entry(
                "d",
                "渡口",
                "北境渡口每年冬月初一封闭，冰面未冻实之前任何船只不得通行。",
            ),
            entry(
                "e",
                "渡口",
                "北境渡口每年冬月初一并不封闭，冰面未冻实之前任何船只都能通行。",
            ),
        ];
        let mut issues = Vec::new();
        check_world_entries(&entries, "北境", &mut issues);
        let codes: HashSet<&str> = issues.iter().map(|item| item.code.as_str()).collect();
        assert!(codes.contains("worldbook.empty_content"), "{codes:?}");
        assert!(codes.contains("worldbook.duplicate_key"), "{codes:?}");
        assert!(codes.contains("worldbook.key_shadowing"), "{codes:?}");
        assert!(
            codes.contains("worldbook.possible_conflict")
                || codes.contains("worldbook.duplicate_content"),
            "{codes:?}"
        );
    }

    #[test]
    fn characters_flag_empty_duplicate_and_repetition() {
        let long_description = "他总是穿着洗得发白的旧斗篷，在镇口修钟表，说话很慢，从不主动提起自己的过去，只有下雪的夜里才会独自坐在檐下听钟声。";
        let characters = vec![
            CharacterInput {
                id: "c1".into(),
                name: "沈照微".into(),
                description: String::new(),
                personality: String::new(),
            },
            CharacterInput {
                id: "c2".into(),
                name: "沈照微".into(),
                description: long_description.into(),
                personality: long_description.into(),
            },
            CharacterInput {
                id: "c3".into(),
                name: "".into(),
                description: "x".into(),
                personality: "y".into(),
            },
        ];
        let mut issues = Vec::new();
        check_characters(&characters, &mut issues);
        let codes: HashSet<&str> = issues.iter().map(|item| item.code.as_str()).collect();
        assert!(codes.contains("character.empty_name"));
        assert!(codes.contains("character.empty_persona"));
        assert!(codes.contains("character.duplicate_name"));
        assert!(codes.contains("character.profile_repetition"));
    }

    #[test]
    fn active_memories_flag_duplicates_and_negated_contradiction() {
        let make = |id: &str, text: &str| MemoryRecord {
            id: id.into(),
            kind: MemoryKind::Relationship,
            subject: Some("character:shen".into()),
            text: text.into(),
            status: MemoryStatus::Active,
            ..Default::default()
        };
        let records = vec![
            make("m1", "沈照微信任沈砚之"),
            make("m2", "沈照微不再信任沈砚之"),
            make("m3", "沈照微信任沈砚之"),
        ];
        let mut issues = Vec::new();
        check_scope_memories(&records, "character:shen", &mut issues);
        let codes: HashSet<&str> = issues.iter().map(|item| item.code.as_str()).collect();
        assert!(codes.contains("memory.duplicate"), "{codes:?}");
        assert!(codes.contains("memory.contradiction"), "{codes:?}");
    }

    #[test]
    fn text_negation_near_key_raises_possible_contradiction() {
        let entries = vec![entry(
            "a",
            "钟楼",
            "钟楼每天黄昏开放，顶层挂着一口青铜老钟。",
        )];
        let mut issues = Vec::new();
        check_text_against_entries("镇上的人都说，钟楼从来没有开放过。", &entries, &mut issues);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].code, "text.possible_contradiction");
        assert!(issues[0].evidence.to_string().contains("没有"));
        let mut ok_issues = Vec::new();
        check_text_against_entries("黄昏时他走向钟楼，门正好开着。", &entries, &mut ok_issues);
        assert!(ok_issues.is_empty());
    }
}
