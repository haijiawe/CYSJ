//! 单聊生成：orchestrator

use super::*;

pub(crate) async fn generate(
    State(state): State<Arc<ApiState>>,
    Json(request): Json<GenerateRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let started_at = std::time::Instant::now();
    // 先做一次便宜的已用量检查；真正的并发预扣要等上下文编译出来后再按
    // 实际 prompt 大小做，避免低额度配置下连错误类型都变成 404/500。
    enforce_token_quota(&state).await?;

    let character_id = request.character_id.clone();
    let chat_id = request.chat_id.clone();
    let lease_character = character_id.clone();
    let lease_chat = chat_id.clone();
    let generation_lease = state
        .blocking(move |state| {
            state
                .engine
                .store
                .try_lock_generation("chat", &lease_character, &lease_chat)
                .map_err(ApiError::from_store)
        })
        .await?
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                "这个会话正在生成，请等当前回复完成后再试",
            )
        })?;
    let regex_rules = state
        .engine
        .store
        .load_regex_rules()
        .map_err(ApiError::from_store)?;
    let card = state
        .engine
        .store
        .load_character(&character_id)
        .map_err(ApiError::from_store)?;
    // 一轮生成只读一次聊天：后面编译上下文、追加用户消息、收尾都用这份内存快照。
    // 旧实现每轮要读 4～5 次、整文件重写 2～3 次，成本随历史长度线性涨。
    let mut chat = state
        .engine
        .store
        .load_chat(&character_id, &chat_id)
        .map_err(ApiError::from_store)?;
    // 第一次生成时场景往往还没有地点：先从聊天 header、[场景] 系统消息里
    // 补一个，后面的世界节拍才有地点可绑，换场时才能按地点隔离。
    director::seed_scene_location(&mut chat);
    // 玩家明确说“走进/钻进/穿过/回到某地”时，生成前就把地点推进过去；
    // 这样这一拍的提示词和演员站位都在新场景，而不是慢一拍。
    let scene_changed = scene::apply_user_scene_cue(&mut chat, request.user_input.trim());
    if scene_changed {
        // 换场推进了故事时钟：到点的世界节拍要当场落地，写进场景“最近发生”。
        director::drain_due_beats(&mut chat);
    }

    // 单聊导演只在新用户回合前跑。先把这个回合的用户消息临时放进历史，
    // 让导演按“玩家先说、导演再动舞台、角色最后回应”的真实顺序判断；
    // 编译角色上下文前再摘掉，正式落盘仍由 persist_opening_turn 负责。
    // 重生成/续写沿用上一轮留下的导演状态，不再额外消耗一次导演调用。
    let base_round = Round {
        character_id: &character_id,
        chat_id: &chat_id,
        author_note: request.author_note.as_deref(),
        regex_rules: &regex_rules,
        card: &card,
    };
    // 代写玩家发言时，导演、演员目标、心智卡、节拍这些“角色侧”注入都不该出现：
    // 既有规则 impersonate 只带常规上下文 + impersonation 控制提示。
    let impersonate = request.mode == GenerateMode::Impersonate;
    let (director_note, mut director_changed) = if request.mode == GenerateMode::Normal {
        let director_input = sanitize_user_input(&base_round, request.user_input.trim());
        if director_input.is_empty() {
            (None, false)
        } else {
            chat.messages
                .push(ChatMessage::user("User", director_input.clone()));
            let turn = director::current_turn(&chat);
            let director_turn =
                director::run_single(&state, &card, &mut chat, &chat_id, &director_input, turn)
                    .await;
            // 导演只看这一轮临时历史；正式消息仍由后面统一追加。
            chat.messages.pop();
            (director_turn.note, director_turn.changed)
        }
    } else {
        (None, false)
    };
    let mut combined_author_note = if impersonate {
        request.author_note.clone()
    } else {
        merge_director_note(request.author_note.as_deref(), director_note.as_deref())
    };
    if !impersonate && let Some(goal) = actor_goal_note(&state, &character_id) {
        combined_author_note = append_author_note(combined_author_note.as_deref(), Some(&goal));
    }
    if !impersonate {
        combined_author_note =
            director::merge_offscreen_note(combined_author_note, &chat, &card.name);
    }
    // 单聊也维护一份软账本：事实、未结问题、因果和角色计划都留下来，
    // 但渲染时不要求“必须正面回答”。它补的是连续性和后果，不是自由度。
    if request.mode == GenerateMode::Normal
        && !request.novel
        && !request.user_input.trim().is_empty()
    {
        let ledger_turn = director::current_turn(&chat).saturating_add(1) as usize;
        if let Some(note) = director::prepare_single_ledger(
            &mut chat,
            &card,
            &chat_id,
            request.user_input.trim(),
            ledger_turn,
        ) {
            combined_author_note = append_author_note(combined_author_note.as_deref(), Some(&note));
            director_changed = true;
        }
    }
    // 小说模式的道具/承诺/公开事实是硬账，不靠提示词自觉。放在最后注入，
    // 让角色先看到本轮舞台，再被上一轮已经发生的事约束。
    if request.novel
        && let Some(ledger) = novel_ledger::NovelLedger::load(&chat)
    {
        let note = ledger.render_for_actor(&card.name);
        combined_author_note = append_author_note(combined_author_note.as_deref(), Some(&note));
    }
    // 心智卡和生成前的导演小调用都需要同一个长期目标；只读一次，
    // 避免两边拿到不同版本的角色设置。
    let actor_goal = state
        .engine
        .store
        .load_actor(&character_id)
        .ok()
        .map(|actor| actor.goal.trim().to_string())
        .filter(|goal| !goal.is_empty());
    // 单聊的一拍调度：先让导演定“谁先动、要什么、挡着什么、用什么手段、
    // 哪句话不说、这一拍改变什么”，再交给演员演。重生成/续写沿用上一拍
    // 已存的同一张牌，避免换一张牌把人物动机洗掉。
    let beat_contract = if impersonate {
        None
    } else if state.engine.config.beat_plan
        && request.mode == GenerateMode::Normal
        && !request.novel
        && !request.user_input.trim().is_empty()
    {
        super::beat::plan(
            &state,
            &card,
            &chat,
            request.user_input.trim(),
            combined_author_note.as_deref(),
            &chat_id,
        )
        .await
    } else {
        super::beat::latest(&chat)
    };
    if let Some(contract) = &beat_contract {
        combined_author_note = append_author_note(
            combined_author_note.as_deref(),
            Some(&contract.render_actor_note()),
        );
    }
    // 心智卡把账本里散着的信息变成“这个角色此刻怕什么、藏着什么、
    // 对谁是什么态度”。它只给角色本人，不进世界书，也不进旁白。
    if !impersonate
        && let Some(mind) = super::mind::actor_note(
            &chat,
            &character_id,
            &card.name,
            beat_contract.as_ref(),
            actor_goal.as_deref(),
        )
    {
        combined_author_note = append_author_note(combined_author_note.as_deref(), Some(&mind));
    }

    let round = Round {
        character_id: &character_id,
        chat_id: &chat_id,
        author_note: combined_author_note.as_deref(),
        regex_rules: &regex_rules,
        card: &card,
    };

    let PreparedTurn {
        build,
        finish,
        pending_user,
    } = prepare_turn(&state, &round, &chat, &request).await?;
    // 预算按实际编译出的 prompt 加一小段输出余量预扣；请求失败或断流时
    // QuotaReservation 的 Drop 会退回预扣，不会把额度永久吃掉。
    let estimated = (build.plan.stats.total_tokens as u64).saturating_add(1_024);
    let quota = reserve_token_quota_for(&state, estimated).await?;
    // 代写只是起草玩家的下一句话，不产生回合：变量/时间轴/用户消息都不落盘。
    if !impersonate {
        persist_opening_turn(
            &state,
            &round,
            &mut chat,
            &build,
            pending_user,
            director_changed || scene_changed,
        )?;
    }

    let mut chat_request = state.engine.chat_request_for(&build);
    // 单聊也用角色自己配的模型和思路强度，没配才回落全局。之前只有群聊认
    // 这两个字段，单聊一直吃全局模型，角色卡上的 model 形同虚设。
    if let Ok(actor) = state.engine.store.load_actor(&character_id) {
        if let Some(model) = actor
            .model
            .clone()
            .map(|model| model.trim().to_string())
            .filter(|model| !model.is_empty())
        {
            chat_request.model = model;
        }
        if let Some(effort) = actor
            .reasoning_effort
            .clone()
            .map(|effort| effort.trim().to_string())
            .filter(|effort| !effort.is_empty())
        {
            chat_request.reasoning_effort = Some(effort);
        }
    }
    // 台词吃的是手感，不是分析精度：温度别顶到 1.0，轻惩罚压复读和套话；
    // 再补一小段“怎么写”的正向约束。互动小说有自己的分镜格式，不动它。
    // 代写玩家发言也不加 PLAY_CRAFT：那段强调“不替玩家决定、以角色口吻演”，
    // 和 impersonation 的控制提示互相打架。
    if !request.novel && !impersonate {
        apply_play_sampling(&mut chat_request);
        append_play_craft(&mut chat_request, &chat, &character_id);
        super::expression::apply_expression_tool(&mut chat_request);
    }
    // 互动小说要同时容纳场景/动作/对白/内心和三个选项，推理模型还会先花
    // 一段预算在想上；沿用聊天的 1024 预算会只出推理、不出正文。
    if request.novel {
        chat_request.max_tokens = Some(chat_request.max_tokens.unwrap_or(4_096).max(4_096));
    }
    // 提示词已经装配完、模型还没调：给插件一份可对账的尺寸快照。
    crate::hooks::emit(
        "prompt_compiled",
        serde_json::json!({
            "character": character_id,
            "chat": chat_id,
            "model": chat_request.model.clone(),
            "messages": chat_request.messages.len(),
            "budget_tokens": build.plan.budget_tokens,
            "total_tokens": build.plan.stats.total_tokens,
            "system_tokens": build.plan.stats.system_tokens,
            "memory_tokens": build.plan.stats.memory_tokens,
            "world_info_tokens": build.plan.stats.world_info_tokens,
            "history_tokens": build.plan.stats.history_tokens,
            "activated_world_info": build.plan.activated_world_info,
        }),
    );
    let memory_policy = state
        .engine
        .store
        .load_actor(&character_id)
        .map(|actor| actor.memory_policy)
        .unwrap_or_default();
    let generation = Generation {
        auto_extract: memory_policy.auto_extract,
        auto_scene: memory_policy.auto_scene,
        state: state.clone(),
        engine: state.engine.clone(),
        timed_world_info: build.plan.timed_world_info.clone(),
        activated_world_info: build.plan.activated_world_info.clone(),
        prompt_tokens: build.plan.stats.total_tokens,
        user_name: build.settings.user_name.clone(),
        chat,
        finish,
        beat_contract,
        actor_goal,
        character_id,
        chat_id,
        regex_rules,
        card,
        started_at,
        mode: request.mode,
        novel: request.novel,
        _lease: Some(generation_lease),
        _quota: quota,
    };

    // 生成任务独立于 HTTP 连接：客户端断开后 tx.send 失败，任务自行结束，
    // 上游 reqwest 流被 drop，等价于取消请求。
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    tokio::spawn(run_generation(generation, chat_request, tx));
    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}
