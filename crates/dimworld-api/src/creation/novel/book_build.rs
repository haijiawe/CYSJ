//! 从小说草稿构建故事圣经与大纲文本。

use super::*;

pub(crate) fn build_book(draft: &Value) -> WorldInfoBook {
    let mut book = WorldInfoBook::default();
    let title = string_field(draft, "title");
    let logline = string_field(draft, "logline");
    let genre = string_list(draft, "genre").join(" / ");
    let world_draft = draft.get("world");
    let mut profile = dimworld_domain::WorldProfile {
        genre: world_draft
            .map(|w| string_field(w, "genre"))
            .unwrap_or_default(),
        summary: world_draft
            .map(|w| string_field(w, "summary"))
            .unwrap_or_default(),
        era: world_draft
            .map(|w| string_field(w, "era"))
            .unwrap_or_default(),
        tone: world_draft
            .map(|w| string_field(w, "tone"))
            .unwrap_or_default(),
        tags: world_draft
            .map(|w| string_list(w, "tags"))
            .unwrap_or_default(),
        custom_fields: Vec::new(),
    };
    if profile.genre.trim().is_empty() {
        profile.genre = genre.clone();
    }
    if profile.summary.trim().is_empty() {
        profile.summary = logline.clone();
    }
    if profile.tone.trim().is_empty() {
        profile.tone = string_field(draft, "tone");
    }
    if profile.tags.is_empty() {
        profile.tags = string_list(draft, "genre");
    }
    if let Some(custom) = world_draft
        .and_then(|w| w.get("custom_fields"))
        .and_then(Value::as_array)
    {
        profile.custom_fields = custom
            .iter()
            .filter_map(|item| {
                let key = string_field(item, "key");
                if key.is_empty() {
                    return None;
                }
                Some(dimworld_domain::WorldCustomField {
                    key,
                    value: string_field(item, "value"),
                    note: string_field(item, "note"),
                })
            })
            .collect();
    }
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
    book.profile = profile;
    book
}

pub(crate) fn outline_text(draft: &Value) -> String {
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
