//! `ensemble/narrator_stage`：旁白生成结束后的回填阶段。
//!
//! 旁白和演员并行生成；演员落盘后把旁白插回这一轮用户消息前面，
//! 保持“旁白 → 玩家 → 角色”的阅读顺序。从 `ensemble.rs` 主闭包抽出。

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) async fn apply_narrator_insert(
    handle: tokio::task::JoinHandle<Option<(String, Option<SceneCamera>)>>,
    engine: &Engine,
    group_id: &str,
    chat_id: &str,
    user_message_index: usize,
    narrator_scene_key: &str,
    perspective: ScenePerspective,
    message_count: &mut usize,
) {
    match handle.await {
        Ok(Some((text, camera))) => {
            let Ok(mut latest) = engine.store.load_group_chat(group_id, chat_id) else {
                return;
            };
            let insert_at = if latest
                .messages
                .get(user_message_index)
                .is_some_and(|message| message.is_user)
            {
                user_message_index
            } else {
                latest
                    .messages
                    .iter()
                    .rposition(|message| message.is_user)
                    .unwrap_or(latest.messages.len())
            };
            let mut message = ChatMessage::assistant("旁白", &text);
            let mut extra = json!({
                "narrator": true,
                "scene": narrator_scene_key,
                "perspective": perspective.as_str(),
                "dimworld_scene_location": latest
                    .scene_state()
                    .map(|state| state.location.trim().to_string())
                    .unwrap_or_default(),
            });
            if let Some(camera) = &camera
                && !camera.is_empty()
            {
                extra["dimworld_camera"] = serde_json::to_value(camera).unwrap_or(Value::Null);
            }
            message.extra = extra;
            dimworld_core::story_time::stamp_next(&latest.messages[..insert_at], &mut message);
            latest.messages.insert(insert_at, message);
            if let Err(err) = engine.store.save_group_chat(group_id, chat_id, &latest) {
                tracing::warn!(error = %err, "自由接话：旁白落盘失败");
            } else {
                *message_count = latest.messages.len();
            }
        }
        Ok(None) => {}
        Err(err) => {
            tracing::warn!(error = %err, "自由接话：旁白任务失败");
        }
    }
}
