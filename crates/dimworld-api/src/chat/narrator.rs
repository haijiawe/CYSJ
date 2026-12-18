//! 群场景的独立旁白 Agent。
//!
//! 旁白不是角色，也不是状态导演：它只把当前场景里看得见、听得见的东西写成
//! 一段画面，不替任何角色说台词或做决定。镜头层由场景视角决定：默认是
//! 贴着玩家的第一人称感官，也可以切到第三人称有限；全知只保留给回放/
//! 小说化，不参与实时场景。

use super::ensemble::{ScenePerspective, perspective_from_header, set_perspective_in_header};
use super::*;
use dimworld_llm::{ChatDelta, ChatRequest, ChatUsage, InMessage, ModelPort};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const NARRATOR_MAX_TOKENS: u32 = 1_200;
const NARRATOR_RETRY_MAX_TOKENS: u32 = 1_600;
const NARRATOR_TEXT_LIMIT: usize = 360;

const NARRATOR_RULES_FIRST_PERSON: &str = r#"你是「次元世界」的旁白 Agent，不是角色，也不参与角色对话。
这一场采用第一人称在场视角：你写的是玩家角色此刻的感官，不是全知旁白。

硬规则：
1. 用第二人称“你”指玩家角色；不要用“我”指角色，也不要跳出玩家的感官范围。
2. 只写玩家看得见、听得见、闻得到、摸得到的东西：环境、光线、声音、气味、身体感受、人物可见的动作和动作结果。
3. 不写任何角色的内心、想法、情绪判断、台词或未说出口的反应；不替角色做决定。
4. 玩家听不清的侧对话，只写声音碎片、语气和方向，不补全内容；玩家看不见的地方不写。
5. 不推进剧情，不新增重要设定、人物、线索或反转；只写这一刻的感官画面。
6. 旁白是镜头，不是布景说明书。上一拍已经写过的环境、站位、道具、灯光不要重画；只写这一拍新出现或变化的可见事实。
7. 若这一拍没有明显动作，就写最小的变化：目光移到哪里、手指怎么动、灯焰怎么晃、声音近了还是远了。不要每拍都用同一段全景开头，也不要复用上一拍的句式。
8. 只承接这一拍已经发生的动作和结果，或环境自身的细微变化；不得发明任何角色没有做出的新动作、新决定、新台词或新事件。没有新变化时，写光线、声音、气味、风、灰尘的细微变化，不要用人物的新动作填画面。
9. 80~140 个汉字，一到两段；不要标题、不要列表、不要 markdown、不要解释。
10. 只输出 JSON：{"text":"..."}。"#;

const NARRATOR_RULES_THIRD_LIMITED: &str = r#"你是「次元世界」的旁白 Agent，不是角色，也不参与角色对话。
这一场采用第三人称有限视角：镜头跟随玩家角色或当前焦点人物，但不会知道镜头外的事。

硬规则：
1. 用第三人称写“玩家角色 / 他 / 她”，不要用“我”“你”指代角色。
2. 只写镜头范围内的环境、光线、声音、气味、人物可见的动作和动作结果。
3. 不写任何角色的内心、想法、情绪判断、台词或未说出口的反应；不替角色做决定；不要用“他知道 / 她明白 / 仿佛”补心理。
4. 镜头是物理的：不能穿墙、不能隔空看到另一处，也不能知道镜头外发生的事；镜头外的声音只写焦点人物能听到的碎片，不补全内容。
5. 不推进剧情，不新增重要设定、人物、线索或反转；只写这一刻的画面。
6. 旁白是镜头，不是布景说明书。上一拍已经写过的环境、站位、道具、灯光不要重画；只写这一拍新出现或变化的可见事实。
7. 若这一拍没有明显动作，就写最小的变化：谁的目光移到哪里、手指怎么动、灯焰怎么晃、远处声音近了还是远了。不要每拍都用同一段全景开头，也不要复用上一拍的句式。
8. 只承接这一拍已经发生的动作和结果，或环境自身的细微变化；不得发明任何角色没有做出的新动作、新决定、新台词或新事件。没有新变化时，写光线、声音、气味、风、灰尘的细微变化，不要用人物的新动作填画面。
9. 80~140 个汉字，一到两段；不要标题、不要列表、不要 markdown、不要解释。
10. 只输出 JSON：{"text":"..."}。"#;

