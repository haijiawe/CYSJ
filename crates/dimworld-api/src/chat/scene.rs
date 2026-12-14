//! 场景状态：当前时间/地点/在场/最近事件，以及角色对彼此的私有认知。
//!
//! 状态存在聊天 header 的 `chat_metadata.dimworld_scene_state` /
//! `dimworld_actor_beliefs`。这样分支、导出、恢复都会带着这一场的事实走，
//! 不需要再维护第二份索引。

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use dimworld_contract::{ChatStateResponse, ChatStateUpdate};
use dimworld_domain::{ActorBelief, ChatFile, ChatMessage, SceneState};
use dimworld_llm::{ChatRequest, InMessage};
use dimworld_services::ImageRequest;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::ApiError;
use crate::ApiState;
use crate::aux_stream::{AuxStreamError, collect_stream};

const EXTRACT_TIMEOUT: Duration = Duration::from_secs(45);

/// 地点别名：模型常把“大钟楼齿轮室”缩成“齿轮室”。只要一个是另一个的
/// 子串，就按同一地点处理，避免回到旧地点时被误判成新地点。
pub(crate) fn same_place(left: &str, right: &str) -> bool {
    dimworld_domain::same_place(left, right)
}

#[derive(Debug, Clone)]
pub(crate) enum ChatTarget {
    Character(String),
    Group(String),
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ExtractStateRequest {
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct SceneImageRequest {
    /// 额外画面要求；为空时完全按场景状态构图。
    #[serde(default)]
    prompt: Option<String>,
}

pub(crate) fn load_chat(
    state: &ApiState,
    target: ChatTarget,
    chat_id: &str,
) -> Result<ChatFile, ApiError> {
    match target {
        ChatTarget::Character(character) => state
            .engine
            .store
            .load_chat(&character, chat_id)
            .map_err(ApiError::from_store),
        ChatTarget::Group(group) => state
            .engine
            .store
            .load_group_chat(&group, chat_id)
            .map_err(ApiError::from_store),
    }
}

pub(crate) fn save_chat(
    state: &ApiState,
    target: ChatTarget,
    chat_id: &str,
    chat: &ChatFile,
) -> Result<(), ApiError> {
    match target {
        ChatTarget::Character(character) => state
            .engine
            .store
            .save_chat(&character, chat_id, chat)
            .map_err(ApiError::from_store),
        ChatTarget::Group(group) => state
            .engine
            .store
            .save_group_chat(&group, chat_id, chat)
            .map_err(ApiError::from_store),
    }
}

fn response(chat: &ChatFile) -> ChatStateResponse {
    let mut scene = chat.scene_state().unwrap_or_default();
    // 场景快照的 present 长期由状态更新模型决定，导演已经算出了真实在场名单时
    // 用它兜底，避免后台“在场角色”一直空着。
    if scene.present.is_empty() {
        scene.present = super::director::present_names(chat);
    }
    ChatStateResponse {
        scene,
        beliefs: chat.actor_beliefs(),
        causal: super::continuity::SceneLedger::load(chat)
            .map(|ledger| ledger.causal_json())
            .unwrap_or_default(),
        offscreen: super::director::offscreen_json(chat),
        plans: super::continuity::SceneLedger::load(chat)
            .map(|ledger| ledger.plans_json())
            .unwrap_or_default(),
    }
}

/// 读当前快照。没有写过时返回空场景，不报 404。
pub(crate) async fn get_character_state(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
) -> Result<Json<ChatStateResponse>, ApiError> {
    let chat = load_chat(&state, ChatTarget::Character(character), &chat_id)?;
    Ok(Json(response(&chat)))
}

pub(crate) async fn put_character_state(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
    Json(body): Json<ChatStateUpdate>,
) -> Result<Json<ChatStateResponse>, ApiError> {
    let mut chat = load_chat(&state, ChatTarget::Character(character.clone()), &chat_id)?;
    apply_update(&mut chat, body)?;
    save_chat(&state, ChatTarget::Character(character), &chat_id, &chat)?;
    Ok(Json(response(&chat)))
}

pub(crate) async fn get_group_state(
    State(state): State<Arc<ApiState>>,
    Path((group, chat_id)): Path<(String, String)>,
) -> Result<Json<ChatStateResponse>, ApiError> {
    let chat = load_chat(&state, ChatTarget::Group(group), &chat_id)?;
    Ok(Json(response(&chat)))
}

pub(crate) async fn put_group_state(
    State(state): State<Arc<ApiState>>,
    Path((group, chat_id)): Path<(String, String)>,
    Json(body): Json<ChatStateUpdate>,
) -> Result<Json<ChatStateResponse>, ApiError> {
    let mut chat = load_chat(&state, ChatTarget::Group(group.clone()), &chat_id)?;
    apply_update(&mut chat, body)?;
    save_chat(&state, ChatTarget::Group(group), &chat_id, &chat)?;
    Ok(Json(response(&chat)))
}

fn scene_image_prompt(scene: &SceneState, extra: Option<&str>) -> String {
    let mut parts = Vec::new();
    if let Some(day) = scene.day {
        parts.push(format!("故事第 {day} 天"));
    }
    if !scene.time_of_day.trim().is_empty() {
        parts.push(scene.time_of_day.trim().to_string());
    }
    if !scene.location.trim().is_empty() {
        parts.push(format!("地点：{}", scene.location.trim()));
    }
    if !scene.present.is_empty() {
        parts.push(format!("在场：{}", scene.present.join("、")));
    }
    if !scene.recent_events.is_empty() {
        parts.push(format!("最近发生：{}", scene.recent_events.join("；")));
    }
    if !scene.notes.trim().is_empty() {
        parts.push(format!("补充：{}", scene.notes.trim()));
    }
    if let Some(extra) = extra.map(str::trim).filter(|value| !value.is_empty()) {
        parts.push(format!("画面要求：{extra}"));
    }
    format!(
        "二次元动画场景插画，{}。电影感构图，环境光与氛围一致，不出现文字、水印或现代 UI。",
        if parts.is_empty() {
            "一个安静的角色扮演场景".to_string()
        } else {
            parts.join("；")
        }
    )
}

async fn generate_scene_image(
    state: &Arc<ApiState>,
    target: ChatTarget,
    chat_id: &str,
    body: SceneImageRequest,
) -> Result<Json<Value>, ApiError> {
    let mut chat = load_chat(state, target.clone(), chat_id)?;
    let scene = chat.scene_state().unwrap_or_default();
    let prompt = scene_image_prompt(&scene, body.prompt.as_deref());
    let image = state
        .services
        .image
        .as_ref()
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "未配置图像服务"))?;
    let result = image
        .generate(ImageRequest {
            prompt: prompt.clone(),
            size: Some("1024x1024".into()),
            model: Some(state.services.image_model.clone()),
            provider: None,
            response_format: Some("b64_json".into()),
        })
        .await
        .map_err(|err| ApiError::new(StatusCode::BAD_GATEWAY, err.to_string()))?;
    let url = if let Some(bytes) = result.bytes {
        let dir = state.engine.store.media_dir().join("scenes");
        std::fs::create_dir_all(&dir).map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("创建场景图目录失败: {err}"),
            )
        })?;
        let name = format!(
            "{}.{}",
            uuid::Uuid::new_v4(),
            dimworld_services::image_extension(&bytes)
        );
        std::fs::write(dir.join(&name), &bytes).map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("保存场景图失败: {err}"),
            )
        })?;
        format!("media/scenes/{name}")
    } else {
        result
            .url
            .ok_or_else(|| ApiError::new(StatusCode::BAD_GATEWAY, "图像服务没有返回图片"))?
    };
    let mut next = scene;
    next.image_url = Some(url.clone());
    next.updated_at_ms = dimworld_store::current_time_ms();
    chat.set_scene_state(&next);
    save_chat(state, target, chat_id, &chat)?;
    Ok(Json(json!({
        "url": url,
        "prompt": prompt,
        "scene": next,
    })))
}

