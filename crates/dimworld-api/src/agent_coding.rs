//! 通用 Agent 的代码库能力：多文件 patch、checkpoint 回滚、符号检索、编译诊断
//! 和测试失败解析。
//!
//! 这里刻意不引入 LSP 常驻进程：对当前 Rust 工程，`cargo check
//! --message-format=json` 已经能给出可定位、可复核的错误；符号检索用工作区
//! 文本索引完成。两者都不依赖额外服务，Agent 可以在一次运行里完成
//! “定位 -> 修改 -> 再诊断”的闭环。

use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use dimworld_agent::{Tool, ToolCapability, ToolContext, ToolError, ToolPermission, ToolSpec};

use crate::agent_general::{Workspace, run_workspace_command, run_workspace_command_with_env};

const MAX_PATCH_BYTES: usize = 2_000_000;
const MAX_PATCH_FILE_BYTES: u64 = 1_048_576;
const MAX_CODE_FILE_BYTES: u64 = 1_048_576;
const MAX_CODE_MATCHES: usize = 500;
const MAX_DIAGNOSTICS: usize = 200;
const MAX_TEST_OUTPUT: usize = 3_000;
const MAX_TEST_CASES: usize = 300;
const MAX_TEST_MESSAGE: usize = 4_000;
const MAX_COMPILE_ERRORS: usize = 20;

pub(crate) fn coding_tools(root: &Path) -> Result<Vec<Arc<dyn Tool>>, String> {
    let workspace = Workspace::new(root.to_path_buf())?;
    Ok(vec![
        Arc::new(FilePatchTool {
            workspace: workspace.clone(),
        }),
        Arc::new(FileRollbackTool {
            workspace: workspace.clone(),
        }),
        Arc::new(CodeSearchTool {
            workspace: workspace.clone(),
        }),
        Arc::new(CodeDiagnosticsTool {
            workspace: workspace.clone(),
        }),
        Arc::new(TestRunTool { workspace }),
    ])
}

struct FilePatchTool {
    workspace: Workspace,
}

#[async_trait]
impl Tool for FilePatchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "file.patch",
            "应用标准 unified diff，支持单次修改多个文件、创建和删除文件。只接受 `---`/`+++` 与 `@@` 头，不接受 `*** Begin Patch` / `*** Update File` 格式。会先完整校验所有 hunk，再统一写入；任一文件写入失败会自动回滚。写入前自动创建 checkpoint，可用 file.rollback 恢复。路径必须位于 Agent 工作区。",
            json!({
                "type": "object",
                "properties": {
                    "patch": {
                        "type": "string",
                        "description": "标准 unified diff（---/+++、@@，可含 diff --git/index 行），最多 2MB。路径使用 a/、b/ 前缀或相对路径。不要用 *** Begin Patch 格式。"
                    }
                },
                "required": ["patch"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let patch = required_text(&arguments, "patch")?;
        if patch.len() > MAX_PATCH_BYTES {
            return Err(ToolError::InvalidArguments("patch 最多 2MB".into()));
        }
        let files = parse_unified_diff(&patch)?;
        let targets = prepare_targets(&self.workspace, &files)?;
        let changed: Vec<&PatchTarget> = targets
            .iter()
            .filter(|target| target.original != target.updated)
            .collect();
        if changed.is_empty() {
            return Ok(json!({
                "checkpoint": null,
                "files": [],
                "created": 0,
                "modified": 0,
                "deleted": 0,
                "unchanged": targets.len(),
            }));
        }

        let checkpoint = create_checkpoint(&self.workspace, &changed)?;
        if let Err(error) = apply_targets(&changed).await {
            let restore = restore_checkpoint(&self.workspace, &checkpoint);
            let suffix = match restore {
                Ok(restored) => format!("已自动回滚 {restored} 个文件"),
                Err(restore_error) => format!("自动回滚失败: {restore_error}"),
            };
            return Err(ToolError::Failed(format!("{error}；{suffix}")));
        }

        let created = changed
            .iter()
            .filter(|target| target.status == "created")
            .count();
        let modified = changed
            .iter()
            .filter(|target| target.status == "modified")
            .count();
        let deleted = changed
            .iter()
            .filter(|target| target.status == "deleted")
            .count();
        let unchanged = targets.len().saturating_sub(changed.len());
        Ok(json!({
            "checkpoint": checkpoint,
            "files": changed.iter().map(|target| json!({
                "path": target.relative,
                "status": target.status,
            })).collect::<Vec<_>>(),
            "created": created,
            "modified": modified,
            "deleted": deleted,
            "unchanged": unchanged,
        }))
    }
}

struct FileRollbackTool {
    workspace: Workspace,
}

#[async_trait]
impl Tool for FileRollbackTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "file.rollback",
            "把 file.patch 创建的 checkpoint 恢复回写入前状态。只接受本工作区的 checkpoint id；恢复后 checkpoint 仍保留，可重复使用。",
            json!({
                "type": "object",
                "properties": {
                    "checkpoint": {"type": "string", "description": "file.patch 返回的 checkpoint id"}
                },
                "required": ["checkpoint"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let checkpoint = required_text(&arguments, "checkpoint")?;
        let restored = restore_checkpoint(&self.workspace, &checkpoint)?;
        Ok(json!({
            "checkpoint": checkpoint,
            "restored": restored,
            "ok": true,
        }))
    }
}

struct CodeSearchTool {
    workspace: Workspace,
}

#[async_trait]
impl Tool for CodeSearchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "code.search",
            "在工作区做代码索引检索。mode=symbols 返回函数、结构体、类、接口等定义；mode=definition 按符号名找定义；mode=references 找标识符引用。用于修改前定位调用点和定义，不执行代码。",
            json!({
                "type": "object",
                "properties": {
                    "mode": {
                        "type": "string",
                        "enum": ["symbols", "definition", "references"],
                        "description": "检索方式"
                    },
                    "query": {
                        "type": "string",
                        "description": "符号名；symbols 模式可省略，省略时列出全部定义"
                    },
                    "path": {
                        "type": "string",
                        "description": "工作区相对目录，默认 ."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 500,
                        "description": "最多返回条数，默认 100"
                    },
                    "case_sensitive": {
                        "type": "boolean",
                        "description": "是否区分大小写，默认 false"
                    }
                },
                "required": ["mode"]
            }),
            ToolPermission::Read,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let mode_text = required_text(&arguments, "mode")?;
        let mode = match mode_text.as_str() {
            "symbols" => SearchMode::Symbols,
            "definition" => SearchMode::Definition,
            "references" => SearchMode::References,
            _ => {
                return Err(ToolError::InvalidArguments(
                    "mode 只能是 symbols、definition 或 references".into(),
                ));
            }
        };
        let query = arguments
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if query.chars().count() > 200 {
            return Err(ToolError::InvalidArguments("query 最多 200 字".into()));
        }
        if mode != SearchMode::Symbols && query.is_empty() {
            return Err(ToolError::InvalidArguments(
                "definition / references 模式必须提供 query".into(),
            ));
        }
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(100)
            .clamp(1, MAX_CODE_MATCHES as u64) as usize;
        let case_sensitive = arguments
            .get("case_sensitive")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let path = arguments.get("path").and_then(Value::as_str).unwrap_or(".");
        let root = self.workspace.resolve(path, false)?;
        let metadata = tokio::fs::metadata(&root)
            .await
            .map_err(|err| ToolError::Failed(format!("读取检索目录失败: {err}")))?;
        if !metadata.is_dir() {
            return Err(ToolError::InvalidArguments("path 不是目录".into()));
        }

        let workspace = self.workspace.clone();
        let output = tokio::task::spawn_blocking(move || {
            search_code(&workspace, &root, mode, &query, limit, case_sensitive)
        })
        .await
        .map_err(|err| ToolError::Failed(format!("代码检索任务失败: {err}")))??;
        Ok(output)
    }
}

