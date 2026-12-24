//! 后台作业（D08）。
//!
//! `shell.run` 会一直占着一次工具调用等命令结束；编译一次项目几分钟，模型就
//! 只能干等。这里把“起一个长命令”拆成四件事：起、看、读日志、停。
//!
//! 作业存在系统临时目录下，进程退出后文件还在，但负责回收退出码的观察任务
//! 没了；重启后这类记录会被标成 `orphaned`，不假装还在跑。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};

use dimworld_agent::{Tool, ToolCapability, ToolContext, ToolError, ToolPermission, ToolSpec};

use crate::agent_general::{Workspace, terminate_process_tree_blocking, validate_command};

fn children() -> &'static Mutex<HashMap<String, Child>> {
    static CHILDREN: OnceLock<Mutex<HashMap<String, Child>>> = OnceLock::new();
    CHILDREN.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or_default()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobRecord {
    pub id: String,
    pub command: String,
    pub cwd: String,
    pub pid: u32,
    /// running / exited / failed / stopped / orphaned
    pub status: String,
    pub exit_code: Option<i32>,
    pub started_at_ms: u64,
    pub finished_at_ms: Option<u64>,
    pub log_path: String,
}

fn job_dir(root: &Path) -> PathBuf {
    root.join("jobs")
}

fn record_path(root: &Path, id: &str) -> PathBuf {
    job_dir(root).join(format!("{id}.json"))
}

fn write_record(root: &Path, record: &JobRecord) -> Result<(), ToolError> {
    std::fs::create_dir_all(job_dir(root))
        .map_err(|err| ToolError::Failed(format!("创建作业目录失败: {err}")))?;
    let text = serde_json::to_string_pretty(record)
        .map_err(|err| ToolError::Failed(format!("序列化作业失败: {err}")))?;
    std::fs::write(record_path(root, &record.id), text)
        .map_err(|err| ToolError::Failed(format!("写入作业记录失败: {err}")))
}

fn read_record(root: &Path, id: &str) -> Result<JobRecord, ToolError> {
    let text = std::fs::read_to_string(record_path(root, id))
        .map_err(|err| ToolError::Failed(format!("读取作业 {id} 失败: {err}")))?;
    serde_json::from_str(&text).map_err(|err| ToolError::Failed(format!("作业记录损坏: {err}")))
}

fn update_status(root: &Path, id: &str, status: &str, exit_code: Option<i32>) {
    if let Ok(mut record) = read_record(root, id) {
        record.status = status.to_string();
        record.exit_code = exit_code;
        record.finished_at_ms = Some(now_ms());
        let _ = write_record(root, &record);
    }
}

pub struct JobManager {
    root: PathBuf,
    workspace: Workspace,
}

impl JobManager {
    pub fn new(root: PathBuf, workspace: Workspace) -> Self {
        Self { root, workspace }
    }

    fn known(&self, id: &str) -> bool {
        let guard = match children().lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.contains_key(id)
    }

    /// 收掉已经退出的子进程，把真实退出码写回记录。返回最终记录，
    /// 还在跑或不在本进程的作业表里时返回 None。
    fn poll_finished(&self, id: &str) -> Option<JobRecord> {
        let mut guard = match children().lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let child = guard.get_mut(id)?;
        match child.try_wait() {
            Ok(None) => None,
            Ok(Some(status)) => {
                let code = status.code();
                guard.remove(id);
                drop(guard);
                let label = if status.success() { "exited" } else { "failed" };
                update_status(&self.root, id, label, code);
                read_record(&self.root, id).ok()
            }
            Err(_) => {
                guard.remove(id);
                drop(guard);
                update_status(&self.root, id, "failed", None);
                read_record(&self.root, id).ok()
            }
        }
    }

