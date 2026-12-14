//! 上下文压缩：把一段旧步骤换成一条有名字、可搜索、失败可见的笔记。
//!
//! 参考内核把“压缩”当成一条生命周期，而不是一次隐式截断：
//! `start → summary → end`，失败写 `summary-error`，历史仍然可以在日志里
//! 找到原文。这一层只定义协议与估算；真正的摘要由宿主注入
//! [`ContextCompactor`]，因为只有宿主知道该用哪个模型、花多少预算。

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::{AgentHistoryMessage, AgentStep};

pub const COMPACTION_START: &str = "start";
pub const COMPACTION_SUMMARY: &str = "summary";
pub const COMPACTION_END: &str = "end";
pub const COMPACTION_SUMMARY_ERROR: &str = "summary-error";
pub const COMPACTION_PHASES: &[&str] = &[
    COMPACTION_START,
    COMPACTION_SUMMARY,
    COMPACTION_END,
    COMPACTION_SUMMARY_ERROR,
];

/// 单条压缩笔记的字节上限。笔记要能整段进提示词，不能变成第二份历史。
pub const MAX_NOTE_BYTES: usize = 8 * 1024;

/// 稳定默认窗口。刻意不是 1M：大窗口只会把“什么时候该忘”推迟到更贵的一步。
pub const DEFAULT_CONTEXT_BUDGET_TOKENS: usize = 32_768;

/// 什么时候压、压到哪。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CompactionConfig {
    /// 模型窗口的保守估计，不是厂商宣称的上限。
    pub budget_tokens: usize,
    /// 超过窗口的这个比例就触发压缩。
    pub trigger_ratio: f32,
    /// 最近这么多步永远保留原文，避免刚发生的事被压掉。
    pub keep_recent_steps: usize,
}

impl CompactionConfig {
    pub fn new(budget_tokens: usize) -> Self {
        Self {
            budget_tokens: budget_tokens.max(2_048),
            trigger_ratio: 0.8,
            keep_recent_steps: 4,
        }
    }

    pub fn with_trigger_ratio(mut self, ratio: f32) -> Self {
        self.trigger_ratio = ratio.clamp(0.1, 0.95);
        self
    }

    pub fn with_keep_recent_steps(mut self, steps: usize) -> Self {
        self.keep_recent_steps = steps.clamp(1, 32);
        self
    }

    /// 触发压缩的 token 阈值。
    pub fn trigger_tokens(&self) -> usize {
        ((self.budget_tokens as f64) * (self.trigger_ratio as f64)) as usize
    }
}

impl Default for CompactionConfig {
    fn default() -> Self {
        Self::new(DEFAULT_CONTEXT_BUDGET_TOKENS)
    }
}

/// 一次压缩请求。`steps` 是要被替换掉的原文区间；`prior_note` 是上一次
/// 压缩留下的笔记，摘要器要把它和新区间合并，而不是丢掉更早的事。
#[derive(Debug, Clone)]
pub struct CompactionRequest {
    pub run_id: String,
    pub goal: String,
    pub prior_note: Option<String>,
    pub from_step: usize,
    pub to_step: usize,
    pub steps: Vec<AgentStep>,
    pub history: Vec<AgentHistoryMessage>,
}

/// 摘要器。真实实现走模型；测试注入脚本化实现。
#[async_trait]
pub trait ContextCompactor: Send + Sync {
    async fn summarize(&self, request: &CompactionRequest) -> Result<String, String>;
}

/// 一条压缩事件。`block_id` 由宿主在落盘后回填，运行层不生成日志 id。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompactionEvent {
    pub phase: String,
    pub from_step: usize,
    pub to_step: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
}

impl CompactionEvent {
    pub fn start(from_step: usize, to_step: usize) -> Self {
        Self {
            phase: COMPACTION_START.into(),
            from_step,
            to_step,
            summary: None,
            error: None,
            block_id: None,
        }
    }

    pub fn summary(from_step: usize, to_step: usize, summary: impl Into<String>) -> Self {
        Self {
            phase: COMPACTION_SUMMARY.into(),
            from_step,
            to_step,
            summary: Some(summary.into()),
            error: None,
            block_id: None,
        }
    }

    pub fn end(from_step: usize, to_step: usize, block_id: Option<String>) -> Self {
        Self {
            phase: COMPACTION_END.into(),
            from_step,
            to_step,
            summary: None,
            error: None,
            block_id,
        }
    }