struct CodeDiagnosticsTool {
    workspace: Workspace,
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

struct TestRunTool {
    workspace: Workspace,
}

#[async_trait]
impl Tool for TestRunTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "test.run",
            "运行项目测试并解析失败用例。默认执行 `cargo test --quiet`；也可以通过 command 指定带过滤器的测试命令。Windows 上若当前 shell 没有 `link.exe`，会自动加载已安装的 Visual Studio `vcvars64.bat` 后再运行 cargo。返回 passed/failed/ignored、失败测试名、panic 消息、文件与行号，供修改后复验。需要 process、filesystem 和写权限，命令逐次审批。",
            json!({
                "type": "object",
                "properties": {
                    "command": {
                        "type": "string",
                        "description": "测试命令，默认 `cargo test --quiet`，最多 4000 字；可写成 `cargo test some_filter --quiet`"
                    },
                    "cwd": {
                        "type": "string",
                        "description": "工作区相对目录，默认 ."
                    },
                    "timeout_ms": {
                        "type": "integer",
                        "minimum": 1000,
                        "maximum": 300000,
                        "description": "超时毫秒，默认 180000"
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
            .unwrap_or("cargo test --quiet")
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
            .unwrap_or(180_000)
            .clamp(1_000, 300_000);
        let (command, toolchain) = test_command_with_toolchain(&command);
        let extra_env = toolchain
            .as_ref()
            .map(|toolchain| toolchain.env.as_slice())
            .unwrap_or(&[]);
        let output =
            run_workspace_command_with_env(&self.workspace, &command, cwd, timeout_ms, extra_env)
                .await?;
        let report = parse_test_output(&output.stdout, &output.stderr, &self.workspace, &cwd_path);
        let success =
            output.exit_code == 0 && report.failed == 0 && report.compile_errors.is_empty();
        Ok(json!({
            "command": command,
            "cwd": output.cwd,
            "exit_code": output.exit_code,
            "success": success,
            "passed": report.passed,
            "failed": report.failed,
            "ignored": report.ignored,
            "tests": report.tests,
            "failed_tests": report.failed_tests,
            "compile_errors": report.compile_errors,
            "truncated": output.truncated || report.truncated,
            "msvc_vcvars": toolchain.as_ref().map(|toolchain| toolchain.vcvars.clone()),
            "stdout_tail": tail_chars(&output.stdout, MAX_TEST_OUTPUT),
            "stderr_tail": tail_chars(&output.stderr, MAX_TEST_OUTPUT),
        }))
    }
}

struct TestToolchain {
    vcvars: String,
    env: Vec<(String, String)>,
}

fn test_command_with_toolchain(command: &str) -> (String, Option<TestToolchain>) {
    #[cfg(windows)]
    {
        let trimmed = command.trim_start();
        let is_cargo = trimmed.starts_with("cargo ");
        let already_prepared = trimmed.starts_with("call ") || trimmed.contains("vcvars");
        if is_cargo
            && !already_prepared
            && !path_has_program("link.exe")
            && let Some(vcvars) = find_vcvars64()
            && let Some(env) = msvc_env(&vcvars)
        {
            return (
                command.to_string(),
                Some(TestToolchain {
                    vcvars: vcvars.to_string_lossy().to_string(),
                    env,
                }),
            );
        }
    }
    (command.to_string(), None)
}

#[cfg(windows)]
fn path_has_program(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths).any(|directory| {
                directory.join(name).is_file() || directory.join(format!("{name}.exe")).is_file()
            })
        })
        .unwrap_or(false)
}

#[cfg(windows)]
fn find_vcvars64() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for variable in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        let Some(root) = std::env::var_os(variable) else {
            continue;
        };
        let base = PathBuf::from(root).join("Microsoft Visual Studio");
        let Ok(years) = std::fs::read_dir(&base) else {
            continue;
        };
        for year in years.flatten() {
            for edition in ["Enterprise", "Professional", "Community", "BuildTools"] {
                let candidate = year
                    .path()
                    .join(edition)
                    .join("VC")
                    .join("Auxiliary")
                    .join("Build")
                    .join("vcvars64.bat");
                if candidate.is_file() {
                    candidates.push(candidate);
                }
            }
        }
    }
    candidates.sort();
    candidates.pop()
}

#[cfg(windows)]
fn msvc_env(vcvars: &Path) -> Option<Vec<(String, String)>> {
    let vc_root = vcvars.parent()?.parent()?.parent()?;
    let msvc = latest_msvc_tools(&vc_root.join("Tools").join("MSVC"))?;
    let (sdk_root, sdk_version) = latest_windows_sdk()?;
    let sdk_include = sdk_root.join("Include").join(&sdk_version);
    let sdk_lib = sdk_root.join("Lib").join(&sdk_version);
    let msvc_bin = msvc.join("bin").join("Hostx64").join("x64");
    let env = vec![
        env_with_paths(
            "PATH",
            &[
                msvc_bin,
                sdk_root.join("bin").join(&sdk_version).join("x64"),
            ],
        ),
        env_with_paths(
            "LIB",
            &[
                msvc.join("lib").join("x64"),
                sdk_lib.join("um").join("x64"),
                sdk_lib.join("ucrt").join("x64"),
            ],
        ),
        env_with_paths(
            "INCLUDE",
            &[
                msvc.join("include"),
                sdk_include.join("ucrt"),
                sdk_include.join("um"),
                sdk_include.join("shared"),
                sdk_include.join("winrt"),
            ],
        ),
        (
            "VCToolsInstallDir".to_string(),
            format!("{}\\", msvc.display()),
        ),
        (
            "WindowsSdkDir".to_string(),
            format!("{}\\", sdk_root.display()),
        ),
        ("WindowsSDKVersion".to_string(), format!("{sdk_version}\\")),
    ];
    Some(env)
}

#[cfg(windows)]
fn latest_msvc_tools(root: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(root).ok()?;
    let mut candidates: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.join("bin")
                .join("Hostx64")
                .join("x64")
                .join("cl.exe")
                .is_file()
        })
        .collect();
    candidates.sort();
    candidates.pop()
}

