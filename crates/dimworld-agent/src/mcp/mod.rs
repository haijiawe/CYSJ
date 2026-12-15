//! MCP（Model Context Protocol）stdio 客户端。
//!
//! 这是一个**宿主显式配置**的工具桥，不是 API 的默认能力：宿主自己决定启动
//! 哪个命令、传什么环境变量、给读还是写权限。Agent 的 goal / 模型输出不能
//! 直接变成 MCP 命令，避免把“模型调用工具”扩大成“模型执行任意进程”。
//!
//! 当前支持 stdio 与 Streamable HTTP 传输的 `initialize`、`tools/list`
//!（跟随 `nextCursor` 翻页）和 `tools/call`，以及 JSON-RPC 错误和超时映射。
//! `McpServerHandler` 可接 sampling / roots / elicitation 反向请求；未绑定或
//! 未支持的方法显式回 `-32601`，避免 server 干等。stdio 子进程可选用
//! `ProcessSandboxConfig` 在 Windows 上绑 Job Object，限制进程树、内存与
//! 活跃进程数；也可显式启用 Windows AppContainer，把工作目录设为唯一授权根并
//! 默认关闭网络出口。stderr 会按行以 `warn` 级别写入 tracing。
//! 发现的工具会带上运行层能力声明：stdio 默认“进程 + 网络 + 文件系统”，
//! HTTP 默认“网络”，宿主可在配置里收窄。

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex as AsyncMutex;
use tokio::time::timeout;
use url::Url;

use crate::{
    ProcessSandbox, ProcessSandboxConfig, Tool, ToolCapability, ToolContext, ToolError,
    ToolPermission, ToolSpec,
};

