//! 群场景私下对话与私聊线程规则。

use super::*;

pub(crate) fn requested_aside_target(
    input: &str,
    names: &[String],
    user_name: &str,
) -> Option<String> {
    if !is_low_voice_instruction(input) {
        return None;
    }
    let mut candidates = names.to_vec();
    if !user_name.trim().is_empty() {
        candidates.push(user_name.to_string());
        // 玩家常用“我 / 玩家”指自己；落到存储时统一成 user_name。
        for alias in ["我", "玩家"] {
            if !candidates.iter().any(|existing| existing == alias) {
                candidates.push(alias.to_string());
            }
        }
    }
    let canonical = |name: String| {
        if name == "我" || name == "玩家" {
            user_name.to_string()
        } else {
            name
        }
    };
    // “只让沈照微一个人听见”“只对陆无咎说”这类最明确。
    for marker in [
        "只让",
        "只给",
        "只对",
        "单独对",
        "单独给",
        "私下对",
        "私下给",
        "告诉",
        "说给",
    ] {
        if let Some(index) = input.find(marker) {
            let rest = &input[index + marker.len()..];
            if let Some(name) = first_mentioned(rest, &candidates) {
                return Some(canonical(name));
            }
        }
    }
    // “对沈照微低声说”“在沈照微耳边”这类常见变体。
    if let Some(index) = input.find("耳边").or_else(|| input.find("耳畔")) {
        let before = &input[..index];
        let nearest = candidates
            .iter()
            .filter(|name| !name.trim().is_empty())
            .filter_map(|name| before.rfind(name).map(|pos| (pos, name.clone())))
            .max_by_key(|(pos, _)| *pos)
            .map(|(_, name)| canonical(name));
        if nearest.is_some() {
            return nearest;
        }
    }
    for marker in ["对", "给"] {
        if let Some(index) = input.find(marker) {
            let rest = &input[index + marker.len()..];
            if let Some(name) = first_mentioned(rest, &candidates) {
                return Some(canonical(name));
            }
        }
    }
    None
}

/// 一句低声话的听觉范围：说话人自己，加上唯一的目标。
/// 目标是玩家时用 `user` 作为哨兵，前端仍然能看到这条演出；
/// 但其他演员的上下文会把它过滤掉。
pub(crate) fn aside_earshot(
    speaker_id: &str,
    target: &str,
    actor_ids_by_name: &[(String, String)],
    user_name: &str,
) -> Option<Vec<String>> {
    if target == user_name {
        return Some(vec![speaker_id.to_string(), "user".to_string()]);
    }
    let target_id = actor_ids_by_name
        .iter()
        .find(|(name, _)| name == target)
        .map(|(_, id)| id.clone())?;
    Some(vec![speaker_id.to_string(), target_id])
}

pub(crate) fn aside_thread_id(turn_index: usize, left_id: &str, right_id: &str) -> String {
    let (left, right) = if left_id <= right_id {
        (left_id, right_id)
    } else {
        (right_id, left_id)
    };
    format!("aside-{turn_index}-{left}-{right}")
}

pub(crate) fn thread_id_for_reply(
    turn_index: usize,
    base_thread_id: &str,
    speaker_id: &str,
    aside_to: Option<&str>,
    actor_ids_by_name: &[(String, String)],
) -> String {
    let Some(target_id) = aside_to.and_then(|target| {
        actor_ids_by_name
            .iter()
            .find(|(name, _)| name == target)
            .map(|(_, id)| id.clone())
    }) else {
        return base_thread_id.to_string();
    };
    if target_id == speaker_id {
        return base_thread_id.to_string();
    }
    aside_thread_id(turn_index, speaker_id, &target_id)
}

/// 主循环结束后，如果最后两句是两个角色互相低声，就把这条侧对话
/// 再续一到两拍。只续同一对角色，且最多四句，避免变成无限私聊。
pub(crate) fn active_private_thread(
    said: &[SaidLine],
    actor_ids_by_name: &[(String, String)],
) -> Option<PrivateThread> {
    let last = said.last()?;
    let thread_id = last.thread_id.clone()?;
    let target_id = actor_ids_by_name
        .iter()
        .find(|(name, _)| Some(name.as_str()) == last.aside_to.as_deref())
        .map(|(_, id)| id.clone())?;
    if target_id == last.speaker_id {
        return None;
    }
    let turns = said
        .iter()
        .filter(|line| line.thread_id.as_deref() == Some(thread_id.as_str()))
        .count();
    if turns >= MAX_THREAD_TURNS {
        return None;
    }
    // 如果上一句正是目标在回最后一句，下一拍轮到最初说话的人；
    // 否则这是侧对话的第一句，先让被低声叫住的人回应。
    let prev = said.get(said.len().saturating_sub(2));
    let alternating = said.len() >= 2
        && prev.is_some_and(|prev| {
            prev.speaker_id == target_id
                && prev.aside_to.as_deref() == Some(last.name.as_str())
                && prev.thread_id.as_deref() == Some(thread_id.as_str())
        });
    let next_id = if alternating {
        prev.map(|prev| prev.speaker_id.clone())
            .unwrap_or(target_id.clone())
    } else {
        target_id
    };
    let other_id = last.speaker_id.clone();
    let other_name = last.name.clone();
    let next_known = actor_ids_by_name.iter().any(|(_, id)| id == &next_id);
    let other_known = actor_ids_by_name.iter().any(|(_, id)| id == &other_id);
    if !next_known || !other_known {
        return None;
    }
    Some(PrivateThread {
        id: thread_id,
        next_id,
        other_id,
        other_name,
    })
}
