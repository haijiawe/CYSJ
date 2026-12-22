//! Embedding 与本地 JSON 向量索引。

use super::*;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// 向量嵌入
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbeddingRequest {
    pub texts: Vec<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[async_trait]
pub trait EmbeddingPort: Send + Sync {
    async fn embed(&self, request: EmbeddingRequest) -> Result<Vec<Vec<f32>>, ServiceError>;
}

pub struct OpenAiEmbedding {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
    model: String,
}

impl OpenAiEmbedding {
    pub fn new(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
    ) -> Self {
        Self {
            client: client(),
            base_url: trim_base(&base_url.into()),
            api_key: api_key.into(),
            model: model.into(),
        }
    }
}

#[async_trait]
impl EmbeddingPort for OpenAiEmbedding {
    async fn embed(&self, request: EmbeddingRequest) -> Result<Vec<Vec<f32>>, ServiceError> {
        let body = json!({
            "model": request.model.as_deref().unwrap_or(&self.model),
            "input": request.texts,
            "encoding_format": "float",
        });
        let response = self
            .client
            .post(format!("{}/embeddings", self.base_url))
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await?;
        if !response.status().is_success() {
            let status = response.status().as_u16();
            let text = response.text().await.unwrap_or_default();
            return Err(ServiceError::Upstream(status, truncate(&text, 400)));
        }
        let value: Value = response.json().await?;
        if let Some(err) = value
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
        {
            return Err(ServiceError::Upstream(200, err.to_string()));
        }
        let data = value
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(|| ServiceError::Protocol("嵌入响应缺少 data".into()))?;
        let mut out = Vec::with_capacity(data.len());
        for item in data {
            let vector = item
                .get("embedding")
                .and_then(Value::as_array)
                .ok_or_else(|| ServiceError::Protocol("嵌入响应缺少 embedding".into()))?;
            let values = vector
                .iter()
                .filter_map(Value::as_f64)
                .map(|v| v as f32)
                .collect::<Vec<_>>();
            out.push(values);
        }
        Ok(out)
    }
}

/// 无网络时的确定性本地嵌入。它不是语义模型，但仍是可检索的向量，
/// 让离线测试、纯本地模式和 CI 不会因为缺 API key 直接失效。
pub struct HashEmbedding {
    dimensions: usize,
}

impl HashEmbedding {
    pub fn new(dimensions: usize) -> Self {
        Self {
            dimensions: dimensions.max(8),
        }
    }
}

impl Default for HashEmbedding {
    fn default() -> Self {
        Self::new(128)
    }
}

#[async_trait]
impl EmbeddingPort for HashEmbedding {
    async fn embed(&self, request: EmbeddingRequest) -> Result<Vec<Vec<f32>>, ServiceError> {
        Ok(request
            .texts
            .iter()
            .map(|text| hash_embed(text, self.dimensions))
            .collect())
    }
}

pub(crate) fn hash_embed(text: &str, dimensions: usize) -> Vec<f32> {
    let mut vector = vec![0.0f32; dimensions];
    let mut token = String::new();
    let flush = |token: &mut String, vector: &mut Vec<f32>| {
        if token.is_empty() {
            return;
        }
        hash_piece(token, 1.0, vector);
        let chars: Vec<char> = token.chars().collect();
        let cjk = chars.iter().all(|ch| (*ch as u32) >= 0x2E80);
        if cjk {
            // 中文按单字与二元组同时入桶：连续词与拆开的词能共享子串，
            // 比整词哈希更适合没有分词器的本地离线嵌入。
            for ch in &chars {
                hash_piece(&ch.to_string(), 0.45, vector);
            }
            for pair in chars.windows(2) {
                let piece: String = pair.iter().collect();
                hash_piece(&piece, 0.8, vector);
            }
        }
        token.clear();
    };
    for ch in text.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_alphanumeric() || (lower as u32) >= 0x2E80 {
            token.push(lower);
        } else {
            flush(&mut token, &mut vector);
        }
    }
    flush(&mut token, &mut vector);
    normalize(&mut vector);
    vector
}

fn hash_piece(piece: &str, weight: f32, vector: &mut [f32]) {
    if piece.is_empty() {
        return;
    }
    let hash = fnv1a(piece);
    let index = (hash % vector.len() as u64) as usize;
    vector[index] += weight;
}

