//! `director/model`：从 `chat/director.rs` 切出来的子模块。

use super::*;
use dimworld_llm::{ChatRequest, InMessage};

#[allow(clippy::too_many_arguments)]
pub(crate) async fn ask_model(
    api: &ApiState,
    messages: Vec<InMessage>,
    max_tokens: u32,
    timeout: std::time::Duration,
) -> Result<(String, Option<dimworld_llm::ChatUsage>), String> {
    // 导演是推进场景的后台调用：模型设置里有独立「导演」工作区时优先使用，
    // 没单独配置时保持旧行为（沿用本场演员低延迟模型与不推理档位）。
    let profile =
        crate::agent::resolve_agent_role_profile(api, Some("director")).unwrap_or_default();
    let model = profile
        .model
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(crate::ensemble::actor_model);
    let reasoning_effort = Some(
        profile
            .reasoning_effort
            .clone()
            .unwrap_or_else(|| "none".to_string()),
    );
    let request = ChatRequest {
        model,
        messages,
        temperature: 0.65,
        top_p: 0.95,
        max_tokens: Some(max_tokens),
        frequency_penalty: 0.0,
        presence_penalty: 0.0,
        top_k: None,
        min_p: 0.0,
        repetition_penalty: 1.0,
        dynatemp_range: 0.0,
        dynatemp_exponent: 1.0,
        logit_bias: Default::default(),
        reasoning_effort,
        stop: vec![],
        tools: vec![],
    };
    let model = Arc::clone(&api.engine.model);
    let result = tokio::time::timeout(timeout, async move {
        let mut stream = model
            .stream_chat(request)
            .await
            .map_err(|err| err.to_string())?;
        let mut out = String::new();
        let mut reasoning = String::new();
        let mut usage = None;
        while let Some(item) = stream.next().await {
            match item {
                Ok(ChatDelta::Content(text)) => out.push_str(&text),
                Ok(ChatDelta::Reasoning(text)) => reasoning.push_str(&text),
                Ok(ChatDelta::Usage(value)) => usage = Some(value),
                Ok(ChatDelta::ToolCall(_)) => {}
                Err(err) => return Err(err.to_string()),
            }
        }
        // 有的本地推理模型把整段判断都放进 reasoning，正文为空。导演只需要
        // 一个 JSON，正文为空时把 reasoning 交给上层解析，能救回一部分回合。
        if out.trim().is_empty() {
            out = reasoning;
        }
        Ok((out, usage))
    })
    .await;
    match result {
        Ok(result) => result,
        Err(_) => Err(format!("导演请求超时（{}s）", timeout.as_secs())),
    }
}

/// 群聊一拍结束后在后台跑导演，并把结果合并回最新会话。
///
/// 导演读的是拍前快照；合并时重新抢会话租约、重读会话、核对用户轮次，
/// 只把导演状态和下一拍舞台注写回去，避免覆盖演员刚落盘的台词。
/// 从 `ensemble.rs` 主闭包抽出来，保持“调度 → 等结果 → 抢锁 → 合并”独立成段。
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_post_merge(
    state: Arc<ApiState>,
    group: Group,
    group_id: String,
    chat_id: String,
    user_input: String,
    turn_index: usize,
    present_names: Vec<String>,
    mut director_chat: ChatFile,
) {
    if !state.director_enabled {
        return;
    }
    tokio::spawn(async move {
        let director_turn = turn_index as u32;
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(45),
            run(
                &state,
                &group,
                &mut director_chat,
                &chat_id,
                &user_input,
                director_turn,
            ),
        )
        .await;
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
            match state
                .engine
                .store
                .try_lock_generation("group", &group_id, &chat_id)
            {
                Ok(Some(value)) => {
                    lease = Some(value);
                    break;
                }
                Ok(None) => {
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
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
        let mut latest = match state.engine.store.load_group_chat(&group_id, &chat_id) {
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
        if latest_turn != turn_index {
            tracing::debug!(
                expected = turn_index,
                actual = latest_turn,
                "自由接话：导演结果已过期，丢弃"
            );
            return;
        }
        // 导演跑在拍前快照上；只把它的世界状态和下一拍舞台注
        // 合并回来，演员刚写进去的台词不会被旧快照覆盖。
        copy_state_from(&mut latest, &director_chat);
        // 导演没覆盖到的离场角色，按回合结算他们上一拍写下的
        // “下一步”。世界不能只停留在一条静态计划上。
        advance_offscreen(&mut latest, &present_names, turn_index as u32);
        set_pending_note(&mut latest, turn.note);
        if let Err(err) = state
            .engine
            .store
            .save_group_chat(&group_id, &chat_id, &latest)
        {
            tracing::warn!(error = %err, "自由接话：导演状态落盘失败");
        }
    });
}

pub(crate) fn parse_json(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if let Ok(value) = serde_json::from_str(trimmed) {
        return Some(value);
    }
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end <= start {
        return None;
    }
    let candidate = &trimmed[start..=end];
    if let Ok(value) = serde_json::from_str(candidate) {
        return Some(value);
    }
    // 模型常在 reason 字符串里直接换行，严格 JSON 会拒绝；只修字符串内的
    // 裸控制字符，不碰结构，避免把合法转义改坏。
    serde_json::from_str(&escape_raw_json_controls(candidate)).ok()
}

pub(crate) fn escape_raw_json_controls(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_string = false;
    let mut escaped = false;
    for ch in input.chars() {
        if in_string {
            if escaped {
                out.push(ch);
                escaped = false;
            } else {
                match ch {
                    '\\' => {
                        out.push(ch);
                        escaped = true;
                    }
                    '"' => {
                        out.push(ch);
                        in_string = false;
                    }
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
                    _ => out.push(ch),
                }
            }
        } else {
            out.push(ch);
            if ch == '"' {
                in_string = true;
            }
        }
    }
    out
}

pub(crate) fn load_state(chat: &ChatFile) -> DirectorState {
    chat.header
        .pointer(&format!("/chat_metadata/{DIRECTOR_STATE_KEY}"))
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default()
}

pub(crate) fn chat_metadata(chat: &mut ChatFile) -> &mut serde_json::Map<String, Value> {
    if !chat.header.is_object() {
        chat.header = json!({ "chat_metadata": {} });
    }
    let header = chat.header.as_object_mut().expect("header 已确保为对象");
    let metadata = header.entry("chat_metadata").or_insert_with(|| json!({}));
    if !metadata.is_object() {
        *metadata = json!({});
    }
    metadata
        .as_object_mut()
        .expect("chat_metadata 已确保为对象")
}

pub(crate) fn save_state(chat: &mut ChatFile, state: &DirectorState) {
    chat_metadata(chat).insert(
        DIRECTOR_STATE_KEY.into(),
        serde_json::to_value(state).unwrap_or_else(|_| json!({})),
    );
}
