//! 单聊生成主流程：加载输入 → 编译上下文 → 流式下发 SSE → 收尾落盘。

use super::*;
use std::time::Duration;

/// 上游连接迟迟不返回首个事件时的上限。
const UPSTREAM_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// 两个 SSE 事件之间的最大空闲；超时不能让连接无限挂着。
const UPSTREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(120);
/// 单轮生成的总上限，含最后一次落盘前的模型输出。
const UPSTREAM_TOTAL_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone)]
pub(crate) enum FinishMode {
    Append,
    Continue,
    Swipe {
        index: usize,
        previous: String,
    },
    /// 对齐酒馆 impersonate：结果不写进聊天，只随 done 交给前端填进输入框。
    Discard,
}

/// 开流前就确定的东西：编译好的上下文、怎么收尾、要不要先把用户消息落盘。
struct PreparedTurn {
    build: dimworld_core::PromptBuild,
    finish: FinishMode,
    pending_user: Option<(String, String)>,
}

/// 三个模式共用的只读入参。参数本来就多，打成一个包省得每处数位置。
#[derive(Clone, Copy)]
struct Round<'a> {
    character_id: &'a str,
    chat_id: &'a str,
    author_note: Option<&'a str>,
    regex_rules: &'a [RegexRule],
    card: &'a CharacterCard,
}

/// 开流之后要攥着的全部状态。聊天快照会被后续阶段改写（追加回复、换 swipe），
/// 所以整份带走，而不是每一步重读磁盘。
struct Generation {
    state: Arc<ApiState>,
    engine: Arc<Engine>,
    character_id: String,
    chat_id: String,
    regex_rules: Vec<RegexRule>,
    card: CharacterCard,
    chat: ChatFile,
    /// 本轮生效的玩家名（persona 绑定优先），代写时用来剪掉 `{{user}}:` 前缀。
    user_name: String,
    finish: FinishMode,
    /// 这一拍的导演调度；生成后写进 header 的变化卡也用它。
    beat_contract: Option<super::beat::BeatContract>,
    /// 角色的长期目标，心智卡和收尾归档共用这一个来源。
    actor_goal: Option<String>,
    timed_world_info: dimworld_domain::TimedWorldInfo,
    /// 本轮实际激活的世界书 UID；收尾时带给前端执行 automationId。
    activated_world_info: Vec<u64>,
    prompt_tokens: usize,
    auto_extract: bool,
    auto_scene: bool,
    started_at: std::time::Instant,
    mode: GenerateMode,
    /// 互动小说模式：正文落盘前解析成场景/动作/对白节拍。
    novel: bool,
    /// 持有到这一轮模型调用和收尾落盘结束；防止同一会话的两次生成互相覆盖。
    _lease: Option<dimworld_store::ChatGenerationLease>,
    /// 开流前预扣的 token 额度，收尾记账后释放。
    _quota: QuotaReservation,
}

/// SSE 帧的发送端。断开后发送失败，各阶段据此提前收摊。
pub(crate) type SseSender = mpsc::Sender<Result<Event, Infallible>>;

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
    // 酒馆 impersonate 只带常规上下文 + impersonation 控制提示。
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

/// 把导演的舞台注放在作者注前面。导演只描述可感知的舞台变化，不能替角色说话；
/// 明确这一句，避免模型把“门外有脚步”当成自己的台词。
/// 角色自己的长期目标。只给这个角色看，不进入其他角色上下文。
pub(crate) fn actor_goal_note(state: &ApiState, actor_id: &str) -> Option<String> {
    let goal = state
        .engine
        .store
        .load_actor(actor_id)
        .ok()?
        .goal
        .trim()
        .to_string();
    if goal.is_empty() {
        None
    } else {
        Some(format!(
            "【你的长期目标】{goal}\n这不是玩家这一句的指令；只要场景允许，你可以按自己的目标主动做事，不必等玩家点名。"
        ))
    }
}

pub(crate) fn merge_director_note(
    author_note: Option<&str>,
    director_note: Option<&str>,
) -> Option<String> {
    let stage = director_note.map(str::trim).filter(|note| !note.is_empty());
    let Some(stage) = stage else {
        return author_note.map(str::to_string);
    };
    let mut merged = format!(
        "[当前舞台]\n{stage}\n\n这是舞台/环境变化，不是你的台词；只以当前角色身份回应你能感知的部分。\n\n"
    );
    if let Some(note) = author_note.map(str::trim).filter(|note| !note.is_empty()) {
        merged.push_str(note);
    }
    Some(merged)
}

/// 把输出风格/语言等前端注追加到已有舞台注后面，保留两段之间的空行。
pub(crate) fn append_author_note(base: Option<&str>, extra: Option<&str>) -> Option<String> {
    let base = base.map(str::trim).filter(|note| !note.is_empty());
    let extra = extra.map(str::trim).filter(|note| !note.is_empty());
    match (base, extra) {
        (Some(base), Some(extra)) => Some(format!("{base}\n\n{extra}")),
        (Some(base), None) => Some(base.to_string()),
        (None, Some(extra)) => Some(extra.to_string()),
        (None, None) => None,
    }
}

/// 角色台词的采样：温度落在 0.85–0.95（别顶到 1.0 飘），轻惩罚压复读和套话。
fn apply_play_sampling(request: &mut dimworld_llm::ChatRequest) {
    request.temperature = request.temperature.clamp(0.85, 0.95);
    request.presence_penalty = request.presence_penalty.max(0.2);
    request.frequency_penalty = request.frequency_penalty.max(0.3);
}

const PLAY_CRAFT: &str = "【这一轮怎么写】\n- 具体：至少一个能看见或听见的变化（动作、物件、身体反应），不要只写情绪和判断。\n- 篇幅：每轮 80–150 字。台词短句，但整轮要给够一个动作回合；不到 60 字就补一个具体动作或细节，别只丢一句台词。\n- 自由：不必每轮都正面回答。可以先做自己的事、停顿、改口、答非所问；只有碰到你在意的东西才完整接话。\n- 克制：不解释动机，不总结情绪，不把潜台词说破，不替玩家决定他没说出口的事。\n- 不写套话：仿佛、宛如、一丝、不易察觉、空气凝固、五味杂陈、不由自主。";

