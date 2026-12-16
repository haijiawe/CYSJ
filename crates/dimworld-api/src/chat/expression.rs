//! 角色扮演表情工具：让模型只选择情绪 id，展示层再按用户风格渲染。
//!
//! 原生 function calling 在正文之外返回 `expression.pick`，不会把标签漏进
//! 流式正文；不支持工具的模型会优雅退回离线关键词推断。

use dimworld_domain::{EXPRESSION_EMOTIONS, expression_label};
use dimworld_llm::{ChatRequest, ChatToolCall, ChatToolSpec, InMessage};
use serde_json::{Value, json};

pub(crate) const EXPRESSION_TOOL_NAME: &str = "expression.pick";
const EXPRESSION_TOOL_MARKER: &str = "【表情工具】";

pub(crate) fn expression_tool_spec() -> ChatToolSpec {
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
pub(crate) fn apply_expression_tool(request: &mut ChatRequest) {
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
pub(crate) fn parse_expression_emotion(arguments: &str) -> Option<&'static str> {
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
pub(crate) fn handle_expression_tool_calls(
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

/// 把流式返回的工具调用片段按 index 合并成完整调用。
pub(crate) fn merge_tool_call(list: &mut Vec<ChatToolCall>, delta: ChatToolCall) {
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
