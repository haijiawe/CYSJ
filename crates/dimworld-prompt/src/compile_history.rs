//! 历史深度填充与开场标记

use super::*;

/// 历史从最新往前填，填不下就停：保留最近连续的一段，不跳过某条去拿更旧的。
/// 填完再插 `chat_start`、depth 消息、开场标记，最后压成 ChatHistory 区块。
pub(crate) fn fill_history(
    input: &PromptInput<'_>,
    env: &CompileEnv<'_, '_>,
    sections: &mut Vec<(PromptSection, Vec<PromptMessage>)>,
    plan: HistoryInput<'_>,
) -> (usize, usize) {
    if !plan.include_history {
        return (0, 0);
    }
    let is_group =
        !input.settings.group_name.trim().is_empty() || !input.settings.group_members.is_empty();
    let mut history: Vec<PromptMessage> = Vec::new();
    let mut history_tokens = 0usize;
    let mut dropped = 0usize;
    for (index, msg) in input.chat.iter().rev().enumerate() {
        if msg.is_hidden() {
            continue;
        }
        let text = msg.active_text();
        if text.trim().is_empty() {
            continue;
        }
        let content = env.text(text);
        let reply_to = msg
            .extra
            .get("dimworld_reply_to")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|target| !target.is_empty());
        let content = match reply_to {
            Some(target) => format!("{content}（回{target}）"),
            None => content,
        };
        let name = if msg.name.trim().is_empty() {
            if msg.is_user {
                input.persona_name
            } else {
                input.character.name.as_str()
            }
        } else {
            msg.name.as_str()
        };
        let role = if msg.is_system {
            "system"
        } else if msg.is_user {
            "user"
        } else {
            "assistant"
        };
        let content = if let Some(template) = plan.context_template {
            wrap_context_template(template, name, role, &content)
        } else {
            content
        };
        let is_other_group_speaker = is_group
            && role == "assistant"
            && !name.trim().is_empty()
            && name != input.character.name;
        let content = if is_other_group_speaker {
            // 每个演员只把自己的历史当成 assistant；其他演员的发言作为
            // user 提供，并保留名字标记。这样不会把所有历史都喂成
            // “一个 assistant 写完整场戏”的格式。
            format!("[{}] {content}", name.trim())
        } else {
            content
        };
        let cost = env.tokens(&content);
        if history_tokens + cost > plan.budget {
            dropped += input.chat.len().saturating_sub(index);
            break;
        }
        history_tokens += cost;
        if is_other_group_speaker {
            history.push(PromptMessage::new("user", content));
        } else if is_group && role == "assistant" && !name.trim().is_empty() {
            history.push(PromptMessage::named(role, name, content));
        } else {
            history.push(PromptMessage::new(role, content));
        }
    }
    history.reverse();

    // `chat_start` 位于示例之后、历史之前。
    let chat_start = env.text(&input.preset.chat_start);
    if !chat_start.trim().is_empty() {
        history.insert(0, PromptMessage::new("system", chat_start.trim_end()));
    }

    // depth 越大越靠前；从大到小插，避免一次插入把另一个 depth 的位置挤偏。
    let mut depth_messages = plan.depth_messages;
    depth_messages.sort_by_key(|(depth, _)| std::cmp::Reverse(*depth));
    for (depth, message) in depth_messages {
        let insert_at = history.len().saturating_sub(depth);
        history.insert(insert_at, message);
    }

    if let Some(marker) = plan.new_chat_marker {
        history.insert(0, marker);
    }
    push_section(sections, PromptSection::ChatHistory, history);
    (history_tokens, dropped)
}
