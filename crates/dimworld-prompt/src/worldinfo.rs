// 从 lib.rs 拆出：世界书关键词匹配、概率与扫描。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

pub(crate) fn flag(value: &Option<serde_json::Value>, default: bool) -> bool {
    value.as_ref().and_then(|v| v.as_bool()).unwrap_or(default)
}

/// 在已经准备好大小写的文本上做匹配：调用方负责把 hay/needle 都转成小写
/// （或都保持原样）。热路径里 hay 是整段扫描文本，不能每个关键词都重新
/// `to_lowercase()` 一次。
pub(crate) fn contains_prepared(hay: &str, needle: &str, whole_words: bool) -> bool {
    if needle.is_empty() {
        return false;
    }
    if !whole_words {
        return hay.contains(needle);
    }
    match hay.find(needle) {
        Some(idx) => {
            let before_ok =
                idx == 0
                    || !hay[..idx]
                        .chars()
                        .next_back()
                        .map(|c| c.is_alphanumeric() || c == '_')
                        .unwrap_or(false);
            let end = idx + needle.len();
            let after_ok =
                end >= hay.len()
                    || !hay[end..]
                        .chars()
                        .next()
                        .map(|c| c.is_alphanumeric() || c == '_')
                        .unwrap_or(false);
            before_ok && after_ok
        }
        None => false,
    }
}

pub(crate) fn entry_primary_match(
    entry: &WorldInfoEntry,
    scan: &ScanTexts,
    char_name: &str,
    user_name: &str,
) -> bool {
    if entry.constant {
        return true;
    }
    if entry.key.is_empty() {
        return false;
    }
    let case_sensitive = flag(&entry.case_sensitive, false);
    let whole_words = flag(&entry.match_whole_words, false);
    entry.key.iter().any(|key| {
        let key = apply_macros(key, char_name, user_name);
        scan.entry_contains(entry, &key, case_sensitive, whole_words)
    })
}

pub(crate) fn secondary_match(
    entry: &WorldInfoEntry,
    scan: &ScanTexts,
    char_name: &str,
    user_name: &str,
) -> bool {
    if !entry.selective || entry.keysecondary.is_empty() {
        return true;
    }
    let case_sensitive = flag(&entry.case_sensitive, false);
    let whole_words = flag(&entry.match_whole_words, false);
    let mut any = false;
    let mut all = true;
    for key in &entry.keysecondary {
        let key = apply_macros(key, char_name, user_name);
        let matched = scan.entry_contains(entry, &key, case_sensitive, whole_words);
        any |= matched;
        all &= matched;
    }
    // 与 world_info_logic 的数值约定一致：
    // 0=AND_ANY, 1=NOT_ALL, 2=NOT_ANY, 3=AND_ALL。
    match entry.selective_logic {
        1 => !all,
        2 => !any,
        3 => all,
        _ => any,
    }
}

pub(crate) fn entry_triggers(
    entry: &WorldInfoEntry,
    scan: &ScanTexts,
    char_name: &str,
    user_name: &str,
) -> bool {
    // constant 条目先于主键/次级键直接激活，不该被 secondary 拦下。
    entry.constant
        || (entry_primary_match(entry, scan, char_name, user_name)
            && secondary_match(entry, scan, char_name, user_name))
}

pub(crate) fn primary_key_score(
    entry: &WorldInfoEntry,
    scan: &ScanTexts,
    char_name: &str,
    user_name: &str,
) -> usize {
    let case_sensitive = flag(&entry.case_sensitive, false);
    let whole_words = flag(&entry.match_whole_words, false);
    entry
        .key
        .iter()
        .filter(|key| {
            let key = apply_macros(key, char_name, user_name);
            scan.entry_contains(entry, &key, case_sensitive, whole_words)
        })
        .count()
}

pub(crate) fn secondary_key_score(
    entry: &WorldInfoEntry,
    scan: &ScanTexts,
    char_name: &str,
    user_name: &str,
) -> usize {
    let case_sensitive = flag(&entry.case_sensitive, false);
    let whole_words = flag(&entry.match_whole_words, false);
    entry
        .keysecondary
        .iter()
        .filter(|key| {
            let key = apply_macros(key, char_name, user_name);
            scan.entry_contains(entry, &key, case_sensitive, whole_words)
        })
        .count()
}

