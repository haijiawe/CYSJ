//! Agent 循环的五个钩子相位。
//!
//! 这层只提供契约和有序执行，不碰模型、不碰磁盘。默认没有钩子时运行循环
//! 完全走原路径；只有调用方显式 `with_hooks` 才会经过这里。钩子可以改写
//! 历史/工具描述、决定一次请求失败后是否重试、否决工具调用，或改写工具结果；
//! 它不能选模型、改已经落盘的调用参数，也不能绕过策略与审批。

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{AgentError, AgentHistoryMessage, PlannerRequest, ToolCall, ToolResult, ToolSpec};

pub const HOOK_PHASES: &[&str] = &[
    "pre-step",
    "request",
    "request-error",
    "pre-tool",
    "post-tool",
];
pub const CODE_HOOK_DENIED: &str = "hook_denied";
pub const CODE_HOOK_FAILED: &str = "hook_failed";

pub fn is_hook_phase(phase: &str) -> bool {
    HOOK_PHASES.contains(&phase)
}

pub type HookFn = Arc<dyn for<'a> Fn(&HookCall<'a>) -> Result<HookOutcome, String> + Send + Sync>;

/// 钩子看到的输入。按相位借用，避免为了一个可能什么都不改的钩子复制整段历史。
#[derive(Debug)]
pub enum HookCall<'a> {
    PreStep {
        step: usize,
        history: &'a [AgentHistoryMessage],
    },
    Request {
        step: usize,
        request: &'a PlannerRequest,
    },
    RequestError {
        step: usize,
        attempt: u32,
        message: &'a str,
    },
    PreTool {
        step: usize,
        call: &'a ToolCall,
    },
    PostTool {
        step: usize,
        call: &'a ToolCall,
        result: &'a ToolResult,
    },
}

/// 钩子返回值。每个变体都是该相位主题的完整替代；不做原地修改，避免
/// 半改状态泄漏给下一个钩子。
#[derive(Debug, Clone)]
pub enum HookOutcome {
    Unchanged,
    /// `pre-step`：替换交给模型的整段历史。
    History(Vec<AgentHistoryMessage>),
    /// `request`：替换请求里的历史和工具描述，其它字段由运行层保留。
    Request {
        history: Vec<AgentHistoryMessage>,
        tools: Vec<ToolSpec>,
    },
    /// `request-error`：覆盖传输策略，要求同一请求再试一次。
    Retry,
    /// `pre-tool`：否决一次调用。只能收窄，不能放行策略已拒绝的调用。
    DenyTool {
        code: String,
        message: String,
    },
    /// `post-tool`：替换模型将读到的结果。
    ToolResult(ToolResult),
}

pub struct Hook {
    pub name: String,
    /// 配置插件只在声明相位运行；程序化 hook 留空表示对所有相位开放。
    phase: Option<&'static str>,
    pub run: HookFn,
}

impl Hook {
    pub fn new<F>(name: impl Into<String>, run: F) -> Self
    where
        F: Fn(&HookCall<'_>) -> Result<HookOutcome, String> + Send + Sync + 'static,
    {
        Self {
            name: name.into(),
            phase: None,
            run: Arc::new(run),
        }
    }

    pub fn with_phase(mut self, phase: &'static str) -> Self {
        self.phase = Some(phase);
        self
    }

    fn matches(&self, phase: &str) -> bool {
        self.phase.is_none_or(|installed| installed == phase)
    }
}

impl std::fmt::Debug for Hook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hook").field("name", &self.name).finish()
    }
}

/// 按安装顺序执行的钩子集合。没有安装时 `is_empty()` 为真，运行层会完全跳过。
#[derive(Default, Clone)]
pub struct Hooks {
    installed: Vec<Arc<Hook>>,
}

impl std::fmt::Debug for Hooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hooks")
            .field("installed", &self.installed.len())
            .finish()
    }
}

impl Hooks {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn push(&mut self, hook: Hook) {
        self.installed.push(Arc::new(hook));
    }

    pub fn extend(&mut self, other: &Hooks) {
        self.installed.extend(other.installed.iter().cloned());
    }

    pub fn is_empty(&self) -> bool {
        self.installed.is_empty()
    }

    pub fn len(&self) -> usize {
        self.installed.len()
    }

    /// 已安装钩子的名字，按安装顺序。只用于诊断，不暴露闭包参数。
    pub fn names(&self) -> Vec<String> {
        self.installed
            .iter()
            .map(|hook| hook.name.clone())
            .collect()
    }

