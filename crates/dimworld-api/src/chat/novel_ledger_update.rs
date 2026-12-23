//! 从对话记录自动增量更新小说账本。

use super::*;

pub(crate) async fn auto_update(
    state: &Arc<ApiState>,
    character_id: &str,
    chat_id: &str,
    actor_name: &str,
) -> Result<(), String> {
    let chat = state
        .engine
        .store
        .load_chat(character_id, chat_id)
        .map_err(|error| error.to_string())?;
    let transcript = transcript(&chat, 12);
    if transcript.trim().is_empty() {
        return Ok(());
    }
    let existing = NovelLedger::load(&chat)
        .and_then(|ledger| serde_json::to_string(&ledger).ok())
        .filter(|text| !text.is_empty())
        .map(|text| format!("已有账本（只用于去重，不要原样输出）：\n{text}\n\n"))
        .unwrap_or_default();
    let system = format!(
        "你是互动小说的连续性账本提取器。只输出 JSON，不要解释，不要 markdown。\n\
         当前角色：{actor_name}\n\
         输出结构：{{\"props\":[{{\"name\":\"\",\"owner\":\"\",\"location\":\"\",\"note\":\"\"}}],\"facts\":[\"\"],\"promises\":[{{\"text\":\"\",\"from\":\"\",\"to\":\"\",\"status\":\"open\"}}],\"private_notes\":[\"\"]}}\n\
         规则：\n\
         1. 只记录对话里明确写出的事实；不确定就留空，不要补设。\n\
         2. props 只记有名字、且发生了持有/交出/收回/放置/移动的道具。owner 填“玩家”“{actor_name}”或明确的人名；位置不确定就留空。已有道具只在归属或位置变化时输出新值覆盖，没变化不要重复。\n\
         3. facts 只记最近这一轮新发生或状态改变的事件，最多 5 条，每条一句话；已有账本里的事实不要重复，补充细节就合并成一句。\n\
         4. promises 只记明确答应或威胁过的条件；已有承诺只在状态变化时输出；status 用 open/done/broken。\n\
         5. private_notes 只记 {actor_name} 没说出口的念头或秘密，最多 4 条；已有念头不要重复，没有就空数组。\n\
         6. 不要把玩家的动作写成 {actor_name} 的动作，不要替玩家做决定。"
    );
    let user =
        format!("{existing}最近对话：\n{transcript}\n\n只输出本轮新增或状态变化的账本增量 JSON。");
    let models = [
        "workbuddy/deepseek-v4.1-flash".to_string(),
        "opencode-zen-free/mimo-v2.6-flash-free".to_string(),
        state.engine.config.model.clone(),
    ];
    let mut text = String::new();
    let mut last_error = String::new();
    for (index, model) in models.iter().enumerate() {
        if index > 0 && *model == models[0] {
            continue;
        }
        let request = ChatRequest {
            model: model.clone(),
            messages: vec![
                InMessage::new("system", system.clone()),
                InMessage::new("user", user.clone()),
            ],
            temperature: 0.1,
            max_tokens: Some(3000),
            reasoning_effort: if index == 0 { None } else { Some("low".into()) },
            ..Default::default()
        };
        let outcome = collect_stream(state.engine.model.clone(), request, EXTRACT_TIMEOUT).await;
        // 账本抽取也是模型调用，按实际使用的模型入账；之前这里把 Usage 丢掉了。
        if let Ok((_, Some(usage))) = &outcome {
            crate::record_generation_usage_tokens_for(
                &state.engine,
                model,
                "novel_ledger",
                actor_name,
                chat_id,
                usage.prompt_tokens,
                usage.completion_tokens,
                usage.cached_tokens,
            )
            .await;
        }
        match outcome {
            Ok((value, _)) if !value.trim().is_empty() => {
                text = value;
                break;
            }
            Ok(_) => last_error = "账本抽取返回空正文".to_string(),
            Err(crate::aux_stream::AuxStreamError::Timeout) => {
                last_error = "账本抽取超时".to_string()
            }
            Err(crate::aux_stream::AuxStreamError::Upstream(message)) => last_error = message,
        }
        tracing::warn!(
            model = model.as_str(),
            error = last_error.as_str(),
            "小说账本抽取模型失败，尝试回退"
        );
    }
    if text.trim().is_empty() {
        return Err(last_error);
    }
    let value = parse_json_object(&text).inspect_err(|_error| {
        tracing::warn!(
            chars = text.chars().count(),
            preview = text.chars().take(200).collect::<String>(),
            "小说账本抽取没有返回 JSON"
        );
    })?;
    let delta: LedgerDelta =
        serde_json::from_value(value).map_err(|_| "账本 JSON 字段不完整".to_string())?;

    let _lease = crate::acquire_generation_lease(
        state,
        "chat",
        character_id,
        chat_id,
        std::time::Duration::from_millis(1500),
    )
    .await;
    if _lease.is_none() {
        return Ok(());
    }
    let mut latest = state
        .engine
        .store
        .load_chat(character_id, chat_id)
        .map_err(|error| error.to_string())?;
    let mut ledger = NovelLedger::load(&latest).unwrap_or_default();
    ledger.merge(delta, latest.messages.len());
    ledger.save(&mut latest);
    state
        .engine
        .store
        .save_chat(character_id, chat_id, &latest)
        .map_err(|error| error.to_string())
}
