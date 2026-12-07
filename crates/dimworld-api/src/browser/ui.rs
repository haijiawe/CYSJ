//! 项目内置浏览器：把 Agent 正在使用的无头 Chrome 暴露成一个可看的页面。
//!
//! Agent 的 `browser.*` 工具和这里的接口共用 `MediaServices::browser`，也共用
//! 同一个 CDP 端口与 profile。因此用户在 `/browser` 里打开的页面、点的按钮，
//! 和 Agent 看到的是同一个会话；这里不另起一套浏览器，避免“Agent 在一个页面、
//! 用户在另一个页面”的假象。

use super::*;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// 浏览器操作串行化。CDP 脚本每次都会新开连接，但同一个 tab 同时导航/截图
/// 会互相踩；单用户场景直接一把异步锁最稳。
fn browser_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn live_screenshot_path() -> PathBuf {
    // 按进程隔离，避免同一台机器上的多个实例互相覆盖截图。
    std::env::temp_dir()
        .join(format!("dimworld-browser-ui-{}", std::process::id()))
        .join("live.png")
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis())
        .unwrap_or(0)
}

fn browser_service(state: &Arc<ApiState>) -> Result<Arc<dyn BrowserPort>, ApiError> {
    if !state.extensions.is_enabled("browser") {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "浏览器扩展已关闭；在运行设置 → 工具目录里启用 browser",
        ));
    }
    state.services.browser.clone().ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "这个实例没有配置浏览器自动化（需要本机 Chrome/Edge 与 Node）",
        )
    })
}

fn service_error(error: impl std::fmt::Display) -> ApiError {
    ApiError::new(StatusCode::BAD_GATEWAY, error.to_string())
}

async fn snapshot(state: &Arc<ApiState>) -> Result<Value, ApiError> {
    let service = browser_service(state)?;
    let path = live_screenshot_path();
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(service_error)?;
    }
    let result = service
        .run(dimworld_services::BrowserRequest {
            action: "state".into(),
            path: Some(path),
            timeout_ms: Some(20_000),
            ..Default::default()
        })
        .await
        .map_err(service_error)?;
    let mut value = result.value;
    let stamp = now_ms();
    if let Some(object) = value.as_object_mut() {
        object.insert("available".into(), Value::Bool(true));
        object.insert("updated_at".into(), Value::from(stamp as u64));
        if let Some(screenshot) = object.get_mut("screenshot").and_then(Value::as_object_mut) {
            let width = screenshot.get("width").cloned().unwrap_or(Value::from(0));
            let height = screenshot.get("height").cloned().unwrap_or(Value::from(0));
            screenshot.insert(
                "url".into(),
                Value::String(format!("api/agent/browser/screenshot?v={stamp}")),
            );
            screenshot.insert("viewport_width".into(), width);
            screenshot.insert("viewport_height".into(), height);
            screenshot.remove("path");
        }
    }
    Ok(value)
}

/// `GET /api/agent/browser`：当前页面、可交互元素和一张最新截图。
pub(crate) async fn state(State(state): State<Arc<ApiState>>) -> Result<Json<Value>, ApiError> {
    let _guard = browser_lock().lock().await;
    Ok(Json(snapshot(&state).await?))
}

#[derive(Debug, Deserialize)]
pub(crate) struct BrowserAction {
    pub action: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub selector: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub submit: bool,
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
    #[serde(default)]
    pub dy: Option<f64>,
}

/// `POST /api/agent/browser/action`：用户从内置浏览器发起的导航、点击和输入。
pub(crate) async fn action(
    State(state): State<Arc<ApiState>>,
    Json(input): Json<BrowserAction>,
) -> Result<Json<Value>, ApiError> {
    let action = input.action.trim().to_ascii_lowercase();
    let mut request = dimworld_services::BrowserRequest {
        action: action.clone(),
        timeout_ms: Some(20_000),
        ..Default::default()
    };
    match action.as_str() {
        "open" => {
            let url = input
                .url
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "url 不能为空"))?;
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "只接受 http/https 地址",
                ));
            }
            // Agent 工具和用户页面共用同一套地址策略：默认拒绝回环/私网，
            // 只有宿主显式开启 browser_allow_local 才放开本地调试。
            if !state.browser_allow_local {
                let parsed = url::Url::parse(url).map_err(|error| {
                    ApiError::new(StatusCode::BAD_REQUEST, format!("无效地址：{error}"))
                })?;
                crate::agent_general::ensure_public_url(&parsed)
                    .await
                    .map_err(|error| ApiError::new(StatusCode::FORBIDDEN, error.to_string()))?;
            }
            request.url = Some(url.to_string());
        }
        "click" | "type" => {
            request.selector = Some(
                input
                    .selector
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "selector 不能为空"))?
                    .to_string(),
            );
            if action == "type" {
                request.text = input.text.clone();
                request.submit = input.submit;
            }
        }
        "click_at" => {
            request.x = Some(
                input
                    .x
                    .filter(|value| value.is_finite())
                    .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "x 必须是数字"))?,
            );
            request.y = Some(
                input
                    .y
                    .filter(|value| value.is_finite())
                    .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "y 必须是数字"))?,
            );
        }
        "scroll" => {
            request.dy = Some(
                input
                    .dy
                    .filter(|value| value.is_finite() && *value != 0.0)
                    .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "dy 必须是非零数字"))?,
            );
            if let (Some(x), Some(y)) = (
                input.x.filter(|value| value.is_finite()),
                input.y.filter(|value| value.is_finite()),
            ) {
                request.x = Some(x);
                request.y = Some(y);
            }
        }
        "insert_text" => {
            if let Some(selector) = input
                .selector
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                request.selector = Some(selector.to_string());
            }
            request.text = Some(
                input
                    .text
                    .as_deref()
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "text 不能为空"))?
                    .to_string(),
            );
            request.submit = input.submit;
        }
        "back" | "forward" | "reload" | "close" => {}
        _ => {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("不支持的浏览器动作：{action}"),
            ));
        }
    }

    let _guard = browser_lock().lock().await;
    let service = browser_service(&state)?;
    if action != "open" && action != "close" {
        crate::agent::guard_browser_current_page(
            &state,
            service.as_ref(),
            state.browser_allow_local,
        )
        .await
        .map_err(|error| ApiError::new(StatusCode::FORBIDDEN, error.to_string()))?;
    }
    let result = service.run(request).await.map_err(service_error)?;
    crate::agent::guard_browser_result(
        &state,
        service.as_ref(),
        &result.value,
        state.browser_allow_local,
    )
    .await
    .map_err(|error| ApiError::new(StatusCode::FORBIDDEN, error.to_string()))?;
    if action == "close" {
        return Ok(Json(json!({ "closed": true, "result": result.value })));
    }
    let state_value = snapshot(&state).await?;
    Ok(Json(json!({
        "result": result.value,
        "state": state_value,
    })))
}

/// `GET /api/agent/browser/screenshot`：最新一张页面截图。
pub(crate) async fn screenshot() -> Result<Response, ApiError> {
    // 和 state 共用一把锁，避免读到正在写入的半张 PNG。
    let _guard = browser_lock().lock().await;
    let path = live_screenshot_path();
    let bytes = tokio::fs::read(&path).await.map_err(|error| {
        ApiError::new(StatusCode::NOT_FOUND, format!("还没有浏览器截图：{error}"))
    })?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "no-store, max-age=0"),
        ],
        bytes,
    )
        .into_response())
}
