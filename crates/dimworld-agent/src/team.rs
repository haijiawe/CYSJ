//! 通用多 Agent 协作：把同一个目标分发给多个独立成员并行执行，再按成员
//! 名称合并答复。成员各自持有 planner、工具注册表和策略，互不共享运行状态；
//! 这不是群聊角色编排，也不依赖角色扮演业务。

use std::collections::BTreeSet;
use std::sync::Arc;

use futures_util::stream::{self, StreamExt};
use serde::Serialize;

use crate::team_board::{Board, BoardError, TeamBoardReport};
use crate::{
    AgentError, AgentPlanner, AgentPolicy, AgentRun, AgentRunRequest, AgentRuntime, ToolRegistry,
};

#[derive(Clone)]
pub struct TeamMember {
    pub name: String,
    pub planner: Arc<dyn AgentPlanner>,
    pub registry: Arc<ToolRegistry>,
    pub policy: AgentPolicy,
    pub system: Option<String>,
}

impl TeamMember {
    pub fn new(
        name: impl Into<String>,
        planner: Arc<dyn AgentPlanner>,
        registry: Arc<ToolRegistry>,
        policy: AgentPolicy,
    ) -> Self {
        Self {
            name: name.into(),
            planner,
            registry,
            policy,
            system: None,
        }
    }

