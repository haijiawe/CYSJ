// 从 lib.rs 拆出：示例对话解析与 instruct 序列。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

/// `mes_example` 解析：按 `<START>` 分块，按 `名字:` 前缀切片。
///
/// 在 chat completion 里把示例做成 `role=system`、`name=example_user/
/// example_assistant` 的消息，前面再放一条 `[Example Chat]`。这样模型能学到
/// 角色的说话方式，但不会把示例里的情节当成当前聊天已经发生的事。
pub(crate) fn parse_examples(
    raw: &str,
    char_name: &str,
    user_name: &str,
    marker: &str,
) -> Vec<PromptMessage> {
    let marker = if marker.trim().is_empty() {
        "[Example Chat]"
    } else {
        marker.trim()
    };
    let mut out: Vec<PromptMessage> = Vec::new();
    let user_prefixes = [format!("{}:", user_name), "{{user}}:".to_string()];
    let char_prefixes = [format!("{}:", char_name), "{{char}}:".to_string()];

    for block in raw.split("<START>") {
        let mut block_messages: Vec<PromptMessage> = Vec::new();
        // 每个块的第一行是标题/占位（如 `{Example Dialogue:}`）或空行，跳过。
        let mut lines = block.lines();
        lines.next();
        for line in lines {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = user_prefixes
                .iter()
                .find_map(|prefix| line.strip_prefix(prefix))
            {
                block_messages.push(PromptMessage::named("system", "example_user", rest.trim()));
            } else if let Some(rest) = char_prefixes
                .iter()
                .find_map(|prefix| line.strip_prefix(prefix))
            {
                block_messages.push(PromptMessage::named(
                    "system",
                    "example_assistant",
                    rest.trim(),
                ));
            } else if let Some(last) = block_messages.last_mut() {
                last.content.push('\n');
                last.content.push_str(line);
            }
        }

        if !block_messages.is_empty() {
            out.push(PromptMessage::new("system", marker));
            out.extend(block_messages);
        }
    }
    out
}

pub(crate) fn parse_examples_with_separator(
    raw: &str,
    char_name: &str,
    user_name: &str,
    separator: &str,
    marker: &str,
) -> Vec<PromptMessage> {
    let marker = if marker.trim().is_empty() {
        "[Example Chat]"
    } else {
        marker.trim()
    };
    let base = parse_examples(raw, char_name, user_name, marker);
    if separator.trim().is_empty() || base.is_empty() {
        return base;
    }
    // 每段示例以标记开头；在它之前插入 example_separator。
    let mut out = Vec::new();
    let mut first = true;
    let mut pending: Vec<PromptMessage> = Vec::new();
    for message in base {
        if message.content == marker && !pending.is_empty() {
            if !first {
                out.push(PromptMessage::new("system", separator.trim_end()));
            }
            out.append(&mut pending);
            first = false;
        }
        pending.push(message);
    }
    if !pending.is_empty() {
        if !first {
            out.push(PromptMessage::new("system", separator.trim_end()));
        }
        out.append(&mut pending);
    }
    out
}

pub(crate) fn role_name(role: i64) -> &'static str {
    match role {
        1 => "user",
        2 => "assistant",
        _ => "system",
    }
}

pub(crate) fn apply_story_instruct(content: &str, instruct: &InstructSettings) -> String {
    if !instruct.enabled {
        return content.to_string();
    }
    apply_instruct_sequence(
        content,
        &instruct.story_string_prefix,
        &instruct.story_string_suffix,
        instruct.wrap,
    )
}

pub(crate) fn apply_instruct_sequence(
    content: &str,
    prefix: &str,
    suffix: &str,
    wrap: bool,
) -> String {
    let mut out = String::new();
    out.push_str(prefix);
    if wrap && !prefix.is_empty() && !prefix.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(content);
    if wrap && !suffix.is_empty() && !suffix.starts_with('\n') {
        out.push('\n');
    }
    out.push_str(suffix);
    out
}

pub(crate) fn is_story_context_template(story: &str) -> bool {
    [
        "{{description}}",
        "{{personality}}",
        "{{scenario}}",
        "{{persona}}",
        "{{system}}",
        "{{charPrompt}}",
        "{{wiBefore}}",
        "{{wiAfter}}",
        "{{anchorBefore}}",
        "{{anchorAfter}}",
        "{{#if",
    ]
    .iter()
    .any(|marker| story.contains(marker))
}