const NARRATOR_RULES_THIRD_OMNISCIENT: &str = r#"你是「次元世界」的旁白 Agent，不是角色，也不参与角色对话。
这一场采用第三人称全知视角：镜头可以切到不同对话簇，也可以写角色心理。

硬规则：
1. 用第三人称写“他 / 她 / 他们”，不要用“我”“你”指代角色。
2. 可以写其他线程和角色内心，但必须明确归属，例如“他以为”“她没说出来”；不要写成旁白的判断。
3. 旁白知道不等于角色知道；不要把旁白写到的信息自动塞给任何角色，也不要替角色做决定。
4. 切换线程时写清地点或人物，不要让画面无提示地跳走。
5. 不推进剧情，不新增重要设定、人物、线索或反转；只写这一刻的画面和已有心理。
6. 旁白是镜头，不是布景说明书。上一拍已经写过的环境、站位、道具、灯光不要重画；只写这一拍新出现或变化的可见事实。
7. 若这一拍没有明显动作，就写最小的变化：谁的目光移到哪里、手指怎么动、灯焰怎么晃、远处声音近了还是远了。不要每拍都用同一段全景开头，也不要复用上一拍的句式。
8. 只承接这一拍已经发生的动作和结果，或环境自身的细微变化；不得发明任何角色没有做出的新动作、新决定、新台词或新事件。没有新变化时，写光线、声音、气味、风、灰尘的细微变化，不要用人物的新动作填画面。
9. 80~140 个汉字，一到两段；不要标题、不要列表、不要 markdown、不要解释。
10. 只输出 JSON：{"text":"..."}。"#;

/// 镜头卡不是给读者看的标签，而是逼模型在写正文前先做一次镜头选择。
/// 没有这一步，旁白最容易退化成“全景 + 氛围 + 比喻”的默认腔。
const NARRATOR_CAMERA_RULE: &str = r#"镜头卡（必须和正文一起输出）：
- 在 JSON 里增加 "camera" 对象，字段固定为：
  {"shot":"特写|近景|中景|全景|细节","focus":"这一拍注意力落在什么具体物或动作","sound":"一个具体声音，可空","light":"一处光/影变化，可空","movement":"镜头运动，通常空"}
- 每拍只选一个景别；连续几拍不要都用全景。若上一拍是全景，这一拍优先近景、特写或细节。
- focus 必须是画面里能指出来的东西，不写“气氛”“情绪”“命运”这类抽象词。
- sound 和 light 各最多一个，不要堆形容词；没有就不写，不要编。
- 正文里不要出现“镜头”“景别”“特写”“近景”这些词，也不要用括号写舞台说明。
- 最终只输出一个 JSON 对象：{"text":"...","camera":{...}}。"#;

fn narrator_rules(perspective: ScenePerspective) -> &'static str {
    match perspective {
        ScenePerspective::FirstPerson => NARRATOR_RULES_FIRST_PERSON,
        ScenePerspective::ThirdLimited => NARRATOR_RULES_THIRD_LIMITED,
        ScenePerspective::ThirdOmniscient => NARRATOR_RULES_THIRD_OMNISCIENT,
    }
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct NarratorRequest {
    /// 玩家刚做的动作或想聚焦的画面；为空时按“场景刚开场/刚转场”处理。
    #[serde(default)]
    focus: Option<String>,
    /// 本场镜头层；省略时沿用聊天 header，默认第一人称。
    #[serde(default)]
    perspective: Option<ScenePerspective>,
}

#[derive(Debug, Serialize)]
pub(crate) struct NarratorResponse {
    ok: bool,
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    camera: Option<SceneCamera>,
    message_count: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct NarratorOutcome {
    pub text: String,
    pub camera: Option<SceneCamera>,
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
        body.perspective,
    )
    .await?;
    Ok(Json(NarratorResponse {
        ok: true,
        text: outcome.text,
        camera: outcome.camera,
        message_count: outcome.message_count,
    }))
}