    pub fn failed(from_step: usize, to_step: usize, error: impl Into<String>) -> Self {
        Self {
            phase: COMPACTION_SUMMARY_ERROR.into(),
            from_step,
            to_step,
            summary: None,
            error: Some(error.into()),
            block_id: None,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !COMPACTION_PHASES.contains(&self.phase.as_str()) {
            return Err(format!("未知压缩相位: {}", self.phase));
        }
        if self.to_step < self.from_step {
            return Err(format!(
                "压缩区间倒置: {}..{}",
                self.from_step, self.to_step
            ));
        }
        if self.phase == COMPACTION_SUMMARY {
            let summary = self.summary.as_deref().unwrap_or("").trim();
            if summary.is_empty() {
                return Err("压缩摘要不能为空".into());
            }
            if summary.len() > MAX_NOTE_BYTES {
                return Err(format!("压缩摘要超过 {MAX_NOTE_BYTES} 字节"));
            }
        }
        if self.phase == COMPACTION_SUMMARY_ERROR
            && self.error.as_deref().unwrap_or("").trim().is_empty()
        {
            return Err("压缩失败必须带原因".into());
        }
        Ok(())
    }
}

/// 中英混排的保守 token 估算：ASCII 约 4 字符/token，非 ASCII 约 1 字符/token。
/// 宁可高估，也不要等到供应商返回“超出窗口”才发现。
pub fn estimate_tokens(text: &str) -> usize {
    let mut ascii = 0usize;
    let mut wide = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii += 1;
        } else {
            wide += 1;
        }
    }
    ascii.div_ceil(4) + wide
}

/// 估算一次规划请求里“会被模型看见”的部分：历史 + 步骤。
pub fn estimate_context_tokens(
    history: &[AgentHistoryMessage],
    steps: &[AgentStep],
    note: Option<&str>,
) -> usize {
    let mut total = note.map(estimate_tokens).unwrap_or(0);
    for message in history {
        total += estimate_tokens(&message.content) + 4;
    }
    for step in steps {
        let action = serde_json::to_string(&step.action).unwrap_or_default();
        total += estimate_tokens(&action) + 4;
        if let Some(thought) = &step.thought {
            total += estimate_tokens(thought);
        }
        if let Some(observation) = &step.observation {
            total += estimate_tokens(&observation.to_string());
        }
        if let Some(error) = &step.error {
            total += estimate_tokens(error);
        }
    }
    total
}

/// 合并旧笔记和新摘要。超长时保留头尾，中间明确标出被折叠的位置，
/// 而不是悄悄把某个时间段删掉。
pub fn merge_notes(prior: Option<&str>, summary: &str) -> String {
    let summary = summary.trim();
    let merged = match prior.map(str::trim).filter(|note| !note.is_empty()) {
        Some(prior) => format!("{prior}\n\n{summary}"),
        None => summary.to_string(),
    };
    if merged.len() <= MAX_NOTE_BYTES {
        return merged;
    }
    let budget = MAX_NOTE_BYTES.saturating_sub(128);
    let half = budget / 2;
    let head_end = floor_char_boundary(&merged, half);
    let tail_start = ceil_char_boundary(&merged, merged.len().saturating_sub(half));
    format!(
        "{}\n…（中间笔记已折叠）…\n{}",
        &merged[..head_end],
        &merged[tail_start..]
    )
}

fn floor_char_boundary(text: &str, mut index: usize) -> usize {
    if index >= text.len() {
        return text.len();
    }
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn ceil_char_boundary(text: &str, mut index: usize) -> usize {
    if index >= text.len() {
        return text.len();
    }
    while index < text.len() && !text.is_char_boundary(index) {
        index += 1;
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AgentAction, AgentStep};
    use serde_json::json;

    fn step(index: usize, observation: &str) -> AgentStep {
        AgentStep {
            index,
            thought: None,
            action: AgentAction::Tool {
                name: "read".into(),
                arguments: json!({"path": "a.txt"}),
            },
            observation: Some(json!({"text": observation})),
            error: None,
            duration_ms: 1,
        }
    }

    #[test]
    fn estimates_wide_chars_higher_than_ascii() {
        assert!(estimate_tokens("中文四字") >= 4);
        assert!(estimate_tokens("abcdefgh") <= 4);
        let steps = vec![step(0, "很长的观察内容")];
        assert!(estimate_context_tokens(&[], &steps, None) > 0);
    }

    #[test]
    fn notes_merge_and_fold_in_the_middle() {
        let merged = merge_notes(Some("旧事：北门"), "新事：南门");
        assert!(merged.starts_with("旧事：北门"));
        assert!(merged.contains("新事：南门"));
        let huge = "字".repeat(MAX_NOTE_BYTES);
        let folded = merge_notes(Some(&huge), "尾巴");
        assert!(folded.len() <= MAX_NOTE_BYTES + 64);
        assert!(folded.contains("中间笔记已折叠"));
    }

    #[test]
    fn events_reject_unknown_phase_and_empty_summary() {
        assert!(CompactionEvent::start(0, 3).validate().is_ok());
        assert!(
            CompactionEvent::summary(0, 3, "做了三件事")
                .validate()
                .is_ok()
        );
        assert!(CompactionEvent::summary(0, 3, "  ").validate().is_err());
        assert!(CompactionEvent::failed(0, 3, "模型超时").validate().is_ok());
        let mut bad = CompactionEvent::end(0, 1, None);
        bad.phase = "done".into();
        assert!(bad.validate().is_err());
        assert!(CompactionEvent::failed(0, 1, "").validate().is_err());
    }
}
