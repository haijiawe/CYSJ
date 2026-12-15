// 从 lib.rs 拆出：各家请求体构造。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

// ---------------------------------------------------------------------------
// 请求体
// ---------------------------------------------------------------------------

pub(crate) fn openai_messages(messages: &[InMessage]) -> Vec<Value> {
    messages
        .iter()
        .map(|message| {
            if !message.tool_calls.is_empty() {
                let calls: Vec<Value> = message
                    .tool_calls
                    .iter()
                    .map(|call| {
                        json!({
                            "id": call.id,
                            "type": "function",
                            "function": {
                                "name": call.name,
                                "arguments": call.arguments,
                            }
                        })
                    })
                    .collect();
                return json!({
                    "role": "assistant",
                    "content": if message.content.is_empty() {
                        Value::Null
                    } else {
                        json!(message.content)
                    },
                    "tool_calls": calls,
                });
            }
            if let Some(call_id) = &message.tool_call_id {
                return json!({
                    "role": "tool",
                    "tool_call_id": call_id,
                    "content": message.content,
                });
            }
            let mut value = json!({"role": message.role, "content": message.content});
            if let Some(name) = &message.name {
                value["name"] = json!(name);
            }
            value
        })
        .collect()
}

/// OpenAI 兼容协议只有带上 `stream_options.include_usage` 才会在流末尾补一帧
/// `usage`。不带这帧时 token 记账只能靠估算，校准也永远拿不到样本。
pub(crate) fn build_request_body(request: &ChatRequest) -> Value {
    build_chat_body(request, true)
}

pub(crate) fn build_request_body_without_usage(request: &ChatRequest) -> Value {
    build_chat_body(request, false)
}

/// 老版本 OpenAI 兼容实现会把 `stream_options` 当未知字段直接 400。
pub(crate) fn rejects_stream_options(status: u16, body: &str) -> bool {
    matches!(status, 400 | 422) && body.contains("stream_options")
}

pub(crate) fn build_chat_body(request: &ChatRequest, include_usage: bool) -> Value {
    let mut body = json!({
        "model": request.model,
        "messages": openai_messages(&request.messages),
        "stream": true,
        "temperature": request.temperature,
        "top_p": request.top_p,
        "frequency_penalty": request.frequency_penalty,
        "presence_penalty": request.presence_penalty,
    });
    if include_usage {
        body["stream_options"] = json!({"include_usage": true});
    }
    if let Some(max) = request.max_tokens {
        body["max_tokens"] = json!(max);
    }
    if !request.tools.is_empty() {
        body["tools"] = json!(
            request
                .tools
                .iter()
                .map(|tool| json!({
                    "type": "function",
                    "function": {
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.parameters,
                    }
                }))
                .collect::<Vec<_>>()
        );
        body["tool_choice"] = json!("auto");
    }
    if let Some(top_k) = request.top_k {
        body["top_k"] = json!(top_k);
    }
    if request.min_p > 0.0 {
        body["min_p"] = json!(request.min_p);
    }
    if (request.repetition_penalty - 1.0).abs() > f32::EPSILON {
        body["repetition_penalty"] = json!(request.repetition_penalty);
    }
    if request.dynatemp_range > 0.0 {
        body["dynatemp_range"] = json!(request.dynatemp_range);
        body["dynatemp_exponent"] = json!(request.dynatemp_exponent);
    }
    if !request.logit_bias.is_empty() {
        body["logit_bias"] = json!(request.logit_bias);
    }
    if let Some(effort) = &request.reasoning_effort {
        body["reasoning_effort"] = json!(effort);
    }
    if !request.stop.is_empty() {
        body["stop"] = json!(request.stop);
    }
    body
}

pub(crate) fn flatten_prompt(messages: &[InMessage]) -> String {
    let mut out = String::new();
    for message in messages {
        let role = match message.role.as_str() {
            "system" => "System",
            "assistant" => "Assistant",
            _ => "User",
        };
        if !out.is_empty() {
            out.push('\n');
        }
        if let Some(name) = &message.name {
            out.push_str(&format!("{role} ({name}): {}", message.content));
        } else {
            out.push_str(&format!("{role}: {}", message.content));
        }
    }
    out.push_str("\nAssistant:");
    out
}

pub(crate) fn build_text_completion_body(request: &ChatRequest) -> Value {
    build_text_body(request, true)
}

pub(crate) fn build_text_completion_body_without_usage(request: &ChatRequest) -> Value {
    build_text_body(request, false)
}

pub(crate) fn build_text_body(request: &ChatRequest, include_usage: bool) -> Value {
    let mut body = json!({
        "model": request.model,
        "prompt": flatten_prompt(&request.messages),
        "stream": true,
        "temperature": request.temperature,
        "top_p": request.top_p,
        "frequency_penalty": request.frequency_penalty,
        "presence_penalty": request.presence_penalty,
    });
    if include_usage {
        body["stream_options"] = json!({"include_usage": true});
    }
    if let Some(max) = request.max_tokens {
        body["max_tokens"] = json!(max);
    }
    if let Some(top_k) = request.top_k {
        body["top_k"] = json!(top_k);
    }
    if request.min_p > 0.0 {
        body["min_p"] = json!(request.min_p);
    }
    if (request.repetition_penalty - 1.0).abs() > f32::EPSILON {
        body["repetition_penalty"] = json!(request.repetition_penalty);
    }
    if !request.logit_bias.is_empty() {
        body["logit_bias"] = json!(request.logit_bias);
    }
    if !request.stop.is_empty() {
        body["stop"] = json!(request.stop);
    }
    body
}