/// 分组评分用的匹配分数。负逻辑只贡献主键分，正逻辑按同一套规则合并。
pub(crate) fn match_score(
    entry: &WorldInfoEntry,
    scan: &ScanTexts,
    char_name: &str,
    user_name: &str,
) -> usize {
    let primary = primary_key_score(entry, scan, char_name, user_name);
    let secondary = secondary_key_score(entry, scan, char_name, user_name);
    if entry.selective && !entry.keysecondary.is_empty() {
        match entry.selective_logic {
            0 => primary + secondary,
            3 if secondary == entry.keysecondary.len() => primary + secondary,
            _ => primary,
        }
    } else {
        primary
    }
}

pub(crate) fn entry_groups(entry: &WorldInfoEntry) -> Vec<String> {
    entry
        .group
        .split(',')
        .map(str::trim)
        .filter(|g| !g.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

/// 固定种子 + 可选 nonce。
/// `nonce = 0` 时同一轮输入可复现；`nonce != 0` 时每次生成换一组概率结果，
/// 对应既有规则那种"每次重新掷一次"的手感。
pub(crate) fn probability_seed(base: &str, entries: &[WorldInfoEntry], nonce: u64) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    if nonce != 0 {
        for byte in nonce.to_le_bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    for byte in base.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    for entry in entries {
        for byte in entry.uid.to_le_bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        for byte in entry.content.bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    hash
}

pub(crate) fn splitmix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e3779b97f4a7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

pub(crate) fn probability_passes(entry: &WorldInfoEntry, seed: u64, round: usize) -> bool {
    if !entry.use_probability || entry.probability >= 100 {
        return true;
    }
    if entry.probability <= 0 {
        return false;
    }
    let roll = (splitmix64(
        seed ^ (entry.uid.wrapping_mul(0x9e3779b97f4a7c15))
            ^ (round as u64).wrapping_mul(0xd1b54a32d192ed03),
    ) % 100) as i64;
    roll < entry.probability
}

pub(crate) fn entry_group_weight(entry: &WorldInfoEntry) -> i64 {
    if entry.group_weight <= 0 {
        100
    } else {
        entry.group_weight
    }
}

pub(crate) fn entry_scan_depth(entry: &WorldInfoEntry, default_depth: usize) -> usize {
    match &entry.scan_depth {
        Some(serde_json::Value::Number(value)) => value
            .as_u64()
            .map(|value| value as usize)
            .unwrap_or(default_depth),
        Some(serde_json::Value::String(value)) => value.parse().unwrap_or(default_depth),
        _ => default_depth,
    }
}

pub(crate) fn scan_text(chat: &[ChatMessage], depth: usize, user_input: &str) -> String {
    let start = chat.len().saturating_sub(depth);
    let mut text = String::new();
    for message in &chat[start..] {
        text.push_str(message.active_text());
        text.push('\n');
    }
    text.push_str(user_input);
    text
}

/// 按条目自己的 `scanDepth` 扫描聊天；0 表示只看本轮输入，超过聊天长度按全量。
/// 每轮只按实际需要的深度建一次字符串，避免每个条目重复拼历史。
pub(crate) struct ScanTexts {
    pub(crate) default_depth: usize,
    pub(crate) cap: usize,
    /// 每个深度只存一份原文，以及一份按需生成的小写副本。
    pub(crate) texts: BTreeMap<usize, String>,
    lowered: BTreeMap<usize, String>,
    /// 只有带条目级额外文本（触发词/额外提示）的条目才单独存：
    /// (原文, 小写副本)。旧实现给每个条目都 clone 一份整段扫描文本，
    /// 条目越多、扫描越深，纯浪费的内存与分配就越多。
    extras: BTreeMap<u64, (String, String)>,
}

impl ScanTexts {
    fn new(
        chat: &[ChatMessage],
        user_input: &str,
        recursion_text: &str,
        entries: &[WorldInfoEntry],
        default_depth: usize,
        extra: &WorldInfoExtra,
    ) -> Self {
        let cap = chat.len();
        let default_depth = default_depth.min(cap);
        let mut depths: HashSet<usize> = HashSet::from([default_depth]);
        for entry in entries {
            depths.insert(entry_scan_depth(entry, default_depth).min(cap));
        }
        let mut texts = BTreeMap::new();
        let mut lowered = BTreeMap::new();
        for depth in depths {
            let mut text = scan_text(chat, depth, user_input);
            if !recursion_text.is_empty() {
                text.push('\n');
                text.push_str(recursion_text);
            }
            lowered.insert(depth, text.to_lowercase());
            texts.insert(depth, text);
        }
        let mut extras = BTreeMap::new();
        for entry in entries {
            let extra_text = extra.for_entry(entry);
            if !extra_text.is_empty() {
                let lower = extra_text.to_lowercase();
                extras.insert(entry.uid, (extra_text, lower));
            }
        }
        Self {
            default_depth,
            cap,
            texts,
            lowered,
            extras,
        }
    }

    fn depth_of(&self, entry: &WorldInfoEntry) -> usize {
        entry_scan_depth(entry, self.default_depth).min(self.cap)
    }

    /// 对某条目做一次关键词匹配：大小写不敏感时在与条目同深度的小写副本上
    /// 直接查，整段文本只小写一次；关键词只小写自己这一小段。
    fn entry_contains(
        &self,
        entry: &WorldInfoEntry,
        key: &str,
        case_sensitive: bool,
        whole_words: bool,
    ) -> bool {
        if key.is_empty() {
            return false;
        }
        let depth = self.depth_of(entry);
        let (base, extra): (&str, Option<&str>) = if case_sensitive {
            (
                self.texts.get(&depth).map(String::as_str).unwrap_or(""),
                self.extras.get(&entry.uid).map(|(orig, _)| orig.as_str()),
            )
        } else {
            (
                self.lowered.get(&depth).map(String::as_str).unwrap_or(""),
                self.extras.get(&entry.uid).map(|(_, lower)| lower.as_str()),
            )
        };
        if case_sensitive {
            if contains_prepared(base, key, whole_words) {
                return true;
            }
            return extra.is_some_and(|text| contains_prepared(text, key, whole_words));
        }
        // 关键词通常很短，单独小写一次即可；只有含非 ASCII 大写时才需要分配，
        // 纯 ASCII 关键词走 to_ascii_lowercase 也只是一次小拷贝，逻辑简单优先。
        let needle = key.to_lowercase();
        if contains_prepared(base, &needle, whole_words) {
            return true;
        }
        extra.is_some_and(|text| contains_prepared(text, &needle, whole_words))
    }
}

/// 一轮世界书扫描的公共输入。递归的每一层这些值都一样，聚合起来免得
/// 每次调用都要摆 8 个位置参数。
#[derive(Clone, Copy)]
pub(crate) struct WorldScanInput<'a, 'b> {
    pub(crate) entries: &'a [WorldInfoEntry],
    pub(crate) chat: &'a [ChatMessage],
    pub(crate) user_input: &'a str,
    pub(crate) char_name: &'a str,
    pub(crate) user_name: &'a str,
    pub(crate) settings: &'a PromptSettings,
    pub(crate) extra: &'a WorldInfoExtra<'b>,
}

pub(crate) fn filter_inclusion_groups(
    candidates: &mut Vec<usize>,
    input: &WorldScanInput<'_, '_>,
    active: &HashSet<usize>,
    scan: &ScanTexts,
    seed: u64,
) {
    let WorldScanInput {
        entries,
        char_name,
        user_name,
        settings,
        ..
    } = *input;
    if candidates.len() < 2 {
        return;
    }
    let active_groups: HashSet<String> = active
        .iter()
        .flat_map(|idx| entry_groups(&entries[*idx]))
        .collect();
    let mut group_names: Vec<String> = candidates
        .iter()
        .flat_map(|idx| entry_groups(&entries[*idx]))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    group_names.sort();

    for group in group_names {
        let mut group_entries: Vec<usize> = candidates
            .iter()
            .copied()
            .filter(|idx| entry_groups(&entries[*idx]).iter().any(|g| g == &group))
            .collect();
        if group_entries.len() < 2 {
            continue;
        }
        if active_groups.contains(&group) {
            // 该组已经在前一轮激活，当前轮所有候选都让位。
            candidates.retain(|idx| !group_entries.contains(idx));
            continue;
        }

        // 1) groupOverride：优先级最高的条目直接获胜。
        let priorities: Vec<usize> = group_entries
            .iter()
            .copied()
            .filter(|idx| entries[*idx].group_override)
            .collect();
        if let Some(winner) = priorities.into_iter().max_by(|a, b| {
            entries[*a]
                .order
                .cmp(&entries[*b].order)
                .then_with(|| entries[*b].uid.cmp(&entries[*a].uid))
        }) {
            group_entries.retain(|idx| *idx != winner);
            candidates.retain(|idx| !group_entries.contains(idx));
            continue;
        }

        // 2) 分组评分：同组里保留匹配分最高的一批；只有开启评分的条目不参与淘汰。
        let use_scoring = settings.use_group_scoring
            || group_entries
                .iter()
                .any(|idx| flag(&entries[*idx].use_group_scoring, false));
        if use_scoring {
            let scores: Vec<(usize, usize)> = group_entries
                .iter()
                .map(|idx| {
                    (
                        *idx,
                        match_score(&entries[*idx], scan, char_name, user_name),
                    )
                })
                .collect();
            let max_score = scores.iter().map(|(_, score)| *score).max().unwrap_or(0);
            let losers: Vec<usize> = scores
                .into_iter()
                .filter(|(idx, score)| {
                    flag(&entries[*idx].use_group_scoring, settings.use_group_scoring)
                        && *score < max_score
                })
                .map(|(idx, _)| idx)
                .collect();
            group_entries.retain(|idx| !losers.contains(idx));
            candidates.retain(|idx| !losers.contains(idx));
        }

        // 3) 没有 override 的组按 groupWeight 加权随机；没有权重的旧条目按 100。
        if group_entries.len() > 1 {
            let total_weight: i64 = group_entries
                .iter()
                .map(|idx| entry_group_weight(&entries[*idx]))
                .sum();
            if total_weight > 0 {
                let roll = (splitmix64(seed ^ group.len() as u64) % total_weight as u64) as i64;
                let mut current = 0i64;
                let mut winner = *group_entries.last().unwrap();
                for idx in &group_entries {
                    current += entry_group_weight(&entries[*idx]);
                    if roll < current {
                        winner = *idx;
                        break;
                    }
                }
                group_entries.retain(|idx| *idx != winner);
                candidates.retain(|idx| !group_entries.contains(idx));
            }
        }
    }
}

pub(crate) fn scan_world_info<'a>(
    input: WorldScanInput<'a, '_>,
    timed: &mut TimedWorldInfo,
) -> Vec<&'a WorldInfoEntry> {
    let WorldScanInput {
        entries,
        chat,
        user_input,
        settings,
        ..
    } = input;
    let seed = probability_seed(
        &scan_text(chat, settings.scan_depth, user_input),
        entries,
        settings.world_info_roll_nonce,
    );
    let base_timed = timed.clone();
    let mut best_timed = base_timed.clone();
    let mut best = scan_world_info_once(&input, settings.scan_depth, seed, &mut best_timed);
    if settings.min_activations > 0 {
        let max_depth = if settings.min_activations_depth_max > 0 {
            settings.min_activations_depth_max.min(chat.len())
        } else {
            chat.len()
        };
        let mut depth = settings.scan_depth.saturating_add(1);
        // 最坏情况（激活数永远达不到 min_activations）以前会把深度从
        // scan_depth+1 一路逐层 +1 扫到 chat.len()，每次都是整轮条目扫描。
        // 这里保留前 4 次逐层探测，之后步长翻倍（1,2,4,8…）并设硬上限，
        // 把最坏扫描次数从 O(会话长度) 压到常数级；挑到的深度仍满足
        // min_activations，只是可能比理论最小深度略深、上下文略多几条。
        const MAX_MIN_ACTIVATION_PROBES: usize = 12;
        let mut step = 1usize;
        let mut probes = 0usize;
        while best.len() < settings.min_activations
            && depth <= max_depth
            && probes < MAX_MIN_ACTIVATION_PROBES
        {
            let mut trial_timed = base_timed.clone();
            let trial = scan_world_info_once(&input, depth, seed, &mut trial_timed);
            if trial.len() > best.len() {
                best = trial;
                best_timed = trial_timed;
            }
            if best.len() >= settings.min_activations {
                break;
            }
            depth = depth.saturating_add(step);
            probes += 1;
            if probes >= 4 {
                step = step.saturating_mul(2);
            }
        }
    }
    *timed = best_timed;
    best
}

pub(crate) fn scan_world_info_once<'a>(
    input: &WorldScanInput<'a, '_>,
    scan_depth: usize,
    seed: u64,
    timed: &mut TimedWorldInfo,
) -> Vec<&'a WorldInfoEntry> {
    let WorldScanInput {
        entries,
        chat,
        user_input,
        char_name,
        user_name,
        settings,
        extra,
    } = *input;
    let recursive = settings.recursive_world_info;
    let delayed_levels: Vec<usize> = entries
        .iter()
        .map(WorldInfoEntry::delay_until_recursion_level)
        .filter(|level| *level > 0)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let max_rounds = if recursive || !delayed_levels.is_empty() {
        settings
            .max_recursion_steps
            .max(delayed_levels.len())
            .max(1)
    } else {
        0
    };
    let current_len = settings.world_info_timing.current_len;
    timed.prune(current_len);
    let mut active: Vec<usize> = Vec::new();
    let mut active_set: HashSet<usize> = HashSet::new();
    let mut newly_activated: Vec<u64> = Vec::new();
    let mut failed_probability: HashSet<usize> = HashSet::new();
    let mut recursion_text = String::new();

    // sticky 条目先无条件放回；它不重新触发概率，也不重置计时。
    for (idx, entry) in entries.iter().enumerate() {
        if entry.is_enabled() && timed.is_sticky(entry.uid, current_len) {
            active.push(idx);
            active_set.insert(idx);
            if !entry.prevent_recursion {
                let content = apply_macros(&entry.content, char_name, user_name);
                recursion_text.push_str(&content);
                recursion_text.push('\n');
            }
        }
    }

    for round in 0..=max_rounds {
        let current_delay_level = if round == 0 {
            0
        } else {
            delayed_levels
                .get((round - 1).min(delayed_levels.len().saturating_sub(1)))
                .copied()
                .unwrap_or(0)
        };
        let has_more_delay_levels = !delayed_levels.is_empty() && round < delayed_levels.len();
        let scan = ScanTexts::new(
            chat,
            user_input,
            &recursion_text,
            entries,
            scan_depth,
            extra,
        );
        let mut candidates: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(idx, entry)| {
                let delay_level = entry.delay_until_recursion_level();
                entry.is_enabled()
                    && !active_set.contains(idx)
                    && !failed_probability.contains(idx)
                    && !(round > 0 && entry.exclude_recursion)
                    && !(delay_level > 0 && (round == 0 || delay_level > current_delay_level))
                    && !(entry.delay > 0 && current_len < entry.delay as usize)
                    && !timed.is_cooling(entry.uid, current_len)
                    && (settings.vectorized_world_info.contains(&entry.uid)
                        || entry_triggers(entry, &scan, char_name, user_name))
            })
            .map(|(idx, _)| idx)
            .collect();
        if candidates.is_empty() {
            if has_more_delay_levels {
                continue;
            }
            break;
        }
        candidates.sort_by_key(|idx| (entries[*idx].order, entries[*idx].uid));
        filter_inclusion_groups(
            &mut candidates,
            input,
            &active_set,
            &scan,
            seed ^ round as u64,
        );

        let mut added_this_round = false;
        for idx in candidates {
            let entry = &entries[idx];
            if !settings.vectorized_world_info.contains(&entry.uid)
                && !probability_passes(entry, seed, round)
            {
                failed_probability.insert(idx);
                continue;
            }
            active_set.insert(idx);
            active.push(idx);
            newly_activated.push(entry.uid);
            added_this_round = true;
            if !entry.prevent_recursion {
                let content = apply_macros(&entry.content, char_name, user_name);
                recursion_text.push_str(&content);
                recursion_text.push('\n');
            }
        }
        if !added_this_round && !has_more_delay_levels {
            break;
        }
        if !recursive && delayed_levels.is_empty() {
            break;
        }
    }

    let collected: Vec<&WorldInfoEntry> = active.into_iter().map(|idx| &entries[idx]).collect();
    timed.record(
        entries,
        &newly_activated,
        settings
            .world_info_timing
            .after_len
            .max(settings.world_info_timing.current_len),
    );
    collected
}
