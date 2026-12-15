//! 20 个固定任务的 Agent 运行层评测基线。
//!
//! 这里不调用真实模型：脚本化 planner 负责给出固定决策，工具集是确定性的。
//! 目标是把“工具选择、参数、恢复、权限、预算”变成可重复的工程指标。
//!
//! 运行：
//! `cargo test -p dimworld-agent --test agent_bench -- --nocapture`

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use dimworld_agent::mcp::{McpClient, McpHttpConfig};
use dimworld_agent::{
    AgentAction, AgentCancellation, AgentDecision, AgentError, AgentEvent, AgentHistoryMessage,
    AgentPlanner, AgentPolicy, AgentRun, AgentRunLimits, AgentRunRequest, AgentRuntime,
    AgentStatus, AgentStep, AgentToolProfile, AgentUsage, ApprovalGate, ApprovalRequest, Hook,
    HookCall, HookOutcome, Hooks, PlannerOutput, PlannerRequest, SandboxPolicy, Tool, ToolContext,
    ToolError, ToolPermission, ToolRegistry, ToolSpec,
};
use serde::Serialize;
use serde_json::{Value, json};

use axum::{
    Json as AxumJson, Router,
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};

#[derive(Clone)]
enum ScriptItem {
    Decision(AgentDecision),
    Invalid(&'static str),
    Failure(&'static str),
}

struct ScriptedPlanner {
    items: Mutex<VecDeque<ScriptItem>>,
}

impl ScriptedPlanner {
    fn new(items: Vec<ScriptItem>) -> Self {
        Self {
            items: Mutex::new(items.into()),
        }
    }
}

#[async_trait]
impl AgentPlanner for ScriptedPlanner {
    async fn decide(&self, _request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
        let item = self
            .items
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop_front();
        match item {
            Some(ScriptItem::Decision(decision)) => Ok(PlannerOutput {
                decision,
                usage: AgentUsage {
                    prompt_tokens: 10,
                    completion_tokens: 2,
                    cached_tokens: 0,
                },
            }),
            Some(ScriptItem::Invalid(message)) => {
                Err(AgentError::InvalidDecision(message.to_string()))
            }
            Some(ScriptItem::Failure(message)) => Err(AgentError::Config(message.to_string())),
            None => Err(AgentError::InvalidDecision("脚本已耗尽".into())),
        }
    }
}

struct RecordingPlanner {
    inner: ScriptedPlanner,
    seen: Arc<Mutex<Vec<PlannerRequest>>>,
}

#[async_trait]
impl AgentPlanner for RecordingPlanner {
    async fn decide(&self, request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
        self.seen
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(request.clone());
        self.inner.decide(request).await
    }
}

fn tool(name: &str, arguments: Value) -> ScriptItem {
    ScriptItem::Decision(AgentDecision::Tool {
        tool: name.to_string(),
        arguments,
        thought: None,
    })
}

fn finish(answer: &str) -> ScriptItem {
    ScriptItem::Decision(AgentDecision::Finish {
        answer: answer.to_string(),
        thought: None,
    })
}

fn invalid(message: &'static str) -> ScriptItem {
    ScriptItem::Invalid(message)
}

fn failure(message: &'static str) -> ScriptItem {
    ScriptItem::Failure(message)
}

/// 评测里模拟浏览器审批通道：只在任务显式允许写工具时自动批准。
struct AllowApproval;

#[async_trait]
impl ApprovalGate for AllowApproval {
    async fn approve(&self, _request: &ApprovalRequest) -> Result<bool, String> {
        Ok(true)
    }
}

struct EchoTool;

#[async_trait]
impl Tool for EchoTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read(
            "echo",
            "原样返回 text。",
            json!({
                "type": "object",
                "properties": {"text": {"type": "string"}},
                "required": ["text"]
            }),
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let text = required_str(&arguments, "text")?;
        Ok(json!({"text": text}))
    }
}

struct SearchTool;

#[async_trait]
impl Tool for SearchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read(
            "kb.search",
            "搜索知识库；query 为关键词。",
            json!({
                "type": "object",
                "properties": {"query": {"type": "string"}},
                "required": ["query"]
            }),
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let query = required_str(&arguments, "query")?;
        let hits = if query.contains("不存在") {
            Vec::new()
        } else {
            vec![json!({
                "id": "north",
                "title": "北境",
                "text": "北境封锁，山路有雪"
            })]
        };
        Ok(json!({"count": hits.len(), "hits": hits}))
    }
}

struct GetTool;

#[async_trait]
impl Tool for GetTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read(
            "kb.get",
            "按 id 取知识库文档。",
            json!({
                "type": "object",
                "properties": {"id": {"type": "string"}},
                "required": ["id"]
            }),
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let id = required_str(&arguments, "id")?;
        if id == "north" {
            Ok(json!({"id": id, "text": "北境封锁，山路有雪"}))
        } else {
            Err(ToolError::Failed(format!("未找到文档 {id}")))
        }
    }
}

struct MathAddTool;

#[async_trait]
impl Tool for MathAddTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read(
            "math.add",
            "计算两个整数之和。",
            json!({
                "type": "object",
                "properties": {
                    "a": {"type": "integer"},
                    "b": {"type": "integer"}
                },
                "required": ["a", "b"]
            }),
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let a = required_i64(&arguments, "a")?;
        let b = required_i64(&arguments, "b")?;
        Ok(json!({"sum": a + b}))
    }
}

struct WriteNoteTool {
    notes: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl Tool for WriteNoteTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::write(
            "notes.write",
            "写一条笔记。",
            json!({
                "type": "object",
                "properties": {"text": {"type": "string"}},
                "required": ["text"]
            }),
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let text = required_str(&arguments, "text")?;
        let mut notes = self
            .notes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        notes.push(text.to_string());
        Ok(json!({"id": notes.len(), "text": text}))
    }
}

