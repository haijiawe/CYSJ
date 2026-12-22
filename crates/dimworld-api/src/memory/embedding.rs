//! 长期记忆条目的增量向量缓存：按 scope 存在 `data/memory/index/`。
//!
//! 召回时只给「当前可见、仍有效且没被覆盖」的记忆补齐或更新向量；正文指纹、
//! 模型任一变化只重算对应条目，其余直接复用磁盘缓存。嵌入服务不可用时静默退回
//! 关键词召回，不阻断生成。

use super::*;
use dimworld_services::cosine;
use dimworld_store::{MemoryVectorEntry, Store};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

const QUERY_TIMEOUT: Duration = Duration::from_secs(3);
const BATCH_SIZE: usize = 64;
const BATCH_TIMEOUT: Duration = Duration::from_secs(5);

/// 记忆正文的稳定指纹（FNV-1a 64 位 + 字符数），用于判断缓存向量是否过期。
pub(crate) fn memory_text_fingerprint(text: &str) -> String {
    let text = text.trim();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}:{}", text.len())
}

/// 查询向量缓存的有效期与容量。同一句用户输入在群场景里会被每个演员各召回
/// 一次，拍内还可能被摘要/预览复用；短 TTL 的进程内缓存既能让同一拍只发一次
/// 嵌入请求，又不会在用户改口后长时间返回旧向量。
const QUERY_CACHE_TTL: Duration = Duration::from_secs(120);
const QUERY_CACHE_CAPACITY: usize = 32;

fn query_cache() -> &'static std::sync::Mutex<Vec<(String, Vec<f32>, std::time::Instant)>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Vec<(String, Vec<f32>, std::time::Instant)>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

