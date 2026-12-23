//! 记忆提取的转录构造、文本归一化与本地辅助。

use super::*;

pub(crate) fn message_present_for(message: &ChatMessage, member_id: &str) -> bool {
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
pub(crate) fn message_in_earshot(message: &ChatMessage, member: Option<&str>) -> bool {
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
    // 单遍扫描：截断、换行替换和"是否还有剩余字符"一起处理，不再先 take
    // 一遍再对整串 count 一遍、最后再 replace 分配一次。
    let trimmed = text.trim();
    let mut out = String::with_capacity(trimmed.len().min(max_chars.saturating_mul(4) + 3));
    let mut truncated = false;
    for (count, ch) in trimmed.chars().enumerate() {
        if count >= max_chars {
            truncated = true;
            break;
        }
        out.push(if ch == '\n' { ' ' } else { ch });
    }
    if truncated {
        out.push('…');
    }
    out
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

pub(crate) fn clip_memory_text(value: &str, max_chars: usize) -> String {
    value.trim().chars().take(max_chars).collect()
}

pub(crate) fn belief_trust_delta(text: &str, confidence: f32) -> i32 {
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
pub(crate) fn relationship_target_id(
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
