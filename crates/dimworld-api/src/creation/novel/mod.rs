//! 小说导入：一次一章 → 故事圣经 → 一键落盘；另提供基于现有草稿的用户改编。
//!
//! 导入只读这一章，不把整本书塞进上下文；用户改编只改草稿副本，不覆盖原稿。

use super::creator::{
    CreatorDraftRequest, CreatorDraftResponse, estimate_prompt_tokens, parse_draft,
    record_aux_usage, run_model_with,
};
use super::*;
use dimworld_domain::{GroupGenerationMode, GroupSpeakerStrategy, SceneState};
use dimworld_llm::InMessage;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::time::Duration;
mod normalize;
use normalize::*;

const CHUNK_TIMEOUT: Duration = Duration::from_secs(240);
const FINAL_TIMEOUT: Duration = Duration::from_secs(420);
/// 一次只导入一章。整本不在这里灌，避免按全书规模烧 token。
const MAX_CHAPTER_CHARS: usize = 30_000;
/// 整本索引只做本地拆章与原文落盘，不把整本书一次性灌进模型上下文。
const MAX_WHOLE_BOOK_CHARS: usize = 2_000_000;
const MAX_WHOLE_BOOK_CHAPTERS: usize = 500;
const CHUNK_CHARS: usize = 30_000;
const MAX_CHUNKS: usize = 1;
const CHUNK_MAX_TOKENS: u32 = 24_576;
const FINAL_MAX_TOKENS: u32 = 32_768;
const STORY_MAP_MAX_TOKENS: u32 = 32_768;
const GRAPH_MAX_TOKENS: u32 = 32_768;
const REVIEW_MAX_TOKENS: u32 = 32_768;
const SECTION_MAX_TOKENS: u32 = 32_768;
const STORY_MAP_TIMEOUT: Duration = Duration::from_secs(360);
const GRAPH_TIMEOUT: Duration = Duration::from_secs(420);
const REVIEW_TIMEOUT: Duration = Duration::from_secs(360);
const SECTION_TIMEOUT: Duration = Duration::from_secs(420);

#[derive(Debug, Deserialize)]
pub(crate) struct NovelAdoptRequest {
    pub(crate) draft: Value,
    /// 追加章节时指定已有世界；为空表示新建世界。
    #[serde(default)]
    pub(crate) target_world: Option<String>,
    /// 关联的小说项目；用于章节编号、来源记录和重复导入检测。
    #[serde(default)]
    pub(crate) project_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelProjectSaveRequest {
    #[serde(default)]
    pub(crate) id: Option<String>,
    pub(crate) draft: Value,
    #[serde(default)]
    pub(crate) adopted_world: Option<String>,
    /// 版本备注：首次导入填“导入”，改编填用户要求。
    #[serde(default)]
    pub(crate) note: Option<String>,
    /// 审稿状态：{问题指纹: "accepted" | "ignored"}；不改草稿正文，只记录用户是否确认过每条问题。
    #[serde(default)]
    pub(crate) review_state: Option<Value>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelProjectRestoreRequest {
    /// 草稿版本下标；缺省表示回滚到最近一版。
    #[serde(default)]
    pub(crate) version: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelSearchQuery {
    #[serde(default)]
    pub(crate) q: String,
    #[serde(default)]
    pub(crate) limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelDistillRequest {
    /// 要沉淀的群会话；不传时取该场景的第一条会话。
    #[serde(default)]
    pub(crate) chat_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct NovelFactEntry {
    #[serde(default)]
    pub(crate) comment: String,
    #[serde(default)]
    pub(crate) keys: Vec<String>,
    #[serde(default)]
    pub(crate) content: String,
    #[serde(default)]
    pub(crate) kind: String,
    #[serde(default)]
    pub(crate) evidence: String,
    #[serde(default)]
    pub(crate) priority: Option<i64>,
    #[serde(default)]
    pub(crate) constant: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelFactApplyRequest {
    #[serde(default)]
    pub(crate) entries: Vec<NovelFactEntry>,
    /// 写入时对应会话的消息条数，用于判断沉淀后是否又聊了新内容。
    #[serde(default)]
    pub(crate) message_count: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelRemixRequest {
    /// 已经导入的故事圣经；改编只在这个副本上改，不覆盖原稿。
    pub(crate) draft: Value,
    /// 用户自己的改编要求。不预设穿越、系统、重生等桥段。
    pub(crate) instruction: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelBookIndexRequest {
    #[serde(default)]
    pub(crate) title: String,
    pub(crate) novel: String,
}

pub(crate) async fn draft(
    state: Arc<ApiState>,
    body: CreatorDraftRequest,
) -> Result<Json<CreatorDraftResponse>, ApiError> {
    let raw = normalize_text(&body.novel);
    let total_chars = raw.chars().count();
    if total_chars < 200 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "小说正文太短：至少粘贴 200 字，或上传一个 TXT/MD 文件",
        ));
    }
    if total_chars > MAX_CHAPTER_CHARS {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            format!(
                "一次只导入一章：本章 {} 字，超过 {} 字上限。整本请先拆章，逐章导入，不要整本灌。",
                total_chars, MAX_CHAPTER_CHARS
            ),
        ));
    }
    let text = raw;
    let truncated = false;
    let chunks = split_chunks(&text, CHUNK_CHARS, MAX_CHUNKS);
    let fallback_title = if !body.title.trim().is_empty() {
        body.title.trim().to_string()
    } else if !body.brief.trim().is_empty() {
        body.brief.trim().to_string()
    } else {
        guess_title(&text)
    };
    let instructions = body.brief.trim().to_string();
    let source_hash = sha256_hex(&text);
    state
        .engine
        .store
        .save_novel_source(
            &source_hash,
            &json!({
                "title": fallback_title,
                "chapter_title": fallback_title,
                "book_title": fallback_title,
                "chapter_index": Value::Null,
                "indexed_at_ms": current_time_ms(),
            }),
            &text,
        )
        .map_err(ApiError::from_store)?;

    enforce_token_quota(&state).await?;

    let mut analyses = Vec::new();
    let mut skipped = 0usize;
    for (index, chunk) in chunks.iter().enumerate() {
        let mut chunk_parsed = None;
        for attempt in 0..2 {
            let messages = if attempt == 0 {
                chunk_messages(&fallback_title, chunk, index, chunks.len())
            } else {
                chunk_retry_messages(&fallback_title, chunk, index, chunks.len())
            };
            let estimated =
                estimate_prompt_tokens(&state, &messages).saturating_add(CHUNK_MAX_TOKENS as u64);
            let quota = match reserve_token_quota_for(&state, estimated).await {
                Ok(quota) => quota,
                Err(_) if index > 0 => break,
                Err(err) => return Err(err),
            };
            match run_model_with(
                state.as_ref(),
                messages.clone(),
                CHUNK_MAX_TOKENS,
                0.2,
                CHUNK_TIMEOUT,
                "小说拆解",
                None,
            )
            .await
            {
                Ok((output, usage)) => {
                    record_aux_usage(&state, "小说导入", &messages, &output, usage).await;
                    quota.settle().await;
                    match parse_draft(&output) {
                        Some(value) => {
                            chunk_parsed = Some(value);
                            break;
                        }
                        None => {
                            tracing::warn!(
                                chunk = index + 1,
                                attempt,
                                output = %output.chars().take(1_200).collect::<String>(),
                                "小说分块没有解析出 JSON"
                            );
                        }
                    }
                }
                Err(err) => {
                    tracing::warn!(
                        chunk = index + 1,
                        attempt,
                        error = %err.message(),
                        "小说分块调用失败"
                    );
                    quota.settle().await;
                }
            }
        }
        match chunk_parsed {
            Some(value) => analyses.push(value),
            None => skipped += 1,
        }
    }
    if analyses.is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "小说拆解没有返回可用结构，请检查模型配置或换一段正文重试",
        ));
    }

    let min_scenes = min_scenes_for_chars(text.chars().count());
    let mut parsed = None;
    let mut issues = Vec::new();
    let mut repaired = false;
    let mut agentic_units = None;
    let mut agentic_fallback = false;
    if let Some((draft, units)) = run_agentic_pipeline(
        &state,
        &fallback_title,
        &instructions,
        &analyses,
        &text,
        truncated,
        min_scenes,
    )
    .await
    {
        parsed = Some(draft);
        agentic_units = Some(units);
    } else {
        agentic_fallback = true;
        let mut messages =
            final_messages(&fallback_title, &instructions, &analyses, &text, truncated);
        for attempt in 0..2 {
            let temperature = if attempt == 0 { 0.35 } else { 0.2 };
            let estimated =
                estimate_prompt_tokens(&state, &messages).saturating_add(FINAL_MAX_TOKENS as u64);
            let quota = match reserve_token_quota_for(&state, estimated).await {
                Ok(quota) => quota,
                Err(_) if attempt > 0 => break,
                Err(err) => return Err(err),
            };
            match run_model_with(
                state.as_ref(),
                messages.clone(),
                FINAL_MAX_TOKENS,
                temperature,
                FINAL_TIMEOUT,
                "小说改编",
                None,
            )
            .await
            {
                Ok((output, usage)) => {
                    record_aux_usage(&state, "小说导入", &messages, &output, usage).await;
                    quota.settle().await;
                    parsed = parse_draft(&output);
                    if parsed.is_none() {
                        let total = output.chars().count();
                        let head: String = output.chars().take(1_500).collect();
                        let tail: String = output
                            .chars()
                            .rev()
                            .take(800)
                            .collect::<String>()
                            .chars()
                            .rev()
                            .collect();
                        tracing::warn!(
                            attempt,
                            chars = total,
                            head = %head,
                            tail = %tail,
                            "小说改编没有解析出 JSON"
                        );
                    }
                }
                Err(_) if attempt == 0 => {
                    quota.settle().await;
                    return Err(ApiError::new(
                        StatusCode::BAD_GATEWAY,
                        "小说改编没有完成，请稍后重试",
                    ));
                }
                Err(_) => {
                    quota.settle().await;
                    break;
                }
            }
            issues = parsed
                .as_ref()
                .map(|value| novel_issues_with_min(value, min_scenes))
                .unwrap_or_default();
            if parsed.is_some() && issues.is_empty() {
                break;
            }
            if attempt == 0 {
                repaired = true;
                messages = repair_messages(&messages[0].content, &messages[1].content, &issues);
            }
        }
    }

