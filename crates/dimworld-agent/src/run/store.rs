//! 运行轨迹落盘。一个 run 一个 JSON 文件，目录由调用方决定。
//!
//! 这一层只依赖 `AgentRun` 和标准库，不把存储路径、HTTP 或角色扮演业务带进来。

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::AgentRun;

#[derive(Debug, Error)]
pub enum RunStoreError {
    #[error("运行轨迹读写失败: {0}")]
    Io(#[from] std::io::Error),
    #[error("运行轨迹 JSON 无效: {0}")]
    Json(#[from] serde_json::Error),
    #[error("非法 run id: {0}")]
    InvalidId(String),
}

/// 文件型运行轨迹存储。
///
/// 目录布局：`<root>/<run-id>.json`。写入先落 `.json.tmp` 再 rename，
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
        Ok(())
    }

    pub fn get(&self, id: &str) -> Result<Option<AgentRun>, RunStoreError> {
        let path = self.path_for(id)?;
        match fs::read(&path) {
            Ok(data) => Ok(Some(serde_json::from_slice(&data)?)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err.into()),
        }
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

    /// 删除一份运行轨迹；返回是否真的存在并删除。
    pub fn delete(&self, id: &str) -> Result<bool, RunStoreError> {
        let path = self.path_for(id)?;
        let temp = self.root.join(format!("{}.json.tmp", id));
        if temp.exists() {
            fs::remove_file(temp)?;
        }
        match fs::remove_file(path) {
            Ok(()) => Ok(true),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(err) => Err(err.into()),
        }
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
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) => {
                    tracing::warn!(error = %err, "跳过无法读取的 agent run 目录项");
                    continue;
                }
            };
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let data = match fs::read(&path) {
                Ok(data) => data,
                Err(err) => {
                    tracing::warn!(path = %path.display(), error = %err, "跳过无法读取的 agent run");
                    continue;
                }
            };
            match serde_json::from_slice::<AgentRun>(&data) {
                Ok(run) => runs.push(run),
                Err(err) => {
                    tracing::warn!(path = %path.display(), error = %err, "跳过损坏的 agent run");
                }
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
        }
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
}
