//! `director/state`：从 `chat/director.rs` 切出来的子模块。

use super::*;

pub(crate) fn clear_runtime_present(state: &mut DirectorState) {
    let runtime: Vec<String> = state
        .runtime_characters
        .iter()
        .map(|character| character.name.clone())
        .collect();
    state
        .present
        .retain(|name| !runtime.iter().any(|runtime_name| runtime_name == name));
}

pub(crate) fn drop_stale_runtime_present(state: &mut DirectorState) {
    let stale: Vec<String> = state
        .runtime_characters
        .iter()
        .filter(|character| character.scene != state.scene)
        .map(|character| character.name.clone())
        .collect();
    state
        .present
        .retain(|name| !stale.iter().any(|stale_name| stale_name == name));
}

/// 开场场景是静态的，导演改过地点/在场人之后，演员如果看不到这些变化，
/// 就会继续按开场的位置说话。这里把已经漂移的状态压成一条短注，哪怕本轮
/// 导演选择 no_op 也一起给当前发言者。
pub(crate) fn state_context_note(group: &Group, state: &DirectorState) -> Option<String> {
    let anchor = group
        .scene_name
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(group.name.as_str());
    let mut parts = Vec::new();
    if !state.scene.trim().is_empty() && state.scene.trim() != anchor {
        parts.push(format!("当前场景：{}", state.scene.trim()));
    }
    let runtime_names: Vec<&str> = state
        .runtime_characters
        .iter()
        .map(|character| character.name.as_str())
        .collect();
    let present_runtime: Vec<&str> = state
        .present
        .iter()
        .map(String::as_str)
        .filter(|name| runtime_names.contains(name))
        .collect();
    if !present_runtime.is_empty() {
        parts.push(format!("在场还有：{}", present_runtime.join("、")));
    }
    if parts.is_empty() {
        None
    } else {
        Some(format!(
            "[暗场] {}。只按这个状态演，不要倒回开场的位置/场景。",
            parts.join("；")
        ))
    }
}
/// 导演现在和演员并发生成，跑在一份拍前快照上；演员落盘后再把导演状态
/// 合并回最新 chat，避免两条写路径互相覆盖。
pub(crate) fn copy_state_from(target: &mut ChatFile, source: &ChatFile) {
    if let Some(state) = source
        .header
        .pointer(&format!("/chat_metadata/{DIRECTOR_STATE_KEY}"))
    {
        chat_metadata(target).insert(DIRECTOR_STATE_KEY.into(), state.clone());
    }
}

/// 当前在场角色名。导演没跑过时返回空，调用方按“全员在场”处理。
pub(crate) fn present_names(chat: &ChatFile) -> Vec<String> {
    load_state(chat).present
}

/// 取走上一轮导演留下的舞台注。取走后 header 会变，调用方要负责落盘。
pub(crate) fn take_pending_note(chat: &mut ChatFile) -> Option<String> {
    let value = chat_metadata(chat).remove(PENDING_NOTE_KEY)?;
    value
        .as_str()
        .map(str::trim)
        .filter(|note| !note.is_empty())
        .map(ToOwned::to_owned)
}

/// 角色最后一次公开说话的轮次；悄悄话和隐藏消息不算。
pub(crate) fn last_public_speaker_turn(chat: &ChatFile, actor_name: &str) -> Option<u32> {
    let mut turn = 0u32;
    let mut last = None;
    for message in &chat.messages {
        if message.is_user {
            turn = turn.saturating_add(1);
            continue;
        }
        if message.is_system || message.is_hidden() {
            continue;
        }
        if message.name.trim() == actor_name {
            last = Some(turn);
        }
    }
    last
}

/// 这一拍结束后的确定性世界结算：导演没有覆盖到的暗线，不能停在原地。
/// 离场角色把上一拍写下的“下一步”变成这一拍已经发生的动作，并记下
/// 已经过去几拍。只在没有新拍前快照覆盖时推进，避免和导演抢同一条线。
pub(crate) fn advance_offscreen(chat: &mut ChatFile, present_names: &[String], turn: u32) {
    let mut state = load_state(chat);
    if state.offscreen.is_empty() {
        return;
    }
    let present = present_names
        .iter()
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .collect::<std::collections::HashSet<_>>();
    let mut changed = false;
    for beat in state.offscreen.iter_mut() {
        if present.contains(beat.name.trim()) {
            continue;
        }
        if beat.turn >= turn {
            continue;
        }
        let intent = beat.intent.trim().to_string();
        if intent.is_empty() || intent == beat.action.trim() {
            continue;
        }
        if !beat.action.trim().is_empty() && !beat.history.iter().any(|line| line == &beat.action) {
            beat.history.push(beat.action.clone());
            if beat.history.len() > 4 {
                let excess = beat.history.len() - 4;
                beat.history.drain(0..excess);
            }
        }
        beat.action = clip(&intent, 160);
        beat.intent.clear();
        beat.turn = turn;
        beat.ticks = beat.ticks.saturating_add(1);
        changed = true;
    }
    if changed {
        save_state(chat, &state);
    }
}

