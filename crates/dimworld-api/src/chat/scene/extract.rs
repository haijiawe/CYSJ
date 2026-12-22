//! 场景状态：extract

use super::*;

pub(super) fn detect_scene_destination(input: &str) -> Option<String> {
    const VERBS: &[&str] = &[
        "进入",
        "走进",
        "走向",
        "往",
        "钻进",
        "穿过",
        "爬进",
        "爬上",
        "回到",
        "返回",
        "前往",
        "赶往",
        "奔向",
        "去往",
        "抵达",
        "到了",
        "赶到",
        "逃进",
        "退到",
        "撤到",
        "转移到",
        "上到",
        "下到",
        "推门进",
        "踏进",
        "迈入",
        "开进",
        "驶入",
        "去",
        "回",
        "到",
    ];
    const PLACE_SUFFIXES: &[&str] = &[
        "巷道",
        "泵房",
        "风井",
        "工地",
        "营地",
        "房间",
        "大厅",
        "走廊",
        "门口",
        "塔顶",
        "地下",
        "地面",
        "仓库",
        "洞穴",
        "矿井",
        "矿洞",
        "村庄",
        "城镇",
        "街道",
        "广场",
        "码头",
        "车站",
        "宫殿",
        "教堂",
        "学院",
        "医院",
        "商店",
        "旅店",
        "酒馆",
        "花园",
        "庭院",
        "王都",
        "城门",
        "钟楼",
        "齿轮室",
        "检修口",
        "锅炉房",
        "塔楼",
        "档案廊",
        "回廊",
        "夹层",
        "丹房",
        "山门",
        "营地",
        "公路",
        "便利店",
        "楼梯间",
    ];
    let mut found = None;
    for verb in VERBS {
        let mut from = 0;
        while let Some(offset) = input[from..].find(verb) {
            let start = from + offset + verb.len();
            let rest = &input[start..];
            let end = rest
                .find(|c: char| "，。！？；,.!?;".contains(c))
                .unwrap_or(rest.len());
            let mut destination = rest[..end]
                .trim()
                .trim_start_matches(|c: char| "了到至向往里".contains(c))
                .trim();
            // 去掉“那座/这座/前面的”等指示词，保留地点本体。
            for prefix in ["那座", "这座", "那个", "这个", "前面的", "后面的"] {
                if let Some(stripped) = destination.strip_prefix(prefix) {
                    destination = stripped.trim();
                }
            }
            // “去锅炉房等我们”“回齿轮室找福斯”这类句子，地点后面还粘着
            // 目的动作；在第一个动作词处截断，避免把整句当成地名。
            for stop in [
                "检查", "查看", "巡查", "巡视", "搜查", "调查", "探查", "观察", "盯着", "守着",
                "等", "找", "对", "看", "问", "说", "然后", "再", "继续", "把", "将", "并", "走",
            ] {
                if let Some(index) = destination.find(stop)
                    && index > 0
                {
                    destination = destination[..index].trim();
                }
            }
            // “我回码头了”“进酒馆吧”这种口语，地名后面粘着语气词；
            // 不剥掉会得到“码头了”，和“码头”被当成两个地点，POV 和节拍隔离都会错。
            destination = destination
                .trim_end_matches(|c: char| "了啦吧呢啊呀哦嘛呗哈".contains(c))
                .trim();
            if destination.chars().count() <= 24
                && PLACE_SUFFIXES
                    .iter()
                    .any(|suffix| destination.ends_with(suffix) || destination.contains(suffix))
            {
                found = Some(destination.to_string());
            }
            from = start;
        }
    }
    found
}

pub(super) fn normalize_update(mut body: ChatStateUpdate) -> Result<ChatStateUpdate, ApiError> {
    body.scene = normalize_scene(body.scene);
    body.scene.updated_at_ms = dimworld_store::current_time_ms();
    body.beliefs = normalize_beliefs(body.beliefs)?;
    Ok(body)
}