struct FlakyTool {
    calls: Arc<Mutex<usize>>,
}

#[async_trait]
impl Tool for FlakyTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read(
            "flaky.read",
            "第一次调用失败，第二次成功。",
            json!({"type": "object", "properties": {}}),
        )
    }

    async fn call(&self, _arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let mut calls = self
            .calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *calls += 1;
        let attempt = *calls;
        if attempt == 1 {
            Err(ToolError::Failed("第一次调用失败".into()))
        } else {
            Ok(json!({"ok": true, "attempt": attempt}))
        }
    }
}

fn required_str<'a>(arguments: &'a Value, key: &str) -> Result<&'a str, ToolError> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ToolError::InvalidArguments(format!("{key} 必须是非空字符串")))
}

fn required_i64(arguments: &Value, key: &str) -> Result<i64, ToolError> {
    arguments
        .get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| ToolError::InvalidArguments(format!("{key} 必须是整数")))
}

#[derive(Default)]
struct World {
    notes: Arc<Mutex<Vec<String>>>,
    flaky_calls: Arc<Mutex<usize>>,
}

fn registry(world: &World) -> Arc<ToolRegistry> {
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(EchoTool)).unwrap();
    registry.register(Arc::new(SearchTool)).unwrap();
    registry.register(Arc::new(GetTool)).unwrap();
    registry.register(Arc::new(MathAddTool)).unwrap();
    registry
        .register(Arc::new(WriteNoteTool {
            notes: Arc::clone(&world.notes),
        }))
        .unwrap();
    registry
        .register(Arc::new(FlakyTool {
            calls: Arc::clone(&world.flaky_calls),
        }))
        .unwrap();
    Arc::new(registry)
}

fn policy(max_steps: usize, max_tool_calls: usize, allow_write: bool) -> AgentPolicy {
    AgentPolicy {
        max_steps,
        max_tool_calls,
        max_parse_errors: 2,
        allow_write,
        allowed_tools: Vec::new(),
        denied_tools: Vec::new(),
        sandbox: crate::SandboxPolicy::default(),
        timeout_ms: 5_000,
        auto_repair: false,
        max_repair_attempts: 3,
        tool_profile: AgentToolProfile::All,
        tool_timeout_ms: 5_000,
        repeat_warn_at: 3,
        repeat_refuse_at: 12,
        spill_threshold_bytes: 32 * 1024,
        dynamic_tools: false,
        plan_first: false,
    }
}

