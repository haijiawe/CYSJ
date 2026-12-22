//! `tools` 段：从 `mod.rs` 切出来的独立模块。

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::agent_general::Workspace;
use async_trait::async_trait;
use axum::http::StatusCode;
use dimworld_agent::{
    FileAgentRunStore, RunStoreError, Tool, ToolCapability, ToolContext, ToolError, ToolPermission,
    ToolRegistry, ToolSpec,
};
use dimworld_domain::{
    MemoryKind, MemoryRecord, MemoryScope, MemorySource, MemoryVisibility, SceneState,
};
use dimworld_store::Store;
use serde_json::{Value, json};

use crate::{ApiError, ApiState};

use super::*;

pub(super) struct SubagentReadTool {
    pub(super) store: FileAgentRunStore,
}

/// 单条 observation / 答复截到多少字符。轨迹可能很长，父模型只需要看清发生了什么。
const SUBAGENT_READ_CLIP: usize = 1200;

fn clip(value: &str, max: usize) -> String {
    let mut out: String = value.chars().take(max).collect();
    if value.chars().count() > max {
        out.push('…');
    }
    out
}

#[async_trait]
impl Tool for SubagentReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "subagent.read",
            "读回本次运行派出去的某个子代理的会话：目标、每一步的思考/工具/观察、最终答复。id 传 subagent 返回的 child_run_id 或 session_id 都行；step 只看某一步。只能读自己派出去的 child。",
            json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "child_run_id 或 session_id"},
                    "step": {"type": "integer", "minimum": 1, "description": "可选：只看第几步（从 1 开始）"},
                    "max_chars": {"type": "integer", "minimum": 200, "maximum": 20000, "description": "可选：每条 observation 最多返回多少字符，默认 1200"}
                },
                "required": ["id"]
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        if context.run_id.trim().is_empty() {
            return Err(ToolError::Failed(
                "当前运行没有 run_id，无法查子代理".into(),
            ));
        }
        let wanted = arguments
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| ToolError::InvalidArguments("subagent.read 需要 id".into()))?
            .to_string();
        let step = arguments
            .get("step")
            .and_then(Value::as_u64)
            .filter(|step| *step >= 1)
            .map(|step| step as usize);
        let max_chars = arguments
            .get("max_chars")
            .and_then(Value::as_u64)
            .unwrap_or(SUBAGENT_READ_CLIP as u64)
            .clamp(200, 20_000) as usize;

        let store = self.store.clone();
        let parent_id = context.run_id.clone();
        let id = wanted.clone();
        let resolved = tokio::task::spawn_blocking(move || {
            // 先看父 run 的目录：只允许读自己派出去的 child，顺带把
            // session_id 换成真正落盘的 run id。
            let catalog = store
                .journal_for(&parent_id)
                .and_then(|journal| journal.subagent_catalog());
            let (child_id, name, session_id) = match catalog {
                Ok(catalog) => catalog
                    .into_iter()
                    .find(|entry| {
                        entry.child_run_id == id
                            || (!entry.session_id.is_empty() && entry.session_id == id)
                    })
                    .map(|entry| (entry.child_run_id, Some(entry.name), entry.session_id)),
                Err(err) => return Err(err),
            }
            .ok_or_else(|| RunStoreError::InvalidId(id.clone()))?;
            let run = store.get(&child_id)?;
            Ok::<_, RunStoreError>((child_id, name, session_id, run))
        })
        .await
        .map_err(|err| ToolError::Failed(format!("读取子代理会话任务失败: {err}")))?;

        let (child_id, name, catalog_session, run) = match resolved {
            Ok(value) => value,
            Err(RunStoreError::InvalidId(id)) => {
                return Err(ToolError::Failed(format!(
                    "subagent.read 只能读本次运行（{}）派出去的 child，{id} 不在目录里",
                    context.run_id
                )));
            }
            Err(err) => return Err(ToolError::Failed(err.to_string())),
        };
        let Some(run) = run else {
            return Err(ToolError::NotFound(format!(
                "child {child_id} 没有落盘的轨迹（跨进程子代理只在结果里留答复）"
            )));
        };
        let session_id = if run.session_id.is_empty() {
            catalog_session
        } else {
            run.session_id.clone()
        };

        let steps: Vec<Value> = run
            .steps
            .iter()
            .filter(|item| step.is_none_or(|step| item.index + 1 == step))
            .map(|item| {
                let action = serde_json::to_value(&item.action).unwrap_or(Value::Null);
                json!({
                    "step": item.index + 1,
                    "thought": item.thought.as_deref().map(|text| clip(text, max_chars)),
                    "action": action,
                    "observation": item
                        .observation
                        .as_ref()
                        .map(|value| clip(&value.to_string(), max_chars)),
                    "error": item.error,
                    "duration_ms": item.duration_ms,
                })
            })
            .collect();
        if steps.is_empty()
            && let Some(step) = step
        {
            return Err(ToolError::Failed(format!(
                "第 {step} 步不存在：这个 child 共 {} 步",
                run.steps.len()
            )));
        }

        Ok(json!({
            "child_run_id": child_id,
            "session_id": if session_id.is_empty() { child_id.clone() } else { session_id },
            "name": name,
            "goal": run.goal,
            "status": run.status,
            "steps": steps,
            "answer": run.answer,
            "tool_calls": run.tool_calls,
            "usage": run.usage,
            "truncated_at": max_chars,
        }))
    }
}

