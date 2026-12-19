//! 角色扮演表情工具：让模型只选择情绪 id，展示层再按用户风格渲染。
//!
//! 原生 function calling 在正文之外返回 `expression.pick`，不会把标签漏进
//! 流式正文；不支持工具的模型会优雅退回离线关键词推断。

use dimworld_domain::{EXPRESSION_EMOTIONS, expression_label};
use dimworld_llm::{ChatRequest, ChatToolCall, ChatToolSpec, InMessage};
use serde_json::{Value, json};

pub const EXPRESSION_TOOL_NAME: &str = "expression.pick";
const EXPRESSION_TOOL_MARKER: &str = "【表情工具】";

pub fn expression_tool_spec() -> ChatToolSpec {
    ChatToolSpec::new(
        EXPRESSION_TOOL_NAME,
        "记录本轮回复的主要情绪。只传 emotion id，不要自己写 Emoji 或颜文字；界面会按用户选择的风格展示。写正文前调用一次即可。",
        json!({
            "type": "object",
            "properties": {
                "emotion": {
                    "type": "string",
                    "enum": EXPRESSION_EMOTIONS,
                    "description": "本轮主要情绪 id"
                }
            },
            "required": ["emotion"]
        }),
    )
}

fn expression_choices() -> String {
    EXPRESSION_EMOTIONS
        .iter()
        .map(|emotion| format!("{emotion}({})", expression_label(emotion)))
        .collect::<Vec<_>>()
        .join("、")
}

/// 给角色扮演请求挂上表情工具和一段简短使用说明。
pub fn apply_expression_tool(request: &mut ChatRequest) {
    if !request
        .tools
        .iter()
        .any(|tool| tool.name == EXPRESSION_TOOL_NAME)
    {
        request.tools.push(expression_tool_spec());
    }
    let hint = format!(
        "{EXPRESSION_TOOL_MARKER}写正文前先调用一次 {EXPRESSION_TOOL_NAME} 记录本轮主要情绪（emotion 只能选：{}）。只选情绪 id，不要自己写 Emoji 或颜文字，也不要在正文里提到这个工具；如果工具不可用，直接正常写正文。",
        expression_choices()
    );
    if let Some(system) = request
        .messages
        .iter_mut()
        .find(|message| message.role == "system")
    {
        if !system.content.contains(EXPRESSION_TOOL_MARKER) {
            system.content.push_str("\n\n");
            system.content.push_str(&hint);
        }
    } else {
        request.messages.insert(0, InMessage::new("system", hint));
    }
}

/// 解析 `expression.pick` 的参数，容忍裸字符串、大小写和中文情绪名。
pub fn parse_expression_emotion(arguments: &str) -> Option<&'static str> {
    let trimmed = arguments.trim();
    if trimmed.is_empty() {
        return None;
    }
    let raw = serde_json::from_str::<Value>(trimmed)
        .ok()
        .and_then(|value| match value {
            Value::String(text) => Some(text),
            other => other
                .get("emotion")
                .and_then(Value::as_str)
                .map(str::to_string),
        })
        .unwrap_or_else(|| trimmed.trim_matches('"').to_string());
    let raw = raw.trim().to_ascii_lowercase();
    if raw.is_empty() {
        return None;
    }
    EXPRESSION_EMOTIONS
        .iter()
        .copied()
        .find(|emotion| *emotion == raw || expression_label(emotion) == raw)
}