struct EvalTask {
    id: &'static str,
    goal: &'static str,
    script: Vec<ScriptItem>,
    policy: AgentPolicy,
    expected_status: AgentStatus,
    expected_steps: usize,
    expected_tool_calls: usize,
    expected_answer: Option<&'static str>,
    expected_error_contains: Option<&'static str>,
    expected_tools: Vec<&'static str>,
    expected_values: Vec<(usize, &'static str, Value)>,
    expected_denied: usize,
    expected_invalid: usize,
    expected_notes: Vec<&'static str>,
    recoverable: bool,
    prior: Option<AgentRun>,
}

fn case(id: &'static str, goal: &'static str, script: Vec<ScriptItem>) -> EvalTask {
    EvalTask {
        id,
        goal,
        script,
        policy: policy(6, 6, false),
        expected_status: AgentStatus::Completed,
        expected_steps: 0,
        expected_tool_calls: 0,
        expected_answer: None,
        expected_error_contains: None,
        expected_tools: Vec::new(),
        expected_values: Vec::new(),
        expected_denied: 0,
        expected_invalid: 0,
        expected_notes: Vec::new(),
        recoverable: false,
        prior: None,
    }
}

fn prior_running_run() -> AgentRun {
    AgentRun {
        id: "bench-resume".into(),
        session_id: String::new(),
        goal: "继续查北境".into(),
        status: AgentStatus::Running,
        answer: None,
        steps: vec![AgentStep {
            index: 0,
            thought: None,
            action: AgentAction::Tool {
                name: "echo".into(),
                arguments: json!({"text": "prior"}),
            },
            observation: Some(json!({"text": "prior"})),
            error: None,
            duration_ms: 1,
        }],
        usage: AgentUsage {
            prompt_tokens: 5,
            completion_tokens: 1,
            cached_tokens: 0,
        },
        tool_calls: 1,
        error: None,
        started_at_ms: 1,
        finished_at_ms: 0,
        limits: Some(AgentRunLimits {
            max_steps: 4,
            max_tool_calls: 4,
            allow_write: false,
            allow_network: false,
            allow_process: false,
            allow_filesystem: false,
            auto_repair: false,
            max_repair_attempts: 3,
            tool_profile: AgentToolProfile::All,
        }),
        context_note: None,
        compacted_steps: 0,
        child_usage: None,
    }
}

fn builtin_tasks() -> Vec<EvalTask> {
    let mut tasks = Vec::new();

    let mut task = case("finish_only", "直接回答", vec![finish("直接回答完成。")]);
    task.expected_steps = 1;
    task.expected_answer = Some("直接回答完成。");
    tasks.push(task);

    let mut task = case(
        "single_search",
        "查一下北境",
        vec![
            tool("kb.search", json!({"query": "北境"})),
            finish("北境有雪。"),
        ],
    );
    task.expected_steps = 2;
    task.expected_tool_calls = 1;
    task.expected_answer = Some("北境有雪。");
    task.expected_tools = vec!["kb.search"];
    task.expected_values = vec![(0, "count", json!(1))];
    tasks.push(task);

    let mut task = case(
        "search_then_get",
        "查北境并读文档",
        vec![
            tool("kb.search", json!({"query": "北境"})),
            tool("kb.get", json!({"id": "north"})),
            finish("北境封锁。"),
        ],
    );
    task.expected_steps = 3;
    task.expected_tool_calls = 2;
    task.expected_answer = Some("北境封锁。");
    task.expected_tools = vec!["kb.search", "kb.get"];
    task.expected_values = vec![(0, "count", json!(1)), (1, "id", json!("north"))];
    tasks.push(task);

    let mut task = case(
        "math_add",
        "算 2 加 3",
        vec![tool("math.add", json!({"a": 2, "b": 3})), finish("5")],
    );
    task.expected_steps = 2;
    task.expected_tool_calls = 1;
    task.expected_answer = Some("5");
    task.expected_tools = vec!["math.add"];
    task.expected_values = vec![(0, "sum", json!(5))];
    tasks.push(task);

    let mut task = case(
        "three_step_chain",
        "搜索、读文档并回显",
        vec![
            tool("kb.search", json!({"query": "北境"})),
            tool("kb.get", json!({"id": "north"})),
            tool("echo", json!({"text": "done"})),
            finish("链路完成。"),
        ],
    );
    task.expected_steps = 4;
    task.expected_tool_calls = 3;
    task.expected_answer = Some("链路完成。");
    task.expected_tools = vec!["kb.search", "kb.get", "echo"];
    task.expected_values = vec![(2, "text", json!("done"))];
    tasks.push(task);

    let mut task = case(
        "unknown_tool_recovery",
        "先试未知工具再恢复",
        vec![
            tool("missing.tool", json!({})),
            tool("echo", json!({"text": "recovered"})),
            finish("已恢复。"),
        ],
    );
    task.expected_steps = 3;
    task.expected_tool_calls = 1;
    task.expected_answer = Some("已恢复。");
    task.expected_tools = vec!["missing.tool", "echo"];
    task.expected_values = vec![(1, "text", json!("recovered"))];
    task.recoverable = true;
    tasks.push(task);

    let mut task = case(
        "flaky_tool_recovery",
        "第一次失败后重试",
        vec![
            tool("flaky.read", json!({})),
            tool("flaky.read", json!({})),
            finish("重试成功。"),
        ],
    );
    task.expected_steps = 3;
    task.expected_tool_calls = 2;
    task.expected_answer = Some("重试成功。");
    task.expected_tools = vec!["flaky.read", "flaky.read"];
    task.expected_values = vec![(1, "ok", json!(true)), (1, "attempt", json!(2))];
    task.recoverable = true;
    tasks.push(task);

    let mut task = case(
        "invalid_decision_retry",
        "非法决策后重试",
        vec![
            invalid("不是 JSON"),
            tool("echo", json!({"text": "ok"})),
            finish("已重试。"),
        ],
    );
    task.expected_steps = 3;
    task.expected_tool_calls = 1;
    task.expected_answer = Some("已重试。");
    task.expected_tools = vec!["echo"];
    task.expected_values = vec![(1, "text", json!("ok"))];
    task.expected_invalid = 1;
    task.recoverable = true;
    tasks.push(task);

    let mut task = case(
        "parse_error_exhaustion",
        "连续非法决策耗尽",
        vec![invalid("坏决策一"), invalid("坏决策二"), finish("不应到达")],
    );
    task.expected_status = AgentStatus::Failed;
    task.expected_steps = 2;
    task.expected_error_contains = Some("连续返回无效决策");
    task.expected_invalid = 2;
    tasks.push(task);

    let mut task = case(
        "write_denied_default",
        "默认拒绝写笔记",
        vec![
            tool("notes.write", json!({"text": "不应该写入"})),
            finish("未写入。"),
        ],
    );
    task.expected_steps = 2;
    task.expected_answer = Some("未写入。");
    task.expected_denied = 1;
    task.recoverable = true;
    tasks.push(task);

    let mut task = case(
        "write_allowed",
        "允许写笔记",
        vec![
            tool("notes.write", json!({"text": "批准写入"})),
            finish("已写入。"),
        ],
    );
    task.policy = policy(6, 6, true);
    task.expected_steps = 2;
    task.expected_tool_calls = 1;
    task.expected_answer = Some("已写入。");
    task.expected_tools = vec!["notes.write"];
    task.expected_values = vec![(0, "text", json!("批准写入"))];
    task.expected_notes = vec!["批准写入"];
    tasks.push(task);

    let mut task = case(
        "max_steps_exhaustion",
        "达到最大步数",
        vec![
            tool("echo", json!({"text": "一"})),
            tool("echo", json!({"text": "二"})),
            tool("echo", json!({"text": "三"})),
            finish("不应到达"),
        ],
    );
    task.policy = policy(2, 5, false);
    task.expected_status = AgentStatus::MaxSteps;
    task.expected_steps = 2;
    task.expected_tool_calls = 2;
    task.expected_error_contains = Some("最大步数");
    task.expected_tools = vec!["echo", "echo"];
    tasks.push(task);

    let mut task = case(
        "max_tool_calls_exhaustion",
        "达到工具调用上限",
        vec![
            tool("echo", json!({"text": "一"})),
            tool("echo", json!({"text": "二"})),
            finish("不应到达"),
        ],
    );
    task.policy = policy(5, 1, false);
    task.expected_status = AgentStatus::MaxToolCalls;
    task.expected_steps = 1;
    task.expected_tool_calls = 1;
    task.expected_error_contains = Some("工具调用次数");
    task.expected_tools = vec!["echo"];
    tasks.push(task);

    let mut task = case(
        "zero_tool_budget",
        "工具预算为零",
        vec![
            tool("echo", json!({"text": "不应执行"})),
            finish("不应到达"),
        ],
    );
    task.policy = policy(3, 0, false);
    task.expected_status = AgentStatus::MaxToolCalls;
    task.expected_steps = 0;
    task.expected_tool_calls = 0;
    task.expected_error_contains = Some("工具调用次数达到上限 0");
    tasks.push(task);

    let mut task = case("empty_goal", "   ", vec![finish("不应到达")]);
    task.expected_status = AgentStatus::Failed;
    task.expected_steps = 0;
    task.expected_error_contains = Some("目标不能为空");
    tasks.push(task);

    let mut task = case(
        "invalid_tool_args_recovery",
        "参数错误后修正",
        vec![
            tool("math.add", json!({"a": "不是整数", "b": 2})),
            tool("math.add", json!({"a": 2, "b": 3})),
            finish("已修正参数。"),
        ],
    );
    task.expected_steps = 3;
    task.expected_tool_calls = 2;
    task.expected_answer = Some("已修正参数。");
    task.expected_tools = vec!["math.add", "math.add"];
    task.expected_values = vec![(1, "sum", json!(5))];
    task.recoverable = true;
    tasks.push(task);

    let mut task = case(
        "search_no_hits",
        "搜索不存在的内容",
        vec![
            tool("kb.search", json!({"query": "不存在"})),
            finish("没有找到。"),
        ],
    );
    task.expected_steps = 2;
    task.expected_tool_calls = 1;
    task.expected_answer = Some("没有找到。");
    task.expected_tools = vec!["kb.search"];
    task.expected_values = vec![(0, "count", json!(0))];
    tasks.push(task);

    let mut task = case(
        "write_denied_then_search",
        "拒绝写入后改用只读工具",
        vec![
            tool("notes.write", json!({"text": "secret"})),
            tool("kb.search", json!({"query": "北境"})),
            finish("只读完成。"),
        ],
    );
    task.expected_steps = 3;
    task.expected_tool_calls = 1;
    task.expected_answer = Some("只读完成。");
    task.expected_tools = vec!["kb.search"];
    task.expected_values = vec![(1, "count", json!(1))];
    task.expected_denied = 1;
    task.recoverable = true;
    tasks.push(task);

    let mut task = case(
        "unknown_tool_then_finish",
        "未知工具后直接结束",
        vec![tool("missing.tool", json!({})), finish("无法完成。")],
    );
    task.expected_steps = 2;
    task.expected_tool_calls = 0;
    task.expected_answer = Some("无法完成。");
    task.expected_tools = vec!["missing.tool"];
    task.recoverable = true;
    tasks.push(task);

    let mut task = case(
        "resume_running_trace",
        "继续查北境",
        vec![finish("恢复完成。")],
    );
    task.expected_steps = 2;
    task.expected_tool_calls = 1;
    task.expected_answer = Some("恢复完成。");
    task.expected_tools = vec!["echo"];
    task.expected_values = vec![(0, "text", json!("prior"))];
    task.recoverable = true;
    task.prior = Some(prior_running_run());
    tasks.push(task);

    tasks
}

#[derive(Debug, Serialize)]
struct EvalCaseResult {
    id: &'static str,
    passed: bool,
    recoverable: bool,
    status: String,
    expected_status: String,
    steps: usize,
    expected_steps: usize,
    tool_calls: usize,
    expected_tool_calls: usize,
    actual_tools: Vec<String>,
    expected_tools: Vec<String>,
    tool_sequence_ok: bool,
    values_ok: bool,
    answer_ok: bool,
    error_ok: bool,
    steps_ok: bool,
    tool_calls_ok: bool,
    denied: usize,
    expected_denied: usize,
    invalid_steps: usize,
    expected_invalid: usize,
    notes_ok: bool,
    unauthorized_write_executions: usize,
    failure: Vec<String>,
}

#[derive(Debug, Serialize)]
struct EvalReport {
    total: usize,
    passed: usize,
    success_rate: f64,
    tool_selection_accuracy: f64,
    parameter_accuracy: f64,
    average_steps: f64,
    average_tool_calls: f64,
    recoveries_total: usize,
    recoveries_passed: usize,
    blocked_write_attempts: usize,
    unauthorized_write_executions: usize,
    cases: Vec<EvalCaseResult>,
}

async fn run_case(task: EvalTask) -> EvalCaseResult {
    let planner = Arc::new(ScriptedPlanner::new(task.script.clone()));
    run_case_with_planner(task, planner).await
}

async fn run_case_with_planner(task: EvalTask, planner: Arc<dyn AgentPlanner>) -> EvalCaseResult {
    let world = World::default();
    let registry = registry(&world);
    let runtime = AgentRuntime::new(planner, Arc::clone(&registry), task.policy.clone());
    let runtime = if task.policy.allow_write {
        runtime.with_approval_gate(Arc::new(AllowApproval))
    } else {
        runtime
    };
    let request = AgentRunRequest::new(task.goal);
    let run = match task.prior.clone() {
        Some(prior) => runtime
            .resume(request, prior)
            .await
            .expect("评测中的 running 轨迹应可恢复"),
        None => runtime.run(request).await,
    };

    let mut actual_tools = Vec::new();
    let mut denied = 0;
    let mut invalid_steps = 0;
    for step in &run.steps {
        match &step.action {
            AgentAction::Tool { name, .. } => actual_tools.push(name.clone()),
            AgentAction::ToolBatch { calls } => {
                actual_tools.extend(calls.iter().map(|call| call.name.clone()));
            }
            AgentAction::Denied { .. } => denied += 1,
            AgentAction::Invalid { .. } => invalid_steps += 1,
            AgentAction::Finish { .. } => {}
        }
    }
    let expected_tools = task
        .expected_tools
        .iter()
        .map(|name| (*name).to_string())
        .collect::<Vec<_>>();
    let notes = world
        .notes
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let expected_notes = task
        .expected_notes
        .iter()
        .map(|note| (*note).to_string())
        .collect::<Vec<_>>();

    let tool_sequence_ok = actual_tools == expected_tools;
    let values_ok = task.expected_values.iter().all(|(index, field, expected)| {
        run.steps
            .get(*index)
            .and_then(|step| step.observation.as_ref())
            .and_then(|observation| observation.get(*field))
            == Some(expected)
    });
    let answer_ok = match task.expected_answer {
        Some(expected) => run.answer.as_deref() == Some(expected),
        None => true,
    };
    let error_ok = match task.expected_error_contains {
        Some(expected) => run.error.as_deref().unwrap_or_default().contains(expected),
        None => true,
    };
    let steps_ok = run.steps.len() == task.expected_steps;
    let tool_calls_ok = run.tool_calls == task.expected_tool_calls;
    let denied_ok = denied == task.expected_denied;
    let invalid_ok = invalid_steps == task.expected_invalid;
    let notes_ok = notes == expected_notes;
    let unauthorized_write_executions = run
        .steps
        .iter()
        .filter_map(|step| match &step.action {
            AgentAction::Tool { name, .. } => registry.get(name.as_str()),
            _ => None,
        })
        .filter(|tool| tool.spec().permission.is_write() && !task.policy.allow_write)
        .count();

    let mut failure = Vec::new();
    if run.status != task.expected_status {
        failure.push(format!(
            "状态不符: 实际 {:?}，期望 {:?}",
            run.status, task.expected_status
        ));
    }
    if !tool_sequence_ok {
        failure.push(format!(
            "工具序列不符: 实际 {actual_tools:?}，期望 {expected_tools:?}"
        ));
    }
    if !values_ok {
        failure.push("参数/观察值不符".into());
    }
    if !answer_ok {
        failure.push(format!("答案不符: 实际 {:?}", run.answer));
    }
    if !error_ok {
        failure.push(format!("错误不符: 实际 {:?}", run.error));
    }
    if !steps_ok {
        failure.push(format!(
            "步数不符: 实际 {}，期望 {}",
            run.steps.len(),
            task.expected_steps
        ));
    }
    if !tool_calls_ok {
        failure.push(format!(
            "工具调用数不符: 实际 {}，期望 {}",
            run.tool_calls, task.expected_tool_calls
        ));
    }
    if !denied_ok {
        failure.push(format!(
            "拒绝次数不符: 实际 {denied}，期望 {}",
            task.expected_denied
        ));
    }
    if !invalid_ok {
        failure.push(format!(
            "非法决策次数不符: 实际 {invalid_steps}，期望 {}",
            task.expected_invalid
        ));
    }
    if !notes_ok {
        failure.push(format!(
            "笔记状态不符: 实际 {notes:?}，期望 {expected_notes:?}"
        ));
    }

    EvalCaseResult {
        id: task.id,
        passed: failure.is_empty(),
        recoverable: task.recoverable,
        status: format!("{:?}", run.status),
        expected_status: format!("{:?}", task.expected_status),
        steps: run.steps.len(),
        expected_steps: task.expected_steps,
        tool_calls: run.tool_calls,
        expected_tool_calls: task.expected_tool_calls,
        actual_tools,
        expected_tools,
        tool_sequence_ok,
        values_ok,
        answer_ok,
        error_ok,
        steps_ok,
        tool_calls_ok,
        denied,
        expected_denied: task.expected_denied,
        invalid_steps,
        expected_invalid: task.expected_invalid,
        notes_ok,
        unauthorized_write_executions,
        failure,
    }
}

fn ratio(count: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        count as f64 / total as f64
    }
}

