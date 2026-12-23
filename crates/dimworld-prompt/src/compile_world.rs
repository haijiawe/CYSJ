//! 世界书条目正则过滤与预算扫描

use super::*;

/// 世界书条目正文在拼进提示词前过 `target = world_info` 的全局规则和角色卡
/// placement 5 的脚本；`display_only` 规则留给前端显示，后端不碰。
/// `prompt_only` 规则在提示词阶段生效；`depth` 是条目的 atDepth 深度（非 atDepth
/// 条目传 `None`，不按深度过滤），规则 `max_depth > 0` 时按 `min_depth..=max_depth`
/// 过滤（沿用既有约定 world-info.js 把 atDepth 条目的 depth 传给正则引擎）。
fn apply_world_info_regex(
    text: &str,
    rules: &[RegexRule],
    card: &CharacterCard,
    depth: Option<usize>,
) -> String {
    let text = apply_prompt_regex_rules(rules, text, RegexTarget::WorldInfo, depth);
    apply_character_regex_scripts_for_prompt_at_depth(card, &text, RegexTarget::WorldInfo, depth)
}

/// 世界书：先按触发词筛，再按 order 排序；递归开启时把激活内容作为下一轮扫描文本。
/// 预算按 `world_info_budget_ratio` 切一块，再用 `world_info_budget_cap` 封顶；
/// 超出的条目让位，`ignore_budget` 的不吃预算。
pub(crate) fn scan_world_budgeted(input: &PromptInput<'_>, env: &CompileEnv<'_, '_>) -> WorldScan {
    let world_extra = WorldInfoExtra::from_input(input);
    let mut timed = input.settings.timed_world_info.clone();
    let mut activated = scan_world_info(
        WorldScanInput {
            entries: input.world_info,
            chat: input.chat,
            user_input: input.user_input,
            char_name: input.character.name.as_str(),
            user_name: input.persona_name,
            settings: &input.settings,
            extra: &world_extra,
        },
        &mut timed,
    );
    activated.sort_by_key(|entry| entry.order);

    // 先按比例切，再被绝对上限压住：`world_info_budget_cap = 0` 时保持旧行为。
    let mut world_budget = ((input.settings.max_context as f32
        - input.settings.reserved_tokens as f32)
        * input.settings.world_info_budget_ratio)
        .max(0.0) as usize;
    if input.settings.world_info_budget_cap > 0 {
        world_budget = world_budget.min(input.settings.world_info_budget_cap);
    }
    let mut buckets = WorldBuckets::default();
    let mut depth: Vec<(usize, String, String)> = Vec::new();
    let mut uids: Vec<u64> = Vec::new();
    let mut tokens = 0usize;

    for entry in activated {
        let content = env.text(&entry.content);
        // 沿用既有约定：世界书正则只在拼提示词时套到条目正文上，不改条目本身；
        // 改完为空就与既有约定一样整条跳过。只有 atDepth 条目参与深度窗口过滤。
        let entry_depth = (entry.position_number() == 4).then(|| entry.depth.max(0) as usize);
        let content = apply_world_info_regex(
            &content,
            &input.settings.world_info_regex_rules,
            input.character,
            entry_depth,
        );
        if content.trim().is_empty() {
            continue;
        }
        let cost = env.tokens(&content);
        if !entry.ignore_budget && tokens + cost > world_budget && !uids.is_empty() {
            continue;
        }
        tokens += cost;
        uids.push(entry.uid);
        // world_info_position：0 before / 1 after / 2 ANTop / 3 ANBottom /
        // 4 atDepth / 5 EMTop / 6 EMBottom / 7 outlet。未知值退回 before。
        match entry.position_number() {
            2 => buckets.an_top.insert(0, content),
            3 => buckets.an_bottom.insert(0, content),
            4 => depth.push((
                entry.depth.max(0) as usize,
                entry.role_name().to_string(),
                content,
            )),
            5 => buckets.em_before.insert(0, content),
            6 => buckets.em_after.insert(0, content),
            7 => buckets.outlet.insert(0, content),
            1 => buckets.after.insert(0, content),
            _ => buckets.before.insert(0, content),
        }
    }

    buckets.anchor_before = buckets.an_top.join("\n");
    buckets.anchor_after = buckets.an_bottom.join("\n");
    WorldScan {
        buckets,
        depth,
        activated: uids,
        tokens,
        timed,
    }
}
