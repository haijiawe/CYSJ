// 从 ensemble.rs 拆出的辅助实现：函数体原样搬移，只把可见性放宽给父模块。

use super::*;

/// 取当前地点的本地长期摘要，作为额外的“本地点记忆”注入。
/// 群演员提示词会主动清掉全局 `memory_summary`，所以不能靠改
/// `settings.memory_summary`；这里走 `extra_memory`，只给这个地点。
pub(super) fn local_memory_notes(chat: &ChatFile) -> Vec<String> {
    let Some(scene) = chat.scene_state() else {
        return Vec::new();
    };
    let location = scene.location.trim();
    scene
        .location_summary(location)
        .map(|summary| vec![format!("[本地点长期记忆 · {location}] {}", summary.trim())])
        .unwrap_or_default()
}

pub(super) fn offscreen_ticks_at(chat: &ChatFile, location: &str) -> usize {
    chat.messages
        .iter()
        .filter(|message| {
            message
                .extra
                .get("dimworld_offscreen")
                .and_then(Value::as_bool)
                == Some(true)
        })
        .filter(|message| {
            scene::message_location(message).is_some_and(|known| scene::same_place(known, location))
        })
        .count()
}

/// 选所有真正的“分线”：玩家不在、但还有角色停留的地点。每个地点选
/// 最久没发言的一个演员；地点按“分线少 → 人多 → 地点名”排序。
pub(super) fn choose_offscreen_targets(chat: &ChatFile, group: &Group) -> Vec<OffscreenTarget> {
    let Some(scene) = chat.scene_state() else {
        return Vec::new();
    };
    let player_location = scene.location.trim();
    if player_location.is_empty() {
        return Vec::new();
    }
    let mut locations: Vec<(String, Vec<String>)> = Vec::new();
    for actor_id in &group.members {
        if group.is_member_disabled(actor_id) {
            continue;
        }
        let location = scene.actor_location(actor_id).trim();
        if location.is_empty() || scene::same_place(location, player_location) {
            continue;
        }
        if let Some((_known, ids)) = locations
            .iter_mut()
            .find(|(known, _)| scene::same_place(known, location))
        {
            ids.push(actor_id.clone());
        } else {
            locations.push((location.to_string(), vec![actor_id.clone()]));
        }
    }
    locations.sort_by(|(left, left_ids), (right, right_ids)| {
        offscreen_ticks_at(chat, left)
            .cmp(&offscreen_ticks_at(chat, right))
            .then(right_ids.len().cmp(&left_ids.len()))
            .then(left.cmp(right))
    });
    locations
        .into_iter()
        .filter_map(|(location, actor_ids)| {
            let actor_id = actor_ids.into_iter().min_by_key(|id| {
                let last = chat
                    .messages
                    .iter()
                    .rposition(|message| message.speaker_id() == Some(id.as_str()))
                    .unwrap_or(0);
                (last, id.clone())
            })?;
            Some(OffscreenTarget {
                location,
                actor_id,
                actor_name: String::new(),
            })
        })
        .collect()
}

/// 兼容单条分线选择：返回排序最靠前的一条。
#[cfg(test)]
pub(super) fn choose_offscreen_target(chat: &ChatFile, group: &Group) -> Option<OffscreenTarget> {
    choose_offscreen_targets(chat, group).into_iter().next()
}