fn fnv1a(text: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in text.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn normalize(vector: &mut [f32]) {
    let norm = vector.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 0.0 {
        for value in vector.iter_mut() {
            *value /= norm;
        }
    }
}

// ---------------------------------------------------------------------------
// 向量索引
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct VectorEntry {
    pub id: String,
    pub text: String,
    pub vector: Vec<f32>,
    pub metadata: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct VectorIndex {
    pub model: String,
    pub entries: Vec<VectorEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorHit {
    pub id: String,
    pub text: String,
    pub score: f32,
    pub metadata: Value,
}

/// 每个索引最多缓存的会话数。单聊/群聊交替、或群场景按角色分线渲染时，
/// 上一轮的索引还要立刻用，单槽缓存会让它们互相逐出、反复读盘解析。
const INDEX_CACHE_CAPACITY: usize = 8;

/// LRU 索引缓存条目。
///
/// 生成每轮都要读一次索引来做向量召回，索引是几百 KB 到几 MB 的 JSON，
/// 反序列化是纯浪费。命中判据是「同一个 (角色/命名空间, 会话) + 文件 mtime
/// 和长度没变」，因此外部重建索引也能立刻失效。队首是最近使用的一条。
#[derive(Debug)]
struct CachedIndex {
    character: String,
    chat: String,
    stamp: (u128, u64),
    index: Arc<VectorIndex>,
}

/// 索引文件的格式标记。首行是 header，之后每行一条 entry。
///
/// 老格式（整份一个 JSON 对象）继续能读，`parse_index` 按首行是否带标记分流；
/// 第一次写入时自然升级成新格式。
const FORMAT_TAG: &str = "dimworld-vectors-v1";

#[derive(serde::Deserialize)]
struct IndexHeader {
    model: String,
}

/// 解析索引文件：新格式按行读，老格式整份反序列化。
///
/// 逐行解析时遇到坏行就跳过而不是整体失败——追加写被进程杀掉会留下半行，
/// 丢一条索引比整份索引读不出来好。
fn parse_index(text: &str) -> Result<VectorIndex, ServiceError> {
    let mut lines = text.lines();
    let Some(first) = lines.next() else {
        return Ok(VectorIndex::default());
    };
    if !first.contains(FORMAT_TAG) {
        let index = serde_json::from_str::<VectorIndex>(text)?;
        return Ok(dedup(index));
    }
    let header: IndexHeader = serde_json::from_str(first)?;
    let mut entries = Vec::new();
    for line in lines {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(entry) = serde_json::from_str::<VectorEntry>(line) {
            entries.push(entry);
        }
    }
    Ok(dedup(VectorIndex {
        model: header.model,
        entries,
    }))
}

/// 按 id 去重，后者胜出。
///
/// 两个生成请求同时做完、各自触发一次自动索引时，两次 append 都会成功，
/// 同一条消息就会在文件里出现两遍——召回时返回两条一模一样的，白吃两份预算。
/// 与其在写路径上加锁（锁不到跨进程），不如在唯一的读出口兜一次。
/// 正常情况下没有重复，先用借用版 HashSet 扫一遍，命中才做真正的去重。
fn dedup(mut index: VectorIndex) -> VectorIndex {
    if index.entries.len() < 2 {
        return index;
    }
    let mut seen = std::collections::HashSet::with_capacity(index.entries.len());
    if index
        .entries
        .iter()
        .all(|entry| seen.insert(entry.id.as_str()))
    {
        return index;
    }
    // 重复时原位覆盖：顺序按第一次出现，内容用最后一次。
    let mut slot: std::collections::HashMap<String, usize> =
        std::collections::HashMap::with_capacity(index.entries.len());
    let mut kept: Vec<VectorEntry> = Vec::with_capacity(index.entries.len());
    for entry in index.entries.drain(..) {
        if let Some(&at) = slot.get(&entry.id) {
            kept[at] = entry;
        } else {
            slot.insert(entry.id.clone(), kept.len());
            kept.push(entry);
        }
    }
    index.entries = kept;
    index
}

/// 一次 open 同时判断两件事：首行是不是新格式（能不能追加）、末尾是不是换行（有没有写断）。
///
/// 拆成两次 open 的话每次都要重新打开同一个文件，在 Windows 上要多付一次
/// 杀毒/索引器的首次访问成本，实测每轮多 100 μs 以上。
fn inspect_tail(path: &Path) -> (bool, bool) {
    let Ok(mut file) = fs::OpenOptions::new().read(true).open(path) else {
        return (false, true);
    };
    let Ok(len) = file.metadata().map(|meta| meta.len()) else {
        return (false, true);
    };
    // 首行读 256 字节就够覆盖 header 和格式标记。
    let mut head = Vec::with_capacity(256);
    if (&file).take(256).read_to_end(&mut head).is_err() {
        return (false, true);
    }
    let head = String::from_utf8_lossy(&head);
    let format_ok = head.split('\n').next().unwrap_or("").contains(FORMAT_TAG);
    if len == 0 {
        return (format_ok, true);
    }
    let tail_ok = file
        .seek(SeekFrom::End(-1))
        .and_then(|_| {
            let mut last = [0u8; 1];
            file.read_exact(&mut last)?;
            Ok(last[0] == b'\n')
        })
        .unwrap_or(true);
    (format_ok, tail_ok)
}

#[derive(Debug, Clone)]
pub struct VectorStore {
    root: PathBuf,
    cache: Arc<Mutex<Vec<CachedIndex>>>,
}

impl VectorStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            cache: Arc::new(Mutex::new(Vec::with_capacity(INDEX_CACHE_CAPACITY))),
        }
    }

    pub fn index_path(&self, character_id: &str, chat_id: &str) -> PathBuf {
        self.root
            .join(safe_id(character_id))
            .join(format!("{}.json", safe_id(chat_id)))
    }

    /// 文件指纹：mtime（纳秒）+ 长度。rename 落盘会同时改动两者。
    fn stamp(path: &Path) -> Option<(u128, u64)> {
        let meta = fs::metadata(path).ok()?;
        let mtime = meta
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos();
        Some((mtime, meta.len()))
    }

    /// 命中时把条目挪到队首（最近使用）。
    fn cached(
        &self,
        character_id: &str,
        chat_id: &str,
        stamp: (u128, u64),
    ) -> Option<Arc<VectorIndex>> {
        let mut guard = self.cache.lock().ok()?;
        let position = guard.iter().position(|hit| {
            hit.character == character_id && hit.chat == chat_id && hit.stamp == stamp
        })?;
        let hit = guard.remove(position);
        let index = Arc::clone(&hit.index);
        guard.insert(0, hit);
        Some(index)
    }

    fn remember_entry(&self, character: &str, chat: &str, stamp: (u128, u64), index: Arc<VectorIndex>) {
        let Ok(mut guard) = self.cache.lock() else {
            return;
        };
        guard.retain(|hit| !(hit.character == character && hit.chat == chat));
        guard.insert(
            0,
            CachedIndex {
                character: character.to_string(),
                chat: chat.to_string(),
                stamp,
                index,
            },
        );
        guard.truncate(INDEX_CACHE_CAPACITY);
    }

    fn forget(&self, character_id: &str, chat_id: &str) {
        if let Ok(mut guard) = self.cache.lock() {
            guard.retain(|hit| !(hit.character == character_id && hit.chat == chat_id));
        }
    }

    fn forget_namespace(&self, namespace: &str) {
        let safe = safe_id(namespace);
        if let Ok(mut guard) = self.cache.lock() {
            guard.retain(|hit| hit.character != namespace && hit.character != safe);
        }
    }

    /// 把已读出的索引重新放回缓存（内容没有变化时用，免掉一次落盘）。
    pub fn remember(&self, character_id: &str, chat_id: &str, index: Arc<VectorIndex>) {
        let Some(stamp) = Self::stamp(&self.index_path(character_id, chat_id)) else {
            return;
        };
        self.remember_entry(character_id, chat_id, stamp, index);
    }

    /// 只读访问：命中缓存时只有一次 stat，不反序列化、不拷贝 entries。
    pub fn shared(
        &self,
        character_id: &str,
        chat_id: &str,
    ) -> Result<Arc<VectorIndex>, ServiceError> {
        let path = self.index_path(character_id, chat_id);
        let Some(stamp) = Self::stamp(&path) else {
            return Ok(Arc::new(VectorIndex::default()));
        };
        if let Some(hit) = self.cached(character_id, chat_id, stamp) {
            return Ok(hit);
        }
        let text = fs::read_to_string(&path)?;
        let index = Arc::new(parse_index(&text)?);
        self.remember_entry(character_id, chat_id, stamp, Arc::clone(&index));
        Ok(index)
    }

    /// 需要改索引（增量追加）时用：把缓存里的那份移出来，调用方成为唯一持有者，
    /// 后续 `Arc::make_mut` 不会触发整份拷贝。
    pub fn take(
        &self,
        character_id: &str,
        chat_id: &str,
    ) -> Result<Arc<VectorIndex>, ServiceError> {
        let path = self.index_path(character_id, chat_id);
        let Some(stamp) = Self::stamp(&path) else {
            return Ok(Arc::new(VectorIndex::default()));
        };
        if let Ok(mut guard) = self.cache.lock()
            && let Some(position) = guard.iter().position(|hit| {
                hit.character == character_id && hit.chat == chat_id && hit.stamp == stamp
            })
        {
            return Ok(guard.remove(position).index);
        }
        let text = fs::read_to_string(&path)?;
        Ok(Arc::new(parse_index(&text)?))
    }

    pub fn load(&self, character_id: &str, chat_id: &str) -> Result<VectorIndex, ServiceError> {
        let path = self.index_path(character_id, chat_id);
        // 直接读、NotFound 当空索引：并发重建索引时不会因为 rename 窗口报错。
        match fs::read_to_string(&path) {
            Ok(text) => parse_index(&text),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(VectorIndex::default()),
            Err(err) => Err(err.into()),
        }
    }

    /// 全量重写。格式是「header 行 + 每条 entry 一行」，之后可以继续 append。
    pub fn save(
        &self,
        character_id: &str,
        chat_id: &str,
        index: &VectorIndex,
    ) -> Result<(), ServiceError> {
        let path = self.index_path(character_id, chat_id);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        // 直接写进字节缓冲，不走「先 to_string 再拷一遍」：
        // 每条能省一次 String 分配和一次内存拷贝，5000 条时占整份写的一成多。
        let mut body: Vec<u8> = Vec::with_capacity(64 + index.entries.len() * 512);
        body.extend_from_slice(b"{\"format\":\"");
        body.extend_from_slice(FORMAT_TAG.as_bytes());
        body.extend_from_slice(b"\",\"model\":");
        serde_json::to_writer(&mut body, &index.model)?;
        body.extend_from_slice(b"}\n");
        for entry in &index.entries {
            serde_json::to_writer(&mut body, entry)?;
            body.push(b'\n');
        }
        // 唯一临时名，避免并发写同一个索引时互相删掉对方的临时文件。
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = path.with_extension(format!("{}.{seq}.tmp", std::process::id()));
        fs::write(&tmp, &body)?;
        if let Err(err) = fs::rename(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            return Err(err.into());
        }
        // 内容已变：旧缓存立刻失效，下次读取按新指纹重建。
        self.forget(character_id, chat_id);
        Ok(())
    }

    /// 只追加 `added`，不重写已有内容。
    ///
    /// 文件不存在、还是老格式、或末尾被写断时退回全量重写，保证格式始终一致。
    /// 传 `&Arc` 而不是所有权，是为了不在这里 drop 掉一份可能还是唯一的索引；
    /// 传切片而不是下标，是为了调用方不必说明「新增的到底是哪几条」。
    pub fn append_shared(
        &self,
        character_id: &str,
        chat_id: &str,
        index: &Arc<VectorIndex>,
        added: &[VectorEntry],
    ) -> Result<(), ServiceError> {
        let path = self.index_path(character_id, chat_id);
        let (format_ok, tail_ok) = inspect_tail(&path);
        if !format_ok {
            return self.save_shared(character_id, chat_id, Arc::clone(index));
        }
        let mut body: Vec<u8> = Vec::with_capacity(added.len() * 512 + 1);
        if !tail_ok {
            // 上次写到一半被杀，补一个换行把那半行隔离掉，读的时候会跳过它。
            body.push(b'\n');
        }
        for entry in added {
            serde_json::to_writer(&mut body, entry)?;
            body.push(b'\n');
        }
        let mut file = fs::OpenOptions::new().append(true).open(&path)?;
        file.write_all(&body)?;
        drop(file);
        self.remember(character_id, chat_id, Arc::clone(index));
        Ok(())
    }

    /// 已持有 `Arc` 的写入：落盘时顺手把同一份索引留在缓存里，写完不必再读一次。
    pub fn save_shared(
        &self,
        character_id: &str,
        chat_id: &str,
        index: Arc<VectorIndex>,
    ) -> Result<(), ServiceError> {
        self.save(character_id, chat_id, &index)?;
        self.remember(character_id, chat_id, index);
        Ok(())
    }

    pub fn clear(&self, character_id: &str, chat_id: &str) -> Result<(), ServiceError> {
        let path = self.index_path(character_id, chat_id);
        if path.exists() {
            fs::remove_file(path)?;
        }
        self.forget(character_id, chat_id);
        Ok(())
    }

    /// 删除某个命名空间下的全部索引。群聊删除时必须走这里：
    /// 只删单个 chat 会留下同群其他会话，只删群定义会让旧向量继续可搜。
    pub fn clear_namespace(&self, namespace: &str) -> Result<(), ServiceError> {
        let path = self.root.join(safe_id(namespace));
        if path.exists() {
            fs::remove_dir_all(path)?;
        }
        self.forget_namespace(namespace);
        Ok(())
    }

    /// 以 `id` 为键覆盖同一条记忆，避免重复索引同一句。
    pub fn upsert(
        &self,
        character_id: &str,
        chat_id: &str,
        model: &str,
        entries: Vec<VectorEntry>,
    ) -> Result<VectorIndex, ServiceError> {
        let mut shared = self.take(character_id, chat_id)?;
        let index = Arc::make_mut(&mut shared);
        index.model = model.to_string();
        for entry in entries {
            if let Some(existing) = index.entries.iter_mut().find(|e| e.id == entry.id) {
                *existing = entry;
            } else {
                index.entries.push(entry);
            }
        }
        let snapshot = index.clone();
        self.save_shared(character_id, chat_id, shared)?;
        Ok(snapshot)
    }

    pub fn search(
        &self,
        character_id: &str,
        chat_id: &str,
        query: &[f32],
        top_k: usize,
    ) -> Result<Vec<VectorHit>, ServiceError> {
        let index = self.shared(character_id, chat_id)?;
        Ok(search_index(&index, query, top_k))
    }

    /// 同 `search`，但额外返回因向量维度不一致被跳过的条目数。换了 embedding
    /// 模型/来源（例如从本地哈希兜底切到远程模型）后旧索引维度会对不上，上层
    /// 据此提示用户需要重建向量索引，而不是静默召回为空。
    pub fn search_with_skipped(
        &self,
        character_id: &str,
        chat_id: &str,
        query: &[f32],
        top_k: usize,
    ) -> Result<(Vec<VectorHit>, usize), ServiceError> {
        let index = self.shared(character_id, chat_id)?;
        let skipped = index
            .entries
            .iter()
            .filter(|entry| entry.vector.len() != query.len())
            .count();
        Ok((search_index(&index, query, top_k), skipped))
    }

    pub fn status(
        &self,
        character_id: &str,
        chat_id: &str,
    ) -> Result<(usize, String), ServiceError> {
        let index = self.shared(character_id, chat_id)?;
        Ok((index.entries.len(), index.model.clone()))
    }
}