pub(crate) async fn generate_character_scene_image(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
    Json(body): Json<SceneImageRequest>,
) -> Result<Json<Value>, ApiError> {
    generate_scene_image(&state, ChatTarget::Character(character), &chat_id, body).await
}

pub(crate) async fn generate_group_scene_image(
    State(state): State<Arc<ApiState>>,
    Path((group, chat_id)): Path<(String, String)>,
    Json(body): Json<SceneImageRequest>,
) -> Result<Json<Value>, ApiError> {
    generate_scene_image(&state, ChatTarget::Group(group), &chat_id, body).await
}

fn apply_update(chat: &mut ChatFile, body: ChatStateUpdate) -> Result<(), ApiError> {
    let update = normalize_update(body)?;
    chat.set_scene_state(&update.scene);
    chat.set_actor_beliefs(&update.beliefs);
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SceneShift {
    pub from: String,
    pub to: String,
    /// 换场顺带推进的故事时钟；跨午夜时 `crossed_days` 为 1。
    pub clock: Option<dimworld_domain::ClockShift>,
}

/// 玩家换一次地点默认花掉的故事时间。会话设置 `travel_minutes` 可覆盖：
/// 校园日常一步五分钟，星际航行一步可能要半天。真正的远行仍由导演或角色
/// 用 `scene.update.advance_minutes` 补，这里只保证“走两步”不会零成本。
const TRAVEL_MINUTES: u32 = 20;

fn travel_minutes(chat: &ChatFile) -> u32 {
    chat.settings()
        .travel_minutes
        .map(|minutes| minutes.clamp(1, 1440))
        .unwrap_or(TRAVEL_MINUTES)
}

/// 玩家这句话如果明确“走进/钻进/穿过/回到”某个地点，就在生成前把
/// 场景地点推进到那里。不能等回复生成完再更新——否则角色会站在旧地点
/// 回应一个已经进新地点的玩家，场景会永远慢一拍。
pub(crate) fn apply_user_scene_cue(chat: &mut ChatFile, input: &str) -> bool {
    apply_user_scene_cue_shift(chat, input).is_some()
}

pub(crate) fn apply_user_scene_cue_shift(chat: &mut ChatFile, input: &str) -> Option<SceneShift> {
    // “我让霍恩去塔顶，自己留在齿轮室”不是在说玩家移动；玩家留在原地，
    // 只把被派遣的角色挪走。否则主场景会被错误推到塔顶。
    if ["我留在", "我留下", "我守在", "我待", "我自己留", "自己留在"]
        .iter()
        .any(|word| input.contains(word))
    {
        return None;
    }
    let Some(destination) = detect_scene_destination(input) else {
        return None;
    };
    let mut scene = chat.scene_state().unwrap_or_default();
    // 如果已知角色地点里有一个更完整的写法（“大钟楼齿轮室”），优先沿用，
    // 不要让“齿轮室”把同一个地点拆成两个场景。
    let destination = scene
        .actor_locations
        .values()
        .find(|known| same_place(known, &destination))
        .map(|known| known.trim().to_string())
        .unwrap_or(destination);
    let from = scene.location.trim().to_string();
    if same_place(&destination, &from) {
        return None;
    }
    let minutes = travel_minutes(chat);
    scene.location = destination.clone();
    // 天气跟着地点走：回到码头就恢复码头那场雨，进山就换成山里的雪。
    scene.adopt_location_weather();
    let clock = if chat.settings().story_time_enabled {
        Some(scene.advance_story_clock(minutes))
    } else {
        None
    };
    scene.updated_at_ms = dimworld_store::current_time_ms();
    chat.set_scene_state(&scene);
    Some(SceneShift {
        from,
        to: destination,
        clock,
    })
}

/// 解析“让 X 从 A 去 B”里的 B。不能直接对整句调用
/// `detect_scene_destination`，否则会先命中“从齿轮室”把出发地当目的地。
fn directed_destination(after: &str) -> Option<String> {
    let text = after.trim_start_matches(|c: char| "，,：:。. ".contains(c));
    if text.is_empty() {
        return None;
    }
    const MOVE_MARKERS: &[char] = &['去', '到', '回', '往'];
    let start = if text.starts_with('从') || text.starts_with('由') {
        text.char_indices()
            .skip(1)
            .find(|(_, ch)| MOVE_MARKERS.contains(ch))
            .map(|(index, _)| index)?
    } else {
        text.char_indices()
            .find(|(_, ch)| MOVE_MARKERS.contains(ch))
            .map(|(index, _)| index)?
    };
    detect_scene_destination(&text[start..])
}

/// 玩家移动时顺带说的“霍恩跟上 / 艾达留下”是硬调度，不能只靠演员
/// 自己在 JSON 里填 `move_to`。在生成前先把被点名跟随的人挪到新地点，
/// 被点名留守的人保持旧地点；演员之后再填 `move_to` 仍然有效。
pub(crate) fn apply_follow_cue(
    chat: &mut ChatFile,
    input: &str,
    actors: &[(String, String)],
) -> bool {
    let Some(scene) = chat.scene_state() else {
        return false;
    };
    let destination = scene
        .actor_locations
        .values()
        .find(|known| same_place(known, &scene.location))
        .map(|known| known.trim().to_string())
        .unwrap_or_else(|| scene.location.trim().to_string());
    if destination.is_empty() {
        return false;
    }
    const FOLLOW: &[&str] = &[
        "跟上", "跟来", "跟着", "一起", "随我", "过来", "也来", "带上", "带我", "带着", "带著",
        "带同", "同行",
    ];
    const STAY: &[&str] = &[
        "留在",
        "留下",
        "守着",
        "别动",
        "待在这",
        "留在这",
        "看住",
        "原地",
    ];
    let mut moved_any = false;
    let mut named = false;
    for (actor_id, actor_name) in actors {
        let name = actor_name.trim();
        if name.is_empty() || !input.contains(name) {
            continue;
        }
        named = true;
        let offset = input.find(name).unwrap_or(0);
        let before = input[..offset]
            .chars()
            .rev()
            .take(8)
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>();
        let after = input[offset + name.len()..]
            .trim_start_matches(|c: char| "，,：:。. ".contains(c))
            .split(['；', ';', '。', '，', ','])
            .next()
            .unwrap_or("")
            .chars()
            .take(24)
            .collect::<String>();
        if STAY.iter().any(|word| after.contains(word)) {
            continue;
        }
        // “我把手轮交给柯拉，自己回齿轮室”里，柯拉是交接对象，不是移动的人。
        // 只有明确的跟随词（带着/带上/跟上/一起…）才允许越过交接、吩咐类动词。
        let window = format!("{before}{after}");
        let explicit_follow = FOLLOW.iter().any(|word| window.contains(word));
        let handoff_before = [
            "交给", "递给", "给", "问", "对", "叫", "让", "请", "找", "替", "帮", "通知", "告诉",
        ]
        .iter()
        .any(|word| before.ends_with(word));
        // “让霍恩从齿轮室去塔顶夹层”“派福斯到锅炉房”是明确的派遣移动；
        // 而“让柯拉把手轮松开”只是吩咐，不能把柯拉挪走。
        let directed_target = if ["让", "叫", "请", "派"]
            .iter()
            .any(|word| before.ends_with(word))
        {
            directed_destination(&after)
        } else {
            None
        };
        // “霍恩去塔顶夹层”“柯拉去锅炉房看阀门”即使没有“让/派”，
        // 句首的“去/到/回”也是这个角色自己的移动目的地。不能退回
        // 玩家当前地点，否则角色只会被钉在原地。
        let after_target = directed_destination(&after);
        let directed_move =
            directed_target.is_some() || (after_target.is_some() && !handoff_before);
        let wants_move = explicit_follow
            || directed_move
            || (detect_scene_destination(&after).is_some() && !handoff_before)
            || before.ends_with("带");
        if wants_move {
            let actor_target = if let Some(value) = directed_target.or(after_target) {
                crate::ensemble::sanitize_move_to(&value)
            } else {
                destination.clone()
            };
            moved_any |= move_actor(chat, actor_id, &actor_target);
        }
    }
    // “我们一起走”没有点名时，默认全队跟随；有明确留守指令时不触发。
    if !named && input.contains("一起") && !STAY.iter().any(|word| input.contains(word)) {
        for (actor_id, _) in actors {
            moved_any |= move_actor(chat, actor_id, &destination);
        }
    }
    // 旧数据里 `present` 可能还留着已经分出去的人；即便这一拍没人移动，
    // 也要按 actor_locations 校正一次，避免玩家消息带上全群成员。
    if let Some(mut latest) = chat.scene_state() {
        latest.normalize_present();
        chat.set_scene_state(&latest);
    }
    moved_any
}

/// 玩家离开旧地点时，把还没单独定位的群成员钉在旧地点。
/// 之后谁在回复里声明 `move_to`，谁才真正跟过去；没声明的就留在原地。
pub(crate) fn pin_actors_to_location(chat: &mut ChatFile, actor_ids: &[String], location: &str) {
    let location = location.trim();
    if location.is_empty() || actor_ids.is_empty() {
        return;
    }
    let mut scene = chat.scene_state().unwrap_or_default();
    for actor_id in actor_ids {
        if scene
            .actor_locations
            .get(actor_id)
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false)
        {
            continue;
        }
        scene.pin_actor(actor_id, location);
    }
    chat.set_scene_state(&scene);
}

