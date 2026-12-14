//! `director/single`：从 `chat/director.rs` 切出来的子模块。

use super::*;

/// 旧会话和前端直接写场景名的会话都能被导演看见。
pub(crate) fn single_scene_name(chat: &ChatFile) -> String {
    let from_state = chat
        .scene_state()
        .map(|scene| scene.location.trim().to_string())
        .unwrap_or_default();
    if !from_state.is_empty() {
        return from_state;
    }
    chat.header
        .get("scene")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            chat.messages
                .iter()
                .find(|message| message.is_system && message.mes.contains("[场景]"))
                .and_then(|message| scene_name_from_scene_text(&message.mes))
        })
        .unwrap_or_else(|| "未标注".to_string())
}

/// 从 `[场景] 夜，灯楼后·旧丹房。……` 里取第一句做地点。
/// 时间已从叙事面移除，所以先剥掉开头的时段词，只留下真正的地点。
pub(crate) fn scene_name_from_scene_text(text: &str) -> Option<String> {
    let body = text.trim().strip_prefix("[场景]").unwrap_or(text).trim();
    let head = body.split('。').next().unwrap_or(body).trim();
    let head = strip_clock_prefix(head);
    if head.is_empty() {
        None
    } else {
        Some(clip(head, 80))
    }
}

/// 去掉“夜，”“傍晚 · ”这类开头的时段前缀；只在前缀后面跟着
/// 逗号、空格或间隔号时生效，避免误伤“夜郎”“黄昏岛”这种地名。
pub(crate) fn strip_clock_prefix(text: &str) -> &str {
    const CLOCKS: [&str; 18] = [
        "凌晨",
        "清晨",
        "黎明",
        "早晨",
        "上午",
        "正午",
        "中午",
        "午后",
        "下午",
        "傍晚",
        "黄昏",
        "入夜",
        "深夜",
        "午夜",
        "天亮",
        "天黑",
        "次日",
        "第二天",
    ];
    let mut rest = text.trim_start();
    while let Some(tail) = CLOCKS.iter().find_map(|clock| rest.strip_prefix(clock)) {
        let trimmed = tail.trim_start_matches(is_scene_separator);
        if trimmed.len() == tail.len() {
            break;
        }
        rest = trimmed;
    }
    // “夜”单独出现时也按前缀处理，但必须紧跟分隔符。
    if let Some(tail) = rest.strip_prefix('夜') {
        let trimmed = tail.trim_start_matches(is_scene_separator);
        if trimmed.len() != tail.len() {
            rest = trimmed;
        }
    }
    rest.trim()
}

pub(crate) fn is_scene_separator(ch: char) -> bool {
    matches!(ch, '，' | ',' | '、' | ' ' | '·' | '—' | '-')
}

/// 单聊第一次生成时把场景地点补上：`scene_state` 里没有地点就用 header
/// 的 `scene` 或开场 `[场景]` 里的地名。世界节拍要按地点绑，地点为空
/// 就只能当全局事件，换场时会把旧地点的事漏到新地点。
pub(crate) fn seed_scene_location(chat: &mut ChatFile) -> Option<String> {
    if chat
        .scene_state()
        .map(|scene| !scene.location.trim().is_empty())
        .unwrap_or(false)
    {
        return None;
    }
    let name = single_scene_name(chat);
    let name = name.trim();
    if name.is_empty() || name == "未标注" {
        return None;
    }
    let mut scene = chat.scene_state().unwrap_or_default();
    scene.location = clip(name, 80);
    scene.adopt_location_weather();
    scene.updated_at_ms = dimworld_store::current_time_ms();
    chat.set_scene_state(&scene);
    Some(scene.location)
}

/// 单聊导演的原始冲突。优先用聊天里的场景 system，其次场景备注，
/// 最后才回落到角色卡 scenario；否则新场景会被卡片自带的旧场景带偏。
pub(crate) fn single_premise(chat: &ChatFile, card: &CharacterCard) -> String {
    let from_state = chat
        .scene_state()
        .map(|scene| scene.notes.trim().to_string())
        .unwrap_or_default();
    if !from_state.is_empty() {
        return from_state;
    }
    if let Some(message) = chat
        .messages
        .iter()
        .find(|message| message.is_system && message.mes.contains("[场景]"))
    {
        return message.mes.trim().to_string();
    }
    if let Some(message) = chat
        .messages
        .iter()
        .find(|message| message.is_system && !message.mes.trim().is_empty())
    {
        return message.mes.trim().to_string();
    }
    card.scenario.trim().to_string()
}