    pub async fn start(&self, command: &str, cwd: &str) -> Result<JobRecord, ToolError> {
        validate_command(command)?;
        if command.chars().count() > 4_000 {
            return Err(ToolError::InvalidArguments("command 最多 4000 字".into()));
        }
        let dir = self.workspace.resolve(cwd, false)?;
        let metadata = tokio::fs::metadata(&dir)
            .await
            .map_err(|err| ToolError::Failed(format!("读取工作目录失败: {err}")))?;
        if !metadata.is_dir() {
            return Err(ToolError::InvalidArguments("cwd 不是目录".into()));
        }
        std::fs::create_dir_all(job_dir(&self.root))
            .map_err(|err| ToolError::Failed(format!("创建作业目录失败: {err}")))?;
        let id = uuid::Uuid::new_v4().to_string();
        let log_path = job_dir(&self.root).join(format!("{id}.log"));
        let log = std::fs::File::create(&log_path)
            .map_err(|err| ToolError::Failed(format!("创建日志失败: {err}")))?;
        let log_err = log
            .try_clone()
            .map_err(|err| ToolError::Failed(format!("复制日志句柄失败: {err}")))?;

        #[cfg(windows)]
        let mut process = {
            let shell = std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into());
            let mut process = Command::new(shell);
            process
                .arg("/D")
                .arg("/S")
                .arg("/C")
                .arg(format!("chcp 65001>nul & {command}"));
            process
        };
        #[cfg(not(windows))]
        let mut process = {
            let mut process = Command::new("/bin/sh");
            process.arg("-c").arg(command);
            process
        };

        process
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(log_err));
        #[cfg(windows)]
        {
            // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP：不开窗，也让停止更可控。
            process.creation_flags(0x0800_0000 | 0x0000_0200);
        }
        let child = process
            .spawn()
            .map_err(|err| ToolError::Failed(format!("启动作业失败: {err}")))?;
        let pid = child.id().unwrap_or_default();
        let record = JobRecord {
            id: id.clone(),
            command: command.to_string(),
            cwd: cwd.to_string(),
            pid,
            status: "running".into(),
            exit_code: None,
            started_at_ms: now_ms(),
            finished_at_ms: None,
            log_path: log_path.display().to_string(),
        };
        write_record(&self.root, &record)?;
        let mut guard = match children().lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.insert(id.clone(), child);
        drop(guard);
        // 子进程退出后要有人收尸，否则记录会一直停在 running，或者被误判成
        // orphaned。观察任务只做这一件事，作业本身不依赖调用方继续轮询。
        let manager = JobManager::new(self.root.clone(), self.workspace.clone());
        let watched = id.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                if manager.poll_finished(&watched).is_some() {
                    break;
                }
                if !manager.known(&watched) {
                    break;
                }
            }
        });
        Ok(record)
    }

    pub fn status(&self, id: &str) -> Result<JobRecord, ToolError> {
        let mut record = read_record(&self.root, id)?;
        if record.status == "running" {
            if let Some(finished) = self.poll_finished(id) {
                return Ok(finished);
            }
            if !self.known(id) {
                // 本进程里没有这个子进程句柄：要么是重启前留下的，要么它早退出了。
                // 不能假装它还在跑。
                record.status = "orphaned".into();
                record.finished_at_ms = Some(now_ms());
                let _ = write_record(&self.root, &record);
            }
        }
        Ok(record)
    }

    pub async fn logs(
        &self,
        id: &str,
        tail_bytes: usize,
    ) -> Result<(JobRecord, String), ToolError> {
        let record = self.status(id)?;
        let mut file = tokio::fs::File::open(&record.log_path)
            .await
            .map_err(|err| ToolError::Failed(format!("读取日志失败: {err}")))?;
        let length = file
            .metadata()
            .await
            .map(|metadata| metadata.len())
            .unwrap_or_default();
        let skip = length.saturating_sub(tail_bytes as u64);
        if skip > 0 {
            use tokio::io::AsyncSeekExt;
            file.seek(std::io::SeekFrom::Start(skip))
                .await
                .map_err(|err| ToolError::Failed(format!("定位日志失败: {err}")))?;
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)
            .await
            .map_err(|err| ToolError::Failed(format!("读日志失败: {err}")))?;
        let text = String::from_utf8_lossy(&bytes).to_string();
        Ok((record, text))
    }

    pub fn stop(&self, id: &str) -> Result<JobRecord, ToolError> {
        let mut guard = match children().lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(mut child) = guard.remove(id) {
            if let Some(pid) = child.id() {
                terminate_process_tree_blocking(pid);
            }
            let _ = child.start_kill();
            drop(child);
            update_status(&self.root, id, "stopped", None);
        }
        drop(guard);
        read_record(&self.root, id)
    }
}

pub struct JobStartTool {
    pub root: PathBuf,
    pub workspace: Workspace,
}