#[cfg(windows)]
fn latest_windows_sdk() -> Option<(PathBuf, String)> {
    for variable in ["ProgramFiles(x86)", "ProgramFiles", "ProgramW6432"] {
        let Some(root) = std::env::var_os(variable) else {
            continue;
        };
        let base = PathBuf::from(root).join("Windows Kits").join("10");
        let Ok(versions) = std::fs::read_dir(base.join("Lib")) else {
            continue;
        };
        let mut candidates: Vec<(PathBuf, String)> = versions
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .map(|entry| {
                let version = entry.file_name().to_string_lossy().to_string();
                (base.clone(), version)
            })
            .filter(|(root, version)| {
                root.join("Lib")
                    .join(version)
                    .join("um")
                    .join("x64")
                    .is_dir()
            })
            .collect();
        candidates.sort_by(|left, right| left.1.cmp(&right.1));
        if let Some((root, version)) = candidates.pop() {
            return Some((root, version));
        }
    }
    None
}

#[cfg(windows)]
fn env_with_paths(key: &str, paths: &[PathBuf]) -> (String, String) {
    let mut values: Vec<String> = paths
        .iter()
        .map(|path| path.to_string_lossy().to_string())
        .collect();
    if let Ok(existing) = std::env::var(key)
        && !existing.is_empty()
    {
        values.push(existing);
    }
    (key.to_string(), values.join(";"))
}

#[derive(Default)]
struct ParsedTests {
    passed: usize,
    failed: usize,
    ignored: usize,
    tests: Vec<Value>,
    failed_tests: Vec<Value>,
    compile_errors: Vec<String>,
    truncated: bool,
}

fn parse_test_output(stdout: &str, stderr: &str, workspace: &Workspace, cwd: &Path) -> ParsedTests {
    let mut report = ParsedTests::default();
    let mut current_failure: Option<(String, Vec<String>)> = None;
    let mut failures = Vec::new();
    let combined = format!("{stdout}\n{stderr}");

    for line in combined.lines() {
        let trimmed = line.trim();
        if let Some(name) = trimmed
            .strip_prefix("---- ")
            .and_then(|value| value.strip_suffix(" stdout ----"))
        {
            if let Some(failure) = current_failure.take() {
                failures.push(failure);
            }
            current_failure = Some((name.trim().to_string(), Vec::new()));
            continue;
        }
        if current_failure.is_some()
            && (trimmed.starts_with("---- ")
                || trimmed == "failures:"
                || trimmed.starts_with("test result:"))
            && let Some(failure) = current_failure.take()
        {
            failures.push(failure);
        }
        if let Some((_, lines)) = current_failure.as_mut() {
            lines.push(line.to_string());
            continue;
        }

        if let Some((name, status)) = parse_test_case_line(trimmed) {
            if report.tests.len() < MAX_TEST_CASES {
                report.tests.push(json!({ "name": name, "status": status }));
            } else {
                report.truncated = true;
            }
        }
        if let Some((passed, failed, ignored)) = parse_test_result_line(trimmed) {
            report.passed += passed;
            report.failed += failed;
            report.ignored += ignored;
        }
        if is_compile_error_line(trimmed) && report.compile_errors.len() < MAX_COMPILE_ERRORS {
            report.compile_errors.push(truncate_chars(trimmed, 500));
        }
    }
    if let Some(failure) = current_failure.take() {
        failures.push(failure);
    }
    report.failed_tests = failures
        .iter()
        .map(|(name, lines)| failure_json(name, lines, workspace, cwd))
        .collect();
    if report.failed_tests.is_empty() {
        report.failed_tests = report
            .tests
            .iter()
            .filter(|test| test["status"] == "FAILED")
            .map(|test| {
                json!({
                    "name": test["name"],
                    "message": "测试失败，但输出中没有找到失败详情",
                    "file": "",
                    "line": 0,
                    "column": 0,
                })
            })
            .collect();
    }
    report
}

fn failure_json(name: &str, lines: &[String], workspace: &Workspace, cwd: &Path) -> Value {
    let message = truncate_chars(lines.join("\n").trim(), MAX_TEST_MESSAGE);
    let location = lines.iter().find_map(|line| {
        let candidate = line
            .split("panicked at ")
            .nth(1)
            .unwrap_or(line)
            .split_whitespace()
            .next()
            .unwrap_or("");
        parse_test_location(candidate, workspace, cwd)
    });
    let (file, line, column) = location.unwrap_or_default();
    json!({
        "name": name,
        "message": message,
        "file": file,
        "line": line,
        "column": column,
    })
}

fn parse_test_location(
    value: &str,
    workspace: &Workspace,
    cwd: &Path,
) -> Option<(String, u64, u64)> {
    let value = value.trim().trim_end_matches(':');
    let (rest, column) = value.rsplit_once(':')?;
    let (file, line) = rest.rsplit_once(':')?;
    if !line.chars().all(|character| character.is_ascii_digit())
        || !column.chars().all(|character| character.is_ascii_digit())
    {
        return None;
    }
    let path = Path::new(file);
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    };
    Some((
        workspace.display(&absolute),
        line.parse().ok()?,
        column.parse().ok()?,
    ))
}

fn parse_test_case_line(line: &str) -> Option<(String, &'static str)> {
    static CELL: OnceLock<Regex> = OnceLock::new();
    let regex = CELL.get_or_init(|| {
        Regex::new(r"^(?:test\s+)?(.+?)\s+(?:\.\.\.|---)\s+(ok|FAILED|ignored|bench)$")
            .expect("测试用例正则")
    });
    let captures = regex.captures(line)?;
    let status = match captures.get(2)?.as_str() {
        "ok" => "ok",
        "FAILED" => "FAILED",
        "ignored" => "ignored",
        _ => "bench",
    };
    Some((captures.get(1)?.as_str().to_string(), status))
}

fn parse_test_result_line(line: &str) -> Option<(usize, usize, usize)> {
    static CELL: OnceLock<Regex> = OnceLock::new();
    let regex = CELL.get_or_init(|| {
        Regex::new(r"^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;")
            .expect("测试汇总正则")
    });
    let captures = regex.captures(line)?;
    Some((
        captures.get(1)?.as_str().parse().ok()?,
        captures.get(2)?.as_str().parse().ok()?,
        captures.get(3)?.as_str().parse().ok()?,
    ))
}

