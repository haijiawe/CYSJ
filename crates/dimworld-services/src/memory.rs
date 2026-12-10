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

/// 单槽索引缓存。
///
/// 生成每轮都要读一次索引来做向量召回，索引是几百 KB 到几 MB 的 JSON，
/// 反序列化是纯浪费。命中判据是「同一个 (角色, 会话) + 文件 mtime 和长度没变」，
/// 因此外部重建索引也能立刻失效。缓存只留最近一个会话，换会话自然淘汰。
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
    cache: Arc<Mutex<Option<CachedIndex>>>,
}

impl VectorStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            cache: Arc::new(Mutex::new(None)),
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

    fn cached(
        &self,
        character_id: &str,
        chat_id: &str,
        stamp: (u128, u64),
    ) -> Option<Arc<VectorIndex>> {
        let guard = self.cache.lock().ok()?;
        let hit = guard.as_ref()?;
        if hit.character == character_id && hit.chat == chat_id && hit.stamp == stamp {
            Some(Arc::clone(&hit.index))
        } else {
            None
        }
    }

    /// 把已读出的索引重新放回缓存（内容没有变化时用，免掉一次落盘）。
    pub fn remember(&self, character_id: &str, chat_id: &str, index: Arc<VectorIndex>) {
        let Some(stamp) = Self::stamp(&self.index_path(character_id, chat_id)) else {
            return;
        };
        if let Ok(mut guard) = self.cache.lock() {
            *guard = Some(CachedIndex {
                character: character_id.to_string(),
                chat: chat_id.to_string(),
                stamp,
                index,
            });
        }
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
        if let Ok(mut guard) = self.cache.lock() {
            *guard = Some(CachedIndex {
                character: character_id.to_string(),
                chat: chat_id.to_string(),
                stamp,
                index: Arc::clone(&index),
            });
        }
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
        if let Ok(mut guard) = self.cache.lock() {
            let hit = guard.as_ref().is_some_and(|hit| {
                hit.character == character_id && hit.chat == chat_id && hit.stamp == stamp
            });
            if hit && let Some(entry) = guard.take() {
                return Ok(entry.index);
            }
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
        if let Ok(mut guard) = self.cache.lock() {
            *guard = None;
        }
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
        if let Ok(mut guard) = self.cache.lock() {
            *guard = None;
        }
        Ok(())
    }

    /// 删除某个命名空间下的全部索引。群聊删除时必须走这里：
    /// 只删单个 chat 会留下同群其他会话，只删群定义会让旧向量继续可搜。
    pub fn clear_namespace(&self, namespace: &str) -> Result<(), ServiceError> {
        let path = self.root.join(safe_id(namespace));
        if path.exists() {
            fs::remove_dir_all(path)?;
        }
        if let Ok(mut guard) = self.cache.lock()
            && guard.as_ref().is_some_and(|hit| {
                hit.character == namespace || hit.character == safe_id(namespace)
            })
        {
            *guard = None;
        }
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
    let mut hits: Vec<VectorHit> = index
        .entries
        .iter()
        .filter_map(|entry| {
            if entry.vector.len() != query.len() {
                return None;
            }
            let score = cosine(&entry.vector, query);
            if score <= 0.0 {
                return None;
            }
            Some(VectorHit {
                id: entry.id.clone(),
                text: entry.text.clone(),
                score,
                metadata: entry.metadata.clone(),
            })
        })
        .collect();
    hits.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hits.truncate(top_k.max(1));
    hits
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
        for ch in paragraph.chars() {
            current.push(ch);
            if current.chars().count() >= max_chars {
                chunks.push(current.trim().to_string());
                current.clear();
            }
        }
        if !current.trim().is_empty() {
            chunks.push(current.trim().to_string());
        }
    }
    chunks
}

fn safe_id(input: &str) -> String {
    let trimmed = input.trim();
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if ch.is_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else if ch == ' ' {
            out.push('_');
        }
    }
    out.truncate(64);
    out.trim_matches('_').to_string()
}
