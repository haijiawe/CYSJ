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
use dimworld_domain::{ActorBelief, ChatFile, SceneState};
use dimworld_llm::{ChatRequest, InMessage};
use dimworld_services::ImageRequest;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::ApiError;
use crate::ApiState;
use crate::aux_stream::{AuxStreamError, collect_stream};

const EXTRACT_TIMEOUT: Duration = Duration::from_secs(45);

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

/// 玩家这句话如果明确“走进/钻进/穿过/回到”某个地点，就在生成前把
/// 场景地点推进到那里。不能等回复生成完再更新——否则角色会站在旧地点
/// 回应一个已经进新地点的玩家，场景会永远慢一拍。
pub(crate) fn apply_user_scene_cue(chat: &mut ChatFile, input: &str) -> bool {
    let Some(destination) = detect_scene_destination(input) else {
        return false;
    };
    let mut scene = chat.scene_state().unwrap_or_default();
    if destination == scene.location.trim() {
        return false;
    }
    scene.location = destination;
    scene.updated_at_ms = dimworld_store::current_time_ms();
    chat.set_scene_state(&scene);
    true
}

fn detect_scene_destination(input: &str) -> Option<String> {
    const VERBS: &[&str] = &[
        "进入", "走进", "钻进", "穿过", "爬进", "爬上", "回到", "返回", "前往", "赶往",
        "奔向", "去往", "抵达", "到了", "赶到", "逃进", "退到", "撤到", "转移到", "上到",
        "下到", "推门进", "踏进", "迈入", "开进", "驶入",
    ];
    const PLACE_SUFFIXES: &[&str] = &[
        "巷道", "泵房", "风井", "工地", "营地", "房间", "大厅", "走廊", "门口", "塔顶",
        "地下", "地面", "仓库", "洞穴", "矿井", "矿洞", "村庄", "城镇", "街道", "广场",
        "码头", "车站", "宫殿", "教堂", "学院", "医院", "商店", "旅店", "酒馆", "花园",
        "庭院", "王都", "城门", "钟楼", "齿轮室", "检修口", "锅炉房", "塔楼", "档案廊",
        "回廊", "夹层", "丹房", "山门", "营地", "公路", "便利店", "楼梯间",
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
    let latest_turn = transcript(&chat, &names, 4);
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
        if current.is_empty()
            || next == current
            || location_mentioned(next, &latest_turn)
        {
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
    let transcript = transcript(chat, names, limit);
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

fn transcript(chat: &ChatFile, names: &BTreeMap<String, String>, limit: usize) -> String {
    let start = chat.messages.len().saturating_sub(limit);
    let latest_from = chat.messages.len().saturating_sub(4);
    chat.messages[start..]
        .iter()
        .enumerate()
        // 低声话只属于说话人和目标，不能变成所有人都能读到的场景事件。
        .filter(|(_, message)| message.extra.get("dimworld_earshot").is_none())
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
    scene.location = clip(scene.location.trim(), 200);
    scene.notes = clip(scene.notes.trim(), 2000);
    scene.present = dedupe_trimmed(scene.present, 40, 80);
    scene.recent_events = dedupe_trimmed(scene.recent_events, 30, 500);
    scene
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
                    location: " 北境旅店 ".into(),
                    present: vec!["lyra".into(), " lyra ".into(), "".into()],
                    recent_events: vec!["雪停了".into(), "雪停了".into()],
                    notes: "炉火很旺".into(),
                    image_url: None,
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
        let latest = "[用户(user)] 我拎起矿灯，带阿尔缇钻进旧巷道。\n[阿尔缇(yongzhe_aerdi)] 跟紧。";
        assert!(location_mentioned("旧巷道·塌方段", latest));
        assert!(!location_mentioned("地下迷宫入口·斜井", latest));
        assert!(location_mentioned("废弃泵房·风井", "我们从风井爬进废弃泵房。"));
        assert!(!location_mentioned("地面工地·审查营地", "我们从风井爬进废弃泵房。"));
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
        assert_eq!(detect_scene_destination("我抬手示意工人把灯压暗。"), None);

        let mut chat = ChatFile::default();
        assert!(apply_user_scene_cue(&mut chat, "我钻进旧巷道。"));
        assert_eq!(chat.scene_state().unwrap().location, "旧巷道");
        assert!(!apply_user_scene_cue(&mut chat, "我钻进旧巷道。"));
    }
}
