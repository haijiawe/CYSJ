//! 群上下文预览与多角色轮流生成。

use super::*;

use super::commit::{GroupTurn, commit_group_reply, spawn_group_post};
use super::impersonate::generate_group_impersonate;

/// 群聊 prompt 调试：只构建上下文，不写消息、不调用模型。返回这一轮
/// 实际选中的发言者、群/成员/世界记忆和激活的世界书条目。
/// 调试接口，和 `context_preview` 同理：`stats` 是提示词编译的中间结果。
pub(crate) async fn group_context_preview(
    State(state): State<Arc<ApiState>>,
    Path((group_id, chat_id)): Path<(String, String)>,
    Query(query): Query<ContextPreviewQuery>,
    Json(request): Json<GroupGenerateRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let group = state
        .engine
        .store
        .load_group(&group_id)
        .map_err(ApiError::from_store)?;
    // 预览只读尾巴：真实生成也只用最近的若干条，没必要整份读再序列化。
    let window = query.tail.unwrap_or(2000).clamp(1, 2000);
    let page = state
        .engine
        .store
        .load_group_chat_tail(&group_id, &chat_id, window)
        .map_err(ApiError::from_store)?;
    let total = page.total;
    let offset = page.offset;
    let shown = page.messages.len();
    let mut chat = ChatFile {
        header: page.header,
        messages: page.messages,
        timing_len_hint: None,
    };
    backfill_group_speakers(&state, &group, &mut chat);
    let rules = state
        .engine
        .store
        .load_regex_rules()
        .map_err(ApiError::from_store)?;
    let user_input = if request.continue_group {
        String::new()
    } else {
        apply_regex_rules(&rules, request.user_input.trim(), RegexTarget::UserInput)
    };
    let resolved = resolve_group_turn(
        &state,
        &group,
        &chat,
        request
            .speaker_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty()),
        request.private_to.as_deref(),
        &user_input,
        request.continue_group,
    )?;
    let user_input =
        apply_character_regex_scripts(&resolved.speaker, &user_input, RegexTarget::UserInput);
    let memory =
        recall_group_memory_bundle(&state, &group, &chat_id, &resolved.speaker_id, &user_input)
            .await;
    let build = state
        .engine
        .build_group_context_with_memory(GroupContextInput {
            group: &group,
            speaker_id: &resolved.speaker_id,
            chat: &chat,
            user_input: &user_input,
            author_note: None,
            continue_mode: request.continue_group,
            generation_type: if request.continue_group {
                "continue"
            } else {
                "normal"
            },
            extra_memory: &[],
            vectorized_world_info: &[],
            memory: Some(&memory),
            present_ids: None,
        })
        .map_err(ApiError::from_engine)?;
    let entries = state
        .engine
        .group_world_info(&group, &resolved.speaker_id)
        .map_err(ApiError::from_engine)?;
    let activated: Vec<_> = build
        .plan
        .activated_world_info
        .iter()
        .filter_map(|uid| {
            entries.iter().find(|entry| entry.uid == *uid).map(|entry| {
                json!({
                    "uid": entry.uid,
                    "label": if entry.comment.trim().is_empty() {
                        entry.key.first().cloned().unwrap_or_else(|| format!("条目 {uid}"))
                    } else {
                        entry.comment.clone()
                    },
                })
            })
        })
        .collect();
    Ok(Json(json!({
        "speaker_id": resolved.speaker_id,
        "speaker_name": state
            .engine
            .store
            .load_actor(&resolved.speaker_id)
            .ok()
            .map(|actor| actor.display_name.trim().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| resolved.speaker.name.clone()),
        "private_to": resolved.private_to,
        "stats": build.plan.stats,
        "budget_tokens": build.plan.budget_tokens,
        "activated_world_info": activated,
        "preview_window": {
            "total": total,
            "offset": offset,
            "shown": shown,
            "truncated": offset > 0,
        },
        "memory": memory_hits_json(&state, &build.memory),
        "settings": {
            "temperature": build.settings.temperature,
            "top_p": build.settings.top_p,
            "max_tokens": build.settings.max_tokens,
        }
    })))
}

