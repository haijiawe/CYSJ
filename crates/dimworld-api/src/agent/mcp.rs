//! `mcp` 段：从 `mod.rs` 切出来的独立模块。

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::{ApiError, ApiState};

/// 当前 MCP 运行时状态。只读，不触发重连；配置文件读取放到阻塞线程池。
pub async fn mcp_status(State(state): State<Arc<ApiState>>) -> Json<Value> {
    let tool_count = state.mcp_tools.read().map(|tools| tools.len()).unwrap_or(0);
    let status = state
        .mcp_status
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let config_path = state
        .mcp_config_path
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let (mut servers, config_error) = match config_path {
        Some(ref path) => {
            let path_for_task = path.clone();
            match tokio::task::spawn_blocking(move || {
                crate::mcp_admin::server_summaries(&path_for_task)
            })
            .await
            {
                Ok(Ok(servers)) => (servers, None),
                Ok(Err(error)) => (Vec::new(), Some(error)),
                Err(error) => (Vec::new(), Some(format!("读取 MCP 配置任务失败: {error}"))),
            }
        }
        None => (Vec::new(), None),
    };
    enrich_server_status(&mut servers, &status);
    Json(json!({
        "configured": config_path.is_some(),
        "path": config_path.as_ref().map(|path| path.display().to_string()),
        "tools": tool_count,
        "host_tools": state.agent_tools.len(),
        "servers": servers,
        "config_error": config_error,
        "connected": status.connected,
        "failures": status.failures,
        "last_loaded_ms": status.last_loaded_ms,
    }))
}

pub(super) fn enrich_server_status(servers: &mut [Value], status: &crate::McpRuntimeStatus) {
    for server in servers {
        let Some(object) = server.as_object_mut() else {
            continue;
        };
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let connected = status.connected.iter().find(|entry| {
            let entry_name = entry
                .split_once(" (")
                .map(|(name, _)| name)
                .unwrap_or(entry);
            entry_name == name
        });
        let last_error = status.failures.iter().find_map(|entry| {
            let (entry_name, error) = entry.split_once(": ").unwrap_or((entry.as_str(), ""));
            (entry_name == name).then(|| error.to_string())
        });
        let tool_count = connected
            .and_then(|entry| entry.split_once(" (").map(|(_, tail)| tail))
            .and_then(|tail| tail.split_once(" 个工具").map(|(count, _)| count))
            .and_then(|count| count.parse::<u64>().ok())
            .unwrap_or(0);
        object.insert("connected".into(), Value::Bool(connected.is_some()));
        object.insert("tool_count".into(), json!(tool_count));
        object.insert(
            "last_error".into(),
            last_error.map(Value::String).unwrap_or(Value::Null),
        );
    }
}

/// 按启动时的 `--mcp-config` 重新加载并整体替换 MCP 工具。
///
/// 只接受服务启动时配置的路径，不接受请求方传路径。只有所有 server 都连接成功
/// 才整体替换；任一失败则保留旧工具，避免一次网络抖动把所有 MCP 能力清空。
pub async fn mcp_reload(State(state): State<Arc<ApiState>>) -> Result<Json<Value>, ApiError> {
    Ok(Json(reload_mcp_runtime(&state).await?))
}

/// 重新读取当前 MCP 配置并整体替换运行时工具；HTTP handler 与后台
/// OAuth 续期任务共用这一段。
pub(crate) async fn reload_mcp_runtime(state: &Arc<ApiState>) -> Result<Value, ApiError> {
    let path = state
        .mcp_config_path
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let Some(path) = path else {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "启动时未配置 --mcp-config，无法重载 MCP",
        ));
    };
    if let Err(err) = crate::mcp_admin::refresh_all_oauth_tokens(&path).await {
        tracing::warn!(path = %path.display(), error = err.message(), "MCP OAuth 刷新写回失败，继续重载");
    }
    // 重载意味着重新建立 MCP 连接，resources/prompts 的旧按需连接也一并丢掉。
    crate::mcp_admin::clear_mcp_client_cache();
    let report = dimworld_agent::load_mcp_config(&path)
        .await
        .map_err(|err| ApiError::new(StatusCode::BAD_REQUEST, err.to_string()))?;
    let connected = report.connected.clone();
    let failures = report.failures.clone();
    let loaded_tools = report.tools.len();
    let applied = failures.is_empty();
    let current_tools = if applied {
        let mut tools = state
            .mcp_tools
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *tools = report.tools;
        loaded_tools
    } else {
        state.mcp_tools.read().map(|tools| tools.len()).unwrap_or(0)
    };
    if applied {
        let mut status = state
            .mcp_status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *status = crate::McpRuntimeStatus::new(
            connected.clone(),
            Vec::new(),
            Some(dimworld_store::current_time_ms()),
        );
    }
    Ok(json!({
        "ok": applied,
        "applied": applied,
        "path": path.display().to_string(),
        "tools": current_tools,
        "loaded_tools": loaded_tools,
        "connected": connected,
        "failures": failures,
    }))
}