#[async_trait]
impl Tool for JobStartTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "job.start",
            "把一条长命令放到后台跑，立刻返回作业 id；随后用 job.status / job.logs 查，不用一直等。适合编译、全量测试、长脚本。需要 allow_write、process 和 filesystem 能力，并逐次审批。",
            json!({
                "type": "object",
                "properties": {
                    "command": {"type": "string", "description": "要执行的命令，最多 4000 字"},
                    "cwd": {"type": "string", "description": "工作区相对目录，默认 ."}
                },
                "required": ["command"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![ToolCapability::Process, ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let command = arguments
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::InvalidArguments("缺少 command".into()))?;
        let cwd = arguments.get("cwd").and_then(Value::as_str).unwrap_or(".");
        let manager = JobManager::new(self.root.clone(), self.workspace.clone());
        let record = manager.start(command, cwd).await?;
        Ok(json!({
            "id": record.id,
            "pid": record.pid,
            "status": record.status,
            "log_path": record.log_path,
            "hint": "用 job.status 看状态，job.logs 读输出，job.stop 停止",
        }))
    }
}

pub struct JobStatusTool {
    pub root: PathBuf,
    pub workspace: Workspace,
}

#[async_trait]
impl Tool for JobStatusTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read(
            "job.status",
            "查一个后台作业的状态：running / exited / failed / stopped / orphaned，以及退出码。",
            json!({
                "type": "object",
                "properties": {"id": {"type": "string", "description": "作业 id"}},
                "required": ["id"]
            }),
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let id = arguments
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::InvalidArguments("缺少 id".into()))?;
        let manager = JobManager::new(self.root.clone(), self.workspace.clone());
        let record = manager.status(id)?;
        Ok(serde_json::to_value(record)
            .map_err(|err| ToolError::Failed(format!("序列化作业失败: {err}")))?)
    }
}

pub struct JobLogsTool {
    pub root: PathBuf,
    pub workspace: Workspace,
}

#[async_trait]
impl Tool for JobLogsTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read(
            "job.logs",
            "读后台作业日志的尾部。默认最后 8000 字，最多 32000 字。",
            json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "作业 id"},
                    "tail_chars": {"type": "integer", "minimum": 1000, "maximum": 32000}
                },
                "required": ["id"]
            }),
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let id = arguments
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::InvalidArguments("缺少 id".into()))?;
        let tail = arguments
            .get("tail_chars")
            .and_then(Value::as_u64)
            .unwrap_or(8_000)
            .clamp(1_000, 32_000) as usize;
        let manager = JobManager::new(self.root.clone(), self.workspace.clone());
        let (record, text) = manager.logs(id, tail * 4).await?;
        Ok(json!({
            "id": record.id,
            "status": record.status,
            "exit_code": record.exit_code,
            "log": text,
        }))
    }
}

pub struct JobStopTool {
    pub root: PathBuf,
    pub workspace: Workspace,
}

#[async_trait]
impl Tool for JobStopTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "job.stop",
            "停止一个还在跑的后台作业。需要 allow_write 与 process 能力，并逐次审批。",
            json!({
                "type": "object",
                "properties": {"id": {"type": "string", "description": "作业 id"}},
                "required": ["id"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![ToolCapability::Process])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let id = arguments
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::InvalidArguments("缺少 id".into()))?;
        let manager = JobManager::new(self.root.clone(), self.workspace.clone());
        let record = manager.stop(id)?;
        Ok(json!({"id": record.id, "status": record.status}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(tag: &str) -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!(
            "dimworld-jobs-test-{tag}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let workspace = base.join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        (base.join("data"), workspace)
    }

    #[tokio::test]
    async fn start_then_status_and_logs() {
        let (root, workspace) = temp_workspace("echo");
        let manager = JobManager::new(root, Workspace::new(workspace).unwrap());
        let record = manager.start("echo job-hello", ".").await.unwrap();
        assert!(!record.id.is_empty());
        let mut status = "running".to_string();
        for _ in 0..50 {
            let current = manager.status(&record.id).unwrap();
            status = current.status.clone();
            if status != "running" {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert_eq!(status, "exited");
        let (_, log) = manager.logs(&record.id, 8_000).await.unwrap();
        assert!(log.contains("job-hello"), "日志里应有输出: {log}");
    }

    #[tokio::test]
    async fn stop_marks_job_stopped() {
        let (root, workspace) = temp_workspace("stop");
        let manager = JobManager::new(root, Workspace::new(workspace).unwrap());
        let command = if cfg!(windows) {
            "ping -n 30 127.0.0.1"
        } else {
            "sleep 30"
        };
        let record = manager.start(command, ".").await.unwrap();
        let stopped = manager.stop(&record.id).unwrap();
        assert_eq!(stopped.status, "stopped");
    }
}