pub(super) struct ChatSearchTool {
    pub(super) store: Store,
}

#[async_trait]
impl Tool for ChatSearchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "chat.search",
            "在当前数据目录里搜索单聊/群聊正文；query 为空时返回最近会话。",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "要搜索的正文关键词，可留空"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 20}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let query = arguments
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(8)
            .clamp(1, 20) as usize;
        let hits = if query.is_empty() {
            self.store.recent_chats(limit)
        } else {
            self.store.search_chats(&query, limit)
        }
        .map_err(|err| ToolError::Failed(err.to_string()))?;
        Ok(json!({"query": query, "count": hits.len(), "hits": hits}))
    }
}

pub(super) struct MemorySearchTool {
    pub(super) store: Store,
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

pub(super) struct MemoryWriteTool {
    pub(super) store: Store,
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

pub(super) fn memory_kind_from_str(value: &str) -> MemoryKind {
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
pub(super) struct ObservationReadTool {
    pub(super) store: FileAgentRunStore,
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

pub(super) struct ContextSearchTool {
    pub(super) store: FileAgentRunStore,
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

pub(super) struct ContextRestoreTool {
    pub(super) store: FileAgentRunStore,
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

pub(super) struct DiceRollTool;
#[async_trait]
impl Tool for DiceRollTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "dice.roll",
            "掷骰子。支持多颗、多面，返回每颗点数和总和。",
            json!({
                "type": "object",
                "properties": {
                    "sides": {"type": "integer", "minimum": 2, "maximum": 1000},
                    "count": {"type": "integer", "minimum": 1, "maximum": 20}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let sides = arguments
            .get("sides")
            .and_then(Value::as_u64)
            .unwrap_or(20)
            .clamp(2, 1000);
        let count = arguments
            .get("count")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .clamp(1, 20) as usize;
        let mut seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        let mut rolls = Vec::with_capacity(count);
        for _ in 0..count {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            rolls.push(seed % sides + 1);
        }
        let total: u64 = rolls.iter().sum();
        Ok(json!({
            "notation": format!("{count}d{sides}"),
            "rolls": rolls,
            "total": total
        }))
    }
}
pub(super) fn context_character_chat(context: &ToolContext) -> Result<(String, String), ToolError> {
    let character = context
        .actor_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ToolError::InvalidArguments("当前运行没有角色上下文，请从具体角色会话里发起".into())
        })?;
    let chat = context
        .chat_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ToolError::InvalidArguments("当前运行没有会话上下文，请从具体会话里发起".into())
        })?;
    Ok((character.to_string(), chat.to_string()))
}

pub(super) fn optional_text_arg(arguments: &Value, key: &str) -> Option<String> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub(super) fn text_list_arg(
    arguments: &Value,
    key: &str,
) -> Result<Option<Vec<String>>, ToolError> {
    let Some(value) = arguments.get(key) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(Some(Vec::new()));
    }
    let Some(items) = value.as_array() else {
        return Err(ToolError::InvalidArguments(format!(
            "{key} 必须是字符串数组"
        )));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(text) = item.as_str() else {
            return Err(ToolError::InvalidArguments(format!(
                "{key} 必须是字符串数组"
            )));
        };
        let text = text.trim();
        if !text.is_empty() {
            out.push(text.to_string());
        }
    }
    Ok(Some(out))
}

/// 读取世界书条目。世界名由调用方指定，缺省使用当前世界；只读。
pub(super) struct WorldBookReadTool {
    pub(super) store: Store,
    pub(super) default_world: String,
}

#[async_trait]
impl Tool for WorldBookReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "worldbook.read",
            "读取当前世界或指定世界的世界书条目，可按关键词过滤；只读，不会修改世界书。",
            json!({
                "type": "object",
                "properties": {
                    "world": {"type": "string", "description": "世界名；省略时读取当前世界"},
                    "query": {"type": "string", "description": "在关键词、备注和正文里过滤"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 30},
                    "include_disabled": {"type": "boolean", "description": "是否包含已禁用条目，默认 false"}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let world =
            optional_text_arg(&arguments, "world").unwrap_or_else(|| self.default_world.clone());
        if !self.store.world_exists(&world) {
            return Err(ToolError::Failed(format!("世界书 {world} 不存在")));
        }
        let query = optional_text_arg(&arguments, "query").map(|value| value.to_lowercase());
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(12)
            .clamp(1, 30) as usize;
        let include_disabled = arguments
            .get("include_disabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let book = self
            .store
            .load_world(&world)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let total = book.entries.len();
        let mut entries: Vec<_> = book
            .entries
            .into_iter()
            .filter(|(_, entry)| include_disabled || !entry.disable)
            .filter(|(_, entry)| {
                let Some(query) = query.as_deref() else {
                    return true;
                };
                entry.key.join(" ").to_lowercase().contains(query)
                    || entry.keysecondary.join(" ").to_lowercase().contains(query)
                    || entry.comment.to_lowercase().contains(query)
                    || entry.content.to_lowercase().contains(query)
            })
            .collect();
        let matched = entries.len();
        entries.sort_by(|left, right| {
            left.1
                .order
                .cmp(&right.1.order)
                .then_with(|| left.0.cmp(&right.0))
        });
        entries.truncate(limit);
        let entries: Vec<Value> = entries
            .into_iter()
            .map(|(id, entry)| json!({"id": id, "entry": entry}))
            .collect();
        Ok(json!({
            "world": world,
            "total": total,
            "matched": matched,
            "count": entries.len(),
            "entries": entries
        }))
    }
}

/// 读取角色卡。角色 id 缺省取当前运行的角色；只读。
pub(super) struct CharacterReadTool {
    pub(super) store: Store,
}

#[async_trait]
impl Tool for CharacterReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "character.read",
            "读取角色的完整角色卡（人设、开场白、示例对话、系统提示等）；只读。",
            json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "角色 id；省略时读取当前角色"}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let id = optional_text_arg(&arguments, "id")
            .or_else(|| context.actor_id.clone())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                ToolError::InvalidArguments("缺少角色 id，且当前运行没有角色上下文".into())
            })?;
        let card = self
            .store
            .load_character(&id)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        Ok(json!({"id": id, "character": card}))
    }
}

