//! MCP server 运行时增删。
//!
//! 这里不直接改工具注册表，而是先改配置文件、在临时文件上完成一次真实连接，
//! 连接成功后才原子替换配置和工具。这样新增一个坏 server 不会破坏当前进程里
//! 已经可用的 MCP 工具。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Json;
use axum::extract::{Path as RoutePath, State};
use axum::http::StatusCode;
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::{ApiError, ApiState, McpRuntimeStatus};

static CONFIG_LOCK: Mutex<()> = Mutex::const_new(());
static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// 新增或更新一个 MCP server。请求体就是 server 配置本身，必须带非空 `name`。
pub async fn upsert_server(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let _guard = CONFIG_LOCK.lock().await;
    let path = config_path(&state)?;
    let mut root = read_config(&path)?;
    let (name, server) = normalize_server(body)?;
    upsert_server_value(&mut root, &name, server)?;
    let (tools, connected) = preview_commit_and_apply(&state, &path, &root).await?;
    Ok(Json(json!({
        "ok": true,
        "applied": true,
        "path": path.display().to_string(),
        "server": name,
        "tools": tools,
        "connected": connected,
        "failures": [],
    })))
}

/// 删除一个 MCP server。按名称同时清理 `servers` 数组和 `mcpServers` 对象。
pub async fn delete_server(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
) -> Result<Json<Value>, ApiError> {
    let _guard = CONFIG_LOCK.lock().await;
    let path = config_path(&state)?;
    let mut root = read_config(&path)?;
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err(bad_request("MCP server 名称不能为空"));
    }
    if !remove_server_value(&mut root, &name)? {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("MCP server 不存在: {name}"),
        ));
    }
    let (tools, connected) = preview_commit_and_apply(&state, &path, &root).await?;
    Ok(Json(json!({
        "ok": true,
        "applied": true,
        "path": path.display().to_string(),
        "server": name,
        "tools": tools,
        "connected": connected,
        "failures": [],
    })))
}

fn config_path(state: &ApiState) -> Result<PathBuf, ApiError> {
    state.mcp_config_path.clone().ok_or_else(|| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "启动时未配置 --mcp-config，无法增删 MCP server",
        )
    })
}

fn read_config(path: &Path) -> Result<Value, ApiError> {
    let text = std::fs::read_to_string(path).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取 MCP 配置失败: {err}"),
        )
    })?;
    let root: Value = serde_json::from_str(&text)
        .map_err(|err| bad_request(format!("MCP 配置 JSON 无效: {err}")))?;
    if !root.is_object() {
        return Err(bad_request("MCP 配置根节点必须是 JSON 对象"));
    }
    Ok(root)
}

/// 校验并规范化请求体，返回 server 名称和完整配置。写入配置时会用同一个
/// 名称覆盖 body 里的 `name`，避免配置与请求不一致。
fn normalize_server(body: Value) -> Result<(String, Value), ApiError> {
    let mut server = body;
    let object = server
        .as_object_mut()
        .ok_or_else(|| bad_request("MCP server 配置必须是 JSON 对象"))?;
    let name = object
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| bad_request("MCP server 配置缺少非空 name"))?
        .to_string();
    object.insert("name".into(), Value::String(name.clone()));
    if let Some(enabled) = object.get("enabled")
        && !enabled.is_boolean()
    {
        return Err(bad_request("MCP server 的 enabled 必须是布尔值"));
    }
    if let Some(args) = object.get("args")
        && !args.is_array()
    {
        return Err(bad_request("MCP server 的 args 必须是数组"));
    }
    if let Some(capabilities) = object.get("capabilities")
        && !capabilities.is_array()
    {
        return Err(bad_request("MCP server 的 capabilities 必须是数组"));
    }
    Ok((name, server))
}

