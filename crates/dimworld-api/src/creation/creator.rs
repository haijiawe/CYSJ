//! 驻团设定师：把一句 brief 变成结构化草稿。
//!
//! 这条管线与演出严格分开：不读聊天历史（只收调用方显式给的场景与在场角色），
//! 不写任何文件，也不进记忆检索。采用与否由前端拿草稿走现有 CRUD 决定。

use super::*;
use dimworld_llm::{ChatRequest, ChatUsage, InMessage};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::time::Duration;

#[path = "creator_prompt.rs"]
mod prompt;
use prompt::*;

/// 设定师一次生成的上限；自修轮沿用同一个预算。
const CREATOR_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Deserialize)]
#[serde(default)]
pub(crate) struct CreatorDraftRequest {
    pub(crate) kind: String,
    pub(crate) brief: String,
    /// 小说导入专用：用户上传或粘贴的原文。只有 kind=novel 时读取。
    pub(crate) novel: String,
    /// 小说导入专用：书名覆盖。为空时由模型从正文提取。
    pub(crate) title: String,
    pub(crate) context: CreatorContext,
    pub(crate) constraints: CreatorConstraints,
    /// 「改一改」带上的上一版；没提到的字段保持不变。
    pub(crate) previous: Option<Value>,
    /// 工作区角色 id。`creator` 时使用设置里保存的模型和思路强度。
    pub(crate) role: Option<String>,
}

