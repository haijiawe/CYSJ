//! 通用 Agent 运行层的协议与类型。
//!
//! 这一层刻意不依赖角色扮演业务：它只认识目标、工具、决策、观察和运行轨迹。
//! 角色扮演能力通过注册工具接进来，而不是把 `Engine` 改成万能 Agent。

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use dimworld_llm::ChatUsage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use tokio::sync::Notify;
use tokio::sync::mpsc::UnboundedSender;

pub mod compaction;
pub mod context;
pub mod goal;
pub mod hooks;
pub mod kernel;
pub mod mcp;
#[path = "mcp/config.rs"]
pub mod mcp_config;
pub mod metrics;
pub mod planner;
#[path = "sandbox/process.rs"]
pub mod process_sandbox;
#[path = "run/journal.rs"]
pub mod run_journal;
#[path = "run/store.rs"]
mod run_store;
#[path = "run/runtime.rs"]
mod runtime;
pub mod subagent;
pub mod team;
pub mod team_board;

#[cfg(test)]
mod tests;

pub use compaction::{
    COMPACTION_END, COMPACTION_PHASES, COMPACTION_START, COMPACTION_SUMMARY,
    COMPACTION_SUMMARY_ERROR, CompactionConfig, CompactionEvent, CompactionRequest,
    ContextCompactor, DEFAULT_CONTEXT_BUDGET_TOKENS, MAX_NOTE_BYTES, estimate_context_tokens,
    estimate_tokens, merge_notes,
};
pub use goal::{
    GOAL_CONTINUED, GOAL_CREATED, GOAL_ENDED, Goal, GoalAction, GoalEvent, GoalStatus, fold_goal,
};
pub use hooks::{
    CODE_HOOK_DENIED, CODE_HOOK_FAILED, HOOK_KINDS, HOOK_PHASES, Hook, HookCall, HookConfig,
    HookOutcome, HookSpec, Hooks, hook_failed_result, is_hook_phase,
};
pub use mcp::{
    McpClient, McpError, McpHttpConfig, McpNotification, McpOAuthConfig, McpOAuthTokens,
    McpServerConfig, exchange_mcp_authorization_code, mcp_oauth_token_is_fresh,
    refresh_mcp_oauth_token,
};
pub use mcp_config::{McpConfigError, McpLoadReport, connect_configured_server, load_mcp_config};
pub use planner::{JsonModelPlanner, LayeredPlanner, NativeToolPlanner};
pub use process_sandbox::{ProcessSandbox, ProcessSandboxConfig};
pub use run_journal::{
    CHECKPOINT_KIND, COMPACTION_KIND, GOAL_KIND, HookAudit, JournalEvent, RunJournal,
    SUBAGENT_KIND, SubagentCatalog,
};
pub use run_store::{FileAgentRunStore, RunMatch, RunSearchHit, RunStoreError};
pub use runtime::AgentRuntime;
pub use subagent::{
    BACKEND_PROTOCOL_VERSION, BackendOutcome, BackendRequest, CODE_BAD_OUTPUT, CODE_DEPTH_EXCEEDED,
    CODE_TERMINATED, DEFAULT_BACKEND_TIMEOUT, DEFAULT_MAX_ACTIVE, DEFAULT_MAX_DEPTH,
    ProcessBackend, STRUCTURED_OUTPUT_TOOL, SubagentBackend, SubagentPool, SubagentTool,
    TOOL_NAME as SUBAGENT_TOOL_NAME, install_subagent, install_subagent_with_backend,
};
pub use team::{AgentTeam, TeamBoardRun, TeamBoardTaskRun, TeamMember, TeamMemberRun, TeamRun};
pub use team_board::{
    BOARD_FILE, Board, BoardError, DEFAULT_MAX_PARALLEL, Drain, INBOX_DIR, JOURNAL_DIR, Journal,
    Mailbox, Message, NewTask, Problem, ProblemKind, Status, Task, TaskPatch, TeamBoardReport,
    board_problems, valid_name,
};

/// 工具对运行层的权限声明。运行层不执行未声明的副作用。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolPermission {
    Read,
    Write,
}

impl ToolPermission {
    pub fn is_write(self) -> bool {
        matches!(self, Self::Write)
    }
}

