//! 暗场导演：决定群聊的舞台要不要变。
//!
//! 它不是角色，不直接对用户说话。它只输出一个动作和一条舞台注。普通
//! `/generate` 在选发言者前跑，注直接给当前发言者；多演员 `/scene` 在一轮
//! burst 之后跑，注写进 `dimworld_ensemble_note` 留给下一轮演员。导演状态写回
//! `chat_metadata.dimworld_director`。默认关闭，CLI `--director` 或
//! `dimworld_DIRECTOR=1` 才启用。
//!
//! 启用后有两种预算模式：CLI `--director-mode` 或
//! `dimworld_DIRECTOR_MODE=full|economy|off`。
//! `full` 保留完整导演记忆和更多最近对话；`economy` 只看最近几条消息、
//! 记忆摘要和当前状态，并按检查点触发，不再每轮调用。默认 `economy`。

use super::*;
use dimworld_llm::InMessage;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

// 子模块都用显式 #[path]，因为外层是 #[path = "chat/director.rs"] mod director;
#[path = "director/cast.rs"]
mod cast;
#[path = "director/model.rs"]
mod model;
#[path = "director/planning.rs"]
mod planning;
#[path = "director/prompt.rs"]
mod prompt;
#[path = "director/single.rs"]
mod single;
#[path = "director/state.rs"]
mod state;

pub(crate) use cast::*;
pub(crate) use model::*;
pub(crate) use planning::*;
pub(crate) use prompt::*;
pub(crate) use single::*;
pub(crate) use state::*;

#[cfg(test)]
#[path = "director/tests.rs"]
mod tests;

pub(crate) const DIRECTOR_STATE_KEY: &str = "dimworld_director";
/// 上一轮 burst 结束后导演留下的舞台注，下一轮开场时交给演员。
const PENDING_NOTE_KEY: &str = "dimworld_ensemble_note";

