// 从 ensemble.rs 拆出的辅助实现：函数体原样搬移，只把可见性放宽给父模块。

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) async fn collect_actor_reply(
    model: Arc<dyn ModelPort>,
    request: ChatRequest,
    speaker_id: &str,
    speaker_name: &str,
    emit_text: bool,
    replace_first: bool,
    progress: Option<&tokio::sync::watch::Sender<String>>,
    partial: Option<&Arc<Mutex<String>>>,
    tx: &SseSender,
) -> Result<(String, String, Option<ChatUsage>), String> {
    let mut stream = model
        .stream_chat(request)
        .await
        .map_err(|err| err.to_string())?;
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut streamed_text = String::new();
    let mut replaced = false;
    let mut speak_signal: Option<bool> = None;
    let mut usage = None;
    while let Some(item) = stream.next().await {
        match item {
            Ok(ChatDelta::Content(text)) => {
                content.push_str(&text);
                if let Some(signal) = actor_stream_speaking(&content) {
                    speak_signal = Some(signal);
                }
                // 没有明确看到 speak:true 之前不把 text 当正文推出去：
                // 有些模型会先写一句再输出 speak:false，提前推出就会在
                // actor_pass 时整行消失。
                if emit_text
                    && speak_signal == Some(true)
                    && let Some(full) = actor_stream_text(&content)
                    && full.len() > streamed_text.len()
                    && full.starts_with(&streamed_text)
                {
                    let fresh = full[streamed_text.len()..].to_string();
                    streamed_text = full;
                    remember_partial(partial, &streamed_text);
                    if let Some(progress) = progress {
                        let _ = progress.send(streamed_text.clone());
                    }
                    if !fresh.is_empty() {
                        let event = if replace_first && !replaced {
                            replaced = true;
                            StreamEvent::ActorReplace {
                                speaker_id: speaker_id.to_string(),
                                speaker_name: speaker_name.to_string(),
                                text: fresh,
                            }
                        } else {
                            StreamEvent::ActorDelta {
                                speaker_id: speaker_id.to_string(),
                                speaker_name: speaker_name.to_string(),
                                text: fresh,
                            }
                        };
                        send_event(tx, event).await;
                    }
                }
            }
            Ok(ChatDelta::Reasoning(text)) => {
                reasoning.push_str(&text);
                send_event(
                    tx,
                    StreamEvent::ActorReasoning {
                        speaker_id: speaker_id.to_string(),
                        speaker_name: speaker_name.to_string(),
                        text,
                    },
                )
                .await;
            }
            Ok(ChatDelta::Usage(value)) => usage = Some(value),
            Ok(ChatDelta::ToolCall(_)) => {}
            Err(err) => return Err(err.to_string()),
        }
    }
    // 有些上游会把正文攒到最后一次性吐出，导致这一拍只有思考在流、正文等到
    // actor_done 才出现。至少在这一刻补一帧正文，让前端先落字，done 再定稿。
    if emit_text && streamed_text.is_empty() && speak_signal != Some(false) {
        let decision = parse_actor_decision(&content);
        let fallback = decision
            .speak
            .then_some(decision.text)
            .filter(|text| !text.trim().is_empty());
        if let Some(full) = fallback {
            remember_partial(partial, &full);
            if let Some(progress) = progress {
                let _ = progress.send(full.clone());
            }
            let event = if replace_first {
                StreamEvent::ActorReplace {
                    speaker_id: speaker_id.to_string(),
                    speaker_name: speaker_name.to_string(),
                    text: full,
                }
            } else {
                StreamEvent::ActorDelta {
                    speaker_id: speaker_id.to_string(),
                    speaker_name: speaker_name.to_string(),
                    text: full,
                }
            };
            send_event(tx, event).await;
        }
    }
    Ok((content, reasoning, usage))
}

#[allow(dead_code)]
pub(super) fn scene_max_attempts(force_all: bool, max_messages: usize, total: usize) -> usize {
    if force_all {
        total
    } else {
        max_messages.min(MAX_ACTOR_CALLS).min(total)
    }
}

pub(super) type ActorReplyResult = Result<(String, String, Option<ChatUsage>), String>;