pub fn search_index(index: &VectorIndex, query: &[f32], top_k: usize) -> Vec<VectorHit> {
    let top_k = top_k.max(1);
    if query.is_empty() || index.entries.is_empty() {
        return Vec::new();
    }
    let query_norm = query.iter().map(|v| v * v).sum::<f32>().sqrt();
    if query_norm <= 0.0 {
        return Vec::new();
    }
    // 只对 (分数, 下标) 打分，选出 top_k 之后才 clone 真正要返回的文本与
    // metadata；旧实现给所有 score > 0 的条目都 clone 一份再截断，索引大时
    // 一次召回会白白复制几千条文本。
    let mut scored: Vec<(f32, usize)> = index
        .entries
        .iter()
        .enumerate()
        .filter_map(|(position, entry)| {
            if entry.vector.len() != query.len() {
                return None;
            }
            let score = cosine_with_query_norm(&entry.vector, query, query_norm);
            (score > 0.0).then_some((score, position))
        })
        .collect();
    let keep = top_k.min(scored.len());
    if keep == 0 {
        return Vec::new();
    }
    let by_score = |a: &(f32, usize), b: &(f32, usize)| a.0.total_cmp(&b.0);
    let split = scored.len() - keep;
    if split > 0 {
        scored.select_nth_unstable_by(split, by_score);
        scored.drain(..split);
    }
    scored.sort_unstable_by(|a, b| by_score(b, a));
    scored
        .into_iter()
        .map(|(score, position)| {
            let entry = &index.entries[position];
            VectorHit {
                id: entry.id.clone(),
                text: entry.text.clone(),
                score,
                metadata: entry.metadata.clone(),
            }
        })
        .collect()
}

