//! Agent 恢复与续跑的准备逻辑。

use super::*;

#[derive(Debug, Deserialize, Default, Clone)]
pub struct ResumeAgentRequest {
    #[serde(default)]
    pub system: Option<String>,
    #[serde(default)]
    pub allow_write: Option<bool>,
    #[serde(default)]
    pub max_steps: Option<usize>,
    #[serde(default)]
    pub max_tool_calls: Option<usize>,
    #[serde(default)]
    pub allow_network: Option<bool>,
    #[serde(default)]
    pub allow_process: Option<bool>,
    #[serde(default)]
    pub allow_filesystem: Option<bool>,
    #[serde(default)]
    pub auto_repair: Option<bool>,
    #[serde(default)]
    pub max_repair_attempts: Option<usize>,
    #[serde(default)]
    pub denied_tools: Vec<String>,
    #[serde(default)]
    pub profile: Option<AgentToolProfile>,
    #[serde(default)]
    pub actor_id: Option<String>,
    #[serde(default)]
    pub chat_id: Option<String>,
    /// 工作区角色 id；恢复时沿用同一套模型、思路强度和上下文预算。
    #[serde(default)]
    pub role: Option<String>,
}

pub(crate) struct PreparedResume {
    pub(crate) runtime: AgentRuntime,
    pub(crate) request: AgentRunRequest,
    pub(crate) prior: AgentRun,
    pub(crate) prior_usage: u64,
    pub(crate) cancellation: AgentCancellation,
    pub(crate) quota: QuotaReservation,
    /// 同时运行的 Agent 任务名额；随这次续跑一起存活，drop 即归还。
    pub(crate) _slot: tokio::sync::OwnedSemaphorePermit,
}

/// 同一 run 的恢复只能有一个执行者。锁文件由操作系统在进程退出时释放，
/// 既挡住同进程的并发请求，也挡住另一个进程对同一轨迹的重复恢复。
pub(crate) async fn acquire_resume_lease(
    state: &Arc<ApiState>,
    id: &str,
) -> Result<dimworld_store::ChatGenerationLease, ApiError> {
    let lease_id = id.to_string();
    state
        .blocking(move |state| {
            state
                .engine
                .store
                .try_lock_generation("agent_resume", &lease_id, "run")
                .map_err(ApiError::from_store)
        })
        .await?
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                format!("agent run {id} 正在恢复，请等当前恢复完成后再试"),
            )
        })
}

