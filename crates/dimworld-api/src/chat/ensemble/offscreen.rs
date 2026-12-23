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

#[path = "offscreen_commit.rs"]
mod commit;
pub(super) use commit::*;
