//! Plan → Act → Observe → Reflect 的最小运行循环。
//!
//! 运行层只负责顺序、预算、权限和轨迹；具体决策由 [`AgentPlanner`] 提供，
//! 具体动作由 [`ToolRegistry`](crate::ToolRegistry) 提供。

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::timeout;

use crate::{
    AgentAction, AgentCancellation, AgentDecision, AgentError, AgentEvent, AgentPlanner,
    AgentPolicy, AgentRun, AgentRunLimits, AgentRunRequest, AgentStatus, AgentStep, AgentUsage,
    ApprovalGate, ApprovalRequest, Hooks, PlannerRequest, ToolCall, ToolCapability, ToolContext,
    ToolRegistry, hook_failed_result, now_ms,
};

pub struct AgentRuntime {
    planner: Arc<dyn AgentPlanner>,
    registry: Arc<ToolRegistry>,
    policy: AgentPolicy,
    cancellation: Option<AgentCancellation>,
    approval_gate: Option<Arc<dyn ApprovalGate>>,
    stop_on_denied: bool,
    hooks: Hooks,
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
            cancellation: None,
            approval_gate: None,
            stop_on_denied: false,
            hooks: Hooks::none(),
        }
    }

    /// 绑定逐次人工确认钩子；只对 `Write` 工具生效。未绑定时沿用原有
    /// `allow_write` 行为。
    pub fn with_approval_gate(mut self, gate: Arc<dyn ApprovalGate>) -> Self {
        self.approval_gate = Some(gate);
        self
    }

    /// 人工拒绝写操作后立即结束运行，而不是把拒绝回传给模型继续尝试。
    /// 项目值守的可写任务用这个模式，避免模型在用户拒绝后反复请求同一动作。
    pub fn with_stop_on_denied(mut self, stop: bool) -> Self {
        self.stop_on_denied = stop;
        self
    }

    /// 绑定钩子集合。未绑定时所有钩子相位完全跳过，循环行为与未实现钩子前一致。
    pub fn with_hooks(mut self, hooks: Hooks) -> Self {
        self.hooks = hooks;
        self
    }

    /// 绑定一个取消令牌。运行开始、每步之间、模型调用和工具调用都会响应它。
    pub fn with_cancellation(mut self, cancellation: AgentCancellation) -> Self {
        self.cancellation = Some(cancellation);
        self
    }

    fn is_cancelled(&self) -> bool {
        self.cancellation
            .as_ref()
            .is_some_and(AgentCancellation::is_cancelled)
    }

    async fn wait_cancelled(&self) {
        if let Some(cancellation) = &self.cancellation {
            cancellation.cancelled().await;
        } else {
            std::future::pending::<()>().await;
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

    /// 冷续跑：允许一份**已完成**的轨迹在同一个 run id 上追加一轮。
    /// 子代理用它做 continuable child；父轨迹的终止状态不是“不可再说话”，
    /// 旧答复会作为 assistant 历史交给下一轮，步骤与用量继续累计。
    pub async fn continue_run(
        &self,
        request: AgentRunRequest,
        prior: AgentRun,
    ) -> Result<AgentRun, AgentError> {
        self.continue_run_with_events(request, prior, None).await
    }

    /// 冷续跑并推送每一步事件；Goal 驱动器用它把每个 checkpoint 落盘。
    pub async fn continue_run_with_events(
        &self,
        mut request: AgentRunRequest,
        prior: AgentRun,
        events: Option<UnboundedSender<AgentEvent>>,
    ) -> Result<AgentRun, AgentError> {
        if prior.status != crate::AgentStatus::Completed {
            return Err(AgentError::NotResumable(format!(
                "轨迹状态是 {:?}，只有 completed 轨迹可以冷续跑",
                prior.status
            )));
        }
        request.goal = request.goal.trim().to_string();
        if request.goal.is_empty() {
            return Err(AgentError::Config("冷续跑需要新的 goal".into()));
        }
        if let Some(answer) = prior
            .answer
            .as_deref()
            .filter(|answer| !answer.trim().is_empty())
        {
            request.history.push(crate::AgentHistoryMessage {
                role: "assistant".into(),
                content: answer.to_string(),
            });
        }
        let mut limits = prior.limits.unwrap_or(AgentRunLimits {
            max_steps: self.policy.max_steps,
            max_tool_calls: self.policy.max_tool_calls,
            allow_write: self.policy.allow_write,
            allow_network: self.policy.sandbox.allow_network,
            allow_process: self.policy.sandbox.allow_process,
            allow_filesystem: self.policy.sandbox.allow_filesystem,
            auto_repair: self.policy.auto_repair,
            max_repair_attempts: self.policy.max_repair_attempts,
            tool_profile: self.policy.tool_profile,
        });
        // 续跑是新的一轮，不能因为父轮已经用掉步数就立刻撞墙；把上限
        // 往上留出本次策略的完整预算。
        limits.max_steps = limits
            .max_steps
            .max(prior.steps.len().saturating_add(self.policy.max_steps));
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
            auto_repair: self.policy.auto_repair,
            max_repair_attempts: self.policy.max_repair_attempts,
            tool_profile: self.policy.tool_profile,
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
        mut request: AgentRunRequest,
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
                    request
                        .run_id
                        .clone()
                        .filter(|id| !id.trim().is_empty())
                        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                    Vec::new(),
                    AgentUsage::default(),
                    0,
                    now_ms(),
                    AgentRunLimits {
                        max_steps: self.policy.max_steps,
                        max_tool_calls: self.policy.max_tool_calls,
                        allow_write: self.policy.allow_write,
                        allow_network: self.policy.sandbox.allow_network,
                        allow_process: self.policy.sandbox.allow_process,
                        allow_filesystem: self.policy.sandbox.allow_filesystem,
                        auto_repair: self.policy.auto_repair,
                        max_repair_attempts: self.policy.max_repair_attempts,
                        tool_profile: self.policy.tool_profile,
                    },
                    false,
                ),
            };
        let started = Instant::now();
        let deadline = Duration::from_millis(self.policy.timeout_ms.max(1));
        let mut verification = VerificationState::from_steps(&steps);
        let mut repair_attempts = 0usize;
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
            if self.is_cancelled() {
                status = Some(AgentStatus::Cancelled);
                error = Some("运行已取消".into());
                break;
            }
            if started.elapsed() >= deadline {
                status = Some(AgentStatus::Timeout);
                error = Some("运行超时".into());
                break;
            }

            // 用户在运行中插的话：先取空，拼进对话历史，下一步规划就能看见新方向。
            let steered: Vec<String> = request
                .steer
                .as_ref()
                .map(|steer| steer.drain())
                .unwrap_or_default();
            for text in steered {
                request.history.push(crate::AgentHistoryMessage {
                    role: "user".into(),
                    content: format!("（运行中插话）{text}"),
                });
                emit(
                    &events,
                    AgentEvent::Steered {
                        run_id: run_id.clone(),
                        step: index,
                        text,
                    },
                );
            }

            let mut history = request.history.clone();
            if !self.hooks.is_empty() {
                match self.hooks.run_pre_step(index, &history) {
                    Ok((next, changed)) => {
                        history = next;
                        if !changed.is_empty() {
                            emit(
                                &events,
                                AgentEvent::HookRewrite {
                                    run_id: run_id.clone(),
                                    step: index,
                                    phase: "pre-step".into(),
                                    hooks: changed,
                                },
                            );
                        }
                    }
                    Err(err) => {
                        status = Some(AgentStatus::Failed);
                        error = Some(err.to_string());
                        break;
                    }
                }
            }

            let mut planner_request = PlannerRequest {
                goal: request.goal.clone(),
                system: request.system.clone(),
                history,
                tools: self.registry.specs(),
                steps: steps.clone(),
                step: index,
            };
            if !self.hooks.is_empty() {
                match self.hooks.run_request(index, &planner_request) {
                    Ok((next, changed)) => {
                        planner_request = next;
                        if !changed.is_empty() {
                            emit(
                                &events,
                                AgentEvent::HookRewrite {
                                    run_id: run_id.clone(),
                                    step: index,
                                    phase: "request".into(),
                                    hooks: changed,
                                },
                            );
                        }
                    }
                    Err(err) => {
                        status = Some(AgentStatus::Failed);
                        error = Some(err.to_string());
                        break;
                    }
                }
            }
            emit(
                &events,
                AgentEvent::Progress {
                    run_id: run_id.clone(),
                    step: index,
                    phase: "planning".into(),
                    tool: None,
                },
            );
            let step_started = Instant::now();
            let mut hook_retry = 0u32;
            let decided: Result<
                Option<Result<crate::PlannerOutput, AgentError>>,
                tokio::time::error::Elapsed,
            > = loop {
                let remaining = deadline.saturating_sub(started.elapsed());
                let attempt = timeout(remaining, async {
                    tokio::select! {
                        result = self.planner.decide_with_events(
                            &planner_request,
                            &run_id,
                            events.as_ref(),
                        ) => Some(result),
                        _ = self.wait_cancelled() => None,
                    }
                })
                .await;
                let retry = match &attempt {
                    Ok(Some(Err(err))) if !self.hooks.is_empty() && hook_retry < 1 => {
                        match self
                            .hooks
                            .run_request_error(index, hook_retry, &err.to_string())
                        {
                            Ok(true) => Some(true),
                            Ok(false) => None,
                            Err(hook_err) => break Ok(Some(Err(hook_err))),
                        }
                    }
                    _ => None,
                };
                if retry == Some(true) {
                    hook_retry += 1;
                    emit(
                        &events,
                        AgentEvent::TokenReset {
                            run_id: run_id.clone(),
                            step: index,
                        },
                    );
                    continue;
                }
                break attempt;
            };

            let output = match decided {
                Err(_) => {
                    status = Some(AgentStatus::Timeout);
                    error = Some("规划器超时".into());
                    break;
                }
                Ok(None) => {
                    status = Some(AgentStatus::Cancelled);
                    error = Some("运行已取消".into());
                    break;
                }
                Ok(Some(Err(AgentError::InvalidDecision(message)))) => {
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
                Ok(Some(Err(err))) => {
                    status = Some(AgentStatus::Failed);
                    error = Some(err.to_string());
                    break;
                }
                Ok(Some(Ok(output))) => output,
            };
            usage.add(output.usage);

            match output.decision {
                AgentDecision::Finish {
                    answer: final_answer,
                    thought,
                } => {
                    if limits.auto_repair
                        && let Some(failure) = verification.failure()
                    {
                        if repair_attempts >= limits.max_repair_attempts {
                            status = Some(AgentStatus::Failed);
                            error = Some(format!(
                                "自动修复守卫：已连续 {} 轮未通过验证，停止。最近失败：{}",
                                repair_attempts, failure
                            ));
                            break;
                        }
                        repair_attempts += 1;
                        let message = format!(
                            "自动修复守卫（第 {}/{} 轮）：最近的测试或诊断仍未通过，不能结束。请先定位并修复，再重新运行 test.run 或 code.diagnostics。最近失败：{}",
                            repair_attempts, limits.max_repair_attempts, failure
                        );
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
                                error: Some(message),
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
                    if let Some(reason) = self.policy.tool_block_reason(&tool) {
                        push_step(
                            &mut steps,
                            &events,
                            AgentStep {
                                index,
                                thought,
                                action: AgentAction::Denied {
                                    name: tool.clone(),
                                    reason: reason.to_string(),
                                },
                                observation: None,
                                error: Some(format!("工具 {tool} 被运行策略拒绝：{reason}")),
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
                    if let Some(capability) = spec
                        .capabilities
                        .iter()
                        .find(|capability| !self.policy.sandbox.allows(**capability))
                    {
                        let reason = match capability {
                            ToolCapability::Network => "运行策略未允许网络能力",
                            ToolCapability::Process => "运行策略未允许子进程能力",
                            ToolCapability::Filesystem => "运行策略未允许文件系统能力",
                        };
                        push_step(
                            &mut steps,
                            &events,
                            AgentStep {
                                index,
                                thought,
                                action: AgentAction::Denied {
                                    name: tool.clone(),
                                    reason: reason.to_string(),
                                },
                                observation: None,
                                error: Some(format!("工具 {tool} 被能力闸门拒绝：{reason}")),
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
                    if spec.permission.is_write() && self.approval_gate.is_none() {
                        push_step(
                            &mut steps,
                            &events,
                            AgentStep {
                                index,
                                thought,
                                action: AgentAction::Denied {
                                    name: tool.clone(),
                                    reason: "当前运行没有人工审批通道，拒绝写工具".into(),
                                },
                                observation: None,
                                error: Some(format!(
                                    "工具 {tool} 需要逐次人工确认，但当前运行没有审批通道"
                                )),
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
                    if spec.permission.is_write()
                        && let Some(gate) = &self.approval_gate
                    {
                        let approval = ApprovalRequest {
                            tool: tool.clone(),
                            arguments: arguments.clone(),
                            run_id: run_id.clone(),
                            step: index,
                            actor_id: request.actor_id.clone(),
                            chat_id: request.chat_id.clone(),
                        };
                        let remaining = deadline.saturating_sub(started.elapsed());
                        let decision = timeout(remaining, async {
                            tokio::select! {
                                result = gate.approve(&approval) => Some(result),
                                _ = self.wait_cancelled() => None,
                            }
                        })
                        .await;
                        let reason = match decision {
                            Err(_) => {
                                status = Some(AgentStatus::Timeout);
                                error = Some(format!("工具 {tool} 的人工确认超时"));
                                break;
                            }
                            Ok(None) => {
                                status = Some(AgentStatus::Cancelled);
                                error = Some("运行已取消".into());
                                break;
                            }
                            Ok(Some(Ok(true))) => None,
                            Ok(Some(Ok(false))) => Some("人工确认未通过".to_string()),
                            Ok(Some(Err(err))) => Some(format!("人工确认通道失败: {err}")),
                        };
                        if let Some(reason) = reason {
                            push_step(
                                &mut steps,
                                &events,
                                AgentStep {
                                    index,
                                    thought,
                                    action: AgentAction::Denied {
                                        name: tool.clone(),
                                        reason: reason.clone(),
                                    },
                                    observation: None,
                                    error: Some(format!("工具 {tool} 被人工确认拒绝: {reason}")),
                                    duration_ms: step_started.elapsed().as_millis() as u64,
                                },
                                &run_id,
                                &request.goal,
                                started_at_ms,
                                &limits,
                                &usage,
                                tool_calls,
                            );
                            if self.stop_on_denied {
                                status = Some(AgentStatus::Failed);
                                error = Some(format!("工具 {tool} 被人工拒绝，任务已停止"));
                                break;
                            }
                            continue;
                        }
                    }
                    let hook_call = ToolCall {
                        name: tool.clone(),
                        arguments: arguments.clone(),
                    };
                    if !self.hooks.is_empty() {
                        let denied = match self.hooks.run_pre_tool(index, &hook_call) {
                            Ok(Some(result)) => Some(result),
                            Ok(None) => None,
                            Err(err) => {
                                Some(hook_failed_result(&tool, "pre-tool", &err.to_string()))
                            }
                        };
                        if let Some(result) = denied {
                            if !result.hook_rewrites.is_empty() {
                                emit(
                                    &events,
                                    AgentEvent::HookRewrite {
                                        run_id: run_id.clone(),
                                        step: index,
                                        phase: "pre-tool".into(),
                                        hooks: result.hook_rewrites.clone(),
                                    },
                                );
                            }
                            tool_calls += 1;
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
                                    observation: Some(result.output.clone()),
                                    error: result.error,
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
                    }
                    let remaining = deadline.saturating_sub(started.elapsed());
                    emit(
                        &events,
                        AgentEvent::Progress {
                            run_id: run_id.clone(),
                            step: index,
                            phase: "tool".into(),
                            tool: Some(tool.clone()),
                        },
                    );
                    let tool_started = Instant::now();
                    let result = timeout(remaining, async {
                        tokio::select! {
                            result = self.registry.call(&tool, arguments.clone(), &context) => Some(result),
                            _ = self.wait_cancelled() => None,
                        }
                    })
                    .await;
                    match result {
                        Err(_) => {
                            tool_calls += 1;
                            status = Some(AgentStatus::Timeout);
                            error = Some(format!("工具 {tool} 超时"));
                            break;
                        }
                        Ok(None) => {
                            status = Some(AgentStatus::Cancelled);
                            error = Some("运行已取消".into());
                            break;
                        }
                        Ok(Some(Ok(result))) => {
                            tool_calls += 1;
                            let result = if self.hooks.is_empty() {
                                result
                            } else {
                                match self.hooks.run_post_tool(index, &hook_call, result) {
                                    Ok((next, changed)) => {
                                        if !changed.is_empty() {
                                            emit(
                                                &events,
                                                AgentEvent::HookRewrite {
                                                    run_id: run_id.clone(),
                                                    step: index,
                                                    phase: "post-tool".into(),
                                                    hooks: changed,
                                                },
                                            );
                                        }
                                        next
                                    }
                                    Err(err) => {
                                        let failed = hook_failed_result(
                                            &tool,
                                            "post-tool",
                                            &err.to_string(),
                                        );
                                        emit(
                                            &events,
                                            AgentEvent::HookRewrite {
                                                run_id: run_id.clone(),
                                                step: index,
                                                phase: "post-tool".into(),
                                                hooks: failed.hook_rewrites.clone(),
                                            },
                                        );
                                        failed
                                    }
                                }
                            };
                            verification.record(
                                &tool,
                                Some(&result.output),
                                result.error.as_deref(),
                            );
                            if verification.is_clear() {
                                repair_attempts = 0;
                            }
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
                        Ok(Some(Err(err))) => {
                            tool_calls += 1;
                            let error_text = err.to_string();
                            verification.record(&tool, None, Some(&error_text));
                            if verification.is_clear() {
                                repair_attempts = 0;
                            }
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
                                    error: Some(error_text),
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

#[derive(Default)]
struct VerificationState {
    test_failure: Option<String>,
    diagnostic_failure: Option<String>,
}

impl VerificationState {
    fn from_steps(steps: &[AgentStep]) -> Self {
        let mut state = Self::default();
        for step in steps {
            if let AgentAction::Tool { name, .. } = &step.action {
                state.record(name, step.observation.as_ref(), step.error.as_deref());
            }
        }
        state
    }

    fn record(&mut self, tool: &str, output: Option<&Value>, error: Option<&str>) {
        match tool {
            "test.run" => {
                if let Some(failure) = verification_failure(tool, output, error) {
                    self.test_failure = Some(failure);
                    // 测试命令会重新编译整个测试目标；它失败时诊断状态也一并保留，
                    // 避免模型只修测试断言却忽略真实编译错误。
                } else {
                    self.test_failure = None;
                    self.diagnostic_failure = None;
                }
            }
            "code.diagnostics" => {
                if let Some(failure) = verification_failure(tool, output, error) {
                    self.diagnostic_failure = Some(failure);
                } else {
                    self.diagnostic_failure = None;
                }
            }
            _ => {}
        }
    }

    fn failure(&self) -> Option<String> {
        self.test_failure
            .clone()
            .or_else(|| self.diagnostic_failure.clone())
    }

    fn is_clear(&self) -> bool {
        self.test_failure.is_none() && self.diagnostic_failure.is_none()
    }
}

fn verification_failure(tool: &str, output: Option<&Value>, error: Option<&str>) -> Option<String> {
    if let Some(error) = error {
        return Some(format!("{tool} 执行失败: {error}"));
    }
    let output = output?;
    let success = output.get("success").and_then(Value::as_bool);
    if success == Some(true) {
        return None;
    }
    if tool == "test.run" {
        let failed = output.get("failed").and_then(Value::as_u64).unwrap_or(0);
        let names = output
            .get("failed_tests")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("name").and_then(Value::as_str))
                    .take(3)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        if failed > 0 || success == Some(false) || !names.is_empty() {
            return Some(format!(
                "test.run 未通过: failed={failed}{}",
                if names.is_empty() {
                    String::new()
                } else {
                    format!(", 失败用例: {names}")
                }
            ));
        }
    }
    if tool == "code.diagnostics" {
        let errors = output.get("errors").and_then(Value::as_u64).unwrap_or(0);
        if errors > 0 || success == Some(false) {
            return Some(format!("code.diagnostics 未通过: errors={errors}"));
        }
    }
    None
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
    // 先让前端拿到这一步，再生成/落盘 checkpoint。checkpoint 是恢复用的内部事件，
    // 不应阻塞用户看到最新步骤。
    emit(events, AgentEvent::Step { step });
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