    /// `pre-step`：逐钩子替换历史。返回最终历史和真正改过它的钩子名。
    pub fn run_pre_step(
        &self,
        step: usize,
        history: &[AgentHistoryMessage],
    ) -> Result<(Vec<AgentHistoryMessage>, Vec<String>), AgentError> {
        let mut current = history.to_vec();
        let mut changed = Vec::new();
        for hook in self
            .installed
            .iter()
            .filter(|hook| hook.matches("pre-step"))
        {
            let call = HookCall::PreStep {
                step,
                history: &current,
            };
            match (hook.run)(&call).map_err(|err| hook_failed(&hook.name, err))? {
                HookOutcome::Unchanged => {}
                HookOutcome::History(next) => {
                    if next != current {
                        changed.push(hook.name.clone());
                        current = next;
                    }
                }
                HookOutcome::Request { .. } => {
                    return Err(hook_wrong_phase(&hook.name, "pre-step", "request"));
                }
                HookOutcome::Retry => {
                    return Err(hook_wrong_phase(
                        &hook.name,
                        "pre-step",
                        "request-error retry",
                    ));
                }
                HookOutcome::DenyTool { .. } => {
                    return Err(hook_wrong_phase(&hook.name, "pre-step", "pre-tool deny"));
                }
                HookOutcome::ToolResult(_) => {
                    return Err(hook_wrong_phase(&hook.name, "pre-step", "post-tool result"));
                }
            }
        }
        Ok((current, changed))
    }

    /// `request`：逐钩子替换历史和工具描述；目标、系统提示、步骤和步号都保留。
    pub fn run_request(
        &self,
        step: usize,
        request: &PlannerRequest,
    ) -> Result<(PlannerRequest, Vec<String>), AgentError> {
        let mut current = request.clone();
        let mut changed = Vec::new();
        for hook in self.installed.iter().filter(|hook| hook.matches("request")) {
            let call = HookCall::Request {
                step,
                request: &current,
            };
            match (hook.run)(&call).map_err(|err| hook_failed(&hook.name, err))? {
                HookOutcome::Unchanged => {}
                HookOutcome::Request { history, tools } => {
                    if history != current.history || tools != current.tools {
                        changed.push(hook.name.clone());
                        current.history = history;
                        current.tools = tools;
                    }
                }
                HookOutcome::History(_) => {
                    return Err(hook_wrong_phase(&hook.name, "request", "pre-step history"));
                }
                HookOutcome::Retry => {
                    return Err(hook_wrong_phase(
                        &hook.name,
                        "request",
                        "request-error retry",
                    ));
                }
                HookOutcome::DenyTool { .. } => {
                    return Err(hook_wrong_phase(&hook.name, "request", "pre-tool deny"));
                }
                HookOutcome::ToolResult(_) => {
                    return Err(hook_wrong_phase(&hook.name, "request", "post-tool result"));
                }
            }
        }
        Ok((current, changed))
    }

    /// `request-error`：第一个返回 `Retry` 的钩子决定重试；其余钩子不再运行。
    pub fn run_request_error(
        &self,
        step: usize,
        attempt: u32,
        message: &str,
    ) -> Result<bool, AgentError> {
        for hook in self
            .installed
            .iter()
            .filter(|hook| hook.matches("request-error"))
        {
            let call = HookCall::RequestError {
                step,
                attempt,
                message,
            };
            match (hook.run)(&call).map_err(|err| hook_failed(&hook.name, err))? {
                HookOutcome::Unchanged => {}
                HookOutcome::Retry => return Ok(true),
                HookOutcome::History(_) => {
                    return Err(hook_wrong_phase(
                        &hook.name,
                        "request-error",
                        "pre-step history",
                    ));
                }
                HookOutcome::Request { .. } => {
                    return Err(hook_wrong_phase(&hook.name, "request-error", "request"));
                }
                HookOutcome::DenyTool { .. } => {
                    return Err(hook_wrong_phase(
                        &hook.name,
                        "request-error",
                        "pre-tool deny",
                    ));
                }
                HookOutcome::ToolResult(_) => {
                    return Err(hook_wrong_phase(
                        &hook.name,
                        "request-error",
                        "post-tool result",
                    ));
                }
            }
        }
        Ok(false)
    }

