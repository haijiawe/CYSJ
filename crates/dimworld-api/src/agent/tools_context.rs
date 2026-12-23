//! 记忆检索、写入、观察回读与上下文检索工具。

use super::*;

pub(crate) struct MemorySearchTool {
    pub(crate) store: Store,
}

#[async_trait]
impl Tool for MemorySearchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "memory.search",
            "搜索全局、当前角色和当前会话的长期记忆；只读。",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "记忆关键词；留空返回高重要度记忆"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 20}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let query = arguments
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(8)
            .clamp(1, 20) as usize;
        let mut scopes = vec![MemoryScope::Global];
        if let Some(actor_id) = context.actor_id.as_deref().filter(|id| !id.is_empty()) {
            scopes.push(MemoryScope::Character {
                character_id: actor_id.to_string(),
            });
            if let Some(chat_id) = context.chat_id.as_deref().filter(|id| !id.is_empty()) {
                scopes.push(MemoryScope::Chat {
                    character_id: actor_id.to_string(),
                    chat_id: chat_id.to_string(),
                });
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut records = Vec::new();
        for scope in scopes {
            let items = self
                .store
                .load_memory(&scope)
                .map_err(|err| ToolError::Failed(err.to_string()))?;
            for item in items {
                if !seen.insert(item.id.clone()) {
                    continue;
                }
                let haystack = format!("{} {}", item.text, item.tags.join(" ")).to_lowercase();
                if query.is_empty() || haystack.contains(&query) {
                    records.push(item);
                }
            }
        }
        records.sort_by(|left, right| {
            right
                .importance
                .cmp(&left.importance)
                .then(right.updated_at_ms.cmp(&left.updated_at_ms))
        });
        records.truncate(limit);
        Ok(json!({"query": query, "count": records.len(), "records": records}))
    }
}

pub(crate) struct MemoryWriteTool {
    pub(crate) store: Store,
}

#[async_trait]
impl Tool for MemoryWriteTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "memory.write",
            "把一条明确的长期记忆写入当前会话/角色/全局记忆；写操作需要 allow_write。",
            json!({
                "type": "object",
                "properties": {
                    "text": {"type": "string", "description": "要记住的事实，尽量短而明确"},
                    "kind": {"type": "string", "enum": ["fact", "event", "relationship", "promise", "preference", "secret", "world_state", "summary"]},
                    "importance": {"type": "integer", "minimum": 0, "maximum": 100},
                    "subject": {"type": "string", "description": "可选：这条记忆关于谁"}
                },
                "required": ["text"]
            }),
            ToolPermission::Write,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let text = arguments
            .get("text")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| ToolError::InvalidArguments("text 不能为空".into()))?;
        let kind = arguments
            .get("kind")
            .and_then(Value::as_str)
            .map(memory_kind_from_str)
            .unwrap_or(MemoryKind::Fact);
        let importance = arguments
            .get("importance")
            .and_then(Value::as_u64)
            .unwrap_or(60)
            .min(100) as u8;
        let subject = arguments
            .get("subject")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let (scope, source) = match (
            context.actor_id.as_deref().filter(|id| !id.is_empty()),
            context.chat_id.as_deref().filter(|id| !id.is_empty()),
        ) {
            (Some(actor_id), Some(chat_id)) => (
                MemoryScope::Chat {
                    character_id: actor_id.to_string(),
                    chat_id: chat_id.to_string(),
                },
                MemorySource {
                    chat_kind: "chat".into(),
                    character_id: Some(actor_id.to_string()),
                    chat_id: chat_id.to_string(),
                    ..Default::default()
                },
            ),
            (Some(actor_id), None) => (
                MemoryScope::Character {
                    character_id: actor_id.to_string(),
                },
                MemorySource {
                    chat_kind: "character".into(),
                    character_id: Some(actor_id.to_string()),
                    ..Default::default()
                },
            ),
            _ => (MemoryScope::Global, MemorySource::default()),
        };
        let saved = self
            .store
            .save_memory_record(&MemoryRecord {
                scope,
                subject,
                kind,
                text: text.to_string(),
                importance,
                confidence: 0.8,
                visibility: MemoryVisibility::Shared,
                source,
                ..Default::default()
            })
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        Ok(json!({
            "id": saved.id,
            "scope": saved.scope,
            "kind": saved.kind,
            "text": saved.text
        }))
    }
}

pub(crate) fn memory_kind_from_str(value: &str) -> MemoryKind {
    match value {
        "event" => MemoryKind::Event,
        "relationship" => MemoryKind::Relationship,
        "promise" => MemoryKind::Promise,
        "preference" => MemoryKind::Preference,
        "secret" => MemoryKind::Secret,
        "world_state" => MemoryKind::WorldState,
        "summary" => MemoryKind::Summary,
        _ => MemoryKind::Fact,
    }
}

