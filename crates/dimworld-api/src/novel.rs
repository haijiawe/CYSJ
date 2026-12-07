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

const CHUNK_TIMEOUT: Duration = Duration::from_secs(240);
const FINAL_TIMEOUT: Duration = Duration::from_secs(420);
/// 一次只导入一章。整本不在这里灌，避免按全书规模烧 token。
const MAX_CHAPTER_CHARS: usize = 30_000;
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
    /// 审稿状态：{问题指纹: "ignored"}；只影响前端展示和“修复选中”，不改草稿正文。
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
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelRemixRequest {
    /// 已经导入的故事圣经；改编只在这个副本上改，不覆盖原稿。
    pub(crate) draft: Value,
    /// 用户自己的改编要求。不预设穿越、系统、重生等桥段。
    pub(crate) instruction: String,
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
    enrich_draft(&mut draft, source_chars, 1, instruction, issues.len());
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
    let source_hash = draft_source_hash(&body.draft);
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
                // 采用时就把地点、时段和在场者写进场景状态，首轮生成不必
                // 再从自然语言里猜；后续用户仍可在后台编辑覆盖。
                chat.set_scene_state(&SceneState {
                    time_of_day: scene_time.clone(),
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
        if !review_state.is_object() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "review_state 必须是对象",
            ));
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
    store.save_group(&group).map_err(ApiError::from_store)?;
    Ok(Json(json!({
        "ok": true,
        "world": world,
        "added": added,
        "updated": updated,
        "total": book.entries.len(),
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
        "entry": novel.get("entry").cloned().unwrap_or(Value::Null),
        "exit": novel.get("exit").cloned().unwrap_or(Value::Null),
        "completed_at_ms": novel.get("completed_at_ms").cloned().unwrap_or(Value::Null),
    })
}

fn normalize_text(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// 按章节标题切块；单章导入时通常只有一块，不做整本抽样。
fn split_chunks(text: &str, chunk_chars: usize, max_chunks: usize) -> Vec<String> {
    if max_chunks <= 1 {
        return vec![text.trim().to_string()];
    }
    let mut rough = Vec::new();
    let mut current = String::new();
    for line in text.lines() {
        let is_heading = line.trim_start().starts_with("第")
            && (line.contains('章') || line.contains('节') || line.contains('回'));
        if is_heading && current.chars().count() > chunk_chars / 3 {
            rough.push(current.trim().to_string());
            current.clear();
        }
        current.push_str(line);
        current.push('\n');
        if current.chars().count() >= chunk_chars {
            rough.push(current.trim().to_string());
            current.clear();
        }
    }
    if !current.trim().is_empty() {
        rough.push(current.trim().to_string());
    }
    if rough.len() <= max_chunks {
        return rough;
    }
    // 首尾必读，中间均匀抽样；章节标题和人物出场通常都在首尾。
    let mut picked = Vec::new();
    for index in 0..max_chunks {
        let at = if index == max_chunks - 1 {
            rough.len() - 1
        } else {
            index * (rough.len() - 1) / (max_chunks - 1)
        };
        picked.push(rough[at].clone());
    }
    picked
}

fn guess_title(text: &str) -> String {
    let first = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && line.chars().count() <= 40)
        .unwrap_or("小说世界");
    let cleaned = first.trim_matches(|c| c == '《' || c == '》' || c == '#' || c == ' ');
    if cleaned.is_empty() {
        "小说世界".into()
    } else {
        cleaned.chars().take(30).collect()
    }
}

fn chunk_messages(title: &str, chunk: &str, index: usize, total: usize) -> Vec<InMessage> {
    let system = "你是小说结构化编辑。只提取原文已经写出的信息，不补写、不改剧情走向、不替作者续写。人名、地名、物品名保留原文的指称；原文若是繁体或异体字，统一转成简体常用写法。输出单个 JSON，不要 markdown 代码块。";
    let user = format!(
        "书名或标题线索：{title}\n这是第 {}/{} 段原文：\n---\n{}\n---\n\
         输出 JSON 形状：\n\
         {{\"summary\":\"这一段发生了什么，160字内\",\"tone\":\"叙事语气与类型，20字内\",\
         \"characters\":[{{\"name\":\"\",\"identity\":\"一句话身份\",\"traits\":\"性格与说话方式，80字内\",\"relationships\":\"与主角的关系，60字内\",\"voice\":\"口头禅或语感，40字内\",\"key_lines\":[\"最多2条\"]}}],\
         \"settings\":[{{\"name\":\"\",\"kind\":\"地点|势力|规则|物品|历史\",\"detail\":\"80字内\",\"keys\":[\"\"]}}],\
         \"events\":[{{\"chapter\":\"\",\"what\":\"40字内\",\"turn\":\"40字内\"}}],\
         \"scenes\":[{{\"name\":\"\",\"place\":\"\",\"cast\":[\"\"],\"what\":\"60字内\",\"hook\":\"40字内\"}}]}}\n\
         要求：只写本段实际出场或被明确提到的人物，最多 5 个，主角优先；settings 最多 6 条；events 最多 6 条；scenes 最多 2 个最有戏的场面。summary 只抓本段主线；短篇集按篇名并列，每篇用一句话写清地点、人物、关键动作和结果，不要只列篇名。所有字段都要短，别写小作文。",
        index + 1,
        total,
        chunk
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

fn chunk_retry_messages(title: &str, chunk: &str, index: usize, total: usize) -> Vec<InMessage> {
    let mut messages = chunk_messages(title, chunk, index, total);
    messages[1].content.push_str(
        "\n上一次输出被截断或不是完整 JSON。请压缩后重试：summary 80 字内，characters 最多 3 个，settings 最多 4 条，events 最多 4 条，scenes 只留 1 个；所有字段更短，直接输出完整 JSON。",
    );
    messages
}

fn story_map_messages(
    title: &str,
    instructions: &str,
    analyses: &[Value],
    opening: &str,
    truncated: bool,
) -> Vec<InMessage> {
    let system = "你是小说改编的分析 Agent。先只做覆盖规划，不写角色卡、不写场景正文。\
                  只以本次分段阅读笔记和原文开头为依据，不凭对原著的记忆补写后文；\
                  把原文拆成可逐段开演的故事单元，标出每个单元必须保留的事实、人物和场面。\
                  所有中文统一为简体，人名地名前后一致。只输出单个 JSON，不要 markdown 代码块，不要解释。";
    let notes = serde_json::to_string_pretty(analyses).unwrap_or_default();
    let opening: String = opening.chars().take(1_500).collect();
    let shape = json!({
        "title": "书名",
        "kind": "single|anthology",
        "logline": "一句话故事",
        "units": [{
            "name": "单元名",
            "kind": "act|story",
            "summary": "这个单元发生什么，80字内",
            "must_keep": ["必须保留的事实，最多3条"],
            "characters": ["本单元关键人物"],
            "scenes": [{"name": "场面名", "place": "地点", "why": "为什么必须保留，30字内"}]
        }],
        "characters": [{"name": "人物名", "role": "主角|反派|盟友|关键异类", "first_seen": "首次出现单元"}],
        "scene_target": 6,
        "character_target": 6
    })
    .to_string();
    let user = format!(
        "书名线索：{title}\n改编要求：{}\n原文是否被截取：{}\n原文开头（只用于校对语气，不要续写）：\n---\n{opening}\n---\n\
         分段阅读笔记：\n{notes}\n\n\
         输出 JSON 形状：\n{shape}\n\n\
         分析规则：\n\
         1. 单元 1–6 个，按本章实际内容拆；一章通常 1–3 个，短篇集按篇拆，不要为了凑数把一场戏拆成多个单元。\n\
         2. 每个单元列 1–2 个必须保留的场面，场面名要能直接当角色扮演场景名；place 写原文已有的地点。按实际场面列，不设固定上限，不要只写开篇。\n\
         3. 人物按本章实际出场收，不设 4–8 的固定上限；只收能独立说话的具体人物，不收“众猴”“百官”“士兵”这类群体；多篇短篇集优先每篇一个主角或关键异类，长篇优先主角、反派、关键盟友。\n\
         4. scene_target 按原文实际场面估，不设固定上限；character_target 按原文实际出场人数估，不设固定上限。\n\
         5. 只写笔记和原文开头已经出现的事实；没有依据的外貌、能力、身份、关系不要写。\n\
         6. 这是规划稿，不要输出 world/outline/characters 卡片正文，也不要写开场白。",
        if instructions.is_empty() {
            "无额外要求"
        } else {
            instructions
        },
        if truncated {
            "是，只读了开头、中段抽样和结尾"
        } else {
            "否，全文已读"
        }
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

fn character_graph_messages(
    title: &str,
    instructions: &str,
    story_map: &Value,
    analyses: &[Value],
    opening: &str,
) -> Vec<InMessage> {
    let system = "你是小说改编的角色图谱编辑，只输出 characters 和 unresolved。\
                  以分段阅读笔记、分析 Agent 的故事单元和原文开头为依据，做全文人物实体归并：\
                  同一个人不同称呼必须合并成一条，群体不能拆成假人名，指代不清楚的放进 unresolved。\
                  只写本次材料里已经出现的事实，不凭对原著的记忆补后文。\
                  所有中文统一为简体，人名前后一致。只输出单个 JSON，不要 markdown 代码块，不要解释。";
    let map = serde_json::to_string_pretty(story_map).unwrap_or_default();
    let notes = serde_json::to_string_pretty(analyses).unwrap_or_default();
    let opening: String = opening.chars().take(1_500).collect();
    let shape = json!({
        "characters": [{
            "name": "最常用的具体姓名或固定称号",
            "aliases": ["别名、字、号、尊称、代称"],
            "tier": "core|support|minor",
            "identity": "身份，40字内",
            "first_seen": "首次出现的段落或故事单元",
            "appearance": "原文已经写出的外貌锚点，没有就空字符串",
            "relationships": [{"target": "另一角色名", "relation": "关系，20字内"}],
            "evidence": "支撑这个人存在的原文短句，30字内",
            "speakable": true
        }],
        "unresolved": ["无法确认的指代，例如“那妇人”"]
    })
    .to_string();
    let user = format!(
        "角色图谱任务。\n书名线索：{title}\n改编要求：{}\n分析 Agent 的故事单元：\n{map}\n\n分段阅读笔记：\n{notes}\n\n原文开头（只用于校对，不要续写）：\n---\n{opening}\n---\n\n\
         输出 JSON 形状：\n{shape}\n\n\
         图谱规则：\n\
         1. 只收具体人名或固定称号，不收“众猴”“百官”“士兵”“四客”这类群体；群体里的个体没有名字时，用“蔡店车夫”这种“地名+身份”的固定称呼。\n\
         2. 同一个人不同称呼合并为一条，aliases 写全；不要把一个人拆成两张卡。\n\
         3. core 2–8 个（主角、核心对手、关键盟友），support 最多 6 个（重要配角），minor 最多 6 个（功能角色）；总数不超过 20。原文能确认的人少就少列，宁缺勿编。\n\
         4. 每个角色必须有 evidence，摘原文或笔记里的短句，不能空；appearance 只写原文已经出现的外貌，没写就空字符串。\n\
         5. 指代不清、无法确认是不是同一个人的，写进 unresolved，不要硬猜。\n\
         6. 只输出 JSON。",
        if instructions.is_empty() {
            "无额外要求"
        } else {
            instructions
        }
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

fn world_outline_messages(
    title: &str,
    instructions: &str,
    story_map: &Value,
    analyses: &[Value],
    opening: &str,
) -> Vec<InMessage> {
    let system = "你是小说改编的世界观与大纲编辑，只负责 world 和 outline 两块。\
                  以分析 Agent 的故事单元为准，每个单元至少对应一幕；不写角色卡，不写场景开场。\
                  只使用分段笔记和故事单元里的事实，不提前写后文，不新增原文没有的设定。\
                  所有中文统一为简体。只输出单个 JSON，不要 markdown 代码块，不要解释。";
    let map = serde_json::to_string_pretty(story_map).unwrap_or_default();
    let notes = serde_json::to_string_pretty(analyses).unwrap_or_default();
    let opening: String = opening.chars().take(1_200).collect();
    let shape = json!({
        "title": "书名",
        "logline": "一句话故事",
        "genre": ["类型"],
        "tone": "叙事语气",
        "world": {
            "book_name": "世界书名",
            "entries": [{
                "comment": "条目标题，16字内，只给自己看",
                "kind": "era|place|faction|society|rule|item|history|conflict|hook|term",
                "keys": ["角色会自然说出的触发词"],
                "secondary_keys": ["可选限定词"],
                "content": "自包含正文，100–220字，复述主体名",
                "constant": false,
                "priority": 60,
                "evidence": "原文依据，30字内"
            }]
        },
        "outline": [{"act": "第一幕", "title": "幕名", "summary": "这一幕发生什么", "beats": ["可演节拍"], "unit": "对应的故事单元名"}]
    })
    .to_string();
    let user = format!(
        "书名线索：{title}\n改编要求：{}\n原文开头（只用于校对语气，不要续写）：\n---\n{opening}\n---\n\
         分析 Agent 的故事单元：\n{map}\n\n分段阅读笔记：\n{notes}\n\n\
         输出 JSON 形状：\n{shape}\n\n\
         世界书规则：\n\
         1. 8–16 条；本章信息不足时可以少，但不少于 5 条。一条只讲一个概念，不要把“时代+地点+势力+规则”混进同一条。至少覆盖 era/place、rule、faction 或 society、conflict 或 hook 四类。\n\
         2. comment 是条目标题，16 字内，只给自己看；kind 只能填 era/place/faction/society/rule/item/history/conflict/hook/term。\n\
         3. content 必须自包含：正文里要重复主体名，不能只写“这里/他们/该地”；100–220 字，只写本章已出现的事实；不要写“未载/未详/不详”。\n\
         4. keys 2–6 个，用角色会自然说出的具体名词、地名、称号、别名；不要用“世界/故事/剧情/人物/设定/这里/他们”这类泛词当唯一触发词。secondary_keys 可留空；需要消歧时才填。\n\
         5. constant 只给世界前提、玩家身份、不可违背的硬规则，最多 3 条；地点、势力、物品、历史、冲突一律 false，避免每轮都烧上下文。\n\
         6. priority 0–100：硬规则 90–100；主地点/主势力 60–80；次级地点/组织 30–50；氛围、术语、边角历史 10–20。\n\
         7. 世界书不写角色小传；人物关系、别名、外貌锚点写进 characters/character_graph，避免和角色卡重复。用户要求“系统/金手指”时，把规则写成 rule 条目，不硬造系统人格。\n\
         8. evidence 填原文或笔记里的短依据，不能写“推测/可能/未说明”。\n\
         大纲规则：\n\
         1. 3–6 幕，每个故事单元至少一幕；outline[].unit 必须填对应单元名，幕名可以另起。summary 80 字内，每幕 2–5 个节拍，每个节拍 20 字内。\n\
         2. 保留原著主线和结局方向；不把后文才出现的外貌、能力、身份、关系提前写进世界书或大纲。\n\
         3. 所有中文统一简体，异体字改成现代常用写法；人名、地名、物品名前后一致。",
        if instructions.is_empty() {
            "无额外要求"
        } else {
            instructions
        }
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

fn characters_messages(
    title: &str,
    instructions: &str,
    story_map: &Value,
    graph: &Value,
    analyses: &[Value],
    required: &[String],
) -> Vec<InMessage> {
    let system = "你是小说改编的角色卡编辑，只输出 characters。\
                  以分析 Agent 的人物清单为准，优先保留每个故事单元的主角、反派和关键盟友；\
                  只写笔记和故事单元里已经出现的事实，不提前写后文外貌/能力，不把群体写成一个角色。\
                  所有中文统一为简体。只输出单个 JSON，不要 markdown 代码块，不要解释。";
    let map = serde_json::to_string_pretty(story_map).unwrap_or_default();
    let graph = serde_json::to_string_pretty(graph).unwrap_or_default();
    let notes = serde_json::to_string_pretty(analyses).unwrap_or_default();
    let required = serde_json::to_string(required).unwrap_or_default();
    let shape = json!({
        "characters": [{
            "name": "",
            "tagline": "一句话身份",
            "role": "protagonist|antagonist|support|npc",
            "description": "身份、外形、来历、当前处境，80字内",
            "personality": "性格与说话方式，40字内",
            "voice": "语感、口头禅、说话节奏，30字内",
            "relationships": "与主角/关键人物的关系，60字内",
            "knows": ["本章内这个角色确实知道的事实，最多3条"],
            "unknown": ["这个角色不知道或误解的事实，最多2条"],
            "scenario": "入场场景，30字内",
            "first_mes": "符合原著语气的开场白，60字内",
            "mes_example": "{{user}}: …\n{{char}}: …，60字内",
            "tags": [""],
            "faction": "",
            "playable": false
        }]
    })
    .to_string();
    let user = format!(
        "书名线索：{title}\n改编要求：{}\n分析 Agent 要求必须覆盖的人物：\n{required}\n\n角色图谱（别名、层级、外貌锚点以这里为准）：\n{graph}\n\n分析 Agent 的人物与故事单元：\n{map}\n\n分段阅读笔记：\n{notes}\n\n\
         输出 JSON 形状：\n{shape}\n\n\
         规则：\n\
         1. 角色数量按本章实际出场来，不设固定上限；先覆盖“必须覆盖的人物”清单，能独立说话、有动作或推动情节的人一个都不能漏。不要为了压到 8 个而删人，也不要为了凑数硬造。原文确实不足时，宁少勿编。\n\
         2. 角色名必须是原文的具体姓名或固定称号；不要用“一客”“逃客”“客”“路人”“众猴”“百官”“士兵”这类无法区分个体或群体的名字。原文没有姓名时，用“蔡店车夫”“莱阳老妪”这种“地名+身份”的固定称呼，保证同一个人前后一致。\n\
         3. 角色图谱里的 aliases 是同一个人的别称，不要另开一张卡；appearance 有的外貌锚点要沿用，没有就空着，不要补写。\n\
         4. 每人必须有 description/personality/scenario/first_mes；description 只写本次原文已经出现的外貌和经历，80 字内；personality 40 字内；scenario 30 字内；first_mes 60 字内；mes_example 60 字内。\n\
         5. role 只能填 protagonist/antagonist/support/npc；主角填 protagonist，主要反派填 antagonist，能推动剧情的配角填 support，功能角色填 npc。playable 只有“玩家可以直接扮演”的角色才填 true，默认只有主角 true；不要把所有角色都标成可扮演。\n\
         6. voice 写这个人的语感，不要写“性格开朗”这种概括；relationships 只写本章已经出现的关系，用角色名；knows/unknown 只写本章有依据的事实，不知道的不要编，最多 3 条知道、2 条不知道。\n\
         7. first_mes 是改编后的开场，不要照抄大段原文；不得提前写后文才出现的能力、身份、关系。\n\
         8. 所有中文统一简体，异体字改成现代常用写法；人名前后一致。",
        if instructions.is_empty() {
            "无额外要求"
        } else {
            instructions
        }
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

fn scenes_messages(
    title: &str,
    instructions: &str,
    story_map: &Value,
    character_names: &[String],
    analyses: &[Value],
) -> Vec<InMessage> {
    let system = "你是小说改编的场景编辑，只输出 scenes。\
                  以分析 Agent 的 story 单元和场面清单为准，每个单元至少一个场景；\
                  每个单元的 must_keep 必须至少在一个场景的目标或开场里落地，不能只写氛围；\
                  cast 只能填角色表里已有的名字；只写原文和笔记里已有的事实，不新增物件、束缚、伤势、人数、胜负结果。\
                  所有中文统一为简体。只输出单个 JSON，不要 markdown 代码块，不要解释。";
    let map = serde_json::to_string_pretty(story_map).unwrap_or_default();
    let names = serde_json::to_string(character_names).unwrap_or_default();
    let notes = serde_json::to_string_pretty(analyses).unwrap_or_default();
    let shape = json!({
        "scenes": [{
            "name": "场景名",
            "unit": "对应的故事单元名",
            "mode": "single|group",
            "cast": ["角色名"],
            "place": "地点名，30字内",
            "time": "时间/天气/时段，30字内",
            "scene": "时间、地点、气氛",
            "goal": "玩家在这里要做什么",
            "entry": "什么条件/身份能进入，30字内",
            "exit": "什么条件会结束本场，30字内",
            "opening": "可直接开演的第一段，80–150字",
            "speaker": "第一个说话的角色名",
            "starter": false
        }]
    })
    .to_string();
    let user = format!(
        "书名线索：{title}\n改编要求：{}\n分析 Agent 的单元与场面：\n{map}\n\n角色表（cast 只能从这里取）：\n{names}\n\n分段阅读笔记：\n{notes}\n\n\
         输出 JSON 形状：\n{shape}\n\n\
         规则：\n\
         1. 场景按本章实际发生的场面拆，不设固定上限；按地点、时间、视角或冲突变化切分，每个故事单元至少 1 个核心场景。不要为了压到 6–8 个而合并关键转折，也不要写原文没有的场面。\n\
         2. 每个单元的 must_keep 至少要在该单元某个场景的 goal 或 opening 里成为可演的动作/事实；只写气氛不算落地。\n\
         3. scenes[].unit 必须填对应单元名；每个 cast 只能填角色表里的名字；group 场景至少 2 人，single 场景 1 人；speaker 必须在 cast 里。\n\
         4. place 写具体地点名；time 写时段/天气；scene 只写时间、地点、气氛，不新增事实制造冲突。entry/exit 写玩家能理解的条件，不要写“后续再说”。\n\
         5. 必须且只能有一个 starter=true：放在第一幕第一个可演场景，作为玩家进入世界的起点；其他场景 false。\n\
         6. opening 80–150 字，用第三人称叙述 cast 里的角色，只有结尾一句可以直接问玩家；结尾留一个玩家能接的钩子。\n\
         7. 不得新增原文没有的物件、束缚、伤势、人数、天气结果、胜负方式；不得提前写后文外貌、能力、身份、关系；不得用“未载/未详/不详”占位。\n\
         8. 所有中文统一简体，异体字改成现代常用写法；人名、地名前后一致。",
        if instructions.is_empty() {
            "无额外要求"
        } else {
            instructions
        }
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

fn review_messages(
    title: &str,
    instructions: &str,
    analyses: &[Value],
    draft: &Value,
) -> Vec<InMessage> {
    let system = "你是小说改编的审稿 Agent，只输出 issues。\
                  拿分段阅读笔记、角色图谱和已经生成的草稿对读，只报有证据的问题：漏掉的关键人物、认错的人、原文没有的细节、关键剧情节点没有落成场景、前后矛盾、世界书条目互相打架或缺少必要规则。\
                  不重写草稿，不提出没有原文依据的润色意见，不凭对原著的记忆补后文。\
                  所有中文统一为简体。只输出单个 JSON，不要 markdown 代码块，不要解释。";
    let notes = serde_json::to_string_pretty(analyses).unwrap_or_default();
    let graph = draft
        .get("character_graph")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let world = draft.get("world").cloned().unwrap_or_else(|| json!({}));
    let world_entries: Vec<Value> = array_field(&world, "entries")
        .iter()
        .take(24)
        .map(|entry| {
            json!({
                "comment": string_field(entry, "comment"),
                "kind": string_field(entry, "kind"),
                "keys": entry_keys(entry),
                "secondary_keys": entry_secondary_keys(entry),
                "content": string_field(entry, "content"),
                "constant": entry.get("constant").and_then(Value::as_bool).unwrap_or(false),
                "priority": i64_field(entry, "priority").unwrap_or(50),
                "evidence": string_field(entry, "evidence"),
            })
        })
        .collect();
    let outline = draft.get("outline").cloned().unwrap_or_else(|| json!([]));
    let characters: Vec<Value> = array_field(draft, "characters")
        .iter()
        .map(|character| {
            json!({
                "name": string_field(character, "name"),
                "tagline": string_field(character, "tagline"),
                "role": string_field(character, "role"),
                "description": string_field(character, "description"),
                "personality": string_field(character, "personality"),
                "voice": string_field(character, "voice"),
                "relationships": string_field(character, "relationships"),
                "knows": string_list(character, "knows"),
                "unknown": string_list(character, "unknown"),
                "playable": character.get("playable").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect();
    let scenes: Vec<Value> = array_field(draft, "scenes")
        .iter()
        .map(|scene| {
            json!({
                "name": string_field(scene, "name"),
                "unit": string_field(scene, "unit"),
                "mode": string_field(scene, "mode"),
                "cast": string_list(scene, "cast"),
                "place": string_field(scene, "place"),
                "time": string_field(scene, "time"),
                "scene": string_field(scene, "scene"),
                "goal": string_field(scene, "goal"),
                "entry": string_field(scene, "entry"),
                "exit": string_field(scene, "exit"),
                "opening": string_field(scene, "opening"),
                "speaker": string_field(scene, "speaker"),
                "starter": scene.get("starter").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect();
    let review_draft = json!({
        "title": string_field(draft, "title"),
        "logline": string_field(draft, "logline"),
        "character_graph": graph,
        "world": {
            "book_name": string_field(&world, "book_name"),
            "entries": world_entries,
        },
        "outline": outline,
        "characters": characters,
        "scenes": scenes,
    });
    let review_draft = serde_json::to_string_pretty(&review_draft).unwrap_or_default();
    let shape = json!({
        "issues": [{
            "kind": "missing_character|wrong_identity|unsupported_detail|missing_scene|contradiction|worldbook_gap",
            "severity": "high|medium|low",
            "target_type": "character|scene|worldbook|outline|meta",
            "target_id": "角色名/场景名/世界书 comment/大纲 act；没有就空",
            "field": "cast|description|opening|keys|content|summary 等字段名；没有就空",
            "detail": "问题是什么，60字内",
            "evidence": "原文或笔记里的依据，40字内",
            "fix": "建议补角色/补场景/删细节，40字内"
        }]
    })
    .to_string();
    let user = format!(
        "书名线索：{title}\n改编要求：{}\n\n分段阅读笔记：\n{notes}\n\n待审草稿：\n{review_draft}\n\n\
         输出 JSON 形状：\n{shape}\n\n\
         审稿规则：\n\
         1. 只报能指到具体原文/笔记证据的问题；没有证据的猜测不要报。\n\
         2. 最多 8 条，按 severity 从高到低排；没有问题就输出 {{\"issues\":[]}}。\n\
         3. missing_character 只报“关键剧情必须有、但角色表和场景 cast 都没有”的人；普通路人不要报。\n\
         4. wrong_identity 指把甲的事写到乙身上、或把两个人合并错；unsupported_detail 指 opening/description 里出现原文没有的物件、伤势、能力、关系。\n\
         5. missing_scene 指分析 Agent 的 must_keep 或故事单元主线没有对应场景。\n\
         6. worldbook_gap 只报世界书互相矛盾、关键规则缺失、触发词重复会误触发；不要报“可以更丰富”这种空话。\n\
         7. 每条尽量填 target_type/target_id/field：漏角色填 character + 角色名，漏场景填 scene + 场景名，世界书填 worldbook + comment，认错人填 character + 被写错的人；定位不到才留空。\n\
         8. 只输出 JSON。",
        if instructions.is_empty() {
            "无额外要求"
        } else {
            instructions
        }
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

fn normalize_review(value: &Value) -> Vec<Value> {
    array_field(value, "issues")
        .iter()
        .filter_map(|issue| {
            let detail = string_field(issue, "detail").trim().to_string();
            if detail.is_empty() {
                return None;
            }
            let kind = match string_field(issue, "kind").as_str() {
                "missing_character" | "wrong_identity" | "unsupported_detail" | "missing_scene"
                | "contradiction" | "worldbook_gap" => string_field(issue, "kind"),
                _ => "contradiction".into(),
            };
            let severity = match string_field(issue, "severity").as_str() {
                "high" => "high",
                "medium" => "medium",
                _ => "low",
            };
            let target_type = match string_field(issue, "target_type").as_str() {
                "character" | "scene" | "worldbook" | "outline" | "meta" => {
                    string_field(issue, "target_type")
                }
                _ => "meta".into(),
            };
            Some(json!({
                "kind": kind,
                "severity": severity,
                "target_type": target_type,
                "target_id": string_field(issue, "target_id"),
                "field": string_field(issue, "field"),
                "detail": detail,
                "evidence": string_field(issue, "evidence"),
                "fix": string_field(issue, "fix"),
            }))
        })
        .take(8)
        .collect()
}

async fn run_json_stage(
    state: &Arc<ApiState>,
    messages: Vec<InMessage>,
    max_tokens: u32,
    temperature: f32,
    timeout: Duration,
    label: &str,
) -> Option<Value> {
    for attempt in 1..=2 {
        let estimated = estimate_prompt_tokens(state, &messages).saturating_add(max_tokens as u64);
        let quota = reserve_token_quota_for(state, estimated).await.ok()?;
        match run_model_with(
            state.as_ref(),
            messages.clone(),
            max_tokens,
            temperature,
            timeout,
            label,
        )
        .await
        {
            Ok((output, usage)) => {
                record_aux_usage(state.as_ref(), "小说导入", &messages, &output, usage).await;
                quota.settle().await;
                match parse_draft(&output) {
                    Some(parsed) => return Some(parsed),
                    None => {
                        tracing::warn!(
                            stage = label,
                            attempt,
                            chars = output.chars().count(),
                            usage = ?usage,
                            head = %output.chars().take(1_200).collect::<String>(),
                            "小说分段 Agent 没有解析出 JSON"
                        );
                    }
                }
            }
            Err(err) => {
                quota.settle().await;
                tracing::warn!(stage = label, attempt, error = %err.message(), "小说分段 Agent 调用失败");
            }
        }
    }
    None
}

fn merge_agentic_sections(
    world: &Value,
    graph: &Value,
    characters: &Value,
    scenes: &Value,
) -> Value {
    json!({
        "title": world.get("title").cloned().unwrap_or_else(|| json!("")),
        "logline": world.get("logline").cloned().unwrap_or_else(|| json!("")),
        "genre": world.get("genre").cloned().unwrap_or_else(|| json!([])),
        "tone": world.get("tone").cloned().unwrap_or_else(|| json!("")),
        "world": world.get("world").cloned().unwrap_or_else(|| json!({})),
        "outline": world.get("outline").cloned().unwrap_or_else(|| json!([])),
        "character_graph": graph.clone(),
        "characters": characters.get("characters").cloned().unwrap_or_else(|| json!([])),
        "scenes": scenes.get("scenes").cloned().unwrap_or_else(|| json!([]))
    })
}

fn agentic_coverage_issues(story_map: &Value, draft: &Value) -> Vec<String> {
    let units = array_field(story_map, "units");
    let outline = array_field(draft, "outline");
    let scenes = array_field(draft, "scenes");
    let mut issues = Vec::new();
    if units.is_empty() {
        issues.push("分析 Agent 没有拆出故事单元".into());
        return issues;
    }
    for unit in units {
        let name = string_field(unit, "name");
        if name.trim().is_empty() {
            issues.push("分析 Agent 的故事单元缺名字".into());
            continue;
        }
        let has_act = outline
            .iter()
            .any(|act| string_field(act, "unit") == name || string_field(act, "act") == name);
        if !has_act {
            issues.push(format!("故事单元「{name}」没有对应大纲幕"));
        }
        let has_scene = scenes
            .iter()
            .any(|scene| string_field(scene, "unit") == name);
        if !has_scene {
            issues.push(format!("故事单元「{name}」没有对应场景"));
        }
    }
    for scene in scenes {
        let unit = string_field(scene, "unit");
        if !unit.trim().is_empty()
            && !units
                .iter()
                .any(|candidate| string_field(candidate, "name") == unit)
        {
            issues.push(format!("场景引用了不存在的故事单元「{unit}」"));
        }
    }
    issues
}

fn is_group_like_name(name: &str) -> bool {
    matches!(
        name.trim(),
        "众猴"
            | "群猴"
            | "众仙"
            | "百官"
            | "士兵"
            | "众人"
            | "村民"
            | "百姓"
            | "群妖"
            | "妖怪"
            | "群众"
            | "众将"
            | "将士"
            | "路人"
            | "客"
            | "一客"
            | "逃客"
            | "众客"
            | "四客"
    )
}

fn normalize_character_graph(value: &Value) -> Value {
    let mut characters = Vec::new();
    let mut seen = HashSet::new();
    for character in array_field(value, "characters") {
        let name = string_field(character, "name").trim().to_string();
        if name.is_empty() || is_group_like_name(&name) || !seen.insert(name.clone()) {
            continue;
        }
        let tier = match string_field(character, "tier").as_str() {
            "core" => "core",
            "support" => "support",
            _ => "minor",
        };
        let aliases: Vec<String> = string_list(character, "aliases")
            .into_iter()
            .map(|alias| alias.trim().to_string())
            .filter(|alias| !alias.is_empty() && alias != &name && !is_group_like_name(alias))
            .collect();
        let relationships: Vec<Value> = array_field(character, "relationships")
            .iter()
            .filter_map(|relation| {
                let target = string_field(relation, "target").trim().to_string();
                if target.is_empty() {
                    return None;
                }
                Some(json!({
                    "target": target,
                    "relation": string_field(relation, "relation"),
                }))
            })
            .collect();
        characters.push(json!({
            "name": name,
            "aliases": aliases,
            "tier": tier,
            "identity": string_field(character, "identity"),
            "first_seen": string_field(character, "first_seen"),
            "appearance": string_field(character, "appearance"),
            "relationships": relationships,
            "evidence": string_field(character, "evidence"),
            "speakable": character.get("speakable").and_then(Value::as_bool).unwrap_or(true),
        }));
    }
    json!({
        "characters": characters,
        "unresolved": string_list(value, "unresolved"),
    })
}

fn graph_required_names(graph: &Value, story_map: &Value) -> Vec<String> {
    let mut names = Vec::new();
    for tier in ["core", "support"] {
        for character in array_field(graph, "characters") {
            if string_field(character, "tier") != tier {
                continue;
            }
            let name = string_field(character, "name").trim().to_string();
            if !name.is_empty() && !is_group_like_name(&name) && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    for name in story_character_names(story_map) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

fn story_character_names(story_map: &Value) -> Vec<String> {
    let mut names = Vec::new();
    for unit in array_field(story_map, "units") {
        for name in string_list(unit, "characters") {
            let name = name.trim().to_string();
            if !name.is_empty() && !is_group_like_name(&name) && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

fn sanitize_scene_cast(scenes: &mut Value, names: &[String]) -> usize {
    let allowed: HashSet<&str> = names.iter().map(String::as_str).collect();
    let Some(list) = scenes.get_mut("scenes").and_then(Value::as_array_mut) else {
        return 0;
    };
    let mut dropped = 0;
    for scene in list {
        let cast = string_list(scene, "cast");
        let kept: Vec<String> = cast
            .iter()
            .filter(|name| allowed.contains(name.trim()))
            .cloned()
            .collect();
        dropped += cast.len().saturating_sub(kept.len());
        if let Some(first) = kept.first() {
            let speaker = string_field(scene, "speaker");
            if !kept.iter().any(|name| name == &speaker) {
                scene["speaker"] = json!(first);
            }
            if scene.get("mode").and_then(Value::as_str) == Some("group") && kept.len() < 2 {
                scene["mode"] = json!("single");
            }
            scene["cast"] = json!(kept);
        }
    }
    dropped
}

async fn run_agentic_pipeline(
    state: &Arc<ApiState>,
    title: &str,
    instructions: &str,
    analyses: &[Value],
    opening: &str,
    truncated: bool,
    min_scenes: usize,
) -> Option<(Value, usize)> {
    let story_map = run_json_stage(
        state,
        story_map_messages(title, instructions, analyses, opening, truncated),
        STORY_MAP_MAX_TOKENS,
        0.25,
        STORY_MAP_TIMEOUT,
        "小说分析 Agent",
    )
    .await?;
    let unit_count = array_field(&story_map, "units").len();
    if unit_count == 0 {
        tracing::warn!("小说分析 Agent 没有拆出故事单元");
        return None;
    }

    let graph = match run_json_stage(
        state,
        character_graph_messages(title, instructions, &story_map, analyses, opening),
        GRAPH_MAX_TOKENS,
        0.2,
        GRAPH_TIMEOUT,
        "小说角色图谱 Agent",
    )
    .await
    {
        Some(value) => normalize_character_graph(&value),
        None => {
            tracing::warn!("小说角色图谱 Agent 没有返回结果，改用故事单元人物清单");
            json!({"characters": [], "unresolved": []})
        }
    };
    let graph_count = array_field(&graph, "characters").len();
    if graph_count == 0 {
        tracing::warn!("小说角色图谱为空，角色 Agent 只依赖故事单元清单");
    }
    let world = run_json_stage(
        state,
        world_outline_messages(title, instructions, &story_map, analyses, opening),
        SECTION_MAX_TOKENS,
        0.35,
        SECTION_TIMEOUT,
        "小说世界观大纲 Agent",
    )
    .await?;
    let required_characters = graph_required_names(&graph, &story_map);
    if required_characters.is_empty() {
        tracing::warn!("角色图谱和故事单元都没有给出可覆盖人物");
        return None;
    }
    let characters = run_json_stage(
        state,
        characters_messages(
            title,
            instructions,
            &story_map,
            &graph,
            analyses,
            &required_characters,
        ),
        SECTION_MAX_TOKENS,
        0.35,
        SECTION_TIMEOUT,
        "小说角色 Agent",
    )
    .await?;
    let character_names: Vec<String> = array_field(&characters, "characters")
        .iter()
        .map(|character| string_field(character, "name"))
        .filter(|name| !name.trim().is_empty())
        .collect();
    if character_names.is_empty() {
        tracing::warn!("小说角色 Agent 没有返回角色");
        return None;
    }

    let scenes = run_json_stage(
        state,
        scenes_messages(title, instructions, &story_map, &character_names, analyses),
        SECTION_MAX_TOKENS,
        0.35,
        SECTION_TIMEOUT,
        "小说场景 Agent",
    )
    .await?;
    let mut scenes = scenes;
    let dropped = sanitize_scene_cast(&mut scenes, &character_names);
    if dropped > 0 {
        tracing::warn!(
            dropped,
            "小说场景 Agent 的 cast 有角色表外的人名，已从场景成员中剔除"
        );
    }

    let mut draft = merge_agentic_sections(&world, &graph, &characters, &scenes);
    normalize_draft(&mut draft, title);
    let mut issues = novel_issues_with_min(&draft, min_scenes);
    issues.extend(agentic_coverage_issues(&story_map, &draft));
    if !issues.is_empty() {
        tracing::warn!(
            issues = ?issues,
            units = unit_count,
            "小说分段 Agent 结果没有通过校验，回退合并管线"
        );
        return None;
    }
    if let Some(review) = run_json_stage(
        state,
        review_messages(title, instructions, analyses, &draft),
        REVIEW_MAX_TOKENS,
        0.2,
        REVIEW_TIMEOUT,
        "小说审稿 Agent",
    )
    .await
    {
        let review = normalize_review(&review);
        if !review.is_empty() {
            tracing::warn!(issues = review.len(), "小说审稿 Agent 标记了待确认问题");
            draft["review"] = json!(review);
        }
    }
    Some((draft, unit_count))
}

fn final_messages(
    title: &str,
    instructions: &str,
    analyses: &[Value],
    opening: &str,
    truncated: bool,
) -> Vec<InMessage> {
    let system = "你是小说改编主编。把分段阅读笔记合并成一套可直接在角色扮演舞台开演的故事圣经。\
                  只以本次提供的分段阅读笔记和原文开头为依据，不凭对原著的记忆补写后文；\
                  忠实保留原著的人物关系、关键事件和结局方向；可以压缩、合并重复信息，但不能改主线、不能新增本次输入没有的具体事实或重要设定。\
                  所有中文统一为简体，异体字用现代常用写法；人名、地名、物品名前后一致。\
                  只输出单个 JSON，不要 markdown 代码块，不要解释。";
    let notes = serde_json::to_string_pretty(analyses).unwrap_or_default();
    let opening: String = opening.chars().take(1_500).collect();
    let user = format!(
        "书名线索：{title}\n改编要求：{}\n原文是否被截取：{}\n原文开头（只用于校对语气，不要续写）：\n---\n{opening}\n---\n\
         分段阅读笔记：\n{notes}\n\n\
         输出 JSON 形状：\n\
         {{\"title\":\"书名\",\"logline\":\"一句话故事\",\"genre\":[\"类型\"],\"tone\":\"叙事语气\",\
         \"world\":{{\"book_name\":\"世界书名\",\"entries\":[{{\"comment\":\"条目标题\",\"kind\":\"era|place|faction|society|rule|item|history|conflict|hook|term\",\"keys\":[\"触发词\"],\"secondary_keys\":[\"可选限定词\"],\"content\":\"自包含正文，100–220字\",\"constant\":false,\"priority\":60,\"evidence\":\"原文依据\"}}]}},\
         \"outline\":[{{\"act\":\"第一幕\",\"title\":\"幕名\",\"summary\":\"这一幕发生什么\",\"beats\":[\"可演节拍\"]}}],\
         \"characters\":[{{\"name\":\"\",\"tagline\":\"一句话身份\",\"role\":\"protagonist|antagonist|support|npc\",\"description\":\"身份、外形、来历、当前处境\",\"personality\":\"性格与说话方式\",\"voice\":\"语感/口头禅\",\"relationships\":\"与关键人物的关系\",\"knows\":[\"知道的事实\"],\"unknown\":[\"不知道或误解的事实\"],\"scenario\":\"在改编世界里的入场场景\",\"first_mes\":\"符合原著语气的开场白\",\"mes_example\":\"{{{{user}}}}: …\\n{{{{char}}}}: …\",\"tags\":[\"\"],\"faction\":\"\",\"playable\":false}}],\
         \"scenes\":[{{\"name\":\"场景名\",\"mode\":\"single|group\",\"cast\":[\"角色名\"],\"place\":\"地点\",\"time\":\"时间/天气\",\"scene\":\"时间、地点、气氛\",\"goal\":\"玩家在这里要做什么\",\"entry\":\"入场条件\",\"exit\":\"退场条件\",\"opening\":\"可直接开演的第一段\",\"speaker\":\"第一个说话的角色名\",\"starter\":false}}]}}\n\
         硬性要求：\n\
         1. 世界书 8–16 条，信息不足时不少于 5 条；一条只讲一个概念，至少覆盖时代/地点、规则、势力或社会、冲突或钩子。content 100–220 字，必须自包含；keys 用具体名词；constant 最多 3 条。\n\
         2. 大纲 3–6 幕，summary 80 字内，每幕 2–5 个节拍，每个节拍 20 字内，必须保留原著主线和结局方向。\n\
         3. 角色按本章实际出场，不设固定上限；优先主角、反派、关键盟友。每人必须有 description/personality/scenario/first_mes；补 role/voice/relationships/knows/unknown/playable。description 80 字内，personality 40 字内，scenario 30 字内，first_mes 60 字内，mes_example 60 字内。first_mes 是改编后的开场，不要照抄大段原文。characters 只收能独立说话的具体人物，不要把“众猴”“百官”“士兵”这类群体写成一个角色。\n\
         4. 场景按本章实际场面拆，不设固定上限；至少一个 starter=true。每个 cast 只能填角色表里的名字；group 场景至少 2 人，single 场景 1 人；opening 80–150 字，结尾留一个玩家能接的钩子。\n\
         5. 不写小说章节，不写创作方法，不输出图片提示词。所有字段短而具体，别写小作文。\n\
         6. 角色和场景只能使用原文或分段笔记中已经出现的事实。opening 可以补气氛和衔接动作，但不得新增原文没有的具体物件、束缚、伤势、人数、天气结果、胜负方式；不得把后文才出现的外貌、能力、身份、关系提前写入。\n\
         7. 所有中文统一为简体，异体字改成现代常用写法（例如“水臓洞”写“水脏洞”）；人名、地名、物品名必须前后一致。\n\
         8. 角色 description 只写本次原文已经出现的外貌和经历；不确定的不要写。scene 只写时间、地点、气氛，不要用新增事实制造冲突；场景名必须与 scene 写的地点一致，不要用本场没有出场的地点命名。\n\
         9. opening 用第三人称叙述 cast 里的角色，不要用“你”代替角色行动；结尾可以留一句直接问玩家的钩子。角色名用原文的具体姓名或固定称号，不要用“客”“路人”这类无法区分个体的泛称。\n\
         10. 不得用“未载”“未详”“不详”“时间地点未详”占位；已知事实不足时只写已知的动作、地点和结果，不要解释资料缺失。",
        if instructions.is_empty() {
            "无额外要求"
        } else {
            instructions
        },
        if truncated {
            "是，只读了开头、中段抽样和结尾"
        } else {
            "否，全文已读"
        }
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

fn repair_messages(system: &str, previous_user: &str, issues: &[String]) -> Vec<InMessage> {
    let user = if issues.is_empty() {
        format!(
            "上一版不是完整 JSON，可能在中途被截断。保留已有内容，补齐 world/outline/characters/scenes 四块，重新输出单个完整 JSON。\n\n上一版输入：\n{previous_user}"
        )
    } else {
        format!(
            "上一版按故事圣经检查出这些问题：\n- {}\n只修这些点，其他字段原样保留，重新输出单个完整 JSON。\n\n上一版输入：\n{previous_user}",
            issues.join("\n- ")
        )
    };
    vec![
        InMessage::new("system", system.to_string()),
        InMessage::new("user", user),
    ]
}

fn normalize_variant_chars(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '臟' | '臓' => '脏',
            '髴' => '佛',
            '迺' => '乃',
            '倶' => '俱',
            '灋' => '法',
            '刦' | '刼' => '劫',
            '靑' => '青',
            '淸' => '清',
            '羣' => '群',
            '峯' => '峰',
            '牀' => '床',
            '箇' => '个',
            '麽' => '么',
            '裏' => '里',
            '祕' => '秘',
            '粧' => '妆',
            '巖' => '岩',
            '綵' => '彩',
            _ => ch,
        })
        .collect()
}

fn normalize_value_text(value: &mut Value) {
    match value {
        Value::String(text) => *text = normalize_variant_chars(text),
        Value::Array(items) => {
            for item in items {
                normalize_value_text(item);
            }
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                normalize_value_text(item);
            }
        }
        _ => {}
    }
}

fn normalize_world_entries(draft: &mut Value) {
    let Some(world) = draft.get_mut("world").and_then(Value::as_object_mut) else {
        return;
    };
    let entries = world
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let normalized = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| normalize_world_entry(entry, index))
        .collect::<Vec<_>>();
    world.insert("entries".into(), Value::Array(normalized));
}

fn normalize_world_entry(entry: &Value, index: usize) -> Option<Value> {
    if !entry.is_object() {
        return None;
    }
    let content = string_field(entry, "content");
    if content.trim().is_empty() {
        return None;
    }
    let keys = entry_keys(entry);
    let secondary = entry_secondary_keys(entry);
    let kind = normalize_world_kind(&string_field(entry, "kind"));
    let comment = {
        let raw = string_field(entry, "comment");
        if raw.is_empty() {
            format!("{} {}", world_kind_label(&kind), index + 1)
        } else {
            raw
        }
    };
    let priority = i64_field(entry, "priority")
        .unwrap_or_else(|| default_world_priority(&kind))
        .clamp(0, 100);
    let constant = entry
        .get("constant")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Some(json!({
        "comment": comment,
        "kind": kind,
        "keys": keys,
        "secondary_keys": secondary,
        "content": content,
        "constant": constant,
        "priority": priority,
        "evidence": string_field(entry, "evidence"),
    }))
}

fn normalize_world_kind(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "era" | "时代" => "era",
        "place" | "地点" | "场景" => "place",
        "faction" | "势力" | "组织" => "faction",
        "society" | "社会" | "日常" => "society",
        "rule" | "规则" | "法则" => "rule",
        "item" | "物品" | "道具" => "item",
        "history" | "历史" | "往事" => "history",
        "conflict" | "冲突" | "禁忌" => "conflict",
        "hook" | "钩子" | "主线" => "hook",
        "term" | "术语" | "概念" => "term",
        _ => "term",
    }
    .to_string()
}

fn world_kind_label(kind: &str) -> &'static str {
    match kind {
        "era" => "时代",
        "place" => "地点",
        "faction" => "势力",
        "society" => "社会",
        "rule" => "规则",
        "item" => "物品",
        "history" => "历史",
        "conflict" => "冲突",
        "hook" => "钩子",
        _ => "设定",
    }
}

fn default_world_priority(kind: &str) -> i64 {
    match kind {
        "rule" => 90,
        "era" | "place" | "faction" => 65,
        "society" | "conflict" | "hook" => 55,
        "history" | "item" => 35,
        _ => 25,
    }
}

fn entry_keys(entry: &Value) -> Vec<String> {
    merge_keys(string_list(entry, "keys"), string_list(entry, "key"))
}

fn entry_secondary_keys(entry: &Value) -> Vec<String> {
    merge_keys(
        string_list(entry, "secondary_keys"),
        string_list(entry, "keysecondary"),
    )
}

fn merge_keys(primary: Vec<String>, secondary: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    primary
        .into_iter()
        .chain(secondary)
        .filter(|key| !key.trim().is_empty())
        .filter(|key| seen.insert(key.to_lowercase()))
        .collect()
}

fn normalize_characters(draft: &mut Value) {
    let graph_tiers = draft
        .get("character_graph")
        .map(|graph| {
            array_field(graph, "characters")
                .iter()
                .filter_map(|item| {
                    let name = string_field(item, "name");
                    (!name.is_empty()).then(|| (name, string_field(item, "tier")))
                })
                .collect::<HashMap<_, _>>()
        })
        .unwrap_or_default();
    let characters = draft
        .get("characters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let normalized = characters
        .iter()
        .filter_map(|item| {
            let mut object = item.as_object()?.clone();
            let name = string_field(item, "name");
            let tags = string_list(item, "tags").join(" ");
            let role = normalize_character_role(&string_field(item, "role"));
            let role = if role == "npc" {
                let inferred = if tags.contains("主角") || name == "主角" {
                    "protagonist"
                } else if tags.contains("反派") {
                    "antagonist"
                } else {
                    match graph_tiers.get(&name).map(String::as_str) {
                        Some("core") | Some("support") => "support",
                        _ => "npc",
                    }
                };
                inferred.to_string()
            } else {
                role
            };
            let playable = item
                .get("playable")
                .and_then(Value::as_bool)
                .unwrap_or(role == "protagonist");
            object.insert("role".into(), json!(role));
            object.insert("playable".into(), json!(playable));
            object.insert("voice".into(), json!(string_field(item, "voice")));
            object.insert(
                "relationships".into(),
                json!(string_field(item, "relationships")),
            );
            object.insert("knows".into(), json!(string_list(item, "knows")));
            object.insert("unknown".into(), json!(string_list(item, "unknown")));
            Some(Value::Object(object))
        })
        .collect::<Vec<_>>();
    draft["characters"] = Value::Array(normalized);
}

fn normalize_character_role(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "protagonist" | "主角" => "protagonist",
        "antagonist" | "反派" => "antagonist",
        "support" | "配角" => "support",
        "npc" | "功能" => "npc",
        _ => "npc",
    }
    .to_string()
}

fn normalize_scenes(draft: &mut Value) {
    let scenes = draft
        .get("scenes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut normalized = Vec::new();
    for (index, scene) in scenes.iter().enumerate() {
        let Some(mut object) = scene.as_object().cloned() else {
            continue;
        };
        let cast = string_list(scene, "cast");
        let mode = match string_field(scene, "mode").as_str() {
            "group" => "group",
            "single" => "single",
            _ if cast.len() > 1 => "group",
            _ => "single",
        };
        let place = string_field(scene, "place");
        let time = string_field(scene, "time");
        let mut scene_text = string_field(scene, "scene");
        if scene_text.is_empty() {
            scene_text = [place.as_str(), time.as_str()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
        }
        let name = {
            let raw = string_field(scene, "name");
            if raw.is_empty() {
                format!("场景 {}", index + 1)
            } else {
                raw
            }
        };
        let speaker = {
            let raw = string_field(scene, "speaker");
            if !raw.is_empty() && cast.iter().any(|name| name == &raw) {
                raw
            } else {
                cast.first().cloned().unwrap_or_default()
            }
        };
        object.insert("name".into(), json!(name));
        object.insert("mode".into(), json!(mode));
        object.insert("cast".into(), json!(cast));
        object.insert("place".into(), json!(place));
        object.insert("time".into(), json!(time));
        object.insert("scene".into(), json!(scene_text));
        object.insert("speaker".into(), json!(speaker));
        object.insert("entry".into(), json!(string_field(scene, "entry")));
        object.insert("exit".into(), json!(string_field(scene, "exit")));
        object.insert(
            "starter".into(),
            json!(
                scene
                    .get("starter")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            ),
        );
        normalized.push(Value::Object(object));
    }
    let starter = normalized
        .iter()
        .position(|scene| {
            scene
                .get("starter")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .or_else(|| {
            normalized
                .iter()
                .position(|scene| !string_field(scene, "opening").is_empty())
        })
        .or(if normalized.is_empty() { None } else { Some(0) });
    for (index, scene) in normalized.iter_mut().enumerate() {
        if let Some(object) = scene.as_object_mut() {
            object.insert("starter".into(), json!(Some(index) == starter));
        }
    }
    draft["scenes"] = Value::Array(normalized);
}

fn worldbook_warnings(entries: &[Value]) -> Vec<String> {
    let mut warnings = Vec::new();
    let kinds = entries
        .iter()
        .map(|entry| string_field(entry, "kind"))
        .collect::<HashSet<_>>();
    if !kinds.contains("era") && !kinds.contains("place") {
        warnings.push("世界书缺少“时代/地点”底座".into());
    }
    if !kinds.contains("rule") {
        warnings.push("世界书缺少“规则”，文本世界容易没有边界".into());
    }
    if !kinds.contains("faction") && !kinds.contains("society") {
        warnings.push("世界书缺少“势力/社会”，人物缺少行动土壤".into());
    }
    if !kinds.contains("conflict") && !kinds.contains("hook") {
        warnings.push("世界书缺少“冲突/钩子”，玩家可能不知道要做什么".into());
    }
    let constants = entries
        .iter()
        .filter(|entry| {
            entry
                .get("constant")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .count();
    if constants > 3 {
        warnings.push(format!("常驻条目 {constants} 条，超过 3 条会挤占上下文"));
    }
    let mut seen = HashMap::<String, usize>::new();
    for (index, entry) in entries.iter().enumerate() {
        for key in entry_keys(entry) {
            let normalized = key.to_lowercase();
            if let Some(previous) = seen.insert(normalized, index) {
                warnings.push(format!(
                    "触发词「{key}」同时属于第 {} 和第 {} 条",
                    previous + 1,
                    index + 1
                ));
            }
        }
        let keys = entry_keys(entry);
        if keys.is_empty()
            && !entry
                .get("constant")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        {
            warnings.push(format!("第 {} 条没有触发词，也非法定常驻", index + 1));
        }
        if !keys.is_empty() && keys.iter().all(|key| is_generic_world_key(key)) {
            warnings.push(format!("第 {} 条只有泛化触发词，容易误触发", index + 1));
        }
        let chars = string_field(entry, "content").chars().count();
        if chars > 300 {
            warnings.push(format!("第 {} 条正文 {chars} 字，建议拆成两条", index + 1));
        }
    }
    warnings
}

fn is_generic_world_key(key: &str) -> bool {
    matches!(
        key.trim(),
        "世界"
            | "故事"
            | "剧情"
            | "人物"
            | "设定"
            | "这里"
            | "那里"
            | "他们"
            | "她们"
            | "大家"
            | "我"
            | "你"
            | "他"
            | "她"
    )
}

fn enrich_draft(
    draft: &mut Value,
    source_chars: usize,
    read_chunks: usize,
    instruction: &str,
    issue_count: usize,
) {
    let entries = draft
        .get("world")
        .map(|world| array_field(world, "entries").to_vec())
        .unwrap_or_default();
    let outline_count = array_field(draft, "outline").len();
    let characters = array_field(draft, "characters").to_vec();
    let scenes = array_field(draft, "scenes").to_vec();
    let review_count = array_field(draft, "review").len();
    let start_scene = scenes
        .iter()
        .find(|scene| {
            scene
                .get("starter")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .or_else(|| {
            scenes
                .iter()
                .find(|scene| !string_field(scene, "opening").is_empty())
        })
        .cloned()
        .unwrap_or_else(|| json!({}));
    let scene_name = string_field(&start_scene, "name");
    let opening = {
        let raw = string_field(&start_scene, "opening");
        if !raw.is_empty() {
            raw
        } else {
            characters
                .iter()
                .map(|character| string_field(character, "first_mes"))
                .find(|text| !text.is_empty())
                .unwrap_or_else(|| string_field(draft, "logline"))
        }
    };
    let cast = string_list(&start_scene, "cast");
    let goal = string_field(&start_scene, "goal");
    let mut suggested_actions = vec!["观察四周，确认时间和地点".to_string()];
    if let Some(name) = cast.first() {
        suggested_actions.push(format!("先和{name}搭话"));
    }
    if !goal.is_empty() {
        suggested_actions.push(format!("推进目标：{}", truncate_chars(&goal, 24)));
    } else {
        suggested_actions.push("先按自己的方式介入".to_string());
    }
    let mut player_knows = Vec::new();
    let logline = string_field(draft, "logline");
    if !logline.is_empty() {
        player_knows.push(logline);
    }
    let scene_text = string_field(&start_scene, "scene");
    if !scene_text.is_empty() {
        player_knows.push(format!("当前场景：{scene_text}"));
    }
    let default_role = if instruction.contains("穿越")
        || instruction.contains("外来")
        || instruction.contains("降临")
    {
        "outsider"
    } else if instruction.contains("旁观") {
        "observer"
    } else {
        "protagonist"
    };
    draft["start"] = json!({
        "player_roles": [
            {"id": "protagonist", "label": "原主角", "description": "按原著主角的身份进入"},
            {"id": "outsider", "label": "外来者", "description": "以原著之外的身份进入，不改原著人物关系"},
            {"id": "observer", "label": "旁观者", "description": "不替代任何角色，只观察和推动"},
            {"id": "custom", "label": "自定义", "description": "自己写身份和已知信息"}
        ],
        "default_role": default_role,
        "scene": scene_name,
        "opening": opening,
        "suggested_actions": suggested_actions,
        "player_knows": player_knows
    });
    draft["meta"] = json!({
        "source_chars": source_chars,
        "read_chunks": read_chunks,
        "coverage": "single_chapter",
        "unit_count": outline_count,
        "character_count": characters.len(),
        "scene_count": scenes.len(),
        "world_entry_count": entries.len(),
        "review_count": review_count,
        "issue_count": issue_count,
        "max_chapter_chars": MAX_CHAPTER_CHARS,
        "worldbook_warnings": worldbook_warnings(&entries)
    });
}

fn truncate_chars(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

fn i64_field(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(|value| {
        value
            .as_i64()
            .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
    })
}

fn normalize_draft(draft: &mut Value, fallback_title: &str) {
    normalize_value_text(draft);
    normalize_world_entries(draft);
    normalize_characters(draft);
    normalize_scenes(draft);
    if !draft.is_object() {
        *draft = json!({});
    }
    let title = string_field(draft, "title");
    if title.trim().is_empty() {
        draft["title"] = json!(fallback_title);
    }
    if !draft.get("world").map(Value::is_object).unwrap_or(false) {
        draft["world"] = json!({});
    }
    let book_name = draft
        .get("world")
        .and_then(|world| world.get("book_name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if book_name.is_empty() {
        draft["world"]["book_name"] = json!(string_field(draft, "title"));
    }
    if draft.get("logline").is_none() {
        draft["logline"] = json!("");
    }
    if draft.get("genre").is_none() {
        draft["genre"] = json!([]);
    }
}

fn contains_placeholder(text: &str) -> bool {
    ["未载", "未详", "不详", "未说明", "不详述"]
        .iter()
        .any(|word| text.contains(word))
}

pub(crate) fn novel_issues(draft: &Value) -> Vec<String> {
    novel_issues_with_min(draft, 2)
}

fn min_scenes_for_chars(chars: usize) -> usize {
    chars.div_ceil(7_000).clamp(2, 5)
}

fn novel_issues_with_min(draft: &Value, min_scenes: usize) -> Vec<String> {
    let mut issues = Vec::new();
    let title = string_field(draft, "title");
    if title.trim().is_empty() {
        issues.push("缺书名".into());
    }
    let empty_world = Value::Null;
    let world = draft.get("world").unwrap_or(&empty_world);
    if string_field(world, "book_name").trim().is_empty() {
        issues.push("世界观缺书名".into());
    }
    let entries = array_field(world, "entries");
    if entries.len() < 5 {
        issues.push("世界书少于 5 条，文本世界容易只剩大纲".into());
    }
    if entries.len() > 24 {
        issues.push("世界书超过 24 条，先合并重复设定".into());
    }
    let mut constant_count = 0usize;
    for (index, entry) in entries.iter().enumerate() {
        let content_chars = string_field(entry, "content").chars().count();
        if content_chars < 50 {
            issues.push(format!(
                "世界书第 {} 条正文太短，至少要能独立读懂",
                index + 1
            ));
        }
        if content_chars > 320 {
            issues.push(format!(
                "世界书第 {} 条正文超过 320 字，建议拆条",
                index + 1
            ));
        }
        let keys = entry_keys(entry);
        let constant = entry
            .get("constant")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if constant {
            constant_count += 1;
        }
        if keys.is_empty() && !constant {
            issues.push(format!("世界书第 {} 条没有触发词，也不是常驻", index + 1));
        }
        if !keys.is_empty() && keys.iter().all(|key| is_generic_world_key(key)) {
            issues.push(format!(
                "世界书第 {} 条只用了泛化触发词，容易误触发",
                index + 1
            ));
        }
    }
    if constant_count > 3 {
        issues.push(format!(
            "世界书常驻条目 {constant_count} 条，超过 3 条会挤占上下文"
        ));
    }

    let outline = array_field(draft, "outline");
    if outline.len() < 2 {
        issues.push("大纲少于 2 幕，主线立不住".into());
    }
    for (index, act) in outline.iter().enumerate() {
        if string_field(act, "summary").trim().is_empty() {
            issues.push(format!("大纲第 {} 幕缺摘要", index + 1));
        }
        if string_list(act, "beats").is_empty() {
            issues.push(format!("大纲第 {} 幕缺节拍", index + 1));
        }
    }

    let characters = array_field(draft, "characters");
    if characters.is_empty() {
        issues.push("没有角色".into());
    }
    let mut names = Vec::new();
    for character in characters {
        let name = string_field(character, "name");
        let label = if name.trim().is_empty() {
            "某个角色".to_string()
        } else {
            names.push(name.clone());
            name
        };
        if matches!(
            label.as_str(),
            "众猴"
                | "群猴"
                | "众仙"
                | "百官"
                | "士兵"
                | "众人"
                | "村民"
                | "百姓"
                | "群妖"
                | "妖怪"
                | "群众"
                | "众将"
                | "将士"
                | "路人"
        ) {
            issues.push(format!("角色「{label}」是群体，不是可独立扮演的人物"));
        }
        for (field, label_text) in [
            ("tagline", "一句话身份"),
            ("description", "身份/处境"),
            ("personality", "性格"),
            ("scenario", "入场场景"),
            ("first_mes", "开场白"),
        ] {
            if string_field(character, field).trim().is_empty() {
                issues.push(format!("{label}缺{label_text}"));
            }
        }
        let description = string_field(character, "description");
        if contains_placeholder(&description) {
            issues.push(format!("角色「{label}」用资料缺失占位，改成已知事实"));
        }
    }
    let unique: HashSet<&str> = names.iter().map(String::as_str).collect();
    if unique.len() != names.len() {
        issues.push("角色名有重复".into());
    }

    let scenes = array_field(draft, "scenes");
    if scenes.is_empty() {
        issues.push("没有可玩场景".into());
    }
    if scenes.len() < min_scenes {
        issues.push(format!(
            "场景只有 {} 个，原文跨度至少需要 {} 个，补上被跳过或收束的场景",
            scenes.len(),
            min_scenes
        ));
    }
    let known: HashSet<&str> = names.iter().map(String::as_str).collect();
    for (index, scene) in scenes.iter().enumerate() {
        let label = string_field(scene, "name");
        let label = if label.trim().is_empty() {
            format!("场景 {}", index + 1)
        } else {
            label
        };
        if string_field(scene, "scene").trim().is_empty() {
            issues.push(format!("{label}缺时间地点"));
        }
        if string_field(scene, "opening").trim().is_empty() {
            issues.push(format!("{label}缺开场"));
        }
        for field in ["scene", "opening"] {
            if contains_placeholder(&string_field(scene, field)) {
                issues.push(format!("{label}用资料缺失占位，改成已知事实"));
            }
        }
        let cast = string_list(scene, "cast");
        if cast.is_empty() {
            issues.push(format!("{label}没有 cast"));
        }
        for name in cast.iter() {
            if !known.contains(name.as_str()) {
                issues.push(format!("{label}的 cast「{name}」不在角色表里"));
            }
        }
        let speaker = string_field(scene, "speaker");
        if !speaker.trim().is_empty() && !cast.iter().any(|name| name == &speaker) {
            issues.push(format!("{label}的 speaker 不在 cast 里"));
        }
    }
    issues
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
mod tests {
    use super::*;

    fn valid_draft() -> Value {
        json!({
            "title": "长夜列车",
            "logline": "一个怕黑的列车员，在末班车上捡到一位自称乘客的少女。",
            "genre": ["都市", "怪谈"],
            "tone": "轻喜剧",
            "world": {
                "book_name": "长夜列车",
                "entries": [
                    {"comment": "长夜列车", "kind": "era", "keys": ["长夜列车", "末班车"], "content": "长夜列车是一列只在午夜后发车的城际列车，车厢永远停在第十三号站台，乘客上车后不能在中途打开车窗，否则会被站台遗忘。", "constant": true, "priority": 95, "evidence": "末班车从第十三站台发车"},
                    {"comment": "车票规则", "kind": "rule", "keys": ["车票", "补票"], "content": "车票背面写着乘客最想忘记的一件事，查票时不能替别人回答票面问题；无票乘客必须说出一个真实目的地，否则列车会多出一节车厢。", "constant": false, "priority": 90, "evidence": "车票背面有字"},
                    {"comment": "乘务室", "kind": "place", "keys": ["乘务室", "灯绳"], "content": "乘务室在第三节车厢尽头，灯绳只能由当班列车员拉动；灯灭后车厢里会多出一位乘客，重新点灯也不能让这位乘客消失。", "constant": false, "priority": 65, "evidence": "乘务室的灯不能关"},
                    {"comment": "列车段", "kind": "faction", "keys": ["列车段", "老列车长"], "content": "列车段是长夜列车的运营者，老列车长负责处理无票乘客和失踪车厢；他们知道列车的部分规则，但不会向新列车员解释全部真相。", "constant": false, "priority": 65, "evidence": "老列车长在终点站等"},
                    {"comment": "无影乘客", "kind": "conflict", "keys": ["无影乘客", "没有影子"], "content": "无影乘客是长夜列车最危险的异常：他们没有影子，能坐在任何空座上，却不能被查票；一旦被列车员确认身份，就会开始追问列车员自己的名字。", "constant": false, "priority": 55, "evidence": "阿萤没有影子"},
                    {"comment": "旧事故", "kind": "history", "keys": ["旧事故", "第十三站台"], "content": "十三年前，长夜列车在第十三站台发生过一次脱轨事故，官方记录说无人伤亡；列车段内部却把那天称为“少了一车人”，旧车票至今仍在乘务室抽屉里。", "constant": false, "priority": 35, "evidence": "乘务室抽屉里的旧车票"}
                ]
            },
            "outline": [
                {"act": "第一幕", "title": "末班车", "summary": "主角捡到少女", "beats": ["查票", "发现她没有影子"]},
                {"act": "第二幕", "title": "终点站", "summary": "两人面对列车长", "beats": ["逃票", "谈判"]}
            ],
            "characters": [
                {"name": "林晚", "tagline": "末班车列车员", "role": "protagonist", "description": "怕黑，嘴硬，负责查票", "personality": "吐槽役，遇事先顶嘴", "voice": "短句，先反问再回答", "relationships": "和阿萤是查票与被查的关系", "knows": ["末班车零点后发车", "乘务室的灯不能关"], "unknown": ["阿萤没有影子的原因"], "scenario": "查票", "first_mes": "票呢？", "mes_example": "{{user}}: 没票\n{{char}}: 那就下车。", "tags": ["主角"], "playable": true},
                {"name": "阿萤", "tagline": "没有影子的乘客", "role": "support", "description": "自称坐过站，躲在座位下", "personality": "天然，答非所问", "voice": "轻声，句子很短", "relationships": "被林晚查票", "knows": ["自己坐过站"], "unknown": ["自己为什么没有影子"], "scenario": "躲在座位下", "first_mes": "别开灯。", "mes_example": "{{user}}: 你是谁？\n{{char}}: 乘客。", "tags": ["女主"], "playable": false}
            ],
            "scenes": [
                {"name": "末班车查票", "mode": "group", "cast": ["林晚", "阿萤"], "place": "末班车车厢", "time": "午夜", "scene": "午夜，末班车车厢", "goal": "查清阿萤的票", "entry": "列车员开始查票", "exit": "阿萤说出目的地", "opening": "灯闪了一下。林晚捏着票夹，看见座位下露出一截白色的裙角。", "speaker": "林晚", "starter": true},
                {"name": "乘务室", "mode": "single", "cast": ["林晚"], "place": "乘务室", "time": "午夜", "scene": "乘务室", "goal": "决定是否关灯", "entry": "查票结束后回到乘务室", "exit": "灯绳被拉动", "opening": "林晚把门反锁，灯绳就在手边。", "speaker": "林晚", "starter": false}
            ]
        })
    }

    #[test]
    fn remix_prompt_follows_user_without_presetting_plot() {
        let messages = remix_messages(&valid_draft(), "把大纲改成我穿越到三国，自带皇帝系统");
        let system = &messages[0].content;
        assert!(system.contains("不要预设穿越"));
        assert!(system.contains("只按用户这次的要求"));
        assert!(messages[1].content.contains("把大纲改成我穿越到三国"));
    }

    #[test]
    fn remix_inherits_fields_the_model_leaves_out() {
        let mut draft = json!({"outline": [{"act": "新第一幕"}]});
        inherit_missing_fields(&mut draft, &valid_draft());
        assert_eq!(draft["title"], valid_draft()["title"]);
        assert_eq!(draft["characters"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn more_than_eight_characters_are_not_rejected() {
        let mut draft = valid_draft();
        let base = draft["characters"][0].clone();
        for index in 0..9 {
            let mut character = base.clone();
            character["name"] = json!(format!("角色{index}"));
            draft["characters"].as_array_mut().unwrap().push(character);
        }
        let issues = novel_issues(&draft);
        assert!(
            !issues.iter().any(|issue| issue.contains("超过 8")),
            "{issues:?}"
        );
    }

    #[test]
    fn remix_flags_missing_protagonist_and_system() {
        let mut draft = valid_draft();
        for character in draft["characters"].as_array_mut().unwrap() {
            character["tags"] = json!([]);
        }
        let issues = remix_requirement_issues("我穿越成少帝，自带皇帝系统，把大纲改成三国", &draft);
        assert!(issues.iter().any(|issue| issue.contains("主角")));
        assert!(issues.iter().any(|issue| issue.contains("系统")));
    }

    #[test]
    fn split_chunks_single_chunk_keeps_whole_chapter() {
        let text = format!(
            "第1节\n{}\n第2节\n{}",
            "雨".repeat(20_000),
            "风".repeat(8_000)
        );
        let chunks = split_chunks(&text, 30_000, 1);
        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].contains("第1节"));
        assert!(chunks[0].contains("第2节"));
        assert!(chunks[0].contains("风"));
    }

    #[test]
    fn split_chunks_keeps_head_and_tail() {
        let text = (1..=80)
            .map(|index| format!("第{}章\n{}", index, "雨".repeat(400)))
            .collect::<Vec<_>>()
            .join("\n");
        let chunks = split_chunks(&text, 2_000, 4);
        assert_eq!(chunks.len(), 4);
        assert!(chunks[0].contains("第1章"));
        assert!(chunks[3].contains("第80章"));
    }

    #[test]
    fn valid_draft_passes_checks() {
        assert!(
            novel_issues(&valid_draft()).is_empty(),
            "{:?}",
            novel_issues(&valid_draft())
        );
    }

    #[test]
    fn bad_cast_and_missing_outline_are_reported() {
        let mut draft = valid_draft();
        draft["outline"] = json!([]);
        draft["scenes"][0]["cast"] = json!(["不存在的人"]);
        let issues = novel_issues(&draft);
        assert!(issues.iter().any(|issue| issue.contains("大纲少于")));
        assert!(issues.iter().any(|issue| issue.contains("不在角色表里")));
    }

    #[test]
    fn placeholder_text_is_reported() {
        let mut draft = valid_draft();
        draft["characters"][0]["description"] = json!("姓名、来历未详");
        let issues = novel_issues(&draft);
        assert!(
            issues.iter().any(|issue| issue.contains("资料缺失占位")),
            "{issues:?}"
        );
    }

    #[test]
    fn scene_shortage_is_reported() {
        let mut draft = valid_draft();
        draft["scenes"].as_array_mut().unwrap().truncate(1);
        let issues = novel_issues_with_min(&draft, 2);
        assert!(
            issues.iter().any(|issue| issue.contains("场景只有 1 个")),
            "{issues:?}"
        );
    }

    #[test]
    fn build_book_includes_outline_and_intro() {
        let book = build_book(&valid_draft());
        assert!(
            book.entries
                .values()
                .any(|entry| entry.comment == "主线大纲")
        );
        assert!(
            book.entries
                .values()
                .any(|entry| entry.comment == "故事导语")
        );
        let intro = book
            .entries
            .values()
            .find(|entry| entry.comment == "故事导语")
            .unwrap();
        assert!(intro.content.contains("作品：长夜列车"));
        assert!(
            book.entries.values().filter(|entry| entry.constant).count() <= 3,
            "故事导语不能把常驻条目挤到 3 条以上"
        );
        assert!(book.entries.values().all(|entry| entry.probability == 100));
    }

    #[test]
    fn intro_yields_constant_slot_when_worldbook_already_has_three() {
        let mut draft = valid_draft();
        let entries = draft["world"]["entries"].as_array_mut().unwrap();
        entries[1]["constant"] = json!(true);
        entries[2]["constant"] = json!(true);
        let book = build_book(&draft);
        assert_eq!(
            book.entries.values().filter(|entry| entry.constant).count(),
            3
        );
        let intro = book
            .entries
            .values()
            .find(|entry| entry.comment == "故事导语")
            .unwrap();
        assert!(!intro.constant);
    }

    #[test]
    fn build_book_keeps_worldbook_metadata() {
        let book = build_book(&valid_draft());
        let entry = book
            .entries
            .values()
            .find(|entry| entry.comment == "长夜列车")
            .expect("世界书条目应写入");
        assert!(entry.constant);
        assert_eq!(entry.key, vec!["长夜列车", "末班车"]);
        assert_eq!(entry.extensions["novel"]["kind"], "era");
        assert_eq!(entry.extensions["novel"]["priority"], 95);
    }

    #[test]
    fn enrich_draft_adds_meta_and_start_pack() {
        let mut draft = valid_draft();
        normalize_draft(&mut draft, "长夜列车");
        enrich_draft(&mut draft, 800, 1, "按原著主角视角", 0);
        assert_eq!(draft["meta"]["unit_count"], 2);
        assert_eq!(draft["meta"]["character_count"], 2);
        assert_eq!(draft["meta"]["scene_count"], 2);
        assert_eq!(draft["meta"]["world_entry_count"], 6);
        assert_eq!(draft["start"]["default_role"], "protagonist");
        assert_eq!(draft["start"]["scene"], "末班车查票");
        assert!(!draft["start"]["opening"].as_str().unwrap().is_empty());
        assert!(
            draft["start"]["suggested_actions"]
                .as_array()
                .unwrap()
                .len()
                >= 2
        );
    }

    #[test]
    fn thin_worldbook_entry_is_reported() {
        let mut draft = valid_draft();
        draft["world"]["entries"][0]["content"] = json!("太短");
        let issues = novel_issues(&draft);
        assert!(
            issues.iter().any(|issue| issue.contains("正文太短")),
            "{issues:?}"
        );
    }

    #[test]
    fn duplicate_worldbook_keys_warn_but_do_not_block() {
        let mut draft = valid_draft();
        draft["world"]["entries"][1]["keys"] = json!(["长夜列车"]);
        let issues = novel_issues(&draft);
        assert!(
            !issues.iter().any(|issue| issue.contains("重复")),
            "{issues:?}"
        );
        let warnings = worldbook_warnings(array_field(&draft["world"], "entries"));
        assert!(
            warnings.iter().any(|warning| warning.contains("同时属于")),
            "{warnings:?}"
        );
    }

    #[test]
    fn collective_character_is_reported() {
        let mut draft = valid_draft();
        draft["characters"][0]["name"] = json!("众猴");
        let issues = novel_issues(&draft);
        assert!(
            issues.iter().any(|issue| issue.contains("是群体")),
            "{issues:?}"
        );
    }

    #[test]
    fn normalizes_common_variant_chars() {
        let mut value = json!({
            "name": "水臓洞",
            "scene": "羣猴在靑松林下",
            "nested": ["迺是花果山", 42]
        });
        normalize_value_text(&mut value);
        assert_eq!(value["name"], "水脏洞");
        assert_eq!(value["scene"], "群猴在青松林下");
        assert_eq!(value["nested"][0], "乃是花果山");
        assert_eq!(value["nested"][1], 42);
    }

    #[test]
    fn character_graph_merges_aliases_and_drops_group_names() {
        let graph = normalize_character_graph(&json!({
            "characters": [
                {"name": "林晚", "aliases": ["小林子", ""], "tier": "core", "evidence": "林晚捏着票夹"},
                {"name": "林晚", "aliases": ["重复"], "tier": "core", "evidence": "重复卡"},
                {"name": "众猴", "tier": "minor", "evidence": "群体"},
                {"name": "阿萤", "aliases": ["白衣乘客"], "tier": "support", "evidence": "裙角"}
            ],
            "unresolved": ["那妇人"]
        }));
        let characters = array_field(&graph, "characters");
        assert_eq!(characters.len(), 2);
        assert_eq!(characters[0]["name"], "林晚");
        assert_eq!(characters[0]["aliases"], json!(["小林子"]));
        assert_eq!(characters[1]["tier"], "support");
        assert_eq!(graph["unresolved"], json!(["那妇人"]));
    }

    #[test]
    fn review_issues_drop_blank_and_clamp_to_eight() {
        let mut issues = (1..=9)
            .map(|index| json!({"kind": "missing_scene", "severity": "high", "detail": format!("问题 {index}")}))
            .collect::<Vec<_>>();
        issues.push(json!({"kind": "missing_scene", "detail": " "}));
        let review = normalize_review(&json!({"issues": issues}));
        assert_eq!(review.len(), 8);
        assert_eq!(review[0]["detail"], "问题 1");
        assert_eq!(review[7]["detail"], "问题 8");
    }

    #[test]
    fn review_keeps_structured_target_fields() {
        let review = normalize_review(&json!({
            "issues": [{
                "kind": "missing_scene",
                "severity": "high",
                "target_type": "scene",
                "target_id": "末班车查票",
                "field": "cast",
                "detail": "阿萤没有进入场景",
                "evidence": "场景 cast 只有林晚",
                "fix": "把阿萤加进 cast"
            }]
        }));
        assert_eq!(review[0]["target_type"], "scene");
        assert_eq!(review[0]["target_id"], "末班车查票");
        assert_eq!(review[0]["field"], "cast");
    }

    #[test]
    fn merge_chapter_book_appends_and_keeps_one_intro() {
        let mut book = build_book(&valid_draft());
        let before = book.entries.len();
        let mut chapter_two = valid_draft();
        chapter_two["world"]["entries"][0]["content"] = json!(
            "长夜列车这一夜没有按时刻表发车，第十三号站台的钟停在零点；上车的人都说自己买过票，但没有一个人记得票价。"
        );
        chapter_two["world"]["entries"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "comment": "终点站月台",
                "kind": "place",
                "keys": ["终点站", "月台"],
                "content": "终点站月台没有站牌，只有一盏一直亮着的灯；列车员如果在这里下车，就会忘记自己值过哪一班车。",
                "constant": false,
                "priority": 60,
                "evidence": "列车停在无站牌的月台"
            }));
        chapter_two["outline"] = json!([
            {"act": "第三幕", "title": "终点站月台", "summary": "林晚在无站牌月台做选择。", "beats": ["停车", "看见灯", "决定下车"]}
        ]);
        merge_chapter_book(&mut book, &chapter_two, 2, "chapter-two-hash").unwrap();
        assert!(book.entries.len() > before);
        assert_eq!(
            book.entries
                .values()
                .filter(|entry| entry.comment == "故事导语")
                .count(),
            1
        );
        assert!(
            book.entries
                .values()
                .any(|entry| entry.comment == "第2章·主线大纲")
        );
        let era = book
            .entries
            .values()
            .find(|entry| entry.comment == "长夜列车")
            .unwrap();
        assert!(era.content.contains("【第2章补充】"), "{}", era.content);
        assert_eq!(era.extensions["novel"]["last_chapter"], 2);
        let appended = book
            .entries
            .values()
            .find(|entry| entry.comment == "终点站月台")
            .unwrap();
        assert_eq!(appended.extensions["novel"]["chapter"], 2);
        assert_eq!(
            appended.extensions["novel"]["source_hash"],
            "chapter-two-hash"
        );
        assert!(
            book.entries.values().filter(|entry| entry.constant).count() <= 3,
            "追加后常驻条目必须仍然不超过 3 条"
        );
    }
}