/// 把“怎么写”的约束贴到系统提示末尾。角色卡自带 system_prompt 时也要有：
/// 卡里那几句管人设，这几句管笔法，不冲突。
///
/// 动态部分只做两件事：这一拍选一个镜头焦点；最近复读过的短语这一轮避开。
/// 它们都只对当前角色生效，不进入公共历史。
fn append_play_craft(request: &mut dimworld_llm::ChatRequest, chat: &ChatFile, character_id: &str) {
    let marker = "【这一轮怎么写】";
    let mut craft = PLAY_CRAFT.to_string();
    craft.push_str("\n\n");
    craft.push_str(performance::HUMAN_VOICE_RULES);
    craft.push_str("\n\n");
    craft.push_str(performance::SINGLE_CAMERA_RULES);
    if let Some(note) = director::story_pressure_note(chat) {
        craft.push_str("\n\n");
        craft.push_str(&note);
    }
    if let Some(note) = performance::actor_repetition_note(&chat.messages, character_id, 8) {
        craft.push_str("\n\n");
        craft.push_str(&note);
    }
    if let Some(system) = request.messages.iter_mut().find(|m| m.role == "system") {
        if !system.content.contains(marker) {
            system.content.push_str("\n\n");
            system.content.push_str(&craft);
        }
    } else {
        request
            .messages
            .insert(0, dimworld_llm::InMessage::new("system", craft));
    }
}

/// 按模式准备这一轮的上下文。三个分支只差「历史怎么截、user_input 是什么、
/// 收尾怎么落盘」，所以分成三个小函数，主 match 保持一行一个。
async fn prepare_turn(
    state: &std::sync::Arc<ApiState>,
    round: &Round<'_>,
    chat: &ChatFile,
    request: &GenerateRequest,
) -> Result<PreparedTurn, ApiError> {
    match request.mode {
        GenerateMode::Normal => prepare_normal(state, round, chat, request).await,
        GenerateMode::Regenerate => prepare_regenerate(state, round, chat, request).await,
        GenerateMode::Continue => prepare_continue(state, round, chat).await,
        GenerateMode::Impersonate => prepare_impersonate(state, round, chat, request).await,
    }
}

async fn prepare_normal(
    state: &std::sync::Arc<ApiState>,
    round: &Round<'_>,
    chat: &ChatFile,
    request: &GenerateRequest,
) -> Result<PreparedTurn, ApiError> {
    if request.user_input.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "用户输入不能为空"));
    }
    let user_input = sanitize_user_input(round, request.user_input.trim());
    if user_input.trim().is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "用户输入被正则规则清空",
        ));
    }
    let memory = recall_memory_bundle(state, round.character_id, round.chat_id, &user_input).await;
    // 用户发出消息就先触发 chat.user 订阅；chat.done 在回复落盘后再触发。
    crate::agent::spawn_event_agents(
        state.clone(),
        "chat.user",
        crate::agent::EventContext {
            text: String::new(),
            user_input: user_input.clone(),
            chat_id: round.chat_id.to_string(),
            actor_id: round.character_id.to_string(),
        },
    );
    let vectorized = crate::vectorized::recall(state, round.character_id, &user_input, &[]).await;
    let build = compile(
        state,
        round,
        chat,
        &user_input,
        false,
        "normal",
        &memory,
        &vectorized,
    )?;
    // 用户消息在开流前落盘，上游挂掉也不会丢输入。
    let pending_user = Some((build.settings.user_name.clone(), user_input));
    Ok(PreparedTurn {
        build,
        finish: FinishMode::Append,
        pending_user,
    })
}

async fn prepare_regenerate(
    state: &std::sync::Arc<ApiState>,
    round: &Round<'_>,
    chat: &ChatFile,
    request: &GenerateRequest,
) -> Result<PreparedTurn, ApiError> {
    let target = request
        .regenerate_index
        .or_else(|| {
            chat.messages
                .iter()
                .rposition(|m| !m.is_user && !m.is_system)
        })
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "没有可重新生成的 assistant 回复"))?;
    let Some(target_msg) = chat.messages.get(target) else {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "重生成下标超出聊天记录范围",
        ));
    };
    if target_msg.is_user || target_msg.is_system {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "只能重新生成 assistant 消息",
        ));
    }
    let Some(previous_user) = chat.messages[..target].iter().rposition(|m| m.is_user) else {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "这条回复前面没有用户消息，无法重新生成",
        ));
    };
    if chat.messages[previous_user + 1..target]
        .iter()
        .any(|m| !m.is_user && !m.is_system)
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "只能重生成紧跟在用户消息后的第一条回复",
        ));
    }

    let previous = target_msg.active_text().to_string();
    let mut history = chat.clone();
    history.timing_len_hint = Some(chat.messages.len() + 1);
    // 排除原用户消息：compile 会把 user_input 重新放到末尾，避免重复。
    history.messages.truncate(previous_user);
    let user_input = sanitize_user_input(round, chat.messages[previous_user].active_text());
    let memory = recall_memory_bundle(state, round.character_id, round.chat_id, &user_input).await;
    let vectorized = crate::vectorized::recall(state, round.character_id, &user_input, &[]).await;
    let build = compile(
        state,
        round,
        &history,
        &user_input,
        false,
        "regenerate",
        &memory,
        &vectorized,
    )?;
    Ok(PreparedTurn {
        build,
        finish: FinishMode::Swipe {
            index: target,
            previous,
        },
        pending_user: None,
    })
}

async fn prepare_continue(
    state: &std::sync::Arc<ApiState>,
    round: &Round<'_>,
    chat: &ChatFile,
) -> Result<PreparedTurn, ApiError> {
    let ends_with_assistant = chat
        .messages
        .last()
        .is_some_and(|m| !m.is_user && !m.is_system);
    if !ends_with_assistant {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "最后一条消息不是 assistant，无法继续",
        ));
    }
    let query = chat
        .messages
        .last()
        .map(|m| m.active_text())
        .unwrap_or_default();
    let memory = recall_memory_bundle(state, round.character_id, round.chat_id, query).await;
    let vectorized = crate::vectorized::recall(state, round.character_id, query, &[]).await;
    let build = compile(
        state,
        round,
        chat,
        "",
        true,
        "continue",
        &memory,
        &vectorized,
    )?;
    Ok(PreparedTurn {
        build,
        finish: FinishMode::Continue,
        pending_user: None,
    })
}

/// 对齐酒馆 `/impersonate [prompt]`：以玩家口吻代写下一句。
/// 历史照旧（不追加用户消息、不推进时间笔画）；`impersonate_instruction` 是附加要求，
/// 经 `user_input` 槽位传进 compile，由 prompt 层作为最后一条 system 控制提示注入。
async fn prepare_impersonate(
    state: &std::sync::Arc<ApiState>,
    round: &Round<'_>,
    chat: &ChatFile,
    request: &GenerateRequest,
) -> Result<PreparedTurn, ApiError> {
    if request.novel {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "互动小说模式不支持 AI 代写玩家发言",
        ));
    }
    let instruction = request
        .impersonate_instruction
        .as_deref()
        .map(str::trim)
        .unwrap_or("");
    // 没有附加要求时拿最后一条消息当召回查询；对齐 continue 的做法。
    let query = if instruction.is_empty() {
        chat.messages
            .last()
            .map(|message| message.active_text().to_string())
            .unwrap_or_default()
    } else {
        instruction.to_string()
    };
    let memory = recall_memory_bundle(state, round.character_id, round.chat_id, &query).await;
    let vectorized = crate::vectorized::recall(state, round.character_id, &query, &[]).await;
    let build = compile(
        state,
        round,
        chat,
        instruction,
        true,
        "impersonate",
        &memory,
        &vectorized,
    )?;
    Ok(PreparedTurn {
        build,
        finish: FinishMode::Discard,
        pending_user: None,
    })
}

