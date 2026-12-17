//! 小说项目列表、检索、整本索引与原文读取。

use super::book::string_field;
use super::text::{chapter_preview, dialogue_ratio, sha256_hex, split_whole_book};
use super::*;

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

pub(super) fn project_search_hit(project: &Value, needle: &str) -> Option<Value> {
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

pub(super) fn project_source_search_hits(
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

pub(super) struct SearchCandidate {
    label: String,
    text: String,
    score: i64,
    chapter_index: Option<u64>,
    chapter_title: Option<String>,
}

pub(super) fn push_search_candidate(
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

pub(super) fn joined_text(value: Option<&Value>) -> String {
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

pub(super) fn snippet_for_query(text: &str, needle: &str) -> Option<String> {
    let char_index = crate::search_text::lowercase_char_index(text, needle)?;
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
