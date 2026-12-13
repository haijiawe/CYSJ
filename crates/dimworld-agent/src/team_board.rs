//! 团队工作板：任务 CAS、每 worker 邮箱、Lead 操作日志。
//!
//! 和 `team.rs` 的分工：`team.rs` 只负责「同一目标分发给多个成员并行跑」，
//! 不知道任务归属；本模块只负责「谁拿走哪件任务、任务做到哪、互相留了什么
//! 话」，不调模型、不起运行时。两者可以一起用，也可以分开用。
//!
//! 所有写操作都先读盘上的 `board.json`，比对 `expected_revision`，再在
//! 进程内锁 + 文件锁内重新读一遍，最后临时文件 + rename 原子替换。这样
//! 两个 worker 同时认领同一件任务时，只有一个能成功，另一个拿到 `Conflict`
//! 而不是默默覆盖。

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const BOARD_FILE: &str = "board.json";
pub const BOARD_VERSION: u32 = 1;
pub const INBOX_DIR: &str = "inbox";
pub const JOURNAL_DIR: &str = "journal";
pub const MAX_NAME_LEN: usize = 64;
pub const DEFAULT_MAX_PARALLEL: usize = 4;

static BOARD_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug)]
pub enum BoardError {
    Io(String),
    Invalid(String),
    NotFound(String),
    Conflict { expected: u64, actual: u64 },
}

impl std::fmt::Display for BoardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(message) => write!(f, "团队文件读写失败: {message}"),
            Self::Invalid(message) => write!(f, "团队参数无效: {message}"),
            Self::NotFound(id) => write!(f, "任务不存在: {id}"),
            Self::Conflict { expected, actual } => {
                write!(f, "任务板版本冲突: 期望 {expected}，实际 {actual}")
            }
        }
    }
}

impl std::error::Error for BoardError {}

impl From<std::io::Error> for BoardError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

