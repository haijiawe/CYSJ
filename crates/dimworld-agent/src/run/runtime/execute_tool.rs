//! 单工具决策的校验、审批、执行与结果收尾。

use super::*;

/// 当前执行步中由工具分支共享的可变状态。
pub(super) struct ToolState<'a> {
    pub(super) steps: &'a mut Vec<AgentStep>,
    pub(super) usage: &'a mut AgentUsage,
    pub(super) tool_calls: &'a mut usize,
    pub(super) discovered: &'a mut Vec<String>,
    pub(super) todos: &'a mut Vec<String>,
    pub(super) verification: &'a mut VerificationState,
    pub(super) repair_attempts: &'a mut usize,
    pub(super) repeat_counts: &'a mut RepeatCounts,
    pub(super) child_usage: &'a mut Option<AgentUsage>,
}

pub(super) enum ToolStepResult {
    Continue,
    Break(Option<AgentStatus>, Option<String>),
}

impl AgentRuntime {
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn run_tool_decision(
        &self,
        state: &mut ToolState<'_>,
        tool: String,
        arguments: Value,
        thought: Option<String>,
        run_id: &str,
        session_id: &str,
        goal: &str,
        index: usize,
        started_at_ms: u64,
        limits: &AgentRunLimits,
        events: &Option<UnboundedSender<AgentEvent>>,
        step_started: Instant,
        started: Instant,
        deadline: Duration,
        actor_id: &Option<String>,
        chat_id: &Option<String>,
    ) -> ToolStepResult {
        let ToolState {
            steps,
            usage,
            tool_calls,
            discovered,
            todos,
            verification,
            repair_attempts,
            repeat_counts,
            child_usage,
        } = state;
        let steps = &mut **steps;
        let usage = &mut **usage;
        let tool_calls = &mut **tool_calls;
        let discovered = &mut **discovered;
        let todos = &mut **todos;
        let verification = &mut **verification;
        let repair_attempts = &mut **repair_attempts;
        let repeat_counts = &mut **repeat_counts;
        let child_usage = &mut **child_usage;
        let mut status = None;
        let mut error: Option<String> = None;
                    if *tool_calls >= limits.max_tool_calls {
                        status = Some(AgentStatus::MaxToolCalls);
                        error = Some(format!(
                            "工具调用次数达到上限 {}，停止",
                            limits.max_tool_calls
                        ));
                        return ToolStepResult::Break(status.take(), error.take());
                    }

                    // 内置：工具发现。不碰 registry，直接把匹配项加进可见清单。
                    if tool == crate::kernel::TOOL_SEARCH {
                        *tool_calls += 1;
                        let query = arguments
                            .get("query")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let limit =
                            arguments.get("limit").and_then(Value::as_u64).unwrap_or(6) as usize;
                        let matches =
                            crate::kernel::search_specs(&self.registry.specs(), &query, limit);
                        for spec in &matches {
                            if !discovered.iter().any(|name| name == &spec.name) {
                                discovered.push(spec.name.clone());
                            }
                        }
                        let output = json!({
                            "query": query,
                            "count": matches.len(),
                            "matches": matches
                                .iter()
                                .map(|spec| json!({
                                    "name": spec.name,
                                    "description": spec.description,
                                    "input_schema": spec.input_schema,
                                }))
                                .collect::<Vec<_>>(),
                            "note": if matches.is_empty() {
                                "没有匹配的工具；换个关键词，或直接用核心工具"
                            } else {
                                "已加入本次运行的可见清单，可以直接调用"
                            },
                        });
                        push_step(
                            steps,
                            &events,
                            AgentStep {
                                index,
                                thought,
                                action: AgentAction::Tool {
                                    name: tool.clone(),
                                    arguments: arguments.clone(),
                                },
                                observation: Some(output),
                                error: None,
                                duration_ms: step_started.elapsed().as_millis() as u64,
                            },
                            &run_id,
                            &session_id,
                            goal,
                            started_at_ms,
                            &limits,
                            &usage,
                            *tool_calls,
                        );
                        return ToolStepResult::Continue;
                    }
                    // 内置：待办。整份覆盖，写进 observation 供恢复时重建。
                    if tool == crate::kernel::TODO_WRITE {
                        *tool_calls += 1;
                        let (output, error) = match crate::kernel::parse_todos(&arguments) {
                            Ok(items) => {
                                *todos = items.clone();
                                (
                                    json!({"ok": true, "count": items.len(), "items": items}),
                                    None,
                                )
                            }
                            Err(message) => (
                                json!({"ok": false, "error": message.clone()}),
                                Some(message),
                            ),
                        };
                        push_step(
                            steps,
                            &events,
                            AgentStep {
                                index,
                                thought,
                                action: AgentAction::Tool {
                                    name: tool.clone(),
                                    arguments: arguments.clone(),
                                },
                                observation: Some(output),
                                error,
                                duration_ms: step_started.elapsed().as_millis() as u64,
                            },
                            &run_id,
                            &session_id,
                            goal,
                            started_at_ms,
                            &limits,
                            &usage,
                            *tool_calls,
                        );
                        return ToolStepResult::Continue;
                    }

                    let Some(tool_impl) = self.registry.get(&tool) else {
                        push_step(
                            steps,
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
                            &session_id,
                            goal,
                            started_at_ms,
                            &limits,
                            &usage,
                            *tool_calls,
                        );
                        return ToolStepResult::Continue;
                    };

                    let spec = tool_impl.spec();
                    // 动态发现模式：没被发现的工具不让调，逼模型先搜一次，
                    // 而不是凭记忆猜一个名字。
                    if self.policy.dynamic_tools
                        && !crate::kernel::CORE_TOOLS.contains(&tool.as_str())
                        && !discovered.iter().any(|name| name == &tool)
                    {
                        push_step(
                            steps,
                            &events,
                            AgentStep {
                                index,
                                thought,
                                action: AgentAction::Denied {
                                    name: tool.clone(),
                                    reason: "该工具尚未被发现".into(),
                                },
                                observation: Some(json!({
                                    "error": format!("工具 {tool} 不在当前可见清单里"),
                                    "hint": "先用 tool.search 搜关键词，把要用的工具捞出来再调用",
                                })),
                                error: Some(format!("工具 {tool} 未发现；先调用 tool.search")),
                                duration_ms: step_started.elapsed().as_millis() as u64,
                            },
                            &run_id,
                            &session_id,
                            goal,
                            started_at_ms,
                            &limits,
                            &usage,
                            *tool_calls,
                        );
                        return ToolStepResult::Continue;
                    }
                    // 计划先行：写之前必须有一份待办。只要求“想过”，不要求写得漂亮。
                    if self.policy.plan_first && spec.permission.is_write() && todos.is_empty() {
                        push_step(
                            steps,
                            &events,
                            AgentStep {
                                index,
                                thought,
                                action: AgentAction::Denied {
                                    name: tool.clone(),
                                    reason: "还没有计划".into(),
                                },
                                observation: Some(json!({
                                    "error": "计划先行：第一次动手写之前需要先写待办",
                                    "hint": "调用 todo.write，把这次要改的几件事按顺序写下来",
                                })),
                                error: Some(format!(
                                    "计划先行：工具 {tool} 是写操作，但还没有 todo.write 计划"
                                )),
                                duration_ms: step_started.elapsed().as_millis() as u64,
                            },
                            &run_id,
                            &session_id,
                            goal,
                            started_at_ms,
                            &limits,
                            &usage,
                            *tool_calls,
                        );
                        return ToolStepResult::Continue;
                    }
                    if let Some(reason) = self.policy.tool_block_reason(&tool) {
                        push_step(
                            steps,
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
                            &session_id,
                            goal,
                            started_at_ms,
                            &limits,
                            &usage,
                            *tool_calls,
                        );
                        return ToolStepResult::Continue;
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
                            steps,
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
                            &session_id,
                            goal,
                            started_at_ms,
                            &limits,
                            &usage,
                            *tool_calls,
                        );
                        return ToolStepResult::Continue;
                    }
                    if spec.permission.is_write() && !limits.allow_write {
                        push_step(
                            steps,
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
                            &session_id,
                            goal,
                            started_at_ms,
                            &limits,
                            &usage,
                            *tool_calls,
                        );
                        return ToolStepResult::Continue;
                    }

