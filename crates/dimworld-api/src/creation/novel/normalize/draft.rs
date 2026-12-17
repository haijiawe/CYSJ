//! 小说规范化：draft

use super::*;

pub(crate) fn normalize_characters(draft: &mut Value) {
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

pub(crate) fn normalize_character_role(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "protagonist" | "主角" => "protagonist",
        "antagonist" | "反派" => "antagonist",
        "support" | "配角" => "support",
        "npc" | "功能" => "npc",
        _ => "npc",
    }
    .to_string()
}

pub(crate) fn normalize_scenes(draft: &mut Value) {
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

pub(crate) fn worldbook_warnings(entries: &[Value]) -> Vec<String> {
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

pub(crate) fn is_generic_world_key(key: &str) -> bool {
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

pub(crate) fn enrich_draft(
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

pub(crate) fn truncate_chars(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

pub(crate) fn i64_field(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(|value| {
        value
            .as_i64()
            .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
    })
}

pub(crate) fn normalize_draft(draft: &mut Value, fallback_title: &str) {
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

pub(crate) fn contains_placeholder(text: &str) -> bool {
    ["未载", "未详", "不详", "未说明", "不详述"]
        .iter()
        .any(|word| text.contains(word))
}

pub(crate) fn novel_issues(draft: &Value) -> Vec<String> {
    novel_issues_with_min(draft, 2)
}

pub(crate) fn min_scenes_for_chars(chars: usize) -> usize {
    chars.div_ceil(7_000).clamp(2, 5)
}

pub(crate) fn novel_issues_with_min(draft: &Value, min_scenes: usize) -> Vec<String> {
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
