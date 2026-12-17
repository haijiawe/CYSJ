//! MCP 配置原子写入、路径持久化、校验/规范化与 OAuth token 刷新。

use super::ops::*;
use super::*;

pub(super) fn write_config_atomic(path: &Path, root: &Value) -> Result<Option<String>, ApiError> {
    validate_config_root(root)?;
    let backup = backup_config(path)?;
    let bytes = serde_json::to_vec_pretty(root).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("序列化 MCP 配置失败: {err}"),
        )
    })?;
    let temp = temp_path(path);
    fs::write(&temp, bytes).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入 MCP 临时配置失败: {err}"),
        )
    })?;
    if let Err(err) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("替换 MCP 配置失败: {err}"),
        ));
    }
    clear_mcp_client_cache();
    Ok(backup)
}

#[derive(Debug, Deserialize)]
pub struct SetConfigBody {
    pub path: Option<String>,
    pub create: Option<bool>,
}

pub(super) fn config_path(state: &ApiState) -> Result<PathBuf, ApiError> {
    state
        .mcp_config_path
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::BAD_REQUEST,
                "启动时未配置 --mcp-config，无法增删 MCP server",
            )
        })
}

const MCP_POINTER_FILE: &str = "mcp-config-path.json";

pub(super) fn pointer_path(data_dir: &Path) -> PathBuf {
    data_dir.join(MCP_POINTER_FILE)
}

/// 读取数据目录里记住的 MCP 配置路径。文件不存在、格式坏、路径失效时返回
/// `None`，让启动流程回到“未配置”，而不是因为一个旧指针起不来。
pub fn load_persisted_mcp_config(data_dir: &Path) -> Option<PathBuf> {
    let file = pointer_path(data_dir);
    let text = fs::read_to_string(&file).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let raw = value.get("path")?.as_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    let path = PathBuf::from(raw);
    if !path.is_absolute() {
        tracing::warn!(path = %raw, "忽略非绝对路径的 MCP 配置指针");
        return None;
    }
    if !path.is_file() {
        tracing::warn!(path = %raw, "记住的 MCP 配置文件已不存在，按未配置启动");
        return None;
    }
    Some(path)
}

/// 把当前 MCP 配置路径写进数据目录；`None` 表示清除记住的路径。
pub fn save_persisted_mcp_config(data_dir: &Path, path: Option<&Path>) -> std::io::Result<()> {
    let file = pointer_path(data_dir);
    match path {
        Some(path) => {
            if !path.is_absolute() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "MCP 配置路径必须是绝对路径",
                ));
            }
            fs::create_dir_all(data_dir)?;
            let body = serde_json::to_vec_pretty(&json!({"path": path.display().to_string()}))
                .map_err(std::io::Error::other)?;
            let temp = temp_path(&file);
            fs::write(&temp, body)?;
            if let Err(err) = fs::rename(&temp, &file) {
                let _ = fs::remove_file(&temp);
                return Err(err);
            }
        }
        None => match fs::remove_file(&file) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        },
    }
    Ok(())
}

pub(super) fn read_config(path: &Path) -> Result<Value, ApiError> {
    let text = fs::read_to_string(path).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取 MCP 配置失败: {err}"),
        )
    })?;
    let root: Value = serde_json::from_str(&text)
        .map_err(|err| bad_request(format!("MCP 配置 JSON 无效: {err}")))?;
    validate_config_root(&root)?;
    Ok(root)
}

pub(super) fn validate_config_root(root: &Value) -> Result<(), ApiError> {
    let object = root
        .as_object()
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
    Ok(())
}

/// 导入根配置。接受 `servers` 数组、`mcpServers` 对象，以及旧版导出接口
/// 包了一层 `{config: ...}` 的形态；其余对象一律拒绝，避免把空对象或
/// 任意 JSON 误写成“没有 server 的合法配置”而清空现有配置。
pub(super) fn normalize_import_root(root: Value) -> Result<Value, ApiError> {
    let has_shape = |value: &Value| {
        value.as_object().is_some_and(|object| {
            object.contains_key("servers") || object.contains_key("mcpServers")
        })
    };
    let root = if has_shape(&root) {
        root
    } else if let Some(inner) = root.get("config").filter(|value| has_shape(value)) {
        inner.clone()
    } else {
        return Err(bad_request(
            "MCP 配置必须包含 servers 数组或 mcpServers 对象",
        ));
    };
    validate_config_root(&root)?;
    Ok(root)
}