#[derive(Debug, Error)]
pub enum McpError {
    #[error("MCP IO 失败: {0}")]
    Io(#[from] std::io::Error),
    #[error("MCP HTTP 失败: {0}")]
    Http(#[from] reqwest::Error),
    #[error("MCP JSON 解析失败: {0}")]
    Json(#[from] serde_json::Error),
    #[error("MCP 协议错误: {0}")]
    Protocol(String),
    #[error("MCP RPC 错误 {code}: {message}")]
    Rpc { code: i64, message: String },
    #[error("MCP 请求超时")]
    Timeout,
    #[error("MCP 连接已关闭")]
    Closed,
}

/// 一条 MCP 传输只需要按行收发 JSON-RPC 文本。
///
/// 实现方负责边界：stdio 实现读写子进程管道；测试或宿主也可以注入内存传输。
#[async_trait]
pub trait McpTransport: Send {
    async fn send_line(&mut self, line: &str) -> Result<(), McpError>;
    async fn recv_line(&mut self) -> Result<Option<String>, McpError>;

    /// 允许传输在握手完成后启动后台接收通道。stdio 不需要，HTTP 用它开
    /// GET SSE 长连接接收服务端主动消息；默认不做事。
    async fn start_background(&mut self) -> Result<(), McpError> {
        Ok(())
    }
}

/// 宿主对 MCP 服务端反向请求的实现。`sampling/createMessage` 通常接到模型，
/// `roots/list` 返回宿主允许的根目录，`elicitation/create` 接到用户输入。
#[async_trait]
pub trait McpServerHandler: Send + Sync {
    fn supports(&self, method: &str) -> bool {
        matches!(
            method,
            "sampling/createMessage" | "roots/list" | "elicitation/create"
        )
    }

    async fn handle_request(&self, method: &str, params: &Value) -> Result<Value, String>;
}

/// 当前实现对齐的 MCP 协议版本；server 明确要求时可被配置覆盖。
pub const DEFAULT_MCP_PROTOCOL_VERSION: &str = "2024-11-05";

/// Windows 上默认给 stdio 子进程绑一个空 Job Object：不额外限制内存/进程数，
/// 但客户端或句柄关闭时会终止整棵子进程树。其它平台没有等价的默认约束。
fn default_process_sandbox() -> Option<ProcessSandboxConfig> {
    if cfg!(windows) {
        Some(ProcessSandboxConfig::new())
    } else {
        None
    }
}

/// 启动一个 MCP stdio server 的宿主配置。
///
/// `command` 只应由宿主代码提供；不要从用户消息、模型输出或未校验的配置拼接。
#[derive(Debug, Clone)]
pub struct McpServerConfig {
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub permission: ToolPermission,
    /// 按原样拼在远端工具名前的前缀，例如 `github.`；空字符串表示不前缀。
    /// 多 server 同时注入时用它避免同名工具在 `ToolRegistry` 里冲突。
    pub tool_prefix: String,
    /// 传给 server 的 MCP 协议版本；默认 `2024-11-05`。
    pub protocol_version: String,
    pub timeout_ms: u64,
    /// 子进程工作目录；用于把相对路径和临时文件限制在宿主指定目录。
    pub work_dir: Option<PathBuf>,
    /// 清空继承的环境变量，只保留显式 `.env(...)`。
    pub clear_env: bool,
    /// 可选的 OS 级进程约束。Windows 默认绑定一个空 Job Object（只保证
    /// 句柄关闭时终止进程树）；`None` 表示连这个默认约束也不要。
    pub process_sandbox: Option<ProcessSandboxConfig>,
    /// 仅 HTTP 传输使用的 OAuth 配置；stdio 配置保留字段以统一构造器。
    pub oauth: Option<McpOAuthConfig>,
    /// 仅 HTTP 传输使用的主机白名单；stdio 配置保留字段以统一构造器。
    pub allowed_hosts: Vec<String>,
    /// 运行层能力闸门。stdio server 默认按“进程 + 网络 + 文件系统”全量声明；
    /// 宿主确认 server 只做纯计算时可通过 [`Self::capabilities`] 收窄。
    pub capabilities: Vec<ToolCapability>,
}

impl McpServerConfig {
    pub fn new(command: impl Into<String>) -> Self {
        Self {
            command: command.into(),
            args: Vec::new(),
            env: BTreeMap::new(),
            permission: ToolPermission::Read,
            tool_prefix: String::new(),
            protocol_version: DEFAULT_MCP_PROTOCOL_VERSION.into(),
            timeout_ms: 10_000,
            work_dir: None,
            clear_env: false,
            process_sandbox: default_process_sandbox(),
            oauth: None,
            allowed_hosts: Vec::new(),
            capabilities: vec![
                ToolCapability::Process,
                ToolCapability::Network,
                ToolCapability::Filesystem,
            ],
        }
    }

    /// 收窄或扩展运行层能力声明。例如纯 echo server 可以只声明 `Process`。
    pub fn capabilities(mut self, capabilities: Vec<ToolCapability>) -> Self {
        self.capabilities = capabilities;
        self
    }

    /// 使用 OAuth 2.0 client credentials 获取 Bearer token。
    pub fn oauth(mut self, oauth: McpOAuthConfig) -> Self {
        self.oauth = Some(oauth);
        self
    }

    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }

    /// 把子进程限制到指定工作目录；不是文件系统 chroot，只约束相对路径。
    /// 启用 AppContainer 时，它还会默认成为唯一授权根（除非另设
    /// [`Self::app_container_root`]）。
    pub fn work_dir(mut self, path: impl Into<PathBuf>) -> Self {
        self.work_dir = Some(path.into());
        self
    }

    /// 清空继承环境，避免把宿主的模型 key、令牌等凭据带进 MCP 子进程。
    pub fn clear_env(mut self) -> Self {
        self.clear_env = true;
        self
    }

    /// 在 Windows 上用 Job Object 约束子进程树；句柄关闭时整棵树被终止。
    /// 这是进程级约束，不隔离文件系统和网络。
    pub fn process_sandbox(mut self, config: ProcessSandboxConfig) -> Self {
        self.process_sandbox = Some(config);
        self
    }

    /// 在 Windows 上为 stdio 子进程启用 AppContainer。默认把 `work_dir`
    /// （未设置时用宿主当前目录）作为唯一显式授权的可写根，并关闭网络能力；
    /// 需要网络时继续调用 [`Self::allow_network`]。
    ///
    /// 这是显式 opt-in：不调用时仍只绑定 Job Object。`filesystem_root` 会递归
    /// 写入 ACL，应指向专用的 MCP 工作目录，不要指向整个用户目录或仓库根。
    pub fn app_container(mut self) -> Self {
        let sandbox = self
            .process_sandbox
            .get_or_insert_with(ProcessSandboxConfig::new);
        sandbox.app_container.get_or_insert_with(Default::default);
        self
    }

    /// 设置 AppContainer 的可访问根目录。目录必须存在，且 `work_dir` 必须
    /// 位于它下面；会递归授予该目录读写权限。
    pub fn app_container_root(mut self, path: impl Into<PathBuf>) -> Self {
        let sandbox = self
            .process_sandbox
            .get_or_insert_with(ProcessSandboxConfig::new);
        sandbox
            .app_container
            .get_or_insert_with(Default::default)
            .filesystem_root = Some(path.into());
        self
    }

    /// 给 AppContainer 授予网络能力（`internetClient` +
    /// `privateNetworkClientServer`）。没有这一步时子进程没有网络出口。
    pub fn allow_network(mut self) -> Self {
        let sandbox = self
            .process_sandbox
            .get_or_insert_with(ProcessSandboxConfig::new);
        sandbox
            .app_container
            .get_or_insert_with(Default::default)
            .allow_network = true;
        self
    }

    /// 关闭 Windows 默认的空 Job Object。只有宿主明确要接管子进程生命周期时用。
    pub fn without_process_sandbox(mut self) -> Self {
        self.process_sandbox = None;
        self
    }

    /// 默认只读。调用方必须显式改成 `Write` 才会被运行层当作写工具。
    pub fn permission(mut self, permission: ToolPermission) -> Self {
        self.permission = permission;
        self
    }

    /// 只允许访问指定主机（可带端口）。非空时 endpoint、OAuth token URL 和
    /// 重定向都必须命中，否则连接在发出请求前就被拒绝。
    pub fn allowed_host(mut self, host: impl Into<String>) -> Self {
        self.allowed_hosts.push(host.into());
        self
    }

    pub fn allowed_hosts<I, S>(mut self, hosts: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.allowed_hosts.extend(hosts.into_iter().map(Into::into));
        self
    }

    /// 给这个 server 的工具名加统一前缀，按原样拼接，建议以 `.` 或 `__` 结尾。
    pub fn tool_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.tool_prefix = prefix.into();
        self
    }

    /// 覆盖 MCP 协议版本；只有 server 明确要求时才需要改。
    pub fn protocol_version(mut self, version: impl Into<String>) -> Self {
        self.protocol_version = version.into();
        self
    }

    pub fn timeout_ms(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = timeout_ms;
        self
    }
}

/// OAuth 2.0 配置。支持 client credentials、已经拿到的 access token，以及
/// authorization code 回调后写入的 access/refresh token；不做 RFC 9728 元数据发现。
#[derive(Debug, Clone)]
pub struct McpOAuthConfig {
    pub token_url: String,
    pub client_id: String,
    pub client_secret: String,
    pub scope: String,
    pub authorization_url: String,
    pub redirect_uri: String,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at_ms: Option<u64>,
}

impl McpOAuthConfig {
    pub fn new(
        token_url: impl Into<String>,
        client_id: impl Into<String>,
        client_secret: impl Into<String>,
    ) -> Self {
        Self {
            token_url: token_url.into(),
            client_id: client_id.into(),
            client_secret: client_secret.into(),
            scope: String::new(),
            authorization_url: String::new(),
            redirect_uri: String::new(),
            access_token: String::new(),
            refresh_token: String::new(),
            expires_at_ms: None,
        }
    }

