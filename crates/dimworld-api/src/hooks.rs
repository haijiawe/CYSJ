//! 本地插件钩子：生成消息、抽取记忆之后，把事件 POST 给本机回环地址上的
//! 外部进程。只允许 `127.0.0.1` / `localhost` / `::1`，避免变成任意 URL 的
//! SSRF 出口；钩子失败只记日志，不阻塞生成，也不重试。
//!
//! 配置在 `<data-dir>/hooks.json`：
//! ```json
//! {"version":1,"hooks":[
//!   {"id":"local-log","event":"message_created","url":"http://127.0.0.1:9000/dimworld","enabled":true,"timeout_ms":3000}
//! ]}
//! ```

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;
use tracing::warn;

const DEFAULT_TIMEOUT_MS: u64 = 3_000;
const MAX_TIMEOUT_MS: u64 = 10_000;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HookSpec {
    pub id: String,
    /// 事件名；`*` 表示所有事件。
    pub event: String,
    pub url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct HookFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    hooks: Vec<HookSpec>,
}

static CONFIG: OnceLock<RwLock<Vec<HookSpec>>> = OnceLock::new();
static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

fn config() -> &'static RwLock<Vec<HookSpec>> {
    CONFIG.get_or_init(|| RwLock::new(Vec::new()))
}

fn client() -> &'static reqwest::Client {
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            // 本地监听器也可能 30x 跳到别处，不跟。
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// 启动时调用一次；数据目录只认第一次，之后 reload 都读同一份。
pub fn init(data_dir: &Path) {
    let _ = DATA_DIR.set(data_dir.to_path_buf());
    reload();
}

/// 重新读 `hooks.json`。返回当前生效（enabled 且地址合法）的条数。
pub fn reload() -> usize {
    let Some(dir) = DATA_DIR.get() else {
        return 0;
    };
    let path = dir.join("hooks.json");
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            if let Ok(mut hooks) = config().write() {
                hooks.clear();
            }
            return 0;
        }
        Err(err) => {
            warn!(path = %path.display(), error = %err, "读不到钩子配置，沿用旧配置");
            return active_count();
        }
    };
    let hooks = match parse_hooks(&raw) {
        Ok(hooks) => hooks,
        Err(err) => {
            warn!(path = %path.display(), error = %err, "钩子配置解析失败，沿用旧配置");
            return active_count();
        }
    };
    let active = hooks.iter().filter(|hook| hook.enabled).count();
    if let Ok(mut slot) = config().write() {
        *slot = hooks;
    }
    active
}

fn active_count() -> usize {
    config()
        .read()
        .map(|hooks| hooks.iter().filter(|hook| hook.enabled).count())
        .unwrap_or(0)
}

fn parse_hooks(raw: &str) -> Result<Vec<HookSpec>, serde_json::Error> {
    let file: HookFile = serde_json::from_str(raw)?;
    let mut out = Vec::new();
    for hook in file.hooks {
        if hook.id.trim().is_empty() {
            warn!("跳过没有 id 的钩子");
            continue;
        }
        if hook.event.trim().is_empty() {
            warn!(hook = %hook.id, "跳过没有 event 的钩子");
            continue;
        }
        if !is_loopback_url(&hook.url) {
            warn!(hook = %hook.id, url = %hook.url, "只允许本机回环地址，已跳过");
            continue;
        }
        out.push(hook);
    }
    Ok(out)
}

/// http/https + 本机回环，其余一律拒绝。
fn is_loopback_url(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw.trim()) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    matches!(
        url.host_str(),
        Some("127.0.0.1" | "localhost" | "::1" | "[::1]")
    )
}