/// 读取当前会话的场景快照。场景是聊天 header 的一部分，不占聊天正文。
pub(super) struct SceneReadTool {
    pub(super) store: Store,
}

#[async_trait]
impl Tool for SceneReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "scene.read",
            "读取当前会话的场景状态（故事日、时段、地点、在场角色、近期事件、备注、已排期的世界节拍）；只读。",
            json!({"type": "object", "properties": {}}),
            ToolPermission::Read,
        )
    }

    async fn call(&self, _arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let (character, chat_id) = context_character_chat(context)?;
        let chat = self
            .store
            .load_chat(&character, &chat_id)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let mut scene = chat.scene_state().unwrap_or_default();
        scene.day = None;
        scene.time_of_day.clear();
        scene.weather.clear();
        scene.location_weather.clear();
        scene.clock_minutes = 0;
        Ok(json!({
            "character": character,
            "chat": chat_id,
            "exists": self.store.chat_exists(&character, &chat_id),
            "scene": scene,
            "rendered": scene.render(),
            "empty": scene.is_empty()
        }))
    }
}

/// 更新当前会话的场景快照。只做局部覆盖，未提供的字段保持原值。
pub(super) struct SceneUpdateTool {
    pub(super) store: Store,
}

#[async_trait]
impl Tool for SceneUpdateTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "scene.update",
            "更新当前会话的场景状态。未提供的字段保持原值；字符串传空串清除，数组传 [] 清除。场景只记地点、在场、近期事件和备注，不记时间与天气。写操作需要 allow_write。",
            json!({
                "type": "object",
                "properties": {
                    "location": {"type": "string", "description": "当前地点"},
                    "present": {"type": "array", "items": {"type": "string"}, "description": "在场角色 id；传 [] 清空"},
                    "recent_events": {"type": "array", "items": {"type": "string"}, "description": "近期事件；传 [] 清空"},
                    "append_event": {"type": "string", "description": "追加一条近期事件，保留最近 20 条"},
                    "notes": {"type": "string", "description": "场景备注"},
                    "reset": {"type": "boolean", "description": "先清空整个场景，再应用本次字段"}
                }
            }),
            ToolPermission::Write,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let (character, chat_id) = context_character_chat(context)?;
        if !self.store.chat_exists(&character, &chat_id) {
            return Err(ToolError::Failed(format!(
                "会话 {character}/{chat_id} 不存在，不能更新场景"
            )));
        }
        let mut chat = self
            .store
            .load_chat(&character, &chat_id)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let mut scene = if arguments
            .get("reset")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            SceneState::default()
        } else {
            chat.scene_state().unwrap_or_default()
        };
        scene.day = None;
        scene.time_of_day.clear();
        scene.weather.clear();
        scene.location_weather.clear();
        scene.clock_minutes = 0;
        if arguments.get("location").is_some() {
            scene.location = optional_text_arg(&arguments, "location").unwrap_or_default();
        }
        if let Some(present) = text_list_arg(&arguments, "present")? {
            scene.present = present;
        }
        if let Some(events) = text_list_arg(&arguments, "recent_events")? {
            scene.recent_events = events;
        }
        if let Some(event) = optional_text_arg(&arguments, "append_event") {
            scene.recent_events.push(event);
            let keep_from = scene.recent_events.len().saturating_sub(20);
            scene.recent_events.drain(..keep_from);
        }
        if arguments.get("notes").is_some() {
            scene.notes = optional_text_arg(&arguments, "notes").unwrap_or_default();
        }
        scene.updated_at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_millis() as u64)
            .unwrap_or_default();
        chat.set_scene_state(&scene);
        let scene = chat.scene_state().unwrap_or(scene);
        self.store
            .save_chat(&character, &chat_id, &chat)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        Ok(json!({
            "updated": true,
            "character": character,
            "chat": chat_id,
            "scene": scene,
            "rendered": scene.render(),
            "empty": scene.is_empty()
        }))
    }
}

