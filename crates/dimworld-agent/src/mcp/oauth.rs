//! MCP OAuth token 刷新与授权码交换。

use super::http::form_encode;
use super::*;

/// authorization code / refresh token 换回的一组 token。
#[derive(Debug, Clone)]
pub struct McpOAuthTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at_ms: Option<u64>,
}

#[derive(Debug)]
pub(super) struct OAuthTokenResponse {
    pub(super) access_token: String,
    pub(super) refresh_token: Option<String>,
    pub(super) expires_at_ms: Option<u64>,
}

impl OAuthTokenResponse {
    fn into_tokens(self) -> McpOAuthTokens {
        McpOAuthTokens {
            access_token: self.access_token,
            refresh_token: self.refresh_token,
            expires_at_ms: self.expires_at_ms,
        }
    }
}

pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

pub(super) fn oauth_token_is_fresh(oauth: &McpOAuthConfig) -> bool {
    if oauth.access_token.trim().is_empty() {
        return false;
    }
    match oauth.expires_at_ms {
        // 留 30 秒余量，避免请求发出时刚好过期。
        Some(expires_at_ms) => expires_at_ms > now_ms().saturating_add(30_000),
        None => true,
    }
}

/// access token 是否仍在有效期内。API 层在连接前用它决定是否写回新 token。
pub fn mcp_oauth_token_is_fresh(oauth: &McpOAuthConfig) -> bool {
    oauth_token_is_fresh(oauth)
}

