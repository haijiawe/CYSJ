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

pub(super) fn actor_model() -> String {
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
    let mut message_count = message_count;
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

    tokio::spawn(async move {
        // 租约和整轮 token 预扣都活到最后一个演员、导演和 Done 帧结束。
        let _generation_lease = generation_lease;
        send_event(
            &tx,
            StreamEvent::SceneStart {
                cast: cast_json,
                narrator: None,
            },
        )
        .await;
        if tx.is_closed() {
            return;
        }
        if let Some(gate) = narrator_gate {
            let _ = gate.send(());
        }

        // 主接话人排第一，点名者优先；并发预取已经让这一拍的人同时开口，
        // 这里只负责按优先级把结果落盘，避免多个演员同时写同一个 chat 文件。
        let mut plans = plans;
        let baton_pos = plans
            .iter()
            .position(|plan| plan.id == baton_id_for_task)
            .unwrap_or(0);
        let baton_plan = plans.remove(baton_pos);
        let mut attempts = Vec::with_capacity(plans.len() + 1);
        attempts.push(baton_plan);
        plans.sort_by(|a, b| b.priority.cmp(&a.priority).then(a.order.cmp(&b.order)));
        attempts.extend(plans);
        if !addressed_names.is_empty() {
            // 点名时把被点名的人排到最前，避免 max_messages 很小
            // 时先轮到主接话人、被点名的人反而没机会。
            attempts.sort_by_key(|plan| !addressed_names.iter().any(|name| name == &plan.name));
        }
        let full_limit = if force_all_attempts {
            max_messages_for_task
        } else if short_reaction {
            // “嗯 / 哈哈 / 收到”这类短反应最多一个人接，避免全员刷存在感。
            max_messages_for_task.min(1)
        } else if collective_for_task {
            // 玩家明确要求“你们几个各说一句 / 谁赞成谁反对”时，
            // 这是定向提问，不再按默认的两人上限截断。
            max_messages_for_task.min(3)
        } else if multi_mode_for_task {
            // 多人接话：一个主接话人完整回答，其余名额留给短接，
            // 不再让两个人各写一整段变成圆桌表态。
            1
        } else {
            match addressed_names.len() {
                // 普通陈述句也让一个人主答、至多两人短接，群里才有回应感。
                0 => 1,
                n => max_messages_for_task.min(n),
            }
        };
        // 短接位也要算进“这一拍说完没有”的截断；只按 full_limit 截断
        // 会把已经并发生成好的第二个人记成 pass，屏幕上又只剩一个人。
        let reaction_limit = if !force_all_attempts && !short_reaction {
            max_messages_for_task.saturating_sub(full_limit).min(2)
        } else {
            0
        };

        // 同一拍不再让一个演员说完再问下一个。一个主接话人加最多两个
        // 旁听者同时生成：他们共享同一份“拍前”上下文，各自只给即时反应。
        // 这样屏幕上会同时出现多个人的思考和正文，而不是一段接一段的独白。
        let mut parallel_enabled = false;
        let mut parallel_ids: HashSet<String> = HashSet::new();
        let mut prefetched_started: HashSet<String> = HashSet::new();
        let mut prefetched: HashMap<String, ActorOutcome> = HashMap::new();
        // 预取任务保持到主循环结束：谁先完成谁先落盘，不能等最慢的
        // 旁听者把主接话人的正文一起压住。
        let mut pending: FuturesUnordered<
            futures_util::future::BoxFuture<'static, (String, ActorOutcome)>,
        > = FuturesUnordered::new();

        if !short_reaction && attempts.len() >= 2 {
            let force_all_parallel = force_all_attempts;
            let full_slots: usize = if force_all_parallel {
                attempts.len()
            } else if collective_for_task {
                attempts.len().min(3)
            } else if addressed_names.len() > 1 {
                // 被点名的每个人都该完整回答，不能只给一个短反应。
                addressed_names.len().min(3)
            } else {
                // 其余情况固定一个主接话人；其他人只做 60 字以内短接。
                1
            };
            let mut selected: Vec<usize> = Vec::new();
            if force_all_parallel {
                // 玩家显式指定了 speaker_ids：每个被指定的人都要回答，
                // 但他们也是同一拍同时开口，不该退回一个人说完再下一个。
                selected.extend(0..attempts.len());
            } else {
                for (index, plan) in attempts.iter().enumerate() {
                    if !plan.reaction_only && selected.len() < full_slots {
                        selected.push(index);
                    }
                }
            }
            if selected.is_empty() {
                selected.push(0);
            }
            let primary_count = selected.len();
            let max_reactions = if force_all_parallel {
                0
            } else if addressed_names.is_empty() {
                2
            } else {
                // 点名两个人时，再拉两个旁听者就会变成“在场全员各回一条”。
                // 一个旁听者足够让画面有层次。
                1
            };
            // 不是玩家明确要求“各自说”，一场最多三个人开口；否则四人场
            // 很容易变成圆桌轮流表态。force_multi 才放开到 max_messages。
            let max_total = if request.force_multi && multi_mode_for_task {
                max_messages_for_task
            } else {
                max_messages_for_task.min(3)
            };
            let mut reaction_slots = max_total.saturating_sub(primary_count).min(max_reactions);
            if reaction_slots == 0
                && attempts.len() > selected.len()
                && max_messages_for_task > primary_count
            {
                reaction_slots = 1;
            }
            // 导演点名的那个旁听者优先进入并发生成，避免它排在背景里被挤掉。
            if let Some(index) = attempts.iter().position(|plan| plan.reaction_required)
                && !selected.contains(&index)
                && selected.len() < primary_count + reaction_slots
            {
                selected.push(index);
            }
            for (index, _) in attempts.iter().enumerate() {
                if selected.len() >= primary_count + reaction_slots {
                    break;
                }
                if selected.contains(&index) {
                    continue;
                }
                selected.push(index);
            }

            if selected.len() >= 2 {
                parallel_enabled = true;
                // 玩家明确要求“你们几个各说一句”时，三个人都走完整回答，
                // 不再让后两位等主接话人开口；否则 6 秒等待 + 慢模型会把
                // 一轮三人齐答拖到十几秒。
                let collective_parallel =
                    collective_for_task && !force_all_attempts && !short_reaction;
                // 主接话人始终保留 low reasoning：同拍多个完整回答者时也不能
                // 把思考关掉，否则第一句正文会先到，但界面只有别人有“思考过程”，
                // 看起来像同一个角色被换成了另一个模型。首字延迟由并发预取抵消。
                // 非主接话的人在这一拍只做反应，避免同时生成几段完整回答。
                // 至少强制一个旁听者给反应：否则三行同时出现后两个人 pass，
                // 屏幕上又只剩一个人说话，看起来还是单人独白。
                let mut forced_reaction = selected
                    .iter()
                    .skip(primary_count)
                    .any(|&index| attempts[index].reaction_required);
                for &index in selected.iter().skip(primary_count) {
                    attempts[index].reaction_only = true;
                    if !forced_reaction {
                        attempts[index].reaction_required = true;
                        forced_reaction = true;
                    }
                    let required = attempts[index].reaction_required;
                    let note = if required {
                        "[同时发生] 这一拍几个人同时开口。你不是被点名的人，必须给一个即时反应：一句能接住话头的短话（60字以内），可以带一个具体动作；不要回答整段问题，不要总结，不能 pass。"
                    } else {
                        "[同时发生] 这一拍几个人同时开口。你不是被点名的人，有即时反应就给一个（一句60字以内、能接住话头的短话，或一个动作）；没有就 pass。不要回答整段问题，不要总结。"
                    };
                    let at = attempts[index].request.messages.len().saturating_sub(1);
                    attempts[index]
                        .request
                        .messages
                        .insert(at, InMessage::new("system", note));
                }
                for &index in selected.iter().take(primary_count) {
                    // 主接话人先开口；其他完整回答者要等前面的人落盘后，
                    // 带着“本轮已说”再生成，不能拿拍前快照盲答。
                    if attempts[index].id != baton_id_for_task {
                        continue;
                    }
                    let at = attempts[index].request.messages.len().saturating_sub(1);
                    attempts[index].request.messages.insert(
                        at,
                        InMessage::new(
                            "system",
                            "[同时发生] 这一拍你先开口。你只说自己这一句，不要等别人，也不要替别人收尾。",
                        ),
                    );
                }

                let (progress_tx, mut progress_rx) = tokio::sync::watch::channel(String::new());
                let mut jobs = Vec::new();
                let mut deferred = Vec::new();
                for &index in &selected {
                    let plan = &attempts[index];
                    let is_reaction = plan.reaction_only;
                    let is_baton = plan.id == baton_id_for_task;
                    // 集体提问不排队：三个人同时开口，各自拿一个不同落点。
                    // 普通提问仍保留“先听见主接话人开头再生成”的同拍互听。
                    if !is_reaction && !is_baton && !collective_parallel {
                        deferred.push(index);
                        continue;
                    }
                    let slot = selected
                        .iter()
                        .position(|&selected_index| selected_index == index)
                        .unwrap_or(0);
                    let mut context = if is_reaction {
                        format!(
                            "[同时发生] 这一拍几个人同时开口；主接话人是{}。你先给一个即时反应，不要等别人，也不要复述别人。",
                            baton_name_for_task
                        )
                    } else if collective_parallel {
                        let slot_note = match slot {
                            0 => "你先说。给出你个人最坚持的优先项，不要替别人总结。",
                            1 => {
                                "不要重复第一位最可能说的那个方向。换一个人、物、流程或证据的角度，给一个具体对象。"
                            }
                            _ => {
                                "不要做第三个重复答案。补一个条件、风险或具体做法，或者明确赞成/反对某一位。"
                            }
                        };
                        format!(
                            "[同拍齐答] 玩家要求你们几个人各自说一句。你们同时开口，彼此还没听见对方的具体内容。必须给一句正文，不能 pass，不能用动作代替回答。{}",
                            slot_note
                        )
                    } else {
                        "[同时发生] 这一拍你先开口；主接话人是你。你只说自己这一句，不要等别人，也不要替别人收尾。".to_string()
                    };
                    if is_reaction {
                        context.push_str(
                            "\n[你的位置] 你不是被点名的人。给一句 60 字以内、能接住话头的短话（可以带一个动作），或对旁人低声一句；不要回答整段问题。",
                        );
                    }
                    send_event(
                        &tx,
                        StreamEvent::ActorStart {
                            speaker_id: plan.id.clone(),
                            speaker_name: plan.name.clone(),
                            index,
                        },
                    )
                    .await;
                    prefetched_started.insert(plan.id.clone());
                    parallel_ids.insert(plan.id.clone());
                    jobs.push((index, context));
                }

                for (index, context) in jobs {
                    let mut plan = attempts[index].clone();
                    if plan.id == baton_id_for_task {
                        plan.progress = Some(progress_tx.clone());
                    }
                    let id = plan.id.clone();
                    let reaction_only = plan.reaction_only;
                    let engine_task = engine.clone();
                    let model_task = model.clone();
                    let rules_task = rules_for_tasks.clone();
                    let names_task = actor_names.clone();
                    let chat_task = chat_id_for_task.clone();
                    let tx_task = tx.clone();
                    pending.push(
                        async move {
                            let outcome = if reaction_only {
                                match tokio::time::timeout(
                                    Duration::from_secs(REACTION_TIMEOUT_SECS),
                                    run_actor_plan(
                                        &engine_task,
                                        model_task,
                                        &rules_task,
                                        &names_task,
                                        &chat_task,
                                        plan,
                                        Some(context),
                                        None,
                                        &tx_task,
                                    ),
                                )
                                .await
                                {
                                    Ok(outcome) => outcome,
                                    Err(_) => ActorOutcome::Passed,
                                }
                            } else {
                                run_actor_plan(
                                    &engine_task,
                                    model_task,
                                    &rules_task,
                                    &names_task,
                                    &chat_task,
                                    plan,
                                    Some(context),
                                    None,
                                    &tx_task,
                                )
                                .await
                            };
                            (id, outcome)
                        }
                        .boxed(),
                    );
                }

                // 主接话人如果已经结束且没留下正文，通道要能关闭；
                // 否则等待方会误以为它还在组织语言。
                drop(progress_tx);

                if !deferred.is_empty() {
                    // 等主接话人第一段正文；如果它一直不开口，6 秒后
                    // 让后面的人先接，形成“抢话”，而不是整拍空等。
                    let deadline = tokio::time::Instant::now() + Duration::from_millis(6_000);
                    let heard;
                    let mut baton_closed = false;
                    loop {
                        let current = progress_rx.borrow().clone();
                        if current.chars().count() >= 8 {
                            heard = current;
                            break;
                        }
                        let remaining =
                            deadline.saturating_duration_since(tokio::time::Instant::now());
                        if remaining.is_zero() {
                            heard = current;
                            break;
                        }
                        match tokio::time::timeout(remaining, progress_rx.changed()).await {
                            Ok(Ok(())) => continue,
                            Ok(Err(_)) => {
                                baton_closed = true;
                                heard = progress_rx.borrow().clone();
                                break;
                            }
                            Err(_) => {
                                heard = progress_rx.borrow().clone();
                                break;
                            }
                        }
                    }
                    let heard_context = if !heard.trim().is_empty() {
                        let clipped: String = heard.chars().take(160).collect();
                        format!(
                            "[同拍已开口] 主接话人{}刚说到：「{}」（可能还没说完）。你听见了这一段，可以接话、插话或改口；只写你此刻的一句，不要复述，也不要替 TA 说完。",
                            baton_name_for_task, clipped
                        )
                    } else if baton_closed {
                        format!(
                            "[同拍已开口] 主接话人{}这一拍没有先开口。你可以接话；你还没听见 TA 的具体内容，不要引用或猜测 TA 说了什么，只回应玩家或你看见的动作。",
                            baton_name_for_task
                        )
                    } else {
                        format!(
                            "[同拍已开口] 主接话人{}还在组织语言，尚未说出一句。你可以先接或抢话；你还没听见 TA 的具体内容，不要引用或猜测 TA 说了什么，只回应玩家或你看见的动作。",
                            baton_name_for_task
                        )
                    };
                    for index in deferred {
                        let plan = attempts[index].clone();
                        let id = plan.id.clone();
                        send_event(
                            &tx,
                            StreamEvent::ActorStart {
                                speaker_id: plan.id.clone(),
                                speaker_name: plan.name.clone(),
                                index,
                            },
                        )
                        .await;
                        prefetched_started.insert(plan.id.clone());
                        parallel_ids.insert(plan.id.clone());
                        let context = heard_context.clone();
                        let interrupt_rx = progress_rx.clone();
                        let engine_task = engine.clone();
                        let model_task = model.clone();
                        let rules_task = rules_for_tasks.clone();
                        let names_task = actor_names.clone();
                        let chat_task = chat_id_for_task.clone();
                        let tx_task = tx.clone();
                        pending.push(
                            async move {
                                let outcome = run_actor_plan(
                                    &engine_task,
                                    model_task,
                                    &rules_task,
                                    &names_task,
                                    &chat_task,
                                    plan,
                                    Some(context),
                                    Some(interrupt_rx),
                                    &tx_task,
                                )
                                .await;
                                (id, outcome)
                            }
                            .boxed(),
                        );
                    }
                }
            }
        }

        let mut said: Vec<SaidLine> = Vec::new();
        let mut spoke_ids: Vec<String> = Vec::new();
        let mut passed: Vec<(String, String)> = Vec::new();
        let mut spoke = 0usize;
        let mut full_spoke = 0usize;
        let mut failed = 0usize;
        let mut baton_spoke = false;
        let mut reaction_lines = 0usize;
        let mut mind_jobs: Vec<MindJob> = Vec::new();

        for (index, plan) in attempts.into_iter().enumerate() {
            if tx.is_closed() {
                return;
            }
            if parallel_enabled && !parallel_ids.contains(&plan.id) && plan.reaction_only {
                // 并发生成已经覆盖了这一拍的重点人物；背景旁听者不再逐个调模型，
                // 只补一条 pass，保持前端 floor log 完整。完整回答者不在这里
                // 跳过：他们要在主接话人之后顺序生成，才能听见上一句。
                passed.push((plan.id.clone(), plan.name.clone()));
                send_event(
                    &tx,
                    StreamEvent::ActorPass {
                        speaker_id: plan.id.clone(),
                        speaker_name: plan.name.clone(),
                    },
                )
                .await;
                continue;
            }
            if !force_all_attempts
                && full_spoke >= full_limit
                && reaction_lines >= reaction_limit
                && !prefetched.contains_key(&plan.id)
            {
                // 该说的完整回答够了，该给的反应也给完了；剩下不再调用模型，
                // 但仍发 pass，保证 floor log 完整。
                passed.push((plan.id.clone(), plan.name.clone()));
                send_event(
                    &tx,
                    StreamEvent::ActorPass {
                        speaker_id: plan.id.clone(),
                        speaker_name: plan.name.clone(),
                    },
                )
                .await;
                continue;
            }
            let is_baton = plan.id == baton_id_for_task;
            let is_reaction_only = plan.reaction_only && !force_all_attempts;
            let reaction_required = plan.reaction_required;
            let round_context = if is_baton {
                None
            } else if said.is_empty() {
                Some(fallback_context(&baton_name_for_task))
            } else {
                Some(scene_round_context(
                    &said,
                    &baton_name_for_task,
                    baton_spoke,
                    &plan.id,
                ))
            };
            let round_context = round_context.map(|mut context| {
                if is_reaction_only {
                    context.push_str(
                        "\n[你的位置] 你不是被点名的人。给一句 60 字以内、能接住话头的短话（可以带一个动作），或对旁人低声一句；不要回答整段问题。",
                    );
                }
                context
            });
            if !prefetched_started.contains(&plan.id) {
                send_event(
                    &tx,
                    StreamEvent::ActorStart {
                        speaker_id: plan.id.clone(),
                        speaker_name: plan.name.clone(),
                        index,
                    },
                )
                .await;
            }
            let plan_id = plan.id.clone();
            let plan_name = plan.name.clone();
            let outcome = if let Some(outcome) = prefetched.remove(&plan.id) {
                outcome
            } else if prefetched_started.contains(&plan.id) {
                // 只等轮到自己的那一份；别的演员先完成就先放进 map，
                // 等轮到他们时直接落盘，不再按最慢的人统一排队。
                let mut found = None;
                while found.is_none() {
                    match pending.next().await {
                        Some((id, outcome)) => {
                            if id == plan.id {
                                found = Some(outcome);
                            } else {
                                prefetched.insert(id, outcome);
                            }
                        }
                        None => break,
                    }
                }
                found.unwrap_or_else(|| ActorOutcome::Failed("演员并发任务提前结束".into()))
            } else if is_reaction_only {
                // 旁听反应只跑同一拍预取里已经排上的那一批；轮到它时
                // 预取没排上，说明它只是背景角色，直接 pass。不能再串行
                // 补一个五秒调用，否则主回答已经结束后还会多等一段。
                ActorOutcome::Passed
            } else {
                run_actor_plan(
                    &engine,
                    model.clone(),
                    &rules_for_tasks,
                    &actor_names,
                    &chat_id_for_task,
                    plan,
                    round_context,
                    None,
                    &tx,
                )
                .await
            };
            match outcome {
                ActorOutcome::Draft(draft) => {
                    let mut draft = *draft;
                    if is_reaction_only
                        && !reaction_only_allows(
                            draft.turn_type,
                            &draft.text,
                            draft.aside_to.is_some(),
                            reaction_required,
                        )
                    {
                        eprintln!(
                            "[reaction-reject] {} {:?} len={} text={}",
                            draft.name,
                            draft.turn_type,
                            draft.text.chars().count(),
                            draft.text
                        );
                        // 非被点名者不能借“反应”写一段完整回答。
                        passed.push((draft.id.clone(), draft.name.clone()));
                        send_event(
                            &tx,
                            StreamEvent::ActorPass {
                                speaker_id: draft.id,
                                speaker_name: draft.name,
                            },
                        )
                        .await;
                        continue;
                    }
                    if is_reaction_only && draft.turn_type == TurnType::Full {
                        // 很短的“不知道 / 别看我”可以留，但视觉上按反应处理。
                        draft.turn_type = TurnType::Reaction;
                    }
                    // 同拍里后一个演员偶尔会把前一个演员的整段话照抄一遍；
                    // 这种重复对群聊没有信息量，直接记为 pass。
                    if said
                        .iter()
                        .any(|line| text_too_similar(&line.text, &draft.text))
                    {
                        passed.push((draft.id.clone(), draft.name.clone()));
                        send_event(
                            &tx,
                            StreamEvent::ActorPass {
                                speaker_id: draft.id,
                                speaker_name: draft.name,
                            },
                        )
                        .await;
                        continue;
                    }
                    // 第一条尽快出；后面的给一点“正在输入”的节奏。
                    let delay_ms = if spoke == 0 {
                        draft.delay_ms.min(250)
                    } else {
                        draft.delay_ms.min(1000)
                    };
                    if delay_ms > 0 {
                        sleep(Duration::from_millis(delay_ms)).await;
                    }
                    let speaker_id = draft.id.clone();
                    let speaker_name = draft.name.clone();
                    let text = draft.text.clone();
                    let requested_aside = draft.aside_to.clone().or_else(|| {
                        stage_aside_for_task
                            .as_ref()
                            .filter(|stage| stage.speaker.as_deref() == Some(draft.name.as_str()))
                            .map(|stage| stage.target.clone())
                    });
                    let earshot = requested_aside.as_deref().and_then(|target| {
                        aside_earshot(&draft.id, target, &actor_ids_for_task, &user_name_for_task)
                    });
                    // 目标不在场/无法解析时，不要留下一条“看起来是低声、
                    // 实际全场都听得见”的消息。
                    let aside_to = if earshot.is_some() {
                        requested_aside
                    } else {
                        None
                    };
                    // 玩家名字可能是默认的 User；界面标签应说“低声给你”/“回你”，
                    // 而不是把内部用户名暴露出来。
                    let display_target = |target: &str| {
                        if target == user_name_for_task {
                            "你".to_string()
                        } else {
                            target.to_string()
                        }
                    };
                    let aside_display = aside_to.as_deref().map(display_target);
                    let reply_display = draft.reply_to.as_deref().map(display_target);
                    let thread_id = thread_id_for_reply(
                        turn_index_for_task,
                        &base_thread_id_for_task,
                        &draft.id,
                        aside_to.as_deref(),
                        &actor_ids_for_task,
                    );
                    match commit_actor_reply(
                        &engine,
                        &group_id_for_task,
                        &chat_id_for_task,
                        &draft.id,
                        &draft.name,
                        private_for_task.as_deref(),
                        &draft.timed_world_info,
                        &text,
                        draft.beat_contract.as_ref(),
                        draft.reasoning,
                        reply_display.clone(),
                        aside_display.as_deref(),
                        earshot.as_deref(),
                        draft.turn_type,
                        Some(&thread_id),
                        &present_ids_for_task,
                        draft.move_to.as_deref(),
                        false,
                        true,
                    )
                    .await
                    {
                        Ok(chat) => {
                            message_count = chat.messages.len();
                            spoke += 1;
                            mind_jobs.push(mind_job_for_reply(
                                &state_for_task,
                                &speaker_id,
                                &speaker_name,
                                &text,
                            ));
                            if is_baton {
                                baton_spoke = true;
                            }
                            if matches!(draft.turn_type, TurnType::Reaction | TurnType::Nonverbal) {
                                reaction_lines += 1;
                            } else {
                                full_spoke += 1;
                            }
                            spoke_ids.push(speaker_id.clone());
                            said.push(SaidLine {
                                speaker_id: speaker_id.clone(),
                                name: speaker_name.clone(),
                                text: text.clone(),
                                reply_to: reply_display.clone(),
                                aside_to: aside_display.clone(),
                                turn_type: draft.turn_type,
                                thread_id: Some(thread_id.clone()),
                                earshot: earshot.clone(),
                            });
                            send_event(
                                &tx,
                                StreamEvent::ActorDone {
                                    speaker_id,
                                    speaker_name,
                                    text,
                                    message_count,
                                    reply_to: reply_display,
                                    aside_to: aside_display,
                                    turn_type: Some(draft.turn_type.as_str().to_string()),
                                    thread_id: Some(thread_id),
                                },
                            )
                            .await;
                        }
                        Err(err) => {
                            failed += 1;
                            tracing::warn!(error = %err, "自由接话：演员消息落盘失败");
                            send_event(
                                &tx,
                                StreamEvent::ActorError {
                                    speaker_id,
                                    speaker_name,
                                    message: err.to_string(),
                                },
                            )
                            .await;
                        }
                    }
                }
                ActorOutcome::Passed => {
                    passed.push((plan_id.clone(), plan_name.clone()));
                    send_event(
                        &tx,
                        StreamEvent::ActorPass {
                            speaker_id: plan_id,
                            speaker_name: plan_name,
                        },
                    )
                    .await;
                }
                ActorOutcome::Failed(err) => {
                    failed += 1;
                    tracing::warn!(error = %err, "自由接话：演员调用失败");
                    send_event(
                        &tx,
                        StreamEvent::ActorError {
                            speaker_id: plan_id,
                            speaker_name: plan_name,
                            message: err,
                        },
                    )
                    .await;
                }
            }
        }

        // 侧对话线程：最后一句如果是角色对另一个角色低声，就允许这条
        // 线程继续到最多四句，形成 A→B→A→B。只续同一对角色，
        // 且强制继续低声，避免私聊内容漏进公开舞台。
        if !force_all_attempts && !is_private_scene {
            let mut extra_calls = 0usize;
            while extra_calls < MAX_THREAD_TURNS.saturating_sub(1) && !tx.is_closed() {
                let Some(thread) = active_private_thread(&said, &actor_ids_for_task) else {
                    break;
                };
                let Some(plan) = thread_plan_pool_for_task
                    .iter()
                    .find(|plan| plan.id == thread.next_id)
                    .cloned()
                else {
                    break;
                };
                let estimate = plan.prompt_tokens as u64
                    + plan
                        .request
                        .max_tokens
                        .unwrap_or(REACTION_MAX_TOKENS)
                        .min(ACTOR_MAX_TOKENS) as u64;
                let Ok(extra_quota) = reserve_token_quota_for(&state_for_task, estimate).await
                else {
                    break;
                };
                let context = side_thread_context(&thread, &said, &plan.id);
                send_event(
                    &tx,
                    StreamEvent::ActorStart {
                        speaker_id: thread.next_id.clone(),
                        speaker_name: plan.name.clone(),
                        index: spoke + extra_calls,
                    },
                )
                .await;
                let outcome = run_actor_plan(
                    &engine,
                    model.clone(),
                    &rules_for_tasks,
                    &actor_names,
                    &chat_id_for_task,
                    plan,
                    Some(context),
                    None,
                    &tx,
                )
                .await;
                extra_quota.settle().await;
                let ActorOutcome::Draft(draft) = outcome else {
                    break;
                };
                let ActorDraft {
                    id,
                    name,
                    text,
                    reasoning,
                    turn_type,
                    timed_world_info,
                    ..
                } = *draft;
                if text.trim().is_empty()
                    || said.iter().any(|line| text_too_similar(&line.text, &text))
                {
                    break;
                }
                let earshot = vec![thread.next_id.clone(), thread.other_id.clone()];
                let target = thread.other_name.clone();
                match commit_actor_reply(
                    &engine,
                    &group_id_for_task,
                    &chat_id_for_task,
                    &id,
                    &name,
                    None,
                    &timed_world_info,
                    &text,
                    None,
                    reasoning,
                    Some(target.clone()),
                    Some(target.as_str()),
                    Some(earshot.as_slice()),
                    turn_type,
                    Some(thread.id.as_str()),
                    &present_ids_for_task,
                    None,
                    false,
                    true,
                )
                .await
                {
                    Ok(chat) => {
                        message_count = chat.messages.len();
                        spoke += 1;
                        mind_jobs.push(mind_job_for_reply(&state_for_task, &id, &name, &text));
                        spoke_ids.push(id.clone());
                        said.push(SaidLine {
                            speaker_id: id.clone(),
                            name: name.clone(),
                            text: text.clone(),
                            reply_to: Some(target.clone()),
                            aside_to: Some(target.clone()),
                            turn_type,
                            thread_id: Some(thread.id.clone()),
                            earshot: Some(earshot),
                        });
                        send_event(
                            &tx,
                            StreamEvent::ActorDone {
                                speaker_id: id,
                                speaker_name: name,
                                text,
                                message_count,
                                reply_to: Some(target.clone()),
                                aside_to: Some(target),
                                turn_type: Some(turn_type.as_str().to_string()),
                                thread_id: Some(thread.id),
                            },
                        )
                        .await;
                        extra_calls += 1;
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "侧对话线程：续写落盘失败");
                        break;
                    }
                }
            }
        }

        // 焦点簇以外的在场者属于背景簇：没有收到这条广播，也不产生模型调用。
        // 只记进 floor log，供调试和后续策略使用；不向前端发一串 pass 动画。
        for (name, id) in actor_ids_for_task.iter() {
            if focus_ids_for_task.iter().any(|focus_id| focus_id == id) {
                continue;
            }
            if !passed.iter().any(|(known_id, _)| known_id == id) {
                passed.push((id.clone(), name.clone()));
            }
        }

        // pass 是模型学“可以让话”的唯一反例。悄悄话不记，避免把私密在场
        // 信息写进公共 header；调用失败也不记成 pass。
        if !is_private_scene {
            let spoke_names: Vec<String> = said.iter().map(|line| line.name.clone()).collect();
            let passed_names: Vec<String> = passed.iter().map(|(_, name)| name.clone()).collect();
            if !spoke_names.is_empty() || !passed_names.is_empty() {
                match engine
                    .store
                    .load_group_chat(&group_id_for_task, &chat_id_for_task)
                {
                    Ok(mut latest) => {
                        let turn = latest
                            .messages
                            .iter()
                            .filter(|message| message.is_user)
                            .count();
                        latest.record_floor_event(
                            FloorEvent {
                                turn,
                                baton: baton_name_for_task.clone(),
                                spoke: spoke_names,
                                passed: passed_names,
                            },
                            64,
                        );
                        if let Err(err) = engine.store.save_group_chat(
                            &group_id_for_task,
                            &chat_id_for_task,
                            &latest,
                        ) {
                            tracing::warn!(error = %err, "自由接话：发言记录落盘失败");
                        }
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "自由接话：读取聊天以记录发言失败");
                    }
                }
            }
        }

        // 演员都结束后再启动导演：导演是下一拍的舞台注，不该和主回答
        // 抢同一个模型网关。它仍然只读拍前快照，后续由后台任务合并。
        let director_task = if !is_private_scene && state_for_task.director_enabled {
            let mut director_chat = director_snapshot;
            let director_state = state_for_task.clone();
            let director_chat_id = chat_id_for_task.clone();
            let director_turn = turn_index_for_task as u32;
            Some(tokio::spawn(async move {
                let result = tokio::time::timeout(
                    Duration::from_secs(45),
                    director::run(
                        &director_state,
                        &director_group_for_task,
                        &mut director_chat,
                        &director_chat_id,
                        &director_input_for_task,
                        director_turn,
                    ),
                )
                .await;
                (director_chat, result)
            }))
        } else {
            None
        };

        if let Some(handle) = director_task {
            let merge_state = state_for_task.clone();
            let merge_group = group_id_for_task.clone();
            let merge_chat = chat_id_for_task.clone();
            let merge_turn = turn_index_for_task;
            let merge_present = present_names_for_tick.clone();
            tokio::spawn(async move {
                let (director_chat, result) = match handle.await {
                    Ok(value) => value,
                    Err(err) => {
                        tracing::warn!(error = %err, "自由接话：导演任务失败");
                        return;
                    }
                };
                let turn = match result {
                    Ok(turn) => turn,
                    Err(_) => {
                        tracing::warn!("自由接话：导演超时，跳过本轮后置");
                        return;
                    }
                };
                // 不和新一拍抢锁：导演结果只对产生它的那一拍有效，
                // 等不到空档就直接放弃，避免把新状态覆盖回旧值。
                let mut lease = None;
                for _ in 0..150 {
                    match merge_state.engine.store.try_lock_generation(
                        "group",
                        &merge_group,
                        &merge_chat,
                    ) {
                        Ok(Some(value)) => {
                            lease = Some(value);
                            break;
                        }
                        Ok(None) => {
                            tokio::time::sleep(Duration::from_millis(200)).await;
                        }
                        Err(err) => {
                            tracing::warn!(error = %err, "自由接话：导演状态合并取锁失败");
                            return;
                        }
                    }
                }
                let Some(_lease) = lease else {
                    tracing::warn!("自由接话：导演状态合并等待超时，跳过");
                    return;
                };
                let mut latest = match merge_state
                    .engine
                    .store
                    .load_group_chat(&merge_group, &merge_chat)
                {
                    Ok(chat) => chat,
                    Err(err) => {
                        tracing::warn!(error = %err, "自由接话：读取聊天以合并导演状态失败");
                        return;
                    }
                };
                let latest_turn = latest
                    .messages
                    .iter()
                    .filter(|message| message.is_user)
                    .count();
                if latest_turn != merge_turn {
                    tracing::debug!(
                        expected = merge_turn,
                        actual = latest_turn,
                        "自由接话：导演结果已过期，丢弃"
                    );
                    return;
                }
                // 导演跑在拍前快照上；只把它的世界状态和下一拍舞台注
                // 合并回来，演员刚写进去的台词不会被旧快照覆盖。
                director::copy_state_from(&mut latest, &director_chat);
                // 导演没覆盖到的离场角色，按回合结算他们上一拍写下的
                // “下一步”。世界不能只停留在一条静态计划上。
                director::advance_offscreen(&mut latest, &merge_present, merge_turn as u32);
                director::set_pending_note(&mut latest, turn.note);
                if let Err(err) =
                    merge_state
                        .engine
                        .store
                        .save_group_chat(&merge_group, &merge_chat, &latest)
                {
                    tracing::warn!(error = %err, "自由接话：导演状态落盘失败");
                }
            });
        }

        // 旁白和演员并行生成；演员落盘后把旁白插回这一轮用户消息
        // 前面，保持“旁白 → 玩家 → 角色”的阅读顺序。
        if let Some(handle) = narrator_task {
            match handle.await {
                Ok(Some((text, camera))) => {
                    if let Ok(mut latest) = engine
                        .store
                        .load_group_chat(&group_id_for_task, &chat_id_for_task)
                    {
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
                            extra["dimworld_camera"] =
                                serde_json::to_value(camera).unwrap_or(Value::Null);
                        }
                        message.extra = extra;
                        dimworld_core::story_time::stamp_next(
                            &latest.messages[..insert_at],
                            &mut message,
                        );
                        latest.messages.insert(insert_at, message);
                        if let Err(err) = engine.store.save_group_chat(
                            &group_id_for_task,
                            &chat_id_for_task,
                            &latest,
                        ) {
                            tracing::warn!(error = %err, "自由接话：旁白落盘失败");
                        } else {
                            message_count = latest.messages.len();
                        }
                    }
                }
                Ok(None) => {}
                Err(err) => {
                    tracing::warn!(error = %err, "自由接话：旁白任务失败");
                }
            }
        }

        // 旁白已经插回用户消息前面；现在放开租约，让场景记忆和
        // 后台导演合并能写回。所有离场地点各走一拍，按地点顺序串行落盘，
        // 避免多个分线同时写同一个 chat 文件互相覆盖。
        let offscreen_targets = if is_private_scene {
            Vec::new()
        } else {
            state_for_task
                .engine
                .store
                .load_group_chat(&group_id_for_task, &chat_id_for_task)
                .map(|chat| choose_offscreen_targets(&chat, &offscreen_group_for_task))
                .unwrap_or_default()
        };
        tracing::info!(
            count = offscreen_targets.len(),
            locations = ?offscreen_targets
                .iter()
                .map(|target| target.location.as_str())
                .collect::<Vec<_>>(),
            "分线：本拍离场地点"
        );
        // 并发只跑模型和提示词构建；两个地点同时开工，谁先完成都先拿着
        // 自己的草稿等落盘。落盘在下面按地点顺序串行执行，因为多个分线
        // 写的是同一个 chat 文件，必须避免丢更新。
        // 分线分隔条每拍只发一次：三个地点同时开工时若各自发一条，
        // 前端会连出三条“另一条线”，读者会误以为剧情跳了三次。
        if !offscreen_targets.is_empty() {
            let locations = offscreen_targets
                .iter()
                .map(|target| target.location.as_str())
                .collect::<Vec<_>>()
                .join(" / ");
            send_event(
                &tx,
                StreamEvent::SceneSideStart {
                    location: locations,
                },
            )
            .await;
        }
        let generation_started = Instant::now();
        let mut generations = Vec::with_capacity(offscreen_targets.len());
        for target in &offscreen_targets {
            generations.push(prepare_offscreen_tick(
                &state_for_task,
                &offscreen_group_for_task,
                &group_id_for_task,
                &chat_id_for_task,
                &rules_for_tasks,
                &tx,
                target.clone(),
            ));
        }
        let prepared = join_all(generations).await;
        tracing::info!(
            count = offscreen_targets.len(),
            elapsed_ms = generation_started.elapsed().as_millis() as u64,
            "分线：并发生成完成"
        );
        for (target, prepared) in offscreen_targets.into_iter().zip(prepared) {
            let location = target.location.clone();
            let actor_id = target.actor_id.clone();
            let Some(prepared) = prepared else {
                tracing::warn!(
                    location = location.as_str(),
                    actor = actor_id.as_str(),
                    "分线：未生成"
                );
                continue;
            };
            let mind_job = offscreen_mind_job(&state_for_task, &prepared);
            let commit_started = Instant::now();
            if let Some(chat) = commit_offscreen_reply(
                &state_for_task,
                &group_id_for_task,
                &chat_id_for_task,
                prepared,
            )
            .await
            {
                message_count = chat.messages.len();
                spoke += 1;
                mind_jobs.push(mind_job);
                tracing::info!(
                    location = location.as_str(),
                    actor = actor_id.as_str(),
                    elapsed_ms = commit_started.elapsed().as_millis() as u64,
                    "分线：已落盘"
                );
            } else {
                tracing::warn!(
                    location = location.as_str(),
                    actor = actor_id.as_str(),
                    "分线：落盘失败"
                );
            }
        }
        quota.settle().await;
        drop(_generation_lease);
        // 心智复盘不产生正文，也不影响下一拍能否开始；放到响应关闭后
        // 再跑。它自己重新抢同一把会话锁，拿不到就保留确定性旧卡。
        spawn_offscreen_mind_jobs(
            &state_for_task,
            &group_id_for_task,
            &chat_id_for_task,
            mind_jobs,
        );

        spawn_scene_memory(
            &state_for_task,
            &group_id_for_task,
            &chat_id_for_task,
            spoke_ids,
            is_private_scene,
        );

        send_event(
            &tx,
            StreamEvent::SceneDone {
                message_count,
                spoke,
                failed,
            },
        )
        .await;
        tracing::info!(
            group = group_id_for_task.as_str(),
            chat = chat_id_for_task.as_str(),
            elapsed_ms = started_at.elapsed().as_millis() as u64,
            spoke,
            failed,
            "群聊自由接话完成"
        );
        // 一整拍群聊的端到端耗时：包含每个演员的模型调用、串行落盘和收尾。
        // 有演员失败就记一次错误，方便和单聊 chat.generate 对比。
        dimworld_agent::metrics::observe("chat.ensemble", started_at.elapsed(), failed == 0);
    });

    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}
#[path = "ensemble/actor_attempts.rs"]
mod actor_attempts;
#[path = "ensemble/messages.rs"]
mod messages;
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
#[path = "ensemble/types.rs"]
mod types;

use actor_attempts::*;
use messages::*;
use offscreen::*;
pub(crate) use perspective::*;
use rules::*;
use scene_prep::*;
pub(crate) use scene_rules::*;
use types::*;

#[cfg(test)]
#[path = "ensemble/tests.rs"]
mod tests;
