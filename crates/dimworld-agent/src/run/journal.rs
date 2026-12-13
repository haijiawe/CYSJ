//! 只追加的 Agent 运行日志。
//!
//! 这是从 agent-evolution 的事件日志内核复刻的第一层：一个 run 的每次
//! checkpoint 都是一行 JSONL，永不重写；JSON 快照损坏或丢失时，可以从
//! 日志尾部恢复。版本不认识时拒绝读取，半行只丢弃尾部，不把整份日志当坏数据。

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{AgentRun, now_ms, run_store::RunStoreError};

const JOURNAL_VERSION: u32 = 1;
const JOURNAL_KIND: &str = "agent/run.checkpoint";

/// 一行运行日志。`run` 是当时完整的轨迹快照，投影时取最后一条。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalEvent {
    pub v: u32,
    pub seq: u64,
    pub id: String,
    pub ts: u64,
    pub run_id: String,
    pub kind: String,
    pub run: AgentRun,
}

/// 一个 run 的只追加日志。目录布局：`<root>/<run-id>.jsonl`。
#[derive(Debug, Clone)]
pub struct RunJournal {
    path: PathBuf,
}

impl RunJournal {
    pub fn new(root: impl AsRef<Path>, id: &str) -> Result<Self, RunStoreError> {
        if id.is_empty()
            || id.len() > 128
            || !id
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
        {
            return Err(RunStoreError::InvalidId(id.to_string()));
        }
        Ok(Self {
            path: root.as_ref().join(format!("{id}.jsonl")),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 追加一条 checkpoint；返回新事件的序号。先写完整行，再返回成功。
    pub fn append(&self, run: &AgentRun) -> Result<u64, RunStoreError> {
        if run.id.trim().is_empty() {
            return Err(RunStoreError::InvalidId(run.id.clone()));
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        self.repair_partial_tail()?;
        let seq = self.last_seq()?.map_or(1, |seq| seq.saturating_add(1));
        let event = JournalEvent {
            v: JOURNAL_VERSION,
            seq,
            id: uuid::Uuid::new_v4().to_string(),
            ts: now_ms(),
            run_id: run.id.clone(),
            kind: JOURNAL_KIND.to_string(),
            run: run.clone(),
        };
        let mut line = serde_json::to_vec(&event)?;
        line.push(b'\n');
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(&line)?;
        file.sync_data()?;
        Ok(seq)
    }

    /// 上次写到一半就崩溃时，文件尾部会留下没有换行的半行。继续追加之前
    /// 必须把它截掉，否则新事件会粘在坏行后面，变成一条永远读不出的中间坏行。
    fn repair_partial_tail(&self) -> Result<(), RunStoreError> {
        let mut file = match OpenOptions::new().read(true).write(true).open(&self.path) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err.into()),
        };
        let len = file.metadata()?.len();
        if len == 0 {
            return Ok(());
        }
        file.seek(SeekFrom::Start(len - 1))?;
        let mut last = [0u8; 1];
        file.read_exact(&mut last)?;
        if last[0] == b'\n' {
            return Ok(());
        }
        // 只有真的留下半行时才读整份文件；正常情况只读最后一个字节。
        drop(file);
        let bytes = fs::read(&self.path)?;
        let keep = match bytes.iter().rposition(|byte| *byte == b'\n') {
            Some(index) => index + 1,
            None => 0,
        };
        let file = OpenOptions::new().write(true).open(&self.path)?;
        file.set_len(keep as u64)?;
        Ok(())
    }

    /// 读取全部完整行。末尾没有换行的半行会被丢弃；中间坏行才报错。
    pub fn read_events(&self) -> Result<Vec<JournalEvent>, RunStoreError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };
        let mut events = Vec::new();
        let lines: Vec<&str> = text.split('\n').collect();
        for (index, line) in lines.iter().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<JournalEvent>(line) {
                Ok(event) => {
                    if event.v != JOURNAL_VERSION {
                        return Err(RunStoreError::JournalVersion(event.v));
                    }
                    if event.kind != JOURNAL_KIND {
                        continue;
                    }
                    events.push(event);
                }
                Err(err) => {
                    // 只有最后一行允许是半行；中间行坏了必须报错，不能悄悄跳过。
                    let is_last = lines[index + 1..].iter().all(|rest| rest.trim().is_empty());
                    if is_last && !text.ends_with('\n') {
                        break;
                    }
                    return Err(RunStoreError::Journal(err.to_string()));
                }
            }
        }
        Ok(events)
    }

    pub fn last_seq(&self) -> Result<Option<u64>, RunStoreError> {
        Ok(self.last_event()?.map(|event| event.seq))
    }

    /// 读最后一条完整事件。只读文件尾部，避免每次 checkpoint 都全量重扫。
    fn last_event(&self) -> Result<Option<JournalEvent>, RunStoreError> {
        const TAIL_WINDOW: u64 = 4 * 1024 * 1024;
        let mut file = match File::open(&self.path) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err.into()),
        };
        let len = file.metadata()?.len();
        if len == 0 {
            return Ok(None);
        }
        let start = len.saturating_sub(TAIL_WINDOW);
        file.seek(SeekFrom::Start(start))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let text = match std::str::from_utf8(&bytes) {
            Ok(text) => text,
            Err(_) if start > 0 => return self.last_event_from_full_scan(),
            Err(err) => return Err(RunStoreError::Journal(err.to_string())),
        };
        let trimmed = text.trim_end_matches('\n');
        let mut lines = trimmed.rsplit('\n');
        let mut candidate = lines.next();
        // 文件末尾没有换行，说明最后一行可能是写到一半的半行；跳过它。
        if !text.ends_with('\n') {
            candidate = lines.next();
        }
        let Some(line) = candidate.filter(|line| !line.trim().is_empty()) else {
            return Ok(None);
        };
        match serde_json::from_str::<JournalEvent>(line) {
            Ok(event) => {
                if event.v != JOURNAL_VERSION {
                    return Err(RunStoreError::JournalVersion(event.v));
                }
                if event.kind != JOURNAL_KIND {
                    return self.last_event_from_full_scan();
                }
                Ok(Some(event))
            }
            Err(_err) if start > 0 => self.last_event_from_full_scan(),
            Err(err) => Err(RunStoreError::Journal(err.to_string())),
        }
    }

    fn last_event_from_full_scan(&self) -> Result<Option<JournalEvent>, RunStoreError> {
        Ok(self.read_events()?.into_iter().last())
    }

    /// 投影出最新一次 checkpoint 的轨迹。
    pub fn last(&self) -> Result<Option<AgentRun>, RunStoreError> {
        Ok(self.last_event()?.map(|event| event.run))
    }

    /// 按事件顺序投影出每个 checkpoint 的轨迹。用于审计和分支选择。
    pub fn project(&self) -> Result<Vec<AgentRun>, RunStoreError> {
        Ok(self
            .read_events()?
            .into_iter()
            .map(|event| event.run)
            .collect())
    }

    /// 取 `seq <= at_seq` 的最后一份 checkpoint；`None` 表示取最新。
    /// 分支/回放只落在 checkpoint 上，不能切到半条事件里。
    pub fn checkpoint_at(&self, at_seq: Option<u64>) -> Result<Option<AgentRun>, RunStoreError> {
        let events = self.read_events()?;
        Ok(events
            .into_iter()
            .rev()
            .find(|event| at_seq.is_none_or(|seq| event.seq <= seq))
            .map(|event| event.run))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AgentStatus, AgentUsage};

    fn run(id: &str, answer: &str, started_at_ms: u64) -> AgentRun {
        AgentRun {
            id: id.into(),
            goal: format!("goal-{answer}"),
            status: AgentStatus::Completed,
            answer: Some(answer.into()),
            steps: Vec::new(),
            usage: AgentUsage::default(),
            tool_calls: 0,
            error: None,
            started_at_ms,
            finished_at_ms: started_at_ms + 1,
            limits: None,
        }
    }

    fn root() -> PathBuf {
        std::env::temp_dir().join(format!("dimworld-journal-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn appends_and_projects_the_last_checkpoint() {
        let root = root();
        let journal = RunJournal::new(&root, "run-1").unwrap();
        assert_eq!(journal.append(&run("run-1", "first", 10)).unwrap(), 1);
        assert_eq!(journal.append(&run("run-1", "second", 20)).unwrap(), 2);
        assert_eq!(journal.read_events().unwrap().len(), 2);
        assert_eq!(
            journal.last().unwrap().unwrap().answer.as_deref(),
            Some("second")
        );
        let projected = journal.project().unwrap();
        assert_eq!(projected.len(), 2);
        assert_eq!(projected[1].answer.as_deref(), Some("second"));
        assert_eq!(
            journal
                .checkpoint_at(Some(1))
                .unwrap()
                .unwrap()
                .answer
                .as_deref(),
            Some("first")
        );
        assert!(journal.checkpoint_at(Some(0)).unwrap().is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_an_unknown_event_version() {
        let root = root();
        let journal = RunJournal::new(&root, "run-1").unwrap();
        fs::create_dir_all(&root).unwrap();
        let mut event = serde_json::to_value(JournalEvent {
            v: JOURNAL_VERSION,
            seq: 1,
            id: "event-1".into(),
            ts: 1,
            run_id: "run-1".into(),
            kind: JOURNAL_KIND.into(),
            run: run("run-1", "x", 1),
        })
        .unwrap();
        event["v"] = serde_json::json!(2);
        fs::write(journal.path(), format!("{event}\n")).unwrap();
        assert!(matches!(
            journal.read_events(),
            Err(RunStoreError::JournalVersion(2))
        ));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn drops_a_partial_tail_but_rejects_a_corrupt_middle_line() {
        let root = root();
        let journal = RunJournal::new(&root, "run-1").unwrap();
        fs::create_dir_all(&root).unwrap();
        let line = serde_json::to_string(&JournalEvent {
            v: JOURNAL_VERSION,
            seq: 1,
            id: "event-1".into(),
            ts: 1,
            run_id: "run-1".into(),
            kind: JOURNAL_KIND.into(),
            run: run("run-1", "x", 1),
        })
        .unwrap();
        fs::write(journal.path(), format!("{line}\n{{\"v\":")).unwrap();
        assert_eq!(journal.read_events().unwrap().len(), 1);
        assert_eq!(
            journal.last().unwrap().unwrap().answer.as_deref(),
            Some("x")
        );

        // 半行之后继续追加：先把半行截掉，不能把两条事件粘成中间坏行。
        let mut file = OpenOptions::new()
            .append(true)
            .open(journal.path())
            .unwrap();
        file.write_all(b"{\"v\":").unwrap();
        drop(file);
        assert_eq!(journal.append(&run("run-1", "y", 2)).unwrap(), 2);
        assert_eq!(journal.read_events().unwrap().len(), 2);
        assert_eq!(
            journal.last().unwrap().unwrap().answer.as_deref(),
            Some("y")
        );

        fs::write(journal.path(), format!("{line}\nnot-json\n{line}\n")).unwrap();
        assert!(matches!(
            journal.read_events(),
            Err(RunStoreError::Journal(_))
        ));
        let _ = fs::remove_dir_all(&root);
    }
}