/// 工具会触及的宿主能力。运行层在 `SandboxPolicy` 未放行时直接拒绝，
/// 不依赖工具自己遵守；这是能力闸门，不是内核级隔离。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCapability {
    Network,
    Process,
    Filesystem,
}

/// 一次运行的沙箱策略。默认全部关闭；内置纯函数工具不声明能力，因此不受影响。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SandboxPolicy {
    pub allow_network: bool,
    pub allow_process: bool,
    pub allow_filesystem: bool,
}

impl SandboxPolicy {
    pub fn allows(self, capability: ToolCapability) -> bool {
        match capability {
            ToolCapability::Network => self.allow_network,
            ToolCapability::Process => self.allow_process,
            ToolCapability::Filesystem => self.allow_filesystem,
        }
    }
}

/// 给模型看的工具定义。`input_schema` 是 JSON Schema 的子集，不要求完整实现。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub permission: ToolPermission,
    #[serde(default)]
    pub capabilities: Vec<ToolCapability>,
    /// 单次调用超时。不填就用运行层的默认值；个别工具（模型/长任务）可以自己放大。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

impl ToolSpec {
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        input_schema: Value,
        permission: ToolPermission,
    ) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            input_schema,
            permission,
            capabilities: Vec::new(),
            timeout_ms: None,
        }
    }

    pub fn with_capabilities(mut self, capabilities: Vec<ToolCapability>) -> Self {
        self.capabilities = capabilities;
        self
    }

    /// 给单个工具设定超时；超时只终止这一次调用，不终止整个 run。
    pub fn with_timeout_ms(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = Some(timeout_ms.max(1));
        self
    }

    pub fn read(
        name: impl Into<String>,
        description: impl Into<String>,
        input_schema: Value,
    ) -> Self {
        Self::new(name, description, input_schema, ToolPermission::Read)
    }

    pub fn write(
        name: impl Into<String>,
        description: impl Into<String>,
        input_schema: Value,
    ) -> Self {
        Self::new(name, description, input_schema, ToolPermission::Write)
    }
}

/// 一次工具调用。`arguments` 必须是 JSON 对象，由具体工具校验。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub name: String,
    pub arguments: Value,
}

/// 工具执行上下文。运行层只传标识，不把整个 `ApiState` 暴露给工具。
#[derive(Debug, Clone, Default)]
pub struct ToolContext {
    pub run_id: String,
    pub step: usize,
    pub actor_id: Option<String>,
    pub chat_id: Option<String>,
}

/// 写工具执行前交给宿主确认的请求。宿主可以在这里弹窗、发审批消息或查策略。
#[derive(Debug, Clone)]
pub struct ApprovalRequest {
    pub tool: String,
    pub arguments: Value,
    pub run_id: String,
    pub step: usize,
    pub actor_id: Option<String>,
    pub chat_id: Option<String>,
}

/// 逐次人工确认钩子。返回 `Ok(false)` 表示拒绝；`Err` 表示审批通道故障。
#[async_trait]
pub trait ApprovalGate: Send + Sync {
    async fn approve(&self, request: &ApprovalRequest) -> Result<bool, String>;
}

/// 工具执行结果。失败也保留 `output`，方便模型看到结构化错误并换路径。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolResult {
    pub tool: String,
    pub ok: bool,
    pub output: Value,
    pub error: Option<String>,
    pub duration_ms: u64,
    /// 失败分类码。`hook_denied` 表示钩子否决，`hook_failed` 表示钩子崩溃或结果被扣下。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// 真正改写这条结果的钩子名，按安装顺序。只读消费者也能看见输出被装饰过。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hook_rewrites: Vec<String>,
}

impl ToolResult {
    pub fn success(tool: impl Into<String>, output: Value, duration_ms: u64) -> Self {
        Self {
            tool: tool.into(),
            ok: true,
            output,
            error: None,
            duration_ms,
            code: None,
            hook_rewrites: Vec::new(),
        }
    }

    pub fn failure(
        tool: impl Into<String>,
        output: Value,
        error: impl Into<String>,
        duration_ms: u64,
    ) -> Self {
        Self {
            tool: tool.into(),
            ok: false,
            output,
            error: Some(error.into()),
            duration_ms,
            code: None,
            hook_rewrites: Vec::new(),
        }
    }

