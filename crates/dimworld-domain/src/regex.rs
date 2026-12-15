//! 文本正则替换：用户规则与角色卡自带 regex_scripts。
//!
//! 放在领域层是因为 prompt（拼提示词时替换世界书正文）和 core（输入/AI 输出/推理）
//! 都要用同一套口径：`both` 只覆盖用户输入 + AI 输出，世界书和推理各有独立 target。
//!
//! 两种执行阶段（对齐酒馆 regex 扩展）：
//! - 输出阶段（落盘正文、推理、代写草稿）：跳过 `display_only` 与 `prompt_only`；
//! - 提示词阶段（世界书正文、送进 prompt 的历史/当前输入副本）：跳过 `display_only`，
//!   包含 `prompt_only` 规则；带 `max_depth > 0` 的规则按深度窗口过滤。

use super::{CharacterCard, RegexRule, RegexTarget};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    Output,
    Prompt,
    PromptOnly,
}

fn target_matches(target: RegexTarget, requested: RegexTarget) -> bool {
    target == requested
        || (target == RegexTarget::Both
            && matches!(requested, RegexTarget::UserInput | RegexTarget::Assistant))
}

fn depth_matches(rule: &RegexRule, depth: Option<usize>) -> bool {
    let Some(depth) = depth else {
        return true;
    };
    // max_depth = 0 是老口径的“不限历史深度”，在提示词阶段仍视为不设窗口。
    if rule.max_depth == 0 {
        return true;
    }
    depth >= rule.min_depth && depth <= rule.max_depth
}

fn apply_global(
    rules: &[RegexRule],
    text: &str,
    target: RegexTarget,
    pass: Pass,
    depth: Option<usize>,
) -> String {
    let mut out = text.to_string();
    for rule in rules {
        if !rule.enabled || rule.display_only {
            continue;
        }
        match pass {
            Pass::Output if rule.prompt_only => continue,
            Pass::PromptOnly if !rule.prompt_only => continue,
            _ => {}
        }
        if !target_matches(rule.target, target) {
            continue;
        }
        if pass != Pass::Output && !depth_matches(rule, depth) {
            continue;
        }
        let Ok(re) = regex::Regex::new(&rule.pattern) else {
            continue;
        };
        out = re.replace_all(&out, rule.replacement.as_str()).into_owned();
    }
    out
}

/// 按作用位置套用规则（输出阶段）。单条坏规则直接跳过，不影响其它规则和整轮生成。
/// `display_only` 留给前端，`prompt_only` 只作用于提示词阶段，都不在这里执行。
pub fn apply_regex_rules(rules: &[RegexRule], text: &str, target: RegexTarget) -> String {
    apply_global(rules, text, target, Pass::Output, None)
}

/// 拼提示词时套用规则（世界书正文、历史副本）：包含普通规则与 `prompt_only`，
/// 跳过 `display_only`。`depth` 为 `Some` 时按规则的 `min_depth..=max_depth` 过滤，
/// `max_depth = 0` 视为不设深度窗口。
pub fn apply_prompt_regex_rules(
    rules: &[RegexRule],
    text: &str,
    target: RegexTarget,
    depth: Option<usize>,
) -> String {
    apply_global(rules, text, target, Pass::Prompt, depth)
}

/// 提示词阶段只套 `prompt_only` 规则：用于当前这条输入在拼 prompt 时临时改写，
/// 不改落盘/回显正文。`depth` 过滤口径同上。
pub fn apply_prompt_only_regex_rules(
    rules: &[RegexRule],
    text: &str,
    target: RegexTarget,
    depth: Option<usize>,
) -> String {
    apply_global(rules, text, target, Pass::PromptOnly, depth)
}

fn placement_for(target: RegexTarget) -> i64 {
    match target {
        RegexTarget::UserInput => 1,
        RegexTarget::Assistant => 2,
        RegexTarget::WorldInfo => 5,
        RegexTarget::Reasoning => 6,
        // Both 是为了给测试/调用方一个不区分端点的入口；按全部脚本执行。
        RegexTarget::Both => 0,
    }
}

fn apply_character_scripts<F>(
    card: &CharacterCard,
    text: &str,
    target: RegexTarget,
    allow: F,
) -> String
where
    F: Fn(&super::CharacterRegexScript) -> bool,
{
    let mut out = text.to_string();
    let placement = placement_for(target);
    for script in &card.regex_scripts {
        if !script.enabled || !allow(script) {
            continue;
        }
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

/// 角色卡自带 regex：placement 1=用户输入，2=AI 输出，5=世界书，6=推理（对齐酒馆）。
/// 正则写成 `/pattern/flags` 或裸 pattern；坏规则跳过，不影响整轮生成。
/// 输出阶段跳过 `promptOnly` 脚本。
pub fn apply_character_regex_scripts(
    card: &CharacterCard,
    text: &str,
    target: RegexTarget,
) -> String {
    apply_character_scripts(card, text, target, |script| !script.prompt_only)
}

/// 拼提示词时套用角色卡脚本：包含普通脚本与 `promptOnly` 脚本。
pub fn apply_character_regex_scripts_for_prompt(
    card: &CharacterCard,
    text: &str,
    target: RegexTarget,
) -> String {
    apply_character_scripts(card, text, target, |_| true)
}

/// 提示词阶段只套 `promptOnly` 角色卡脚本（当前输入临时改写用）。
pub fn apply_character_prompt_only_scripts(
    card: &CharacterCard,
    text: &str,
    target: RegexTarget,
) -> String {
    apply_character_scripts(card, text, target, |script| script.prompt_only)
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
