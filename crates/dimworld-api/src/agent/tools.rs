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

#[path = "tools_story.rs"]
mod tools_story;
pub(crate) use tools_story::*;
#[path = "tools_context.rs"]
mod tools_context;
pub(crate) use tools_context::*;
#[path = "tools_misc.rs"]
mod tools_misc;
pub(crate) use tools_misc::*;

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
