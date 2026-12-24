//! 命令执行工具与受限输出。

use super::net::*;
use super::policy::*;
use super::util::*;
use super::workspace::*;
use super::*;

pub(super) struct ShellRunTool {
    pub(super) workspace: Workspace,
}

#[async_trait]
impl Tool for ShellRunTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "shell.run",
            "在 Agent 工作区执行一条 shell 命令，返回退出码和截断后的 stdout/stderr。命令执行需要 allow_write、process 和 filesystem 能力，并逐次审批。这是命令文本边界与审批门控，不是操作系统级文件/网络沙箱；超时会回收整棵子进程树。",
            json!({
                "type": "object",
                "properties": {
                    "command": {"type": "string", "description": "要执行的命令，最多 4000 字"},
                    "cwd": {"type": "string", "description": "工作区相对目录，默认 ."},
                    "timeout_ms": {"type": "integer", "minimum": 1000, "maximum": 60000, "description": "超时毫秒，默认 20000"}
                },
                "required": ["command"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![
            ToolCapability::Process,
            ToolCapability::Filesystem,
        ])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let command = required_text(&arguments, "command")?;
        if command.chars().count() > 4_000 {
            return Err(ToolError::InvalidArguments("command 最多 4000 字".into()));
        }
        let cwd = arguments.get("cwd").and_then(Value::as_str).unwrap_or(".");
        let timeout_ms = arguments
            .get("timeout_ms")
            .and_then(Value::as_u64)
            .unwrap_or(20_000)
            .clamp(1_000, 60_000);
        let output = run_workspace_command(&self.workspace, &command, cwd, timeout_ms).await?;
        Ok(json!({
            "command": command,
            "cwd": output.cwd,
            "exit_code": output.exit_code,
            "stdout": output.stdout,
            "stderr": output.stderr,
            "truncated": output.truncated,
        }))
    }
}

#[derive(Debug)]
pub(crate) struct CommandOutput {
    pub(crate) cwd: String,
    pub(crate) exit_code: i32,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
    pub(crate) truncated: bool,
}

pub(crate) async fn run_workspace_command(
    workspace: &Workspace,
    command: &str,
    cwd: &str,
    timeout_ms: u64,
) -> Result<CommandOutput, ToolError> {
    run_workspace_command_with_env(workspace, command, cwd, timeout_ms, &[]).await
}

pub(crate) async fn run_workspace_command_with_env(
    workspace: &Workspace,
    command: &str,
    cwd: &str,
    timeout_ms: u64,
    extra_env: &[(String, String)],
) -> Result<CommandOutput, ToolError> {
    validate_command(command)?;
    let dir = workspace.resolve(cwd, false)?;
    let metadata = tokio::fs::metadata(&dir)
        .await
        .map_err(|err| ToolError::Failed(format!("读取工作目录失败: {err}")))?;
    if !metadata.is_dir() {
        return Err(ToolError::InvalidArguments("cwd 不是目录".into()));
    }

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
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .env_clear();
    for key in [
        "PATH",
        "HOME",
        "USERPROFILE",
        "TMP",
        "TEMP",
        "TMPDIR",
        "SYSTEMROOT",
        "WINDIR",
        "COMSPEC",
        "PATHEXT",
        "LANG",
        "LC_ALL",
        "CARGO_HOME",
        "RUSTUP_HOME",
    ] {
        if let Ok(value) = std::env::var(key) {
            process.env(key, value);
        }
    }
    for (key, value) in extra_env {
        process.env(key, value);
    }
    let mut child = process
        .spawn()
        .map_err(|err| ToolError::Failed(format!("启动命令失败: {err}")))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| ToolError::Failed("无法捕获 stdout".into()))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| ToolError::Failed("无法捕获 stderr".into()))?;
    let stdout_task = tokio::spawn(read_limited(stdout, MAX_COMMAND_OUTPUT));
    let stderr_task = tokio::spawn(read_limited(stderr, MAX_COMMAND_OUTPUT));
    let status = match tokio::time::timeout(Duration::from_millis(timeout_ms), child.wait()).await {
        Ok(result) => {
            result.map_err(|err| ToolError::Failed(format!("等待命令结束失败: {err}")))?
        }
        Err(_) => {
            terminate_process_tree(&mut child).await;
            stdout_task.abort();
            stderr_task.abort();
            return Err(ToolError::Failed(format!("命令执行超时（{timeout_ms}ms）")));
        }
    };
    let (stdout, stdout_truncated) = stdout_task
        .await
        .map_err(|err| ToolError::Failed(format!("读取 stdout 失败: {err}")))??;
    let (stderr, stderr_truncated) = stderr_task
        .await
        .map_err(|err| ToolError::Failed(format!("读取 stderr 失败: {err}")))??;
    Ok(CommandOutput {
        cwd: workspace.display(&dir),
        exit_code: status.code().unwrap_or(-1),
        stdout,
        stderr,
        truncated: stdout_truncated || stderr_truncated,
    })
}

/// 超时或取消时回收整棵子进程树。Windows 的 `cmd /C` 会再拉起实际程序，
/// 只杀 `cmd.exe` 会把 `ping`、编译器或测试进程留成孤儿；`/T` 会连同后代一起结束。
/// Unix 侧目前仍由 tokio 结束直接子进程，交叉编译不受影响。
async fn terminate_process_tree(child: &mut tokio::process::Child) {
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    let _ = child.start_kill();
    let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
}

/// 后台作业停止时同步回收进程树（`JobManager::stop` 是同步 API）。
pub(crate) fn terminate_process_tree_blocking(pid: u32) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
    }
}