    pub fn with_code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }

    pub fn with_hook_rewrites(mut self, rewrites: Vec<String>) -> Self {
        self.hook_rewrites = rewrites;
        self
    }
}

/// 工具层错误。运行层会把错误转成 observation，让模型有机会换工具/换参数。
#[derive(Debug, Error)]
pub enum ToolError {
    #[error("参数无效: {0}")]
    InvalidArguments(String),
    #[error("权限不足: {0}")]
    Denied(String),
    #[error("工具不存在: {0}")]
    NotFound(String),
    #[error("执行失败: {0}")]
    Failed(String),
}

/// 一个可被 Agent 调用的工具。实现方负责参数校验和真实副作用边界。
#[async_trait]
pub trait Tool: Send + Sync {
    fn spec(&self) -> ToolSpec;

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError>;
}

/// 工具注册表。工具名唯一，运行层按名字查权限与实现。
#[derive(Default, Clone)]
pub struct ToolRegistry {
    tools: BTreeMap<String, Arc<dyn Tool>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, tool: Arc<dyn Tool>) -> Result<(), AgentError> {
        let spec = tool.spec();
        let name = spec.name.trim();
        if name.is_empty() {
            return Err(AgentError::Config("工具名不能为空".into()));
        }
        if self.tools.contains_key(name) {
            return Err(AgentError::Config(format!("工具重复注册: {name}")));
        }
        self.tools.insert(name.to_string(), tool);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&Arc<dyn Tool>> {
        self.tools.get(name)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.tools.contains_key(name)
    }

    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    pub fn len(&self) -> usize {
        self.tools.len()
    }

    pub fn specs(&self) -> Vec<ToolSpec> {
        self.tools.values().map(|tool| tool.spec()).collect()
    }

    /// 复制一份注册表并去掉指定工具。子代理用它在每层移除旧的
    /// `subagent`，再按新的深度装一份新的，避免无限递归。
    pub fn without(&self, names: &[&str]) -> Self {
        let mut tools = self.tools.clone();
        for name in names {
            tools.remove(*name);
        }
        Self { tools }
    }

    pub async fn call(
        &self,
        name: &str,
        arguments: Value,
        context: &ToolContext,
    ) -> Result<ToolResult, AgentError> {
        let tool = self
            .get(name)
            .ok_or_else(|| AgentError::UnknownTool(name.to_string()))?;
        let started = std::time::Instant::now();
        let result = tool.call(arguments, context).await;
        let elapsed = started.elapsed();
        // 工具名进指标，长测后能直接看出哪个工具最贵、哪个老失败。
        metrics::observe(&format!("tool.{name}"), elapsed, result.is_ok());
        let duration_ms = elapsed.as_millis() as u64;
        match result {
            Ok(output) => Ok(ToolResult::success(name, output, duration_ms)),
            Err(err) => Ok(ToolResult::failure(
                name,
                serde_json::json!({"error": err.to_string()}),
                err.to_string(),
                duration_ms,
            )),
        }
    }
}

/// 模型输出的一步决策。运行层只接受这两种动作。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum AgentDecision {
    #[serde(alias = "call_tool")]
    Tool {
        tool: String,
        #[serde(default)]
        arguments: Value,
        #[serde(default)]
        thought: Option<String>,
    },
    /// 并行只读批次：模型一次给多个互不依赖的读取动作。
    /// 运行层只并发执行只读工具；批次里出现写工具会被拒绝，逼迫它单独下一步写。
    #[serde(alias = "tools", alias = "batch")]
    ToolBatch {
        #[serde(default)]
        calls: Vec<ToolCall>,
        #[serde(default)]
        thought: Option<String>,
    },
    Finish {
        answer: String,
        #[serde(default)]
        thought: Option<String>,
    },
}