pub(super) fn actor_revision_context(draft: &str, heard: &str) -> String {
    let draft: String = draft.chars().take(200).collect();
    let heard: String = heard.chars().take(220).collect();
    format!(
        "[同拍改口] 你刚才已经开口：「{}」。同拍另一个人接着说到：「{}」。现在你可以改口：保留仍然成立的部分，改掉与 TA 冲突、重复或已经被 TA 说完的部分；只写你最终这一句，不要解释，不要写“改口”两个字，也不要复述 TA。",
        draft, heard
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn run_actor_attempt(
    model: Arc<dyn ModelPort>,
    request: ChatRequest,
    speaker_id: &str,
    speaker_name: &str,
    emit_text: bool,
    replace_first: bool,
    progress: Option<&tokio::sync::watch::Sender<String>>,
    partial: Arc<Mutex<String>>,
    interrupt: Option<tokio::sync::watch::Receiver<String>>,
    tx: &SseSender,
) -> (ActorReplyResult, bool) {
    let mut future = Box::pin(collect_actor_reply(
        model,
        request,
        speaker_id,
        speaker_name,
        emit_text,
        replace_first,
        progress,
        Some(&partial),
        tx,
    ));
    let mut interrupt = match interrupt {
        Some(rx) => rx,
        None => return (future.await, false),
    };
    let mut seen = interrupt.borrow().chars().count();
    loop {
        tokio::select! {
            result = &mut future => return (result, false),
            changed = interrupt.changed() => {
                if changed.is_err() {
                    return (future.await, false);
                }
                let now = interrupt.borrow().clone();
                let now_len = now.chars().count();
                let draft = partial.lock().map(|text| text.clone()).unwrap_or_default();
                // 对方只多说了几个字不值得推翻；等到新增至少 12 字、
                // 自己又已经真正开口，才做一次改口重写。
                if now_len >= seen + 12 && draft.chars().count() >= 8 {
                    drop(future);
                    return (Err("同拍改口：重写".into()), true);
                }
                seen = now_len;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn run_actor_plan(
    engine: &Engine,
    model: Arc<dyn ModelPort>,
    rules: &[RegexRule],
    actor_names: &[String],
    chat_id: &str,
    plan: SceneActorPlan,
    round_context: Option<String>,
    interrupt: Option<tokio::sync::watch::Receiver<String>>,
    tx: &SseSender,
) -> ActorOutcome {
    let progress = plan.progress.clone();
    let mut request = plan.request;
    // 演员是延迟敏感的短回合；上游 high 思考容易 502/超时。需要时可用
    // DIMWORLD_ACTOR_REASONING=low 统一压低，不动角色卡本身。
    if let Ok(effort) = std::env::var("DIMWORLD_ACTOR_REASONING") {
        let effort = effort.trim();
        if !effort.is_empty() {
            request.reasoning_effort = Some(effort.to_string());
        }
    }
    let base_request = request.clone();
    let used_model = request.model.clone();
    if let Some(context) = round_context {
        // 放在最后一条 user 前，演员会把它当“这一拍已经发生的事”读。
        let at = request.messages.len().saturating_sub(1);
        request
            .messages
            .insert(at, InMessage::new("system", context));
    }
    if plan.reaction_required {
        // 这是导演的硬要求，不是“有反应就说”。模型经常在 reasoning 里
        // 已经想好一个动作，最后却输出 pass；把要求贴到玩家这句话后面，
        // 比单独插一条 system 更靠近生成位置。
        let directive = "[导演要求] 这一拍必须给一个反应。不能 pass，不能输出 speak:false。只写一个具体动作（用括号），或一句不超过20字的话；不要回答玩家的问题，不要解释，不要补充背景。";
        if let Some(last) = request.messages.last_mut().filter(|m| m.role == "user") {
            last.content.push_str("\n\n");
            last.content.push_str(directive);
        } else {
            request.messages.push(InMessage::new("user", directive));
        }
    }
    let partial = Arc::new(Mutex::new(String::new()));
    let interrupt_wait = interrupt.clone();
    let (mut result, interrupted) = tokio::time::timeout(
        Duration::from_secs(45),
        run_actor_attempt(
            model.clone(),
            request.clone(),
            &plan.id,
            &plan.name,
            !plan.reaction_only,
            false,
            progress.as_ref(),
            partial.clone(),
            interrupt,
            tx,
        ),
    )
    .await
    .unwrap_or_else(|_| (Err("演员响应超时".into()), false));
    // 同拍改口：对方在我说到一半时又说了新内容。停掉当前流，带着
    // “我已经开口的草稿 + 对方更完整的后续”重写一次；前端用
    // actor_replace 把旧半句换掉，而不是把两句话拼在一起。
    if interrupted {
        let heard = interrupt_wait
            .as_ref()
            .map(|rx| rx.borrow().clone())
            .unwrap_or_default();
        let draft = partial.lock().map(|text| text.clone()).unwrap_or_default();
        tracing::info!(speaker = %plan.name, "同拍改口：根据后续正文重写");
        let revision = actor_revision_context(&draft, &heard);
        request = base_request;
        let at = request.messages.len().saturating_sub(1);
        request
            .messages
            .insert(at, InMessage::new("system", revision));
        if let Ok(mut slot) = partial.lock() {
            slot.clear();
        }
        result = tokio::time::timeout(
            Duration::from_secs(45),
            collect_actor_reply(
                model.clone(),
                request.clone(),
                &plan.id,
                &plan.name,
                !plan.reaction_only,
                true,
                progress.as_ref(),
                Some(&partial),
                tx,
            ),
        )
        .await
        .unwrap_or_else(|_| Err("演员响应超时".into()));
    }
    // 上游偶发 502/ECONNRESET/超时，不是角色决定 pass。把同一拍重放两次，
    // 否则一次网络抖动就会在时间线里留下一个没有台词的洞。
    for attempt in 0..2 {
        let transient = matches!(
            &result,
            Err(error) if is_transient_actor_error(error)
        );
        if !transient {
            break;
        }
        tracing::warn!(
            speaker = %plan.name,
            attempt = attempt + 1,
            "群聊演员上游抖动，重放这一拍"
        );
        tokio::time::sleep(Duration::from_secs(2 + attempt as u64 * 2)).await;
        result = tokio::time::timeout(
            Duration::from_secs(45),
            collect_actor_reply(
                model.clone(),
                request.clone(),
                &plan.id,
                &plan.name,
                !plan.reaction_only,
                interrupted,
                progress.as_ref(),
                Some(&partial),
                tx,
            ),
        )
        .await
        .unwrap_or_else(|_| Err("演员响应超时".into()));
    }
    // 推理模型偶尔只吐 reasoning、正文为空；和单聊一样给一次更大的预算重试，
    // 否则群聊会把“空正文”误判成 actor 主动 pass。
    if matches!(&result, Ok((raw, _, _)) if raw.trim().is_empty()) {
        request.max_tokens = Some(
            request
                .max_tokens
                .unwrap_or(ACTOR_MAX_TOKENS)
                .saturating_mul(2)
                .min(4096),
        );
        tracing::warn!(
            speaker = %plan.name,
            max_tokens = request.max_tokens.unwrap_or_default(),
            "群聊演员只返回了 reasoning，增加预算重试"
        );
        result = tokio::time::timeout(
            Duration::from_secs(45),
            collect_actor_reply(
                model,
                request,
                &plan.id,
                &plan.name,
                !plan.reaction_only,
                interrupted,
                progress.as_ref(),
                Some(&partial),
                tx,
            ),
        )
        .await
        .unwrap_or_else(|_| Err("演员响应超时".into()));
    }
    match result {
        Ok((raw, reasoning, usage)) => {
            let decision = parse_actor_decision(&raw);
            if !decision.speak {
                tracing::info!(
                    speaker = %plan.name,
                    raw_len = raw.len(),
                    reasoning_len = reasoning.len(),
                    raw = %raw.chars().take(240).collect::<String>(),
                    "群聊演员选择 pass"
                );
                return ActorOutcome::Passed;
            }
            let streamed = partial.lock().map(|slot| slot.clone()).unwrap_or_default();
            let decision_text = prefer_streamed_text(&decision.text, &streamed);
            let text = finalize_text(rules, &plan.card, &decision_text);
            let text = sanitize_actor_text(&text, &plan.name, actor_names);
            let text = clamp_actor_text(&text, 220);
            if text.trim().is_empty() {
                return ActorOutcome::Passed;
            }
            let turn_type = TurnType::resolve(decision.turn_type.as_deref(), &text);
            let reply_to = normalize_reply_to(
                decision.reply_to.as_deref(),
                &plan.name,
                actor_names,
                &plan.user_name,
            );
            // `aside` 必须依附于一个明确的对象；没有对象就退化为公开说话。
            let aside_to = if decision.aside {
                reply_to.clone()
            } else {
                None
            };
            let prompt_tokens = usage
                .map(|usage| usage.prompt_tokens)
                .unwrap_or(plan.prompt_tokens as u64);
            let completion_tokens = usage
                .map(|usage| usage.completion_tokens)
                .unwrap_or_else(|| engine.count_tokens(&text) as u64);
            let cached_tokens = usage.map(|usage| usage.cached_tokens).unwrap_or(0);
            record_generation_usage_tokens_for(
                engine,
                &used_model,
                "group",
                &plan.id,
                chat_id,
                prompt_tokens,
                completion_tokens,
                cached_tokens,
            )
            .await;
            ActorOutcome::Draft(Box::new(ActorDraft {
                id: plan.id,
                name: plan.name,
                text,
                reasoning,
                delay_ms: decision.delay_ms.min(1200),
                reply_to,
                aside_to,
                turn_type,
                timed_world_info: plan.timed_world_info,
                beat_contract: plan.beat_contract,
                move_to: decision.move_to,
            }))
        }
        Err(err) => ActorOutcome::Failed(err),
    }
}