pub(crate) async fn extract_character_state(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
    Json(body): Json<ExtractStateRequest>,
) -> Result<Json<ChatStateResponse>, ApiError> {
    crate::enforce_token_quota(&state).await?;
    let chat = load_chat(&state, ChatTarget::Character(character.clone()), &chat_id)?;
    let card = load_optional_character(&state.engine.store, &character);
    let mut names = BTreeMap::new();
    if let Some(card) = &card {
        names.insert(card.id.clone(), card.name.clone());
    }
    let label = card
        .as_ref()
        .map(|card| card.name.clone())
        .unwrap_or_else(|| character.clone());
    let update = extract_state(
        &state,
        &chat,
        &label,
        &names,
        body.limit,
        chat.scene_state().as_ref(),
        &chat_id,
    )
    .await?;
    Ok(Json(update_preview(update)?))
}

pub(crate) async fn extract_group_state(
    State(state): State<Arc<ApiState>>,
    Path((group, chat_id)): Path<(String, String)>,
    Json(body): Json<ExtractStateRequest>,
) -> Result<Json<ChatStateResponse>, ApiError> {
    crate::enforce_token_quota(&state).await?;
    let chat = load_chat(&state, ChatTarget::Group(group.clone()), &chat_id)?;
    let group_card = load_optional_group(&state.engine.store, &group);
    let mut names = BTreeMap::new();
    if let Some(group_card) = &group_card {
        for member in &group_card.members {
            if let Some(card) = load_optional_character(&state.engine.store, member) {
                names.insert(card.id.clone(), card.name.clone());
            }
        }
    }
    let label = group_card
        .as_ref()
        .map(|group| group.name.clone())
        .unwrap_or_else(|| group.clone());
    let update = extract_state(
        &state,
        &chat,
        &label,
        &names,
        body.limit,
        chat.scene_state().as_ref(),
        &chat_id,
    )
    .await?;
    Ok(Json(update_preview(update)?))
}

pub(super) fn update_preview(update: ChatStateUpdate) -> Result<ChatStateResponse, ApiError> {
    let update = normalize_update(update)?;
    Ok(ChatStateResponse {
        scene: update.scene,
        beliefs: update.beliefs,
        causal: Vec::new(),
        offscreen: Vec::new(),
        plans: Vec::new(),
        relationship_log: Vec::new(),
    })
}

