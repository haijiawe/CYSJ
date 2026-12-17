//! MCP server 配置增删改查、导入导出、备份与探测 HTTP 处理。

use super::config::*;
use super::ops::*;
use super::*;

/// 新增或更新一个 MCP server。请求体就是 server 配置本身，必须带非空 `name`。
pub async fn upsert_server(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let _guard = super::CONFIG_LOCK.lock().await;
    let path = config_path(&state)?;
    let _file_lock = acquire_config_write_lock(&path).await?;
    let mut root = read_config(&path)?;
    let (name, server) = normalize_server(body)?;
    upsert_server_value(&mut root, &name, server)?;
    let (tools, connected, backup) = preview_commit_and_apply(&state, &path, &root).await?;
    Ok(Json(json!({
        "ok": true,
        "applied": true,
        "path": path.display().to_string(),
        "server": name,
        "tools": tools,
        "connected": connected,
        "failures": [],
        "backup": backup,
    })))
}

/// 删除一个 MCP server。按名称同时清理 `servers` 数组和 `mcpServers` 对象；
/// 数组里没有显式 `name` 的条目可用加载器生成的 `server-N` 删除。
pub async fn delete_server(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
) -> Result<Json<Value>, ApiError> {
    let _guard = super::CONFIG_LOCK.lock().await;
    let path = config_path(&state)?;
    let _file_lock = acquire_config_write_lock(&path).await?;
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
    let (tools, connected, backup) = preview_commit_and_apply(&state, &path, &root).await?;
    Ok(Json(json!({
        "ok": true,
        "applied": true,
        "path": path.display().to_string(),
        "server": name,
        "tools": tools,
        "connected": connected,
        "failures": [],
        "backup": backup,
    })))
}

/// 读取一个 server 的完整配置。只给已经通过 API 鉴权的本机管理页使用。
pub async fn get_server(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
) -> Result<Json<Value>, ApiError> {
    let path = config_path(&state)?;
    let root = read_config(&path)?;
    let Some((effective, server)) = find_server_value(&root, name.trim())? else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("MCP server 不存在: {name}"),
        ));
    };
    Ok(Json(json!({
        "ok": true,
        "path": path.display().to_string(),
        "name": effective,
        "server": server,
    })))
}

/// 更新一个 server；改名必须没有同名冲突，改名时会先删旧名再写新名。
pub async fn put_server(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let _guard = super::CONFIG_LOCK.lock().await;
    let path = config_path(&state)?;
    let _file_lock = acquire_config_write_lock(&path).await?;
    let mut root = read_config(&path)?;
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err(bad_request("MCP server 名称不能为空"));
    }
    let Some((old_name, _)) = find_server_value(&root, &name)? else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("MCP server 不存在: {name}"),
        ));
    };
    let (new_name, server) = normalize_server(body)?;
    if new_name != old_name && find_server_value(&root, &new_name)?.is_some() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            format!("MCP server 名称已存在: {new_name}"),
        ));
    }
    if new_name != old_name {
        remove_server_value(&mut root, &old_name)?;
    }
    upsert_server_value(&mut root, &new_name, server)?;
    let (tools, connected, backup) = preview_commit_and_apply(&state, &path, &root).await?;
    Ok(Json(json!({
        "ok": true,
        "applied": true,
        "path": path.display().to_string(),
        "server": new_name,
        "tools": tools,
        "connected": connected,
        "failures": [],
        "backup": backup,
    })))
}

/// 局部更新字段，当前主要用于前端“启用/停用”开关。
pub async fn patch_server(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
    Json(patch): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let patch = patch
        .as_object()
        .ok_or_else(|| bad_request("MCP server patch 必须是 JSON 对象"))?;
    if patch.contains_key("name") {
        return Err(bad_request("改名请用编辑表单，patch 不允许改 name"));
    }
    let _guard = super::CONFIG_LOCK.lock().await;
    let path = config_path(&state)?;
    let _file_lock = acquire_config_write_lock(&path).await?;
    let mut root = read_config(&path)?;
    let name = name.trim().to_string();
    let Some((effective, mut server)) = find_server_value(&root, &name)? else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("MCP server 不存在: {name}"),
        ));
    };
    let object = server
        .as_object_mut()
        .ok_or_else(|| bad_request("MCP server 配置不是 JSON 对象"))?;
    for (key, value) in patch {
        if value.is_null() {
            object.remove(key);
        } else {
            object.insert(key.clone(), value.clone());
        }
    }
    if let Some(enabled) = object.get("enabled")
        && !enabled.is_boolean()
    {
        return Err(bad_request("MCP server 的 enabled 必须是布尔值"));
    }
    upsert_server_value(&mut root, &effective, server)?;
    let (tools, connected, backup) = preview_commit_and_apply(&state, &path, &root).await?;
    Ok(Json(json!({
        "ok": true,
        "applied": true,
        "path": path.display().to_string(),
        "server": effective,
        "tools": tools,
        "connected": connected,
        "failures": [],
        "backup": backup,
    })))
}

/// 用一份临时配置试连一个 server，不写实际配置、不替换工具。
pub async fn test_server(
    State(_state): State<Arc<ApiState>>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let (name, server) = normalize_server(body)?;
    let (tools, connected, failures) = test_server_value(&name, server).await?;
    Ok(Json(json!({
        "ok": failures.is_empty(),
        "server": name,
        "tools": tools,
        "connected": connected,
        "failures": failures,
    })))
}

