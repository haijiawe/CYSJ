//! `director/planning`：从 `chat/director.rs` 切出来的子模块。

use super::*;

pub(crate) fn mode(api: &ApiState) -> DirectorMode {
    if !api.director_enabled {
        return DirectorMode::Off;
    }
    parse_mode(&api.director_mode)
}

/// 单个群可以在 `metadata.dimworld_director_mode` 里覆盖全局导演档位，
/// 用于“主线群开 full、测试群省钱”的场景；没配置时沿用全局。
pub(crate) fn mode_for_group(api: &ApiState, group: &Group) -> DirectorMode {
    if !api.director_enabled {
        return DirectorMode::Off;
    }
    group
        .metadata
        .get("dimworld_director_mode")
        .and_then(Value::as_str)
        .map(parse_mode)
        .unwrap_or_else(|| mode(api))
}

pub(crate) fn parse_mode(raw: &str) -> DirectorMode {
    match raw.trim().to_ascii_lowercase().as_str() {
        "full" | "quality" => DirectorMode::Full,
        "off" | "none" | "0" => DirectorMode::Off,
        "economy" | "eco" | "cheap" => DirectorMode::Economy,
        // 没显式选模式时先走省钱档；要完整记忆再显式设 full。
        _ => DirectorMode::Economy,
    }
}

/// 每群暗线条数上限；默认沿用导演模块的全局上限。
pub(crate) fn offscreen_limit_for(group: &Group) -> Option<usize> {
    group
        .metadata
        .get("dimworld_offscreen_limit")
        .and_then(Value::as_u64)
        .map(|value| (value as usize).clamp(1, MAX_OFFSCREEN_BEATS))
}

pub(crate) fn task_status_of(state: &DirectorState) -> &str {
    match state.task_status.as_str() {
        "done" | "idle" | "active" => state.task_status.as_str(),
        _ => "active",
    }
}

pub(crate) fn should_run(
    mode: DirectorMode,
    state: &DirectorState,
    turn: u32,
    user_input: &str,
) -> bool {
    if mode == DirectorMode::Off {
        return false;
    }
    let done = task_status_of(state) == "done";
    if done && !is_director_trigger(user_input) {
        return turn >= state.next_check_turn;
    }
    if mode == DirectorMode::Full {
        return true;
    }
    turn >= state.next_check_turn || is_director_trigger(user_input)
}

/// 只把“有信息量”的玩家输入滚动成当前目标；寒暄、确认、私人情绪问句
/// 不覆盖正在逼近的剧情目标，否则“你怕我吗”会把“巡夜人取钥匙”顶掉。
pub(crate) fn should_refresh_goal(input: &str) -> bool {
    let text = input.trim();
    let normalized = text.trim_matches(|ch: char| {
        ch.is_whitespace() || matches!(ch, '，' | '。' | '！' | '？' | ',' | '.' | '!' | '?' | '~')
    });
    let count = normalized.chars().count();
    if count < 4 {
        return false;
    }
    if matches!(
        normalized,
        "你们好"
            | "你们好呀"
            | "你好"
            | "继续"
            | "谢谢"
            | "好的"
            | "好"
            | "可以"
            | "行"
            | "嗯"
            | "哈哈"
            | "不是"
    ) {
        return false;
    }
    const ACTION_CUES: &[&str] = &[
        "去", "来", "找", "查", "拿", "取", "走", "回", "留", "开", "关", "闩", "锁", "藏", "搬",
        "推", "拉", "踩", "挡", "拖", "骗", "跑", "逃", "救", "帮", "处理", "办", "动手", "灭",
        "烧", "毁", "换", "等", "守", "引开", "钥匙", "门", "窗", "炉", "瓶", "脚印", "时间",
        "天亮", "天黑", "任务", "条件", "代价",
    ];
    ACTION_CUES.iter().any(|cue| text.contains(cue))
}

pub(crate) fn is_director_trigger(input: &str) -> bool {
    let input = input.trim();
    if input.is_empty() {
        return false;
    }
    const TRIGGERS: &[&str] = &[
        "等",
        "留",
        "不走",
        "继续",
        "时间",
        "天亮",
        "天黑",
        "失败",
        "找",
        "查",
        "去",
        "回",
        "完成",
        "结束",
        "出发",
        "走",
        "任务",
        "帮",
        "救",
        "换",
        "离开",
        "回来",
        "多久",
        "什么时候",
    ];
    TRIGGERS.iter().any(|trigger| input.contains(trigger))
}

pub(crate) fn mode_note(mode: DirectorMode) -> &'static str {
    match mode {
        DirectorMode::Full => {
            "本模式会给你完整导演记忆和较多最近对话；只判断舞台动作，不要复述原文。"
        }
        DirectorMode::Economy => {
            "本模式只给你最近几条对话和压缩记忆，不是全量历史。没看到的事不要补写；不确定就 no_op。"
        }
        DirectorMode::Off => "",
    }
}

pub(crate) fn state_payload(
    mode: DirectorMode,
    state: &DirectorState,
    runtime_here: &[&RuntimeCharacter],
) -> Value {
    match mode {
        DirectorMode::Full => json!({
            "clocks": &state.clocks,
            "clues": &state.clues,
            "rumors": &state.rumors,
            "events": &state.events,
            "scenes": &state.scenes,
            "runtime_characters": runtime_here,
            "offscreen": &state.offscreen,
            "last_actions": &state.last_actions,
            "turns_in_scene": state.turns_in_scene,
            "turns_since_addition": state.turns_since_addition,
        }),
        DirectorMode::Economy => {
            let start = state.last_actions.len().saturating_sub(3);
            json!({
                "clocks": state
                    .clocks
                    .iter()
                    .take(2)
                    .map(|clock| json!({"name": clock.name, "value": clock.value}))
                    .collect::<Vec<_>>(),
                "last_actions": &state.last_actions[start..],
                "offscreen": state
                    .offscreen
                    .iter()
                    .rev()
                    .take(2)
                    .cloned()
                    .collect::<Vec<_>>(),
                "runtime_characters": runtime_here
                    .iter()
                    .take(2)
                    .map(|character| {
                        json!({
                            "name": character.name,
                            "surface_role": character.surface_role,
                        })
                    })
                    .collect::<Vec<_>>(),
                "turns_in_scene": state.turns_in_scene,
            })
        }
        DirectorMode::Off => json!({}),
    }
}

pub(crate) fn bootstrap_memory(group: &Group, recent: &[Value]) -> String {
    let scene = group
        .scene_name
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(group.name.as_str());
    let mut parts = vec![format!("场景：{}", scene)];
    let start = recent.len().saturating_sub(4);
    for item in &recent[start..] {
        let who = item.get("who").and_then(Value::as_str).unwrap_or("");
        let text = item.get("text").and_then(Value::as_str).unwrap_or("");
        if !text.trim().is_empty() {
            parts.push(format!("{who}：{}", clip(text, 80)));
        }
    }
    clip(&parts.join("；"), 500)
}
