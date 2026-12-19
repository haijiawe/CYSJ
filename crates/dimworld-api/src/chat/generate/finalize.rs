//! 单聊生成：finalize

use super::*;

/// 上游正文落地前的统一清洗：去掉混进正文的推理块 → 全局正则 → 角色卡脚本 → 去掉开头的角色名前缀。
pub(crate) fn finalize_text(rules: &[RegexRule], card: &CharacterCard, text: &str) -> String {
    let text = strip_think_blocks(text);
    let (text, _) = dimworld_core::expression::strip_pseudo_expression_tags(&text);
    let text = apply_regex_rules(rules, &text, RegexTarget::Assistant);
    let text = apply_character_regex_scripts(card, &text, RegexTarget::Assistant);
    strip_leading_assistant_tag(&text)
}

/// 推理文本清洗：沿用既有约定 `regex_placement.REASONING`，只套 `target = reasoning`
/// 的全局规则和角色卡 placement 6 脚本；不改正文，也不动 display_only 规则。
pub(crate) fn finalize_reasoning(rules: &[RegexRule], card: &CharacterCard, text: &str) -> String {
    if text.trim().is_empty() {
        return String::new();
    }
    let text = apply_regex_rules(rules, text, RegexTarget::Reasoning);
    apply_character_regex_scripts(card, &text, RegexTarget::Reasoning)
}

/// 代写玩家发言的清洗：沿用既有约定 `cleanUpMessage` 的 impersonate 分支——走
/// `USER_INPUT` 正则与角色卡脚本，再按 trimWrongNames / trimNames 修剪名字前缀。
pub(crate) fn finalize_impersonation_text(
    rules: &[RegexRule],
    card: &CharacterCard,
    user_name: &str,
    text: &str,
) -> String {
    finalize_impersonation_text_with_names(
        rules,
        card,
        user_name,
        std::slice::from_ref(&card.name),
        text,
    )
}

/// 群聊代写用：错误名字集合是群内所有成员名，任一成员开口都整段作废/截断。
pub(crate) fn finalize_impersonation_text_with_names(
    rules: &[RegexRule],
    card: &CharacterCard,
    user_name: &str,
    wrong_names: &[String],
    text: &str,
) -> String {
    let text = strip_think_blocks(text);
    let text = apply_regex_rules(rules, &text, RegexTarget::UserInput);
    let text = apply_character_regex_scripts(card, &text, RegexTarget::UserInput);
    trim_impersonation_names(wrong_names, user_name.trim(), &text)
}

/// 既有规则 trimWrongNames / trimNames 的 impersonate 版：
/// - 开头就是 `{{char}}:`（半角或全角冒号）说明模型替角色开口了，整段作废；
/// - 行首出现 `{{char}}:` 的尾段截掉，别让用户台词里混进角色发言；
/// - 开头的 `{{user}}:` 去掉，只留玩家要说的内容。
pub(crate) fn trim_impersonation_names(
    wrong_names: &[String],
    user_name: &str,
    text: &str,
) -> String {
    let mut text = text.to_string();
    let trimmed_start = text.trim_start().to_string();
    for wrong_name in wrong_names {
        let wrong_name = wrong_name.trim();
        if wrong_name.is_empty() {
            continue;
        }
        for sep in [":", "："] {
            let wrong_start = format!("{wrong_name}{sep}");
            if trimmed_start.starts_with(&wrong_start) {
                return String::new();
            }
        }
    }
    for wrong_name in wrong_names {
        let wrong_name = wrong_name.trim();
        if wrong_name.is_empty() {
            continue;
        }
        for sep in [":", "："] {
            let wrong_line = format!("\n{wrong_name}{sep}");
            if let Some(index) = text.find(&wrong_line) {
                text.truncate(index);
            }
        }
    }
    if !user_name.is_empty() {
        let trimmed = text.trim_start();
        for sep in [":", "："] {
            let own_start = format!("{user_name}{sep}");
            if let Some(rest) = trimmed.strip_prefix(&own_start) {
                text = rest.to_string();
                break;
            }
        }
    }
    text.trim().to_string()
}

/// 去掉模型偶发写进正文的 `<think...>...</think>` 推理块。
///
/// 有的上游会把推理直接塞进 content。未闭合时按“从标签到结尾都是推理”处理，
/// 剥离后为空会交给调用方走既有的重试逻辑。
pub(crate) fn strip_think_blocks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let Some(start) = rest.to_ascii_lowercase().find("<think") else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let lowered = after.to_ascii_lowercase();
        match lowered.find("</think") {
            Some(end) => {
                let close = &after[end..];
                let skip = close
                    .find('>')
                    .map(|index| index + 1)
                    .unwrap_or(close.len());
                rest = &after[end + skip..];
            }
            None => break,
        }
    }
    let mut cleaned = out;
    while let Some(position) = cleaned.to_ascii_lowercase().find("</think") {
        let skip = cleaned[position..]
            .find('>')
            .map(|index| index + 1)
            .unwrap_or(cleaned.len() - position);
        cleaned.replace_range(position..position + skip, "");
    }
    cleaned
}
