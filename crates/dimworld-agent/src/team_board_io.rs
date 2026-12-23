//! 团队工作板的邮箱、日志、文件锁与状态报告。

use super::*;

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
pub(super) struct FileLock {
    path: PathBuf,
}

impl FileLock {
    pub(super) fn acquire(root: &Path) -> Result<Self, BoardError> {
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
