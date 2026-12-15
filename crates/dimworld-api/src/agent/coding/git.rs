// 从 coding/mod.rs 拆出：git status / diff / log 三个工具。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

pub(crate) struct GitStatusTool {
    pub(crate) workspace: Workspace,
}

#[async_trait]
impl Tool for GitStatusTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "git.status",
            "读取当前工作区的 Git 状态：分支、暂存/未暂存改动、未跟踪文件。只执行 `git status --short --branch`，不修改分支。需要 process 和 filesystem 能力。",
            json!({"type": "object", "properties": {}}),
            ToolPermission::Read,
        )
        .with_capabilities(vec![
            ToolCapability::Process,
            ToolCapability::Filesystem,
        ])
    }

    async fn call(&self, _arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let output =
            run_workspace_command(&self.workspace, "git status --short --branch", ".", 20_000)
                .await?;
        let (branch, entries) = parse_git_status(&output.stdout);
        Ok(json!({
            "command": "git status --short --branch",
            "cwd": output.cwd,
            "exit_code": output.exit_code,
            "branch": branch,
            "entries": entries,
            "clean": output.exit_code == 0 && entries.is_empty(),
            "stdout": truncate_chars(&output.stdout, 12_000),
            "stderr": truncate_chars(&output.stderr, 4_000),
            "truncated": output.truncated,
        }))
    }
}

pub(crate) struct GitDiffTool {
    pub(crate) workspace: Workspace,
}

#[async_trait]
impl Tool for GitDiffTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "git.diff",
            "读取当前工作区的 git diff，支持 staged 和单个工作区相对路径。只读，不执行 git add/commit；输出最多 20KB。需要 process 和 filesystem 能力。",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "可选，工作区相对路径；空表示全部改动"},
                    "staged": {"type": "boolean", "description": "是否读取暂存区 diff（git diff --cached），默认 false"}
                }
            }),
            ToolPermission::Read,
        )
        .with_capabilities(vec![
            ToolCapability::Process,
            ToolCapability::Filesystem,
        ])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let staged = arguments
            .get("staged")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut command = String::from("git diff --no-ext-diff --unified=3");
        if staged {
            command.push_str(" --cached");
        }
        let path = arguments.get("path").and_then(Value::as_str).unwrap_or("");
        if !path.trim().is_empty() {
            let resolved = self.workspace.resolve(path, true)?;
            let relative = self.workspace.display(&resolved);
            if relative.is_empty() {
                return Err(ToolError::InvalidArguments(
                    "path 不能是工作区根目录".into(),
                ));
            }
            command.push_str(" -- ");
            command.push_str(&quote_command_arg(&relative));
        }
        let output = run_workspace_command(&self.workspace, &command, ".", 20_000).await?;
        Ok(json!({
            "command": command,
            "cwd": output.cwd,
            "exit_code": output.exit_code,
            "staged": staged,
            "path": path,
            "diff": truncate_chars(&output.stdout, 20_000),
            "stderr": truncate_chars(&output.stderr, 4_000),
            "truncated": output.truncated || output.stdout.chars().count() > 20_000,
        }))
    }
}

pub(crate) struct GitLogTool {
    pub(crate) workspace: Workspace,
}

#[async_trait]
impl Tool for GitLogTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "git.log",
            "读取当前工作区最近提交，返回 commit id、标题和相对时间。默认 10 条，最多 50 条。需要 process 和 filesystem 能力。",
            json!({
                "type": "object",
                "properties": {
                    "limit": {"type": "integer", "minimum": 1, "maximum": 50, "description": "提交条数，默认 10"}
                }
            }),
            ToolPermission::Read,
        )
        .with_capabilities(vec![
            ToolCapability::Process,
            ToolCapability::Filesystem,
        ])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(10)
            .clamp(1, 50);
        let command = format!("git log --oneline --decorate -n {limit}");
        let output = run_workspace_command(&self.workspace, &command, ".", 20_000).await?;
        let commits: Vec<Value> = output
            .stdout
            .lines()
            .filter(|line| !line.trim().is_empty())
            .take(limit as usize)
            .map(|line| {
                let (id, title) = line.split_once(' ').unwrap_or((line, ""));
                json!({"id": id, "title": title})
            })
            .collect();
        Ok(json!({
            "command": command,
            "cwd": output.cwd,
            "exit_code": output.exit_code,
            "commits": commits,
            "stdout": truncate_chars(&output.stdout, 12_000),
            "stderr": truncate_chars(&output.stderr, 4_000),
            "truncated": output.truncated,
        }))
    }
}

