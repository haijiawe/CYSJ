//! 群场景演员输出的 JSON/流式片段解析。

use super::*;

pub(crate) fn parse_actor_decision(raw: &str) -> ActorDecision {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ActorDecision::default();
    }
    if let Some(value) = parse_json_like(trimmed) {
        let text = value
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let speak = value
            .get("speak")
            .and_then(Value::as_bool)
            .unwrap_or(!text.is_empty());
        let reply_to = value
            .get("to")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|target| !target.is_empty())
            .map(ToOwned::to_owned);
        if !speak {
            return ActorDecision::default();
        }
        return ActorDecision {
            speak: true,
            text,
            delay_ms: value.get("delay_ms").and_then(Value::as_u64).unwrap_or(600),
            reply_to,
            aside: value.get("aside").and_then(Value::as_bool).unwrap_or(false),
            turn_type: value
                .get("turn_type")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToOwned::to_owned),
            move_to: value
                .get("move_to")
                .and_then(Value::as_str)
                .map(sanitize_move_to)
                .filter(|value| !value.is_empty() && value.chars().count() <= 24),
        };
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower == "[pass]"
        || lower == "pass"
        || lower.contains("[pass]")
        || lower.contains("\"speak\":false")
    {
        return ActorDecision::default();
    }
    // 模型偶尔会把 JSON 截断（预算或流式结束），serde 解析失败；
    // 这时不能把整段 `{"speak":true,"text":"...` 当成角色台词。
    // 复用流式提取器，至少保住已经写出来的正文。
    if let Some(text) = actor_stream_text(trimmed) {
        let text = text.trim().to_string();
        if !text.is_empty() {
            return ActorDecision {
                speak: true,
                text,
                delay_ms: 600,
                reply_to: None,
                aside: false,
                turn_type: None,
                move_to: None,
            };
        }
    }
    let text = trimmed
        .strip_prefix("[speak]")
        .unwrap_or(trimmed)
        .trim()
        .to_string();
    ActorDecision {
        speak: !text.is_empty(),
        text,
        delay_ms: 600,
        reply_to: None,
        aside: false,
        turn_type: None,
        move_to: None,
    }
}

pub(crate) fn parse_json_like(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    let unfenced = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|rest| rest.trim_start())
        .map(|rest| rest.strip_suffix("```").unwrap_or(rest).trim())
        .unwrap_or(trimmed);
    if let Ok(value) = serde_json::from_str(unfenced) {
        return Some(value);
    }
    let start = unfenced.find('{')?;
    // 模型偶尔会先输出一条完整 JSON，又在后面补一句 `{"speak":false}`。
    // 这时不能把整段从第一个 `{` 截到最后一个 `}`，那样必然解析失败，
    // 随后又被字符串里的 `"speak":false` 误判成 pass。逐个闭合括号尝试，
    // 取第一个能独立解析的对象，保住已经流出去的正文。
    for (offset, _) in unfenced[start..].match_indices('}') {
        let end = start + offset + 1;
        if let Ok(value) = serde_json::from_str(&unfenced[start..end]) {
            return Some(value);
        }
    }
    None
}

/// 从还在增长的 actor JSON 里取出已经稳定的 `text` 字段前缀。
///
/// 演员的正文包在 `{"speak":true,"text":"..."}` 里，不能把原始 JSON 直接丢给
/// 前端；但只在 `actor_done` 时一次性显示，用户会先盯着“思考过程”等很久。
/// 这里在流式内容里找到 text 字段，按 JSON 字符串规则解码已经完整的部分，
/// 让正文可以边生成边出现。遇到尚未收完的转义（如半个 `\uXXXX`）就停在
/// 前一个安全字符，下一块内容到达时从整段重新解码，因此不会吐出半截转义。
pub(crate) fn actor_stream_text(raw: &str) -> Option<String> {
    let key_at = raw.find("\"text\"")?;
    let rest = raw[key_at + "\"text\"".len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => break,
            '\\' => {
                let Some(esc) = chars.next() else { break };
                match esc {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    '/' => out.push('/'),
                    'b' => out.push('\u{0008}'),
                    'f' => out.push('\u{000C}'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'u' => {
                        let mut code = String::with_capacity(4);
                        for _ in 0..4 {
                            match chars.next() {
                                Some(c) => code.push(c),
                                None => break,
                            }
                        }
                        if code.len() < 4 {
                            break;
                        }
                        let Ok(value) = u16::from_str_radix(&code, 16) else {
                            break;
                        };
                        // 代理对：emoji 之类的字符可能被序列化成两个 \uXXXX。
                        if (0xD800..=0xDBFF).contains(&value) {
                            let (Some('\\'), Some('u')) = (chars.next(), chars.next()) else {
                                break;
                            };
                            let mut low = String::with_capacity(4);
                            for _ in 0..4 {
                                match chars.next() {
                                    Some(c) => low.push(c),
                                    None => break,
                                }
                            }
                            if low.len() < 4 {
                                break;
                            }
                            let Ok(low) = u16::from_str_radix(&low, 16) else {
                                break;
                            };
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                break;
                            }
                            let code = 0x10000
                                + (((value as u32) - 0xD800) << 10)
                                + ((low as u32) - 0xDC00);
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            } else {
                                break;
                            }
                        } else if let Some(ch) = char::from_u32(value as u32) {
                            out.push(ch);
                        } else {
                            break;
                        }
                    }
                    _ => break,
                }
            }
            _ => out.push(ch),
        }
    }
    Some(out)
}

/// 流式 JSON 里一旦出现 `"speak":false`，就不要再把后面的 `text` 当正文
/// 推给前端。否则模型先说了一句又决定 pass，前端会先看到一行字，最后
/// 收到 actor_pass 把整行删掉，像角色说到一半凭空消失。
pub(crate) fn actor_stream_speaking(raw: &str) -> Option<bool> {
    let key_at = raw.find("\"speak\"")?;
    let rest = raw[key_at + "\"speak\"".len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

/// 解析失败或 JSON 被预算截断时，保留流式已经完整吐出的正文；
/// 只有“最终文本确实是流式文本的前缀”才回退，避免把改口草稿当成定稿。
pub(crate) fn prefer_streamed_text(saved: &str, streamed: &str) -> String {
    if !streamed.trim().is_empty()
        && saved.chars().count() < streamed.chars().count()
        && streamed.starts_with(saved)
    {
        return streamed.to_string();
    }
    saved.to_string()
}

pub(crate) fn is_transient_actor_error(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    [
        "502",
        "429",
        "econnreset",
        "connection",
        "超时",
        "timed out",
        "temporarily",
    ]
    .iter()
    .any(|needle| error.contains(needle))
}