/// 新来客默认沿用本场已有演员的模型与思路强度。
///
/// 导演加人时如果新角色全空，前端看到的是一张“没有模型”的卡，实际却回落
/// 到进程级演员模型；用户会以为它和本场其他角色不是同一套配置。这里只在
/// 本场已有演员明确设置过模型或思路强度时继承，未设置时仍保持空值，交给
/// 现有回落逻辑。用户之后可以在角色检查器里单独改。
fn inherited_guest_profile(
    store: &dimworld_store::Store,
    group: &Group,
) -> (Option<String>, Option<String>) {
    for member in &group.members {
        let Ok(actor) = store.load_actor(member) else {
            continue;
        };
        let model = actor
            .model
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let reasoning_effort = actor
            .reasoning_effort
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        if model.is_some() || reasoning_effort.is_some() {
            return (model, reasoning_effort);
        }
    }
    (None, None)
}
const ECONOMY_INTERVAL: u32 = 4;
const DONE_RECHECK_INTERVAL: u32 = 8;
const ECONOMY_INPUT_BUDGET: usize = 2_500;
const FULL_INPUT_BUDGET: usize = 8_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DirectorMode {
    Off,
    Economy,
    Full,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct DirectorState {
    #[serde(default)]
    time: String,
    #[serde(default)]
    scene: String,
    #[serde(default)]
    present: Vec<String>,
    #[serde(default)]
    clocks: Vec<ClockState>,
    #[serde(default)]
    clues: Vec<String>,
    #[serde(default)]
    rumors: Vec<Value>,
    #[serde(default)]
    events: Vec<String>,
    #[serde(default)]
    scenes: Vec<Value>,
    #[serde(default)]
    runtime_characters: Vec<RuntimeCharacter>,
    #[serde(default)]
    last_actions: Vec<String>,
    #[serde(default)]
    turns_in_scene: u32,
    #[serde(default)]
    turns_since_addition: u32,
    /// 当前导演任务的目标；用于在“任务完成”后停止每轮巡场。
    #[serde(default)]
    task_goal: String,
    /// 目标最后一次被玩家输入或导演改写的轮次；避免目标永远停在第一句。
    #[serde(default)]
    task_goal_turn: u32,
    /// active / done / idle。旧状态没有这个字段时按 active 处理。
    #[serde(default = "default_task_status")]
    task_status: String,
    /// 这一拍不处理会失去什么。来自导演 advance_clock 的 consequence 或
    /// state_patch.stakes；只给演员一句具体代价，不把整条时钟倒过去。
    #[serde(default)]
    stakes: String,
    /// 下一次允许自动巡场的用户轮次；economy 模式用。
    #[serde(default)]
    next_check_turn: u32,
    /// 导演自己的滚动记忆，不是演员上下文。
    #[serde(default)]
    memory_summary: String,
    #[serde(default)]
    memory_beats: Vec<String>,
    /// 本轮导演实际处理的用户轮次，用于把暗线推进和因果链对齐。
    #[serde(default)]
    turn: u32,
    /// 最近一次产生舞台动作的轮次，避免账本重复收录同一次调度。
    #[serde(default)]
    last_action_turn: u32,
    /// 没有开口的角色在这一拍暗中做了什么、下一步打算做什么。
    /// 只在该角色下次拿到发言权时注入，其他角色不可见。
    #[serde(default)]
    offscreen: Vec<OffscreenBeat>,
    /// 到点必然发生的世界节拍。按故事时钟排期，由代码在时间推进时触发；
    /// 文本是导演排期时写好的，触发时不再调用模型，省额度。
    #[serde(default)]
    pending_beats: Vec<TimedBeat>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct TimedBeat {
    /// 绝对故事分钟数（从第 1 天 00:00 起算）。
    at_minutes: u64,
    text: String,
    /// 排期时所在的地点。触发时玩家不在那里，就只能写进该地点的本地摘要，
    /// 不能塞进当前场景——否则换到酒馆还能“看见”码头灯灭，变成全知。
    #[serde(default)]
    location: String,
    /// 可选的天气变化。节拍就是“到点起雾/转雨”时，触发那一刻同时改天气。
    #[serde(default)]
    weather: Option<String>,
}

fn default_task_status() -> String {
    "active".into()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct ClockState {
    name: String,
    value: u32,
    #[serde(default)]
    steps: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct RuntimeCharacter {
    name: String,
    #[serde(default)]
    scene: String,
    /// 落地后的角色卡 id；旧导演状态没有这个字段时为空的临时客。
    #[serde(default)]
    character_id: String,
    surface_role: String,
    visible_trait: String,
    goal: String,
    secret: String,
    relationship: String,
    entrance: String,
    exit_condition: String,
}

/// 一条角色暗线：它没有在台面上说话，但世界并没有停。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct OffscreenBeat {
    pub name: String,
    /// 这一拍他做了什么/做了什么准备，只写可观察动作或选择。
    pub action: String,
    /// 下一步打算；下次开口时作为自己的前情，不是公开事实。
    pub intent: String,
    pub turn: u32,
    /// 离场这几拍已经做过的动作。新的覆盖旧的，只留最近几条。
    #[serde(default)]
    pub history: Vec<String>,
    /// 世界自走结算了几拍；角色回来后能感觉到时间过去了。
    #[serde(default)]
    pub ticks: u32,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DirectorTurn {
    pub note: Option<String>,
    pub changed: bool,
    /// 本轮新落地、并已加进群成员的角色 `(id, name)`。
    /// 调用方拿它同步当前请求里的内存 group，避免这一轮还按旧 cast 选人。
    pub added_cast: Vec<(String, String)>,
    /// 本轮新落地的可见场景 `(group_id, scene_name)`。前端刷新场景目录后
    /// 会直接在左侧出现一个新的可进入场景。
    pub added_scenes: Vec<(String, String)>,
}

#[derive(Clone, Copy)]
pub(crate) struct RunOptions {
    allow_cast: bool,
}

/// 导演生成的来客统一带这个标签，方便用户在角色库里识别和清理。
pub(crate) const DIRECTOR_GUEST_TAG: &str = "暗场来客";
const DIRECTOR_GUEST_CREATOR: &str = "暗场导演";
const SINGLE_DIRECTOR_NOTE: &str = "当前是单聊，没有群 cast。禁止使用 add_character 或 add_scene；需要空间变化时用 state_patch.scene 或 add_event 写门外脚步、敲门、窗外动静等可感知事件。";
/// 一个场景最多容纳的导演来客数，防止长聊后 cast 无限膨胀。
const MAX_DIRECTOR_CAST: usize = 8;
/// 一个导演状态最多保留的可见新场景数，避免左侧场景列表无限增长。
const MAX_DIRECTOR_SCENES: usize = 8;
/// 导演最多自动写入的世界书条目数，避免世界书被聊天内容撑爆。
const MAX_DIRECTOR_WORLD_ENTRIES: usize = 6;
/// 最多保留多少条角色暗线；按角色名去重，旧轮次自动淘汰。
const MAX_OFFSCREEN_BEATS: usize = 12;

pub(crate) async fn run(
    api: &Arc<ApiState>,
    group: &Group,
    chat: &mut ChatFile,
    chat_id: &str,
    user_input: &str,
    turn: u32,
) -> DirectorTurn {
    run_with_options(
        api,
        group,
        chat,
        chat_id,
        user_input,
        turn,
        RunOptions { allow_cast: true },
    )
    .await
}

/// 单聊当前地点。`scene_state` 没有时回落到聊天 header 的 `scene`，
async fn run_with_options(
    api: &Arc<ApiState>,
    group: &Group,
    chat: &mut ChatFile,
    chat_id: &str,
    user_input: &str,
    turn: u32,
    options: RunOptions,
) -> DirectorTurn {
    let RunOptions { allow_cast } = options;
    let mode = mode_for_group(api, group);
    if mode == DirectorMode::Off {
        return DirectorTurn::default();
    }

    let mut state = load_state(chat);
    state.turn = turn;
    initialize(api, group, &mut state);
    // 目标不能永远停在第一句“你们好呀”。玩家给出新的具体目标时滚动更新；
    // 真正的细化仍可由导演在 state_patch.task_goal 里改。
    if state.task_goal.trim().is_empty()
        || (turn > state.task_goal_turn && should_refresh_goal(user_input))
    {
        state.task_goal = clip(user_input, 120);
        state.task_goal_turn = turn;
    }
    // 任务被标成 done 后，只有新目标/明确推进才重新开工；否则按检查点低频巡场。
    if task_status_of(&state) == "done" && is_director_trigger(user_input) {
        state.task_status = "active".into();
    }
    if !should_run(mode, &state, turn, user_input) {
        // 即使本轮不调用导演，也要把任务目标和初始化后的场景状态写回；
        // 否则目标会永远停在第一次输入，检查点也会被反复重置。
        save_state(chat, &state);
        return DirectorTurn::default();
    }
    if enforce_token_quota(api).await.is_err() {
        tracing::warn!("暗场导演：日额度已到，跳过本轮");
        save_state(chat, &state);
        return DirectorTurn::default();
    }

    let recent_limit = if mode == DirectorMode::Full { 12 } else { 4 };
    let recent_chars = if mode == DirectorMode::Full { 420 } else { 140 };
    let recent = recent_turns_clipped(chat, recent_limit, recent_chars);
    if state.memory_summary.trim().is_empty() {
        state.memory_summary = bootstrap_memory(group, &recent);
    }
    if state.task_goal.trim().is_empty() {
        state.task_goal = clip(user_input, 120);
    }

    let members = member_lines(
        api,
        group,
        if mode == DirectorMode::Full { 140 } else { 60 },
    );
    let scenario_limit = if mode == DirectorMode::Full {
        2_600
    } else {
        600
    };
    let runtime_here: Vec<&RuntimeCharacter> = state
        .runtime_characters
        .iter()
        .filter(|character| character.scene == state.scene)
        .collect();
    let state_payload = state_payload(mode, &state, &runtime_here);
    let causal_ledger = super::continuity::SceneLedger::load(chat)
        .map(|ledger| ledger.render_for_director())
        .unwrap_or_default();
    let autonomy_limit = offscreen_limit_for(group);
    let autonomy_note = match autonomy_limit {
        Some(limit) => {
            format!("\n\n本群自主节奏：offscreen 最多 {limit} 条；没有真正推进就留空，宁少勿多。")
        }
        None => String::new(),
    };
    let state_json = json!({
        "group": group.name,
        "scene": &state.scene,
        "present": &state.present,
        "members": members,
        "scenario": clip(group.scenario.as_deref().unwrap_or(""), scenario_limit),
        "recent": recent,
        "user_input": user_input,
        "causal_ledger": causal_ledger,
        "memory": {
            "summary": &state.memory_summary,
            "beats": &state.memory_beats,
        },
        "task": {
            "goal": &state.task_goal,
            "status": task_status_of(&state),
        },
        "autonomy": {
            "mode": format!("{mode:?}").to_ascii_lowercase(),
            "offscreen_limit": autonomy_limit,
        },
        "state": state_payload,
    });

    let system = if allow_cast {
        format!(
            "{}\n\n{}{}",
            director_system_prompt(),
            mode_note(mode),
            autonomy_note
        )
    } else {
        format!(
            "{}\n\n{}\n\n{}{}",
            director_system_prompt(),
            SINGLE_DIRECTOR_NOTE,
            mode_note(mode),
            autonomy_note
        )
    };
    let body = serde_json::to_string_pretty(&state_json).unwrap_or_else(|_| "{}".into());
    let prompt_tokens = api.engine.count_tokens(&format!("{system}\n{body}"));
    let budget = if mode == DirectorMode::Full {
        FULL_INPUT_BUDGET
    } else {
        ECONOMY_INPUT_BUDGET
    };
    if prompt_tokens > budget {
        tracing::warn!(
            prompt_tokens,
            budget,
            mode = ?mode,
            "暗场导演上下文超过预算，跳过本轮"
        );
        save_state(chat, &state);
        return DirectorTurn::default();
    }

    let messages = vec![
        InMessage::new("system", system),
        InMessage::new("user", body),
    ];
    let max_tokens = if mode == DirectorMode::Full {
        // 导演只输出一个动作 JSON；演员模型已关闭 reasoning，2200 足够
        // 放下事件/来客/场景的 payload，也不会让一次后置决策拖到八九秒。
        2_200
    } else {
        700
    };
    let mut last_text = String::new();
    let mut parsed = None;
    // 本地模型常见“只出推理、不出正文”或 JSON 未闭合。导演一次失败就整轮
    // no_op 会让目标滚动和场景推进看起来完全没生效，所以这里重试一次，
    // 并明确要求第二次只交 JSON。
    // 每次尝试单独限时：Full 模式第一次 8s、重试 4s，避免慢模型把两次
    // 尝试拖到几十秒，让用户在这段时间里看不到任何回复。
    let (first_timeout, retry_timeout) = match mode {
        DirectorMode::Full => (
            std::time::Duration::from_secs(8),
            std::time::Duration::from_secs(4),
        ),
        _ => (
            std::time::Duration::from_secs(20),
            std::time::Duration::from_secs(10),
        ),
    };
    for attempt in 0..2 {
        let mut attempt_messages = messages.clone();
        if attempt > 0 {
            attempt_messages.push(InMessage::new(
                "user",
                "上一次没有返回可解析的 JSON。现在只输出一个 JSON 对象，不要 markdown，不要解释，reason 不超过 30 字。",
            ));
        }
        let timeout = if attempt == 0 {
            first_timeout
        } else {
            retry_timeout
        };
        match ask_model(api, attempt_messages, max_tokens, timeout).await {
            Ok((text, usage)) => {
                let prompt_tokens = usage
                    .as_ref()
                    .map(|value| value.prompt_tokens as usize)
                    .unwrap_or(prompt_tokens);
                let completion_tokens = usage
                    .as_ref()
                    .map(|value| value.completion_tokens as usize)
                    .unwrap_or_else(|| api.engine.count_tokens(&text));
                let cached_tokens = usage
                    .as_ref()
                    .map(|value| value.cached_tokens as usize)
                    .unwrap_or(0);
                record_generation_usage_tokens(
                    api.engine.as_ref(),
                    "director",
                    "导演",
                    chat_id,
                    prompt_tokens as u64,
                    completion_tokens as u64,
                    cached_tokens as u64,
                )
                .await;
                last_text = text;
                if let Some(value) = parse_json(&last_text) {
                    parsed = Some(value);
                    break;
                }
                tracing::warn!(
                    attempt,
                    output = %clip(&last_text, 240),
                    "暗场导演返回的不是 JSON"
                );
            }
            Err(err) => {
                tracing::warn!(attempt, error = %err, "暗场导演调用失败");
            }
        }
    }

    let Some(mut value) = parsed else {
        save_state(chat, &state);
        tracing::warn!(
            output = %clip(&last_text, 240),
            "暗场导演连续两次没有给出 JSON，本轮跳过"
        );
        return DirectorTurn::default();
    };

    let mut action = value
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("no_op")
        .to_string();
    if !allow_cast && action == "add_character" {
        let payload = value.get("payload").cloned().unwrap_or_else(|| json!({}));
        let name = text_field(&payload, "name", "一个陌生人");
        let entrance = text_field(&payload, "entrance", "出现在门口");
        let visible = text_field(&payload, "visible_trait", "");
        let mut event = format!("{name}{entrance}");
        if !visible.trim().is_empty() {
            event.push_str(&format!("，{visible}"));
        }
        tracing::warn!("单聊导演返回 add_character，改为舞台事件，不落地角色卡");
        if let Some(object) = value.as_object_mut() {
            object.insert("action".into(), json!("add_event"));
            object.insert(
                "payload".into(),
                json!({"event": event, "observable": event}),
            );
        }
        action = "add_event".into();
    }
    let runtime_start = state.runtime_characters.len();
    let goal_before = state.task_goal.clone();
    let mut note = apply_action(&mut state, &value);
    // 时间、天气和定时世界节拍不再驱动叙事：导演只安排场景、事件和人物。
    // 导演可能编出不在 cast 里的名字；暗线只能落在本场真实角色身上。
    let mut known_names: Vec<String> = state
        .runtime_characters
        .iter()
        .map(|character| character.name.clone())
        .collect();
    for id in &group.members {
        if let Ok(card) = api.engine.store.load_character(id) {
            known_names.push(card.name);
        }
    }
    state
        .offscreen
        .retain(|beat| known_names.iter().any(|name| name == &beat.name));
    if let Some(limit) = offscreen_limit_for(group)
        && state.offscreen.len() > limit
    {
        let drop_count = state.offscreen.len() - limit;
        state.offscreen.drain(..drop_count);
    }
    if state.task_goal != goal_before {
        state.task_goal_turn = turn;
    }
    // 导演说“来客”后，把它落成真的角色卡、演员档案和群成员。单人群场景
    // 也走这条路：加完人后 cast 会从 1 变 2，下一轮就能选中新来客发言。
    // 单聊没有群 cast，`allow_cast=false` 时不落地任何角色。
    let added_cast = if allow_cast {
        let state_for_task = state.clone();
        let materialized = api
            .blocking({
                let group = group.clone();
                move |api| {
                    let mut state = state_for_task;
                    let added =
                        materialize_cast(&api.engine.store, &group, &mut state, runtime_start);
                    Ok((state, added))
                }
            })
            .await;
        match materialized {
            Ok((next_state, added)) => {
                state = next_state;
                added
            }
            Err(err) => {
                tracing::warn!(error = %err.message, "暗场导演：来客落地任务失败");
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };
    let applied_action = state.last_actions.last().cloned().unwrap_or_default();
    let added_scenes = if allow_cast && applied_action == "add_scene" {
        let payload = value.get("payload").cloned().unwrap_or_else(|| json!({}));
        let state_for_scene = state.clone();
        let materialized = api
            .blocking({
                let group = group.clone();
                move |api| {
                    Ok(materialize_scene(
                        &api.engine.store,
                        &group,
                        &state_for_scene,
                        &payload,
                    ))
                }
            })
            .await;
        match materialized {
            Ok(Some((id, name))) => {
                if let Some(scene) = state.scenes.last_mut() {
                    scene["group_id"] = json!(id);
                }
                vec![(id, name)]
            }
            Ok(None) => Vec::new(),
            Err(err) => {
                tracing::warn!(error = %err.message, "暗场导演：新场景落地任务失败");
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };
    if !added_cast.is_empty() {
        note = note.map(|text| {
            format!(
                "{} 已加入本场景（{}），可直接点名发言。",
                text,
                added_cast
                    .iter()
                    .map(|(_, name)| name.as_str())
                    .collect::<Vec<_>>()
                    .join("、")
            )
        });
    }
    if !added_scenes.is_empty() {
        note = note.map(|text| {
            format!(
                "{} 已落地为可进入场景（{}），舞台导航里会出现新的场景入口。",
                text,
                added_scenes
                    .iter()
                    .map(|(_, name)| name.as_str())
                    .collect::<Vec<_>>()
                    .join("、")
            )
        });
    }
    let worldbook_written = if allow_cast && applied_action == "add_worldbuilding" {
        let payload = value.get("payload").cloned().unwrap_or_else(|| json!({}));
        let canon = payload
            .get("canon")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if canon {
            let materialized = api
                .blocking({
                    let group = group.clone();
                    move |api| {
                        Ok(materialize_worldbuilding(
                            &api.engine.store,
                            &group,
                            &payload,
                        ))
                    }
                })
                .await;
            match materialized {
                Ok(Some(claim)) => Some(claim),
                Ok(None) => None,
                Err(err) => {
                    tracing::warn!(error = %err.message, "暗场导演：世界观落盘任务失败");
                    None
                }
            }
        } else {
            None
        }
    } else {
        None
    };
    if let Some(claim) = worldbook_written.as_deref() {
        note = note.map(|text| format!("{text} 已写入当前世界书：{claim}。"));
    }
    if action == "close_scene" {
        state.task_status = "done".into();
    } else if task_status_of(&state) == "done" && is_director_trigger(user_input) {
        state.task_status = "active".into();
    }
    if let Some(note_text) = note.as_deref() {
        let summary = format!("{}；{}", state.memory_summary.trim(), note_text);
        state.memory_summary = clip(&summary, 600);
        state.memory_beats.push(clip(note_text, 160));
        keep_last(&mut state.memory_beats, 8);
    }
    state.next_check_turn = if task_status_of(&state) == "done" {
        turn.saturating_add(DONE_RECHECK_INTERVAL)
    } else if mode == DirectorMode::Economy {
        turn.saturating_add(ECONOMY_INTERVAL)
    } else {
        0
    };
    let note = merge_notes(state_context_note(group, &state), note);
    save_state(chat, &state);
    DirectorTurn {
        note,
        changed: true,
        added_cast,
        added_scenes,
    }
}
