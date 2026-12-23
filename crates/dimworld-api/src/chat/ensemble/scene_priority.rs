//! 群场景演员发言优先级与最近发言统计。

use super::*;

/// 群像导演给演员排序时看到的额外上下文。字段都可缺省：没有上下文时
/// [ctor_priority] 退回旧口径（点名 + 权重 + 上一句冷却 + 沉默加权）。
#[derive(Debug, Clone, Default)]
pub(crate) struct DirectorContext {
    /// 最近公开发言人，最新在前，最多 3 个；用于递减冷却。
    pub recent_speakers: Vec<String>,
    /// 聊天 header 里的角色认知，用于评估谁最该接“关于某人”的话头。
    pub beliefs: Vec<dimworld_domain::ActorBelief>,
    /// 演员这一拍的 beat 欲望 / 长期目标，用于和玩家话题做重合。
    pub wants: HashMap<String, String>,
    /// 玩家这一句明确点到的角色 id（被讨论者）；空表示没有特定对象。
    pub target_ids: Vec<String>,
}

/// 优先级拆解：每一项都能解释“为什么是他先说”。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ActorPriorityBreakdown {
    pub total: i32,
    pub mentioned: i32,
    pub weight: i32,
    pub order: i32,
    pub recency: i32,
    pub silence: i32,
    /// 认识被讨论者：信任高会帮腔/靠近，敌意高会质疑/拆台，都更容易接话。
    pub relational: i32,
    /// 当前 beat 欲望 / 长期目标与玩家话题的重合度。
    pub goal: i32,
}

fn topic_bigrams(text: &str) -> std::collections::HashSet<String> {
    const STOP: &str =
        "的了在是和与也就都而及或把被让给对从向为以于之着过呢吧啊吗呀嘛么这那个些们他她它我你您里";
    let mut out = std::collections::HashSet::new();
    let mut prev: Option<char> = None;
    let mut word = String::new();
    let flush_word = |word: &mut String, out: &mut std::collections::HashSet<String>| {
        let trimmed = std::mem::take(word);
        if trimmed.chars().count() >= 3 {
            out.insert(trimmed);
        }
    };
    for ch in text.to_lowercase().chars() {
        if ('\u{4e00}'..='\u{9fff}').contains(&ch) {
            flush_word(&mut word, &mut out);
            if STOP.contains(ch) {
                prev = None;
            } else {
                if let Some(previous) = prev
                    && previous != ch
                {
                    out.insert(format!("{previous}{ch}"));
                }
                prev = Some(ch);
            }
        } else {
            prev = None;
            if ch.is_alphanumeric() {
                word.push(ch);
            } else {
                flush_word(&mut word, &mut out);
            }
        }
    }
    flush_word(&mut word, &mut out);
    out
}

/// 话题重合奖励：共享 1 个有效二元组 +6，封顶 +12。
fn goal_topic_bonus(user_input: &str, want: &str) -> i32 {
    if user_input.trim().chars().count() < 2 || want.trim().chars().count() < 2 {
        return 0;
    }
    let input = topic_bigrams(user_input);
    if input.is_empty() {
        return 0;
    }
    let goal = topic_bigrams(want);
    if goal.is_empty() {
        return 0;
    }
    let shared = input.intersection(&goal).count() as i32;
    (shared * 6).clamp(0, 12)
}

fn relational_bonus(id: &str, context: &DirectorContext) -> i32 {
    context
        .target_ids
        .iter()
        .filter(|target| target.as_str() != id)
        .filter_map(|target| {
            context
                .beliefs
                .iter()
                .find(|belief| {
                    belief.actor_id.trim() == id && belief.target_id.trim() == target.as_str()
                })
                .map(|belief| {
                    let trust = belief.trust.clamp(-100, 100).abs();
                    if trust > 20 {
                        ((trust - 20) / 10).clamp(1, 8)
                    } else {
                        0
                    }
                })
        })
        .max()
        .unwrap_or(0)
}