/// 按名称试连当前配置里的一个 server。
pub async fn test_named_server(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
) -> Result<Json<Value>, ApiError> {
    let path = config_path(&state)?;
    if let Err(err) = refresh_oauth_tokens_for_server(&path, name.trim()).await {
        tracing::warn!(server = %name, error = err.message(), "MCP OAuth 刷新写回失败，继续测试");
    }
    let root = read_config(&path)?;
    let Some((effective, server)) = find_server_value(&root, name.trim())? else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("MCP server 不存在: {name}"),
        ));
    };
    let (tools, connected, failures) = test_server_value(&effective, server).await?;
    Ok(Json(json!({
        "ok": failures.is_empty(),
        "server": effective,
        "tools": tools,
        "connected": connected,
        "failures": failures,
    })))
}

/// 导入一份完整配置（`servers` 数组或 `mcpServers` 对象），全部连上才替换。
pub async fn import_config(
    State(state): State<Arc<ApiState>>,
    Json(root): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let _guard = super::CONFIG_LOCK.lock().await;
    let path = config_path(&state)?;
    let _file_lock = acquire_config_write_lock(&path).await?;
    let root = normalize_import_root(root)?;
    let (tools, connected, backup) = preview_commit_and_apply(&state, &path, &root).await?;
    Ok(Json(json!({
        "ok": true,
        "applied": true,
        "path": path.display().to_string(),
        "tools": tools,
        "connected": connected,
        "failures": [],
        "backup": backup,
    })))
}

/// 导出完整配置。包含 command/url/headers/env/oauth；只给已鉴权的本机管理页。
/// 返回的就是可直接再导入的根配置，不额外包 `ok`/`path`。
pub async fn export_config(State(state): State<Arc<ApiState>>) -> Result<Json<Value>, ApiError> {
    let path = config_path(&state)?;
    let root = read_config(&path)?;
    Ok(Json(root))
}

/// 退出或切换配置文件路径。路径不存在时可显式 `create` 一份空配置。
pub async fn set_config_path(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<SetConfigBody>,
) -> Result<Json<Value>, ApiError> {
    let Some(raw_path) = body
        .path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
    else {
        save_persisted_mcp_config(state.engine.store.root(), None).map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("清除 MCP 配置路径记录失败: {err}"),
            )
        })?;
        *state
            .mcp_config_path
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        state
            .mcp_tools
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
        *state
            .mcp_status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = McpRuntimeStatus::default();
        clear_mcp_client_cache();
        return Ok(Json(
            json!({"ok": true, "configured": false, "tools": 0, "servers": []}),
        ));
    };

    let path = PathBuf::from(raw_path);
    if !path.is_absolute() {
        return Err(bad_request("MCP 配置路径必须是绝对路径"));
    }
    if !path.exists() {
        if !body.create.unwrap_or(false) {
            return Err(bad_request(format!(
                "MCP 配置文件不存在: {}",
                path.display()
            )));
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("创建 MCP 配置目录失败: {err}"),
                )
            })?;
        }
        let empty = serde_json::to_vec_pretty(&json!({"servers": []})).expect("空配置可序列化");
        fs::write(&path, empty).map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("创建 MCP 配置失败: {err}"),
            )
        })?;
    } else {
        read_config(&path)?;
    }

    // 切换前的旧 token 先在锁外刷新写回；失败只记日志，真正连接时仍有
    // client credentials 兜底。
    if let Err(err) = refresh_all_oauth_tokens(&path).await {
        tracing::warn!(path = %path.display(), error = err.message(), "MCP OAuth 刷新写回失败");
    }

    let _guard = super::CONFIG_LOCK.lock().await;
    let report = dimworld_agent::load_mcp_config(&path)
        .await
        .map_err(|err| bad_request(format!("MCP 配置加载失败: {err}")))?;
    save_persisted_mcp_config(state.engine.store.root(), Some(&path)).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("保存 MCP 配置路径记录失败: {err}"),
        )
    })?;
    let tools = report.tools.len();
    *state
        .mcp_config_path
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(path.clone());
    *state
        .mcp_tools
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = report.tools;
    *state
        .mcp_status
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = McpRuntimeStatus::new(
        report.connected.clone(),
        report.failures.clone(),
        Some(dimworld_store::current_time_ms()),
    );
    clear_mcp_client_cache();
    Ok(Json(json!({
        "ok": true,
        "configured": true,
        "path": path.display().to_string(),
        "tools": tools,
        "connected": report.connected,
        "failures": report.failures,
        "servers": server_summaries(&path).unwrap_or_default(),
    })))
}

/// 配置备份列表。
pub async fn list_backups(State(state): State<Arc<ApiState>>) -> Result<Json<Value>, ApiError> {
    let path = config_path(&state)?;
    Ok(Json(json!({
        "ok": true,
        "path": path.display().to_string(),
        "backups": backup_list(&path)?,
    })))
}

/// 从备份恢复。恢复前会先给当前配置再做一份备份。
pub async fn restore_backup(
    State(state): State<Arc<ApiState>>,
    RoutePath(name): RoutePath<String>,
) -> Result<Json<Value>, ApiError> {
    let _guard = super::CONFIG_LOCK.lock().await;
    let path = config_path(&state)?;
    let _file_lock = acquire_config_write_lock(&path).await?;
    let backup_path = backup_path(&path, &name)?;
    if !backup_path.is_file() {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("MCP 配置备份不存在: {name}"),
        ));
    }
    let text = fs::read_to_string(&backup_path).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取 MCP 配置备份失败: {err}"),
        )
    })?;
    let root: Value = serde_json::from_str(&text)
        .map_err(|err| bad_request(format!("MCP 配置备份 JSON 无效: {err}")))?;
    validate_config_root(&root)?;
    let (tools, connected, backup) = preview_commit_and_apply(&state, &path, &root).await?;
    Ok(Json(json!({
        "ok": true,
        "applied": true,
        "path": path.display().to_string(),
        "restored": name,
        "backup": backup,
        "tools": tools,
        "connected": connected,
        "failures": [],
    })))
}