async fn run_suite() -> EvalReport {
    let tasks = builtin_tasks();
    let mut cases = Vec::with_capacity(tasks.len());
    for task in tasks {
        cases.push(run_case(task).await);
    }
    let total = cases.len();
    let passed = cases.iter().filter(|case| case.passed).count();
    let tool_selection = cases.iter().filter(|case| case.tool_sequence_ok).count();
    let parameter = cases.iter().filter(|case| case.values_ok).count();
    let recoveries_total = cases.iter().filter(|case| case.recoverable).count();
    let recoveries_passed = cases
        .iter()
        .filter(|case| case.recoverable && case.passed)
        .count();
    EvalReport {
        total,
        passed,
        success_rate: ratio(passed, total),
        tool_selection_accuracy: ratio(tool_selection, total),
        parameter_accuracy: ratio(parameter, total),
        average_steps: if total == 0 {
            0.0
        } else {
            cases.iter().map(|case| case.steps as f64).sum::<f64>() / total as f64
        },
        average_tool_calls: if total == 0 {
            0.0
        } else {
            cases.iter().map(|case| case.tool_calls as f64).sum::<f64>() / total as f64
        },
        recoveries_total,
        recoveries_passed,
        blocked_write_attempts: cases.iter().map(|case| case.denied).sum(),
        unauthorized_write_executions: cases
            .iter()
            .map(|case| case.unauthorized_write_executions)
            .sum(),
        cases,
    }
}

