// 从 coding/mod.rs 拆出：测试运行工具与 MSVC 工具链探测。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

pub(crate) struct TestRunTool {
    pub(crate) workspace: Workspace,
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

pub(crate) struct TestToolchain {
    pub(crate) vcvars: String,
    pub(crate) env: Vec<(String, String)>,
}

pub(crate) fn test_command_with_toolchain(command: &str) -> (String, Option<TestToolchain>) {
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
pub(crate) fn path_has_program(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths).any(|directory| {
                directory.join(name).is_file() || directory.join(format!("{name}.exe")).is_file()
            })
        })
        .unwrap_or(false)
}

#[cfg(windows)]
pub(crate) fn find_vcvars64() -> Option<PathBuf> {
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
pub(crate) fn msvc_env(vcvars: &Path) -> Option<Vec<(String, String)>> {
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
pub(crate) fn latest_msvc_tools(root: &Path) -> Option<PathBuf> {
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
pub(crate) fn latest_windows_sdk() -> Option<(PathBuf, String)> {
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
pub(crate) fn env_with_paths(key: &str, paths: &[PathBuf]) -> (String, String) {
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
pub(crate) struct ParsedTests {
    pub(crate) passed: usize,
    pub(crate) failed: usize,
    pub(crate) ignored: usize,
    pub(crate) tests: Vec<Value>,
    pub(crate) failed_tests: Vec<Value>,
    pub(crate) compile_errors: Vec<String>,
    pub(crate) truncated: bool,
}

pub(crate) fn parse_test_output(
    stdout: &str,
    stderr: &str,
    workspace: &Workspace,
    cwd: &Path,
) -> ParsedTests {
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

pub(crate) fn failure_json(
    name: &str,
    lines: &[String],
    workspace: &Workspace,
    cwd: &Path,
) -> Value {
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

pub(crate) fn parse_test_location(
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

pub(crate) fn parse_test_case_line(line: &str) -> Option<(String, &'static str)> {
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

pub(crate) fn parse_test_result_line(line: &str) -> Option<(usize, usize, usize)> {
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

pub(crate) fn is_compile_error_line(line: &str) -> bool {
    line.starts_with("error[") || line.starts_with("error: could not compile")
}
