//! `context` 段：从 `mod.rs` 切出来的独立模块。

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use dimworld_agent::context::MAX_SUMMARY_BYTES;
use dimworld_agent::{
    AgentRun, AgentRuntime, CompactionConfig, CompactionRequest, ContextCompactor,
    DEFAULT_CONTEXT_BUDGET_TOKENS, RunStoreError,
};
use dimworld_llm::{ChatDelta, ChatRequest, InMessage};
use serde::{Deserialize, Serialize};

use crate::{ApiError, ApiState};

use super::*;

#[derive(Debug, Deserialize)]
pub struct CompressContextRequest {
    /// 闭区间起点（含），对应运行日志里的 `seq`。
    pub from_seq: u64,
    /// 闭区间终点（含），且不能超过日志当前末尾。
    pub to_seq: u64,
    pub summary: String,
    #[serde(default)]
    pub messages: usize,
}

#[derive(Debug, Deserialize)]
pub struct ContextSearchQuery {
    #[serde(default)]
    pub q: String,
}

#[derive(Debug, Serialize)]
pub struct ContextRestore {
    block: dimworld_agent::context::Block,
    runs: Vec<AgentRun>,
    steers: Vec<String>,
}

/// 列出这条运行已经登记的压缩块。摘要可以进模型，块 id 用来取回原文。
pub async fn list_context(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Vec<dimworld_agent::context::Block>>, ApiError> {
    let store = agent_run_store(&state);
    let blocks = tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&id)?;
        journal
            .context_ledger()
            .map(|ledger| ledger.blocks().to_vec())
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取上下文块失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    Ok(Json(blocks))
}
/// 把一段已经闭合的日志区间压成可寻址块。`to_seq` 不能超过当前日志末尾。
pub async fn compress_context(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<CompressContextRequest>,
) -> Result<Json<dimworld_agent::context::Block>, ApiError> {
    if body.summary.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "摘要不能为空"));
    }
    if body.summary.len() > MAX_SUMMARY_BYTES {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            format!("摘要超过 {MAX_SUMMARY_BYTES} 字节"),
        ));
    }
    let store = agent_run_store(&state);
    let from = body.from_seq;
    let to = body.to_seq;
    let summary = body.summary;
    let messages = body.messages;
    let block = tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&id)?;
        journal.append_context(&id, from, to, &summary, messages)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入上下文块失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    Ok(Json(block))
}

pub async fn search_context(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Query(query): Query<ContextSearchQuery>,
) -> Result<Json<Vec<dimworld_agent::context::Hit>>, ApiError> {
    let store = agent_run_store(&state);
    let hits = tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&id)?;
        journal
            .context_ledger()
            .map(|ledger| ledger.search(&query.q))
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("检索上下文块失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    Ok(Json(hits))
}

/// 按块 id 取回原文。返回块覆盖范围内的 checkpoint 和插话，而不是让模型
/// 相信一段被压缩过的摘要；原文仍在 journal 里。
pub async fn get_context_block(
    State(state): State<Arc<ApiState>>,
    Path((id, block_id)): Path<(String, String)>,
) -> Result<Json<ContextRestore>, ApiError> {
    let store = agent_run_store(&state);
    let restored = tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&id)?;
        let block = journal.context_block(&block_id)?;
        let Some(block) = block else {
            return Ok::<Option<ContextRestore>, RunStoreError>(None);
        };
        let events = journal.read_events()?;
        let runs = events
            .iter()
            .filter(|event| block.covers(event.seq))
            .filter_map(|event| event.run.clone())
            .collect();
        let steers = events
            .iter()
            .filter(|event| block.covers(event.seq))
            .filter_map(|event| event.text.clone())
            .collect();
        Ok(Some(ContextRestore {
            block,
            runs,
            steers,
        }))
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("恢复上下文块失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    match restored {
        Some(restored) => Ok(Json(restored)),
        None => Err(ApiError::new(StatusCode::NOT_FOUND, "上下文块不存在")),
    }
}

/// 稳定上下文预算：默认 32k，可被角色设置或环境变量覆盖。
/// 刻意不默认 1M——大窗口只是把“什么时候该忘”推迟到更贵的一步。
pub(super) fn agent_context_budget(max_context: Option<usize>) -> usize {
    std::env::var("DIMWORLD_AGENT_CONTEXT_TOKENS")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|tokens| *tokens >= 2_048)
        .or(max_context)
        .unwrap_or(DEFAULT_CONTEXT_BUDGET_TOKENS)
}

/// 用同一条模型连接做记忆整理。摘要失败不吞掉：运行层会收到 Err 并写
/// `summary-error`，原文仍然在日志和轨迹里。
pub(super) struct LlmContextCompactor {
    model: Arc<dyn dimworld_llm::ModelPort>,
    model_name: String,
}

