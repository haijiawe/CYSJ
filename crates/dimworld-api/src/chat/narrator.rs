//! 群场景的独立旁白 Agent。
//!
//! 旁白不是角色，也不是状态导演：它只把当前场景里看得见、听得见的东西写成
//! 一段第三人称画面，不替任何角色说台词、做决定或写内心。前端在场景首次
//! 进入/转场后的第一拍前调用一次；也可以由手动入口单独触发。

use super::*;
use dimworld_llm::{ChatDelta, ChatRequest, ChatUsage, InMessage, ModelPort};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const NARRATOR_MAX_TOKENS: u32 = 3200;
const NARRATOR_RETRY_MAX_TOKENS: u32 = 4096;
const NARRATOR_TEXT_LIMIT: usize = 360;

const NARRATOR_RULES: &str = r#"你是「次元世界」的旁白 Agent，不是角色，也不参与角色对话。
你只负责把当前场景的客观画面写出来：环境、光线、声音、天气、镜头、人物可见的动作，以及动作造成的结果。

硬规则：
1. 第三人称，现在时；不要用“我”“你”指代角色。
2. 不写任何角色的内心、想法、情绪判断、台词或未说出口的反应；不替角色做决定。
3. 不推进剧情，不新增重要设定、人物、线索或反转；只写这一刻看得见、听得见的东西。
4. 如果玩家刚做了一个动作，只写这个动作造成的可见结果，不写角色如何回应。
5. 80~140 个汉字，一到两段；不要标题、不要列表、不要 markdown、不要解释。
6. 只输出 JSON：{"text":"..."}。"#;

#[derive(Debug, Deserialize, Default)]
pub(crate) struct NarratorRequest {
    /// 玩家刚做的动作或想聚焦的画面；为空时按“场景刚开场/刚转场”处理。
    #[serde(default)]
    focus: Option<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct NarratorResponse {
    ok: bool,
    text: String,
    message_count: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct NarratorOutcome {
    pub text: String,
    pub message_count: usize,
}

pub(crate) async fn generate_scene_narrator(
    State(state): State<Arc<ApiState>>,
    Path((group_id, chat_id)): Path<(String, String)>,
    Json(body): Json<NarratorRequest>,
) -> Result<Json<NarratorResponse>, ApiError> {
    require_extension(&state, "groups")?;
    enforce_token_quota(&state).await?;
    // 和 /scene、/generate 共用同一把群会话锁，避免旁白与演员同时改聊天文件。
    let lease_group = group_id.clone();
    let lease_chat = chat_id.clone();
    let _generation_lease = state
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
    let outcome = generate_scene_narrator_locked(
        &state,
        &group_id,
        &chat_id,
        body.focus.as_deref().unwrap_or_default(),
    )
    .await?;
    Ok(Json(NarratorResponse {
        ok: true,
        text: outcome.text,
        message_count: outcome.message_count,
    }))
}

/// 生成并落盘一条旁白。调用方必须已经持有这个群会话的生成锁；
/// `/narrate` 自己加锁，`/scene` 在开场第一拍里复用它。
pub(crate) async fn generate_scene_narrator_locked(
    state: &Arc<ApiState>,
    group_id: &str,
    chat_id: &str,
    focus: &str,
) -> Result<NarratorOutcome, ApiError> {
    let group = state
        .engine
        .store
        .load_group(group_id)
        .map_err(ApiError::from_store)?;
    let mut chat = state
        .engine
        .store
        .load_group_chat(group_id, chat_id)
        .map_err(ApiError::from_store)?;

    let scene = group
        .scene_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(group.name.trim())
        .to_string();
    let focus = focus.trim().to_string();
    let present = present_names(state, &group);
    let history = narrator_history(&chat);
    let request = narrator_request(&group, &scene, &present, &history, &focus);
    let (mut raw, reasoning, mut usage) =
        collect_narrator(state.engine.model.clone(), request.clone()).await?;
    // 推理模型偶尔只吐 reasoning、正文为空，或 JSON 被 reasoning 挤到截断；
    // 和演员一样给一次更大的预算重试。
    if raw.trim().is_empty()
        || (raw.contains("\"text\"") && narrator_payload(&raw).is_none())
    {
        tracing::warn!(
            reasoning_chars = reasoning.chars().count(),
            raw_chars = raw.chars().count(),
            "旁白首次输出不可用，按更大预算重试"
        );
        let mut retry = request;
        retry.max_tokens = Some(NARRATOR_RETRY_MAX_TOKENS);
        let (retry_raw, _, retry_usage) =
            collect_narrator(state.engine.model.clone(), retry).await?;
        raw = retry_raw;
        if retry_usage.is_some() {
            usage = retry_usage;
        }
    }
    let text = parse_narrator_text(&raw);
    if text.is_empty() || text.trim_start().starts_with("{\"") {
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "旁白没有返回可用正文",
        ));
    }