/// 触发一个事件。不等待结果：每个命中钩子各起一个 task，失败只记日志。
pub fn emit(event: &str, payload: Value) {
    let hooks: Vec<HookSpec> = config()
        .read()
        .map(|hooks| {
            hooks
                .iter()
                .filter(|hook| hook.enabled && (hook.event == event || hook.event == "*"))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    if hooks.is_empty() {
        return;
    }
    let mut body = payload;
    if let Some(object) = body.as_object_mut() {
        object.insert("event".into(), json!(event));
        object.insert("at_ms".into(), json!(dimworld_store::current_time_ms()));
    }
    for hook in hooks {
        let body = body.clone();
        let url = hook.url.clone();
        let id = hook.id.clone();
        let timeout = Duration::from_millis(
            hook.timeout_ms
                .unwrap_or(DEFAULT_TIMEOUT_MS)
                .clamp(200, MAX_TIMEOUT_MS),
        );
        tokio::spawn(async move {
            let mut failure = None;
            // 本地监听器偶尔会在重载/重启时漏一次，给一次 300ms 后的重试。
            for attempt in 0..2 {
                match client()
                    .post(&url)
                    .timeout(timeout)
                    .json(&body)
                    .send()
                    .await
                {
                    Ok(response) if response.status().is_success() => return,
                    Ok(response) => {
                        failure = Some(format!("status {}", response.status()));
                    }
                    Err(err) => failure = Some(err.to_string()),
                }
                if attempt == 0 {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
            }
            if let Some(reason) = failure {
                warn!(hook = %id, error = %reason, "钩子重试后仍失败");
            }
        });
    }
}

pub(crate) async fn list_hooks() -> axum::Json<Value> {
    let path = DATA_DIR
        .get()
        .map(|dir| dir.join("hooks.json").display().to_string());
    let hooks: Vec<HookSpec> = config()
        .read()
        .map(|hooks| hooks.clone())
        .unwrap_or_default();
    axum::Json(json!({"path": path, "hooks": hooks}))
}

#[derive(Debug, Deserialize)]
pub(crate) struct HooksUpdate {
    #[serde(default)]
    pub(crate) hooks: Vec<HookSpec>,
}

/// 写入 `hooks.json` 并立即重载。只做语法和回环校验，不替调用方改字段。
pub(crate) async fn save_hooks(
    axum::Json(body): axum::Json<HooksUpdate>,
) -> Result<axum::Json<Value>, crate::ApiError> {
    let Some(dir) = DATA_DIR.get() else {
        return Err(crate::ApiError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "钩子模块还没初始化",
        ));
    };
    for hook in &body.hooks {
        if hook.id.trim().is_empty() {
            return Err(crate::ApiError::new(
                axum::http::StatusCode::BAD_REQUEST,
                "钩子 id 不能为空",
            ));
        }
        if hook.event.trim().is_empty() {
            return Err(crate::ApiError::new(
                axum::http::StatusCode::BAD_REQUEST,
                format!("钩子 {} 的 event 不能为空", hook.id),
            ));
        }
        if !is_loopback_url(&hook.url) {
            return Err(crate::ApiError::new(
                axum::http::StatusCode::BAD_REQUEST,
                format!("钩子 {} 只允许本机回环地址", hook.id),
            ));
        }
    }
    let path = dir.join("hooks.json");
    let file = HookFile {
        version: 1,
        hooks: body.hooks,
    };
    let raw = serde_json::to_string_pretty(&file).map_err(|err| {
        crate::ApiError::new(axum::http::StatusCode::BAD_REQUEST, err.to_string())
    })?;
    if let Err(err) = std::fs::write(&path, raw) {
        return Err(crate::ApiError::new(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("写不了 {}: {err}", path.display()),
        ));
    }
    let active = reload();
    Ok(axum::Json(json!({
        "ok": true,
        "active": active,
        "path": path.display().to_string(),
    })))
}

pub(crate) async fn reload_hooks() -> axum::Json<Value> {
    let active = reload();
    axum::Json(json!({"ok": true, "active": active}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loopback_http_urls_are_accepted() {
        assert!(is_loopback_url("http://127.0.0.1:9000/hook"));
        assert!(is_loopback_url("https://localhost/hook"));
        assert!(is_loopback_url("http://[::1]:9000/hook"));
        assert!(!is_loopback_url("http://192.168.1.9:9000/hook"));
        assert!(!is_loopback_url("http://example.com/hook"));
        assert!(!is_loopback_url("ftp://127.0.0.1/hook"));
        assert!(!is_loopback_url("not a url"));
    }

    #[test]
    fn parse_filters_bad_hosts_but_keeps_disabled_hooks() {
        let raw = r#"{"version":1,"hooks":[
            {"id":"ok","event":"message_created","url":"http://127.0.0.1:9000/a"},
            {"id":"remote","event":"message_created","url":"http://10.0.0.5/a"},
            {"id":"off","event":"*","url":"http://localhost:9000/b","enabled":false}
        ]}"#;
        let hooks = parse_hooks(raw).expect("parse");
        assert_eq!(hooks.len(), 2);
        assert!(hooks.iter().any(|hook| hook.id == "off"));
        assert!(!hooks.iter().any(|hook| hook.id == "remote"));
    }
}
