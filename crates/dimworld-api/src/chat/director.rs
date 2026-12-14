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
use dimworld_llm::{ChatRequest, InMessage};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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
enum DirectorMode {
    Off,
    Economy,
    Full,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct DirectorState {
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
struct TimedBeat {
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
struct ClockState {
    name: String,
    value: u32,
    #[serde(default)]
    steps: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct RuntimeCharacter {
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
struct RunOptions<'a> {
    allow_cast: bool,
    initial_time: Option<&'a str>,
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

/// 场景来客容量按“不同名字的导演来客”计算，而不是按群成员总数：
/// 常驻演员不占来客名额，历史同名成员也不该把场景卡死。
fn director_guest_names(store: &dimworld_store::Store, group: &Group) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for member in &group.members {
        let Ok(card) = store.load_character(member) else {
            continue;
        };
        if !card.tags.iter().any(|tag| tag == DIRECTOR_GUEST_TAG) {
            continue;
        }
        if !names.iter().any(|name| name == &card.name) {
            names.push(card.name.clone());
        }
    }
    names
}

/// 把导演写进 runtime state 的临时来客落成真正的角色卡、演员档案和群成员。
///
/// `start_index` 之后新增的来客一定处理；更早的临时客只有还在本场、还在场时
/// 才补落地——这样一次落库失败（例如上次场景 cast 满）不会让角色永远消失。
fn materialize_cast(
    store: &dimworld_store::Store,
    group: &Group,
    state: &mut DirectorState,
    start_index: usize,
) -> Vec<(String, String)> {
    let mut added = Vec::new();
    if state
        .runtime_characters
        .iter()
        .all(|runtime| !runtime.character_id.trim().is_empty() || runtime.name.trim().is_empty())
    {
        return added;
    }
    let mut latest_group = match store.load_group(&group.id) {
        Ok(group) => group,
        Err(err) => {
            tracing::warn!(error = %err, group = %group.id, "暗场导演：读取群失败，来客不落地");
            return added;
        }
    };
    let mut guest_names = director_guest_names(store, &latest_group);
    if guest_names.len() >= MAX_DIRECTOR_CAST {
        tracing::info!(group = %group.id, guests = guest_names.len(), "暗场导演：场景来客已满，新来客不落地");
        // 不直接 return：同名来客仍应复用已有成员，不能因为来客满就
        // 在群外新建一张同名角色卡。
    }

    let scene_name = latest_group
        .scene_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(latest_group.name.as_str())
        .to_string();
    // 新来客不是“另一套模型”：默认沿用本场已有演员的模型/思路强度，
    // 用户之后仍可在角色检查器里单独切换。
    let (inherited_model, inherited_effort) = inherited_guest_profile(store, &latest_group);
    for index in 0..state.runtime_characters.len() {
        let runtime = state.runtime_characters[index].clone();
        if !runtime.character_id.trim().is_empty() {
            continue;
        }
        if runtime.name.trim().is_empty() {
            continue;
        }
        let runtime_name = runtime.name.trim().to_string();
        if index < start_index
            && (runtime.scene.trim() != state.scene.trim()
                || !state.present.iter().any(|name| name == &runtime_name))
        {
            continue;
        }
        // 同名来客复用已有群成员。否则每轮导演都会给“何守拙”“赵怀灯”
        // 新建一个 UUID，群成员越滚越多，前端看起来就是同一角色出现两次。
        let existing = latest_group.members.iter().find_map(|member| {
            store
                .load_character(member)
                .ok()
                .filter(|card| card.name == runtime_name)
                .map(|_| member.clone())
        });
        if let Some(id) = existing {
            state.runtime_characters[index].character_id = id;
            if !state
                .present
                .iter()
                .any(|name| name.as_str() == runtime_name)
            {
                state.present.push(runtime_name);
            }
            continue;
        }
        if guest_names.len() >= MAX_DIRECTOR_CAST {
            tracing::info!(group = %group.id, name = %runtime_name, guests = guest_names.len(), "暗场导演：场景来客已满，来客不落地");
            break;
        }
        let id = uuid::Uuid::new_v4().to_string();
        let card = CharacterCard {
            id: id.clone(),
            name: runtime.name.trim().to_string(),
            description: join_non_empty(&[
                runtime.surface_role.as_str(),
                runtime.visible_trait.as_str(),
                runtime.relationship.as_str(),
                runtime.goal.as_str(),
            ]),
            personality: join_non_empty(&[
                runtime.surface_role.as_str(),
                runtime.visible_trait.as_str(),
            ]),
            scenario: scene_name.clone(),
            creator_notes: "由暗场导演在本场景自动生成；可以在角色库里编辑或删除。".to_string(),
            tags: vec![DIRECTOR_GUEST_TAG.to_string()],
            creator: DIRECTOR_GUEST_CREATOR.to_string(),
            character_version: "1.0".to_string(),
            ..Default::default()
        };
        if let Err(err) = store.save_character_json(&card) {
            tracing::warn!(error = %err, name = %runtime.name, "暗场导演：角色卡落盘失败");
            continue;
        }
        let actor = ActorProfile {
            id: id.clone(),
            display_name: runtime.name.trim().to_string(),
            world_id: latest_group
                .world_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToString::to_string),
            auto_speak: true,
            model: inherited_model.clone(),
            reasoning_effort: inherited_effort.clone(),
            ..Default::default()
        };
        if let Err(err) = store.save_actor(&actor) {
            tracing::warn!(error = %err, name = %runtime.name, "暗场导演：演员档案落盘失败");
            let _ = store.delete_character(&id);
            continue;
        }
        if !latest_group.members.iter().any(|member| member == &id) {
            latest_group.members.push(id.clone());
        }
        latest_group
            .member_config
            .entry(id.clone())
            .or_insert_with(dimworld_domain::GroupMemberConfig::default);
        if let Err(err) = store.save_group(&latest_group) {
            tracing::warn!(error = %err, name = %runtime.name, "暗场导演：加入群成员失败");
            let _ = store.delete_actor(&id);
            let _ = store.delete_character(&id);
            continue;
        }
        state.runtime_characters[index].character_id = id.clone();
        if !state
            .present
            .iter()
            .any(|name| name.as_str() == runtime_name)
        {
            state.present.push(runtime_name.clone());
        }
        if !guest_names.iter().any(|name| name == &runtime_name) {
            guest_names.push(runtime_name.clone());
        }
        added.push((id, runtime_name));
    }
    added
}

fn join_non_empty(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("；")
}

/// 把导演的 `add_scene` 落成一个真正可进入的场景：复制当前群成员和世界，
/// 建立新群定义与 `opening` 会话，左侧场景目录刷新后就能看到它。
///
/// 这不是“改当前群的 scene_name”，而是隔壁空间：当前聊天仍留在原场景，
/// 新场景作为独立入口存在，避免把同一条聊天记录突然搬到另一个地点。
fn materialize_scene(
    store: &dimworld_store::Store,
    group: &Group,
    state: &DirectorState,
    payload: &Value,
) -> Option<(String, String)> {
    if state.scenes.len() >= MAX_DIRECTOR_SCENES {
        tracing::info!(group = %group.id, "暗场导演：场景数已满，新场景不落地");
        return None;
    }
    let scene_name = text_field(payload, "name", "").trim().to_string();
    if scene_name.is_empty() {
        return None;
    }

    let mut next = group.clone();
    next.id = uuid::Uuid::new_v4().to_string();
    // 用“时代前缀·场景名”而不是把父群名整串再拼一层，避免左侧出现
    // “穿越做勇者·地下迷宫入口·临时水泥厂施工面”这种三截长标题。
    next.name = match group.name.split_once('·') {
        Some((prefix, _)) if !scene_name.contains(prefix.trim()) => {
            format!("{}·{}", prefix.trim(), scene_name)
        }
        _ => scene_name.clone(),
    };
    next.scene_name = Some(scene_name.clone());
    next.scenario = Some(scene_scenario(group, payload));
    next.chat_id = None;
    next.chats.clear();
    next.metadata = json!({
        "dimworld_director_scene": {
            "parent_group_id": group.id,
            "created_by": DIRECTOR_GUEST_CREATOR,
        }
    });

    let saved = match store.save_group(&next) {
        Ok(group) => group,
        Err(err) => {
            tracing::warn!(error = %err, name = %scene_name, "暗场导演：新场景落盘失败");
            return None;
        }
    };

    let mut chat = ChatFile {
        header: json!({
            "user_name": "User",
            "character_name": saved.name,
            "chat_metadata": {
                "group": saved.id,
                "dimworld_director_scene": {
                    "parent_group_id": group.id,
                }
            }
        }),
        ..Default::default()
    };
    let mut intro = ChatMessage::system("场景", scene_intro(payload));
    intro.send_date = json!(current_time_ms());
    intro.extra = json!({"dimworld_director_scene_intro": true});
    chat.messages.push(intro);
    if let Err(err) = store.save_group_chat(&saved.id, "opening", &chat) {
        tracing::warn!(error = %err, name = %scene_name, "暗场导演：新场景开场会话落盘失败");
        let _ = store.delete_group(&saved.id);
        return None;
    }
    Some((saved.id, scene_name))
}

fn strip_sentence_end(text: &str) -> String {
    text.trim()
        .trim_end_matches(|ch: char| {
            matches!(
                ch,
                '。' | '；' | '，' | '！' | '？' | '.' | ';' | ',' | '!' | '?'
            )
        })
        .trim()
        .to_string()
}

fn scene_scenario(group: &Group, payload: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(base) = group
        .scenario
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        parts.push(format!("原场景：{base}"));
    }
    for (label, key) in [
        ("场景", "name"),
        ("相邻", "adjacent_to"),
        ("入口", "entrance"),
        ("出口", "exit"),
        ("道具", "prop"),
        ("感官", "sensory"),
        ("危险", "danger"),
    ] {
        let value = strip_sentence_end(&text_field(payload, key, ""));
        if !value.is_empty() {
            parts.push(format!("{label}：{value}"));
        }
    }
    clip(&parts.join("；"), 1_600)
}

fn scene_intro(payload: &Value) -> String {
    let name = strip_sentence_end(&text_field(payload, "name", "附近的新地方"));
    let entrance = strip_sentence_end(&text_field(payload, "entrance", "从当前场景可以走过去"));
    let sensory = strip_sentence_end(&text_field(payload, "sensory", ""));
    let danger = strip_sentence_end(&text_field(payload, "danger", ""));
    let mut parts = vec![format!("[场景] {name}。入口：{entrance}")];
    if !sensory.is_empty() {
        parts.push(format!("可感知：{sensory}"));
    }
    if !danger.is_empty() {
        parts.push(format!("危险：{danger}"));
    }
    clip(&parts.join("。"), 600)
}

/// 把导演确认的 canon 世界观写进当前世界书。只接受一组很短的关键词，
/// 并限制自动写入数量；失败时退回传闻注，不阻塞聊天。
fn materialize_worldbuilding(
    store: &dimworld_store::Store,
    group: &Group,
    payload: &Value,
) -> Option<String> {
    let world = group
        .world_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())?;
    let claim = text_field(payload, "claim", "").trim().to_string();
    if claim.is_empty() {
        return None;
    }
    let source = text_field(payload, "source", "暗场导演");
    let mut book = store.load_world(world).ok()?;
    if book
        .entries
        .values()
        .any(|entry| entry.content.trim() == claim)
    {
        return Some(claim);
    }
    if book.entries.len() >= MAX_DIRECTOR_WORLD_ENTRIES {
        return None;
    }
    let uid = book
        .entries
        .keys()
        .filter_map(|key| key.parse::<u64>().ok())
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    let mut entry = dimworld_domain::WorldInfoEntry {
        uid,
        key: vec![clip(&claim, 8)],
        comment: format!("暗场导演：{source}"),
        content: claim.clone(),
        constant: true,
        position: json!(0),
        order: 100,
        group: "暗场导演".into(),
        extensions: json!({"dimworld_director": true, "source": source}),
        ..Default::default()
    };
    entry.key.retain(|key| !key.trim().is_empty());
    book.entries.insert(uid.to_string(), entry);
    store.save_world(world, &book).ok()?;
    Some(claim)
}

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
        RunOptions {
            allow_cast: true,
            initial_time: None,
        },
    )
    .await
}