pub(crate) async fn prepare_resume(
    state: &Arc<ApiState>,
    id: &str,
    body: ResumeAgentRequest,
    interactive_approval: bool,
) -> Result<PreparedResume, ApiError> {
    let slot = acquire_agent_run_slot().await;
    let run_store = agent_run_store(state);
    let load_store = run_store.clone();
    let run_id = id.to_string();
    let mut prior = tokio::task::spawn_blocking(move || load_store.get(&run_id))
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("读取运行轨迹失败: {err}"),
            )
        })?
        .map_err(run_store_error)?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "agent run 不存在"))?;
    if !prior.status.is_running() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            format!("轨迹状态是 {:?}，只有 running 轨迹可以恢复", prior.status),
        ));
    }

    // checkpoint 不携带压缩笔记（避免崩在摘要中途时笔记和原文各丢一次）。
    // 恢复时从日志重建：只认已经写完 summary 的区间。
    if let Ok(journal) = run_store.journal_for(&prior.id) {
        match journal.context_progress() {
            Ok((note, compacted)) => {
                if let Some(note) = note {
                    prior.context_note = Some(note);
                }
                prior.compacted_steps = prior.compacted_steps.max(compacted);
            }
            Err(err) => tracing::warn!(run_id = %prior.id, error = %err, "重建压缩进度失败"),
        }
    }

    let prior_limits = prior.limits.unwrap_or(AgentRunLimits {
        max_steps: 6,
        max_tool_calls: 6,
        allow_write: false,
        allow_network: false,
        allow_process: false,
        allow_filesystem: false,
        auto_repair: false,
        max_repair_attempts: 3,
        tool_profile: AgentToolProfile::All,
    });
    let max_steps = body
        .max_steps
        .unwrap_or(prior_limits.max_steps)
        .clamp(1, 24);
    let max_tool_calls = body
        .max_tool_calls
        .unwrap_or(prior_limits.max_tool_calls)
        .clamp(0, 24);
    if prior.steps.len() >= max_steps {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            format!(
                "已执行 {} 步，没有剩余步数；可显式传更大的 max_steps 再恢复",
                prior.steps.len()
            ),
        ));
    }
    let remaining_steps = max_steps - prior.steps.len();
    let estimated = 900u64.saturating_mul(remaining_steps as u64);
    let prior_usage = prior.usage.total();
    let allow_write = body.allow_write.unwrap_or(prior_limits.allow_write);
    let allow_network = body.allow_network.unwrap_or(prior_limits.allow_network);
    let allow_process = body.allow_process.unwrap_or(prior_limits.allow_process);
    let allow_filesystem = body
        .allow_filesystem
        .unwrap_or(prior_limits.allow_filesystem);
    let auto_repair = body.auto_repair.unwrap_or(prior_limits.auto_repair);
    let max_repair_attempts = body
        .max_repair_attempts
        .unwrap_or(prior_limits.max_repair_attempts)
        .clamp(1, 8);
    let tool_profile = body.profile.unwrap_or(prior_limits.tool_profile);
    // 恢复运行时以轨迹里的 limits 为准；这里把本次请求覆盖后的预算写回快照，
    // 否则 runtime 会继续沿用旧 max_steps / max_tool_calls，API 的覆盖参数就失效了。
    prior.limits = Some(AgentRunLimits {
        max_steps,
        max_tool_calls,
        allow_write,
        allow_network,
        allow_process,
        allow_filesystem,
        auto_repair,
        max_repair_attempts,
        tool_profile,
    });
    let quota = reserve_token_quota_for(state, estimated).await?;

    let policy = AgentPolicy {
        max_steps,
        max_tool_calls,
        max_parse_errors: 2,
        allow_write,
        allowed_tools: Vec::new(),
        denied_tools: body.denied_tools,
        sandbox: SandboxPolicy {
            allow_network,
            allow_process,
            allow_filesystem,
        },
        timeout_ms: 300_000,
        auto_repair,
        max_repair_attempts,
        tool_profile,
        // 工具多的时候只把核心工具和搜索结果给模型，省提示词也省走神。
        dynamic_tools: matches!(
            tool_profile,
            AgentToolProfile::All | AgentToolProfile::General | AgentToolProfile::Engineering
        ),
        // 能写就先落计划：先 todo.write，再动文件。
        plan_first: body.allow_write.unwrap_or(false),
        ..AgentPolicy::default()
    };
    let mut registry = match filter_registry_by_profile(build_registry(state)?, tool_profile) {
        Ok(registry) => registry,
        Err(err) => {
            quota.settle_agent().await;
            return Err(err);
        }
    };
    let role_profile = resolve_agent_role_profile(state, body.role.as_deref())?;
    let model_name = role_profile
        .model
        .clone()
        .unwrap_or_else(|| state.engine.config.model.clone());
    let planner = LayeredPlanner::new(Arc::clone(&state.engine.model), model_name.clone())
        .with_limits(900, 0.2)
        .with_reasoning_effort(role_profile.reasoning_effort.clone())
        .with_context_budget(role_profile.max_context);
    if tool_profile == AgentToolProfile::All {
        let child_planner = LayeredPlanner::new(Arc::clone(&state.engine.model), model_name)
            .with_limits(900, 0.2)
            .with_reasoning_effort(role_profile.reasoning_effort.clone())
            .with_context_budget(role_profile.max_context);
        if let Err(err) = install_subagent(
            &mut registry,
            Arc::new(child_planner),
            policy.clone(),
            SubagentPool::new(2, 2),
            Some(agent_run_store(state)),
        ) {
            quota.settle_agent().await;
            return Err(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("装配子代理失败: {err}"),
            ));
        }
    }
    let cancellation = AgentCancellation::new();
    let agent_hooks = state
        .agent_hooks
        .read()
        .map(|hooks| hooks.clone())
        .unwrap_or_else(|_| Hooks::none());
    let runtime = with_kernel_guards(
        state,
        AgentRuntime::new(Arc::new(planner), Arc::new(registry), policy)
            .with_hooks(agent_hooks)
            .with_cancellation(cancellation.clone()),
        &role_profile,
    );
    let runtime = if interactive_approval {
        runtime
            .with_approval_gate(Arc::new(HttpApprovalGate {
                hub: Arc::clone(&state.agent_approvals),
            }))
            .with_stop_on_denied(tool_profile == AgentToolProfile::WatchWrite)
    } else {
        runtime
    };
    let system = agent_system_with_image_facts(&state.services, body.system);
    // 进程重启会丢掉内存里的插话队列；从日志补回最后 checkpoint 之后的部分。
    let pending_steers = {
        let store = agent_run_store(state);
        let run_id = id.to_string();
        tokio::task::spawn_blocking(move || {
            let journal = store.journal_for(&run_id)?;
            journal.pending_steers()
        })
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("读取待投递插话失败: {err}"),
            )
        })?
        .map_err(run_store_error)?
    };
    let steer = AgentSteer::default();
    for text in pending_steers {
        steer.push(text);
    }
    let request = AgentRunRequest {
        goal: prior.goal.clone(),
        system,
        history: Vec::new(),
        actor_id: body.actor_id,
        chat_id: body.chat_id,
        run_id: None,
        session_id: Some(prior.session().to_string()),
        steer: Some(steer),
    };
    Ok(PreparedResume {
        runtime,
        request,
        prior,
        prior_usage,
        cancellation,
        quota,
        _slot: slot,
    })
}

