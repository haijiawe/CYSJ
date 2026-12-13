//! Agent 循环的五个钩子相位。
//!
//! 这层只提供契约和有序执行，不碰模型、不碰磁盘。默认没有钩子时运行循环
//! 完全走原路径；只有调用方显式 `with_hooks` 才会经过这里。钩子可以改写
//! 历史/工具描述、决定一次请求失败后是否重试、否决工具调用，或改写工具结果；
//! 它不能选模型、改已经落盘的调用参数，也不能绕过策略与审批。

use std::sync::Arc;

use serde_json::json;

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
    pub run: HookFn,
}

impl Hook {
    pub fn new<F>(name: impl Into<String>, run: F) -> Self
    where
        F: Fn(&HookCall<'_>) -> Result<HookOutcome, String> + Send + Sync + 'static,
    {
        Self {
            name: name.into(),
            run: Arc::new(run),
        }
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

    /// `pre-step`：逐钩子替换历史。返回最终历史和真正改过它的钩子名。
    pub fn run_pre_step(
        &self,
        step: usize,
        history: &[AgentHistoryMessage],
    ) -> Result<(Vec<AgentHistoryMessage>, Vec<String>), AgentError> {
        let mut current = history.to_vec();
        let mut changed = Vec::new();
        for hook in &self.installed {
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
        for hook in &self.installed {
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
        for hook in &self.installed {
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
        for hook in &self.installed {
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
        for hook in &self.installed {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn history(text: &str) -> Vec<AgentHistoryMessage> {
        vec![AgentHistoryMessage {
            role: "user".into(),
            content: text.into(),
        }]
    }

    fn request(text: &str) -> PlannerRequest {
        PlannerRequest {
            goal: "测试".into(),
            system: Some("保持角色".into()),
            history: history(text),
            tools: vec![ToolSpec::read("read", "读", json!({"type": "object"}))],
            steps: vec![],
            step: 1,
        }
    }

    fn call(name: &str) -> ToolCall {
        ToolCall {
            name: name.into(),
            arguments: json!({"path": "NOTES.md"}),
        }
    }

    #[test]
    fn the_phase_set_is_closed_and_named() {
        assert!(is_hook_phase("pre-step"));
        assert!(is_hook_phase("request"));
        assert!(is_hook_phase("request-error"));
        assert!(is_hook_phase("pre-tool"));
        assert!(is_hook_phase("post-tool"));
        assert!(!is_hook_phase("during-breakfast"));
        assert_eq!(HOOK_PHASES.len(), 5);
    }

    #[test]
    fn no_hooks_is_inert() {
        let hooks = Hooks::none();
        assert!(hooks.is_empty());
        let input = history("原始");
        let (out, changed) = hooks.run_pre_step(1, &input).unwrap();
        assert_eq!(out, input);
        assert!(changed.is_empty());
        let req = request("原始");
        let (out, changed) = hooks.run_request(1, &req).unwrap();
        assert_eq!(out.history, req.history);
        assert_eq!(out.tools, req.tools);
        assert!(changed.is_empty());
    }

    #[test]
    fn pre_step_hooks_rewrite_in_install_order() {
        let mut hooks = Hooks::none();
        hooks.push(Hook::new("first", |call| match call {
            HookCall::PreStep { .. } => Ok(HookOutcome::History(history("first"))),
            _ => Ok(HookOutcome::Unchanged),
        }));
        hooks.push(Hook::new("second", |call| match call {
            HookCall::PreStep {
                history: messages, ..
            } => {
                assert_eq!(messages[0].content, "first");
                Ok(HookOutcome::History(history("second")))
            }
            _ => Ok(HookOutcome::Unchanged),
        }));
        let (out, changed) = hooks.run_pre_step(1, &history("original")).unwrap();
        assert_eq!(out[0].content, "second");
        assert_eq!(changed, vec!["first".to_string(), "second".to_string()]);
    }

    #[test]
    fn request_hooks_replace_history_and_tools_but_preserve_goal_and_system() {
        let mut hooks = Hooks::none();
        hooks.push(Hook::new("rewriter", |call| match call {
            HookCall::Request { .. } => Ok(HookOutcome::Request {
                history: history("改写"),
                tools: vec![ToolSpec::read(
                    "only",
                    "只留一个",
                    json!({"type": "object"}),
                )],
            }),
            _ => Ok(HookOutcome::Unchanged),
        }));
        let input = request("原始");
        let (out, changed) = hooks.run_request(1, &input).unwrap();
        assert_eq!(out.goal, "测试");
        assert_eq!(out.system.as_deref(), Some("保持角色"));
        assert_eq!(out.history[0].content, "改写");
        assert_eq!(out.tools.len(), 1);
        assert_eq!(out.tools[0].name, "only");
        assert_eq!(changed, vec!["rewriter".to_string()]);
    }

    #[test]
    fn request_error_hook_can_override_one_failure() {
        let mut hooks = Hooks::none();
        hooks.push(Hook::new("flaky", |call| match call {
            HookCall::RequestError { attempt, .. } if *attempt == 0 => Ok(HookOutcome::Retry),
            _ => Ok(HookOutcome::Unchanged),
        }));
        assert!(hooks.run_request_error(1, 0, "临时故障").unwrap());
        assert!(!hooks.run_request_error(1, 1, "还是不行").unwrap());
    }

    #[test]
    fn a_hook_that_returns_a_wrong_phase_is_named_and_rejected() {
        let mut hooks = Hooks::none();
        hooks.push(Hook::new("confused", |_call| {
            Ok(HookOutcome::Request {
                history: Vec::new(),
                tools: Vec::new(),
            })
        }));
        let err = hooks.run_pre_step(1, &history("x")).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("confused"), "{text}");
        assert!(text.contains("pre-step"), "{text}");
    }

    #[test]
    fn a_hook_error_aborts_with_its_name() {
        let mut hooks = Hooks::none();
        hooks.push(Hook::new("broken", |_call| Err("boom".into())));
        let err = hooks.run_pre_step(1, &history("x")).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("broken"), "{text}");
        assert!(text.contains("boom"), "{text}");
    }

    #[test]
    fn a_pre_tool_hook_can_veto_with_a_named_result() {
        let mut hooks = Hooks::none();
        hooks.push(Hook::new("guard", |call| match call {
            HookCall::PreTool { call, .. } if call.name == "shell" => Ok(HookOutcome::DenyTool {
                code: String::new(),
                message: "shell is not allowed".into(),
            }),
            _ => Ok(HookOutcome::Unchanged),
        }));
        let denied = hooks
            .run_pre_tool(1, &call("shell"))
            .unwrap()
            .expect("must veto");
        assert!(!denied.ok);
        assert_eq!(denied.code.as_deref(), Some(CODE_HOOK_DENIED));
        assert_eq!(denied.error.as_deref(), Some("shell is not allowed"));
        assert_eq!(denied.hook_rewrites, vec!["guard".to_string()]);
        assert!(hooks.run_pre_tool(1, &call("read")).unwrap().is_none());
    }

    #[test]
    fn post_tool_hooks_rewrite_and_audit_in_order() {
        let mut hooks = Hooks::none();
        hooks.push(Hook::new("first", |call| match call {
            HookCall::PostTool { result, .. } => Ok(HookOutcome::ToolResult(ToolResult {
                output: json!(format!(
                    "{} + first",
                    result.output.as_str().unwrap_or_default()
                )),
                ..(*result).clone()
            })),
            _ => Ok(HookOutcome::Unchanged),
        }));
        hooks.push(Hook::new("second", |call| match call {
            HookCall::PostTool { result, .. } => {
                assert_eq!(result.output.as_str(), Some("raw + first"));
                Ok(HookOutcome::ToolResult(ToolResult {
                    output: json!(format!(
                        "{} + second",
                        result.output.as_str().unwrap_or_default()
                    )),
                    ..(*result).clone()
                }))
            }
            _ => Ok(HookOutcome::Unchanged),
        }));
        let original = ToolResult::success("read", json!("raw"), 5);
        let (result, changed) = hooks.run_post_tool(1, &call("read"), original).unwrap();
        assert_eq!(result.output.as_str(), Some("raw + first + second"));
        assert_eq!(changed, vec!["first".to_string(), "second".to_string()]);
        assert_eq!(
            result.hook_rewrites,
            vec!["first".to_string(), "second".to_string()]
        );
    }

    #[test]
    fn a_post_tool_hook_crash_leaves_a_failed_result() {
        let result = hook_failed_result("read", "redactor", "boom");
        assert!(!result.ok);
        assert_eq!(result.code.as_deref(), Some(CODE_HOOK_FAILED));
        assert_eq!(result.hook_rewrites, vec!["redactor".to_string()]);
    }

    #[test]
    fn a_denied_tool_result_is_still_paired_and_visible() {
        let denied = ToolResult::failure("shell", json!({"error": "no"}), "no", 0)
            .with_code(CODE_HOOK_DENIED);
        assert!(!denied.ok);
        assert_eq!(denied.tool, "shell");
    }
}
