//! 单聊生成：stream

use super::*;

/// 开流之后的正戏：拉上游流、攒正文、按模式落盘、发 done。
pub(crate) async fn run_generation(
    mut generation: Generation,
    mut request: dimworld_llm::ChatRequest,
    tx: SseSender,
) {
    // 端到端计时：从连上游到落盘完成。早退按失败记，指标才看得出“卡在哪一步”。
    let mut timing = dimworld_agent::metrics::Timing::new("chat.generate");
    // 上游偶尔只吐推理、没有正文。先静默重试一次，并给第二次更大的
    // token 预算；推理模型常把预算全花在 reasoning 上，预算翻倍后通常
    // 能留出正文空间。两次都没有正文才向客户端报错。
    let mut attempt: i32 = 0;
    let mut novel_retry = false;
    let mut leak_retry = false;
    let mut expression_emotion: Option<String> = None;
    let mut reasoning_parts: Vec<String> = Vec::new();
    let mut tool_rounds = 0;
    let mut tool_fallback = false;
    let (reply, text) = loop {
        attempt += 1;
        let mut stream = match tokio::time::timeout(
            UPSTREAM_CONNECT_TIMEOUT,
            generation.engine.model.stream_chat(request.clone()),
        )
        .await
        {
            Ok(Ok(stream)) => stream,
            Ok(Err(err)) => {
                // 部分角色模型/网关不认 tools 参数：自动去掉工具重试一次，
                // 退回到关键词情绪推断，不因表情功能阻塞正文。
                if !request.tools.is_empty() && !tool_fallback {
                    tool_fallback = true;
                    request.tools.clear();
                    attempt = attempt.saturating_sub(1);
                    tracing::warn!(error = %err, "上游拒绝工具请求，去工具重试一次");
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
            Err(_) => {
                send_event(
                    &tx,
                    StreamEvent::Error {
                        message: "上游模型连接超时".into(),
                    },
                )
                .await;
                return;
            }
        };

        let Some(mut reply) = pump(&mut stream, &tx).await else {
            return;
        };
        // 有的模型不走原生工具调用，会把表情工具写成正文标签；先从正文里
        // 清掉，并把标签里的情绪当作工具结果，避免标签漏给用户。
        let (clean_text, pseudo_emotion) =
            super::expression::strip_pseudo_expression_tags(&reply.text);
        if pseudo_emotion.is_some() && expression_emotion.is_none() {
            expression_emotion = pseudo_emotion.map(str::to_string);
        }
        reply.text = clean_text;
        if !reply.tool_calls.is_empty()
            && tool_rounds < 2
            && matches!(
                generation.finish,
                FinishMode::Append | FinishMode::Continue | FinishMode::Swipe { .. }
            )
        {
            tool_rounds += 1;
            super::expression::handle_expression_tool_calls(
                &mut request,
                &reply.tool_calls,
                &mut expression_emotion,
            );
            if reply.text.trim().is_empty() {
                // 模型这一轮只调用了表情工具；把结果塞回历史后继续写正文。
                // 工具往返不占空正文重试次数；这一轮的思考不能跟着丢掉。
                if !reply.reasoning.trim().is_empty() {
                    reasoning_parts.push(std::mem::take(&mut reply.reasoning));
                }
                attempt = attempt.saturating_sub(1);
                continue;
            }
        }
        let text = match generation.finish {
            // 代写玩家发言按既有规则走“用户输入”一路清洗：USER_INPUT 正则 + 名字前缀修剪。
            FinishMode::Discard => finalize_impersonation_text(
                &generation.regex_rules,
                &generation.card,
                &generation.user_name,
                &reply.text,
            ),
            _ => finalize_text(&generation.regex_rules, &generation.card, &reply.text),
        };
        // 上游可能只吐推理或直接空流。空正文不能当成一条 assistant 消息落盘，
        // 否则会话里会留下一个永远无法继续的空回合；明确报错让客户端重试。
        if text.trim().is_empty() {
            if attempt <= 1 {
                let previous = request.max_tokens.unwrap_or(2048);
                request.max_tokens = Some(previous.saturating_mul(2).min(16_384));
                tracing::warn!(
                    attempt,
                    reasoning_chars = reply.reasoning.chars().count(),
                    next_max_tokens = request.max_tokens.unwrap_or_default(),
                    "上游只返回推理或空正文，自动重试一次"
                );
                dimworld_agent::metrics::bump("chat.generate.retry.empty_text");
                if !reply.reasoning.trim().is_empty() {
                    reasoning_parts.push(std::mem::take(&mut reply.reasoning));
                }
                continue;
            }
            let message = if matches!(generation.finish, FinishMode::Discard) {
                if reply.reasoning.trim().is_empty() {
                    "模型没有写出代写内容，请重试"
                } else {
                    "模型只返回了推理、没有代写正文；请重试"
                }
            } else if reply.reasoning.trim().is_empty() {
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
        }
        // 上游偶发把英文 token 塞进中文正文（“卯时Cfg刻”“目光 swiftly 从…”），
        // 落盘后整段沉浸感就毁了。重试一次并明确要求只写中文；再犯就照常
        // 落盘留日志，不把用户卡死在重试里。
        let leaks = latin_leak_tokens(&text, &generation.card);
        if !leaks.is_empty() {
            if !leak_retry {
                leak_retry = true;
                request.messages.push(dimworld_llm::InMessage::new(
                    "system",
                    "上一轮正文混进了英文单词，破坏了中文语境。本轮只写简体中文，专有名词除外。",
                ));
                tracing::warn!(?leaks, attempt, "正文混入英文碎片，重试一次");
                dimworld_agent::metrics::bump("chat.generate.retry.latin_leak");
                if !reply.reasoning.trim().is_empty() {
                    reasoning_parts.push(std::mem::take(&mut reply.reasoning));
                }
                continue;
            }
            tracing::warn!(?leaks, attempt, "重试后仍有英文碎片，按原文落盘");
        }
        // 小说回合被上游从中间截断时，正文看起来仍非空；但缺选项或最后一块
        // 只有半句，直接落盘会变成一页断稿。自动重试一次更完整的输出。
        if generation.novel && !novel_retry {
            let story = novel_turn::parse(&text);
            if !story.is_complete() {
                novel_retry = true;
                let previous = request.max_tokens.unwrap_or(4_096);
                request.max_tokens = Some(previous.saturating_mul(2).min(16_384));
                tracing::warn!(
                    blocks = story.blocks.len(),
                    choices = story.choices.len(),
                    tail = story
                        .blocks
                        .last()
                        .map(|block| block.text.as_str())
                        .unwrap_or(""),
                    next_max_tokens = request.max_tokens.unwrap_or_default(),
                    "小说回合缺选项或结尾截断，自动重试一次"
                );
                dimworld_agent::metrics::bump("chat.generate.retry.novel_incomplete");
                if !reply.reasoning.trim().is_empty() {
                    reasoning_parts.push(std::mem::take(&mut reply.reasoning));
                }
                continue;
            }
        }
        break (reply, text);
    };
    let combined_reasoning = if reasoning_parts.is_empty() {
        reply.reasoning.clone()
    } else if reply.reasoning.trim().is_empty() {
        reasoning_parts.join("\n\n")
    } else {
        let mut joined = reasoning_parts.join("\n\n");
        joined.push_str("\n\n");
        joined.push_str(&reply.reasoning);
        joined
    };
    let mut reasoning = match generation.finish {
        // 代写不落盘，推理只用于日志，不做正则清洗。
        FinishMode::Discard => combined_reasoning,
        _ => finalize_reasoning(
            &generation.regex_rules,
            &generation.card,
            &combined_reasoning,
        ),
    };
    let advance_world_info = matches!(
        &generation.finish,
        FinishMode::Append | FinishMode::Continue
    );
    // 上游 usage 是本轮 prompt 唯一的实测 token 数；拿它校准估算乘子。
    // 走 blocking 池：里面是同步读改写一个 JSON 文件。
    if let Some(usage) = reply.usage.as_ref() {
        let estimated = generation.prompt_tokens;
        let actual = usage.prompt_tokens as usize;
        let engine = generation.engine.clone();
        // 校准失败不该影响这轮生成。
        let _ = tokio::task::spawn_blocking(move || {
            crate::tokenizer::observe(&engine, estimated, actual);
        })
        .await;
    }
    let (prompt_tokens, completion_tokens, cached_tokens) = match reply.usage {
        Some(usage) => (
            usage.prompt_tokens,
            usage.completion_tokens,
            usage.cached_tokens,
        ),
        None => (
            generation.prompt_tokens as u64,
            generation.engine.count_tokens(&text) as u64,
            0,
        ),
    };

    let completed = match commit_reply(
        &mut generation,
        &text,
        &mut reasoning,
        advance_world_info,
        expression_emotion.as_deref(),
    )
    .await
    {
        Ok(completed) => completed,
        Err(err) => {
            send_event(&tx, StreamEvent::Error { message: err }).await;
            return;
        }
    };
    let settled = settle(
        &mut generation,
        &text,
        reasoning,
        completed,
        advance_world_info,
        prompt_tokens,
        completion_tokens,
        cached_tokens,
        &tx,
    )
    .await;
    // 本地插件钩子：只在真正落盘成功后发，失败不阻塞、不回滚。
    // 代写不落盘，也就不发 message_created。
    if settled && !matches!(generation.finish, FinishMode::Discard) {
        timing.ok();
        crate::hooks::emit(
            "message_created",
            serde_json::json!({
                "character": generation.character_id,
                "chat": generation.chat_id,
                "text": text,
                "activated_world_info": generation.activated_world_info,
            }),
        );
    }
}

/// 流里攒出来的两段文本。推理不写正文，但要和正文一起攒，收尾时分别处理。
#[derive(Default)]
pub(crate) struct Reply {
    pub text: String,
    pub reasoning: String,
    pub usage: Option<dimworld_llm::ChatUsage>,
    pub tool_calls: Vec<dimworld_llm::ChatToolCall>,
}

/// 泵完整个上游流：正文和推理分别累积、分别下发。单聊与群聊共用一条。
///
/// 返回 `None` 表示这一轮已经结束（对端断开、上游报错或生成超时）。
pub(crate) async fn pump(stream: &mut dimworld_llm::ChatStream, tx: &SseSender) -> Option<Reply> {
    let mut reply = Reply::default();
    let deadline = tokio::time::Instant::now() + UPSTREAM_TOTAL_TIMEOUT;
    loop {
        let idle = tokio::time::Instant::now() + UPSTREAM_IDLE_TIMEOUT;
        let until = if deadline < idle { deadline } else { idle };
        let item = match tokio::time::timeout_at(until, stream.next()).await {
            Ok(Some(item)) => item,
            Ok(None) => break,
            Err(_) => {
                send_event(
                    tx,
                    StreamEvent::Error {
                        message: "上游生成超时".into(),
                    },
                )
                .await;
                return None;
            }
        };
        match item {
            Ok(ChatDelta::Content(text)) => {
                reply.text.push_str(&text);
                if tx
                    .send(Ok(sse_event(&StreamEvent::Delta { text })))
                    .await
                    .is_err()
                {
                    return None;
                }
            }
            Ok(ChatDelta::Reasoning(text)) => {
                reply.reasoning.push_str(&text);
                if tx
                    .send(Ok(sse_event(&StreamEvent::Reasoning { text })))
                    .await
                    .is_err()
                {
                    return None;
                }
            }
            Ok(ChatDelta::ToolCall(call)) => {
                super::expression::merge_tool_call(&mut reply.tool_calls, call);
            }
            Ok(ChatDelta::Usage(usage)) => {
                reply.usage = Some(usage);
            }
            Err(err) => {
                send_event(
                    tx,
                    StreamEvent::Error {
                        message: err.to_string(),
                    },
                )
                .await;
                return None;
            }
        }
    }
    Some(reply)
}