/// 玩家这一拍结束后，让另一地点自己走一拍。它不是给玩家看的旁白，
/// 而是一条带 `dimworld_offscreen` 标记的真实消息：只有那个地点的人
/// 之后会把它读进上下文，玩家切回去时才会看到。
///
/// 这里只生成草稿，不落盘。多个离场地点会并发调用本函数，再由主流程
/// 按地点顺序串行 commit，避免同一 chat 文件被并发覆盖。
pub(super) async fn prepare_offscreen_tick(
    state: &Arc<ApiState>,
    group: &Group,
    group_id: &str,
    chat_id: &str,
    rules: &[RegexRule],
    tx: &SseSender,
    target: OffscreenTarget,
) -> Option<PreparedOffscreen> {
    let chat = state.engine.store.load_group_chat(group_id, chat_id).ok()?;
    let card = load_optional_character(&state.engine.store, &target.actor_id)?;
    let mut target = target;
    target.actor_name = card.name.clone();
    // 角色卡的“场景”写的是主场景（例如齿轮室、怀表、死者），分线角色
    // 不能把它当成自己此刻所在地，否则人已经在塔顶，嘴里还在讲齿轮室
    // 的怀表。场景卡只保留人格/描述，场景替换为本地最小状态。
    let mut local_card = card.clone();
    local_card.scenario = format!(
        "你现在在{}。玩家不在这个地点；只按这个地点已经发生的事行动。",
        target.location
    );
    let mut local_chat = chat_for_listener(&chat, &target.actor_id);
    scene::localize_scene_for_actor(&mut local_chat, &target.actor_id);
    let local_memory = local_memory_notes(&local_chat);
    let local_present =
        scene::actors_at_same_location(&chat, &group.members, &target.actor_id, &[]);
    let companion_names: Vec<String> = local_present
        .iter()
        .filter(|id| id.as_str() != target.actor_id)
        .filter_map(|id| {
            state
                .engine
                .store
                .load_character(id)
                .ok()
                .map(|card| card.name)
        })
        .collect();
    let absent_names: Vec<String> = group
        .members
        .iter()
        .filter(|id| id.as_str() != target.actor_id && !local_present.contains(id))
        .filter_map(|id| {
            state
                .engine
                .store
                .load_character(id)
                .ok()
                .map(|card| card.name)
        })
        .collect();
    let company_note = if companion_names.is_empty() {
        "此刻你身边没有其他角色。".to_string()
    } else {
        format!("此刻你身边只有：{}。", companion_names.join("、"))
    };
    let absent_note = if absent_names.is_empty() {
        String::new()
    } else {
        format!(
            "不在你这里的有：{}。他们听不见你，你也听不见他们。",
            absent_names.join("、")
        )
    };
    let mut actor_group = group.clone();
    actor_group.scene_name = Some(target.location.clone());
    actor_group.scenario = Some(format!(
        "地点：{}。玩家不在这个地点。这里只有本地点的人；只写这个地点此刻发生的事。",
        target.location
    ));
    let mut note = format!(
        "[分线场景] 你现在在「{}」。玩家不在这个地点，你看不到玩家那边发生的任何事；也不要提到玩家当前所在地。玩家不在场时，不能对玩家说话、不能问“你上来做什么”“你在哪”这类问题；这一拍禁止出现“你/您/玩家”这类称呼，也不要把任何人写成在等玩家回应。{company_note}{absent_note}名单外的人都不在这个地点，不能对他们说话、不能叫他们的名字，也不能假设他们听得见你；可以回忆过去，但不能把过去的人写成现在的对话。只能对同地点的人或物说话，或写自己的动作/独白。按你自己的目标和这个地点已经发生的事，主动做一件此地看得见的小事：可以说一句短话，或写一个具体动作。必须开口，不能 pass。只写你本人，不替别人行动，不写旁白。",
        target.location
    );
    if let Some(goal) = super::generate::actor_goal_note(state, &target.actor_id) {
        note = format!("{note}\n\n{goal}");
    }
    // 分线只共享地点与已发生的事；时间已从叙事面移除，不再向分线播报时钟。
    if let Some(scene) = chat.scene_state() {
        let location = scene.location.trim();
        if !location.is_empty() {
            note = format!(
                "{note}\n\n[地点] 现在在{location}。别的线不在这个地点时，不要写你看得见他们。"
            );
        }
    }
    if let Some(offscreen) = director::offscreen_for(&chat, &card.name) {
        note = format!("{note}\n\n{offscreen}");
    }
    if let Some(mind) =
        super::mind::actor_note(&local_chat, &target.actor_id, &card.name, None, None)
    {
        note = format!("{note}\n\n{mind}");
    }
    let note = actor_voice_note(&note, &local_chat, &target.actor_id, false, false);
    let build = state
        .engine
        .build_group_context_with_memory(GroupContextInput {
            group: &actor_group,
            speaker_id: &target.actor_id,
            chat: &local_chat,
            user_input: "",
            author_note: Some(&note),
            continue_mode: true,
            generation_type: "continue",
            extra_memory: &local_memory,
            vectorized_world_info: &[],
            memory: None,
            present_ids: Some(&local_present),
        })
        .ok()?;
    let actor_profile = load_optional_actor(&state.engine.store, &target.actor_id);
    let selected_model = actor_profile
        .as_ref()
        .and_then(|actor| actor.model.clone())
        .map(|model| model.trim().to_string())
        .filter(|model| !model.is_empty())
        .unwrap_or_else(actor_model);
    let selected_effort = actor_profile
        .as_ref()
        .and_then(|actor| actor.reasoning_effort.clone())
        .map(|effort| effort.trim().to_string())
        .filter(|effort| !effort.is_empty());
    let mut request = state.engine.chat_request_for(&build);
    request.max_tokens = Some(500);
    request.model = selected_model;
    if let Some(effort) = selected_effort {
        request.reasoning_effort = Some(effort);
    }
    let plan = SceneActorPlan {
        id: target.actor_id.clone(),
        name: card.name.clone(),
        card: local_card,
        request,
        timed_world_info: build.plan.timed_world_info.clone(),
        variables: build.chat.variables(),
        user_name: build.settings.user_name.clone(),
        prompt_tokens: build.plan.stats.total_tokens,
        order: 0,
        priority: 0,
        reaction_only: false,
        reaction_required: false,
        progress: None,
        beat_contract: None,
    };
    let estimate = plan.prompt_tokens as u64 + 500;
    let quota = reserve_token_quota_for(state, estimate).await.ok()?;
    let outcome = run_actor_plan(
        &state.engine,
        state.engine.model.clone(),
        rules,
        &group
            .members
            .iter()
            .filter_map(|id| {
                state
                    .engine
                    .store
                    .load_character(id)
                    .ok()
                    .map(|card| card.name)
            })
            .collect::<Vec<_>>(),
        chat_id,
        plan,
        None,
        None,
        tx,
    )
    .await;
    quota.settle().await;
    let ActorOutcome::Draft(draft) = outcome else {
        return None;
    };
    let text = draft.text.trim().to_string();
    if text.is_empty() {
        return None;
    }
    Some(PreparedOffscreen {
        actor_id: target.actor_id,
        actor_name: target.actor_name,
        text,
        reasoning: draft.reasoning,
        timed_world_info: draft.timed_world_info,
        reply_to: draft.reply_to,
        turn_type: draft.turn_type,
        present_ids: local_present,
    })
}

