//! 运行环境快照（D01）。
//!
//! 每次运行在数据目录下留一份 `environment.json`，记录这次是在什么机器、什么
//! 工具链、哪个提交上跑的。写盘失败只记日志，绝不影响运行本身；模型也不会看到
//! 它，除非通过 `environment.read` 主动查。

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde_json::{Value, json};

static VERSIONS: OnceLock<Value> = OnceLock::new();

fn probe(program: &str, args: &[&str]) -> Option<String> {
    let mut command = std::process::Command::new(program);
    command.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // 不弹控制台窗口。
        command.creation_flags(0x0800_0000);
    }
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn versions() -> &'static Value {
    VERSIONS.get_or_init(|| {
        json!({
            "rustc": probe("rustc", &["--version"]),
            "cargo": probe("cargo", &["--version"]),
            "node": probe("node", &["--version"]),
            "python": probe("python", &["--version"]),
            "git": probe("git", &["--version"]),
        })
    })
}

/// 读 `.git/HEAD` 判断当前提交，不调用 git，避免拖慢启动。
fn git_head(workspace: &Path) -> Option<String> {
    let git = workspace.join(".git");
    let head = std::fs::read_to_string(git.join("HEAD")).ok()?;
    let head = head.trim();
    let Some(reference) = head.strip_prefix("ref: ") else {
        return Some(head.to_string());
    };
    std::fs::read_to_string(git.join(reference))
        .ok()
        .map(|value| value.trim().to_string())
}

pub struct EnvironmentSnapshot<'a> {
    pub run_id: &'a str,
    pub workspace: &'a Path,
    pub model: &'a str,
    pub tool_profile: &'a str,
    pub tool_count: usize,
}

/// 写入 `<data>/agent_env/<run_id>.json`，同时覆盖一份 `environment.json`。
/// 返回实际写入的路径；失败返回 `None`，调用方只记日志。
pub fn write(data_root: &Path, snapshot: EnvironmentSnapshot<'_>) -> Option<PathBuf> {
    let dir = data_root.join("agent_env");
    std::fs::create_dir_all(&dir).ok()?;
    let value = json!({
        "schema": 1,
        "run_id": snapshot.run_id,
        "at_ms": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_millis() as u64)
            .unwrap_or_default(),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "cwd": std::env::current_dir().ok().map(|path| path.display().to_string()),
        "workspace": snapshot.workspace.display().to_string(),
        "git_head": git_head(snapshot.workspace),
        "model": snapshot.model,
        "tool_profile": snapshot.tool_profile,
        "tool_count": snapshot.tool_count,
        "versions": versions(),
    });
    let text = serde_json::to_string_pretty(&value).ok()?;
    let path = dir.join(format!("{}.json", snapshot.run_id));
    std::fs::write(&path, &text).ok()?;
    let _ = std::fs::write(dir.join("environment.json"), &text);
    Some(path)
}