    let structured = parsed.is_some();
    if let Some(value) = parsed.as_mut() {
        normalize_draft(value, &fallback_title);
        issues = novel_issues_with_min(value, min_scenes);
        enrich_draft(
            value,
            total_chars,
            analyses.len(),
            &instructions,
            issues.len(),
        );
        if let Some(meta) = value.get_mut("meta").and_then(Value::as_object_mut) {
            meta.insert("source_hash".into(), json!(source_hash));
            meta.insert("source_indexed".into(), json!(true));
        }
    }
    let notes = if !structured {
        "这版没能结构化成故事圣经，原文放在下面，可以手动整理。".to_string()
    } else if !issues.is_empty() {
        format!(
            "读完了 {} 段，合并后还有 {} 处没落稳，先改一版。",
            analyses.len(),
            issues.len()
        )
    } else if let Some(units) = agentic_units {
        format!(
            "读完了 {} 段；分析 Agent 拆出 {} 个故事单元，分段写完世界观、大纲、角色和场景。确认后再写入项目。",
            analyses.len(),
            units
        )
    } else if agentic_fallback {
        format!(
            "读完了 {} 段；分段 Agent 没有跑通，已回退旧的合并管线生成。建议检查模型额度或重试一次。",
            analyses.len()
        )
    } else if repaired {
        format!(
            "读完了 {} 段，自修一次后世界观、大纲、角色和场景已齐全。",
            analyses.len()
        )
    } else {
        format!(
            "读完了 {} 段，已整理成世界观、大纲、角色和场景。确认后再写入项目。",
            analyses.len()
        )
    };
    let mut notes = notes;
    if truncated {
        notes.push_str(&format!(
            " 原文共 {total_chars} 字，超过单次上限，已取开头、抽样中段和结尾。"
        ));
    }
    if skipped > 0 {
        notes.push_str(&format!(" 有 {skipped} 段没有读出结构，已跳过。"));
    }
    if let Some(value) = parsed.as_ref() {
        let graph_count = value
            .get("character_graph")
            .map(|graph| array_field(graph, "characters").len())
            .unwrap_or(0);
        if graph_count > 0 {
            notes.push_str(&format!(" 角色图谱收录 {graph_count} 人。"));
        }
        let review = value
            .get("review")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !review.is_empty() {
            let summary: Vec<String> = review
                .iter()
                .take(3)
                .map(|issue| string_field(issue, "detail"))
                .filter(|detail| !detail.trim().is_empty())
                .collect();
            notes.push_str(&format!(
                " 审稿 Agent 发现 {} 处待确认：{}。",
                review.len(),
                summary.join("；")
            ));
        }
    }

    Ok(Json(CreatorDraftResponse {
        kind: "novel".into(),
        draft: parsed,
        notes,
        issues,
        raw: (!structured).then_some(text),
    }))
}