pub(super) fn mind_job_for_reply(
    state: &ApiState,
    actor_id: &str,
    actor_name: &str,
    text: &str,
) -> MindJob {
    let actor = load_optional_actor(&state.engine.store, actor_id);
    let model = actor
        .as_ref()
        .and_then(|actor| actor.model.as_deref())
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .map(str::to_string)
        .unwrap_or_else(actor_model);
    let goal = actor
        .as_ref()
        .map(|actor| actor.goal.trim().to_string())
        .filter(|goal| !goal.is_empty());
    MindJob {
        actor_id: actor_id.to_string(),
        actor_name: actor_name.to_string(),
        text: text.to_string(),
        model,
        goal,
    }
}

pub(super) fn offscreen_mind_job(state: &ApiState, prepared: &PreparedOffscreen) -> MindJob {
    mind_job_for_reply(
        state,
        &prepared.actor_id,
        &prepared.actor_name,
        &prepared.text,
    )
}

/// 分线落盘只允许串行：每个地点拿自己的草稿重新读盘、追加一条消息、
/// 再保存。这样两个地点同一拍生成时不会互相覆盖 chat 文件。
pub(super) async fn commit_offscreen_reply(
    state: &Arc<ApiState>,
    group_id: &str,
    chat_id: &str,
    prepared: PreparedOffscreen,
) -> Option<ChatFile> {
    let PreparedOffscreen {
        actor_id,
        actor_name,
        text,
        reasoning,
        timed_world_info,
        reply_to,
        turn_type,
        present_ids,
    } = prepared;
    commit_actor_reply(
        &state.engine,
        group_id,
        chat_id,
        &actor_id,
        &actor_name,
        None,
        &timed_world_info,
        &text,
        None,
        reasoning,
        reply_to,
        None,
        None,
        turn_type,
        None,
        &present_ids,
        None,
        true,
        true,
    )
    .await
    .ok()
}

