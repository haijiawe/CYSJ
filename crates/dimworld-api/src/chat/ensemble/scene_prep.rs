// 从 ensemble.rs 拆出的「拍前准备」：会话锁之外的全部只读/首次落盘工作——
// 读群与聊天、视角闸门、演员计划、配额预扣、用户消息落盘。
//
// 原来的 700 行直线代码原样搬进来，只把结尾仍在用的值装进 ScenePrep，
// 由调用方解构回同名局部变量，后续流水线一行都不用改。

use super::*;

pub(crate) struct ScenePrep {
    pub(crate) group: Group,
    pub(crate) perspective: ScenePerspective,
    pub(crate) narrator_requested: bool,
    pub(crate) narrator_group: Group,
    pub(crate) narrator_scene_key: String,
    pub(crate) rules: Vec<RegexRule>,
    pub(crate) user_input: String,
    pub(crate) private_to: Option<String>,
    pub(crate) present_ids: Vec<String>,
    pub(crate) max_messages: usize,
    pub(crate) actor_names: Vec<String>,
    pub(crate) present_ids_by_name: Vec<(String, String)>,
    pub(crate) present_names: Vec<String>,
    pub(crate) turn_index: usize,
    pub(crate) ledger_narrator_text: String,
    pub(crate) multi_mode: bool,
    pub(crate) short_reaction: bool,
    pub(crate) baton_id: String,
    pub(crate) baton_name: String,
    pub(crate) focus_ids: Vec<String>,
    pub(crate) plans: Vec<SceneActorPlan>,
    pub(crate) quota: QuotaReservation,
    pub(crate) addressed_names: Vec<String>,
    pub(crate) cast_json: Vec<SceneCastMember>,
    pub(crate) user_name_for_task: String,
    pub(crate) stage_aside: Option<StageAside>,
    pub(crate) saved: ChatFile,
    pub(crate) user_location: String,
    pub(crate) user_message_index: usize,
    pub(crate) message_count: usize,
}

/// 群场景与单轮群聊共用同一把会话锁：/generate 与 /scene 不能同时改同一个群 chat。
pub(crate) async fn acquire_generation_lease(
    state: &Arc<ApiState>,
    group_id: &str,
    chat_id: &str,
) -> Result<dimworld_store::ChatGenerationLease, ApiError> {
    // 群场景和单轮群聊共用同一把会话锁：`/generate` 与 `/scene`
    // 不能同时改同一个群 chat 的 header 和消息。
    let lease_group = group_id.to_string();
    let lease_chat = chat_id.to_string();
    state
        .blocking(move |state| {
            state
                .engine
                .store
                .try_lock_generation("group", &lease_group, &lease_chat)
                .map_err(ApiError::from_store)
        })
        .await?
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                "这个群聊正在生成，请等当前回复完成后再试",
            )
        })
}