/// 该角色最近一条暗线。只在角色自己下次开口时注入；没有就返回空。
pub(crate) fn offscreen_for(chat: &ChatFile, actor_name: &str) -> Option<String> {
    let name = actor_name.trim();
    if name.is_empty() {
        return None;
    }
    let state = load_state(chat);
    let beat = state
        .offscreen
        .iter()
        .rev()
        .find(|beat| beat.name == name)?;
    // 角色已经在这条暗线之后公开说过话，说明前情已经用过了，
    // 不能再把它当成“下一步打算”塞回本轮。
    if last_public_speaker_turn(chat, name).is_some_and(|turn| turn > beat.turn) {
        return None;
    }
    if beat.action.trim().is_empty() && beat.intent.trim().is_empty() {
        return None;
    }
    let mut lines = vec![format!(
        "【你的暗线前情｜只有你知道】第{}拍，当台上没人直接找你时，你{}。",
        beat.turn,
        clip(beat.action.trim(), 160)
    )];
    if !beat.history.is_empty() {
        let trail = beat
            .history
            .iter()
            .rev()
            .take(3)
            .rev()
            .map(|action| clip(action.trim(), 80))
            .collect::<Vec<_>>()
            .join(" → ");
        lines.push(format!(
            "你离场这几拍已经做过：{trail}。世界没有停，别人也在动。"
        ));
    }
    if beat.ticks > 0 {
        lines.push(format!(
            "你已经独自推进了 {} 拍；回来时可以先看一眼现场有没有因此变了。",
            beat.ticks
        ));
        lines.push(
            "回到场上这一拍，先让一个别人看得见的痕迹落在画面里——衣角、袖口、呼吸、手里物件的位置——再开口。不要解释你离场时做了什么。"
                .into(),
        );
    }
    if !beat.intent.trim().is_empty() {
        lines.push(format!("下一步你打算{}。", clip(beat.intent.trim(), 120)));
    }
    lines.push(
        "这是你自己的前情，不是公开事实：不要当众解释“我刚才在后台做了什么”；只在自然被问起、或你主动出手时体现。按你的目标继续行动，不必等玩家点名。如果这条暗线已经发生或已经过时，就当作前情，不要重复动作，以当前场景为准。"
            .into(),
    );
    Some(lines.join("\n"))
}

/// 把暗线前情并进作者注。`None` 表示这条聊天还没有暗线。
pub(crate) fn merge_offscreen_note(
    note: Option<String>,
    chat: &ChatFile,
    actor_name: &str,
) -> Option<String> {
    let offscreen = offscreen_for(chat, actor_name);
    match (
        note.map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty()),
        offscreen,
    ) {
        (Some(note), Some(offscreen)) => Some(format!("{note}\n\n{offscreen}")),
        (Some(note), None) => Some(note),
        (None, Some(offscreen)) => Some(offscreen),
        (None, None) => None,
    }
}

/// 给场景面板的只读快照；不暴露导演内部状态。
pub(crate) fn offscreen_json(chat: &ChatFile) -> Vec<Value> {
    load_state(chat)
        .offscreen
        .iter()
        .map(|beat| {
            json!({
                "name": beat.name,
                "action": beat.action,
                "intent": beat.intent,
                "turn": beat.turn,
            })
        })
        .collect()
}

/// 把本轮导演结果留给下一轮演员。`None` 表示清掉旧注。
pub(crate) fn set_pending_note(chat: &mut ChatFile, note: Option<String>) {
    match note
        .map(|note| note.trim().to_string())
        .filter(|note| !note.is_empty())
    {
        Some(note) => {
            chat_metadata(chat).insert(PENDING_NOTE_KEY.into(), Value::String(note));
        }
        None => {
            chat_metadata(chat).remove(PENDING_NOTE_KEY);
        }
    }
}

pub(crate) fn is_addition(action: &str) -> bool {
    matches!(action, "add_character" | "add_scene" | "add_worldbuilding")
}

