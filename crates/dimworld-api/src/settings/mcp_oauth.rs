//! MCP OAuth 授权、回调与端点发现。

use super::config::*;
use super::ops::*;
use super::*;

/// 开始一次 interactive authorization code 授权。返回浏览器应打开的授权 URL；
/// 回调地址默认取当前请求的 Host，也可以由前端显式传入。
pub async fn start_oauth(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
    headers: HeaderMap,
    Json(body): Json<OAuthStartBody>,
) -> Result<Json<Value>, ApiError> {
    let path = config_path(&state)?;
    let root = read_config(&path)?;
    let Some((effective, server)) = find_server_value(&root, name.trim())? else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("MCP server 不存在: {name}"),
        ));
    };
    let oauth = server
        .get("oauth")
        .and_then(Value::as_object)
        .ok_or_else(|| bad_request("该 MCP server 没有 oauth 配置"))?;
    let read_text = |key: &str| {
        oauth
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let client_id =
        read_text("client_id").ok_or_else(|| bad_request("MCP OAuth 缺少 client_id"))?;
    let mut authorization_url = read_text("authorization_url");
    let mut token_url = read_text("token_url");
    // RFC 9728：配置里没写端点时，从 server 的 URL 反查受保护资源元数据，
    // 再顺着 authorization_servers 拿到授权服务器元数据。发现的端点会写回
    // 配置，因为回调阶段只读配置、拿不到这次请求里的内存值。
    if authorization_url.is_none() || token_url.is_none() {
        let resource = server
            .get("url")
            .or_else(|| server.get("endpoint"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .ok_or_else(|| bad_request("MCP OAuth 缺少端点，且该 server 没有 url 可供自动发现"))?;
        let endpoints = discover_oauth_endpoints(resource)
            .await
            .map_err(|err| bad_request(format!("OAuth 端点发现失败: {err}")))?;
        authorization_url = authorization_url.or_else(|| Some(endpoints.authorization_url.clone()));
        token_url = token_url.or_else(|| Some(endpoints.token_url.clone()));
        persist_oauth_endpoints(&state, &effective, &endpoints).await?;
    }
    let authorization_url = authorization_url
        .ok_or_else(|| bad_request("MCP OAuth 缺少 authorization_url，自动发现也没有结果"))?;
    let mut url = Url::parse(&authorization_url)
        .map_err(|err| bad_request(format!("MCP authorization_url 无效: {err}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(bad_request("MCP authorization_url 只允许 http/https"));
    }
    if token_url.is_none() {
        return Err(bad_request("MCP OAuth 缺少 token_url，自动发现也没有结果"));
    }
    let redirect_uri = body
        .redirect_uri
        .as_deref()
        .map(str::trim)
        .filter(|uri| !uri.is_empty())
        .map(str::to_string)
        .or_else(|| {
            oauth
                .get("redirect_uri")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|uri| !uri.is_empty())
                .map(str::to_string)
        })
        .or_else(|| default_redirect_uri(&headers))
        .ok_or_else(|| bad_request("无法推断 OAuth 回调地址，请显式传入 redirect_uri"))?;

    let state_token = uuid::Uuid::new_v4().simple().to_string();
    let verifier = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let code_challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let created_ms = dimworld_store::current_time_ms();
    {
        let mut pending = state
            .mcp_oauth_pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        pending.retain(|_, entry| created_ms.saturating_sub(entry.created_ms) < 10 * 60 * 1000);
        pending.insert(
            state_token.clone(),
            PendingMcpOAuth {
                server: effective.clone(),
                verifier: verifier.clone(),
                redirect_uri: redirect_uri.clone(),
                created_ms,
            },
        );
    }

    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("state", &state_token)
        .append_pair("code_challenge", &code_challenge)
        .append_pair("code_challenge_method", "S256");
    if let Some(scope) = oauth
        .get("scope")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|scope| !scope.is_empty())
    {
        url.query_pairs_mut().append_pair("scope", scope);
    }

    Ok(Json(json!({
        "ok": true,
        "server": effective,
        "authorization_url": url.to_string(),
        "redirect_uri": redirect_uri,
        "state": state_token,
        "pkce": "S256",
    })))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthEndpoints {
    pub authorization_url: String,
    pub token_url: String,
}

/// RFC 9728 的资源元数据 → RFC 8414 的授权服务器元数据，两跳都只认官方路径。
///
/// 路径变体两种写法都要试：`/.well-known/oauth-protected-resource/mcp` 是
/// RFC 9728 对带路径资源的写法，而根路径就是不带后缀的那个。
pub async fn discover_oauth_endpoints(resource: &str) -> Result<OAuthEndpoints, String> {
    let resource_url = Url::parse(resource).map_err(|err| format!("MCP server url 无效: {err}"))?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|err| format!("创建 HTTP 客户端失败: {err}"))?;
    let resource_meta = fetch_json_first(
        &client,
        well_known_urls(&resource_url, "oauth-protected-resource"),
    )
    .await?;
    let issuer = resource_issuer(&resource_meta)?;
    let issuer_url =
        Url::parse(issuer).map_err(|err| format!("authorization_servers 无效: {err}"))?;
    let auth_meta = fetch_json_first(
        &client,
        well_known_urls(&issuer_url, "oauth-authorization-server"),
    )
    .await?;
    let authorization_url = auth_meta
        .get("authorization_endpoint")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .ok_or_else(|| "授权服务器元数据缺少 authorization_endpoint".to_string())?;
    let token_url = auth_meta
        .get("token_endpoint")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .ok_or_else(|| "授权服务器元数据缺少 token_endpoint".to_string())?;
    Ok(OAuthEndpoints {
        authorization_url: authorization_url.to_string(),
        token_url: token_url.to_string(),
    })
}

pub(super) fn resource_issuer(metadata: &Value) -> Result<&str, String> {
    metadata
        .get("authorization_servers")
        .and_then(Value::as_array)
        .and_then(|servers| servers.first())
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|issuer| !issuer.is_empty())
        .ok_or_else(|| "资源元数据缺少 authorization_servers".to_string())
}

pub(crate) fn well_known_urls(base: &Url, name: &str) -> Vec<Url> {
    let mut candidates = Vec::new();
    let path = base.path().trim_end_matches('/');
    if let Ok(mut url) = base.join(&format!("/.well-known/{name}{path}")) {
        url.set_query(None);
        url.set_fragment(None);
        candidates.push(url);
    }
    if !path.is_empty()
        && let Ok(mut url) = base.join(&format!("/.well-known/{name}"))
    {
        url.set_query(None);
        url.set_fragment(None);
        if !candidates.contains(&url) {
            candidates.push(url);
        }
    }
    candidates
}

pub(super) async fn fetch_json_first(
    client: &reqwest::Client,
    urls: Vec<Url>,
) -> Result<Value, String> {
    let mut errors = Vec::new();
    for url in urls {
        match client
            .get(url.clone())
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
        {
            Ok(response) if response.status().is_success() => {
                return response
                    .json::<Value>()
                    .await
                    .map_err(|err| format!("{url} 返回的不是合法 JSON: {err}"));
            }
            Ok(response) => errors.push(format!("{url} 返回 {}", response.status())),
            Err(err) => errors.push(format!("{url} 请求失败: {err}")),
        }
    }
    Err(errors.join("；"))
}

pub(super) async fn persist_oauth_endpoints(
    state: &Arc<ApiState>,
    name: &str,
    endpoints: &OAuthEndpoints,
) -> Result<(), ApiError> {
    let _guard = super::CONFIG_LOCK.lock().await;
    let path = config_path(state)?;
    let _file_lock = acquire_config_write_lock(&path).await?;
    let mut root = read_config(&path)?;
    let Some((effective, mut server)) = find_server_value(&root, name)? else {
        return Ok(());
    };
    let Some(oauth) = server.get_mut("oauth").and_then(Value::as_object_mut) else {
        return Ok(());
    };
    oauth.insert(
        "authorization_url".into(),
        Value::String(endpoints.authorization_url.clone()),
    );
    oauth.insert(
        "token_url".into(),
        Value::String(endpoints.token_url.clone()),
    );
    upsert_server_value(&mut root, &effective, server)?;
    write_config_atomic(&path, &root)?;
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct OAuthStartBody {
    #[serde(default)]
    pub redirect_uri: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct OAuthCallbackQuery {
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub error_description: Option<String>,
}

/// 浏览器 OAuth 回调。这个路由不经过 `/api` 鉴权层，靠一次性 state 防伪；
/// 换到的 token 会写回该 server 的 `oauth` 对象并立即尝试重载。
pub async fn oauth_callback(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<OAuthCallbackQuery>,
) -> Html<String> {
    let Some(state_token) = query.state.as_deref().filter(|state| !state.is_empty()) else {
        return oauth_page(false, "OAuth 回调失败", "缺少 state 参数。");
    };
    let pending = state
        .mcp_oauth_pending
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(state_token);
    let Some(pending) = pending else {
        return oauth_page(
            false,
            "OAuth 回调已失效",
            "state 不存在或已经使用过，请回到 MCP 面板重新发起授权。",
        );
    };
    if let Some(error) = query.error.as_deref().filter(|error| !error.is_empty()) {
        let detail = query
            .error_description
            .as_deref()
            .filter(|detail| !detail.is_empty())
            .unwrap_or(error);
        return oauth_page(false, "OAuth 授权被拒绝", detail);
    }
    let Some(code) = query.code.as_deref().filter(|code| !code.is_empty()) else {
        return oauth_page(false, "OAuth 回调失败", "回调缺少 code 参数。");
    };

    let path = match config_path(&state) {
        Ok(path) => path,
        Err(err) => return oauth_page(false, "OAuth 回调失败", err.message()),
    };
    let root = match read_config(&path) {
        Ok(root) => root,
        Err(err) => return oauth_page(false, "OAuth 回调失败", err.message()),
    };
    let Some((effective, server)) = (match find_server_value(&root, &pending.server) {
        Ok(value) => value,
        Err(err) => return oauth_page(false, "OAuth 回调失败", err.message()),
    }) else {
        return oauth_page(
            false,
            "OAuth 回调失败",
            &format!("MCP server 已不存在: {}", pending.server),
        );
    };
    let oauth = match oauth_config(&server, &pending.redirect_uri) {
        Ok(oauth) => oauth,
        Err(err) => return oauth_page(false, "OAuth 回调失败", err.message()),
    };
    let tokens = match dimworld_agent::exchange_mcp_authorization_code(
        &oauth,
        code,
        &pending.verifier,
        &pending.redirect_uri,
    )
    .await
    {
        Ok(tokens) => tokens,
        Err(err) => {
            return oauth_page(
                false,
                "OAuth 换取 token 失败",
                &format!("{err}。授权码可能已过期，请重新发起授权。"),
            );
        }
    };

    let _guard = super::CONFIG_LOCK.lock().await;
    let _file_lock = match acquire_config_write_lock(&path).await {
        Ok(lock) => lock,
        Err(err) => return oauth_page(false, "OAuth 回调失败", err.message()),
    };
    let mut root = match read_config(&path) {
        Ok(root) => root,
        Err(err) => return oauth_page(false, "OAuth 回调失败", err.message()),
    };
    let Some((effective, mut server)) = (match find_server_value(&root, &effective) {
        Ok(value) => value,
        Err(err) => return oauth_page(false, "OAuth 回调失败", err.message()),
    }) else {
        return oauth_page(false, "OAuth 回调失败", "MCP server 在授权期间被删除。");
    };
    let Some(oauth_object) = server.get_mut("oauth").and_then(Value::as_object_mut) else {
        return oauth_page(false, "OAuth 回调失败", "MCP server 的 oauth 配置已丢失。");
    };
    oauth_object.insert(
        "access_token".into(),
        Value::String(tokens.access_token.clone()),
    );
    if let Some(refresh_token) = tokens.refresh_token {
        oauth_object.insert("refresh_token".into(), Value::String(refresh_token));
    }
    if let Some(expires_at_ms) = tokens.expires_at_ms {
        oauth_object.insert("expires_at_ms".into(), json!(expires_at_ms));
    }
    if let Err(err) = upsert_server_value(&mut root, &effective, server) {
        return oauth_page(false, "OAuth 回调失败", err.message());
    }
    if let Err(err) = write_config_atomic(&path, &root) {
        return oauth_page(false, "OAuth 回调失败", err.message());
    }
    drop(_file_lock);
    drop(_guard);

    // token 已经落盘；连接失败不回滚，只提示用户可以在面板里重试。
    let reload_note = match dimworld_agent::load_mcp_config(&path).await {
        Ok(report) => {
            let note = if report.failures.is_empty() {
                None
            } else {
                Some(format!(
                    "授权已保存，但 server 连接仍失败：{}",
                    report.failures.join("；")
                ))
            };
            if report.failures.is_empty() {
                *state
                    .mcp_tools
                    .write()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = report.tools;
            }
            *state
                .mcp_status
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = McpRuntimeStatus::new(
                report.connected,
                report.failures,
                Some(dimworld_store::current_time_ms()),
            );
            note
        }
        Err(err) => Some(format!("授权已保存，但配置重载失败：{err}")),
    };
    let message = match reload_note {
        Some(note) => format!("{} 已授权。{note}", effective),
        None => format!("{} 已授权，MCP 工具已经重载。", effective),
    };
    oauth_page(true, "OAuth 授权完成", &message)
}

pub(super) fn default_redirect_uri(headers: &HeaderMap) -> Option<String> {
    let host = headers
        .get(axum::http::header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|host| !host.is_empty())?;
    Some(format!("http://{host}/oauth/mcp/callback"))
}

pub(super) fn oauth_config(
    server: &Value,
    redirect_uri: &str,
) -> Result<dimworld_agent::McpOAuthConfig, ApiError> {
    let oauth = server
        .get("oauth")
        .and_then(Value::as_object)
        .ok_or_else(|| bad_request("该 MCP server 没有 oauth 配置"))?;
    let string = |key: &str| {
        oauth
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let mut config = dimworld_agent::McpOAuthConfig::new(
        string("token_url"),
        string("client_id"),
        string("client_secret"),
    );
    config.scope = string("scope");
    config.authorization_url = string("authorization_url");
    config.redirect_uri = redirect_uri.to_string();
    config.access_token = string("access_token");
    config.refresh_token = string("refresh_token");
    config.expires_at_ms = oauth.get("expires_at_ms").and_then(Value::as_u64);
    Ok(config)
}

pub(super) fn oauth_page(ok: bool, title: &str, message: &str) -> Html<String> {
    let accent = if ok { "#7ee0b8" } else { "#ff9a9a" };
    let body = format!(
        r#"<!doctype html><html lang="zh-CN"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title}</title></head>
<body style="margin:0;background:#12131a;color:#e8e6f0;font:15px/1.7 system-ui,'Segoe UI',sans-serif">
<main style="max-width:560px;margin:12vh auto;padding:32px;border:1px solid rgba(255,255,255,.12);border-radius:18px;background:rgba(255,255,255,.04)">
<div style="width:10px;height:10px;border-radius:50%;background:{accent};margin-bottom:18px"></div>
<h1 style="font-size:22px;margin:0 0 10px">{title}</h1>
<p style="margin:0 0 22px;color:#b9b5c9">{message}</p>
<a href="/agent.html" style="color:{accent}">返回 Agent 工作台</a>
<script>if ({ok}) setTimeout(function () {{ try {{ window.close(); }} catch (e) {{}} }}, 1200);</script>
</main></body></html>"#,
        title = html_escape(title),
        message = html_escape(message),
        ok = ok,
    );
    Html(body)
}

pub(super) fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