fn is_compile_error_line(line: &str) -> bool {
    line.starts_with("error[") || line.starts_with("error: could not compile")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SearchMode {
    Symbols,
    Definition,
    References,
}

#[derive(Debug)]
struct PatchFile {
    old_path: Option<PathBuf>,
    new_path: Option<PathBuf>,
    hunks: Vec<PatchHunk>,
    old_no_newline: bool,
    new_no_newline: bool,
}

#[derive(Debug)]
struct PatchHunk {
    old_start: usize,
    old_count: usize,
    new_count: usize,
    lines: Vec<PatchLine>,
}

#[derive(Debug)]
enum PatchLine {
    Context(String),
    Add(String),
    Remove(String),
}

struct PatchTarget {
    relative: String,
    path: PathBuf,
    original: Option<String>,
    updated: Option<String>,
    status: &'static str,
}

#[derive(Serialize, Deserialize)]
struct CheckpointManifest {
    version: u32,
    root: String,
    files: Vec<CheckpointEntry>,
}

#[derive(Serialize, Deserialize)]
struct CheckpointEntry {
    path: String,
    content: Option<String>,
}

fn parse_unified_diff(patch: &str) -> Result<Vec<PatchFile>, ToolError> {
    let patch = patch.replace("\r\n", "\n");
    let mut lines: Vec<&str> = patch.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    let mut files = Vec::new();
    let mut current: Option<PatchFile> = None;
    let mut pending_old: Option<Option<PathBuf>> = None;
    let mut index = 0;

    while index < lines.len() {
        let line = lines[index];
        let next_is_new_file = line.starts_with("--- ")
            && index + 1 < lines.len()
            && lines[index + 1].starts_with("+++ ");

        if line.starts_with("diff --git ") || line.starts_with("diff --cc ") {
            if let Some(file) = current.take() {
                files.push(file);
            }
            pending_old = None;
            index += 1;
            continue;
        }

        if next_is_new_file {
            if let Some(file) = current.take() {
                files.push(file);
            }
            pending_old = Some(patch_path(line.strip_prefix("--- ").unwrap_or(line)));
            index += 1;
            continue;
        }

        if let Some(new_path_text) = line.strip_prefix("+++ ") {
            let old_path = pending_old
                .take()
                .ok_or_else(|| ToolError::InvalidArguments("+++ 前缺少 --- 文件头".into()))?;
            let new_path = patch_path(new_path_text);
            current = Some(PatchFile {
                old_path,
                new_path,
                hunks: Vec::new(),
                old_no_newline: false,
                new_no_newline: false,
            });
            index += 1;
            continue;
        }

        if line.starts_with("@@ ") {
            let file = current
                .as_mut()
                .ok_or_else(|| ToolError::InvalidArguments("hunk 前缺少文件头".into()))?;
            let mut hunk = parse_hunk_header(line)?;
            index += 1;
            while index < lines.len() {
                let hunk_line = lines[index];
                let next_file = hunk_line.starts_with("--- ")
                    && index + 1 < lines.len()
                    && lines[index + 1].starts_with("+++ ");
                if hunk_line.starts_with("@@ ")
                    || hunk_line.starts_with("diff --git ")
                    || hunk_line.starts_with("diff --cc ")
                    || next_file
                {
                    break;
                }
                if hunk_line.is_empty() {
                    if index + 1 == lines.len() {
                        break;
                    }
                    hunk.lines.push(PatchLine::Context(String::new()));
                } else {
                    let prefix = hunk_line.as_bytes()[0];
                    match prefix {
                        b' ' => hunk
                            .lines
                            .push(PatchLine::Context(hunk_line[1..].to_string())),
                        b'+' => hunk.lines.push(PatchLine::Add(hunk_line[1..].to_string())),
                        b'-' => hunk
                            .lines
                            .push(PatchLine::Remove(hunk_line[1..].to_string())),
                        b'\\' => match hunk.lines.last() {
                            Some(PatchLine::Remove(_)) => file.old_no_newline = true,
                            Some(PatchLine::Add(_)) => file.new_no_newline = true,
                            Some(PatchLine::Context(_)) | None => {
                                file.old_no_newline = true;
                                file.new_no_newline = true;
                            }
                        },
                        _ => {
                            return Err(ToolError::InvalidArguments(format!(
                                "无法识别的 diff 行: {}",
                                truncate_chars(hunk_line, 120)
                            )));
                        }
                    }
                }
                index += 1;
            }
            let old_actual = hunk
                .lines
                .iter()
                .filter(|line| !matches!(line, PatchLine::Add(_)))
                .count();
            let new_actual = hunk
                .lines
                .iter()
                .filter(|line| !matches!(line, PatchLine::Remove(_)))
                .count();
            if old_actual != hunk.old_count {
                return Err(ToolError::InvalidArguments(format!(
                    "hunk 头声明旧文件 {} 行，实际 {} 行",
                    hunk.old_count, old_actual
                )));
            }
            if new_actual != hunk.new_count {
                return Err(ToolError::InvalidArguments(format!(
                    "hunk 头声明新文件 {} 行，实际 {} 行",
                    hunk.new_count, new_actual
                )));
            }
            file.hunks.push(hunk);
            continue;
        }

        index += 1;
    }

    if let Some(file) = current.take() {
        files.push(file);
    }
    if files.is_empty() {
        return Err(ToolError::InvalidArguments(
            "patch 中没有找到 ---/+++ 文件头；请使用标准 unified diff，不要用 *** Begin Patch 格式"
                .into(),
        ));
    }
    Ok(files)
}

fn parse_hunk_header(line: &str) -> Result<PatchHunk, ToolError> {
    static HEADER: OnceLock<Regex> = OnceLock::new();
    let regex = HEADER.get_or_init(|| {
        Regex::new(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@").expect("hunk 头正则")
    });
    let captures = regex
        .captures(line)
        .ok_or_else(|| ToolError::InvalidArguments(format!("hunk 头无效: {line}")))?;
    let old_start = captures[1]
        .parse::<usize>()
        .map_err(|_| ToolError::InvalidArguments("hunk 旧文件起始行无效".into()))?;
    let old_count = captures
        .get(2)
        .map(|value| value.as_str().parse::<usize>())
        .transpose()
        .map_err(|_| ToolError::InvalidArguments("hunk 旧文件行数无效".into()))?
        .unwrap_or(1);
    let new_count = captures
        .get(4)
        .map(|value| value.as_str().parse::<usize>())
        .transpose()
        .map_err(|_| ToolError::InvalidArguments("hunk 新文件行数无效".into()))?
        .unwrap_or(1);
    Ok(PatchHunk {
        old_start,
        old_count,
        new_count,
        lines: Vec::new(),
    })
}

fn patch_path(raw: &str) -> Option<PathBuf> {
    let raw = raw.trim();
    let raw = raw.trim_matches('"');
    let raw = raw.split('\t').next().unwrap_or(raw);
    if raw == "/dev/null" {
        return None;
    }
    let raw = raw
        .strip_prefix("a/")
        .or_else(|| raw.strip_prefix("b/"))
        .unwrap_or(raw);
    Some(PathBuf::from(raw.replace('\\', "/")))
}

fn prepare_targets(
    workspace: &Workspace,
    files: &[PatchFile],
) -> Result<Vec<PatchTarget>, ToolError> {
    let mut targets = Vec::new();
    let mut seen = HashSet::new();
    for file in files {
        let target = match (&file.old_path, &file.new_path) {
            (None, Some(new_path)) => {
                let raw = path_text(new_path);
                let path = workspace.resolve(&raw, true)?;
                if std::fs::symlink_metadata(&path).is_ok() {
                    return Err(ToolError::Failed(format!(
                        "创建文件失败：目标已存在 {}",
                        raw
                    )));
                }
                let updated = apply_hunks("", file)?;
                ensure_patch_size(&updated)?;
                PatchTarget {
                    relative: workspace.display(&path),
                    path,
                    original: None,
                    updated: Some(updated),
                    status: "created",
                }
            }
            (Some(old_path), None) => {
                let raw = path_text(old_path);
                let path = workspace.resolve_leaf(&raw)?;
                let original = read_text_file(&path)?;
                let _ = apply_hunks(&original, file)?;
                PatchTarget {
                    relative: workspace.display(&path),
                    path,
                    original: Some(original),
                    updated: None,
                    status: "deleted",
                }
            }
            (Some(old_path), Some(new_path)) => {
                if old_path != new_path {
                    return Err(ToolError::InvalidArguments(format!(
                        "暂不支持在 patch 中重命名 {} -> {}；请先修改内容，再用 file.move",
                        path_text(old_path),
                        path_text(new_path)
                    )));
                }
                let raw = path_text(old_path);
                let path = workspace.resolve_leaf(&raw)?;
                let original = read_text_file(&path)?;
                let updated = apply_hunks(&original, file)?;
                ensure_patch_size(&updated)?;
                let status = if updated == original {
                    "unchanged"
                } else {
                    "modified"
                };
                PatchTarget {
                    relative: workspace.display(&path),
                    path,
                    original: Some(original),
                    updated: Some(updated),
                    status,
                }
            }
            (None, None) => {
                return Err(ToolError::InvalidArguments(
                    "文件头的旧路径和新路径不能同时是 /dev/null".into(),
                ));
            }
        };
        if !seen.insert(target.path.clone()) {
            return Err(ToolError::InvalidArguments(format!(
                "patch 重复操作同一个文件: {}",
                target.relative
            )));
        }
        targets.push(target);
    }
    Ok(targets)
}

fn apply_hunks(original: &str, file: &PatchFile) -> Result<String, ToolError> {
    if file.old_no_newline && original.ends_with('\n') {
        return Err(ToolError::Failed(
            "patch 标记旧文件末尾无换行，但实际文件以换行结尾".into(),
        ));
    }
    let had_trailing_newline = original.is_empty() || original.ends_with('\n');
    let uses_crlf = original.contains("\r\n");
    let original_lines = split_text_lines(original);
    let mut output: Vec<String> = Vec::new();
    let mut cursor = 0usize;

    for (hunk_index, hunk) in file.hunks.iter().enumerate() {
        let start = if hunk.old_count == 0 {
            hunk.old_start
        } else {
            hunk.old_start.saturating_sub(1)
        };
        if start < cursor || start > original_lines.len() {
            return Err(ToolError::Failed(format!(
                "第 {} 个 hunk 起始行 {} 超出文件范围（文件 {} 行）",
                hunk_index + 1,
                hunk.old_start,
                original_lines.len()
            )));
        }
        let old_lines: Vec<&str> = hunk
            .lines
            .iter()
            .filter_map(|line| match line {
                PatchLine::Context(text) | PatchLine::Remove(text) => Some(text.as_str()),
                PatchLine::Add(_) => None,
            })
            .collect();
        if start + old_lines.len() > original_lines.len() {
            return Err(ToolError::Failed(format!(
                "第 {} 个 hunk 超出文件末尾",
                hunk_index + 1
            )));
        }
        for (offset, expected) in old_lines.iter().enumerate() {
            let actual = &original_lines[start + offset];
            if actual != expected {
                return Err(ToolError::Failed(format!(
                    "第 {} 个 hunk 上下文不匹配：第 {} 行期望 {:?}，实际 {:?}",
                    hunk_index + 1,
                    start + offset + 1,
                    expected,
                    actual
                )));
            }
        }
        output.extend(original_lines[cursor..start].iter().cloned());
        output.extend(hunk.lines.iter().filter_map(|line| match line {
            PatchLine::Context(text) | PatchLine::Add(text) => Some(text.clone()),
            PatchLine::Remove(_) => None,
        }));
        cursor = start + old_lines.len();
    }
    output.extend(original_lines[cursor..].iter().cloned());

    let trailing = !file.new_no_newline && had_trailing_newline;
    let mut text = output.join("\n");
    if trailing && !text.is_empty() {
        text.push('\n');
    }
    if uses_crlf {
        text = text.replace('\n', "\r\n");
    }
    Ok(text)
}

fn split_text_lines(content: &str) -> Vec<String> {
    if content.is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<String> = content
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
        .collect();
    if content.ends_with('\n') {
        lines.pop();
    }
    lines
}

fn read_text_file(path: &Path) -> Result<String, ToolError> {
    let metadata = std::fs::metadata(path)
        .map_err(|err| ToolError::Failed(format!("读取文件信息失败: {err}")))?;
    if !metadata.is_file() {
        return Err(ToolError::Failed("目标不是普通文件".into()));
    }
    if metadata.len() > MAX_PATCH_FILE_BYTES {
        return Err(ToolError::Failed(format!(
            "文件超过 {}KB，file.patch 拒绝处理",
            MAX_PATCH_FILE_BYTES / 1024
        )));
    }
    let bytes =
        std::fs::read(path).map_err(|err| ToolError::Failed(format!("读取文件失败: {err}")))?;
    if bytes.contains(&0) {
        return Err(ToolError::Failed("拒绝处理二进制文件".into()));
    }
    String::from_utf8(bytes)
        .map_err(|_| ToolError::Failed("file.patch 只处理 UTF-8 文本文件".into()))
}

fn ensure_patch_size(content: &str) -> Result<(), ToolError> {
    if content.len() as u64 > MAX_PATCH_FILE_BYTES {
        return Err(ToolError::Failed(format!(
            "patch 结果超过 {}KB，拒绝写入",
            MAX_PATCH_FILE_BYTES / 1024
        )));
    }
    Ok(())
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

async fn apply_targets(targets: &[&PatchTarget]) -> Result<(), ToolError> {
    for target in targets {
        match &target.updated {
            Some(content) => {
                if let Some(parent) = target.path.parent() {
                    tokio::fs::create_dir_all(parent).await.map_err(|err| {
                        ToolError::Failed(format!("创建目录 {} 失败: {err}", parent.display()))
                    })?;
                }
                tokio::fs::write(&target.path, content)
                    .await
                    .map_err(|err| {
                        ToolError::Failed(format!("写入 {} 失败: {err}", target.relative))
                    })?;
            }
            None => {
                let metadata = std::fs::symlink_metadata(&target.path).map_err(|err| {
                    ToolError::Failed(format!("读取 {} 失败: {err}", target.relative))
                })?;
                if metadata.is_dir() {
                    return Err(ToolError::Failed(format!(
                        "{} 是目录，file.patch 不删除目录",
                        target.relative
                    )));
                }
                tokio::fs::remove_file(&target.path).await.map_err(|err| {
                    ToolError::Failed(format!("删除 {} 失败: {err}", target.relative))
                })?;
            }
        }
    }
    Ok(())
}

fn checkpoint_root(workspace: &Workspace) -> PathBuf {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    workspace.root.hash(&mut hasher);
    std::env::temp_dir()
        .join("dimworld-agent-checkpoints")
        .join(format!("{:016x}", hasher.finish()))
}

fn create_checkpoint(workspace: &Workspace, targets: &[&PatchTarget]) -> Result<String, ToolError> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or_default();
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let id = format!("{}-{}-{}", std::process::id(), timestamp, sequence);
    let dir = checkpoint_root(workspace).join(&id);
    std::fs::create_dir_all(&dir)
        .map_err(|err| ToolError::Failed(format!("创建 checkpoint 目录失败: {err}")))?;
    restrict_checkpoint_permissions(&dir, true);
    let manifest = CheckpointManifest {
        version: 1,
        root: workspace.root.to_string_lossy().to_string(),
        files: targets
            .iter()
            .map(|target| CheckpointEntry {
                path: target.relative.clone(),
                content: target.original.clone(),
            })
            .collect(),
    };
    let bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|err| ToolError::Failed(format!("序列化 checkpoint 失败: {err}")))?;
    if let Err(error) = std::fs::write(dir.join("manifest.json"), bytes) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(ToolError::Failed(format!("写入 checkpoint 失败: {error}")));
    }
    restrict_checkpoint_permissions(&dir.join("manifest.json"), false);
    Ok(id)
}

