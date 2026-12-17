//! 进程内 MCP 客户端缓存与错误映射。

use super::config::*;
use super::*;

pub(super) fn cache_key(path: &Path, name: &str) -> String {
    format!("{}\u{1f}{name}", path.display())
}

pub(super) fn config_modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
}

pub(super) fn cached_client(path: &Path, name: &str) -> Option<Arc<dimworld_agent::McpClient>> {
    let key = cache_key(path, name);
    let modified = config_modified(path);
    let mut cache = CLIENT_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match cache.get(&key) {
        Some(entry) if entry.modified == modified => Some(Arc::clone(&entry.client)),
        Some(_) => {
            cache.remove(&key);
            None
        }
        None => None,
    }
}

pub(super) fn cache_client(
    path: &Path,
    name: &str,
    client: Arc<dimworld_agent::McpClient>,
    modified: Option<SystemTime>,
) {
    let key = cache_key(path, name);
    let mut cache = CLIENT_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if cache.len() >= 32
        && !cache.contains_key(&key)
        && let Some(oldest) = cache.keys().next().cloned()
    {
        cache.remove(&oldest);
    }
    cache.insert(key, super::CachedMcpClient { client, modified });
}

pub(super) fn drop_cached_server(state: &ApiState, name: &str) {
    if let Ok(path) = config_path(state) {
        evict_cached_client(&path, name.trim());
    }
}

pub(super) fn evict_cached_client(path: &Path, name: &str) {
    let key = cache_key(path, name);
    let removed = CLIENT_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(&key);
    drop(removed);
}

/// 配置写入、路径切换或恢复备份后清空全部按需连接，避免继续用旧凭据/旧进程。
pub fn clear_mcp_client_cache() {
    let old = {
        let mut cache = CLIENT_CACHE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::take(&mut *cache)
    };
    drop(old);
}

pub(super) fn mcp_gateway_error(err: dimworld_agent::McpError) -> ApiError {
    ApiError::new(
        StatusCode::BAD_GATEWAY,
        format!("MCP server 调用失败: {err}"),
    )
}