    pub fn scope(mut self, scope: impl Into<String>) -> Self {
        self.scope = scope.into();
        self
    }
}

/// 连接 Streamable HTTP MCP server 的宿主配置。
///
/// 支持 JSON/SSE 响应、GET 长连接、OAuth client credentials/授权码 token 和
/// 宿主自定义请求头；动态客户端注册和 RFC 9728 元数据发现仍需后续实现。
#[derive(Debug, Clone)]
pub struct McpHttpConfig {
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub permission: ToolPermission,
    pub tool_prefix: String,
    /// 传给 server 的 MCP 协议版本；默认 `2024-11-05`。
    pub protocol_version: String,
    pub timeout_ms: u64,
    pub oauth: Option<McpOAuthConfig>,
    /// 允许访问的主机白名单，例如 `mcp.example.com` 或 `mcp.example.com:443`。
    /// 空表示不限制；非空时 endpoint、OAuth token URL 和重定向都必须命中。
    pub allowed_hosts: Vec<String>,
    /// 运行层能力闸门。HTTP server 默认只声明网络能力。
    pub capabilities: Vec<ToolCapability>,
}

impl McpHttpConfig {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            headers: BTreeMap::new(),
            permission: ToolPermission::Read,
            tool_prefix: String::new(),
            protocol_version: DEFAULT_MCP_PROTOCOL_VERSION.into(),
            timeout_ms: 10_000,
            oauth: None,
            allowed_hosts: Vec::new(),
            capabilities: vec![ToolCapability::Network],
        }
    }

    /// 使用 OAuth 2.0 client credentials 获取 Bearer token。
    pub fn oauth(mut self, oauth: McpOAuthConfig) -> Self {
        self.oauth = Some(oauth);
        self
    }

    pub fn header(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.insert(key.into(), value.into());
        self
    }

    /// 只允许访问指定主机（可带端口）。非空时 endpoint、OAuth token URL 和
    /// 重定向都必须命中，否则连接在发出请求前就被拒绝。
    pub fn allowed_host(mut self, host: impl Into<String>) -> Self {
        self.allowed_hosts.push(host.into());
        self
    }

    pub fn allowed_hosts<I, S>(mut self, hosts: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.allowed_hosts.extend(hosts.into_iter().map(Into::into));
        self
    }

    pub fn headers<I, K, V>(mut self, headers: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        self.headers.extend(
            headers
                .into_iter()
                .map(|(key, value)| (key.into(), value.into())),
        );
        self
    }

    pub fn permission(mut self, permission: ToolPermission) -> Self {
        self.permission = permission;
        self
    }

    /// 覆盖运行层能力声明；默认只有 `Network`。
    pub fn capabilities(mut self, capabilities: Vec<ToolCapability>) -> Self {
        self.capabilities = capabilities;
        self
    }

    pub fn tool_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.tool_prefix = prefix.into();
        self
    }

    pub fn timeout_ms(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = timeout_ms;
        self
    }

    pub fn protocol_version(mut self, version: impl Into<String>) -> Self {
        self.protocol_version = version.into();
        self
    }
}

