//! 群聊自由接话：玩家发一条，在场演员各自判断要不要开口。
//!
//! 和 `/generate` 的区别：那里一轮只选一个发言者；这里把玩家消息广播给一组
//! 演员，每人独立生成一份 `speak/pass` 草稿。每拍先选一个主接话人，再选
//! 至多两个接话人（一句 60 字以内的短接，不再是背景板式的动作）；被选中的
//! 演员拿同一份“拍前”上下文并发预取，谁也不知道
//! 避免多人同时写同一个 chat 文件。演员只负责自己的台词，世界状态仍只由
//! 导演写。

use super::*;
use dimworld_contract::SceneCastMember;
use dimworld_domain::{FloorEvent, GroupGenerationMode, TimedWorldInfo};
use dimworld_llm::{ChatDelta, ChatRequest, ChatUsage, InMessage, ModelPort};
use futures_util::FutureExt;
use futures_util::future::join_all;
use futures_util::stream::FuturesUnordered;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use tokio::time::sleep;

const DEFAULT_MAX_MESSAGES: usize = 4;
const MAX_MESSAGES: usize = 6;
#[allow(dead_code)]
const MAX_ACTOR_CALLS: usize = 4;
/// 十余人场景只让焦点簇进入模型调用；其余在场者作为背景簇记 pass。
const LARGE_CAST_THRESHOLD: usize = 8;
const MEDIUM_CAST_THRESHOLD: usize = 5;
const LARGE_CAST_FOCUS: usize = 3;
const MEDIUM_CAST_FOCUS: usize = 4;
/// 一条侧对话线程最多四句（A→B→A→B）；超过就不再自动续。
const MAX_THREAD_TURNS: usize = 4;
const FOCUS_KEY: &str = "dimworld_focus";
const ACTOR_MAX_TOKENS: u32 = 1600;
/// 接话位写一句 60 字以内的短话或一个动作，不需要完整回答的预算；
/// 思考模型会先吃掉一部分 token，预算给足才不会把正文截断。
const REACTION_MAX_TOKENS: u32 = 700;
/// 旁听反应超过这个时间就放弃，不能让一个慢演员拖住整拍。
const REACTION_TIMEOUT_SECS: u64 = 5;
/// 心智复盘不产生正文，只更新角色底色；单个角色超过这个时间就放弃，
/// 保留确定性归纳的旧卡，绝不把整拍拖到二十秒以上。
const MIND_JOB_BUDGET: Duration = Duration::from_secs(12);
/// 群聊演员必须尽快出正文；主模型如果是 high reasoning，单句要等十几秒。
/// 默认给演员换低延迟模型，部署时可用 DIMWORLD_ACTOR_MODEL 覆盖。
const DEFAULT_ACTOR_MODEL: &str = "workbuddy-ai/deepseek-v4.1-flash";

pub(crate) fn actor_model() -> String {
    std::env::var("DIMWORLD_ACTOR_MODEL")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_ACTOR_MODEL.to_string())
}

