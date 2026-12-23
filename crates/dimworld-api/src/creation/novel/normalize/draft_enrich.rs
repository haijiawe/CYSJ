//! 小说草稿的世界书、角色与结构补全。

use super::*;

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
