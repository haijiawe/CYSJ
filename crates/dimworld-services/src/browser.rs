//! 内置浏览器 CDP 端口。

use super::*;
use std::path::PathBuf;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// 浏览器自动化（Chrome DevTools Protocol）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BrowserRequest {
    pub action: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub selector: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub submit: bool,
    /// 截图坐标点击（CSS 像素，相对页面视口左上角）。
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
    /// 纵向滚动像素；正数向下，负数向上。
    #[serde(default)]
    pub dy: Option<f64>,
    #[serde(default)]
    pub path: Option<PathBuf>,
    #[serde(default)]
    pub expression: Option<String>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserResult {
    pub value: serde_json::Value,
}

#[async_trait]
pub trait BrowserPort: Send + Sync {
    async fn run(&self, request: BrowserRequest) -> Result<BrowserResult, ServiceError>;
}

/// 用本机 Node 驱动 Chrome CDP；脚本编译进二进制，不依赖项目目录。
pub struct CdpBrowser {
    node: String,
    profile: PathBuf,
    port: u16,
    /// 同一个 Chrome 的导航、点击和截图必须串行；Agent 工具与内置浏览器
    /// 页面会并发调用，靠这把锁避免两个 CDP 会话同时改同一个 tab。
    lock: tokio::sync::Mutex<()>,
}

impl CdpBrowser {
    pub fn new(profile_root: impl Into<PathBuf>) -> Self {
        let port = std::env::var("DIMWORLD_BROWSER_PORT")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(9333);
        Self {
            node: std::env::var("DIMWORLD_NODE").unwrap_or_else(|_| "node".into()),
            profile: profile_root.into().join("browser-profile"),
            port,
            lock: tokio::sync::Mutex::new(()),
        }
    }

    fn script_path() -> Result<PathBuf, ServiceError> {
        static SCRIPT: std::sync::OnceLock<Result<PathBuf, String>> = std::sync::OnceLock::new();
        SCRIPT
            .get_or_init(|| {
                let path = std::env::temp_dir().join("dimworld-browser-cdp.mjs");
                let source = include_str!("../../../tools/browser-cdp.mjs");
                std::fs::write(&path, source).map_err(|error| error.to_string())?;
                Ok(path)
            })
            .clone()
            .map_err(ServiceError::Protocol)
    }
}

#[async_trait]
impl BrowserPort for CdpBrowser {
    async fn run(&self, request: BrowserRequest) -> Result<BrowserResult, ServiceError> {
        let _guard = self.lock.lock().await;
        let script = Self::script_path()?;
        let payload = serde_json::json!({
            "action": request.action,
            "url": request.url,
            "selector": request.selector,
            "text": request.text,
            "submit": request.submit,
            "x": request.x,
            "y": request.y,
            "dy": request.dy,
            "path": request.path,
            "expression": request.expression,
            "timeout_ms": request.timeout_ms,
            "port": self.port,
            "profile": self.profile,
        });
        let mut command = tokio::process::Command::new(&self.node);
        command.arg(script).arg(payload.to_string());
        let timeout =
            std::time::Duration::from_millis(request.timeout_ms.unwrap_or(30_000).max(5_000));
        let output = tokio::time::timeout(timeout, command.output())
            .await
            .map_err(|_| ServiceError::Protocol("浏览器操作超时".into()))??;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let line = stdout
            .lines()
            .rev()
            .find(|line| line.trim_start().starts_with('{'))
            .ok_or_else(|| {
                ServiceError::Protocol(format!(
                    "浏览器脚本没有返回 JSON：{}",
                    truncate(stderr.trim(), 400)
                ))
            })?;
        let value: serde_json::Value = serde_json::from_str(line)
            .map_err(|error| ServiceError::Protocol(format!("浏览器返回 JSON 无效：{error}")))?;
        if value.get("ok").and_then(serde_json::Value::as_bool) != Some(true) {
            return Err(ServiceError::Protocol(
                value
                    .get("error")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("浏览器操作失败")
                    .to_string(),
            ));
        }
        Ok(BrowserResult { value })
    }
}