/// 只用 refresh token 换一组新 token，不自动回退 client credentials。
///
/// 授权服务器轮换 refresh token 时，调用方必须把返回的 refresh token 写回配置，
/// 否则下一次刷新会拿着已失效的旧 token 再试。
pub async fn refresh_mcp_oauth_token(oauth: &McpOAuthConfig) -> Result<McpOAuthTokens, McpError> {
    if oauth.token_url.trim().is_empty() || oauth.client_id.trim().is_empty() {
        return Err(McpError::Protocol(
            "MCP OAuth 刷新 token 需要 token_url 和 client_id".into(),
        ));
    }
    if oauth.refresh_token.trim().is_empty() {
        return Err(McpError::Protocol(
            "MCP OAuth 没有 refresh_token，无法刷新".into(),
        ));
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;
    let mut form = vec![
        ("grant_type", "refresh_token".to_string()),
        ("refresh_token", oauth.refresh_token.clone()),
        ("client_id", oauth.client_id.clone()),
    ];
    if !oauth.client_secret.is_empty() {
        form.push(("client_secret", oauth.client_secret.clone()));
    }
    let response = request_oauth_token(&client, oauth, form).await?;
    Ok(response.into_tokens())
}

pub(super) async fn fetch_oauth_token(
    client: &reqwest::Client,
    oauth: &McpOAuthConfig,
) -> Result<String, McpError> {
    if oauth_token_is_fresh(oauth) {
        return Ok(oauth.access_token.clone());
    }
    if !oauth.refresh_token.trim().is_empty() {
        let mut form = vec![
            ("grant_type", "refresh_token".to_string()),
            ("refresh_token", oauth.refresh_token.clone()),
            ("client_id", oauth.client_id.clone()),
        ];
        if !oauth.client_secret.is_empty() {
            form.push(("client_secret", oauth.client_secret.clone()));
        }
        match request_oauth_token(client, oauth, form).await {
            Ok(response) => {
                let token = response.access_token.clone();
                return Ok(token);
            }
            Err(err) => {
                tracing::warn!(
                    target: "dimworld_agent::mcp",
                    error = %err,
                    "MCP OAuth refresh token 失败，尝试 client credentials"
                );
            }
        }
    }
    if oauth.token_url.trim().is_empty() || oauth.client_id.trim().is_empty() {
        return Err(McpError::Protocol(
            "MCP OAuth 需要先完成授权，或配置 token_url 和 client_id".into(),
        ));
    }
    if oauth.client_secret.is_empty() {
        return Err(McpError::Protocol(
            "MCP OAuth 没有可用 access token，且未配置 client_secret".into(),
        ));
    }
    let mut form = vec![
        ("grant_type", "client_credentials".to_string()),
        ("client_id", oauth.client_id.clone()),
        ("client_secret", oauth.client_secret.clone()),
    ];
    if !oauth.scope.trim().is_empty() {
        form.push(("scope", oauth.scope.clone()));
    }
    let response = request_oauth_token(client, oauth, form).await?;
    Ok(response.access_token)
}

/// 用授权码换取 token。回调处理在 API 层，这里只负责协议细节。
pub async fn exchange_mcp_authorization_code(
    oauth: &McpOAuthConfig,
    code: &str,
    code_verifier: &str,
    redirect_uri: &str,
) -> Result<McpOAuthTokens, McpError> {
    if oauth.token_url.trim().is_empty() || oauth.client_id.trim().is_empty() {
        return Err(McpError::Protocol(
            "MCP OAuth 授权码换取 token 需要 token_url 和 client_id".into(),
        ));
    }
    if code.trim().is_empty() {
        return Err(McpError::Protocol("MCP OAuth 授权码为空".into()));
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;
    let mut form = vec![
        ("grant_type", "authorization_code".to_string()),
        ("code", code.to_string()),
        ("redirect_uri", redirect_uri.to_string()),
        ("client_id", oauth.client_id.clone()),
    ];
    if !oauth.client_secret.is_empty() {
        form.push(("client_secret", oauth.client_secret.clone()));
    }
    if !code_verifier.trim().is_empty() {
        form.push(("code_verifier", code_verifier.to_string()));
    }
    let response = request_oauth_token(&client, oauth, form).await?;
    Ok(response.into_tokens())
}

/// 校验 token 端点：OAuth 凭据只能通过 HTTPS 发送，避免明文传输。
fn validated_oauth_token_url(raw: &str) -> Result<Url, McpError> {
    let url = Url::parse(raw.trim())
        .map_err(|err| McpError::Protocol(format!("MCP OAuth token_url 无效: {err}")))?;
    if url.scheme() != "https" {
        return Err(McpError::Protocol(
            "MCP OAuth token_url 必须使用 https://，拒绝明文传输凭据".into(),
        ));
    }
    if url.host_str().is_none() {
        return Err(McpError::Protocol(
            "MCP OAuth token_url 缺少主机名".into(),
        ));
    }
    Ok(url)
}

pub(super) async fn request_oauth_token(
    client: &reqwest::Client,
    oauth: &McpOAuthConfig,
    form: Vec<(&str, String)>,
) -> Result<OAuthTokenResponse, McpError> {
    let token_url = validated_oauth_token_url(&oauth.token_url)?;
    let body = form
        .iter()
        .map(|(key, value)| format!("{}={}", form_encode(key), form_encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let response = client
        .post(token_url)
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(McpError::Protocol(format!(
            "MCP OAuth token 获取失败 {status}: {body}"
        )));
    }
    let body: Value = response.json().await?;
    let access_token = body["access_token"]
        .as_str()
        .filter(|token| !token.is_empty())
        .ok_or_else(|| McpError::Protocol("MCP OAuth 响应缺少 access_token".into()))?
        .to_string();
    let refresh_token = body["refresh_token"]
        .as_str()
        .filter(|token| !token.is_empty())
        .map(str::to_string);
    let expires_at_ms = body["expires_in"]
        .as_u64()
        .map(|seconds| now_ms().saturating_add(seconds.saturating_mul(1000)));
    Ok(OAuthTokenResponse {
        access_token,
        refresh_token,
        expires_at_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oauth_token_url_only_accepts_https() {
        assert!(validated_oauth_token_url("https://example.com/token").is_ok());
        for raw in [
            "http://example.com/token",
            "http://127.0.0.1:9000/token",
            "ftp://example.com/token",
            "not a url",
            "https://",
        ] {
            let err = validated_oauth_token_url(raw)
                .expect_err("非 HTTPS 或无效的 token_url 应被拒绝");
            assert!(err.to_string().contains("token_url"), "{raw}: {err}");
        }
    }
}
