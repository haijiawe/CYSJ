//! `director/model`：从 `chat/director.rs` 切出来的子模块。

use super::*;
use dimworld_llm::{ChatRequest, InMessage};

pub(crate) async fn ask_model(
    api: &ApiState,
    messages: Vec<InMessage>,
    max_tokens: u32,
    timeout: std::time::Duration,
) -> Result<(String, Option<dimworld_llm::ChatUsage>), String> {
    // 导演是推进场景的后台调用：模型设置里有独立「导演」工作区时优先使用，
    // 没单独配置时保持旧行为（沿用本场演员低延迟模型与不推理档位）。
    let profile =
        crate::agent::resolve_agent_role_profile(api, Some("director")).unwrap_or_default();
    let model = profile
        .model
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(crate::ensemble::actor_model);
    let reasoning_effort = Some(
        profile
            .reasoning_effort
            .clone()
            .unwrap_or_else(|| "none".to_string()),
    );
    let request = ChatRequest {
        model,
        messages,
        temperature: 0.65,
        top_p: 0.95,
        max_tokens: Some(max_tokens),
        frequency_penalty: 0.0,
        presence_penalty: 0.0,
        top_k: None,
        min_p: 0.0,
        repetition_penalty: 1.0,
        dynatemp_range: 0.0,
        dynatemp_exponent: 1.0,
        logit_bias: Default::default(),
        reasoning_effort,
        stop: vec![],
        tools: vec![],
    };
    let model = Arc::clone(&api.engine.model);
    let result = tokio::time::timeout(timeout, async move {
        let mut stream = model
            .stream_chat(request)
            .await
            .map_err(|err| err.to_string())?;
        let mut out = String::new();
        let mut reasoning = String::new();
        let mut usage = None;
        while let Some(item) = stream.next().await {
            match item {
                Ok(ChatDelta::Content(text)) => out.push_str(&text),
                Ok(ChatDelta::Reasoning(text)) => reasoning.push_str(&text),
                Ok(ChatDelta::Usage(value)) => usage = Some(value),
                Ok(ChatDelta::ToolCall(_)) => {}
                Err(err) => return Err(err.to_string()),
            }
        }
        // 有的本地推理模型把整段判断都放进 reasoning，正文为空。导演只需要
        // 一个 JSON，正文为空时把 reasoning 交给上层解析，能救回一部分回合。
        if out.trim().is_empty() {
            out = reasoning;
        }
        Ok((out, usage))
    })
    .await;
    match result {
        Ok(result) => result,
        Err(_) => Err(format!("导演请求超时（{}s）", timeout.as_secs())),
    }
}

pub(crate) fn parse_json(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if let Ok(value) = serde_json::from_str(trimmed) {
        return Some(value);
    }
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end <= start {
        return None;
    }
    let candidate = &trimmed[start..=end];
    if let Ok(value) = serde_json::from_str(candidate) {
        return Some(value);
    }
    // 模型常在 reason 字符串里直接换行，严格 JSON 会拒绝；只修字符串内的
    // 裸控制字符，不碰结构，避免把合法转义改坏。
    serde_json::from_str(&escape_raw_json_controls(candidate)).ok()
}

pub(crate) fn escape_raw_json_controls(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_string = false;
    let mut escaped = false;
    for ch in input.chars() {
        if in_string {
            if escaped {
                out.push(ch);
                escaped = false;
            } else {
                match ch {
                    '\\' => {
                        out.push(ch);
                        escaped = true;
                    }
                    '"' => {
                        out.push(ch);
                        in_string = false;
                    }
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
                    _ => out.push(ch),
                }
            }
        } else {
            out.push(ch);
            if ch == '"' {
                in_string = true;
            }
        }
    }
    out
}

pub(crate) fn load_state(chat: &ChatFile) -> DirectorState {
    chat.header
        .pointer(&format!("/chat_metadata/{DIRECTOR_STATE_KEY}"))
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default()
}

pub(crate) fn chat_metadata(chat: &mut ChatFile) -> &mut serde_json::Map<String, Value> {
    if !chat.header.is_object() {
        chat.header = json!({ "chat_metadata": {} });
    }
    let header = chat.header.as_object_mut().expect("header 已确保为对象");
    let metadata = header.entry("chat_metadata").or_insert_with(|| json!({}));
    if !metadata.is_object() {
        *metadata = json!({});
    }
    metadata
        .as_object_mut()
        .expect("chat_metadata 已确保为对象")
}

pub(crate) fn save_state(chat: &mut ChatFile, state: &DirectorState) {
    chat_metadata(chat).insert(
        DIRECTOR_STATE_KEY.into(),
        serde_json::to_value(state).unwrap_or_else(|_| json!({})),
    );
}