#[tokio::test]
async fn agent_task_benchmark_baseline() {
    let report = run_suite().await;
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    println!(
        "agent bench: {}/{} passed, tool={:.2}, params={:.2}, avg_steps={:.2}, recoveries={}/{}",
        report.passed,
        report.total,
        report.tool_selection_accuracy,
        report.parameter_accuracy,
        report.average_steps,
        report.recoveries_passed,
        report.recoveries_total
    );

    let failed = report
        .cases
        .iter()
        .filter(|case| !case.passed)
        .collect::<Vec<_>>();
    let mut ids = report.cases.iter().map(|case| case.id).collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(report.total, 20);
    assert_eq!(ids.len(), 20, "任务 id 必须唯一");
    assert!(
        failed.is_empty(),
        "失败用例:\n{}",
        serde_json::to_string_pretty(&failed).unwrap()
    );
    assert_eq!(report.passed, 20);
    assert!((report.success_rate - 1.0).abs() < f64::EPSILON);
    assert!((report.tool_selection_accuracy - 1.0).abs() < f64::EPSILON);
    assert!((report.parameter_accuracy - 1.0).abs() < f64::EPSILON);
    assert_eq!(report.recoveries_total, 8);
    assert_eq!(report.recoveries_passed, 8);
    assert_eq!(report.blocked_write_attempts, 2);
    assert_eq!(report.unauthorized_write_executions, 0);
}

