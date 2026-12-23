//! 导演动作对舞台状态的增量应用。

use super::*;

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
