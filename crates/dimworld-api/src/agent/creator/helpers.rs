//! 工具参数解析、文本截断与检索评分辅助。

use super::*;

pub(super) fn optional_text(arguments: &Value, key: &str) -> Option<String> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub(super) fn required_text(arguments: &Value, key: &str) -> Result<String, ToolError> {
    optional_text(arguments, key)
        .ok_or_else(|| ToolError::InvalidArguments(format!("缺少 {key}，且不能为空")))
}

pub(super) fn optional_bool(arguments: &Value, key: &str, default: bool) -> bool {
    arguments
        .get(key)
        .and_then(Value::as_bool)
        .unwrap_or(default)
}

pub(super) fn required_object<'a>(
    arguments: &'a Value,
    key: &str,
) -> Result<&'a Map<String, Value>, ToolError> {
    arguments
        .get(key)
        .and_then(Value::as_object)
        .ok_or_else(|| ToolError::InvalidArguments(format!("{key} 必须是对象")))
}

pub(super) fn string_list(value: &Value, field: &str) -> Result<Vec<String>, ToolError> {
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

pub(super) fn merge_json(base: &mut Value, patch: &Value) {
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

pub(super) fn changed_fields(before: &Value, after: &Value) -> Vec<String> {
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

pub(super) fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push('…');
    out
}

pub(super) fn snippet(text: &str, needle: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    let start_char = crate::search_text::lowercase_char_index(text, needle)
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

pub(super) fn score_text(text: &str, terms: &[String], weight: u64) -> u64 {
    let lower = text.to_lowercase();
    terms
        .iter()
        .map(|term| lower.matches(term).count() as u64 * weight)
        .sum()
}

pub(super) fn query_terms(query: &str) -> Vec<String> {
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
pub(super) fn world_names(store: &Store) -> Result<Vec<String>, ToolError> {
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

pub(super) fn memory_text(record: &MemoryRecord) -> String {
    let mut parts = vec![record.text.clone()];
    if !record.tags.is_empty() {
        parts.push(record.tags.join(" "));
    }
    if let Some(subject) = &record.subject {
        parts.push(subject.clone());
    }
    parts.join("\n")
}

pub(super) fn normalized_memory_text(text: &str) -> String {
    text.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

pub(super) fn available_memory_scopes(
    context: &ToolContext,
) -> Result<Vec<MemoryScope>, ToolError> {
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

pub(super) fn selected_memory_scopes(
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

pub(super) fn memory_scope_records(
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

pub(super) fn json_string(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "{}".into())
}

// ---------------------------------------------------------------------------
// worldbook.patch
// ---------------------------------------------------------------------------