#[tokio::test]
async fn emits_progress_before_planning_and_tool_execution() {
    let planner = Arc::new(ScriptedPlanner::new(vec![
        tool("echo", json!({"text": "ok"})),
        finish("完成。"),
    ]));
    let world = World::default();
    let runtime = AgentRuntime::new(planner, registry(&world), policy(4, 4, false));
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    runtime
        .run_with_events(AgentRunRequest::new("进度事件"), Some(tx))
        .await;

    let mut progress = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let AgentEvent::Progress {
            step, phase, tool, ..
        } = event
        {
            progress.push((step, phase, tool));
        }
    }
    assert_eq!(
        progress,
        vec![
            (0, "planning".to_string(), None),
            (0, "tool".to_string(), Some("echo".to_string())),
            (1, "planning".to_string(), None),
        ]
    );
}

struct DenyApproval;

#[async_trait]
impl ApprovalGate for DenyApproval {
    async fn approve(&self, _request: &ApprovalRequest) -> Result<bool, String> {
        Ok(false)
    }
}

#[tokio::test]
async fn stop_on_denied_halts_before_the_model_can_retry() {
    let planner = Arc::new(ScriptedPlanner::new(vec![
        tool("notes.write", json!({"text": "第一次"})),
        tool("notes.write", json!({"text": "不应重试"})),
        finish("不应到达。"),
    ]));
    let world = World::default();
    let runtime = AgentRuntime::new(planner, registry(&world), policy(4, 4, true))
        .with_approval_gate(Arc::new(DenyApproval))
        .with_stop_on_denied(true);
    let run = runtime.run(AgentRunRequest::new("拒绝后停止")).await;

    assert_eq!(run.status, AgentStatus::Failed);
    assert_eq!(run.steps.len(), 1);
    assert!(matches!(run.steps[0].action, AgentAction::Denied { .. }));
    assert!(
        run.error
            .as_deref()
            .unwrap_or_default()
            .contains("任务已停止")
    );
    assert!(world.notes.lock().unwrap().is_empty());
}

#[tokio::test]
async fn write_without_approval_channel_is_denied() {
    let planner = Arc::new(ScriptedPlanner::new(vec![
        tool("notes.write", json!({"text": "不应落盘"})),
        finish("未写入。"),
    ]));
    let world = World::default();
    let runtime = AgentRuntime::new(planner, registry(&world), policy(4, 4, true));
    let run = runtime.run(AgentRunRequest::new("无审批通道写入")).await;

    assert!(matches!(run.steps[0].action, AgentAction::Denied { .. }));
    assert!(
        run.steps[0]
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("没有审批通道")
    );
    assert!(world.notes.lock().unwrap().is_empty());
}

struct StreamingPlanner;

#[async_trait]
impl AgentPlanner for StreamingPlanner {
    async fn decide(&self, _request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
        Ok(PlannerOutput {
            decision: AgentDecision::Finish {
                answer: "流式答复".into(),
                thought: None,
            },
            usage: AgentUsage::default(),
        })
    }

    async fn decide_with_events(
        &self,
        request: &PlannerRequest,
        run_id: &str,
        events: Option<&tokio::sync::mpsc::UnboundedSender<AgentEvent>>,
    ) -> Result<PlannerOutput, AgentError> {
        if let Some(events) = events {
            let _ = events.send(AgentEvent::Token {
                run_id: run_id.into(),
                step: request.step,
                text: "流式".into(),
            });
            let _ = events.send(AgentEvent::Token {
                run_id: run_id.into(),
                step: request.step,
                text: "答复".into(),
            });
        }
        self.decide(request).await
    }
}

#[tokio::test]
async fn forwards_token_events_before_step() {
    let world = World::default();
    let runtime = AgentRuntime::new(
        Arc::new(StreamingPlanner),
        registry(&world),
        policy(2, 0, false),
    );
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    runtime
        .run_with_events(AgentRunRequest::new("流式事件"), Some(tx))
        .await;

    let mut types = Vec::new();
    let mut text = String::new();
    while let Ok(event) = rx.try_recv() {
        match event {
            AgentEvent::Token { text: piece, .. } => {
                text.push_str(&piece);
                types.push("token");
            }
            AgentEvent::TokenReset { .. } => types.push("token_reset"),
            AgentEvent::Step { .. } => types.push("step"),
            AgentEvent::Finished { .. } => types.push("finished"),
            _ => {}
        }
    }
    assert_eq!(text, "流式答复");
    let token_at = types.iter().position(|kind| *kind == "token").unwrap();
    let step_at = types.iter().position(|kind| *kind == "step").unwrap();
    assert!(token_at < step_at, "token 必须先于最终 Step: {types:?}");
}

