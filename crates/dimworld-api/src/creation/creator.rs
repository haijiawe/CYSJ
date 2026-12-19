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

fn system_prompt(kind: &str, limits: &CreatorConstraints) -> String {
    let language = if limits.language.is_empty() {
        "中文"
    } else {
        &limits.language
    };
    let max_words = if limits.max_words == 0 {
        220
    } else {
        limits.max_words
    };
    let max_words = if kind == "ensemble" {
        max_words.max(1_200)
    } else {
        max_words
    };
    let shape = match kind {
        "world" => {
            r#"{"book_name":"世界书名","genre":"题材（自由文本，如 修仙/现代/末世/自创题材）","summary":"世界一句话简介","era":"时代与舞台","tone":"基调与氛围","tags":["标签"],"custom_fields":[{"key":"本世界特有属性名","value":"内容","note":"可选说明"}],"entries":[{"keys":["触发词"],"content":"条目正文","comment":"一句话备注","summary":"短摘要","kind":"item|faction|nation|location|event|rule|race|profession|relation|other","tags":["标签"],"custom_fields":[{"key":"分类基础字段名","value":"内容","note":"可选说明"}],"position":0,"depth":4}]}"#
        }
        "plot" => {
            r#"{"summary":"本场一句话","scene":"时间、地点、谁在场","beats":[{"kind":"action|dialogue|narration","text":"节拍正文","branch":"可选分支方向"}]}"#
        }
        "ensemble" => {
            r#"{"world":{"book_name":"世界书名","genre":"题材（自由文本，如 修仙/现代/末世/自创题材）","summary":"世界一句话简介","era":"时代与舞台","tone":"基调与氛围","tags":["标签"],"custom_fields":[{"key":"本世界特有属性名","value":"内容","note":"可选说明"}],"entries":[{"keys":["触发词"],"content":"条目正文","comment":"一句话备注","summary":"短摘要","kind":"item|faction|nation|location|event|rule|race|profession|relation|other","tags":["标签"],"custom_fields":[{"key":"分类基础字段名","value":"内容","note":"可选说明"}],"position":0,"depth":4}]},"characters":[{"name":"名字","tagline":"一句话","description":"身份、来历、当前处境","personality":"性格与说话方式","scenario":"初次见面的场景","first_mes":"这个角色的开场白","mes_example":"{{user}}: …\n{{char}}: …","tags":["标签"],"avatar_prompt":"头像提示词","profile":{"gender":"性别/称谓","age":"年龄","species":"种族","occupation":"职业/身份","appearance":"外貌","values":"价值观/底线","goals":"目标/动机","fears":"恐惧/软肋","secrets":"秘密","custom_fields":[{"key":"角色特有字段名","value":"内容","note":"可选说明"}]}}],"opening":{"speaker":"角色名","summary":"第一幕一句话","scene":"时间、地点、谁在场、气氛","text":"可直接开演的第一幕旁白","beats":["节拍一","节拍二","节拍三"]}}"#
        }
        _ => {
            r#"{"name":"名字","tagline":"一句话","description":"身份、来历、当前处境","personality":"性格与说话方式","scenario":"初次见面的场景","first_mes":"开场白","mes_example":"{{user}}: …\n{{char}}: …","tags":["标签"],"avatar_prompt":"头像提示词","profile":{"gender":"性别/称谓","age":"年龄","species":"种族","occupation":"职业/身份","appearance":"外貌","values":"价值观/底线","goals":"目标/动机","fears":"恐惧/软肋","secrets":"秘密","custom_fields":[{"key":"角色特有字段名","value":"内容","note":"可选说明"}]}}"#
        }
    };
    let scope = "你是剧团设定师，只做三件事：世界观（地点、规矩、禁忌、代价）、角色（身份、当下欲望、秘密、说话方式）、场景（时间地点、在场关系、可互动的第一件事和钩子）。你不写小说章节、不写创作方法、不扮演角色、不续写对话、不聊天、不解释，也不生成图片，只输出可直接采用的设定素材。";
    let task = match kind {
        "world" => {
            "当前工作面：世界观。写地点、规矩、禁忌和代价，每条都要能被角色触碰或违反；不要写百科背景。"
        }
        "plot" => {
            "当前工作面：场景。写清本场的时间、地点、在场关系，以及 3 个可直接演的节拍；不要写小说正文。"
        }
        _ => "当前工作面：角色。写身份、当下欲望、秘密和说话方式；不要写形容词堆，也不要写小说。",
    };
    let field_division = if kind == "ensemble" {
        "字段分工（四段不要都写性格）：\n\
         - description 只写客观事实：外貌、身份、来历、能力、关系，≤300 字；不写“性格开朗”这类判断。\n\
         - personality 只写短行为倾向：矛盾、习惯、底线、说话方式，≤120 字；不复述 description，不写经历。\n\
         - scenario 只写当下情境：时间、地点、谁在场、正在发生什么，≤200 字。\n\
         - mes_example 只给语气样本：2–3 段，每段 1–3 轮，用 <START> 分隔。"
    } else if kind == "character" {
        "字段分工：description 只写客观事实（外貌、身份、来历、能力、关系），≤300 字；personality 只写短行为倾向（矛盾、习惯、底线、说话方式），≤120 字，不复述 description；scenario 只写当下情境（时间、地点、谁在场），≤200 字；mes_example 只给语气样本，2–3 段，用 <START> 分隔。"
    } else {
        ""
    };
    if kind == "ensemble" {
        format!(
            "{scope}\n\
             当前工作面：成团——一次给出世界观、三张角色卡和第一幕。\n\
             输出必须是单个 JSON 对象，不要 markdown 代码块，不要注释。\n\
             语言：{language}。总量约 {max_words} 个汉字，宁短勿空；每个字段都要有具体名词、动作或后果。\n\
             字段形状：{shape}\n\
             {field_division}\n\
             规则：\n\
             1. 角色恰好 3 个，身份、欲望、恐惧和秘密各不相同；不要写三个同质化的好人。\n\
             2. 每个角色 description 写身份+当下处境，不要只写外貌；personality 写矛盾+说话习惯，不写经历；scenario 写他如何进入第一幕；first_mes 是具体动作接一句会暴露欲望或秘密的话，≤160 字。\n\
             3. 世界书 3–6 条，每条是一条能被角色触碰、违反或付出代价的规则/地点；keys 用 2–5 个角色会自然说出的具体词；content 约 40–90 字，要有可感知的细节。\n\
             4. opening.speaker 必须是 characters 里的名字；scene 写清时间、地点、谁在场；text 按“单人可开演”来写，约 120–220 字，结尾留一个能遇到其他角色的钩子；beats 写 3 个具体可演的选择，不要概括剧情。\n\
             5. 输出前自检：世界规则是否具体到能被角色触碰、违反或付出代价？三个角色是否各有欲望、秘密和不同说话方式？第一幕是否写清时间地点、谁在场、谁先开口，并留了钩子？三项缺一不可。\n\
             6. 不替用户做决定，不扩写用户没要求的设定；不要输出头像图片，只给 avatar_prompt 文本。\n\
             7. world 里要填通用资料（genre/summary/era/tone/tags）和 1–3 个贴合本题材的 custom_fields（如“灵气等级”“科技水平”“魔法代价”）；非现实题材必须写 custom_fields 说明该题材特有规则，世界书条目按 kind 分类并写 summary 与分类基础字段。\n\
             8. 每个角色的 profile 写清性别/年龄/种族/职业/外貌，以及价值观、目标、恐惧和秘密；与题材相关的额外信息放进 profile.custom_fields。"
        )
    } else {
        format!(
            "{scope}\n\
             {task}\n\
             输出必须是单个 JSON 对象，不要 markdown 代码块，不要注释。\n\
             语言：{language}。每个字段克制，总量不超过 {max_words} 字。\n\
             字段形状：{shape}\n\
             {field_division}\n\
             角色要能立刻开口说话；世界书条目要能被关键词触发；场景节拍要能直接演。\n\
             写世界观时：genre/summary/era/tone/tags 是通用资料，题材不设限；题材特有设定（灵气等级、科技树、魔法代价等）放进 custom_fields，不要硬套预设分类；世界书条目按 kind 分类，并写清 summary、tags 和分类基础字段。角色卡写 profile（身份、外貌、价值观/目标/恐惧/秘密与自定义字段），不要把全部信息堆进 description。\n\
             不替用户做决定，不写用户没要求的设定。"
        )
    }
}

