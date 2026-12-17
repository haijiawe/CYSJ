//! 单聊生成：commit

use super::*;

/// 按收尾方式落盘，返回整份聊天——只有 continue / swipe 会走整文件保存；
/// append 已经在里面追加过一行，返回 `None`。
pub(crate) async fn commit_reply(
    generation: &mut Generation,
    text: &str,
    reasoning: &mut String,
    advance_world_info: bool,
    expression: Option<&str>,
) -> Result<Option<ChatFile>, String> {
    let engine = generation.engine.clone();
    let character_id = generation.character_id.as_str();
    let chat_id = generation.chat_id.as_str();
    // 复盘用这个角色自己的模型；单聊没有角色档案时退回全局模型。
    let mind_model = generation
        .engine
        .store
        .load_actor(&generation.character_id)
        .ok()
        .and_then(|actor| actor.model.filter(|model| !model.trim().is_empty()))
        .unwrap_or_else(|| engine.config.model.clone());

    match &generation.finish {
        FinishMode::Append => {
            let mut message = ChatMessage::assistant(generation.card.name.clone(), text);
            if generation.novel {
                novel_turn::apply_to_message(&mut message, text);
            }
            if let Some(emotion) = expression {
                message.set_emotion(emotion);
            } else {
                message.set_emotion_from_text();
            }
            if !reasoning.trim().is_empty() {
                message.set_reasoning(std::mem::take(reasoning));
            }
            dimworld_core::story_time::stamp_next(&generation.chat.messages, &mut message);
            generation.chat.messages.push(message.clone());
            if advance_world_info
                && generation.chat.timed_world_info() != generation.timed_world_info
            {
                // 计时世界书变了才需要重写 header（整文件一次）。
                generation
                    .chat
                    .set_timed_world_info(&generation.timed_world_info);
                engine
                    .store
                    .save_chat(character_id, chat_id, &generation.chat)
                    .map_err(|e| e.to_string())?;
            } else {
                engine
                    .store
                    .append_chat_line(character_id, chat_id, &message)
                    .map_err(|e| e.to_string())?;
            }
            // 刚写进去的这一拍也要进账本。否则最后一轮的交接、钩子回收
            // 只存在于正文，header 仍停在上一拍，终局检查会误报“没解决”。
            if let Some(contract) = generation.beat_contract.as_ref() {
                super::beat::record(&mut generation.chat, contract, text);
            }
            if let Some(mut ledger) = super::continuity::SceneLedger::load(&generation.chat) {
                let turn = director::current_turn(&generation.chat) as usize;
                ledger.audit_latest_round(&generation.chat.messages, turn);
                ledger.refresh_issues(turn);
                ledger.apply_to_chat(&mut generation.chat);
            }
            // 心智卡不依赖 BeatContract：规划失败时仍可从长期目标、
            // 账本计划、上一张卡和本轮情绪归纳，避免角色突然“没有心智”。
            super::mind::record(
                &mut generation.chat,
                &generation.character_id,
                &generation.card.name,
                generation.beat_contract.as_ref(),
                generation.actor_goal.as_deref(),
            );
            // 账本先给出骨架，再让角色自己的模型把它改写成“我心里的话”。
            // 失败只会保留骨架，不影响这一拍正文。
            super::mind::self_edit(
                engine.model.clone(),
                &mind_model,
                &mut generation.chat,
                &generation.character_id,
                &generation.card.name,
                text,
                generation.actor_goal.as_deref(),
            )
            .await;
            engine
                .store
                .save_chat(character_id, chat_id, &generation.chat)
                .map_err(|e| e.to_string())?;
            Ok(None)
        }
        FinishMode::Continue => {
            let mut done = engine
                .commit_continuation(character_id, chat_id, text, expression)
                .map_err(|e| e.to_string())?;
            if generation.novel
                && let Some(message) = done.messages.last_mut()
            {
                let raw = message.mes.clone();
                novel_turn::apply_to_message(message, &raw);
            }
            // 续写没有新增玩家回合：沿用同一张牌，但要用合并后的全文重写
            // 这一拍的变化卡，否则卡还停在续写前的半句话上。
            let body = done
                .messages
                .last()
                .map(|message| message.active_text().to_string())
                .unwrap_or_else(|| text.to_string());
            if let Some(contract) = generation.beat_contract.as_ref() {
                super::beat::record(&mut done, contract, &body);
            }
            super::mind::record(
                &mut done,
                &generation.character_id,
                &generation.card.name,
                generation.beat_contract.as_ref(),
                generation.actor_goal.as_deref(),
            );
            // 续写后按合并全文复盘，否则角色会以为这一拍只说半句。
            super::mind::self_edit(
                engine.model.clone(),
                &mind_model,
                &mut done,
                &generation.character_id,
                &generation.card.name,
                &body,
                generation.actor_goal.as_deref(),
            )
            .await;
            Ok(Some(done))
        }
        FinishMode::Swipe { index, previous } => {
            let index = *index;
            let previous = previous.clone();
            let text = text.to_string();
            let mut done = engine
                .store
                .update_message(character_id, chat_id, index, |message| {
                    let body = if generation.novel {
                        novel_turn::apply_to_message(message, &text)
                    } else {
                        text.clone()
                    };
                    if message.swipes.is_empty() {
                        message.swipes = vec![previous];
                    }
                    message.swipes.push(body.clone());
                    message.swipe_id = message.swipes.len() - 1;
                    message.mes = body;
                    if let Some(emotion) = expression {
                        message.set_emotion(emotion);
                    } else {
                        message.set_emotion_from_text();
                    }
                })
                .map_err(|e| e.to_string())?;
            // Swipe 同样没有新增玩家回合：用新候选覆盖同一拍的变化卡。
            if let Some(contract) = generation.beat_contract.as_ref() {
                super::beat::record(&mut done, contract, &text);
            }
            super::mind::record(
                &mut done,
                &generation.character_id,
                &generation.card.name,
                generation.beat_contract.as_ref(),
                generation.actor_goal.as_deref(),
            );
            super::mind::self_edit(
                engine.model.clone(),
                &mind_model,
                &mut done,
                &generation.character_id,
                &generation.card.name,
                &text,
                generation.actor_goal.as_deref(),
            )
            .await;
            Ok(Some(done))
        }
        // 代写结果只随 done 交给前端填进输入框：不写聊天、不动账本和心智卡。
        FinishMode::Discard => Ok(None),
    }
}