/// 生成摘要候选，不写回聊天。需要落库时交给 memory.write。
pub(super) struct SummaryCreateTool {
    pub(super) state: Arc<ApiState>,
}

#[async_trait]
impl Tool for SummaryCreateTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "summary.create",
            "把当前会话较早的消息压缩成一段长期摘要候选；只返回候选文本，不写回聊天。需要保存时再用 memory.write。",
            json!({
                "type": "object",
                "properties": {
                    "keep_recent": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 50,
                        "description": "保留最近多少条消息不进摘要，默认 6"
                    }
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let (character, chat_id) = context_character_chat(context)?;
        let keep_recent = arguments
            .get("keep_recent")
            .and_then(Value::as_u64)
            .unwrap_or(6)
            .clamp(1, 50) as usize;
        let summary = self
            .state
            .engine
            .summarize_memory(&character, &chat_id, keep_recent)
            .await
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        if let Some(usage) = summary.usage {
            crate::record_generation_usage_tokens_for(
                &self.state.engine,
                &self.state.engine.config.model,
                "memory_summary",
                &character,
                &chat_id,
                usage.prompt_tokens,
                usage.completion_tokens,
                usage.cached_tokens,
            )
            .await;
        }
        Ok(json!({
            "character": character,
            "chat": chat_id,
            "summary": summary.summary,
            "covered_messages": summary.covered_messages,
            "total_messages": summary.total_messages,
            "keep_recent": summary.keep_recent,
            "saved": false,
            "note": "摘要只是候选，未写回聊天；需要保存时调用 memory.write"
        }))
    }
}
pub(super) struct BrowserTool {
    pub(super) state: Arc<ApiState>,
    pub(super) workspace: Workspace,
    pub(super) action: &'static str,
}