pub(crate) async fn remix(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<NovelRemixRequest>,
) -> Result<Json<CreatorDraftResponse>, ApiError> {
    let instruction = body.instruction.trim();
    if instruction.is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "先写改编要求：想换大纲、换剧情，还是加入你自己的设定",
        ));
    }
    if !body.draft.is_object() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "没有可改编的故事圣经，先导入一章小说",
        ));
    }

    let messages = remix_messages(&body.draft, instruction);
    let Some(mut draft) = run_json_stage(
        &state,
        messages,
        SECTION_MAX_TOKENS,
        0.65,
        SECTION_TIMEOUT,
        "小说改编",
    )
    .await
    else {
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "改编没有返回可用结构，请换一种说法或稍后重试",
        ));
    };
    inherit_missing_fields(&mut draft, &body.draft);
    normalize_value_text(&mut draft);
    normalize_draft(&mut draft, &string_field(&body.draft, "title"));

    // 用户明确要求加入穿越者/主角/系统时，模型偶尔只写进大纲、不建卡也不进场景。
    // 只补这一轮要求，不扩展用户没提的剧情。
    let requirement_issues = remix_requirement_issues(instruction, &draft);
    if !requirement_issues.is_empty() {
        let mut retry = remix_messages(&draft, instruction);
        retry[0].content.push_str(&format!(
            "\n上一版漏了这些要求：{}。请只补这些，其他字段尽量保留。",
            requirement_issues.join("；")
        ));
        if let Some(mut fixed) = run_json_stage(
            &state,
            retry,
            SECTION_MAX_TOKENS,
            0.5,
            SECTION_TIMEOUT,
            "小说改编补漏",
        )
        .await
        {
            inherit_missing_fields(&mut fixed, &draft);
            normalize_value_text(&mut fixed);
            normalize_draft(&mut fixed, &string_field(&draft, "title"));
            draft = fixed;
        }
    }

    let mut issues = novel_issues(&draft);
    issues.extend(remix_requirement_issues(instruction, &draft));
    let source_chars = body
        .draft
        .get("meta")
        .and_then(|meta| meta.get("source_chars"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let source_hash = body
        .draft
        .pointer("/meta/source_hash")
        .cloned()
        .unwrap_or(Value::Null);
    enrich_draft(&mut draft, source_chars, 1, instruction, issues.len());
    if !source_hash.is_null()
        && let Some(meta) = draft.get_mut("meta").and_then(Value::as_object_mut)
    {
        meta.insert("source_hash".into(), source_hash);
        meta.insert("source_indexed".into(), json!(true));
    }
    let note = if issues.is_empty() {
        "按你的要求改了一版，原稿没有被覆盖；确认后再写入项目。".to_string()
    } else {
        format!(
            "按你的要求改了一版，还有 {} 处没落稳；原稿没有被覆盖。",
            issues.len()
        )
    };
    Ok(Json(CreatorDraftResponse {
        kind: "novel".into(),
        draft: Some(draft),
        notes: note,
        issues,
        raw: None,
    }))
}

fn remix_messages(draft: &Value, instruction: &str) -> Vec<InMessage> {
    let current = serde_json::to_string(draft).unwrap_or_else(|_| "{}".to_string());
    let system = "你是小说改编编辑，只按用户这次的要求改故事圣经。\
不要预设穿越、系统、重生、称帝等桥段，用户没写就不要加；\
如果用户要求“我/主角/穿越者”进入故事，必须把这个人写进 character_graph 和 characters，名字用用户给的称呼或“主角”，并至少进入一个 scenes.cast；\
如果用户要求系统/金手指，把规则写进 world.entries，不要把系统当人物卡硬造；\
用户没要求改的字段尽量保留，不要顺手重写整本。\
可以按用户要求换大纲、换剧情、增删角色或场景，但人物和场景必须服务同一套世界设定。\
不做分镜，不写镜头表。输出单个 JSON，字段与输入一致：title/logline/genre/tone/world/outline/character_graph/characters/scenes。\
world.entries 必须保留 comment/kind/keys/secondary_keys/content/constant/priority/evidence；characters 保留 role/voice/relationships/knows/unknown/playable；scenes 保留 place/time/entry/exit/starter。\
character_graph 记录全部人物和别名，characters 只放需要建卡的角色；scenes 必须是可演场景，带 cast、goal、opening。";
    let user = format!(
        "改编要求：{instruction}\n\n当前故事圣经：\n{current}\n\n只按上面的要求改，输出完整 JSON。"
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

fn inherit_missing_fields(draft: &mut Value, previous: &Value) {
    let Some(object) = draft.as_object_mut() else {
        return;
    };
    for key in [
        "title",
        "logline",
        "genre",
        "tone",
        "world",
        "outline",
        "character_graph",
        "characters",
        "scenes",
    ] {
        if object.get(key).map(Value::is_null).unwrap_or(true)
            && let Some(value) = previous.get(key)
        {
            object.insert(key.to_string(), value.clone());
        }
    }
}

fn remix_requirement_issues(instruction: &str, draft: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    let wants_protagonist = ["穿越", "主角", "成为", "带入"]
        .iter()
        .any(|word| instruction.contains(word));
    let characters = array_field(draft, "characters");
    let protagonist = characters.iter().find(|character| {
        let name = string_field(character, "name");
        let description = string_field(character, "description");
        let tagline = string_field(character, "tagline");
        let tags = string_list(character, "tags");
        name.contains("主角")
            || name.contains("穿越")
            || description.contains("穿越")
            || tagline.contains("穿越")
            || tags
                .iter()
                .any(|tag| tag.contains("主角") || tag.contains("穿越"))
    });
    if wants_protagonist {
        match protagonist {
            None => issues.push("用户要求加入主角/穿越者，但角色表没有主角卡".into()),
            Some(character) => {
                let name = string_field(character, "name");
                let in_scene = array_field(draft, "scenes")
                    .iter()
                    .any(|scene| string_list(scene, "cast").iter().any(|cast| cast == &name));
                if !in_scene {
                    issues.push(format!("主角「{name}」没有进入任何场景的 cast"));
                }
            }
        }
    }
    if instruction.contains("系统") {
        let has_system = draft
            .get("world")
            .map(|world| array_field(world, "entries"))
            .unwrap_or_default()
            .iter()
            .any(|entry| {
                let content = string_field(entry, "content");
                content.contains("系统") || content.contains("金手指")
            });
        if !has_system {
            issues.push("用户要求系统/金手指，但世界书没有写系统规则".into());
        }
    }
    issues
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelUndoRequest {
    /// 不传则撤销项目里最后一章；传第 N 章则撤销第 N 章及之后所有章节，
    /// 回到采用第 N 章之前的状态。
    #[serde(default)]
    pub(crate) chapter_index: Option<u32>,
}

pub(crate) async fn adopt(
    State(state): State<Arc<ApiState>>,
    Json(mut body): Json<NovelAdoptRequest>,
) -> Result<Json<Value>, ApiError> {
    normalize_value_text(&mut body.draft);
    let issues = novel_issues(&body.draft);
    if !issues.is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            format!("先修好：{}", issues[0]),
        ));
    }
    let store = &state.engine.store;
    let title = string_field(&body.draft, "title");
    let book_name = body
        .draft
        .get("world")
        .and_then(|world| world.get("book_name"))
        .and_then(Value::as_str)
        .unwrap_or(&title)
        .trim()
        .to_string();
    let target_world = body
        .target_world
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let project_id = body.project_id.clone();
    let is_append = target_world.is_some();
    let world_name = match target_world.as_deref() {
        Some(target) => {
            if !store.world_exists(target) {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    format!("要追加的世界不存在：{target}"),
                ));
            }
            target.to_string()
        }
        None => unique_world_name(store, &book_name),
    };
    let chapter_index = if is_append {
        next_chapter_index(store, &world_name, project_id.as_deref())?
    } else {
        1
    };
    let source_chars = body
        .draft
        .get("meta")
        .and_then(|meta| meta.get("source_chars"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let chapter_title = string_field(&body.draft, "title");
    let source_hash = body
        .draft
        .pointer("/meta/source_hash")
        .and_then(Value::as_str)
        .filter(|hash| hash.len() >= 16 && hash.chars().all(|ch| ch.is_ascii_hexdigit()))
        .map(str::to_string)
        .unwrap_or_else(|| draft_source_hash(&body.draft));
    if let Some(project_id) = project_id.as_deref()
        && let Ok(project) = store.load_novel_project(project_id)
        && let Some(chapters) = project.get("chapters").and_then(Value::as_array)
        && chapters.iter().any(|chapter| {
            chapter.get("source_hash").and_then(Value::as_str) == Some(source_hash.as_str())
        })
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "这一章已经采用过；如果要重新导入，请先改稿或删除旧项目记录",
        ));
    }
    let mut book = if is_append {
        store
            .load_world(&world_name)
            .map_err(ApiError::from_store)?
    } else {
        build_book(&body.draft)
    };
    // 追加章节的撤销基准是合并前的世界书；新世界则是“删除整个世界”。
    let world_before = if is_append { Some(book.clone()) } else { None };
    if is_append {
        merge_chapter_book(&mut book, &body.draft, chapter_index, &source_hash)?;
    }

    let mut created_groups: Vec<String> = Vec::new();
    let mut created_characters: Vec<String> = Vec::new();
    let mut created_actors: Vec<String> = Vec::new();
    let mut actor_world_before: Vec<(String, Option<String>)> = Vec::new();
    let result = (|| -> Result<Value, ApiError> {
        let all_characters = store.list_characters().map_err(ApiError::from_store)?;
        let target_character_ids: HashSet<String> = if is_append {
            store
                .list_actors()
                .map_err(ApiError::from_store)?
                .into_iter()
                .filter(|actor| actor.world_id.as_deref() == Some(world_name.as_str()))
                .map(|actor| actor.id)
                .collect()
        } else {
            HashSet::new()
        };
        let existing_by_name: HashMap<String, String> = all_characters
            .iter()
            .filter(|card| target_character_ids.contains(&card.id))
            .map(|card| (card.name.clone(), card.id.clone()))
            .collect();
        let mut used_names: HashSet<String> =
            all_characters.into_iter().map(|card| card.name).collect();
        let mut by_name: HashMap<String, String> = HashMap::new();
        let mut character_rows = Vec::new();
        for character in body
            .draft
            .get("characters")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            let source_name = string_field(&character, "name");
            if is_append && let Some(existing_id) = existing_by_name.get(&source_name).cloned() {
                // 同一世界的同名角色直接复用，避免出现“宋公·2”。
                if let Ok(mut actor) = store.load_actor(&existing_id)
                    && actor.world_id.as_deref() != Some(world_name.as_str())
                {
                    actor_world_before.push((actor.id.clone(), actor.world_id.clone()));
                    actor.world_id = Some(world_name.clone());
                    store.save_actor(&actor).map_err(ApiError::from_store)?;
                }
                by_name.insert(source_name, existing_id.clone());
                let reused_name = store
                    .load_character(&existing_id)
                    .map(|card| card.name)
                    .unwrap_or_else(|_| existing_id.clone());
                character_rows.push(json!({
                    "id": existing_id,
                    "name": reused_name,
                    "reused": true,
                }));
                continue;
            }
            let display_name = unique_character_name(&mut used_names, &source_name);
            let voice = string_field(&character, "voice");
            let role = string_field(&character, "role");
            let relationships = string_field(&character, "relationships");
            let knows = string_list(&character, "knows");
            let unknown = string_list(&character, "unknown");
            let mut system_prompt = format!(
                "你扮演{}。严格保留原著中的身份、关系、说话方式与已知信息；不要替玩家行动，不要编造原著没有的关键设定。",
                display_name
            );
            if !relationships.trim().is_empty() {
                system_prompt.push_str(&format!("\n人物关系：{relationships}"));
            }
            if !knows.is_empty() {
                system_prompt.push_str(&format!("\n你明确知道：{}", knows.join("；")));
            }
            if !unknown.is_empty() {
                system_prompt.push_str(&format!("\n你不知道或可能误解：{}", unknown.join("；")));
            }
            let tagline = string_field(&character, "tagline");
            let creator_notes = if role.trim().is_empty() {
                tagline
            } else if tagline.trim().is_empty() {
                format!("定位：{role}")
            } else {
                format!("{tagline}（定位：{role}）")
            };
            let card = CharacterCard {
                name: display_name.clone(),
                description: string_field(&character, "description"),
                personality: string_field(&character, "personality"),
                scenario: string_field(&character, "scenario"),
                first_mes: string_field(&character, "first_mes"),
                mes_example: string_field(&character, "mes_example"),
                creator_notes,
                tags: string_list(&character, "tags"),
                creator: "CYSJ · 小说导入".into(),
                character_version: "1.0".into(),
                voice: if voice.trim().is_empty() {
                    None
                } else {
                    Some(voice)
                },
                // 角色卡只承载可生成字段；把完整小说字段留在 raw 里，后续
                // 改编/追踪还能找回 knows、unknown、relationships 和 playable。
                raw: json!({ "novel_import": character.clone() }),
                system_prompt,
                ..Default::default()
            };
            let saved = store
                .save_character_json(&card)
                .map_err(ApiError::from_store)?;
            created_characters.push(saved.id.clone());
            by_name.insert(source_name, saved.id.clone());
            let actor = ActorProfile {
                id: saved.id.clone(),
                display_name: saved.name.clone(),
                world_id: Some(world_name.clone()),
                faction: character
                    .get("faction")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                ..Default::default()
            };
            store.save_actor(&actor).map_err(ApiError::from_store)?;
            created_actors.push(saved.id.clone());
            character_rows.push(json!({
                "id": saved.id,
                "name": saved.name,
                "reused": false,
            }));
        }

        let mut scene_rows = Vec::new();
        let mut starter_scene_id: Option<String> = None;
        let scenes = body
            .draft
            .get("scenes")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for (index, scene) in scenes.iter().enumerate() {
            let source_cast = string_list(scene, "cast");
            let members: Vec<String> = source_cast
                .iter()
                .filter_map(|name| by_name.get(name).cloned())
                .collect();
            if members.is_empty() {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    format!("场景 {} 的 cast 没有匹配到角色", index + 1),
                ));
            }
            let scene_name = string_field(scene, "name");
            let scene_mode = string_field(scene, "mode");
            let scene_unit = string_field(scene, "unit");
            let scene_place = string_field(scene, "place");
            let scene_time = string_field(scene, "time");
            let scene_entry = string_field(scene, "entry");
            let scene_exit = string_field(scene, "exit");
            let is_starter = scene
                .get("starter")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let group_name =
                unique_group_name(store, &format!("{}·{}", world_name, scene_name), index);
            let scene_text = string_field(scene, "scene");
            let goal = string_field(scene, "goal");
            let mut scenario_parts = vec![scene_text.clone()];
            if !goal.trim().is_empty() {
                scenario_parts.push(format!("本场目标：{goal}"));
            }
            if !scene_entry.trim().is_empty() {
                scenario_parts.push(format!("入场条件：{scene_entry}"));
            }
            if !scene_exit.trim().is_empty() {
                scenario_parts.push(format!("退场条件：{scene_exit}"));
            }
            let scenario_text = scenario_parts.join("\n");
            let group = Group {
                name: group_name,
                members: members.clone(),
                speaker_strategy: GroupSpeakerStrategy::Smart,
                generation_mode: GroupGenerationMode::Swap,
                world_id: Some(world_name.clone()),
                scene_name: Some(scene_name.clone()),
                scenario: Some(scenario_text.clone()),
                metadata: json!({
                    "content_pack": "小说导入",
                    "source_title": title,
                    "scene_mode": scene_mode,
                    "novel": {
                        "source_title": title,
                        "chapter_title": chapter_title,
                        "project_id": project_id,
                        "source_chars": source_chars,
                        "source_hash": source_hash,
                        "chapter_index": chapter_index,
                        "scene_index": index,
                        "scene_mode": scene_mode,
                        "unit": scene_unit,
                        "place": scene_place,
                        "time": scene_time,
                        "entry": scene_entry,
                        "exit": scene_exit,
                        "goal": goal,
                        "starter": is_starter,
                    },
                }),
                ..Default::default()
            };
            let saved = store.save_group(&group).map_err(ApiError::from_store)?;
            created_groups.push(saved.id.clone());
            if is_starter && starter_scene_id.is_none() {
                starter_scene_id = Some(saved.id.clone());
            }
            let opening = string_field(scene, "opening");
            if !opening.trim().is_empty() {
                let speaker_name = {
                    let speaker = string_field(scene, "speaker");
                    if speaker.trim().is_empty() {
                        source_cast.first().cloned().unwrap_or_default()
                    } else {
                        speaker
                    }
                };
                let speaker_id = by_name
                    .get(&speaker_name)
                    .cloned()
                    .unwrap_or_else(|| members[0].clone());
                let speaker_display = store
                    .load_character(&speaker_id)
                    .map(|card| card.name)
                    .unwrap_or_else(|_| speaker_name);
                let mut chat = ChatFile {
                    header: json!({
                        "chat_metadata": {
                            "opening": true,
                            "novel_import": true,
                            "group": saved.id,
                            "scene": scene_name,
                            "starter": is_starter,
                        },
                        "user_name": "User",
                        "character_name": saved.name,
                    }),
                    messages: vec![ChatMessage {
                        id: ChatMessage::new_id(),
                        name: speaker_display,
                        is_user: false,
                        is_system: false,
                        send_date: json!(current_time_ms()),
                        mes: opening.clone(),
                        extra: json!({ "speaker_id": speaker_id }),
                        swipes: vec![opening.clone()],
                        swipe_id: 0,
                        swipe_info: Vec::new(),
                    }],
                    ..Default::default()
                };
                // 采用时就把地点和在场者写进场景状态，首轮生成不必
                // 再从自然语言里猜；后续用户仍可在后台编辑覆盖。
                // 时间不进入场景：叙事面只保留地点、在场和最近事件。
                chat.set_scene_state(&SceneState {
                    location: if scene_place.trim().is_empty() {
                        scene_text.clone()
                    } else {
                        scene_place.clone()
                    },
                    present: members.clone(),
                    notes: scenario_text.clone(),
                    updated_at_ms: current_time_ms(),
                    ..Default::default()
                });
                store
                    .save_group_chat(&saved.id, "opening", &chat)
                    .map_err(ApiError::from_store)?;
            }
            scene_rows.push(json!({
                "id": saved.id,
                "name": scene_name,
                "group_name": saved.name,
                "members": members.len(),
                "mode": scene_mode,
                "unit": scene_unit,
                "place": scene_place,
                "time": scene_time,
                "entry": scene_entry,
                "exit": scene_exit,
                "starter": is_starter,
            }));
        }
        if starter_scene_id.is_none() {
            starter_scene_id = scene_rows
                .first()
                .and_then(|row| row.get("id"))
                .and_then(Value::as_str)
                .map(str::to_string);
        }
        store
            .save_world(&world_name, &book)
            .map_err(ApiError::from_store)?;

        let value = json!({
            "ok": true,
            "world": world_name,
            "book": book_name,
            "entries": book.entries.len(),
            "characters": character_rows,
            "scenes": scene_rows,
            "starter": starter_scene_id,
            "chapter_index": chapter_index,
            "append": is_append,
            "source_hash": source_hash,
        });
        // 章节记录是采用事务的一部分：写不进去就回滚资产，避免出现
        // “资产已采用但没有 undo 记录”的半成功状态。
        if let Some(project_id) = project_id.as_deref() {
            record_novel_chapter(
                store,
                project_id,
                &value,
                &world_name,
                chapter_index,
                &title,
                &source_hash,
                source_chars,
                world_before.as_ref(),
                &created_groups,
                &created_characters,
                &created_actors,
                &actor_world_before,
            )
            .map_err(|error| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("章节记录写入失败，已回滚本次采用：{error}"),
                )
            })?;
        }
        Ok(value)
    })();

    match result {
        Ok(value) => Ok(Json(value)),
        Err(err) => {
            if let Err(rollback_error) = rollback_novel_adopt(
                store,
                &world_name,
                is_append,
                world_before.as_ref(),
                &created_groups,
                &created_characters,
                &created_actors,
                &actor_world_before,
            ) {
                return Err(ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("{}；回滚未完成：{rollback_error}", err.message()),
                ));
            }
            Err(err)
        }
    }
}