/// 执行本轮流式回复里携带的 `expression.pick`，把工具调用与结果补回对话，
/// 让下一轮模型能继续输出正文。返回 true 表示这一轮只有工具调用、没有正文。
pub fn handle_expression_tool_calls(
    request: &mut ChatRequest,
    calls: &[ChatToolCall],
    selected: &mut Option<String>,
) -> bool {
    let Some(first) = calls.iter().find(|call| call.name == EXPRESSION_TOOL_NAME) else {
        return false;
    };
    let emotion = parse_expression_emotion(&first.arguments);
    let result = match emotion {
        Some(emotion) => {
            *selected = Some(emotion.to_string());
            format!(
                "已记录本轮情绪 {emotion}。现在直接输出角色回复正文，不要再调用任何工具，也不要提表情或情绪标签。"
            )
        }
        None => format!(
            "emotion 参数无效，只能选：{}。请直接输出角色回复正文，不要再调用工具。",
            EXPRESSION_EMOTIONS.join(", ")
        ),
    };
    let call_id = if first.id.trim().is_empty() {
        "expression_call_0".to_string()
    } else {
        first.id.clone()
    };
    let mut assistant = InMessage::new("assistant", "");
    let mut normalized = calls.to_vec();
    for call in &mut normalized {
        if call.id.trim().is_empty() {
            call.id = call_id.clone();
        }
    }
    assistant.tool_calls = normalized;
    request.messages.push(assistant);
    request.messages.push(InMessage::tool_result(
        call_id,
        first.name.clone(),
        json!({ "ok": emotion.is_some(), "emotion": emotion, "message": result }).to_string(),
    ));
    true
}

/// 清洗模型把表情工具写成正文标签的伪调用，例如
/// `<expression_pick>neutral</expression_pick>`。返回清理后的正文和标签里
/// 携带的情绪；支持属性写法 `<expression_pick emotion="smile">`。
pub fn strip_pseudo_expression_tags(text: &str) -> (String, Option<&'static str>) {
    if !text.to_ascii_lowercase().contains("<expression") {
        return (text.to_string(), None);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut emotion: Option<&'static str> = None;
    loop {
        let lower = rest.to_ascii_lowercase();
        let Some(start) = lower.find("<expression") else {
            out.push_str(rest);
            break;
        };
        let after = &rest[start..];
        let Some(open_end) = after.find('>') else {
            out.push_str(rest);
            break;
        };
        let open_tag = &after[..=open_end];
        let open_lower = open_tag.to_ascii_lowercase();
        let head_end = open_lower
            .find(|ch: char| ch.is_whitespace() || ch == '>')
            .unwrap_or(open_lower.len());
        let tag_name = &open_lower[..head_end];
        let is_tool_tag = tag_name == "<expression"
            || tag_name.starts_with("<expression_")
            || tag_name.starts_with("<expression.")
            || tag_name.starts_with("<expression-");
        if !is_tool_tag {
            let keep_to = start + open_end + 1;
            out.push_str(&rest[..keep_to]);
            rest = &rest[keep_to..];
            continue;
        }
        out.push_str(&rest[..start]);
        let body = &after[open_end + 1..];
        let body_lower = body.to_ascii_lowercase();
        let (inner, next) = if let Some(close_pos) = body_lower.find("</expression") {
            let close_tail = &body[close_pos..];
            let skip = close_tail
                .find('>')
                .map(|index| index + 1)
                .unwrap_or(close_tail.len());
            (&body[..close_pos], &close_tail[skip..])
        } else {
            ("", body)
        };
        if emotion.is_none() {
            let candidate = inner.trim();
            emotion = parse_expression_emotion(candidate)
                .or_else(|| emotion_from_tag_attributes(open_tag));
        }
        rest = next;
    }
    (out.trim().to_string(), emotion)
}

fn emotion_from_tag_attributes(tag: &str) -> Option<&'static str> {
    let lower = tag.to_ascii_lowercase();
    let key = lower.find("emotion")?;
    let after_key = &tag[key + "emotion".len()..];
    let eq = after_key.find('=')?;
    let value_part = after_key[eq + 1..].trim_start();
    let quote = value_part.chars().next()?;
    let value = if quote == '"' || quote == '\'' {
        let tail = &value_part[quote.len_utf8()..];
        let end = tail.find(quote)?;
        &tail[..end]
    } else {
        let end = value_part
            .find(|ch: char| ch.is_whitespace() || ch == '>' || ch == '/')
            .unwrap_or(value_part.len());
        &value_part[..end]
    };
    parse_expression_emotion(value)
}