/// 分线阶段的结果，交回主流程继续做 quota 结算 / Done 事件。
pub(super) struct OffscreenStageOutcome {
    pub(super) message_count: usize,
    pub(super) spoke: usize,
    pub(super) mind_jobs: Vec<MindJob>,
}

/// 一拍正文落盘后的“离场地点各走一步”阶段：先并发准备草稿，再按地点
/// 顺序串行落盘，收集心智复盘任务。抽成独立阶段函数，避免群聊主流程
/// 闭包继续膨胀。
pub(super) async fn run_offscreen_stage(
    state: &Arc<ApiState>,
    group: &Group,
    group_id: &str,
    chat_id: &str,
    rules: &[RegexRule],
    tx: &SseSender,
    targets: Vec<OffscreenTarget>,
    mut message_count: usize,
) -> OffscreenStageOutcome {
    let mut spoke = 0usize;
    let mut mind_jobs = Vec::new();
    if targets.is_empty() {
        return OffscreenStageOutcome {
            message_count,
            spoke,
            mind_jobs,
        };
    }
    let locations = targets
        .iter()
        .map(|target| target.location.as_str())
        .collect::<Vec<_>>()
        .join(" / ");
    send_event(
        tx,
        StreamEvent::SceneSideStart { location: locations },
    )
    .await;
    let generation_started = Instant::now();
    let mut generations = Vec::with_capacity(targets.len());
    for target in &targets {
        generations.push(prepare_offscreen_tick(
            state,
            group,
            group_id,
            chat_id,
            rules,
            tx,
            target.clone(),
        ));
    }
    let prepared = join_all(generations).await;
    tracing::info!(
        count = targets.len(),
        elapsed_ms = generation_started.elapsed().as_millis() as u64,
        "分线：并发生成完成"
    );
    for (target, prepared) in targets.into_iter().zip(prepared) {
        let location = target.location.clone();
        let actor_id = target.actor_id.clone();
        let Some(prepared) = prepared else {
            tracing::warn!(
                location = location.as_str(),
                actor = actor_id.as_str(),
                "分线：未生成"
            );
            continue;
        };
        let mind_job = offscreen_mind_job(state, &prepared);
        let commit_started = Instant::now();
        if let Some(chat) = commit_offscreen_reply(state, group_id, chat_id, prepared).await {
            message_count = chat.messages.len();
            spoke += 1;
            mind_jobs.push(mind_job);
            tracing::info!(
                location = location.as_str(),
                actor = actor_id.as_str(),
                elapsed_ms = commit_started.elapsed().as_millis() as u64,
                "分线：已落盘"
            );
        } else {
            tracing::warn!(
                location = location.as_str(),
                actor = actor_id.as_str(),
                "分线：落盘失败"
            );
        }
    }
    OffscreenStageOutcome {
        message_count,
        spoke,
        mind_jobs,
    }
}