/// 撤销一次未完成的采用。新建世界删除全部本轮资产；追加章节恢复世界书
/// 快照，并把复用角色的 world_id 改回采用前的值。
#[allow(clippy::too_many_arguments)]
fn rollback_novel_adopt(
    store: &dimworld_store::Store,
    world: &str,
    is_append: bool,
    world_before: Option<&dimworld_domain::WorldInfoBook>,
    created_groups: &[String],
    created_characters: &[String],
    created_actors: &[String],
    actor_world_before: &[(String, Option<String>)],
) -> Result<(), String> {
    let mut errors = Vec::new();
    for (actor_id, previous_world) in actor_world_before.iter().rev() {
        match store.load_actor(actor_id) {
            Ok(mut actor) => {
                actor.world_id = previous_world.clone();
                if let Err(error) = store.save_actor(&actor) {
                    errors.push(format!("恢复角色 {actor_id} 的世界失败：{error}"));
                }
            }
            Err(error) => errors.push(format!("回滚时读取角色 {actor_id} 失败：{error}")),
        }
    }
    for group_id in created_groups.iter().rev() {
        if let Err(error) = store.delete_group(group_id) {
            errors.push(format!("删除场景 {group_id} 失败：{error}"));
        }
    }
    for actor_id in created_actors.iter().rev() {
        if let Err(error) = store.delete_actor(actor_id) {
            errors.push(format!("删除 Actor {actor_id} 失败：{error}"));
        }
    }
    for character_id in created_characters.iter().rev() {
        if let Err(error) = store.delete_character(character_id) {
            errors.push(format!("删除角色 {character_id} 失败：{error}"));
        }
    }
    if is_append {
        if let Some(before) = world_before
            && let Err(error) = store.save_world(world, before)
        {
            errors.push(format!("恢复世界 {world} 失败：{error}"));
        }
    } else if let Err(error) = store.delete_world(world) {
        errors.push(format!("删除世界 {world} 失败：{error}"));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("；"))
    }
}

/// 对单章执行采用时的逆操作：追加章节恢复世界书快照，新世界则删除。
/// 撤销多章时从最新一章往前逐条执行，保证快照链不会倒序覆盖。
fn apply_chapter_undo(store: &dimworld_store::Store, chapter: &Value) -> Result<Value, ApiError> {
    let undo = chapter
        .get("undo")
        .filter(|value| value.is_object())
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                "这一章是旧版本采用的，没有撤销快照；只能手动删除资产",
            )
        })?;
    let world = chapter
        .get("world")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| ApiError::new(StatusCode::CONFLICT, "章节记录缺少世界名"))?;
    let is_append = undo.get("append").and_then(Value::as_bool).unwrap_or(false);

    if is_append {
        let before = undo
            .get("world_before")
            .filter(|value| value.is_object())
            .ok_or_else(|| ApiError::new(StatusCode::CONFLICT, "章节缺少追加前的世界书快照"))?;
        let book: dimworld_domain::WorldInfoBook =
            serde_json::from_value(before.clone()).map_err(|err| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("世界书快照损坏：{err}"),
                )
            })?;
        store
            .save_world(&world, &book)
            .map_err(ApiError::from_store)?;
    } else {
        let _ = store.delete_world(&world);
    }

    let ids = |key: &str| -> Vec<String> {
        undo.get(key)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    for group_id in ids("created_groups").iter().rev() {
        let _ = store.delete_group(group_id);
    }
    for actor_id in ids("created_actors").iter().rev() {
        let _ = store.delete_actor(actor_id);
    }
    for character_id in ids("created_characters").iter().rev() {
        let _ = store.delete_character(character_id);
    }
    // 追加时复用的跨世界角色，恢复它原来的世界归属。
    if let Some(rows) = undo.get("actor_world_before").and_then(Value::as_array) {
        for row in rows {
            let Some(id) = row.get("id").and_then(Value::as_str) else {
                continue;
            };
            if let Ok(mut actor) = store.load_actor(id) {
                actor.world_id = row
                    .get("world_id")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let _ = store.save_actor(&actor);
            }
        }
    }

    Ok(json!({
        "index": chapter.get("index").cloned().unwrap_or(Value::Null),
        "title": chapter.get("title").cloned().unwrap_or(Value::Null),
        "world": world,
        "append": is_append,
    }))
}

pub(crate) async fn undo_adopt(
    State(state): State<Arc<ApiState>>,
    Path(project_id): Path<String>,
    Json(body): Json<NovelUndoRequest>,
) -> Result<Json<Value>, ApiError> {
    let store = &state.engine.store;
    let mut project = store
        .load_novel_project(&project_id)
        .map_err(ApiError::from_store)?;
    let mut chapters: Vec<Value> = project
        .get("chapters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    chapters.sort_by_key(|chapter| chapter.get("index").and_then(Value::as_u64).unwrap_or(0));
    if chapters.is_empty() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "这个项目还没有采用过章节",
        ));
    }
    let target_index = match body.chapter_index {
        Some(index) => index,
        None => chapters
            .iter()
            .filter_map(|chapter| chapter.get("index").and_then(Value::as_u64))
            .max()
            .unwrap_or(chapters.len() as u64) as u32,
    };
    let position = chapters
        .iter()
        .position(|chapter| {
            chapter.get("index").and_then(Value::as_u64) == Some(target_index as u64)
        })
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::NOT_FOUND,
                format!("项目里没有第 {target_index} 章"),
            )
        })?;
    // 章节撤销是有顺序的快照链：撤销第 N 章必须先把 N 之后的章节按
    // 逆序撤回。这样用户既能撤销最后一章，也能一次退回到任意早章节。
    let targets = &chapters[position..];
    for chapter in targets {
        let undo = chapter
            .get("undo")
            .filter(|value| value.is_object())
            .ok_or_else(|| {
                ApiError::new(
                    StatusCode::CONFLICT,
                    format!(
                        "第 {} 章是旧版本采用的，没有撤销快照；请先手动删除这一章及之后的资产",
                        chapter
                            .get("index")
                            .and_then(Value::as_u64)
                            .unwrap_or_default()
                    ),
                )
            })?;
        if undo.get("append").and_then(Value::as_bool).unwrap_or(false)
            && !undo
                .get("world_before")
                .is_some_and(|value| value.is_object())
        {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "章节缺少追加前的世界书快照，无法撤销",
            ));
        }
    }
    let mut undone_chapters = Vec::with_capacity(targets.len());
    for chapter in targets.iter().rev() {
        undone_chapters.push(apply_chapter_undo(store, chapter)?);
    }
    undone_chapters.reverse();
    let target = undone_chapters
        .first()
        .cloned()
        .unwrap_or_else(|| json!({}));
    chapters.truncate(position);
    chapters.sort_by_key(|item| item.get("index").and_then(Value::as_u64).unwrap_or(0));
    project["chapters"] = Value::Array(chapters.clone());
    project["updated_at_ms"] = json!(current_time_ms());
    if let Some(last) = chapters.last() {
        project["adopted_world"] = last.get("world").cloned().unwrap_or(Value::Null);
    } else {
        project["adopted_world"] = Value::Null;
    }
    store
        .save_novel_project(&project_id, &project)
        .map_err(ApiError::from_store)?;
    Ok(Json(json!({
        "ok": true,
        "undone": target,
        "undone_chapters": undone_chapters,
        "remaining_chapters": chapters.len(),
    })))
}

