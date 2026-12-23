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

#[path = "memory_embedding.rs"]
mod embedding;
pub use embedding::*;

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
#[derive(Debug, Clone)]
pub struct VectorStore {
    root: PathBuf,
    cache: Arc<Mutex<Vec<CachedIndex>>>,
}

#[path = "memory_index_file.rs"]
mod index_file;
use index_file::*;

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

    fn remember_entry(
        &self,
        character: &str,
        chat: &str,
        stamp: (u128, u64),
        index: Arc<VectorIndex>,
    ) {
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

#[path = "memory_search.rs"]
mod search;
#[cfg(test)]
pub(crate) use embedding::hash_embed;
pub(crate) use search::safe_id;
pub use search::{chunk_text, cosine, search_index};

#[cfg(test)]
#[path = "memory_tests.rs"]
mod tests;
