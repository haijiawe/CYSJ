//! Plan → Act → Observe → Reflect 的最小运行循环。
//!
//! 运行层只负责顺序、预算、权限和轨迹；具体决策由 [`AgentPlanner`] 提供，
//! 具体动作由 [`ToolRegistry`](crate::ToolRegistry) 提供。

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::mpsc::UnboundedSender;
use tokio::time::timeout;

use crate::{
    AgentAction, AgentDecision, AgentError, AgentEvent, AgentPlanner, AgentPolicy, AgentRun,
    AgentRunLimits, AgentRunRequest, AgentStatus, AgentStep, AgentUsage, PlannerRequest,
    ToolContext, ToolRegistry, now_ms,
};

pub struct AgentRuntime {
    planner: Arc<dyn AgentPlanner>,
    registry: Arc<ToolRegistry>,
    policy: AgentPolicy,
}

struct RunSeed {
    id: String,
    started_at_ms: u64,
    steps: Vec<AgentStep>,
    usage: AgentUsage,
    tool_calls: usize,
    limits: AgentRunLimits,
}

impl AgentRuntime {
    pub fn new(
        planner: Arc<dyn AgentPlanner>,
        registry: Arc<ToolRegistry>,
        policy: AgentPolicy,
    ) -> Self {
        Self {
            planner,
            registry,
            policy,
        }
    }

    pub fn policy(&self) -> &AgentPolicy {
        &self.policy
    }

    pub async fn run(&self, request: AgentRunRequest) -> AgentRun {
        self.run_with_events(request, None).await
    }

    /// 运行循环，并把 started / step / checkpoint / finished 事件发给可选的订阅者。
    /// 发送失败视为订阅者已离开，不影响运行本身。
    pub async fn run_with_events(
        &self,
        request: AgentRunRequest,
        events: Option<UnboundedSender<AgentEvent>>,
    ) -> AgentRun {
        self.execute(request, None, events).await
    }

    /// 从一份 `running` 轨迹继续执行。只有运行中的轨迹可以恢复；
    /// 已完成的轨迹应直接读取，不应重跑。
    pub async fn resume(
        &self,
        request: AgentRunRequest,
        prior: AgentRun,
    ) -> Result<AgentRun, AgentError> {
        self.resume_with_events(request, prior, None).await
    }

    pub async fn resume_with_events(
        &self,
        mut request: AgentRunRequest,
        prior: AgentRun,
        events: Option<UnboundedSender<AgentEvent>>,
    ) -> Result<AgentRun, AgentError> {
        if !prior.status.is_running() {
            return Err(AgentError::NotResumable(format!(
                "轨迹状态是 {:?}，只有 running 轨迹可以恢复",
                prior.status
            )));
        }
        let limits = prior.limits.unwrap_or(AgentRunLimits {
            max_steps: self.policy.max_steps,
            max_tool_calls: self.policy.max_tool_calls,
            allow_write: self.policy.allow_write,
            allow_network: false,
            allow_process: false,
            allow_filesystem: false,
        });
        request.goal = prior.goal.clone();
        let seed = RunSeed {
            id: prior.id,
            started_at_ms: prior.started_at_ms,
            steps: prior.steps,
            usage: prior.usage,
            tool_calls: prior.tool_calls,
            limits,
        };
        Ok(self.execute(request, Some(seed), events).await)
    }