/// 生成后的后台状态更新：用最新一轮对话推断场景和角色认知，再写回 header。
///
/// 推断期间可能又来了新消息，所以推断用快照，落盘前重新读一次聊天，只把
/// scene/beliefs 合并进最新文件，不能用旧快照整份覆盖新消息。
pub(crate) async fn auto_update_state(
    state: &Arc<ApiState>,
    target: ChatTarget,
    chat_id: &str,
) -> Result<(), String> {
    let chat = load_chat(state, target.clone(), chat_id).map_err(|error| error.message)?;
    if chat.messages.is_empty() {
        return Ok(());
    }
    let (label, names) = match &target {
        ChatTarget::Character(character_id) => {
            let mut names = BTreeMap::new();
            let label = state
                .engine
                .store
                .load_character(character_id)
                .ok()
                .map(|card| {
                    names.insert(card.id.clone(), card.name.clone());
                    card.name
                })
                .unwrap_or_else(|| character_id.clone());
            (label, names)
        }
        ChatTarget::Group(group_id) => {
            let mut names = BTreeMap::new();
            let label = state
                .engine
                .store
                .load_group(group_id)
                .ok()
                .map(|group| {
                    for member in &group.members {
                        if let Ok(card) = state.engine.store.load_character(member) {
                            names.insert(card.id.clone(), card.name.clone());
                        }
                    }
                    group.name
                })
                .unwrap_or_else(|| group_id.clone());
            (label, names)
        }
    };
    let update = extract_state(
        state,
        &chat,
        &label,
        &names,
        Some(4),
        chat.scene_state().as_ref(),
        chat_id,
    )
    .await
    .map_err(|error| error.message)?;
    let update = normalize_update(update).map_err(|error| error.message)?;
    let latest_location = chat.scene_state().map(|scene| scene.location);
    let latest_turn = transcript(&chat, &names, 4, latest_location.as_deref());
    // 推断期间用户可能已经发了下一轮；落盘前抢一次生成租约，抢不到就放弃这次
    // 后台更新，避免把刚追加的消息整份覆盖掉。
    let (lease_kind, lease_id) = match &target {
        ChatTarget::Character(character_id) => ("chat", character_id.clone()),
        ChatTarget::Group(group_id) => ("group", group_id.clone()),
    };
    // 短暂重试：和同轮其它后台写回（心智复盘、摘要、账本）的毫秒级临界区撞车时
    // 等一小会儿再抢；若前台生成正在进行，重试窗口过后仍按“会话正在生成”跳过。
    let _lease = crate::acquire_generation_lease(
        state,
        lease_kind,
        &lease_id,
        chat_id,
        std::time::Duration::from_millis(1500),
    )
    .await;
    if _lease.is_none() {
        tracing::debug!(chat = chat_id, "自动状态更新跳过：会话正在生成");
        return Ok(());
    }
    let mut latest = load_chat(state, target.clone(), chat_id).map_err(|error| error.message)?;
    // 自动更新比手动保存保守：模型没填的字段保留旧值，已存在的角色认知只按
    // (actor,target) 覆盖，避免每轮把没提到的关系全部清空。
    let mut scene = latest.scene_state().unwrap_or_default();
    if !update.scene.location.trim().is_empty() {
        let next = update.scene.location.trim();
        let current = scene.location.trim();
        // 提取器偶尔会把旧地点再抄回来。只有最新一轮对话真的提到新地点，
        // 或者它和当前地点一致时，才允许改 location；否则保留当前地点。
        if current.is_empty() || next == current || location_mentioned(next, &latest_turn) {
            scene.location = update.scene.location;
        } else {
            tracing::debug!(
                chat = chat_id,
                from = current,
                rejected = next,
                "自动场景更新丢弃了最新一轮没有依据的地点"
            );
        }
    }
    if !update.scene.present.is_empty() {
        scene.present = update.scene.present;
    }
    if !update.scene.recent_events.is_empty() {
        scene.recent_events = update.scene.recent_events;
    }
    if !update.scene.notes.trim().is_empty() {
        scene.notes = update.scene.notes;
    }
    scene.updated_at_ms = update.scene.updated_at_ms;
    if !scene.is_empty() {
        latest.set_scene_state(&scene);
    }
    let mut beliefs = latest.actor_beliefs();
    let mut beliefs_changed = false;
    for incoming in update.beliefs {
        if incoming.actor_id.trim().is_empty() || incoming.target_id.trim().is_empty() {
            continue;
        }
        if let Some(existing) = beliefs.iter_mut().find(|belief| {
            belief.actor_id == incoming.actor_id && belief.target_id == incoming.target_id
        }) {
            if *existing != incoming {
                *existing = incoming;
                beliefs_changed = true;
            }
        } else {
            beliefs.push(incoming);
            beliefs_changed = true;
        }
    }
    if beliefs_changed {
        crate::relationship::commit_beliefs(
            &mut latest,
            &beliefs,
            "auto_scene",
            dimworld_store::current_time_ms(),
        );
    }
    save_chat(state, target, chat_id, &latest).map_err(|error| error.message)
}

