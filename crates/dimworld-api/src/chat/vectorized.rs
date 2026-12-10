//! 世界书语义召回：给 `vectorized` 条目做 embedding 预筛。
//!
//! 关键词/正则扫描仍在 `dimworld-prompt` 里，这里只负责把“语义上相关但
//! 没有命中关键词”的条目 UID 提前算出来，编译时强制激活。没有 embedding
//! 后端时静默退化为纯关键词扫描。

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Mutex, OnceLock};

use dimworld_services::{EmbeddingRequest, cosine};

use crate::ApiState;

/// 语义分数阈值。低于它的条目宁可漏召回，也不要把无关设定塞进上下文。
const MIN_SCORE: f32 = 0.30;
/// 每轮最多补几条；真正的预算仍由 prompt 的世界书 budget 截断。
const MAX_HITS: usize = 8;

type CachedVectors = Vec<(u64, Vec<f32>)>;

fn cache() -> &'static Mutex<HashMap<u64, CachedVectors>> {
    static CACHE: OnceLock<Mutex<HashMap<u64, CachedVectors>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn book_fingerprint(entries: &[dimworld_domain::WorldInfoEntry]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for entry in entries {
        entry.uid.hash(&mut hasher);
        entry.content.hash(&mut hasher);
        entry.vectorized.hash(&mut hasher);
    }
    hasher.finish()
}

/// 返回本轮语义召回命中的世界书 UID。失败一律返回空，不影响正常生成。
pub async fn recall(
    state: &ApiState,
    character_id: &str,
    query: &str,
    already_active: &[u64],
) -> Vec<u64> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let Some(embedding) = state.services.embedding.as_ref() else {
        return Vec::new();
    };
    let Ok(entries) = state.engine.world_info(character_id) else {
        return Vec::new();
    };
    let candidates: Vec<&dimworld_domain::WorldInfoEntry> = entries
        .iter()
        .filter(|entry| {
            entry.vectorized
                && entry.is_enabled()
                && entry.uid != 0
                && !entry.content.trim().is_empty()
                && !already_active.contains(&entry.uid)
        })
        .collect();
    if candidates.is_empty() {
        return Vec::new();
    }

    let fingerprint = book_fingerprint(&entries);
    let cached = cache()
        .lock()
        .ok()
        .and_then(|guard| guard.get(&fingerprint).cloned());
    let vectors = if let Some(vectors) = cached {
        vectors
    } else {
        let texts: Vec<String> = candidates
            .iter()
            .map(|entry| {
                // 标题 + 关键词一起参与 embedding，减少只有正文时语义漂移。
                let keys = entry.key.join(", ");
                if keys.is_empty() {
                    entry.content.clone()
                } else {
                    format!("{}\n{}", keys, entry.content)
                }
            })
            .collect();
        let request = EmbeddingRequest {
            texts,
            model: Some(state.services.embedding_model.clone()),
        };
        // 语义召回是锦上添花，不能把正常聊天卡在 embedding 上；3 秒拿不到
        // 就退回关键词扫描。
        let Ok(Ok(embedded)) =
            tokio::time::timeout(std::time::Duration::from_secs(3), embedding.embed(request)).await
        else {
            return Vec::new();
        };
        if embedded.len() != candidates.len() {
            return Vec::new();
        }
        let vectors: CachedVectors = candidates
            .iter()
            .zip(embedded)
            .map(|(entry, vector)| (entry.uid, vector))
            .collect();
        if let Ok(mut guard) = cache().lock() {
            // 只留最近几本书，防止长时间运行无限增长。
            if guard.len() > 16 {
                guard.clear();
            }
            guard.insert(fingerprint, vectors.clone());
        }
        vectors
    };

    let Ok(Ok(mut query_vectors)) = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        embedding.embed(EmbeddingRequest {
            texts: vec![query.to_string()],
            model: Some(state.services.embedding_model.clone()),
        }),
    )
    .await
    else {
        return Vec::new();
    };
    let Some(query_vector) = query_vectors.pop() else {
        return Vec::new();
    };

    let mut scored: Vec<(f32, u64)> = vectors
        .iter()
        .map(|(uid, vector)| (cosine(&query_vector, vector), *uid))
        .filter(|(score, _)| *score >= MIN_SCORE)
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.truncate(MAX_HITS);
    scored.into_iter().map(|(_, uid)| uid).collect()
}