/// 当规划提示词为控制上下文而截断 observation 时，模型可以按步号取回完整输出。
/// 只读当前 run，且 step 从 1 开始；不能跨 run 访问。
pub(crate) struct ObservationReadTool {
    pub(crate) store: FileAgentRunStore,
}

#[async_trait]
impl Tool for ObservationReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "observation.read",
            "读取当前运行某一步的完整工具 observation。只有规划提示词提示“输出已截断”时才需要调用；step 从 1 开始。",
            json!({
                "type": "object",
                "properties": {
                    "step": {"type": "integer", "minimum": 1, "description": "步骤号，从 1 开始"}
                },
                "required": ["step"]
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        if context.run_id.trim().is_empty() {
            return Err(ToolError::Failed(
                "当前运行没有 run_id，无法读取轨迹".into(),
            ));
        }
        let step = arguments
            .get("step")
            .and_then(Value::as_u64)
            .filter(|step| *step >= 1)
            .ok_or_else(|| ToolError::InvalidArguments("step 必须是大于等于 1 的整数".into()))?
            as usize;
        let store = self.store.clone();
        let run_id = context.run_id.clone();
        let run = tokio::task::spawn_blocking(move || store.get(&run_id))
            .await
            .map_err(|err| ToolError::Failed(format!("读取运行轨迹任务失败: {err}")))?
            .map_err(|err| ToolError::Failed(err.to_string()))?
            .ok_or_else(|| ToolError::Failed("当前运行轨迹尚未落盘，请稍后重试".into()))?;
        let step_data = run
            .steps
            .iter()
            .find(|step_data| step_data.index + 1 == step)
            .ok_or_else(|| ToolError::Failed(format!("第 {step} 步不存在")))?;
        Ok(json!({
            "step": step,
            "action": step_data.action,
            "observation": step_data.observation,
            "error": step_data.error,
        }))
    }
}

pub(crate) struct ContextSearchTool {
    pub(crate) store: FileAgentRunStore,
}

#[async_trait]
impl Tool for ContextSearchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "context.search",
            "搜索当前运行已登记的上下文压缩块摘要；命中的 id 可用 context.restore 取回原文。",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "摘要关键词；空表示列出全部块"}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        if context.run_id.trim().is_empty() {
            return Err(ToolError::Failed(
                "当前运行没有 run_id，无法检索上下文".into(),
            ));
        }
        let query = arguments
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let store = self.store.clone();
        let run_id = context.run_id.clone();
        let search_query = query.clone();
        let hits = tokio::task::spawn_blocking(move || {
            let journal = store.journal_for(&run_id)?;
            journal
                .context_ledger()
                .map(|ledger| ledger.search(&search_query))
        })
        .await
        .map_err(|err| ToolError::Failed(format!("检索上下文任务失败: {err}")))?
        .map_err(|err| ToolError::Failed(err.to_string()))?;
        Ok(json!({"query": query, "count": hits.len(), "hits": hits}))
    }
}

pub(crate) struct ContextRestoreTool {
    pub(crate) store: FileAgentRunStore,
}

#[async_trait]
impl Tool for ContextRestoreTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "context.restore",
            "按块 id 取回被压缩区间的 checkpoint 与插话原文；原文来自只追加日志，不是摘要。",
            json!({
                "type": "object",
                "properties": {
                    "block_id": {"type": "string", "description": "context.search 返回的块 id"}
                },
                "required": ["block_id"]
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        if context.run_id.trim().is_empty() {
            return Err(ToolError::Failed(
                "当前运行没有 run_id，无法恢复上下文".into(),
            ));
        }
        let block_id = arguments
            .get("block_id")
            .and_then(Value::as_str)
            .filter(|id| !id.trim().is_empty())
            .ok_or_else(|| ToolError::InvalidArguments("block_id 不能为空".into()))?
            .to_string();
        let store = self.store.clone();
        let run_id = context.run_id.clone();
        let lookup_id = block_id.clone();
        let restored = tokio::task::spawn_blocking(move || {
            let journal = store.journal_for(&run_id)?;
            let block = journal.context_block(&lookup_id)?;
            let Some(block) = block else {
                return Ok::<Option<Value>, RunStoreError>(None);
            };
            let events = journal.read_events()?;
            let runs = events
                .iter()
                .filter(|event| block.covers(event.seq))
                .filter_map(|event| event.run.clone())
                .collect::<Vec<_>>();
            let steers = events
                .iter()
                .filter(|event| block.covers(event.seq))
                .filter_map(|event| event.text.clone())
                .collect::<Vec<_>>();
            Ok(Some(
                json!({"block": block, "runs": runs, "steers": steers}),
            ))
        })
        .await
        .map_err(|err| ToolError::Failed(format!("恢复上下文任务失败: {err}")))?
        .map_err(|err| ToolError::Failed(err.to_string()))?;
        restored.ok_or_else(|| ToolError::Failed(format!("上下文块不存在: {block_id}")))
    }
}
