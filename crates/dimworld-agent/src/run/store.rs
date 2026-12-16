//! 运行轨迹落盘。一个 run 一个 JSON 文件，目录由调用方决定。
//!
//! 这一层只依赖 `AgentRun` 和标准库，不把存储路径、HTTP 或角色扮演业务带进来。

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;
use thiserror::Error;

use crate::context::ContextError;
use crate::run_journal::RunJournal;
use crate::{AgentRun, AgentStatus, now_ms};

#[derive(Debug, Error)]
pub enum RunStoreError {
    #[error("运行轨迹读写失败: {0}")]
    Io(#[from] std::io::Error),
    #[error("运行轨迹 JSON 无效: {0}")]
    Json(#[from] serde_json::Error),
    #[error("运行日志版本不支持: {0}")]
    JournalVersion(u32),
    #[error("运行日志损坏: {0}")]
    Journal(String),
    #[error("非法 run id: {0}")]
    InvalidId(String),
    #[error("目标 run 已存在: {0}")]
    AlreadyExists(String),
    #[error("run {0} 没有可用的 checkpoint")]
    NoCheckpoint(String),
    #[error("上下文块非法: {0}")]
    Context(#[from] ContextError),
}

/// 文件型运行轨迹存储。
///
/// 目录布局：`<root>/<run-id>.json`。写入先落 `.json.tmp` 再 rename，
/// 一次运行检索命中的字段片段。
#[derive(Debug, Clone, Serialize)]
pub struct RunMatch {
    /// `goal` / `answer` / `thought` / `action` / `observation` / `error`。
    pub field: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<usize>,
    pub excerpt: String,
}

/// 一条命中的运行。只带摘要字段，不把整份轨迹塞回列表。
#[derive(Debug, Clone, Serialize)]
pub struct RunSearchHit {
    pub id: String,
    pub goal: String,
    pub status: AgentStatus,
    pub started_at_ms: u64,
    pub finished_at_ms: u64,
    pub matches: Vec<RunMatch>,
}

/// 取命中位置前后各 60 个字符。按字符而不是字节切，避免把中文劈开。
fn excerpt(text: &str, needle: &str) -> Option<String> {
    let needle_lower = needle.to_lowercase();
    let mut folded = String::new();
    let mut origin = Vec::new();
    for (char_index, ch) in text.chars().enumerate() {
        for lower in ch.to_lowercase() {
            folded.push(lower);
            origin.push(char_index);
        }
    }
    let byte_index = folded.find(&needle_lower)?;
    let folded_char_index = folded[..byte_index].chars().count();
    let hit_char = origin.get(folded_char_index).copied()?;
    let start = hit_char.saturating_sub(60);
    let end = hit_char + needle.chars().count() + 120;
    let chars: Vec<char> = text.chars().collect();
    let from = start.min(chars.len());
    let to = end.min(chars.len());
    let mut snippet: String = chars[from..to].iter().collect();
    if from > 0 {
        snippet.insert(0, '…');
    }
    if to < chars.len() {
        snippet.push('…');
    }
    Some(snippet)
}

/// 避免进程中断留下半份 JSON。
#[derive(Debug, Clone)]
pub struct FileAgentRunStore {
    root: PathBuf,
}

impl FileAgentRunStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 只允许 UUID 或同类安全 id，避免 `../` 逃出 root。
    fn path_for(&self, id: &str) -> Result<PathBuf, RunStoreError> {
        if id.is_empty()
            || id.len() > 128
            || !id
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
        {
            return Err(RunStoreError::InvalidId(id.to_string()));
        }
        Ok(self.root.join(format!("{id}.json")))
    }

    /// 取得同一 run 的只追加日志；它和 JSON 快照共享同一个 id 空间。
    pub fn journal_for(&self, id: &str) -> Result<RunJournal, RunStoreError> {
        RunJournal::new(&self.root, id)
    }

    pub fn save(&self, run: &AgentRun) -> Result<(), RunStoreError> {
        fs::create_dir_all(&self.root)?;
        let path = self.path_for(&run.id)?;
        let temp = self.root.join(format!("{}.json.tmp", run.id));
        let data = serde_json::to_vec_pretty(run)?;
        let mut file = fs::File::create(&temp)?;
        file.write_all(&data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, &path)?;
        // JSON 是快照，JSONL 是审计与恢复日志；两边的最后一份 checkpoint
        // 必须同时存在，不能只留下一个读得懂、另一个丢失的 run。
        self.journal_for(&run.id)?.append(run)?;
        Ok(())
    }

    pub fn get(&self, id: &str) -> Result<Option<AgentRun>, RunStoreError> {
        let path = self.path_for(id)?;
        let snapshot = match fs::read(&path) {
            Ok(data) => match serde_json::from_slice::<AgentRun>(&data) {
                Ok(run) => Some(run),
                Err(err) => {
                    // 快照坏了，日志里还有最后一份 checkpoint；先恢复，再报告
                    // 日志自己的错误，不要用一个旧 JSON 把整次运行判死。
                    tracing::warn!(id, error = %err, "运行轨迹 JSON 损坏，尝试从日志恢复");
                    match self.journal_for(id)?.last() {
                        Ok(Some(run)) => return Ok(Some(run)),
                        Ok(None) => return Err(err.into()),
                        Err(journal_err) => return Err(journal_err),
                    }
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
            Err(err) => return Err(err.into()),
        };
        if snapshot.is_some() {
            return Ok(snapshot);
        }
        // JSON 丢了，但日志还在：从最后一条 checkpoint 恢复。
        self.journal_for(id)?.last()
    }

    /// 从已有 run 的某个 checkpoint 分叉出一条新的 running 轨迹。
    ///
    /// `at_seq` 为空取最新；分支保留到该 checkpoint 为止的步骤、用量和预算，
    /// 但换新 id、清掉最终答案，变成可以从这里继续跑的新 run。
    pub fn fork(
        &self,
        source_id: &str,
        new_id: &str,
        at_seq: Option<u64>,
    ) -> Result<AgentRun, RunStoreError> {
        self.path_for(new_id)?;
        if source_id == new_id || self.get(new_id)?.is_some() {
            return Err(RunStoreError::AlreadyExists(new_id.to_string()));
        }
        let source = self.journal_for(source_id)?;
        let Some(mut run) = source.checkpoint_at(at_seq)? else {
            return Err(RunStoreError::NoCheckpoint(source_id.to_string()));
        };
        run.id = new_id.to_string();
        // 分叉出来的是同一段对话的另一条执行线，会话跟着走；
        // 旧轨迹没有 session_id，按源 run 的 id 兜底。
        if run.session_id.is_empty() {
            run.session_id = source_id.to_string();
        }
        run.status = AgentStatus::Running;
        run.answer = None;
        run.error = None;
        run.started_at_ms = now_ms();
        run.finished_at_ms = 0;
        self.save(&run)?;
        Ok(run)
    }

    /// 按开始时间倒序返回；坏文件跳过并告警，不让一条脏数据拖垮列表。
    pub fn list(&self, limit: usize) -> Result<Vec<AgentRun>, RunStoreError> {
        self.list_page(limit, 0)
    }

    /// 分页读取。`offset` 按“已经跳过的运行条数”计算，便于前端
    /// 用“加载更多”而不是把 limit 越调越大。
    pub fn list_page(&self, limit: usize, offset: usize) -> Result<Vec<AgentRun>, RunStoreError> {
        let limit = limit.clamp(1, 100);
        let mut runs = self.read_all()?;
        runs.sort_by(|a, b| {
            b.started_at_ms
                .cmp(&a.started_at_ms)
                .then_with(|| b.finished_at_ms.cmp(&a.finished_at_ms))
        });
        Ok(runs.into_iter().skip(offset).take(limit).collect())
    }

    pub fn count(&self) -> Result<usize, RunStoreError> {
        Ok(self.read_all()?.len())
    }

    /// 同一段对话里的全部执行线（正常一条，分叉后会多几条），按开始时间倒序。
    /// 旧轨迹没有 `session_id`，按 run id 计入自己的会话。
    pub fn runs_in_session(
        &self,
        session_id: &str,
        limit: usize,
    ) -> Result<Vec<AgentRun>, RunStoreError> {
        let wanted = session_id.trim();
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let limit = limit.clamp(1, 100);
        let mut runs: Vec<AgentRun> = self
            .read_all()?
            .into_iter()
            .filter(|run| run.session() == wanted)
            .collect();
        runs.sort_by(|a, b| {
            b.started_at_ms
                .cmp(&a.started_at_ms)
                .then_with(|| b.finished_at_ms.cmp(&a.finished_at_ms))
        });
        runs.truncate(limit);
        Ok(runs)
    }

    /// 在目标、答复和每一步的思考/动作/观察里做大小写不敏感的子串搜索。
    /// 一次读盘扫完，避免分页接口被当成搜索引擎反复全量重读。
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<RunSearchHit>, RunStoreError> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(Vec::new());
        }
        let limit = limit.clamp(1, 50);
        let mut runs = self.read_all()?;
        runs.sort_by_key(|a| std::cmp::Reverse(a.started_at_ms));
        let mut hits = Vec::new();
        for run in runs {
            let mut matches = Vec::new();
            if let Some(excerpt) = excerpt(&run.goal, &needle) {
                matches.push(RunMatch {
                    field: "goal".into(),
                    step: None,
                    excerpt,
                });
            }
            if let Some(answer) = run.answer.as_deref()
                && let Some(excerpt) = excerpt(answer, &needle)
            {
                matches.push(RunMatch {
                    field: "answer".into(),
                    step: None,
                    excerpt,
                });
            }
            for step in &run.steps {
                let mut fields = Vec::new();
                if let Some(thought) = step.thought.as_deref() {
                    fields.push(("thought", thought.to_string()));
                }
                fields.push((
                    "action",
                    serde_json::to_string(&step.action).unwrap_or_default(),
                ));
                if let Some(observation) = step.observation.as_ref() {
                    fields.push(("observation", observation.to_string()));
                }
                if let Some(error) = step.error.as_deref() {
                    fields.push(("error", error.to_string()));
                }
                for (field, text) in fields {
                    if let Some(excerpt) = excerpt(&text, &needle) {
                        matches.push(RunMatch {
                            field: field.into(),
                            step: Some(step.index),
                            excerpt,
                        });
                        if matches.len() >= 6 {
                            break;
                        }
                    }
                }
                if matches.len() >= 6 {
                    break;
                }
            }
            if !matches.is_empty() {
                hits.push(RunSearchHit {
                    id: run.id,
                    goal: run.goal,
                    status: run.status,
                    started_at_ms: run.started_at_ms,
                    finished_at_ms: run.finished_at_ms,
                    matches,
                });
                if hits.len() >= limit {
                    break;
                }
            }
        }
        Ok(hits)
    }

    /// 删除一份运行轨迹；JSON 快照和 JSONL 日志一起删。返回是否真的存在并删除。
    pub fn delete(&self, id: &str) -> Result<bool, RunStoreError> {
        let path = self.path_for(id)?;
        let journal_path = self.journal_for(id)?.path().to_path_buf();
        let temp = self.root.join(format!("{}.json.tmp", id));
        if temp.exists() {
            fs::remove_file(temp)?;
        }
        let mut removed = false;
        match fs::remove_file(path) {
            Ok(()) => removed = true,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        match fs::remove_file(journal_path) {
            Ok(()) => removed = true,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        Ok(removed)
    }

    /// 只保留最近 `keep` 条已结束运行；运行中的文件不删。
    /// 返回删除条数。`keep == 0` 表示不清理。
    pub fn prune(&self, keep: usize) -> Result<usize, RunStoreError> {
        if keep == 0 {
            return Ok(0);
        }
        let mut runs = self.read_all()?;
        runs.sort_by(|a, b| {
            b.started_at_ms
                .cmp(&a.started_at_ms)
                .then_with(|| b.finished_at_ms.cmp(&a.finished_at_ms))
        });
        let mut removed = 0;
        for run in runs
            .into_iter()
            .filter(|run| !run.status.is_running())
            .skip(keep)
        {
            if self.delete(&run.id)? {
                removed += 1;
            }
        }
        Ok(removed)
    }

    fn read_all(&self) -> Result<Vec<AgentRun>, RunStoreError> {
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };
        let mut runs = Vec::new();
        let mut seen = BTreeSet::new();
        let mut journal_ids = BTreeSet::new();
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) => {
                    tracing::warn!(error = %err, "跳过无法读取的 agent run 目录项");
                    continue;
                }
            };
            let path = entry.path();
            let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
                continue;
            };
            if ext != "json" && ext != "jsonl" {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if ext == "jsonl" {
                journal_ids.insert(id.to_string());
                continue;
            }
            let data = match fs::read(&path) {
                Ok(data) => data,
                Err(err) => {
                    tracing::warn!(path = %path.display(), error = %err, "跳过无法读取的 agent run");
                    journal_ids.insert(id.to_string());
                    continue;
                }
            };
            match serde_json::from_slice::<AgentRun>(&data) {
                Ok(run) => {
                    if seen.insert(run.id.clone()) {
                        runs.push(run);
                    }
                }
                Err(err) => {
                    tracing::warn!(path = %path.display(), error = %err, "跳过损坏的 agent run，尝试从日志恢复");
                    journal_ids.insert(id.to_string());
                }
            }
        }
        // 只有 JSON 丢失/损坏、但有 JSONL 日志的 run，仍然要出现在列表里。
        for id in journal_ids {
            if seen.contains(&id) {
                continue;
            }
            match self.get(&id) {
                Ok(Some(run)) => {
                    if seen.insert(run.id.clone()) {
                        runs.push(run);
                    }
                }
                Ok(None) => {}
                Err(err) => tracing::warn!(id = %id, error = %err, "跳过无法恢复的 agent run 日志"),
            }
        }
        Ok(runs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AgentStatus, AgentUsage};

    fn run(id: &str, started_at_ms: u64, status: AgentStatus) -> AgentRun {
        AgentRun {
            id: id.into(),
            session_id: String::new(),
            goal: format!("goal-{id}"),
            status,
            answer: None,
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

    #[test]
    fn excerpt_handles_expanding_lowercase_characters() {
        let text = format!("{}İ{}", "前文".repeat(40), "中文轨迹片段".repeat(30));
        let result = excerpt(&text, "中文").expect("应命中");
        assert!(result.contains("中文轨迹片段"));
        assert!(result.starts_with('…'));
    }

    #[test]
    fn session_id_survives_fork_and_groups_runs() {
        let root = std::env::temp_dir().join(format!("dimworld-session-{}", uuid::Uuid::new_v4()));
        let store = FileAgentRunStore::new(&root);
        let mut source = run("session-source", 1, AgentStatus::Completed);
        source.session_id = "session-a".into();
        store.save(&source).unwrap();

        let forked = store
            .fork("session-source", "session-forked", None)
            .unwrap();
        assert_eq!(forked.session(), "session-a");
        assert_eq!(forked.id, "session-forked");

        // 老轨迹没有 session_id：session() 回退成 run id，只算自己一段。
        let legacy = run("legacy-run", 2, AgentStatus::Completed);
        store.save(&legacy).unwrap();
        assert_eq!(legacy.session(), "legacy-run");
        assert_eq!(store.runs_in_session("legacy-run", 10).unwrap().len(), 1);

        let grouped = store.runs_in_session("session-a", 10).unwrap();
        assert_eq!(grouped.len(), 2, "源和分叉应归在同一段会话");
        assert!(grouped.iter().all(|item| item.session() == "session-a"));
        assert!(store.runs_in_session("  ", 10).unwrap().is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn pages_deletes_and_prunes_runs() {
        let root = std::env::temp_dir().join(format!("dimworld-runs-{}", uuid::Uuid::new_v4()));
        let store = FileAgentRunStore::new(&root);
        for (id, ts, status) in [
            ("older", 10, AgentStatus::Completed),
            ("middle", 20, AgentStatus::Failed),
            ("newer", 30, AgentStatus::Completed),
            ("active", 40, AgentStatus::Running),
        ] {
            store.save(&run(id, ts, status)).unwrap();
        }
        assert_eq!(store.count().unwrap(), 4);
        let page = store.list_page(1, 1).unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].id, "newer");
        assert!(store.delete("middle").unwrap());
        assert!(!store.delete("middle").unwrap());
        assert_eq!(store.count().unwrap(), 3);
        // active 是 running，不参与清理；其余按时间保留最近 1 条。
        assert_eq!(store.prune(1).unwrap(), 1);
        assert_eq!(store.count().unwrap(), 2);
        assert!(store.get("newer").unwrap().is_some());
        assert!(store.get("active").unwrap().is_some());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn journal_recovers_a_missing_or_corrupt_snapshot() {
        let root =
            std::env::temp_dir().join(format!("dimworld-journal-store-{}", uuid::Uuid::new_v4()));
        let store = FileAgentRunStore::new(&root);
        let run = run("recover", 10, AgentStatus::Completed);
        store.save(&run).unwrap();
        let json = root.join("recover.json");
        let journal = store.journal_for("recover").unwrap();
        assert_eq!(journal.read_events().unwrap().len(), 1);

        std::fs::remove_file(&json).unwrap();
        assert_eq!(store.get("recover").unwrap().unwrap().id, "recover");
        assert_eq!(store.list(10).unwrap().len(), 1);

        std::fs::write(&json, b"{broken").unwrap();
        assert_eq!(store.get("recover").unwrap().unwrap().id, "recover");

        assert!(store.delete("recover").unwrap());
        assert!(!journal.path().exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn forks_a_run_at_its_last_checkpoint() {
        let root = std::env::temp_dir().join(format!("dimworld-fork-{}", uuid::Uuid::new_v4()));
        let store = FileAgentRunStore::new(&root);
        let source = run("source", 10, AgentStatus::Completed);
        store.save(&source).unwrap();

        let branch = store.fork("source", "branch", None).unwrap();
        assert_eq!(branch.id, "branch");
        assert_eq!(branch.status, AgentStatus::Running);
        assert!(branch.answer.is_none());
        assert_eq!(branch.steps.len(), source.steps.len());
        assert_eq!(
            store.get("branch").unwrap().unwrap().status,
            AgentStatus::Running
        );
        assert_eq!(
            store
                .journal_for("branch")
                .unwrap()
                .read_events()
                .unwrap()
                .len(),
            1
        );
        assert!(matches!(
            store.fork("source", "branch", None),
            Err(RunStoreError::AlreadyExists(id)) if id == "branch"
        ));
        assert!(store.delete("branch").unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }
}
