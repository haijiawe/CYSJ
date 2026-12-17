//! Streamable HTTP 传输、Host 校验与 SSE 解析。

use super::oauth::fetch_oauth_token;
use super::*;

/// Streamable HTTP 传输：每个 JSON-RPC 请求一次 POST，响应可以是
/// `application/json` 或 `text/event-stream`；会话头由 server 的
/// `Mcp-Session-Id` 响应头带回，后续请求自动携带。
pub(super) struct HttpTransport {
    pub(super) client: reqwest::Client,
    pub(super) endpoint: String,
    pub(super) headers: BTreeMap<String, String>,
    pub(super) session_id: Option<String>,
    pub(super) protocol_version: String,
    pub(super) pending: VecDeque<String>,
    pub(super) incoming: Arc<Mutex<VecDeque<String>>>,
    pub(super) stop: Arc<AtomicBool>,
    pub(super) listener: Option<tokio::task::JoinHandle<()>>,
}

impl Drop for HttpTransport {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(listener) = self.listener.take() {
            listener.abort();
        }
    }
}

impl HttpTransport {
    pub(super) async fn new(config: &McpHttpConfig) -> Result<Self, McpError> {
        if config.url.trim().is_empty() {
            return Err(McpError::Protocol("MCP HTTP url 不能为空".into()));
        }
        let endpoint_url = Url::parse(&config.url)
            .map_err(|err| McpError::Protocol(format!("MCP HTTP url 无效: {err}")))?;
        if !config.allowed_hosts.is_empty() {
            if !host_allowed(&endpoint_url, &config.allowed_hosts) {
                return Err(McpError::Protocol(
                    "MCP HTTP endpoint 不在 allowed_hosts 白名单里".into(),
                ));
            }
            if let Some(oauth) = &config.oauth {
                let token_url = Url::parse(&oauth.token_url).map_err(|err| {
                    McpError::Protocol(format!("MCP OAuth token_url 无效: {err}"))
                })?;
                if !host_allowed(&token_url, &config.allowed_hosts) {
                    return Err(McpError::Protocol(
                        "MCP OAuth token_url 不在 allowed_hosts 白名单里".into(),
                    ));
                }
            }
        }
        let allowed_hosts = config.allowed_hosts.clone();
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(config.timeout_ms.max(1)))
            .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                if !allowed_hosts.is_empty() && !host_allowed(attempt.url(), &allowed_hosts) {
                    return attempt.stop();
                }
                if attempt.previous().len() >= 5 {
                    return attempt.error("重定向次数超过 5");
                }
                attempt.follow()
            }))
            .build()?;
        let mut headers = config.headers.clone();
        if let Some(oauth) = &config.oauth {
            let token = fetch_oauth_token(&client, oauth).await?;
            headers.insert("Authorization".into(), format!("Bearer {token}"));
        }
        Ok(Self {
            client,
            endpoint: config.url.clone(),
            headers,
            session_id: None,
            protocol_version: config.protocol_version.clone(),
            pending: VecDeque::new(),
            incoming: Arc::new(Mutex::new(VecDeque::new())),
            stop: Arc::new(AtomicBool::new(false)),
            listener: None,
        })
    }

    fn is_response(value: &Value) -> bool {
        value.get("id").is_some() && (value.get("result").is_some() || value.get("error").is_some())
    }

    async fn read_sse(&mut self, response: reqwest::Response) -> Result<(), McpError> {
        let mut stream = response.bytes_stream();
        let mut buffer = String::new();
        let mut data_lines: Vec<String> = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            buffer.push_str(&String::from_utf8_lossy(&chunk));
            buffer = buffer.replace("\r\n", "\n");
            while let Some(index) = buffer.find("\n\n") {
                let event = buffer[..index].to_string();
                buffer.drain(..index + 2);
                for line in event.lines() {
                    if let Some(data) = line.strip_prefix("data:") {
                        data_lines.push(data.trim_start().to_string());
                    }
                }
                if data_lines.is_empty() {
                    continue;
                }
                let payload = data_lines.join("\n");
                data_lines.clear();
                let value: Value = serde_json::from_str(&payload)?;
                let is_response = Self::is_response(&value);
                self.pending.push_back(payload);
                if is_response {
                    return Ok(());
                }
            }
        }
        if data_lines.is_empty() {
            return Err(McpError::Closed);
        }
        let payload = data_lines.join("\n");
        if Self::is_response(&serde_json::from_str(&payload)?) {
            self.pending.push_back(payload);
            Ok(())
        } else {
            Err(McpError::Closed)
        }
    }

    /// 打开 MCP Streamable HTTP 的 GET SSE 长连接。服务端主动消息先进入
    /// `incoming` 队列，由 `recv_line` 和普通请求共用同一条读取路径；断线后
    /// 指数退避重连，405/404 视为 server 不支持 GET，直接停止。
    async fn start_listener(&mut self) {
        if self.listener.is_some() {
            return;
        }
        let client = self.client.clone();
        let endpoint = self.endpoint.clone();
        let headers = self.headers.clone();
        let session_id = self.session_id.clone();
        let protocol_version = self.protocol_version.clone();
        let incoming = Arc::clone(&self.incoming);
        let stop = Arc::clone(&self.stop);
        self.listener = Some(tokio::spawn(async move {
            let mut backoff = Duration::from_millis(200);
            loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                match listen_sse_once(
                    &client,
                    &endpoint,
                    &headers,
                    session_id.as_deref(),
                    &protocol_version,
                    &incoming,
                )
                .await
                {
                    Ok(true) => {
                        // 正常 EOF：server 可能主动结束长连接，退避后重连。
                        backoff = Duration::from_millis(200);
                    }
                    Ok(false) => break,
                    Err(err) => {
                        tracing::warn!(
                            target: "dimworld_agent::mcp",
                            "MCP GET SSE 断开，将重连: {err}"
                        );
                    }
                }
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(Duration::from_secs(5));
            }
        }));
    }

    pub(super) async fn post(&mut self, message: &Value) -> Result<(), McpError> {
        let expects_response = message.get("id").is_some();
        let mut request = self
            .client
            .post(&self.endpoint)
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "application/json, text/event-stream")
            .header("MCP-Protocol-Version", &self.protocol_version);
        for (key, value) in &self.headers {
            request = request.header(key, value);
        }
        if let Some(session_id) = &self.session_id {
            request = request.header("Mcp-Session-Id", session_id);
        }
        let response = request.json(message).send().await?;
        if let Some(session_id) = response
            .headers()
            .get("Mcp-Session-Id")
            .and_then(|value| value.to_str().ok())
        {
            self.session_id = Some(session_id.to_string());
        }
        let status = response.status();
        if status == reqwest::StatusCode::ACCEPTED || status == reqwest::StatusCode::NO_CONTENT {
            return Ok(());
        }
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(McpError::Protocol(format!("MCP HTTP {status}: {body}")));
        }
        if !expects_response {
            return Ok(());
        }
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_string();
        if content_type.starts_with("text/event-stream") {
            self.read_sse(response).await?;
        } else {
            let body = response.text().await?;
            if !body.trim().is_empty() {
                self.pending.push_back(body);
            }
        }
        Ok(())
    }
}