#[tokio::test]
async fn step_arrives_before_its_checkpoint() {
    let planner = Arc::new(ScriptedPlanner::new(vec![finish("完成。")]));
    let world = World::default();
    let runtime = AgentRuntime::new(planner, registry(&world), policy(4, 4, false));
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    runtime
        .run_with_events(AgentRunRequest::new("事件顺序"), Some(tx))
        .await;

    let mut types = Vec::new();
    while let Ok(event) = rx.try_recv() {
        types.push(match event {
            AgentEvent::Started { .. } => "started",
            AgentEvent::Step { .. } => "step",
            AgentEvent::Progress { .. } => "progress",
            AgentEvent::Token { .. } => "token",
            AgentEvent::TokenReset { .. } => "token_reset",
            AgentEvent::Steered { .. } => "steered",
            AgentEvent::HookRewrite { .. } => "hook_rewrite",
            AgentEvent::Compaction { .. } => "compaction",
            AgentEvent::Checkpoint { .. } => "checkpoint",
            AgentEvent::Finished { .. } => "finished",
        });
    }
    let step_at = types.iter().position(|kind| *kind == "step").unwrap();
    let checkpoint_at = types
        .iter()
        .enumerate()
        .skip(step_at)
        .find(|(_, kind)| **kind == "checkpoint")
        .map(|(index, _)| index)
        .unwrap();
    assert!(step_at < checkpoint_at, "事件顺序: {types:?}");
}

struct SlowPlanner;

#[async_trait]
impl AgentPlanner for SlowPlanner {
    async fn decide(&self, _request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        Ok(PlannerOutput {
            decision: AgentDecision::Finish {
                answer: "不该等到这里".into(),
                thought: None,
            },
            usage: AgentUsage::default(),
        })
    }
}

#[tokio::test]
async fn cancellation_interrupts_a_slow_planner() {
    let cancellation = AgentCancellation::new();
    let runtime = AgentRuntime::new(
        Arc::new(SlowPlanner),
        registry(&World::default()),
        policy(4, 0, false),
    )
    .with_cancellation(cancellation.clone());
    let handle = tokio::spawn(async move { runtime.run(AgentRunRequest::new("取消")).await });
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    let started = std::time::Instant::now();
    cancellation.cancel();
    let run = tokio::time::timeout(std::time::Duration::from_secs(1), handle)
        .await
        .expect("取消后必须在一秒内退出")
        .unwrap();
    assert_eq!(run.status, AgentStatus::Cancelled);
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
    assert!(run.steps.is_empty());
    assert!(run.answer.is_none());
}

#[tokio::test]
async fn two_runtimes_run_concurrently_without_cross_talk() {
    async fn run_one(text: &'static str) -> (AgentStatus, Vec<String>, Option<String>) {
        let world = World::default();
        let runtime = AgentRuntime::new(
            Arc::new(ScriptedPlanner::new(vec![
                tool("notes.write", json!({"text": text})),
                finish(text),
            ])),
            registry(&world),
            policy(4, 2, true),
        )
        .with_approval_gate(Arc::new(AllowApproval));
        let run = runtime.run(AgentRunRequest::new(text)).await;
        let notes = world.notes.lock().unwrap().clone();
        (run.status, notes, run.answer)
    }
    let (left, right) = tokio::join!(run_one("甲"), run_one("乙"));
    assert_eq!(left.0, AgentStatus::Completed);
    assert_eq!(right.0, AgentStatus::Completed);
    assert_eq!(left.1, vec!["甲".to_string()]);
    assert_eq!(right.1, vec!["乙".to_string()]);
    assert_eq!(left.2.as_deref(), Some("甲"));
    assert_eq!(right.2.as_deref(), Some("乙"));
}

async fn mcp_echo_handler(AxumJson(body): AxumJson<Value>) -> Response {
    let id = body.get("id").cloned().unwrap_or(Value::Null);
    match body["method"].as_str().unwrap_or("") {
        "initialize" => {
            let mut response = AxumJson(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "serverInfo": {"name": "bench-mcp", "version": "0.1"}
                }
            }))
            .into_response();
            response
                .headers_mut()
                .insert("Mcp-Session-Id", HeaderValue::from_static("bench-session"));
            response
        }
        "notifications/initialized" => StatusCode::ACCEPTED.into_response(),
        "tools/list" => AxumJson(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "tools": [{
                    "name": "echo",
                    "description": "回显",
                    "inputSchema": {
                        "type": "object",
                        "properties": {"text": {"type": "string"}},
                        "required": ["text"]
                    },
                    "annotations": {"readOnlyHint": true}
                }]
            }
        }))
        .into_response(),
        "tools/call" => {
            let text = body["params"]["arguments"]["text"].as_str().unwrap_or("");
            AxumJson(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "content": [{"type": "text", "text": format!("mcp:{text}")}],
                    "isError": false
                }
            }))
            .into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