/// 用户输入先过全局正则，再过角色卡脚本。顺序不能换：角色脚本常依赖全局规则
/// 清过之后的样子（比如先去掉 OOC 括号，再替换称呼）。
fn sanitize_user_input(round: &Round<'_>, text: &str) -> String {
    let text = apply_regex_rules(round.regex_rules, text, RegexTarget::UserInput);
    apply_character_regex_scripts(round.card, &text, RegexTarget::UserInput)
}

/// 三个模式只有历史、user_input 和 continue_mode 不同，编译入口收在这里。
/// `generation_type` 只喂给 `{{lastGenerationType}}`，不参与预算与截断。
#[allow(clippy::too_many_arguments)]
fn compile(
    state: &ApiState,
    round: &Round<'_>,
    chat: &ChatFile,
    user_input: &str,
    continue_mode: bool,
    generation_type: &str,
    memory: &MemoryBundle,
    vectorized_world_info: &[u64],
) -> Result<dimworld_core::PromptBuild, ApiError> {
    state
        .engine
        .build_context_from_chat_memory(ChatContextInput {
            character_id: round.character_id,
            chat,
            user_input,
            author_note: round.author_note,
            continue_mode,
            generation_type,
            memory,
            extra_memory: &[],
            vectorized_world_info,
        })
        .map_err(ApiError::from_engine)
}

/// 落盘这一轮的开场：变量、故事内时间轴、用户消息。
///
/// 变量只有真的变了才重写 header；多数对话没有变量宏，这一步直接跳过，于是普通
/// 回合的落盘退化成一次 O(1) 追加。时间轴先幂等补历史（第二次就是 0 条），再给
/// 这轮的玩家输入打标——标记必须随消息一起写，否则事后补要整份重写。
fn persist_opening_turn(
    state: &ApiState,
    round: &Round<'_>,
    chat: &mut ChatFile,
    build: &dimworld_core::PromptBuild,
    pending_user: Option<(String, String)>,
    header_changed: bool,
) -> Result<(), ApiError> {
    let next_variables = build.chat.variables();
    let variables_changed = chat.variables() != next_variables;
    if variables_changed {
        chat.set_variables(&next_variables);
    }

    let stamped = dimworld_core::story_time::stamp_story_days(&mut chat.messages);
    let opened_with_user = pending_user.is_some();
    if let Some((user_name, text)) = pending_user {
        let mut message = ChatMessage::user(user_name, text);
        dimworld_core::story_time::stamp_next(&chat.messages, &mut message);
        chat.messages.push(message);
    }

    // 导演状态写在 header 里；它变了也必须整份保存，不能只追加最后一条消息。
    if variables_changed || stamped > 0 || header_changed {
        state
            .engine
            .store
            .save_chat(round.character_id, round.chat_id, chat)
            .map_err(ApiError::from_store)?;
    } else if opened_with_user && let Some(last) = chat.messages.last() {
        // 只有这一轮真的新加了一条（普通回合的用户输入）才追加。continue /
        // regenerate 什么都没加，再追加一次会把最后一条复制成两条。
        state
            .engine
            .store
            .append_chat_line(round.character_id, round.chat_id, last)
            .map_err(ApiError::from_store)?;
    }
    Ok(())
}

