//! 互动小说排版：把一条普通 assistant 正文解析成可持久化的节拍。
//!
//! 这里不做二次模型调用，只做确定性的文本整理。模型在小说模式下被要求用
//! `【场景】【动作】【对白】【内心】` 标记段落，并在结尾给三行 `【选项】`；
//! 解析器负责把标记拿掉、把选项从正文里拆出去，并把结果写回消息 extra。
//! 解析失败时永远回退成一段 action，不丢正文，也不阻断生成。

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const MAX_BLOCKS: usize = 32;
const MAX_CHOICES: usize = 3;
const MAX_BLOCK_CHARS: usize = 4_000;
const MAX_CHOICE_CHARS: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoryBlock {
    /// scene | action | dialogue | thought
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct NovelStory {
    #[serde(default)]
    pub blocks: Vec<StoryBlock>,
    #[serde(default)]
    pub choices: Vec<String>,
}

impl NovelStory {
    /// 正文已去掉选项行后的文本；选项属于交互层，不再进入下一轮上下文。
    pub(crate) fn body_text(&self) -> String {
        self.blocks
            .iter()
            .map(|block| block.text.trim())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// 可直接展示的完整回合一版：三个选项齐全，最后一块不是被截断的半句。
    /// 只用于决定要不要重试一次，不参与落盘。
    pub(crate) fn is_complete(&self) -> bool {
        let has_tail = self
            .blocks
            .last()
            .is_some_and(|block| block.text.trim().chars().count() >= 4);
        self.choices.len() == MAX_CHOICES && has_tail
    }
}

/// 解析模型正文，并把结果写进 `dimworld_story`。返回值是去掉选项后的正文，
/// 调用方用它作为消息正文落盘，避免“下一步选项”混进下一轮 prompt。
pub(crate) fn apply_to_message(message: &mut dimworld_domain::ChatMessage, raw: &str) -> String {
    let story = parse(raw);
    let body = story.body_text();
    message.mes = body.clone();
    if !message.extra.is_object() {
        message.extra = Value::Object(Map::new());
    }
    if let Some(object) = message.extra.as_object_mut() {
        object.insert(
            "dimworld_story".into(),
            serde_json::to_value(&story).unwrap_or(Value::Null),
        );
    }
    body
}

pub(crate) fn parse(raw: &str) -> NovelStory {
    let (body, mut choices) = split_choices(raw);
    let mut blocks = parse_blocks(&body);
    if blocks.is_empty() && !body.trim().is_empty() {
        blocks.push(StoryBlock {
            kind: "action".into(),
            speaker: None,
            text: clip(body.trim(), MAX_BLOCK_CHARS),
        });
    }
    choices.truncate(MAX_CHOICES);
    NovelStory { blocks, choices }
}

fn split_choices(raw: &str) -> (String, Vec<String>) {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut body = Vec::new();
    let mut choices = Vec::new();
    let mut in_choices = false;

    for line in normalized.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !in_choices {
                body.push(String::new());
            }
            continue;
        }
        if is_choice_heading(trimmed) {
            in_choices = true;
            continue;
        }
        if let Some(choice) = strip_choice_prefix(trimmed) {
            in_choices = true;
            push_choice(&mut choices, choice);
            continue;
        }
        if in_choices {
            if let Some(choice) = strip_list_prefix(trimmed) {
                push_choice(&mut choices, choice);
                continue;
            }
            // 选项区后面又出现正文：说明模型没有严格分段，正文继续收集，
            // 不能把后面整段叙事误当选项。
            in_choices = false;
        }
        body.push(line.to_string());
    }

    // 有些模型不写“可选行动”标题，直接在末尾列 1./2./3.。只在正文尾部
    // 找连续编号，避免把对话里的编号列表误拆成选项。
    if choices.is_empty() {
        choices = trailing_numbered_choices(&body);
        if !choices.is_empty() {
            while body.last().is_some_and(|line| line.trim().is_empty()) {
                body.pop();
            }
            let keep = body
                .iter()
                .rposition(|line| !line.trim().is_empty())
                .map(|index| index + 1)
                .unwrap_or(0);
            let tail_start = keep.saturating_sub(choices.len());
            if tail_start > 0 {
                body.truncate(tail_start);
            } else {
                body.clear();
            }
        }
    }

    (body.join("\n").trim().to_string(), choices)
}