pub(crate) async fn list_projects(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<Value>, ApiError> {
    let projects = state
        .engine
        .store
        .list_novel_projects()
        .map_err(ApiError::from_store)?;
    let rows: Vec<Value> = projects
        .into_iter()
        .map(|project| {
            let chapters = project
                .get("chapters")
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or(0);
            json!({
                "id": project.get("id").cloned().unwrap_or(Value::Null),
                "title": project.get("title").cloned().unwrap_or(Value::Null),
                "updated_at_ms": project.get("updated_at_ms").cloned().unwrap_or(Value::Null),
                "adopted_world": project.get("adopted_world").cloned().unwrap_or(Value::Null),
                "chapter_count": chapters,
                "source_chars": project.get("source_chars").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    Ok(Json(json!({ "projects": rows })))
}

pub(crate) async fn search_projects(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<NovelSearchQuery>,
) -> Result<Json<Value>, ApiError> {
    let raw_query = query.q.trim();
    if raw_query.is_empty() {
        return Ok(Json(json!({ "query": "", "count": 0, "results": [] })));
    }
    let needle = raw_query.to_lowercase();
    let limit = query.limit.unwrap_or(20).clamp(1, 50);
    let projects = state
        .engine
        .store
        .list_novel_projects()
        .map_err(ApiError::from_store)?;
    let mut results: Vec<Value> = projects
        .iter()
        .filter_map(|project| project_search_hit(project, &needle))
        .collect();
    results.extend(project_source_search_hits(&state, &projects, &needle));
    results.sort_by(|a, b| {
        b.get("score")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .cmp(&a.get("score").and_then(Value::as_i64).unwrap_or(0))
    });
    results.truncate(limit);
    Ok(Json(json!({
        "query": raw_query,
        "count": results.len(),
        "results": results,
    })))
}

fn project_search_hit(project: &Value, needle: &str) -> Option<Value> {
    let title = string_field(project, "title");
    let mut candidates = Vec::new();
    push_search_candidate(&mut candidates, "书名", title.clone(), 100, None, None);
    if let Some(draft) = project.get("draft") {
        push_search_candidate(
            &mut candidates,
            "简介",
            string_field(draft, "logline"),
            80,
            None,
            None,
        );
        if let Some(entries) = draft.pointer("/world/entries").and_then(Value::as_array) {
            for entry in entries {
                let comment = string_field(entry, "comment");
                let label = if comment.is_empty() {
                    "世界书".to_string()
                } else {
                    format!("世界书·{comment}")
                };
                push_search_candidate(
                    &mut candidates,
                    label,
                    format!("{comment} {}", string_field(entry, "content")),
                    70,
                    None,
                    None,
                );
            }
        }
        if let Some(outline) = draft.get("outline").and_then(Value::as_array) {
            for act in outline {
                let label = format!(
                    "大纲·{}",
                    [string_field(act, "act"), string_field(act, "title")]
                        .into_iter()
                        .filter(|value| !value.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ")
                );
                let summary = string_field(act, "summary");
                let beats = joined_text(act.get("beats"));
                push_search_candidate(
                    &mut candidates,
                    label,
                    format!("{summary} {beats}"),
                    60,
                    None,
                    None,
                );
            }
        }
        if let Some(characters) = draft.get("characters").and_then(Value::as_array) {
            for character in characters {
                let name = string_field(character, "name");
                let text = [
                    "tagline",
                    "description",
                    "personality",
                    "scenario",
                    "first_mes",
                ]
                .into_iter()
                .map(|field| string_field(character, field))
                .filter(|value| !value.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
                push_search_candidate(
                    &mut candidates,
                    format!("角色·{name}"),
                    format!("{name} {text}"),
                    65,
                    None,
                    None,
                );
            }
        }
        if let Some(scenes) = draft.get("scenes").and_then(Value::as_array) {
            for scene in scenes {
                let name = string_field(scene, "name");
                let text = ["scene", "goal", "opening", "entry", "exit"]
                    .into_iter()
                    .map(|field| string_field(scene, field))
                    .filter(|value| !value.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                push_search_candidate(
                    &mut candidates,
                    format!("场景·{name}"),
                    format!("{name} {text}"),
                    65,
                    None,
                    None,
                );
            }
        }
    }
    for (index, chapter) in project
        .get("chapters")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let chapter_title = string_field(chapter, "title");
        let chapter_index = chapter
            .get("index")
            .and_then(Value::as_u64)
            .unwrap_or((index + 1) as u64);
        push_search_candidate(
            &mut candidates,
            "章节标题",
            chapter_title.clone(),
            50,
            Some(chapter_index),
            Some(chapter_title),
        );
    }
    for candidate in candidates {
        let Some(snippet) = snippet_for_query(&candidate.text, needle) else {
            continue;
        };
        return Some(json!({
            "project_id": project.get("id").cloned().unwrap_or(Value::Null),
            "title": title,
            "matched_in": candidate.label,
            "snippet": snippet,
            "score": candidate.score,
            "chapter_index": candidate.chapter_index,
            "chapter_title": candidate.chapter_title,
            "updated_at_ms": project.get("updated_at_ms").cloned().unwrap_or(Value::Null),
        }));
    }
    None
}

fn project_source_search_hits(
    state: &Arc<ApiState>,
    projects: &[Value],
    needle: &str,
) -> Vec<Value> {
    let mut owners: HashMap<String, (String, String, u64, String)> = HashMap::new();
    for project in projects {
        let project_id = string_field(project, "id");
        let title = string_field(project, "title");
        for (index, chapter) in project
            .get("chapters")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            let Some(hash) = chapter.get("source_hash").and_then(Value::as_str) else {
                continue;
            };
            let chapter_index = chapter
                .get("index")
                .and_then(Value::as_u64)
                .unwrap_or((index + 1) as u64);
            let chapter_title = string_field(chapter, "title");
            owners.insert(
                hash.to_string(),
                (
                    project_id.clone(),
                    title.clone(),
                    chapter_index,
                    chapter_title,
                ),
            );
        }
    }
    let Ok(sources) = state.engine.store.list_novel_sources() else {
        return Vec::new();
    };
    let mut hits = Vec::new();
    for meta in sources {
        let Some(hash) = meta.get("hash").and_then(Value::as_str) else {
            continue;
        };
        let Ok(text) = state.engine.store.read_novel_source_text(hash) else {
            continue;
        };
        let Some(snippet) = snippet_for_query(&text, needle) else {
            continue;
        };
        let owner = owners.get(hash);
        let project_id = owner.map(|(id, _, _, _)| json!(id)).unwrap_or(Value::Null);
        let title = owner
            .map(|(_, title, _, _)| title.clone())
            .filter(|value| !value.is_empty())
            .or_else(|| {
                meta.get("book_title")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .or_else(|| {
                meta.get("title")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "未命名小说".to_string());
        let chapter_index = owner
            .map(|(_, _, index, _)| json!(index))
            .or_else(|| meta.get("chapter_index").cloned())
            .unwrap_or(Value::Null);
        let chapter_title = owner
            .map(|(_, _, _, title)| title.clone())
            .filter(|value| !value.is_empty())
            .or_else(|| {
                meta.get("chapter_title")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default();
        hits.push(json!({
            "project_id": project_id,
            "title": title,
            "matched_in": "章节正文",
            "snippet": snippet,
            "score": 58,
            "chapter_index": chapter_index,
            "chapter_title": chapter_title,
            "source_hash": hash,
            "updated_at_ms": meta.get("indexed_at_ms").cloned().unwrap_or(Value::Null),
        }));
    }
    hits
}

struct SearchCandidate {
    label: String,
    text: String,
    score: i64,
    chapter_index: Option<u64>,
    chapter_title: Option<String>,
}

fn push_search_candidate(
    candidates: &mut Vec<SearchCandidate>,
    label: impl Into<String>,
    text: impl Into<String>,
    score: i64,
    chapter_index: Option<u64>,
    chapter_title: Option<String>,
) {
    let text = text.into();
    if text.trim().is_empty() {
        return;
    }
    candidates.push(SearchCandidate {
        label: label.into(),
        text,
        score,
        chapter_index,
        chapter_title,
    });
}

fn joined_text(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}

fn snippet_for_query(text: &str, needle: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let byte_index = lower.find(needle)?;
    let char_index = text[..byte_index].chars().count();
    let total = text.chars().count();
    let needle_chars = needle.chars().count();
    let start = char_index.saturating_sub(36);
    let end = (char_index + needle_chars + 72).min(total);
    let mut snippet: String = text.chars().skip(start).take(end - start).collect();
    snippet = snippet.split_whitespace().collect::<Vec<_>>().join(" ");
    if start > 0 {
        snippet = format!("…{snippet}");
    }
    if end < total {
        snippet.push('…');
    }
    Some(snippet)
}

pub(crate) async fn index_book(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<NovelBookIndexRequest>,
) -> Result<Json<Value>, ApiError> {
    let text = normalize_text(&body.novel);
    let total_chars = text.chars().count();
    if total_chars < 200 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "小说正文太短：至少 200 字",
        ));
    }
    if total_chars > MAX_WHOLE_BOOK_CHARS {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            format!(
                "整本正文 {} 字，超过 {} 字上限；请先拆成多个文件",
                total_chars, MAX_WHOLE_BOOK_CHARS
            ),
        ));
    }
    let title = if !body.title.trim().is_empty() {
        body.title.trim().to_string()
    } else {
        guess_title(&text)
    };
    let chapters = split_whole_book(&text);
    if chapters.len() > MAX_WHOLE_BOOK_CHAPTERS {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            format!(
                "拆出 {} 章，超过 {} 章索引上限；请按卷拆成多个文件",
                chapters.len(),
                MAX_WHOLE_BOOK_CHAPTERS
            ),
        ));
    }
    let indexed_at_ms = current_time_ms();
    let mut rows = Vec::with_capacity(chapters.len());
    let mut longest_chars = 0usize;
    let mut shortest_chars = usize::MAX;
    for (index, (chapter_title, chapter_text)) in chapters.into_iter().enumerate() {
        let chars = chapter_text.chars().count();
        longest_chars = longest_chars.max(chars);
        shortest_chars = shortest_chars.min(chars);
        let hash = sha256_hex(&chapter_text);
        let preview = chapter_preview(&chapter_text, 120);
        let chapter_index = index + 1;
        state
            .engine
            .store
            .save_novel_source(
                &hash,
                &json!({
                    "title": title,
                    "book_title": title,
                    "chapter_title": chapter_title,
                    "chapter_index": chapter_index,
                    "preview": preview,
                    "indexed_at_ms": indexed_at_ms,
                }),
                &chapter_text,
            )
            .map_err(ApiError::from_store)?;
        rows.push(json!({
            "index": chapter_index,
            "title": chapter_title,
            "chars": chars,
            "source_hash": hash,
            "preview": preview,
        }));
    }
    if shortest_chars == usize::MAX {
        shortest_chars = 0;
    }
    Ok(Json(json!({
        "ok": true,
        "title": title,
        "total_chars": total_chars,
        "chapter_count": rows.len(),
        "indexed_at_ms": indexed_at_ms,
        "stats": {
            "longest_chars": longest_chars,
            "shortest_chars": shortest_chars,
            "dialogue_ratio": dialogue_ratio(&text),
        },
        "chapters": rows,
    })))
}

pub(crate) async fn get_source(
    State(state): State<Arc<ApiState>>,
    Path(hash): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let source = state
        .engine
        .store
        .load_novel_source(&hash)
        .map_err(ApiError::from_store)?;
    Ok(Json(source))
}

fn sha256_hex(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn chapter_preview(text: &str, limit: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut preview: String = flat.chars().take(limit).collect();
    if flat.chars().count() > limit {
        preview.push('…');
    }
    preview
}

fn dialogue_ratio(text: &str) -> f64 {
    let mut inside = false;
    let mut quoted = 0usize;
    let mut total = 0usize;
    for ch in text.chars() {
        if ch.is_whitespace() {
            continue;
        }
        total += 1;
        match ch {
            '“' => {
                inside = true;
                quoted += 1;
            }
            '”' => {
                if inside {
                    quoted += 1;
                }
                inside = false;
            }
            '"' => {
                inside = !inside;
                quoted += 1;
            }
            _ => {
                if inside {
                    quoted += 1;
                }
            }
        }
    }
    if total == 0 {
        0.0
    } else {
        (quoted as f64 * 100.0 / total as f64).round() / 100.0
    }
}

fn is_chapter_heading(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 48 {
        return false;
    }
    if trimmed.starts_with('#') {
        return !trimmed.trim_start_matches('#').trim().is_empty();
    }
    if !(trimmed.starts_with('第') || trimmed.starts_with('卷')) {
        return false;
    }
    if trimmed.contains('。') || trimmed.contains('！') || trimmed.contains('？') {
        return false;
    }
    let chars = trimmed.chars().count();
    chars <= 32
        && (trimmed.contains('章')
            || trimmed.contains('回')
            || trimmed.contains('节')
            || trimmed.contains('卷')
            || trimmed.contains('部'))
}

fn clean_chapter_heading(line: &str) -> String {
    let trimmed = line.trim().trim_start_matches('#').trim();
    if trimmed.is_empty() {
        "未命名章节".to_string()
    } else {
        trimmed.chars().take(80).collect()
    }
}

fn split_whole_book(text: &str) -> Vec<(String, String)> {
    let mut raw: Vec<(String, String)> = Vec::new();
    let mut current_title: Option<String> = None;
    let mut buf = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if is_chapter_heading(trimmed) {
            if !buf.trim().is_empty() {
                let title = current_title.take().unwrap_or_else(|| "序章".to_string());
                raw.push((title, buf.trim().to_string()));
                buf.clear();
            }
            current_title = Some(clean_chapter_heading(trimmed));
            buf.push_str(line.trim_end());
            buf.push('\n');
        } else {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    if !buf.trim().is_empty() {
        let title = current_title.take().unwrap_or_else(|| "正文".to_string());
        raw.push((title, buf.trim().to_string()));
    }
    if raw.is_empty() {
        raw.push(("正文".to_string(), text.trim().to_string()));
    }
    let mut out = Vec::new();
    for (title, body) in raw {
        let chunks = split_long_text(&body, MAX_CHAPTER_CHARS);
        let count = chunks.len();
        for (index, chunk) in chunks.into_iter().enumerate() {
            let chapter_title = if count == 1 {
                title.clone()
            } else {
                format!("{}（{}/{}）", title, index + 1, count)
            };
            out.push((chapter_title, chunk));
        }
    }
    out
}

fn split_long_text(text: &str, limit: usize) -> Vec<String> {
    let limit = limit.max(1);
    let mut out = Vec::new();
    let mut current = String::new();
    let mut current_chars = 0usize;
    for line in text.lines() {
        let line_chars = line.chars().count();
        if line_chars > limit {
            let chars: Vec<char> = line.chars().collect();
            let mut start = 0;
            if !current.trim().is_empty() {
                let room = limit.saturating_sub(current_chars + 1);
                if room > 0 {
                    let take = room.min(chars.len());
                    current.push('\n');
                    current.extend(chars[..take].iter().copied());
                    start = take;
                }
                out.push(current.trim().to_string());
                current.clear();
                current_chars = 0;
            }
            while start < chars.len() {
                let end = (start + limit).min(chars.len());
                out.push(chars[start..end].iter().collect());
                start = end;
            }
            continue;
        }
        let extra = if current.is_empty() {
            line_chars
        } else {
            line_chars + 1
        };
        if current_chars + extra > limit && !current.trim().is_empty() {
            out.push(current.trim().to_string());
            current.clear();
            current_chars = 0;
        }
        if !current.is_empty() {
            current.push('\n');
            current_chars += 1;
        }
        current.push_str(line);
        current_chars += line_chars;
    }
    if !current.trim().is_empty() {
        out.push(current.trim().to_string());
    }
    if out.is_empty() {
        out.push(text.trim().chars().take(limit).collect());
    }
    out
}

pub(crate) async fn get_project(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let project = state
        .engine
        .store
        .load_novel_project(&id)
        .map_err(ApiError::from_store)?;
    Ok(Json(project))
}

pub(crate) async fn save_project(
    State(state): State<Arc<ApiState>>,
    Json(mut body): Json<NovelProjectSaveRequest>,
) -> Result<Json<Value>, ApiError> {
    normalize_value_text(&mut body.draft);
    let now = current_time_ms();
    let id = body
        .id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("novel-{now}-{}", uuid::Uuid::new_v4().simple()));
    let mut project = state
        .engine
        .store
        .load_novel_project(&id)
        .unwrap_or_else(|_| json!({ "id": id, "created_at_ms": now }));
    let created_at = project
        .get("created_at_ms")
        .and_then(Value::as_u64)
        .unwrap_or(now);
    let title = body
        .draft
        .pointer("/world/book_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| string_field(&body.draft, "title"));
    let previous_draft = project.get("draft").cloned();
    let mut versions = project
        .get("versions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if let Some(previous) = previous_draft
        && previous != body.draft
    {
        versions.push(json!({
            "saved_at_ms": now,
            "note": body.note.clone().unwrap_or_else(|| "更新".into()),
            "draft": previous,
        }));
        while versions.len() > 8 {
            versions.remove(0);
        }
    }
    project["id"] = json!(id);
    project["title"] = json!(title);
    project["draft"] = body.draft;
    project["versions"] = Value::Array(versions);
    project["created_at_ms"] = json!(created_at);
    project["updated_at_ms"] = json!(now);
    if let Some(world) = body.adopted_world.filter(|value| !value.trim().is_empty()) {
        project["adopted_world"] = json!(world);
    }
    if let Some(review_state) = body.review_state {
        let Some(map) = review_state.as_object() else {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "review_state 必须是对象",
            ));
        };
        for (key, value) in map {
            if key.trim().is_empty() || !matches!(value.as_str(), Some("accepted" | "ignored")) {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "review_state 的值只能是 accepted 或 ignored",
                ));
            }
        }
        project["review_state"] = review_state;
    }
    state
        .engine
        .store
        .save_novel_project(&id, &project)
        .map_err(ApiError::from_store)?;
    Ok(Json(json!({
        "ok": true,
        "id": id,
        "title": project.get("title").cloned().unwrap_or(Value::Null),
        "updated_at_ms": now,
    })))
}

pub(crate) async fn restore_project(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<NovelProjectRestoreRequest>,
) -> Result<Json<Value>, ApiError> {
    let mut project = state
        .engine
        .store
        .load_novel_project(&id)
        .map_err(ApiError::from_store)?;
    let mut versions = project
        .get("versions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if versions.is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "这个项目还没有可回滚的版本",
        ));
    }
    let index = body.version.unwrap_or(versions.len() - 1);
    let selected = versions
        .get(index)
        .and_then(|version| version.get("draft"))
        .cloned()
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "版本下标越界"))?;
    let now = current_time_ms();
    let current = project.get("draft").cloned().unwrap_or(Value::Null);
    if current != selected {
        versions.push(json!({
            "saved_at_ms": now,
            "note": "回滚前自动保存",
            "draft": current,
        }));
        while versions.len() > 8 {
            versions.remove(0);
        }
    }
    project["draft"] = selected.clone();
    project["versions"] = Value::Array(versions);
    project["updated_at_ms"] = json!(now);
    if let Some(title) = selected
        .pointer("/world/book_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        project["title"] = json!(title);
    }
    state
        .engine
        .store
        .save_novel_project(&id, &project)
        .map_err(ApiError::from_store)?;
    Ok(Json(project))
}