/// 为“已完成轨迹追加一轮”准备运行时。和目标驱动器、子代理冷续跑共用
/// `AgentRuntime::continue_run`：旧答复会作为 assistant 历史，步骤和用量继续累计。
pub(crate) async fn prepare_continue(
    state: &Arc<ApiState>,
    id: &str,
    body: ResumeAgentRequest,
) -> Result<PreparedResume, ApiError> {
    let slot = acquire_agent_run_slot().await;
    let run_store = agent_run_store(state);
    let load_store = run_store.clone();
    let run_id = id.to_string();
    let mut prior = tokio::task::spawn_blocking(move || load_store.get(&run_id))
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("读取运行轨迹失败: {err}"),
            )
        })?
        .map_err(run_store_error)?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "agent run 不存在"))?;
    if !prior.status.is_success() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            format!(
                "轨迹状态是 {:?}，只有 completed 轨迹可以追加一轮",
                prior.status
            ),
        ));
    }
    let prior_limits = prior.limits.unwrap_or(AgentRunLimits {
        max_steps: 6,
        max_tool_calls: 6,
        allow_write: false,
        allow_network: false,
        allow_process: false,
        allow_filesystem: false,
        auto_repair: false,
        max_repair_attempts: 3,
        tool_profile: AgentToolProfile::All,
    });
    let max_steps = body
        .max_steps
        .unwrap_or(prior_limits.max_steps)
        .clamp(1, 24);
    let max_tool_calls = body
        .max_tool_calls
        .unwrap_or(prior_limits.max_tool_calls)
        .clamp(0, 24);
    let estimated = 900u64.saturating_mul(max_steps as u64);
    let prior_usage = prior.usage.total();
    let allow_write = body.allow_write.unwrap_or(prior_limits.allow_write);
    let allow_network = body.allow_network.unwrap_or(prior_limits.allow_network);
    let allow_process = body.allow_process.unwrap_or(prior_limits.allow_process);
    let allow_filesystem = body
        .allow_filesystem
        .unwrap_or(prior_limits.allow_filesystem);
    let auto_repair = body.auto_repair.unwrap_or(prior_limits.auto_repair);
    let max_repair_attempts = body
        .max_repair_attempts
        .unwrap_or(prior_limits.max_repair_attempts)
        .clamp(1, 8);
    let tool_profile = body.profile.unwrap_or(prior_limits.tool_profile);
    // 新的一轮要有完整预算，不能拿上一轮已经消耗过的步数/工具次数直接撞墙。
    // `continue_run` 会再抬高 max_steps；这里先把工具次数按累计值抬高。
    let max_tool_calls_total = prior.tool_calls.saturating_add(max_tool_calls);
    prior.limits = Some(AgentRunLimits {
        max_steps,
        max_tool_calls: max_tool_calls_total,
        allow_write,
        allow_network,
        allow_process,
        allow_filesystem,
        auto_repair,
        max_repair_attempts,
        tool_profile,
    });
    let quota = reserve_token_quota_for(state, estimated).await?;
    let policy = AgentPolicy {
        max_steps,
        max_tool_calls,
        max_parse_errors: 2,
        allow_write,
        allowed_tools: Vec::new(),
        denied_tools: body.denied_tools,
        sandbox: SandboxPolicy {
            allow_network,
            allow_process,
            allow_filesystem,
        },
        timeout_ms: 300_000,
        auto_repair,
        max_repair_attempts,
        tool_profile,
        // 工具多的时候只把核心工具和搜索结果给模型，省提示词也省走神。
        dynamic_tools: matches!(
            tool_profile,
            AgentToolProfile::All | AgentToolProfile::General | AgentToolProfile::Engineering
        ),
        // 能写就先落计划：先 todo.write，再动文件。
        plan_first: body.allow_write.unwrap_or(false),
        ..AgentPolicy::default()
    };
    let mut registry = match filter_registry_by_profile(build_registry(state)?, tool_profile) {
        Ok(registry) => registry,
        Err(err) => {
            quota.settle_agent().await;
            return Err(err);
        }
    };
    let role_profile = resolve_agent_role_profile(state, body.role.as_deref())?;
    let model_name = role_profile
        .model
        .clone()
        .unwrap_or_else(|| state.engine.config.model.clone());
    let planner = LayeredPlanner::new(Arc::clone(&state.engine.model), model_name.clone())
        .with_limits(900, 0.2)
        .with_reasoning_effort(role_profile.reasoning_effort.clone())
        .with_context_budget(role_profile.max_context);
    if tool_profile == AgentToolProfile::All {
        let child_planner = LayeredPlanner::new(Arc::clone(&state.engine.model), model_name)
            .with_limits(900, 0.2)
            .with_reasoning_effort(role_profile.reasoning_effort.clone())
            .with_context_budget(role_profile.max_context);
        if let Err(err) = install_subagent(
            &mut registry,
            Arc::new(child_planner),
            policy.clone(),
            SubagentPool::new(2, 2),
            Some(agent_run_store(state)),
        ) {
            quota.settle_agent().await;
            return Err(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("装配子代理失败: {err}"),
            ));
        }
    }
    let cancellation = AgentCancellation::new();
    let agent_hooks = state
        .agent_hooks
        .read()
        .map(|hooks| hooks.clone())
        .unwrap_or_else(|_| Hooks::none());
    let runtime = with_kernel_guards(
        state,
        AgentRuntime::new(Arc::new(planner), Arc::new(registry), policy)
            .with_hooks(agent_hooks)
            .with_cancellation(cancellation.clone()),
        &role_profile,
    );
    let system = agent_system_with_image_facts(&state.services, body.system);
    // 续跑前补投最后一份 checkpoint 之后还没被消费的插话。插话走 steer 收件箱，
    // 由运行层在第一步并入历史，顺序排在上一轮答复之后。
    let steer = AgentSteer::default();
    if let Ok(journal) = run_store.journal_for(&prior.id) {
        match journal.pending_steers() {
            Ok(pending) => {
                for text in pending {
                    steer.push(text);
                }
            }
            Err(err) => tracing::warn!(run_id = %prior.id, error = %err, "读取待投递插话失败"),
        }
    }
    let request = AgentRunRequest {
        goal: prior.goal.clone(),
        system,
        history: Vec::new(),
        actor_id: body.actor_id,
        chat_id: body.chat_id,
        run_id: None,
        session_id: Some(prior.session().to_string()),
        steer: Some(steer),
    };
    Ok(PreparedResume {
        runtime,
        request,
        prior,
        prior_usage,
        cancellation,
        quota,
        _slot: slot,
    })
}

