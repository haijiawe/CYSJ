//! MCP 配置文件加载。
//!
//! 这是“宿主显式配置”的入口，不是让模型自己决定启动什么进程。支持本项目的
//! `servers` 数组，也兼容 Claude Desktop 常见的 `mcpServers` 对象：
//!
//! ```json
//! {
//!   "servers": [
//!     {
//!       "name": "filesystem",
//!       "command": "npx",
//!       "args": ["-y", "@modelcontextprotocol/server-filesystem", "E:\\workspace"],
//!       "permission": "read",
//!       "tool_prefix": "fs."
//!     },
//!     {
//!       "name": "remote",
//!       "url": "https://mcp.example.com/mcp",
//!       "allowed_hosts": ["mcp.example.com"],
//!       "permission": "write",
//!       "tool_prefix": "remote."
//!     }
//!   ]
//! }
//! ```
//!
//! stdio server 默认绑定 Windows Job Object；需要 AppContainer 时在配置里
//! 打开 `app_container`，并显式给 `app_container_root`。HTTP server 的
//! `allowed_hosts` 为空表示不限制，生产配置应显式填写。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;
use thiserror::Error;

use crate::mcp::{McpClient, McpError, McpHttpConfig, McpOAuthConfig, McpServerConfig};
use crate::{Tool, ToolCapability, ToolPermission};