/// 角色在回复里声明自己移动到了新地点。只认短地点名，防止把整句解释
/// 写进场景字段。
pub(crate) fn move_actor(chat: &mut ChatFile, actor_id: &str, location: &str) -> bool {
    let location = location.trim();
    if location.is_empty() || location.chars().count() > 24 {
        return false;
    }
    let mut scene = chat.scene_state().unwrap_or_default();
    if scene
        .actor_locations
        .get(actor_id)
        .map(|value| value.trim() == location)
        .unwrap_or(false)
    {
        return false;
    }
    scene.pin_actor(actor_id, location);
    scene.updated_at_ms = dimworld_store::current_time_ms();
    chat.set_scene_state(&scene);
    true
}

/// 角色现在在哪个地点；旧数据没有分区时回落到全局地点。
pub(crate) fn actor_location(chat: &ChatFile, actor_id: &str) -> String {
    chat.scene_state()
        .map(|scene| scene.actor_location(actor_id).trim().to_string())
        .unwrap_or_default()
}

/// 同一地点里的角色 id。`fallback` 用于旧数据：没有 actor_locations 时
/// 沿用调用方原来的在场名单，不突然把所有人拆散。
pub(crate) fn actors_at_same_location(
    chat: &ChatFile,
    members: &[String],
    actor_id: &str,
    fallback: &[String],
) -> Vec<String> {
    let Some(scene) = chat.scene_state() else {
        return fallback.to_vec();
    };
    if scene.actor_locations.is_empty() {
        return fallback.to_vec();
    }
    let location = scene.actor_location(actor_id).trim();
    let mut ids: Vec<String> = members
        .iter()
        .filter(|id| same_place(scene.actor_location(id), location))
        .cloned()
        .collect();
    if !ids.iter().any(|id| id == actor_id) {
        ids.push(actor_id.to_string());
    }
    ids
}