pub(crate) async fn generate_group_scene(
    State(state): State<Arc<ApiState>>,
    Path((group_id, chat_id)): Path<(String, String)>,
    Json(request): Json<GroupSceneRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let started_at = std::time::Instant::now();
    let generation_lease =
        scene_prep::acquire_generation_lease(&state, &group_id, &chat_id).await?;
    let ScenePrep {
        group,
        perspective,
        narrator_requested,
        narrator_group,
        narrator_scene_key,
        rules,
        user_input,
        private_to,
        present_ids,
        max_messages,
        actor_names,
        present_ids_by_name,
        present_names,
        turn_index,
        ledger_narrator_text,
        multi_mode,
        short_reaction,
        baton_id,
        baton_name,
        focus_ids,
        plans,
        quota,
        addressed_names,
        cast_json,
        user_name_for_task,
        stage_aside,
        saved,
        user_location,
        user_message_index,
        message_count,
    } = prepare_scene(Arc::clone(&state), &group_id, &chat_id, &request).await?;
    // turn_index 在准备剧情账本时已经算好；这里不再按保存后的消息重算，
    // 避免账本审计的轮次和导演/线程的轮次错位。
    // 导演只读这一拍的拍前快照；等演员都结束后再启动。导演是下一拍的
    // 舞台注，不该和主回答抢同一个模型网关。
    let director_snapshot = saved.clone();
    let base_thread_id = format!("turn-{turn_index}");
    // 侧对话续写只用焦点簇里已经建好的演员上下文，不再为背景角色生成。
    let thread_plan_pool = plans.clone();
    let focus_ids_for_task = focus_ids.clone();

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    let engine = state.engine.clone();
    let model = state.engine.model.clone();
    let rules_for_tasks = rules.clone();
    let group_id_for_task = group_id.clone();
    let chat_id_for_task = chat_id.clone();
    let state_for_task = state.clone();
    let private_for_task = private_to.clone();
    let is_private_scene = private_to.is_some();
    let narrator_focus_for_task = if is_private_scene {
        "本轮是私密低声对话：只写旁人能看见的细微动作或环境变化，不写说话内容，不重复上一拍布景。"
            .to_string()
    } else {
        user_input.clone()
    };
    let director_group_for_task = group.clone();
    let offscreen_group_for_task = group.clone();
    let director_input_for_task = user_input.clone();
    let present_ids_for_task = present_ids.clone();
    let present_names_for_tick = present_names.clone();
    let actor_ids_for_task = present_ids_by_name.clone();
    let stage_aside_for_task = stage_aside.clone();
    let baton_id_for_task = baton_id.clone();
    let baton_name_for_task = baton_name.clone();
    let max_messages_for_task = max_messages;
    let collective_for_task = wants_collective_reply(&user_input);
    let multi_mode_for_task = multi_mode;
    let base_thread_id_for_task = base_thread_id.clone();
    let turn_index_for_task = turn_index;
    let thread_plan_pool_for_task = thread_plan_pool;
    let force_all_attempts = !request.speaker_ids.is_empty();

    // 旁白任务只生成正文，不先写 chat。它要等 scene_start 发出去后才
    // 允许发 scene_narration，保证前端先拿到这一拍的演员名单。
    let (narrator_task, narrator_gate) = if narrator_requested {
        let narrator_state = state.clone();
        let narrator_chat_id = chat_id.clone();
        let narrator_tx = tx.clone();
        let narrator_ledger = ledger_narrator_text.clone();
        let narrator_local_chat = chat_for_location(&saved, &user_location);
        let (gate_tx, gate_rx) = tokio::sync::oneshot::channel::<()>();
        let handle = tokio::spawn(async move {
            match tokio::time::timeout(
                Duration::from_secs(20),
                super::narrator::generate_scene_narrator_text(
                    &narrator_state,
                    &narrator_group,
                    &narrator_local_chat,
                    &narrator_focus_for_task,
                    Some(&narrator_ledger),
                    Some(perspective),
                ),
            )
            .await
            {
                Ok(Ok((text, camera, usage))) => {
                    if let Some(usage) = usage {
                        crate::record_generation_usage_tokens(
                            &narrator_state.engine,
                            "group_narrator",
                            "旁白",
                            &narrator_chat_id,
                            usage.prompt_tokens,
                            usage.completion_tokens,
                            usage.cached_tokens,
                        )
                        .await;
                    }
                    let _ = gate_rx.await;
                    send_event(
                        &narrator_tx,
                        StreamEvent::SceneNarration {
                            text: text.clone(),
                            camera: camera.clone(),
                        },
                    )
                    .await;
                    Some((text, camera))
                }
                Ok(Err(err)) => {
                    tracing::warn!(error = ?err, "开场旁白生成失败，继续演员接话");
                    None
                }
                Err(_) => {
                    tracing::warn!("开场旁白超时，继续演员接话");
                    None
                }
            }
        });
        (Some(handle), Some(gate_tx))
    } else {
        (None, None)
    };

    let run = scene_run::SceneRun {
        started_at,
        lease: generation_lease,
        tx,
        cast_json,
        narrator_gate,
        plans,
        baton_id: baton_id_for_task,
        baton_name: baton_name_for_task,
        addressed_names,
        max_messages: max_messages_for_task,
        force_all_attempts,
        force_multi: request.force_multi,
        short_reaction,
        collective: collective_for_task,
        multi_mode: multi_mode_for_task,
        group_id: group_id_for_task,
        offscreen_group: offscreen_group_for_task,
        director_group: director_group_for_task,
        director_input: director_input_for_task,
        chat_id: chat_id_for_task,
        engine,
        model,
        rules: rules_for_tasks,
        actor_names,
        state: state_for_task,
        private_to: private_for_task,
        is_private_scene,
        director_snapshot,
        present_names: present_names_for_tick,
        present_ids: present_ids_for_task,
        actor_ids: actor_ids_for_task,
        stage_aside: stage_aside_for_task,
        user_name: user_name_for_task,
        turn_index: turn_index_for_task,
        base_thread_id: base_thread_id_for_task,
        thread_plan_pool: thread_plan_pool_for_task,
        focus_ids: focus_ids_for_task,
        user_message_index,
        narrator_scene_key,
        perspective,
        narrator_task,
        message_count,
        quota,
    };
    tokio::spawn(scene_run::run(run));

    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}
#[path = "ensemble/actor_attempts.rs"]
mod actor_attempts;
#[path = "ensemble/messages.rs"]
mod messages;
#[path = "ensemble/narrator_stage.rs"]
mod narrator_stage;
#[path = "ensemble/offscreen.rs"]
mod offscreen;
#[path = "ensemble/perspective.rs"]
mod perspective;
#[path = "ensemble/rules.rs"]
mod rules;
#[path = "ensemble/scene_prep.rs"]
mod scene_prep;
#[path = "ensemble/scene_rules.rs"]
mod scene_rules;
#[path = "ensemble/scene_run.rs"]
mod scene_run;
#[path = "ensemble/types.rs"]
mod types;

use actor_attempts::*;
use messages::*;
use narrator_stage::*;
use offscreen::*;
pub(crate) use perspective::*;
use rules::*;
use scene_prep::*;
pub(crate) use scene_rules::*;
use types::*;

#[cfg(test)]
#[path = "ensemble/tests.rs"]
mod tests;