pub(crate) async fn delete_project(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state
        .engine
        .store
        .delete_novel_project(&id)
        .map_err(ApiError::from_store)?;
    Ok(Json(json!({ "ok": true })))
}

/// 本场沉淀第一步：只分析当前群会话，返回“有证据的新事实”候选，不写世界书。
pub(crate) async fn distill_scene(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<NovelDistillRequest>,
) -> Result<Json<Value>, ApiError> {
    let store = &state.engine.store;
    let group = store.load_group(&id).map_err(ApiError::from_store)?;
    if group.metadata.pointer("/novel").is_none() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "这个场景不是小说导入生成的，不能做本场沉淀",
        ));
    }
    let world = group
        .world_id
        .clone()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "当前场景没有绑定世界"))?;
    let chats = store.list_group_chats(&id).map_err(ApiError::from_store)?;
    let chat_id = body
        .chat_id
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| chats.first().cloned())
        .ok_or_else(|| {
            ApiError::new(StatusCode::BAD_REQUEST, "当前场景还没有会话，先开演再沉淀")
        })?;
    let chat = store
        .load_group_chat(&id, &chat_id)
        .map_err(ApiError::from_store)?;
    let transcript = novel_scene_transcript(&chat, 32, 12_000);
    if transcript.trim().is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "这一场还没有可沉淀的对话",
        ));
    }
    let book = store.load_world(&world).map_err(ApiError::from_store)?;
    let existing: Vec<String> = book
        .entries
        .values()
        .take(30)
        .map(|entry| format!("{}：{}", entry.comment, clip_text(&entry.content, 100)))
        .collect();
    let messages = novel_distill_messages(&group, &world, &existing, &transcript);
    let parsed = run_json_stage(
        &state,
        messages,
        4096,
        0.2,
        Duration::from_secs(180),
        "本场沉淀",
    )
    .await
    .ok_or_else(|| ApiError::new(StatusCode::BAD_GATEWAY, "沉淀分析没有返回可用 JSON"))?;
    let (entries, dropped) = normalize_fact_entries(&parsed);
    Ok(Json(json!({
        "world": world,
        "chat_id": chat_id,
        "entries": entries,
        "count": entries.len(),
        "dropped": dropped,
    })))
}

/// 本场沉淀第二步：用户确认后，把候选事实合并进世界书。
pub(crate) async fn apply_scene_facts(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<NovelFactApplyRequest>,
) -> Result<Json<Value>, ApiError> {
    let store = &state.engine.store;
    let mut group = store.load_group(&id).map_err(ApiError::from_store)?;
    if group.metadata.pointer("/novel").is_none() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "这个场景不是小说导入生成的，不能回写世界书",
        ));
    }
    let world = group
        .world_id
        .clone()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "当前场景没有绑定世界"))?;
    let mut book = store.load_world(&world).map_err(ApiError::from_store)?;
    let now = current_time_ms();
    let chapter = group
        .metadata
        .pointer("/novel/chapter_index")
        .cloned()
        .unwrap_or(Value::Null);
    let mut added = 0;
    let mut updated = 0;
    for mut item in body.entries.into_iter().take(12) {
        item.content = item.content.trim().to_string();
        item.evidence = item.evidence.trim().to_string();
        item.comment = item.comment.trim().to_string();
        if item.content.is_empty() || item.evidence.is_empty() {
            continue;
        }
        if item.comment.is_empty() {
            item.comment = clip_text(&item.content, 24);
        }
        item.keys = item
            .keys
            .into_iter()
            .map(|key| key.trim().to_string())
            .filter(|key| !key.is_empty())
            .collect();
        if item.keys.is_empty() {
            item.keys.push(item.comment.clone());
        }
        let kind = if item.kind.trim().is_empty() {
            "event".to_string()
        } else {
            item.kind.trim().to_string()
        };
        if let Some(existing) = book
            .entries
            .values_mut()
            .find(|entry| entry.comment == item.comment)
        {
            if !existing.content.contains(&item.content) {
                existing.content = format!(
                    "{}\n【本场补充】{}",
                    existing.content.trim_end(),
                    item.content
                );
            }
            existing.extensions["novel"]["last_scene"] = json!(group.id);
            existing.extensions["novel"]["last_evidence"] = json!(item.evidence);
            existing.extensions["novel"]["updated_at_ms"] = json!(now);
            updated += 1;
            continue;
        }
        let uid = next_world_uid(&book);
        let mut entry = WorldInfoEntry {
            uid,
            key: item.keys,
            comment: item.comment.clone(),
            content: item.content.clone(),
            constant: item.constant,
            order: item.priority.unwrap_or(60).clamp(0, 100) * 10,
            position: json!(0),
            depth: 4,
            probability: 100,
            use_probability: true,
            ..Default::default()
        };
        entry.extensions = json!({
            "novel": {
                "kind": kind,
                "evidence": item.evidence,
                "priority": item.priority.unwrap_or(60).clamp(0, 100),
                "fact": true,
                "source_scene": group.id,
                "chapter_index": chapter,
                "added_at_ms": now
            }
        });
        book.entries.insert(uid.to_string(), entry);
        added += 1;
    }
    if added == 0 && updated == 0 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "没有可写入的事实：每条都需要 content、evidence 和触发词",
        ));
    }
    enforce_constant_cap(&mut book);
    store
        .save_world(&world, &book)
        .map_err(ApiError::from_store)?;
    group.metadata["novel"]["facts_synced_at_ms"] = json!(now);
    if let Some(message_count) = body.message_count {
        group.metadata["novel"]["facts_synced_message_count"] = json!(message_count);
    }
    store.save_group(&group).map_err(ApiError::from_store)?;
    Ok(Json(json!({
        "ok": true,
        "world": world,
        "added": added,
        "updated": updated,
        "total": book.entries.len(),
        "message_count": group.metadata["novel"]
            .get("facts_synced_message_count")
            .cloned()
            .unwrap_or(Value::Null),
    })))
}