    let mut message = ChatMessage::assistant("旁白", &text);
    message.extra = json!({
        "narrator": true,
        "scene": scene,
    });
    dimworld_core::story_time::stamp_next(&chat.messages, &mut message);
    chat.messages.push(message);
    state
        .engine
        .store
        .save_group_chat(group_id, chat_id, &chat)
        .map_err(ApiError::from_store)?;
    if let Some(usage) = usage {
        crate::record_generation_usage_tokens(
            &state.engine,
            "group_narrator",
            "旁白",
            chat_id,
            usage.prompt_tokens,
            usage.completion_tokens,
            usage.cached_tokens,
        )
        .await;
    }

    Ok(NarratorOutcome {
        text,
        message_count: chat.messages.len(),
    })
}

fn narrator_request(
    group: &Group,
    scene: &str,
    present: &[String],
    history: &str,
    focus: &str,
) -> ChatRequest {
    let world = group
        .world_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("未指定");
    let scenario = group
        .scenario
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("未提供额外场景设定");
    let focus = if focus.is_empty() {
        "场景刚开场或刚转场。先铺开这一刻的环境、光线、声音和人物所在的位置，让玩家进入画面。"
    } else {
        focus
    };
    let user = format!(
        "[场景] {scene}\n[世界] {world}\n[在场] {}\n[场景设定] {scenario}\n\n[最近公开对话]\n{}\n\n[这一拍要写的画面]\n{focus}\n\n请只写环境与可见动作，不写角色台词、内心和回应。只输出 JSON。",
        if present.is_empty() {
            "无".to_string()
        } else {
            present.join("、")
        },
        if history.is_empty() {
            "（无）".to_string()
        } else {
            history.to_string()
        }
    );
    ChatRequest {
        model: super::ensemble::actor_model(),
        messages: vec![
            InMessage::new("system", NARRATOR_RULES),
            InMessage::new("user", user),
        ],
        temperature: 0.85,
        top_p: 0.95,
        max_tokens: Some(NARRATOR_MAX_TOKENS),
        reasoning_effort: Some("none".to_string()),
        ..Default::default()
    }
}

async fn collect_narrator(
    model: Arc<dyn ModelPort>,
    request: ChatRequest,
) -> Result<(String, String, Option<ChatUsage>), ApiError> {
    let mut stream = model
        .stream_chat(request)
        .await
        .map_err(|err| ApiError::new(StatusCode::BAD_GATEWAY, err.to_string()))?;
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut usage = None;
    while let Some(item) = stream.next().await {
        match item {
            Ok(ChatDelta::Content(text)) => content.push_str(&text),
            Ok(ChatDelta::Reasoning(text)) => reasoning.push_str(&text),
            Ok(ChatDelta::Usage(value)) => usage = Some(value),
            Ok(ChatDelta::ToolCall(_)) => {}
            Err(err) => return Err(ApiError::new(StatusCode::BAD_GATEWAY, err.to_string())),
        }
    }
    Ok((content, reasoning, usage))
}