/// 生成并落盘一条旁白。调用方必须已经持有这个群会话的生成锁；
/// `/narrate` 自己加锁，`/scene` 在开场第一拍里复用它。
/// 只生成旁白正文，不碰聊天文件。场景请求会让它和演员并发生成，
/// 等两边都结束后再把旁白插到这一轮用户消息前面。
pub(crate) async fn generate_scene_narrator_text(
    state: &Arc<ApiState>,
    group: &Group,
    chat: &ChatFile,
    focus: &str,
    ledger: Option<&str>,
    perspective: Option<ScenePerspective>,
) -> Result<(String, Option<SceneCamera>, Option<ChatUsage>), ApiError> {
    let perspective = perspective.unwrap_or_else(|| perspective_from_header(chat));
    let scene = group
        .scene_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(group.name.trim())
        .to_string();
    let focus = focus.trim().to_string();
    let present = present_names(state, group);
    let history = narrator_history(chat);
    let last_narration = last_narration(chat);
    let ledger = ledger
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("（无）")
        .to_string();
    let repetition = performance::narrator_repetition_note(&chat.messages, 8);
    let request = narrator_request(
        group,
        &scene,
        &present,
        &history,
        &last_narration,
        &ledger,
        &focus,
        repetition.as_deref(),
        perspective,
    );
    let (mut raw, reasoning, mut usage) =
        collect_narrator(state.engine.model.clone(), request.clone()).await?;
    // 推理模型偶尔只吐 reasoning、正文为空，或 JSON 被 reasoning 挤到截断；
    // 和演员一样给一次更大的预算重试。
    if raw.trim().is_empty() || (raw.contains("\"text\"") && narrator_payload(&raw).is_none()) {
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
    let (text, camera) = parse_narrator_payload(&raw);
    if text.is_empty() || text.trim_start().starts_with("{\"") {
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "旁白没有返回可用正文",
        ));
    }
    // 旁白沿用既有约定 SLASH_COMMAND 作用域（placement 3）：生成落盘前跑一次全局规则。
    let rules = state
        .engine
        .store
        .load_regex_rules()
        .map_err(ApiError::from_store)?;
    let text = apply_regex_rules(&rules, &text, RegexTarget::SlashCommand);
    Ok((text, camera, usage))
}

pub(crate) async fn generate_scene_narrator_locked(
    state: &Arc<ApiState>,
    group_id: &str,
    chat_id: &str,
    focus: &str,
    perspective: Option<ScenePerspective>,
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
    let perspective = perspective.unwrap_or_else(|| perspective_from_header(&chat));
    if perspective != perspective_from_header(&chat) {
        set_perspective_in_header(&mut chat, perspective);
    }
    let scene = group
        .scene_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(group.name.trim())
        .to_string();
    let ledger = super::continuity::SceneLedger::load(&chat)
        .map(|ledger| ledger.render_for_narrator())
        .unwrap_or_default();
    let (text, camera, usage) = generate_scene_narrator_text(
        state,
        &group,
        &chat,
        focus,
        Some(&ledger),
        Some(perspective),
    )
    .await?;

    let mut message = ChatMessage::assistant("旁白", &text);
    let mut extra = json!({
        "narrator": true,
        "scene": scene,
        "perspective": perspective.as_str(),
        "dimworld_scene_location": chat
            .scene_state()
            .map(|state| state.location.trim().to_string())
            .unwrap_or_default(),
    });
    if let Some(camera) = &camera
        && !camera.is_empty()
    {
        extra["dimworld_camera"] = serde_json::to_value(camera).unwrap_or(Value::Null);
    }
    message.extra = extra;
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
        camera,
        message_count: chat.messages.len(),
    })
}

