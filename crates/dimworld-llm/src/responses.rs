// 从 lib.rs 拆出：响应校验与 SSE 解析。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

// ---------------------------------------------------------------------------
// 响应与 SSE
// ---------------------------------------------------------------------------

pub(crate) async fn ensure_success(response: reqwest::Response) -> Result<ChatStream, LlmError> {
    ensure_success_with(response, parse_openai_sse).await
}

pub(crate) async fn ensure_success_with(
    response: reqwest::Response,
    parser: fn(&str) -> SseBlock,
) -> Result<ChatStream, LlmError> {
    let status = response.status();
    if !status.is_success() {
        let text = response.text().await.unwrap_or_default();
        return Err(LlmError::Upstream(status.as_u16(), truncate(&text, 400)));
    }
    Ok(sse_stream(response, parser))
}

pub(crate) fn sse_stream(response: reqwest::Response, parse: fn(&str) -> SseBlock) -> ChatStream {
    type ByteStream = BoxStream<'static, Result<Bytes, reqwest::Error>>;
    let bytes: ByteStream = response.bytes_stream().boxed();

    let stream = stream::unfold(
        (bytes, Vec::<u8>::new(), false, Vec::<ChatDelta>::new()),
        move |(mut bytes, mut buffer, mut finished, mut pending)| async move {
            loop {
                if !pending.is_empty() {
                    return Some((Ok(pending.remove(0)), (bytes, buffer, finished, pending)));
                }
                if let Some(idx) = find_subsequence(&buffer, b"\n\n") {
                    let block: Vec<u8> = buffer.drain(..idx + 2).collect();
                    match parse(&String::from_utf8_lossy(&block)) {
                        SseBlock::Delta {
                            content,
                            reasoning,
                            tool_calls,
                        } => {
                            if let Some(text) = reasoning {
                                pending.push(ChatDelta::Reasoning(text));
                            }
                            if let Some(text) = content {
                                pending.push(ChatDelta::Content(text));
                            }
                            pending.extend(tool_calls.into_iter().map(ChatDelta::ToolCall));
                            if !pending.is_empty() {
                                return Some((
                                    Ok(pending.remove(0)),
                                    (bytes, buffer, finished, pending),
                                ));
                            }
                            continue;
                        }
                        SseBlock::Usage(usage) => {
                            return Some((
                                Ok(ChatDelta::Usage(usage)),
                                (bytes, buffer, finished, pending),
                            ));
                        }
                        SseBlock::Done => finished = true,
                        SseBlock::Ignore => continue,
                        SseBlock::Error(err) => {
                            return Some((Err(err), (bytes, buffer, true, pending)));
                        }
                    }
                    if finished {
                        return None;
                    }
                    continue;
                }

                if finished {
                    return None;
                }

                match bytes.next().await {
                    Some(Ok(chunk)) => buffer.extend_from_slice(&chunk),
                    Some(Err(err)) => {
                        return Some((
                            Err(LlmError::Stream(err.to_string())),
                            (bytes, buffer, true, pending),
                        ));
                    }
                    None => {
                        if buffer.iter().all(|b| b.is_ascii_whitespace()) {
                            return None;
                        }
                        return Some((
                            Err(LlmError::Protocol("流在收到完整事件前结束".into())),
                            (bytes, buffer, true, pending),
                        ));
                    }
                }
            }
        },
    );
    ChatStream::new(stream)
}

pub(crate) enum SseBlock {
    Delta {
        content: Option<String>,
        reasoning: Option<String>,
        tool_calls: Vec<ChatToolCall>,
    },
    /// 只有用量、没有正文的收尾帧。OpenAI 兼容端点（`stream_options.
    /// include_usage`）和 DeepSeek 都在 `[DONE]` 前单独发一帧
    /// `{"choices":[],"usage":{...}}`；此前这里被当成空块丢掉，导致
    /// `reply.usage` 永远是 None，记账只能用估算值。
    Usage(ChatUsage),
    Done,
    Ignore,
    Error(LlmError),
}