/// 单聊当前地点。`scene_state` 没有时回落到聊天 header 的 `scene`，
/// 旧会话和前端直接写场景名的会话都能被导演看见。
fn single_scene_name(chat: &ChatFile) -> String {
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
/// 只用于单聊账本的“时间/地点”，不改导演的完整场景前提。
fn scene_name_from_scene_text(text: &str) -> Option<String> {
    let body = text.trim().strip_prefix("[场景]").unwrap_or(text).trim();
    let head = body.split('。').next().unwrap_or(body).trim();
    if head.is_empty() {
        None
    } else {
        Some(clip(head, 80))
    }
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
fn single_premise(chat: &ChatFile, card: &CharacterCard) -> String {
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
fn single_group(card: &CharacterCard, chat: &ChatFile, chat_id: &str) -> Group {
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
    let time_of_day = chat
        .scene_state()
        .map(|scene| {
            if scene.clock_minutes > 0 {
                scene.story_time_label()
            } else {
                scene.time_of_day.trim().to_string()
            }
        })
        .unwrap_or_default();
    run_with_options(
        api,
        &group,
        chat,
        chat_id,
        user_input,
        turn,
        RunOptions {
            allow_cast: false,
            initial_time: Some(&time_of_day),
        },
    )
    .await
}

async fn run_with_options(
    api: &Arc<ApiState>,
    group: &Group,
    chat: &mut ChatFile,
    chat_id: &str,
    user_input: &str,
    turn: u32,
    options: RunOptions<'_>,
) -> DirectorTurn {
    let RunOptions {
        allow_cast,
        initial_time,
    } = options;
    let mode = mode_for_group(api, group);
    if mode == DirectorMode::Off {
        return DirectorTurn::default();
    }

    let mut state = load_state(chat);
    state.turn = turn;
    initialize(api, group, &mut state, initial_time);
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
        "time": &state.time,
        // 当前天气给导演看，免得它每轮都把同一场雨重新宣布一遍。
        "weather": chat
            .scene_state()
            .map(|scene| scene.weather)
            .unwrap_or_default(),
        // 别处记住的天气也给导演看，免得它每轮给同一座山重新下雪。
        "weather_by_location": chat
            .scene_state()
            .map(|scene| scene.location_weather)
            .unwrap_or_default(),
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

    let mut system = if allow_cast {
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
    if !chat.settings().story_time_enabled {
        system.push_str(
            "\n\n【本会话未启用故事时间】不要写 time_advance_minutes，也不要排 timed_beats；不要给玩家报具体日期或钟点。时间只作为模糊背景（天亮、入夜、过了一会儿），剧情按场景、事件和人物选择推进。",
        );
    }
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
    for attempt in 0..2 {
        let mut attempt_messages = messages.clone();
        if attempt > 0 {
            attempt_messages.push(InMessage::new(
                "user",
                "上一次没有返回可解析的 JSON。现在只输出一个 JSON 对象，不要 markdown，不要解释，reason 不超过 30 字。",
            ));
        }
        match ask_model(api, attempt_messages, max_tokens).await {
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
    let time_before = state.time.clone();
    let mut note = apply_action(&mut state, &value);
    // 故事时钟是唯一时间：导演想推时间只能用分钟数，`state_patch.time` 只当
    // 没有时钟的旧会话的兜底描述。否则群聊里会出现“导演说午后、场景说深夜”两套时间。
    // 关闭故事时间时整段跳过：不推进、不报时，剧情只按场景和事件走。
    let story_time = chat.settings().story_time_enabled;
    if story_time && sync_story_clock(chat, &mut state, &value).is_some() {
        tracing::debug!(
            from = %time_before,
            to = %state.time,
            "导演推进了故事时钟"
        );
    }
    mirror_clock_label(chat, &mut state);
    // 天气是叙事状态，不是随机气象：导演可以按剧情改，代码只负责保存。
    if let Some(weather) = apply_weather(chat, &value) {
        tracing::debug!(weather = %weather, "导演改了天气");
    }
    for change in apply_weather_at(chat, &value) {
        tracing::debug!(change = %change, "导演改了别处的天气");
    }
    // 排“到点必发生”的世界节拍：只有已经建立故事时钟的会话才排，
    // 否则没有时间基准，节拍会被立刻触发或永远不触发。
    if story_time
        && let Some(scene) = chat.scene_state()
        && scene.clock_minutes > 0
    {
        let now_minutes = scene.story_clock();
        let location = scene.location.clone();
        schedule_beats(&mut state, &value, now_minutes, &location);
    }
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

fn mode(api: &ApiState) -> DirectorMode {
    if !api.director_enabled {
        return DirectorMode::Off;
    }
    parse_mode(&api.director_mode)
}

/// 单个群可以在 `metadata.dimworld_director_mode` 里覆盖全局导演档位，
/// 用于“主线群开 full、测试群省钱”的场景；没配置时沿用全局。
fn mode_for_group(api: &ApiState, group: &Group) -> DirectorMode {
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

fn parse_mode(raw: &str) -> DirectorMode {
    match raw.trim().to_ascii_lowercase().as_str() {
        "full" | "quality" => DirectorMode::Full,
        "off" | "none" | "0" => DirectorMode::Off,
        "economy" | "eco" | "cheap" => DirectorMode::Economy,
        // 没显式选模式时先走省钱档；要完整记忆再显式设 full。
        _ => DirectorMode::Economy,
    }
}

/// 每群暗线条数上限；默认沿用导演模块的全局上限。
fn offscreen_limit_for(group: &Group) -> Option<usize> {
    group
        .metadata
        .get("dimworld_offscreen_limit")
        .and_then(Value::as_u64)
        .map(|value| (value as usize).clamp(1, MAX_OFFSCREEN_BEATS))
}

fn task_status_of(state: &DirectorState) -> &str {
    match state.task_status.as_str() {
        "done" | "idle" | "active" => state.task_status.as_str(),
        _ => "active",
    }
}

fn should_run(mode: DirectorMode, state: &DirectorState, turn: u32, user_input: &str) -> bool {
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
fn should_refresh_goal(input: &str) -> bool {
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

fn is_director_trigger(input: &str) -> bool {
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

fn mode_note(mode: DirectorMode) -> &'static str {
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

fn state_payload(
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

fn bootstrap_memory(group: &Group, recent: &[Value]) -> String {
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

/// 当前已落盘的用户轮次。群聊在用户消息写入后调用；`/generate` 在写入前调用时要加 1。
pub(crate) fn current_turn(chat: &ChatFile) -> u32 {
    chat.messages
        .iter()
        .filter(|message| message.is_user)
        .count() as u32
}

fn initialize(
    api: &ApiState,
    group: &Group,
    state: &mut DirectorState,
    initial_time: Option<&str>,
) {
    if state.scene.trim().is_empty() {
        state.scene = group
            .scene_name
            .clone()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| group.name.clone());
    }
    if state.time.trim().is_empty() || state.time.trim() == "未标注" {
        // 场景名通常自带“清晨/第一夜/黎明前”这类时间锚点。只有真实场景名
        // 才拿来兜底；单聊没有地点时不要把“未标注”或群名写成时间。
        let scene = state.scene.trim();
        state.time = initial_time
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                if scene.is_empty() || scene == "未标注" || scene == group.name {
                    "未标注".into()
                } else {
                    scene.to_string()
                }
            });
    }
    if state.present.is_empty() {
        for id in &group.members {
            if let Ok(card) = api.engine.store.load_character(id)
                && !state.present.contains(&card.name)
            {
                state.present.push(card.name);
            }
        }
    }
    // 旧状态没有 scene 字段；按当前场景补上，避免同一场景又塞一个临时角色。
    let scene = state.scene.clone();
    for character in &mut state.runtime_characters {
        if character.scene.trim().is_empty() {
            character.scene = scene.clone();
        }
    }
    drop_stale_runtime_present(state);
}

/// 导演推进故事时钟：只认 `time_advance_minutes`，一次最多七天。
/// 返回的 `ClockShift` 只用于日志/调试，落地的是 `SceneState.clock_minutes`。
fn sync_story_clock(
    chat: &mut ChatFile,
    state: &mut DirectorState,
    value: &Value,
) -> Option<dimworld_domain::ClockShift> {
    let minutes = value
        .get("time_advance_minutes")
        .and_then(Value::as_u64)
        .map(|minutes| minutes.clamp(1, 10_080) as u32)?;
    let mut scene = chat.scene_state().unwrap_or_default();
    let shift = scene.advance_story_clock(minutes);
    scene.updated_at_ms = dimworld_store::current_time_ms();
    chat.set_scene_state(&scene);
    state.time = scene.story_time_label();
    // 导演自己把时间推过了节拍点，也要当场触发，不能等下一次换场。
    fire_due_beats_into(chat, state);
    Some(shift)
}

const MAX_PENDING_BEATS: usize = 6;
/// 排期最多看七天；再远的世界事件，到那一步再说，记忆也留不住。
const MAX_BEAT_AHEAD_MINUTES: u64 = 7 * 24 * 60;

/// 天气由导演按剧情改，只收短句。`null`/空串表示“没变”，不是放晴——
/// 模型会把可选字段默认写成 null，若把 null 当放晴，天气每轮都会被清掉。
/// 真要放晴就写「放晴」这样的短句。
fn apply_weather(chat: &mut ChatFile, value: &Value) -> Option<String> {
    let weather = value
        .get("weather")?
        .as_str()
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    if weather.is_empty() || weather.chars().count() > 40 {
        return None;
    }
    let mut scene = chat.scene_state().unwrap_or_default();
    let place = scene.location.trim().to_string();
    if scene.weather.trim() == weather
        && (place.is_empty() || scene.weather_at(&place) == Some(weather.as_str()))
    {
        return None;
    }
    scene.set_weather_at(&place, &weather);
    scene.updated_at_ms = dimworld_store::current_time_ms();
    chat.set_scene_state(&scene);
    Some(weather)
}

/// 玩家不在的地方变天：`weather_at: [{location, weather}]`，一次最多 3 条。
/// 只写地点表，不动当前场景；玩家之后走到那里才会看见。
fn apply_weather_at(chat: &mut ChatFile, value: &Value) -> Vec<String> {
    let Some(items) = value.get("weather_at").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut changed = Vec::new();
    let mut scene = chat.scene_state().unwrap_or_default();
    for item in items.iter().take(3) {
        let location = item
            .get("location")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let weather = item
            .get("weather")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if location.is_empty() || weather.is_empty() || weather.chars().count() > 40 {
            continue;
        }
        if scene.weather_at(location) == Some(weather) {
            continue;
        }
        scene.set_weather_at(location, weather);
        changed.push(format!("{location}：{weather}"));
    }
    if changed.is_empty() {
        return changed;
    }
    scene.updated_at_ms = dimworld_store::current_time_ms();
    chat.set_scene_state(&scene);
    changed
}

/// 导演排“到点必然发生”的世界节拍。只认相对分钟数，绝对时刻由代码算，
/// 免得模型算错日期。文本在排期时一次写好，触发时零调用。
/// `location` 是排期时玩家所在的地点，用来保证触发时不会跨地点串线。
fn schedule_beats(state: &mut DirectorState, value: &Value, now_minutes: u64, location: &str) {
    let Some(items) = value.get("timed_beats").and_then(Value::as_array) else {
        return;
    };
    let location = location.trim();
    for item in items.iter().take(3) {
        let offset = item
            .get("in_minutes")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let text = item
            .get("text")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if offset == 0 || text.is_empty() {
            continue;
        }
        let at_minutes = now_minutes.saturating_add(offset.min(MAX_BEAT_AHEAD_MINUTES));
        if state
            .pending_beats
            .iter()
            .any(|beat| beat.at_minutes == at_minutes && beat.text == text)
        {
            continue;
        }
        state.pending_beats.push(TimedBeat {
            at_minutes,
            text: clip(text, 120),
            location: location.to_string(),
            weather: item
                .get("weather")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| clip(value, 40)),
        });
    }
    state.pending_beats.sort_by_key(|beat| beat.at_minutes);
    state.pending_beats.truncate(MAX_PENDING_BEATS);
}

fn take_due_beats(state: &mut DirectorState, now_minutes: u64) -> Vec<TimedBeat> {
    let (due, rest): (Vec<TimedBeat>, Vec<TimedBeat>) = state
        .pending_beats
        .drain(..)
        .partition(|beat| beat.at_minutes <= now_minutes);
    state.pending_beats = rest;
    for beat in &due {
        state.events.push(beat.text.clone());
    }
    due
}

/// 把已经到点的节拍落地：玩家还在原地就写进场景“最近发生”；人已经不在了，
/// 就只写进那个地点的本地摘要，等玩家回去时才可能知道。
fn fire_due_beats_into(chat: &mut ChatFile, state: &mut DirectorState) -> Vec<String> {
    let Some(mut scene) = chat.scene_state() else {
        return Vec::new();
    };
    if scene.clock_minutes == 0 {
        return Vec::new();
    }
    let due = take_due_beats(state, scene.clock_minutes);
    if due.is_empty() {
        return Vec::new();
    }
    let current = scene.location.trim().to_string();
    let mut fired = Vec::new();
    for beat in due {
        // 两边都有地点时按 same_place 比；一边为空就只认同为空。
        // 这样“排期时还没地点”的节拍，在玩家换到有名字的新地点后不会
        // 被当成“这里发生的事”塞进新场景。
        let here = if beat.location.trim().is_empty() || current.is_empty() {
            beat.location.trim().is_empty() && current.is_empty()
        } else {
            crate::scene::same_place(&beat.location, &current)
        };
        if here {
            scene.recent_events.push(clip(&beat.text, 120));
            // 节拍本身就是天气变化时，到点这一刻天气跟着改。
            if let Some(weather) = beat.weather.as_deref().map(str::trim)
                && !weather.is_empty()
            {
                let place = current.clone();
                scene.set_weather_at(&place, weather);
            }
        } else if !beat.location.trim().is_empty() {
            // 玩家不在的地方也会变天：先把天气记到那个地点，等玩家走到
            // 那里时自然看见；当前场景的天气不动。
            if let Some(weather) = beat.weather.as_deref().map(str::trim)
                && !weather.is_empty()
            {
                let place = beat.location.clone();
                scene.set_weather_at(&place, weather);
            }
            // 只按地点保存，不写进当前场景：换到酒馆不能“看见”码头灯灭。
            let existing = scene.location_summary(&beat.location).unwrap_or("").to_string();
            let covered = scene.location_summary_count(&beat.location);
            let merged = if existing.is_empty() {
                beat.text.clone()
            } else {
                format!("{existing}\n{}", beat.text)
            };
            let merged: String = merged
                .chars()
                .rev()
                .take(600)
                .collect::<Vec<char>>()
                .into_iter()
                .rev()
                .collect();
            scene.set_location_summary(&beat.location, &merged, covered);
        }
        fired.push(beat.text);
    }
    if scene.recent_events.len() > 20 {
        let drop = scene.recent_events.len() - 20;
        scene.recent_events.drain(..drop);
    }
    scene.updated_at_ms = dimworld_store::current_time_ms();
    chat.set_scene_state(&scene);
    fired
}

/// 任何时间推进之后调用：到点的世界节拍立即落地。返回本轮触发的文本。
pub(crate) fn drain_due_beats(chat: &mut ChatFile) -> Vec<String> {
    if !chat.settings().story_time_enabled {
        return Vec::new();
    }
    let mut state = load_state(chat);
    if state.pending_beats.is_empty() {
        return Vec::new();
    }
    let fired = fire_due_beats_into(chat, &mut state);
    if !fired.is_empty() {
        save_state(chat, &state);
    }
    fired
}

/// 只读的“世界时刻表”：给 scene.read 和调试看，不改状态。
pub(crate) fn pending_beats_view(chat: &ChatFile) -> Vec<Value> {
    load_state(chat)
        .pending_beats
        .into_iter()
        .map(|beat| {
            let day = beat.at_minutes / 1440 + 1;
            let minute_of_day = beat.at_minutes % 1440;
            json!({
                "at_minutes": beat.at_minutes,
                "at": format!("第 {day} 天 {:02}:{:02}", minute_of_day / 60, minute_of_day % 60),
                "location": beat.location,
                "weather": beat.weather,
                "text": beat.text,
            })
        })
        .collect()
}

/// 有时钟时，导演状态里的 `time` 永远是时钟标签的镜像；没有时钟的旧会话保持原样。
fn mirror_clock_label(chat: &ChatFile, state: &mut DirectorState) {
    if let Some(scene) = chat.scene_state()
        && scene.clock_minutes > 0
    {
        state.time = scene.story_time_label();
    }
}

fn director_system_prompt() -> &'static str {
    r#"你是《次元世界》的暗场导演。你不直接对玩家说话，只决定“下一拍舞台要不要变”。

你的目标：让世界更真实、更有连续剧情、更可探索；在玩家需要时主动铺事件、地点、人物和世界观，但不替玩家做决定，也不抢当前角色的对白。

每轮只选一个动作：
- no_op：舞台稳定，当前对话可以自己继续。
- add_event：加一个可被五感察觉的事件，不加人。
- add_character：加一个临时来客，必须与在场角色有关系。
- add_scene：开一个与当前地点相邻的可进入空间；会落成左侧可见的新场景。
- add_worldbuilding：加一条地方知识；canon=false 是传闻，canon=true 才写入世界书。
- reveal_clue：让一条已有线索通过某个人/物/现象露出来。
- advance_clock：推进一条势力时钟一格，先给征兆再给后果。
- close_scene：这一幕收束，给下一个钩子。

硬规则：
1. no_op 只用于稳定场景，不是默认偷懒。玩家给出明确动作、目标、地点、人物需求，或连续两轮 no_op 且场景已经用尽时，必须至少推进一个可观察变化。
2. 一次最多新增一个主要东西；新角色/新场景/新世界观之后至少冷却 2 轮。
3. 优先级：能 no_op 就不硬加；但玩家明确说“去/找/查看/离开/见某人/推进时间”时，优先 add_scene、add_character、reveal_clue 或 add_event，不要只回 no_op。
4. 新角色必须有：名字、表面身份、一个可见特征、目的、秘密、与至少一个在场角色的关系、入场方式、离场条件。不能抢三名主演的戏。
5. 新场景必须与当前地点相邻，有入口、出口、一个可互动道具、一个感官细节、一个危险或代价。
6. 新世界观默认只能是“传闻/假说”，不能改写已定事实；只有确实要成为世界设定时才填 payload.canon=true，代码会把它写入当前世界书。一次最多写一条，且不能与已有世界书冲突。
7. 不能说出核心真相；只能给可观察迹象、错误答案或代价。
8. 不要重复最近 3 轮已经加过的东西。
9. 玩家说“如果/假如/要不要/会不会”时，是在假设，不是已经拖延；不要因为假设推进时钟。只有玩家明确选择留下、不走、继续等，才推进。
10. 同一场景最多新增 1 个有名字的角色；只有玩家明确点名要找第二个，才允许例外。
11. 只要动作改变了时间、在场人物或场景，就必须在 state_patch 里写清楚；真的要让时间往前走，用 time_advance_minutes（分钟），代码会把它落到全场唯一的时钟上。state_patch.time 只给旧会话当描述用，不要用它偷偷改时间。
12. 写具体动作、声音、物件、代价，不写“气氛凝固”“仿佛时间静止”“命运的齿轮”这类套话。每条变化都要有因，有可验证的后果。如果这一拍不处理会失去什么，在 state_patch.stakes 写一句具体代价（例如“钥匙到手，门闩撑不过两下”“巡夜人记下你的脸”）。
13. 只输出 JSON，不要 markdown，不要解释 JSON 之外的内容。
14. 当前 goal 是滚动目标。玩家提出新目标时，在 state_patch.task_goal 写一句短目标；不要把第一句寒暄永远当成目标。
15. add_scene 会真正创建一个可进入场景；只有玩家愿意走过去、或当前空间已经用尽时才用。不要连续两轮 add_scene。
16. 你的“全局”只能是舞台事实的全局：在场、地点、时间、公开发生的事、可见物件。不得读取、引用或推断任何角色的私有记忆、内心、秘密或未说出口的反应；add_character 的 secret 只作为幕后约束，不能直接写进场景。
17. 世界不能只围着玩家转。每轮在 offscreen 里给 0–3 个“这一拍没开口、也没被点名”的角色写暗线：他做了什么、下一步打算什么。只写可观察动作、选择或准备，不写内心独白；不改变时间、地点、在场和公开账本；不替玩家做决定。没有合适人选就输出空数组。
18. offscreen 的 name 必须与 members 里的名字完全一致；同一角色每轮最多一条，不要重复上一轮已经写过的动作。这些内容只有该角色自己下次开口时知道，其他角色和玩家都不知道。
19. timed_beats 只排“到点必然发生、和玩家此刻是否行动无关”的世界事件：换岗、宵禁、潮汐、钟声、巡逻队经过。文本必须写成可观察的具体事件，不写内心、不写玩家反应。in_minutes 用相对分钟（1 到 10080），最多一次排 3 条，也不要重复已经排过的。玩家能改变结果的事不要排成节拍，交给 add_event。
20. 天气归你管，你是这个世界的天道：只有天气真的变了才写 weather（1 到 16 字，如「细雨转急」「起了白雾」「雪停了」），没变就省略，不要每轮重复同一场雨。同一场天气要维持住：同一地点、没有换场、没有跨过 30 分钟、没有剧情转折或节拍到点，就不要改，至少维持 3 拍；天气是背景，不是每拍都要升级的主角，也不能拿天气代替剧情推进。写可感知的天气，不写比喻长句，不替玩家写感受。放晴也要写出来（如「放晴」「云开」），不要用 null 表示；没变就整个字段省略。天气按地点记住：玩家换到别处时会恢复当地上次的天气，所以不要给新地点凭空编一场雨。要让玩家不在的地方变天（山里下雪、城里晴、海上起雾），用 weather_at 写地点和天气，一次最多 3 条，只写地点表，不动当前场景。要「到点起雾/转雨」，把 weather 放进 timed_beats 那一条，到点由代码改；玩家不在那个地点时，也只改那个地方的天气。天气要服从季节、地点和已有设定：海边不会突然下雪，地窖里看不见雨。

输出格式：
{
  "action": "no_op|add_event|add_character|add_scene|add_worldbuilding|reveal_clue|advance_clock|close_scene",
  "reason": "一句话，为什么现在动/不动",
  "visibility": "player_senses|character_line|environment",
  "time_advance_minutes": 0,
  "weather": "可选，天气真的变了才写，如：细雨转急；放晴写：放晴；没变省略",
  "weather_at": [
    {"location": "玩家不在的地点", "weather": "那里的天气，如：大雪"}
  ],
  "timed_beats": [
    {"in_minutes": 90, "text": "九十个自然分钟后必然发生的可观察事件", "weather": "可选，这条节拍本身是天气变化时写"}
  ],
  "payload": {},
  "offscreen": [
    {"name": "没开口的角色名", "action": "他这一拍做了什么", "intent": "下一步打算"}
  ],
  "state_patch": {
    "time": "可选，仅旧会话（尚无故事时钟）用的时间描述",
    "scene": "可选，新的当前场景名；add_scene 不要用它搬当前聊天",
    "task_goal": "可选，玩家目标变化时更新当前目标",
    "stakes": "可选，这一拍不处理会失去什么；写具体代价，不写抽象气氛",
    "present_add": ["可选，新进场人物"],
    "present_remove": ["可选，离场人物"]
  }
}

payload 按动作填写：
- no_op: {}
- add_event: {"event":"...","observable":"...","pressure":"..."}
- add_character: {"name":"...","surface_role":"...","visible_trait":"...","goal":"...","secret":"...","relationship":"...","entrance":"...","exit_condition":"..."}
- add_scene: {"name":"...","adjacent_to":"...","entrance":"...","exit":"...","prop":"...","sensory":"...","danger":"..."}
- add_worldbuilding: {"claim":"...","source":"...","canon":false}
- reveal_clue: {"clue":"...","carrier":"...","evidence":"..."}
- advance_clock: {"clock":"...","step":1,"omen":"...","consequence":"..."}
- close_scene: {"outcome":"...","next_hook":"..."}"#
}

fn member_lines(api: &ApiState, group: &Group, max_chars: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for id in &group.members {
        if let Ok(card) = api.engine.store.load_character(id) {
            let goal = api
                .engine
                .store
                .load_actor(id)
                .ok()
                .map(|actor| actor.goal.trim().to_string())
                .filter(|goal| !goal.is_empty())
                .unwrap_or_default();
            if goal.is_empty() {
                lines.push(format!(
                    "{}：{}",
                    card.name,
                    clip(&card.description, max_chars)
                ));
            } else {
                lines.push(format!(
                    "{}：{}｜长期目标：{}",
                    card.name,
                    clip(&card.description, max_chars),
                    clip(&goal, 80)
                ));
            }
        }
    }
    lines
}

#[cfg(test)]
fn recent_turns(chat: &ChatFile, limit: usize) -> Vec<Value> {
    recent_turns_clipped(chat, limit, 420)
}

fn recent_turns_clipped(chat: &ChatFile, limit: usize, max_chars: usize) -> Vec<Value> {
    let start = chat.messages.len().saturating_sub(limit);
    chat.messages[start..]
        .iter()
        .filter(|m| {
            !m.is_hidden()
                && m.extra.get("visibility").and_then(Value::as_str) != Some("private")
                && !m.mes.trim().is_empty()
        })
        .map(|m| {
            json!({
                "who": if m.is_user { "玩家" } else if m.is_system { "旁白" } else { m.name.as_str() },
                "text": clip(&m.mes, max_chars),
            })
        })
        .collect()
}

fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn merge_notes(context: Option<String>, action: Option<String>) -> Option<String> {
    match (context, action) {
        (Some(context), Some(action)) => Some(format!("{context}\n{action}")),
        (Some(context), None) => Some(context),
        (None, action) => action,
    }
}

fn clear_runtime_present(state: &mut DirectorState) {
    let runtime: Vec<String> = state
        .runtime_characters
        .iter()
        .map(|character| character.name.clone())
        .collect();
    state
        .present
        .retain(|name| !runtime.iter().any(|runtime_name| runtime_name == name));
}

fn drop_stale_runtime_present(state: &mut DirectorState) {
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

/// 开场场景是静态的，导演改过时间/地点/在场人之后，演员如果看不到这些变化，
/// 就会继续按“出发日清晨”说话。这里把已经漂移的状态压成一条短注，哪怕本轮
/// 导演选择 no_op 也一起给当前发言者。
fn state_context_note(group: &Group, state: &DirectorState) -> Option<String> {
    let anchor = group
        .scene_name
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(group.name.as_str());
    let mut parts = Vec::new();
    if !state.time.trim().is_empty() && state.time.trim() != anchor {
        parts.push(format!("当前时间：{}", state.time.trim()));
    }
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
            "[暗场] {}。只按这个状态演，不要倒回开场的时间/场景。",
            parts.join("；")
        ))
    }
}

async fn ask_model(
    api: &ApiState,
    messages: Vec<InMessage>,
    max_tokens: u32,
) -> Result<(String, Option<dimworld_llm::ChatUsage>), String> {
    let request = ChatRequest {
        model: super::ensemble::actor_model(),
        messages,
        temperature: 0.65,
        top_p: 0.95,
        max_tokens: Some(max_tokens),
        frequency_penalty: 0.0,
        presence_penalty: 0.0,
        top_k: None,
        min_p: 0.0,
        repetition_penalty: 1.0,
        dynatemp_range: 0.0,
        dynatemp_exponent: 1.0,
        logit_bias: Default::default(),
        reasoning_effort: Some("none".to_string()),
        stop: vec![],
        tools: vec![],
    };
    let model = Arc::clone(&api.engine.model);
    let result = tokio::time::timeout(std::time::Duration::from_secs(180), async move {
        let mut stream = model
            .stream_chat(request)
            .await
            .map_err(|err| err.to_string())?;
        let mut out = String::new();
        let mut reasoning = String::new();
        let mut usage = None;
        while let Some(item) = stream.next().await {
            match item {
                Ok(ChatDelta::Content(text)) => out.push_str(&text),
                Ok(ChatDelta::Reasoning(text)) => reasoning.push_str(&text),
                Ok(ChatDelta::Usage(value)) => usage = Some(value),
                Ok(ChatDelta::ToolCall(_)) => {}
                Err(err) => return Err(err.to_string()),
            }
        }
        // 有的本地推理模型把整段判断都放进 reasoning，正文为空。导演只需要
        // 一个 JSON，正文为空时把 reasoning 交给上层解析，能救回一部分回合。
        if out.trim().is_empty() {
            out = reasoning;
        }
        Ok((out, usage))
    })
    .await;
    match result {
        Ok(result) => result,
        Err(_) => Err("导演请求超时".into()),
    }
}

pub(crate) fn parse_json(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if let Ok(value) = serde_json::from_str(trimmed) {
        return Some(value);
    }
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end <= start {
        return None;
    }
    let candidate = &trimmed[start..=end];
    if let Ok(value) = serde_json::from_str(candidate) {
        return Some(value);
    }
    // 模型常在 reason 字符串里直接换行，严格 JSON 会拒绝；只修字符串内的
    // 裸控制字符，不碰结构，避免把合法转义改坏。
    serde_json::from_str(&escape_raw_json_controls(candidate)).ok()
}

fn escape_raw_json_controls(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_string = false;
    let mut escaped = false;
    for ch in input.chars() {
        if in_string {
            if escaped {
                out.push(ch);
                escaped = false;
            } else {
                match ch {
                    '\\' => {
                        out.push(ch);
                        escaped = true;
                    }
                    '"' => {
                        out.push(ch);
                        in_string = false;
                    }
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
                    _ => out.push(ch),
                }
            }
        } else {
            out.push(ch);
            if ch == '"' {
                in_string = true;
            }
        }
    }
    out
}

fn load_state(chat: &ChatFile) -> DirectorState {
    chat.header
        .pointer(&format!("/chat_metadata/{DIRECTOR_STATE_KEY}"))
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default()
}

fn chat_metadata(chat: &mut ChatFile) -> &mut serde_json::Map<String, Value> {
    if !chat.header.is_object() {
        chat.header = json!({ "chat_metadata": {} });
    }
    let header = chat.header.as_object_mut().expect("header 已确保为对象");
    let metadata = header.entry("chat_metadata").or_insert_with(|| json!({}));
    if !metadata.is_object() {
        *metadata = json!({});
    }
    metadata
        .as_object_mut()
        .expect("chat_metadata 已确保为对象")
}

fn save_state(chat: &mut ChatFile, state: &DirectorState) {
    chat_metadata(chat).insert(
        DIRECTOR_STATE_KEY.into(),
        serde_json::to_value(state).unwrap_or_else(|_| json!({})),
    );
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
fn last_public_speaker_turn(chat: &ChatFile, actor_name: &str) -> Option<u32> {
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
            "你离场这几拍已经做过：{trail}。时间没有停，别人也在动。"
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

fn is_addition(action: &str) -> bool {
    matches!(action, "add_character" | "add_scene" | "add_worldbuilding")
}

fn apply_action(state: &mut DirectorState, value: &Value) -> Option<String> {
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

    if let Some(time) = patch.get("time").and_then(Value::as_str)
        && !time.trim().is_empty()
    {
        state.time = time.trim().to_string();
    }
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

fn trim_state(state: &mut DirectorState) {
    keep_last(&mut state.events, 10);
    keep_last(&mut state.rumors, 8);
    keep_last(&mut state.scenes, 8);
    keep_last(&mut state.clues, 8);
    keep_last(&mut state.clocks, 6);
    keep_last(&mut state.runtime_characters, 8);
    keep_last(&mut state.offscreen, MAX_OFFSCREEN_BEATS);
}

fn keep_last<T>(items: &mut Vec<T>, max: usize) {
    if items.len() > max {
        items.drain(0..items.len() - max);
    }
}

fn text_field(value: &Value, key: &str, fallback: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::continuity::SceneLedger;

    #[test]
    fn parse_json_accepts_code_fence() {
        let text = "```json\n{\"action\":\"no_op\"}\n```";
        let value = parse_json(text).expect("应该能剥掉代码围栏");
        assert_eq!(value["action"], "no_op");
    }

    #[test]
    fn parse_json_repairs_raw_newlines_in_string() {
        let text = "{\n  \"action\": \"add_scene\",\n  \"reason\": \"玩家要去\n水泥厂\",\n  \"payload\": {\"name\": \"水泥厂\"}\n}";
        let value = parse_json(text).expect("应该修掉字符串里的裸换行");
        assert_eq!(value["action"], "add_scene");
        assert_eq!(value["payload"]["name"], "水泥厂");
        assert!(value["reason"].as_str().unwrap().contains("水泥厂"));
    }

    #[test]
    fn group_metadata_can_limit_offscreen_and_parse_mode() {
        let group = Group {
            metadata: json!({
                "dimworld_director_mode": "full",
                "dimworld_offscreen_limit": 2
            }),
            ..Default::default()
        };
        assert_eq!(offscreen_limit_for(&group), Some(2));
        assert_eq!(parse_mode("economy"), DirectorMode::Economy);
        assert_eq!(parse_mode("off"), DirectorMode::Off);
        assert_eq!(parse_mode("full"), DirectorMode::Full);
    }

    #[test]
    fn scene_intro_does_not_double_sentence_period() {
        let intro = scene_intro(&json!({
            "name": "水泥厂",
            "entrance": "从牌后绕过去。",
            "sensory": "石灰粉味呛鼻。",
            "danger": "支护木裂开。"
        }));
        assert!(intro.contains("入口：从牌后绕过去。可感知"));
        assert!(!intro.contains("。。"));
    }

    #[test]
    fn add_event_note_does_not_double_period() {
        let mut state = DirectorState::default();
        let note = apply_action(
            &mut state,
            &json!({
                "action": "add_event",
                "payload": {
                    "event": "桥下响了一声。",
                    "observable": "井水在荡。"
                }
            }),
        )
        .expect("add_event 应该产生舞台注");
        assert!(note.contains("井水在荡。事件：桥下响了一声。"));
        assert!(!note.contains("。。"));
    }

    #[test]
    fn director_prompt_keeps_private_memory_off_stage() {
        let prompt = director_system_prompt();
        assert!(prompt.contains("舞台事实"));
        assert!(prompt.contains("私有记忆"));
        assert!(prompt.contains("内心"));
        assert!(prompt.contains("不能直接写进场景"));
    }

    #[test]
    fn director_prompt_keeps_weather_in_the_background() {
        let prompt = director_system_prompt();
        assert!(prompt.contains("至少维持 3 拍"));
        assert!(prompt.contains("不能拿天气代替剧情推进"));
        assert!(prompt.contains("weather_at"));
    }

    #[test]
    fn single_ledger_uses_chat_scene_and_persists() {
        let card = CharacterCard {
            id: "xiuxian_shen".into(),
            name: "沈照微".into(),
            scenario: "【丹房炸炉】旧卡片场景".into(),
            ..Default::default()
        };
        let mut chat = ChatFile::default();
        chat.messages.push(ChatMessage::system(
            "场景",
            "[场景] 夜，灯楼后·旧丹房。炉盖错开一寸。",
        ));
        chat.messages.push(ChatMessage::user("玩家", "门外有人。"));
        let note = prepare_single_ledger(&mut chat, &card, "single-ledger-test", "门外有人。", 2)
            .expect("单聊应生成软账本");
        assert!(
            note.contains("旧丹房"),
            "账本应读到聊天场景，而不是卡片旧场景"
        );
        assert!(note.contains("不要求逐条回答"));
        assert!(
            SceneLedger::load(&chat).is_some(),
            "软账本必须写回聊天 header，下一轮还能读到"
        );
    }

    #[test]
    fn story_pressure_note_carries_goal_clock_and_clue() {
        let mut state = DirectorState {
            task_goal: "巡夜人已到门外，半盏茶内要决定开不开门".into(),
            clocks: vec![ClockState {
                name: "巡夜搜查".into(),
                value: 3,
                steps: vec![],
            }],
            clues: vec!["有人比玩家先一步进过丹房".into()],
            stakes: "门闩撑不过两下，钥匙一到就能进来".into(),
            ..Default::default()
        };
        let mut chat = ChatFile::default();
        save_state(&mut chat, &state);
        let note = story_pressure_note(&chat).expect("有目标/时钟/线索时应生成压力注");
        assert!(note.contains("巡夜人已到门外"));
        assert!(note.contains("巡夜搜查 3/3"));
        assert!(note.contains("有人比玩家先一步进过丹房"));
        assert!(note.contains("这一拍不处理的代价"));
        assert!(note.contains("门闩撑不过两下"));
        assert!(note.contains("不能当没发生"));
        state.task_goal.clear();
        state.clocks.clear();
        state.clues.clear();
        state.stakes.clear();
        save_state(&mut chat, &state);
        assert!(story_pressure_note(&chat).is_none());
    }

    #[test]
    fn private_question_does_not_replace_active_goal() {
        assert!(!should_refresh_goal("你刚才手抖了。是怕他们，还是怕我？"));
        assert!(!should_refresh_goal("你叫什么名字？"));
        assert!(should_refresh_goal("炉子怎么办？"));
        assert!(should_refresh_goal("我要走了。"));
        assert!(should_refresh_goal("外面的人在取钥匙。"));
    }

    #[test]
    fn single_premise_prefers_scene_system_over_card_scenario() {
        let mut chat = ChatFile::default();
        chat.messages.push(ChatMessage::system(
            "场景",
            "[场景] 夜，灯楼后·旧丹房。炉盖错开一寸。",
        ));
        let card = CharacterCard {
            scenario: "【丹房炸炉】旧的卡片场景".into(),
            ..Default::default()
        };
        assert_eq!(
            single_premise(&chat, &card),
            "[场景] 夜，灯楼后·旧丹房。炉盖错开一寸。"
        );
        assert_eq!(single_scene_name(&chat), "夜，灯楼后·旧丹房");
        chat.header = json!({"scene": "灯楼后·旧丹房"});
        assert_eq!(single_scene_name(&chat), "灯楼后·旧丹房");
    }

    #[test]
    fn offscreen_world_tick_turns_intent_into_action_when_director_skips_a_turn() {
        let mut chat = ChatFile::default();
        chat.header = json!({
            "chat_metadata": {
                "dimworld_director": {
                    "turn": 3,
                    "offscreen": [{
                        "name": "赵怀灯",
                        "action": "在门外等到换岗",
                        "intent": "去买通守门人",
                        "turn": 3,
                        "history": []
                    }]
                }
            }
        });
        advance_offscreen(&mut chat, &[], 5);
        let state = load_state(&chat);
        let beat = state
            .offscreen
            .iter()
            .find(|beat| beat.name == "赵怀灯")
            .expect("暗线应还在");
        assert_eq!(beat.action, "去买通守门人");
        assert_eq!(beat.ticks, 1);
        assert!(beat.history.iter().any(|line| line == "在门外等到换岗"));
        let note = offscreen_for(&chat, "赵怀灯").expect("回来时应能看到离场前情");
        assert!(note.contains("去买通守门人"));
        assert!(note.contains("离场这几拍"));
        assert!(
            note.contains("别人看得见的痕迹"),
            "回场这一拍要先落可见痕迹：{note}"
        );
    }

    #[test]
    fn director_prompt_and_state_carry_offscreen_beats() {
        let prompt = director_system_prompt();
        assert!(prompt.contains("offscreen"));
        assert!(prompt.contains("没开口"));
        let mut state = DirectorState {
            turn: 7,
            ..Default::default()
        };
        apply_action(
            &mut state,
            &json!({
                "action": "no_op",
                "offscreen": [
                    {"name": "米拉", "action": "把后门的门闩拨开一半", "intent": "等巡夜人走远再出去"},
                    {"name": "不存在的人", "action": "无", "intent": "无"}
                ]
            }),
        );
        assert_eq!(state.offscreen.len(), 2);
        assert_eq!(state.offscreen[0].turn, 7);
        let mut chat = ChatFile::default();
        save_state(&mut chat, &state);
        let rendered = offscreen_for(&chat, "米拉").expect("暗线应能按角色读取");
        assert!(rendered.contains("门闩"));
        assert!(rendered.contains("巡夜人"));
        assert!(offscreen_for(&chat, "巴伦").is_none());
    }

    #[test]
    fn recent_turns_skip_private_messages() {
        let mut chat = ChatFile::default();
        let mut secret = ChatMessage::user("User", "只告诉米拉");
        secret.set_visibility(true, &["米拉".into()]);
        chat.messages.push(secret);
        chat.messages.push(ChatMessage::user("User", "公开消息"));
        let turns = recent_turns(&chat, 6);
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0]["text"], "公开消息");
    }

    #[test]
    fn add_character_enters_when_entrance_says_so() {
        let mut state = DirectorState::default();
        let note = apply_action(
            &mut state,
            &json!({
                "action": "add_character",
                "payload": {
                    "name": "托克",
                    "surface_role": "旧货贩子",
                    "visible_trait": "左耳缺一角",
                    "goal": "找人接账册",
                    "secret": "秤杆里缝着账册",
                    "relationship": "认识巴伦的师父",
                    "entrance": "推门进来，先看了一圈桌边的人",
                    "exit_condition": "账册被接过，或有人拔剑"
                },
                "state_patch": {"present_add": ["托克"]}
            }),
        )
        .expect("add_character 应该产生舞台注");
        assert!(note.contains("托克"));
        assert_eq!(state.runtime_characters.len(), 1);
        assert!(state.present.contains(&"托克".to_string()));
        assert_eq!(state.turns_since_addition, 0);
    }

    #[test]
    fn advance_clock_updates_existing_clock_and_patch_time() {
        let mut state = DirectorState {
            clocks: vec![ClockState {
                name: "雾涨".into(),
                value: 1,
                steps: vec![],
            }],
            ..Default::default()
        };
        let note = apply_action(
            &mut state,
            &json!({
                "action": "advance_clock",
                "payload": {
                    "clock": "雾涨",
                    "step": 1,
                    "omen": "井口开始冒白气",
                    "consequence": "石桥那头的路看不见了"
                },
                "state_patch": {"time": "午后，雾比早上高了一截"}
            }),
        )
        .expect("advance_clock 应该产生舞台注");
        assert!(note.contains("2/3"));
        assert_eq!(state.clocks[0].value, 2);
        assert_eq!(state.time, "午后，雾比早上高了一截");
    }

    #[test]
    fn director_minutes_advance_the_single_story_clock() {
        let mut chat = ChatFile::default();
        let mut scene = dimworld_domain::SceneState::default();
        scene.set_story_clock(1440 + 17 * 60 + 50);
        chat.set_scene_state(&scene);
        let mut state = DirectorState {
            time: "傍晚".into(),
            ..Default::default()
        };

        let shift = sync_story_clock(&mut chat, &mut state, &json!({"time_advance_minutes": 90}))
            .expect("给了分钟数就要推进");
        assert_eq!(shift.minutes, 90);
        assert_eq!(shift.crossed_days, 0);
        assert_eq!(state.time, "第 2 天 夜晚 19:20");
        assert_eq!(
            chat.scene_state().unwrap().clock_minutes,
            1440 + 19 * 60 + 20
        );

        // 没有推进字段时，导演的自由时间描述会被时钟标签覆盖。
        state.time = "午后，雾散了".into();
        mirror_clock_label(&chat, &mut state);
        assert_eq!(state.time, "第 2 天 夜晚 19:20");

        // 一次最多七天，越界夹住。
        let shift = sync_story_clock(&mut chat, &mut state, &json!({"time_advance_minutes": 99_999}))
            .expect("越界也给推进");
        assert_eq!(shift.minutes, 10_080);
        assert_eq!(shift.crossed_days, 7);

        // 没有时钟的旧会话：apply_action 的 time 描述仍然生效，不能被抹掉。
        let mut legacy = ChatFile::default();
        let mut legacy_state = DirectorState::default();
        apply_action(
            &mut legacy_state,
            &json!({"action": "no_op", "state_patch": {"time": "雾夜"}}),
        );
        mirror_clock_label(&legacy, &mut legacy_state);
        assert_eq!(legacy_state.time, "雾夜");
    }

    fn clocked_chat(minutes: u64) -> ChatFile {
        let mut chat = ChatFile::default();
        let mut settings = chat.settings();
        settings.story_time_enabled = true;
        chat.set_settings(&settings);
        let mut scene = dimworld_domain::SceneState::default();
        scene.set_story_clock(minutes);
        scene.location = "码头".into();
        chat.set_scene_state(&scene);
        chat
    }

    #[test]
    fn schedule_beats_turns_relative_minutes_into_absolute_clock() {
        let mut state = DirectorState::default();
        schedule_beats(
            &mut state,
            &json!({"timed_beats": [
                {"in_minutes": 90, "text": "钟楼敲了九下。"},
                {"in_minutes": 10, "text": "巡逻队从门口过。"},
                {"in_minutes": 0, "text": "零分钟应该被丢掉。"},
                {"in_minutes": 30, "text": "   "}
            ]}),
            600,
            "码头",
        );
        let texts: Vec<&str> = state
            .pending_beats
            .iter()
            .map(|beat| beat.text.as_str())
            .collect();
        assert_eq!(texts, vec!["巡逻队从门口过。", "钟楼敲了九下。"]);
        assert_eq!(state.pending_beats[0].at_minutes, 610);
        assert_eq!(state.pending_beats[1].at_minutes, 690);

        // 同一条重复排同一时刻时不再收一遍。
        schedule_beats(
            &mut state,
            &json!({"timed_beats": [{"in_minutes": 90, "text": "钟楼敲了九下。"}]}),
            600,
            "码头",
        );
        assert_eq!(state.pending_beats.len(), 2);
    }

    #[test]
    fn schedule_beats_caps_horizon_count_and_batch() {
        let mut state = DirectorState::default();
        // 一次最多收三条，超过七天的 clamp 到七天。
        schedule_beats(
            &mut state,
            &json!({"timed_beats": [
                {"in_minutes": 5, "text": "甲"},
                {"in_minutes": 6, "text": "乙"},
                {"in_minutes": 999_999, "text": "丙"},
                {"in_minutes": 7, "text": "丁"}
            ]}),
            0,
            "码头",
        );
        assert_eq!(state.pending_beats.len(), 3);
        assert_eq!(
            state.pending_beats[2].at_minutes,
            MAX_BEAT_AHEAD_MINUTES,
            "超出七天的排期要夹住，不能无限往后排"
        );
        assert_eq!(state.pending_beats[2].text, "丙");

        // 预算上限：排到 6 条就不再增长，保留最近的。
        for index in 0..8u64 {
            schedule_beats(
                &mut state,
                &json!({"timed_beats": [{"in_minutes": 100 + index, "text": format!("事件{index}")}]}),
                0,
                "码头",
            );
        }
        assert_eq!(state.pending_beats.len(), MAX_PENDING_BEATS);
        assert!(
            state.pending_beats.iter().all(|beat| beat.text != "丙"),
            "超出预算时应丢掉最远的，保留最近要发生的"
        );
        assert!(
            state
                .pending_beats
                .iter()
                .any(|beat| beat.at_minutes == 100 && beat.text == "事件0")
        );
    }

    #[test]
    fn take_due_beats_only_fires_reached_ones() {
        let mut state = DirectorState::default();
        schedule_beats(
            &mut state,
            &json!({"timed_beats": [
                {"in_minutes": 10, "text": "涨潮了。"},
                {"in_minutes": 60, "text": "渡船靠岸。"}
            ]}),
            100,
            "码头",
        );
        let fired = take_due_beats(&mut state, 110);
        let texts: Vec<&str> = fired.iter().map(|beat| beat.text.as_str()).collect();
        assert_eq!(texts, vec!["涨潮了。"]);
        assert_eq!(state.pending_beats.len(), 1);
        assert_eq!(state.events, vec!["涨潮了。"]);

        // 没到点的不会提前触发，也不会被丢掉。
        assert!(take_due_beats(&mut state, 120).is_empty());
        assert_eq!(state.pending_beats.len(), 1);
    }

    #[test]
    fn fired_beats_land_in_scene_recent_events() {
        let mut chat = clocked_chat(500);
        let mut state = DirectorState::default();
        schedule_beats(
            &mut state,
            &json!({"timed_beats": [{"in_minutes": 5, "text": "钟声从水面上传过来。"}]}),
            500,
            "码头",
        );
        assert!(fire_due_beats_into(&mut chat, &mut state).is_empty());

        let mut scene = chat.scene_state().unwrap();
        scene.advance_story_clock(5);
        chat.set_scene_state(&scene);
        let fired = fire_due_beats_into(&mut chat, &mut state);
        assert_eq!(fired, vec!["钟声从水面上传过来。"]);
        let scene = chat.scene_state().unwrap();
        assert!(
            scene
                .recent_events
                .iter()
                .any(|event| event == "钟声从水面上传过来。")
        );
        assert!(state.pending_beats.is_empty());
    }

    #[test]
    fn beat_scheduled_elsewhere_goes_to_that_locations_memory() {
        // 在码头排的节拍，玩家已经走到酒馆才到点：只能进码头的本地摘要，
        // 不能出现在酒馆的“最近发生”，否则角色变成全知。
        let mut chat = clocked_chat(500);
        let mut state = DirectorState::default();
        schedule_beats(
            &mut state,
            &json!({"timed_beats": [{"in_minutes": 5, "text": "码头的灯灭了一盏。"}]}),
            500,
            "码头",
        );
        let mut scene = chat.scene_state().unwrap();
        scene.location = "镇上的酒馆".into();
        scene.advance_story_clock(10);
        chat.set_scene_state(&scene);

        let fired = fire_due_beats_into(&mut chat, &mut state);
        assert_eq!(fired, vec!["码头的灯灭了一盏。"]);
        let scene = chat.scene_state().unwrap();
        assert!(
            scene.recent_events.is_empty(),
            "酒馆不该看见码头的灯灭"
        );
        let summary = scene.location_summary("码头").unwrap_or("");
        assert!(summary.contains("码头的灯灭了一盏。"));
    }

    #[test]
    fn beat_from_unlabeled_scene_does_not_leak_after_moving() {
        // 排期时场景还没有地点（旧单聊）：玩家换到有名字的新地点后，
        // 这条节拍不能当成“这里发生的事”出现在新场景里。
        let mut chat = clocked_chat(400);
        let mut scene = chat.scene_state().unwrap();
        scene.location.clear();
        chat.set_scene_state(&scene);

        let mut state = DirectorState::default();
        schedule_beats(
            &mut state,
            &json!({"timed_beats": [{"in_minutes": 5, "text": "旧地方的门响了一声。"}]}),
            400,
            "",
        );
        let mut scene = chat.scene_state().unwrap();
        scene.location = "镇上的酒馆".into();
        scene.advance_story_clock(10);
        chat.set_scene_state(&scene);

        let fired = fire_due_beats_into(&mut chat, &mut state);
        assert_eq!(fired, vec!["旧地方的门响了一声。"]);
        assert!(
            chat.scene_state().unwrap().recent_events.is_empty(),
            "新地点不该听见旧地方的门响"
        );
    }

    #[test]
    fn beats_never_fire_without_a_story_clock() {
        // 旧会话没有分钟时钟：不能凭“现在”触发，否则节拍会瞬间全放。
        let mut chat = ChatFile::default();
        let mut scene = dimworld_domain::SceneState::default();
        scene.location = "旧客栈".into();
        chat.set_scene_state(&scene);
        let mut state = DirectorState::default();
        schedule_beats(
            &mut state,
            &json!({"timed_beats": [{"in_minutes": 1, "text": "门被推开。"}]}),
            0,
            "旧客栈",
        );
        assert!(fire_due_beats_into(&mut chat, &mut state).is_empty());
        assert_eq!(state.pending_beats.len(), 1);
        assert!(drain_due_beats(&mut chat).is_empty());
    }

    #[test]
    fn director_time_advance_fires_the_beat_in_the_same_turn() {
        let mut chat = clocked_chat(600);
        let mut state = DirectorState::default();
        schedule_beats(
            &mut state,
            &json!({"timed_beats": [{"in_minutes": 30, "text": "潮水漫上石阶。"}]}),
            600,
            "码头",
        );
        sync_story_clock(&mut chat, &mut state, &json!({"time_advance_minutes": 45}))
            .expect("给了分钟数就要推进");
        assert!(state.pending_beats.is_empty(), "推过节点要当场触发");
        assert_eq!(state.events, vec!["潮水漫上石阶。"]);
        assert!(
            chat.scene_state()
                .unwrap()
                .recent_events
                .contains(&"潮水漫上石阶。".to_string())
        );
    }

    #[test]
    fn drain_due_beats_persists_state_across_reload() {
        let mut chat = clocked_chat(200);
        let mut state = DirectorState::default();
        schedule_beats(
            &mut state,
            &json!({"timed_beats": [
                {"in_minutes": 1, "text": "灯灭了。"},
                {"in_minutes": 300, "text": "天亮前起雾。"}
            ]}),
            200,
            "码头",
        );
        save_state(&mut chat, &state);
        let mut scene = chat.scene_state().unwrap();
        scene.advance_story_clock(5);
        chat.set_scene_state(&scene);

        assert_eq!(drain_due_beats(&mut chat), vec!["灯灭了。"]);
        // 重新从会话头读状态：剩下的节拍还在，触发过的不再重复。
        let reloaded = load_state(&chat);
        assert_eq!(reloaded.pending_beats.len(), 1);
        assert_eq!(reloaded.pending_beats[0].text, "天亮前起雾。");
        assert!(drain_due_beats(&mut chat).is_empty());
    }

    #[test]
    fn director_weather_follows_the_story_and_ignores_null() {
        let mut chat = clocked_chat(600);
        assert_eq!(
            apply_weather(&mut chat, &json!({"weather": "细雨转急"})).as_deref(),
            Some("细雨转急")
        );
        assert_eq!(chat.scene_state().unwrap().weather, "细雨转急");
        // 同一场雨不重复写，也不重复落盘。
        assert!(apply_weather(&mut chat, &json!({"weather": "细雨转急"})).is_none());
        // 模型把可选字段默认写成 null 时不能清天气。
        assert!(apply_weather(&mut chat, &json!({"weather": null})).is_none());
        assert_eq!(chat.scene_state().unwrap().weather, "细雨转急");
        // 真要放晴，写一个可感知的短句。
        assert_eq!(
            apply_weather(&mut chat, &json!({"weather": "放晴"})).as_deref(),
            Some("放晴")
        );
        assert_eq!(chat.scene_state().unwrap().weather, "放晴");
        // 过长的不收，防止把一段描写塞进天气字段。
        let long = "雨".repeat(60);
        assert!(apply_weather(&mut chat, &json!({"weather": long})).is_none());
        assert_eq!(chat.scene_state().unwrap().weather, "放晴");
    }

    #[test]
    fn beat_can_turn_the_weather_when_it_fires_in_place() {
        let mut chat = clocked_chat(600);
        let mut state = DirectorState::default();
        schedule_beats(
            &mut state,
            &json!({"timed_beats": [{
                "in_minutes": 10,
                "text": "海面上起了白雾，栈桥尽头先看不清了。",
                "weather": "浓白海雾"
            }]}),
            600,
            "码头",
        );
        let mut scene = chat.scene_state().unwrap();
        scene.advance_story_clock(10);
        chat.set_scene_state(&scene);
        assert_eq!(fire_due_beats_into(&mut chat, &mut state), vec!["海面上起了白雾，栈桥尽头先看不清了。"]);
        let scene = chat.scene_state().unwrap();
        assert_eq!(scene.weather, "浓白海雾");
        assert!(scene.recent_events.iter().any(|event| event.contains("白雾")));
    }

    #[test]
    fn weather_at_changes_another_place_without_touching_the_scene() {
        let mut chat = clocked_chat(600);
        let mut scene = chat.scene_state().unwrap();
        scene.set_weather_at("码头", "细雨");
        chat.set_scene_state(&scene);
        assert_eq!(
            apply_weather_at(
                &mut chat,
                &json!({"weather_at": [{"location": "山口", "weather": "大雪"}]})
            ),
            vec!["山口：大雪".to_string()]
        );
        let mut scene = chat.scene_state().unwrap();
        assert_eq!(scene.weather, "细雨", "当前场景的天气不能被别处改掉");
        assert_eq!(scene.weather_at("山口"), Some("大雪"));
        // 走到山口，天气才换成雪。
        scene.location = "山口".into();
        chat.set_scene_state(&scene);
        let mut scene = chat.scene_state().unwrap();
        scene.adopt_location_weather();
        assert_eq!(scene.weather, "大雪");
    }

    #[test]
    fn offsite_beat_records_the_sky_for_when_the_player_returns() {
        let mut chat = clocked_chat(600);
        let mut state = DirectorState::default();
        schedule_beats(
            &mut state,
            &json!({"timed_beats": [{
                "in_minutes": 10,
                "text": "山口的雪压断了路牌。",
                "weather": "大雪"
            }]}),
            600,
            "山口",
        );
        // 玩家已经离开山口，去了酒馆。
        let mut scene = chat.scene_state().unwrap();
        scene.location = "酒馆".into();
        scene.set_weather_at("酒馆", "阴");
        scene.advance_story_clock(10);
        chat.set_scene_state(&scene);
        let fired = fire_due_beats_into(&mut chat, &mut state);
        assert_eq!(fired, vec!["山口的雪压断了路牌。"]);
        let mut scene = chat.scene_state().unwrap();
        assert_eq!(scene.weather, "阴", "酒馆不该突然下雪");
        assert_eq!(scene.weather_at("山口"), Some("大雪"));
        assert!(scene.location_summary("山口").unwrap().contains("雪压断了路牌"));
        // 回到山口：恢复大雪。
        scene.location = "山口".into();
        scene.adopt_location_weather();
        assert_eq!(scene.weather, "大雪");
    }

    #[test]
    fn seed_scene_location_uses_opening_scene_name_once() {
        let mut chat = ChatFile::default();
        chat.messages.push(ChatMessage::system(
            "场景",
            "[场景] 夜，灯楼后·旧丹房。窗纸破了一角。",
        ));
        assert_eq!(
            seed_scene_location(&mut chat).as_deref(),
            Some("夜，灯楼后·旧丹房")
        );
        // 已有地点不覆盖。
        assert!(seed_scene_location(&mut chat).is_none());
        assert_eq!(
            chat.scene_state().unwrap().location,
            "夜，灯楼后·旧丹房"
        );

        // 没有任何场景线索时不硬写“未标注”，也不凭空造场景。
        let mut bare = ChatFile::default();
        assert!(seed_scene_location(&mut bare).is_none());
        assert!(bare.scene_state().is_none());
    }

    #[test]
    fn director_materializes_runtime_guest_into_group() {
        let root =
            std::env::temp_dir().join(format!("dimworld-director-cast-{}", uuid::Uuid::new_v4()));
        let store = dimworld_store::Store::new(&root).unwrap();
        let group = Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            scene_name: Some("旅店·第一夜".into()),
            world_id: Some("north".into()),
            members: vec!["existing".into()],
            ..Default::default()
        };
        store.save_group(&group).unwrap();
        let mut state = DirectorState {
            scene: "旅店·第一夜".into(),
            runtime_characters: vec![RuntimeCharacter {
                name: "陶顺".into(),
                scene: "旅店·第一夜".into(),
                surface_role: "旧货贩子".into(),
                visible_trait: "左耳缺一角".into(),
                ..Default::default()
            }],
            ..Default::default()
        };

        let added = materialize_cast(&store, &group, &mut state, 0);
        assert_eq!(added.len(), 1);
        let id = &added[0].0;
        assert_eq!(&state.runtime_characters[0].character_id, id);
        assert!(state.present.contains(&"陶顺".to_string()));
        let latest = store.load_group("inn").unwrap();
        assert!(latest.members.contains(id));
        assert!(latest.member_config.contains_key(id));
        assert_eq!(store.load_character(id).unwrap().name, "陶顺");
        assert!(store.load_actor(id).is_ok());

        drop(state);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn director_guest_inherits_current_session_actor_model() {
        let root = std::env::temp_dir().join(format!(
            "dimworld-director-inherit-{}",
            uuid::Uuid::new_v4()
        ));
        let store = dimworld_store::Store::new(&root).unwrap();
        let group = Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            scene_name: Some("旅店·第一夜".into()),
            world_id: Some("north".into()),
            members: vec!["existing".into()],
            ..Default::default()
        };
        store.save_group(&group).unwrap();
        store
            .save_actor(&ActorProfile {
                id: "existing".into(),
                display_name: "掌柜".into(),
                model: Some("workbuddy/deepseek-v4.1-flash".into()),
                reasoning_effort: Some("high".into()),
                ..Default::default()
            })
            .unwrap();
        let mut state = DirectorState {
            scene: "旅店·第一夜".into(),
            runtime_characters: vec![RuntimeCharacter {
                name: "陶顺".into(),
                scene: "旅店·第一夜".into(),
                surface_role: "旧货贩子".into(),
                ..Default::default()
            }],
            ..Default::default()
        };

        let added = materialize_cast(&store, &group, &mut state, 0);
        assert_eq!(added.len(), 1);
        let guest = store.load_actor(&added[0].0).unwrap();
        assert_eq!(
            guest.model.as_deref(),
            Some("workbuddy/deepseek-v4.1-flash")
        );
        assert_eq!(guest.reasoning_effort.as_deref(), Some("high"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn director_reuses_existing_guest_by_name() {
        let root =
            std::env::temp_dir().join(format!("dimworld-director-reuse-{}", uuid::Uuid::new_v4()));
        let store = dimworld_store::Store::new(&root).unwrap();
        let group = Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            scene_name: Some("旅店·第一夜".into()),
            members: vec!["existing".into()],
            ..Default::default()
        };
        store.save_group(&group).unwrap();
        let mut state = DirectorState {
            scene: "旅店·第一夜".into(),
            runtime_characters: vec![
                RuntimeCharacter {
                    name: "陶顺".into(),
                    scene: "旅店·第一夜".into(),
                    surface_role: "旧货贩子".into(),
                    ..Default::default()
                },
                RuntimeCharacter {
                    name: "陶顺".into(),
                    scene: "旅店·第一夜".into(),
                    surface_role: "旧货贩子".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let added = materialize_cast(&store, &group, &mut state, 0);
        assert_eq!(added.len(), 1);
        let id = added[0].0.clone();
        let latest = store.load_group("inn").unwrap();
        assert_eq!(
            latest
                .members
                .iter()
                .filter(|member| **member == id)
                .count(),
            1
        );
        assert_eq!(latest.members.len(), 2);
        assert_eq!(state.runtime_characters[1].character_id, id);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn director_guest_cap_counts_unique_guests_not_members() {
        let root =
            std::env::temp_dir().join(format!("dimworld-director-cap-{}", uuid::Uuid::new_v4()));
        let store = dimworld_store::Store::new(&root).unwrap();
        let mut members = vec![
            "lead-a".to_string(),
            "lead-b".to_string(),
            "lead-c".to_string(),
        ];
        for id in ["lead-a", "lead-b", "lead-c"] {
            store
                .save_character_json(&CharacterCard {
                    id: id.into(),
                    name: format!("常驻{id}"),
                    ..Default::default()
                })
                .unwrap();
        }
        // 三位不同的来客，但每人都在群里有两条同名成员：总成员 9 个，
        // 按旧逻辑（数 members）会判定“cast 已满”，新来客永远进不来。
        for (index, name) in ["甲", "乙", "丙"].iter().enumerate() {
            for copy in 0..2 {
                let id = format!("guest-{index}-{copy}");
                store
                    .save_character_json(&CharacterCard {
                        id: id.clone(),
                        name: name.to_string(),
                        tags: vec![DIRECTOR_GUEST_TAG.to_string()],
                        ..Default::default()
                    })
                    .unwrap();
                members.push(id);
            }
        }
        let group = Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            scene_name: Some("旅店·第一夜".into()),
            members,
            ..Default::default()
        };
        store.save_group(&group).unwrap();
        let mut state = DirectorState {
            scene: "旅店·第一夜".into(),
            present: vec!["丁".into()],
            runtime_characters: vec![RuntimeCharacter {
                name: "丁".into(),
                scene: "旅店·第一夜".into(),
                ..Default::default()
            }],
            ..Default::default()
        };

        let added = materialize_cast(&store, &group, &mut state, 0);
        assert_eq!(added.len(), 1, "总成员已超上限，但来客只有 3 位，仍应落地");
        assert!(store.load_character(&added[0].0).is_ok());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn director_materializes_pending_guest_from_earlier_turn() {
        let root = std::env::temp_dir().join(format!(
            "dimworld-director-pending-{}",
            uuid::Uuid::new_v4()
        ));
        let store = dimworld_store::Store::new(&root).unwrap();
        let group = Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            scene_name: Some("旅店·第一夜".into()),
            members: vec!["existing".into()],
            ..Default::default()
        };
        store.save_group(&group).unwrap();
        let mut state = DirectorState {
            scene: "旅店·第一夜".into(),
            present: vec!["陶顺".into()],
            runtime_characters: vec![
                RuntimeCharacter {
                    name: "旧客".into(),
                    scene: "别处".into(),
                    ..Default::default()
                },
                RuntimeCharacter {
                    name: "陶顺".into(),
                    scene: "旅店·第一夜".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        // start_index 等于长度：本轮没有新加人，但上一轮漏落的“陶顺”还在场，
        // 应该补落地；已经不在此场的“旧客”不该被塞进这个群。
        let added = materialize_cast(&store, &group, &mut state, 2);
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].1, "陶顺");
        assert!(state.runtime_characters[0].character_id.is_empty());
        assert!(!state.runtime_characters[1].character_id.is_empty());
        assert_eq!(store.load_group("inn").unwrap().members.len(), 2);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn director_materializes_scene_into_selectable_group() {
        let root =
            std::env::temp_dir().join(format!("dimworld-director-scene-{}", uuid::Uuid::new_v4()));
        let store = dimworld_store::Store::new(&root).unwrap();
        let group = Group {
            id: "maze".into(),
            name: "地下迷宫入口".into(),
            scene_name: Some("地下迷宫入口".into()),
            world_id: Some("test-world".into()),
            members: vec!["hero".into(), "alti".into()],
            ..Default::default()
        };
        store.save_group(&group).unwrap();
        let state = DirectorState {
            scene: "地下迷宫入口".into(),
            scenes: vec![json!({"name": "水泥厂"})],
            ..Default::default()
        };
        let added = materialize_scene(
            &store,
            &group,
            &state,
            &json!({
                "name": "水泥厂",
                "adjacent_to": "地下迷宫入口",
                "entrance": "沿矿车轨道往里走",
                "exit": "原路返回",
                "prop": "半截水泥搅拌机",
                "sensory": "空气里有石灰味",
                "danger": "支护不稳"
            }),
        )
        .expect("场景应该落地");

        let saved = store.load_group(&added.0).unwrap();
        assert_eq!(saved.scene_name.as_deref(), Some("水泥厂"));
        assert_eq!(saved.members, group.members);
        assert!(saved.name.contains("水泥厂"));
        assert!(saved.chat_id.is_none());
        assert!(saved.chats.is_empty());
        let opening = store.load_group_chat(&saved.id, "opening").unwrap();
        assert_eq!(opening.messages.len(), 1);
        assert!(opening.messages[0].is_system);
        assert!(opening.messages[0].mes.contains("水泥厂"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn director_writes_canon_worldbuilding_to_worldbook() {
        let root =
            std::env::temp_dir().join(format!("dimworld-director-world-{}", uuid::Uuid::new_v4()));
        let store = dimworld_store::Store::new(&root).unwrap();
        let group = Group {
            id: "maze".into(),
            name: "地下迷宫入口".into(),
            world_id: Some("test-world".into()),
            ..Default::default()
        };
        let claim = "东桥下是旧桥和七户人家，雨夜能听到钟声。";
        let written = materialize_worldbuilding(
            &store,
            &group,
            &json!({"claim": claim, "source": "村口铁匠", "canon": true}),
        );
        assert_eq!(written.as_deref(), Some(claim));
        let book = store.load_world("test-world").unwrap();
        let entry = book.entries.values().next().expect("应该写入一条世界书");
        assert_eq!(entry.content, claim);
        assert!(entry.constant);
        assert_eq!(entry.extensions["dimworld_director"], true);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn state_round_trips_through_chat_header() {
        let mut chat = ChatFile::default();
        let state = DirectorState {
            time: "清晨".into(),
            scene: "雾溪村·出发日清晨".into(),
            present: vec!["艾琳".into(), "巴伦".into()],
            last_actions: vec!["add_event".into()],
            turns_in_scene: 2,
            ..Default::default()
        };
        save_state(&mut chat, &state);
        let loaded = load_state(&chat);
        assert_eq!(loaded.time, "清晨");
        assert_eq!(loaded.scene, "雾溪村·出发日清晨");
        assert_eq!(loaded.present, vec!["艾琳", "巴伦"]);
        assert_eq!(loaded.turns_in_scene, 2);
        assert!(chat.header.to_string().contains(DIRECTOR_STATE_KEY));
    }

    #[test]
    fn addition_cooldown_blocks_two_turns_then_allows() {
        let mut state = DirectorState {
            last_actions: vec!["add_character".into()],
            turns_since_addition: 0,
            ..Default::default()
        };
        let add_scene = json!({
            "action": "add_scene",
            "payload": {"name": "铁匠铺后的窄巷", "entrance": "从炉子后面绕过去"}
        });
        assert!(apply_action(&mut state, &add_scene).is_none());
        assert_eq!(state.last_actions.last().map(String::as_str), Some("no_op"));
        assert!(apply_action(&mut state, &add_scene).is_none());
        assert_eq!(state.last_actions.last().map(String::as_str), Some("no_op"));
        assert!(apply_action(&mut state, &add_scene).is_some());
        assert_eq!(
            state.last_actions.last().map(String::as_str),
            Some("add_scene")
        );
    }

    #[test]
    fn second_character_in_same_scene_is_rejected() {
        let mut state = DirectorState {
            scene: "雾溪村·出发日清晨".into(),
            runtime_characters: vec![RuntimeCharacter {
                name: "陶顺".into(),
                scene: "雾溪村·出发日清晨".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let note = apply_action(
            &mut state,
            &json!({
                "action": "add_character",
                "payload": {"name": "赫姆", "entrance": "赶着车进来"}
            }),
        );
        assert!(note.is_none());
        assert_eq!(state.runtime_characters.len(), 1);
        assert_eq!(state.last_actions.last().map(String::as_str), Some("no_op"));
    }

    #[test]
    fn worldbuilding_rumor_stays_non_canon_by_default() {
        let mut state = DirectorState::default();
        let note = apply_action(
            &mut state,
            &json!({
                "action": "add_worldbuilding",
                "payload": {
                    "claim": "东桥底下是旧桥和七户人家",
                    "source": "陶顺",
                    "canon": false
                }
            }),
        )
        .expect("add_worldbuilding 应该产生舞台注");
        assert!(note.contains("只是传闻"));
        assert_eq!(state.rumors[0]["canon"], false);
    }

    #[test]
    fn worldbuilding_canon_keeps_canon_flag() {
        let mut state = DirectorState::default();
        let note = apply_action(
            &mut state,
            &json!({
                "action": "add_worldbuilding",
                "payload": {
                    "claim": "东桥底下是旧桥和七户人家",
                    "source": "陶顺",
                    "canon": true
                }
            }),
        )
        .expect("add_worldbuilding 应该产生舞台注");
        assert!(note.contains("世界设定"));
        assert_eq!(state.rumors[0]["canon"], true);
    }

    #[test]
    fn close_scene_clears_runtime_characters_from_present() {
        let mut state = DirectorState {
            scene: "村口".into(),
            present: vec!["艾琳".into(), "陶顺".into()],
            runtime_characters: vec![RuntimeCharacter {
                name: "陶顺".into(),
                scene: "村口".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        apply_action(
            &mut state,
            &json!({
                "action": "close_scene",
                "payload": {"outcome": "众人上了路", "next_hook": "桥头有人等"}
            }),
        );
        assert!(!state.present.contains(&"陶顺".to_string()));
        assert!(state.present.contains(&"艾琳".to_string()));
    }

    #[test]
    fn economy_waits_for_checkpoint_or_trigger() {
        let state = DirectorState {
            next_check_turn: 5,
            ..Default::default()
        };
        assert!(!should_run(DirectorMode::Economy, &state, 4, "嗯"));
        assert!(should_run(DirectorMode::Economy, &state, 5, "嗯"));
        assert!(should_run(DirectorMode::Economy, &state, 4, "我走了"));
    }

    #[test]
    fn full_mode_runs_every_turn_while_active() {
        let state = DirectorState {
            next_check_turn: 5,
            ..Default::default()
        };
        assert!(should_run(DirectorMode::Full, &state, 4, "嗯"));
    }

    #[test]
    fn done_task_waits_for_checkpoint_unless_new_trigger() {
        let state = DirectorState {
            task_status: "done".into(),
            next_check_turn: 5,
            ..Default::default()
        };
        assert!(!should_run(DirectorMode::Economy, &state, 4, "嗯"));
        assert!(should_run(DirectorMode::Economy, &state, 4, "我走了"));
        assert!(should_run(DirectorMode::Economy, &state, 5, "嗯"));
    }

    #[test]
    fn bootstrap_memory_keeps_scene_and_recent_tail() {
        let group = Group {
            name: "勇者·开荒：新手村出发日".into(),
            scene_name: Some("雾溪村·出发日清晨".into()),
            ..Default::default()
        };
        let recent = vec![
            json!({"who": "玩家", "text": "我走了。"}),
            json!({"who": "艾琳", "text": "到点就回。"}),
        ];
        let memory = bootstrap_memory(&group, &recent);
        assert!(memory.contains("雾溪村·出发日清晨"));
        assert!(memory.contains("我走了"));
        assert!(memory.contains("到点就回"));
    }
}