    /// `pre-tool`：第一个否决生效，后续钩子不再运行。返回的结果会被记进轨迹，
    /// 让每个被否决的调用仍有配对的结果。
    pub fn run_pre_tool(
        &self,
        step: usize,
        call: &ToolCall,
    ) -> Result<Option<ToolResult>, AgentError> {
        for hook in self
            .installed
            .iter()
            .filter(|hook| hook.matches("pre-tool"))
        {
            let hook_call = HookCall::PreTool { step, call };
            match (hook.run)(&hook_call).map_err(|err| hook_failed(&hook.name, err))? {
                HookOutcome::Unchanged => {}
                HookOutcome::DenyTool { code, message } => {
                    let code = if code.trim().is_empty() {
                        CODE_HOOK_DENIED.to_string()
                    } else {
                        code
                    };
                    let output = if message.trim().is_empty() {
                        format!("blocked by hook {:?}", hook.name)
                    } else {
                        message
                    };
                    return Ok(Some(
                        ToolResult::failure(
                            call.name.clone(),
                            json!({"error": output, "hook": hook.name, "code": code}),
                            output,
                            0,
                        )
                        .with_code(code)
                        .with_hook_rewrites(vec![hook.name.clone()]),
                    ));
                }
                HookOutcome::History(_) => {
                    return Err(hook_wrong_phase(&hook.name, "pre-tool", "pre-step history"));
                }
                HookOutcome::Request { .. } => {
                    return Err(hook_wrong_phase(&hook.name, "pre-tool", "request"));
                }
                HookOutcome::Retry => {
                    return Err(hook_wrong_phase(
                        &hook.name,
                        "pre-tool",
                        "request-error retry",
                    ));
                }
                HookOutcome::ToolResult(_) => {
                    return Err(hook_wrong_phase(&hook.name, "pre-tool", "post-tool result"));
                }
            }
        }
        Ok(None)
    }

    /// `post-tool`：逐钩子替换结果。只有真的改变了结果才记名字；返回的
    /// `hook_rewrites` 是模型和只读消费者共同看到的审计标记。
    pub fn run_post_tool(
        &self,
        step: usize,
        call: &ToolCall,
        result: ToolResult,
    ) -> Result<(ToolResult, Vec<String>), AgentError> {
        let mut current = result;
        let mut changed: Vec<String> = Vec::new();
        for hook in self
            .installed
            .iter()
            .filter(|hook| hook.matches("post-tool"))
        {
            let hook_call = HookCall::PostTool {
                step,
                call,
                result: &current,
            };
            match (hook.run)(&hook_call).map_err(|err| hook_failed(&hook.name, err))? {
                HookOutcome::Unchanged => {}
                HookOutcome::ToolResult(next) => {
                    if !same_tool_result(&current, &next) {
                        changed.push(hook.name.clone());
                        current = next;
                    }
                }
                HookOutcome::History(_) => {
                    return Err(hook_wrong_phase(
                        &hook.name,
                        "post-tool",
                        "pre-step history",
                    ));
                }
                HookOutcome::Request { .. } => {
                    return Err(hook_wrong_phase(&hook.name, "post-tool", "request"));
                }
                HookOutcome::Retry => {
                    return Err(hook_wrong_phase(
                        &hook.name,
                        "post-tool",
                        "request-error retry",
                    ));
                }
                HookOutcome::DenyTool { .. } => {
                    return Err(hook_wrong_phase(&hook.name, "post-tool", "pre-tool deny"));
                }
            }
        }
        for name in &changed {
            if !current.hook_rewrites.contains(name) {
                current.hook_rewrites.push(name.clone());
            }
        }
        Ok((current, changed))
    }
}

/// 工具钩子崩溃时留给轨迹的结果。工具可能没跑，或输出被扣下，但
/// `tool/call` 仍然有一条配对的结果。
pub fn hook_failed_result(tool: &str, hook: &str, message: &str) -> ToolResult {
    ToolResult::failure(
        tool,
        json!({"error": message, "hook": hook, "code": CODE_HOOK_FAILED}),
        message,
        0,
    )
    .with_code(CODE_HOOK_FAILED)
    .with_hook_rewrites(vec![hook.to_string()])
}

fn same_tool_result(a: &ToolResult, b: &ToolResult) -> bool {
    a.tool == b.tool
        && a.ok == b.ok
        && a.output == b.output
        && a.error == b.error
        && a.duration_ms == b.duration_ms
        && a.code == b.code
        && a.hook_rewrites == b.hook_rewrites
}

fn hook_failed(name: &str, error: String) -> AgentError {
    AgentError::HookFailed(format!("hook {name:?} failed: {error}"))
}

fn hook_wrong_phase(name: &str, ran_as: &str, returned: &str) -> AgentError {
    AgentError::HookFailed(format!(
        "hook {name:?} ran as {ran_as} but returned a {returned} outcome; a hook must answer the phase it was called in"
    ))
}