/// 收尾：把推理 / 计时世界书写回整份聊天，记用量、打一行日志、发 done，
/// 再起生成后的后台任务。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn settle(
    generation: &mut Generation,
    text: &str,
    reasoning: String,
    completed: Option<ChatFile>,
    advance_world_info: bool,
    prompt_tokens: u64,
    completion_tokens: u64,
    cached_tokens: u64,
    tx: &SseSender,
) -> bool {
    if let Some(mut done_chat) = completed {
        if !reasoning.trim().is_empty() {
            let index = match &generation.finish {
                FinishMode::Swipe { index, .. } => *index,
                // Discard 的 completed 恒为 None，走不到这里；给个安全下标兜底。
                FinishMode::Append | FinishMode::Continue | FinishMode::Discard => {
                    done_chat.messages.len().saturating_sub(1)
                }
            };
            if let Some(message) = done_chat.messages.get_mut(index) {
                message.set_reasoning(reasoning);
            }
        }
        if advance_world_info {
            done_chat.set_timed_world_info(&generation.timed_world_info);
        }
        if let Err(err) = generation.engine.store.save_chat(
            &generation.character_id,
            &generation.chat_id,
            &done_chat,
        ) {
            send_event(
                tx,
                StreamEvent::Error {
                    message: err.to_string(),
                },
            )
            .await;
            return false;
        }
        generation.chat = done_chat;
    }

    record_generation_usage_tokens(
        &generation.engine,
        "chat",
        &generation.character_id,
        &generation.chat_id,
        prompt_tokens,
        completion_tokens,
        cached_tokens,
    )
    .await;
    generation
        ._quota
        .record_actual(prompt_tokens.saturating_add(completion_tokens));
    generation._quota.settle().await;
    // 一轮生成只打这一行：排查「为什么这么慢 / 为什么断了」时要的就是
    // 角色、会话、耗时和产出规模，不需要逐 token 的噪音。
    tracing::info!(
        character = generation.character_id.as_str(),
        chat = generation.chat_id.as_str(),
        mode = ?generation.mode,
        elapsed_ms = generation.started_at.elapsed().as_millis() as u64,
        prompt_tokens,
        completion_tokens,
        cached_tokens,
        output_chars = text.chars().count(),
        messages = generation.chat.messages.len(),
        "单聊生成完成"
    );
    send_event(
        tx,
        StreamEvent::Done {
            text: text.to_string(),
            message_count: generation.chat.messages.len(),
            activated_world_info: generation.activated_world_info.clone(),
        },
    )
    .await;

    // 回复已经落盘，先释放生成租约，后台自动状态更新才能拿到锁写回；
    // 它自己落盘前还会再抢一次租约，避免和下一轮生成互相覆盖。
    generation._lease.take();
    // 代写没有产生消息：不触发 chat.done 事件代理，也不跑摘要/抽取/场景更新。
    if matches!(generation.finish, FinishMode::Discard) {
        return true;
    }
    let event_user_input = generation
        .chat
        .messages
        .iter()
        .rev()
        .find(|message| message.is_user)
        .map(|message| message.active_text().to_string())
        .unwrap_or_default();
    crate::agent::spawn_event_agents(
        generation.state.clone(),
        "chat.done",
        crate::agent::EventContext {
            text: text.to_string(),
            user_input: event_user_input,
            chat_id: generation.chat_id.clone(),
            actor_id: generation.character_id.clone(),
        },
    );
    spawn_post_generation(generation);
    true
}