    async fn execute(
        &self,
        request: AgentRunRequest,
        seed: Option<RunSeed>,
        events: Option<UnboundedSender<AgentEvent>>,
    ) -> AgentRun {
        let (run_id, mut steps, mut usage, mut tool_calls, started_at_ms, limits, resumed) =
            match seed {
                Some(seed) => (
                    seed.id,
                    seed.steps,
                    seed.usage,
                    seed.tool_calls,
                    seed.started_at_ms,
                    seed.limits,
                    true,
                ),
                None => (
                    uuid::Uuid::new_v4().to_string(),
                    Vec::new(),
                    AgentUsage::default(),
                    0,
                    now_ms(),
                    AgentRunLimits {
                        max_steps: self.policy.max_steps,
                        max_tool_calls: self.policy.max_tool_calls,
                        allow_write: self.policy.allow_write,
                        allow_network: false,
                        allow_process: false,
                        allow_filesystem: false,
                    },
                    false,
                ),
            };
        let started = Instant::now();
        let deadline = Duration::from_millis(self.policy.timeout_ms.max(1));
        let mut parse_errors = 0usize;
        let mut answer = None;
        let mut error = None;
        let mut status = None;

        emit(
            &events,
            AgentEvent::Started {
                run_id: run_id.clone(),
                goal: request.goal.clone(),
                started_at_ms,
                resumed,
            },
        );
        emit(
            &events,
            AgentEvent::Checkpoint {
                run: snapshot_run(
                    &run_id,
                    &request.goal,
                    started_at_ms,
                    &limits,
                    &steps,
                    &usage,
                    tool_calls,
                ),
            },
        );

        if request.goal.trim().is_empty() {
            let run = finish_run(
                run_id,
                request.goal,
                started_at_ms,
                AgentStatus::Failed,
                None,
                steps,
                usage,
                tool_calls,
                Some("目标不能为空".into()),
                limits,
            );
            emit(&events, AgentEvent::Finished { run: run.clone() });
            return run;
        }

        for index in steps.len()..limits.max_steps.max(1) {
            if started.elapsed() >= deadline {
                status = Some(AgentStatus::Timeout);
                error = Some("运行超时".into());
                break;
            }

            let planner_request = PlannerRequest {
                goal: request.goal.clone(),
                system: request.system.clone(),
                tools: self.registry.specs(),
                steps: steps.clone(),
                step: index,
            };
            let step_started = Instant::now();
            let remaining = deadline.saturating_sub(started.elapsed());
            let decided = timeout(remaining, self.planner.decide(&planner_request)).await;

            let output = match decided {
                Err(_) => {
                    status = Some(AgentStatus::Timeout);
                    error = Some("规划器超时".into());
                    break;
                }
                Ok(Err(AgentError::InvalidDecision(message))) => {
                    parse_errors += 1;
                    push_step(
                        &mut steps,
                        &events,
                        AgentStep {
                            index,
                            thought: None,
                            action: AgentAction::Invalid {
                                message: message.clone(),
                            },
                            observation: None,
                            error: Some(message.clone()),
                            duration_ms: step_started.elapsed().as_millis() as u64,
                        },
                        &run_id,
                        &request.goal,
                        started_at_ms,
                        &limits,
                        &usage,
                        tool_calls,
                    );
                    if parse_errors >= self.policy.max_parse_errors.max(1) {
                        status = Some(AgentStatus::Failed);
                        error = Some(format!("模型连续返回无效决策: {message}"));
                        break;
                    }
                    continue;
                }
                Ok(Err(err)) => {
                    status = Some(AgentStatus::Failed);
                    error = Some(err.to_string());
                    break;
                }
                Ok(Ok(output)) => output,
            };
            usage.add(output.usage);

            match output.decision {
                AgentDecision::Finish {
                    answer: final_answer,
                    thought,
                } => {
                    push_step(
                        &mut steps,
                        &events,
                        AgentStep {
                            index,
                            thought,
                            action: AgentAction::Finish {
                                answer: final_answer.clone(),
                            },
                            observation: None,
                            error: None,
                            duration_ms: step_started.elapsed().as_millis() as u64,
                        },
                        &run_id,
                        &request.goal,
                        started_at_ms,
                        &limits,
                        &usage,
                        tool_calls,
                    );
                    answer = Some(final_answer);
                    status = Some(AgentStatus::Completed);
                    break;
                }
                AgentDecision::Tool {
                    tool,
                    arguments,
                    thought,
                } => {
                    if tool_calls >= limits.max_tool_calls {
                        status = Some(AgentStatus::MaxToolCalls);
                        error = Some(format!(
                            "工具调用次数达到上限 {}，停止",
                            limits.max_tool_calls
                        ));
                        break;
                    }

                    let Some(tool_impl) = self.registry.get(&tool) else {
                        push_step(
                            &mut steps,
                            &events,
                            AgentStep {
                                index,
                                thought,
                                action: AgentAction::Tool {
                                    name: tool.clone(),
                                    arguments: arguments.clone(),
                                },
                                observation: None,
                                error: Some(format!("工具不存在: {tool}")),
                                duration_ms: step_started.elapsed().as_millis() as u64,
                            },
                            &run_id,
                            &request.goal,
                            started_at_ms,
                            &limits,
                            &usage,
                            tool_calls,
                        );
                        continue;
                    };

                    let spec = tool_impl.spec();
                    if spec.permission.is_write() && !limits.allow_write {
                        push_step(
                            &mut steps,
                            &events,
                            AgentStep {
                                index,
                                thought,
                                action: AgentAction::Denied {
                                    name: tool.clone(),
                                    reason: "运行策略未允许写工具".into(),
                                },
                                observation: None,
                                error: Some(format!("工具 {tool} 需要写权限，但本次运行未授权")),
                                duration_ms: step_started.elapsed().as_millis() as u64,
                            },
                            &run_id,
                            &request.goal,
                            started_at_ms,
                            &limits,
                            &usage,
                            tool_calls,
                        );
                        continue;
                    }

                    let context = ToolContext {
                        run_id: run_id.clone(),
                        step: index,
                        actor_id: request.actor_id.clone(),
                        chat_id: request.chat_id.clone(),
                    };
                    let remaining = deadline.saturating_sub(started.elapsed());
                    let tool_started = Instant::now();
                    let result = timeout(
                        remaining,
                        self.registry.call(&tool, arguments.clone(), &context),
                    )
                    .await;
                    tool_calls += 1;
                    match result {
                        Err(_) => {
                            status = Some(AgentStatus::Timeout);
                            error = Some(format!("工具 {tool} 超时"));
                            break;
                        }
                        Ok(Ok(result)) => {
                            let observation = result.output.clone();
                            let tool_error = result.error.clone();
                            push_step(
                                &mut steps,
                                &events,
                                AgentStep {
                                    index,
                                    thought,
                                    action: AgentAction::Tool {
                                        name: tool,
                                        arguments,
                                    },
                                    observation: Some(observation),
                                    error: tool_error,
                                    duration_ms: tool_started.elapsed().as_millis() as u64,
                                },
                                &run_id,
                                &request.goal,
                                started_at_ms,
                                &limits,
                                &usage,
                                tool_calls,
                            );
                        }
                        Ok(Err(err)) => {
                            push_step(
                                &mut steps,
                                &events,
                                AgentStep {
                                    index,
                                    thought,
                                    action: AgentAction::Tool {
                                        name: tool.clone(),
                                        arguments,
                                    },
                                    observation: None,
                                    error: Some(err.to_string()),
                                    duration_ms: tool_started.elapsed().as_millis() as u64,
                                },
                                &run_id,
                                &request.goal,
                                started_at_ms,
                                &limits,
                                &usage,
                                tool_calls,
                            );
                        }
                    }
                }
            }
        }

        let status = status.unwrap_or(AgentStatus::MaxSteps);
        if status == AgentStatus::MaxSteps && error.is_none() {
            error = Some(format!("达到最大步数 {}", limits.max_steps));
        }
        let run = finish_run(
            run_id,
            request.goal,
            started_at_ms,
            status,
            answer,
            steps,
            usage,
            tool_calls,
            error,
            limits,
        );
        emit(&events, AgentEvent::Finished { run: run.clone() });
        run
    }
}