#[async_trait::async_trait]
impl ContextCompactor for LlmContextCompactor {
    async fn summarize(&self, request: &CompactionRequest) -> Result<String, String> {
        let mut transcript = String::new();
        if let Some(note) = request
            .prior_note
            .as_deref()
            .filter(|note| !note.trim().is_empty())
        {
            transcript.push_str("【之前已经整理过的笔记】\n");
            transcript.push_str(note.trim());
            transcript.push_str("\n\n");
        }
        for step in &request.steps {
            transcript.push_str(&format!("第 {} 步：", step.index + 1));
            if let Some(thought) = step
                .thought
                .as_deref()
                .filter(|text| !text.trim().is_empty())
            {
                transcript.push_str(&format!("（想法）{}\n", clip_text(thought, 300)));
            }
            match &step.action {
                dimworld_agent::AgentAction::Tool { name, arguments } => {
                    transcript.push_str(&format!(
                        "调用 {name} {}\n",
                        clip_text(&arguments.to_string(), 400)
                    ));
                }
                dimworld_agent::AgentAction::Finish { answer } => {
                    transcript.push_str(&format!("给出答复：{}\n", clip_text(answer, 400)));
                }
                dimworld_agent::AgentAction::Invalid { message } => {
                    transcript.push_str(&format!("无效决策：{}\n", clip_text(message, 200)));
                }
                dimworld_agent::AgentAction::Denied { name, reason } => {
                    transcript.push_str(&format!("被拒绝 {name}：{}\n", clip_text(reason, 200)));
                }
                dimworld_agent::AgentAction::ToolBatch { calls } => {
                    let names = calls
                        .iter()
                        .map(|call| call.name.as_str())
                        .collect::<Vec<_>>()
                        .join("、");
                    transcript.push_str(&format!("并行调用 {names}\n"));
                }
            }
            if let Some(observation) = step.observation.as_ref() {
                transcript.push_str(&format!(
                    "结果：{}\n",
                    clip_text(&observation.to_string(), 1_200)
                ));
            }
            if let Some(error) = step.error.as_deref() {
                transcript.push_str(&format!("错误：{}\n", clip_text(error, 300)));
            }
            transcript.push('\n');
        }
        if transcript.trim().is_empty() {
            return Err("没有可压缩的步骤".into());
        }
        let user = format!(
            "目标：\n{}\n\n需要整理的时间段：第 {} 步到第 {} 步\n\n{}\n请把这些步骤压成一段给后续对话使用的笔记。",
            request.goal.trim(),
            request.from_step + 1,
            request.to_step,
            transcript
        );
        let chat = ChatRequest {
            model: self.model_name.clone(),
            messages: vec![
                InMessage::new(
                    "system",
                    "你是长期记忆整理器。把给定时段压成 300–600 字的中文笔记，只保留后续还会用到的事实：\
                     人物与称呼、地点、承诺与约定、未解决的冲突、关键物件、数字与专有名词、已经失败的尝试。\
                     不要编造，不要评价文风，不要复述原句。用陈述句分条写，每条一行。",
                ),
                InMessage::new("user", user),
            ],
            max_tokens: Some(900),
            temperature: 0.2,
            ..ChatRequest::default()
        };
        let mut stream = self
            .model
            .stream_chat(chat)
            .await
            .map_err(|err| err.to_string())?;
        let mut content = String::new();
        while let Some(chunk) = stream.next().await {
            match chunk.map_err(|err| err.to_string())? {
                ChatDelta::Content(text) => content.push_str(&text),
                ChatDelta::Reasoning(_) | ChatDelta::ToolCall(_) | ChatDelta::Usage(_) => {}
            }
        }
        let content = content.trim();
        if content.is_empty() {
            return Err("摘要模型返回空内容".into());
        }
        Ok(content.to_string())
    }
}

/// 给 runtime 装上 P0 内核护栏：自动压缩 + 大输出落盘。
pub(super) fn with_kernel_guards(
    state: &ApiState,
    runtime: AgentRuntime,
    role_profile: &AgentRoleProfile,
) -> AgentRuntime {
    let budget = agent_context_budget(role_profile.max_context);
    let model_name = role_profile
        .model
        .clone()
        .unwrap_or_else(|| state.engine.config.model.clone());
    let compactor = Arc::new(LlmContextCompactor {
        model: Arc::clone(&state.engine.model),
        model_name,
    });
    runtime
        .with_compaction(CompactionConfig::new(budget), compactor)
        .with_spill_dir(state.engine.store.root().join("agent_spill"))
}