#[async_trait]
impl Tool for BrowserTool {
    fn spec(&self) -> ToolSpec {
        let (description, schema, permission, capabilities) = match self.action {
            "open" => (
                "在受控的无头 Chrome 中打开网页，返回标题、正文摘要和可交互元素；用户可在 /browser 页面看到同一会话，后续可用 browser.click / browser.type / browser.scroll 继续操作。",
                json!({
                    "type": "object",
                    "properties": {"url": {"type": "string", "description": "要打开的 http/https 地址"}},
                    "required": ["url"]
                }),
                ToolPermission::Read,
                vec![ToolCapability::Network, ToolCapability::Process],
            ),
            "snapshot" => (
                "读取当前无头 Chrome 页面：标题、地址、正文摘要和带 CSS selector 的按钮/链接/输入框。",
                json!({"type": "object", "properties": {}}),
                ToolPermission::Read,
                vec![ToolCapability::Network, ToolCapability::Process],
            ),
            "click" => (
                "点击当前页面中匹配 CSS selector 的元素，返回点击后的地址。",
                json!({
                    "type": "object",
                    "properties": {"selector": {"type": "string", "description": "CSS selector"}},
                    "required": ["selector"]
                }),
                ToolPermission::Write,
                vec![ToolCapability::Network, ToolCapability::Process],
            ),
            "type" => (
                "聚焦 CSS selector 对应的输入框并填入文本；submit=true 时提交所在表单。",
                json!({
                    "type": "object",
                    "properties": {
                        "selector": {"type": "string", "description": "CSS selector"},
                        "text": {"type": "string", "description": "要填入的文本"},
                        "submit": {"type": "boolean", "description": "是否提交表单，默认 false"}
                    },
                    "required": ["selector", "text"]
                }),
                ToolPermission::Write,
                vec![ToolCapability::Network, ToolCapability::Process],
            ),
            "scroll" => (
                "纵向滚动当前页面一屏；dy 为正向下、为负向上，省略时默认向下 600 像素。",
                json!({
                    "type": "object",
                    "properties": {
                        "dy": {"type": "number", "description": "滚动像素，正数向下，负数向上，默认 600"},
                        "x": {"type": "number", "description": "可选，滚轮位置 CSS 像素 X；省略时页面中心"},
                        "y": {"type": "number", "description": "可选，滚轮位置 CSS 像素 Y；省略时页面中心"}
                    }
                }),
                ToolPermission::Read,
                vec![ToolCapability::Network, ToolCapability::Process],
            ),
            "screenshot" => (
                "截取当前页面可视区域，保存到 Agent 工作区；path 省略时自动写入 browser/ 目录。",
                json!({
                    "type": "object",
                    "properties": {"path": {"type": "string", "description": "可选，相对 Agent 工作区的 png 路径"}}
                }),
                ToolPermission::Write,
                vec![
                    ToolCapability::Network,
                    ToolCapability::Process,
                    ToolCapability::Filesystem,
                ],
            ),
            _ => (
                "关闭当前无头 Chrome 浏览器。",
                json!({"type": "object", "properties": {}}),
                ToolPermission::Write,
                vec![ToolCapability::Process],
            ),
        };
        ToolSpec::new(
            format!("browser.{}", self.action),
            description,
            schema,
            permission,
        )
        .with_capabilities(capabilities)
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        crate::system::require_extension(&self.state, "browser")
            .map_err(|err| ToolError::Failed(err.message().to_string()))?;
        let service = self
            .state
            .services
            .browser
            .as_ref()
            .ok_or_else(|| ToolError::Failed("未配置浏览器自动化".into()))?;
        if self.action != "open" && self.action != "close" {
            guard_browser_current_page(&self.state, service.as_ref(), false).await?;
        }
        let mut request = dimworld_services::BrowserRequest {
            action: self.action.to_string(),
            ..Default::default()
        };
        match self.action {
            "open" => {
                let url = optional_text_arg(&arguments, "url")
                    .ok_or_else(|| ToolError::InvalidArguments("url 不能为空".into()))?;
                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    return Err(ToolError::InvalidArguments(
                        "browser.open 只接受 http/https 地址".into(),
                    ));
                }
                // 与 web.fetch 共用同一套公网地址校验。这里不继承页面内置
                // 浏览器的本地调试开关：Agent 看到的网页内容不可信，不能
                // 让它借浏览器读取回环、私网或带凭据的地址。
                let parsed = url::Url::parse(&url)
                    .map_err(|error| ToolError::InvalidArguments(format!("无效地址：{error}")))?;
                crate::agent_general::ensure_public_url(&parsed).await?;
                request.url = Some(url);
            }
            "click" | "type" => {
                request.selector = Some(
                    optional_text_arg(&arguments, "selector")
                        .ok_or_else(|| ToolError::InvalidArguments("selector 不能为空".into()))?,
                );
                if self.action == "type" {
                    request.text = Some(
                        optional_text_arg(&arguments, "text")
                            .ok_or_else(|| ToolError::InvalidArguments("text 不能为空".into()))?,
                    );
                    request.submit = arguments
                        .get("submit")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                }
            }
            "scroll" => {
                request.dy = Some(
                    arguments
                        .get("dy")
                        .and_then(Value::as_f64)
                        .filter(|value| value.is_finite() && *value != 0.0)
                        .unwrap_or(600.0),
                );
                if let (Some(x), Some(y)) = (
                    arguments
                        .get("x")
                        .and_then(Value::as_f64)
                        .filter(|value| value.is_finite()),
                    arguments
                        .get("y")
                        .and_then(Value::as_f64)
                        .filter(|value| value.is_finite()),
                ) {
                    request.x = Some(x);
                    request.y = Some(y);
                }
            }
            "screenshot" => {
                let path = if let Some(raw) = optional_text_arg(&arguments, "path") {
                    let path = self.workspace.resolve(&raw, true)?;
                    if path.extension().and_then(|value| value.to_str()) != Some("png") {
                        return Err(ToolError::InvalidArguments(
                            "screenshot 路径必须以 .png 结尾".into(),
                        ));
                    }
                    path
                } else {
                    let dir = self.workspace.root.join("browser");
                    std::fs::create_dir_all(&dir)
                        .map_err(|err| ToolError::Failed(format!("创建截图目录失败: {err}")))?;
                    dir.join(format!("{}.png", uuid::Uuid::new_v4()))
                };
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|err| ToolError::Failed(format!("创建截图目录失败: {err}")))?;
                }
                request.path = Some(path);
            }
            _ => {}
        }
        let result = service
            .run(request)
            .await
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let mut value = result.value;
        guard_browser_result(&self.state, service.as_ref(), &value, false).await?;
        if self.action == "screenshot" {
            let display = value
                .get("path")
                .and_then(Value::as_str)
                .map(|path| self.workspace.display(std::path::Path::new(path)));
            if let (Some(display), Some(object)) = (display, value.as_object_mut()) {
                object.insert("path".into(), Value::String(display));
            }
        }
        Ok(value)
    }
}

