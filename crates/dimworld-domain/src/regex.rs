//! 文本正则替换：用户规则与角色卡自带 regex_scripts。
//!
//! 放在领域层是因为 prompt（拼提示词时替换世界书正文）和 core（输入/AI 输出/推理）
//! 都要用同一套口径：`both` 只覆盖用户输入 + AI 输出，世界书和推理各有独立 target。

use super::{CharacterCard, RegexRule, RegexTarget};

/// 按作用位置套用规则。单条坏规则直接跳过，不影响其它规则和整轮生成。
pub fn apply_regex_rules(rules: &[RegexRule], text: &str, target: RegexTarget) -> String {
    let mut out = text.to_string();
    for rule in rules {
        // 只影响显示的规则交给前端渲染层，后端一个字都不改。
        if !rule.enabled || rule.display_only {
            continue;
        }
        let applies = rule.target == target
            || (rule.target == RegexTarget::Both
                && matches!(target, RegexTarget::UserInput | RegexTarget::Assistant));
        if !applies {
            continue;
        }
        let Ok(re) = regex::Regex::new(&rule.pattern) else {
            continue;
        };
        out = re.replace_all(&out, rule.replacement.as_str()).into_owned();
    }
    out
}

/// 角色卡自带 regex：placement 1=用户输入，2=AI 输出，5=世界书，6=推理（对齐酒馆）。
/// 正则写成 `/pattern/flags` 或裸 pattern；坏规则跳过，不影响整轮生成。
pub fn apply_character_regex_scripts(
    card: &CharacterCard,
    text: &str,
    target: RegexTarget,
) -> String {
    let mut out = text.to_string();
    for script in &card.regex_scripts {
        if !script.enabled {
            continue;
        }
        let placement = match target {
            RegexTarget::UserInput => 1,
            RegexTarget::Assistant => 2,
            RegexTarget::WorldInfo => 5,
            RegexTarget::Reasoning => 6,
            // Both 是为了给测试/调用方一个不区分端点的入口；按全部脚本执行。
            RegexTarget::Both => 0,
        };
        if placement != 0 && !script.placement.is_empty() && !script.placement.contains(&placement)
        {
            continue;
        }
        let Some(pattern) = compile_card_regex(&script.find) else {
            continue;
        };
        out = pattern
            .replace_all(&out, script.replace.as_str())
            .into_owned();
    }
    out
}

fn compile_card_regex(find: &str) -> Option<regex::Regex> {
    let find = find.trim();
    let (body, flags) = if find.starts_with('/') {
        find.rfind('/')
            .map(|end| (&find[1..end], &find[end + 1..]))?
    } else {
        (find, "")
    };
    let mut prefix = String::new();
    if flags.contains('i') {
        prefix.push_str("(?i)");
    }
    if flags.contains('m') {
        prefix.push_str("(?m)");
    }
    if flags.contains('s') {
        prefix.push_str("(?s)");
    }
    regex::Regex::new(&format!("{prefix}{body}")).ok()
}