#[cfg(unix)]
fn restrict_checkpoint_permissions(path: &Path, directory: bool) {
    use std::os::unix::fs::PermissionsExt;
    let mode = if directory { 0o700 } else { 0o600 };
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
}

#[cfg(not(unix))]
fn restrict_checkpoint_permissions(_path: &Path, _directory: bool) {}

fn load_checkpoint(
    workspace: &Workspace,
    checkpoint: &str,
) -> Result<CheckpointManifest, ToolError> {
    if checkpoint.is_empty()
        || checkpoint.len() > 128
        || !checkpoint
            .chars()
            .all(|value| value.is_ascii_alphanumeric() || value == '-' || value == '_')
    {
        return Err(ToolError::InvalidArguments("checkpoint id 无效".into()));
    }
    let dir = checkpoint_root(workspace).join(checkpoint);
    let bytes = std::fs::read(dir.join("manifest.json"))
        .map_err(|err| ToolError::Failed(format!("checkpoint 不存在或不可读: {err}")))?;
    let manifest: CheckpointManifest = serde_json::from_slice(&bytes)
        .map_err(|err| ToolError::Failed(format!("checkpoint 内容损坏: {err}")))?;
    if manifest.version != 1 {
        return Err(ToolError::Failed("不支持的 checkpoint 版本".into()));
    }
    if manifest.root != workspace.root.to_string_lossy() {
        return Err(ToolError::Denied("checkpoint 不属于当前工作区".into()));
    }
    Ok(manifest)
}

