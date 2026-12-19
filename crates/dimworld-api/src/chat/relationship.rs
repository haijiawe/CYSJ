//! 角色关系变化：对比前后两份认知，生成可审计的变化记录并追加到聊天 header。
//!
//! 纯计算部分只吃两个 `Vec<ActorBelief>`，方便单测；写入口只有
//! [`commit_beliefs`]，手动保存、场景推断、记忆抽取都走同一条路径。

use dimworld_domain::{ActorBelief, ChatFile, RelationshipChange};
use std::collections::HashMap;

const MAX_TEXT_CHARS: usize = 160;

fn clip(value: &str, max_chars: usize) -> String {
    let trimmed = value.trim();
    let mut out: String = trimmed.chars().take(max_chars).collect();
    if trimmed.chars().count() > max_chars {
        out.push('…');
    }
    out
}

fn key(actor_id: &str, target_id: &str) -> (String, String) {
    (actor_id.trim().to_string(), target_id.trim().to_string())
}

fn same_belief(left: &ActorBelief, right: &ActorBelief) -> bool {
    left.attitude.trim() == right.attitude.trim()
        && left.trust.clamp(-100, 100) == right.trust.clamp(-100, 100)
        && left.notes.trim() == right.notes.trim()
        && left
            .knows
            .iter()
            .map(|item| item.trim())
            .filter(|item| !item.is_empty())
            .eq(right
                .knows
                .iter()
                .map(|item| item.trim())
                .filter(|item| !item.is_empty()))
}

/// 对比前后两份角色认知，返回发生变化的条目（新形成 / 变化 / 移除）。
///
/// 只记录真实差异：空白、字段顺序、重复空 knows 不算变化；trust 按 -100..100 截断后比较。
pub(crate) fn diff_beliefs(
    before: &[ActorBelief],
    after: &[ActorBelief],
    now_ms: u64,
    source: &str,
) -> Vec<RelationshipChange> {
    let before_by_key: HashMap<(String, String), &ActorBelief> = before
        .iter()
        .filter(|belief| !belief.is_empty())
        .map(|belief| (key(&belief.actor_id, &belief.target_id), belief))
        .collect();
    let mut seen: HashMap<(String, String), ()> = HashMap::new();
    let mut changes = Vec::new();

    for belief in after.iter().filter(|belief| !belief.is_empty()) {
        let belief_key = key(&belief.actor_id, &belief.target_id);
        if seen.insert(belief_key.clone(), ()).is_some() {
            continue;
        }
        let trust = belief.trust.clamp(-100, 100);
        let attitude = clip(&belief.attitude, MAX_TEXT_CHARS);
        match before_by_key.get(&belief_key) {
            None => changes.push(RelationshipChange {
                at_ms: now_ms,
                source: source.to_string(),
                kind: "formed".into(),
                actor_id: belief_key.0.clone(),
                target_id: belief_key.1.clone(),
                before_trust: 0,
                after_trust: trust,
                trust_delta: trust,
                before_attitude: String::new(),
                after_attitude: attitude.clone(),
                summary: if attitude.is_empty() {
                    format!("形成对 {} 的认知：信任 {trust}", belief_key.1)
                } else {
                    format!("形成对 {} 的认知：信任 {trust}，{attitude}", belief_key.1)
                },
            }),
            Some(previous) if same_belief(previous, belief) => {}
            Some(previous) => {
                let before_trust = previous.trust.clamp(-100, 100);
                let trust_delta = trust - before_trust;
                let before_attitude = clip(&previous.attitude, MAX_TEXT_CHARS);
                let summary = if trust_delta != 0 {
                    let direction = if trust_delta > 0 { "+" } else { "" };
                    if attitude.is_empty() || attitude == before_attitude {
                        format!(
                            "对 {} 信任 {before_trust}→{trust}（{direction}{trust_delta}）",
                            belief_key.1
                        )
                    } else {
                        format!(
                            "对 {} 信任 {before_trust}→{trust}（{direction}{trust_delta}）；态度：{attitude}",
                            belief_key.1
                        )
                    }
                } else if attitude != before_attitude {
                    format!("对 {} 态度更新：{attitude}", belief_key.1)
                } else {
                    format!("对 {} 的认知备注/所知更新", belief_key.1)
                };
                changes.push(RelationshipChange {
                    at_ms: now_ms,
                    source: source.to_string(),
                    kind: "shift".into(),
                    actor_id: belief_key.0.clone(),
                    target_id: belief_key.1.clone(),
                    before_trust,
                    after_trust: trust,
                    trust_delta,
                    before_attitude,
                    after_attitude: attitude,
                    summary,
                });
            }
        }
    }

    for (belief_key, previous) in &before_by_key {
        if seen.contains_key(belief_key) {
            continue;
        }
        let trust = previous.trust.clamp(-100, 100);
        changes.push(RelationshipChange {
            at_ms: now_ms,
            source: source.to_string(),
            kind: "removed".into(),
            actor_id: belief_key.0.clone(),
            target_id: belief_key.1.clone(),
            before_trust: trust,
            after_trust: 0,
            trust_delta: -trust,
            before_attitude: clip(&previous.attitude, MAX_TEXT_CHARS),
            after_attitude: String::new(),
            summary: format!("移除对 {} 的认知（原信任 {trust}）", belief_key.1),
        });
    }
    // 移除项按原顺序输出，保证同一输入结果稳定。
    changes.sort_by_key(|change| {
        (
            change.at_ms,
            change.actor_id.clone(),
            change.target_id.clone(),
            change.kind.clone(),
        )
    });
    changes
}

