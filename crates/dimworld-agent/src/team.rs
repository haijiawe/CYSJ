//! 通用多 Agent 协作：把同一个目标分发给多个独立成员并行执行，再按成员
//! 名称合并答复。成员各自持有 planner、工具注册表和策略，互不共享运行状态；
//! 这不是群聊角色编排，也不依赖角色扮演业务。

use std::collections::BTreeSet;
use std::sync::Arc;

use futures_util::stream::{self, StreamExt};
use serde::Serialize;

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
                let runtime =
                    AgentRuntime::new(member.planner, member.registry, member.policy);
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AgentDecision, AgentError, AgentPolicy, PlannerOutput, PlannerRequest, ToolRegistry};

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
}