/// 已知查询向量范数时的余弦：省掉对查询的重复平方和。
fn cosine_with_query_norm(a: &[f32], b: &[f32], query_norm: f32) -> f32 {
    let mut dot = 0.0;
    let mut na = 0.0;
    for (x, y) in a.iter().zip(b.iter()) {
        dot += x * y;
        na += x * x;
    }
    if na <= 0.0 {
        return 0.0;
    }
    dot / (na.sqrt() * query_norm)
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let mut dot = 0.0;
    let mut na = 0.0;
    let mut nb = 0.0;
    for (x, y) in a.iter().zip(b.iter()) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na <= 0.0 || nb <= 0.0 {
        return 0.0;
    }
    dot / (na.sqrt() * nb.sqrt())
}

/// 把长消息切成可索引的小段；保留段落边界，超长段再按字符切。
pub fn chunk_text(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(32);
    let mut chunks = Vec::new();
    for paragraph in text.split('\n') {
        let paragraph = paragraph.trim();
        if paragraph.is_empty() {
            continue;
        }
        if paragraph.chars().count() <= max_chars {
            chunks.push(paragraph.to_string());
            continue;
        }
        let mut current = String::new();
        // 用计数器而不是每 push 一个字符就 `current.chars().count()` 重数整段：
        // 旧写法对长段落是 O(段落长度²)，而自动向量索引每轮都会跑这个函数。
        let mut current_chars = 0usize;
        for ch in paragraph.chars() {
            current.push(ch);
            current_chars += 1;
            if current_chars >= max_chars {
                chunks.push(current.trim().to_string());
                current.clear();
                current_chars = 0;
            }
        }
        if !current.trim().is_empty() {
            chunks.push(current.trim().to_string());
        }
    }
    chunks
}

