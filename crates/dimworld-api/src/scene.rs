//! 场景状态：当前时间/地点/在场/最近事件，以及角色对彼此的私有认知。
//!
//! 状态存在聊天 header 的 `chat_metadata.dimworld_scene_state` /
//! `dimworld_actor_beliefs`。这样分支、导出、恢复都会带着这一场的事实走，
//! 不需要再维护第二份索引。

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use dimworld_contract::{ChatStateResponse, ChatStateUpdate};
use dimworld_domain::{ActorBelief, ChatFile, SceneState};

use crate::ApiError;
use crate::ApiState;

enum ChatTarget {
    Character(String),
    Group(String),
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
    let mut scene = normalize_scene(body.scene);
    let beliefs = normalize_beliefs(body.beliefs)?;
    scene.updated_at_ms = dimworld_store::current_time_ms();
    chat.set_scene_state(&scene);
    chat.set_actor_beliefs(&beliefs);
    Ok(())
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