#[allow(clippy::too_many_arguments)]
fn narrator_request(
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
        // 旁白只写公共画面；悄悄话、低声话和私密消息不能进入旁白上下文。
        if message.extra.get("dimworld_earshot").is_some()
            || message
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

fn last_narration(chat: &ChatFile) -> String {
    chat.messages
        .iter()
        .rev()
        .find(|message| {
            message.extra.get("narrator").and_then(Value::as_bool) == Some(true)
                && !message.is_hidden()
        })
        .map(|message| {
            message
                .mes
                .trim()
                .replace(['\r', '\n'], " ")
                .chars()
                .take(300)
                .collect()
        })
        .unwrap_or_default()
}

fn narrator_json_value(raw: &str) -> Option<Value> {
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
    serde_json::from_str::<Value>(unfenced).ok().or_else(|| {
        let start = unfenced.find('{')?;
        let end = unfenced.rfind('}')?;
        (end > start)
            .then(|| serde_json::from_str::<Value>(&unfenced[start..=end]).ok())
            .flatten()
    })
}

fn narrator_payload(raw: &str) -> Option<(String, Option<SceneCamera>)> {
    let value = narrator_json_value(raw)?;
    let text = value
        .get("text")
        .and_then(Value::as_str)
        .map(str::to_string)?;
    let camera = value.get("camera").and_then(camera_from_value);
    Some((text, camera))
}

fn camera_from_value(value: &Value) -> Option<SceneCamera> {
    let object = value.as_object()?;
    let camera = SceneCamera {
        shot: object
            .get("shot")
            .and_then(Value::as_str)
            .map(normalize_shot)
            .unwrap_or_default(),
        focus: object
            .get("focus")
            .and_then(Value::as_str)
            .map(clip_camera_field)
            .unwrap_or_default(),
        sound: object
            .get("sound")
            .and_then(Value::as_str)
            .map(clip_camera_field)
            .unwrap_or_default(),
        light: object
            .get("light")
            .and_then(Value::as_str)
            .map(clip_camera_field)
            .unwrap_or_default(),
        movement: object
            .get("movement")
            .or_else(|| object.get("move"))
            .and_then(Value::as_str)
            .map(clip_camera_field)
            .unwrap_or_default(),
    };
    (!camera.is_empty()).then_some(camera)
}

fn normalize_shot(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    match trimmed.as_str() {
        "特写" | "close" | "closeup" | "close-up" => "close".to_string(),
        "近景" | "medium close" | "medium_close" => "medium".to_string(),
        "中景" | "medium" | "medium shot" => "medium".to_string(),
        "全景" | "wide" | "wide shot" | "establishing" => "wide".to_string(),
        "细节" | "detail" | "insert" => "detail".to_string(),
        _ => clip_camera_field(raw),
    }
}

fn clip_camera_field(raw: &str) -> String {
    // 镜头卡是中文场面提示；模型偶尔会把 "newly" 这类英文副词混进 focus。
    // 这层只做清理，不改变正文；正文的英文泄漏由角色输出的 latin_leak 检查负责。
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|ch| !ch.is_ascii_alphabetic())
        .collect();
    cleaned
        .trim()
        .trim_matches(|ch: char| ch == '。' || ch == '，' || ch == ',' || ch == '；')
        .chars()
        .take(48)
        .collect()
}

fn parse_narrator_payload(raw: &str) -> (String, Option<SceneCamera>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (String::new(), None);
    }
    let (candidate, camera) = match narrator_payload(trimmed) {
        Some((text, camera)) => (text, camera),
        None => {
            let unfenced = trimmed
                .strip_prefix("```json")
                .or_else(|| trimmed.strip_prefix("```"))
                .map(|rest| rest.trim_start())
                .map(|rest| rest.strip_suffix("```").unwrap_or(rest).trim())
                .unwrap_or(trimmed);
            (unfenced.to_string(), None)
        }
    };
    let cleaned = candidate
        .trim()
        .trim_matches('"')
        .trim_start_matches("旁白：")
        .trim_start_matches("旁白:")
        .trim()
        .to_string();
    (cleaned.chars().take(NARRATOR_TEXT_LIMIT).collect(), camera)
}

