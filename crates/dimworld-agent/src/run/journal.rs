//! 只追加的 Agent 运行日志。
//!
//! 这是从 agent-evolution 的事件日志内核复刻的第一层：一个 run 的每次
//! checkpoint 都是一行 JSONL，永不重写；JSON 快照损坏或丢失时，可以从
//! 日志尾部恢复。版本不认识时拒绝读取，半行只丢弃尾部，不把整份日志当坏数据。

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::compaction::{COMPACTION_END, COMPACTION_SUMMARY, CompactionEvent, merge_notes};
use crate::context::{Block, ContextError, Ledger};
use crate::goal::{GOAL_KINDS, Goal, GoalEvent, fold_goal};
use crate::{AgentRun, now_ms, run_store::RunStoreError};

const JOURNAL_VERSION: u32 = 1;
pub const CHECKPOINT_KIND: &str = "agent/run.checkpoint";
pub const STEER_KIND: &str = "agent/run.steer";
pub const CONTEXT_KIND: &str = "agent/run.context";
pub const HOOK_KIND: &str = "agent/run.hook";
pub const GOAL_KIND: &str = "agent/run.goal";
pub const SUBAGENT_KIND: &str = "agent/run.subagent";
pub const COMPACTION_KIND: &str = "agent/run.compaction";

/// 父日志里的 sibling 目录：哪个名字对应哪个 child run。名字只在这里
/// 持久化，进程重启后不会再从 agent-1 重新发号。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentCatalog {
    pub name: String,
    pub child_run_id: String,
    /// 这个 child 所属的会话。旧日志没有，读出来是空串，按 child_run_id 兜底。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// 一条钩子改写审计。只记相位、钩子名和结果，不记改写前后正文，
/// 免得把被删除的隐私又写回日志。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HookAudit {
    pub step: usize,
    pub phase: String,
    pub hooks: Vec<String>,
    pub outcome: String,
}