/// 把演员副本里的全局场景改成他自己的地点；清掉全场景的 recent_events，
/// 防止把别处的“刚发生的事”塞进他的提示词。聊天历史里的地点标签会做
/// 第二层隔离。
pub(crate) fn localize_scene_for_actor(chat: &mut ChatFile, actor_id: &str) {
    let Some(mut scene) = chat.scene_state() else {
        return;
    };
    let location = scene.actor_location(actor_id).trim().to_string();
    if location.is_empty() {
        return;
    }
    if !same_place(&location, &scene.location) {
        scene.location = location;
        scene.recent_events.clear();
        scene.notes.clear();
        scene.present.clear();
    }
    chat.set_scene_state(&scene);
}

/// 消息落盘时记下它发生在哪个地点。旧消息没有这个字段时按公开历史处理。
pub(crate) fn set_message_location(message: &mut ChatMessage, location: &str) {
    set_message_location_with_also(message, location, &[]);
}

/// 移动中的一条消息同时属于新旧两个地点：新地点的人看到“玩家到了”，
/// 旧地点的人看到“玩家走了”。这样旧场景的角色能对离开有反应，但不会
/// 看到之后新场景里发生的事。
pub(crate) fn set_message_location_with_also(
    message: &mut ChatMessage,
    location: &str,
    also: &[String],
) {
    let location = location.trim();
    if location.is_empty() {
        return;
    }
    if !message.extra.is_object() {
        message.extra = json!({});
    }
    if let Some(object) = message.extra.as_object_mut() {
        object.insert(
            "dimworld_scene_location".into(),
            json!(location.to_string()),
        );
        let also: Vec<&str> = also
            .iter()
            .map(|value| value.trim())
            .filter(|value| !value.is_empty() && *value != location)
            .collect();
        if !also.is_empty() {
            object.insert("dimworld_scene_location_also".into(), json!(also));
        }
    }
}

