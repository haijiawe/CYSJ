//! Streamable HTTP MCP 的 GET SSE 长连接测试。
//!
//! server 在 GET 通道主动发一条 `sampling/createMessage` 反向请求；客户端应把
//! 它当作服务端请求，回 `-32601`，而不是让 server 干等。随后普通 `tools/call`
//! 仍能拿到 POST 响应。

use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    body::Body,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use dimworld_agent::{
    ToolContext,
    mcp::{McpClient, McpHttpConfig},
};
use serde_json::{Value, json};

type Posts = Arc<Mutex<Vec<Value>>>;

async fn handle_post(
    State(posts): State<Posts>,
    _headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    posts.lock().unwrap().push(body.clone());
    let id = body["id"].clone();
    match body["method"].as_str().unwrap_or("") {
        "initialize" => {
            let mut response = Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "serverInfo": {"name": "http-get-test", "version": "0.1"}
                }
            }))
            .into_response();
            response
                .headers_mut()
                .insert("Mcp-Session-Id", HeaderValue::from_static("session-get"));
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
                    }
                }]
            }
        }))
        .into_response(),
        "tools/call" => Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "content": [{"type": "text", "text": "ok"}],
                "isError": false
            }
        }))
        .into_response(),
        "" => StatusCode::ACCEPTED.into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn handle_get() -> Response {
    let reverse = json!({
        "jsonrpc": "2.0",
        "id": 99,
        "method": "sampling/createMessage",
        "params": {}
    });
    let body = format!("event: message\ndata: {reverse}\n\n");
    Response::builder()
        .header(header::CONTENT_TYPE, "text/event-stream")
        .body(Body::from(body))
        .unwrap()
}

#[tokio::test]
async fn http_transport_consumes_get_sse_and_rejects_reverse_request() {
    let posts: Posts = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route("/mcp", post(handle_post).get(handle_get))
        .with_state(Arc::clone(&posts));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = McpClient::connect_http(
        McpHttpConfig::new(format!("http://{address}/mcp"))
            .timeout_ms(5_000),
    )
    .await
    .expect("HTTP MCP 握手失败");
    let client = Arc::new(client);
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;

    let tools = client.into_tools();
    let context = ToolContext {
        run_id: "http-get-test".into(),
        step: 0,
        actor_id: None,
        chat_id: None,
    };
    let output = tools[0]
        .call(json!({"text": "你好"}), &context)
        .await
        .expect("HTTP MCP 工具调用失败");
    assert_eq!(output["content"][0]["text"], "ok");

    let posts = posts.lock().unwrap().clone();
    let reply = posts
        .iter()
        .find(|value| value["id"] == json!(99))
        .expect("客户端没有回复 GET 通道的反向请求");
    assert_eq!(reply["error"]["code"], json!(-32601));
    assert!(
        posts
            .iter()
            .any(|value| value["method"] == json!("tools/call"))
    );
    server.abort();
}