pub(crate) fn tool_input_json(arguments: &str) -> Value {
    serde_json::from_str(arguments).unwrap_or_else(|_| json!({"_raw": arguments}))
}

pub(crate) fn build_anthropic_body(request: &ChatRequest) -> Value {
    let system: String = request
        .messages
        .iter()
        .filter(|m| m.role == "system")
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let messages: Vec<Value> = request
        .messages
        .iter()
        .filter(|m| m.role != "system")
        .map(|m| {
            if !m.tool_calls.is_empty() {
                let mut blocks = Vec::new();
                if !m.content.trim().is_empty() {
                    blocks.push(json!({"type": "text", "text": m.content}));
                }
                for call in &m.tool_calls {
                    blocks.push(json!({
                        "type": "tool_use",
                        "id": call.id,
                        "name": call.name,
                        "input": tool_input_json(&call.arguments),
                    }));
                }
                return json!({"role": "assistant", "content": blocks});
            }
            if let Some(call_id) = &m.tool_call_id {
                return json!({
                    "role": "user",
                    "content": [{
                        "type": "tool_result",
                        "tool_use_id": call_id,
                        "content": m.content,
                    }],
                });
            }
            let role = if m.role == "assistant" {
                "assistant"
            } else {
                "user"
            };
            let content = match &m.name {
                Some(name) if !name.trim().is_empty() => {
                    format!("{name}: {}", m.content)
                }
                _ => m.content.clone(),
            };
            json!({"role": role, "content": content})
        })
        .collect();
    let mut body = json!({
        "model": request.model,
        "messages": messages,
        "max_tokens": request.max_tokens.unwrap_or(1024),
        "stream": true,
        "temperature": request.temperature,
        "top_p": request.top_p,
    });
    if !system.trim().is_empty() {
        body["system"] = json!(system);
    }
    if !request.tools.is_empty() {
        body["tools"] = json!(
            request
                .tools
                .iter()
                .map(|tool| json!({
                    "name": tool.name,
                    "description": tool.description,
                    "input_schema": tool.parameters,
                }))
                .collect::<Vec<_>>()
        );
        body["tool_choice"] = json!({"type": "auto"});
    }
    if let Some(top_k) = request.top_k {
        body["top_k"] = json!(top_k);
    }
    if !request.stop.is_empty() {
        body["stop_sequences"] = json!(request.stop);
    }
    body
}

pub(crate) fn build_gemini_body(request: &ChatRequest) -> Value {
    let system: String = request
        .messages
        .iter()
        .filter(|m| m.role == "system")
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut contents: Vec<Value> = Vec::new();
    let mut last_role = "";
    for message in request.messages.iter().filter(|m| m.role != "system") {
        if !message.tool_calls.is_empty() {
            let parts: Vec<Value> = message
                .tool_calls
                .iter()
                .map(|call| {
                    json!({
                        "functionCall": {
                            "name": call.name,
                            "args": tool_input_json(&call.arguments),
                        }
                    })
                })
                .collect();
            contents.push(json!({"role": "model", "parts": parts}));
            last_role = "model";
            continue;
        }
        if message.tool_call_id.is_some() {
            let name = message.name.as_deref().unwrap_or("tool");
            let response = serde_json::from_str::<Value>(&message.content)
                .unwrap_or_else(|_| json!({"result": message.content}));
            contents.push(json!({
                "role": "user",
                "parts": [{
                    "functionResponse": {
                        "name": name,
                        "response": response,
                    }
                }],
            }));
            last_role = "user";
            continue;
        }
        let role = if message.role == "assistant" {
            "model"
        } else {
            "user"
        };
        let text = match &message.name {
            Some(name) if !name.trim().is_empty() => format!("{name}: {}", message.content),
            _ => message.content.clone(),
        };
        if role == last_role
            && let Some(parts) = contents
                .last_mut()
                .and_then(|c| c.get_mut("parts"))
                .and_then(Value::as_array_mut)
        {
            parts.push(json!({"text": text}));
            continue;
        }
        contents.push(json!({"role": role, "parts": [{"text": text}]}));
        last_role = role;
    }
    let mut body = json!({
        "contents": contents,
        "generationConfig": {
            "temperature": request.temperature,
            "topP": request.top_p,
            "maxOutputTokens": request.max_tokens.unwrap_or(1024),
        },
    });
    if !system.trim().is_empty() {
        body["systemInstruction"] = json!({"parts": [{"text": system}]});
    }
    if !request.tools.is_empty() {
        body["tools"] = json!([{
            "functionDeclarations": request
                .tools
                .iter()
                .map(|tool| json!({
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": tool.parameters,
                }))
                .collect::<Vec<_>>()
        }]);
        body["toolConfig"] = json!({"functionCallingConfig": {"mode": "AUTO"}});
    }
    if let Some(top_k) = request.top_k {
        body["generationConfig"]["topK"] = json!(top_k);
    }
    if !request.stop.is_empty() {
        body["generationConfig"]["stopSequences"] = json!(request.stop);
    }
    body
}