                    let context = ToolContext {
                        run_id: run_id.to_string(),
                        step: index,
                        actor_id: actor_id.clone(),
                        chat_id: chat_id.clone(),
                    };
                    if spec.permission.is_write() && self.approval_gate.is_none() {
                        push_step(
                            steps,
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
                            &session_id,
                            goal,
                            started_at_ms,
                            &limits,
                            &usage,
                            *tool_calls,
                        );
                        return ToolStepResult::Continue;
                    }
                    if spec.permission.is_write()
                        && let Some(gate) = &self.approval_gate
                    {
                        let approval = ApprovalRequest {
                            tool: tool.clone(),
                            arguments: arguments.clone(),
                            run_id: run_id.to_string(),
                            step: index,
                            actor_id: actor_id.clone(),
                            chat_id: chat_id.clone(),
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
                                return ToolStepResult::Break(status.take(), error.take());
                            }
                            Ok(None) => {
                                status = Some(AgentStatus::Cancelled);
                                error = Some("运行已取消".into());
                                return ToolStepResult::Break(status.take(), error.take());
                            }
                            Ok(Some(Ok(true))) => None,
                            Ok(Some(Ok(false))) => Some("人工确认未通过".to_string()),
                            Ok(Some(Err(err))) => Some(format!("人工确认通道失败: {err}")),
                        };
                        if let Some(reason) = reason {
                            push_step(
                                steps,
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
                                &session_id,
                                goal,
                                started_at_ms,
                                &limits,
                                &usage,
                                *tool_calls,
                            );
                            if self.stop_on_denied {
                                status = Some(AgentStatus::Failed);
                                error = Some(format!("工具 {tool} 被人工拒绝，任务已停止"));
                                return ToolStepResult::Break(status.take(), error.take());
                            }
                            return ToolStepResult::Continue;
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
                                        run_id: run_id.to_string(),
                                        step: index,
                                        phase: "pre-tool".into(),
                                        hooks: result.hook_rewrites.clone(),
                                    },
                                );
                            }
                            *tool_calls += 1;
                            push_step(
                                steps,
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
                                &session_id,
                                goal,
                                started_at_ms,
                                &limits,
                                &usage,
                                *tool_calls,
                            );
                            return ToolStepResult::Continue;
                        }
                    }
                    let remaining = deadline.saturating_sub(started.elapsed());
                    emit(
                        &events,
                        AgentEvent::Progress {
                            run_id: run_id.to_string(),
                            step: index,
                            phase: "tool".into(),
                            tool: Some(tool.clone()),
                        },
                    );
                    let tool_started = Instant::now();
                    let repeat_key = repeat_key(&tool, &arguments);
                    let attempt = {
                        let count = repeat_counts.entry(repeat_key).or_insert(0);
                        *count += 1;
                        *count
                    };
                    if attempt >= self.policy.repeat_refuse_at.max(2) {
                        *tool_calls += 1;
                        let message = format!(
                            "已拒绝执行：同一工具与同一参数的组合在本次运行中第 {attempt} 次出现。请换工具、换参数，或直接给出结论。"
                        );
                        push_step(
                            steps,
                            &events,
                            AgentStep {
                                index,
                                thought,
                                action: AgentAction::Tool {
                                    name: tool.clone(),
                                    arguments: arguments.clone(),
                                },
                                observation: Some(serde_json::json!({
                                    "refused": "repeat_call",
                                    "attempt": attempt,
                                    "hint": message,
                                })),
                                error: Some(message),
                                duration_ms: tool_started.elapsed().as_millis() as u64,
                            },
                            &run_id,
                            &session_id,
                            goal,
                            started_at_ms,
                            &limits,
                            &usage,
                            *tool_calls,
                        );
                        return ToolStepResult::Continue;
                    }
                    let tool_budget = Duration::from_millis(
                        spec.timeout_ms
                            .unwrap_or(self.policy.tool_timeout_ms)
                            .max(1),
                    );
                    // 只有整轮预算比工具预算更宽时，这次超时才归因于“工具自己太慢”。
                    // 否则仍然是整轮 deadline，必须结束 run。
                    let tool_deadline_bite = remaining > tool_budget;
                    let result = timeout(remaining.min(tool_budget), async {
                        tokio::select! {
                            result = self.registry.call(&tool, arguments.clone(), &context) => Some(result),
                            _ = self.wait_cancelled() => None,
                        }
                    })
                    .await;
                    match result {
                        Err(_) if tool_deadline_bite => {
                            *tool_calls += 1;
                            let message = format!(
                                "工具 {tool} 超时（{}ms），本次调用已终止；可以换更小的范围重试，或换其他路径。",
                                tool_budget.as_millis()
                            );
                            let mut refused = crate::ToolResult::failure(
                                &tool,
                                serde_json::json!({
                                    "error": message,
                                    "timeout_ms": tool_budget.as_millis() as u64,
                                }),
                                message.clone(),
                                tool_started.elapsed().as_millis() as u64,
                            )
                            .with_code("tool_timeout");
                            self.decorate_tool_result(&run_id, index, &tool, attempt, &mut refused)
                                .await;
                            push_step(
                                steps,
                                &events,
                                AgentStep {
                                    index,
                                    thought,
                                    action: AgentAction::Tool {
                                        name: tool.clone(),
                                        arguments: arguments.clone(),
                                    },
                                    observation: Some(refused.output.clone()),
                                    error: refused.error.clone(),
                                    duration_ms: tool_started.elapsed().as_millis() as u64,
                                },
                                &run_id,
                                &session_id,
                                goal,
                                started_at_ms,
                                &limits,
                                &usage,
                                *tool_calls,
                            );
                            return ToolStepResult::Continue;
                        }
                        Err(_) => {
                            *tool_calls += 1;
                            status = Some(AgentStatus::Timeout);
                            error = Some(format!("工具 {tool} 超时"));
                            return ToolStepResult::Break(status.take(), error.take());
                        }
                        Ok(None) => {
                            status = Some(AgentStatus::Cancelled);
                            error = Some("运行已取消".into());
                            return ToolStepResult::Break(status.take(), error.take());
                        }
                        Ok(Some(Ok(result))) => {
                            *tool_calls += 1;
                            let mut result = if self.hooks.is_empty() {
                                result
                            } else {
                                match self.hooks.run_post_tool(index, &hook_call, result) {
                                    Ok((next, changed)) => {
                                        if !changed.is_empty() {
                                            emit(
                                                &events,
                                                AgentEvent::HookRewrite {
                                                    run_id: run_id.to_string(),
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
                                                run_id: run_id.to_string(),
                                                step: index,
                                                phase: "post-tool".into(),
                                                hooks: failed.hook_rewrites.clone(),
                                            },
                                        );
                                        failed
                                    }
                                }
                            };
                            // 子代理的 token 不算进父 run 自己的规划用量，但必须被
                            // 看见：否则“这个任务花了多少”会永远少一截。
                            if tool == crate::subagent::TOOL_NAME {
                                for key in ["usage", "child_usage"] {
                                    if let Some(usage) = result.output.get(key).and_then(|value| {
                                        serde_json::from_value::<AgentUsage>(value.clone()).ok()
                                    }) {
                                        child_usage
                                            .get_or_insert_with(AgentUsage::default)
                                            .add(usage);
                                    }
                                }
                            }
                            self.decorate_tool_result(&run_id, index, &tool, attempt, &mut result)
                                .await;
                            verification.record(
                                &tool,
                                Some(&result.output),
                                result.error.as_deref(),
                            );
                            if verification.is_clear() {
                                *repair_attempts = 0;
                            }
                            let observation = result.output.clone();
                            let tool_error = result.error.clone();
                            push_step(
                                steps,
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
                                &session_id,
                                goal,
                                started_at_ms,
                                &limits,
                                &usage,
                                *tool_calls,
                            );
                        }
                        Ok(Some(Err(err))) => {
                            *tool_calls += 1;
                            let error_text = err.to_string();
                            verification.record(&tool, None, Some(&error_text));
                            if verification.is_clear() {
                                *repair_attempts = 0;
                            }
                            push_step(
                                steps,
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
                                &session_id,
                                goal,
                                started_at_ms,
                                &limits,
                                &usage,
                                *tool_calls,
                            );
                        }
                    }

        ToolStepResult::Continue
    }
}