/// 从 OpenAI 兼容的帧里抽 `usage`。DeepSeek 直接给 `cached_tokens`，
/// OpenAI 套一层 `prompt_tokens_details`，两种都认。
pub(crate) fn parse_openai_usage(value: &Value) -> Option<ChatUsage> {
    let usage = value.get("usage")?;
    let prompt_tokens = usage.get("prompt_tokens").and_then(Value::as_u64)?;
    let completion_tokens = usage
        .get("completion_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cached_tokens = usage
        .get("prompt_tokens_details")
        .and_then(|details| details.get("cached_tokens"))
        .and_then(Value::as_u64)
        .or_else(|| usage.get("cached_tokens").and_then(Value::as_u64))
        .unwrap_or(0);
    Some(ChatUsage {
        prompt_tokens,
        completion_tokens,
        cached_tokens,
    })
}

pub(crate) fn data_payloads(block: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for raw_line in block.lines() {
        let line = raw_line
            .trim_start_matches('\u{feff}')
            .trim_end_matches('\r');
        let Some(payload) = line.strip_prefix("data:") else {
            continue;
        };
        let payload = payload.trim();
        if payload.is_empty() {
            continue;
        }
        if let Ok(value) = serde_json::from_str::<Value>(payload) {
            out.push(value);
        }
    }
    out
}

pub(crate) fn upstream_error(value: &Value) -> Option<String> {
    value
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}

pub(crate) fn tool_argument_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

pub(crate) fn parse_openai_tool_calls(delta: &Value) -> Vec<ChatToolCall> {
    let Some(items) = delta.get("tool_calls").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .filter_map(|(position, item)| {
            let index = item
                .get("index")
                .and_then(Value::as_u64)
                .unwrap_or(position as u64) as u32;
            let id = item
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let function = item.get("function");
            let name = function
                .and_then(|f| f.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let arguments = function
                .and_then(|f| f.get("arguments"))
                .map(tool_argument_text)
                .unwrap_or_default();
            if id.is_empty() && name.is_empty() && arguments.is_empty() {
                return None;
            }
            Some(ChatToolCall {
                index,
                id,
                name,
                arguments,
            })
        })
        .collect()
}

pub(crate) fn parse_openai_sse(block: &str) -> SseBlock {
    if block.contains("[DONE]") {
        return SseBlock::Done;
    }
    let mut last_content: Option<String> = None;
    let mut last_reasoning: Option<String> = None;
    let mut tool_calls = Vec::new();
    let mut usage: Option<ChatUsage> = None;
    for value in data_payloads(block) {
        if let Some(err) = upstream_error(&value) {
            return SseBlock::Error(LlmError::Upstream(200, err));
        }
        // usage 先取：收尾帧的 `choices` 是空数组，下面的 delta 守卫会直接跳过。
        if let Some(found) = parse_openai_usage(&value) {
            usage = Some(found);
        }
        let delta = value
            .get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("delta"));
        let Some(delta) = delta else { continue };
        let content = delta
            .get("content")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        if let Some(text) = content {
            last_content = Some(text.to_string());
        }
        let reasoning = delta
            .get("reasoning_content")
            .or_else(|| delta.get("reasoning"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        if let Some(text) = reasoning {
            last_reasoning = Some(text.to_string());
        }
        // OpenRouter 的推理有时在 reasoning_details 数组里，逐段拼接。
        if let Some(details) = delta.get("reasoning_details").and_then(Value::as_array) {
            let text: String = details
                .iter()
                .filter_map(|item| item.get("text").and_then(Value::as_str))
                .collect();
            if !text.is_empty() {
                last_reasoning = Some(text);
            }
        }
        tool_calls.extend(parse_openai_tool_calls(delta));
    }
    if last_content.is_none() && last_reasoning.is_none() && tool_calls.is_empty() {
        // 正文和 usage 挤在同一帧时优先保正文：主流端点都是分开发，不值得为此
        // 把 SseBlock::Delta 也塞一个 usage 字段。
        match usage {
            Some(usage) => SseBlock::Usage(usage),
            None => SseBlock::Ignore,
        }
    } else {
        SseBlock::Delta {
            content: last_content,
            reasoning: last_reasoning,
            tool_calls,
        }
    }
}

pub(crate) fn parse_text_completion_sse(block: &str) -> SseBlock {
    if block.contains("[DONE]") {
        return SseBlock::Done;
    }
    let mut last_delta: Option<String> = None;
    for value in data_payloads(block) {
        if let Some(err) = upstream_error(&value) {
            return SseBlock::Error(LlmError::Upstream(200, err));
        }
        let text = value
            .get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("text"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        if let Some(text) = text {
            last_delta = Some(text.to_string());
        }
    }
    match last_delta {
        Some(text) => SseBlock::Delta {
            content: Some(text),
            reasoning: None,
            tool_calls: Vec::new(),
        },
        None => SseBlock::Ignore,
    }
}

pub(crate) fn parse_anthropic_sse(block: &str) -> SseBlock {
    for value in data_payloads(block) {
        if let Some(err) = upstream_error(&value) {
            return SseBlock::Error(LlmError::Upstream(200, err));
        }
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as u32;
        if kind == "message_stop" {
            return SseBlock::Done;
        }
        if kind == "content_block_start" {
            let content_block = value.get("content_block");
            if content_block
                .and_then(|b| b.get("type"))
                .and_then(Value::as_str)
                == Some("tool_use")
            {
                let content_block = content_block.expect("tool_use block");
                return SseBlock::Delta {
                    content: None,
                    reasoning: None,
                    tool_calls: vec![ChatToolCall {
                        index,
                        id: content_block
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        name: content_block
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        arguments: String::new(),
                    }],
                };
            }
        }
        if kind == "content_block_delta" {
            let delta = value.get("delta");
            let delta_type = delta
                .and_then(|d| d.get("type"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            if delta_type == "input_json_delta" {
                let partial = delta
                    .and_then(|d| d.get("partial_json"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if !partial.is_empty() {
                    return SseBlock::Delta {
                        content: None,
                        reasoning: None,
                        tool_calls: vec![ChatToolCall {
                            index,
                            id: String::new(),
                            name: String::new(),
                            arguments: partial.to_string(),
                        }],
                    };
                }
            }
            if let Some(text) = delta
                .and_then(|d| d.get("text"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                return SseBlock::Delta {
                    content: Some(text.to_string()),
                    reasoning: None,
                    tool_calls: Vec::new(),
                };
            }
        }
    }
    SseBlock::Ignore
}

pub(crate) fn parse_gemini_sse(block: &str) -> SseBlock {
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    for value in data_payloads(block) {
        if let Some(err) = upstream_error(&value) {
            return SseBlock::Error(LlmError::Upstream(200, err));
        }
        if let Some(parts) = value
            .get("candidates")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("content"))
            .and_then(|c| c.get("parts"))
            .and_then(Value::as_array)
        {
            for (index, part) in parts.iter().enumerate() {
                if let Some(piece) = part.get("text").and_then(Value::as_str) {
                    text.push_str(piece);
                }
                if let Some(call) = part.get("functionCall") {
                    let name = call
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let arguments = call.get("args").map(tool_argument_text).unwrap_or_default();
                    if !name.is_empty() {
                        tool_calls.push(ChatToolCall {
                            index: index as u32,
                            id: String::new(),
                            name,
                            arguments,
                        });
                    }
                }
            }
        }
    }
    if text.is_empty() && tool_calls.is_empty() {
        SseBlock::Ignore
    } else {
        SseBlock::Delta {
            content: (!text.is_empty()).then_some(text),
            reasoning: None,
            tool_calls,
        }
    }
}

pub(crate) fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

pub(crate) fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect::<String>() + "…"
}
