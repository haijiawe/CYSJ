//! 创作者一致性检查的纯规则与文本分析。

use super::*;

pub(crate) fn issue(code: &str, severity: &str, message: &str, evidence: Value) -> ConsistencyIssue {
    ConsistencyIssue {
        code: code.to_string(),
        severity: severity.to_string(),
        message: message.to_string(),
        evidence,
    }
}

pub(crate) fn text_grams(text: &str) -> HashSet<(char, char)> {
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

pub(crate) fn text_similarity(left: &str, right: &str) -> f32 {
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

pub(crate) fn has_negation(text: &str) -> bool {
    NEGATIONS.iter().any(|word| text.contains(word))
}

pub(crate) fn round2(value: f32) -> f64 {
    ((f64::from(value) * 100.0).round()) / 100.0
}

pub(crate) fn entries_from_book(book: &WorldInfoBook) -> Vec<EntryInput> {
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

pub(crate) fn value_string(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string()
}

pub(crate) fn value_string_list(value: Option<&Value>) -> Vec<String> {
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

pub(crate) fn draft_entries(draft: &Value) -> Vec<EntryInput> {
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

pub(crate) fn draft_characters(draft: &Value) -> Vec<CharacterInput> {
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

pub(crate) fn draft_scene_text(draft: &Value) -> String {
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

pub(crate) fn check_world_entries(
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

pub(crate) fn check_characters(characters: &[CharacterInput], issues: &mut Vec<ConsistencyIssue>) {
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

pub(crate) fn check_scope_memories(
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

pub(crate) fn needle_positions(haystack: &[char], needle: &[char]) -> Vec<usize> {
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

pub(crate) fn window_snippet(chars: &[char], center: usize, radius: usize) -> String {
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

pub(crate) fn check_text_against_entries(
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

pub(crate) fn count_issues(issues: &[ConsistencyIssue]) -> ConsistencyCounts {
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