/// 生成后的后台活儿：自动摘要永远尝试，自动抽取记忆按角色策略开。
pub(crate) fn spawn_post_generation(generation: &Generation) {
    let state = generation.state.clone();
    let character_id = generation.character_id.clone();
    let chat_id = generation.chat_id.clone();
    spawn_auto_memory_maintenance(state.clone(), character_id.clone(), chat_id.clone());
    if generation.auto_scene {
        let scene_state = state.clone();
        let scene_character = character_id.clone();
        let scene_chat = chat_id.clone();
        tokio::spawn(async move {
            if let Err(error) = scene::auto_update_state(
                &scene_state,
                scene::ChatTarget::Character(scene_character.clone()),
                &scene_chat,
            )
            .await
            {
                tracing::warn!(
                    error = %error,
                    character = %scene_character,
                    chat = %scene_chat,
                    "生成后自动更新场景状态失败"
                );
            }
        });
    }
    if generation.novel {
        let ledger_state = state.clone();
        let ledger_character = character_id.clone();
        let ledger_chat = chat_id.clone();
        let ledger_actor = generation.card.name.clone();
        tokio::spawn(async move {
            if let Err(error) = novel_ledger::auto_update(
                &ledger_state,
                &ledger_character,
                &ledger_chat,
                &ledger_actor,
            )
            .await
            {
                tracing::warn!(
                    error = %error,
                    character = %ledger_character,
                    chat = %ledger_chat,
                    "生成后更新小说账本失败"
                );
            }
        });
    }
    if !generation.auto_extract {
        return;
    }
    tokio::spawn(async move {
        let result = extract_chat_memory(
            State(state),
            Path((character_id.clone(), chat_id.clone())),
            Json(ExtractMemoryRequest {
                limit: Some(40),
                member_id: None,
                scope_type: Some("chat".into()),
            }),
        )
        .await;
        if let Err(err) = result {
            tracing::warn!(
                error = %err.message,
                character = %character_id,
                chat = %chat_id,
                "生成后自动抽取记忆失败"
            );
        }
    });
}

/// 发一帧 SSE。发送失败说明对端已经走了，调用方按自己的收摊逻辑处理。
pub(crate) async fn send_event(tx: &SseSender, event: StreamEvent) {
    let _ = tx.send(Ok(sse_event(&event))).await;
}

pub(crate) fn sse_event(event: &StreamEvent) -> Event {
    Event::default().data(serde_json::to_string(event).unwrap_or_else(|_| "{}".into()))
}

/// 中文正文里混进来的英文碎片。
///
/// 只挑“中文占主导、且这个拉丁词不在角色卡自带词汇（名字、作者、标签）里”
/// 的情况：英文角色或双语卡不拦，卡里本来就有的专名（如 `Lyra`）也放行。
pub(crate) fn latin_leak_tokens(text: &str, card: &CharacterCard) -> Vec<String> {
    let cjk = text.chars().filter(|ch| is_cjk(*ch)).count();
    if cjk == 0 {
        return Vec::new();
    }
    let allowed = card_latin_words(card);
    let mut leaks = Vec::new();
    let mut word = String::new();
    for ch in text.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_alphabetic() {
            word.push(ch);
            continue;
        }
        if word.len() >= 2 {
            let lowered = word.to_ascii_lowercase();
            if !allowed.contains(&lowered) {
                leaks.push(word.clone());
            }
        }
        word.clear();
    }
    leaks
}

pub(crate) fn is_cjk(ch: char) -> bool {
    matches!(ch as u32, 0x4E00..=0x9FFF | 0x3400..=0x4DBF)
}

/// 角色卡里本来就写着的拉丁词，正文里出现不算混入。
pub(crate) fn card_latin_words(card: &CharacterCard) -> Vec<String> {
    let mut words = Vec::new();
    for field in [&card.name, &card.creator] {
        let mut word = String::new();
        for ch in field.chars().chain(std::iter::once(' ')) {
            if ch.is_ascii_alphabetic() {
                word.push(ch);
                continue;
            }
            if word.len() >= 2 {
                words.push(word.to_ascii_lowercase());
            }
            word.clear();
        }
    }
    for tag in &card.tags {
        let mut word = String::new();
        for ch in tag.chars().chain(std::iter::once(' ')) {
            if ch.is_ascii_alphabetic() {
                word.push(ch);
                continue;
            }
            if word.len() >= 2 {
                words.push(word.to_ascii_lowercase());
            }
            word.clear();
        }
    }
    for common in [
        "ok", "okay", "npc", "hp", "mp", "ai", "cg", "app", "vpn", "gpt", "wifi", "id", "tv", "pc",
        "url", "api",
    ] {
        words.push(common.to_string());
    }
    words
}
