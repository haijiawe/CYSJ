//! Agent 目标状态：从只追加事件里折出“还要不要继续下一轮”。
//!
//! 这一层不跑模型、不起计时器、不读时钟。目标状态只是三件事：创建、
//! 每轮开跑前的继续、结束；`fold_goal` 从事件重新算出当前状态，因此
//! 进程重启不会把目标弄丢。上界 `max_rounds` 在这里检查，不交给调用方。

use serde::{Deserialize, Serialize};

pub const GOAL_CREATED: &str = "created";
pub const GOAL_CONTINUED: &str = "continued";
pub const GOAL_ENDED: &str = "ended";
pub const GOAL_KINDS: &[&str] = &[GOAL_CREATED, GOAL_CONTINUED, GOAL_ENDED];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    Active,
    Complete,
    Blocked,
    Cancelled,
    Exhausted,
}

impl GoalStatus {
    pub fn is_open(self) -> bool {
        matches!(self, Self::Active)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Goal {
    pub id: String,
    pub text: String,
    pub max_rounds: usize,
    pub rounds: usize,
    pub status: GoalStatus,
    /// 每次状态变更 +1。写入方带上自己读到的 revision，不一致就拒绝，
    /// 避免两个驱动循环同时把同一轮跑两遍。
    #[serde(default)]
    pub revision: u64,
}

impl Goal {
    pub fn new(
        id: impl Into<String>,
        text: impl Into<String>,
        max_rounds: usize,
    ) -> Result<Self, String> {
        let id = id.into();
        let text = text.into();
        if id.trim().is_empty() {
            return Err("目标 id 不能为空".into());
        }
        if text.trim().is_empty() {
            return Err("目标文本不能为空".into());
        }
        if max_rounds == 0 {
            return Err("max_rounds 必须大于 0".into());
        }
        Ok(Self {
            id,
            text,
            max_rounds,
            rounds: 0,
            status: GoalStatus::Active,
            revision: 0,
        })
    }

    /// 调用方给出的期望版本是否仍是最新。`None` 表示不校验。
    pub fn matches_revision(&self, expected: Option<u64>) -> bool {
        expected.map_or(true, |expected| expected == self.revision)
    }

    /// 带版本校验的状态变更。版本不一致返回冲突描述，调用方不应写事件。
    pub fn check_revision(&self, expected: Option<u64>) -> Result<(), String> {
        if self.matches_revision(expected) {
            return Ok(());
        }
        Err(format!(
            "目标版本冲突：期望 revision {}，当前是 {}（可能已有另一个驱动循环先改过）",
            expected.unwrap_or_default(),
            self.revision
        ))
    }

    pub fn is_open(&self) -> bool {
        self.status.is_open()
    }

    /// 还允许再跑一轮吗？到上界时返回 Exhausted，而不是让调用方自己数。
    pub fn next_action(&self) -> GoalAction {
        if !self.status.is_open() {
            return GoalAction::Stop {
                reason: stop_reason(self.status),
            };
        }
        if self.rounds >= self.max_rounds {
            return GoalAction::Stop {
                reason: GoalStatus::Exhausted,
            };
        }
        GoalAction::Continue {
            round: self.rounds + 1,
        }
    }

    /// 记一轮“开跑之前”的继续。调用方在真正花掉这一轮之前写事件。
    pub fn continued(&self) -> Result<Self, String> {
        match self.next_action() {
            GoalAction::Continue { round } => Ok(Self {
                rounds: round,
                revision: self.revision + 1,
                ..self.clone()
            }),
            GoalAction::Stop { reason } => Err(format!("目标不能再继续: {reason:?}")),
        }
    }

    pub fn ended(&self, status: GoalStatus, _reason: Option<String>) -> Result<Self, String> {
        if !status.is_open() {
            if status == GoalStatus::Exhausted && self.rounds < self.max_rounds {
                return Err("目标还没到 max_rounds，不能标成 exhausted".into());
            }
            return Ok(Self {
                status,
                revision: self.revision + 1,
                ..self.clone()
            });
        }
        Err("结束状态不能是 active".into())
    }
}

fn stop_reason(status: GoalStatus) -> GoalStatus {
    match status {
        GoalStatus::Active => GoalStatus::Exhausted,
        other => other,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum GoalAction {
    Continue { round: usize },
    Stop { reason: GoalStatus },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoalEvent {
    pub kind: String,
    pub goal: Goal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl GoalEvent {
    pub fn created(goal: Goal) -> Self {
        Self {
            kind: GOAL_CREATED.into(),
            goal,
            reason: None,
        }
    }

    pub fn continued(goal: Goal) -> Self {
        Self {
            kind: GOAL_CONTINUED.into(),
            goal,
            reason: None,
        }
    }

    pub fn ended(goal: Goal, reason: Option<String>) -> Self {
        Self {
            kind: GOAL_ENDED.into(),
            goal,
            reason,
        }
    }
}

/// 从事件折出当前目标。最后一条 `created` 胜出；其它目标的尾随事件
/// 直接忽略，不把两个目标的状态拼在一起。读不懂的事件跳过。
pub fn fold_goal(events: &[GoalEvent]) -> Option<Goal> {
    let mut current: Option<Goal> = None;
    for event in events {
        match event.kind.as_str() {
            GOAL_CREATED => current = Some(event.goal.clone()),
            GOAL_CONTINUED | GOAL_ENDED => {
                if current
                    .as_ref()
                    .is_some_and(|goal| goal.id == event.goal.id)
                {
                    current = Some(event.goal.clone());
                }
            }
            _ => {}
        }
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goal() -> Goal {
        Goal::new("goal-1", "把报告写完", 3).unwrap()
    }

    #[test]
    fn rounds_are_bounded_and_folded() {
        let created = GoalEvent::created(goal());
        let first = GoalEvent::continued(created.goal.continued().unwrap());
        let second = GoalEvent::continued(first.goal.continued().unwrap());
        let third = GoalEvent::continued(second.goal.continued().unwrap());
        let folded = fold_goal(&[created, first, second, third]).unwrap();
        assert_eq!(folded.rounds, 3);
        assert_eq!(
            folded.next_action(),
            GoalAction::Stop {
                reason: GoalStatus::Exhausted
            }
        );
        assert!(folded.continued().is_err());
    }

    #[test]
    fn ended_goal_does_not_continue() {
        let created = GoalEvent::created(goal());
        let ended = GoalEvent::ended(
            created
                .goal
                .ended(GoalStatus::Complete, Some("写完了".into()))
                .unwrap(),
            Some("写完了".into()),
        );
        let folded = fold_goal(&[created, ended]).unwrap();
        assert_eq!(folded.status, GoalStatus::Complete);
        assert_eq!(
            folded.next_action(),
            GoalAction::Stop {
                reason: GoalStatus::Complete
            }
        );
    }

    #[test]
    fn a_new_created_event_supersedes_the_old_goal() {
        let first = GoalEvent::created(goal());
        let first_continued = GoalEvent::continued(first.goal.continued().unwrap());
        let next = GoalEvent::created(Goal::new("goal-2", "换一件事", 2).unwrap());
        let folded = fold_goal(&[first, first_continued, next]).unwrap();
        assert_eq!(folded.id, "goal-2");
        assert_eq!(folded.rounds, 0);
    }

    #[test]
    fn revision_advances_and_rejects_stale_writers() {
        let created = goal();
        assert_eq!(created.revision, 0);
        assert!(created.check_revision(Some(0)).is_ok());
        assert!(created.check_revision(Some(1)).is_err());
        let next = created.continued().unwrap();
        assert_eq!(next.revision, 1);
        assert!(next.check_revision(Some(0)).is_err());
        assert!(next.check_revision(None).is_ok());
        let ended = next.ended(GoalStatus::Complete, None).unwrap();
        assert_eq!(ended.revision, 2);
    }
}
