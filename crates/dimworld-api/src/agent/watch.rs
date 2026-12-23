//! 项目值守：独立于角色 Agent 的项目任务队列。
//!
//! 这里刻意不把任务塞进角色会话，也不复用角色人格/世界书。一个任务只有
//! 目标、项目工作区、工具画像和一条可追溯的 Agent run。worker 串行
//! 领取任务，状态落盘；服务重启后，未完成的 running 任务会重新排队。
//!
//! 任务分两种模式：
//! - `read`：只读调查，`allow_write=false`，工具画像 `watch` 只暴露文件/代码/
//!   Git/联网读取工具。
//! - `write`：可写任务，`allow_write=true`，工具画像 `watch_write` 增加写文件、
//!   命令和测试；每个写/执行工具都由运行层挂起，等待用户逐次批准。
//!   用户拒绝后运行立即停止，避免模型反复请求同一动作。

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use dimworld_agent::AgentCancellation;

use crate::{ApiError, ApiState};

use super::{
    AgentToolProfile, PreparedAgentRun, RunAgentRequest, agent_run_store, drive_run, prepare_run,
    register_agent_cancellation, save_agent_run,
};

const TASK_FILE: &str = "watch-tasks.json";
const MAX_TASKS: usize = 50;
const MAX_GOAL_CHARS: usize = 8_000;
const MAX_CONTEXT_CHARS: usize = 4_000;
const MAX_PREVIEW_FILE_BYTES: u64 = 128 * 1024;
const MAX_PREVIEW_CHARS: usize = 14_000;
const MAX_STEPS_READ: usize = 12;
const MAX_TOOL_CALLS_READ: usize = 16;
const MAX_STEPS_WRITE: usize = 18;
const MAX_TOOL_CALLS_WRITE: usize = 24;

#[path = "watch_preview.rs"]
mod preview;
use preview::*;

#[path = "watch_handlers.rs"]
mod handlers;
pub(crate) use handlers::*;

#[path = "watch_worker.rs"]
mod worker;
pub use worker::*;

const WATCH_READ_SYSTEM: &str = "\
你是 CYSJ 的项目值守 Agent，不是角色扮演 Agent，也不属于任何角色。\
你只做项目调查，不写文件、不执行命令、不修改 Git、不碰角色卡/世界书/剧情记忆。\
工作区是用户指定的项目根目录；所有路径都必须先确认再引用。\
优先用 file.list / file.glob / file.grep / file.read / code.* / git.* 收集证据，再看是否需要 web.*。\
结论必须区分“已核对的事实”“推断”“未验证”。不要编造文件内容、行号、命令输出或测试结果。\
最终回答用中文，按“结论 / 证据 / 建议下一步 / 风险”四段写；证据要带相对路径和必要的行号。\
如果目标本身不清晰，先用只读工具确认项目结构，再把缺口写进结论，不要假装完成。";

const WATCH_WRITE_SYSTEM: &str = "\
你是 CYSJ 的项目值守 Agent，不是角色扮演 Agent，也不属于任何角色。\
你可以读写项目文件、运行命令和测试，但每一个写/执行工具都会请求用户逐次批准；未获批准时必须停下当前动作，不得绕过审批、伪造批准或把批准结果写进回答。\
工作区是用户指定的项目根目录；所有路径都必须先确认再引用，不要碰部署目录、数据目录、凭据或工作区外的文件。\
先读再改：修改前读取目标文件和相邻调用方，修改后用 git.diff / file.read 核对；不要顺手重构无关代码。\
运行命令和测试前先说明目的；测试失败要如实报告，不要把未运行说成通过。\
不要修改角色卡、世界书、剧情记忆或 Git 历史；不要提交 commit。\
最终回答用中文，按“做了什么 / 证据 / 验证结果 / 风险与下一步”四段写，证据带相对路径和必要行号。\
如果目标不清晰或缺少必要批准，把缺口写进结论，不要假装完成。";