#[derive(Debug, Error)]
pub enum McpConfigError {
    #[error("读取 MCP 配置失败: {0}")]
    Io(#[from] std::io::Error),
    #[error("解析 MCP 配置失败: {0}")]
    Json(#[from] serde_json::Error),
    #[error("MCP 配置错误: {0}")]
    Invalid(String),
    #[error("MCP server {server} 连接失败: {source}")]
    Connect {
        server: String,
        #[source]
        source: McpError,
    },
    #[error("MCP 工具名重复: {0}（给 server 设置不同的 tool_prefix）")]
    DuplicateTool(String),
}

/// 一次加载的结果。连接失败的 server 不阻断整个服务启动，但会记录在
/// `failures` 里；配置语法错误和工具重名会直接报错。
pub struct McpLoadReport {
    pub tools: Vec<Arc<dyn Tool>>,
    pub connected: Vec<String>,
    pub failures: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawConfig {
    servers: Vec<RawServer>,
    #[serde(rename = "mcpServers")]
    mcp_servers: BTreeMap<String, RawServer>,
}

#[derive(Debug, Deserialize)]
#[serde(default)]
struct RawServer {
    name: String,
    enabled: bool,
    #[serde(rename = "type", alias = "transport")]
    transport: String,
    command: String,
    args: Vec<String>,
    env: BTreeMap<String, String>,
    cwd: Option<PathBuf>,
    url: String,
    headers: BTreeMap<String, String>,
    permission: String,
    tool_prefix: String,
    protocol_version: String,
    timeout_ms: u64,
    clear_env: bool,
    allowed_hosts: Vec<String>,
    oauth: Option<RawOAuth>,
    app_container: bool,
    app_container_root: Option<PathBuf>,
    allow_network: bool,
    /// 运行层能力声明：`process` / `network` / `filesystem` / `none`。
    /// 不填时 stdio 默认全量、HTTP 默认 `network`。
    capabilities: Vec<String>,
}

impl Default for RawServer {
    fn default() -> Self {
        Self {
            name: String::new(),
            enabled: true,
            transport: String::new(),
            command: String::new(),
            args: Vec::new(),
            env: BTreeMap::new(),
            cwd: None,
            url: String::new(),
            headers: BTreeMap::new(),
            permission: "read".into(),
            tool_prefix: String::new(),
            protocol_version: String::new(),
            timeout_ms: 10_000,
            clear_env: false,
            allowed_hosts: Vec::new(),
            oauth: None,
            app_container: false,
            app_container_root: None,
            allow_network: false,
            capabilities: Vec::new(),
        }
    }
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
struct RawOAuth {
    token_url: String,
    authorization_url: String,
    redirect_uri: String,
    client_id: String,
    client_secret: String,
    scope: String,
    access_token: String,
    refresh_token: String,
    expires_at_ms: Option<u64>,
}

/// 读取并连接配置文件里的所有 enabled server。
pub async fn load_mcp_config(path: &Path) -> Result<McpLoadReport, McpConfigError> {
    let text = std::fs::read_to_string(path)?;
    let config: RawConfig = serde_json::from_str(&text)?;
    let mut servers = config.servers;
    for (name, mut server) in config.mcp_servers {
        if server.name.trim().is_empty() {
            server.name = name;
        }
        servers.push(server);
    }
    let mut report = McpLoadReport {
        tools: Vec::new(),
        connected: Vec::new(),
        failures: Vec::new(),
    };
    let mut names = BTreeSet::new();
    for (index, server) in servers.into_iter().enumerate() {
        if !server.enabled {
            continue;
        }
        let name = server.name.trim().to_string();
        let name = if name.is_empty() {
            format!("server-{}", index + 1)
        } else {
            name
        };
        if !names.insert(name.clone()) {
            return Err(McpConfigError::Invalid(format!(
                "MCP server 名称重复: {name}"
            )));
        }
        match connect_server(&name, server).await {
            Ok(client) => {
                let client = Arc::new(client);
                let tools = client.into_tools();
                report
                    .connected
                    .push(format!("{name} ({} 个工具)", tools.len()));
                report.tools.extend(tools);
            }
            Err(source) => report.failures.push(format!("{name}: {source}")),
        }
    }

    let mut seen = BTreeSet::new();
    for tool in &report.tools {
        let name = tool.spec().name;
        if !seen.insert(name.clone()) {
            return Err(McpConfigError::DuplicateTool(name));
        }
    }
    Ok(report)
}

/// 只连接配置里的一个 server，供 resources/prompts 的按需读取使用。
/// 找不到时返回 `Invalid`；禁用的 server 也拒绝连接。
pub async fn connect_configured_server(
    path: &Path,
    name: &str,
) -> Result<McpClient, McpConfigError> {
    let text = std::fs::read_to_string(path)?;
    let config: RawConfig = serde_json::from_str(&text)?;
    for (index, server) in config.servers.into_iter().enumerate() {
        let effective = if server.name.trim().is_empty() {
            format!("server-{}", index + 1)
        } else {
            server.name.clone()
        };
        if effective == name {
            if !server.enabled {
                return Err(McpConfigError::Invalid(format!(
                    "MCP server 已停用: {name}"
                )));
            }
            return connect_server(&effective, server).await.map_err(|source| {
                McpConfigError::Connect {
                    server: effective,
                    source,
                }
            });
        }
    }
    for (key, server) in config.mcp_servers {
        let effective = if server.name.trim().is_empty() {
            key
        } else {
            server.name.clone()
        };
        if effective == name {
            if !server.enabled {
                return Err(McpConfigError::Invalid(format!(
                    "MCP server 已停用: {name}"
                )));
            }
            return connect_server(&effective, server).await.map_err(|source| {
                McpConfigError::Connect {
                    server: effective,
                    source,
                }
            });
        }
    }
    Err(McpConfigError::Invalid(format!(
        "MCP server 不存在: {name}"
    )))
}

async fn connect_server(name: &str, server: RawServer) -> Result<McpClient, McpError> {
    let permission = parse_permission(&server.permission)?;
    let capabilities = parse_capabilities(&server.capabilities)?;
    let has_capabilities = !server.capabilities.is_empty();
    let transport = if !server.transport.trim().is_empty() {
        server.transport.trim().to_ascii_lowercase()
    } else if !server.url.trim().is_empty() {
        "http".into()
    } else {
        "stdio".into()
    };
    match transport.as_str() {
        "stdio" => {
            if server.command.trim().is_empty() {
                return Err(McpError::Protocol(format!(
                    "MCP server {name} 的 stdio 配置缺少 command"
                )));
            }
            let mut config = McpServerConfig::new(server.command);
            config.args = server.args;
            config.env = server.env;
            config.permission = permission;
            config.tool_prefix = server.tool_prefix;
            config.timeout_ms = server.timeout_ms.max(1);
            if !server.protocol_version.trim().is_empty() {
                config.protocol_version = server.protocol_version;
            }
            config.work_dir = server.cwd;
            config.clear_env = server.clear_env;
            config.allowed_hosts = server.allowed_hosts;
            config.oauth = server.oauth.map(Into::into);
            if has_capabilities {
                config.capabilities = capabilities.clone();
            }
            if server.app_container {
                config = config.app_container();
                if let Some(root) = server.app_container_root {
                    config = config.app_container_root(root);
                }
                if server.allow_network {
                    config = config.allow_network();
                }
            }
            McpClient::spawn_stdio(config).await
        }
        "http" | "streamable-http" => {
            if server.url.trim().is_empty() {
                return Err(McpError::Protocol(format!(
                    "MCP server {name} 的 HTTP 配置缺少 url"
                )));
            }
            let mut config = McpHttpConfig::new(server.url);
            config.headers = server.headers;
            config.permission = permission;
            config.tool_prefix = server.tool_prefix;
            config.timeout_ms = server.timeout_ms.max(1);
            if !server.protocol_version.trim().is_empty() {
                config.protocol_version = server.protocol_version;
            }
            config.allowed_hosts = server.allowed_hosts;
            config.oauth = server.oauth.map(Into::into);
            if has_capabilities {
                config.capabilities = capabilities.clone();
            }
            McpClient::connect_http(config).await
        }
        other => Err(McpError::Protocol(format!(
            "MCP server {name} 的 transport 不支持: {other}（只支持 stdio/http）"
        ))),
    }
}

fn parse_capabilities(values: &[String]) -> Result<Vec<ToolCapability>, McpError> {
    if values.is_empty() {
        return Ok(Vec::new());
    }
    let mut capabilities = Vec::new();
    for value in values {
        let capability = match value.trim().to_ascii_lowercase().as_str() {
            "none" | "off" => {
                if values.len() != 1 {
                    return Err(McpError::Protocol(
                        "MCP capabilities 的 none 不能和其它能力混用".into(),
                    ));
                }
                return Ok(Vec::new());
            }
            "process" | "subprocess" => ToolCapability::Process,
            "network" | "net" => ToolCapability::Network,
            "filesystem" | "fs" => ToolCapability::Filesystem,
            other => {
                return Err(McpError::Protocol(format!(
                    "MCP capability 不支持: {other}（只支持 process/network/filesystem/none）"
                )));
            }
        };
        if !capabilities.contains(&capability) {
            capabilities.push(capability);
        }
    }
    Ok(capabilities)
}

fn parse_permission(value: &str) -> Result<ToolPermission, McpError> {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "read" | "read_only" | "readonly" => Ok(ToolPermission::Read),
        "write" | "read_write" | "readwrite" => Ok(ToolPermission::Write),
        other => Err(McpError::Protocol(format!(
            "MCP permission 不支持: {other}（只支持 read/write）"
        ))),
    }
}

impl From<RawOAuth> for McpOAuthConfig {
    fn from(value: RawOAuth) -> Self {
        let mut config = McpOAuthConfig::new(value.token_url, value.client_id, value.client_secret);
        config.scope = value.scope;
        config.authorization_url = value.authorization_url;
        config.redirect_uri = value.redirect_uri;
        config.access_token = value.access_token;
        config.refresh_token = value.refresh_token;
        config.expires_at_ms = value.expires_at_ms;
        config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_servers_and_mcp_servers() {
        let raw: RawConfig = serde_json::from_str(
            r#"{
              "servers": [
                {"name": "local", "command": "npx", "args": ["-y", "server"], "permission": "write"}
              ],
              "mcpServers": {
                "remote": {"url": "https://mcp.example.com/mcp", "allowed_hosts": ["mcp.example.com"]}
              }
            }"#,
        )
        .unwrap();
        assert_eq!(raw.servers.len(), 1);
        assert_eq!(raw.servers[0].name, "local");
        assert_eq!(raw.servers[0].permission, "write");
        assert_eq!(raw.mcp_servers["remote"].url, "https://mcp.example.com/mcp");
    }

    #[test]
    fn permission_and_defaults_are_strict() {
        assert_eq!(parse_permission("READ").unwrap(), ToolPermission::Read);
        assert_eq!(parse_permission("write").unwrap(), ToolPermission::Write);
        assert!(parse_permission("admin").is_err());

        let server = RawServer::default();
        assert!(server.enabled);
        assert_eq!(server.timeout_ms, 10_000);
        assert!(!server.app_container);
    }

    #[test]
    fn oauth_authorization_code_fields_are_loaded() {
        let raw: RawConfig = serde_json::from_str(
            r#"{
              "servers": [{
                "name": "remote",
                "url": "https://mcp.example.com/mcp",
                "oauth": {
                  "token_url": "https://example.com/token",
                  "authorization_url": "https://example.com/authorize",
                  "redirect_uri": "http://127.0.0.1:8014/oauth/mcp/callback",
                  "client_id": "client",
                  "client_secret": "secret",
                  "scope": "mcp.read",
                  "access_token": "access",
                  "refresh_token": "refresh",
                  "expires_at_ms": 123
                }
              }]
            }"#,
        )
        .unwrap();
        let oauth: McpOAuthConfig = raw.servers[0].oauth.clone().expect("oauth 应被解析").into();
        assert_eq!(oauth.authorization_url, "https://example.com/authorize");
        assert_eq!(
            oauth.redirect_uri,
            "http://127.0.0.1:8014/oauth/mcp/callback"
        );
        assert_eq!(oauth.access_token, "access");
        assert_eq!(oauth.refresh_token, "refresh");
        assert_eq!(oauth.expires_at_ms, Some(123));
    }

    #[test]
    fn capabilities_parse_and_reject_unknown() {
        assert_eq!(
            parse_capabilities(&["process".into(), "network".into()]).unwrap(),
            vec![ToolCapability::Process, ToolCapability::Network]
        );
        assert_eq!(parse_capabilities(&["none".into()]).unwrap(), Vec::new());
        assert!(parse_capabilities(&["process".into(), "none".into()]).is_err());
        assert!(parse_capabilities(&["admin".into()]).is_err());
    }
}