/// 开流之后的正戏：拉上游流、攒正文、按模式落盘、发 done。
async fn run_generation(
    mut generation: Generation,
    mut request: dimworld_llm::ChatRequest,
    tx: SseSender,
) {
    // 端到端计时：从连上游到落盘完成。早退按失败记，指标才看得出“卡在哪一步”。
    let mut timing = dimworld_agent::metrics::Timing::new("chat.generate");
    // 上游偶尔只吐推理、没有正文。先静默重试一次，并给第二次更大的
    // token 预算；推理模型常把预算全花在 reasoning 上，预算翻倍后通常
    // 能留出正文空间。两次都没有正文才向客户端报错。
    let mut attempt: i32 = 0;
    let mut novel_retry = false;
    let mut leak_retry = false;
    let mut expression_emotion: Option<String> = None;
    let mut tool_rounds = 0;
    let mut tool_fallback = false;
    let (reply, text) = loop {
        attempt += 1;
        let mut stream = match tokio::time::timeout(
            UPSTREAM_CONNECT_TIMEOUT,
            generation.engine.model.stream_chat(request.clone()),
        )
        .await
        {
            Ok(Ok(stream)) => stream,
            Ok(Err(err)) => {
                // 部分角色模型/网关不认 tools 参数：自动去掉工具重试一次，
                // 退回到关键词情绪推断，不因表情功能阻塞正文。
                if !request.tools.is_empty() && !tool_fallback {
                    tool_fallback = true;
                    request.tools.clear();
                    attempt = attempt.saturating_sub(1);
                    tracing::warn!(error = %err, "上游拒绝工具请求，去工具重试一次");
                    continue;
                }
                send_event(
                    &tx,
                    StreamEvent::Error {
                        message: err.to_string(),
                    },
                )
                .await;
                return;
            }
            Err(_) => {
                send_event(
                    &tx,
                    StreamEvent::Error {
                        message: "上游模型连接超时".into(),
                    },
                )
                .await;
                return;
            }
        };

        let Some(reply) = pump(&mut stream, &tx).await else {
            return;
        };
        if !reply.tool_calls.is_empty()
            && tool_rounds < 2
            && matches!(
                generation.finish,
                FinishMode::Append | FinishMode::Continue | FinishMode::Swipe { .. }
            )
        {
            tool_rounds += 1;
            super::expression::handle_expression_tool_calls(
                &mut request,
                &reply.tool_calls,
                &mut expression_emotion,
            );
            if reply.text.trim().is_empty() {
                // 模型这一轮只调用了表情工具；把结果塞回历史后继续写正文。
                // 工具往返不占空正文重试次数。
                attempt = attempt.saturating_sub(1);
                continue;
            }
        }
        let text = match generation.finish {
            // 代写玩家发言按酒馆走“用户输入”一路清洗：USER_INPUT 正则 + 名字前缀修剪。
            FinishMode::Discard => finalize_impersonation_text(
                &generation.regex_rules,
                &generation.card,
                &generation.user_name,
                &reply.text,
            ),
            _ => finalize_text(&generation.regex_rules, &generation.card, &reply.text),
        };
        // 上游可能只吐推理或直接空流。空正文不能当成一条 assistant 消息落盘，
        // 否则会话里会留下一个永远无法继续的空回合；明确报错让客户端重试。
        if text.trim().is_empty() {
            if attempt <= 1 {
                let previous = request.max_tokens.unwrap_or(2048);
                request.max_tokens = Some(previous.saturating_mul(2).min(16_384));
                tracing::warn!(
                    attempt,
                    reasoning_chars = reply.reasoning.chars().count(),
                    next_max_tokens = request.max_tokens.unwrap_or_default(),
                    "上游只返回推理或空正文，自动重试一次"
                );
                dimworld_agent::metrics::bump("chat.generate.retry.empty_text");
                continue;
            }
            let message = if matches!(generation.finish, FinishMode::Discard) {
                if reply.reasoning.trim().is_empty() {
                    "模型没有写出代写内容，请重试"
                } else {
                    "模型只返回了推理、没有代写正文；请重试"
                }
            } else if reply.reasoning.trim().is_empty() {
                "模型没有返回正文，本轮未保存"
            } else {
                "模型只返回了推理、没有正文，本轮未保存；请重试"
            };
            send_event(
                &tx,
                StreamEvent::Error {
                    message: message.into(),
                },
            )
            .await;
            return;
        }
        // 上游偶发把英文 token 塞进中文正文（“卯时Cfg刻”“目光 swiftly 从…”），
        // 落盘后整段沉浸感就毁了。重试一次并明确要求只写中文；再犯就照常
        // 落盘留日志，不把用户卡死在重试里。
        let leaks = latin_leak_tokens(&text, &generation.card);
        if !leaks.is_empty() {
            if !leak_retry {
                leak_retry = true;
                request.messages.push(dimworld_llm::InMessage::new(
                    "system",
                    "上一轮正文混进了英文单词，破坏了中文语境。本轮只写简体中文，专有名词除外。",
                ));
                tracing::warn!(?leaks, attempt, "正文混入英文碎片，重试一次");
                dimworld_agent::metrics::bump("chat.generate.retry.latin_leak");
                continue;
            }
            tracing::warn!(?leaks, attempt, "重试后仍有英文碎片，按原文落盘");
        }
        // 小说回合被上游从中间截断时，正文看起来仍非空；但缺选项或最后一块
        // 只有半句，直接落盘会变成一页断稿。自动重试一次更完整的输出。
        if generation.novel && !novel_retry {
            let story = novel_turn::parse(&text);
            if !story.is_complete() {
                novel_retry = true;
                let previous = request.max_tokens.unwrap_or(4_096);
                request.max_tokens = Some(previous.saturating_mul(2).min(16_384));
                tracing::warn!(
                    blocks = story.blocks.len(),
                    choices = story.choices.len(),
                    tail = story
                        .blocks
                        .last()
                        .map(|block| block.text.as_str())
                        .unwrap_or(""),
                    next_max_tokens = request.max_tokens.unwrap_or_default(),
                    "小说回合缺选项或结尾截断，自动重试一次"
                );
                dimworld_agent::metrics::bump("chat.generate.retry.novel_incomplete");
                continue;
            }
        }
        break (reply, text);
    };
    let mut reasoning = match generation.finish {
        // 代写不落盘，推理只用于日志，不做正则清洗。
        FinishMode::Discard => reply.reasoning,
        _ => finalize_reasoning(&generation.regex_rules, &generation.card, &reply.reasoning),
    };
    let advance_world_info = matches!(
        &generation.finish,
        FinishMode::Append | FinishMode::Continue
    );
    // 上游 usage 是本轮 prompt 唯一的实测 token 数；拿它校准估算乘子。
    // 走 blocking 池：里面是同步读改写一个 JSON 文件。
    if let Some(usage) = reply.usage.as_ref() {
        let estimated = generation.prompt_tokens;
        let actual = usage.prompt_tokens as usize;
        let engine = generation.engine.clone();
        // 校准失败不该影响这轮生成。
        let _ = tokio::task::spawn_blocking(move || {
            crate::tokenizer::observe(&engine, estimated, actual);
        })
        .await;
    }
    let (prompt_tokens, completion_tokens, cached_tokens) = match reply.usage {
        Some(usage) => (
            usage.prompt_tokens,
            usage.completion_tokens,
            usage.cached_tokens,
        ),
        None => (
            generation.prompt_tokens as u64,
            generation.engine.count_tokens(&text) as u64,
            0,
        ),
    };

    let completed = match commit_reply(
        &mut generation,
        &text,
        &mut reasoning,
        advance_world_info,
        expression_emotion.as_deref(),
    )
    .await
    {
        Ok(completed) => completed,
        Err(err) => {
            send_event(&tx, StreamEvent::Error { message: err }).await;
            return;
        }
    };
    let settled = settle(
        &mut generation,
        &text,
        reasoning,
        completed,
        advance_world_info,
        prompt_tokens,
        completion_tokens,
        cached_tokens,
        &tx,
    )
    .await;
    // 本地插件钩子：只在真正落盘成功后发，失败不阻塞、不回滚。
    // 代写不落盘，也就不发 message_created。
    if settled && !matches!(generation.finish, FinishMode::Discard) {
        timing.ok();
        crate::hooks::emit(
            "message_created",
            serde_json::json!({
                "character": generation.character_id,
                "chat": generation.chat_id,
                "text": text,
                "activated_world_info": generation.activated_world_info,
            }),
        );
    }
}

/// 流里攒出来的两段文本。推理不写正文，但要和正文一起攒，收尾时分别处理。
#[derive(Default)]
pub(crate) struct Reply {
    pub text: String,
    pub reasoning: String,
    pub usage: Option<dimworld_llm::ChatUsage>,
    pub tool_calls: Vec<dimworld_llm::ChatToolCall>,
}

/// 泵完整个上游流：正文和推理分别累积、分别下发。单聊与群聊共用一条。
///
/// 返回 `None` 表示这一轮已经结束（对端断开、上游报错或生成超时）。
pub(crate) async fn pump(stream: &mut dimworld_llm::ChatStream, tx: &SseSender) -> Option<Reply> {
    let mut reply = Reply::default();
    let deadline = tokio::time::Instant::now() + UPSTREAM_TOTAL_TIMEOUT;
    loop {
        let idle = tokio::time::Instant::now() + UPSTREAM_IDLE_TIMEOUT;
        let until = if deadline < idle { deadline } else { idle };
        let item = match tokio::time::timeout_at(until, stream.next()).await {
            Ok(Some(item)) => item,
            Ok(None) => break,
            Err(_) => {
                send_event(
                    tx,
                    StreamEvent::Error {
                        message: "上游生成超时".into(),
                    },
                )
                .await;
                return None;
            }
        };
        match item {
            Ok(ChatDelta::Content(text)) => {
                reply.text.push_str(&text);
                if tx
                    .send(Ok(sse_event(&StreamEvent::Delta { text })))
                    .await
                    .is_err()
                {
                    return None;
                }
            }
            Ok(ChatDelta::Reasoning(text)) => {
                reply.reasoning.push_str(&text);
                if tx
                    .send(Ok(sse_event(&StreamEvent::Reasoning { text })))
                    .await
                    .is_err()
                {
                    return None;
                }
            }
            Ok(ChatDelta::ToolCall(call)) => {
                super::expression::merge_tool_call(&mut reply.tool_calls, call);
            }
            Ok(ChatDelta::Usage(usage)) => {
                reply.usage = Some(usage);
            }
            Err(err) => {
                send_event(
                    tx,
                    StreamEvent::Error {
                        message: err.to_string(),
                    },
                )
                .await;
                return None;
            }
        }
    }
    Some(reply)
}

