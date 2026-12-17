//! 运行验证状态、步骤与收尾辅助。

use super::*;

#[derive(Default)]
pub(super) struct VerificationState {
    test_failure: Option<String>,
    diagnostic_failure: Option<String>,
}

impl VerificationState {
    pub(super) fn from_steps(steps: &[AgentStep]) -> Self {
        let mut state = Self::default();
        for step in steps {
            if let AgentAction::Tool { name, .. } = &step.action {
                state.record(name, step.observation.as_ref(), step.error.as_deref());
            }
        }
        state
    }

    pub(super) fn record(&mut self, tool: &str, output: Option<&Value>, error: Option<&str>) {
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

    pub(super) fn failure(&self) -> Option<String> {
        self.test_failure
            .clone()
            .or_else(|| self.diagnostic_failure.clone())
    }

    pub(super) fn is_clear(&self) -> bool {
        self.test_failure.is_none() && self.diagnostic_failure.is_none()
    }
}

pub(super) fn verification_failure(
    tool: &str,
    output: Option<&Value>,
    error: Option<&str>,
) -> Option<String> {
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
pub(super) fn push_step(
    steps: &mut Vec<AgentStep>,
    events: &Option<UnboundedSender<AgentEvent>>,
    step: AgentStep,
    run_id: &str,
    session_id: &str,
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
                session_id,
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

pub(super) fn emit(events: &Option<UnboundedSender<AgentEvent>>, event: AgentEvent) {
    if let Some(tx) = events {
        let _ = tx.send(event);
    }
}

/// 工具 + 参数的规范键。对象键按字典序展开，避免 `{"a":1,"b":2}` 与
/// `{"b":2,"a":1}` 被当成两次不同的调用。
pub(super) fn repeat_key(tool: &str, arguments: &Value) -> String {
    let mut canonical = String::new();
    write_canonical(arguments, &mut canonical);
    format!("{tool}\u{1}{canonical}")
}

pub(super) fn write_canonical(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap_or_default());
                out.push(':');
                write_canonical(&map[*key], out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_canonical(item, out);
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

pub(super) fn sanitize_file_stem(tool: &str) -> String {
    let stem: String = tool
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect();
    stem.trim_matches('-').to_string()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn snapshot_run(
    id: &str,
    session_id: &str,
    goal: &str,
    started_at_ms: u64,
    limits: &AgentRunLimits,
    steps: &[AgentStep],
    usage: &AgentUsage,
    tool_calls: usize,
) -> AgentRun {
    AgentRun {
        id: id.to_string(),
        session_id: session_id.to_string(),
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
        // 中途 checkpoint 不携带压缩笔记：恢复时由宿主从日志里的压缩事件重建，
        // 这样即使进程崩在摘要中途，也不会出现“笔记和原文各丢一次”。
        context_note: None,
        compacted_steps: 0,
        child_usage: None,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn finish_run(
    id: String,
    session_id: String,
    goal: String,
    started_at_ms: u64,
    status: AgentStatus,
    answer: Option<String>,
    steps: Vec<AgentStep>,
    usage: AgentUsage,
    tool_calls: usize,
    error: Option<String>,
    limits: AgentRunLimits,
    context_note: Option<String>,
    compacted_steps: usize,
    child_usage: Option<AgentUsage>,
) -> AgentRun {
    AgentRun {
        id,
        session_id,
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
        context_note,
        compacted_steps,
        child_usage,
    }
}
