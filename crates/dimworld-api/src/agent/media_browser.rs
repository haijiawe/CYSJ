//! 媒体工具依赖的浏览器安全边界检查。

use super::*;

pub(super) async fn browser_current_url(
    service: &dyn dimworld_services::BrowserPort,
) -> Result<String, ToolError> {
    let result = service
        .run(dimworld_services::BrowserRequest {
            action: "eval".into(),
            expression: Some("location.href".into()),
            timeout_ms: Some(10_000),
            ..Default::default()
        })
        .await
        .map_err(|error| ToolError::Failed(format!("读取浏览器当前地址失败：{error}")))?;
    let raw = result
        .value
        .get("url")
        .and_then(Value::as_str)
        .or_else(|| result.value.get("value").and_then(Value::as_str))
        .unwrap_or_default()
        .trim();
    if raw.is_empty() {
        return Err(ToolError::Failed("浏览器没有返回当前地址".into()));
    }
    Ok(raw.to_string())
}

pub(crate) async fn ensure_browser_url_allowed(raw: &str) -> Result<(), ToolError> {
    let raw = raw.trim();
    // about:blank 和 Chrome 自己的错误页不承载外部内容；其余页面必须和
    // web.fetch 使用同一套公网地址校验。
    if raw == "about:blank" || raw.starts_with("chrome-error://") {
        return Ok(());
    }
    let parsed = url::Url::parse(raw)
        .map_err(|error| ToolError::Failed(format!("浏览器当前地址无效：{error}")))?;
    crate::agent_general::ensure_public_url(&parsed).await
}

pub(super) async fn reset_browser_to_blank(service: &dyn dimworld_services::BrowserPort) {
    let _ = service
        .run(dimworld_services::BrowserRequest {
            action: "open".into(),
            url: Some("about:blank".into()),
            timeout_ms: Some(10_000),
            ..Default::default()
        })
        .await;
}

pub(crate) async fn guard_browser_current_page(
    _state: &ApiState,
    service: &dyn dimworld_services::BrowserPort,
    allow_local: bool,
) -> Result<(), ToolError> {
    // 页面内置浏览器允许用户在本机调试时打开回环地址；Agent 工具不继承
    // 这个信任，始终只读公网，避免网页提示注入把工具变成内网读取器。
    if allow_local {
        return Ok(());
    }
    let current = browser_current_url(service).await?;
    ensure_browser_url_allowed(&current).await
}

pub(crate) async fn guard_browser_result(
    _state: &ApiState,
    service: &dyn dimworld_services::BrowserPort,
    value: &Value,
    allow_local: bool,
) -> Result<(), ToolError> {
    if allow_local {
        return Ok(());
    }
    if let Some(raw) = value.get("url").and_then(Value::as_str)
        && let Err(error) = ensure_browser_url_allowed(raw).await
    {
        // 页面可能被 302/JS 带到了本机；先脱离该页面，再拒绝把内容
        // 交给 Agent，避免提示注入继续读取本机接口。
        reset_browser_to_blank(service).await;
        return Err(error);
    }
    Ok(())
}