pub(super) fn workspace_file(
    workspace: &Workspace,
    raw: &str,
) -> Result<std::path::PathBuf, ToolError> {
    let path = workspace.resolve(raw, false)?;
    let metadata = std::fs::metadata(&path)
        .map_err(|err| ToolError::Failed(format!("读取文件信息失败: {err}")))?;
    if !metadata.is_file() {
        return Err(ToolError::InvalidArguments("path 必须是文件".into()));
    }
    Ok(path)
}
pub(super) fn build_registry(state: &Arc<ApiState>) -> Result<ToolRegistry, ApiError> {
    let mut registry = ToolRegistry::new();
    let mcp_tools = state
        .mcp_tools
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for tool in state.agent_tools.iter().chain(mcp_tools.iter()) {
        registry
            .register(Arc::clone(tool))
            .map_err(agent_config_error)?;
    }
    drop(mcp_tools);
    let store = state.engine.store.clone();
    let media_workspace = Workspace::new(state.agent_workspace.clone())
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err))?;
    let mut builtins: Vec<Arc<dyn Tool>> = vec![
        Arc::new(ObservationReadTool {
            store: agent_run_store(state),
        }),
        Arc::new(SubagentReadTool {
            store: agent_run_store(state),
        }),
        Arc::new(ContextSearchTool {
            store: agent_run_store(state),
        }),
        Arc::new(ContextRestoreTool {
            store: agent_run_store(state),
        }),
        Arc::new(ChatSearchTool {
            store: store.clone(),
        }),
        Arc::new(MemorySearchTool {
            store: store.clone(),
        }),
        Arc::new(MemoryWriteTool {
            store: store.clone(),
        }),
        Arc::new(WorldBookReadTool {
            store: store.clone(),
            default_world: state.engine.config.world_name.clone(),
        }),
        Arc::new(CharacterReadTool {
            store: store.clone(),
        }),
        Arc::new(SceneReadTool {
            store: store.clone(),
        }),
        Arc::new(SceneUpdateTool {
            store: store.clone(),
        }),
        Arc::new(SummaryCreateTool {
            state: Arc::clone(state),
        }),
        Arc::new(DiceRollTool),
    ];
    builtins.extend(crate::agent_creator::creator_tools(
        store.clone(),
        state.engine.config.world_name.clone(),
    ));
    builtins.extend(
        crate::agent_general::general_tools(&state.agent_workspace)
            .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err))?,
    );
    builtins.extend(
        crate::agent_coding::coding_tools(&state.agent_workspace)
            .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err))?,
    );
    // 媒体工具只在服务端真的配置了端口时出现，避免目录里挂一堆必然 503 的空工具。
    if state.services.image.is_some() && state.extensions.is_enabled("image") {
        builtins.push(Arc::new(ImageGenerateTool {
            state: Arc::clone(state),
        }));
    }
    if state.services.tts.is_some() && state.extensions.is_enabled("tts") {
        builtins.push(Arc::new(TtsSpeakTool {
            state: Arc::clone(state),
        }));
    }
    if state.extensions.is_enabled("translate") {
        builtins.push(Arc::new(TranslateTool {
            state: Arc::clone(state),
        }));
    }
    if state.services.image.is_some() && state.extensions.is_enabled("image") {
        builtins.push(Arc::new(ImageEditTool {
            state: Arc::clone(state),
            workspace: media_workspace.clone(),
        }));
    }
    if state.services.transcription.is_some() && state.extensions.is_enabled("asr") {
        builtins.push(Arc::new(AsrTranscribeTool {
            state: Arc::clone(state),
            workspace: media_workspace.clone(),
        }));
    }
    if state.services.ocr.is_some() && state.extensions.is_enabled("ocr") {
        builtins.push(Arc::new(OcrExtractTool {
            state: Arc::clone(state),
            workspace: media_workspace.clone(),
        }));
    }
    if state.services.browser.is_some() && state.extensions.is_enabled("browser") {
        for action in [
            "open",
            "snapshot",
            "click",
            "type",
            "scroll",
            "screenshot",
            "close",
        ] {
            builtins.push(Arc::new(BrowserTool {
                state: Arc::clone(state),
                workspace: media_workspace.clone(),
                action,
            }));
        }
    }
    for tool in builtins {
        let name = tool.spec().name;
        if registry.contains(&name) {
            continue;
        }
        registry.register(tool).map_err(agent_config_error)?;
    }
    Ok(registry)
}
