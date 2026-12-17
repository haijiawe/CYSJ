//! server 摘要、连接测试、原子提交、配置锁与备份。

use super::config::*;
use super::*;

pub(super) fn remove_server_value(root: &mut Value, name: &str) -> Result<bool, ApiError> {
    let object = root
        .as_object_mut()
        .ok_or_else(|| bad_request("MCP 配置根节点必须是 JSON 对象"))?;
    let mut removed = false;
    if let Some(servers) = object.get_mut("servers") {
        let servers = servers
            .as_array_mut()
            .ok_or_else(|| bad_request("MCP 配置的 servers 必须是数组"))?;
        let mut kept = Vec::with_capacity(servers.len());
        for (index, server) in std::mem::take(servers).into_iter().enumerate() {
            if server_name(&server, Some(index + 1)) == name {
                removed = true;
            } else {
                kept.push(server);
            }
        }
        *servers = kept;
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

/// 给状态接口用的安全摘要：只暴露名称、传输方式、权限、前缀和 OAuth 是否存在，
/// 不返回 command/url/headers/env/oauth/token 等可能含凭据的字段。
pub(crate) fn server_summaries(path: &Path) -> Result<Vec<Value>, String> {
    let root = read_config(path).map_err(|err| err.message().to_string())?;
    let object = root.as_object().ok_or("MCP 配置根节点必须是 JSON 对象")?;
    let mut summaries = Vec::new();
    if let Some(servers) = object.get("servers") {
        let servers = servers.as_array().ok_or("MCP 配置的 servers 必须是数组")?;
        for (index, server) in servers.iter().enumerate() {
            summaries.push(server_summary(server, Some(index + 1)));
        }
    }
    if let Some(servers) = object.get("mcpServers") {
        let servers = servers
            .as_object()
            .ok_or("MCP 配置的 mcpServers 必须是对象")?;
        for (name, server) in servers {
            summaries.push(server_summary_with_key(server, name));
        }
    }
    Ok(summaries)
}

pub(super) fn server_summary(server: &Value, index: Option<usize>) -> Value {
    server_summary_inner(server, index.map(|index| format!("server-{index}")), None)
}

pub(super) fn server_summary_with_key(server: &Value, key: &str) -> Value {
    server_summary_inner(server, None, Some(key))
}

pub(super) fn server_summary_inner(
    server: &Value,
    fallback_name: Option<String>,
    fallback_key: Option<&str>,
) -> Value {
    let object = server.as_object();
    let name = object
        .and_then(|object| object.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .or(fallback_name)
        .or_else(|| fallback_key.map(str::to_string))
        .unwrap_or_default();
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
    let oauth = object.and_then(|object| object.get("oauth"));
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
        "oauth": oauth.is_some_and(Value::is_object),
        "oauth_authorized": oauth
            .and_then(|oauth| oauth.get("access_token"))
            .and_then(Value::as_str)
            .is_some_and(|token| !token.trim().is_empty()),
    })
}

pub(super) fn server_name(server: &Value, index: Option<usize>) -> String {
    server
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .or_else(|| index.map(|index| format!("server-{index}")))
        .unwrap_or_default()
}

pub(super) async fn preview_commit_and_apply(
    state: &Arc<ApiState>,
    path: &Path,
    root: &Value,
) -> Result<(usize, Vec<String>, Option<String>), ApiError> {
    validate_config_root(root)?;
    let backup = backup_config(path)?;
    let bytes = serde_json::to_vec_pretty(root).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("序列化 MCP 配置失败: {err}"),
        )
    })?;
    let temp = temp_path(path);
    if let Err(err) = fs::write(&temp, &bytes) {
        return Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入 MCP 临时配置失败: {err}"),
        ));
    }
    let report = match dimworld_agent::load_mcp_config(&temp).await {
        Ok(report) => report,
        Err(err) => {
            let _ = fs::remove_file(&temp);
            return Err(bad_request(format!("MCP 配置校验失败: {err}")));
        }
    };
    if !report.failures.is_empty() {
        let _ = fs::remove_file(&temp);
        return Err(bad_request(format!(
            "MCP server 连接失败: {}",
            report.failures.join("；")
        )));
    }
    if let Err(err) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("替换 MCP 配置失败: {err}"),
        ));
    }

    clear_mcp_client_cache();
    let tools = report.tools.len();
    let connected = report.connected;
    *state
        .mcp_tools
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = report.tools;
    *state
        .mcp_status
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = McpRuntimeStatus::new(
        connected.clone(),
        Vec::new(),
        Some(dimworld_store::current_time_ms()),
    );
    Ok((tools, connected, backup))
}