fn char_count(value: &Value, field: &str) -> usize {
    value
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .count()
}

/// 中文字符二元组重合度：用较小集合做分母，衡量 `personality` 是否在大段复述
/// `description`。忽略空白和 ASCII 标点，避免格式差异干扰。
fn bigram_overlap(left: &str, right: &str) -> f32 {
    fn grams(text: &str) -> HashSet<(char, char)> {
        let chars: Vec<char> = text
            .chars()
            .filter(|c| !c.is_whitespace() && !c.is_ascii_punctuation())
            .collect();
        chars.windows(2).map(|pair| (pair[0], pair[1])).collect()
    }
    let left = grams(left);
    let right = grams(right);
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    let shared = left.intersection(&right).count();
    shared as f32 / left.len().min(right.len()) as f32
}

/// 角色卡字段分工检查：性格写成第二份描述、场景写成长背景时提前拦下来，
/// 让自修轮在落盘前改掉，而不是等用户进编辑器手删。
fn character_field_issues(character: &Value, label: &str) -> Vec<String> {
    let mut issues = Vec::new();
    let description = character
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let personality = character
        .get("personality")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let personality_len = personality.chars().count();
    if personality_len > 600 {
        issues.push(format!(
            "{label}的性格 {personality_len} 字，超过 600 字；把经历挪到描述或场景"
        ));
    }
    if description.chars().count() >= 40 && personality.contains(description) {
        issues.push(format!("{label}的性格直接复述了描述，改成短行为倾向"));
    } else if description.chars().count() >= 120
        && personality_len >= 60
        && bigram_overlap(description, personality) >= 0.6
    {
        issues.push(format!("{label}的性格与描述大面积重复，改成短行为倾向"));
    }
    if char_count(character, "scenario") > 500 {
        issues.push(format!("{label}的场景超过 500 字，只写当下情境"));
    }
    issues
}