/// 上游正文落地前的统一清洗：去掉混进正文的推理块 → 全局正则 → 角色卡脚本 → 去掉开头的角色名前缀。
pub(crate) fn finalize_text(rules: &[RegexRule], card: &CharacterCard, text: &str) -> String {
    let text = strip_think_blocks(text);
    let text = apply_regex_rules(rules, &text, RegexTarget::Assistant);
    let text = apply_character_regex_scripts(card, &text, RegexTarget::Assistant);
    strip_leading_assistant_tag(&text)
}

/// 推理文本清洗：对齐酒馆 `regex_placement.REASONING`，只套 `target = reasoning`
/// 的全局规则和角色卡 placement 6 脚本；不改正文，也不动 display_only 规则。
pub(crate) fn finalize_reasoning(rules: &[RegexRule], card: &CharacterCard, text: &str) -> String {
    if text.trim().is_empty() {
        return String::new();
    }
    let text = apply_regex_rules(rules, text, RegexTarget::Reasoning);
    apply_character_regex_scripts(card, &text, RegexTarget::Reasoning)
}

/// 代写玩家发言的清洗：对齐酒馆 `cleanUpMessage` 的 impersonate 分支——走
/// `USER_INPUT` 正则与角色卡脚本，再按 trimWrongNames / trimNames 修剪名字前缀。
pub(crate) fn finalize_impersonation_text(
    rules: &[RegexRule],
    card: &CharacterCard,
    user_name: &str,
    text: &str,
) -> String {
    finalize_impersonation_text_with_names(
        rules,
        card,
        user_name,
        std::slice::from_ref(&card.name),
        text,
    )
}

/// 群聊代写用：错误名字集合是群内所有成员名，任一成员开口都整段作废/截断。
pub(crate) fn finalize_impersonation_text_with_names(
    rules: &[RegexRule],
    card: &CharacterCard,
    user_name: &str,
    wrong_names: &[String],
    text: &str,
) -> String {
    let text = strip_think_blocks(text);
    let text = apply_regex_rules(rules, &text, RegexTarget::UserInput);
    let text = apply_character_regex_scripts(card, &text, RegexTarget::UserInput);
    trim_impersonation_names(wrong_names, user_name.trim(), &text)
}

/// 酒馆 trimWrongNames / trimNames 的 impersonate 版：
/// - 开头就是 `{{char}}:`（半角或全角冒号）说明模型替角色开口了，整段作废；
/// - 行首出现 `{{char}}:` 的尾段截掉，别让用户台词里混进角色发言；
/// - 开头的 `{{user}}:` 去掉，只留玩家要说的内容。
fn trim_impersonation_names(wrong_names: &[String], user_name: &str, text: &str) -> String {
    let mut text = text.to_string();
    let trimmed_start = text.trim_start().to_string();
    for wrong_name in wrong_names {
        let wrong_name = wrong_name.trim();
        if wrong_name.is_empty() {
            continue;
        }
        for sep in [":", "："] {
            let wrong_start = format!("{wrong_name}{sep}");
            if trimmed_start.starts_with(&wrong_start) {
                return String::new();
            }
        }
    }
    for wrong_name in wrong_names {
        let wrong_name = wrong_name.trim();
        if wrong_name.is_empty() {
            continue;
        }
        for sep in [":", "："] {
            let wrong_line = format!("\n{wrong_name}{sep}");
            if let Some(index) = text.find(&wrong_line) {
                text.truncate(index);
            }
        }
    }
    if !user_name.is_empty() {
        let trimmed = text.trim_start();
        for sep in [":", "："] {
            let own_start = format!("{user_name}{sep}");
            if let Some(rest) = trimmed.strip_prefix(&own_start) {
                text = rest.to_string();
                break;
            }
        }
    }
    text.trim().to_string()
}

/// 去掉模型偶发写进正文的 `<think...>...</think>` 推理块。
///
/// 有的上游会把推理直接塞进 content。未闭合时按“从标签到结尾都是推理”处理，
/// 剥离后为空会交给调用方走既有的重试逻辑。
pub(crate) fn strip_think_blocks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let Some(start) = rest.to_ascii_lowercase().find("<think") else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let lowered = after.to_ascii_lowercase();
        match lowered.find("</think") {
            Some(end) => {
                let close = &after[end..];
                let skip = close
                    .find('>')
                    .map(|index| index + 1)
                    .unwrap_or(close.len());
                rest = &after[end + skip..];
            }
            None => break,
        }
    }
    let mut cleaned = out;
    while let Some(position) = cleaned.to_ascii_lowercase().find("</think") {
        let skip = cleaned[position..]
            .find('>')
            .map(|index| index + 1)
            .unwrap_or(cleaned.len() - position);
        cleaned.replace_range(position..position + skip, "");
    }
    cleaned
}