impl Default for CreatorDraftRequest {
    fn default() -> Self {
        Self {
            kind: "character".into(),
            brief: String::new(),
            novel: String::new(),
            title: String::new(),
            context: CreatorContext::default(),
            constraints: CreatorConstraints::default(),
            previous: None,
            role: None,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct CreatorContext {
    pub(crate) scene: String,
    pub(crate) cast: Vec<String>,
    /// 前端截好的最近几条原文，最多 3 条；服务端不再回头读盘。
    pub(crate) recent: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(default)]
pub(crate) struct CreatorConstraints {
    pub(crate) language: String,
    pub(crate) max_words: usize,
}

impl Default for CreatorConstraints {
    fn default() -> Self {
        Self {
            language: "zh".into(),
            max_words: 220,
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct CreatorDraftResponse {
    pub(crate) kind: String,
    /// 结构化草稿；模型没吐出合法 JSON 时为 `null`，原文放 `raw`。
    pub(crate) draft: Option<Value>,
    pub(crate) notes: String,
    /// 服务端按“世界 / 角色 / 场景”三块先跑一遍检查；空表示三项齐全。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) issues: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) raw: Option<String>,
}

pub(crate) async fn draft(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<CreatorDraftRequest>,
) -> Result<Json<CreatorDraftResponse>, ApiError> {
    // 小说导入是长文管线：分块阅读、合并成故事圣经，不套用单句 brief 的提示。
    if body.kind.trim() == "novel" || !body.novel.trim().is_empty() {
        return super::novel::draft(state, body).await;
    }
    let brief = body.brief.trim();
    if brief.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "先写一句你想要什么"));
    }
    let role_profile =
        crate::agent::resolve_agent_role_profile(state.as_ref(), body.role.as_deref())?;
    let kind = match body.kind.trim() {
        "" | "character" => "character",
        "world" => "world",
        "plot" => "plot",
        "ensemble" | "cast" => "ensemble",
        other => {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("不认识的草稿类型：{other}"),
            ));
        }
    };
    enforce_token_quota(&state).await?;
    let ensemble = kind == "ensemble";
    let max_tokens = if ensemble { 8_000 } else { 1_200 };
    let mut messages = vec![
        InMessage::new("system", system_prompt(kind, &body.constraints)),
        InMessage::new(
            "user",
            user_prompt(brief, &body.context, body.previous.as_ref()),
        ),
    ];
    let mut text = String::new();
    let mut parsed = None;
    let mut issues = Vec::new();
    let mut repaired = false;

    // 第一次正常生成；结构不完整或成团三块有缺口时，带问题清单再修一次。
    // 每次尝试单独预扣、单独结算：自修轮的 prompt 比首轮长，不能沿用首轮额度。
    for attempt in 0..2 {
        let temperature = if attempt == 0 { 0.7 } else { 0.3 };
        let estimated = estimate_prompt_tokens(&state, &messages).saturating_add(max_tokens as u64);
        let quota = match reserve_token_quota_for(&state, estimated).await {
            Ok(quota) => quota,
            // 首轮就超额要明确报 429；自修轮失败则保留首轮草稿，不把可用结果一起丢掉。
            Err(_) if attempt > 0 => break,
            Err(err) => return Err(err),
        };
        match run_model(
            state.as_ref(),
            messages.clone(),
            max_tokens,
            temperature,
            &role_profile,
        )
        .await
        {
            Ok((output, usage)) => {
                record_creator_usage(&state, &messages, &output, usage).await;
                quota.settle().await;
                text = output;
            }
            Err(err) if attempt == 0 => return Err(err),
            // 自修这一轮失败时，保留上一版草稿/原文，不把第一次的可用内容也丢掉。
            Err(_) => break,
        }
        parsed = parse_draft(&text);
        issues = if ensemble {
            parsed.as_ref().map(ensemble_issues).unwrap_or_default()
        } else {
            Vec::new()
        };
        let needs_repair = parsed.is_none() || (ensemble && !issues.is_empty());
        if !needs_repair || attempt == 1 {
            break;
        }
        repaired = true;
        messages = repair_messages(kind, &body.constraints, &text, &issues);
    }

    let structured = parsed.is_some();
    let notes = if structured {
        match kind {
            "world" => "写了一版世界书条目，确认后再落盘。".to_string(),
            "plot" => "排了三个节拍，可以挑一段插进本场。".to_string(),
            "ensemble" if repaired && issues.is_empty() => {
                "自修了一次，世界、角色和第一幕已补齐。".to_string()
            }
            "ensemble" if !issues.is_empty() => {
                format!("自修了一次，还有 {} 处没落稳，先改一版。", issues.len())
            }
            "ensemble" => "搭了一组班底：世界、角色和第一幕，确认后再落盘。".to_string(),
            _ => "写了一版角色草稿，确认后再建卡。".to_string(),
        }
    } else if repaired {
        "自修了一次仍没能结构化，原文放在下面，可以手动改。".to_string()
    } else {
        "这版没能结构化，原文放在下面，可以手动改。".to_string()
    };

    Ok(Json(CreatorDraftResponse {
        kind: kind.to_string(),
        draft: parsed,
        notes,
        issues,
        raw: (!structured).then_some(text),
    }))
}

pub(crate) fn estimate_prompt_tokens(state: &ApiState, messages: &[InMessage]) -> u64 {
    messages
        .iter()
        .map(|message| state.engine.count_tokens(&message.content) as u64 + 4)
        .sum()
}

async fn record_creator_usage(
    state: &ApiState,
    messages: &[InMessage],
    output: &str,
    usage: Option<ChatUsage>,
) {
    record_aux_usage(state, "设定师", messages, output, usage).await;
}

/// 把一次辅助模型调用的 token 记到用量表；小说导入与设定师共用同一条用量桶。
pub(crate) async fn record_aux_usage(
    state: &ApiState,
    label: &str,
    messages: &[InMessage],
    output: &str,
    usage: Option<ChatUsage>,
) {
    let prompt = usage
        .map(|usage| usage.prompt_tokens)
        .unwrap_or_else(|| estimate_prompt_tokens(state, messages));
    let completion = usage
        .map(|usage| usage.completion_tokens)
        .unwrap_or_else(|| state.engine.count_tokens(output) as u64);
    let cached = usage.map(|usage| usage.cached_tokens).unwrap_or(0);
    record_generation_usage_tokens(
        &state.engine,
        "creator",
        label,
        "",
        prompt,
        completion,
        cached,
    )
    .await;
}

async fn run_model(
    state: &ApiState,
    messages: Vec<InMessage>,
    max_tokens: u32,
    temperature: f32,
    profile: &crate::agent::AgentRoleProfile,
) -> Result<(String, Option<ChatUsage>), ApiError> {
    run_model_with(
        state,
        messages,
        max_tokens,
        temperature,
        CREATOR_TIMEOUT,
        "设定师",
        Some(profile),
    )
    .await
}

/// 设定师、小说导入共用的完整响应收集；超时和上游错误都带调用方标签。
pub(crate) async fn run_model_with(
    state: &ApiState,
    messages: Vec<InMessage>,
    max_tokens: u32,
    temperature: f32,
    timeout: Duration,
    label: &str,
    profile: Option<&crate::agent::AgentRoleProfile>,
) -> Result<(String, Option<ChatUsage>), ApiError> {
    let request = ChatRequest {
        model: profile
            .and_then(|profile| profile.model.clone())
            .unwrap_or_else(|| state.engine.config.model.clone()),
        messages,
        temperature,
        // 成团要同时装下世界书、三张角色卡和第一幕；4k 在真实中模上会把
        // 最后的 opening 截断，JSON 因此永远闭不上。8k 留出足够余量。
        max_tokens: Some(max_tokens),
        reasoning_effort: profile.and_then(|profile| profile.reasoning_effort.clone()),
        ..Default::default()
    };
    match super::aux_stream::collect_stream(state.engine.model.clone(), request, timeout).await {
        Ok(result) => Ok(result),
        Err(super::aux_stream::AuxStreamError::Timeout) => Err(ApiError::new(
            StatusCode::GATEWAY_TIMEOUT,
            format!("{label}响应超时"),
        )),
        Err(super::aux_stream::AuxStreamError::Upstream(message)) => Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            format!("{label}上游失败：{message}"),
        )),
    }
}