pub(crate) async fn drive_continue(
    runtime: AgentRuntime,
    request: AgentRunRequest,
    prior: AgentRun,
    run_store: FileAgentRunStore,
) -> Result<AgentRun, ApiError> {
    let (event_tx, mut event_rx) = mpsc::unbounded_channel::<AgentEvent>();
    let runner = tokio::spawn(async move {
        runtime
            .continue_run_with_events(request, prior, Some(event_tx))
            .await
    });
    while let Some(event) = event_rx.recv().await {
        match event {
            AgentEvent::Checkpoint { run } => save_agent_run_owned(&run_store, run).await,
            AgentEvent::HookRewrite {
                run_id,
                step,
                phase,
                hooks,
            } => {
                if let Ok(journal) = run_store.journal_for(&run_id)
                    && let Err(err) =
                        journal.append_hook(&run_id, step, &phase, &hooks, "rewritten")
                {
                    tracing::warn!(run_id = %run_id, error = %err, "钩子审计落盘失败");
                }
            }
            AgentEvent::Compaction {
                run_id,
                at_step,
                event,
            } => persist_compaction(&run_store, &run_id, at_step, &event),
            _ => {}
        }
    }
    runner
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Agent 续跑任务异常: {err}"),
            )
        })?
        .map_err(agent_resume_error)
}