/// 插件装配配置。生产默认读 `<data-dir>/agent-hooks.json`；没有文件就是
/// 空钩子，行为与之前完全一致。只接受封闭的内置插件名，不接受任意命令，
/// 避免把配置文件变成第二个 shell。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HookConfig {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub hooks: Vec<HookSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookSpec {
    pub id: String,
    /// `pre-step` / `request` / `request-error` / `pre-tool` / `post-tool`
    pub phase: String,
    /// `tool-allowlist` / `deny-args` / `redact-output` / `retry-on-error` /
    /// `tool-limit` / `history-limit` / `context-note`
    pub kind: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub params: Value,
}

fn default_true() -> bool {
    true
}

pub const HOOK_KINDS: &[&str] = &[
    "tool-allowlist",
    "deny-args",
    "redact-output",
    "retry-on-error",
    "tool-limit",
    "history-limit",
    "context-note",
];

fn expected_phase(kind: &str) -> Option<&'static str> {
    match kind {
        "tool-allowlist" | "deny-args" => Some("pre-tool"),
        "redact-output" => Some("post-tool"),
        "retry-on-error" => Some("request-error"),
        "tool-limit" => Some("request"),
        "history-limit" | "context-note" => Some("pre-step"),
        _ => None,
    }
}

fn param_str(params: &Value, key: &str) -> Option<String> {
    params
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

impl Hooks {
    /// 从配置文件装配。文件不存在返回空钩子；格式错误或未知插件名返回 Err，
    /// 让运维在启动日志里看到，而不是悄悄跑成“没有钩子”。
    pub fn from_config_path(path: &std::path::Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(raw) => {
                let config: HookConfig = serde_json::from_str(&raw)
                    .map_err(|error| format!("解析 {} 失败: {error}", path.display()))?;
                Self::from_config(&config)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::none()),
            Err(error) => Err(format!("读取 {} 失败: {error}", path.display())),
        }
    }

    pub fn from_config(config: &HookConfig) -> Result<Self, String> {
        let mut hooks = Self::none();
        let mut ids = std::collections::BTreeSet::new();
        for spec in &config.hooks {
            if !spec.enabled {
                continue;
            }
            if spec.id.trim().is_empty() {
                return Err("钩子 id 不能为空".into());
            }
            if !ids.insert(spec.id.clone()) {
                return Err(format!("钩子 id 重复: {}", spec.id));
            }
            if !is_hook_phase(&spec.phase) {
                return Err(format!("未知钩子相位: {}", spec.phase));
            }
            let Some(phase) = expected_phase(&spec.kind) else {
                return Err(format!("未知钩子插件: {}", spec.kind));
            };
            if phase != spec.phase {
                return Err(format!(
                    "插件 {} 只能装在 {phase}，配置写的是 {}",
                    spec.kind, spec.phase
                ));
            }
            hooks.push(build_hook(spec)?.with_phase(phase));
        }
        Ok(hooks)
    }
}