pub(super) async fn extract_state(
    state: &ApiState,
    chat: &ChatFile,
    label: &str,
    names: &BTreeMap<String, String>,
    limit: Option<usize>,
    current_scene: Option<&SceneState>,
    chat_id: &str,
) -> Result<ChatStateUpdate, ApiError> {
    let limit = limit.unwrap_or(20).clamp(4, 40);
    let transcript = transcript(
        chat,
        names,
        limit,
        current_scene.map(|scene| scene.location.as_str()),
    );
    if transcript.trim().is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "最近没有可推断的对话",
        ));
    }
    let cast = cast_list(names);
    let known_scene = current_scene
        .map(SceneState::render)
        .unwrap_or_else(|| "（还没有记录）".into());
    let system = format!(
        "你是角色扮演的场景状态提取器。只输出 JSON，不要解释，不要 markdown。\n\
         输出结构：{{\"scene\":{{\"location\":\"\",\"present\":[],\"recent_events\":[],\"notes\":\"\"}},\"beliefs\":[{{\"actor_id\":\"\",\"target_id\":\"\",\"attitude\":\"\",\"trust\":0,\"knows\":[],\"notes\":\"\"}}]}}\n\
         规则：\n\
         1. 只写对话明确支持的事实；不确定就留空，不要编造。\n\
         2. recent_events 最多 5 条，每条一句话，按发生顺序。\n\
         3. present 只填对话中确实在场的角色 id。\n\
         4. belief 只写有明显态度、信任或信息差的角色；没有就输出空数组。\n\
         5. actor_id/target_id 只能使用给定的角色 id；单聊里用户固定为 user。\n\
         6. trust 是 -100 到 100 的整数。\n\
         7. 场景状态以【最新一轮】为准。若最新一轮明确发生了移动、换房间、进出建筑、上下楼、穿过通道、抵达新地点，location 必须写成新地点；旧消息里的旧地点不能覆盖它。\n\
         8. 若最新一轮没有移动，location 可以留空，表示沿用旧地点；但 recent_events 仍要更新。\n\
         9. 不要把“走到旁边/靠近某人”当成换地点；只有明确进入另一个命名地点才算。\n\
         当前角色/群：{label}\n\
         当前已知场景：\n{known_scene}\n\
         可用角色：{cast}"
    );
    let user = format!("最近对话：\n{transcript}\n\n请输出这个场景的状态 JSON。");
    let request = ChatRequest {
        model: state.engine.config.model.clone(),
        messages: vec![
            InMessage::new("system", system),
            InMessage::new("user", user),
        ],
        temperature: 0.2,
        max_tokens: Some(1400),
        ..Default::default()
    };
    let model_name = request.model.clone();
    let (text, usage) = collect_stream(state.engine.model.clone(), request, EXTRACT_TIMEOUT)
        .await
        .map_err(|error| match error {
            AuxStreamError::Timeout => ApiError::new(StatusCode::GATEWAY_TIMEOUT, "场景推断超时"),
            AuxStreamError::Upstream(message) => ApiError::new(
                StatusCode::BAD_GATEWAY,
                format!("场景推断上游失败：{message}"),
            ),
        })?;
    // 场景推断是后台模型调用，和正文一样入账；之前这里把 Usage 丢掉了。
    if let Some(usage) = usage {
        crate::record_generation_usage_tokens_for(
            &state.engine,
            &model_name,
            "scene_extract",
            label,
            chat_id,
            usage.prompt_tokens,
            usage.completion_tokens,
            usage.cached_tokens,
        )
        .await;
    }
    let value = parse_json_object(&text)?;
    let update: ChatStateUpdate = serde_json::from_value(value).map_err(|_| {
        ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "模型返回的场景状态字段不完整",
        )
    })?;
    Ok(update)
}

