//! 查询向量的短期缓存与并发闸门。

use super::*;

pub(super) fn query_cache() -> &'static std::sync::Mutex<Vec<(String, Vec<f32>, std::time::Instant)>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Vec<(String, Vec<f32>, std::time::Instant)>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

/// 同一查询并发到达时（群场景多个演员同时准备上下文）只让一个请求真正去
/// 调嵌入服务，其余等它完成后直接命中缓存。
pub(super) fn query_gate(key: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    type Gates = std::sync::Mutex<
        HashMap<String, std::sync::Weak<tokio::sync::Mutex<()>>>,
    >;
    static GATES: std::sync::OnceLock<Gates> = std::sync::OnceLock::new();
    let gates = GATES.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    let mut guard = gates
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(existing) = guard.get(key).and_then(std::sync::Weak::upgrade) {
        return existing;
    }
    if guard.len() > 64 {
        guard.retain(|_, weak| weak.strong_count() > 0);
    }
    let gate = std::sync::Arc::new(tokio::sync::Mutex::new(()));
    guard.insert(key.to_string(), std::sync::Arc::downgrade(&gate));
    gate
}

pub(super) fn query_cache_get(key: &str) -> Option<Vec<f32>> {
    let mut guard = query_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let now = std::time::Instant::now();
    guard.retain(|(_, _, at)| now.duration_since(*at) < QUERY_CACHE_TTL);
    guard
        .iter()
        .find(|(cached_key, ..)| cached_key == key)
        .map(|(_, vector, _)| vector.clone())
}

pub(super) fn query_cache_put(key: String, vector: &[f32]) {
    let mut guard = query_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.retain(|(cached_key, ..)| cached_key != &key);
    guard.insert(
        0,
        (key, vector.to_vec(), std::time::Instant::now()),
    );
    guard.truncate(QUERY_CACHE_CAPACITY);
}