impl AgentDecision {
    pub fn validate(&self) -> Result<(), AgentError> {
        match self {
            Self::Tool {
                tool, arguments, ..
            } => {
                if tool.trim().is_empty() {
                    return Err(AgentError::InvalidDecision("tool 不能为空".into()));
                }
                if !arguments.is_object() {
                    return Err(AgentError::InvalidDecision(
                        "arguments 必须是 JSON 对象".into(),
                    ));
                }
            }
            Self::Finish { answer, .. } => {
                if answer.trim().is_empty() {
                    return Err(AgentError::InvalidDecision("finish.answer 不能为空".into()));
                }
            }
            Self::ToolBatch { calls, .. } => {
                if calls.is_empty() {
                    return Err(AgentError::InvalidDecision(
                        "tool_batch.calls 不能为空".into(),
                    ));
                }
                if calls.len() > 8 {
                    return Err(AgentError::InvalidDecision(
                        "tool_batch.calls 一次最多 8 个".into(),
                    ));
                }
                for call in calls {
                    if call.name.trim().is_empty() {
                        return Err(AgentError::InvalidDecision(
                            "tool_batch 里的工具名不能为空".into(),
                        ));
                    }
                    if !call.arguments.is_object() {
                        return Err(AgentError::InvalidDecision(
                            "tool_batch 每个 arguments 必须是 JSON 对象".into(),
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

/// 一段已完成的多轮对话。只允许 user / assistant 两种角色；工具轨迹不跨运行复用。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentHistoryMessage {
    pub role: String,
    pub content: String,
}

/// 规划器请求。包含目标、工具清单和已经执行的步骤。
#[derive(Debug, Clone)]
pub struct PlannerRequest {
    pub goal: String,
    pub system: Option<String>,
    pub history: Vec<AgentHistoryMessage>,
    pub tools: Vec<ToolSpec>,
    pub steps: Vec<AgentStep>,
    pub step: usize,
    /// 已经压缩出的上下文笔记。规划器要把它放在“更早发生的事”位置，
    /// 不能当成用户刚说的话。
    pub context_note: Option<String>,
    /// 模型自己用 `todo.write` 维护的待办。每步原样带回提示词，
    /// 让长任务不必靠翻历史记住计划。
    pub todos: Option<String>,
}

/// 规划器输出：决策 + 本轮模型 usage。
#[derive(Debug, Clone)]
pub struct PlannerOutput {
    pub decision: AgentDecision,
    pub usage: AgentUsage,
}

/// 决策器。真实实现走模型；测试可以注入脚本化实现。
#[async_trait]
pub trait AgentPlanner: Send + Sync {
    async fn decide(&self, request: &PlannerRequest) -> Result<PlannerOutput, AgentError>;

    /// 带轻量事件的决策入口。默认实现保持原有行为；支持流式输出的规划器
    /// 可以在这里发 `Token` / `TokenReset`，让前端在最终 `Step` 之前就能看到
    /// 正在生成的答复。事件不写轨迹，失败或工具调用时由前端撤回预览。
    async fn decide_with_events(
        &self,
        request: &PlannerRequest,
        _run_id: &str,
        _events: Option<&UnboundedSender<AgentEvent>>,
    ) -> Result<PlannerOutput, AgentError> {
        self.decide(request).await
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub cached_tokens: u64,
}

impl AgentUsage {
    pub fn add(&mut self, other: Self) {
        self.prompt_tokens = self.prompt_tokens.saturating_add(other.prompt_tokens);
        self.completion_tokens = self
            .completion_tokens
            .saturating_add(other.completion_tokens);
        self.cached_tokens = self.cached_tokens.saturating_add(other.cached_tokens);
    }

    pub fn total(&self) -> u64 {
        self.prompt_tokens.saturating_add(self.completion_tokens)
    }
}

impl From<ChatUsage> for AgentUsage {
    fn from(value: ChatUsage) -> Self {
        Self {
            prompt_tokens: value.prompt_tokens,
            completion_tokens: value.completion_tokens,
            cached_tokens: value.cached_tokens,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    Running,
    Completed,
    Cancelled,
    MaxSteps,
    MaxToolCalls,
    Failed,
    Timeout,
}

impl AgentStatus {
    pub fn is_success(self) -> bool {
        matches!(self, Self::Completed)
    }

    pub fn is_running(self) -> bool {
        matches!(self, Self::Running)
    }
}

/// 一次运行创建时的预算快照，用于中断后按原预算恢复。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRunLimits {
    pub max_steps: usize,
    pub max_tool_calls: usize,
    pub allow_write: bool,
    #[serde(default)]
    pub allow_network: bool,
    #[serde(default)]
    pub allow_process: bool,
    #[serde(default)]
    pub allow_filesystem: bool,
    /// 测试/诊断失败后，是否禁止 Agent 直接结束并要求继续修复。
    #[serde(default)]
    pub auto_repair: bool,
    /// 自动修复守卫最多拒绝结束的次数。
    #[serde(default = "default_repair_attempts")]
    pub max_repair_attempts: usize,
    /// 本次运行暴露的工具画像；旧轨迹默认全部工具。
    #[serde(default)]
    pub tool_profile: AgentToolProfile,
}

/// 工具画像。运行层只保存快照，具体工具集合由 API 层按名字过滤。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentToolProfile {
    #[default]
    All,
    Roleplay,
    Creator,
    Engineering,
    General,
    /// 项目值守：只读的文件、代码索引、Git 与联网工具。
    Watch,
    /// 项目值守（可写）：在只读工具之外增加写文件、命令和测试；每个写/执行
    /// 工具仍由 API 层的审批通道逐次确认。
    WatchWrite,
}

impl AgentToolProfile {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Roleplay => "roleplay",
            Self::Creator => "creator",
            Self::Engineering => "engineering",
            Self::General => "general",
            Self::Watch => "watch",
            Self::WatchWrite => "watch_write",
        }
    }
}

fn default_repair_attempts() -> usize {
    3
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentAction {
    Tool {
        name: String,
        arguments: Value,
    },
    /// 一次并行执行多个只读工具。运行层保证：只读并发、遇写即拒，
    /// 写操作必须单独下一步调用，形成写屏障。
    ToolBatch {
        calls: Vec<ToolCall>,
    },
    Finish {
        answer: String,
    },
    Invalid {
        message: String,
    },
    Denied {
        name: String,
        reason: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentStep {
    pub index: usize,
    pub thought: Option<String>,
    pub action: AgentAction,
    pub observation: Option<Value>,
    pub error: Option<String>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentRun {
    pub id: String,
    /// 会话 id：同一段对话的多次执行共用一个。新建 run 等于自己的 id；
    /// 冷续跑、恢复、分叉沿用被续跑那次的 session_id。旧轨迹没有这个字段，
    /// 读出来是空串，用 [`AgentRun::session`] 取会回退到 run id。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub session_id: String,
    pub goal: String,
    pub status: AgentStatus,
    pub answer: Option<String>,
    pub steps: Vec<AgentStep>,
    pub usage: AgentUsage,
    pub tool_calls: usize,
    pub error: Option<String>,
    pub started_at_ms: u64,
    pub finished_at_ms: u64,
    /// 旧轨迹没有这个字段，恢复时回退到调用方策略。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<AgentRunLimits>,
    /// 已压缩出的笔记。旧轨迹没有，恢复时从头压。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_note: Option<String>,
    /// `steps[..compacted_steps]` 已经换成 `context_note`，不再进提示词。
    /// 轨迹本身仍然完整，压缩是“不再看”，不是“删掉”。
    #[serde(default)]
    pub compacted_steps: usize,
    /// 子代理消耗的 token 合计。父 run 的 usage 只算自己的规划调用。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_usage: Option<AgentUsage>,
}

impl AgentRun {
    /// 这段对话的会话 id。旧轨迹没有 `session_id`，回退成 run id，
    /// 让"一个 run 就是一段新对话"的老数据也能被同一套接口读。
    pub fn session(&self) -> &str {
        if self.session_id.is_empty() {
            &self.id
        } else {
            &self.session_id
        }
    }
}

/// 运行过程中可流式转发的事件。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    Started {
        run_id: String,
        goal: String,
        started_at_ms: u64,
        #[serde(default)]
        resumed: bool,
    },
    Step {
        step: AgentStep,
    },
    /// 轻量进度提示：模型思考或工具开始执行时立即发给前端，避免长时间无反馈。
    /// 不改变运行状态，也不参与恢复；正式轨迹仍由 `Step` 和 `Checkpoint` 承担。
    Progress {
        run_id: String,
        step: usize,
        phase: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        tool: Option<String>,
    },
    /// 模型正在生成的最终答复片段。只用于前端预览，不写轨迹；
    /// 最终文本仍以随后的 `Step` / `Finished` 为准。
    Token {
        run_id: String,
        step: usize,
        text: String,
    },
    /// 撤回当前步骤的 token 预览：模型实际选择了工具或结构化 JSON 决策，
    /// 已发出的片段不能当成最终答复展示。
    TokenReset {
        run_id: String,
        step: usize,
    },
    /// 运行中插话：用户在 Agent 执行途中补了一条消息，运行层已把它并入下一步上下文。
    /// 只用于回显，正式上下文仍以随后的 `Checkpoint` / `Finished` 为准。
    Steered {
        run_id: String,
        step: usize,
        text: String,
    },
    /// 钩子确实改写了一次请求或结果。只记录阶段和钩子名，不记录改写前后的正文，
    /// 避免把刚脱敏的字节又写回事件流。
    HookRewrite {
        run_id: String,
        step: usize,
        phase: String,
        hooks: Vec<String>,
    },
    /// 上下文压缩生命周期：start / summary / end / summary-error。
    /// 事件流里保留完整四段，失败也照实说，不静默丢弃历史。
    Compaction {
        run_id: String,
        at_step: usize,
        event: CompactionEvent,
    },
    /// 内部持久化事件：每步后带一份 `running` 轨迹，HTTP SSE 不转发。
    Checkpoint {
        run: AgentRun,
    },
    Finished {
        run: AgentRun,
    },
}

#[derive(Debug, Clone)]
pub struct AgentRunRequest {
    pub goal: String,
    pub system: Option<String>,
    /// 同一对话里已完成的轮次，按时间顺序；新任务为空。
    pub history: Vec<AgentHistoryMessage>,
    pub actor_id: Option<String>,
    pub chat_id: Option<String>,
    /// 可选：由调用方预分配 run id。HTTP 层用它先注册取消令牌；
    /// 普通调用留空时由运行层生成 uuid。
    pub run_id: Option<String>,
    /// 可选：调用方指定的会话 id。续跑/分叉时传进来，让新一步执行
    /// 落在同一段对话里；留空表示"自成一段新对话"。
    pub session_id: Option<String>,
    /// 可选：运行中插话的收件箱；每步开始前取空并入 `history`。
    pub steer: Option<AgentSteer>,
}

impl AgentRunRequest {
    pub fn new(goal: impl Into<String>) -> Self {
        Self {
            goal: goal.into(),
            system: None,
            history: Vec::new(),
            actor_id: None,
            chat_id: None,
            run_id: None,
            session_id: None,
            steer: None,
        }
    }
}

/// 运行中插话的收件箱。克隆共享同一队列；运行层每步开始前取空，
/// 把内容拼进对话历史，下一步模型就能看见新的方向。
#[derive(Debug, Clone, Default)]
pub struct AgentSteer {
    pending: Arc<std::sync::Mutex<Vec<String>>>,
}

impl AgentSteer {
    /// 追加一条插话，返回当前还没被运行层取走的条数。
    pub fn push(&self, text: impl Into<String>) -> usize {
        let text = text.into();
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !text.trim().is_empty() {
            pending.push(text);
        }
        pending.len()
    }

    /// 取走全部待处理插话。运行层每步调用一次。
    pub fn drain(&self) -> Vec<String> {
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::take(&mut *pending)
    }

    pub fn is_empty(&self) -> bool {
        self.pending
            .lock()
            .map(|pending| pending.is_empty())
            .unwrap_or(true)
    }
}

/// 运行中取消信号。克隆共享同一状态；`cancel` 后阻塞在模型或工具上的
/// 运行会被 `select!` 打断，并在轨迹里落到 [`AgentStatus::Cancelled`]。
#[derive(Debug, Clone, Default)]
pub struct AgentCancellation {
    cancelled: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl AgentCancellation {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        if !self.cancelled.swap(true, Ordering::SeqCst) {
            self.notify.notify_one();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// 等到取消信号。已经取消时立即返回。
    pub async fn cancelled(&self) {
        if self.is_cancelled() {
            return;
        }
        self.notify.notified().await;
    }

    /// 两个句柄是否共享同一份取消状态。用于注册表守卫避免误删后来者的令牌。
    pub fn same_signal(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.notify, &other.notify)
    }
}

#[derive(Debug, Clone)]
pub struct AgentPolicy {
    pub max_steps: usize,
    pub max_tool_calls: usize,
    pub max_parse_errors: usize,
    pub allow_write: bool,
    /// 非空时只允许这里列出的工具；空表示不限制。
    pub allowed_tools: Vec<String>,
    /// 永远禁止的工具；优先级高于 `allowed_tools`。
    pub denied_tools: Vec<String>,
    /// 工具能力闸门；默认拒绝网络、子进程和文件系统能力。
    pub sandbox: SandboxPolicy,
    pub timeout_ms: u64,
    /// 测试/诊断失败后禁止直接结束，强制下一轮继续修复。
    pub auto_repair: bool,
    /// 自动修复守卫最多拒绝结束的次数。
    pub max_repair_attempts: usize,
    /// 本次运行的工具画像；只用于轨迹快照，不参与运行层工具执行。
    pub tool_profile: AgentToolProfile,
    /// 单次工具调用的默认超时。`ToolSpec::timeout_ms` 非空时优先用工具自己的值。
    pub tool_timeout_ms: u64,
    /// 同一工具 + 同一参数重复调用到第 N 次时开始提示，到第 M 次直接拒跑。
    /// 不是“禁止重试”，而是防止模型在两三个动作之间原地打转把预算烧完。
    pub repeat_warn_at: usize,
    pub repeat_refuse_at: usize,
    /// 单条工具输出超过这个字节数就落盘，只把预览和前缀路径喂回模型。
    pub spill_threshold_bytes: usize,
    /// 动态工具发现：规划器只看核心工具 + 已发现工具，另给一个 `tool.search`
    /// 让模型自己把需要的工具捞出来。工具多时能显著缩短提示词。
    pub dynamic_tools: bool,
    /// 计划先行：在第一次写工具之前必须先落一份待办（`todo.write`）。
    pub plan_first: bool,
}

impl AgentPolicy {
    /// 返回工具被本次运行策略拒绝的原因；`None` 表示放行。
    pub fn tool_block_reason(&self, name: &str) -> Option<&'static str> {
        if self.denied_tools.iter().any(|tool| tool == name) {
            return Some("工具在本次运行的禁止清单中");
        }
        if !self.allowed_tools.is_empty() && !self.allowed_tools.iter().any(|tool| tool == name) {
            return Some("工具不在本次运行的允许清单中");
        }
        None
    }
}

impl Default for AgentPolicy {
    fn default() -> Self {
        Self {
            max_steps: 8,
            max_tool_calls: 8,
            max_parse_errors: 2,
            allow_write: false,
            allowed_tools: Vec::new(),
            denied_tools: Vec::new(),
            sandbox: SandboxPolicy::default(),
            timeout_ms: 300_000,
            auto_repair: false,
            max_repair_attempts: default_repair_attempts(),
            tool_profile: AgentToolProfile::All,
            tool_timeout_ms: 120_000,
            repeat_warn_at: 3,
            repeat_refuse_at: 12,
            spill_threshold_bytes: 32 * 1024,
            dynamic_tools: false,
            plan_first: false,
        }
    }
}

#[derive(Debug, Error)]
pub enum AgentError {
    #[error("模型调用失败: {0}")]
    Model(#[from] dimworld_llm::LlmError),
    #[error("工具不存在: {0}")]
    UnknownTool(String),
    #[error("工具执行失败: {0}")]
    Tool(#[from] ToolError),
    #[error("模型没有返回合法决策: {0}")]
    InvalidDecision(String),
    #[error("Agent 钩子失败: {0}")]
    HookFailed(String),
    #[error("Agent 运行超时")]
    Timeout,
    #[error("Agent 配置错误: {0}")]
    Config(String),
    #[error("Agent 运行不可恢复: {0}")]
    NotResumable(String),
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default()
}