/// 主机白名单匹配。条目可以是 `host` 或 `host:port`；IPv6 可写 `::1`
/// 或 `[::1]:8000`。这里只做严格相等，不支持通配符/子域后缀。
pub(super) fn host_allowed(url: &Url, allowed: &[String]) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let port = url.port_or_known_default();
    allowed.iter().any(|entry| {
        let entry = entry.trim();
        if entry.is_empty() {
            return false;
        }
        if let Some((candidate, candidate_port)) = entry.rsplit_once(':')
            && (entry.matches(':').count() == 1 || entry.starts_with('['))
            && let Ok(candidate_port) = candidate_port.parse::<u16>()
        {
            let candidate = candidate.trim_start_matches('[').trim_end_matches(']');
            return host.eq_ignore_ascii_case(candidate) && port == Some(candidate_port);
        }
        let candidate = entry.trim_start_matches('[').trim_end_matches(']');
        host.eq_ignore_ascii_case(candidate)
    })
}

pub(super) fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push('%');
            encoded.push_str(&format!("{byte:02X}"));
        }
    }
    encoded
}

#[async_trait]
impl McpTransport for HttpTransport {
    async fn send_line(&mut self, line: &str) -> Result<(), McpError> {
        let message: Value = serde_json::from_str(line)?;
        self.post(&message).await
    }

    async fn recv_line(&mut self) -> Result<Option<String>, McpError> {
        if let Some(line) = self
            .incoming
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop_front()
        {
            return Ok(Some(line));
        }
        Ok(self.pending.pop_front())
    }

    async fn start_background(&mut self) -> Result<(), McpError> {
        self.start_listener().await;
        Ok(())
    }
}

pub(super) async fn listen_sse_once(
    client: &reqwest::Client,
    endpoint: &str,
    headers: &BTreeMap<String, String>,
    session_id: Option<&str>,
    protocol_version: &str,
    incoming: &Mutex<VecDeque<String>>,
) -> Result<bool, McpError> {
    let mut request = client
        .get(endpoint)
        .header(ACCEPT, "text/event-stream")
        .header("MCP-Protocol-Version", protocol_version);
    for (key, value) in headers {
        request = request.header(key, value);
    }
    if let Some(session_id) = session_id {
        request = request.header("Mcp-Session-Id", session_id);
    }
    let response = request.send().await?;
    let status = response.status();
    if status == reqwest::StatusCode::METHOD_NOT_ALLOWED || status == reqwest::StatusCode::NOT_FOUND
    {
        // server 不支持 GET 长连接，属于合法的降级路径，不重连。
        return Ok(false);
    }
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(McpError::Protocol(format!("MCP GET {status}: {body}")));
    }

    let mut stream = response.bytes_stream();
    let mut buffer = String::new();
    let mut data_lines: Vec<String> = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        buffer.push_str(&String::from_utf8_lossy(&chunk));
        buffer = buffer.replace("\r\n", "\n");
        while let Some(index) = buffer.find("\n\n") {
            let event = buffer[..index].to_string();
            buffer.drain(..index + 2);
            for line in event.lines() {
                if let Some(data) = line.strip_prefix("data:") {
                    data_lines.push(data.trim_start().to_string());
                }
            }
            if data_lines.is_empty() {
                continue;
            }
            let payload = data_lines.join("\n");
            data_lines.clear();
            if serde_json::from_str::<Value>(&payload).is_ok() {
                incoming
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push_back(payload);
            } else {
                tracing::warn!(
                    target: "dimworld_agent::mcp",
                    "忽略非 JSON 的 MCP GET SSE 消息"
                );
            }
        }
    }
    Ok(true)
}
