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
mod tests {
    use super::*;

    #[test]
    fn parses_fenced_json() {
        let value = parse_draft("```json\n{\"name\":\"林砚\"}\n```").unwrap();
        assert_eq!(value["name"], "林砚");
    }

    #[test]
    fn keeps_prose_out_of_the_way() {
        assert!(parse_draft("先说明一下：\n{\"name\":\"林砚\"}\n以上。").is_some());
        assert!(parse_draft("完全没有 JSON").is_none());
    }

    #[test]
    fn prompt_carries_brief_and_context() {
        let context = CreatorContext {
            scene: "打烊后的书店".into(),
            cast: vec!["林砚".into()],
            recent: vec!["雨这么大".into()],
        };
        let text = user_prompt("克制一点", &context, None);
        assert!(text.contains("克制一点"));
        assert!(text.contains("打烊后的书店"));
        assert!(text.contains("林砚"));
    }

    #[test]
    fn ensemble_prompt_requires_a_playable_cast_and_opening() {
        let limits = CreatorConstraints::default();
        let prompt = system_prompt("ensemble", &limits);
        assert!(prompt.contains("只做三件事"));
        assert!(prompt.contains("世界观"));
        assert!(prompt.contains("场景"));
        assert!(prompt.contains("角色恰好 3 个"));
        assert!(prompt.contains("first_mes"));
        assert!(prompt.contains("opening.speaker"));
        assert!(prompt.contains("单人可开演"));
        assert!(prompt.contains("1200"));
    }

    #[test]
    fn ensemble_issues_checks_world_cast_and_scene() {
        let valid = serde_json::json!({
            "world": {
                "book_name": "雪线",
                "entries": [
                    {"keys": ["铜钟"], "content": "当众说谎，铜钟会自己响半声，说谎的人要补写一条真话。"},
                    {"keys": ["三号房"], "content": "三号房每年换一次房牌，住进去的人第二天会少一个。"},
                    {"keys": ["铁炉"], "content": "铁炉只烧桦木，烧带字的木头会把上面的字念给全堂听。"}
                ]
            },
            "characters": [
                {"name": "柳三更", "tagline": "掌柜", "description": "守着账本", "personality": "笑着算账", "scenario": "柜台后擦账本", "first_mes": "住店先写字。"},
                {"name": "贺兰缺", "tagline": "猎户", "description": "抱着木匣", "personality": "话少", "scenario": "进门坐在炉边", "first_mes": "住到雪停。"},
                {"name": "阿箬", "tagline": "找哥哥的姑娘", "description": "兜帽滴水", "personality": "先笑后问", "scenario": "推门看房牌", "first_mes": "三号房住过谁？"}
            ],
            "opening": {
                "speaker": "柳三更",
                "scene": "冬至夜，雪线客栈大堂，三个人先后进门。",
                "text": "门被风撞开，柳三更把账本推到柜台外沿。",
                "beats": ["写下真名", "问房牌", "烧掉带字的木头"]
            }
        });
        assert!(ensemble_issues(&valid).is_empty());

        let weak = serde_json::json!({
            "world": {"book_name": "雪线", "entries": []},
            "characters": [
                {"name": "甲", "tagline": "掌柜", "description": "守着账本", "personality": "笑着算账", "scenario": "", "first_mes": ""}
            ],
            "opening": {"speaker": "乙", "scene": "", "text": "", "beats": []}
        });
        let issues = ensemble_issues(&weak);
        assert!(issues.iter().any(|issue| issue.contains("世界观少于 3 条")));
        assert!(
            issues
                .iter()
                .any(|issue| issue.contains("角色需要恰好 3 个"))
        );
        assert!(issues.iter().any(|issue| issue.contains("缺入场场景")));
        assert!(
            issues
                .iter()
                .any(|issue| issue.contains("第一幕缺时间地点"))
        );
        assert!(
            issues
                .iter()
                .any(|issue| issue.contains("说话人不在角色表里"))
        );
    }

    #[test]
    fn repair_prompt_carries_the_missing_parts() {
        let messages = repair_messages(
            "ensemble",
            &CreatorConstraints::default(),
            r#"{"characters":[{"name":"林砚"}]}"#,
            &["林砚缺入场场景".into(), "第一幕缺时间地点".into()],
        );
        assert!(messages[1].content.contains("林砚缺入场场景"));
        assert!(messages[1].content.contains("第一幕缺时间地点"));
        assert!(messages[1].content.contains("上一版原文"));
        assert!(messages[1].content.contains("单个完整 JSON"));
    }

    #[test]
    fn ensemble_prompt_splits_character_fields() {
        let prompt = system_prompt("ensemble", &CreatorConstraints::default());
        assert!(prompt.contains("字段分工"));
        assert!(prompt.contains("personality 只写短行为倾向"));
        assert!(prompt.contains("不复述 description"));
        let single = system_prompt("character", &CreatorConstraints::default());
        assert!(single.contains("字段分工"));
        assert!(single.contains("personality 只写短行为倾向"));
    }

    #[test]
    fn ensemble_issues_rejects_personality_that_repeats_description() {
        let description = "柳三更在北境开了十七年客栈，左眉有一道旧疤，右手总按着账本，见到熟客会先让半步，遇到生人先看鞋。";
        let draft = serde_json::json!({
            "world": {"book_name": "雪线", "entries": [
                {"keys": ["铜钟"], "content": "当众说谎，铜钟会自己响半声，说谎的人要补写一条真话。"},
                {"keys": ["三号房"], "content": "三号房每年换一次房牌，住进去的人第二天会少一个。"},
                {"keys": ["铁炉"], "content": "铁炉只烧桦木，烧带字的木头会把上面的字念给全堂听。"}
            ]},
            "characters": [
                {"name": "柳三更", "tagline": "掌柜", "description": description, "personality": description, "scenario": "柜台后擦账本", "first_mes": "住店先写字。"},
                {"name": "贺兰缺", "tagline": "猎户", "description": "抱着木匣", "personality": "话少", "scenario": "进门坐在炉边", "first_mes": "住到雪停。"},
                {"name": "阿箬", "tagline": "找哥哥的姑娘", "description": "兜帽滴水", "personality": "先笑后问", "scenario": "推门看房牌", "first_mes": "三号房住过谁？"}
            ],
            "opening": {"speaker": "柳三更", "scene": "冬至夜，雪线客栈大堂。", "text": "门被风撞开。", "beats": ["写下真名"]}
        });
        let issues = ensemble_issues(&draft);
        assert!(
            issues
                .iter()
                .any(|issue| issue.contains("性格直接复述了描述")
                    || issue.contains("性格与描述大面积重复"))
        );
    }

    #[test]
    fn parses_ensemble_shape() {
        let value = parse_draft(
            r#"{"world":{"book_name":"雪灯"},"characters":[{"name":"林砚"},{"name":"阿栖"},{"name":"白鹭"}],"opening":{"speaker":"林砚","text":"雪落下来。"}}"#,
        )
        .unwrap();
        assert_eq!(value["characters"].as_array().unwrap().len(), 3);
        assert_eq!(value["opening"]["speaker"], "林砚");
    }
}