pub(super) async fn test_server_value(
    name: &str,
    server: Value,
) -> Result<(usize, Vec<String>, Vec<String>), ApiError> {
    let root = json!({"servers": [server]});
    let bytes = serde_json::to_vec_pretty(&root).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("序列化测试 MCP 配置失败: {err}"),
        )
    })?;
    let dir = std::env::temp_dir().join(format!("dimworld-mcp-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("创建测试 MCP 配置目录失败: {err}"),
        )
    })?;
    let path = dir.join("mcp.json");
    if let Err(err) = fs::write(&path, bytes) {
        let _ = fs::remove_dir_all(&dir);
        return Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入测试 MCP 配置失败: {err}"),
        ));
    }
    let report = dimworld_agent::load_mcp_config(&path).await;
    let _ = fs::remove_dir_all(&dir);
    let report = report.map_err(|err| bad_request(format!("MCP server {name} 测试失败: {err}")))?;
    Ok((report.tools.len(), report.connected, report.failures))
}

pub(super) fn temp_path(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("mcp.json");
    let seq = super::TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".{name}.{}.{}.tmp", std::process::id(), seq))
}

pub(super) fn lock_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("mcp.json")
        .to_string();
    name.push_str(".lock");
    path.parent().unwrap_or_else(|| Path::new(".")).join(name)
}

pub(super) async fn acquire_config_write_lock(
    path: &Path,
) -> Result<super::ConfigWriteLock, ApiError> {
    let lock = lock_path(path);
    tokio::task::spawn_blocking(move || {
        if let Some(parent) = lock.parent() {
            fs::create_dir_all(parent).map_err(|err| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("创建 MCP 锁目录失败: {err}"),
                )
            })?;
        }
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock)
            .map_err(|err| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("打开 MCP 锁文件失败: {err}"),
                )
            })?;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(super::ConfigWriteLock { _file: file }),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(TryLockError::WouldBlock) => {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "MCP 配置正被另一个进程修改，请稍后重试",
                    ));
                }
                Err(TryLockError::Error(err)) => {
                    return Err(ApiError::new(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("锁定 MCP 配置失败: {err}"),
                    ));
                }
            }
        }
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("MCP 配置锁任务失败: {err}"),
        )
    })?
}

pub(super) fn backup_dir(path: &Path) -> PathBuf {
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("mcp");
    path.parent()
        .unwrap_or_else(|| Path::new("."))
        .join("mcp-backups")
        .join(stem)
}

pub(super) fn backup_path(path: &Path, name: &str) -> Result<PathBuf, ApiError> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name == "." || name == ".." {
        return Err(bad_request("MCP 备份名称不合法"));
    }
    Ok(backup_dir(path).join(name))
}

pub(super) fn backup_config(path: &Path) -> Result<Option<String>, ApiError> {
    if !path.is_file() {
        return Ok(None);
    }
    let dir = backup_dir(path);
    fs::create_dir_all(&dir).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("创建 MCP 备份目录失败: {err}"),
        )
    })?;
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("mcp");
    let seq = super::TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = format!(
        "{}-{:013}-{seq:03}.json",
        stem,
        dimworld_store::current_time_ms()
    );
    let target = dir.join(&name);
    fs::copy(path, &target).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("备份 MCP 配置失败: {err}"),
        )
    })?;
    prune_backups(&dir);
    Ok(Some(name))
}

pub(super) fn prune_backups(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            (path.extension().and_then(|ext| ext.to_str()) == Some("json"))
                .then(|| entry.file_name().to_string_lossy().into_owned())
        })
        .collect();
    names.sort();
    while names.len() > 20 {
        let oldest = names.remove(0);
        let _ = fs::remove_file(dir.join(oldest));
    }
}

pub(super) fn backup_list(path: &Path) -> Result<Vec<Value>, ApiError> {
    let dir = backup_dir(path);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut backups = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取 MCP 备份目录失败: {err}"),
        )
    })? {
        let entry = entry.map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("读取 MCP 备份失败: {err}"),
            )
        })?;
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let modified_ms = entry
            .metadata()
            .ok()
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis() as u64);
        backups.push(json!({
            "name": entry.file_name().to_string_lossy(),
            "bytes": entry.metadata().map(|metadata| metadata.len()).unwrap_or(0),
            "modified_ms": modified_ms,
        }));
    }
    backups.sort_by(|a, b| {
        b["name"]
            .as_str()
            .unwrap_or("")
            .cmp(a["name"].as_str().unwrap_or(""))
    });
    Ok(backups)
}

pub(super) fn bad_request(message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, message)
}
