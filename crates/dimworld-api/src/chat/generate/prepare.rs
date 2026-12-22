//! 单聊生成：prepare

use super::*;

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
pub(crate) fn apply_play_sampling(request: &mut dimworld_llm::ChatRequest) {
    request.temperature = request.temperature.clamp(0.85, 0.95);
    request.presence_penalty = request.presence_penalty.max(0.2);
    request.frequency_penalty = request.frequency_penalty.max(0.3);
}

pub(crate) const PLAY_CRAFT: &str = "【这一轮怎么写】\n- 具体：至少一个能看见或听见的变化（动作、物件、身体反应），不要只写情绪和判断。\n- 篇幅：每轮 80–150 字。台词短句，但整轮要给够一个动作回合；不到 60 字就补一个具体动作或细节，别只丢一句台词。\n- 自由：不必每轮都正面回答。可以先做自己的事、停顿、改口、答非所问；只有碰到你在意的东西才完整接话。\n- 克制：不解释动机，不总结情绪，不把潜台词说破，不替玩家决定他没说出口的事。\n- 不写套话：仿佛、宛如、一丝、不易察觉、空气凝固、五味杂陈、不由自主。";

/// 把“怎么写”的约束贴到系统提示末尾。角色卡自带 system_prompt 时也要有：
/// 卡里那几句管人设，这几句管笔法，不冲突。
///
/// 动态部分只做两件事：这一拍选一个镜头焦点；最近复读过的短语这一轮避开。
/// 它们都只对当前角色生效，不进入公共历史。
pub(crate) fn append_play_craft(
    request: &mut dimworld_llm::ChatRequest,
    chat: &ChatFile,
    character_id: &str,
) {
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
pub(crate) async fn prepare_turn(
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

pub(crate) async fn prepare_normal(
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

pub(crate) async fn prepare_regenerate(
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
    // 只复制真正要进 compile 的前缀消息和 header；之前整份 `chat.clone()`
    // 再 truncate，会把后面所有消息（含 swipes/extra）白克隆一遍。
    // 排除原用户消息：compile 会把 user_input 重新放到末尾，避免重复。
    let history = ChatFile {
        header: chat.header.clone(),
        messages: chat.messages[..previous_user].to_vec(),
        timing_len_hint: Some(chat.messages.len() + 1),
    };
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

pub(crate) async fn prepare_continue(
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

/// 沿用既有约定 `/impersonate [prompt]`：以玩家口吻代写下一句。
/// 历史照旧（不追加用户消息、不推进时间笔画）；`impersonate_instruction` 是附加要求，
/// 经 `user_input` 槽位传进 compile，由 prompt 层作为最后一条 system 控制提示注入。
pub(crate) async fn prepare_impersonate(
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
pub(crate) fn sanitize_user_input(round: &Round<'_>, text: &str) -> String {
    let text = apply_regex_rules(round.regex_rules, text, RegexTarget::UserInput);
    apply_character_regex_scripts(round.card, &text, RegexTarget::UserInput)
}

/// 三个模式只有历史、user_input 和 continue_mode 不同，编译入口收在这里。
/// `generation_type` 只喂给 `{{lastGenerationType}}`，不参与预算与截断。
#[allow(clippy::too_many_arguments)]
pub(crate) fn compile(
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
pub(crate) fn persist_opening_turn(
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
