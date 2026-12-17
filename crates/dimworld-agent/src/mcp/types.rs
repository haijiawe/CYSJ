//! MCP 错误类型与 server 配置（stdio / HTTP / OAuth / 进程沙箱）。

use super::*;
use std::path::PathBuf;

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
pub(super) fn default_process_sandbox() -> Option<ProcessSandboxConfig> {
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
