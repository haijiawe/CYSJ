//! 场外心智复盘与场景记忆后台任务。

use super::*;

/// 把心智复盘放到响应之后跑。模型调用阶段不占会话锁，避免用户
/// 紧接着发下一拍时被“正在生成”挡住；只有最后合并落盘的一小段
/// 才抢锁，抢不到就放弃，旧卡保留。
pub(crate) fn spawn_offscreen_mind_jobs(
    state: &Arc<ApiState>,
    group_id: &str,
    chat_id: &str,
    jobs: Vec<MindJob>,
) {
    if jobs.is_empty() {
        return;
    }
    let state = state.clone();
    let group_id = group_id.to_owned();
    let chat_id = chat_id.to_owned();
    tokio::spawn(async move {
        run_offscreen_mind_jobs(&state, &group_id, &chat_id, jobs).await;
    });
}

/// 分线台词已经按地点顺序落盘；心智复盘只读生成时那份 chat，可以多个
/// 角色同时跑。模型阶段不占锁；全部算完后重新抢锁、重新读最新 chat，
/// 再合并写一次。这样既不会阻塞下一拍，也不会用旧快照覆盖新消息。
pub(crate) async fn run_offscreen_mind_jobs(
    state: &Arc<ApiState>,
    group_id: &str,
    chat_id: &str,
    jobs: Vec<MindJob>,
) {
    if jobs.is_empty() {
        return;
    }
    let started = Instant::now();
    let Some(base) = state.engine.store.load_group_chat(group_id, chat_id).ok() else {
        tracing::warn!("分线：心智复盘读取最终 chat 失败");
        return;
    };
    let model = state.engine.model.clone();
    let job_state = state.clone();
    let futures = jobs.into_iter().map(|job| {
        let model = model.clone();
        let chat = base.clone();
        let state = job_state.clone();
        async move {
            let card = tokio::time::timeout(
                MIND_JOB_BUDGET,
                super::mind::self_edit_card(
                    model,
                    &job.model,
                    &chat,
                    &job.actor_id,
                    &job.actor_name,
                    &job.text,
                    job.goal.as_deref(),
                    &state.engine,
                    chat_id,
                ),
            )
            .await
            .ok()
            .flatten();
            (job, card)
        }
    });
    let results = join_all(futures).await;

    let lease_group = group_id.to_owned();
    let lease_chat = chat_id.to_owned();
    let lease = state
        .blocking(move |state| {
            state
                .engine
                .store
                .try_lock_generation("group", &lease_group, &lease_chat)
                .map_err(ApiError::from_store)
        })
        .await;
    let Ok(Some(_lease)) = lease else {
        tracing::info!("分线：下一拍已开始，跳过后置心智落盘");
        return;
    };
    let Some(mut latest) = state.engine.store.load_group_chat(group_id, chat_id).ok() else {
        tracing::warn!("分线：心智复盘读取最新 chat 失败");
        return;
    };
    let mut updated = 0usize;
    for (job, card) in results {
        if let Some(card) = card {
            super::mind::put_card(&mut latest, &job.actor_id, card);
            updated += 1;
        }
    }
    if updated > 0
        && let Err(err) = state
            .engine
            .store
            .save_group_chat(group_id, chat_id, &latest)
    {
        tracing::warn!(error = %err, "分线：心智卡合并落盘失败");
    }
    tracing::info!(
        count = updated,
        elapsed_ms = started.elapsed().as_millis() as u64,
        "分线：心智并发完成"
    );
}

pub(crate) fn spawn_scene_memory(
    state: &Arc<ApiState>,
    group_id: &str,
    chat_id: &str,
    speaker_ids: Vec<String>,
    private_scene: bool,
) {
    if private_scene || speaker_ids.is_empty() {
        return;
    }
    // 群自动摘要总是尝试；私有事实只给开了 auto_extract 的演员写。
    spawn_group_auto_memory_maintenance(state.clone(), group_id.to_owned(), chat_id.to_owned());
    let auto_scene = speaker_ids.iter().any(|speaker_id| {
        state
            .engine
            .store
            .load_actor(speaker_id)
            .map(|actor| actor.memory_policy.auto_scene)
            .unwrap_or(false)
    });
    if auto_scene {
        let state = state.clone();
        let group_id = group_id.to_owned();
        let chat_id = chat_id.to_owned();
        tokio::spawn(async move {
            if let Err(error) = scene::auto_update_state(
                &state,
                scene::ChatTarget::Group(group_id.clone()),
                &chat_id,
            )
            .await
            {
                tracing::warn!(
                    error = %error,
                    group = %group_id,
                    chat = %chat_id,
                    "自由接话：自动更新场景状态失败"
                );
            }
        });
    }
    for speaker_id in speaker_ids {
        let auto_extract = state
            .engine
            .store
            .load_actor(&speaker_id)
            .map(|actor| actor.memory_policy.auto_extract)
            .unwrap_or(false);
        if !auto_extract {
            continue;
        }
        let state = state.clone();
        let group_id = group_id.to_owned();
        let chat_id = chat_id.to_owned();
        tokio::spawn(async move {
            let result = extract_group_memory(
                State(state),
                Path((group_id.clone(), chat_id.clone())),
                Json(ExtractMemoryRequest {
                    limit: Some(40),
                    member_id: Some(speaker_id.clone()),
                    scope_type: None,
                }),
            )
            .await;
            if let Err(err) = result {
                tracing::warn!(
                    error = %err.message,
                    group = %group_id,
                    chat = %chat_id,
                    speaker = %speaker_id,
                    "自由接话：自动抽取私有记忆失败"
                );
            }
        });
    }
}
