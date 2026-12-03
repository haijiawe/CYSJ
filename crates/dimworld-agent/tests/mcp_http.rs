//! Streamable HTTP MCP 传输的真实回环测试。
//!
//! 用本地 axum server 模拟 MCP：initialize 返回会话头，tools/call 返回
//! SSE（先发一条通知，再发响应），验证 JSON 与 SSE 两条响应路径。

use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use dimworld_agent::{
    ToolContext, ToolPermission,
    mcp::{McpClient, McpHttpConfig, McpOAuthConfig},
};
use serde_json::{Value, json};

type SeenSessions = Arc<Mutex<Vec<Option<String>>>>;

async fn handle(
    State(seen): State<SeenSessions>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    seen.lock().unwrap().push(
        headers
            .get("Mcp-Session-Id")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string),
    );
    let id = body["id"].clone();
    match body["method"].as_str().unwrap_or("") {
        "initialize" => {
            let mut response = Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "serverInfo": {"name": "http-test", "version": "0.1"}
                }
            }))
            .into_response();
            response.headers_mut().insert(
                "Mcp-Session-Id",
                HeaderValue::from_static("session-1"),
            );
            response
        }
        "notifications/initialized" => StatusCode::ACCEPTED.into_response(),
        "tools/list" => Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "tools": [{
                    "name": "echo",
                    "description": "回显文本",
                    "inputSchema": {
                        "type": "object",
                        "properties": {"text": {"type": "string"}},
                        "required": ["text"]
                    },
                    "annotations": {"readOnlyHint": true}
                }]
            }
        }))
        .into_response(),
        "tools/call" => {
            let text = body["params"]["arguments"]["text"].as_str().unwrap_or("");
            let response = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "content": [{"type": "text", "text": format!("echo:{text}")}],
                    "isError": false
                }
            });
            let sse = format!(
                "event: message\ndata: {}\n\nevent: message\ndata: {response}\n\n",
                json!({"jsonrpc": "2.0", "method": "notifications/message", "params": {"level": "info"}})
            );
            ([(header::CONTENT_TYPE, "text/event-stream")], sse).into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

#[tokio::test]
async fn http_transport_rejects_endpoint_and_oauth_hosts_outside_allowlist() {
    let endpoint = McpHttpConfig::new("http://127.0.0.1:9/mcp").allowed_host("mcp.example.com");
    let err = McpClient::connect_http(endpoint)
        .await
        .err()
        .expect("白名单外的 endpoint 不该发起请求");
    assert!(err.to_string().contains("allowed_hosts"), "{err}");

    let oauth = McpHttpConfig::new("https://mcp.example.com/mcp")
        .allowed_host("mcp.example.com")
        .oauth(McpOAuthConfig::new(
            "http://127.0.0.1:9/token",
            "client",
            "secret",
        ));
    let err = McpClient::connect_http(oauth)
        .await
        .err()
        .expect("白名单外的 OAuth token_url 不该发起请求");
    assert!(err.to_string().contains("token_url"), "{err}");
}

#[tokio::test]
async fn http_transport_handles_json_session_and_sse_response() {
    let seen: SeenSessions = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route("/mcp", post(handle))
        .with_state(Arc::clone(&seen));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = McpClient::connect_http(
        McpHttpConfig::new(format!("http://{address}/mcp"))
            .allowed_host("127.0.0.1")
            .tool_prefix("http.")
            .permission(ToolPermission::Read)
            .timeout_ms(5_000),
    )
    .await
    .expect("HTTP MCP 握手失败");
    let client = Arc::new(client);
    let specs = client.tool_specs();
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0].name, "http.echo");
    assert_eq!(specs[0].permission, ToolPermission::Read);

    let tools = client.into_tools();
    assert_eq!(tools.len(), 1);
    let context = ToolContext {
        run_id: "http-test".into(),
        step: 1,
        actor_id: None,
        chat_id: None,
    };
    let output = tools[0]
        .call(json!({"text": "你好"}), &context)
        .await
        .expect("HTTP MCP 工具调用失败");
    assert_eq!(output["content"][0]["text"], "echo:你好");

    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 4);
    assert_eq!(seen[0], None);
    assert!(
        seen[1..]
            .iter()
            .all(|session| session.as_deref() == Some("session-1"))
    );
    server.abort();
}