fn build_hook(spec: &HookSpec) -> Result<Hook, String> {
    let id = spec.id.clone();
    match spec.kind.as_str() {
        "tool-allowlist" => {
            let allowed = spec
                .params
                .get("allowed")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("{}: allowed 必须是数组", spec.id))?
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect::<std::collections::BTreeSet<_>>();
            if allowed.is_empty() {
                return Err(format!("{}: allowed 不能为空", spec.id));
            }
            Ok(Hook::new(id, move |call| match call {
                HookCall::PreTool { call, .. } => {
                    if allowed.contains(&call.name) {
                        Ok(HookOutcome::Unchanged)
                    } else {
                        Ok(HookOutcome::DenyTool {
                            code: CODE_HOOK_DENIED.into(),
                            message: format!("工具 {} 不在允许清单内", call.name),
                        })
                    }
                }
                _ => Err("tool-allowlist 只能装在 pre-tool".into()),
            }))
        }
        "deny-args" => {
            let needle = param_str(&spec.params, "needle")
                .ok_or_else(|| format!("{}: needle 不能为空", spec.id))?
                .to_ascii_lowercase();
            let message =
                param_str(&spec.params, "message").unwrap_or_else(|| "参数命中禁用词".into());
            Ok(Hook::new(id, move |call| match call {
                HookCall::PreTool { call, .. } => {
                    if call
                        .arguments
                        .to_string()
                        .to_ascii_lowercase()
                        .contains(&needle)
                    {
                        Ok(HookOutcome::DenyTool {
                            code: CODE_HOOK_DENIED.into(),
                            message: message.clone(),
                        })
                    } else {
                        Ok(HookOutcome::Unchanged)
                    }
                }
                _ => Err("deny-args 只能装在 pre-tool".into()),
            }))
        }
        "redact-output" => {
            let needle = param_str(&spec.params, "needle")
                .ok_or_else(|| format!("{}: needle 不能为空", spec.id))?;
            let replacement =
                param_str(&spec.params, "replacement").unwrap_or_else(|| "[已隐藏]".into());
            Ok(Hook::new(id, move |call| match call {
                HookCall::PostTool { result, .. } => {
                    let Some(text) = result.output.as_str() else {
                        return Ok(HookOutcome::Unchanged);
                    };
                    if !text.contains(&needle) {
                        return Ok(HookOutcome::Unchanged);
                    }
                    let mut next = (*result).clone();
                    next.output = Value::String(text.replace(&needle, &replacement));
                    Ok(HookOutcome::ToolResult(next))
                }
                _ => Err("redact-output 只能装在 post-tool".into()),
            }))
        }
        "retry-on-error" => {
            let max_attempts = spec
                .params
                .get("max_attempts")
                .and_then(Value::as_u64)
                .unwrap_or(1);
            if max_attempts == 0 {
                return Err(format!("{}: max_attempts 必须大于 0", spec.id));
            }
            Ok(Hook::new(id, move |call| match call {
                HookCall::RequestError { attempt, .. } => {
                    if u64::from(*attempt) < max_attempts {
                        Ok(HookOutcome::Retry)
                    } else {
                        Ok(HookOutcome::Unchanged)
                    }
                }
                _ => Err("retry-on-error 只能装在 request-error".into()),
            }))
        }
        "tool-limit" => {
            let max_tools = spec
                .params
                .get("max_tools")
                .and_then(Value::as_u64)
                .unwrap_or(64) as usize;
            if max_tools == 0 {
                return Err(format!("{}: max_tools 必须大于 0", spec.id));
            }
            Ok(Hook::new(id, move |call| match call {
                HookCall::Request { request, .. } => {
                    if request.tools.len() <= max_tools {
                        return Ok(HookOutcome::Unchanged);
                    }
                    Ok(HookOutcome::Request {
                        history: request.history.clone(),
                        tools: request.tools[..max_tools].to_vec(),
                    })
                }
                _ => Err("tool-limit 只能装在 request".into()),
            }))
        }
        "history-limit" => {
            let max_messages = spec
                .params
                .get("max_messages")
                .and_then(Value::as_u64)
                .ok_or_else(|| format!("{}: max_messages 必须是数字", spec.id))?;
            if max_messages == 0 || max_messages > 1_000 {
                return Err(format!("{}: max_messages 必须在 1..=1000", spec.id));
            }
            let max_messages = max_messages as usize;
            Ok(Hook::new(id, move |call| match call {
                HookCall::PreStep { history, .. } => {
                    if history.len() <= max_messages {
                        return Ok(HookOutcome::Unchanged);
                    }
                    Ok(HookOutcome::History(
                        history[history.len() - max_messages..].to_vec(),
                    ))
                }
                _ => Err("history-limit 只能装在 pre-step".into()),
            }))
        }
        "context-note" => {
            let text = param_str(&spec.params, "text")
                .ok_or_else(|| format!("{}: text 不能为空", spec.id))?;
            let role = param_str(&spec.params, "role").unwrap_or_else(|| "user".into());
            if role != "user" && role != "assistant" {
                return Err(format!("{}: role 只能是 user 或 assistant", spec.id));
            }
            let position = param_str(&spec.params, "position").unwrap_or_else(|| "append".into());
            if position != "append" && position != "prepend" {
                return Err(format!("{}: position 只能是 append 或 prepend", spec.id));
            }
            Ok(Hook::new(id, move |call| match call {
                HookCall::PreStep { history, .. } => {
                    let anchor = if position == "prepend" {
                        history.first()
                    } else {
                        history.last()
                    };
                    if anchor.is_some_and(|message| message.role == role && message.content == text)
                    {
                        return Ok(HookOutcome::Unchanged);
                    }
                    let note = AgentHistoryMessage {
                        role: role.clone(),
                        content: text.clone(),
                    };
                    let mut next = history.to_vec();
                    if position == "prepend" {
                        next.insert(0, note);
                    } else {
                        next.push(note);
                    }
                    Ok(HookOutcome::History(next))
                }
                _ => Err("context-note 只能装在 pre-step".into()),
            }))
        }
        other => Err(format!("未知钩子插件: {other}")),
    }
}

#[cfg(test)]
#[path = "hooks_tests.rs"]
mod tests;