fn restore_checkpoint(workspace: &Workspace, checkpoint: &str) -> Result<usize, ToolError> {
    let manifest = load_checkpoint(workspace, checkpoint)?;
    let mut restored = 0;
    for entry in &manifest.files {
        let target = workspace.resolve(&entry.path, true)?;
        match &entry.content {
            Some(content) => {
                if let Ok(metadata) = std::fs::symlink_metadata(&target)
                    && metadata.file_type().is_symlink()
                {
                    return Err(ToolError::Denied(format!(
                        "{} 已变成符号链接，拒绝恢复写入",
                        entry.path
                    )));
                }
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|err| ToolError::Failed(format!("恢复时创建目录失败: {err}")))?;
                }
                std::fs::write(&target, content)
                    .map_err(|err| ToolError::Failed(format!("恢复 {} 失败: {err}", entry.path)))?;
            }
            None => {
                let Ok(metadata) = std::fs::symlink_metadata(&target) else {
                    continue;
                };
                if metadata.is_dir() {
                    return Err(ToolError::Failed(format!(
                        "{} 已被改成目录，无法删除",
                        entry.path
                    )));
                }
                std::fs::remove_file(&target)
                    .map_err(|err| ToolError::Failed(format!("删除 {} 失败: {err}", entry.path)))?;
            }
        }
        restored += 1;
    }
    Ok(restored)
}

fn search_code(
    workspace: &Workspace,
    root: &Path,
    mode: SearchMode,
    query: &str,
    limit: usize,
    case_sensitive: bool,
) -> Result<Value, ToolError> {
    let (files, mut truncated) = workspace.collect_files(root, 50_000)?;
    let reference_regex = if mode == SearchMode::References {
        let pattern = format!(r"\b{}\b", regex::escape(query));
        Some(
            regex::RegexBuilder::new(&pattern)
                .case_insensitive(!case_sensitive)
                .build()
                .map_err(|err| ToolError::InvalidArguments(format!("检索词无效: {err}")))?,
        )
    } else {
        None
    };
    let query_lower = query.to_lowercase();
    let mut matches = Vec::new();
    let mut files_scanned = 0usize;

    'files: for file in files {
        if files_scanned >= 50_000 {
            truncated = true;
            break;
        }
        let relative = workspace.display(&file);
        if relative.is_empty() {
            continue;
        }
        let Ok(metadata) = std::fs::metadata(&file) else {
            continue;
        };
        if metadata.len() > MAX_CODE_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = std::fs::read(&file) else {
            continue;
        };
        if bytes.contains(&0) {
            continue;
        }
        let Ok(content) = String::from_utf8(bytes) else {
            continue;
        };
        files_scanned += 1;
        for (line_index, line) in content.lines().enumerate() {
            let line_number = line_index + 1;
            match mode {
                SearchMode::Symbols => {
                    let Some((kind, symbol)) = match_symbol(line) else {
                        continue;
                    };
                    if !query.is_empty() {
                        let matches_query = if case_sensitive {
                            symbol.contains(query)
                        } else {
                            symbol.to_lowercase().contains(&query_lower)
                        };
                        if !matches_query {
                            continue;
                        }
                    }
                    let column = line.find(&symbol).map(|value| value + 1).unwrap_or(1);
                    matches.push(json!({
                        "path": relative,
                        "line": line_number,
                        "column": column,
                        "kind": kind,
                        "symbol": symbol,
                        "signature": truncate_chars(line.trim(), 240),
                    }));
                }
                SearchMode::Definition => {
                    let Some((kind, symbol)) = match_symbol(line) else {
                        continue;
                    };
                    let is_match = if case_sensitive {
                        symbol == query
                    } else {
                        symbol.to_lowercase() == query_lower
                    };
                    if !is_match {
                        continue;
                    }
                    let column = line.find(&symbol).map(|value| value + 1).unwrap_or(1);
                    matches.push(json!({
                        "path": relative,
                        "line": line_number,
                        "column": column,
                        "kind": kind,
                        "symbol": symbol,
                        "signature": truncate_chars(line.trim(), 240),
                    }));
                }
                SearchMode::References => {
                    let Some(regex) = reference_regex.as_ref() else {
                        continue;
                    };
                    let Some(found) = regex.find(line) else {
                        continue;
                    };
                    matches.push(json!({
                        "path": relative,
                        "line": line_number,
                        "column": found.start() + 1,
                        "text": truncate_chars(line.trim(), 300),
                    }));
                }
            }
            if matches.len() >= limit {
                truncated = true;
                break 'files;
            }
        }
    }

    Ok(json!({
        "mode": match mode {
            SearchMode::Symbols => "symbols",
            SearchMode::Definition => "definition",
            SearchMode::References => "references",
        },
        "query": query,
        "path": workspace.display(root),
        "count": matches.len(),
        "matches": matches,
        "files_scanned": files_scanned,
        "truncated": truncated,
    }))
}