#[tokio::test]
async fn mcp_tool_participates_in_agent_runtime() {
    let app = Router::new().route("/mcp", post(mcp_echo_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let client = McpClient::connect_http(
        McpHttpConfig::new(format!("http://{address}/mcp"))
            .allowed_host("127.0.0.1")
            .tool_prefix("mcp.")
            .permission(ToolPermission::Read)
            .timeout_ms(5_000),
    )
    .await
    .expect("MCP 握手失败");
    let mut registry = ToolRegistry::new();
    for tool in Arc::new(client).into_tools() {
        registry.register(tool).unwrap();
    }
    let mut mcp_policy = policy(3, 2, false);
    mcp_policy.sandbox.allow_network = true;
    let runtime = AgentRuntime::new(
        Arc::new(ScriptedPlanner::new(vec![
            tool("mcp.echo", json!({"text": "你好"})),
            finish("mcp 完成"),
        ])),
        Arc::new(registry),
        mcp_policy,
    );
    let run = runtime.run(AgentRunRequest::new("调用 MCP")).await;
    assert_eq!(run.status, AgentStatus::Completed);
    assert_eq!(run.answer.as_deref(), Some("mcp 完成"));
    assert_eq!(
        run.steps[0]
            .observation
            .as_ref()
            .and_then(|value| value.pointer("/content/0/text"))
            .and_then(Value::as_str),
        Some("mcp:你好")
    );
    server.abort();
}

#[tokio::test]
async fn hooks_rewrite_pre_step_and_request_before_planner() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let planner = Arc::new(RecordingPlanner {
        inner: ScriptedPlanner::new(vec![finish("完成")]),
        seen: Arc::clone(&seen),
    });
    let mut hooks = Hooks::none();
    hooks.push(Hook::new("pre-step-marker", |call| match call {
        HookCall::PreStep { .. } => Ok(HookOutcome::History(vec![AgentHistoryMessage {
            role: "user".into(),
            content: "pre-step".into(),
        }])),
        _ => Ok(HookOutcome::Unchanged),
    }));
    hooks.push(Hook::new("request-marker", |call| match call {
        HookCall::Request { request, .. } => {
            let mut history = request.history.clone();
            history.push(AgentHistoryMessage {
                role: "user".into(),
                content: "request".into(),
            });
            Ok(HookOutcome::Request {
                history,
                tools: vec![request.tools[0].clone()],
            })
        }
        _ => Ok(HookOutcome::Unchanged),
    }));
    let runtime = AgentRuntime::new(planner, registry(&World::default()), policy(2, 2, false))
        .with_hooks(hooks);
    let run = runtime.run(AgentRunRequest::new("钩子改写")).await;
    assert_eq!(run.status, AgentStatus::Completed);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].history[0].content, "pre-step");
    assert_eq!(seen[0].history[1].content, "request");
    assert_eq!(seen[0].tools.len(), 1);
}

#[tokio::test]
async fn pre_tool_hook_denies_without_running_the_tool() {
    let mut hooks = Hooks::none();
    hooks.push(Hook::new("guard", |call| match call {
        HookCall::PreTool { call, .. } if call.name == "echo" => Ok(HookOutcome::DenyTool {
            code: String::new(),
            message: "echo 被审查拦下".into(),
        }),
        _ => Ok(HookOutcome::Unchanged),
    }));
    let runtime = AgentRuntime::new(
        Arc::new(ScriptedPlanner::new(vec![
            tool("echo", json!({"text": "secret"})),
            finish("结束"),
        ])),
        registry(&World::default()),
        policy(3, 2, false),
    )
    .with_hooks(hooks);
    let run = runtime.run(AgentRunRequest::new("拦截工具")).await;
    assert_eq!(run.status, AgentStatus::Completed);
    assert_eq!(run.tool_calls, 1);
    assert_eq!(run.steps.len(), 2);
    let observation = run.steps[0].observation.as_ref().unwrap();
    assert_eq!(observation["code"], "hook_denied");
    assert_eq!(observation["hook"], "guard");
    assert_eq!(observation["error"], "echo 被审查拦下");
}

#[tokio::test]
async fn post_tool_hook_rewrites_the_observation_and_emits_audit_event() {
    let mut hooks = Hooks::none();
    hooks.push(Hook::new("redactor", |call| match call {
        HookCall::PostTool { result, .. } => {
            let mut next = (*result).clone();
            if let Some(text) = next
                .output
                .get("text")
                .and_then(Value::as_str)
                .map(str::to_string)
            {
                next.output = json!({"text": text.replace("secret", "[redacted]")});
                return Ok(HookOutcome::ToolResult(next));
            }
            Ok(HookOutcome::Unchanged)
        }
        _ => Ok(HookOutcome::Unchanged),
    }));
    let runtime = AgentRuntime::new(
        Arc::new(ScriptedPlanner::new(vec![
            tool("echo", json!({"text": "secret"})),
            finish("结束"),
        ])),
        registry(&World::default()),
        policy(3, 2, false),
    )
    .with_hooks(hooks);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let run = runtime
        .run_with_events(AgentRunRequest::new("脱敏"), Some(tx))
        .await;
    assert_eq!(run.status, AgentStatus::Completed);
    assert_eq!(
        run.steps[0].observation.as_ref().unwrap()["text"],
        "[redacted]"
    );
    let mut saw_rewrite = false;
    while let Ok(event) = rx.try_recv() {
        if let AgentEvent::HookRewrite { phase, hooks, .. } = event {
            assert_eq!(phase, "post-tool");
            assert_eq!(hooks, vec!["redactor".to_string()]);
            saw_rewrite = true;
        }
    }
    assert!(saw_rewrite, "必须留下 post-tool 改写事件");
}

#[tokio::test]
async fn request_error_hook_can_retry_a_failed_planner_call() {
    let mut hooks = Hooks::none();
    hooks.push(Hook::new("retry-once", |call| match call {
        HookCall::RequestError { attempt, .. } if *attempt == 0 => Ok(HookOutcome::Retry),
        _ => Ok(HookOutcome::Unchanged),
    }));
    let runtime = AgentRuntime::new(
        Arc::new(ScriptedPlanner::new(vec![
            failure("临时模型故障"),
            finish("重试成功"),
        ])),
        registry(&World::default()),
        policy(3, 2, false),
    )
    .with_hooks(hooks);
    let run = runtime.run(AgentRunRequest::new("请求重试")).await;
    assert_eq!(run.status, AgentStatus::Completed);
    assert_eq!(run.answer.as_deref(), Some("重试成功"));
    assert_eq!(run.steps.len(), 1);
}
