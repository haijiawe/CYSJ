//! 小说规范化：messages

use super::*;

#[path = "messages_prompts.rs"]
mod prompts;
pub(crate) use prompts::*;

pub(crate) fn normalize_text(text: &str) -> String {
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
pub(crate) fn split_chunks(text: &str, chunk_chars: usize, max_chunks: usize) -> Vec<String> {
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

pub(crate) fn guess_title(text: &str) -> String {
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

pub(crate) fn chunk_messages(
    title: &str,
    chunk: &str,
    index: usize,
    total: usize,
) -> Vec<InMessage> {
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

pub(crate) fn chunk_retry_messages(
    title: &str,
    chunk: &str,
    index: usize,
    total: usize,
) -> Vec<InMessage> {
    let mut messages = chunk_messages(title, chunk, index, total);
    messages[1].content.push_str(
        "\n上一次输出被截断或不是完整 JSON。请压缩后重试：summary 80 字内，characters 最多 3 个，settings 最多 4 条，events 最多 4 条，scenes 只留 1 个；所有字段更短，直接输出完整 JSON。",
    );
    messages
}

pub(crate) fn normalize_review(value: &Value) -> Vec<Value> {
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
