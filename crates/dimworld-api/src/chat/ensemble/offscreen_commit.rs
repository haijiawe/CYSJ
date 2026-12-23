//! 离场角色回复落盘、心智任务与离场阶段执行。

use super::*;

pub(crate) async fn commit_offscreen_reply(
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
pub(crate) struct OffscreenStageOutcome {
    pub(crate) message_count: usize,
    pub(crate) spoke: usize,
    pub(crate) mind_jobs: Vec<MindJob>,
}

/// 一拍正文落盘后的“离场地点各走一步”阶段：先并发准备草稿，再按地点
/// 顺序串行落盘，收集心智复盘任务。抽成独立阶段函数，避免群聊主流程
/// 闭包继续膨胀。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_offscreen_stage(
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
        StreamEvent::SceneSideStart {
            location: locations,
        },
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

#[path = "offscreen_jobs.rs"]
mod jobs;
pub(crate) use jobs::*;

#[allow(clippy::too_many_arguments)]
pub(crate) async fn commit_actor_reply(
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