/// Streamable HTTP 传输：每个 JSON-RPC 请求一次 POST，响应可以是
/// `application/json` 或 `text/event-stream`；会话头由 server 的
/// `Mcp-Session-Id` 响应头带回，后续请求自动携带。
struct HttpTransport {
    client: reqwest::Client,
    endpoint: String,
    headers: BTreeMap<String, String>,
    session_id: Option<String>,
    protocol_version: String,
    pending: VecDeque<String>,
    incoming: Arc<Mutex<VecDeque<String>>>,
    stop: Arc<AtomicBool>,
    listener: Option<tokio::task::JoinHandle<()>>,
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
    async fn new(config: &McpHttpConfig) -> Result<Self, McpError> {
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

    async fn post(&mut self, message: &Value) -> Result<(), McpError> {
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
fn host_allowed(url: &Url, allowed: &[String]) -> bool {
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

fn form_encode(value: &str) -> String {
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

/// authorization code / refresh token 换回的一组 token。
#[derive(Debug, Clone)]
pub struct McpOAuthTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at_ms: Option<u64>,
}

#[derive(Debug)]
struct OAuthTokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_at_ms: Option<u64>,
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

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn oauth_token_is_fresh(oauth: &McpOAuthConfig) -> bool {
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

async fn fetch_oauth_token(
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

async fn request_oauth_token(
    client: &reqwest::Client,
    oauth: &McpOAuthConfig,
    form: Vec<(&str, String)>,
) -> Result<OAuthTokenResponse, McpError> {
    let body = form
        .iter()
        .map(|(key, value)| format!("{}={}", form_encode(key), form_encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let response = client
        .post(&oauth.token_url)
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

async fn listen_sse_once(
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

/// 防御异常 server 无限翻页；正常 server 不会接近这个值。
const MAX_TOOL_PAGES: usize = 100;

/// 已发现工具：`spec.name` 可以带宿主前缀，`remote_name` 始终是 MCP server 认识的名字。
#[derive(Debug, Clone)]
struct DiscoveredTool {
    remote_name: String,
    spec: ToolSpec,
}

/// 已握手、已列出工具的 MCP 客户端。
pub struct McpClient {
    transport: AsyncMutex<Box<dyn McpTransport>>,
    next_id: AtomicU64,
    tools: Mutex<Vec<DiscoveredTool>>,
    permission: ToolPermission,
    tool_prefix: String,
    capabilities: Vec<ToolCapability>,
    protocol_version: String,
    timeout: Duration,
    child: Mutex<Option<StdioChild>>,
    _sandbox: Mutex<Option<ProcessSandbox>>,
    handler: Option<Arc<dyn McpServerHandler>>,
    /// 服务端主动通知。以前这一类消息在 `request` 里直接丢掉，工具清单变了
    /// 也没人知道；现在至少留下证据，宿主可以查变更、也可以显式刷新。
    notifications: Mutex<Vec<McpNotification>>,
}

/// 一条服务端通知。`kind` 是归一化后的类别，`method` 保留原始方法名。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpNotification {
    pub method: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    pub at_ms: u64,
}

impl McpNotification {
    fn classify(method: &str, params: &Value) -> Self {
        let kind = match method {
            "notifications/tools/list_changed" => "tools_changed",
            "notifications/resources/list_changed" => "resources_changed",
            "notifications/prompts/list_changed" => "prompts_changed",
            "notifications/resources/updated" => "resource_updated",
            "notifications/message" => "log",
            _ => "other",
        };
        Self {
            method: method.to_string(),
            kind: kind.to_string(),
            server: params
                .get("server")
                .and_then(Value::as_str)
                .map(str::to_string),
            uri: params
                .get("uri")
                .and_then(Value::as_str)
                .map(str::to_string),
            at_ms: now_ms(),
        }
    }

    pub fn tools_changed(&self) -> bool {
        self.kind == "tools_changed"
    }
}

/// 通知箱上限。通知只是“该刷新了”的信号，不需要无限留存。
const MAX_MCP_NOTIFICATIONS: usize = 256;

/// stdio 子进程的两种生命周期：普通 tokio 进程，或 Windows AppContainer 原生进程。
enum StdioChild {
    Tokio(Child),
    #[cfg(windows)]
    Sandboxed(crate::process_sandbox::SandboxedChild),
}

impl StdioChild {
    fn start_kill(&mut self) {
        match self {
            Self::Tokio(child) => {
                let _ = child.start_kill();
            }
            #[cfg(windows)]
            Self::Sandboxed(child) => child.start_kill(),
        }
    }
}

impl McpClient {
    /// 用自定义传输连接 MCP，并完成 `initialize` + `tools/list`。
    pub async fn connect(
        transport: Box<dyn McpTransport>,
        permission: ToolPermission,
        timeout: Duration,
    ) -> Result<Self, McpError> {
        Self::connect_with_prefix(transport, permission, timeout, "").await
    }

    /// 与 [`Self::connect`] 相同，但给所有发现的工具名加统一前缀。
    pub async fn connect_with_prefix(
        transport: Box<dyn McpTransport>,
        permission: ToolPermission,
        timeout: Duration,
        tool_prefix: impl Into<String>,
    ) -> Result<Self, McpError> {
        Self::connect_with_child(
            transport,
            permission,
            timeout,
            tool_prefix.into(),
            Vec::new(),
            DEFAULT_MCP_PROTOCOL_VERSION.into(),
            None,
            None,
        )
        .await
    }

    /// 启动宿主配置的 MCP stdio 子进程，并完成握手和工具发现。
    pub async fn spawn_stdio(config: McpServerConfig) -> Result<Self, McpError> {
        if config.command.trim().is_empty() {
            return Err(McpError::Protocol("MCP command 不能为空".into()));
        }
        let sandbox_config = config.process_sandbox.clone();

        #[cfg(windows)]
        if sandbox_config
            .as_ref()
            .and_then(|sandbox| sandbox.app_container.as_ref())
            .is_some()
        {
            let sandbox = sandbox_config
                .as_ref()
                .ok_or_else(|| McpError::Protocol("AppContainer 配置缺失".into()))?;
            let (child, stdio) = crate::process_sandbox::SandboxedChild::spawn(
                crate::process_sandbox::SandboxedCommand {
                    program: config.command.clone(),
                    args: config.args.clone(),
                    env: config.env.clone(),
                    cwd: config.work_dir.clone(),
                    clear_env: config.clear_env,
                },
                sandbox,
            )?;
            spawn_stderr_log(Box::new(stdio.stderr));
            let transport = Box::new(StdioTransport {
                stdin: Box::new(stdio.stdin),
                stdout: BufReader::new(Box::new(stdio.stdout)),
            });
            return Self::connect_with_child(
                transport,
                config.permission,
                Duration::from_millis(config.timeout_ms.max(1)),
                config.tool_prefix,
                config.capabilities,
                config.protocol_version,
                Some(StdioChild::Sandboxed(child)),
                None,
            )
            .await;
        }

        let mut command = Command::new(&config.command);
        command.args(&config.args);
        if let Some(work_dir) = &config.work_dir {
            command.current_dir(work_dir);
        }
        if config.clear_env {
            command.env_clear();
        }
        command
            .envs(&config.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command.spawn()?;
        let sandbox = match sandbox_config {
            Some(sandbox) => Some(ProcessSandbox::attach(&child, sandbox)?),
            None => None,
        };
        if let Some(stderr) = child.stderr.take() {
            spawn_stderr_log(Box::new(stderr));
        }
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| McpError::Protocol("MCP 子进程没有 stdin".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| McpError::Protocol("MCP 子进程没有 stdout".into()))?;
        let transport = Box::new(StdioTransport {
            stdin: Box::new(stdin),
            stdout: BufReader::new(Box::new(stdout)),
        });
        Self::connect_with_child(
            transport,
            config.permission,
            Duration::from_millis(config.timeout_ms.max(1)),
            config.tool_prefix,
            config.capabilities,
            config.protocol_version,
            Some(StdioChild::Tokio(child)),
            sandbox,
        )
        .await
    }

    /// 连接宿主配置的 Streamable HTTP MCP server，并完成握手和工具发现。
    pub async fn connect_http(config: McpHttpConfig) -> Result<Self, McpError> {
        let transport = HttpTransport::new(&config).await?;
        Self::connect_with_child(
            Box::new(transport),
            config.permission,
            Duration::from_millis(config.timeout_ms.max(1)),
            config.tool_prefix,
            config.capabilities,
            config.protocol_version,
            None,
            None,
        )
        .await
    }

    // 连接参数和 MCP 配置字段一一对应，拆成结构体只会多一层搬运。
    #[allow(clippy::too_many_arguments)]
    async fn connect_with_child(
        transport: Box<dyn McpTransport>,
        permission: ToolPermission,
        timeout: Duration,
        tool_prefix: String,
        capabilities: Vec<ToolCapability>,
        protocol_version: String,
        child: Option<StdioChild>,
        sandbox: Option<ProcessSandbox>,
    ) -> Result<Self, McpError> {
        let client = Self {
            transport: AsyncMutex::new(transport),
            next_id: AtomicU64::new(1),
            tools: Mutex::new(Vec::new()),
            permission,
            tool_prefix,
            capabilities,
            protocol_version: if protocol_version.trim().is_empty() {
                DEFAULT_MCP_PROTOCOL_VERSION.into()
            } else {
                protocol_version
            },
            timeout: timeout.max(Duration::from_millis(1)),
            child: Mutex::new(child),
            _sandbox: Mutex::new(sandbox),
            handler: None,
            notifications: Mutex::new(Vec::new()),
        };
        client.initialize().await?;
        client.transport.lock().await.start_background().await?;
        client.refresh_tools().await?;
        Ok(client)
    }

    async fn initialize(&self) -> Result<(), McpError> {
        let result = self
            .request(
                "initialize",
                json!({
                    "protocolVersion": self.protocol_version,
                    "capabilities": {},
                    "clientInfo": {
                        "name": "dimworld-agent",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            )
            .await?;
        if !result.is_object() {
            return Err(McpError::Protocol("initialize result 不是对象".into()));
        }
        self.notify("notifications/initialized", json!({})).await
    }

    async fn refresh_tools(&self) -> Result<(), McpError> {
        let mut cursor: Option<String> = None;
        let mut seen_cursors = BTreeSet::new();
        let mut discovered = Vec::new();
        let mut pages = 0usize;

        loop {
            pages += 1;
            let params = cursor
                .as_ref()
                .map(|cursor| json!({"cursor": cursor}))
                .unwrap_or_else(|| json!({}));
            let result = self.request("tools/list", params).await?;
            let page = parse_tools(
                &result,
                self.permission,
                &self.tool_prefix,
                &self.capabilities,
            )?;
            discovered.extend(page.tools);

            let Some(next_cursor) = page.next_cursor else {
                break;
            };
            if pages >= MAX_TOOL_PAGES {
                return Err(McpError::Protocol(format!(
                    "MCP tools/list 超过 {MAX_TOOL_PAGES} 页"
                )));
            }
            if !seen_cursors.insert(next_cursor.clone()) {
                return Err(McpError::Protocol(format!(
                    "MCP tools/list 游标重复: {next_cursor}"
                )));
            }
            cursor = Some(next_cursor);
        }

        let mut names = BTreeSet::new();
        for tool in &discovered {
            if !names.insert(tool.spec.name.clone()) {
                return Err(McpError::Protocol(format!(
                    "MCP 工具重复注册: {}",
                    tool.spec.name
                )));
            }
        }

        *self
            .tools
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = discovered;
        Ok(())
    }

    fn record_notification(&self, notification: McpNotification) {
        let mut inbox = self
            .notifications
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        inbox.push(notification);
        if inbox.len() > MAX_MCP_NOTIFICATIONS {
            let overflow = inbox.len() - MAX_MCP_NOTIFICATIONS;
            inbox.drain(0..overflow);
        }
    }

    /// 已收到的服务端通知，按时间顺序。只读快照。
    pub fn notifications(&self) -> Vec<McpNotification> {
        self.notifications
            .lock()
            .map(|inbox| inbox.clone())
            .unwrap_or_default()
    }

    /// 取走通知并清空。宿主在“刷新并确认消费”之后调用。
    pub fn take_notifications(&self) -> Vec<McpNotification> {
        let mut inbox = self
            .notifications
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::take(&mut *inbox)
    }

    pub fn tools_changed(&self) -> bool {
        self.notifications
            .lock()
            .map(|inbox| inbox.iter().any(McpNotification::tools_changed))
            .unwrap_or(false)
    }

    /// 重新拉取工具清单。通知只是信号，这里才是真的把新清单装进来。
    pub async fn refresh(&self) -> Result<Vec<ToolSpec>, McpError> {
        self.refresh_tools().await?;
        Ok(self.tool_specs())
    }

    /// 返回发现到的工具定义。同一 client 内重名会在握手时报错；跨 server
    /// 重名由宿主用 `tool_prefix` 或 `ToolRegistry` 处理。
    pub fn tool_specs(&self) -> Vec<ToolSpec> {
        self.discovered_tools()
            .into_iter()
            .map(|tool| tool.spec)
            .collect()
    }

    fn discovered_tools(&self) -> Vec<DiscoveredTool> {
        self.tools
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// 把发现的工具包装成运行层 `Tool`，供宿主注册到 `ToolRegistry`。
    /// 绑定 MCP 反向请求处理器；必须在 `Arc` 共享前调用。
    pub fn set_handler(&mut self, handler: Arc<dyn McpServerHandler>) {
        self.handler = Some(handler);
    }

    pub fn into_tools(self: &Arc<Self>) -> Vec<Arc<dyn Tool>> {
        self.discovered_tools()
            .into_iter()
            .map(|tool| {
                Arc::new(McpTool {
                    client: Arc::clone(self),
                    spec: tool.spec,
                    remote_name: tool.remote_name,
                }) as Arc<dyn Tool>
            })
            .collect()
    }

    /// 列出 server 暴露的资源。只读，不改变工具注册表。
    pub async fn list_resources(&self) -> Result<Value, McpError> {
        self.request("resources/list", json!({})).await
    }

    /// 读取一个资源。`uri` 由 resources/list 返回。
    pub async fn read_resource(&self, uri: &str) -> Result<Value, McpError> {
        self.request("resources/read", json!({"uri": uri})).await
    }

    /// 列出 server 暴露的提示词。
    pub async fn list_prompts(&self) -> Result<Value, McpError> {
        self.request("prompts/list", json!({})).await
    }

    /// 取一个提示词。`arguments` 是提示词参数对象。
    pub async fn get_prompt(&self, name: &str, arguments: Value) -> Result<Value, McpError> {
        self.request("prompts/get", json!({"name": name, "arguments": arguments}))
            .await
    }

    async fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, ToolError> {
        let result = self
            .request("tools/call", json!({"name": name, "arguments": arguments}))
            .await
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        if result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let text = content_text(&result);
            return Err(ToolError::Failed(if text.is_empty() {
                "MCP 工具返回错误（无文本内容）".into()
            } else {
                text
            }));
        }
        Ok(result)
    }

    async fn notify(&self, method: &str, params: Value) -> Result<(), McpError> {
        let message = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        });
        let mut transport = self.transport.lock().await;
        timeout(self.timeout, transport.send_line(&message.to_string()))
            .await
            .map_err(|_| McpError::Timeout)?
    }

    async fn request(&self, method: &str, params: Value) -> Result<Value, McpError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        let mut transport = self.transport.lock().await;
        let sent = timeout(self.timeout, transport.send_line(&message.to_string()))
            .await
            .map_err(|_| McpError::Timeout)?;
        sent?;

        loop {
            let line = timeout(self.timeout, transport.recv_line())
                .await
                .map_err(|_| McpError::Timeout)?;
            let Some(line) = line? else {
                return Err(McpError::Closed);
            };
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let value: Value = serde_json::from_str(line)?;
            if value.get("method").is_some() {
                if let Some(request_id) = value.get("id") {
                    let method = value
                        .get("method")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let params = value.get("params").cloned().unwrap_or_else(|| json!({}));
                    let error = if let Some(handler) = &self.handler {
                        if handler.supports(method) {
                            match handler.handle_request(method, &params).await {
                                Ok(result) => {
                                    let reply = json!({
                                        "jsonrpc": "2.0",
                                        "id": request_id.clone(),
                                        "result": result
                                    });
                                    timeout(self.timeout, transport.send_line(&reply.to_string()))
                                        .await
                                        .map_err(|_| McpError::Timeout)??;
                                    continue;
                                }
                                Err(err) => Some((-32603, format!("MCP 反向请求处理失败: {err}"))),
                            }
                        } else {
                            Some((-32601, format!("dimworld-agent 未实现 {method}")))
                        }
                    } else {
                        Some((-32601, "dimworld-agent 未绑定 MCP 反向请求处理器".into()))
                    };
                    let Some((code, message)) = error else {
                        continue;
                    };
                    let reply = json!({
                        "jsonrpc": "2.0",
                        "id": request_id.clone(),
                        "error": {"code": code, "message": message}
                    });
                    timeout(self.timeout, transport.send_line(&reply.to_string()))
                        .await
                        .map_err(|_| McpError::Timeout)??;
                }
                // 服务端通知没有 id。以前在这里直接丢弃；现在至少记录“清单变了”，
                // 让宿主有机会刷新，而不是继续用一份过期工具表。
                if value.get("id").is_none() {
                    let method = value
                        .get("method")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let params = value.get("params").cloned().unwrap_or_else(|| json!({}));
                    self.record_notification(McpNotification::classify(method, &params));
                }
                continue;
            }
            if value.get("id").and_then(Value::as_u64) != Some(id) {
                // 通知、其他请求的响应或服务端反向请求：当前版本忽略。
                continue;
            }
            if let Some(error) = value.get("error") {
                let code = error.get("code").and_then(Value::as_i64).unwrap_or(0);
                let message = error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("未知错误")
                    .to_string();
                return Err(McpError::Rpc { code, message });
            }
            return value
                .get("result")
                .cloned()
                .ok_or_else(|| McpError::Protocol("JSON-RPC 响应缺少 result".into()));
        }
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        if let Ok(mut child) = self.child.lock()
            && let Some(child) = child.as_mut()
        {
            child.start_kill();
        }
    }
}

struct McpTool {
    client: Arc<McpClient>,
    spec: ToolSpec,
    remote_name: String,
}

#[async_trait]
impl Tool for McpTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        self.client.call_tool(&self.remote_name, arguments).await
    }
}

type BoxedReader = Box<dyn AsyncRead + Send + Unpin>;
type BoxedWriter = Box<dyn AsyncWrite + Send + Unpin>;

fn spawn_stderr_log(stderr: BoxedReader) {
    tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            tracing::warn!(target: "dimworld_agent::mcp", "MCP stderr: {line}");
        }
    });
}

struct StdioTransport {
    stdin: BoxedWriter,
    stdout: BufReader<BoxedReader>,
}

#[async_trait]
impl McpTransport for StdioTransport {
    async fn send_line(&mut self, line: &str) -> Result<(), McpError> {
        self.stdin.write_all(line.as_bytes()).await?;
        self.stdin.write_all(b"\n").await?;
        self.stdin.flush().await?;
        Ok(())
    }

    async fn recv_line(&mut self) -> Result<Option<String>, McpError> {
        let mut line = String::new();
        let read = self.stdout.read_line(&mut line).await?;
        Ok((read > 0).then_some(line))
    }
}

struct McpToolsPage {
    tools: Vec<DiscoveredTool>,
    next_cursor: Option<String>,
}

fn parse_tools(
    result: &Value,
    permission: ToolPermission,
    tool_prefix: &str,
    capabilities: &[ToolCapability],
) -> Result<McpToolsPage, McpError> {
    let tools = result
        .get("tools")
        .and_then(Value::as_array)
        .ok_or_else(|| McpError::Protocol("tools/list result 缺少 tools 数组".into()))?;
    let mut specs = Vec::with_capacity(tools.len());
    for tool in tools {
        let name = tool
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| McpError::Protocol("MCP 工具缺少非空 name".into()))?;
        let description = tool
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let input_schema = tool
            .get("inputSchema")
            .cloned()
            .unwrap_or_else(|| json!({"type": "object"}));
        if !input_schema.is_object() {
            return Err(McpError::Protocol(format!(
                "MCP 工具 {name} 的 inputSchema 不是对象"
            )));
        }
        let annotations = tool.get("annotations");
        let read_only = annotations
            .and_then(|value| value.get("readOnlyHint"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let destructive = annotations
            .and_then(|value| value.get("destructiveHint"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let permission = if read_only {
            ToolPermission::Read
        } else if destructive {
            ToolPermission::Write
        } else {
            permission
        };
        specs.push(DiscoveredTool {
            remote_name: name.to_string(),
            spec: ToolSpec::new(
                format!("{tool_prefix}{name}"),
                description,
                input_schema,
                permission,
            )
            .with_capabilities(capabilities.to_vec()),
        });
    }
    let next_cursor = result
        .get("nextCursor")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|cursor| !cursor.is_empty())
        .map(str::to_string);
    Ok(McpToolsPage {
        tools: specs,
        next_cursor,
    })
}

fn content_text(result: &Value) -> String {
    result
        .get("content")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex as StdMutex;

    struct MemoryTransport {
        incoming: VecDeque<String>,
        sent: Arc<StdMutex<Vec<Value>>>,
    }

    struct EchoHandler;

    #[async_trait]
    impl McpServerHandler for EchoHandler {
        async fn handle_request(&self, method: &str, params: &Value) -> Result<Value, String> {
            assert_eq!(method, "sampling/createMessage");
            Ok(json!({
                "role": "assistant",
                "content": {"type": "text", "text": format!("handled {}", params["n"])}
            }))
        }
    }

    #[async_trait]
    impl McpTransport for MemoryTransport {
        async fn send_line(&mut self, line: &str) -> Result<(), McpError> {
            let value = serde_json::from_str(line)?;
            self.sent
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(value);
            Ok(())
        }

        async fn recv_line(&mut self) -> Result<Option<String>, McpError> {
            Ok(self.incoming.pop_front())
        }
    }

    fn initialize_response() -> Value {
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "protocolVersion": "2024-11-05",
                "serverInfo": {"name": "mock", "version": "0.1"}
            }
        })
    }

    fn tools_response() -> Value {
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "result": {
                "tools": [{
                    "name": "echo",
                    "description": "回显文本",
                    "inputSchema": {
                        "type": "object",
                        "properties": {"text": {"type": "string"}}
                    }
                }]
            }
        })
    }

    async fn connect_with(responses: Vec<Value>) -> (Arc<McpClient>, Arc<StdMutex<Vec<Value>>>) {
        let sent = Arc::new(StdMutex::new(Vec::new()));
        let transport = MemoryTransport {
            incoming: responses
                .into_iter()
                .map(|value| value.to_string())
                .collect(),
            sent: Arc::clone(&sent),
        };
        let client = McpClient::connect(
            Box::new(transport),
            ToolPermission::Read,
            Duration::from_secs(1),
        )
        .await
        .expect("MCP 握手应成功");
        (Arc::new(client), sent)
    }

    async fn connect_with_options(
        responses: Vec<Value>,
        permission: ToolPermission,
        prefix: &str,
    ) -> (Arc<McpClient>, Arc<StdMutex<Vec<Value>>>) {
        let sent = Arc::new(StdMutex::new(Vec::new()));
        let transport = MemoryTransport {
            incoming: responses
                .into_iter()
                .map(|value| value.to_string())
                .collect(),
            sent: Arc::clone(&sent),
        };
        let client = McpClient::connect_with_prefix(
            Box::new(transport),
            permission,
            Duration::from_secs(1),
            prefix,
        )
        .await
        .expect("MCP 握手应成功");
        (Arc::new(client), sent)
    }

    #[tokio::test]
    async fn initializes_lists_tools_and_calls_them() {
        let (client, sent) = connect_with(vec![
            initialize_response(),
            tools_response(),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "result": {
                    "content": [{"type": "text", "text": "hi"}],
                    "isError": false
                }
            }),
        ])
        .await;
        assert_eq!(client.tool_specs().len(), 1);
        assert_eq!(client.tool_specs()[0].name, "echo");

        let tools = client.into_tools();
        assert_eq!(tools.len(), 1);
        let output = tools[0]
            .call(json!({"text": "hi"}), &ToolContext::default())
            .await
            .expect("工具调用应成功");
        assert_eq!(output["content"][0]["text"], "hi");

        let sent = sent.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(sent.len(), 4);
        assert_eq!(sent[0]["method"], "initialize");
        assert_eq!(sent[1]["method"], "notifications/initialized");
        assert_eq!(sent[2]["method"], "tools/list");
        assert_eq!(sent[3]["method"], "tools/call");
        assert_eq!(sent[3]["params"]["name"], "echo");
    }

