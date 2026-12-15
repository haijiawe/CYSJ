//! 聊天正文的常驻检索索引。
//!
//! 真源仍然是 `chats/*.jsonl`，这里只缓存“已经解析好的正文”，用文件
//! 修改时间 + 长度做版本戳：戳没变就直接复用语料，变了才重新解析。
//! 这样 `chat.search` 从“每次把几百个 JSONL 全量 parse 一遍”变成
//! “每个文件一次 stat + 一次内存扫描”。
//!
//! 不引入 SQLite / FTS5 的原因：数据规模在几十 MB 这一档，中文也没有
//! 天然的词边界，分词器带来的复杂度比收益大。等实测 P95 超过阈值再上
//! 外部索引，别先为一个还没出现的规模写一堆迁移代码。

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use super::{ChatFile, ChatSearchHit, clip_snippet};

/// 缓存正文的总字符预算。超过后按最近使用时间淘汰，避免长跑进程吃满内存。
const CACHE_BUDGET_CHARS: usize = 48 * 1024 * 1024;

/// 缓存的失效戳。文件模式是 (mtime, 长度)，消息库模式是 (版本号, 条数)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Stamp {
    stamp: u64,
    len: u64,
}

impl Stamp {
    pub(super) fn new(stamp: u64, len: u64) -> Self {
        Self { stamp, len }
    }

    /// 文件模式的戳：mtime 精确到毫秒，再加长度兜住「同一毫秒内改短又改长」。
    pub(super) fn of_file(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or(0);
        Some(Self {
            stamp: mtime_ms,
            len: meta.len(),
        })
    }
}

#[derive(Debug, Clone)]
pub(super) struct ChatRef {
    pub kind: &'static str,
    pub character_id: Option<String>,
    pub group_id: Option<String>,
    pub chat_id: String,
    pub owner_name: String,
    pub updated_at_ms: u64,
}

#[derive(Debug)]
struct CachedMessage {
    index: usize,
    text: String,
}

#[derive(Debug)]
struct CachedChat {
    stamp: Stamp,
    last_used: u64,
    kind: &'static str,
    character_id: Option<String>,
    group_id: Option<String>,
    chat_id: String,
    title: String,
    owner_name: String,
    updated_at_ms: u64,
    hidden: bool,
    messages: Vec<CachedMessage>,
    chars: usize,
}

#[derive(Debug, Default)]
pub(super) struct ChatTextCache {
    /// 键是「存储位置」而不是磁盘路径：JSONL 模式用文件路径，消息库模式用
    /// `character/<角色>/<会话>` 这种逻辑键，两种模式共用同一份缓存。
    entries: HashMap<String, CachedChat>,
    clock: u64,
    chars: usize,
}

impl ChatTextCache {
    /// `load` 只在戳变了的时候才会被调用：拿到旧缓存就直接比对正文。
    pub(super) fn search(
        &mut self,
        key: &str,
        stamp: Stamp,
        load: impl FnOnce() -> Option<ChatFile>,
        query: &str,
        owner: ChatRef,
    ) -> Option<ChatSearchHit> {
        self.clock += 1;
        let clock = self.clock;
        let needs_reload = self
            .entries
            .get(key)
            .map(|entry| entry.stamp != stamp)
            .unwrap_or(true);
        if needs_reload {
            let chat = load()?;
            let hidden = chat.settings().hidden;
            let title = super::chat_title(&chat.header, &owner.chat_id);
            let mut messages = Vec::new();
            let mut chars = 0usize;
            for (index, message) in chat.messages.iter().enumerate() {
                let text = message.active_text();
                if text.trim().is_empty() {
                    continue;
                }
                chars += text.chars().count();
                messages.push(CachedMessage {
                    index,
                    text: text.to_string(),
                });
            }
            let entry = CachedChat {
                stamp,
                last_used: clock,
                kind: owner.kind,
                character_id: owner.character_id.clone(),
                group_id: owner.group_id.clone(),
                chat_id: owner.chat_id.clone(),
                title,
                owner_name: owner.owner_name.clone(),
                updated_at_ms: owner.updated_at_ms,
                hidden,
                messages,
                chars,
            };
            if let Some(old) = self.entries.insert(key.to_string(), entry) {
                self.chars = self.chars.saturating_sub(old.chars);
            }
            self.chars += chars;
            self.evict();
        }
        let entry = self.entries.get_mut(key)?;
        entry.last_used = clock;
        entry.updated_at_ms = owner.updated_at_ms;
        if entry.hidden {
            return None;
        }
        let query = query.to_lowercase();
        let mut matched = 0usize;
        let mut message_index = 0usize;
        let mut snippet = String::new();
        for message in &entry.messages {
            if contains_fold(message.text.as_bytes(), query.as_bytes()) {
                matched += 1;
                message_index = message.index;
                if snippet.is_empty() {
                    snippet = clip_snippet(&message.text);
                }
            }
        }
        if matched == 0 {
            return None;
        }
        Some(ChatSearchHit {
            kind: entry.kind.to_string(),
            character_id: entry.character_id.clone(),
            group_id: entry.group_id.clone(),
            chat_id: entry.chat_id.clone(),
            title: entry.title.clone(),
            owner_name: entry.owner_name.clone(),
            message_index,
            matched_messages: matched,
            snippet,
            updated_at_ms: entry.updated_at_ms,
        })
    }

    /// 按最近使用时间淘汰到预算以内。刚写入的条目 `last_used` 最新，不会被自己挤掉。
    fn evict(&mut self) {
        while self.chars > CACHE_BUDGET_CHARS && self.entries.len() > 1 {
            let Some(victim) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(path, _)| path.clone())
            else {
                return;
            };
            if let Some(old) = self.entries.remove(&victim) {
                self.chars = self.chars.saturating_sub(old.chars);
            }
        }
    }

    /// 供测试和诊断：当前缓存了多少个会话、多少字符。
    pub(super) fn stats(&self) -> (usize, usize) {
        (self.entries.len(), self.chars)
    }
}

/// 大小写不敏感的字节包含判断。查询串已经小写化，这里只折叠 ASCII；
/// 中文没有大小写，按字节原样比较即可。按字节扫描意味着可能从半个
/// UTF-8 字符处开始比较，但那种位置不可能与完整查询串相等，不影响结果。
fn contains_fold(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if needle.len() > haystack.len() {
        return false;
    }
    let first = needle[0];
    let last = haystack.len() - needle.len();
    let mut start = 0usize;
    while start <= last {
        if fold(haystack[start]) == first
            && haystack[start..start + needle.len()]
                .iter()
                .zip(needle)
                .all(|(left, right)| fold(*left) == *right)
        {
            return true;
        }
        start += 1;
    }
    false
}

fn fold(byte: u8) -> u8 {
    if byte.is_ascii_uppercase() {
        byte + 32
    } else {
        byte
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_fold_matches_ascii_and_cjk() {
        assert!(contains_fold(b"Hello World", b"hello"));
        assert!(contains_fold("北境的灵根".as_bytes(), "灵根".as_bytes()));
        assert!(!contains_fold("北境的灵根".as_bytes(), "丹房".as_bytes()));
        assert!(!contains_fold(b"abc", b"abcd"));
    }
}