/// 把流式返回的工具调用片段按 index 合并成完整调用。
pub fn merge_tool_call(list: &mut Vec<ChatToolCall>, delta: ChatToolCall) {
    if let Some(existing) = list.iter_mut().find(|call| call.index == delta.index) {
        if !delta.id.is_empty() {
            existing.id = delta.id;
        }
        if !delta.name.is_empty() {
            existing.name = delta.name;
        }
        existing.arguments.push_str(&delta.arguments);
    } else {
        list.push(delta);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_expression_arguments_variants() {
        assert_eq!(
            parse_expression_emotion(r#"{"emotion":"smile"}"#),
            Some("smile")
        );
        assert_eq!(
            parse_expression_emotion(r#"{"emotion":"害羞"}"#),
            Some("shy")
        );
        assert_eq!(parse_expression_emotion("EXCITED"), Some("excited"));
        assert_eq!(parse_expression_emotion(""), None);
        assert_eq!(parse_expression_emotion(r#"{"emotion":"nope"}"#), None);
    }

    #[test]
    fn strips_pseudo_expression_tags_from_body() {
        let (text, emotion) = strip_pseudo_expression_tags(
            "<expression_pick>neutral</expression_pick>\n\n（侧身挤过）",
        );
        assert_eq!(text, "（侧身挤过）");
        assert_eq!(emotion, Some("neutral"));

        let (text, emotion) = strip_pseudo_expression_tags(
            "先看看<expression_pick emotion=\"smile\">。</expression_pick>嗯",
        );
        assert_eq!(text, "先看看 嗯".replace(' ', ""));
        assert_eq!(emotion, Some("smile"));

        // 普通正文不受影响。
        let (text, emotion) = strip_pseudo_expression_tags("普通的一行正文");
        assert_eq!(text, "普通的一行正文");
        assert_eq!(emotion, None);
    }

    #[test]
    fn merges_streamed_tool_call_fragments() {
        let mut calls = Vec::new();
        merge_tool_call(
            &mut calls,
            ChatToolCall {
                index: 0,
                id: "call_1".into(),
                name: EXPRESSION_TOOL_NAME.into(),
                arguments: "{\"emotion\":".into(),
            },
        );
        merge_tool_call(
            &mut calls,
            ChatToolCall {
                index: 0,
                id: String::new(),
                name: String::new(),
                arguments: "\"smile\"}".into(),
            },
        );
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].arguments, r#"{"emotion":"smile"}"#);
        assert_eq!(parse_expression_emotion(&calls[0].arguments), Some("smile"));
    }

    #[test]
    fn apply_expression_tool_adds_schema_and_prompt_once() {
        let mut request = ChatRequest {
            messages: vec![InMessage::new("system", "角色设定")],
            ..Default::default()
        };
        apply_expression_tool(&mut request);
        apply_expression_tool(&mut request);
        assert_eq!(
            request
                .tools
                .iter()
                .filter(|tool| tool.name == EXPRESSION_TOOL_NAME)
                .count(),
            1
        );
        assert_eq!(
            request
                .messages
                .iter()
                .filter(|message| message.content.contains(EXPRESSION_TOOL_MARKER))
                .count(),
            1
        );
        assert!(
            request.tools[0].parameters["properties"]["emotion"]["enum"]
                .as_array()
                .is_some_and(|items| items.len() == EXPRESSION_EMOTIONS.len())
        );
    }

    #[test]
    fn tool_call_round_appends_call_and_result() {
        let mut request = ChatRequest::default();
        let mut selected = None;
        let calls = vec![ChatToolCall {
            index: 0,
            id: "call_1".into(),
            name: EXPRESSION_TOOL_NAME.into(),
            arguments: r#"{"emotion":"touched"}"#.into(),
        }];
        assert!(handle_expression_tool_calls(
            &mut request,
            &calls,
            &mut selected
        ));
        assert_eq!(selected.as_deref(), Some("touched"));
        assert_eq!(request.messages.len(), 2);
        assert_eq!(request.messages[0].role, "assistant");
        assert_eq!(request.messages[0].tool_calls.len(), 1);
        assert_eq!(request.messages[1].role, "tool");
        assert_eq!(request.messages[1].tool_call_id.as_deref(), Some("call_1"));
    }
}