fn present_names(state: &ApiState, group: &Group) -> Vec<String> {
    let mut names = Vec::new();
    for id in &group.members {
        if group.disabled_members.iter().any(|disabled| disabled == id) {
            continue;
        }
        let name = state
            .engine
            .store
            .load_actor(id)
            .ok()
            .map(|actor| actor.display_name.trim().to_string())
            .filter(|value| !value.is_empty())
            .or_else(|| {
                state
                    .engine
                    .store
                    .load_character(id)
                    .ok()
                    .map(|card| card.name.trim().to_string())
                    .filter(|value| !value.is_empty())
            });
        if let Some(name) = name
            && !names.iter().any(|existing| existing == &name)
        {
            names.push(name);
        }
    }
    names
}

fn narrator_history(chat: &ChatFile) -> String {
    let mut lines = Vec::new();
    for message in chat.messages.iter().rev().take(24).rev() {
        if message.is_hidden() {
            continue;
        }
        // 旁白只写公共画面；悄悄话和私密消息不能进入旁白上下文。
        if message
            .extra
            .get("visibility")
            .and_then(Value::as_str)
            .is_some_and(|value| value != "public")
        {
            continue;
        }
        let text = message.mes.trim().replace(['\r', '\n'], " ");
        if text.is_empty() {
            continue;
        }
        let text: String = text.chars().take(180).collect();
        let name = if message.is_user {
            "玩家"
        } else if message.extra.get("narrator").and_then(Value::as_bool) == Some(true) {
            "旁白"
        } else if message.name.trim().is_empty() {
            "角色"
        } else {
            message.name.trim()
        };
        lines.push(format!("{name}：{text}"));
    }
    lines.join("\n")
}

fn narrator_payload(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let unfenced = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|rest| rest.trim_start())
        .map(|rest| rest.strip_suffix("```").unwrap_or(rest).trim())
        .unwrap_or(trimmed);
    serde_json::from_str::<Value>(unfenced)
        .ok()
        .or_else(|| {
            let start = unfenced.find('{')?;
            let end = unfenced.rfind('}')?;
            (end > start)
                .then(|| serde_json::from_str::<Value>(&unfenced[start..=end]).ok())
                .flatten()
        })
        .and_then(|value| {
            value
                .get("text")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
}

fn parse_narrator_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let candidate = narrator_payload(trimmed).unwrap_or_else(|| {
        let unfenced = trimmed
            .strip_prefix("```json")
            .or_else(|| trimmed.strip_prefix("```"))
            .map(|rest| rest.trim_start())
            .map(|rest| rest.strip_suffix("```").unwrap_or(rest).trim())
            .unwrap_or(trimmed);
        unfenced.to_string()
    });
    let cleaned = candidate
        .trim()
        .trim_matches('"')
        .trim_start_matches("旁白：")
        .trim_start_matches("旁白:")
        .trim()
        .to_string();
    cleaned.chars().take(NARRATOR_TEXT_LIMIT).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fenced_narrator_json() {
        assert_eq!(
            parse_narrator_text("```json\n{\"text\":\"山门外的雾漫过石阶。\"}\n```"),
            "山门外的雾漫过石阶。"
        );
    }

    #[test]
    fn falls_back_to_plain_text() {
        assert_eq!(parse_narrator_text("夜雨敲在铜铃上。"), "夜雨敲在铜铃上。");
    }

    #[test]
    fn ignores_private_history() {
        let mut chat = ChatFile::default();
        let mut private = ChatMessage::assistant("沈照微", "只对陆无咎说");
        private.set_visibility(true, &["xiuxian_lu".to_string()]);
        chat.messages.push(private);
        chat.messages
            .push(ChatMessage::assistant("陆无咎", "山风到了。"));
        let history = narrator_history(&chat);
        assert!(!history.contains("只对陆无咎说"));
        assert!(history.contains("山风到了。"));
    }
}