/// 把心智复盘放到响应之后跑。模型调用阶段不占会话锁，避免用户
/// 紧接着发下一拍时被“正在生成”挡住；只有最后合并落盘的一小段
/// 才抢锁，抢不到就放弃，旧卡保留。
pub(super) fn spawn_offscreen_mind_jobs(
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
pub(super) async fn run_offscreen_mind_jobs(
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

pub(super) fn spawn_scene_memory(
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

#[allow(clippy::too_many_arguments)]
pub(super) async fn commit_actor_reply(
    engine: &Engine,
    group_id: &str,
    chat_id: &str,
    speaker_id: &str,
    speaker_name: &str,
    private_to: Option<&str>,
    timed_world_info: &TimedWorldInfo,
    text: &str,
    beat_contract: Option<&super::beat::BeatContract>,
    reasoning: String,
    reply_to: Option<String>,
    aside_to: Option<&str>,
    earshot: Option<&[String]>,
    turn_type: TurnType,
    thread_id: Option<&str>,
    present_ids: &[String],
    move_to: Option<&str>,
    offscreen: bool,
    defer_mind: bool,
) -> Result<ChatFile, String> {
    let mut chat = engine
        .store
        .load_group_chat(group_id, chat_id)
        .map_err(|err| err.to_string())?;
    let scene_before = chat.scene_state().unwrap_or_default();
    let actor_location = scene_before.actor_location(speaker_id).trim().to_string();
    let message_location = move_to
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(actor_location.as_str())
        .to_string();
    let actor_profile = load_optional_actor(&engine.store, speaker_id);
    let display_name = actor_profile
        .as_ref()
        .map(|actor| actor.display_name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| speaker_name.to_string());
    let actor_goal = actor_profile
        .as_ref()
        .map(|actor| actor.goal.trim().to_string())
        .filter(|goal| !goal.is_empty());
    // 复盘也走这个角色自己的模型，不再借全局默认。
    let mind_model = actor_profile
        .as_ref()
        .and_then(|actor| actor.model.as_deref())
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .map(str::to_string)
        .unwrap_or_else(super::ensemble::actor_model);
    let mut assistant = ChatMessage::assistant(display_name.clone(), text);
    assistant.set_speaker_id(speaker_id);
    assistant.set_emotion_from_text();
    if !reasoning.trim().is_empty() {
        // 推理文本走 target = reasoning 的正则与角色卡 placement 6 脚本。
        let rules = engine.store.load_regex_rules().unwrap_or_default();
        let card = engine.store.load_character(speaker_id).unwrap_or_default();
        assistant.set_reasoning(crate::generate::finalize_reasoning(
            &rules, &card, &reasoning,
        ));
    }
    if let Some(target) = private_to {
        assistant.set_visibility(true, &[target.to_string()]);
    }
    set_message_reply_to(&mut assistant, reply_to.as_deref());
    set_message_earshot(&mut assistant, aside_to, earshot);
    set_message_turn_type(&mut assistant, turn_type);
    set_message_thread(&mut assistant, thread_id);
    if offscreen {
        if !assistant.extra.is_object() {
            assistant.extra = json!({});
        }
        if let Some(object) = assistant.extra.as_object_mut() {
            object.insert("dimworld_offscreen".into(), Value::Bool(true));
        }
    }
    if let Some(destination) = move_to.map(str::trim).filter(|value| !value.is_empty()) {
        scene::move_actor(&mut chat, speaker_id, destination);
    }
    let local_present_ids = engine
        .store
        .load_group(group_id)
        .map(|group| scene::actors_at_same_location(&chat, &group.members, speaker_id, present_ids))
        .unwrap_or_else(|_| present_ids.to_vec());
    set_message_present(&mut assistant, &local_present_ids);
    if let Some(destination) = move_to.map(str::trim).filter(|value| !value.is_empty()) {
        scene::set_message_location_with_also(
            &mut assistant,
            destination,
            std::slice::from_ref(&actor_location),
        );
    } else {
        scene::set_message_location(&mut assistant, &message_location);
    }
    dimworld_core::story_time::stamp_next(&chat.messages, &mut assistant);
    chat.messages.push(assistant);
    if let Some(contract) = beat_contract {
        super::beat::record_group(&mut chat, speaker_id, contract, text);
    }
    super::mind::record(
        &mut chat,
        speaker_id,
        &display_name,
        beat_contract,
        actor_goal.as_deref(),
    );
    if !defer_mind {
        super::mind::self_edit(
            engine.model.clone(),
            &mind_model,
            &mut chat,
            speaker_id,
            &display_name,
            text,
            actor_goal.as_deref(),
            engine,
            chat_id,
        )
        .await;
    }
    chat.set_timed_world_info(timed_world_info);
    engine
        .store
        .save_group_chat(group_id, chat_id, &chat)
        .map_err(|err| err.to_string())?;
    Ok(chat)
}