pub(crate) async fn generate_group(
    State(state): State<Arc<ApiState>>,
    Path((group_id, chat_id)): Path<(String, String)>,
    Json(request): Json<GroupGenerateRequest>,
) -> Result<Response, ApiError> {
    require_extension(&state, "groups")?;
    let started_at = std::time::Instant::now();
    let is_continue = request.continue_group;
    let impersonate = request.impersonate;
    if impersonate && is_continue {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "代写不能和群聊连发同时使用",
        ));
    }
    if !impersonate && !is_continue && request.user_input.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "用户输入不能为空"));
    }
    if is_continue && request.private_to.is_some() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "自动连发不能同时指定悄悄话对象",
        ));
    }
    enforce_token_quota(&state).await?;
    // 和单聊共用同一套生成租约：同一群会话的两次生成不能同时改 chat header。
    // 群聊的 owner 是 group_id，避免不同群里同名 chat 互相阻塞。
    let lease_group = group_id.clone();
    let lease_chat = chat_id.clone();
    let generation_lease = state
        .blocking(move |state| {
            state
                .engine
                .store
                .try_lock_generation("group", &lease_group, &lease_chat)
                .map_err(ApiError::from_store)
        })
        .await?
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                "这个群聊正在生成，请等当前回复完成后再试",
            )
        })?;
    let mut group = state
        .engine
        .store
        .load_group(&group_id)
        .map_err(ApiError::from_store)?;
    let mut chat = state
        .engine
        .store
        .load_group_chat(&group_id, &chat_id)
        .map_err(ApiError::from_store)?;
    backfill_group_speakers(&state, &group, &mut chat);
    let rules = state
        .engine
        .store
        .load_regex_rules()
        .map_err(ApiError::from_store)?;
    if impersonate {
        return generate_group_impersonate(
            state,
            group_id,
            chat_id,
            group,
            chat,
            rules,
            request,
            generation_lease,
            started_at,
        )
        .await;
    }
    let user_input = if is_continue {
        String::new()
    } else {
        apply_regex_rules(&rules, request.user_input.trim(), RegexTarget::UserInput)
    };
    // 普通群聊回合也按玩家明确的移动推进场景：单聊、群聊、群场景共用同一套
    // 地点规则。先换场再跑导演，导演和演员看到的就是新地点。
    if !is_continue {
        let previous_scene = chat
            .scene_state()
            .map(|scene| scene.location.trim().to_string())
            .filter(|value| !value.is_empty())
            .or_else(|| {
                group
                    .scene_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(ToOwned::to_owned)
            })
            .unwrap_or_default();
        if let Some(shift) = super::scene::apply_user_scene_cue_shift(&mut chat, &user_input) {
            let from = if shift.from.trim().is_empty() {
                previous_scene
            } else {
                shift.from
            };
            // 没单独定位的成员留在旧地点；谁在这一拍声明 move_to 谁才跟过去。
            super::scene::pin_actors_to_location(&mut chat, &group.members, &from);
            // 换场推进了故事时钟：到点的世界节拍当场落地。
            super::director::drain_due_beats(&mut chat);
        }
    }
    // 暗场导演：默认关闭；CLI `--director` 或 `dimworld_DIRECTOR=1` 时在角色生成前做一次小决策。
    // 它只改 chat header 里的导演状态，并把一条舞台注交给当前发言者的上下文。
    let director_turn = if is_continue {
        Default::default()
    } else {
        let turn = super::director::current_turn(&chat).saturating_add(1);
        super::director::run(&state, &group, &mut chat, &chat_id, &user_input, turn).await
    };
    if !director_turn.added_scenes.is_empty() {
        tracing::info!(
            group = group_id.as_str(),
            added_scenes = ?director_turn
                .added_scenes
                .iter()
                .map(|(_, name)| name.as_str())
                .collect::<Vec<_>>(),
            "暗场导演：新场景已落地"
        );
    }
    // 导演可能刚把临时来客落成群成员；当前请求的内存 group 要同步，
    // 否则这一轮选人仍会用旧 cast，新来客要等下一轮才能说话。
    for (id, _name) in &director_turn.added_cast {
        if !group.members.iter().any(|member| member == id) {
            group.members.push(id.clone());
            group
                .member_config
                .entry(id.clone())
                .or_insert_with(dimworld_domain::GroupMemberConfig::default);
        }
    }
    let director_note = director_turn.note;
    let mut author_note = super::generate::merge_director_note(
        request.author_note.as_deref(),
        director_note.as_deref(),
    );

    let explicit = request
        .speaker_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    let resolved = resolve_group_turn(
        &state,
        &group,
        &chat,
        explicit,
        request.private_to.as_deref(),
        &user_input,
        is_continue,
    )?;
    let speaker_id = resolved.speaker_id;
    let speaker = resolved.speaker;
    let private_to = resolved.private_to;
    // 普通群聊虽然只让一个人回，但导演仍要知道同场每个人这一拍想要
    // 什么，否则每轮都会由同一个欲望最强的人抢话。
    let roster_note = group
        .members
        .iter()
        .filter_map(|member| load_optional_character(&state.engine.store, member))
        .map(|card| match super::beat::group_latest(&chat, &card.id) {
            Some(contract) if !contract.want.trim().is_empty() => {
                format!("- {}：{}", card.name.trim(), contract.want.trim())
            }
            _ => format!("- {}：这一拍还没有明确的欲望", card.name.trim()),
        })
        .collect::<Vec<_>>()
        .join("\n");
    let actor_goal = state
        .engine
        .store
        .load_actor(&speaker_id)
        .ok()
        .map(|actor| actor.goal.trim().to_string())
        .filter(|goal| !goal.is_empty());
    if let Some(goal) = super::generate::actor_goal_note(&state, &speaker_id) {
        author_note = super::generate::append_author_note(author_note.as_deref(), Some(&goal));
    }
    author_note = super::director::merge_offscreen_note(author_note, &chat, &speaker.name);
    // 普通群聊也维护同一份场景账本：它不替代多演员 `/scene`，但至少让
    // 单发言者链路也有因果链、未结问题和道具/身份约束。
    if !is_continue {
        let mut ledger_cards = Vec::new();
        for member in &group.members {
            if let Ok(card) = state.engine.store.load_character(member) {
                ledger_cards.push((member.clone(), card));
            }
        }
        let mut present = super::director::present_names(&chat);
        if present.is_empty() {
            present = ledger_cards
                .iter()
                .map(|(_, card)| card.name.clone())
                .collect();
        }
        let turn = super::director::current_turn(&chat).saturating_add(1);
        let private = request.private_to.is_some();
        let ledger = super::continuity::SceneLedger::prepare(
            &group,
            &chat,
            &ledger_cards,
            &present,
            &user_input,
            turn as usize,
            private,
        );
        let ledger_block = if private {
            String::new()
        } else {
            ledger.render_for_actor_named(&speaker_id, &speaker.name, false)
        };
        let constraints = ledger.actor_constraints(&speaker.name);
        ledger.apply_to_chat(&mut chat);
        if !ledger_block.trim().is_empty() {
            author_note = Some(match author_note {
                Some(note) if !note.trim().is_empty() => format!("{ledger_block}\n\n{note}"),
                _ => ledger_block,
            });
        }
        if !constraints.trim().is_empty() {
            author_note = Some(match author_note {
                Some(note) if !note.trim().is_empty() => format!("{constraints}\n\n{note}"),
                _ => constraints,
            });
        }
    }
    // 群聊的每个角色都有一份自己的变化卡：先看自己前几拍，再看心智卡，
    // 然后导演只为这一拍排一张新卡。悄悄话也照样排，防止低声时动机漂移。
    let mut beat_note = author_note.clone();
    if let Some(memory) = super::beat::group_actor_note(&chat, &speaker_id) {
        beat_note = super::generate::append_author_note(beat_note.as_deref(), Some(&memory));
    }
    if let Some(mind) = super::mind::actor_note(
        &chat,
        &speaker_id,
        &speaker.name,
        None,
        actor_goal.as_deref(),
    ) {
        beat_note = super::generate::append_author_note(beat_note.as_deref(), Some(&mind));
    }
    let beat_contract =
        if state.engine.config.beat_plan && !is_continue && !user_input.trim().is_empty() {
            super::beat::plan_group(
                &state,
                &speaker,
                &chat,
                &user_input,
                beat_note.as_deref(),
                &speaker_id,
                &roster_note,
                &chat_id,
            )
            .await
        } else {
            None
        };
    if let Some(contract) = beat_contract.as_ref() {
        beat_note = super::generate::append_author_note(
            beat_note.as_deref(),
            Some(&contract.render_actor_note()),
        );
    }
    author_note = beat_note;
    let card_regex = speaker.clone();
    let user_input = apply_character_regex_scripts(&speaker, &user_input, RegexTarget::UserInput);
    let memory =
        recall_group_memory_bundle(&state, &group, &chat_id, &speaker_id, &user_input).await;
    let build = state
        .engine
        .build_group_context_with_memory(GroupContextInput {
            group: &group,
            speaker_id: &speaker_id,
            chat: &chat,
            user_input: &user_input,
            author_note: author_note.as_deref(),
            continue_mode: is_continue,
            generation_type: if is_continue { "continue" } else { "normal" },
            extra_memory: &[],
            vectorized_world_info: &[],
            memory: Some(&memory),
            present_ids: None,
        })
        .map_err(ApiError::from_engine)?;

    // 和单聊一样按实际编译出的 prompt 预扣；群聊一轮可能有多个角色，
    // 这里先按当前发言者的上下文估算，收尾再用上游 usage 结算。
    let prompt_tokens = build.plan.stats.total_tokens;
    let estimated = (prompt_tokens as u64).saturating_add(1_024);
    let quota = reserve_token_quota_for(&state, estimated).await?;

    // 一轮只写一次：变量、用户消息、时间轴合并进同一次保存。变量没变、又是自动
    // 连发时，开流前根本不用碰磁盘（旧实现固定多读一次、多写一次整份群聊）。
    let mut saved = chat;
    let next_variables = build.chat.variables();
    let mut dirty = director_turn.changed || saved.variables() != next_variables;
    if dirty {
        saved.set_variables(&next_variables);
    }
    if !is_continue {
        let mut user_message =
            ChatMessage::user(build.settings.user_name.clone(), user_input.clone());
        if let Some(target) = private_to.as_deref() {
            user_message.set_visibility(true, &[target.to_string()]);
        }
        // 群聊和单聊共用一套时间轴：顺手把历史行补齐（幂等）。
        dimworld_core::story_time::stamp_story_days(&mut saved.messages);
        dimworld_core::story_time::stamp_next(&saved.messages, &mut user_message);
        saved.messages.push(user_message);
        dirty = true;
    }
    if dirty {
        state
            .engine
            .store
            .save_group_chat(&group_id, &chat_id, &saved)
            .map_err(ApiError::from_store)?;
    }

    let mut chat_request = state.engine.chat_request_for(&build);
    // 群聊也要认角色自己配的模型和思路强度，和单聊保持一致；没配才回落全局。
    // 之前这里直接吃全局默认，角色卡上的 model / reasoning_effort 在群聊里失效。
    if let Ok(actor) = state.engine.store.load_actor(&speaker_id) {
        if let Some(model) = actor
            .model
            .clone()
            .map(|model| model.trim().to_string())
            .filter(|model| !model.is_empty())
        {
            chat_request.model = model;
        }
        if let Some(effort) = actor
            .reasoning_effort
            .clone()
            .map(|effort| effort.trim().to_string())
            .filter(|effort| !effort.is_empty())
        {
            chat_request.reasoning_effort = Some(effort);
        }
    }
    super::expression::apply_expression_tool(&mut chat_request);
    let engine = state.engine.clone();
    let auto_extract = state
        .engine
        .store
        .load_actor(&speaker_id)
        .map(|actor| actor.memory_policy.auto_extract)
        .unwrap_or(false);
    let auto_scene = state
        .engine
        .store
        .load_actor(&speaker_id)
        .map(|actor| actor.memory_policy.auto_scene)
        .unwrap_or(false);
    let auto_state = state.clone();
    let speaker_name = state
        .engine
        .store
        .load_actor(&speaker_id)
        .ok()
        .map(|actor| actor.display_name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| speaker.name.clone());
    let speaker_id_for_save = speaker_id.clone();
    let private_target = private_to.clone();
    let timed_world_info = build.plan.timed_world_info.clone();
    let activated_world_info = build.plan.activated_world_info.clone();
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    tokio::spawn(async move {
        // 租约活到这一轮回复落盘、usage 结算和 Done 帧发完。
        let _generation_lease = generation_lease;
        // 上游偶尔只吐推理、没有正文。群聊和单聊一样先静默重试一次，
        // 第二次给更大的 token 预算；两次都没有正文才向客户端报错。
        let mut attempt: i32 = 0;
        let mut expression_emotion: Option<String> = None;
        let mut reasoning_parts: Vec<String> = Vec::new();
        let mut tool_rounds = 0;
        let mut tool_fallback = false;
        let (reply, text) = loop {
            attempt += 1;
            let mut stream = match engine.model.stream_chat(chat_request.clone()).await {
                Ok(stream) => stream,
                Err(err) => {
                    if !chat_request.tools.is_empty() && !tool_fallback {
                        tool_fallback = true;
                        chat_request.tools.clear();
                        attempt = attempt.saturating_sub(1);
                        tracing::warn!(error = %err, "群聊上游拒绝工具请求，去工具重试一次");
                        continue;
                    }
                    send_event(
                        &tx,
                        StreamEvent::Error {
                            message: err.to_string(),
                        },
                    )
                    .await;
                    return;
                }
            };

            // 取消、上游报错、客户端断开：和单聊走同一条 pump，语义只有一份。
            let Some(mut reply) = pump(&mut stream, &tx).await else {
                return;
            };
            let (clean_text, pseudo_emotion) =
                super::expression::strip_pseudo_expression_tags(&reply.text);
            if pseudo_emotion.is_some() && expression_emotion.is_none() {
                expression_emotion = pseudo_emotion.map(str::to_string);
            }
            reply.text = clean_text;
            if !reply.tool_calls.is_empty() && tool_rounds < 2 {
                tool_rounds += 1;
                super::expression::handle_expression_tool_calls(
                    &mut chat_request,
                    &reply.tool_calls,
                    &mut expression_emotion,
                );
                if reply.text.trim().is_empty() {
                    if !reply.reasoning.trim().is_empty() {
                        reasoning_parts.push(std::mem::take(&mut reply.reasoning));
                    }
                    attempt = attempt.saturating_sub(1);
                    continue;
                }
            }
            let current_text = finalize_text(&rules, &card_regex, &reply.text);
            if !current_text.trim().is_empty() {
                break (reply, current_text);
            }
            if attempt <= 1 {
                let previous = chat_request.max_tokens.unwrap_or(1024);
                // 群聊提示词比单聊更长，角色也更容易先进行大段推理；
                // 只翻倍到 2048 仍可能被推理吃满，直接给 4 倍预算。
                chat_request.max_tokens = Some(previous.saturating_mul(4).min(16_384));
                tracing::warn!(
                    attempt,
                    reasoning_chars = reply.reasoning.chars().count(),
                    next_max_tokens = chat_request.max_tokens.unwrap_or_default(),
                    "群聊上游只返回推理或空正文，自动重试一次"
                );
                if !reply.reasoning.trim().is_empty() {
                    reasoning_parts.push(std::mem::take(&mut reply.reasoning));
                }
                continue;
            }
            let message = if reply.reasoning.trim().is_empty() {
                "模型没有返回正文，本轮未保存"
            } else {
                "模型只返回了推理、没有正文，本轮未保存；请重试"
            };
            send_event(
                &tx,
                StreamEvent::Error {
                    message: message.into(),
                },
            )
            .await;
            return;
        };
        let Reply {
            reasoning, usage, ..
        } = reply;
        let combined_reasoning = if reasoning_parts.is_empty() {
            reasoning
        } else if reasoning.trim().is_empty() {
            reasoning_parts.join("\n\n")
        } else {
            let mut joined = reasoning_parts.join("\n\n");
            joined.push_str("\n\n");
            joined.push_str(&reasoning);
            joined
        };
        // 推理文本走 target = reasoning 的正则与角色卡 placement 6 脚本。
        let reasoning = finalize_reasoning(&rules, &card_regex, &combined_reasoning);
        let turn = GroupTurn {
            group_id: &group_id,
            chat_id: &chat_id,
            speaker_id: &speaker_id_for_save,
            speaker_name: &speaker_name,
            private_to: private_target.as_deref(),
            timed_world_info: &timed_world_info,
            beat_contract,
            emotion: expression_emotion.as_deref(),
        };
        let chat = match commit_group_reply(&engine, &turn, &text, reasoning).await {
            Ok(chat) => chat,
            Err(err) => {
                send_event(&tx, StreamEvent::Error { message: err }).await;
                return;
            }
        };

        let (prompt_used, completion_used, cached_used) = match usage {
            Some(usage) => (
                usage.prompt_tokens,
                usage.completion_tokens,
                usage.cached_tokens,
            ),
            None => (prompt_tokens as u64, engine.count_tokens(&text) as u64, 0),
        };
        record_generation_usage_tokens(
            &engine,
            "group",
            &speaker_id_for_save,
            &chat_id,
            prompt_used,
            completion_used,
            cached_used,
        )
        .await;
        quota.record_actual(prompt_used.saturating_add(completion_used));
        quota.settle().await;
        tracing::info!(
            group = group_id.as_str(),
            chat = chat_id.as_str(),
            speaker = speaker_id_for_save.as_str(),
            elapsed_ms = started_at.elapsed().as_millis() as u64,
            prompt_tokens = prompt_used,
            completion_tokens = completion_used,
            cached_tokens = cached_used,
            output_chars = text.chars().count(),
            "群聊生成完成"
        );
        // 事件 Agent 和后台心智复盘都需要这一轮的正文和身份；先克隆，Done 帧还要拿走 text。
        let text_for_event = text.clone();
        let text_for_mind = text.clone();
        let user_input_for_event = user_input.clone();
        let chat_id_for_event = chat_id.clone();
        let speaker_id_for_event = speaker_id_for_save.clone();
        let mind_model = state
            .engine
            .store
            .load_actor(&speaker_id_for_save)
            .ok()
            .and_then(|actor| actor.model.filter(|model| !model.trim().is_empty()))
            .map(|model| model.trim().to_string())
            .unwrap_or_else(super::ensemble::actor_model);
        send_event(
            &tx,
            StreamEvent::Done {
                text,
                message_count: chat.messages.len(),
                activated_world_info: activated_world_info.clone(),
            },
        )
        .await;
        // 回复已经落盘，先释放生成租约，后台自动状态更新才能拿到锁写回。
        drop(_generation_lease);
        // 心智自写复盘放到 Done 之后后台跑，不挡群聊回复的时延。
        super::mind::spawn_self_edit_after_reply(
            state.clone(),
            "group",
            group_id.clone(),
            chat_id.clone(),
            speaker_id_for_save.clone(),
            speaker_name.clone(),
            mind_model,
            text_for_mind,
            actor_goal.clone(),
        );
        crate::agent::spawn_event_agents(
            state.clone(),
            "chat.done",
            crate::agent::EventContext {
                text: text_for_event,
                user_input: user_input_for_event,
                chat_id: chat_id_for_event,
                actor_id: speaker_id_for_event,
            },
        );
        spawn_group_post(
            auto_state,
            group_id,
            chat_id,
            speaker_id_for_save,
            auto_extract,
            auto_scene,
        );
    });
    Ok(Sse::new(ReceiverStream::new(rx))
        .keep_alive(KeepAlive::default())
        .into_response())
}
