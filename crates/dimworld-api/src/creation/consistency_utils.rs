//! 一致性检查的文本相似度、输入提取与基础工具。

use super::*;

pub(crate) fn issue(
    code: &str,
    severity: &str,
    message: &str,
    evidence: Value,
) -> ConsistencyIssue {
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