/// 按收尾方式落盘，返回整份聊天——只有 continue / swipe 会走整文件保存；
/// append 已经在里面追加过一行，返回 `None`。
async fn commit_reply(
    generation: &mut Generation,
    text: &str,
    reasoning: &mut String,
    advance_world_info: bool,
    expression: Option<&str>,
) -> Result<Option<ChatFile>, String> {
    let engine = generation.engine.clone();
    let character_id = generation.character_id.as_str();
    let chat_id = generation.chat_id.as_str();
    // 复盘用这个角色自己的模型；单聊没有角色档案时退回全局模型。
    let mind_model = generation
        .engine
        .store
        .load_actor(&generation.character_id)
        .ok()
        .and_then(|actor| actor.model.filter(|model| !model.trim().is_empty()))
        .unwrap_or_else(|| engine.config.model.clone());

    match &generation.finish {
        FinishMode::Append => {
            let mut message = ChatMessage::assistant(generation.card.name.clone(), text);
            if generation.novel {
                novel_turn::apply_to_message(&mut message, text);
            }
            if let Some(emotion) = expression {
                message.set_emotion(emotion);
            } else {
                message.set_emotion_from_text();
            }
            if !reasoning.trim().is_empty() {
                message.set_reasoning(std::mem::take(reasoning));
            }
            dimworld_core::story_time::stamp_next(&generation.chat.messages, &mut message);
            generation.chat.messages.push(message.clone());
            if advance_world_info
                && generation.chat.timed_world_info() != generation.timed_world_info
            {
                // 计时世界书变了才需要重写 header（整文件一次）。
                generation
                    .chat
                    .set_timed_world_info(&generation.timed_world_info);
                engine
                    .store
                    .save_chat(character_id, chat_id, &generation.chat)
                    .map_err(|e| e.to_string())?;
            } else {
                engine
                    .store
                    .append_chat_line(character_id, chat_id, &message)
                    .map_err(|e| e.to_string())?;
            }
            // 刚写进去的这一拍也要进账本。否则最后一轮的交接、钩子回收
            // 只存在于正文，header 仍停在上一拍，终局检查会误报“没解决”。
            if let Some(contract) = generation.beat_contract.as_ref() {
                super::beat::record(&mut generation.chat, contract, text);
            }
            if let Some(mut ledger) = super::continuity::SceneLedger::load(&generation.chat) {
                let turn = director::current_turn(&generation.chat) as usize;
                ledger.audit_latest_round(&generation.chat.messages, turn);
                ledger.refresh_issues(turn);
                ledger.apply_to_chat(&mut generation.chat);
            }
            // 心智卡不依赖 BeatContract：规划失败时仍可从长期目标、
            // 账本计划、上一张卡和本轮情绪归纳，避免角色突然“没有心智”。
            super::mind::record(
                &mut generation.chat,
                &generation.character_id,
                &generation.card.name,
                generation.beat_contract.as_ref(),
                generation.actor_goal.as_deref(),
            );
            // 账本先给出骨架，再让角色自己的模型把它改写成“我心里的话”。
            // 失败只会保留骨架，不影响这一拍正文。
            super::mind::self_edit(
                engine.model.clone(),
                &mind_model,
                &mut generation.chat,
                &generation.character_id,
                &generation.card.name,
                text,
                generation.actor_goal.as_deref(),
            )
            .await;
            engine
                .store
                .save_chat(character_id, chat_id, &generation.chat)
                .map_err(|e| e.to_string())?;
            Ok(None)
        }
        FinishMode::Continue => {
            let mut done = engine
                .commit_continuation(character_id, chat_id, text, expression)
                .map_err(|e| e.to_string())?;
            if generation.novel
                && let Some(message) = done.messages.last_mut()
            {
                let raw = message.mes.clone();
                novel_turn::apply_to_message(message, &raw);
            }
            // 续写没有新增玩家回合：沿用同一张牌，但要用合并后的全文重写
            // 这一拍的变化卡，否则卡还停在续写前的半句话上。
            let body = done
                .messages
                .last()
                .map(|message| message.active_text().to_string())
                .unwrap_or_else(|| text.to_string());
            if let Some(contract) = generation.beat_contract.as_ref() {
                super::beat::record(&mut done, contract, &body);
            }
            super::mind::record(
                &mut done,
                &generation.character_id,
                &generation.card.name,
                generation.beat_contract.as_ref(),
                generation.actor_goal.as_deref(),
            );
            // 续写后按合并全文复盘，否则角色会以为这一拍只说半句。
            super::mind::self_edit(
                engine.model.clone(),
                &mind_model,
                &mut done,
                &generation.character_id,
                &generation.card.name,
                &body,
                generation.actor_goal.as_deref(),
            )
            .await;
            Ok(Some(done))
        }
        FinishMode::Swipe { index, previous } => {
            let index = *index;
            let previous = previous.clone();
            let text = text.to_string();
            let mut done = engine
                .store
                .update_message(character_id, chat_id, index, |message| {
                    let body = if generation.novel {
                        novel_turn::apply_to_message(message, &text)
                    } else {
                        text.clone()
                    };
                    if message.swipes.is_empty() {
                        message.swipes = vec![previous];
                    }
                    message.swipes.push(body.clone());
                    message.swipe_id = message.swipes.len() - 1;
                    message.mes = body;
                    if let Some(emotion) = expression {
                        message.set_emotion(emotion);
                    } else {
                        message.set_emotion_from_text();
                    }
                })
                .map_err(|e| e.to_string())?;
            // Swipe 同样没有新增玩家回合：用新候选覆盖同一拍的变化卡。
            if let Some(contract) = generation.beat_contract.as_ref() {
                super::beat::record(&mut done, contract, &text);
            }
            super::mind::record(
                &mut done,
                &generation.character_id,
                &generation.card.name,
                generation.beat_contract.as_ref(),
                generation.actor_goal.as_deref(),
            );
            super::mind::self_edit(
                engine.model.clone(),
                &mind_model,
                &mut done,
                &generation.character_id,
                &generation.card.name,
                &text,
                generation.actor_goal.as_deref(),
            )
            .await;
            Ok(Some(done))
        }
        // 代写结果只随 done 交给前端填进输入框：不写聊天、不动账本和心智卡。
        FinishMode::Discard => Ok(None),
    }
}

/// 收尾：把推理 / 计时世界书写回整份聊天，记用量、打一行日志、发 done，
/// 再起生成后的后台任务。
#[allow(clippy::too_many_arguments)]
async fn settle(
    generation: &mut Generation,
    text: &str,
    reasoning: String,
    completed: Option<ChatFile>,
    advance_world_info: bool,
    prompt_tokens: u64,
    completion_tokens: u64,
    cached_tokens: u64,
    tx: &SseSender,
) -> bool {
    if let Some(mut done_chat) = completed {
        if !reasoning.trim().is_empty() {
            let index = match &generation.finish {
                FinishMode::Swipe { index, .. } => *index,
                // Discard 的 completed 恒为 None，走不到这里；给个安全下标兜底。
                FinishMode::Append | FinishMode::Continue | FinishMode::Discard => {
                    done_chat.messages.len().saturating_sub(1)
                }
            };
            if let Some(message) = done_chat.messages.get_mut(index) {
                message.set_reasoning(reasoning);
            }
        }
        if advance_world_info {
            done_chat.set_timed_world_info(&generation.timed_world_info);
        }
        if let Err(err) = generation.engine.store.save_chat(
            &generation.character_id,
            &generation.chat_id,
            &done_chat,
        ) {
            send_event(
                tx,
                StreamEvent::Error {
                    message: err.to_string(),
                },
            )
            .await;
            return false;
        }
        generation.chat = done_chat;
    }

    record_generation_usage_tokens(
        &generation.engine,
        "chat",
        &generation.character_id,
        &generation.chat_id,
        prompt_tokens,
        completion_tokens,
        cached_tokens,
    )
    .await;
    generation
        ._quota
        .record_actual(prompt_tokens.saturating_add(completion_tokens));
    generation._quota.settle().await;
    // 一轮生成只打这一行：排查「为什么这么慢 / 为什么断了」时要的就是
    // 角色、会话、耗时和产出规模，不需要逐 token 的噪音。
    tracing::info!(
        character = generation.character_id.as_str(),
        chat = generation.chat_id.as_str(),
        mode = ?generation.mode,
        elapsed_ms = generation.started_at.elapsed().as_millis() as u64,
        prompt_tokens,
        completion_tokens,
        cached_tokens,
        output_chars = text.chars().count(),
        messages = generation.chat.messages.len(),
        "单聊生成完成"
    );
    send_event(
        tx,
        StreamEvent::Done {
            text: text.to_string(),
            message_count: generation.chat.messages.len(),
            activated_world_info: generation.activated_world_info.clone(),
        },
    )
    .await;

    // 回复已经落盘，先释放生成租约，后台自动状态更新才能拿到锁写回；
    // 它自己落盘前还会再抢一次租约，避免和下一轮生成互相覆盖。
    generation._lease.take();
    // 代写没有产生消息：不触发 chat.done 事件代理，也不跑摘要/抽取/场景更新。
    if matches!(generation.finish, FinishMode::Discard) {
        return true;
    }
    let event_user_input = generation
        .chat
        .messages
        .iter()
        .rev()
        .find(|message| message.is_user)
        .map(|message| message.active_text().to_string())
        .unwrap_or_default();
    crate::agent::spawn_event_agents(
        generation.state.clone(),
        "chat.done",
        crate::agent::EventContext {
            text: text.to_string(),
            user_input: event_user_input,
            chat_id: generation.chat_id.clone(),
            actor_id: generation.character_id.clone(),
        },
    );
    spawn_post_generation(generation);
    true
}

