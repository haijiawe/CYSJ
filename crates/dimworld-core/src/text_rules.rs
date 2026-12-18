//! 提示词文本清洗、正则校验、历史改写与事实抽取。

use crate::*;
/// 世界书里给小说/开局用的“主线大纲”“开场钩子”不属于当前群场景。
/// 这些条目写的是另一幕的冲突（例如丹房炸炉），留在演员上下文里会
/// 让演员把别幕当成正在发生的事。场景模式只排除这一类“剧情调度”条目。
pub(crate) fn is_story_outline_world_info(entry: &dimworld_domain::WorldInfoEntry) -> bool {
    let comment = entry.comment.trim();
    if ["主线", "大纲", "开场", "钩子"]
        .iter()
        .any(|needle| comment.contains(needle))
    {
        return true;
    }
    let content = entry.content.trim();
    content.contains("第一幕：") && content.contains("第二幕：")
}

pub(crate) fn clip_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let clipped: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{clipped}…")
}

/// 校验用户写的正则，API 保存规则时先过这一关，避免坏规则拖垮生成。
pub fn validate_regex(pattern: &str) -> Result<(), String> {
    regex::Regex::new(pattern)
        .map(|_| ())
        .map_err(|err| format!("正则无效: {err}"))
}

/// 模型有时会模仿上下文模板的发言者标签，把
/// `[assistant|角色]` / `【char|角色】` 原样吐到正文开头。这里只清理
/// 明确属于 assistant/char/bot 一类角色的前导标签，不碰 `[OOC]`、
/// `[场景]` 这类正常正文。
pub fn strip_leading_assistant_tag(text: &str) -> String {
    let trimmed = text.trim_start();
    let parsed = trimmed
        .strip_prefix('[')
        .and_then(|body| body.split_once(']'))
        .or_else(|| {
            trimmed
                .strip_prefix('【')
                .and_then(|body| body.split_once('】'))
        });
    let Some((tag, rest)) = parsed else {
        return text.to_string();
    };
    let role = tag
        .split(['|', ':', '/', '：'])
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if !matches!(
        role.as_str(),
        "assistant" | "char" | "character" | "bot" | "model" | "ai"
    ) {
        return text.to_string();
    }
    let body = rest.trim_start();
    if body.is_empty() {
        text.to_string()
    } else {
        body.to_string()
    }
}

// 文本正则是领域层的纯规则，prompt 拼世界书正文和本层改写输入/输出/推理共用一套。
use dimworld_domain::apply_character_regex_scripts_for_prompt_at_depth;
pub use dimworld_domain::{apply_character_regex_scripts, apply_edit_regex, apply_regex_rules};

/// 历史正则：把带深度范围的全局规则套到历史消息副本上，返回送进 prompt 的文本。
///
/// 全局规则深度 1 = 倒数第一条历史消息，2 = 再往前一条。`max_depth = 0` 的规则不参与，
/// 它们仍然只在用户输入 / AI 输出两个端点上生效（旧行为）。只改副本，不写回聊天文件，
/// 所以同一句话在不同轮次看到的改写结果一致，也不会污染存档。
pub fn rewrite_history_with_regex(
    rules: &[RegexRule],
    messages: &[ChatMessage],
) -> Vec<ChatMessage> {
    rewrite_history_with_regex_for_character(rules, None, messages)
}

/// 历史正则（含角色卡脚本）：全局规则沿用深度 1 起算的旧口径；角色卡脚本按既有规则
/// `minDepth` / `maxDepth` 口径执行，0 = 最后一条历史消息。两者都只改送进 prompt
/// 的副本，不写回聊天文件。
pub fn rewrite_history_with_regex_for_character(
    rules: &[RegexRule],
    card: Option<&CharacterCard>,
    messages: &[ChatMessage],
) -> Vec<ChatMessage> {
    let prepared: Vec<(&RegexRule, regex::Regex)> = rules
        .iter()
        .filter(|rule| rule.enabled && rule.max_depth > 0 && !rule.display_only)
        .filter_map(|rule| regex::Regex::new(&rule.pattern).ok().map(|re| (rule, re)))
        .collect();
    let has_card_scripts = card.is_some_and(|card| card.regex_scripts.iter().any(|s| s.enabled));
    let mut out = messages.to_vec();
    if prepared.is_empty() && !has_card_scripts {
        return out;
    }
    let total = out.len();
    for (index, message) in out.iter_mut().enumerate() {
        // 旁白 / 系统消息是舞台记录，不被全局历史规则改写。
        if message.is_system || message.is_hidden() {
            continue;
        }
        let depth = total - index;
        let target = if message.is_user {
            RegexTarget::UserInput
        } else {
            RegexTarget::Assistant
        };
        let original = message.active_text().to_string();
        let mut text = original.clone();
        for (rule, re) in &prepared {
            if depth > rule.max_depth || depth < rule.min_depth.max(1) {
                continue;
            }
            if rule.target != target && rule.target != RegexTarget::Both {
                continue;
            }
            text = re
                .replace_all(&text, rule.replacement.as_str())
                .into_owned();
        }
        if let Some(card) = card {
            let card_depth = total.saturating_sub(index + 1);
            text = apply_character_regex_scripts_for_prompt_at_depth(
                card,
                &text,
                target,
                Some(card_depth),
            );
        }
        if text != original {
            message.set_active_text(text);
        }
    }
    out
}

pub(crate) fn parse_extracted_facts(text: &str) -> Result<Vec<ExtractedFact>, EngineError> {
    let text = text.trim();
    let start = text
        .find('[')
        .ok_or_else(|| EngineError::BadMemoryOutput("找不到 JSON 数组".into()))?;
    let end = text
        .rfind(']')
        .ok_or_else(|| EngineError::BadMemoryOutput("找不到 JSON 数组结尾".into()))?;
    if end <= start {
        return Err(EngineError::BadMemoryOutput("JSON 数组为空".into()));
    }
    let value: serde_json::Value = serde_json::from_str(&text[start..=end])
        .map_err(|err| EngineError::BadMemoryOutput(err.to_string()))?;
    let items = value
        .as_array()
        .ok_or_else(|| EngineError::BadMemoryOutput("顶层不是数组".into()))?;
    let mut facts = Vec::new();
    for item in items.iter().take(20) {
        let text = item
            .get("text")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .trim();
        if text.is_empty() {
            continue;
        }
        let kind = item
            .get("kind")
            .cloned()
            .and_then(|value| serde_json::from_value::<MemoryKind>(value).ok())
            .unwrap_or(MemoryKind::Fact);
        let subject = item
            .get("subject")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let importance = item
            .get("importance")
            .and_then(|value| value.as_u64())
            .unwrap_or(70)
            .min(100) as u8;
        let confidence = item
            .get("confidence")
            .and_then(|value| value.as_f64())
            .unwrap_or(0.75)
            .clamp(0.0, 1.0) as f32;
        let supersedes = item
            .get("supersedes")
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|value| value.as_str())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        facts.push(ExtractedFact {
            kind,
            text: text.to_string(),
            subject,
            importance,
            confidence,
            supersedes,
            // 时间已从叙事面移除：即使模型旧输出里带 time，也不落库。
            in_world_time: None,
        });
    }
    Ok(facts)
}
