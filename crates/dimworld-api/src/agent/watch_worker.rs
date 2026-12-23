//! 项目值守后台 worker 与任务执行。

use super::*;

pub fn spawn_watch_worker(state: Arc<ApiState>) {
    tokio::spawn(async move {
        match state.watch.recover_interrupted() {
            Ok(count) if count > 0 => {
                tracing::info!(count, "项目值守任务在重启后重新排队")
            }
            Ok(_) => {}
            Err(err) => tracing::warn!(error = %err, "恢复项目值守任务失败"),
        }
        loop {
            match state.watch.claim_next() {
                Ok(Some((task, preflight))) => {
                    if let Err(err) = run_task(&state, task, preflight).await {
                        tracing::warn!(error = err.message(), "项目值守任务执行失败");
                    }
                }
                Ok(None) => {
                    tokio::select! {
                        _ = state.watch.notify.notified() => {}
                        _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                    }
                }
                Err(err) => {
                    tracing::warn!(error = %err, "项目值守 worker 读取任务失败");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        }
    });
}

async fn run_task(
    state: &Arc<ApiState>,
    task: WatchTask,
    preflight: AgentCancellation,
) -> Result<(), ApiError> {
    let task_id = task.id.clone();
    let mode = task.mode;
    let write_mode = mode.is_write();
    if preflight.is_cancelled() || state.watch.is_cancelled(&task_id) {
        state.watch.finish(
            &task_id,
            WatchFinish {
                status: WatchStatus::Cancelled,
                answer: None,
                error: Some("任务在开始前被取消".into()),
                steps: 0,
                tool_calls: 0,
                prompt_tokens: 0,
                completion_tokens: 0,
            },
        );
        return Ok(());
    }

    let goal = match task
        .context
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        Some(context) => format!(
            "{}\n\n[用户当前界面现场]\n{}\n\n请结合现场判断用户卡在哪里；现场没有提供的状态不要臆测。",
            task.goal, context
        ),
        None => task.goal.clone(),
    };
    let request = RunAgentRequest {
        goal,
        system: Some(watch_system(mode).into()),
        attachments: Vec::new(),
        allow_write: Some(write_mode),
        max_steps: Some(if write_mode {
            MAX_STEPS_WRITE
        } else {
            MAX_STEPS_READ
        }),
        max_tool_calls: Some(if write_mode {
            MAX_TOOL_CALLS_WRITE
        } else {
            MAX_TOOL_CALLS_READ
        }),
        // Hy4 Flash 等推理型模型会把单步预算用在 reasoning 上；900 会在工具
        // 结果回填后返回空内容。值守单步放宽到 4096，仍由步数上限兜底。
        max_output_tokens: Some(4_096),
        allow_network: Some(true),
        allow_process: Some(true),
        allow_filesystem: Some(true),
        auto_repair: Some(false),
        max_repair_attempts: None,
        denied_tools: Vec::new(),
        profile: Some(if write_mode {
            AgentToolProfile::WatchWrite
        } else {
            AgentToolProfile::Watch
        }),
        history: Vec::new(),
        // 项目值守不是角色扮演 Agent：不绑定 actor / chat，只用独立的内置工作区配置。
        actor_id: None,
        chat_id: None,
        role: Some("watch".into()),
    };
    // 可写任务必须挂审批通道；只读任务没有写工具，不需要等待审批。
    let prepared = match prepare_run(state, request, write_mode).await {
        Ok(prepared) => prepared,
        Err(err) => {
            state.watch.finish(
                &task_id,
                WatchFinish {
                    status: WatchStatus::Failed,
                    answer: None,
                    error: Some(err.message.clone()),
                    steps: 0,
                    tool_calls: 0,
                    prompt_tokens: 0,
                    completion_tokens: 0,
                },
            );
            return Ok(());
        }
    };
    let PreparedAgentRun {
        runtime,
        request,
        run_id,
        cancellation,
        quota,
        _slot,
    } = prepared;
    state
        .watch
        .bind_run(&task_id, &run_id, cancellation.clone());
    if preflight.is_cancelled() || state.watch.is_cancelled(&task_id) {
        cancellation.cancel();
    }
    let _guard = register_agent_cancellation(state, &run_id, cancellation.clone());
    let run_store = agent_run_store(state);
    let run = match drive_run(runtime, request, run_store.clone()).await {
        Ok(run) => run,
        Err(err) => {
            quota.settle_agent().await;
            state.watch.finish(
                &task_id,
                WatchFinish {
                    status: WatchStatus::Failed,
                    answer: None,
                    error: Some(err.message.clone()),
                    steps: 0,
                    tool_calls: 0,
                    prompt_tokens: 0,
                    completion_tokens: 0,
                },
            );
            return Ok(());
        }
    };
    save_agent_run(&run_store, &run).await;
    quota.record_actual(run.usage.total());
    quota.settle_agent().await;

    let status = match run.status {
        dimworld_agent::AgentStatus::Completed => WatchStatus::Completed,
        dimworld_agent::AgentStatus::Cancelled => WatchStatus::Cancelled,
        _ => WatchStatus::Failed,
    };
    let error = if status == WatchStatus::Failed {
        run.error
            .clone()
            .or_else(|| Some(format!("运行结束状态：{:?}", run.status)))
    } else {
        None
    };
    state.watch.finish(
        &task_id,
        WatchFinish {
            status,
            answer: run.answer.clone(),
            error,
            steps: run.steps.len(),
            tool_calls: run.tool_calls,
            prompt_tokens: run.usage.prompt_tokens,
            completion_tokens: run.usage.completion_tokens,
        },
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_service() -> (WatchService, PathBuf) {
        let dir = std::env::temp_dir().join(format!("dimworld-watch-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        (WatchService::new(&dir), dir)
    }

    #[test]
    fn create_list_and_cancel_task_round_trip() {
        let (service, dir) = temp_service();
        let task = service
            .create(
                "检查右栏世界书面板",
                WatchMode::Read,
                Some("页面：世界书；焦点：第 3 条"),
            )
            .expect("创建任务");
        assert_eq!(task.status, WatchStatus::Queued);
        assert_eq!(task.mode, WatchMode::Read);
        assert_eq!(task.context.as_deref(), Some("页面：世界书；焦点：第 3 条"));
        assert_eq!(task.attempts, 0);

        let listed = service.list().expect("列出任务");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, task.id);

        let cancelled = service.cancel(&task.id).expect("取消任务");
        assert_eq!(cancelled.status, WatchStatus::Cancelled);
        assert!(service.claim_next().expect("领取任务").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn claim_marks_running_and_recovery_requeues_it() {
        let (service, dir) = temp_service();
        let task = service
            .create("核对项目入口", WatchMode::Write, None)
            .expect("创建任务");
        assert_eq!(task.mode, WatchMode::Write);
        let (claimed, _) = service.claim_next().expect("领取").expect("应有任务");
        assert_eq!(claimed.id, task.id);
        assert_eq!(claimed.status, WatchStatus::Running);
        assert_eq!(claimed.attempts, 1);

        assert_eq!(service.recover_interrupted().expect("恢复"), 1);
        let recovered = service.get(&task.id).expect("读取任务");
        assert_eq!(recovered.status, WatchStatus::Queued);
        assert_eq!(recovered.attempts, 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn empty_or_too_long_goal_is_rejected() {
        let (service, dir) = temp_service();
        assert!(matches!(
            service.create("  ", WatchMode::Read, None),
            Err(WatchError::Invalid(_))
        ));
        let too_long = "长".repeat(MAX_GOAL_CHARS + 1);
        assert!(matches!(
            service.create(&too_long, WatchMode::Write, None),
            Err(WatchError::Invalid(_))
        ));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn approval_preview_shows_file_write_diff() {
        let dir =
            std::env::temp_dir().join(format!("dimworld-watch-preview-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("note.txt"), "old line\nkeep\n").unwrap();
        let workspace = crate::agent_general::Workspace::new(dir.clone()).unwrap();
        let preview = approval_preview(
            Some(&workspace),
            "file.write",
            &json!({"path": "note.txt", "content": "new line\nkeep\n"}),
        );
        assert_eq!(preview["headline"], "覆盖写入");
        let diff = preview["diff"].as_str().unwrap_or_default();
        assert!(diff.contains("-old line"), "{diff}");
        assert!(diff.contains("+new line"), "{diff}");
        assert!(diff.contains(" keep"), "{diff}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn approval_preview_for_command_keeps_cwd_and_command() {
        let preview = approval_preview(
            None,
            "shell.run",
            &json!({"command": "cargo test --quiet", "cwd": "crates/dimworld-api"}),
        );
        assert_eq!(preview["kind"], "command");
        assert_eq!(preview["headline"], "cargo test --quiet");
        assert!(
            preview["detail"]
                .as_str()
                .unwrap_or_default()
                .contains("crates/dimworld-api")
        );
    }
}