/// 同一查询并发到达时（群场景多个演员同时准备上下文）只让一个请求真正去
/// 调嵌入服务，其余等它完成后直接命中缓存。
fn query_gate(key: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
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

fn query_cache_get(key: &str) -> Option<Vec<f32>> {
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

fn query_cache_put(key: String, vector: &[f32]) {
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

/// 给查询句算向量；未配置嵌入服务、超时或返回空都当作没有语义通道。
pub(crate) async fn embed_memory_query(state: &ApiState, query: &str) -> Option<Vec<f32>> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    let embedding = state.services.embedding.as_ref()?;
    // 缓存键带上嵌入模型名：模型切换后不会拿旧维度的向量去查新索引。
    let key = format!("{}\n{query}", state.services.embedding_model);
    if let Some(hit) = query_cache_get(&key) {
        return Some(hit);
    }
    let gate = query_gate(&key);
    let _guard = gate.lock().await;
    if let Some(hit) = query_cache_get(&key) {
        return Some(hit);
    }
    match tokio::time::timeout(
        QUERY_TIMEOUT,
        embedding.embed(EmbeddingRequest {
            texts: vec![query.to_string()],
            model: None,
        }),
    )
    .await
    {
        Ok(Ok(mut vectors)) if !vectors.is_empty() => {
            let vector = vectors.remove(0);
            query_cache_put(key, &vector);
            Some(vector)
        }
        Ok(Ok(_)) => None,
        Ok(Err(err)) => {
            tracing::warn!(error = %err, "记忆查询向量计算失败，退回关键词召回");
            None
        }
        Err(_) => {
            tracing::warn!("记忆查询向量计算超时，退回关键词召回");
            None
        }
    }
}

/// 读取/增量补齐一个 scope 的记忆向量，并返回 `record.id -> 余弦相似度`。
///
/// 只处理 `valid_records` 对应的记录；过期缓存和已删除记录的条目会一并清掉。
/// 补齐失败的条目不会写入缓存，下次召回继续尝试。
pub(crate) async fn prepare_memory_semantic_scores(
    store: &Store,
    embedding: Option<&dyn EmbeddingPort>,
    embedding_model: &str,
    scope: &MemoryScope,
    valid_records: &[MemoryRecord],
    query_vector: &[f32],
) -> HashMap<String, f32> {
    if query_vector.is_empty() || valid_records.is_empty() {
        return HashMap::new();
    }
    let Some(service) = embedding else {
        return HashMap::new();
    };
    let now = current_time_ms();
    let superseded: HashSet<&str> = valid_records
        .iter()
        .flat_map(|record| record.supersedes.iter().map(String::as_str))
        .collect();
    let mut wanted: BTreeMap<&str, (&MemoryRecord, String)> = BTreeMap::new();
    for record in valid_records {
        if record.text.trim().is_empty()
            || !record.is_effective_at(now)
            || superseded.contains(record.id.as_str())
        {
            continue;
        }
        wanted.insert(
            record.id.as_str(),
            (record, memory_text_fingerprint(&record.text)),
        );
    }
    if wanted.is_empty() {
        return HashMap::new();
    }
    let loaded = store.load_memory_vectors(scope).unwrap_or_default();
    let mut cached: HashMap<String, MemoryVectorEntry> = loaded
        .into_iter()
        .map(|entry| (entry.id.clone(), entry))
        .collect();
    let mut valid: HashMap<String, MemoryVectorEntry> = HashMap::with_capacity(wanted.len());
    let mut missing: Vec<(&MemoryRecord, String)> = Vec::new();
    let mut dirty = false;
    for (id, (record, hash)) in &wanted {
        if let Some(entry) = cached.remove(*id)
            && entry.model == embedding_model
            && entry.text_hash == *hash
            && !entry.vector.is_empty()
        {
            valid.insert((*id).to_string(), entry);
            continue;
        }
        dirty = true;
        missing.push((*record, hash.clone()));
    }
    // 读取到的缓存里还有不属于当前有效记录的旧条目，也需要写回以清掉。
    if !cached.is_empty() {
        dirty = true;
    }

    if !missing.is_empty() {
        for chunk in missing.chunks(BATCH_SIZE) {
            let texts: Vec<String> = chunk
                .iter()
                .map(|(record, _)| record.text.trim().to_string())
                .collect();
            let vectors = match tokio::time::timeout(
                BATCH_TIMEOUT,
                service.embed(EmbeddingRequest { texts, model: None }),
            )
            .await
            {
                Ok(Ok(vectors)) if vectors.len() == chunk.len() => vectors,
                Ok(Ok(vectors)) => {
                    tracing::warn!(
                        expected = chunk.len(),
                        got = vectors.len(),
                        scope = %scope.owner_key(),
                        "记忆嵌入返回条数不一致，本轮保留已有缓存"
                    );
                    break;
                }
                Ok(Err(err)) => {
                    tracing::warn!(
                        error = %err,
                        scope = %scope.owner_key(),
                        "记忆条目嵌入失败，本轮退回关键词召回"
                    );
                    break;
                }
                Err(_) => {
                    tracing::warn!(
                        scope = %scope.owner_key(),
                        "记忆条目嵌入超时，本轮退回关键词召回"
                    );
                    break;
                }
            };
            for ((record, hash), vector) in chunk.iter().zip(vectors) {
                valid.insert(
                    record.id.clone(),
                    MemoryVectorEntry {
                        id: record.id.clone(),
                        model: embedding_model.to_string(),
                        text_hash: hash.clone(),
                        vector,
                    },
                );
            }
        }
    }

    let scores: HashMap<String, f32> = wanted
        .keys()
        .filter_map(|id| {
            valid
                .get(*id)
                .map(|entry| ((*id).to_string(), cosine(query_vector, &entry.vector)))
        })
        .collect();
    let entries: Vec<MemoryVectorEntry> =
        wanted.keys().filter_map(|id| valid.remove(*id)).collect();
    // 只在条目集合或向量内容发生变化时落盘；只做查询不写文件。
    if dirty && let Err(err) = store.save_memory_vectors(scope, &entries) {
        tracing::warn!(
            error = %err,
            scope = %scope.owner_key(),
            "写入记忆向量缓存失败，本轮仍使用内存中的向量"
        );
    }
    scores
}

/// 便捷包装：直接用 ApiState 中的嵌入服务与模型计算记忆语义分。
pub(crate) async fn memory_semantic_scores(
    state: &ApiState,
    scope: &MemoryScope,
    valid_records: &[MemoryRecord],
    query_vector: &[f32],
) -> HashMap<String, f32> {
    prepare_memory_semantic_scores(
        &state.engine.store,
        state.services.embedding.as_deref(),
        &state.services.embedding_model,
        scope,
        valid_records,
        query_vector,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimworld_domain::{MemoryKind, MemorySource, MemoryStatus, MemoryVisibility};
    use dimworld_services::HashEmbedding;
    use std::sync::Mutex;

    struct CountingEmbedding {
        inner: HashEmbedding,
        calls: Mutex<Vec<Vec<String>>>,
    }

    #[async_trait::async_trait]
    impl EmbeddingPort for CountingEmbedding {
        async fn embed(&self, request: EmbeddingRequest) -> Result<Vec<Vec<f32>>, ServiceError> {
            if let Ok(mut calls) = self.calls.lock() {
                calls.push(request.texts.clone());
            }
            self.inner.embed(request).await
        }
    }

    impl CountingEmbedding {
        fn new() -> Self {
            Self {
                inner: HashEmbedding::default(),
                calls: Mutex::new(Vec::new()),
            }
        }

        fn embedded_texts(&self) -> Vec<String> {
            self.calls
                .lock()
                .map(|calls| calls.iter().flatten().cloned().collect())
                .unwrap_or_default()
        }

        fn call_count(&self) -> usize {
            self.calls.lock().map(|calls| calls.len()).unwrap_or(0)
        }
    }

    fn scope() -> MemoryScope {
        MemoryScope::Character {
            character_id: "shen".into(),
        }
    }

    fn record(id: &str, text: &str) -> MemoryRecord {
        MemoryRecord {
            id: id.into(),
            scope: scope(),
            kind: MemoryKind::Fact,
            text: text.into(),
            importance: 50,
            confidence: 0.9,
            visibility: MemoryVisibility::Shared,
            source: MemorySource::default(),
            status: MemoryStatus::Active,
            ..Default::default()
        }
    }

    fn temp_store() -> (Store, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("dimworld-memvec-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        (Store::new(&root).unwrap(), root)
    }

    #[tokio::test]
    async fn caches_vectors_and_only_embeds_new_or_changed_records() {
        let (store, root) = temp_store();
        let embedder = CountingEmbedding::new();
        let records = vec![
            record("a", "钟楼每天黄昏开放"),
            record("b", "旅店后院有一口老井"),
        ];
        let query = "黄昏的钟楼";
        let query_vec = embedder
            .embed(EmbeddingRequest {
                texts: vec![query.into()],
                model: None,
            })
            .await
            .unwrap()
            .remove(0);
        let first = prepare_memory_semantic_scores(
            &store,
            Some(&embedder),
            "embed-a",
            &scope(),
            &records,
            &query_vec,
        )
        .await;
        assert_eq!(first.len(), 2);
        assert!(first["a"] > first["b"], "相关记忆应获得更高语义分");
        assert_eq!(embedder.embedded_texts().len(), 3, "首次补齐两条记忆");

        // 第二轮同一批记录：全部命中缓存，不再调用嵌入服务。
        let calls_before = embedder.call_count();
        let second = prepare_memory_semantic_scores(
            &store,
            Some(&embedder),
            "embed-a",
            &scope(),
            &records,
            &query_vec,
        )
        .await;
        assert_eq!(second.len(), 2);
        assert_eq!(embedder.call_count(), calls_before, "未变化时不应重复嵌入");

        // 只改一条正文 + 新增一条：只嵌入这两条，旧条目继续复用缓存。
        let mut changed = records.clone();
        changed[0].text = "钟楼每天清晨敲钟".into();
        changed.push(record("c", "北边的路被大雪封住了"));
        let third = prepare_memory_semantic_scores(
            &store,
            Some(&embedder),
            "embed-a",
            &scope(),
            &changed,
            &query_vec,
        )
        .await;
        assert_eq!(third.len(), 3);
        let last_call = embedder
            .calls
            .lock()
            .unwrap()
            .last()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            last_call.len(),
            2,
            "只重新嵌入变化的 a 和新增的 c，未变化的 b 复用缓存"
        );
        let cached = store.load_memory_vectors(&scope()).unwrap();
        assert_eq!(cached.len(), 3);

        // 切换模型：缓存模型不一致，全部重新嵌入。
        let before_switch = embedder.call_count();
        let _ = prepare_memory_semantic_scores(
            &store,
            Some(&embedder),
            "embed-b",
            &scope(),
            &changed,
            &query_vec,
        )
        .await;
        assert_eq!(embedder.call_count(), before_switch + 1);
        let cached = store.load_memory_vectors(&scope()).unwrap();
        assert!(cached.iter().all(|entry| entry.model == "embed-b"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn falls_back_to_empty_without_embedding_and_prunes_deleted_records() {
        let (store, root) = temp_store();
        let embedder = CountingEmbedding::new();
        let records = vec![record("a", "钟楼黄昏开放"), record("b", "老井在后院")];
        let query_vec = vec![1.0; 128];
        let first = prepare_memory_semantic_scores(
            &store,
            Some(&embedder),
            "embed-a",
            &scope(),
            &records,
            &query_vec,
        )
        .await;
        assert_eq!(first.len(), 2);

        // 删除 b 后再召回：只保留 a，缓存里的 b 被清掉。
        let remaining = vec![record("a", "钟楼黄昏开放")];
        let second = prepare_memory_semantic_scores(
            &store,
            Some(&embedder),
            "embed-a",
            &scope(),
            &remaining,
            &query_vec,
        )
        .await;
        assert_eq!(second.len(), 1);
        let cached = store.load_memory_vectors(&scope()).unwrap();
        assert_eq!(cached.len(), 1);
        assert_eq!(cached[0].id, "a");

        // 没有嵌入服务：返回空语义分，不报错、不改缓存。
        let none = prepare_memory_semantic_scores(
            &store,
            None,
            "embed-a",
            &scope(),
            &remaining,
            &query_vec,
        )
        .await;
        assert!(none.is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn deleting_memory_removes_its_cached_vector() {
        let (store, root) = temp_store();
        let saved = store
            .save_memory_record(&record("a", "钟楼黄昏开放"))
            .unwrap();
        store
            .save_memory_vectors(
                &scope(),
                &[MemoryVectorEntry {
                    id: saved.id.clone(),
                    model: "embed-a".into(),
                    text_hash: memory_text_fingerprint(&saved.text),
                    vector: vec![0.5; 8],
                }],
            )
            .unwrap();
        assert_eq!(store.load_memory_vectors(&scope()).unwrap().len(), 1);
        assert!(store.delete_memory(&scope(), &saved.id).unwrap());
        assert!(store.load_memory_vectors(&scope()).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(root);
    }
}