#[allow(clippy::too_many_arguments)]
fn push_step(
    steps: &mut Vec<AgentStep>,
    events: &Option<UnboundedSender<AgentEvent>>,
    step: AgentStep,
    run_id: &str,
    goal: &str,
    started_at_ms: u64,
    limits: &AgentRunLimits,
    usage: &AgentUsage,
    tool_calls: usize,
) {
    steps.push(step.clone());
    emit(
        events,
        AgentEvent::Checkpoint {
            run: snapshot_run(
                run_id,
                goal,
                started_at_ms,
                limits,
                steps,
                usage,
                tool_calls,
            ),
        },
    );
    emit(events, AgentEvent::Step { step });
}

fn emit(events: &Option<UnboundedSender<AgentEvent>>, event: AgentEvent) {
    if let Some(tx) = events {
        let _ = tx.send(event);
    }
}

fn snapshot_run(
    id: &str,
    goal: &str,
    started_at_ms: u64,
    limits: &AgentRunLimits,
    steps: &[AgentStep],
    usage: &AgentUsage,
    tool_calls: usize,
) -> AgentRun {
    AgentRun {
        id: id.to_string(),
        goal: goal.to_string(),
        status: AgentStatus::Running,
        answer: None,
        steps: steps.to_vec(),
        usage: *usage,
        tool_calls,
        error: None,
        started_at_ms,
        finished_at_ms: 0,
        limits: Some(*limits),
    }
}

#[allow(clippy::too_many_arguments)]
fn finish_run(
    id: String,
    goal: String,
    started_at_ms: u64,
    status: AgentStatus,
    answer: Option<String>,
    steps: Vec<AgentStep>,
    usage: AgentUsage,
    tool_calls: usize,
    error: Option<String>,
    limits: AgentRunLimits,
) -> AgentRun {
    AgentRun {
        id,
        goal,
        status,
        answer,
        steps,
        usage,
        tool_calls,
        error,
        started_at_ms,
        finished_at_ms: now_ms(),
        limits: Some(limits),
    }
}
