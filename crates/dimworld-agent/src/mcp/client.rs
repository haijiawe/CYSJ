//! MCP 客户端会话：握手、工具发现与调用、通知队列与事件处理。

use super::http::HttpTransport;
use super::oauth::now_ms;
use super::protocol::{content_text, parse_tools};
use super::tool::{McpTool, StdioTransport, spawn_stderr_log};
use super::*;

/// 防御异常 server 无限翻页；正常 server 不会接近这个值。
pub(super) const MAX_TOOL_PAGES: usize = 100;

/// 已发现工具：`spec.name` 可以带宿主前缀，`remote_name` 始终是 MCP server 认识的名字。
#[derive(Debug, Clone)]
pub(super) struct DiscoveredTool {
    pub(super) remote_name: String,
    pub(super) spec: ToolSpec,
}

/// 已握手、已列出工具的 MCP 客户端。
pub struct McpClient {
    pub(super) transport: AsyncMutex<Box<dyn McpTransport>>,
    pub(super) next_id: AtomicU64,
    pub(super) tools: Mutex<Vec<DiscoveredTool>>,
    pub(super) permission: ToolPermission,
    pub(super) tool_prefix: String,
    pub(super) capabilities: Vec<ToolCapability>,
    pub(super) protocol_version: String,
    pub(super) timeout: Duration,
    pub(super) child: Mutex<Option<StdioChild>>,
    pub(super) _sandbox: Mutex<Option<ProcessSandbox>>,
    pub(super) handler: Option<Arc<dyn McpServerHandler>>,
    /// 服务端主动通知。以前这一类消息在 `request` 里直接丢掉，工具清单变了
    /// 也没人知道；现在至少留下证据，宿主可以查变更、也可以显式刷新。
    pub(super) notifications: Mutex<Vec<McpNotification>>,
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
pub(super) const MAX_MCP_NOTIFICATIONS: usize = 256;

/// stdio 子进程的两种生命周期：普通 tokio 进程，或 Windows AppContainer 原生进程。
pub(super) enum StdioChild {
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

    pub(super) async fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, ToolError> {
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