fn novel_distill_messages(
    group: &Group,
    world: &str,
    existing: &[String],
    transcript: &str,
) -> Vec<InMessage> {
    let system = "你是文本世界的场记，只整理已经发生的事实。输出必须是 JSON，不要写解释。";
    let shape = json!({
        "entries": [{
            "comment": "条目名，优先复用已有世界书的 comment",
            "keys": ["触发词1", "触发词2"],
            "content": "只写这一场新增的事实，一到三句",
            "kind": "event|place|rule|item|faction|history|conflict|term",
            "evidence": "对话里的原句或直接概括，必须能指回原句",
            "priority": 60,
            "constant": false
        }]
    })
    .to_string();
    let user = format!(
        "世界：{world}\n当前场景：{}\n场景入口：{}\n场景出口：{}\n\n\
         已有世界书（不要重复，只写补充）：\n{}\n\n\
         本场对话：\n{transcript}\n\n\
         输出 JSON 形状：\n{shape}\n\n\
         规则：\n\
         1. 只提取对话中明确发生、能被原句支持的新事实；猜测、气氛和角色心理都不要写。\n\
         2. 每条必须填 evidence，引用对话原句或直接概括原句；没有证据的条目直接不要输出。\n\
         3. comment 尽量复用已有世界书条目；是补充时 comment 用原条目名，content 只写新增部分。\n\
         4. 最多 8 条；没有新事实就输出 {{\"entries\":[]}}。\n\
         5. 只输出 JSON。",
        group
            .scene_name
            .clone()
            .unwrap_or_else(|| group.name.clone()),
        group
            .metadata
            .pointer("/novel/entry")
            .and_then(Value::as_str)
            .unwrap_or(""),
        group
            .metadata
            .pointer("/novel/exit")
            .and_then(Value::as_str)
            .unwrap_or(""),
        if existing.is_empty() {
            "（暂无）".to_string()
        } else {
            existing.join("\n")
        }
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

fn normalize_fact_entries(value: &Value) -> (Vec<Value>, usize) {
    let rows = value
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut entries = Vec::new();
    let mut dropped = 0;
    for row in rows.into_iter().take(12) {
        let content = string_field(&row, "content").trim().to_string();
        let evidence = string_field(&row, "evidence").trim().to_string();
        if content.is_empty() || evidence.is_empty() {
            dropped += 1;
            continue;
        }
        let comment = string_field(&row, "comment").trim().to_string();
        let mut keys = array_field(&row, "keys")
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>();
        if keys.is_empty() {
            keys.push(if comment.is_empty() {
                clip_text(&content, 16)
            } else {
                comment.clone()
            });
        }
        entries.push(json!({
            "comment": if comment.is_empty() { clip_text(&content, 24) } else { comment },
            "keys": keys,
            "content": content,
            "kind": string_field(&row, "kind"),
            "evidence": evidence,
            "priority": row.get("priority").and_then(Value::as_i64).unwrap_or(60).clamp(0, 100),
            "constant": row.get("constant").and_then(Value::as_bool).unwrap_or(false),
        }));
        if entries.len() >= 8 {
            break;
        }
    }
    (entries, dropped)
}

fn novel_scene_transcript(chat: &ChatFile, limit: usize, max_chars: usize) -> String {
    let mut rows: Vec<String> = chat
        .messages
        .iter()
        .rev()
        .filter(|message| {
            !message.is_system
                && !message.is_hidden()
                && message.extra.get("visibility").and_then(Value::as_str) != Some("private")
                && !message.mes.trim().is_empty()
        })
        .take(limit)
        .map(|message| {
            let who = if message.is_user {
                "用户"
            } else {
                message.name.as_str()
            };
            format!("{who}：{}", message.mes.trim())
        })
        .collect();
    rows.reverse();
    let mut out = String::new();
    for row in rows {
        if out.chars().count() + row.chars().count() > max_chars {
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&row);
    }
    out
}

fn clip_text(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push('…');
    }
    out
}

fn next_world_uid(book: &WorldInfoBook) -> u64 {
    book.entries
        .keys()
        .filter_map(|key| key.parse::<u64>().ok())
        .max()
        .unwrap_or(999)
        .saturating_add(1)
}

/// 小说场景推进：把当前场景标成“已走完”，返回同一世界按章节/场景顺序
/// 排好的下一场。只提示，不自动替用户改剧情或切世界。
pub(crate) async fn next_novel_scene(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let store = &state.engine.store;
    let mut current = store.load_group(&id).map_err(ApiError::from_store)?;
    if current.metadata.pointer("/novel").is_none() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "这个场景不是小说导入生成的，没有章节顺序可推进",
        ));
    }
    let world = current
        .world_id
        .clone()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "当前场景没有绑定世界"))?;
    let mut groups: Vec<Group> = store
        .list_groups()
        .map_err(ApiError::from_store)?
        .into_iter()
        .filter(|group| group.world_id.as_deref() == Some(world.as_str()))
        .filter(|group| group.metadata.pointer("/novel").is_some())
        .collect();
    groups.sort_by_key(novel_scene_key);
    let position = groups
        .iter()
        .position(|group| group.id == id)
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "当前场景不在小说场景表里"))?;
    current.metadata["novel"]["completed_at_ms"] = json!(current_time_ms());
    store.save_group(&current).map_err(ApiError::from_store)?;
    let next = groups.get(position + 1).map(novel_scene_row);
    Ok(Json(json!({
        "world": world,
        "current": novel_scene_row(&current),
        "next": next,
        "position": position + 1,
        "total": groups.len(),
    })))
}

fn novel_scene_key(group: &Group) -> (u64, u64, String) {
    let novel = &group.metadata["novel"];
    (
        novel
            .get("chapter_index")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        novel
            .get("scene_index")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        group.name.clone(),
    )
}

fn novel_scene_row(group: &Group) -> Value {
    let novel = &group.metadata["novel"];
    json!({
        "id": group.id.clone(),
        "name": group.name.clone(),
        "title": group.scene_name.clone().unwrap_or_else(|| group.name.clone()),
        "world": group.world_id.clone(),
        "members": group.members.clone(),
        "chapter_index": novel.get("chapter_index").cloned().unwrap_or(Value::Null),
        "chapter_title": novel.get("chapter_title").cloned().unwrap_or(Value::Null),
        "scene_index": novel.get("scene_index").cloned().unwrap_or(Value::Null),
        "place": novel.get("place").cloned().unwrap_or(Value::Null),
        "entry": novel.get("entry").cloned().unwrap_or(Value::Null),
        "exit": novel.get("exit").cloned().unwrap_or(Value::Null),
        "goal": novel.get("goal").cloned().unwrap_or(Value::Null),
        "suggestion": novel_scene_suggestion(group),
        "completed_at_ms": novel.get("completed_at_ms").cloned().unwrap_or(Value::Null),
    })
}

/// 根据下一场已有的地点、目标、入场/退场条件拼出可直接开演的剧情提示。
/// 只复用导入时确定的设定，不让模型临时改剧情。
fn novel_scene_suggestion(group: &Group) -> String {
    let novel = &group.metadata["novel"];
    let text = |key: &str| {
        novel
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let title = group
        .scene_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(group.name.as_str());
    let mut parts = vec![format!("进入「{title}」。")];
    if let Some(place) = text("place") {
        parts.push(format!("地点：{place}。"));
    }
    if let Some(goal) = text("goal") {
        parts.push(format!("本场目标：{goal}"));
    }
    if let Some(entry) = text("entry") {
        parts.push(format!("开场切入：{entry}。"));
    }
    if let Some(exit) = text("exit") {
        parts.push(format!("结束信号：{exit}。"));
    }
    parts.join("")
}

fn build_book(draft: &Value) -> WorldInfoBook {
    let mut book = WorldInfoBook::default();
    let title = string_field(draft, "title");
    let logline = string_field(draft, "logline");
    let genre = string_list(draft, "genre").join(" / ");
    let mut order = 0i64;

    let mut intro_parts = Vec::new();
    if !title.trim().is_empty() {
        intro_parts.push(format!("作品：{}", title.trim()));
    }
    if !logline.trim().is_empty() {
        intro_parts.push(logline.trim().to_string());
    }
    if !genre.trim().is_empty() {
        intro_parts.push(format!("类型：{genre}"));
    }
    let intro = intro_parts.join("\n");
    if !intro.trim().is_empty() {
        let intro_keys = vec!["故事".to_string(), "世界".to_string(), "导语".to_string()];
        // 故事导语很重要，但不能把常驻条目挤到 3 条以上；没有名额时退回
        // 关键词触发，避免超过世界书上下文预算。
        let imported_constant_count = draft
            .get("world")
            .and_then(|world| world.get("entries"))
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .filter(|entry| {
                        entry
                            .get("constant")
                            .and_then(Value::as_bool)
                            .unwrap_or(false)
                    })
                    .count()
            })
            .unwrap_or(0);
        insert_entry(
            &mut book,
            &mut order,
            &intro_keys,
            "故事导语",
            &intro,
            imported_constant_count < 3,
        );
    }
    if let Some(entries) = draft
        .get("world")
        .and_then(|world| world.get("entries"))
        .and_then(Value::as_array)
    {
        for (index, entry) in entries.iter().enumerate() {
            let keys = entry_keys(entry);
            let secondary = entry_secondary_keys(entry);
            let content = string_field(entry, "content");
            let comment = string_field(entry, "comment");
            insert_world_entry(
                &mut book,
                &keys,
                &secondary,
                if comment.trim().is_empty() {
                    "小说设定"
                } else {
                    &comment
                },
                &content,
                entry
                    .get("constant")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                i64_field(entry, "priority").unwrap_or(50),
                &string_field(entry, "kind"),
                &string_field(entry, "evidence"),
                index,
            );
        }
    }
    let outline = outline_text(draft);
    if !outline.trim().is_empty() {
        let outline_keys = vec![
            "主线".to_string(),
            "大纲".to_string(),
            "剧情".to_string(),
            "任务".to_string(),
        ];
        insert_entry(
            &mut book,
            &mut order,
            &outline_keys,
            "主线大纲",
            &outline,
            false,
        );
    }
    book
}

