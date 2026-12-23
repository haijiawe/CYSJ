//! Agent 单次执行主循环：规划、工具执行、审批、压缩与收尾。

use super::verify::*;

#[path = "execute_tool.rs"]
mod execute_tool;
use execute_tool::{ToolState, ToolStepResult};
use super::*;

impl AgentRuntime {
    pub(super) async fn execute(
        &self,
        mut request: AgentRunRequest,
        seed: Option<RunSeed>,
        events: Option<UnboundedSender<AgentEvent>>,
    ) -> AgentRun {
        let (
            run_id,
            session_id,
            mut steps,
            mut usage,
            mut tool_calls,
            started_at_ms,
            limits,
            resumed,
            mut context_note,
            mut compacted_steps,
            mut child_usage,
        ) = match seed {
            Some(seed) => (
                seed.id,
                seed.session_id,
                seed.steps,
                seed.usage,
                seed.tool_calls,
                seed.started_at_ms,
                seed.limits,
                true,
                seed.context_note,
                seed.compacted_steps,
                seed.child_usage,
            ),
            None => {
                let run_id = request
                    .run_id
                    .clone()
                    .filter(|id| !id.trim().is_empty())
                    .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
                // 没指定会话就自成一段：session == run，老行为不变。
                let session_id = request
                    .session_id
                    .clone()
                    .map(|id| id.trim().to_string())
                    .filter(|id| !id.is_empty())
                    .unwrap_or_else(|| run_id.clone());
                (
                    run_id,
                    session_id,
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
                    None,
                    0,
                    None,
                )
            }
        };
        compacted_steps = compacted_steps.min(steps.len());
        let started = Instant::now();
        let deadline = Duration::from_millis(self.policy.timeout_ms.max(1));
        let mut verification = VerificationState::from_steps(&steps);
        let mut repair_attempts = 0usize;
        let mut parse_errors = 0usize;
        let mut answer = None;
        let mut error = None;
        let mut status = None;
        let mut repeat_counts = RepeatCounts::new();
        // 动态工具发现：模型用 tool.search 捞出来的工具名，只活在本次运行里。
        let mut discovered: Vec<String> = Vec::new();
        // 待办从已有步骤里恢复，恢复/续跑不必额外存字段。
        let mut todos: Vec<String> = crate::kernel::todos_from_steps(&steps);
        // 压缩失败后先冷却几步再试，避免每一步都花一次模型调用去撞同一个墙。
        let mut compaction_failed_at: Option<usize> = None;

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
                    &session_id,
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
                session_id,
                request.goal,
                started_at_ms,
                AgentStatus::Failed,
                None,
                steps,
                usage,
                tool_calls,
                Some("目标不能为空".into()),
                limits,
                context_note.clone(),
                compacted_steps,
                child_usage,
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

            // 压缩：把“最近 keep_recent_steps 之外、且已经明显超出窗口”的旧步骤
            // 换成一条笔记。先开始、再摘要、最后结束；失败写 summary-error 并继续，
            // 绝不在模型不知情的情况下丢掉历史。
            if let (Some(compactor), Some(config)) =
                (self.compactor.as_ref(), self.compaction.as_ref())
            {
                let visible = &steps[compacted_steps..];
                let estimate =
                    estimate_context_tokens(&request.history, visible, context_note.as_deref());
                let enough_steps = visible.len() > config.keep_recent_steps + 1;
                let cooling = compaction_failed_at
                    .is_some_and(|at| steps.len() < at + config.keep_recent_steps.max(2));
                if enough_steps && !cooling && estimate > config.trigger_tokens() {
                    crate::metrics::bump("compaction.triggered");
                    let to_step = steps.len() - config.keep_recent_steps;
                    let from_step = compacted_steps;
                    emit(
                        &events,
                        AgentEvent::Compaction {
                            run_id: run_id.clone(),
                            at_step: index,
                            event: CompactionEvent::start(from_step, to_step),
                        },
                    );
                    let request_info = CompactionRequest {
                        run_id: run_id.clone(),
                        goal: request.goal.clone(),
                        prior_note: context_note.clone(),
                        from_step,
                        to_step,
                        steps: steps[from_step..to_step].to_vec(),
                        history: request.history.clone(),
                    };
                    let remaining = deadline.saturating_sub(started.elapsed());
                    let outcome = timeout(remaining, compactor.summarize(&request_info)).await;
                    let failure = match outcome {
                        Ok(Ok(summary)) if !summary.trim().is_empty() => {
                            context_note = Some(merge_notes(context_note.as_deref(), &summary));
                            compacted_steps = to_step;
                            compaction_failed_at = None;
                            emit(
                                &events,
                                AgentEvent::Compaction {
                                    run_id: run_id.clone(),
                                    at_step: index,
                                    event: CompactionEvent::summary(from_step, to_step, summary),
                                },
                            );
                            emit(
                                &events,
                                AgentEvent::Compaction {
                                    run_id: run_id.clone(),
                                    at_step: index,
                                    event: CompactionEvent::end(from_step, to_step, None),
                                },
                            );
                            None
                        }
                        Ok(Ok(_)) => Some("摘要器返回空内容".to_string()),
                        Ok(Err(err)) => Some(format!("摘要失败: {err}")),
                        Err(_) => Some("摘要超时".to_string()),
                    };
                    if let Some(error) = failure {
                        compaction_failed_at = Some(steps.len());
                        emit(
                            &events,
                            AgentEvent::Compaction {
                                run_id: run_id.clone(),
                                at_step: index,
                                event: CompactionEvent::failed(from_step, to_step, &error),
                            },
                        );
                    }
                }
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
                tools: if self.policy.dynamic_tools {
                    crate::kernel::visible_specs(&self.registry.specs(), &discovered)
                } else {
                    self.registry.specs()
                },
                steps: steps[compacted_steps..].to_vec(),
                step: index,
                context_note: context_note.clone(),
                todos: crate::kernel::render_todos(&todos),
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
                        &session_id,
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
                            &session_id,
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
                        &session_id,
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
                    let mut state = ToolState {
                        steps: &mut steps,
                        usage: &mut usage,
                        tool_calls: &mut tool_calls,
                        discovered: &mut discovered,
                        todos: &mut todos,
                        verification: &mut verification,
                        repair_attempts: &mut repair_attempts,
                        repeat_counts: &mut repeat_counts,
                        child_usage: &mut child_usage,
                    };
                    match self
                        .run_tool_decision(
                            &mut state,
                            tool,
                            arguments,
                            thought,
                            &run_id,
                            &session_id,
                            &request.goal,
                            index,
                            started_at_ms,
                            &limits,
                            &events,
                            step_started,
                            started,
                            deadline,
                            &request.actor_id,
                            &request.chat_id,
                        )
                        .await
                    {
                        ToolStepResult::Continue => {}
                        ToolStepResult::Break(next_status, next_error) => {
                            status = next_status;
                            error = next_error;
                            break;
                        }
                    }
                }                // 并行只读批次。写屏障：批次里只要出现写工具就整条拒掉，
                // 让模型下一步单独走审批；只读工具按调用顺序返回结果。
                AgentDecision::ToolBatch { calls, thought } => {
                    if tool_calls + calls.len() > limits.max_tool_calls {
                        status = Some(AgentStatus::MaxToolCalls);
                        error = Some(format!(
                            "工具调用次数达到上限 {}，停止",
                            limits.max_tool_calls
                        ));
                        break;
                    }
                    emit(
                        &events,
                        AgentEvent::Progress {
                            run_id: run_id.clone(),
                            step: index,
                            phase: "tool_batch".into(),
                            tool: None,
                        },
                    );
                    let batch_started = Instant::now();
                    let total = calls.len();
                    let mut slots: Vec<Option<(Value, Option<String>)>> =
                        (0..total).map(|_| None).collect();
                    let mut ready: Vec<(usize, ToolCall, crate::ToolSpec)> = Vec::new();
                    for (slot, call) in calls.iter().enumerate() {
                        let name = call.name.as_str();
                        let spec = self.registry.get(name).map(|tool| tool.spec());
                        let refusal = if let Some(reason) = self.policy.tool_block_reason(name) {
                            Some(reason.to_string())
                        } else if spec.is_none() {
                            Some(format!("工具不存在: {name}"))
                        } else if spec.as_ref().is_some_and(|spec| spec.permission.is_write()) {
                            Some("写工具不能进并行批次：写屏障要求单独下一步调用".to_string())
                        } else if self.policy.dynamic_tools
                            && !crate::kernel::CORE_TOOLS.contains(&name)
                            && !discovered.iter().any(|item| item == name)
                        {
                            Some(format!("工具 {name} 尚未发现；先 tool.search"))
                        } else {
                            spec.as_ref()
                                .and_then(|spec| {
                                    spec.capabilities.iter().find(|capability| {
                                        !self.policy.sandbox.allows(**capability)
                                    })
                                })
                                .map(|capability| match capability {
                                    ToolCapability::Network => "运行策略未允许网络能力".to_string(),
                                    ToolCapability::Process => {
                                        "运行策略未允许子进程能力".to_string()
                                    }
                                    ToolCapability::Filesystem => {
                                        "运行策略未允许文件系统能力".to_string()
                                    }
                                })
                        };
                        if let Some(reason) = refusal {
                            slots[slot] = Some((
                                json!({"refused": "batch", "tool": name, "reason": reason}),
                                Some(reason),
                            ));
                            continue;
                        }
                        if let Some(spec) = spec {
                            ready.push((slot, call.clone(), spec));
                        }
                    }
                    // 重复守卫是顺序的：同一参数在一批里出现两次也要算两次。
                    let mut runnable = Vec::new();
                    for (slot, call, spec) in ready {
                        let key = repeat_key(&call.name, &call.arguments);
                        let attempt = {
                            let count = repeat_counts.entry(key).or_insert(0);
                            *count += 1;
                            *count
                        };
                        if attempt >= self.policy.repeat_refuse_at.max(2) {
                            slots[slot] = Some((
                                json!({
                                    "refused": "repeat_call",
                                    "attempt": attempt,
                                    "hint": "同一工具与同一参数重复太多次；换参数或换路径",
                                }),
                                Some(format!("{} 重复调用被拒", call.name)),
                            ));
                            continue;
                        }
                        runnable.push((slot, call, spec, attempt));
                    }
                    let remaining = deadline.saturating_sub(started.elapsed());
                    let policy = self.policy.clone();
                    let outcomes = futures_util::future::join_all(runnable.into_iter().map(
                        |(slot, call, spec, attempt)| {
                            let context = ToolContext {
                                run_id: run_id.clone(),
                                step: index,
                                actor_id: request.actor_id.clone(),
                                chat_id: request.chat_id.clone(),
                            };
                            let registry = Arc::clone(&self.registry);
                            let hooks = self.hooks.clone();
                            let cancellation = self.cancellation.clone();
                            async move {
                                let budget = Duration::from_millis(
                                    spec.timeout_ms.unwrap_or(policy.tool_timeout_ms).max(1),
                                );
                                let deadline = remaining.min(budget);
                                let started = Instant::now();
                                let outcome = timeout(deadline, async {
                                    match cancellation {
                                        Some(cancellation) => {
                                            tokio::select! {
                                                result = registry.call(&call.name, call.arguments.clone(), &context) => Some(result),
                                                _ = cancellation.cancelled() => None,
                                            }
                                        }
                                        None => Some(
                                            registry
                                                .call(&call.name, call.arguments.clone(), &context)
                                                .await,
                                        ),
                                    }
                                })
                                .await;
                                (
                                    slot,
                                    call,
                                    attempt,
                                    started.elapsed().as_millis() as u64,
                                    deadline,
                                    outcome,
                                    hooks,
                                )
                            }
                        },
                    ))
                    .await;
                    let mut failed = 0usize;
                    for (slot, call, attempt, elapsed, deadline, outcome, hooks) in outcomes {
                        tool_calls += 1;
                        let entry = match outcome {
                            Err(_) => {
                                failed += 1;
                                (
                                    json!({
                                        "error": format!("工具 {} 超时（{}ms）", call.name, deadline.as_millis()),
                                        "timeout_ms": deadline.as_millis() as u64,
                                    }),
                                    Some(format!("工具 {} 超时", call.name)),
                                )
                            }
                            Ok(Some(Err(err))) => {
                                failed += 1;
                                (json!({"error": err.to_string()}), Some(err.to_string()))
                            }
                            Ok(None) => {
                                failed += 1;
                                (json!({"error": "调用被取消"}), Some("调用被取消".into()))
                            }
                            Ok(Some(Ok(mut result))) => {
                                if !hooks.is_empty() {
                                    let hook_call = ToolCall {
                                        name: call.name.clone(),
                                        arguments: call.arguments.clone(),
                                    };
                                    match hooks.run_post_tool(index, &hook_call, result) {
                                        Ok((next, _)) => result = next,
                                        Err(err) => {
                                            result = hook_failed_result(
                                                &call.name,
                                                "post-tool",
                                                &err.to_string(),
                                            );
                                        }
                                    }
                                }
                                if result.error.is_some() {
                                    failed += 1;
                                }
                                verification.record(
                                    &call.name,
                                    Some(&result.output),
                                    result.error.as_deref(),
                                );
                                let output = result.output.clone();
                                (output, result.error.clone())
                            }
                        };
                        // 大输出照样落盘，批次也不例外。
                        let (mut output, mut error) = entry;
                        {
                            let mut probe = crate::ToolResult {
                                tool: call.name.clone(),
                                ok: error.is_none(),
                                output: output.clone(),
                                error: error.clone(),
                                duration_ms: elapsed,
                                code: None,
                                hook_rewrites: Vec::new(),
                            };
                            self.decorate_tool_result(
                                &run_id, index, &call.name, attempt, &mut probe,
                            )
                            .await;
                            output = probe.output;
                            error = probe.error;
                        }
                        slots[slot] = Some((output, error));
                    }
                    if verification.is_clear() {
                        repair_attempts = 0;
                    }
                    let results: Vec<Value> = calls
                        .iter()
                        .zip(slots)
                        .map(|(call, slot)| {
                            let (output, error) =
                                slot.unwrap_or((json!({"error": "未执行"}), Some("未执行".into())));
                            json!({
                                "tool": call.name,
                                "ok": error.is_none(),
                                "observation": output,
                                "error": error,
                            })
                        })
                        .collect();
                    push_step(
                        &mut steps,
                        &events,
                        AgentStep {
                            index,
                            thought,
                            action: AgentAction::ToolBatch {
                                calls: calls.clone(),
                            },
                            observation: Some(json!({
                                "parallel": true,
                                "count": results.len(),
                                "results": results,
                            })),
                            error: (failed > 0).then(|| format!("{failed} 个调用失败")),
                            duration_ms: batch_started.elapsed().as_millis() as u64,
                        },
                        &run_id,
                        &session_id,
                        &request.goal,
                        started_at_ms,
                        &limits,
                        &usage,
                        tool_calls,
                    );
                }
            }
        }

        let status = status.unwrap_or(AgentStatus::MaxSteps);
        if status == AgentStatus::MaxSteps && error.is_none() {
            error = Some(format!("达到最大步数 {}", limits.max_steps));
        }
        let run = finish_run(
            run_id,
            session_id,
            request.goal,
            started_at_ms,
            status,
            answer,
            steps,
            usage,
            tool_calls,
            error,
            limits,
            context_note,
            compacted_steps,
            child_usage,
        );
        emit(&events, AgentEvent::Finished { run: run.clone() });
        run
    }
}