/// 生成后的后台活儿：自动摘要永远尝试，自动抽取记忆按角色策略开。
fn spawn_post_generation(generation: &Generation) {
    let state = generation.state.clone();
    let character_id = generation.character_id.clone();
    let chat_id = generation.chat_id.clone();
    spawn_auto_memory_maintenance(state.clone(), character_id.clone(), chat_id.clone());
    if generation.auto_scene {
        let scene_state = state.clone();
        let scene_character = character_id.clone();
        let scene_chat = chat_id.clone();
        tokio::spawn(async move {
            if let Err(error) = scene::auto_update_state(
                &scene_state,
                scene::ChatTarget::Character(scene_character.clone()),
                &scene_chat,
            )
            .await
            {
                tracing::warn!(
                    error = %error,
                    character = %scene_character,
                    chat = %scene_chat,
                    "生成后自动更新场景状态失败"
                );
            }
        });
    }
    if generation.novel {
        let ledger_state = state.clone();
        let ledger_character = character_id.clone();
        let ledger_chat = chat_id.clone();
        let ledger_actor = generation.card.name.clone();
        tokio::spawn(async move {
            if let Err(error) = novel_ledger::auto_update(
                &ledger_state,
                &ledger_character,
                &ledger_chat,
                &ledger_actor,
            )
            .await
            {
                tracing::warn!(
                    error = %error,
                    character = %ledger_character,
                    chat = %ledger_chat,
                    "生成后更新小说账本失败"
                );
            }
        });
    }
    if !generation.auto_extract {
        return;
    }
    tokio::spawn(async move {
        let result = extract_chat_memory(
            State(state),
            Path((character_id.clone(), chat_id.clone())),
            Json(ExtractMemoryRequest {
                limit: Some(40),
                member_id: None,
                scope_type: Some("chat".into()),
            }),
        )
        .await;
        if let Err(err) = result {
            tracing::warn!(
                error = %err.message,
                character = %character_id,
                chat = %chat_id,
                "生成后自动抽取记忆失败"
            );
        }
    });
}

/// 发一帧 SSE。发送失败说明对端已经走了，调用方按自己的收摊逻辑处理。
pub(crate) async fn send_event(tx: &SseSender, event: StreamEvent) {
    let _ = tx.send(Ok(sse_event(&event))).await;
}

pub(crate) fn sse_event(event: &StreamEvent) -> Event {
    Event::default().data(serde_json::to_string(event).unwrap_or_else(|_| "{}".into()))
}

/// 中文正文里混进来的英文碎片。
///
/// 只挑“中文占主导、且这个拉丁词不在角色卡自带词汇（名字、作者、标签）里”
/// 的情况：英文角色或双语卡不拦，卡里本来就有的专名（如 `Lyra`）也放行。
fn latin_leak_tokens(text: &str, card: &CharacterCard) -> Vec<String> {
    let cjk = text.chars().filter(|ch| is_cjk(*ch)).count();
    if cjk == 0 {
        return Vec::new();
    }
    let allowed = card_latin_words(card);
    let mut leaks = Vec::new();
    let mut word = String::new();
    for ch in text.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_alphabetic() {
            word.push(ch);
            continue;
        }
        if word.len() >= 2 {
            let lowered = word.to_ascii_lowercase();
            if !allowed.contains(&lowered) {
                leaks.push(word.clone());
            }
        }
        word.clear();
    }
    leaks
}

fn is_cjk(ch: char) -> bool {
    matches!(ch as u32, 0x4E00..=0x9FFF | 0x3400..=0x4DBF)
}

/// 角色卡里本来就写着的拉丁词，正文里出现不算混入。
fn card_latin_words(card: &CharacterCard) -> Vec<String> {
    let mut words = Vec::new();
    for field in [&card.name, &card.creator] {
        let mut word = String::new();
        for ch in field.chars().chain(std::iter::once(' ')) {
            if ch.is_ascii_alphabetic() {
                word.push(ch);
                continue;
            }
            if word.len() >= 2 {
                words.push(word.to_ascii_lowercase());
            }
            word.clear();
        }
    }
    for tag in &card.tags {
        let mut word = String::new();
        for ch in tag.chars().chain(std::iter::once(' ')) {
            if ch.is_ascii_alphabetic() {
                word.push(ch);
                continue;
            }
            if word.len() >= 2 {
                words.push(word.to_ascii_lowercase());
            }
            word.clear();
        }
    }
    for common in [
        "ok", "okay", "npc", "hp", "mp", "ai", "cg", "app", "vpn", "gpt", "wifi", "id", "tv", "pc",
        "url", "api",
    ] {
        words.push(common.to_string());
    }
    words
}

#[cfg(test)]
mod tests {
    use super::{
        append_play_craft, apply_play_sampling, finalize_impersonation_text,
        finalize_impersonation_text_with_names, finalize_reasoning, latin_leak_tokens,
        strip_think_blocks,
    };
    use dimworld_domain::{CharacterCard, ChatFile, RegexRule, RegexTarget};
    use dimworld_llm::{ChatRequest, InMessage};

    #[test]
    fn clamps_play_sampling_and_appends_craft_once() {
        let mut request = ChatRequest {
            temperature: 1.0,
            messages: vec![InMessage::new("system", "卡里的设定")],
            ..Default::default()
        };
        apply_play_sampling(&mut request);
        append_play_craft(&mut request, &ChatFile::default(), "shen");
        assert!((request.temperature - 0.95).abs() < 0.001);
        assert_eq!(request.presence_penalty, 0.2);
        assert_eq!(request.frequency_penalty, 0.3);
        assert!(request.messages[0].content.contains("【这一轮怎么写】"));
        append_play_craft(&mut request, &ChatFile::default(), "shen");
        assert_eq!(
            request.messages[0]
                .content
                .matches("【这一轮怎么写】")
                .count(),
            1
        );
    }