fn upsert_server_value(root: &mut Value, name: &str, server: Value) -> Result<(), ApiError> {
    let object = root
        .as_object_mut()
        .ok_or_else(|| bad_request("MCP 配置根节点必须是 JSON 对象"))?;
    if let Some(servers) = object.get("servers")
        && !servers.is_array()
    {
        return Err(bad_request("MCP 配置的 servers 必须是数组"));
    }
    if let Some(servers) = object.get("mcpServers")
        && !servers.is_object()
    {
        return Err(bad_request("MCP 配置的 mcpServers 必须是对象"));
    }

    let in_servers = object
        .get("servers")
        .and_then(Value::as_array)
        .map(|servers| {
            servers
                .iter()
                .filter(|server| server.get("name").and_then(Value::as_str) == Some(name))
                .count()
        })
        .unwrap_or(0);
    let in_mcp_servers = object
        .get("mcpServers")
        .and_then(Value::as_object)
        .map(|servers| {
            servers
                .iter()
                .filter(|(key, server)| {
                    key.as_str() == name
                        || server.get("name").and_then(Value::as_str).map(str::trim) == Some(name)
                })
                .count()
        })
        .unwrap_or(0);
    if in_servers + in_mcp_servers > 1 {
        return Err(bad_request(format!(
            "MCP server 名称在 servers 和 mcpServers 中重复: {name}"
        )));
    }

    if in_servers == 1 {
        let Some(Value::Array(servers)) = object.get_mut("servers") else {
            unreachable!("servers 已确认是数组");
        };
        let slot = servers
            .iter_mut()
            .find(|server| server.get("name").and_then(Value::as_str) == Some(name))
            .expect("servers 已确认包含同名 server");
        *slot = server;
        return Ok(());
    }
    if in_mcp_servers == 1 {
        let Some(Value::Object(servers)) = object.get_mut("mcpServers") else {
            unreachable!("mcpServers 已确认是对象");
        };
        let slot = servers
            .iter_mut()
            .find(|(key, server)| {
                key.as_str() == name
                    || server.get("name").and_then(Value::as_str).map(str::trim) == Some(name)
            })
            .map(|(_, server)| server)
            .expect("mcpServers 已确认包含同名 server");
        *slot = server;
        return Ok(());
    }

    if let Some(Value::Array(servers)) = object.get_mut("servers") {
        servers.push(server);
        return Ok(());
    }
    if let Some(Value::Object(servers)) = object.get_mut("mcpServers") {
        servers.insert(name.to_string(), server);
        return Ok(());
    }
    object.insert("servers".into(), Value::Array(vec![server]));
    Ok(())
}

fn remove_server_value(root: &mut Value, name: &str) -> Result<bool, ApiError> {
    let object = root
        .as_object_mut()
        .ok_or_else(|| bad_request("MCP 配置根节点必须是 JSON 对象"))?;
    let mut removed = false;
    if let Some(servers) = object.get_mut("servers") {
        let servers = servers
            .as_array_mut()
            .ok_or_else(|| bad_request("MCP 配置的 servers 必须是数组"))?;
        let before = servers.len();
        servers.retain(|server| server.get("name").and_then(Value::as_str) != Some(name));
        removed |= servers.len() != before;
    }
    if let Some(servers) = object.get_mut("mcpServers") {
        let servers = servers
            .as_object_mut()
            .ok_or_else(|| bad_request("MCP 配置的 mcpServers 必须是对象"))?;
        let before = servers.len();
        servers.retain(|_, server| {
            server.get("name").and_then(Value::as_str).map(str::trim) != Some(name)
        });
        removed |= servers.len() != before;
        removed |= servers.remove(name).is_some();
    }
    Ok(removed)
}

/// 给状态接口用的安全摘要：只暴露名称、传输方式、权限和前缀，不返回
/// command/url/headers/env/oauth 等可能含凭据的字段。
pub(crate) fn server_summaries(path: &Path) -> Result<Vec<Value>, String> {
    let root = read_config(path).map_err(|err| err.message().to_string())?;
    let object = root.as_object().ok_or("MCP 配置根节点必须是 JSON 对象")?;
    let mut summaries = Vec::new();
    if let Some(servers) = object.get("servers") {
        let servers = servers.as_array().ok_or("MCP 配置的 servers 必须是数组")?;
        for server in servers {
            summaries.push(server_summary(server, None));
        }
    }
    if let Some(servers) = object.get("mcpServers") {
        let servers = servers
            .as_object()
            .ok_or("MCP 配置的 mcpServers 必须是对象")?;
        for (name, server) in servers {
            summaries.push(server_summary(server, Some(name)));
        }
    }
    Ok(summaries)
}

fn server_summary(server: &Value, fallback_name: Option<&str>) -> Value {
    let object = server.as_object();
    let name = object
        .and_then(|object| object.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .or(fallback_name)
        .unwrap_or("");
    let transport = object
        .and_then(|object| object.get("transport").or_else(|| object.get("type")))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|transport| !transport.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let has_url = object
                .and_then(|object| object.get("url"))
                .and_then(Value::as_str)
                .is_some_and(|url| !url.trim().is_empty());
            if has_url {
                "http".into()
            } else {
                "stdio".into()
            }
        });
    json!({
        "name": name,
        "enabled": object
            .and_then(|object| object.get("enabled"))
            .and_then(Value::as_bool)
            .unwrap_or(true),
        "transport": transport,
        "permission": object
            .and_then(|object| object.get("permission"))
            .and_then(Value::as_str)
            .unwrap_or("read"),
        "tool_prefix": object
            .and_then(|object| object.get("tool_prefix"))
            .and_then(Value::as_str)
            .unwrap_or(""),
    })
}