pub(crate) fn apply_action(state: &mut DirectorState, value: &Value) -> Option<String> {
    let mut action = value
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("no_op")
        .to_string();
    // 提示词里的“冷却”不能只靠模型自觉：刚加过角色/场景/传闻，接下来两轮
    // 强制 no_op。这样不会因为模型兴奋，一回合接一回合地往台上塞东西。
    if is_addition(&action)
        && state
            .last_actions
            .iter()
            .rev()
            .take(2)
            .any(|last| is_addition(last))
    {
        action = "no_op".into();
    }
    // 同一场景只放一个有名字的临时角色。玩家真要点名找第二个人，
    // 也应该先换场景，或者由用户直接建角色，而不是导演连续塞人。
    if action == "add_character"
        && state
            .runtime_characters
            .iter()
            .any(|character| character.scene == state.scene)
    {
        action = "no_op".into();
    }
    let payload = value.get("payload").cloned().unwrap_or_else(|| json!({}));
    let patch = value
        .get("state_patch")
        .cloned()
        .unwrap_or_else(|| json!({}));

    state.turns_in_scene = state.turns_in_scene.saturating_add(1);
    state.turns_since_addition = state.turns_since_addition.saturating_add(1);
    state.last_actions.push(action.clone());
    if state.last_actions.len() > 5 {
        state.last_actions.remove(0);
    }

    let note = match action.as_str() {
        "add_event" => {
            let event = text_field(&payload, "event", "一个没有名字的动静");
            let observable = text_field(&payload, "observable", "");
            state.events.push(event.clone());
            // 给演员的注只写可观察事实；pressure 留给导演自己判断，
            // 不要变成“米拉必须……艾琳会注意……”这种提词。
            let observable = observable
                .trim()
                .trim_end_matches(['。', '！', '？', '.', '!', '?']);
            let event = event
                .trim()
                .trim_end_matches(['。', '！', '？', '.', '!', '?']);
            Some(format!("[暗场] 可观察：{observable}。事件：{event}。"))
        }
        "add_character" => {
            let character = RuntimeCharacter {
                name: text_field(&payload, "name", "无名来客"),
                scene: state.scene.clone(),
                character_id: String::new(),
                surface_role: text_field(&payload, "surface_role", "临时来客"),
                visible_trait: text_field(&payload, "visible_trait", ""),
                goal: text_field(&payload, "goal", ""),
                secret: text_field(&payload, "secret", ""),
                relationship: text_field(&payload, "relationship", ""),
                entrance: text_field(&payload, "entrance", ""),
                exit_condition: text_field(&payload, "exit_condition", ""),
            };
            let name = character.name.clone();
            let role = character.surface_role.clone();
            let trait_text = character.visible_trait.clone();
            let relation = character.relationship.clone();
            let entrance = character.entrance.clone();
            state.runtime_characters.push(character);
            let entering = entrance.contains('进')
                || entrance.contains('走')
                || entrance.contains('到')
                || entrance.contains("出现")
                || entrance.contains("门口");
            if entering && !state.present.contains(&name) {
                state.present.push(name.clone());
            }
            state.turns_since_addition = 0;
            Some(format!(
                "[暗场] 新来客：{name}（{role}）。可见：{trait_text}。和在场者的关系：{relation}。入场：{entrance}。"
            ))
        }
        "add_scene" => {
            let name = text_field(&payload, "name", "附近的新地方");
            let entrance = text_field(&payload, "entrance", "");
            let prop = text_field(&payload, "prop", "");
            let sensory = text_field(&payload, "sensory", "");
            let danger = text_field(&payload, "danger", "");
            state.scenes.push(payload.clone());
            state.turns_since_addition = 0;
            Some(format!(
                "[暗场] 附近空间：{name}。入口：{entrance}。道具：{prop}。感官：{sensory}。危险：{danger}。"
            ))
        }
        "add_worldbuilding" => {
            let claim = text_field(&payload, "claim", "");
            let source = text_field(&payload, "source", "村里人");
            let canon = payload
                .get("canon")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mut rumor = payload.clone();
            if let Some(object) = rumor.as_object_mut() {
                object.insert("canon".into(), Value::Bool(canon));
            }
            state.rumors.push(rumor);
            state.turns_since_addition = 0;
            if canon {
                Some(format!(
                    "[暗场] 世界设定：{claim}。来源：{source}。这是已确认设定，不是传闻。"
                ))
            } else {
                Some(format!(
                    "[暗场] 地方传闻：{claim}。来源：{source}。只是传闻，不是确定事实。"
                ))
            }
        }
        "reveal_clue" => {
            let clue = text_field(&payload, "clue", "");
            let carrier = text_field(&payload, "carrier", "现场");
            let evidence = text_field(&payload, "evidence", "");
            state.clues.push(clue.clone());
            Some(format!(
                "[暗场] 线索：{clue}。承载者：{carrier}。证据：{evidence}。不要直接说破。"
            ))
        }
        "advance_clock" => {
            let name = text_field(&payload, "clock", "压力");
            let step = payload
                .get("step")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .max(1) as u32;
            let omen = text_field(&payload, "omen", "一个征兆");
            let consequence = text_field(&payload, "consequence", "压力更近了");
            let clock = if let Some(clock) = state.clocks.iter_mut().find(|c| c.name == name) {
                clock
            } else {
                state.clocks.push(ClockState {
                    name: name.clone(),
                    value: 0,
                    steps: vec![],
                });
                state.clocks.last_mut().expect("刚插入")
            };
            clock.value = (clock.value + step).min(3);
            let value = clock.value;
            state.events.push(omen.clone());
            state.stakes = clip(&consequence, 120);
            Some(format!(
                "[暗场] 时钟「{name}」推进到 {value}/3。征兆：{omen}。后果：{consequence}。"
            ))
        }
        "close_scene" => {
            let outcome = text_field(&payload, "outcome", "事情告一段落");
            let next_hook = text_field(&payload, "next_hook", "有人在外面等");
            state.events.push(outcome.clone());
            state.task_goal = clip(&next_hook, 120);
            clear_runtime_present(state);
            Some(format!(
                "[暗场] 这一幕收束：{outcome}。下一个钩子：{next_hook}。"
            ))
        }
        _ => None,
    };

    // 时间不再由导演改写；旧会话里残留的 state_patch.time 也直接忽略。
    // add_scene 已经落成独立的可进入场景，不能再把当前聊天搬到新场景；
    // state_patch.scene 只用于“不新建场景、只改变当前叙事位置”的动作。
    if action != "add_scene"
        && let Some(scene) = patch.get("scene").and_then(Value::as_str)
        && !scene.trim().is_empty()
    {
        state.scene = scene.trim().to_string();
        state.turns_in_scene = 0;
        drop_stale_runtime_present(state);
    }
    if let Some(goal) = patch.get("task_goal").and_then(Value::as_str)
        && !goal.trim().is_empty()
    {
        state.task_goal = clip(goal, 120);
    }
    if let Some(stakes) = patch.get("stakes").and_then(Value::as_str)
        && !stakes.trim().is_empty()
    {
        state.stakes = clip(stakes, 120);
    }
    if let Some(add) = patch.get("present_add").and_then(Value::as_array) {
        for name in add.iter().filter_map(Value::as_str) {
            if !state.present.iter().any(|n| n == name) {
                state.present.push(name.to_string());
            }
        }
    }
    if let Some(remove) = patch.get("present_remove").and_then(Value::as_array) {
        let removed: Vec<&str> = remove.iter().filter_map(Value::as_str).collect();
        state
            .present
            .retain(|name| !removed.contains(&name.as_str()));
    }

    // 暗线和主 action 并行：即使这一拍是 no_op，世界也可以有人在做自己的事。
    if let Some(items) = value.get("offscreen").and_then(Value::as_array) {
        for item in items.iter().take(3) {
            let name = text_field(item, "name", "");
            let action_text = text_field(item, "action", "");
            let intent = text_field(item, "intent", "");
            if name.is_empty() || (action_text.is_empty() && intent.is_empty()) {
                continue;
            }
            // 覆盖前先把上一条存进历史：角色离场几拍，世界不是停在
            // 同一条计划上，而是留下“他做过什么”的连续痕迹。
            let previous = state
                .offscreen
                .iter()
                .find(|beat| beat.name == name)
                .cloned();
            let mut history = previous
                .as_ref()
                .map(|beat| beat.history.clone())
                .unwrap_or_default();
            if let Some(old) = previous.as_ref()
                && !old.action.trim().is_empty()
            {
                if !history.iter().any(|line| line == &old.action) {
                    history.push(old.action.clone());
                }
                if history.len() > 4 {
                    let excess = history.len() - 4;
                    history.drain(0..excess);
                }
            }
            let ticks = previous
                .as_ref()
                .map(|beat| beat.ticks + u32::from(beat.turn < state.turn))
                .unwrap_or(0);
            state.offscreen.retain(|beat| beat.name != name);
            state.offscreen.push(OffscreenBeat {
                name,
                action: clip(&action_text, 160),
                intent: clip(&intent, 120),
                turn: state.turn,
                history,
                ticks,
            });
        }
        keep_last(&mut state.offscreen, MAX_OFFSCREEN_BEATS);
    }
    state.last_action_turn = state.turn;

    trim_state(state);
    note
}

pub(crate) fn trim_state(state: &mut DirectorState) {
    keep_last(&mut state.events, 10);
    keep_last(&mut state.rumors, 8);
    keep_last(&mut state.scenes, 8);
    keep_last(&mut state.clues, 8);
    keep_last(&mut state.clocks, 6);
    keep_last(&mut state.runtime_characters, 8);
    keep_last(&mut state.offscreen, MAX_OFFSCREEN_BEATS);
}

pub(crate) fn keep_last<T>(items: &mut Vec<T>, max: usize) {
    if items.len() > max {
        items.drain(0..items.len() - max);
    }
}

pub(crate) fn text_field(value: &Value, key: &str, fallback: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or(fallback)
        .to_string()
}
