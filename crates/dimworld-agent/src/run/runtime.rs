//! Plan → Act → Observe → Reflect 的最小运行循环。
//!
//! 运行层只负责顺序、预算、权限和轨迹；具体决策由 [`AgentPlanner`] 提供，
//! 具体动作由 [`ToolRegistry`](crate::ToolRegistry) 提供。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::timeout;

use crate::compaction::{
    CompactionConfig, CompactionEvent, CompactionRequest, ContextCompactor,
    estimate_context_tokens, merge_notes,
};
use crate::{
    AgentAction, AgentCancellation, AgentDecision, AgentError, AgentEvent, AgentPlanner,
    AgentPolicy, AgentRun, AgentRunLimits, AgentRunRequest, AgentStatus, AgentStep, AgentUsage,
    ApprovalGate, ApprovalRequest, Hooks, PlannerRequest, ToolCall, ToolCapability, ToolContext,
    ToolRegistry, hook_failed_result, now_ms,
};

/// 同一工具 + 同一参数在本次运行里出现过几次。到阈值开始提示，到拒绝线直接
/// 不执行——模型最常见的坏习惯不是“重试一次”，而是在两三个动作之间绕圈。
type RepeatCounts = HashMap<String, usize>;

pub struct AgentRuntime {
    planner: Arc<dyn AgentPlanner>,
    registry: Arc<ToolRegistry>,
    policy: AgentPolicy,
    cancellation: Option<AgentCancellation>,
    approval_gate: Option<Arc<dyn ApprovalGate>>,
    stop_on_denied: bool,
    hooks: Hooks,
    compactor: Option<Arc<dyn ContextCompactor>>,
    compaction: Option<CompactionConfig>,
    spill_dir: Option<PathBuf>,
}

struct RunSeed {
    id: String,
    /// 续跑出来的执行落回原来那段对话；空串表示老数据，按 id 兜底。
    session_id: String,
    started_at_ms: u64,
    steps: Vec<AgentStep>,
    usage: AgentUsage,
    tool_calls: usize,
    limits: AgentRunLimits,
    context_note: Option<String>,
    compacted_steps: usize,
    child_usage: Option<AgentUsage>,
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
            compactor: None,
            compaction: None,
            spill_dir: None,
        }
    }

    /// 绑定自动压缩。未绑定时不压缩，行为与未实现压缩前一致。
    pub fn with_compaction(
        mut self,
        config: CompactionConfig,
        compactor: Arc<dyn ContextCompactor>,
    ) -> Self {
        self.compaction = Some(config);
        self.compactor = Some(compactor);
        self
    }

    /// 大工具输出的落盘目录。未绑定时仍按策略阈值估算，但不落盘、不替换输出。
    pub fn with_spill_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.spill_dir = Some(dir.into());
        self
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
        let session_id = prior.session().to_string();
        let seed = RunSeed {
            id: prior.id,
            session_id,
            started_at_ms: prior.started_at_ms,
            steps: prior.steps,
            usage: prior.usage,
            tool_calls: prior.tool_calls,
            limits,
            context_note: prior.context_note,
            compacted_steps: prior.compacted_steps,
            child_usage: prior.child_usage,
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
        let session_id = prior.session().to_string();
        let seed = RunSeed {
            id: prior.id,
            session_id,
            started_at_ms: prior.started_at_ms,
            steps: prior.steps,
            usage: prior.usage,
            tool_calls: prior.tool_calls,
            limits,
            context_note: prior.context_note,
            compacted_steps: prior.compacted_steps,
            child_usage: prior.child_usage,
        };
        Ok(self.execute(request, Some(seed), events).await)
    }
}

#[path = "runtime/execute.rs"]
mod execute;
#[path = "runtime/output.rs"]
mod output;
#[path = "runtime/verify.rs"]
mod verify;