fn watch_system(mode: WatchMode) -> &'static str {
    if mode.is_write() {
        WATCH_WRITE_SYSTEM
    } else {
        WATCH_READ_SYSTEM
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WatchMode {
    #[default]
    Read,
    Write,
}

impl WatchMode {
    fn is_write(self) -> bool {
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
    fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }
}

struct WatchFinish {
    status: WatchStatus,
    answer: Option<String>,
    error: Option<String>,
    steps: usize,
    tool_calls: usize,
    prompt_tokens: u64,
    completion_tokens: u64,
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
    fn summary(&self) -> WatchTaskSummary {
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

/// 任务清单与取消令牌都放在进程内；任务正文落盘到数据目录。
pub struct WatchService {
    root: PathBuf,
    lock: Mutex<()>,
    cancellations: Mutex<HashMap<String, AgentCancellation>>,
    notify: tokio::sync::Notify,
}

impl WatchService {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            lock: Mutex::new(()),
            cancellations: Mutex::new(HashMap::new()),
            notify: tokio::sync::Notify::new(),
        }
    }

    fn path(&self) -> PathBuf {
        self.root.join(TASK_FILE)
    }

    fn load_locked(&self) -> Result<Vec<WatchTask>, WatchError> {
        let path = self.path();
        let raw = match fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(WatchError::Io(format!("读取项目值守任务失败：{err}"))),
        };
        let mut tasks: Vec<WatchTask> = serde_json::from_str(&raw)
            .map_err(|err| WatchError::Io(format!("解析项目值守任务失败：{err}")))?;
        tasks.truncate(MAX_TASKS);
        Ok(tasks)
    }

    fn save_locked(&self, tasks: &[WatchTask]) -> Result<(), WatchError> {
        let path = self.path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let raw = serde_json::to_vec_pretty(tasks)
            .map_err(|err| WatchError::Io(format!("序列化项目值守任务失败：{err}")))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, raw)?;
        // Windows 的 rename 不覆盖现有文件；先删旧文件，再换新文件。
        if path.exists() {
            fs::remove_file(&path)?;
        }
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn list(&self) -> Result<Vec<WatchTaskSummary>, WatchError> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| WatchError::Io("项目值守任务锁已损坏".into()))?;
        let mut tasks = self.load_locked()?;
        tasks.sort_by_key(|task| std::cmp::Reverse(task.created_at_ms));
        Ok(tasks.iter().map(WatchTask::summary).collect())
    }

    pub fn get(&self, id: &str) -> Result<WatchTask, WatchError> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| WatchError::Io("项目值守任务锁已损坏".into()))?;
        self.load_locked()?
            .into_iter()
            .find(|task| task.id == id)
            .ok_or(WatchError::NotFound)
    }

    pub fn create(
        &self,
        goal: &str,
        mode: WatchMode,
        context: Option<&str>,
    ) -> Result<WatchTask, WatchError> {
        let goal = goal.trim();
        if goal.is_empty() {
            return Err(WatchError::Invalid("任务目标不能为空".into()));
        }
        if goal.chars().count() > MAX_GOAL_CHARS {
            return Err(WatchError::Invalid(format!(
                "任务目标最多 {MAX_GOAL_CHARS} 字"
            )));
        }
        let context = context.map(str::trim).filter(|value| !value.is_empty());
        if let Some(context) = context
            && context.chars().count() > MAX_CONTEXT_CHARS
        {
            return Err(WatchError::Invalid(format!(
                "界面现场最多 {MAX_CONTEXT_CHARS} 字"
            )));
        }
        let _guard = self
            .lock
            .lock()
            .map_err(|_| WatchError::Io("项目值守任务锁已损坏".into()))?;
        let mut tasks = self.load_locked()?;
        let active = tasks.iter().filter(|task| task.status.is_active()).count();
        if active >= MAX_TASKS {
            return Err(WatchError::Busy(format!(
                "项目值守最多排队 {MAX_TASKS} 个未完成任务"
            )));
        }
        let task = WatchTask {
            id: uuid::Uuid::new_v4().to_string(),
            goal: goal.to_string(),
            context: context.map(ToOwned::to_owned),
            mode,
            status: WatchStatus::Queued,
            created_at_ms: now_ms(),
            started_at_ms: 0,
            finished_at_ms: 0,
            run_id: None,
            answer: None,
            error: None,
            steps: 0,
            tool_calls: 0,
            prompt_tokens: 0,
            completion_tokens: 0,
            attempts: 0,
        };
        tasks.push(task.clone());
        tasks.sort_by_key(|task| std::cmp::Reverse(task.created_at_ms));
        tasks.truncate(MAX_TASKS);
        self.save_locked(&tasks)?;
        self.notify.notify_one();
        Ok(task)
    }

    pub fn cancel(&self, id: &str) -> Result<WatchTask, WatchError> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| WatchError::Io("项目值守任务锁已损坏".into()))?;
        let mut tasks = self.load_locked()?;
        let task = tasks
            .iter_mut()
            .find(|task| task.id == id)
            .ok_or(WatchError::NotFound)?;
        if matches!(
            task.status,
            WatchStatus::Completed | WatchStatus::Failed | WatchStatus::Cancelled
        ) {
            return Ok(task.clone());
        }
        task.status = WatchStatus::Cancelled;
        task.finished_at_ms = now_ms();
        task.error = Some("用户取消了任务".into());
        let updated = task.clone();
        self.save_locked(&tasks)?;
        if let Ok(cancellations) = self.cancellations.lock()
            && let Some(cancellation) = cancellations.get(id)
        {
            cancellation.cancel();
        }
        Ok(updated)
    }

    fn recover_interrupted(&self) -> Result<usize, WatchError> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| WatchError::Io("项目值守任务锁已损坏".into()))?;
        let mut tasks = self.load_locked()?;
        let mut recovered = 0;
        for task in &mut tasks {
            if task.status == WatchStatus::Running {
                task.status = WatchStatus::Queued;
                task.started_at_ms = 0;
                task.run_id = None;
                task.error = Some("服务重启，任务已重新排队".into());
                recovered += 1;
            }
        }
        if recovered > 0 {
            self.save_locked(&tasks)?;
        }
        Ok(recovered)
    }

    fn claim_next(&self) -> Result<Option<(WatchTask, AgentCancellation)>, WatchError> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| WatchError::Io("项目值守任务锁已损坏".into()))?;
        let mut tasks = self.load_locked()?;
        let Some(index) = tasks
            .iter()
            .position(|task| task.status == WatchStatus::Queued)
        else {
            return Ok(None);
        };
        let cancellation = AgentCancellation::new();
        {
            let task = &mut tasks[index];
            task.status = WatchStatus::Running;
            task.started_at_ms = now_ms();
            task.finished_at_ms = 0;
            task.answer = None;
            task.error = None;
            task.run_id = None;
            task.steps = 0;
            task.tool_calls = 0;
            task.prompt_tokens = 0;
            task.completion_tokens = 0;
            task.attempts = task.attempts.saturating_add(1);
        }
        let task = tasks[index].clone();
        self.save_locked(&tasks)?;
        if let Ok(mut cancellations) = self.cancellations.lock() {
            cancellations.insert(task.id.clone(), cancellation.clone());
        }
        Ok(Some((task, cancellation)))
    }

    fn bind_run(&self, id: &str, run_id: &str, cancellation: AgentCancellation) {
        let _guard = self.lock.lock();
        if let Ok(mut tasks) = self.load_locked().map_err(|_| ())
            && let Some(task) = tasks.iter_mut().find(|task| task.id == id)
        {
            task.run_id = Some(run_id.to_string());
            let _ = self.save_locked(&tasks);
        }
        drop(_guard);
        if let Ok(mut map) = self.cancellations.lock() {
            map.insert(id.to_string(), cancellation);
        }
    }

    fn finish(&self, id: &str, outcome: WatchFinish) {
        let _guard = self.lock.lock();
        if let Ok(mut tasks) = self.load_locked().map_err(|_| ())
            && let Some(task) = tasks.iter_mut().find(|task| task.id == id)
        {
            // 用户取消是终态；即使 worker 随后返回，也不能把取消改回完成。
            if task.status != WatchStatus::Cancelled {
                task.status = outcome.status;
                task.finished_at_ms = now_ms();
                task.answer = outcome.answer;
                task.error = outcome.error;
                task.steps = outcome.steps;
                task.tool_calls = outcome.tool_calls;
                task.prompt_tokens = outcome.prompt_tokens;
                task.completion_tokens = outcome.completion_tokens;
            }
            let _ = self.save_locked(&tasks);
        }
        drop(_guard);
        if let Ok(mut map) = self.cancellations.lock() {
            map.remove(id);
        }
    }

    fn is_cancelled(&self, id: &str) -> bool {
        self.cancellations
            .lock()
            .ok()
            .and_then(|map| map.get(id).map(AgentCancellation::is_cancelled))
            .unwrap_or(false)
    }
}

fn watch_error(error: WatchError) -> ApiError {
    match error {
        WatchError::Invalid(message) => ApiError::new(StatusCode::BAD_REQUEST, message),
        WatchError::NotFound => ApiError::new(StatusCode::NOT_FOUND, "项目值守任务不存在"),
        WatchError::Busy(message) => ApiError::new(StatusCode::CONFLICT, message),
        WatchError::Io(message) => ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, message),
    }
}