/// 自修轮的提示：只把上一版的断点/检查问题带回去，要求完整 JSON。
fn repair_messages(
    kind: &str,
    limits: &CreatorConstraints,
    previous: &str,
    issues: &[String],
) -> Vec<InMessage> {
    let system = format!(
        "{}\n这是自修轮：只修上一版草稿的问题，保留已经成立的设计，不扩写新方向。",
        system_prompt(kind, limits)
    );
    let mut user = String::new();
    if issues.is_empty() {
        user.push_str("上一版不是完整 JSON，可能在中途被截断。保留已有内容，补齐缺少的部分");
        if kind == "ensemble" {
            user.push_str("；至少要有世界观、恰好 3 个角色和第一幕");
        }
        user.push_str("。\n");
    } else {
        user.push_str("上一版按世界 / 角色 / 场景检查出这些问题：\n");
        for issue in issues {
            user.push_str("- ");
            user.push_str(issue);
            user.push('\n');
        }
        user.push_str("只修这些点，其他字段原样保留。\n");
    }
    user.push_str("\n上一版原文：\n");
    user.push_str(previous);
    user.push_str("\n\n输出：单个完整 JSON，不要 markdown，不要解释。");
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

/// 模型偶尔会裹一层 ```json。剥掉围栏再取第一个 `{` 到最后一个 `}`，
/// 仍解析不了就返回 `None`，让前端把原文交给人改。
pub(crate) fn parse_draft(text: &str) -> Option<Value> {
    let mut body = text.trim();
    if let Some(rest) = body.strip_prefix("```") {
        let rest = rest.strip_prefix("json").unwrap_or(rest);
        body = rest.trim_start();
        if let Some(end) = body.rfind("```") {
            body = &body[..end];
        }
    }
    let start = body.find('{')?;
    let end = body.rfind('}')?;
    if end <= start {
        return None;
    }
    serde_json::from_str(&body[start..=end]).ok()
}

#[cfg(test)]
#[path = "creator_tests.rs"]
mod tests;