fn trailing_numbered_choices(body: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for line in body.iter().rev() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if out.is_empty() {
                continue;
            }
            break;
        }
        let Some(choice) = strip_numbered_prefix(trimmed) else {
            break;
        };
        out.push(choice);
        if out.len() == MAX_CHOICES {
            break;
        }
    }
    out.reverse();
    out
}

fn is_choice_heading(line: &str) -> bool {
    matches!(
        line.trim_matches(|c: char| c.is_whitespace() || c == '：' || c == ':'),
        "可选行动" | "下一步" | "行动选项" | "选择" | "你的行动"
    ) || line == "【可选行动】"
        || line == "【下一步】"
        || line == "【行动选项】"
        || line == "[可选行动]"
        || line == "[下一步]"
}

fn strip_choice_prefix(line: &str) -> Option<String> {
    for prefix in ["【选项】", "[选项]", "选项：", "选项:", "选择：", "选择:"] {
        if let Some(rest) = line.strip_prefix(prefix) {
            let choice = rest.trim();
            if !choice.is_empty() {
                return Some(choice.to_string());
            }
        }
    }
    None
}

fn strip_list_prefix(line: &str) -> Option<String> {
    strip_numbered_prefix(line).or_else(|| {
        let mut chars = line.char_indices();
        let (_, first) = chars.next()?;
        if first.is_ascii_alphabetic()
            && let Some((second_index, second)) = chars.next()
            && matches!(second, '.' | '、' | ')')
        {
            let rest = line[second_index + second.len_utf8()..].trim();
            if !rest.is_empty() {
                return Some(rest.to_string());
            }
        }
        if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            let rest = rest.trim();
            if !rest.is_empty() {
                return Some(rest.to_string());
            }
        }
        None
    })
}

fn strip_numbered_prefix(line: &str) -> Option<String> {
    let mut chars = line.char_indices();
    let (_, first) = chars.next()?;
    if !first.is_ascii_digit() {
        return None;
    }
    let mut end = first.len_utf8();
    for (index, ch) in chars {
        if ch.is_ascii_digit() {
            end = index + ch.len_utf8();
            continue;
        }
        if matches!(ch, '.' | '、' | ')') {
            let rest = line[end + ch.len_utf8()..].trim();
            if !rest.is_empty() {
                return Some(rest.to_string());
            }
        }
        return None;
    }
    None
}

fn push_choice(choices: &mut Vec<String>, choice: String) {
    let choice = clip(choice.trim(), MAX_CHOICE_CHARS);
    if !choice.is_empty() && !choices.iter().any(|existing| existing == &choice) {
        choices.push(choice);
    }
}

fn parse_blocks(body: &str) -> Vec<StoryBlock> {
    let mut blocks = Vec::new();
    let mut buffer: Vec<String> = Vec::new();

    let flush = |blocks: &mut Vec<StoryBlock>, buffer: &mut Vec<String>| {
        if buffer.is_empty() {
            return;
        }
        let text = buffer.join("\n").trim().to_string();
        buffer.clear();
        if !text.is_empty() {
            blocks.push(StoryBlock {
                kind: "action".into(),
                speaker: None,
                text: clip(&text, MAX_BLOCK_CHARS),
            });
        }
    };

    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush(&mut blocks, &mut buffer);
            if blocks.len() >= MAX_BLOCKS {
                break;
            }
            continue;
        }
        if let Some((kind, text)) = strip_marker(trimmed) {
            flush(&mut blocks, &mut buffer);
            if !text.is_empty() {
                if kind == "dialogue"
                    && let Some((speaker, line)) = split_speaker(&text)
                {
                    blocks.push(StoryBlock {
                        kind,
                        speaker: Some(speaker),
                        text: clip(&line, MAX_BLOCK_CHARS),
                    });
                } else {
                    blocks.push(StoryBlock {
                        kind,
                        speaker: None,
                        text: clip(&text, MAX_BLOCK_CHARS),
                    });
                }
            }
        } else if let Some((speaker, text)) = split_speaker(trimmed) {
            flush(&mut blocks, &mut buffer);
            blocks.push(StoryBlock {
                kind: "dialogue".into(),
                speaker: Some(speaker),
                text: clip(&text, MAX_BLOCK_CHARS),
            });
        } else if starts_quote(trimmed) {
            flush(&mut blocks, &mut buffer);
            blocks.push(StoryBlock {
                kind: "dialogue".into(),
                speaker: None,
                text: clip(trimmed, MAX_BLOCK_CHARS),
            });
        } else {
            buffer.push(trimmed.to_string());
        }
        if blocks.len() >= MAX_BLOCKS {
            break;
        }
    }
    flush(&mut blocks, &mut buffer);
    blocks.truncate(MAX_BLOCKS);
    blocks
}