pub(crate) async fn prepare_scene(
    state: Arc<ApiState>,
    group_id: &str,
    chat_id: &str,
    request: &GroupSceneRequest,
) -> Result<ScenePrep, ApiError> {
    require_extension(&state, "groups")?;
    let raw_input = request.user_input.trim();
    if raw_input.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "用户输入不能为空"));
    }
    enforce_token_quota(&state).await?;

    let group = state
        .engine
        .store
        .load_group(group_id)
        .map_err(ApiError::from_store)?;
    let mut chat = state
        .engine
        .store
        .load_group_chat(group_id, chat_id)
        .map_err(ApiError::from_store)?;
    backfill_group_speakers(&state, &group, &mut chat);
    // 视角是会话级配置：前端显式传了就先落 header，旁白和演员共用同一套。
    // 实时场景拒绝全知；旧 header 里的全知自动降为第三人称有限。
    let requested_perspective = request.perspective;
    let stored_perspective = perspective_from_header(&chat);
    let perspective = resolve_live_perspective(requested_perspective, stored_perspective)
        .map_err(|message| ApiError::new(StatusCode::BAD_REQUEST, message))?;
    if perspective != stored_perspective {
        set_perspective_in_header(&mut chat, perspective);
        state
            .engine
            .store
            .save_group_chat(group_id, chat_id, &chat)
            .map_err(ApiError::from_store)?;
    }
    // 旁白和演员并发生成：旁白只写镜头，不该让这一拍先等它三五秒。
    // 这里先留一份拍前快照，等 SSE 发完 scene_start 后再让旁白任务
    // 把正文补成 scene_narration；落盘在演员结束后统一做。
    let narrator_requested = request.narrate_before;
    let narrator_group = group.clone();
    let narrator_scene_key = group
        .scene_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(group.name.trim())
        .to_string();
    let rules = state
        .engine
        .store
        .load_regex_rules()
        .map_err(ApiError::from_store)?;
    let user_input = apply_regex_rules(&rules, raw_input, RegexTarget::UserInput);
    // 群聊也按玩家明确的移动推进场景；单聊和群聊共用同一套地点规则。
    // 玩家离开旧地点时，先把还没单独定位的成员钉在旧地点；谁在本拍
    // 回复里声明 move_to，谁才跟过去，这样才可能出现“艾达留齿轮室、
    // 霍恩跟去塔顶”的分头行动。
    let previous_scene = chat
        .scene_state()
        .map(|state| state.location.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| {
            group
                .scene_name
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToOwned::to_owned)
        })
        .unwrap_or_default();
    let mut scene_shift = scene::apply_user_scene_cue_shift(&mut chat, &user_input);
    if let Some(shift) = scene_shift.as_mut()
        && shift.from.trim().is_empty()
    {
        shift.from = previous_scene.clone();
    }
    if let Some(shift) = &scene_shift {
        scene::pin_actors_to_location(&mut chat, &group.members, &shift.from);
        // 换场推进了故事时钟：到点的世界节拍当场落地，演员这一拍就能看见。
        director::drain_due_beats(&mut chat);
    }
    // 玩家自己不移动、只派遣别人时 `scene_shift` 是 None；这时仍然要
    // 执行跟随/留守调度，否则“让霍恩去塔顶，我留在齿轮室”会被漏掉。
    let actors: Vec<(String, String)> = group
        .members
        .iter()
        .filter_map(|id| {
            state
                .engine
                .store
                .load_character(id)
                .ok()
                .map(|card| (id.clone(), card.name))
        })
        .collect();
    // 新会话第一次生成时 header 里还没有 scene_state；如果这时玩家一开口
    // 就“霍恩去塔顶、艾达去回廊”，apply_follow_cue 会因为拿不到场景直接
    // 放弃，导致第一拍的派遣全部丢失。先用群场景名补一个最小场景。
    if chat.scene_state().is_none() && !previous_scene.is_empty() {
        let scene = dimworld_domain::SceneState {
            location: previous_scene.clone(),
            ..Default::default()
        };
        chat.set_scene_state(&scene);
    }
    scene::apply_follow_cue(&mut chat, &user_input, &actors);

    let private_to = request
        .private_to
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(ToOwned::to_owned);
    if let Some(target) = private_to.as_deref() {
        if !group.contains_member(target) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "悄悄话对象不在这个群聊里",
            ));
        }
        if group.is_member_disabled(target) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "悄悄话对象已被静音，请先取消静音",
            ));
        }
    }

    // 上一轮导演的舞台注在下一轮开场时交给演员；取走后 header 会变，
    // 后面保存用户消息时一起落盘。
    let pending_note = director::take_pending_note(&mut chat);
    // 主拍只允许玩家当前地点的人接话。刚离开的旧地点不再塞进主上下文：
    // 那里的人走离场分线，由 `generate_offscreen_tick` 单独推进。否则玩家
    // 已经站在齿轮室，锅炉房的人还会在主镜头里回答，两个地点就串线了。
    let allowed_locations: Vec<String> = {
        let mut locations = Vec::new();
        if let Some(state) = chat.scene_state()
            && !state.location.trim().is_empty()
        {
            locations.push(state.location.trim().to_string());
        }
        locations
    };
    let scene_cast = resolve_scene_cast(
        &state,
        &group,
        &chat,
        &request.speaker_ids,
        private_to.as_deref(),
        &allowed_locations,
    )?;
    let cast = scene_cast.cast;
    let present_ids = scene_cast.present;
    // `/scene` 永远按“每个演员一份自己的卡”走，不继承群的 append 设置；
    // 否则 23 个 append 开局在这个端点上又会把三张卡合并进一个人。
    let mut scene_group = group.clone();
    scene_group.generation_mode = GroupGenerationMode::Swap;
    let last_speaker = last_public_speaker(&chat);
    let max_messages = request
        .max_messages
        .unwrap_or(DEFAULT_MAX_MESSAGES)
        .clamp(1, MAX_MESSAGES);
    // 群聊不是圆桌轮流表态。先判断玩家在跟谁说话，再决定谁拿第一拍；
    // 只有被点名/被指代的人必须回，其他人默认让话。
    let mut cast_cards = Vec::with_capacity(cast.len());
    for id in &cast {
        let card = state
            .engine
            .store
            .load_character(id)
            .map_err(ApiError::from_store)?;
        cast_cards.push((id.clone(), card));
    }
    let actor_names: Vec<String> = cast_cards
        .iter()
        .map(|(_, card)| card.name.clone())
        .collect();
    let actor_ids_by_name: Vec<(String, String)> = cast_cards
        .iter()
        .map(|(id, card)| (card.name.clone(), id.clone()))
        .collect();
    // 低声话的听众不一定在 cast 里（例如只让旁边沉默的第三人听见），
    // 所以听觉范围要用“在场所有人”的名字表，而不只是本轮可能开口的人。
    let mut present_ids_by_name = actor_ids_by_name.clone();
    for id in &present_ids {
        if present_ids_by_name
            .iter()
            .any(|(_, known_id)| known_id == id)
        {
            continue;
        }
        if let Ok(card) = state.engine.store.load_character(id) {
            present_ids_by_name.push((card.name, id.clone()));
        }
    }
    let present_names: Vec<String> = present_ids_by_name
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    // 这一拍的剧情锚点账本：先审计上一拍，再把玩家这一句里明确的未结问题
    // 登记进来。账本会跟聊天 header 一起保存，演员和旁白共用。
    let turn_index = chat
        .messages
        .iter()
        .filter(|message| message.is_user)
        .count()
        + 1;
    let ledger = super::continuity::SceneLedger::prepare(
        &group,
        &chat,
        &cast_cards,
        &present_names,
        &user_input,
        turn_index,
        private_to.is_some(),
    );
    let narrator_location = chat
        .scene_state()
        .map(|state| state.location.trim().to_string())
        .unwrap_or_default();
    let narrator_is_split = chat
        .scene_state()
        .map(|state| {
            state
                .actor_locations
                .values()
                .any(|location| !dimworld_domain::same_place(location, &state.location))
        })
        .unwrap_or(false);
    let mut ledger_narrator_text = ledger.render_for_narrator();
    if narrator_is_split && !narrator_location.is_empty() {
        ledger_narrator_text.push_str(&format!(
            "\n[分地点·硬约束] 玩家当前在「{}」。其他角色各自在别的地点，你看不到他们做了什么。旁白只能写玩家所在地点的可见、可听事实；不得写其他地点的动作、道具、对话或结果，也不得写“与此同时/另一边”。远处只能写玩家能听到的模糊声响。",
            narrator_location
        ));
    }
    let ledger_blocking = private_to.is_none() && ledger.has_blocking_issue(turn_index);
    ledger.apply_to_chat(&mut chat);
    let last_actor_name = last_speaker.as_ref().and_then(|id| {
        cast_cards
            .iter()
            .find(|(speaker_id, _)| speaker_id == id)
            .map(|(_, card)| card.name.clone())
    });
    let addressees =
        resolve_scene_addressees(&user_input, &actor_names, last_actor_name.as_deref());
    // “多人接话”是允许，不是强制。单个被点名/被“你”指代时，
    // 即使前端或调试参数传了 force_multi，也只让这个人先回。
    let multi_mode = addressees.group
        || addressees.names.len() > 1
        || (request.force_multi && addressees.names.is_empty());
    let must_reply = addressees.expects_reply || ledger_blocking;
    let short_reaction =
        addressees.names.is_empty() && !addressees.group && is_short_reaction(&user_input);
    // 这一拍之前每个人已经多久没开口：久未发言的人在焦点簇和接话位里加权，
    // 避免十轮下来只有两三个人轮流说话。
    let silence = silence_turns_by_speaker(&chat, &cast);
    // 导演调度的额外信号：最近 2–3 个发言人的递减冷却、角色对被讨论者的
    // 认知（亲近/敌意都会更想接话）、beat 欲望/长期目标与玩家话题的重合。
    let recent_speakers = recent_public_speakers(&chat, &cast, 3);
    let target_ids: Vec<String> = addressees
        .names
        .iter()
        .filter_map(|name| {
            actor_ids_by_name
                .iter()
                .find(|(known_name, _)| known_name == name)
                .map(|(_, id)| id.clone())
        })
        .collect();
    let mut wants: HashMap<String, String> = HashMap::new();
    for (id, _) in &cast_cards {
        let mut parts: Vec<String> = Vec::new();
        if let Some(contract) = super::beat::group_latest(&chat, id)
            && !contract.want.trim().is_empty()
        {
            parts.push(contract.want.trim().to_string());
        }
        if let Some(actor) = load_optional_actor(&state.engine.store, id)
            && !actor.goal.trim().is_empty()
        {
            parts.push(actor.goal.trim().to_string());
        }
        if !parts.is_empty() {
            wants.insert(id.clone(), parts.join("；"));
        }
    }
    let director_context = DirectorContext {
        recent_speakers,
        beliefs: chat.actor_beliefs(),
        wants,
        target_ids,
    };
    let fallback_baton = cast_cards
        .iter()
        .enumerate()
        .max_by_key(|(order, (id, card))| {
            actor_priority_breakdown(
                &group,
                &user_input,
                id,
                &card.name,
                *order,
                last_speaker.as_deref(),
                silence.get(id).copied().unwrap_or(99),
                Some(&director_context),
            )
            .total
        })
        .map(|(_, (id, card))| (id.clone(), card.name.clone()))
        .unwrap_or_else(|| (cast[0].clone(), cast[0].clone()));
    let (baton_id, baton_name) = addressees
        .names
        .first()
        .and_then(|name| {
            cast_cards
                .iter()
                .find(|(_, card)| &card.name == name)
                .map(|(id, card)| (id.clone(), card.name.clone()))
        })
        .unwrap_or(fallback_baton);
    let note = super::generate::append_author_note(
        Some(&ensemble_author_note(
            pending_note.as_deref(),
            private_to.is_some(),
            multi_mode,
            perspective,
        )),
        request.author_note.as_deref(),
    )
    .unwrap_or_default();
    // 十余人不能每轮把全场都塞进模型：只选一个焦点簇。被点名的人全部保留，
    // 再留主接话人、上一句说话人和会话里已经稳定的焦点。
    let saved_focus = focus_from_header(&chat);
    let focus_limit = scene_focus_limit(cast_cards.len())
        .max(addressees.names.len() + usize::from(!addressees.names.is_empty()))
        .max(1);
    let focus_ids = select_scene_focus(
        &cast_cards,
        &addressees.names,
        &baton_id,
        last_speaker.as_deref(),
        &saved_focus,
        &group,
        &user_input,
        &silence,
        Some(&director_context),
        focus_limit,
    );

    let explicit_speakers = !request.speaker_ids.is_empty();
    // 被点名的人回答；另外挑一个最该有反应的人，要求他至少给一个
    // 短反应或动作。只要求一个人，不搞全员表态。
    let reaction_anchor_id =
        if !explicit_speakers && !addressees.names.is_empty() && !short_reaction {
            cast_cards
                .iter()
                .filter(|(id, card)| {
                    focus_ids.iter().any(|focus_id| focus_id == id)
                        && !addressees.names.iter().any(|name| name == &card.name)
                })
                .max_by_key(|(id, card)| {
                    actor_priority_breakdown(
                        &group,
                        &user_input,
                        id,
                        &card.name,
                        0,
                        last_speaker.as_deref(),
                        silence.get(id).copied().unwrap_or(99),
                        Some(&director_context),
                    )
                    .total
                })
                .map(|(id, _)| id.clone())
        } else {
            None
        };

    let mut plans = Vec::with_capacity(focus_ids.len());
    let mut planned_ids: HashSet<String> = HashSet::new();
    let mut planned_names: HashSet<String> = HashSet::new();
    // 群聊提醒由预设控制；空值沿用下面的内置地板控制文案。
    let group_nudge = state
        .engine
        .effective_preset(&chat)
        .group_nudge_prompt
        .trim()
        .to_string();
    // 群聊导演排每个角色时，要知道同场其他人这一拍想要什么，
    // 否则三个人会同时去抢同一件事。这里只给名字和一句欲望，不给别人的秘密。
    let roster_note = cast_cards
        .iter()
        .filter(|(id, _)| focus_ids.iter().any(|focus_id| focus_id == id))
        .map(|(id, card)| match super::beat::group_latest(&chat, id) {
            Some(contract) if !contract.want.trim().is_empty() => {
                format!("- {}：{}", card.name.trim(), contract.want.trim())
            }
            _ => format!("- {}：这一拍还没有明确的欲望", card.name.trim()),
        })
        .collect::<Vec<_>>()
        .join("\n");
    for (order, (speaker_id, card)) in cast_cards.into_iter().enumerate() {
        if !focus_ids.iter().any(|id| id == &speaker_id) {
            continue;
        }
        // 旧群数据里可能有重复成员卡；同一个 id 或同一个名字只能生成一个
        // 演员计划，否则会同时开两行同名气泡、落两条重复台词。
        let display_name = card.name.trim().to_string();
        if !planned_ids.insert(speaker_id.clone()) || !planned_names.insert(display_name) {
            continue;
        }
        let is_baton = speaker_id == baton_id;
        // 点名场景里，没被点到的人只允许给一个即时反应。这样既不会
        // 全员抢答，也不会把另外两个人变成完全不存在的背景板。
        let is_addressed =
            addressees.names.is_empty() || addressees.names.iter().any(|name| name == &card.name);
        let reaction_only = !explicit_speakers && !addressees.names.is_empty() && !is_addressed;
        let reaction_required =
            reaction_only && reaction_anchor_id.as_deref() == Some(speaker_id.as_str());
        let actor_input = apply_character_regex_scripts(&card, &user_input, RegexTarget::UserInput);
        let actor_note = actor_baton_note(
            &note,
            is_baton,
            &baton_name,
            multi_mode,
            must_reply,
            reaction_only,
            reaction_required,
        );
        // 每个演员只拿与自己有关的因果边、自己知道的私密事实和当前计划。
        let actor_ledger =
            ledger.render_for_actor_named(&speaker_id, &card.name, private_to.is_some());
        let actor_note = if actor_ledger.trim().is_empty() {
            actor_note
        } else {
            format!("{actor_ledger}\n\n{actor_note}")
        };
        // 导演的时钟/线索/目标要变成这一拍的压力，不能只留在导演状态里。
        // 接话位只给账本事实，不再塞整套压力，否则 60 字的即时反应会被
        // 目标、时钟、代价挤满，变成第二个主发言者。
        let actor_note = if reaction_only {
            actor_note
        } else if let Some(pressure) = director::story_pressure_note(&chat) {
            format!("{pressure}\n\n{actor_note}")
        } else {
            actor_note
        };
        let actor_note = {
            let constraints = ledger.actor_constraints(&card.name);
            if constraints.trim().is_empty() {
                actor_note
            } else {
                format!("{constraints}\n\n{actor_note}")
            }
        };
        let actor_note = if group_nudge.is_empty() {
            actor_note
        } else {
            format!("{actor_note}\n\n{group_nudge}")
        };
        // 角色自己的长期目标与暗线前情只给本人，不进入其他演员上下文。
        let actor_note = if let Some(goal) = super::generate::actor_goal_note(&state, &speaker_id) {
            format!("{actor_note}\n\n{goal}")
        } else {
            actor_note
        };
        let actor_note = if let Some(offscreen) = director::offscreen_for(&chat, &card.name) {
            format!("{actor_note}\n\n{offscreen}")
        } else {
            actor_note
        };
        // 每个演员只看自己听得见的历史；低声话不会进入旁听者的上下文。
        // 同时按地点过滤：分头行动后，别的地点的消息不进入他的提示词。
        let mut heard_chat = chat_for_listener(&chat, &speaker_id);
        scene::localize_scene_for_actor(&mut heard_chat, &speaker_id);
        let local_memory = local_memory_notes(&heard_chat);
        let actor_location = scene::actor_location(&chat, &speaker_id);
        let actor_present_ids =
            scene::actors_at_same_location(&chat, &group.members, &speaker_id, &present_ids);
        let mut actor_group = scene_group.clone();
        if !actor_location.trim().is_empty() {
            actor_group.scene_name = Some(actor_location.clone());
        }
        let actor_note = if actor_location.trim().is_empty() {
            actor_note
        } else {
            format!(
                "{actor_note}\n\n[你此刻所在地点] {actor_location}。你只知道这个地点里发生的事；别的地点的人说了什么、做了什么，你不能引用，也不能当成自己看见的。"
            )
        };
        let actor_note = actor_voice_note(
            &actor_note,
            &heard_chat,
            &speaker_id,
            is_baton,
            reaction_only,
        );
        // 群聊里每个角色也有一张自己的牌：先给他看自己前几拍的调度，
        // 再让导演为这一拍排一张新的。接话位只做短反应，不值得多跑一次规划。
        let mut actor_note = actor_note;
        if let Some(memory) = super::beat::group_actor_note(&chat, &speaker_id) {
            actor_note = format!("{actor_note}\n\n{memory}");
        }
        // 群聊也要有“心里”：秘密、怕的东西、对这个人的态度。
        // 心智卡只用已经通过的账本，不预支本拍还没发生的变化。
        let actor_goal = state
            .engine
            .store
            .load_actor(&speaker_id)
            .ok()
            .map(|actor| actor.goal.trim().to_string())
            .filter(|goal| !goal.is_empty());
        if let Some(mind) = super::mind::actor_note(
            &heard_chat,
            &speaker_id,
            &card.name,
            None,
            actor_goal.as_deref(),
        ) {
            actor_note = format!("{actor_note}\n\n{mind}");
        }
        let beat_contract =
            if state.engine.config.beat_plan && !reaction_only && !user_input.trim().is_empty() {
                super::beat::plan_group(
                    &state,
                    &card,
                    &heard_chat,
                    &user_input,
                    Some(&actor_note),
                    &speaker_id,
                    &roster_note,
                    chat_id,
                )
                .await
            } else {
                None
            };
        if let Some(contract) = beat_contract.as_ref() {
            actor_note = format!("{actor_note}\n\n{}", contract.render_actor_note());
        }
        // 旁听者只做一个即时反应，不需要拉整套长期记忆；少一次检索、
        // 少几千 token 的上下文，首字和落盘都会更快。
        let memory = if reaction_only {
            MemoryBundle::default()
        } else {
            recall_group_memory_bundle(&state, &scene_group, chat_id, &speaker_id, &actor_input)
                .await
        };
        let build = state
            .engine
            .build_group_context_with_memory(GroupContextInput {
                group: &actor_group,
                speaker_id: &speaker_id,
                chat: &heard_chat,
                user_input: &actor_input,
                author_note: Some(&actor_note),
                continue_mode: false,
                generation_type: "normal",
                extra_memory: &local_memory,
                vectorized_world_info: &[],
                memory: if reaction_only { None } else { Some(&memory) },
                present_ids: Some(&actor_present_ids),
            })
            .map_err(ApiError::from_engine)?;
        let mut chat_request = state.engine.chat_request_for(&build);
        let actor_budget = if reaction_only {
            REACTION_MAX_TOKENS
        } else {
            ACTOR_MAX_TOKENS
        };
        chat_request.max_tokens = Some(actor_budget);
        // 每个角色可以单独指定模型和思路强度；没指定才回落全局演员模型/
        // 会话预设。这里不再强制 low，也不补全局 high——思考强度交给
        // 角色自己选；未选时不发送 reasoning_effort。
        let actor_profile = load_optional_actor(&state.engine.store, &speaker_id);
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
        chat_request.model = selected_model;
        if let Some(effort) = selected_effort {
            chat_request.reasoning_effort = Some(effort);
        }
        let card_name = card.name.clone();
        plans.push(SceneActorPlan {
            id: speaker_id.clone(),
            name: card_name.clone(),
            card,
            request: chat_request,
            timed_world_info: build.plan.timed_world_info.clone(),
            variables: build.chat.variables(),
            user_name: build.settings.user_name.clone(),
            prompt_tokens: build.plan.stats.total_tokens,
            order,
            priority: actor_priority_breakdown(
                &group,
                &user_input,
                &speaker_id,
                &card_name,
                order,
                last_speaker.as_deref(),
                silence.get(&speaker_id).copied().unwrap_or(99),
                Some(&director_context),
            )
            .total,
            reaction_only,
            reaction_required,
            progress: None,
            beat_contract,
        });
    }

    // 群场景一次可能调用多个演员；按“每个演员的 prompt + 输出预算”一起预扣，
    // 避免只做一次便宜的已用量检查，三个并发模型调用一起穿透配额。
    let scene_estimate = plans
        .iter()
        .map(|plan| {
            plan.prompt_tokens as u64
                + plan
                    .request
                    .max_tokens
                    .unwrap_or(ACTOR_MAX_TOKENS)
                    .min(ACTOR_MAX_TOKENS) as u64
        })
        .sum();
    let quota = reserve_token_quota_for(&state, scene_estimate).await?;
    let addressed_names = addressees.names.clone();
    let cast_json: Vec<SceneCastMember> = plans
        .iter()
        .map(|plan| SceneCastMember {
            id: plan.id.clone(),
            name: plan.name.clone(),
        })
        .collect();
    let user_name = plans[0].user_name.clone();
    let user_name_for_task = user_name.clone();
    // 玩家明确说“只让某人听见”时，模型偶尔只把低声写进正文。
    // 这里把舞台指令抽出来，等演员落盘时作为 aside 兜底。
    let stage_aside =
        requested_aside_target(&user_input, &present_names, &user_name).and_then(|target| {
            let explicit_speaker = if request.speaker_ids.len() == 1 {
                actor_ids_by_name
                    .iter()
                    .find(|(_, id)| id == &request.speaker_ids[0])
                    .map(|(name, _)| name.clone())
            } else {
                None
            };
            let speaker = explicit_speaker
                .or_else(|| {
                    first_mentioned(&user_input, &actor_names).filter(|name| name != &target)
                })
                .unwrap_or_else(|| baton_name.clone());
            (speaker != target).then_some(StageAside {
                speaker: Some(speaker),
                target,
            })
        });
    let next_variables = plans[0].variables.clone();
    let timed_world_info = plans[0].timed_world_info.clone();
    let mut saved = chat;
    if pending_note.is_some() || saved.variables() != next_variables {
        saved.set_variables(&next_variables);
    }
    set_focus_in_header(&mut saved, &focus_ids);
    let mut user_message = ChatMessage::user(user_name, user_input.clone());
    if let Some(target) = private_to.as_deref() {
        user_message.set_visibility(true, &[target.to_string()]);
    }
    // 舞台指令本身也带着低声内容。若只把演员回复标成 aside，
    // 玩家的指令仍会以公开消息进入其他人的上下文，等于当场泄密。
    if let Some(stage) = stage_aside.as_ref() {
        let speaker_id = stage.speaker.as_deref().and_then(|name| {
            present_ids_by_name
                .iter()
                .find(|(known_name, _)| known_name == name)
                .map(|(_, id)| id.clone())
        });
        if let Some(speaker_id) = speaker_id {
            let earshot = aside_earshot(
                &speaker_id,
                &stage.target,
                &present_ids_by_name,
                &user_name_for_task,
            );
            if let Some(earshot) = earshot {
                set_message_earshot(&mut user_message, None, Some(&earshot));
            }
        }
    }
    set_message_present(&mut user_message, &present_ids);
    let user_location = saved
        .scene_state()
        .map(|state| state.location.trim().to_string())
        .unwrap_or_default();
    if let Some(shift) = scene_shift.as_ref() {
        scene::set_message_location_with_also(
            &mut user_message,
            &user_location,
            std::slice::from_ref(&shift.from),
        );
    } else {
        scene::set_message_location(&mut user_message, &user_location);
    }
    dimworld_core::story_time::stamp_story_days(&mut saved.messages);
    dimworld_core::story_time::stamp_next(&saved.messages, &mut user_message);
    saved.messages.push(user_message);
    let user_message_index = saved.messages.len() - 1;
    saved.set_timed_world_info(&timed_world_info);
    state
        .engine
        .store
        .save_group_chat(group_id, chat_id, &saved)
        .map_err(ApiError::from_store)?;
    let message_count = saved.messages.len();

    Ok(ScenePrep {
        group,
        perspective,
        narrator_requested,
        narrator_group,
        narrator_scene_key,
        rules,
        user_input,
        private_to,
        present_ids,
        max_messages,
        actor_names,
        present_ids_by_name,
        present_names,
        turn_index,
        ledger_narrator_text,
        multi_mode,
        short_reaction,
        baton_id,
        baton_name,
        focus_ids,
        plans,
        quota,
        addressed_names,
        cast_json,
        user_name_for_task,
        stage_aside,
        saved,
        user_location,
        user_message_index,
        message_count,
    })
}
