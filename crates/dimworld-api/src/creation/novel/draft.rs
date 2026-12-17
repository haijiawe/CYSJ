//! 小说草稿生成与用户改编。

use super::book::{array_field, string_field, string_list};
use super::text::sha256_hex;
use super::*;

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

pub(super) fn remix_messages(draft: &Value, instruction: &str) -> Vec<InMessage> {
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

pub(super) fn inherit_missing_fields(draft: &mut Value, previous: &Value) {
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

pub(super) fn remix_requirement_issues(instruction: &str, draft: &Value) -> Vec<String> {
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
