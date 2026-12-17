//! MCP resources / prompts 读取与通知。

use super::cache::*;
use super::config::*;
use super::ops::*;
use super::*;

/// 列出某个 server 的资源。复用进程内已经握手的客户端，配置变化后自动失效。
pub async fn list_resources(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
) -> Result<Json<Value>, ApiError> {
    let client = open_server(&state, &name).await?;
    let result = client.list_resources().await;
    if result.is_err() {
        drop_cached_server(&state, &name);
    }
    let result = result.map_err(mcp_gateway_error)?;
    Ok(Json(json!({"ok": true, "server": name, "result": result})))
}

/// 某个 server 已经收到的主动通知。以前这类消息在请求循环里被直接丢弃，
/// 工具清单变了也没人知道；现在至少能查到“变了”。
pub async fn server_notifications(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
) -> Result<Json<Value>, ApiError> {
    let client = open_server(&state, &name).await?;
    let notifications = client.notifications();
    Ok(Json(json!({
        "ok": true,
        "server": name,
        "tools_changed": client.tools_changed(),
        "count": notifications.len(),
        "notifications": notifications,
    })))
}

#[derive(Debug, Deserialize, Default)]
pub struct RefreshMcpQuery {
    /// 刷新成功后是否把通知箱清空。默认保留，便于调用方先看再消费。
    #[serde(default)]
    pub consume: Option<bool>,
}

/// 重新拉取某个 server 的工具清单。通知只是信号，这里才真的换掉旧清单。
pub async fn refresh_server_tools(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
    Query(query): Query<RefreshMcpQuery>,
) -> Result<Json<Value>, ApiError> {
    let client = open_server(&state, &name).await?;
    let tools = client.refresh().await;
    if tools.is_err() {
        drop_cached_server(&state, &name);
    }
    let tools = tools.map_err(mcp_gateway_error)?;
    if query.consume.unwrap_or(false) {
        let consumed = client.take_notifications().len();
        return Ok(Json(json!({
            "ok": true,
            "server": name,
            "count": tools.len(),
            "tools": tools,
            "consumed_notifications": consumed,
        })));
    }
    Ok(Json(json!({
        "ok": true,
        "server": name,
        "count": tools.len(),
        "tools": tools,
    })))
}

/// 读取某个 server 的一个资源。
pub async fn read_resource(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
    Json(body): Json<ResourceReadBody>,
) -> Result<Json<Value>, ApiError> {
    let uri = body.uri.trim();
    if uri.is_empty() {
        return Err(bad_request("资源 uri 不能为空"));
    }
    let client = open_server(&state, &name).await?;
    let result = client.read_resource(uri).await;
    if result.is_err() {
        drop_cached_server(&state, &name);
    }
    let result = result.map_err(mcp_gateway_error)?;
    Ok(Json(
        json!({"ok": true, "server": name, "uri": uri, "result": result}),
    ))
}

/// 列出某个 server 的提示词。
pub async fn list_prompts(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
) -> Result<Json<Value>, ApiError> {
    let client = open_server(&state, &name).await?;
    let result = client.list_prompts().await;
    if result.is_err() {
        drop_cached_server(&state, &name);
    }
    let result = result.map_err(mcp_gateway_error)?;
    Ok(Json(json!({"ok": true, "server": name, "result": result})))
}

/// 取某个 server 的一个提示词。
pub async fn get_prompt(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
    Json(body): Json<PromptGetBody>,
) -> Result<Json<Value>, ApiError> {
    let prompt_name = body.name.trim();
    if prompt_name.is_empty() {
        return Err(bad_request("提示词 name 不能为空"));
    }
    let arguments = body.arguments.unwrap_or_else(|| json!({}));
    if !arguments.is_object() {
        return Err(bad_request("提示词 arguments 必须是 JSON 对象"));
    }
    let client = open_server(&state, &name).await?;
    let result = client.get_prompt(prompt_name, arguments).await;
    if result.is_err() {
        drop_cached_server(&state, &name);
    }
    let result = result.map_err(mcp_gateway_error)?;
    Ok(Json(json!({
        "ok": true,
        "server": name,
        "name": prompt_name,
        "result": result,
    })))
}

#[derive(Debug, Deserialize)]
pub struct ResourceReadBody {
    pub uri: String,
}

#[derive(Debug, Deserialize)]
pub struct PromptGetBody {
    pub name: String,
    #[serde(default)]
    pub arguments: Option<Value>,
}

pub(super) async fn open_server(
    state: &ApiState,
    name: &str,
) -> Result<Arc<dimworld_agent::McpClient>, ApiError> {
    let path = config_path(state)?;
    let name = name.trim();
    if let Some(client) = cached_client(&path, name) {
        return Ok(client);
    }
    // 过期 token 先刷新并写回配置；失败不阻塞连接，现有加载器还会回退
    // client credentials，最终错误由真正连接 server 的那一步给出。
    if let Err(err) = refresh_oauth_tokens_for_server(&path, name).await {
        tracing::warn!(
            server = name,
            error = err.message(),
            "MCP OAuth 刷新写回失败，继续连接"
        );
    }
    let modified = config_modified(&path);
    let client = Arc::new(
        dimworld_agent::connect_configured_server(&path, name)
            .await
            .map_err(|err| ApiError::new(StatusCode::BAD_GATEWAY, err.to_string()))?,
    );
    // 连接期间配置被改写时不缓存，避免把旧配置的进程当成新配置复用。
    if config_modified(&path) == modified {
        cache_client(&path, name, Arc::clone(&client), modified);
    }
    Ok(client)
}
