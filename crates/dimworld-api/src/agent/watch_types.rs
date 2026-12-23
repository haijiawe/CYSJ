//! 项目值守任务的类型、状态与错误。

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WatchMode {
    #[default]
    Read,
    Write,
}

impl WatchMode {
    pub(crate) fn is_write(self) -> bool {
        self == Self::Write
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl WatchStatus {
    pub(crate) fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }
}

pub(crate) struct WatchFinish {
    pub(crate) status: WatchStatus,
    pub(crate) answer: Option<String>,
    pub(crate) error: Option<String>,
    pub(crate) steps: usize,
    pub(crate) tool_calls: usize,
    pub(crate) prompt_tokens: u64,
    pub(crate) completion_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchTask {
    pub id: String,
    pub goal: String,
    /// 用户求助时一并带上来的界面现场；只用于这一次任务，不进入角色记忆。
    #[serde(default)]
    pub context: Option<String>,
    #[serde(default)]
    pub mode: WatchMode,
    pub status: WatchStatus,
    #[serde(default)]
    pub created_at_ms: u64,
    #[serde(default)]
    pub started_at_ms: u64,
    #[serde(default)]
    pub finished_at_ms: u64,
    #[serde(default)]
    pub run_id: Option<String>,
    #[serde(default)]
    pub answer: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub steps: usize,
    #[serde(default)]
    pub tool_calls: usize,
    #[serde(default)]
    pub prompt_tokens: u64,
    #[serde(default)]
    pub completion_tokens: u64,
    #[serde(default)]
    pub attempts: u32,
}

impl WatchTask {
    pub(crate) fn summary(&self) -> WatchTaskSummary {
        WatchTaskSummary {
            id: self.id.clone(),
            goal: self.goal.chars().take(240).collect(),
            goal_chars: self.goal.chars().count(),
            mode: self.mode,
            status: self.status,
            created_at_ms: self.created_at_ms,
            started_at_ms: self.started_at_ms,
            finished_at_ms: self.finished_at_ms,
            run_id: self.run_id.clone(),
            error: self.error.clone(),
            steps: self.steps,
            tool_calls: self.tool_calls,
            answer_chars: self
                .answer
                .as_deref()
                .map(|value| value.chars().count())
                .unwrap_or(0),
            attempts: self.attempts,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct WatchTaskSummary {
    pub id: String,
    pub goal: String,
    pub goal_chars: usize,
    pub mode: WatchMode,
    pub status: WatchStatus,
    pub created_at_ms: u64,
    pub started_at_ms: u64,
    pub finished_at_ms: u64,
    pub run_id: Option<String>,
    pub error: Option<String>,
    pub steps: usize,
    pub tool_calls: usize,
    pub answer_chars: usize,
    pub attempts: u32,
}

#[derive(Debug)]
pub enum WatchError {
    Invalid(String),
    NotFound,
    Busy(String),
    Io(String),
}

impl From<std::io::Error> for WatchError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value.to_string())
    }
}

impl std::fmt::Display for WatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(message) | Self::Busy(message) | Self::Io(message) => {
                f.write_str(message)
            }
            Self::NotFound => f.write_str("任务不存在"),
        }
    }
}
