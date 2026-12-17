//! 群回复落盘与后台副作用。

use super::*;

/// 群聊一轮的落盘身份：说话人、悄悄话目标、本轮计时世界书。
pub(super) struct GroupTurn<'a> {
    pub(super) group_id: &'a str,
    pub(super) chat_id: &'a str,
    pub(super) speaker_id: &'a str,
    pub(super) speaker_name: &'a str,
    pub(super) private_to: Option<&'a str>,
    pub(super) timed_world_info: &'a dimworld_domain::TimedWorldInfo,
    pub(super) beat_contract: Option<super::beat::BeatContract>,
    pub(super) emotion: Option<&'a str>,
}

/// 流结束后重新读一遍群聊再追加：生成要几秒，期间可能有别的回合写进来。
pub(super) async fn commit_group_reply(
    engine: &Engine,
    turn: &GroupTurn<'_>,
    text: &str,
    reasoning: String,
) -> Result<ChatFile, String> {
    let mut chat = engine
        .store
        .load_group_chat(turn.group_id, turn.chat_id)
        .map_err(|err| err.to_string())?;
    let mut assistant = ChatMessage::assistant(turn.speaker_name, text);
    assistant.set_speaker_id(turn.speaker_id);
    if let Some(emotion) = turn.emotion {
        assistant.set_emotion(emotion);
    } else {
        assistant.set_emotion_from_text();
    }
    assistant.set_reasoning(reasoning);
    if let Some(target) = turn.private_to {
        assistant.set_visibility(true, &[target.to_string()]);
    }
    dimworld_core::story_time::stamp_next(&chat.messages, &mut assistant);
    chat.messages.push(assistant);
    if let Some(contract) = turn.beat_contract.as_ref() {
        super::beat::record_group(&mut chat, turn.speaker_id, contract, text);
    }
    let actor_profile = load_optional_actor(&engine.store, turn.speaker_id);
    let actor_goal = actor_profile
        .as_ref()
        .map(|actor| actor.goal.trim().to_string())
        .filter(|goal| !goal.is_empty());
    let mind_model = actor_profile
        .as_ref()
        .and_then(|actor| actor.model.as_deref())
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .map(str::to_string)
        .unwrap_or_else(super::ensemble::actor_model);
    super::mind::record(
        &mut chat,
        turn.speaker_id,
        turn.speaker_name,
        turn.beat_contract.as_ref(),
        actor_goal.as_deref(),
    );
    super::mind::self_edit(
        engine.model.clone(),
        &mind_model,
        &mut chat,
        turn.speaker_id,
        turn.speaker_name,
        text,
        actor_goal.as_deref(),
    )
    .await;
    // 普通群聊也做回合结算：导演没覆盖到的离场角色，把上一拍的
    // “下一步”变成已经发生的动作；回来时能看到世界动过。
    let present = super::director::present_names(&chat);
    let turn_now = super::director::current_turn(&chat);
    super::director::advance_offscreen(&mut chat, &present, turn_now);
    chat.set_timed_world_info(turn.timed_world_info);
    engine
        .store
        .save_group_chat(turn.group_id, turn.chat_id, &chat)
        .map_err(|err| err.to_string())?;
    Ok(chat)
}

/// 生成后的后台活儿：自动摘要总是尝试，自动抽取私有记忆按说话人的策略开。
pub(super) fn spawn_group_post(
    state: Arc<ApiState>,
    group_id: String,
    chat_id: String,
    speaker_id: String,
    auto_extract: bool,
    auto_scene: bool,
) {
    spawn_group_auto_memory_maintenance(state.clone(), group_id.clone(), chat_id.clone());
    if auto_scene {
        let scene_state = state.clone();
        let scene_group = group_id.clone();
        let scene_chat = chat_id.clone();
        tokio::spawn(async move {
            if let Err(error) = scene::auto_update_state(
                &scene_state,
                scene::ChatTarget::Group(scene_group.clone()),
                &scene_chat,
            )
            .await
            {
                tracing::warn!(
                    error = %error,
                    group = %scene_group,
                    chat = %scene_chat,
                    "群聊生成后自动更新场景状态失败"
                );
            }
        });
    }
    if !auto_extract {
        return;
    }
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
                "群聊生成后自动抽取私有记忆失败"
            );
        }
    });
}
