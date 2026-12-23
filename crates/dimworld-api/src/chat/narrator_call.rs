//! 旁白模型请求构造与流式收集。

use super::*;

pub(super) fn narrator_request(
    group: &Group,
    scene: &str,
    present: &[String],
    history: &str,
    last_narration: &str,
    ledger: &str,
    focus: &str,
    repetition: Option<&str>,
    perspective: ScenePerspective,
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
    let focus = if focus.trim().is_empty() {
        "没有新的公共动作。只写一处与上一拍不同的环境变化；禁止复述开场或上一拍的布景。"
    } else {
        focus
    };
    let user = format!(
        "[场景] {scene}\n[世界] {world}\n[视角] {}\n[在场] {}\n[场景设定] {scenario}\n\n[场景账本｜只能依此写可见变化]\n{ledger}\n\n[最近公开对话]\n{}\n\n[上一拍旁白（只承接变化，禁止复述）]\n{}\n\n[这一拍要写的画面]\n{focus}\n\n[复读预警]\n{}\n\n请按这个视角只写画面，不写角色台词、内心和回应。按镜头卡格式只输出 JSON。",
        perspective.label(),
        if present.is_empty() {
            "无".to_string()
        } else {
            present.join("、")
        },
        if history.is_empty() {
            "（无）".to_string()
        } else {
            history.to_string()
        },
        if last_narration.is_empty() {
            "（无，这是开场）".to_string()
        } else {
            last_narration.to_string()
        },
        repetition.unwrap_or("（无）")
    );
    ChatRequest {
        model: super::ensemble::actor_model(),
        messages: vec![
            InMessage::new(
                "system",
                format!("{}\n\n{NARRATOR_CAMERA_RULE}", narrator_rules(perspective)),
            ),
            InMessage::new("user", user),
        ],
        temperature: 0.85,
        top_p: 0.95,
        max_tokens: Some(NARRATOR_MAX_TOKENS),
        reasoning_effort: Some("none".to_string()),
        ..Default::default()
    }
}

pub(super) async fn collect_narrator(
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
