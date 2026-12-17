//! 受限响应读取与公网地址校验（防 SSRF）。

use super::*;

pub(super) async fn read_limited<R: AsyncRead + Unpin>(
    mut reader: R,
    limit: usize,
) -> Result<(String, bool), ToolError> {
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 8192];
    let mut truncated = false;
    loop {
        let read = reader
            .read(&mut buffer)
            .await
            .map_err(|err| ToolError::Failed(format!("读取输出失败: {err}")))?;
        if read == 0 {
            break;
        }
        if bytes.len() + read > limit {
            bytes.extend_from_slice(&buffer[..limit.saturating_sub(bytes.len())]);
            truncated = true;
            break;
        }
        bytes.extend_from_slice(&buffer[..read]);
    }
    Ok((String::from_utf8_lossy(&bytes).to_string(), truncated))
}

pub(super) async fn read_limited_response(
    response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, ToolError> {
    let mut stream = response.bytes_stream();
    let mut output = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|err| ToolError::Failed(format!("读取响应失败: {err}")))?;
        if output.len() + chunk.len() > limit {
            output.extend_from_slice(&chunk[..limit.saturating_sub(output.len())]);
            break;
        }
        output.extend_from_slice(&chunk);
    }
    Ok(output)
}

pub(crate) async fn public_addresses(url: &Url) -> Result<Vec<IpAddr>, ToolError> {
    if url.scheme() != "http" && url.scheme() != "https" {
        return Err(ToolError::Denied("只允许 http/https 地址".into()));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ToolError::Denied("URL 不能包含用户名或密码".into()));
    }
    let host = url
        .host_str()
        .ok_or_else(|| ToolError::InvalidArguments("URL 缺少主机名".into()))?;
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return Err(ToolError::Denied("拒绝访问本机或内网主机".into()));
    }
    let port = url
        .port_or_known_default()
        .ok_or_else(|| ToolError::InvalidArguments("URL 端口无效".into()))?;
    let lookup = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::net::lookup_host((host.as_str(), port)),
    )
    .await
    .map_err(|_| ToolError::Failed("DNS 解析超时".into()))?
    .map_err(|err| ToolError::Failed(format!("DNS 解析失败: {err}")))?;
    let mut addresses = Vec::new();
    for address in lookup {
        if !is_public_ip(address.ip()) {
            return Err(ToolError::Denied(format!(
                "拒绝访问本机或内网地址 {}",
                address.ip()
            )));
        }
        addresses.push(address.ip());
    }
    if addresses.is_empty() {
        return Err(ToolError::Failed("域名没有解析结果".into()));
    }
    Ok(addresses)
}

/// 只回答「这个地址能不能去」。真正发请求的路径用 [`pinned_client`] 把地址
/// 钉住，这里留给浏览器导航这类自己解析域名的调用方。
pub(crate) async fn ensure_public_url(url: &Url) -> Result<(), ToolError> {
    public_addresses(url).await.map(|_| ())
}

pub(super) fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(value) => is_public_v4(value),
        IpAddr::V6(value) => is_public_v6(value),
    }
}

pub(super) fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    if a == 0 || a == 10 || a == 127 || a >= 224 {
        return false;
    }
    if a == 100 && (64..=127).contains(&b) {
        return false;
    }
    if a == 169 && b == 254 {
        return false;
    }
    if a == 172 && (16..=31).contains(&b) {
        return false;
    }
    if a == 192 && b == 168 {
        return false;
    }
    if a == 192 && b == 0 && (c == 0 || c == 2) {
        return false;
    }
    if a == 198 && b == 51 && c == 100 {
        return false;
    }
    if a == 203 && b == 0 && c == 113 {
        return false;
    }
    true
}

pub(super) fn is_public_v6(ip: Ipv6Addr) -> bool {
    if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() {
        return false;
    }
    let segments = ip.segments();
    if (segments[0] & 0xfe00) == 0xfc00 || (segments[0] & 0xffc0) == 0xfe80 {
        return false;
    }
    // IPv4-mapped 地址按 IPv4 规则再判一次，避免 ::ffff:127.0.0.1 绕过。
    if segments[0..5].iter().all(|value| *value == 0) && segments[5] == 0xffff {
        let value = Ipv4Addr::new(
            (segments[6] >> 8) as u8,
            segments[6] as u8,
            (segments[7] >> 8) as u8,
            segments[7] as u8,
        );
        return is_public_v4(value);
    }
    true
}