/// 一行运行日志。checkpoint 带完整轨迹；steer 只带一条插话文本；
/// context 只带一个可寻址压缩块；hook 只带一次改写审计。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalEvent {
    pub v: u32,
    pub seq: u64,
    pub id: String,
    pub ts: u64,
    pub run_id: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<AgentRun>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<Block>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook: Option<HookAudit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<GoalEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent: Option<SubagentCatalog>,
    /// 压缩生命周期事件。失败也写在日志里，读的时候能看见“哪一段没压成”，
    /// 而不是以为历史被安静丢掉了。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compaction: Option<CompactionEvent>,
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
        self.append_event(JournalEvent {
            v: JOURNAL_VERSION,
            seq: 0,
            id: String::new(),
            ts: 0,
            run_id: run.id.clone(),
            kind: CHECKPOINT_KIND.to_string(),
            run: Some(run.clone()),
            text: None,
            block: None,
            hook: None,
            goal: None,
            subagent: None,
            compaction: None,
        })
    }

    /// 追加一条运行中插话。它不携带轨迹，只进入待投递队列；
    /// 下一次 checkpoint 之前没有被消费的插话会在恢复时重新投递。
    pub fn append_steer(&self, run_id: &str, text: &str) -> Result<u64, RunStoreError> {
        if run_id.trim().is_empty() {
            return Err(RunStoreError::InvalidId(run_id.to_string()));
        }
        if text.trim().is_empty() {
            return Err(RunStoreError::Journal("插话内容不能为空".into()));
        }
        self.append_event(JournalEvent {
            v: JOURNAL_VERSION,
            seq: 0,
            id: String::new(),
            ts: 0,
            run_id: run_id.to_string(),
            kind: STEER_KIND.to_string(),
            run: None,
            text: Some(text.to_string()),
            block: None,
            hook: None,
            goal: None,
            subagent: None,
            compaction: None,
        })
    }

    fn append_event(&self, mut event: JournalEvent) -> Result<u64, RunStoreError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        self.repair_partial_tail()?;
        let seq = self.last_seq()?.map_or(1, |seq| seq.saturating_add(1));
        event.v = JOURNAL_VERSION;
        event.seq = seq;
        event.id = uuid::Uuid::new_v4().to_string();
        event.ts = now_ms();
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
                    if event.kind != CHECKPOINT_KIND
                        && event.kind != STEER_KIND
                        && event.kind != CONTEXT_KIND
                        && event.kind != HOOK_KIND
                        && event.kind != GOAL_KIND
                        && event.kind != SUBAGENT_KIND
                        && event.kind != COMPACTION_KIND
                    {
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
        Ok(self
            .read_events()?
            .into_iter()
            .rev()
            .find_map(|event| event.run))
    }

    /// 按事件顺序投影出每个 checkpoint 的轨迹。用于审计和分支选择。
    pub fn project(&self) -> Result<Vec<AgentRun>, RunStoreError> {
        Ok(self
            .read_events()?
            .into_iter()
            .filter_map(|event| event.run)
            .collect())
    }

    /// 取 `seq <= at_seq` 的最后一份 checkpoint；`None` 表示取最新。
    /// 分支/回放只落在 checkpoint 上，不能切到半条事件里。
    pub fn checkpoint_at(&self, at_seq: Option<u64>) -> Result<Option<AgentRun>, RunStoreError> {
        let events = self.read_events()?;
        Ok(events
            .into_iter()
            .rev()
            .filter(|event| at_seq.is_none_or(|seq| event.seq <= seq))
            .find_map(|event| event.run))
    }

    /// 最后一份 checkpoint 之后还没有被消费的插话。恢复时重新注入，
    /// 已经跨过 checkpoint 的插话视为已投递，避免重复说两遍。
    pub fn pending_steers(&self) -> Result<Vec<String>, RunStoreError> {
        let events = self.read_events()?;
        let last_checkpoint = events.iter().rposition(|event| event.run.is_some());
        let start = last_checkpoint.map_or(0, |index| index + 1);
        Ok(events[start..]
            .iter()
            .filter(|event| event.kind == STEER_KIND)
            .filter_map(|event| event.text.clone())
            .collect())
    }

    /// 追加一条目标状态事件。`GoalEvent` 本身带完整快照，读取时不需要
    /// 按 rounds 逐条重放；`fold_goal` 只负责最后一条 created 胜出。
    pub fn append_goal(&self, run_id: &str, event: GoalEvent) -> Result<u64, RunStoreError> {
        if run_id.trim().is_empty() {
            return Err(RunStoreError::InvalidId(run_id.to_string()));
        }
        if !GOAL_KINDS.contains(&event.kind.as_str()) {
            return Err(RunStoreError::Journal(format!(
                "未知目标事件: {}",
                event.kind
            )));
        }
        if event.goal.id.trim().is_empty() {
            return Err(RunStoreError::Journal("目标 id 不能为空".into()));
        }
        self.append_event(JournalEvent {
            v: JOURNAL_VERSION,
            seq: 0,
            id: String::new(),
            ts: 0,
            run_id: run_id.to_string(),
            kind: GOAL_KIND.to_string(),
            run: None,
            text: None,
            block: None,
            hook: None,
            goal: Some(event),
            subagent: None,
            compaction: None,
        })
    }

    pub fn goal_events(&self) -> Result<Vec<GoalEvent>, RunStoreError> {
        Ok(self
            .read_events()?
            .into_iter()
            .filter_map(|event| event.goal)
            .collect())
    }

    pub fn goal_state(&self) -> Result<Option<Goal>, RunStoreError> {
        Ok(fold_goal(&self.goal_events()?))
    }

    /// 记下父代理给一个 child 分配的 sibling 名。名字和 child run id 一起
    /// 落盘，重启后不会把已经用过的 `agent-1` 再发一次。
    pub fn append_subagent(
        &self,
        run_id: &str,
        entry: SubagentCatalog,
    ) -> Result<u64, RunStoreError> {
        if run_id.trim().is_empty() {
            return Err(RunStoreError::InvalidId(run_id.to_string()));
        }
        if entry.name.trim().is_empty() || entry.child_run_id.trim().is_empty() {
            return Err(RunStoreError::Journal(
                "子代理目录项缺少名字或 child id".into(),
            ));
        }
        self.append_event(JournalEvent {
            v: JOURNAL_VERSION,
            seq: 0,
            id: String::new(),
            ts: 0,
            run_id: run_id.to_string(),
            kind: SUBAGENT_KIND.to_string(),
            run: None,
            text: None,
            block: None,
            hook: None,
            goal: None,
            subagent: Some(entry),
            compaction: None,
        })
    }

    pub fn subagent_catalog(&self) -> Result<Vec<SubagentCatalog>, RunStoreError> {
        Ok(self
            .read_events()?
            .into_iter()
            .filter_map(|event| event.subagent)
            .collect())
    }

    /// 追加一条压缩生命周期事件。四段都落盘：开始、摘要、结束、失败。
    pub fn append_compaction(
        &self,
        run_id: &str,
        at_step: usize,
        event: &CompactionEvent,
    ) -> Result<u64, RunStoreError> {
        if run_id.trim().is_empty() {
            return Err(RunStoreError::InvalidId(run_id.to_string()));
        }
        event
            .validate()
            .map_err(|error| RunStoreError::Journal(format!("压缩事件无效: {error}")))?;
        let mut stored = event.clone();
        stored.block_id = None;
        self.append_event(JournalEvent {
            v: JOURNAL_VERSION,
            seq: 0,
            id: String::new(),
            ts: 0,
            run_id: run_id.to_string(),
            kind: COMPACTION_KIND.to_string(),
            run: None,
            text: Some(format!("at_step={at_step}")),
            block: None,
            hook: None,
            goal: None,
            subagent: None,
            compaction: Some(stored),
        })
    }

    pub fn compaction_events(&self) -> Result<Vec<CompactionEvent>, RunStoreError> {
        Ok(self
            .read_events()?
            .into_iter()
            .filter_map(|event| event.compaction)
            .collect())
    }

    /// 从压缩事件重建“笔记 + 已压到第几步”。进程崩在摘要中途时，
    /// 只会看见 start 而没有 summary，这里自然回退到上一份笔记。
    pub fn context_progress(&self) -> Result<(Option<String>, usize), RunStoreError> {
        let mut note: Option<String> = None;
        let mut compacted = 0usize;
        for event in self.compaction_events()? {
            match event.phase.as_str() {
                COMPACTION_SUMMARY => {
                    let summary = event.summary.as_deref().unwrap_or_default();
                    note = Some(merge_notes(note.as_deref(), summary));
                    compacted = compacted.max(event.to_step);
                }
                COMPACTION_END => compacted = compacted.max(event.to_step),
                _ => {}
            }
        }
        Ok((note, compacted))
    }

    /// 从日志里重建压缩块登记簿。
    pub fn context_ledger(&self) -> Result<Ledger, RunStoreError> {
        let blocks = self
            .read_events()?
            .into_iter()
            .filter_map(|event| event.block)
            .collect::<Vec<_>>();
        Ok(Ledger::from_blocks(blocks)?)
    }

    /// 建立一个闭区间压缩块。`to` 必须已经落在日志末尾，不能把还没闭合的
    /// 未来记录先藏起来；块之间也不能重叠。
    pub fn append_context(
        &self,
        run_id: &str,
        from: u64,
        to: u64,
        summary: &str,
        messages: usize,
    ) -> Result<Block, RunStoreError> {
        if run_id.trim().is_empty() {
            return Err(RunStoreError::InvalidId(run_id.to_string()));
        }
        let last = self.last_seq()?.unwrap_or(0);
        if from == 0 || to < from || to > last {
            return Err(ContextError::BadRange(from, to).into());
        }
        let block = Block::new(from, to, summary, messages)?;
        let mut ledger = self.context_ledger()?;
        ledger.insert(block.clone())?;
        self.append_event(JournalEvent {
            v: JOURNAL_VERSION,
            seq: 0,
            id: String::new(),
            ts: 0,
            run_id: run_id.to_string(),
            kind: CONTEXT_KIND.to_string(),
            run: None,
            text: None,
            block: Some(block.clone()),
            hook: None,
            goal: None,
            subagent: None,
            compaction: None,
        })?;
        Ok(block)
    }

    /// 追加一条钩子审计。钩子只记录名字和相位；改写正文不进日志。
    pub fn append_hook(
        &self,
        run_id: &str,
        step: usize,
        phase: &str,
        hooks: &[String],
        outcome: &str,
    ) -> Result<u64, RunStoreError> {
        if run_id.trim().is_empty() {
            return Err(RunStoreError::InvalidId(run_id.to_string()));
        }
        if phase.trim().is_empty() {
            return Err(RunStoreError::Journal("钩子相位不能为空".into()));
        }
        if hooks.is_empty() {
            return Err(RunStoreError::Journal("钩子名不能为空".into()));
        }
        self.append_event(JournalEvent {
            v: JOURNAL_VERSION,
            seq: 0,
            id: String::new(),
            ts: 0,
            run_id: run_id.to_string(),
            kind: HOOK_KIND.to_string(),
            run: None,
            text: None,
            block: None,
            hook: Some(HookAudit {
                step,
                phase: phase.to_string(),
                hooks: hooks.to_vec(),
                outcome: outcome.to_string(),
            }),
            goal: None,
            subagent: None,
            compaction: None,
        })
    }

    /// 读出全部钩子审计，按日志顺序。运行详情和排障都从这里看。
    pub fn hook_audits(&self) -> Result<Vec<HookAudit>, RunStoreError> {
        Ok(self
            .read_events()?
            .into_iter()
            .filter_map(|event| event.hook)
            .collect())
    }

    pub fn context_block(&self, id: &str) -> Result<Option<Block>, RunStoreError> {
        Ok(self.context_ledger()?.get(id).cloned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goal::GoalStatus;
    use crate::{AgentStatus, AgentUsage};

    fn run(id: &str, answer: &str, started_at_ms: u64) -> AgentRun {
        AgentRun {
            id: id.into(),
            session_id: String::new(),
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
            context_note: None,
            compacted_steps: 0,
            child_usage: None,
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
    fn keeps_steers_until_the_next_checkpoint() {
        let root = root();
        let journal = RunJournal::new(&root, "run-1").unwrap();
        assert_eq!(journal.append(&run("run-1", "first", 10)).unwrap(), 1);
        assert_eq!(journal.append_steer("run-1", "先查北门").unwrap(), 2);
        assert_eq!(journal.append_steer("run-1", "别动南门").unwrap(), 3);
        assert_eq!(
            journal.pending_steers().unwrap(),
            vec!["先查北门".to_string(), "别动南门".to_string()]
        );
        assert_eq!(journal.append(&run("run-1", "second", 20)).unwrap(), 4);
        assert!(journal.pending_steers().unwrap().is_empty());
        assert_eq!(
            journal.last().unwrap().unwrap().answer.as_deref(),
            Some("second")
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn context_blocks_need_a_closed_non_overlapping_range() {
        let root = root();
        let journal = RunJournal::new(&root, "run-1").unwrap();
        journal.append(&run("run-1", "first", 10)).unwrap();
        journal.append(&run("run-1", "second", 20)).unwrap();
        let block = journal
            .append_context("run-1", 1, 2, "两拍：先掷骰再汇总", 2)
            .unwrap();
        assert_eq!(block.from, 1);
        assert_eq!(block.to, 2);
        let ledger = journal.context_ledger().unwrap();
        assert_eq!(ledger.len(), 1);
        assert_eq!(
            journal.context_block(&block.id).unwrap().unwrap().summary,
            "两拍：先掷骰再汇总"
        );
        assert_eq!(ledger.search("汇总").len(), 1);
        // 重叠区间和还没闭合的未来区间都拒绝。
        assert!(
            journal
                .append_context("run-1", 1, 2, "重复覆盖", 2)
                .is_err()
        );
        assert!(
            journal
                .append_context("run-1", 1, 9, "未来区间", 2)
                .is_err()
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn goals_fold_from_append_only_events() {
        let root = root();
        let journal = RunJournal::new(&root, "run-1").unwrap();
        journal.append(&run("run-1", "first", 10)).unwrap();
        let goal = Goal::new("goal-1", "把报告写完", 2).unwrap();
        journal
            .append_goal("run-1", GoalEvent::created(goal.clone()))
            .unwrap();
        journal
            .append_goal("run-1", GoalEvent::continued(goal.continued().unwrap()))
            .unwrap();
        let folded = journal.goal_state().unwrap().unwrap();
        assert_eq!(folded.rounds, 1);
        assert_eq!(folded.status, GoalStatus::Active);
        assert_eq!(journal.goal_events().unwrap().len(), 2);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn hooks_are_audited_without_bodies() {
        let root = root();
        let journal = RunJournal::new(&root, "run-1").unwrap();
        journal.append(&run("run-1", "first", 10)).unwrap();
        assert_eq!(
            journal
                .append_hook("run-1", 0, "post-tool", &["redactor".into()], "rewritten")
                .unwrap(),
            2
        );
        assert_eq!(
            journal
                .append_hook("run-1", 1, "pre-tool", &["guard".into()], "denied")
                .unwrap(),
            3
        );
        let audits = journal.hook_audits().unwrap();
        assert_eq!(audits.len(), 2);
        assert_eq!(audits[0].phase, "post-tool");
        assert_eq!(audits[0].hooks, vec!["redactor".to_string()]);
        assert_eq!(audits[1].outcome, "denied");
        // 钩子事件不参与 checkpoint 投影。
        assert_eq!(journal.project().unwrap().len(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn compactions_fold_into_one_note() {
        let root = root();
        let journal = RunJournal::new(&root, "run-1").unwrap();
        journal.append(&run("run-1", "first", 10)).unwrap();
        journal
            .append_compaction("run-1", 3, &CompactionEvent::start(0, 3))
            .unwrap();
        journal
            .append_compaction(
                "run-1",
                3,
                &CompactionEvent::summary(0, 3, "前三步查过北门，门锁着"),
            )
            .unwrap();
        journal
            .append_compaction("run-1", 3, &CompactionEvent::end(0, 3, None))
            .unwrap();
        journal
            .append_compaction("run-1", 6, &CompactionEvent::failed(3, 6, "摘要超时"))
            .unwrap();
        let (note, compacted) = journal.context_progress().unwrap();
        assert_eq!(compacted, 3);
        assert!(note.unwrap().contains("北门"));
        let events = journal.compaction_events().unwrap();
        assert_eq!(events.len(), 4);
        assert_eq!(events[3].phase, "summary-error");
        // 压缩事件不参与 checkpoint 投影。
        assert_eq!(journal.project().unwrap().len(), 1);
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
            kind: CHECKPOINT_KIND.into(),
            run: Some(run("run-1", "x", 1)),
            text: None,
            block: None,
            hook: None,
            goal: None,
            subagent: None,
            compaction: None,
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
            kind: CHECKPOINT_KIND.into(),
            run: Some(run("run-1", "x", 1)),
            text: None,
            block: None,
            hook: None,
            goal: None,
            subagent: None,
            compaction: None,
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