pub(crate) fn parse_git_status(stdout: &str) -> (Option<String>, Vec<Value>) {
    let mut branch = None;
    let mut entries = Vec::new();
    for line in stdout.lines() {
        if let Some(value) = line.strip_prefix("## ") {
            branch = Some(value.trim().to_string());
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        let status = line.chars().take(2).collect::<String>();
        let path = if line.chars().count() > 3 {
            line.chars().skip(3).collect::<String>()
        } else {
            String::new()
        };
        entries.push(json!({
            "status": status.trim(),
            "path": path.trim(),
            "raw": line,
        }));
    }
    (branch, entries)
}

pub(crate) fn quote_command_arg(value: &str) -> String {
    if value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/'))
    {
        return value.to_string();
    }
    format!("\"{}\"", value.replace('"', "\\\""))
}

pub(crate) struct CodeDiagnosticsTool {
    pub(crate) workspace: Workspace,
}

#[async_trait]
impl Tool for CodeDiagnosticsTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "code.diagnostics",
            "运行编译/检查命令并解析 cargo 的 JSON 诊断，返回文件、行列、错误码和消息。默认执行 `cargo check --message-format=json --quiet`。需要 process、filesystem 和写权限，命令逐次审批；用于修改后验证真实错误是否消失。",
            json!({
                "type": "object",
                "properties": {
                    "command": {
                        "type": "string",
                        "description": "诊断命令，默认 `cargo check --message-format=json --quiet`，最多 4000 字"
                    },
                    "cwd": {
                        "type": "string",
                        "description": "工作区相对目录，默认 ."
                    },
                    "timeout_ms": {
                        "type": "integer",
                        "minimum": 1000,
                        "maximum": 180000,
                        "description": "超时毫秒，默认 60000"
                    }
                }
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![
            ToolCapability::Process,
            ToolCapability::Filesystem,
        ])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let command = arguments
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or("cargo check --message-format=json --quiet")
            .trim()
            .to_string();
        if command.is_empty() {
            return Err(ToolError::InvalidArguments("command 不能为空".into()));
        }
        if command.chars().count() > 4_000 {
            return Err(ToolError::InvalidArguments("command 最多 4000 字".into()));
        }
        let cwd = arguments.get("cwd").and_then(Value::as_str).unwrap_or(".");
        let cwd_path = self.workspace.resolve(cwd, false)?;
        let timeout_ms = arguments
            .get("timeout_ms")
            .and_then(Value::as_u64)
            .unwrap_or(60_000)
            .clamp(1_000, 180_000);
        let output = run_workspace_command(&self.workspace, &command, cwd, timeout_ms).await?;
        let parsed = parse_compiler_diagnostics(&output.stdout, &self.workspace, &cwd_path);
        let errors = parsed
            .diagnostics
            .iter()
            .filter(|item| item["level"] == "error")
            .count();
        let warnings = parsed
            .diagnostics
            .iter()
            .filter(|item| item["level"] == "warning")
            .count();
        Ok(json!({
            "command": command,
            "cwd": output.cwd,
            "exit_code": output.exit_code,
            "success": output.exit_code == 0 && errors == 0,
            "count": parsed.diagnostics.len(),
            "errors": errors,
            "warnings": warnings,
            "diagnostics": parsed.diagnostics,
            "truncated": output.truncated || parsed.truncated,
            "stdout_tail": tail_chars(&output.stdout, MAX_TEST_OUTPUT),
            "stderr_tail": tail_chars(&output.stderr, MAX_TEST_OUTPUT),
        }))
    }
}
