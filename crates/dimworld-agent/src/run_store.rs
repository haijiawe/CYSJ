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
        let limit = limit.clamp(1, 100);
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
        runs.sort_by(|a, b| {
            b.started_at_ms
                .cmp(&a.started_at_ms)
                .then_with(|| b.finished_at_ms.cmp(&a.finished_at_ms))
        });
        runs.truncate(limit);
        Ok(runs)
    }
}
