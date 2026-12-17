//! 工具参数解析与 HTTP 客户端构建。

use super::*;

pub(super) fn required_text(arguments: &Value, key: &str) -> Result<String, ToolError> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| ToolError::InvalidArguments(format!("缺少 {key}")))
}

pub(super) fn optional_usize(arguments: &Value, key: &str, default: usize, max: usize) -> usize {
    arguments
        .get(key)
        .and_then(Value::as_u64)
        .map(|value| value as usize)
        .unwrap_or(default)
        .clamp(1, max)
}

/// 联网工具共用的客户端配置：不自动跟重定向（每一跳都要重新过公网校验），
/// 超时和 UA 也在这里统一。
pub(super) fn agent_http_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(AGENT_USER_AGENT)
}

/// 把域名钉死在一个已经校验过的公网地址上再发请求。
///
/// 只校验 DNS 不够：reqwest 请求时会自己再解析一次，攻击者可以在两次解析
/// 之间把域名指到 127.0.0.1 或内网，也就是常说的 DNS rebinding。这里校验完
/// 直接把地址塞进客户端，后续连接不再走系统解析，时间窗就没了。
pub(crate) async fn pinned_client(url: &Url) -> Result<reqwest::Client, ToolError> {
    let address = public_addresses(url)
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| ToolError::Failed("域名没有解析结果".into()))?;
    let host = url
        .host_str()
        .ok_or_else(|| ToolError::InvalidArguments("URL 缺少主机名".into()))?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let port = url
        .port_or_known_default()
        .ok_or_else(|| ToolError::InvalidArguments("URL 端口无效".into()))?;
    agent_http_builder()
        .resolve(&host, SocketAddr::new(address, port))
        .build()
        .map_err(|err| ToolError::Failed(format!("创建 HTTP 客户端失败: {err}")))
}