fn safe_id(input: &str) -> String {
    // 已经不包含危险字符、长度合规的 ID 原样保留，避免影响现有数据路径；
    // 一旦发生字符替换、裁剪或空白变化，就追加输入原文的稳定哈希，防止
    // "a/b"、"a b"、"ab" 这类不同 ID 被清洗到同一个目录或文件。
    let bytes = input.as_bytes();
    let is_plain = !input.is_empty()
        && bytes.len() <= 64
        && input
            .chars()
            .all(|ch| ch.is_alphanumeric() || ch == '-' || ch == '_')
        && input != "."
        && input != "..";
    if is_plain {
        return input.to_string();
    }

    let trimmed = input.trim();
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if ch.is_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else if ch == ' ' {
            out.push('_');
        }
    }
    // `String::truncate` 要求字节位置落在字符边界上：CJK 字符算 alphanumeric，
    // 长中文 id 直接 truncate(64) 可能停在多字节字符中间而 panic。
    if out.len() > 64 {
        let mut cut = 64;
        while cut > 0 && !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
    }
    let trimmed_out = out.trim_matches('_').to_string();
    let prefix = if trimmed_out.is_empty() {
        "id"
    } else {
        trimmed_out.as_str()
    };
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{prefix}-{hash:016x}")
}

#[cfg(test)]
mod safe_id_tests {
    use super::safe_id;

    #[test]
    fn plain_ids_stay_stable() {
        assert_eq!(safe_id("chat_123"), "chat_123");
        assert_eq!(safe_id("group-abc"), "group-abc");
        assert_eq!(safe_id("角色一"), "角色一");
    }

    #[test]
    fn sanitized_ids_do_not_collide() {
        let slash = safe_id("a/b");
        let space = safe_id("a b");
        let plain = safe_id("ab");
        assert_ne!(slash, space);
        assert_ne!(slash, plain);
        assert_ne!(space, plain);
        assert_ne!(slash, safe_id("a_b"));
    }

    #[test]
    fn long_and_empty_ids_remain_safe_path_components() {
        let long = safe_id(&"x".repeat(100));
        assert!(long.len() <= 81);
        assert!(!long.contains('/'));
        let empty = safe_id("");
        assert!(!empty.is_empty());
        assert_ne!(empty, ".");
        assert_ne!(empty, "..");
    }
}