pub(super) fn transcript(
    chat: &ChatFile,
    names: &BTreeMap<String, String>,
    limit: usize,
    location: Option<&str>,
) -> String {
    let start = chat.messages.len().saturating_sub(limit);
    let latest_from = chat.messages.len().saturating_sub(4);
    chat.messages[start..]
        .iter()
        .enumerate()
        // 低声话只属于说话人和目标，不能变成所有人都能读到的场景事件。
        .filter(|(_, message)| message.extra.get("dimworld_earshot").is_none())
        // 分线场景只把玩家当前地点的消息交给状态提取器；否则 B 地点的
        // 暗线会把全局地点/在场名单写回玩家所在的 A 地点。
        .filter(|(_, message)| match location {
            Some(location) if !location.trim().is_empty() => {
                message_visible_at(message, "", location)
            }
            _ => true,
        })
        .filter_map(|(offset, message)| {
            let text = clip(message.active_text().trim(), 500);
            if text.is_empty() {
                return None;
            }
            let speaker = if message.is_system {
                "旁白".to_string()
            } else if message.is_user {
                "用户(user)".to_string()
            } else {
                let name = names
                    .get(&message.name)
                    .cloned()
                    .unwrap_or_else(|| message.name.clone());
                format!("{name}({})", message.name)
            };
            // 让提取器分得清“最近一轮”和更早的背景，避免旧地点的权重压过
            // 刚发生的移动。
            let marker = if start + offset >= latest_from {
                "【最新】"
            } else {
                ""
            };
            Some(format!("{marker}[{speaker}] {text}"))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn location_mentioned(location: &str, text: &str) -> bool {
    // 地点名常带“·”分段，例如“旧巷道·塌方段”。只要最新一轮提到其中
    // 一个有辨识度的片段，就认为这次 location 变化有对话依据。
    location
        .split(|c: char| {
            c == '·'
                || c == '/'
                || c == '-'
                || c == '—'
                || c == '，'
                || c == ','
                || c == ' '
                || c == '：'
                || c == ':'
                || c == '（'
                || c == '('
                || c == '）'
                || c == ')'
        })
        .map(str::trim)
        .filter(|part| part.chars().count() >= 2)
        .any(|part| text.contains(part))
}

pub(super) fn cast_list(names: &BTreeMap<String, String>) -> String {
    let mut cast = names
        .iter()
        .map(|(id, name)| format!("{id}（{name}）"))
        .collect::<Vec<_>>();
    cast.push("user（用户）".into());
    cast.join("、")
}

pub(super) fn parse_json_object(text: &str) -> Result<serde_json::Value, ApiError> {
    let start = text.find('{');
    let end = text.rfind('}');
    let Some((start, end)) = start.zip(end).filter(|(start, end)| end > start) else {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "模型没有返回 JSON 对象",
        ));
    };
    serde_json::from_str(&text[start..=end])
        .map_err(|_| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "模型返回的 JSON 无法解析"))
}

pub(super) fn normalize_scene(mut scene: SceneState) -> SceneState {
    // 时间与天气已从叙事面移除；旧会话里带过来的字段在这里清掉，
    // 避免它们继续被接口返回或被后续逻辑捡起来。
    scene.day = None;
    scene.time_of_day.clear();
    scene.weather.clear();
    scene.location_weather.clear();
    scene.clock_minutes = 0;
    scene.location = clip(scene.location.trim(), 200);
    let mut locations = BTreeMap::new();
    for (actor_id, location) in std::mem::take(&mut scene.actor_locations) {
        let actor_id = clip(actor_id.trim(), 120);
        let location = clip(location.trim(), 200);
        if actor_id.is_empty() || location.is_empty() {
            continue;
        }
        locations.insert(actor_id, location);
        if locations.len() >= 200 {
            break;
        }
    }
    scene.actor_locations = locations;
    scene.notes = clip(scene.notes.trim(), 2000);
    scene.present = dedupe_trimmed(scene.present, 40, 80);
    scene.recent_events = dedupe_trimmed(scene.recent_events, 30, 500);
    scene
}

pub(super) fn normalize_beliefs(beliefs: Vec<ActorBelief>) -> Result<Vec<ActorBelief>, ApiError> {
    if beliefs.len() > 200 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "角色认知最多 200 条",
        ));
    }
    let mut out = Vec::with_capacity(beliefs.len());
    for mut belief in beliefs {
        belief.actor_id = clip(belief.actor_id.trim(), 120);
        belief.target_id = clip(belief.target_id.trim(), 120);
        if belief.actor_id.is_empty() || belief.target_id.is_empty() {
            continue;
        }
        belief.attitude = clip(belief.attitude.trim(), 500);
        belief.notes = clip(belief.notes.trim(), 1000);
        belief.trust = belief.trust.clamp(-100, 100);
        belief.knows = dedupe_trimmed(belief.knows, 30, 500);
        // 同一个 actor→target 只保留最后一条，避免提示词里出现互相矛盾的两份态度。
        if let Some(existing) = out.iter_mut().find(|item: &&mut ActorBelief| {
            item.actor_id == belief.actor_id && item.target_id == belief.target_id
        }) {
            *existing = belief;
        } else {
            out.push(belief);
        }
    }
    Ok(out)
}

pub(super) fn dedupe_trimmed(items: Vec<String>, limit: usize, max_chars: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let item = clip(item.trim(), max_chars);
        if item.is_empty() || out.iter().any(|existing| existing == &item) {
            continue;
        }
        out.push(item);
        if out.len() >= limit {
            break;
        }
    }
    out
}

pub(super) fn clip(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}