fn strip_marker(line: &str) -> Option<(String, String)> {
    for (prefix, kind) in [
        ("【场景】", "scene"),
        ("[场景]", "scene"),
        ("【旁白】", "scene"),
        ("[旁白]", "scene"),
        ("【动作】", "action"),
        ("[动作]", "action"),
        ("【对白】", "dialogue"),
        ("[对白]", "dialogue"),
        ("【内心】", "thought"),
        ("[内心]", "thought"),
    ] {
        if let Some(rest) = line.strip_prefix(prefix) {
            return Some((kind.into(), rest.trim().to_string()));
        }
    }
    None
}

fn split_speaker(line: &str) -> Option<(String, String)> {
    let (name, rest) = line.split_once(['：', ':'])?;
    let name = name.trim();
    let rest = rest.trim();
    if name.is_empty()
        || name.chars().count() > 10
        || name.chars().any(char::is_whitespace)
        || matches!(name, "时间" | "地点" | "天气" | "旁白" | "场景" | "选项")
    {
        return None;
    }
    if rest.is_empty() {
        return None;
    }
    Some((name.to_string(), rest.to_string()))
}

fn starts_quote(line: &str) -> bool {
    line.starts_with('「') || line.starts_with('“') || line.starts_with('"')
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect::<String>() + "…"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_markers_and_choices() {
        let raw = "【场景】丹炉还在冒青烟，窗纸被热浪顶得轻响。\n\n【动作】沈照微把炉盖压回去，指尖被烫得一顿。\n\n【对白】沈照微：「这炉丹，我六你四。」\n\n【内心】她没有再看那枚令牌。\n\n【选项】先把炉盖扣死，再谈分配\n【选项】问她为什么只拿四成\n【选项】把令牌踢回她脚边";
        let story = parse(raw);
        assert_eq!(story.blocks.len(), 4);
        assert_eq!(story.blocks[0].kind, "scene");
        assert_eq!(story.blocks[2].kind, "dialogue");
        assert_eq!(story.blocks[2].speaker.as_deref(), Some("沈照微"));
        assert_eq!(story.choices.len(), 3);
        assert!(!story.body_text().contains("【选项】"));
    }

    #[test]
    fn supports_plain_prose_without_markers() {
        let story = parse("她没回答，只把炉盖往下一压。\n\n「你急什么？」");
        assert_eq!(story.blocks[0].kind, "action");
        assert_eq!(story.blocks[1].kind, "dialogue");
        assert!(story.choices.is_empty());
    }

    #[test]
    fn splits_trailing_numbered_choices() {
        let raw = "她退到门边。\n\n1. 追出去\n2. 先封炉\n3. 站在原地";
        let story = parse(raw);
        assert_eq!(story.choices, vec!["追出去", "先封炉", "站在原地"]);
        assert!(!story.body_text().contains("追出去"));
    }

    #[test]
    fn never_returns_empty_for_non_empty_text() {
        let story = parse("   ");
        assert!(story.blocks.is_empty());
        let story = parse("只有一句话。");
        assert_eq!(story.blocks.len(), 1);
        assert_eq!(story.blocks[0].kind, "action");
    }

    #[test]
    fn caps_block_count() {
        let raw = (0..60)
            .map(|index| format!("【动作】动作 {index}"))
            .collect::<Vec<_>>()
            .join("\n");
        let story = parse(&raw);
        assert_eq!(story.blocks.len(), MAX_BLOCKS);
    }

    #[test]
    fn detects_truncated_or_choice_less_turn() {
        let complete = parse(
            "【场景】炉火压下去。\n【对白】沈照微：「走。」\n【选项】走\n【选项】留\n【选项】问她",
        );
        assert!(complete.is_complete());
        let truncated = parse("【场景】炉火压下去。\n【对白】沈照");
        assert!(!truncated.is_complete());
        let no_choices = parse("【场景】炉火压下去。\n【对白】沈照微：「走。」");
        assert!(!no_choices.is_complete());
    }

    #[test]
    fn deduplicates_choices() {
        let raw = "正文\n【选项】走\n【选项】走\n【选项】留";
        let story = parse(raw);
        assert_eq!(story.choices, vec!["走", "留"]);
    }
}