/// 用新认知替换聊天里的角色认知，并把差异追加进关系变化记录。
/// 返回本次产生的变化（无变化为空）。
pub(crate) fn commit_beliefs(
    chat: &mut ChatFile,
    next: &[ActorBelief],
    source: &str,
    now_ms: u64,
) -> Vec<RelationshipChange> {
    let before = chat.actor_beliefs();
    let changes = diff_beliefs(&before, next, now_ms, source);
    chat.set_actor_beliefs(next);
    chat.append_relationship_changes(&changes);
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn belief(actor: &str, target: &str, trust: i32, attitude: &str) -> ActorBelief {
        ActorBelief {
            actor_id: actor.into(),
            target_id: target.into(),
            attitude: attitude.into(),
            trust,
            knows: Vec::new(),
            notes: String::new(),
        }
    }

    #[test]
    fn diff_reports_formed_shift_and_removed() {
        let before = vec![
            belief("shen", "user", 20, "观望"),
            belief("shen", "guide", 30, "客气"),
        ];
        let after = vec![
            belief("shen", "user", 45, "信任"),
            belief("shen", "newcomer", -10, "戒备"),
        ];
        let changes = diff_beliefs(&before, &after, 1000, "manual");
        let kinds: Vec<(&str, &str, &str)> = changes
            .iter()
            .map(|change| {
                (
                    change.kind.as_str(),
                    change.actor_id.as_str(),
                    change.target_id.as_str(),
                )
            })
            .collect();
        assert!(kinds.contains(&("shift", "shen", "user")));
        assert!(kinds.contains(&("formed", "shen", "newcomer")));
        assert!(kinds.contains(&("removed", "shen", "guide")));
        let shift = changes
            .iter()
            .find(|change| change.kind == "shift")
            .expect("shift");
        assert_eq!(shift.before_trust, 20);
        assert_eq!(shift.after_trust, 45);
        assert_eq!(shift.trust_delta, 25);
        assert_eq!(shift.source, "manual");
    }

    #[test]
    fn diff_ignores_trims_and_trust_clamp_noise() {
        let mut before = vec![belief("shen", "user", 20, "观望")];
        before[0].knows = vec![" ".into(), "门后".into()];
        let mut after = vec![belief("shen", "user", 120, " 观望 ")];
        after[0].knows = vec!["门后".into(), "".into()];
        let changes = diff_beliefs(&before, &after, 1, "auto_scene");
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, "shift");
        assert_eq!(changes[0].after_trust, 100);
    }

    #[test]
    fn commit_appends_log_and_caps_history() {
        let mut chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: Vec::new(),
            timing_len_hint: None,
        };
        for step in 0..dimworld_domain::RELATIONSHIP_LOG_LIMIT + 5 {
            let next = vec![belief("shen", "user", step as i32, "观察")];
            let changes = commit_beliefs(&mut chat, &next, "auto_scene", step as u64);
            assert_eq!(changes.len(), 1);
        }
        let log = chat.relationship_log();
        assert_eq!(log.len(), dimworld_domain::RELATIONSHIP_LOG_LIMIT);
        assert_eq!(
            log.last().map(|item| item.after_trust),
            Some((dimworld_domain::RELATIONSHIP_LOG_LIMIT + 4) as i32)
        );
        assert_eq!(
            chat.actor_beliefs()[0].trust,
            (dimworld_domain::RELATIONSHIP_LOG_LIMIT + 4) as i32
        );
    }
}
