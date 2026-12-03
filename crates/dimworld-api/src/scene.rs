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
use serde::Deserialize;

use crate::ApiError;
use crate::ApiState;
use crate::aux_stream::{AuxStreamError, collect_stream};

const EXTRACT_TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Debug, Clone)]
enum ChatTarget {
    Character(String),
    Group(String),
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ExtractStateRequest {
    #[serde(default)]
    limit: Option<usize>,
}

fn load_chat(state: &ApiState, target: ChatTarget, chat_id: &str) -> Result<ChatFile, ApiError> {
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

fn save_chat(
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
    ChatStateResponse {
        scene: chat.scene_state().unwrap_or_default(),
        beliefs: chat.actor_beliefs(),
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

fn apply_update(chat: &mut ChatFile, body: ChatStateUpdate) -> Result<(), ApiError> {
    let update = normalize_update(body)?;
    chat.set_scene_state(&update.scene);
    chat.set_actor_beliefs(&update.beliefs);
    Ok(())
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
    let update = extract_state(&state, &chat, &label, &names, body.limit).await?;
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
    let update = extract_state(&state, &chat, &label, &names, body.limit).await?;
    Ok(Json(update_preview(update)?))
}

fn update_preview(update: ChatStateUpdate) -> Result<ChatStateResponse, ApiError> {
    let update = normalize_update(update)?;
    Ok(ChatStateResponse {
        scene: update.scene,
        beliefs: update.beliefs,
    })
}

async fn extract_state(
    state: &ApiState,
    chat: &ChatFile,
    label: &str,
    names: &BTreeMap<String, String>,
    limit: Option<usize>,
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
         当前场景：{label}\n\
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
    chat.messages[start..]
        .iter()
        .filter_map(|message| {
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
            Some(format!("[{speaker}] {text}"))
        })
        .collect::<Vec<_>>()
        .join("\n")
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
}