/// 单聊导演给演员的“这一拍压力”：只传当前目标、最紧的时钟和最后一条
/// 未说破线索，不把导演的完整状态倒给角色。角色可以拒绝、拖延、误导，
/// 但不能把已经逼到门口的事当成没发生。
pub(crate) fn story_pressure_note(chat: &ChatFile) -> Option<String> {
    let state = load_state(chat);
    let mut lines = Vec::new();
    if !state.task_goal.trim().is_empty() && task_status_of(&state) != "done" {
        lines.push(format!("当前目标：{}", clip(&state.task_goal, 100)));
    }
    if let Some(clock) = state.clocks.iter().max_by_key(|clock| clock.value)
        && clock.value > 0
    {
        lines.push(format!("时钟：{} {}/3", clock.name, clock.value));
    }
    if let Some(clue) = state.clues.last().filter(|clue| !clue.trim().is_empty()) {
        lines.push(format!("未说破的线索：{}", clip(clue, 90)));
    }
    if !state.stakes.trim().is_empty() && task_status_of(&state) != "done" {
        lines.push(format!("这一拍不处理的代价：{}", clip(&state.stakes, 110)));
    }
    if lines.is_empty() {
        return None;
    }
    Some(format!(
        "【这一拍的剧情压力】\n{}\n用角色自己的方式处理至少一项：挡、拖、骗、走、动手、付代价。可以拒绝、误导、拖延；不能当没发生，也不能把压力改写成设定解释。",
        lines.join("\n")
    ))
}

/// 单聊复用群导演状态机时用的临时 Group。单聊只有一个演员，场景名和
/// 原始冲突都从聊天本身取，不能回落到角色卡自带的旧 scenario。
pub(crate) fn single_group(card: &CharacterCard, chat: &ChatFile, chat_id: &str) -> Group {
    let location = single_scene_name(chat);
    let premise = single_premise(chat, card);
    Group {
        id: format!("single:{}:{}", card.id, chat_id),
        name: "单聊".into(),
        members: vec![card.id.clone()],
        scene_name: Some(location),
        scenario: Some(premise).filter(|value| !value.trim().is_empty()),
        ..Default::default()
    }
}

/// 单聊的软账本：复用群聊的事实/因果/计划，但渲染时去掉“必须正面回答”
/// 这类硬约束。单聊要的是“记得住、能选择”，不是把角色变成任务机器。
pub(crate) fn prepare_single_ledger(
    chat: &mut ChatFile,
    card: &CharacterCard,
    chat_id: &str,
    user_input: &str,
    turn: usize,
) -> Option<String> {
    let group = single_group(card, chat, chat_id);
    let cards = vec![(card.id.clone(), card.clone())];
    let present = vec![card.name.clone()];
    let ledger = super::continuity::SceneLedger::prepare(
        &group, chat, &cards, &present, user_input, turn, false,
    );
    let note = ledger.render_for_single_actor(&card.id, &card.name);
    ledger.apply_to_chat(chat);
    if note.trim().is_empty() {
        None
    } else {
        Some(note)
    }
}

/// 单聊导演：没有群 cast，只允许改舞台状态，不允许落地新角色。
///
/// 用一张临时 Group 复用同一套导演状态机，但 `allow_cast=false` 会在提示词
/// 和动作层同时禁用 `add_character`，避免单聊里凭空多出无法发言的角色卡。
pub(crate) async fn run_single(
    api: &Arc<ApiState>,
    card: &CharacterCard,
    chat: &mut ChatFile,
    chat_id: &str,
    user_input: &str,
    turn: u32,
) -> DirectorTurn {
    let world_id = api
        .engine
        .store
        .load_actor(&card.id)
        .ok()
        .and_then(|actor| actor.world_id);
    let mut group = single_group(card, chat, chat_id);
    group.world_id = world_id;
    run_with_options(
        api,
        &group,
        chat,
        chat_id,
        user_input,
        turn,
        RunOptions { allow_cast: false },
    )
    .await
}