    #[tokio::test]
    async fn rejects_server_initiated_requests_without_hanging() {
        let (client, sent) = connect_with(vec![
            initialize_response(),
            json!({
                "jsonrpc": "2.0",
                "id": 99,
                "method": "sampling/createMessage",
                "params": {}
            }),
            tools_response(),
        ])
        .await;
        assert_eq!(client.tool_specs().len(), 1);
        let sent = sent.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let rejection = sent
            .iter()
            .find(|message| message.get("id") == Some(&json!(99)))
            .expect("应回应服务端反向请求");
        assert_eq!(rejection["error"]["code"], -32601);
    }

    #[test]
    fn protocol_version_can_be_overridden() {
        let stdio = McpServerConfig::new("mock")
            .protocol_version("2025-03-26")
            .clear_env()
            .work_dir("sandbox");
        assert_eq!(stdio.protocol_version, "2025-03-26");
        assert!(stdio.clear_env);
        #[cfg(windows)]
        assert!(stdio.process_sandbox.is_some());
        assert_eq!(
            stdio.work_dir.as_deref(),
            Some(std::path::Path::new("sandbox"))
        );
        let http = McpHttpConfig::new("http://127.0.0.1/mcp").protocol_version("2025-03-26");
        assert_eq!(http.protocol_version, "2025-03-26");
    }