fn outline_text(draft: &Value) -> String {
    let mut lines = Vec::new();
    for (index, act) in array_field(draft, "outline").iter().enumerate() {
        let act_name = string_field(act, "act");
        let title = string_field(act, "title");
        let summary = string_field(act, "summary");
        lines.push(format!(
            "{}. {} · {}：{}",
            index + 1,
            if act_name.is_empty() {
                format!("第{}幕", index + 1)
            } else {
                act_name
            },
            title,
            summary
        ));
        for beat in string_list(act, "beats") {
            lines.push(format!("   - {beat}"));
        }
    }
    lines.join("\n")
}

fn next_chapter_index(
    store: &dimworld_store::Store,
    world: &str,
    project_id: Option<&str>,
) -> Result<u32, ApiError> {
    let mut max_index = 0u32;
    if let Some(project_id) = project_id
        && let Ok(project) = store.load_novel_project(project_id)
        && let Some(chapters) = project.get("chapters").and_then(Value::as_array)
    {
        for chapter in chapters {
            if let Some(index) = chapter.get("index").and_then(Value::as_u64) {
                max_index = max_index.max(index as u32);
            }
        }
    }
    for group in store.list_groups().map_err(ApiError::from_store)? {
        if group.world_id.as_deref() != Some(world) {
            continue;
        }
        if let Some(index) = group
            .metadata
            .pointer("/novel/chapter_index")
            .and_then(Value::as_u64)
        {
            max_index = max_index.max(index as u32);
        }
    }
    Ok(max_index.saturating_add(1).max(1))
}

fn draft_source_hash(draft: &Value) -> String {
    let mut copy = draft.clone();
    if let Some(object) = copy.as_object_mut() {
        object.remove("meta");
    }
    let bytes = serde_json::to_vec(&copy).unwrap_or_default();
    format!("{:x}", Sha256::digest(bytes))
}

/// 追加章节时只合并“本章新增/变化”的世界书，不复制故事导语；同名同
/// 类型条目把新内容追加到旧条目，避免一个概念散成多条互相打架。
fn merge_chapter_book(
    book: &mut WorldInfoBook,
    draft: &Value,
    chapter_index: u32,
    source_hash: &str,
) -> Result<(), ApiError> {
    let chapter_book = build_book(draft);
    let mut next_uid = book
        .entries
        .keys()
        .filter_map(|key| key.parse::<u64>().ok())
        .max()
        .unwrap_or(999)
        .saturating_add(1);
    for entry in chapter_book.entries.values() {
        if entry.comment == "故事导语" {
            continue;
        }
        let mut candidate = entry.clone();
        candidate.uid = next_uid;
        next_uid = next_uid.saturating_add(1);
        if candidate.comment == "主线大纲" {
            candidate.comment = format!("第{chapter_index}章·主线大纲");
            candidate.order = 10;
        }
        let candidate_kind = candidate
            .extensions
            .pointer("/novel/kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if let Some(existing) = book.entries.values_mut().find(|existing| {
            existing.comment == candidate.comment
                && existing
                    .extensions
                    .pointer("/novel/kind")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    == candidate_kind
        }) {
            if existing.content.trim() != candidate.content.trim() {
                existing.content.push_str(&format!(
                    "\n\n【第{chapter_index}章补充】{}",
                    candidate.content.trim()
                ));
                if let Some(evidence) = candidate
                    .extensions
                    .pointer("/novel/evidence")
                    .and_then(Value::as_str)
                    && !evidence.trim().is_empty()
                {
                    existing.extensions["novel"]["evidence"] =
                        json!(format!("{evidence}（第{chapter_index}章）"));
                }
            }
            existing.constant |= candidate.constant;
            existing.extensions["novel"]["last_chapter"] = json!(chapter_index);
            continue;
        }
        if book
            .entries
            .values()
            .any(|existing| existing.comment == candidate.comment)
        {
            candidate.comment = format!("{}·第{}章", candidate.comment, chapter_index);
        }
        candidate.extensions["novel"]["chapter"] = json!(chapter_index);
        candidate.extensions["novel"]["source_hash"] = json!(source_hash);
        book.entries.insert(candidate.uid.to_string(), candidate);
    }
    enforce_constant_cap(book);
    Ok(())
}

fn enforce_constant_cap(book: &mut WorldInfoBook) {
    let mut constants: Vec<(String, i64)> = book
        .entries
        .iter()
        .filter(|(_, entry)| entry.constant)
        .map(|(key, entry)| (key.clone(), entry.order))
        .collect();
    constants.sort_by_key(|(_, order)| std::cmp::Reverse(*order));
    for (key, _) in constants.into_iter().skip(3) {
        if let Some(entry) = book.entries.get_mut(&key) {
            entry.constant = false;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn record_novel_chapter(
    store: &dimworld_store::Store,
    project_id: &str,
    result: &Value,
    world: &str,
    chapter_index: u32,
    title: &str,
    source_hash: &str,
    source_chars: u64,
    world_before: Option<&dimworld_domain::WorldInfoBook>,
    created_groups: &[String],
    created_characters: &[String],
    created_actors: &[String],
    actor_world_before: &[(String, Option<String>)],
) -> Result<(), dimworld_store::StoreError> {
    let now = current_time_ms();
    let mut project = store
        .load_novel_project(project_id)
        .unwrap_or_else(|_| json!({ "id": project_id, "created_at_ms": now }));
    let existing_created = project
        .get("created_at_ms")
        .and_then(Value::as_u64)
        .unwrap_or(now);
    let scene_ids: Vec<Value> = result
        .get("scenes")
        .and_then(Value::as_array)
        .map(|scenes| {
            scenes
                .iter()
                .filter_map(|scene| scene.get("id").and_then(Value::as_str))
                .map(|id| json!(id))
                .collect()
        })
        .unwrap_or_default();
    let undo_world_before = match world_before {
        Some(book) => serde_json::to_value(book)?,
        None => Value::Null,
    };
    let chapter = json!({
        "index": chapter_index,
        "title": title,
        "source_hash": source_hash,
        "source_chars": source_chars,
        "world": world,
        "starter": result.get("starter").cloned().unwrap_or(Value::Null),
        "scene_ids": scene_ids,
        "imported_at_ms": now,
        "undo": {
            "append": world_before.is_some(),
            "world_before": undo_world_before,
            "created_groups": created_groups,
            "created_characters": created_characters,
            "created_actors": created_actors,
            "actor_world_before": actor_world_before.iter().map(|(id, world)| json!({
                "id": id,
                "world_id": world,
            })).collect::<Vec<Value>>(),
        },
    });
    let mut chapters = project
        .get("chapters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    chapters.retain(|item| {
        item.get("index").and_then(Value::as_u64) != Some(chapter_index as u64)
            && item.get("source_hash").and_then(Value::as_str) != Some(source_hash)
    });
    chapters.push(chapter);
    chapters.sort_by_key(|item| item.get("index").and_then(Value::as_u64).unwrap_or(0));
    project["id"] = json!(project_id);
    if project
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
    {
        project["title"] = json!(title);
    }
    project["adopted_world"] = json!(world);
    project["chapters"] = Value::Array(chapters);
    project["source_chars"] = json!(source_chars);
    project["source_hash"] = json!(source_hash);
    project["created_at_ms"] = json!(existing_created);
    project["updated_at_ms"] = json!(now);
    store.save_novel_project(project_id, &project)
}

fn insert_entry(
    book: &mut WorldInfoBook,
    order: &mut i64,
    keys: &[String],
    comment: &str,
    content: &str,
    constant: bool,
) {
    if content.trim().is_empty() {
        return;
    }
    *order += 10;
    let uid = 1000 + book.entries.len() as u64;
    let entry = WorldInfoEntry {
        uid,
        key: keys.to_vec(),
        comment: comment.to_string(),
        content: content.to_string(),
        constant,
        order: *order,
        position: json!(0),
        depth: 4,
        probability: 100,
        use_probability: true,
        ..Default::default()
    };
    book.entries.insert(uid.to_string(), entry);
}

#[allow(clippy::too_many_arguments)]
fn insert_world_entry(
    book: &mut WorldInfoBook,
    keys: &[String],
    secondary: &[String],
    comment: &str,
    content: &str,
    constant: bool,
    priority: i64,
    kind: &str,
    evidence: &str,
    index: usize,
) {
    if content.trim().is_empty() {
        return;
    }
    let uid = 1000 + book.entries.len() as u64;
    let mut entry = WorldInfoEntry {
        uid,
        key: keys.to_vec(),
        keysecondary: secondary.to_vec(),
        comment: comment.to_string(),
        content: content.to_string(),
        constant,
        selective: !secondary.is_empty(),
        order: priority.clamp(0, 100) * 10 + index as i64,
        position: json!(0),
        depth: 4,
        probability: 100,
        use_probability: true,
        ..Default::default()
    };
    entry.extensions = json!({
        "novel": {
            "kind": kind,
            "evidence": evidence,
            "priority": priority.clamp(0, 100)
        }
    });
    book.entries.insert(uid.to_string(), entry);
}

fn unique_world_name(store: &dimworld_store::Store, base: &str) -> String {
    let clean = safe_id(base);
    let stem = if clean.is_empty() {
        "小说世界".to_string()
    } else {
        clean
    };
    let mut name = stem.clone();
    let mut index = 2;
    while store.world_exists(&name) {
        name = format!("{}-{}", stem, index);
        index += 1;
    }
    name
}

fn unique_group_name(store: &dimworld_store::Store, base: &str, index: usize) -> String {
    let clean = safe_id(base);
    let stem = if clean.is_empty() {
        format!("小说场景-{}", index + 1)
    } else {
        clean
    };
    let mut name = stem.clone();
    let mut suffix = 2;
    while store.load_group(&safe_id(&name)).is_ok() {
        name = format!("{}-{}", stem, suffix);
        suffix += 1;
    }
    name
}

fn unique_character_name(used: &mut HashSet<String>, base: &str) -> String {
    let name = if base.trim().is_empty() {
        "未命名角色".to_string()
    } else {
        base.trim().to_string()
    };
    if used.insert(name.clone()) {
        return name;
    }
    let mut index = 2;
    loop {
        let candidate = format!("{name}·{}", index);
        if used.insert(candidate.clone()) {
            return candidate;
        }
        index += 1;
    }
}

fn string_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn array_field<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn string_list(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
