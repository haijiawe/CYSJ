//! 群聊场景的同拍并发名额计算与提示词准备。

use super::*;

/// 返回（完整回答名额，短接名额）。
pub(super) fn turn_limits(
    max_messages: usize,
    force_all_attempts: bool,
    short_reaction: bool,
    collective: bool,
    multi_mode: bool,
    addressed_len: usize,
) -> (usize, usize) {
    let full_limit = if force_all_attempts {
        max_messages
    } else if short_reaction {
        max_messages.min(1)
    } else if collective {
        max_messages.min(3)
    } else if multi_mode {
        1
    } else {
        match addressed_len {
            0 => 1,
            n => max_messages.min(n),
        }
    };
    let reaction_limit = if !force_all_attempts && !short_reaction {
        max_messages.saturating_sub(full_limit).min(2)
    } else {
        0
    };
    (full_limit, reaction_limit)
}

/// 选出同拍并发的演员下标与完整回答人数。
pub(super) fn select_parallel_slots(
    attempts: &[SceneActorPlan],
    force_all_attempts: bool,
    force_multi: bool,
    collective: bool,
    multi_mode: bool,
    max_messages: usize,
    addressed_len: usize,
) -> (Vec<usize>, usize) {
    let force_all_parallel = force_all_attempts;
    let full_slots: usize = if force_all_parallel {
        attempts.len()
    } else if collective {
        attempts.len().min(3)
    } else if addressed_len > 1 {
        addressed_len.min(3)
    } else {
        1
    };
    let mut selected: Vec<usize> = Vec::new();
    if force_all_parallel {
        selected.extend(0..attempts.len());
    } else {
        for (index, plan) in attempts.iter().enumerate() {
            if !plan.reaction_only && selected.len() < full_slots {
                selected.push(index);
            }
        }
    }
    if selected.is_empty() {
        selected.push(0);
    }
    let primary_count = selected.len();
    let max_reactions = if force_all_parallel {
        0
    } else if addressed_len == 0 {
        2
    } else {
        1
    };
    let max_total = if force_multi && multi_mode {
        max_messages
    } else {
        max_messages.min(3)
    };
    let mut reaction_slots = max_total.saturating_sub(primary_count).min(max_reactions);
    if reaction_slots == 0 && attempts.len() > selected.len() && max_messages > primary_count {
        reaction_slots = 1;
    }
    if let Some(index) = attempts.iter().position(|plan| plan.reaction_required)
        && !selected.contains(&index)
        && selected.len() < primary_count + reaction_slots
    {
        selected.push(index);
    }
    for (index, _) in attempts.iter().enumerate() {
        if selected.len() >= primary_count + reaction_slots {
            break;
        }
        if selected.contains(&index) {
            continue;
        }
        selected.push(index);
    }
    (selected, primary_count)
}

/// 为短接演员和主接话人追加同拍提示词。
pub(super) fn apply_parallel_prompts(
    attempts: &mut [SceneActorPlan],
    selected: &[usize],
    primary_count: usize,
    baton_id: &str,
) {
    let mut forced_reaction = selected
        .iter()
        .skip(primary_count)
        .any(|&index| attempts[index].reaction_required);
    for &index in selected.iter().skip(primary_count) {
        attempts[index].reaction_only = true;
        if !forced_reaction {
            attempts[index].reaction_required = true;
            forced_reaction = true;
        }
        let required = attempts[index].reaction_required;
        let note = if required {
            "[同时发生] 这一拍几个人同时开口。你不是被点名的人，必须给一个即时反应：一句能接住话头的短话（60字以内），可以带一个具体动作；不要回答整段问题，不要总结，不能 pass。"
        } else {
            "[同时发生] 这一拍几个人同时开口。你不是被点名的人，有即时反应就给一个（一句60字以内、能接住话头的短话，或一个动作）；没有就 pass。不要回答整段问题，不要总结。"
        };
        let at = attempts[index].request.messages.len().saturating_sub(1);
        attempts[index]
            .request
            .messages
            .insert(at, InMessage::new("system", note));
    }
    for &index in selected.iter().take(primary_count) {
        if attempts[index].id != baton_id {
            continue;
        }
        let at = attempts[index].request.messages.len().saturating_sub(1);
        attempts[index].request.messages.insert(
            at,
            InMessage::new(
                "system",
                "[同时发生] 这一拍你先开口。你只说自己这一句，不要等别人，也不要替别人收尾。",
            ),
        );
    }
}
/// 等待主接话人第一段正文或 6 秒超时，生成后续抢话用的上下文。
pub(super) async fn wait_baton_context(
    progress_rx: &mut tokio::sync::watch::Receiver<String>,
    baton_name: &str,
) -> String {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(6_000);
    let heard;
    let mut baton_closed = false;
    loop {
        let current = progress_rx.borrow().clone();
        if current.chars().count() >= 8 {
            heard = current;
            break;
        }
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            heard = current;
            break;
        }
        match tokio::time::timeout(remaining, progress_rx.changed()).await {
            Ok(Ok(())) => continue,
            Ok(Err(_)) => {
                baton_closed = true;
                heard = progress_rx.borrow().clone();
                break;
            }
            Err(_) => {
                heard = progress_rx.borrow().clone();
                break;
            }
        }
    }
    if !heard.trim().is_empty() {
        let clipped: String = heard.chars().take(160).collect();
        format!(
            "[同拍已开口] 主接话人{}刚说到：「{}」（可能还没说完）。你听见了这一段，可以接话、插话或改口；只写你此刻的一句，不要复述，也不要替 TA 说完。",
            baton_name, clipped
        )
    } else if baton_closed {
        format!(
            "[同拍已开口] 主接话人{}这一拍没有先开口。你可以接话；你还没听见 TA 的具体内容，不要引用或猜测 TA 说了什么，只回应玩家或你看见的动作。",
            baton_name
        )
    } else {
        format!(
            "[同拍已开口] 主接话人{}还在组织语言，尚未说出一句。你可以先接或抢话；你还没听见 TA 的具体内容，不要引用或猜测 TA 说了什么，只回应玩家或你看见的动作。",
            baton_name
        )
    }
}
