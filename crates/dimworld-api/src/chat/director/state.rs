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

#[path = "action.rs"]
mod action;
pub(crate) use action::*;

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