fn io_error(context: &str, error: std::io::Error) -> BoardError {
    BoardError::Io(format!("{context}: {error}"))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// 名字会变成文件名，所以这是安全边界：拒绝 `..`、分隔符、盘符和空白。
pub fn valid_name(name: &str) -> Result<(), BoardError> {
    if name.is_empty() || name.len() > MAX_NAME_LEN {
        return Err(BoardError::Invalid(format!(
            "名字长度必须在 1..={MAX_NAME_LEN}: {name:?}"
        )));
    }
    if name.trim() != name {
        return Err(BoardError::Invalid(format!("名字首尾不能有空白: {name:?}")));
    }
    if name.chars().any(|ch| {
        matches!(
            ch,
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0'
        )
    }) || name == "."
        || name == ".."
    {
        return Err(BoardError::Invalid(format!("名字不能作为文件名: {name:?}")));
    }
    if name.split('.').next().is_some_and(|stem| {
        matches!(
            stem.to_ascii_uppercase().as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
    }) {
        return Err(BoardError::Invalid(format!(
            "名字是 Windows 设备名: {name:?}"
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pending,
    InProgress,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub detail: String,
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
}

impl Task {
    pub fn ready(&self, board: &[Task]) -> bool {
        self.status == Status::Pending
            && self
                .depends_on
                .iter()
                .all(|dependency| dependency_is_completed(board, dependency))
    }
}

fn dependency_is_completed(board: &[Task], id: &str) -> bool {
    board
        .iter()
        .find(|task| task.id == id)
        .is_some_and(|task| task.status == Status::Completed)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewTask {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub scopes: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TaskPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depends_on: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scopes: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProblemKind {
    DanglingDependency,
    SelfDependency,
    DependencyCycle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub kind: ProblemKind,
    pub dependent: String,
    pub dependency: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BoardDoc {
    version: u32,
    revision: u64,
    tasks: Vec<Task>,
}

impl Default for BoardDoc {
    fn default() -> Self {
        Self {
            version: BOARD_VERSION,
            revision: 0,
            tasks: Vec::new(),
        }
    }
}

/// 一个只保存根目录的句柄。每次写都重新读盘，因此多个句柄、多个线程
/// 看到的是同一份 `board.json`，而不是各自缓存的旧副本。
#[derive(Debug, Clone)]
pub struct Board {
    root: PathBuf,
}

impl Board {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, BoardError> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root).map_err(|error| io_error("创建工作板目录", error))?;
        let board = Self { root };
        if !board.path().exists() {
            let doc = BoardDoc::default();
            board.write_doc(&doc)?;
        }
        let doc = board.read_doc()?;
        if doc.version != BOARD_VERSION {
            return Err(BoardError::Invalid(format!(
                "工作板版本 {} 不受支持，期望 {BOARD_VERSION}",
                doc.version
            )));
        }
        Ok(board)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn path(&self) -> PathBuf {
        self.root.join(BOARD_FILE)
    }

    pub fn revision(&self) -> Result<u64, BoardError> {
        Ok(self.read_doc()?.revision)
    }

    pub fn tasks(&self) -> Result<Vec<Task>, BoardError> {
        Ok(self.read_doc()?.tasks)
    }

    pub fn task(&self, id: &str) -> Result<Task, BoardError> {
        self.read_doc()?
            .tasks
            .into_iter()
            .find(|task| task.id == id)
            .ok_or_else(|| BoardError::NotFound(id.to_string()))
    }

    pub fn add_task(&self, task: NewTask) -> Result<Task, BoardError> {
        let task = normalize_task(task)?;
        self.write(|doc| {
            if doc.tasks.iter().any(|existing| existing.id == task.id) {
                return Err(BoardError::Invalid(format!("任务 id 重复: {}", task.id)));
            }
            for dependency in &task.depends_on {
                if dependency == &task.id {
                    return Err(BoardError::Invalid("任务不能依赖自己".into()));
                }
                if !doc.tasks.iter().any(|existing| existing.id == *dependency) {
                    return Err(BoardError::Invalid(format!(
                        "依赖的任务尚未创建: {dependency}"
                    )));
                }
            }
            doc.tasks.push(task.clone());
            Ok(task)
        })
    }

    /// 认领一件准备好的任务。`expected_revision` 必须与盘上版本一致。
    pub fn claim(
        &self,
        id: &str,
        worker: &str,
        expected_revision: u64,
    ) -> Result<Task, BoardError> {
        valid_name(worker)?;
        self.write(|doc| {
            check_revision(doc, expected_revision)?;
            let board = doc.tasks.clone();
            let task = doc
                .tasks
                .iter_mut()
                .find(|task| task.id == id)
                .ok_or_else(|| BoardError::NotFound(id.to_string()))?;
            if task.status != Status::Pending {
                return Err(BoardError::Invalid(format!("任务不是 pending: {id}")));
            }
            if !task.depends_on.iter().all(|dependency| {
                board
                    .iter()
                    .find(|other| other.id == *dependency)
                    .is_some_and(|other| other.status == Status::Completed)
            }) {
                return Err(BoardError::Invalid(format!("任务依赖还没完成: {id}")));
            }
            task.status = Status::InProgress;
            task.assignee = Some(worker.to_string());
            Ok(task.clone())
        })
    }

    pub fn complete(
        &self,
        id: &str,
        worker: &str,
        result: impl Into<String>,
        expected_revision: u64,
    ) -> Result<Task, BoardError> {
        valid_name(worker)?;
        let result = result.into();
        self.write(|doc| {
            check_revision(doc, expected_revision)?;
            let task = doc
                .tasks
                .iter_mut()
                .find(|task| task.id == id)
                .ok_or_else(|| BoardError::NotFound(id.to_string()))?;
            if task.status != Status::InProgress {
                return Err(BoardError::Invalid(format!("任务不是 in_progress: {id}")));
            }
            if task.assignee.as_deref() != Some(worker) {
                return Err(BoardError::Invalid(format!(
                    "任务 {id} 属于 {:?}，不是 {worker}",
                    task.assignee
                )));
            }
            task.status = Status::Completed;
            task.result = Some(result);
            Ok(task.clone())
        })
    }

    pub fn reopen(&self, id: &str, expected_revision: u64) -> Result<Task, BoardError> {
        self.write(|doc| {
            check_revision(doc, expected_revision)?;
            let task = doc
                .tasks
                .iter_mut()
                .find(|task| task.id == id)
                .ok_or_else(|| BoardError::NotFound(id.to_string()))?;
            task.status = Status::Pending;
            task.assignee = None;
            task.result = None;
            Ok(task.clone())
        })
    }

    pub fn edit(
        &self,
        id: &str,
        patch: TaskPatch,
        expected_revision: u64,
    ) -> Result<Task, BoardError> {
        self.write(|doc| {
            check_revision(doc, expected_revision)?;
            let board = doc.tasks.clone();
            let task = doc
                .tasks
                .iter_mut()
                .find(|task| task.id == id)
                .ok_or_else(|| BoardError::NotFound(id.to_string()))?;
            if task.status != Status::Pending {
                return Err(BoardError::Invalid(format!("只能编辑 pending 任务: {id}")));
            }
            if let Some(title) = patch.title {
                if title.trim().is_empty() {
                    return Err(BoardError::Invalid("任务标题不能为空".into()));
                }
                task.title = title;
            }
            if let Some(detail) = patch.detail {
                task.detail = detail;
            }
            if let Some(depends_on) = patch.depends_on {
                task.depends_on = normalize_dependencies(&board, id, depends_on)?;
            }
            if let Some(scopes) = patch.scopes {
                task.scopes = normalize_scopes(scopes);
            }
            Ok(task.clone())
        })
    }

    pub fn set_dependencies(
        &self,
        id: &str,
        depends_on: Vec<String>,
        expected_revision: u64,
    ) -> Result<Task, BoardError> {
        self.edit(
            id,
            TaskPatch {
                depends_on: Some(depends_on),
                ..TaskPatch::default()
            },
            expected_revision,
        )
    }

    pub fn reassign(
        &self,
        id: &str,
        worker: &str,
        expected_revision: u64,
    ) -> Result<Task, BoardError> {
        valid_name(worker)?;
        self.write(|doc| {
            check_revision(doc, expected_revision)?;
            let task = doc
                .tasks
                .iter_mut()
                .find(|task| task.id == id)
                .ok_or_else(|| BoardError::NotFound(id.to_string()))?;
            if task.status != Status::InProgress {
                return Err(BoardError::Invalid(format!("任务不是 in_progress: {id}")));
            }
            task.assignee = Some(worker.to_string());
            Ok(task.clone())
        })
    }

    pub fn ready(&self) -> Result<Vec<Task>, BoardError> {
        let doc = self.read_doc()?;
        Ok(doc
            .tasks
            .iter()
            .filter(|task| task.ready(&doc.tasks))
            .cloned()
            .collect())
    }

    pub fn in_progress(&self) -> Result<Vec<Task>, BoardError> {
        let doc = self.read_doc()?;
        Ok(doc
            .tasks
            .into_iter()
            .filter(|task| task.status == Status::InProgress)
            .collect())
    }

    pub fn board_problems(&self) -> Result<Vec<Problem>, BoardError> {
        Ok(board_problems(&self.read_doc()?.tasks))
    }

    fn read_doc(&self) -> Result<BoardDoc, BoardError> {
        let path = self.path();
        let bytes = fs::read(&path).map_err(|error| io_error("读取工作板", error))?;
        let mut doc: BoardDoc = serde_json::from_slice(&bytes)
            .map_err(|error| BoardError::Io(format!("解析工作板失败: {error}")))?;
        if doc.version != BOARD_VERSION {
            return Err(BoardError::Invalid(format!(
                "工作板版本 {} 不受支持",
                doc.version
            )));
        }
        doc.tasks.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(doc)
    }

    fn write_doc(&self, doc: &BoardDoc) -> Result<(), BoardError> {
        let path = self.path();
        let temp = path.with_extension(format!("tmp-{}-{}", std::process::id(), now_ms()));
        let bytes = serde_json::to_vec_pretty(doc)
            .map_err(|error| BoardError::Io(format!("序列化工作板失败: {error}")))?;
        fs::write(&temp, bytes).map_err(|error| io_error("写临时工作板", error))?;
        fs::rename(&temp, &path).map_err(|error| {
            let _ = fs::remove_file(&temp);
            io_error("替换工作板", error)
        })?;
        Ok(())
    }

    fn write<T>(
        &self,
        apply: impl FnOnce(&mut BoardDoc) -> Result<T, BoardError>,
    ) -> Result<T, BoardError> {
        let _process = BOARD_LOCK
            .lock()
            .map_err(|_| BoardError::Io("工作板进程锁被污染".into()))?;
        let _file = FileLock::acquire(&self.root)?;
        let mut doc = self.read_doc()?;
        let output = apply(&mut doc)?;
        doc.tasks.sort_by(|a, b| a.id.cmp(&b.id));
        doc.revision += 1;
        self.write_doc(&doc)?;
        Ok(output)
    }
}

fn check_revision(doc: &BoardDoc, expected: u64) -> Result<(), BoardError> {
    if doc.revision != expected {
        return Err(BoardError::Conflict {
            expected,
            actual: doc.revision,
        });
    }
    Ok(())
}

fn normalize_task(task: NewTask) -> Result<Task, BoardError> {
    valid_name(&task.id)?;
    if task.title.trim().is_empty() {
        return Err(BoardError::Invalid("任务标题不能为空".into()));
    }
    Ok(Task {
        id: task.id,
        title: task.title,
        detail: task.detail,
        status: Status::Pending,
        assignee: None,
        depends_on: task.depends_on,
        scopes: normalize_scopes(task.scopes),
        result: None,
    })
}

fn normalize_dependencies(
    board: &[Task],
    id: &str,
    depends_on: Vec<String>,
) -> Result<Vec<String>, BoardError> {
    let mut seen = BTreeSet::new();
    let mut output = Vec::new();
    for dependency in depends_on {
        if dependency == id {
            return Err(BoardError::Invalid("任务不能依赖自己".into()));
        }
        if !seen.insert(dependency.clone()) {
            return Err(BoardError::Invalid(format!("依赖重复: {dependency}")));
        }
        if !board.iter().any(|task| task.id == dependency) {
            return Err(BoardError::Invalid(format!(
                "依赖的任务尚未创建: {dependency}"
            )));
        }
        output.push(dependency);
    }
    Ok(output)
}

fn normalize_scopes(scopes: Vec<String>) -> Vec<String> {
    scopes
        .into_iter()
        .map(|scope| scope.trim().replace('\\', "/"))
        .filter(|scope| !scope.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// 事后报告：悬空依赖、自依赖、环。每个问题点名两个任务。
pub fn board_problems(tasks: &[Task]) -> Vec<Problem> {
    let mut problems = Vec::new();
    let ids = tasks
        .iter()
        .map(|task| task.id.as_str())
        .collect::<BTreeSet<_>>();
    for task in tasks {
        for dependency in &task.depends_on {
            if dependency == &task.id {
                problems.push(Problem {
                    kind: ProblemKind::SelfDependency,
                    dependent: task.id.clone(),
                    dependency: dependency.clone(),
                });
            } else if !ids.contains(dependency.as_str()) {
                problems.push(Problem {
                    kind: ProblemKind::DanglingDependency,
                    dependent: task.id.clone(),
                    dependency: dependency.clone(),
                });
            }
        }
    }
    for task in tasks {
        if let Some(cycle) = cycle_from(tasks, &task.id) {
            problems.push(Problem {
                kind: ProblemKind::DependencyCycle,
                dependent: cycle.0,
                dependency: cycle.1,
            });
        }
    }
    problems
}

fn cycle_from(tasks: &[Task], start: &str) -> Option<(String, String)> {
    fn visit(
        tasks: &[Task],
        current: &str,
        start: &str,
        path: &mut Vec<String>,
    ) -> Option<(String, String)> {
        if path.len() > tasks.len() {
            return None;
        }
        let task = tasks.iter().find(|task| task.id == current)?;
        for dependency in &task.depends_on {
            if dependency == start {
                return Some((current.to_string(), start.to_string()));
            }
            if path.contains(dependency) {
                continue;
            }
            path.push(dependency.clone());
            if let Some(cycle) = visit(tasks, dependency, start, path) {
                return Some(cycle);
            }
            path.pop();
        }
        None
    }
    let mut path = vec![start.to_string()];
    visit(tasks, start, start, &mut path)
}

/// 每 worker 一个只追加邮箱。游标是读过的行数；文件被尾部截断时保留
/// 最后一条不完整行，下一次读取从同一游标重试。
#[derive(Debug, Clone)]
pub struct Mailbox {
    root: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub from: String,
    pub to: String,
    pub text: String,
    pub ts: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drain {
    pub messages: Vec<Message>,
    pub cursor: usize,
    pub skipped: usize,
    pub torn_tail: bool,
}

impl Mailbox {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, BoardError> {
        let root = root.as_ref().join(INBOX_DIR);
        fs::create_dir_all(&root).map_err(|error| io_error("创建邮箱目录", error))?;
        Ok(Self { root })
    }

    pub fn path(&self, worker: &str) -> Result<PathBuf, BoardError> {
        valid_name(worker)?;
        Ok(self.root.join(format!("{worker}.jsonl")))
    }

    pub fn send(&self, from: &str, to: &str, text: impl Into<String>) -> Result<(), BoardError> {
        valid_name(from)?;
        let path = self.path(to)?;
        let text = text.into();
        if text.trim().is_empty() {
            return Err(BoardError::Invalid("消息正文不能为空".into()));
        }
        let line = serde_json::to_string(&Message {
            from: from.to_string(),
            to: to.to_string(),
            text,
            ts: now_ms(),
        })
        .map_err(|error| BoardError::Io(format!("序列化消息失败: {error}")))?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|error| io_error("打开邮箱", error))?;
        writeln!(file, "{line}").map_err(|error| io_error("写邮箱", error))?;
        Ok(())
    }

    pub fn drain(&self, worker: &str, cursor: usize) -> Result<Drain, BoardError> {
        let path = self.path(worker)?;
        if !path.exists() {
            return Ok(Drain {
                messages: Vec::new(),
                cursor,
                skipped: 0,
                torn_tail: false,
            });
        }
        let bytes = fs::read(&path).map_err(|error| io_error("读取邮箱", error))?;
        let text = String::from_utf8_lossy(&bytes);
        let lines = text.lines().collect::<Vec<_>>();
        let torn_tail = !text.ends_with('\n') && !text.is_empty();
        let complete = if torn_tail {
            lines.len().saturating_sub(1)
        } else {
            lines.len()
        };
        let mut messages = Vec::new();
        let mut skipped = 0;
        for line in lines
            .iter()
            .skip(cursor)
            .take(complete.saturating_sub(cursor))
        {
            match serde_json::from_str::<Message>(line) {
                Ok(message) => messages.push(message),
                Err(_) => skipped += 1,
            }
        }
        Ok(Drain {
            messages,
            cursor: complete,
            skipped,
            torn_tail,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub lead: String,
    pub seq: u64,
    pub op: String,
    pub detail: String,
    pub ts: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalRead {
    pub entries: Vec<Entry>,
    pub skipped: usize,
    pub torn_tail: bool,
}

/// 每个 Lead 一个只追加日志，只回答「这个 Lead 的操作按什么顺序发生」。
/// 不是锁，也不是任务状态真相。
#[derive(Debug, Clone)]
pub struct Journal {
    root: PathBuf,
}

impl Journal {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, BoardError> {
        let root = root.as_ref().join(JOURNAL_DIR);
        fs::create_dir_all(&root).map_err(|error| io_error("创建 Lead 日志目录", error))?;
        Ok(Self { root })
    }

    pub fn path(&self, lead: &str) -> Result<PathBuf, BoardError> {
        valid_name(lead)?;
        Ok(self.root.join(format!("{lead}.jsonl")))
    }

    pub fn record(
        &self,
        lead: &str,
        op: impl Into<String>,
        detail: impl Into<String>,
    ) -> Result<Entry, BoardError> {
        let path = self.path(lead)?;
        let _process = BOARD_LOCK
            .lock()
            .map_err(|_| BoardError::Io("日志进程锁被污染".into()))?;
        let seq = self
            .read(lead)?
            .entries
            .last()
            .map_or(1, |entry| entry.seq + 1);
        let entry = Entry {
            lead: lead.to_string(),
            seq,
            op: op.into(),
            detail: detail.into(),
            ts: now_ms(),
        };
        let line = serde_json::to_string(&entry)
            .map_err(|error| BoardError::Io(format!("序列化日志失败: {error}")))?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|error| io_error("打开 Lead 日志", error))?;
        writeln!(file, "{line}").map_err(|error| io_error("写 Lead 日志", error))?;
        Ok(entry)
    }

    pub fn read(&self, lead: &str) -> Result<JournalRead, BoardError> {
        let path = self.path(lead)?;
        if !path.exists() {
            return Ok(JournalRead {
                entries: Vec::new(),
                skipped: 0,
                torn_tail: false,
            });
        }
        let bytes = fs::read(&path).map_err(|error| io_error("读取 Lead 日志", error))?;
        let text = String::from_utf8_lossy(&bytes);
        let lines = text.lines().collect::<Vec<_>>();
        let torn_tail = !text.ends_with('\n') && !text.is_empty();
        let complete = if torn_tail {
            lines.len().saturating_sub(1)
        } else {
            lines.len()
        };
        let mut entries = Vec::new();
        let mut skipped = 0;
        for line in lines.iter().take(complete) {
            match serde_json::from_str::<Entry>(line) {
                Ok(entry) => entries.push(entry),
                Err(_) => skipped += 1,
            }
        }
        Ok(JournalRead {
            entries,
            skipped,
            torn_tail,
        })
    }

    pub fn last_seq(&self, lead: &str) -> Result<u64, BoardError> {
        Ok(self.read(lead)?.entries.last().map_or(0, |entry| entry.seq))
    }
}

/// 同一台机器上的跨进程锁。`create_new` 是原子的；超时后报错而不是
/// 无限等待。进程崩溃留下的锁需要人工删除，这是诚实边界。
struct FileLock {
    path: PathBuf,
}

impl FileLock {
    fn acquire(root: &Path) -> Result<Self, BoardError> {
        let path = root.join(".team.lock");
        for _ in 0..250 {
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    let _ = writeln!(file, "{}", std::process::id());
                    return Ok(Self { path });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    std::thread::sleep(Duration::from_millis(4));
                }
                Err(error) => return Err(io_error("获取团队文件锁", error)),
            }
        }
        Err(BoardError::Io(format!(
            "团队文件锁被占用超过 1 秒: {}",
            path.display()
        )))
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// 按 worker 名字排序的确定性报告。空 roster 不算成功。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamBoardReport {
    pub claimed: Vec<String>,
    pub completed: Vec<String>,
    pub failed: Vec<String>,
    pub answer: String,
    pub workers: BTreeMap<String, String>,
}

impl TeamBoardReport {
    pub fn ok(&self) -> bool {
        !self.claimed.is_empty()
            && self.failed.is_empty()
            && self.completed.len() == self.claimed.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "cysj-team-{label}-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn new_task(id: &str, title: &str) -> NewTask {
        NewTask {
            id: id.into(),
            title: title.into(),
            detail: String::new(),
            depends_on: Vec::new(),
            scopes: Vec::new(),
        }
    }

    #[test]
    fn claim_is_compare_and_swap() {
        let root = root("cas");
        let board = Board::open(&root).unwrap();
        board.add_task(new_task("t1", "写测试")).unwrap();
        let revision = board.revision().unwrap();
        let first = board.clone();
        let second = board.clone();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let left = {
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                first.claim("t1", "worker-a", revision)
            })
        };
        let right = {
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                second.claim("t1", "worker-b", revision)
            })
        };
        let results = [left.join().unwrap(), right.join().unwrap()];
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(results.iter().filter(|result| result.is_err()).count(), 1);
        let task = board.task("t1").unwrap();
        assert_eq!(task.status, Status::InProgress);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn dependencies_gate_ready_and_completion() {
        let root = root("deps");
        let board = Board::open(&root).unwrap();
        board.add_task(new_task("schema", "定 schema")).unwrap();
        board
            .add_task(NewTask {
                depends_on: vec!["schema".into()],
                ..new_task("api", "写 API")
            })
            .unwrap();
        assert_eq!(
            board
                .ready()
                .unwrap()
                .iter()
                .map(|task| task.id.as_str())
                .collect::<Vec<_>>(),
            vec!["schema"]
        );
        let revision = board.revision().unwrap();
        board.claim("api", "w", revision).unwrap_err();
        board.claim("schema", "w", revision).unwrap();
        let revision = board.revision().unwrap();
        board.complete("schema", "w", "done", revision).unwrap();
        let revision = board.revision().unwrap();
        board.claim("api", "w2", revision).unwrap();
        assert_eq!(board.ready().unwrap().len(), 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cycles_are_reported_with_two_task_ids() {
        let task = |id: &str, depends_on: &[&str]| Task {
            id: id.into(),
            title: id.into(),
            detail: String::new(),
            status: Status::Pending,
            assignee: None,
            depends_on: depends_on.iter().map(|value| value.to_string()).collect(),
            scopes: Vec::new(),
            result: None,
        };
        let problems = board_problems(&[
            task("a", &["b"]),
            task("b", &["a"]),
            task("c", &["missing"]),
        ]);
        assert!(
            problems
                .iter()
                .any(|problem| problem.kind == ProblemKind::DependencyCycle)
        );
        assert!(
            problems
                .iter()
                .any(|problem| problem.kind == ProblemKind::DanglingDependency)
        );
    }

    #[test]
    fn mailbox_replays_and_preserves_torn_tail() {
        let root = root("mailbox");
        let mailbox = Mailbox::open(&root).unwrap();
        mailbox.send("lead", "worker", "先看 schema").unwrap();
        mailbox.send("lead", "worker", "再写接口").unwrap();
        let drain = mailbox.drain("worker", 0).unwrap();
        assert_eq!(drain.messages.len(), 2);
        assert_eq!(drain.cursor, 2);
        assert!(!drain.torn_tail);
        let again = mailbox.drain("worker", drain.cursor).unwrap();
        assert!(again.messages.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn journal_sequences_per_lead() {
        let root = root("journal");
        let journal = Journal::open(&root).unwrap();
        journal.record("lead-a", "claim", "t1").unwrap();
        journal.record("lead-a", "complete", "t1").unwrap();
        journal.record("lead-b", "claim", "t2").unwrap();
        assert_eq!(journal.last_seq("lead-a").unwrap(), 2);
        assert_eq!(journal.last_seq("lead-b").unwrap(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn invalid_worker_names_are_rejected() {
        assert!(valid_name("../escape").is_err());
        assert!(valid_name("CON").is_err());
        assert!(valid_name("worker.1").is_ok());
    }
}
