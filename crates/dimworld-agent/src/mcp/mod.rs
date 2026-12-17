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

#![allow(unused_imports)]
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

mod client;
mod http;
mod oauth;
mod protocol;
mod tool;
mod types;

pub use client::{McpClient, McpNotification};
#[cfg(test)]
use http::{form_encode, host_allowed};
pub use oauth::{
    McpOAuthTokens, exchange_mcp_authorization_code, mcp_oauth_token_is_fresh,
    refresh_mcp_oauth_token,
};
pub use types::{
    DEFAULT_MCP_PROTOCOL_VERSION, McpError, McpHttpConfig, McpOAuthConfig, McpServerConfig,
    McpServerHandler, McpTransport,
};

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