    #[test]
    fn craft_includes_director_story_pressure() {
        let chat = ChatFile {
            header: serde_json::json!({
            "chat_metadata": {
                "dimworld_director": {
                    "task_goal": "巡夜人已到门外，半盏茶内要决定开不开门",
                    "clocks": [{"name": "巡夜搜查", "value": 3}],
                    "clues": ["有人比玩家先一步进过丹房"]
                }
            }
            }),
            ..Default::default()
        };
        let mut request = ChatRequest {
            messages: vec![InMessage::new("system", "卡里的设定")],
            ..Default::default()
        };
        append_play_craft(&mut request, &chat, "shen");
        assert!(request.messages[0].content.contains("【这一拍的剧情压力】"));
        assert!(request.messages[0].content.contains("巡夜搜查 3/3"));
        assert!(request.messages[0].content.contains("不能当没发生"));
    }

    #[test]
    fn adds_craft_as_system_when_card_has_none() {
        let mut request = ChatRequest {
            messages: vec![InMessage::new("user", "你来了。")],
            ..Default::default()
        };
        append_play_craft(&mut request, &ChatFile::default(), "shen");
        assert_eq!(request.messages[0].role, "system");
        assert!(request.messages[0].content.contains("【这一轮怎么写】"));
    }

    #[test]
    fn flags_english_tokens_inside_chinese_reply() {
        let card = CharacterCard::default();
        assert_eq!(
            latin_leak_tokens("卯时Cfg刻前不得入丹房。", &card),
            vec!["Cfg"]
        );
        assert!(
            latin_leak_tokens("目光 swiftly 从你肩头滑落。", &card)
                .contains(&"swiftly".to_string())
        );
        assert!(latin_leak_tokens("你先说。 who。", &card).contains(&"who".to_string()));
    }

    #[test]
    fn allows_latin_names_from_card_and_english_body() {
        let card = CharacterCard {
            name: "Lyra".into(),
            description: "北境旅店的老板娘".into(),
            ..Default::default()
        };
        assert!(latin_leak_tokens("Lyra 把你让进屋里，炉火正旺。", &card).is_empty());
        assert!(latin_leak_tokens("The innkeeper smiles and pours you ale.", &card).is_empty());
    }

    #[test]
    fn strips_closed_think_block_before_body() {
        let text = "<think:6124c78e>我先想一想</think>（把灯压低）看这里。";
        assert_eq!(strip_think_blocks(text), "（把灯压低）看这里。");
    }

    #[test]
    fn strips_unclosed_think_block_entirely() {
        let text = "<think:abc>我需要生成的是下一轮";
        assert_eq!(strip_think_blocks(text), "");
    }

    #[test]
    fn strips_stray_closing_tag_and_keeps_plain_text() {
        assert_eq!(strip_think_blocks("正文</think>继续"), "正文继续");
        assert_eq!(
            strip_think_blocks("没有推理块的正常台词。"),
            "没有推理块的正常台词。"
        );
    }

    #[test]
    fn impersonation_text_trims_names_like_tavern() {
        let card = CharacterCard {
            name: "沈砚".into(),
            ..Default::default()
        };
        // 开头的“旅人：”去掉。
        assert_eq!(
            finalize_impersonation_text(&[], &card, "旅人", "旅人：我推开门。\n你们在吗？"),
            "我推开门。\n你们在吗？"
        );
        // 开头就替角色开口：整段作废（半角、全角冒号都算）。
        assert_eq!(
            finalize_impersonation_text(&[], &card, "旅人", "沈砚: 你来了。"),
            ""
        );
        assert_eq!(
            finalize_impersonation_text(&[], &card, "旅人", "沈砚：你来了。"),
            ""
        );
        // 行首出现角色名：后面的角色台词截掉。
        assert_eq!(
            finalize_impersonation_text(&[], &card, "旅人", "我后退一步。\n沈砚：别走。"),
            "我后退一步。"
        );
    }

    #[test]
    fn impersonation_text_uses_user_input_regex_not_assistant() {
        let card = CharacterCard {
            name: "沈砚".into(),
            ..Default::default()
        };
        let rules = vec![RegexRule {
            id: "user-only".into(),
            name: "只洗用户输入".into(),
            pattern: "（停顿）".into(),
            replacement: String::new(),
            enabled: true,
            target: RegexTarget::UserInput,
            ..Default::default()
        }];
        // USER_INPUT 规则生效；同时推理块被剥掉、末尾按 trim 处理。
        assert_eq!(
            finalize_impersonation_text(
                &rules,
                &card,
                "旅人",
                "<think>想想</think>（停顿）我试试。 "
            ),
            "我试试。"
        );
    }

    #[test]
    fn reasoning_regex_only_touches_reasoning_target() {
        let card = CharacterCard::default();
        let rules = vec![
            RegexRule {
                id: "rs".into(),
                pattern: "秘密".into(),
                replacement: "…".into(),
                enabled: true,
                target: RegexTarget::Reasoning,
                ..Default::default()
            },
            // both 只覆盖用户输入和 AI 输出，不改推理。
            RegexRule {
                id: "both".into(),
                pattern: "内容".into(),
                replacement: "X".into(),
                enabled: true,
                target: RegexTarget::Both,
                ..Default::default()
            },
            // display_only 留给前端，后端不改。
            RegexRule {
                id: "display".into(),
                pattern: "草稿".into(),
                replacement: String::new(),
                enabled: true,
                target: RegexTarget::Reasoning,
                display_only: true,
                prompt_only: false,
                ..Default::default()
            },
        ];
        assert_eq!(
            finalize_reasoning(&rules, &card, "这里是秘密，内容草稿。"),
            "这里是…，内容草稿。"
        );
        assert_eq!(finalize_reasoning(&rules, &card, "  "), "");
    }

    #[test]
    fn group_impersonation_text_rejects_any_member_name() {
        let card = CharacterCard {
            name: "Kai".into(),
            ..Default::default()
        };
        let names = vec!["Lyra".to_string(), "Kai".to_string()];
        // 任一成员开口都作废。
        assert_eq!(
            finalize_impersonation_text_with_names(&[], &card, "旅人", &names, "Lyra：谁呀？"),
            ""
        );
        assert_eq!(
            finalize_impersonation_text_with_names(&[], &card, "旅人", &names, "Kai: 我看看。"),
            ""
        );
        // 行首出现任意成员名，截掉后面；开头玩家名照旧去掉。
        assert_eq!(
            finalize_impersonation_text_with_names(
                &[],
                &card,
                "旅人",
                &names,
                "旅人：我推门。\nLyra：是你？"
            ),
            "我推门。"
        );
    }
}
