//! 旁白开场白生成、场景摘要判断与说话者回填。

use super::*;

/// 群场景的旁白开场。结构化场景只取场景名，不把“原场景/入口/道具”
/// 这些导演字段原样倒给玩家。
pub(super) fn group_narrator_opening(group: &Group) -> Option<String> {
    let scenario = group
        .scenario
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())?;
    if scenario.contains("原场景：") || scenario.contains("；场景：") {
        let scene = group
            .scene_name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(group.name.as_str());
        Some(format!(
            "{scene}。空气里浮着一层未散的尘，灯影在墙上晃了一下。"
        ))
    } else {
        Some(scenario.to_string())
    }
}

/// 旧数据里偶尔会把“场景名 + 一句环境”写成某个角色的第一句话。
/// 只认很短、没有引号/动作/人称/问句的纯布景句，避免把真正的角色台词
/// 误判成旁白。
pub(super) fn looks_like_scene_summary(text: &str, group: &Group) -> bool {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 30 {
        return false;
    }
    if text.chars().any(|ch| {
        matches!(
            ch,
            '“' | '”'
                | '「'
                | '」'
                | '『'
                | '』'
                | '（'
                | '）'
                | '我'
                | '你'
                | '自'
                | '己'
                | '谁'
                | '？'
                | '！'
        )
    }) {
        return false;
    }
    let scene = group
        .scene_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(group.name.as_str());
    let overlap = scene
        .chars()
        .filter(|ch| !ch.is_whitespace() && text.contains(*ch))
        .count();
    overlap >= 4
}

/// 群会话的第一条可见消息必须是旁白。新会话在 `create_group_chat` 里已经
/// 这样写；这里负责旧会话：
/// - 第一句是很短的纯布景句，直接把它改成旁白（不额外加重复消息）；
/// - 第一句是角色开场白，则在前面补一条场景旁白。
///
/// 返回是否修改了会话。
///
/// 只在短会话上调用：补一条要整份回写，几十万条的会话上要按分钟计。
/// 阈值取 2000，比任何“还在看开头”的会话都宽。
pub(super) const NARRATOR_BACKFILL_MAX: usize = 2000;

pub(super) fn ensure_group_narrator_opening(group: &Group, chat: &mut ChatFile) -> bool {
    if chat
        .messages
        .iter()
        .take(3)
        .any(|message| message.extra.get("narrator") == Some(&json!(true)))
    {
        return false;
    }
    let Some(opening) = group_narrator_opening(group) else {
        return false;
    };
    if let Some(index) = chat.messages.iter().position(|message| !message.is_system) {
        let first = &chat.messages[index];
        if !first.is_user && looks_like_scene_summary(&first.mes, group) {
            let text = first.mes.trim().to_string();
            let send_date = first.send_date.clone();
            let mut message = ChatMessage::assistant("旁白", text.clone());
            message.send_date = send_date;
            message.extra = json!({ "narrator": true });
            message.swipes = vec![text];
            message.swipe_id = 0;
            chat.messages[index] = message;
            return true;
        }
    }
    let mut message = ChatMessage::assistant("旁白", opening.clone());
    message.send_date = json!(current_time_ms());
    message.extra = json!({ "narrator": true });
    message.swipes = vec![opening];
    message.swipe_id = 0;
    chat.messages.insert(0, message);
    true
}

/// 旧群消息只有角色名。打开时按“角色名 → 成员 id”回填一次 speaker_id；
/// 找不到或重名时保留空值，不阻塞旧数据。
pub(crate) fn backfill_group_speakers(state: &ApiState, group: &Group, chat: &mut ChatFile) {
    let mut names = std::collections::HashMap::new();
    for member_id in &group.members {
        if let Ok(card) = state.engine.store.load_character(member_id) {
            names
                .entry(card.name.clone())
                .or_insert_with(|| member_id.clone());
        }
    }
    for message in &mut chat.messages {
        if !message.is_user
            && !message.is_system
            && message.speaker_id().is_none()
            && let Some(id) = names.get(&message.name)
        {
            message.set_speaker_id(id);
        }
    }
}