fn recency_penalty(id: &str, last_speaker: Option<&str>, context: Option<&DirectorContext>) -> i32 {
    if let Some(context) = context
        && let Some(position) = context
            .recent_speakers
            .iter()
            .position(|speaker| speaker == id)
    {
        // 最近一句 -180，上一句 -125，再上一句 -70；更早不惩罚。
        return -(180 - position as i32 * 55).max(0);
    }
    if last_speaker == Some(id) { -180 } else { 0 }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn actor_priority_breakdown(
    group: &Group,
    user_input: &str,
    id: &str,
    name: &str,
    order: usize,
    last_speaker: Option<&str>,
    silence_turns: i32,
    context: Option<&DirectorContext>,
) -> ActorPriorityBreakdown {
    let mentioned = user_input.contains(name)
        || user_input.contains(&format!("@{name}"))
        || user_input.contains(id)
        || context.is_some_and(|ctx| ctx.target_ids.iter().any(|target| target == id));
    let weight = group
        .member_config
        .get(id)
        .map(|config| config.weight)
        .unwrap_or(1) as i32;
    // 没点名时别让同一个人永远拿第一拍；上一轮刚说过的人降权，
    // 但点名仍然能把他拉回来。
    let recency = recency_penalty(id, last_speaker, context);
    // 久未开口的人要能被推进焦点簇和接话位，否则十轮里只有两三个人轮流说话。
    // 12 条公开消息封顶，避免一个很早以前的发言者永久霸占优先级。
    let silence = silence_turns.clamp(0, 12) * 15;
    let mentioned_score = if mentioned { 1000 } else { 0 };
    let weight_score = weight * 10;
    let order_score = -(order as i32);
    let relational = context.map(|ctx| relational_bonus(id, ctx)).unwrap_or(0);
    let goal = context
        .and_then(|ctx| ctx.wants.get(id))
        .map(|want| goal_topic_bonus(user_input, want))
        .unwrap_or(0);
    let total =
        mentioned_score + weight_score + order_score + recency + silence + relational + goal;
    ActorPriorityBreakdown {
        total,
        mentioned: mentioned_score,
        weight: weight_score,
        order: order_score,
        recency,
        silence,
        relational,
        goal,
    }
}

#[cfg(test)]
pub(crate) fn actor_priority(
    group: &Group,
    user_input: &str,
    id: &str,
    name: &str,
    order: usize,
    last_speaker: Option<&str>,
    silence_turns: i32,
) -> i32 {
    actor_priority_breakdown(
        group,
        user_input,
        id,
        name,
        order,
        last_speaker,
        silence_turns,
        None,
    )
    .total
}

/// 最近 `max` 个不同的公开发言人（最新在前），用于递减冷却。
pub(crate) fn recent_public_speakers(
    chat: &ChatFile,
    cast_ids: &[String],
    max: usize,
) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for message in chat.messages.iter().rev() {
        if message.is_user || message.is_system || message.is_hidden() || !message.is_visible_to("")
        {
            continue;
        }
        if let Some(speaker) = message.speaker_id()
            && cast_ids.iter().any(|id| id == speaker)
            && !seen.iter().any(|known| known == speaker)
        {
            seen.push(speaker.to_string());
            if seen.len() >= max {
                break;
            }
        }
    }
    seen
}

/// 每个在场角色距上一次公开发言隔了多少条公开消息；从未发言给 99。
/// 用于把“久未开口的人”推回焦点，而不是每轮都由最近两三个人占满。
pub(crate) fn silence_turns_by_speaker(
    chat: &ChatFile,
    cast_ids: &[String],
) -> HashMap<String, i32> {
    let mut seen: HashMap<String, i32> = HashMap::new();
    let mut count = 0i32;
    for message in chat.messages.iter().rev() {
        if message.is_user || message.is_system || message.is_hidden() || !message.is_visible_to("")
        {
            continue;
        }
        if let Some(speaker) = message.speaker_id()
            && cast_ids.iter().any(|id| id == speaker)
            && !seen.contains_key(speaker)
        {
            seen.insert(speaker.to_string(), count);
        }
        count += 1;
    }
    cast_ids
        .iter()
        .map(|id| (id.clone(), seen.get(id).copied().unwrap_or(99)))
        .collect()
}

pub(crate) fn last_public_speaker(chat: &ChatFile) -> Option<String> {
    chat.messages
        .iter()
        .rev()
        .find(|message| {
            !message.is_user
                && !message.is_system
                && !message.is_hidden()
                && message.is_visible_to("")
        })
        .and_then(ChatMessage::speaker_id)
        .map(str::to_owned)
}

pub(crate) fn last_actor_used_action(chat: &ChatFile, speaker_id: &str) -> bool {
    chat.messages
        .iter()
        .rev()
        .find(|message| message.speaker_id() == Some(speaker_id))
        .map(|message| {
            let text = message.mes.trim_start();
            text.starts_with('（') || text.starts_with('(')
        })
        .unwrap_or(false)
}