    pub fn with_system(mut self, system: impl Into<String>) -> Self {
        self.system = Some(system.into());
        self
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TeamMemberRun {
    pub name: String,
    pub run: AgentRun,
}

#[derive(Debug, Clone, Serialize)]
pub struct TeamRun {
    pub goal: String,
    pub answer: String,
    pub members: Vec<TeamMemberRun>,
}

impl TeamRun {
    pub fn completed(&self) -> usize {
        self.members
            .iter()
            .filter(|member| member.run.status == crate::AgentStatus::Completed)
            .count()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TeamBoardTaskRun {
    pub task_id: String,
    pub worker: String,
    pub run: AgentRun,
}

#[derive(Debug, Clone, Serialize)]
pub struct TeamBoardRun {
    pub goal: String,
    pub answer: String,
    pub tasks: Vec<TeamBoardTaskRun>,
    pub report: TeamBoardReport,
}

pub struct AgentTeam {
    members: Vec<TeamMember>,
    concurrency: usize,
}

impl AgentTeam {
    pub fn new(members: Vec<TeamMember>) -> Result<Self, AgentError> {
        if members.is_empty() {
            return Err(AgentError::Config("AgentTeam 至少需要一个成员".into()));
        }
        let mut names = BTreeSet::new();
        for member in &members {
            let name = member.name.trim();
            if name.is_empty() {
                return Err(AgentError::Config("AgentTeam 成员名不能为空".into()));
            }
            if !names.insert(name.to_string()) {
                return Err(AgentError::Config(format!("AgentTeam 成员名重复: {name}")));
            }
        }
        let concurrency = members.len();
        Ok(Self {
            members,
            concurrency,
        })
    }

    /// 限制同时运行的成员数；至少为 1，最多不超过成员数。
    pub fn with_concurrency(mut self, concurrency: usize) -> Self {
        self.concurrency = concurrency.clamp(1, self.members.len().max(1));
        self
    }

    pub async fn run(&self, goal: impl Into<String>) -> TeamRun {
        let goal = goal.into();
        let members = self.members.clone();
        let concurrency = self.concurrency.max(1);
        let results = stream::iter(members.into_iter().enumerate().map(|(index, member)| {
            let goal = goal.clone();
            async move {
                let runtime = AgentRuntime::new(member.planner, member.registry, member.policy);
                let mut request = AgentRunRequest::new(goal);
                request.system = member.system;
                let run = runtime.run(request).await;
                (
                    index,
                    TeamMemberRun {
                        name: member.name,
                        run,
                    },
                )
            }
        }))
        .buffer_unordered(concurrency)
        .collect::<Vec<_>>()
        .await;
        let mut results = results;
        results.sort_by_key(|(index, _)| *index);
        let results = results
            .into_iter()
            .map(|(_, member)| member)
            .collect::<Vec<_>>();

        let answer = results
            .iter()
            .filter_map(|member| {
                member
                    .run
                    .answer
                    .as_deref()
                    .map(|answer| format!("【{}】\n{answer}", member.name))
            })
            .collect::<Vec<_>>()
            .join("\n\n");

        TeamRun {
            goal,
            answer,
            members: results,
        }
    }

    /// 在工作板上认领任务再并发跑。认领发生在起跑之前，所以同一个成员
    /// 每次拿到哪件任务是确定的；没抢到任务的成员空闲，不会被塞一件假的活。
    pub async fn run_board(
        &self,
        board: Board,
        goal: impl Into<String>,
    ) -> Result<TeamBoardRun, AgentError> {
        let goal = goal.into();
        let mut assignments: Vec<(usize, TeamMember, crate::Task)> = Vec::new();
        let mut revision = board
            .revision()
            .map_err(|error| AgentError::Config(format!("读取工作板失败: {error}")))?;
        for (index, member) in self.members.iter().enumerate() {
            let mut attempts = 0;
            loop {
                let ready = board
                    .ready()
                    .map_err(|error| AgentError::Config(format!("读取待办任务失败: {error}")))?;
                let Some(task) = ready
                    .into_iter()
                    .find(|task| !assignments.iter().any(|(_, _, taken)| taken.id == task.id))
                else {
                    break;
                };
                match board.claim(&task.id, &member.name, revision) {
                    Ok(claimed) => {
                        revision = board.revision().map_err(|error| {
                            AgentError::Config(format!("读取工作板版本失败: {error}"))
                        })?;
                        assignments.push((index, member.clone(), claimed));
                        break;
                    }
                    Err(BoardError::Conflict { actual, .. }) if attempts < 6 => {
                        revision = actual;
                        attempts += 1;
                    }
                    Err(BoardError::Conflict { actual, .. }) => {
                        revision = actual;
                        break;
                    }
                    Err(BoardError::Invalid(_)) => break,
                    Err(error) => {
                        return Err(AgentError::Config(format!("认领任务失败: {error}")));
                    }
                }
            }
        }

        let concurrency = self.concurrency.max(1);
        let results = stream::iter(assignments.into_iter().map(|(index, member, task)| {
            let board = board.clone();
            let goal = goal.clone();
            async move {
                let runtime = AgentRuntime::new(member.planner, member.registry, member.policy);
                let mut request = AgentRunRequest::new(format!(
                    "团队任务 {}：{}\n{}\n\n总目标：{goal}\n只完成这件任务，完成后直接给出结果。",
                    task.id.clone(),
                    task.title,
                    task.detail
                ));
                request.system = member.system;
                let run = runtime.run(request).await;
                let mut completed = false;
                let mut completion_error = None;
                if run.status == crate::AgentStatus::Completed {
                    if let Some(answer) = run.answer.clone() {
                        let mut revision = board.revision().map(|value| value).unwrap_or(0);
                        for _ in 0..8 {
                            match board.complete(&task.id, &member.name, answer.clone(), revision) {
                                Ok(_) => {
                                    completed = true;
                                    break;
                                }
                                Err(BoardError::Conflict { actual, .. }) => revision = actual,
                                Err(error) => {
                                    completion_error = Some(error.to_string());
                                    break;
                                }
                            }
                        }
                    }
                }
                (
                    index,
                    task.id.clone(),
                    TeamBoardTaskRun {
                        task_id: task.id,
                        worker: member.name,
                        run,
                    },
                    completed,
                    completion_error,
                )
            }
        }))
        .buffer_unordered(concurrency)
        .collect::<Vec<_>>()
        .await;
        let mut results = results;
        results.sort_by_key(|(index, ..)| *index);
        let mut claimed = Vec::new();
        let mut completed = Vec::new();
        let mut failed = Vec::new();
        let mut workers = std::collections::BTreeMap::new();
        let mut tasks = Vec::new();
        let mut answer = String::new();
        for (_, task_id, task_run, done, error) in results {
            claimed.push(task_id.clone());
            if done {
                completed.push(task_id.clone());
            } else {
                failed.push(task_id.clone());
            }
            let text = task_run
                .run
                .answer
                .clone()
                .or(task_run.run.error.clone())
                .or(error)
                .unwrap_or_else(|| "没有返回结果".into());
            workers.insert(task_run.worker.clone(), text.clone());
            answer.push_str(&format!(
                "【{} / {}】\n{}\n\n",
                task_id, task_run.worker, text
            ));
            tasks.push(task_run);
        }
        Ok(TeamBoardRun {
            goal,
            tasks,
            report: TeamBoardReport {
                claimed,
                completed,
                failed,
                answer: answer.clone(),
                workers,
            },
            answer,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AgentDecision, AgentError, AgentPolicy, PlannerOutput, PlannerRequest, ToolRegistry,
    };

    struct FixedPlanner(&'static str);

    #[async_trait::async_trait]
    impl AgentPlanner for FixedPlanner {
        async fn decide(&self, _request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
            Ok(PlannerOutput {
                decision: AgentDecision::Finish {
                    answer: self.0.into(),
                    thought: None,
                },
                usage: Default::default(),
            })
        }
    }

    fn member(name: &str, answer: &'static str) -> TeamMember {
        TeamMember::new(
            name,
            Arc::new(FixedPlanner(answer)),
            Arc::new(ToolRegistry::new()),
            AgentPolicy {
                max_steps: 2,
                max_tool_calls: 0,
                ..AgentPolicy::default()
            },
        )
    }

    #[tokio::test]
    async fn fans_out_and_merges_answers_in_member_order() {
        let team = AgentTeam::new(vec![member("研究员", "事实 A"), member("批评者", "反例 B")])
            .unwrap()
            .with_concurrency(2);
        let run = team.run("评估一个假设").await;
        assert_eq!(run.goal, "评估一个假设");
        assert_eq!(run.completed(), 2);
        assert!(run.answer.contains("【研究员】\n事实 A"));
        assert!(run.answer.contains("【批评者】\n反例 B"));
        let names = run
            .members
            .iter()
            .map(|member| member.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["研究员", "批评者"]);
    }

    #[test]
    fn rejects_duplicate_member_names() {
        let error = AgentTeam::new(vec![member("同一人", "a"), member("同一人", "b")])
            .err()
            .expect("重名应被拒绝");
        assert!(error.to_string().contains("成员名重复"));
    }

    #[tokio::test]
    async fn board_tasks_are_claimed_before_workers_start() {
        let root = std::env::temp_dir().join(format!(
            "cysj-team-run-{}-{}",
            std::process::id(),
            crate::now_ms()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let board = Board::open(&root).unwrap();
        board
            .add_task(crate::team_board::NewTask {
                id: "t1".into(),
                title: "第一件".into(),
                detail: "做第一件".into(),
                depends_on: Vec::new(),
                scopes: Vec::new(),
            })
            .unwrap();
        board
            .add_task(crate::team_board::NewTask {
                id: "t2".into(),
                title: "第二件".into(),
                detail: "做第二件".into(),
                depends_on: Vec::new(),
                scopes: Vec::new(),
            })
            .unwrap();
        let team = AgentTeam::new(vec![member("甲", "答案甲"), member("乙", "答案乙")])
            .unwrap()
            .with_concurrency(2);
        let run = team.run_board(board.clone(), "总目标").await.unwrap();
        assert_eq!(run.tasks.len(), 2);
        assert!(run.answer.contains("答案甲"));
        assert!(run.answer.contains("答案乙"));
        assert_eq!(run.report.completed.len(), 2);
        assert!(run.report.ok());
        let tasks = board.tasks().unwrap();
        assert!(
            tasks
                .iter()
                .all(|task| task.status == crate::team_board::Status::Completed)
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