async fn preview_commit_and_apply(
    state: &Arc<ApiState>,
    path: &Path,
    root: &Value,
) -> Result<(usize, Vec<String>), ApiError> {
    let bytes = serde_json::to_vec_pretty(root).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("序列化 MCP 配置失败: {err}"),
        )
    })?;
    let temp = temp_path(path);
    if let Err(err) = std::fs::write(&temp, &bytes) {
        return Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入 MCP 临时配置失败: {err}"),
        ));
    }
    let report = match dimworld_agent::load_mcp_config(&temp).await {
        Ok(report) => report,
        Err(err) => {
            let _ = std::fs::remove_file(&temp);
            return Err(bad_request(format!("MCP 配置校验失败: {err}")));
        }
    };
    if !report.failures.is_empty() {
        let _ = std::fs::remove_file(&temp);
        return Err(bad_request(format!(
            "MCP server 连接失败: {}",
            report.failures.join("；")
        )));
    }
    if let Err(err) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("替换 MCP 配置失败: {err}"),
        ));
    }

    let tools = report.tools.len();
    let connected = report.connected;
    {
        let mut current = state
            .mcp_tools
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *current = report.tools;
    }
    {
        let mut status = state
            .mcp_status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *status = McpRuntimeStatus::new(
            connected.clone(),
            Vec::new(),
            Some(dimworld_store::current_time_ms()),
        );
    }
    Ok((tools, connected))
}

fn temp_path(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("mcp.json");
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".{name}.{}.{}.tmp", std::process::id(), seq))
}

fn bad_request(message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsert_updates_existing_server_and_appends_new_one() {
        let mut root = json!({
            "servers": [
                {"name": "old", "command": "old.exe"},
                {"name": "keep", "command": "keep.exe"}
            ]
        });
        upsert_server_value(
            &mut root,
            "old",
            json!({"name": "old", "command": "new.exe"}),
        )
        .unwrap();
        upsert_server_value(
            &mut root,
            "new",
            json!({"name": "new", "command": "new.exe"}),
        )
        .unwrap();
        let servers = root["servers"].as_array().unwrap();
        assert_eq!(servers.len(), 3);
        assert_eq!(servers[0]["command"], "new.exe");
        assert_eq!(servers[2], json!({"name": "new", "command": "new.exe"}));
    }

    #[test]
    fn upsert_and_remove_work_with_mcp_servers_object() {
        let mut root = json!({
            "mcpServers": {"old": {"command": "old.exe"}}
        });
        upsert_server_value(
            &mut root,
            "old",
            json!({"name": "old", "command": "new.exe"}),
        )
        .unwrap();
        upsert_server_value(
            &mut root,
            "new",
            json!({"name": "new", "command": "new.exe"}),
        )
        .unwrap();
        assert_eq!(root["mcpServers"]["old"]["command"], "new.exe");
        assert!(root["mcpServers"].get("new").is_some());
        assert!(remove_server_value(&mut root, "new").unwrap());
        assert!(!remove_server_value(&mut root, "new").unwrap());
        assert!(root["mcpServers"].get("new").is_none());
    }

    #[test]
    fn duplicate_name_across_shapes_is_rejected() {
        let mut root = json!({
            "servers": [{"name": "same"}],
            "mcpServers": {"same": {}}
        });
        assert!(upsert_server_value(&mut root, "same", json!({"name": "same"})).is_err());
    }

    #[test]
    fn mcp_servers_key_and_explicit_name_are_both_matched() {
        let mut root = json!({"mcpServers": {"key-name": {"name": "explicit"}}});
        upsert_server_value(
            &mut root,
            "explicit",
            json!({"name": "explicit", "command": "new.exe"}),
        )
        .unwrap();
        assert_eq!(root["mcpServers"]["key-name"]["command"], "new.exe");
        assert!(remove_server_value(&mut root, "explicit").unwrap());
        assert!(root["mcpServers"].as_object().unwrap().is_empty());
    }

    #[test]
    fn normalize_requires_name_and_boolean_enabled() {
        assert_eq!(normalize_server(json!({"name": "ok"})).unwrap().0, "ok");
        assert!(normalize_server(json!({"command": "x"})).is_err());
        assert!(normalize_server(json!({"name": "x", "enabled": "yes"})).is_err());
    }
}