fn match_symbol(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with('*') {
        return None;
    }
    for (kind, regex) in symbol_patterns() {
        let Some(captures) = regex.captures(line) else {
            continue;
        };
        let symbol = captures.get(1)?.as_str().to_string();
        if symbol == "fn" {
            continue;
        }
        return Some(((*kind).to_string(), symbol));
    }
    for (fallback_kind, regex) in dynamic_symbol_patterns() {
        let Some(captures) = regex.captures(line) else {
            continue;
        };
        let symbol = captures.get(2)?.as_str().to_string();
        let kind = captures
            .get(1)
            .map(|value| value.as_str().to_string())
            .unwrap_or_else(|| (*fallback_kind).to_string());
        return Some((kind, symbol));
    }
    None
}

fn symbol_patterns() -> &'static [(&'static str, Regex)] {
    static CELL: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    CELL.get_or_init(|| {
        vec![
            (
                "fn",
                Regex::new(
                    r#"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?(?:extern\s+"[^"]*"\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)"#,
                )
                .expect("fn 正则"),
            ),
            (
                "struct",
                Regex::new(
                    r"^\s*(?:pub(?:\([^)]*\))?\s+)?struct\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .expect("struct 正则"),
            ),
            (
                "enum",
                Regex::new(
                    r"^\s*(?:pub(?:\([^)]*\))?\s+)?enum\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .expect("enum 正则"),
            ),
            (
                "trait",
                Regex::new(
                    r"^\s*(?:pub(?:\([^)]*\))?\s+)?trait\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .expect("trait 正则"),
            ),
            (
                "type",
                Regex::new(
                    r"^\s*(?:pub(?:\([^)]*\))?\s+)?type\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .expect("type 正则"),
            ),
            (
                "union",
                Regex::new(
                    r"^\s*(?:pub(?:\([^)]*\))?\s+)?union\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .expect("union 正则"),
            ),
            (
                "mod",
                Regex::new(
                    r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .expect("mod 正则"),
            ),
            (
                "macro",
                Regex::new(r"^\s*macro_rules!\s+([A-Za-z_][A-Za-z0-9_]*)")
                    .expect("macro 正则"),
            ),
            (
                "const",
                Regex::new(
                    r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:const|static)\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .expect("const 正则"),
            ),
        ]
    })
}

fn dynamic_symbol_patterns() -> &'static [(&'static str, Regex)] {
    static CELL: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    CELL.get_or_init(|| {
        vec![
            (
                "js",
                Regex::new(
                    r"^\s*(?:export\s+)?(?:default\s+)?(?:async\s+)?(function|class|interface|type|enum)\s+([A-Za-z_$][A-Za-z0-9_$]*)",
                )
                .expect("js 正则"),
            ),
            (
                "python",
                Regex::new(
                    r"^\s*(?:async\s+)?(def|class)\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .expect("python 正则"),
            ),
        ]
    })
}

struct ParsedDiagnostics {
    diagnostics: Vec<Value>,
    truncated: bool,
}

fn parse_compiler_diagnostics(
    stdout: &str,
    workspace: &Workspace,
    cwd: &Path,
) -> ParsedDiagnostics {
    let mut diagnostics = Vec::new();
    let mut truncated = false;
    for line in stdout.lines() {
        if diagnostics.len() >= MAX_DIAGNOSTICS {
            truncated = true;
            break;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if value.get("reason").and_then(Value::as_str) != Some("compiler-message") {
            continue;
        }
        let message = &value["message"];
        if !message.is_object() {
            continue;
        }
        let level = message
            .get("level")
            .and_then(Value::as_str)
            .unwrap_or("error");
        let code = message
            .get("code")
            .and_then(|code| code.get("code"))
            .and_then(Value::as_str)
            .or_else(|| message.get("code").and_then(Value::as_str))
            .unwrap_or("");
        let text = message
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("未知诊断");
        let span = message
            .get("spans")
            .and_then(Value::as_array)
            .and_then(|spans| {
                spans
                    .iter()
                    .find(|span| span.get("is_primary").and_then(Value::as_bool) == Some(true))
                    .or_else(|| spans.first())
            });
        let file = span
            .and_then(|span| span.get("file_name"))
            .and_then(Value::as_str)
            .map(|file| {
                let path = Path::new(file);
                let absolute = if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    cwd.join(path)
                };
                workspace.display(&absolute)
            })
            .unwrap_or_default();
        let line_start = span
            .and_then(|span| span.get("line_start"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let line_end = span
            .and_then(|span| span.get("line_end"))
            .and_then(Value::as_u64)
            .unwrap_or(line_start);
        let column_start = span
            .and_then(|span| span.get("column_start"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let column_end = span
            .and_then(|span| span.get("column_end"))
            .and_then(Value::as_u64)
            .unwrap_or(column_start);
        let children: Vec<String> = message
            .get("children")
            .and_then(Value::as_array)
            .map(|children| {
                children
                    .iter()
                    .filter_map(|child| child.get("message").and_then(Value::as_str))
                    .take(3)
                    .map(|child| truncate_chars(child, 300))
                    .collect()
            })
            .unwrap_or_default();
        diagnostics.push(json!({
            "level": level,
            "code": code,
            "message": truncate_chars(text, 800),
            "file": file,
            "line": line_start,
            "column": column_start,
            "line_end": line_end,
            "column_end": column_end,
            "children": children,
            "rendered": message
                .get("rendered")
                .and_then(Value::as_str)
                .map(|rendered| tail_chars(rendered, 2_000))
                .unwrap_or_default(),
        }));
    }
    ParsedDiagnostics {
        diagnostics,
        truncated,
    }
}

fn truncate_chars(value: &str, limit: usize) -> String {
    let mut output = String::new();
    for (index, character) in value.chars().enumerate() {
        if index >= limit {
            output.push('…');
            break;
        }
        output.push(character);
    }
    output
}

fn tail_chars(value: &str, limit: usize) -> String {
    let total = value.chars().count();
    if total <= limit {
        return value.to_string();
    }
    value.chars().skip(total - limit).collect()
}

fn required_text(arguments: &Value, key: &str) -> Result<String, ToolError> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| ToolError::InvalidArguments(format!("缺少 {key}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(name: &str) -> Workspace {
        let root = std::env::temp_dir().join(format!(
            "dimworld-agent-coding-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or_default()
        ));
        Workspace::new(root).expect("创建工作区")
    }

    fn patch_tool(workspace: &Workspace) -> FilePatchTool {
        FilePatchTool {
            workspace: workspace.clone(),
        }
    }

    #[tokio::test]
    async fn patch_edits_multiple_files_and_rolls_back() {
        let workspace = temp_workspace("multi");
        std::fs::write(workspace.root.join("a.txt"), "one\ntwo\nthree\n").unwrap();
        std::fs::write(workspace.root.join("b.txt"), "alpha\n").unwrap();
        let patch = "\
--- a/a.txt
+++ b/a.txt
@@ -1,3 +1,4 @@
 one
+inserted
 two
 three
--- a/b.txt
+++ b/b.txt
@@ -1 +1 @@
-alpha
+beta
";
        let output = patch_tool(&workspace)
            .call(json!({"patch": patch}), &ToolContext::default())
            .await
            .expect("patch 成功");
        assert_eq!(
            std::fs::read_to_string(workspace.root.join("a.txt")).unwrap(),
            "one\ninserted\ntwo\nthree\n"
        );
        assert_eq!(
            std::fs::read_to_string(workspace.root.join("b.txt")).unwrap(),
            "beta\n"
        );
        assert_eq!(output["modified"], 2);
        let checkpoint = output["checkpoint"].as_str().expect("checkpoint");
        FileRollbackTool {
            workspace: workspace.clone(),
        }
        .call(json!({"checkpoint": checkpoint}), &ToolContext::default())
        .await
        .expect("回滚成功");
        assert_eq!(
            std::fs::read_to_string(workspace.root.join("a.txt")).unwrap(),
            "one\ntwo\nthree\n"
        );
        assert_eq!(
            std::fs::read_to_string(workspace.root.join("b.txt")).unwrap(),
            "alpha\n"
        );
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[tokio::test]
    async fn patch_rejects_bad_hunk_without_writing() {
        let workspace = temp_workspace("bad-hunk");
        std::fs::write(workspace.root.join("a.txt"), "one\ntwo\n").unwrap();
        let patch = "\
--- a/a.txt
+++ b/a.txt
@@ -1 +1 @@
-wrong
+changed
";
        let error = patch_tool(&workspace)
            .call(json!({"patch": patch}), &ToolContext::default())
            .await
            .expect_err("旧行不匹配应失败");
        assert!(error.to_string().contains("上下文不匹配"), "{error}");
        assert_eq!(
            std::fs::read_to_string(workspace.root.join("a.txt")).unwrap(),
            "one\ntwo\n"
        );
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[tokio::test]
    async fn patch_creates_and_deletes_files() {
        let workspace = temp_workspace("create-delete");
        std::fs::write(workspace.root.join("old.txt"), "old\n").unwrap();
        let patch = "\
--- /dev/null
+++ b/new.txt
@@ -0,0 +1,2 @@
+hello
+world
--- a/old.txt
+++ /dev/null
@@ -1 +0,0 @@
-old
";
        let output = patch_tool(&workspace)
            .call(json!({"patch": patch}), &ToolContext::default())
            .await
            .expect("patch 成功");
        assert_eq!(output["created"], 1);
        assert_eq!(output["deleted"], 1);
        assert_eq!(
            std::fs::read_to_string(workspace.root.join("new.txt")).unwrap(),
            "hello\nworld\n"
        );
        assert!(!workspace.root.join("old.txt").exists());
        let checkpoint = output["checkpoint"].as_str().expect("checkpoint");
        FileRollbackTool {
            workspace: workspace.clone(),
        }
        .call(json!({"checkpoint": checkpoint}), &ToolContext::default())
        .await
        .expect("回滚成功");
        assert!(!workspace.root.join("new.txt").exists());
        assert_eq!(
            std::fs::read_to_string(workspace.root.join("old.txt")).unwrap(),
            "old\n"
        );
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[tokio::test]
    async fn patch_preserves_crlf_and_missing_final_newline() {
        let workspace = temp_workspace("line-endings");
        std::fs::write(workspace.root.join("a.txt"), "one\r\ntwo\r\n").unwrap();
        std::fs::write(workspace.root.join("b.txt"), "old").unwrap();
        let patch = "\
--- a/a.txt
+++ b/a.txt
@@ -1,2 +1,2 @@
 one
-two
+three
--- a/b.txt
+++ b/b.txt
@@ -1 +1 @@
-old
\\ No newline at end of file
+new
\\ No newline at end of file
";
        patch_tool(&workspace)
            .call(json!({"patch": patch}), &ToolContext::default())
            .await
            .expect("patch 成功");
        assert_eq!(
            std::fs::read(workspace.root.join("a.txt")).unwrap(),
            b"one\r\nthree\r\n"
        );
        assert_eq!(std::fs::read(workspace.root.join("b.txt")).unwrap(), b"new");
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[test]
    fn parses_failed_test_output_with_location() {
        let workspace = temp_workspace("test-report");
        let stdout = "\
running 2 tests
test tests::passes ... ok
tests::fails --- FAILED

failures:

---- tests::fails stdout ----
thread 'tests::fails' panicked at src/lib.rs:12:5:
assertion `left == right` failed
  left: 1
 right: 2
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

failures:
    tests::fails

test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
";
        let report = parse_test_output(stdout, "", &workspace, &workspace.root);
        assert_eq!(report.passed, 1);
        assert_eq!(report.failed, 1);
        assert_eq!(report.failed_tests.len(), 1);
        assert_eq!(report.failed_tests[0]["name"], "tests::fails");
        assert_eq!(report.failed_tests[0]["file"], "src/lib.rs");
        assert_eq!(report.failed_tests[0]["line"], 12);
        assert_eq!(report.failed_tests[0]["column"], 5);
        assert!(
            report.failed_tests[0]["message"]
                .as_str()
                .unwrap()
                .contains("assertion")
        );
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[tokio::test]
    async fn code_search_finds_definitions_and_references() {
        let workspace = temp_workspace("search");
        let source = workspace.root.join("src");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(
            source.join("lib.rs"),
            "pub fn target() {}\nfn caller() { target(); }\n",
        )
        .unwrap();
        let tool = CodeSearchTool {
            workspace: workspace.clone(),
        };
        let definition = tool
            .call(
                json!({"mode": "definition", "query": "target"}),
                &ToolContext::default(),
            )
            .await
            .expect("定义检索");
        assert_eq!(definition["count"], 1);
        assert_eq!(definition["matches"][0]["path"], "src/lib.rs");
        let references = tool
            .call(
                json!({"mode": "references", "query": "target"}),
                &ToolContext::default(),
            )
            .await
            .expect("引用检索");
        assert_eq!(references["count"], 2);
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[test]
    fn compiler_diagnostics_parse_cargo_json() {
        let line = r#"{"reason":"compiler-message","message":{"level":"error","code":{"code":"E0308"},"message":"mismatched types","spans":[{"file_name":"src/main.rs","line_start":3,"line_end":3,"column_start":9,"column_end":10,"is_primary":true}],"children":[{"message":"expected i32"}]}}"#;
        let parsed = parse_compiler_diagnostics(
            line,
            &Workspace {
                root: PathBuf::from("C:/work"),
            },
            Path::new("C:/work"),
        );
        assert_eq!(parsed.diagnostics.len(), 1);
        assert_eq!(parsed.diagnostics[0]["code"], "E0308");
        assert_eq!(parsed.diagnostics[0]["line"], 3);
        assert_eq!(parsed.diagnostics[0]["file"], "src/main.rs");
    }
}