fn ensemble_issues(draft: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    let empty = Value::Null;
    let world = draft.get("world").unwrap_or(&empty);
    if world
        .get("book_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        issues.push("世界观缺书名".into());
    }
    match world.get("entries").and_then(Value::as_array) {
        Some(entries) => {
            if entries.len() < 3 {
                issues.push("世界观少于 3 条规则，场景容易发空".into());
            }
            if entries.len() > 6 {
                issues.push("世界观超过 6 条规则，先把场景收窄".into());
            }
            for (index, entry) in entries.iter().enumerate() {
                let content = entry
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if content.is_empty() {
                    issues.push(format!("世界观第 {} 条没有正文", index + 1));
                } else if content.chars().count() < 12 {
                    issues.push(format!(
                        "世界观第 {} 条太空，要写成能触碰或违反的规则",
                        index + 1
                    ));
                }
                let has_keys = entry
                    .get("keys")
                    .and_then(Value::as_array)
                    .map(|keys| {
                        keys.iter().any(|key| {
                            key.as_str()
                                .map(|text| !text.trim().is_empty())
                                .unwrap_or(false)
                        })
                    })
                    .unwrap_or(false);
                if !has_keys {
                    issues.push(format!("世界观第 {} 条没有触发词", index + 1));
                }
            }
        }
        None => issues.push("世界观缺条目".into()),
    }

    let mut names = Vec::new();
    match draft.get("characters").and_then(Value::as_array) {
        Some(characters) => {
            if characters.len() != 3 {
                issues.push("角色需要恰好 3 个".into());
            }
            for character in characters {
                let name = character
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let label = if name.is_empty() {
                    "某个角色".to_string()
                } else {
                    names.push(name.to_string());
                    name.to_string()
                };
                if name.is_empty() {
                    issues.push("有角色缺名字".into());
                }
                for (field, label_text) in [
                    ("tagline", "一句话身份"),
                    ("description", "身份/处境"),
                    ("personality", "性格"),
                    ("scenario", "入场场景"),
                    ("first_mes", "开场白"),
                ] {
                    if character
                        .get(field)
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .is_empty()
                    {
                        issues.push(format!("{label}缺{label_text}"));
                    }
                }
                issues.extend(character_field_issues(character, &label));
            }
            let unique: HashSet<&str> = names.iter().map(String::as_str).collect();
            if unique.len() != names.len() {
                issues.push("角色名有重复".into());
            }
        }
        None => issues.push("角色需要恰好 3 个".into()),
    }

    let opening = draft.get("opening").unwrap_or(&empty);
    let speaker = opening
        .get("speaker")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if speaker.is_empty() {
        issues.push("第一幕缺说话人".into());
    } else if !names.iter().any(|name| name == speaker) {
        issues.push("第一幕的说话人不在角色表里".into());
    }
    for (field, label) in [("scene", "时间地点"), ("text", "可开演的正文")] {
        if opening
            .get(field)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .is_empty()
        {
            issues.push(format!("第一幕缺{label}"));
        }
    }
    let beat_count = opening
        .get("beats")
        .and_then(Value::as_array)
        .map(|beats| {
            beats
                .iter()
                .filter(|beat| {
                    beat.as_str()
                        .map(|text| !text.trim().is_empty())
                        .unwrap_or(true)
                })
                .count()
        })
        .unwrap_or(0);
    if beat_count == 0 {
        issues.push("第一幕缺可演方向".into());
    }
    issues
}

fn user_prompt(brief: &str, context: &CreatorContext, previous: Option<&Value>) -> String {
    let mut out = format!("brief：{brief}");
    if let Some(previous) = previous {
        out.push_str("\n上一版草稿（只改 brief 提到的部分，其余字段原样保留）：");
        out.push_str(&previous.to_string());
    }
    if !context.scene.trim().is_empty() {
        out.push_str(&format!("\n当前场景：{}", context.scene.trim()));
    }
    if !context.cast.is_empty() {
        out.push_str(&format!("\n在场角色：{}", context.cast.join("、")));
    }
    if !context.recent.is_empty() {
        out.push_str("\n最近几条（只作语气参考，不要续写）：");
        for line in context.recent.iter().take(3) {
            out.push_str(&format!("\n- {line}"));
        }
    }
    out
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
