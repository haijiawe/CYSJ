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

fn preview_line_count(text: &str) -> usize {
    if text.is_empty() {
        0
    } else {
        text.lines().count().max(1)
    }
}

fn cap_preview(text: String) -> (String, bool) {
    if text.chars().count() <= MAX_PREVIEW_CHARS {
        return (text, false);
    }
    let mut capped = text.chars().take(MAX_PREVIEW_CHARS).collect::<String>();
    capped.push_str("\n… 预览已截断");
    (capped, true)
}

fn added_preview(text: &str) -> String {
    if text.is_empty() {
        return "(空内容)".into();
    }
    text.lines()
        .map(|line| format!("+{line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn line_diff(old: &str, new: &str) -> (String, bool) {
    let old_lines = old.lines().take(600).collect::<Vec<_>>();
    let new_lines = new.lines().take(600).collect::<Vec<_>>();
    let mut truncated =
        old.lines().count() > old_lines.len() || new.lines().count() > new_lines.len();
    let old_len = old_lines.len();
    let new_len = new_lines.len();
    let mut table = vec![vec![0usize; new_len + 1]; old_len + 1];
    for i in (0..old_len).rev() {
        for j in (0..new_len).rev() {
            table[i][j] = if old_lines[i] == new_lines[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    let mut lines = Vec::with_capacity(old_len + new_len);
    let (mut i, mut j) = (0usize, 0usize);
    while i < old_len && j < new_len {
        if old_lines[i] == new_lines[j] {
            lines.push(format!(" {}", old_lines[i]));
            i += 1;
            j += 1;
        } else if table[i + 1][j] >= table[i][j + 1] {
            lines.push(format!("-{}", old_lines[i]));
            i += 1;
        } else {
            lines.push(format!("+{}", new_lines[j]));
            j += 1;
        }
    }
    while i < old_len {
        lines.push(format!("-{}", old_lines[i]));
        i += 1;
    }
    while j < new_len {
        lines.push(format!("+{}", new_lines[j]));
        j += 1;
    }
    let (text, capped) = cap_preview(lines.join("\n"));
    truncated |= capped;
    (text, truncated)
}

fn preview_file(
    workspace: Option<&crate::agent_general::Workspace>,
    raw: &str,
) -> (String, String) {
    let raw = raw.trim();
    if raw.is_empty() {
        return (String::new(), String::new());
    }
    let Some(workspace) = workspace else {
        return (raw.to_string(), String::new());
    };
    let display = workspace
        .resolve(raw, true)
        .map(|path| workspace.display(&path))
        .unwrap_or_else(|_| raw.to_string());
    let Ok(path) = workspace.resolve(raw, false) else {
        return (display, String::new());
    };
    let Ok(metadata) = std::fs::metadata(&path) else {
        return (display, String::new());
    };
    if !metadata.is_file() || metadata.len() > MAX_PREVIEW_FILE_BYTES {
        return (display, String::new());
    }
    let content = std::fs::read_to_string(&path).unwrap_or_default();
    (display, content)
}

/// 审批卡的变更预览：在用户批准前把目标、范围和 diff 算出来。
/// 只读、限长，不写入任何文件；读不到原文时退化为“将写入/将执行”的摘要。
fn approval_preview(
    workspace: Option<&crate::agent_general::Workspace>,
    tool: &str,
    arguments: &Value,
) -> Value {
    let text = |key: &str| arguments.get(key).and_then(Value::as_str).unwrap_or("");
    match tool {
        "file.write" => {
            let content = text("content");
            let append = arguments
                .get("append")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let (path, old) = preview_file(workspace, text("path"));
            let (diff, truncated) = if append || old.is_empty() {
                (added_preview(content), false)
            } else {
                line_diff(&old, content)
            };
            let headline = if append {
                "追加写入"
            } else if old.is_empty() {
                "新建文件"
            } else {
                "覆盖写入"
            };
            json!({
                "kind": "file_write",
                "path": path,
                "headline": headline,
                "diff": diff,
                "detail": format!("{} 行 · {} 字节{}", preview_line_count(content), content.len(), if append { " · 追加" } else { "" }),
                "truncated": truncated,
            })
        }
        "file.edit" => {
            let old_string = text("old_string");
            let new_string = text("new_string");
            let replace_all = arguments
                .get("replace_all")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let (path, old) = preview_file(workspace, text("path"));
            let count = if old_string.is_empty() {
                0
            } else {
                old.matches(old_string).count()
            };
            let updated = if old.is_empty() {
                new_string.to_string()
            } else if count == 0 {
                old.clone()
            } else if replace_all {
                old.replace(old_string, new_string)
            } else {
                old.replacen(old_string, new_string, 1)
            };
            let (diff, truncated) = if old.is_empty() {
                (added_preview(new_string), false)
            } else {
                line_diff(&old, &updated)
            };
            let headline = if count == 0 {
                "未找到原文".to_string()
            } else if replace_all {
                format!("替换全部 {count} 处")
            } else {
                "替换 1 处".to_string()
            };
            json!({
                "kind": "file_edit",
                "path": path,
                "headline": headline,
                "diff": diff,
                "detail": format!("{} 处匹配 · {} 行新文本", count, preview_line_count(new_string)),
                "truncated": truncated,
            })
        }
        "file.patch" => {
            let patch = text("patch");
            let files = patch
                .lines()
                .filter(|line| line.starts_with("+++ ") || line.starts_with("--- "))
                .count();
            let (diff, truncated) = cap_preview(patch.to_string());
            json!({
                "kind": "file_patch",
                "path": Value::Null,
                "headline": "应用补丁",
                "diff": diff,
                "detail": format!("{files} 个补丁文件头"),
                "truncated": truncated,
            })
        }
        "file.delete" => json!({
            "kind": "file_delete",
            "path": text("path"),
            "headline": "删除文件",
            "diff": Value::Null,
            "detail": "删除后不可恢复；需要时先用 file.patch 建 checkpoint。",
            "truncated": false,
        }),
        "file.move" => json!({
            "kind": "file_move",
            "path": text("from"),
            "headline": "移动 / 重命名",
            "diff": Value::Null,
            "detail": format!("{} → {}", text("from"), text("to")),
            "truncated": false,
        }),
        "file.rollback" => json!({
            "kind": "file_rollback",
            "path": Value::Null,
            "headline": "恢复 checkpoint",
            "diff": Value::Null,
            "detail": format!("checkpoint {}", text("checkpoint")),
            "truncated": false,
        }),
        "shell.run" => json!({
            "kind": "command",
            "path": text("cwd"),
            "headline": text("command"),
            "diff": Value::Null,
            "detail": format!("cwd {} · timeout {} ms", if text("cwd").is_empty() { "." } else { text("cwd") }, arguments.get("timeout_ms").and_then(Value::as_u64).unwrap_or(20_000)),
            "truncated": false,
        }),
        "test.run" => json!({
            "kind": "test",
            "path": text("cwd"),
            "headline": if text("command").is_empty() { "cargo test --quiet" } else { text("command") },
            "diff": Value::Null,
            "detail": format!("cwd {} · timeout {} ms", if text("cwd").is_empty() { "." } else { text("cwd") }, arguments.get("timeout_ms").and_then(Value::as_u64).unwrap_or(180_000)),
            "truncated": false,
        }),
        _ => {
            let detail = serde_json::to_string_pretty(arguments).unwrap_or_default();
            let (detail, truncated) = cap_preview(detail);
            json!({
                "kind": "other",
                "path": Value::Null,
                "headline": tool,
                "diff": Value::Null,
                "detail": detail,
                "truncated": truncated,
            })
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateWatchTaskRequest {
    pub goal: String,
    #[serde(default)]
    pub mode: WatchMode,
    /// 用户在“我卡住了”入口带来的界面现场，随任务走，不落角色记忆。
    #[serde(default)]
    pub context: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ListWatchTasksQuery {
    #[serde(default)]
    pub limit: Option<usize>,
}

fn watch_error(error: WatchError) -> ApiError {
    match error {
        WatchError::Invalid(message) => ApiError::new(StatusCode::BAD_REQUEST, message),
        WatchError::NotFound => ApiError::new(StatusCode::NOT_FOUND, "项目值守任务不存在"),
        WatchError::Busy(message) => ApiError::new(StatusCode::CONFLICT, message),
        WatchError::Io(message) => ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, message),
    }
}

pub async fn list_tasks(
    State(state): State<Arc<ApiState>>,
    axum::extract::Query(query): axum::extract::Query<ListWatchTasksQuery>,
) -> Result<Json<Value>, ApiError> {
    let limit = query.limit.unwrap_or(MAX_TASKS).clamp(1, MAX_TASKS);
    let tasks = state.watch.list().map_err(watch_error)?;
    let active = tasks.iter().filter(|task| task.status.is_active()).count();
    let queued = tasks
        .iter()
        .filter(|task| task.status == WatchStatus::Queued)
        .count();
    Ok(Json(json!({
        "tasks": tasks.into_iter().take(limit).collect::<Vec<_>>(),
        "active": active,
        "queued": queued,
        "workspace": state.agent_workspace.display().to_string(),
        "max_tasks": MAX_TASKS,
        "read_only": false,
        "write_approval": true,
        "modes": ["read", "write"],
    })))
}

pub async fn create_task(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<CreateWatchTaskRequest>,
) -> Result<Json<Value>, ApiError> {
    let task = state
        .watch
        .create(&body.goal, body.mode, body.context.as_deref())
        .map_err(watch_error)?;
    let read_only = !task.mode.is_write();
    Ok(Json(json!({
        "task": task,
        "read_only": read_only,
        "write_approval": true,
    })))
}

pub async fn get_task(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let task = state.watch.get(&id).map_err(watch_error)?;
    let preview_workspace =
        crate::agent_general::Workspace::new(state.agent_workspace.clone()).ok();
    let approvals = task
        .run_id
        .as_deref()
        .map(|run_id| state.agent_approvals.list(run_id))
        .unwrap_or_default()
        .into_iter()
        .map(|approval| {
            let mut value = serde_json::to_value(&approval).unwrap_or_else(|_| json!({}));
            if let Some(object) = value.as_object_mut() {
                object.insert(
                    "preview".into(),
                    approval_preview(
                        preview_workspace.as_ref(),
                        &approval.tool,
                        &approval.arguments,
                    ),
                );
            }
            value
        })
        .collect::<Vec<_>>();
    let run = if let Some(run_id) = task.run_id.as_deref() {
        let run_id = run_id.to_string();
        state
            .blocking(move |state| {
                agent_run_store(state).get(&run_id).map_err(|err| {
                    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string())
                })
            })
            .await
            .ok()
            .flatten()
    } else {
        None
    };
    let read_only = !task.mode.is_write();
    Ok(Json(json!({
        "task": task,
        "run": run,
        "workspace": state.agent_workspace.display().to_string(),
        "read_only": read_only,
        "write_approval": true,
        "approvals": approvals,
    })))
}

pub async fn cancel_task(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let task = state.watch.cancel(&id).map_err(watch_error)?;
    let read_only = !task.mode.is_write();
    Ok(Json(json!({
        "task": task,
        "read_only": read_only,
        "write_approval": true,
    })))
}

pub fn spawn_watch_worker(state: Arc<ApiState>) {
    tokio::spawn(async move {
        match state.watch.recover_interrupted() {
            Ok(count) if count > 0 => {
                tracing::info!(count, "项目值守任务在重启后重新排队")
            }
            Ok(_) => {}
            Err(err) => tracing::warn!(error = %err, "恢复项目值守任务失败"),
        }
        loop {
            match state.watch.claim_next() {
                Ok(Some((task, preflight))) => {
                    if let Err(err) = run_task(&state, task, preflight).await {
                        tracing::warn!(error = err.message(), "项目值守任务执行失败");
                    }
                }
                Ok(None) => {
                    tokio::select! {
                        _ = state.watch.notify.notified() => {}
                        _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                    }
                }
                Err(err) => {
                    tracing::warn!(error = %err, "项目值守 worker 读取任务失败");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        }
    });
}

async fn run_task(
    state: &Arc<ApiState>,
    task: WatchTask,
    preflight: AgentCancellation,
) -> Result<(), ApiError> {
    let task_id = task.id.clone();
    let mode = task.mode;
    let write_mode = mode.is_write();
    if preflight.is_cancelled() || state.watch.is_cancelled(&task_id) {
        state.watch.finish(
            &task_id,
            WatchFinish {
                status: WatchStatus::Cancelled,
                answer: None,
                error: Some("任务在开始前被取消".into()),
                steps: 0,
                tool_calls: 0,
                prompt_tokens: 0,
                completion_tokens: 0,
            },
        );
        return Ok(());
    }

    let goal = match task
        .context
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        Some(context) => format!(
            "{}\n\n[用户当前界面现场]\n{}\n\n请结合现场判断用户卡在哪里；现场没有提供的状态不要臆测。",
            task.goal, context
        ),
        None => task.goal.clone(),
    };
    let request = RunAgentRequest {
        goal,
        system: Some(watch_system(mode).into()),
        attachments: Vec::new(),
        allow_write: Some(write_mode),
        max_steps: Some(if write_mode {
            MAX_STEPS_WRITE
        } else {
            MAX_STEPS_READ
        }),
        max_tool_calls: Some(if write_mode {
            MAX_TOOL_CALLS_WRITE
        } else {
            MAX_TOOL_CALLS_READ
        }),
        // Hy4 Flash 等推理型模型会把单步预算用在 reasoning 上；900 会在工具
        // 结果回填后返回空内容。值守单步放宽到 4096，仍由步数上限兜底。
        max_output_tokens: Some(4_096),
        allow_network: Some(true),
        allow_process: Some(true),
        allow_filesystem: Some(true),
        auto_repair: Some(false),
        max_repair_attempts: None,
        denied_tools: Vec::new(),
        profile: Some(if write_mode {
            AgentToolProfile::WatchWrite
        } else {
            AgentToolProfile::Watch
        }),
        history: Vec::new(),
        // 项目值守不是角色扮演 Agent：不绑定 actor / chat，只用独立的内置工作区配置。
        actor_id: None,
        chat_id: None,
        role: Some("watch".into()),
    };
    // 可写任务必须挂审批通道；只读任务没有写工具，不需要等待审批。
    let prepared = match prepare_run(state, request, write_mode).await {
        Ok(prepared) => prepared,
        Err(err) => {
            state.watch.finish(
                &task_id,
                WatchFinish {
                    status: WatchStatus::Failed,
                    answer: None,
                    error: Some(err.message.clone()),
                    steps: 0,
                    tool_calls: 0,
                    prompt_tokens: 0,
                    completion_tokens: 0,
                },
            );
            return Ok(());
        }
    };
    let PreparedAgentRun {
        runtime,
        request,
        run_id,
        cancellation,
        quota,
        _slot,
    } = prepared;
    state
        .watch
        .bind_run(&task_id, &run_id, cancellation.clone());
    if preflight.is_cancelled() || state.watch.is_cancelled(&task_id) {
        cancellation.cancel();
    }
    let _guard = register_agent_cancellation(state, &run_id, cancellation.clone());
    let run_store = agent_run_store(state);
    let run = match drive_run(runtime, request, run_store.clone()).await {
        Ok(run) => run,
        Err(err) => {
            quota.settle_agent().await;
            state.watch.finish(
                &task_id,
                WatchFinish {
                    status: WatchStatus::Failed,
                    answer: None,
                    error: Some(err.message.clone()),
                    steps: 0,
                    tool_calls: 0,
                    prompt_tokens: 0,
                    completion_tokens: 0,
                },
            );
            return Ok(());
        }
    };
    save_agent_run(&run_store, &run).await;
    quota.record_actual(run.usage.total());
    quota.settle_agent().await;

    let status = match run.status {
        dimworld_agent::AgentStatus::Completed => WatchStatus::Completed,
        dimworld_agent::AgentStatus::Cancelled => WatchStatus::Cancelled,
        _ => WatchStatus::Failed,
    };
    let error = if status == WatchStatus::Failed {
        run.error
            .clone()
            .or_else(|| Some(format!("运行结束状态：{:?}", run.status)))
    } else {
        None
    };
    state.watch.finish(
        &task_id,
        WatchFinish {
            status,
            answer: run.answer.clone(),
            error,
            steps: run.steps.len(),
            tool_calls: run.tool_calls,
            prompt_tokens: run.usage.prompt_tokens,
            completion_tokens: run.usage.completion_tokens,
        },
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_service() -> (WatchService, PathBuf) {
        let dir = std::env::temp_dir().join(format!("dimworld-watch-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        (WatchService::new(&dir), dir)
    }

    #[test]
    fn create_list_and_cancel_task_round_trip() {
        let (service, dir) = temp_service();
        let task = service
            .create(
                "检查右栏世界书面板",
                WatchMode::Read,
                Some("页面：世界书；焦点：第 3 条"),
            )
            .expect("创建任务");
        assert_eq!(task.status, WatchStatus::Queued);
        assert_eq!(task.mode, WatchMode::Read);
        assert_eq!(task.context.as_deref(), Some("页面：世界书；焦点：第 3 条"));
        assert_eq!(task.attempts, 0);

        let listed = service.list().expect("列出任务");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, task.id);

        let cancelled = service.cancel(&task.id).expect("取消任务");
        assert_eq!(cancelled.status, WatchStatus::Cancelled);
        assert!(service.claim_next().expect("领取任务").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn claim_marks_running_and_recovery_requeues_it() {
        let (service, dir) = temp_service();
        let task = service
            .create("核对项目入口", WatchMode::Write, None)
            .expect("创建任务");
        assert_eq!(task.mode, WatchMode::Write);
        let (claimed, _) = service.claim_next().expect("领取").expect("应有任务");
        assert_eq!(claimed.id, task.id);
        assert_eq!(claimed.status, WatchStatus::Running);
        assert_eq!(claimed.attempts, 1);

        assert_eq!(service.recover_interrupted().expect("恢复"), 1);
        let recovered = service.get(&task.id).expect("读取任务");
        assert_eq!(recovered.status, WatchStatus::Queued);
        assert_eq!(recovered.attempts, 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn empty_or_too_long_goal_is_rejected() {
        let (service, dir) = temp_service();
        assert!(matches!(
            service.create("  ", WatchMode::Read, None),
            Err(WatchError::Invalid(_))
        ));
        let too_long = "长".repeat(MAX_GOAL_CHARS + 1);
        assert!(matches!(
            service.create(&too_long, WatchMode::Write, None),
            Err(WatchError::Invalid(_))
        ));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn approval_preview_shows_file_write_diff() {
        let dir =
            std::env::temp_dir().join(format!("dimworld-watch-preview-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("note.txt"), "old line\nkeep\n").unwrap();
        let workspace = crate::agent_general::Workspace::new(dir.clone()).unwrap();
        let preview = approval_preview(
            Some(&workspace),
            "file.write",
            &json!({"path": "note.txt", "content": "new line\nkeep\n"}),
        );
        assert_eq!(preview["headline"], "覆盖写入");
        let diff = preview["diff"].as_str().unwrap_or_default();
        assert!(diff.contains("-old line"), "{diff}");
        assert!(diff.contains("+new line"), "{diff}");
        assert!(diff.contains(" keep"), "{diff}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn approval_preview_for_command_keeps_cwd_and_command() {
        let preview = approval_preview(
            None,
            "shell.run",
            &json!({"command": "cargo test --quiet", "cwd": "crates/dimworld-api"}),
        );
        assert_eq!(preview["kind"], "command");
        assert_eq!(preview["headline"], "cargo test --quiet");
        assert!(
            preview["detail"]
                .as_str()
                .unwrap_or_default()
                .contains("crates/dimworld-api")
        );
    }
}