    #[tokio::test]
    async fn paginates_tools_and_applies_prefix_and_annotations() {
        let (client, sent) = connect_with_options(
            vec![
                initialize_response(),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "result": {
                        "tools": [
                            {
                                "name": "read",
                                "description": "只读",
                                "inputSchema": {"type": "object"},
                                "annotations": {"readOnlyHint": true}
                            },
                            {
                                "name": "delete",
                                "description": "删除",
                                "inputSchema": {"type": "object"},
                                "annotations": {"destructiveHint": true}
                            }
                        ],
                        "nextCursor": "page-2"
                    }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "result": {
                        "tools": [{
                            "name": "unmarked",
                            "description": "未标注",
                            "inputSchema": {"type": "object"}
                        }]
                    }
                }),
            ],
            ToolPermission::Write,
            "github.",
        )
        .await;

        let specs = client.tool_specs();
        assert_eq!(specs.len(), 3);
        assert_eq!(specs[0].name, "github.read");
        assert_eq!(specs[0].permission, ToolPermission::Read);
        assert_eq!(specs[1].name, "github.delete");
        assert_eq!(specs[1].permission, ToolPermission::Write);
        assert_eq!(specs[2].name, "github.unmarked");
        assert_eq!(specs[2].permission, ToolPermission::Write);

        let sent = sent.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(sent[2]["method"], "tools/list");
        assert_eq!(sent[2]["params"], json!({}));
        assert_eq!(sent[3]["method"], "tools/list");
        assert_eq!(sent[3]["params"]["cursor"], "page-2");
    }

    #[tokio::test]
    async fn rejects_repeated_tool_cursor() {
        let result = McpClient::connect_with_prefix(
            Box::new(MemoryTransport {
                incoming: VecDeque::from([
                    initialize_response().to_string(),
                    json!({
                        "jsonrpc": "2.0",
                        "id": 2,
                        "result": {
                            "tools": [],
                            "nextCursor": "same"
                        }
                    })
                    .to_string(),
                    json!({
                        "jsonrpc": "2.0",
                        "id": 3,
                        "result": {
                            "tools": [],
                            "nextCursor": "same"
                        }
                    })
                    .to_string(),
                ]),
                sent: Arc::new(StdMutex::new(Vec::new())),
            }),
            ToolPermission::Read,
            Duration::from_secs(1),
            "",
        )
        .await;
        assert!(matches!(result, Err(McpError::Protocol(message)) if message.contains("游标重复")));
    }

    #[tokio::test]
    async fn tool_is_error_becomes_tool_error() {
        let (client, _) = connect_with(vec![
            initialize_response(),
            tools_response(),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "result": {
                    "content": [{"type": "text", "text": "boom"}],
                    "isError": true
                }
            }),
        ])
        .await;
        let tools = client.into_tools();
        let err = tools[0]
            .call(json!({"text": "hi"}), &ToolContext::default())
            .await
            .expect_err("isError=true 应变成 ToolError");
        assert!(matches!(err, ToolError::Failed(message) if message == "boom"));
    }

    #[tokio::test]
    async fn rpc_error_fails_handshake() {
        let sent = Arc::new(StdMutex::new(Vec::new()));
        let transport = MemoryTransport {
            incoming: VecDeque::from([json!({
                "jsonrpc": "2.0",
                "id": 1,
                "error": {"code": -32601, "message": "method not found"}
            })
            .to_string()]),
            sent,
        };
        let result = McpClient::connect(
            Box::new(transport),
            ToolPermission::Read,
            Duration::from_secs(1),
        )
        .await;
        let err = match result {
            Ok(_) => panic!("RPC 错误应失败"),
            Err(err) => err,
        };
        assert!(matches!(
            err,
            McpError::Rpc { code: -32601, message } if message == "method not found"
        ));
    }

    #[tokio::test]
    async fn handler_answers_sampling_request_during_tool_call() {
        let (client, sent) = connect_with(vec![
            initialize_response(),
            tools_response(),
            json!({
                "jsonrpc": "2.0",
                "id": 99,
                "method": "sampling/createMessage",
                "params": {"n": 7}
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "result": {
                    "content": [{"type": "text", "text": "tool done"}],
                    "isError": false
                }
            }),
        ])
        .await;
        let mut client = client;
        Arc::get_mut(&mut client)
            .expect("测试内 client 应唯一")
            .set_handler(Arc::new(EchoHandler));
        let tools = client.into_tools();
        let output = tools[0]
            .call(
                json!({"text": "hi"}),
                &ToolContext {
                    run_id: "handler-test".into(),
                    ..ToolContext::default()
                },
            )
            .await
            .expect("工具调用失败");
        assert_eq!(output["content"][0]["text"], "tool done");

        let sent = sent.lock().unwrap();
        let reply = sent
            .iter()
            .find(|message| message.get("id") == Some(&json!(99)))
            .expect("应回复 sampling 请求");
        assert_eq!(reply["result"]["content"]["text"], "handled 7");
    }

    #[test]
    fn http_host_allowlist_matches_host_and_optional_port() {
        let url = Url::parse("https://mcp.example.com:8443/rpc").unwrap();
        assert!(host_allowed(&url, &["mcp.example.com".into()]));
        assert!(host_allowed(&url, &["mcp.example.com:8443".into()]));
        assert!(!host_allowed(&url, &["mcp.example.com:443".into()]));
        assert!(!host_allowed(&url, &["other.example.com".into()]));
        assert!(!host_allowed(&url, &["example.com".into()]));

        let ipv6 = Url::parse("http://[::1]:9000/mcp").unwrap();
        assert!(host_allowed(&ipv6, &["[::1]:9000".into()]));
        assert!(host_allowed(&ipv6, &["::1".into()]));
        assert!(!host_allowed(&ipv6, &["127.0.0.1".into()]));
    }

    #[test]
    fn oauth_form_values_are_percent_encoded() {
        assert_eq!(
            form_encode("client id+secret/中文"),
            "client%20id%2Bsecret%2F%E4%B8%AD%E6%96%87"
        );
    }
}