/// 校验并规范化请求体，返回 server 名称和完整配置。写入配置时会用同一个
/// 名称覆盖 body 里的 `name`，避免配置与请求不一致。
pub(super) fn normalize_server(body: Value) -> Result<(String, Value), ApiError> {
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

pub(super) fn upsert_server_value(
    root: &mut Value,
    name: &str,
    server: Value,
) -> Result<(), ApiError> {
    validate_config_root(root)?;
    let object = root
        .as_object_mut()
        .ok_or_else(|| bad_request("MCP 配置根节点必须是 JSON 对象"))?;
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

pub(super) fn find_server_value(
    root: &Value,
    name: &str,
) -> Result<Option<(String, Value)>, ApiError> {
    let object = root
        .as_object()
        .ok_or_else(|| bad_request("MCP 配置根节点必须是 JSON 对象"))?;
    if let Some(servers) = object.get("servers") {
        let servers = servers
            .as_array()
            .ok_or_else(|| bad_request("MCP 配置的 servers 必须是数组"))?;
        for (index, server) in servers.iter().enumerate() {
            let effective = server_name(server, Some(index + 1));
            if effective == name {
                return Ok(Some((effective, server.clone())));
            }
        }
    }
    if let Some(servers) = object.get("mcpServers") {
        let servers = servers
            .as_object()
            .ok_or_else(|| bad_request("MCP 配置的 mcpServers 必须是对象"))?;
        for (key, server) in servers {
            let explicit = server
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty());
            let effective = explicit.unwrap_or(key);
            if effective == name {
                return Ok(Some((effective.to_string(), server.clone())));
            }
        }
    }
    Ok(None)
}

pub(super) fn oauth_config_from_value(value: &Value) -> Option<dimworld_agent::McpOAuthConfig> {
    let object = value.as_object()?;
    let text = |key: &str| {
        object
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    Some(dimworld_agent::McpOAuthConfig {
        token_url: text("token_url"),
        client_id: text("client_id"),
        client_secret: text("client_secret"),
        scope: text("scope"),
        authorization_url: text("authorization_url"),
        redirect_uri: text("redirect_uri"),
        access_token: text("access_token"),
        refresh_token: text("refresh_token"),
        expires_at_ms: object.get("expires_at_ms").and_then(Value::as_u64),
    })
}

pub(super) fn apply_oauth_tokens(value: &mut Value, tokens: &dimworld_agent::McpOAuthTokens) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    object.insert("access_token".into(), json!(tokens.access_token));
    if let Some(refresh_token) = &tokens.refresh_token {
        object.insert("refresh_token".into(), json!(refresh_token));
    }
    if let Some(expires_at_ms) = tokens.expires_at_ms {
        object.insert("expires_at_ms".into(), json!(expires_at_ms));
    }
}

pub(super) fn oauth_candidates(
    root: &Value,
    only: Option<&str>,
) -> Result<Vec<(String, dimworld_agent::McpOAuthConfig)>, ApiError> {
    let object = root
        .as_object()
        .ok_or_else(|| bad_request("MCP 配置根节点必须是 JSON 对象"))?;
    let mut candidates = Vec::new();
    let mut push = |name: String, server: &Value| {
        if only.is_some_and(|wanted| wanted != name) {
            return;
        }
        if !server
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true)
        {
            return;
        }
        let Some(oauth) = server.get("oauth") else {
            return;
        };
        let Some(config) = oauth_config_from_value(oauth) else {
            return;
        };
        if config.refresh_token.trim().is_empty()
            || dimworld_agent::mcp_oauth_token_is_fresh(&config)
        {
            return;
        }
        candidates.push((name, config));
    };
    if let Some(servers) = object.get("servers") {
        let servers = servers
            .as_array()
            .ok_or_else(|| bad_request("MCP 配置的 servers 必须是数组"))?;
        for (index, server) in servers.iter().enumerate() {
            push(server_name(server, Some(index + 1)), server);
        }
    }
    if let Some(servers) = object.get("mcpServers") {
        let servers = servers
            .as_object()
            .ok_or_else(|| bad_request("MCP 配置的 mcpServers 必须是对象"))?;
        for (key, server) in servers {
            let explicit = server
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty());
            push(explicit.unwrap_or(key).to_string(), server);
        }
    }
    Ok(candidates)
}

pub(super) async fn refresh_config_oauth_tokens_inner(
    path: &Path,
    only: Option<&str>,
) -> Result<usize, ApiError> {
    let root = read_config(path)?;
    let candidates = oauth_candidates(&root, only)?;
    if candidates.is_empty() {
        return Ok(0);
    }
    let mut updates = Vec::new();
    for (name, config) in candidates {
        match dimworld_agent::refresh_mcp_oauth_token(&config).await {
            Ok(tokens) => updates.push((name, tokens)),
            Err(err) => {
                if only.is_some() {
                    return Err(ApiError::new(
                        StatusCode::BAD_GATEWAY,
                        format!("MCP OAuth 刷新 token 失败: {err}"),
                    ));
                }
                tracing::warn!(server = %name, error = %err, "MCP OAuth 刷新 token 失败，继续用旧 token");
            }
        }
    }
    if updates.is_empty() {
        return Ok(0);
    }
    let mut root = read_config(path)?;
    let mut refreshed = 0;
    for (name, tokens) in updates {
        let Some((effective, mut server)) = find_server_value(&root, &name)? else {
            continue;
        };
        let Some(oauth) = server.get_mut("oauth") else {
            continue;
        };
        apply_oauth_tokens(oauth, &tokens);
        upsert_server_value(&mut root, &effective, server)?;
        refreshed += 1;
    }
    if refreshed > 0 {
        write_config_atomic(path, &root)?;
        clear_mcp_client_cache();
    }
    Ok(refreshed)
}

/// 刷新一份配置里所有已过期、且带 refresh token 的 server，并把轮换后的
/// access/refresh/expires 写回配置。返回实际写回的 server 数。
pub(crate) async fn refresh_all_oauth_tokens(path: &Path) -> Result<usize, ApiError> {
    let _guard = super::CONFIG_LOCK.lock().await;
    let _file_lock = acquire_config_write_lock(path).await?;
    refresh_config_oauth_tokens_inner(path, None).await
}

/// 刷新一个 server 的 OAuth token 并写回；缓存未命中、准备重连时调用。
pub(super) async fn refresh_oauth_tokens_for_server(
    path: &Path,
    name: &str,
) -> Result<usize, ApiError> {
    let _guard = super::CONFIG_LOCK.lock().await;
    let _file_lock = acquire_config_write_lock(path).await?;
    refresh_config_oauth_tokens_inner(path, Some(name)).await
}
