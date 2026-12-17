//! 小说规范化：pipeline

use super::*;

pub(crate) async fn run_json_stage(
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
            None,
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

pub(crate) fn merge_agentic_sections(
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

pub(crate) fn agentic_coverage_issues(story_map: &Value, draft: &Value) -> Vec<String> {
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

pub(crate) fn is_group_like_name(name: &str) -> bool {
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

pub(crate) fn normalize_character_graph(value: &Value) -> Value {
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

pub(crate) fn graph_required_names(graph: &Value, story_map: &Value) -> Vec<String> {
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

pub(crate) fn story_character_names(story_map: &Value) -> Vec<String> {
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

pub(crate) fn sanitize_scene_cast(scenes: &mut Value, names: &[String]) -> usize {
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

pub(crate) async fn run_agentic_pipeline(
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
