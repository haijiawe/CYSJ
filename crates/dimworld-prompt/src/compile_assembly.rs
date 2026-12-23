//! 消息拼装、Instruct 包装与示例裁剪

use super::*;

/// 按会话顺序拼装；未出现在顺序里的区块等于关闭。
pub(crate) fn assemble_messages(
    order: &[PromptSection],
    mut sections: Vec<(PromptSection, Vec<PromptMessage>)>,
    pre_messages: Vec<PromptMessage>,
) -> Vec<PromptMessage> {
    let mut messages = pre_messages;
    for section in order {
        if let Some(index) = sections.iter().position(|(s, _)| s == section) {
            let (_, block) = sections.remove(index);
            messages.extend(block);
        }
    }
    messages
}

/// Instruct 包装不改变角色，只给正文加前后缀；前缀里的宏也会展开。
pub(crate) fn apply_instruct(
    messages: &mut [PromptMessage],
    env: &CompileEnv<'_, '_>,
    instruct: &InstructSettings,
) {
    for message in messages {
        let (prefix, suffix) = if message.role == "system" && instruct.system_same_as_user {
            (&instruct.user_prefix, &instruct.user_suffix)
        } else {
            match message.role.as_str() {
                "system" => (&instruct.system_prefix, &instruct.system_suffix),
                "user" => (&instruct.user_prefix, &instruct.user_suffix),
                _ => (&instruct.assistant_prefix, &instruct.assistant_suffix),
            }
        };
        if !prefix.is_empty() || !suffix.is_empty() {
            message.content = apply_instruct_sequence(
                &message.content,
                &env.text(prefix),
                &env.text(suffix),
                instruct.wrap,
            );
        }
    }
}

/// 示例对话按预算整块裁剪：从第一段开始保留能装下的 `<START>` 块，后面的整块
/// 丢弃。返回 (保留的消息, 丢弃的块数)。`[Example Chat]` 是块标记；`example_separator`
/// 归到下一块，避免裁掉块后留下孤立的间隔符。
pub(crate) fn trim_examples_to_budget(
    messages: Vec<PromptMessage>,
    cap: usize,
    separator: &str,
    marker: &str,
    tokens: impl Fn(&str) -> usize,
) -> (Vec<PromptMessage>, usize) {
    if messages.is_empty() {
        return (messages, 0);
    }
    let marker = if marker.trim().is_empty() {
        "[Example Chat]"
    } else {
        marker.trim()
    };
    let sep = separator.trim_end();
    let mut blocks: Vec<Vec<PromptMessage>> = Vec::new();
    for message in messages {
        let marker_message = message.content == marker;
        let separator_message = !sep.is_empty() && message.content == sep;
        let current_complete = blocks
            .last()
            .is_some_and(|block| block.iter().any(|item| item.content == marker));
        if (marker_message || separator_message) && current_complete {
            blocks.push(Vec::new());
        }
        if blocks.is_empty() {
            blocks.push(Vec::new());
        }
        if let Some(block) = blocks.last_mut() {
            block.push(message);
        }
    }
    let total_blocks = blocks.len();
    let mut kept_messages = Vec::new();
    let mut kept_blocks = 0usize;
    let mut spent = 0usize;
    for block in blocks {
        let cost: usize = block.iter().map(|message| tokens(&message.content)).sum();
        if spent.saturating_add(cost) > cap {
            break;
        }
        spent += cost;
        kept_blocks += 1;
        kept_messages.extend(block);
    }
    (kept_messages, total_blocks.saturating_sub(kept_blocks))
}
