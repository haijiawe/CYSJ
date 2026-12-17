//! 设定库与记忆的 RAG 检索工具。

use super::helpers::*;
use super::*;

pub(super) struct RagSearchTool {
    pub(super) store: Store,
    pub(super) default_world: String,
}

#[async_trait]
impl Tool for RagSearchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "rag.search",
            "跨世界书、聊天、记忆和小说项目做统一检索，返回片段、来源和 citation。使用词面子串匹配，不伪装成语义向量检索。只读。",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "检索词"},
                    "sources": {
                        "type": "array",
                        "items": {"type": "string", "enum": ["worldbook", "chat", "memory", "novel"]},
                        "description": "默认全部"
                    },
                    "world": {"type": "string", "description": "世界书范围；省略时使用当前世界"},
                    "character_id": {"type": "string", "description": "聊天/记忆范围的角色"},
                    "chat_id": {"type": "string", "description": "聊天范围的具体会话"},
                    "project_id": {"type": "string", "description": "小说项目范围"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 20}
                },
                "required": ["query"]
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let query = required_text(&arguments, "query")?;
        let terms = query_terms(&query);
        if terms.is_empty() {
            return Err(ToolError::InvalidArguments("query 不能为空".into()));
        }
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(8)
            .clamp(1, 20) as usize;
        let sources = arguments
            .get("sources")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|| {
                vec![
                    "worldbook".into(),
                    "chat".into(),
                    "memory".into(),
                    "novel".into(),
                ]
            });
        for source in &sources {
            if !matches!(source.as_str(), "worldbook" | "chat" | "memory" | "novel") {
                return Err(ToolError::InvalidArguments(format!(
                    "不支持的 source: {source}"
                )));
            }
        }

        let mut hits: Vec<Value> = Vec::new();

        if sources.iter().any(|source| source == "worldbook") {
            // 显式 world 必须存在，避免拼错世界名后静默返回 0 命中。
            // 未显式指定时优先当前世界；当前世界不存在（例如服务端默认世界
            // 与数据目录不一致）则跨全部世界书检索，而不是假装没有内容。
            let worlds = if let Some(world) = optional_text(&arguments, "world") {
                if !self.store.world_exists(&world) {
                    return Err(ToolError::InvalidArguments(format!(
                        "世界书 {world} 不存在"
                    )));
                }
                vec![world]
            } else if self.store.world_exists(&self.default_world) {
                vec![self.default_world.clone()]
            } else {
                world_names(&self.store)?
            };
            for world in worlds {
                let book = self
                    .store
                    .load_world(&world)
                    .map_err(|err| ToolError::Failed(err.to_string()))?;
                for (id, entry) in book.entries {
                    let title = if entry.comment.trim().is_empty() {
                        entry.key.join("、")
                    } else {
                        entry.comment.clone()
                    };
                    let mut score = score_text(&entry.content, &terms, 1);
                    score += score_text(&entry.key.join(" "), &terms, 3);
                    score += score_text(&title, &terms, 2);
                    if score == 0 {
                        continue;
                    }
                    hits.push(json!({
                        "source": "worldbook",
                        "id": id,
                        "title": title,
                        "snippet": snippet(&entry.content, &query, 180),
                        "score": score,
                        "citation": format!("worldbook:{world}/{id}"),
                        "world": world
                    }));
                }
            }
        }

        if sources.iter().any(|source| source == "chat") {
            let character_filter =
                optional_text(&arguments, "character_id").or_else(|| context.actor_id.clone());
            let chat_filter =
                optional_text(&arguments, "chat_id").or_else(|| context.chat_id.clone());
            let chat_hits = self
                .store
                .search_chats(&query, 40)
                .map_err(|err| ToolError::Failed(err.to_string()))?;
            for hit in chat_hits {
                if let Some(character) = character_filter.as_deref()
                    && hit.character_id.as_deref() != Some(character)
                {
                    continue;
                }
                if let Some(chat) = chat_filter.as_deref()
                    && hit.chat_id != chat
                {
                    continue;
                }
                hits.push(json!({
                    "source": "chat",
                    "id": format!("{}#{}", hit.chat_id, hit.message_index),
                    "title": format!("{} / {}", hit.owner_name, hit.title),
                    "snippet": hit.snippet,
                    "score": 2 + hit.matched_messages as u64,
                    "citation": format!("chat:{}:{}#{}", hit.character_id.as_deref().unwrap_or("group"), hit.chat_id, hit.message_index),
                    "character_id": hit.character_id,
                    "chat_id": hit.chat_id
                }));
            }
        }

        if sources.iter().any(|source| source == "memory") {
            let search_context = ToolContext {
                run_id: context.run_id.clone(),
                step: context.step,
                actor_id: optional_text(&arguments, "character_id")
                    .or_else(|| context.actor_id.clone()),
                chat_id: optional_text(&arguments, "chat_id").or_else(|| context.chat_id.clone()),
            };
            let mut scopes = vec![MemoryScope::Global];
            scopes.extend(available_memory_scopes(&search_context)?);
            scopes.dedup();
            for (scope, records) in memory_scope_records(&self.store, &scopes)? {
                for record in records {
                    let text = memory_text(&record);
                    let score = score_text(&text, &terms, 1);
                    if score == 0 {
                        continue;
                    }
                    hits.push(json!({
                        "source": "memory",
                        "id": record.id,
                        "title": record.text.chars().take(40).collect::<String>(),
                        "snippet": snippet(&text, &query, 180),
                        "score": score + record.normalized_importance() as u64 / 20,
                        "citation": format!("memory:{}:{}", scope.owner_key(), record.id),
                        "scope": scope.owner_key(),
                        "kind": record.kind
                    }));
                }
            }
        }

        if sources.iter().any(|source| source == "novel") {
            let project_filter = optional_text(&arguments, "project_id");
            let projects = self
                .store
                .list_novel_projects()
                .map_err(|err| ToolError::Failed(err.to_string()))?;
            for project in projects {
                let project_id = project
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                if project_filter.as_deref().is_some_and(|id| id != project_id) {
                    continue;
                }
                let title = project
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("未命名小说");
                let mut score = score_text(title, &terms, 3);
                if score == 0 {
                    score += score_text(
                        &json_string(&project.get("adopted_world").cloned().unwrap_or(Value::Null)),
                        &terms,
                        2,
                    );
                }
                let outline = project
                    .pointer("/draft/outline")
                    .cloned()
                    .unwrap_or(Value::Null);
                let outline_text = json_string(&outline);
                score += score_text(&outline_text, &terms, 2);
                if let Some(chapters) = project.get("chapters").and_then(Value::as_array) {
                    for chapter in chapters {
                        let mut chapter_score = 0;
                        let index = chapter
                            .get("index")
                            .and_then(Value::as_u64)
                            .unwrap_or_default();
                        let chapter_title = chapter
                            .get("title")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        chapter_score += score_text(chapter_title, &terms, 3);
                        chapter_score += score_text(
                            &json_string(chapter.get("starter").unwrap_or(&Value::Null)),
                            &terms,
                            1,
                        );
                        if chapter_score == 0 {
                            continue;
                        }
                        hits.push(json!({
                            "source": "novel",
                            "id": format!("{project_id}/chapter/{index}"),
                            "title": format!("{title} / 第{index}章 {chapter_title}"),
                            "snippet": snippet(&json_string(chapter), &query, 180),
                            "score": chapter_score,
                            "citation": format!("novel:{project_id}/chapter:{index}"),
                            "project_id": project_id,
                            "chapter_index": index
                        }));
                    }
                }
                if score > 0 {
                    hits.push(json!({
                        "source": "novel",
                        "id": project_id.clone(),
                        "title": title,
                        "snippet": snippet(&outline_text, &query, 180),
                        "score": score,
                        "citation": format!("novel:{project_id}"),
                        "project_id": project_id,
                        "chapter_index": Value::Null
                    }));
                }
            }
        }

        hits.sort_by(|left, right| {
            right
                .get("score")
                .and_then(Value::as_u64)
                .cmp(&left.get("score").and_then(Value::as_u64))
                .then_with(|| {
                    left.get("source")
                        .and_then(Value::as_str)
                        .cmp(&right.get("source").and_then(Value::as_str))
                })
        });
        hits.truncate(limit);
        Ok(json!({
            "query": query,
            "sources": sources,
            "count": hits.len(),
            "hits": hits,
            "method": "lexical_substring"
        }))
    }
}

// ---------------------------------------------------------------------------
// memory.consolidate
// ---------------------------------------------------------------------------