pub(crate) fn message_location(message: &ChatMessage) -> Option<&str> {
    message
        .extra
        .get("dimworld_scene_location")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// 演员能不能看到这条消息：同地点，或这条消息是自己的，或旧数据没标地点。
pub(crate) fn message_visible_at(message: &ChatMessage, actor_id: &str, location: &str) -> bool {
    if message.speaker_id().as_deref() == Some(actor_id) {
        return true;
    }
    match message_location(message) {
        Some(message_location) => {
            if same_place(message_location, location) {
                return true;
            }
            message
                .extra
                .get("dimworld_scene_location_also")
                .and_then(Value::as_array)
                .map(|also| {
                    also.iter()
                        .filter_map(Value::as_str)
                        .any(|value| same_place(value, location))
                })
                .unwrap_or(false)
        }
        None => true,
    }
}

/// 摘要用：这条消息是否属于这个地点（不按某个演员的私密可见性算）。
pub(crate) fn message_visible_at_location(message: &ChatMessage, location: &str) -> bool {
    message_visible_at(message, "", location)
}

fn detect_scene_destination(input: &str) -> Option<String> {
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
                if let Some(index) = destination.find(stop) {
                    if index > 0 {
                        destination = destination[..index].trim();
                    }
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

fn normalize_update(mut body: ChatStateUpdate) -> Result<ChatStateUpdate, ApiError> {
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
    let chat = load_chat(&state, ChatTarget::Character(character.clone()), &chat_id)?;
    let card = state.engine.store.load_character(&character).ok();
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
    )
    .await?;
    Ok(Json(update_preview(update)?))
}

pub(crate) async fn extract_group_state(
    State(state): State<Arc<ApiState>>,
    Path((group, chat_id)): Path<(String, String)>,
    Json(body): Json<ExtractStateRequest>,
) -> Result<Json<ChatStateResponse>, ApiError> {
    let chat = load_chat(&state, ChatTarget::Group(group.clone()), &chat_id)?;
    let group_card = state.engine.store.load_group(&group).ok();
    let mut names = BTreeMap::new();
    if let Some(group_card) = &group_card {
        for member in &group_card.members {
            if let Ok(card) = state.engine.store.load_character(member) {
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
    )
    .await?;
    Ok(Json(update_preview(update)?))
}

fn update_preview(update: ChatStateUpdate) -> Result<ChatStateResponse, ApiError> {
    let update = normalize_update(update)?;
    Ok(ChatStateResponse {
        scene: update.scene,
        beliefs: update.beliefs,
        causal: Vec::new(),
        offscreen: Vec::new(),
        plans: Vec::new(),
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
    )
    .await
    .map_err(|error| error.message)?;
    let update = normalize_update(update).map_err(|error| error.message)?;
    let latest_location = chat.scene_state().map(|scene| scene.location);
    let latest_turn = transcript(&chat, &names, 4, latest_location.as_deref());
    // 推断期间用户可能已经发了下一轮；落盘前抢一次生成租约，抢不到就放弃这次
    // 后台更新，避免把刚追加的消息整份覆盖掉。
    let (lease_kind, lease_id) = match &target {
        ChatTarget::Character(character_id) => ("chat", character_id.as_str()),
        ChatTarget::Group(group_id) => ("group", group_id.as_str()),
    };
    let _lease = state
        .engine
        .store
        .try_lock_generation(lease_kind, lease_id, chat_id)
        .map_err(|error| error.to_string())?;
    if _lease.is_none() {
        tracing::debug!(chat = chat_id, "自动状态更新跳过：会话正在生成");
        return Ok(());
    }
    let mut latest = load_chat(state, target.clone(), chat_id).map_err(|error| error.message)?;
    // 自动更新比手动保存保守：模型没填的字段保留旧值，已存在的角色认知只按
    // (actor,target) 覆盖，避免每轮把没提到的关系全部清空。
    let mut scene = latest.scene_state().unwrap_or_default();
    if update.scene.day.is_some() {
        scene.day = update.scene.day;
    }
    if !update.scene.time_of_day.trim().is_empty() {
        scene.time_of_day = update.scene.time_of_day;
    }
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
    for incoming in update.beliefs {
        if incoming.actor_id.trim().is_empty() || incoming.target_id.trim().is_empty() {
            continue;
        }
        if let Some(existing) = beliefs.iter_mut().find(|belief| {
            belief.actor_id == incoming.actor_id && belief.target_id == incoming.target_id
        }) {
            *existing = incoming;
        } else {
            beliefs.push(incoming);
        }
    }
    latest.set_actor_beliefs(&beliefs);
    save_chat(state, target, chat_id, &latest).map_err(|error| error.message)
}

async fn extract_state(
    state: &ApiState,
    chat: &ChatFile,
    label: &str,
    names: &BTreeMap<String, String>,
    limit: Option<usize>,
    current_scene: Option<&SceneState>,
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
         输出结构：{{\"scene\":{{\"day\":null或数字,\"time_of_day\":\"\",\"location\":\"\",\"present\":[],\"recent_events\":[],\"notes\":\"\"}},\"beliefs\":[{{\"actor_id\":\"\",\"target_id\":\"\",\"attitude\":\"\",\"trust\":0,\"knows\":[],\"notes\":\"\"}}]}}\n\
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
    let (text, _) = collect_stream(state.engine.model.clone(), request, EXTRACT_TIMEOUT)
        .await
        .map_err(|error| match error {
            AuxStreamError::Timeout => ApiError::new(StatusCode::GATEWAY_TIMEOUT, "场景推断超时"),
            AuxStreamError::Upstream(message) => ApiError::new(
                StatusCode::BAD_GATEWAY,
                format!("场景推断上游失败：{message}"),
            ),
        })?;
    let value = parse_json_object(&text)?;
    let update: ChatStateUpdate = serde_json::from_value(value).map_err(|_| {
        ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "模型返回的场景状态字段不完整",
        )
    })?;
    Ok(update)
}

fn transcript(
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

fn location_mentioned(location: &str, text: &str) -> bool {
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

fn cast_list(names: &BTreeMap<String, String>) -> String {
    let mut cast = names
        .iter()
        .map(|(id, name)| format!("{id}（{name}）"))
        .collect::<Vec<_>>();
    cast.push("user（用户）".into());
    cast.join("、")
}

fn parse_json_object(text: &str) -> Result<serde_json::Value, ApiError> {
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

fn normalize_scene(mut scene: SceneState) -> SceneState {
    scene.time_of_day = clip(scene.time_of_day.trim(), 80);
    scene.weather = clip(scene.weather.trim(), 40);
    scene.location = clip(scene.location.trim(), 200);
    normalize_scene_weather(&mut scene);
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

/// 天气按地点存：键和值都要裁剪，空值丢掉；当前场景的 `weather` 是
/// `location_weather` 里那一格的镜像——手填了天气就写回表，没填就恢复
/// 当地上次的天气。
fn normalize_scene_weather(scene: &mut SceneState) {
    let mut weather_by_place = BTreeMap::new();
    for (place, weather) in std::mem::take(&mut scene.location_weather) {
        let place = clip(place.trim(), 200);
        let weather = clip(weather.trim(), 40);
        if place.is_empty() || weather.is_empty() {
            continue;
        }
        weather_by_place.insert(place, weather);
        if weather_by_place.len() >= 200 {
            break;
        }
    }
    scene.location_weather = weather_by_place;
    if !scene.weather.trim().is_empty() {
        let place = scene.location.trim().to_string();
        let weather = scene.weather.trim().to_string();
        scene.set_weather_at(&place, &weather);
    } else {
        scene.adopt_location_weather();
    }
}

fn normalize_beliefs(beliefs: Vec<ActorBelief>) -> Result<Vec<ActorBelief>, ApiError> {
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

fn dedupe_trimmed(items: Vec<String>, limit: usize, max_chars: usize) -> Vec<String> {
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

fn clip(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_update_dedupes_and_clamps() {
        let mut chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: Vec::new(),
            timing_len_hint: None,
        };
        apply_update(
            &mut chat,
            ChatStateUpdate {
                scene: SceneState {
                    day: Some(2.5),
                    time_of_day: " 傍晚 ".into(),
                    weather: " 细雪 ".into(),
                    location_weather: BTreeMap::new(),
                    location: " 北境旅店 ".into(),
                    present: vec!["lyra".into(), " lyra ".into(), "".into()],
                    actor_locations: BTreeMap::new(),
                    location_summaries: BTreeMap::new(),
                    location_summary_counts: BTreeMap::new(),
                    recent_events: vec!["雪停了".into(), "雪停了".into()],
                    notes: "炉火很旺".into(),
                    image_url: None,
                    clock_minutes: 0,
                    updated_at_ms: 0,
                },
                beliefs: vec![
                    ActorBelief {
                        actor_id: " lyra ".into(),
                        target_id: "user".into(),
                        attitude: "戒备".into(),
                        trust: 300,
                        knows: vec!["用户带着剑".into()],
                        notes: String::new(),
                    },
                    ActorBelief {
                        actor_id: "lyra".into(),
                        target_id: "user".into(),
                        attitude: "愿意合作".into(),
                        trust: -300,
                        knows: vec![],
                        notes: String::new(),
                    },
                    ActorBelief::default(),
                ],
            },
        )
        .unwrap();
        let scene = chat.scene_state().unwrap();
        assert_eq!(scene.time_of_day, "傍晚");
        assert_eq!(scene.location, "北境旅店");
        assert_eq!(scene.weather, "细雪");
        assert_eq!(
            scene.weather_at("北境旅店"),
            Some("细雪"),
            "手填的天气要记到当前地点，换场后才能恢复"
        );
        assert_eq!(scene.present, vec!["lyra"]);
        assert_eq!(scene.recent_events, vec!["雪停了"]);
        assert!(scene.updated_at_ms > 0);
        let beliefs = chat.actor_beliefs();
        assert_eq!(beliefs.len(), 1);
        assert_eq!(beliefs[0].attitude, "愿意合作");
        assert_eq!(beliefs[0].trust, -100);
        assert_eq!(chat.beliefs_for("lyra").len(), 1);
        assert!(chat.beliefs_for("other").is_empty());
    }

    #[test]
    fn location_guard_uses_latest_turn_not_old_scene() {
        let latest =
            "[用户(user)] 我拎起矿灯，带阿尔缇钻进旧巷道。\n[阿尔缇(yongzhe_aerdi)] 跟紧。";
        assert!(location_mentioned("旧巷道·塌方段", latest));
        assert!(!location_mentioned("地下迷宫入口·斜井", latest));
        assert!(location_mentioned(
            "废弃泵房·风井",
            "我们从风井爬进废弃泵房。"
        ));
        assert!(!location_mentioned(
            "地面工地·审查营地",
            "我们从风井爬进废弃泵房。"
        ));
    }

    #[test]
    fn user_movement_advances_scene_before_reply() {
        assert_eq!(
            detect_scene_destination("我拎起矿灯，带阿尔缇穿过塌方口，钻进旧巷道。").as_deref(),
            Some("旧巷道")
        );
        assert_eq!(
            detect_scene_destination("我从风井爬进废弃泵房，踩到满地锈水。").as_deref(),
            Some("废弃泵房")
        );
        assert_eq!(
            detect_scene_destination("我们从检修梯爬出泵房，回到地面工地。").as_deref(),
            Some("地面工地")
        );
        assert_eq!(
            detect_scene_destination(
                "我让艾达解开锁扣，带她一起去锅炉房；霍恩，你从夹层直接去锅炉房等我们。"
            )
            .as_deref(),
            Some("锅炉房")
        );
        assert_eq!(
            detect_scene_destination("我带着柯拉和艾达去锅炉房检查阀门。").as_deref(),
            Some("锅炉房")
        );
        assert_eq!(
            detect_scene_destination("我和霍恩回齿轮室找福斯对时间。").as_deref(),
            Some("齿轮室")
        );
        // 小说里最常见的两种写法：「往码头走去」「走向码头」。
        assert_eq!(
            detect_scene_destination("我起身推开木门，沿着石阶往码头走去。").as_deref(),
            Some("码头")
        );
        assert_eq!(
            detect_scene_destination("我把刀收回鞘里，走向钟楼。").as_deref(),
            Some("钟楼")
        );
        assert_eq!(detect_scene_destination("我抬手示意工人把灯压暗。"), None);
        // 口语语气词不能粘进地点名，否则“码头了”会和“码头”分成两个地点。
        assert_eq!(
            detect_scene_destination("渔船，我回码头了。").as_deref(),
            Some("码头")
        );
        assert_eq!(detect_scene_destination("我先去酒馆吧。").as_deref(), Some("酒馆"));

        let mut chat = ChatFile::default();
        assert!(apply_user_scene_cue(&mut chat, "我钻进旧巷道。"));
        assert_eq!(chat.scene_state().unwrap().location, "旧巷道");
        assert!(!apply_user_scene_cue(&mut chat, "我钻进旧巷道。"));
    }

    #[test]
    fn place_alias_keeps_the_full_location_name() {
        assert!(same_place("大钟楼齿轮室", "齿轮室"));
        assert!(same_place("旧巷道·塌方段", "旧巷道"));
        assert!(!same_place("塔顶夹层", "锅炉房"));

        let mut chat = ChatFile::default();
        let mut scene = SceneState {
            location: "塔顶夹层".into(),
            ..Default::default()
        };
        scene.pin_actor("aida", "大钟楼齿轮室");
        chat.set_scene_state(&scene);
        let shift = apply_user_scene_cue_shift(&mut chat, "我顺着检修梯回到齿轮室。").unwrap();
        assert_eq!(shift.from, "塔顶夹层");
        assert_eq!(shift.to, "大钟楼齿轮室");
        assert_eq!(chat.scene_state().unwrap().location, "大钟楼齿轮室");
    }

    #[test]
    fn moving_between_places_costs_story_time() {
        let mut chat = ChatFile::default();
        let mut settings = chat.settings();
        settings.story_time_enabled = true;
        chat.set_settings(&settings);
        let mut scene = SceneState {
            location: "大钟楼齿轮室".into(),
            time_of_day: "傍晚".into(),
            day: Some(2.0),
            ..Default::default()
        };
        scene.set_story_clock(1440 + 17 * 60 + 50);
        chat.set_scene_state(&scene);

        let shift = apply_user_scene_cue_shift(&mut chat, "我推门走进锅炉房。").unwrap();
        let clock = shift.clock.expect("换场必须带时钟推进");
        assert_eq!(clock.minutes, TRAVEL_MINUTES);
        assert_eq!(clock.crossed_days, 0, "17:50 加 20 分钟还在同一天");
        assert_eq!(clock.to_label, "第 2 天 黄昏 18:10");
        let scene = chat.scene_state().unwrap();
        assert_eq!(scene.location, "锅炉房");
        assert_eq!(
            scene.story_clock(),
            1440 + 17 * 60 + 50 + TRAVEL_MINUTES as u64
        );
        assert_eq!(scene.time_of_day, "黄昏");

        // 会话可以改换场耗时：星际跳一次 6 小时，校园一步 5 分钟。
        let mut slow = ChatFile::default();
        let mut settings = slow.settings();
        settings.travel_minutes = Some(360);
        settings.story_time_enabled = true;
        slow.set_settings(&settings);
        slow.set_scene_state(&SceneState {
            location: "港口".into(),
            ..Default::default()
        });
        let shift = apply_user_scene_cue_shift(&mut slow, "我走向码头。").unwrap();
        assert_eq!(shift.clock.expect("换场要带时钟").minutes, 360);

        // 越界值按一天封顶，不能一步跨一年。
        let mut wild = ChatFile::default();
        let mut settings = wild.settings();
        settings.travel_minutes = Some(99_999);
        settings.story_time_enabled = true;
        wild.set_settings(&settings);
        wild.set_scene_state(&SceneState {
            location: "港口".into(),
            ..Default::default()
        });
        let shift = apply_user_scene_cue_shift(&mut wild, "我走向码头。").unwrap();
        assert_eq!(shift.clock.expect("换场要带时钟").minutes, 1440);
    }

    #[test]
    fn moving_with_story_time_off_keeps_the_clock_still() {
        let mut chat = ChatFile::default();
        let mut scene = SceneState {
            location: "大钟楼齿轮室".into(),
            ..Default::default()
        };
        scene.set_story_clock(1440 + 17 * 60 + 50);
        chat.set_scene_state(&scene);

        let shift = apply_user_scene_cue_shift(&mut chat, "我推门走进锅炉房。").unwrap();
        assert!(shift.clock.is_none(), "关掉故事时间后换场不扣分钟");
        let scene = chat.scene_state().unwrap();
        assert_eq!(scene.location, "锅炉房");
        assert_eq!(scene.story_clock(), 1440 + 17 * 60 + 50, "时钟保持原值");
    }

    #[test]
    fn follow_and_stay_cues_split_the_party_before_generation() {
        let mut chat = ChatFile::default();
        let mut scene = SceneState {
            location: "大钟楼齿轮室".into(),
            ..Default::default()
        };
        scene.pin_actor("aida", "大钟楼齿轮室");
        scene.pin_actor("horn", "大钟楼齿轮室");
        chat.set_scene_state(&scene);

        let shift = apply_user_scene_cue_shift(
            &mut chat,
            "我钻进塔顶夹层。霍恩，你跟上来；艾达，你留在齿轮室看着锁链。",
        )
        .unwrap();
        pin_actors_to_location(&mut chat, &["aida".into(), "horn".into()], &shift.from);
        assert!(apply_follow_cue(
            &mut chat,
            "我钻进塔顶夹层。霍恩，你跟上来；艾达，你留在齿轮室看着锁链。",
            &[
                ("aida".into(), "艾达".into()),
                ("horn".into(), "霍恩".into()),
            ],
        ));
        assert_eq!(actor_location(&chat, "aida"), "大钟楼齿轮室");
        assert_eq!(actor_location(&chat, "horn"), "塔顶夹层");
    }

    #[test]
    fn named_actors_follow_a_move_cue_without_a_follow_word() {
        let mut chat = ChatFile::default();
        let mut scene = SceneState {
            location: "大钟楼齿轮室".into(),
            ..Default::default()
        };
        scene.pin_actor("aida", "大钟楼齿轮室");
        scene.pin_actor("horn", "大钟楼齿轮室");
        chat.set_scene_state(&scene);
        let input = "我敲掉锁扣铆钉，带艾达一起去锅炉房；霍恩，你从夹层直接去锅炉房等我们。";
        let shift = apply_user_scene_cue_shift(&mut chat, input).unwrap();
        assert_eq!(shift.to, "锅炉房");
        pin_actors_to_location(&mut chat, &["aida".into(), "horn".into()], &shift.from);
        assert!(apply_follow_cue(
            &mut chat,
            input,
            &[
                ("aida".into(), "艾达".into()),
                ("horn".into(), "霍恩".into()),
            ],
        ));
        assert_eq!(actor_location(&chat, "aida"), "锅炉房");
        assert_eq!(actor_location(&chat, "horn"), "锅炉房");
    }

    #[test]
    fn carry_cue_moves_every_named_companion() {
        let mut chat = ChatFile::default();
        let mut scene = SceneState {
            location: "大钟楼齿轮室".into(),
            ..Default::default()
        };
        scene.pin_actor("cora", "大钟楼齿轮室");
        scene.pin_actor("aida", "大钟楼齿轮室");
        scene.pin_actor("horn", "大钟楼齿轮室");
        scene.pin_actor("fuse", "大钟楼齿轮室");
        chat.set_scene_state(&scene);
        let input = "我带着柯拉和艾达去锅炉房检查阀门。福斯、霍恩留在齿轮室守住现场。";
        let shift = apply_user_scene_cue_shift(&mut chat, input).unwrap();
        apply_follow_cue(
            &mut chat,
            input,
            &[
                ("cora".into(), "柯拉".into()),
                ("aida".into(), "艾达".into()),
                ("fuse".into(), "福斯".into()),
                ("horn".into(), "霍恩".into()),
            ],
        );
        assert_eq!(actor_location(&chat, "cora"), "锅炉房");
        assert_eq!(actor_location(&chat, "aida"), "锅炉房");
        assert_eq!(actor_location(&chat, "fuse"), "大钟楼齿轮室");
        assert_eq!(actor_location(&chat, "horn"), "大钟楼齿轮室");
        assert_eq!(shift.to, "锅炉房");
    }

    #[test]
    fn directed_move_sends_one_actor_while_player_stays() {
        let mut chat = ChatFile::default();
        let mut scene = SceneState {
            location: "大钟楼齿轮室".into(),
            ..Default::default()
        };
        for id in ["horn", "fuse"] {
            scene.pin_actor(id, "大钟楼齿轮室");
        }
        for id in ["cora", "aida"] {
            scene.pin_actor(id, "锅炉房");
        }
        chat.set_scene_state(&scene);
        let input =
            "我让霍恩从齿轮室去塔顶夹层查钟声，自己留在齿轮室盯着福斯；柯拉和艾达继续守锅炉房。";
        assert!(apply_user_scene_cue_shift(&mut chat, input).is_none());
        apply_follow_cue(
            &mut chat,
            input,
            &[
                ("cora".into(), "柯拉".into()),
                ("aida".into(), "艾达".into()),
                ("fuse".into(), "福斯".into()),
                ("horn".into(), "霍恩".into()),
            ],
        );
        assert_eq!(actor_location(&chat, "horn"), "塔顶夹层");
        assert_eq!(actor_location(&chat, "cora"), "锅炉房");
        assert_eq!(actor_location(&chat, "aida"), "锅炉房");
        assert_eq!(actor_location(&chat, "fuse"), "大钟楼齿轮室");
        assert_eq!(chat.scene_state().unwrap().location, "大钟楼齿轮室");
    }

    #[test]
    fn bare_move_cue_sends_each_actor_to_their_own_destination() {
        let mut chat = ChatFile::default();
        let mut scene = SceneState {
            location: "大钟楼齿轮室".into(),
            ..Default::default()
        };
        for id in ["horn", "fuse", "cora", "aida"] {
            scene.pin_actor(id, "大钟楼齿轮室");
        }
        chat.set_scene_state(&scene);
        let input =
            "我留在齿轮室；霍恩去塔顶夹层查钟绳，艾达去钟摆回廊查齿轮印，柯拉去锅炉房看阀门。";
        assert!(apply_user_scene_cue_shift(&mut chat, input).is_none());
        apply_follow_cue(
            &mut chat,
            input,
            &[
                ("cora".into(), "柯拉".into()),
                ("aida".into(), "艾达".into()),
                ("fuse".into(), "福斯".into()),
                ("horn".into(), "霍恩".into()),
            ],
        );
        assert_eq!(actor_location(&chat, "horn"), "塔顶夹层");
        assert_eq!(actor_location(&chat, "aida"), "钟摆回廊");
        assert_eq!(actor_location(&chat, "cora"), "锅炉房");
        assert_eq!(actor_location(&chat, "fuse"), "大钟楼齿轮室");
        assert_eq!(chat.scene_state().unwrap().location, "大钟楼齿轮室");
    }

    #[test]
    fn handoff_object_does_not_follow_the_player() {
        let mut chat = ChatFile::default();
        let mut scene = SceneState {
            location: "锅炉房".into(),
            ..Default::default()
        };
        scene.pin_actor("cora", "锅炉房");
        scene.pin_actor("aida", "锅炉房");
        scene.pin_actor("horn", "大钟楼齿轮室");
        chat.set_scene_state(&scene);
        let input = "我把手轮交给柯拉，沿检修梯回到齿轮室，推门问霍恩：后楼梯的插销到底怎么回事？艾达留在锅炉房盯表。";
        let shift = apply_user_scene_cue_shift(&mut chat, input).unwrap();
        assert_eq!(shift.to, "大钟楼齿轮室");
        apply_follow_cue(
            &mut chat,
            input,
            &[
                ("cora".into(), "柯拉".into()),
                ("aida".into(), "艾达".into()),
            ],
        );
        assert_eq!(actor_location(&chat, "cora"), "锅炉房");
        assert_eq!(actor_location(&chat, "aida"), "锅炉房");
    }

    #[test]
    fn pinning_actor_offscreen_removes_it_from_present() {
        let mut scene = SceneState {
            location: "大钟楼齿轮室".into(),
            present: vec!["aida".into(), "horn".into()],
            ..Default::default()
        };
        scene.pin_actor("aida", "大钟楼齿轮室");
        scene.pin_actor("horn", "塔顶夹层");
        assert!(scene.present.iter().any(|id| id == "aida"));
        assert!(!scene.present.iter().any(|id| id == "horn"));
        assert_eq!(scene.actor_location("horn"), "塔顶夹层");
    }

    #[test]
    fn normalize_present_drops_offscreen_actors() {
        let mut locations = BTreeMap::new();
        locations.insert("aida".to_string(), "钟摆回廊".to_string());
        locations.insert("horn".to_string(), "塔顶夹层".to_string());
        locations.insert("fuse".to_string(), "齿轮室门口".to_string());
        let mut scene = SceneState {
            location: "大钟楼齿轮室".into(),
            present: vec!["aida".into(), "horn".into(), "fuse".into()],
            actor_locations: locations,
            ..Default::default()
        };
        scene.normalize_present();
        assert_eq!(scene.present, vec!["fuse".to_string()]);
    }

    #[test]
    fn same_place_treats_a_room_door_as_the_same_room() {
        assert!(same_place("大钟楼齿轮室", "齿轮室门口"));
        assert!(same_place("塔顶夹层入口", "塔顶夹层"));
        assert!(!same_place("塔顶夹层", "锅炉房"));
    }

    #[test]
    fn split_scene_messages_are_only_visible_at_their_location() {
        let mut chat = ChatFile::default();
        let mut scene = SceneState {
            location: "塔顶夹层".into(),
            ..Default::default()
        };
        scene.pin_actor("aida", "齿轮室");
        scene.pin_actor("horn", "塔顶夹层");
        chat.set_scene_state(&scene);

        let mut user_at_tower = ChatMessage::user("User", "我钻进塔顶夹层。");
        set_message_location(&mut user_at_tower, "塔顶夹层");
        let mut aida_at_gear = ChatMessage::assistant("艾达", "本机还留在齿轮室。");
        aida_at_gear.set_speaker_id("aida");
        set_message_location(&mut aida_at_gear, "齿轮室");
        let mut horn_at_tower = ChatMessage::assistant("霍恩", "我跟上来。");
        horn_at_tower.set_speaker_id("horn");
        set_message_location(&mut horn_at_tower, "塔顶夹层");
        let legacy = ChatMessage::assistant("艾达", "这是没有地点标签的旧消息。");

        assert!(message_visible_at(&user_at_tower, "horn", "塔顶夹层"));
        assert!(!message_visible_at(&user_at_tower, "aida", "齿轮室"));
        assert!(message_visible_at(&aida_at_gear, "aida", "齿轮室"));
        assert!(!message_visible_at(&aida_at_gear, "horn", "塔顶夹层"));
        assert!(message_visible_at(&horn_at_tower, "horn", "塔顶夹层"));
        assert!(message_visible_at(&legacy, "aida", "齿轮室"));
    }

    #[test]
    fn actor_move_and_pin_keep_split_locations_stable() {
        let mut chat = ChatFile::default();
        let mut scene = SceneState {
            location: "塔顶夹层".into(),
            ..Default::default()
        };
        scene.pin_actor("aida", "齿轮室");
        chat.set_scene_state(&scene);

        assert!(!move_actor(&mut chat, "aida", "齿轮室"));
        assert!(move_actor(&mut chat, "horn", "塔顶夹层"));
        assert_eq!(actor_location(&chat, "aida"), "齿轮室");
        assert_eq!(actor_location(&chat, "horn"), "塔顶夹层");
        let ids = actors_at_same_location(
            &chat,
            &["aida".into(), "horn".into()],
            "aida",
            &["aida".into(), "horn".into()],
        );
        assert_eq!(ids, vec!["aida".to_string()]);
    }
}