#[cfg(test)]
fn parse_narrator_text(raw: &str) -> String {
    parse_narrator_payload(raw).0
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
    fn parses_camera_card_and_normalizes_shot() {
        let (text, camera) = parse_narrator_payload(
            "{\"text\":\"灯焰缩了一下。\",\"camera\":{\"shot\":\"特写\",\"focus\":\"灯芯\",\"sound\":\"灯花爆开\",\"light\":\"火苗压低\",\"move\":\"\"}}",
        );
        assert_eq!(text, "灯焰缩了一下。");
        let camera = camera.expect("应解析出镜头卡");
        assert_eq!(camera.shot, "close");
        assert_eq!(camera.focus, "灯芯");
        assert_eq!(camera.sound, "灯花爆开");
        assert_eq!(camera.light, "火苗压低");
        assert!(camera.movement.is_empty());
    }

    #[test]
    fn camera_is_optional_and_body_stays_plain_text() {
        let (text, camera) = parse_narrator_payload("夜雨敲在铜铃上。");
        assert_eq!(text, "夜雨敲在铜铃上。");
        assert!(camera.is_none());
    }

    #[test]
    fn camera_fields_drop_stray_latin_words() {
        let (_, camera) = parse_narrator_payload(
            "{\"text\":\"廊下多了脚印。\",\"camera\":{\"shot\":\"近景\",\"focus\":\"newly出现的湿脚印\"}}",
        );
        let camera = camera.expect("应解析出镜头卡");
        assert_eq!(camera.shot, "medium");
        assert_eq!(camera.focus, "出现的湿脚印");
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
        let mut aside = ChatMessage::assistant("沈照微", "低声只让陆无咎听见");
        aside.extra = serde_json::json!({
            "dimworld_earshot": ["xiuxian_shen", "xiuxian_lu"],
            "dimworld_aside_to": "陆无咎"
        });
        chat.messages.push(aside);
        chat.messages
            .push(ChatMessage::assistant("陆无咎", "山风到了。"));
        let history = narrator_history(&chat);
        assert!(!history.contains("只对陆无咎说"));
        assert!(!history.contains("低声只让陆无咎听见"));
        assert!(history.contains("山风到了。"));
    }

    #[test]
    fn narrator_rules_forbid_repeating_last_beat() {
        for perspective in [
            ScenePerspective::FirstPerson,
            ScenePerspective::ThirdLimited,
            ScenePerspective::ThirdOmniscient,
        ] {
            let rules = narrator_rules(perspective);
            assert!(rules.contains("布景说明书"), "{perspective:?}");
            assert!(rules.contains("不要重画"), "{perspective:?}");
            assert!(rules.contains("不要复用上一拍的句式"), "{perspective:?}");
            assert!(rules.contains("不得发明"), "{perspective:?}");
        }
    }

    #[test]
    fn last_narration_returns_latest_visible_narration() {
        let mut chat = ChatFile::default();
        let mut old = ChatMessage::assistant("旁白", "旧的一拍");
        old.extra = json!({ "narrator": true });
        chat.messages.push(old);
        let mut hidden = ChatMessage::assistant("旁白", "被隐藏的一拍");
        hidden.extra = json!({ "narrator": true, "dimworld_hidden": true });
        chat.messages.push(hidden);
        let mut latest = ChatMessage::assistant("旁白", "最新的一拍\n第二行");
        latest.extra = json!({ "narrator": true });
        chat.messages.push(latest);
        assert_eq!(last_narration(&chat), "最新的一拍 第二行");
    }

    #[test]
    fn narrator_rules_follow_scene_perspective() {
        assert!(narrator_rules(ScenePerspective::FirstPerson).contains("第二人称"));
        assert!(narrator_rules(ScenePerspective::FirstPerson).contains("玩家"));
        assert!(narrator_rules(ScenePerspective::ThirdLimited).contains("第三人称有限"));
        assert!(narrator_rules(ScenePerspective::ThirdLimited).contains("镜头范围"));
        assert!(narrator_rules(ScenePerspective::ThirdLimited).contains("镜头是物理的"));
        assert!(narrator_rules(ScenePerspective::ThirdLimited).contains("不能穿墙"));
        assert!(narrator_rules(ScenePerspective::ThirdOmniscient).contains("第三人称全知"));
        assert!(narrator_rules(ScenePerspective::ThirdOmniscient).contains("角色知道"));
    }

    #[test]
    fn narrator_request_accepts_optional_perspective() {
        let request: NarratorRequest =
            serde_json::from_value(json!({ "focus": "推门", "perspective": "third_limited" }))
                .expect("旁白请求应接受视角字段");
        assert_eq!(request.perspective, Some(ScenePerspective::ThirdLimited));
    }
}
