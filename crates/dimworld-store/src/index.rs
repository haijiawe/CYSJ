//! 可重建的 SQLite/FTS5 聊天索引。
//!
//! JSONL 仍是真源；索引只是搜索/最近会话的加速层。索引缺失、SQLite 打不开、
//! FTS5 不可用时，调用方会回退到原来的文件扫描。每次搜索前按文件
//! mtime（纳秒）/size 做增量同步，所以外部手工改 JSONL 也能被捡回来。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use dimworld_domain::ChatFile;

use super::{ChatSearchHit, Store, StoreError, chat_title, clip_snippet, read_chat_file};

const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;

CREATE TABLE IF NOT EXISTS chats (
    kind TEXT NOT NULL,
    owner_id TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    title TEXT NOT NULL,
    owner_name TEXT NOT NULL,
    hidden INTEGER NOT NULL DEFAULT 0,
    updated_at_ms INTEGER NOT NULL DEFAULT 0,
    mtime_ms INTEGER NOT NULL DEFAULT 0,
    size INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (kind, owner_id, chat_id)
);

CREATE TABLE IF NOT EXISTS messages (
    kind TEXT NOT NULL,
    owner_id TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    idx INTEGER NOT NULL,
    text TEXT NOT NULL,
    PRIMARY KEY (kind, owner_id, chat_id, idx)
);

-- trigram FTS 只支持 >=3 字；中文两字查询走这张二元组表，
-- 避免 LOWER(text) LIKE '%xx%' 全表扫描。只索引含汉字的相邻两字。
CREATE TABLE IF NOT EXISTS message_bigrams (
    kind TEXT NOT NULL,
    owner_id TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    idx INTEGER NOT NULL,
    bigram TEXT NOT NULL,
    PRIMARY KEY (kind, owner_id, chat_id, idx, bigram)
);
CREATE INDEX IF NOT EXISTS message_bigrams_lookup ON message_bigrams(bigram);

-- 1–2 字查询的会话级候选表。只保存每个会话去重后的单字/相邻二字，
-- 先缩小到候选会话，再在候选会话的消息里做一次 LIKE 校验；比全库
-- 扫描所有消息便宜，也避免把英文长文按位置拆成海量二元组行。
CREATE TABLE IF NOT EXISTS chat_grams (
    kind TEXT NOT NULL,
    owner_id TEXT NOT NULL,
    chat_id TEXT NOT NULL,
    gram TEXT NOT NULL,
    PRIMARY KEY (kind, owner_id, chat_id, gram)
);
CREATE INDEX IF NOT EXISTS chat_grams_lookup ON chat_grams(gram);

CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
    text,
    kind UNINDEXED,
    owner_id UNINDEXED,
    chat_id UNINDEXED,
    idx UNINDEXED,
    tokenize = 'trigram'
);
"#;

pub(super) struct ChatIndex {
    conn: Mutex<Option<Connection>>,
    /// 最近一次完整同步时间。没有写入时，短时间内重复搜索/最近列表
    /// 不必再遍历全部角色和会话；外部手改文件最多滞后一个间隔。
    last_sync: Mutex<Option<Instant>>,
    /// Store 的写路径在落盘后置位；下一次 sync 必须越过 TTL 立即执行。
    dirty: AtomicBool,
}

impl std::fmt::Debug for ChatIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatIndex").finish_non_exhaustive()
    }
}

#[derive(Debug)]
struct Entry {
    kind: &'static str,
    owner_id: String,
    owner_name: String,
    chat_id: String,
    path: PathBuf,
    mtime_ms: u64,
    size: u64,
}

type Key = (String, String, String);

impl ChatIndex {
    pub(super) fn open(path: &Path) -> Result<Self, StoreError> {
        let conn = Connection::open(path)?;
        // 同一 data 目录可能被多个进程打开（本地调试常见）；WAL 允许并发，
        // 但首次建表/写入仍可能短暂撞锁，给 SQLite 一点等待时间。
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute_batch(SCHEMA)?;
        migrate_bigram_index(&conn)?;
        migrate_chat_gram_index(&conn)?;
        Ok(Self {
            conn: Mutex::new(Some(conn)),
            last_sync: Mutex::new(None),
            dirty: AtomicBool::new(true),
        })
    }

    /// Store 的写路径在落盘后调用；下一次搜索会立即做一次增量同步。
    pub(super) fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Release);
    }

    /// 备份/恢复前关闭连接；Windows 上打开中的 SQLite 文件不能被删除。
    pub(super) fn close(&self) -> Result<(), StoreError> {
        let mut guard = self.lock()?;
        guard.take();
        Ok(())
    }

    /// 恢复完成后重新打开索引；失败时保持关闭，搜索会回退文件扫描。
    pub(super) fn reopen(&self, path: &Path) -> Result<(), StoreError> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute_batch(SCHEMA)?;
        migrate_bigram_index(&conn)?;
        migrate_chat_gram_index(&conn)?;
        let mut guard = self.lock()?;
        *guard = Some(conn);
        if let Ok(mut last) = self.last_sync.lock() {
            *last = None;
        }
        self.dirty.store(true, Ordering::Release);
        Ok(())
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Option<Connection>>, StoreError> {
        self.conn
            .lock()
            .map_err(|_| StoreError::Card("SQLite 索引锁已中毒".into()))
    }

    fn connection(guard: &mut Option<Connection>) -> Result<&mut Connection, StoreError> {
        guard
            .as_mut()
            .ok_or_else(|| StoreError::Card("SQLite 索引已关闭".into()))
    }

    pub(super) fn search(
        &self,
        store: &Store,
        query: &str,
        limit: usize,
    ) -> Result<Vec<ChatSearchHit>, StoreError> {
        self.sync(store)?;
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let limit = limit.clamp(1, 100) as i64;
        let mut guard = self.lock()?;
        let conn = Self::connection(&mut guard)?;
        let mut hits = if query.chars().count() >= 3 {
            let fts_query = format!("\"{}\"", query.replace('"', "\"\""));
            let mut stmt = conn.prepare(
                "SELECT c.kind, c.owner_id, c.chat_id, c.title, c.owner_name,
                        COUNT(*), COALESCE(MAX(messages_fts.idx), 0), c.updated_at_ms
                 FROM messages_fts
                 JOIN chats c ON c.kind = messages_fts.kind
                              AND c.owner_id = messages_fts.owner_id
                              AND c.chat_id = messages_fts.chat_id
                 WHERE messages_fts MATCH ?1 AND c.hidden = 0
                 GROUP BY c.kind, c.owner_id, c.chat_id
                 ORDER BY c.updated_at_ms DESC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![fts_query, limit], row_to_hit)?;
            collect_rows(rows)?
        } else if is_two_cjk_query(&query) {
            let mut stmt = conn.prepare(
                "SELECT c.kind, c.owner_id, c.chat_id, c.title, c.owner_name,
                        COUNT(*), COALESCE(MAX(b.idx), 0), c.updated_at_ms
                 FROM message_bigrams b
                 JOIN chats c ON c.kind = b.kind
                              AND c.owner_id = b.owner_id
                              AND c.chat_id = b.chat_id
                 WHERE c.hidden = 0 AND b.bigram = ?1
                 GROUP BY c.kind, c.owner_id, c.chat_id
                 ORDER BY c.updated_at_ms DESC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![query, limit], row_to_hit)?;
            collect_rows(rows)?
        } else {
            // 1–2 字且不是两字汉字：先按会话级 gram 表缩到候选会话，
            // 再在候选会话的消息里校验。避免 LOWER(m.text) 全库扫描。
            let pattern = format!("%{}%", escape_like(&query));
            let mut stmt = conn.prepare(
                "SELECT c.kind, c.owner_id, c.chat_id, c.title, c.owner_name,
                        COUNT(*), COALESCE(MAX(m.idx), 0), c.updated_at_ms
                 FROM chat_grams g
                 JOIN chats c ON c.kind = g.kind
                              AND c.owner_id = g.owner_id
                              AND c.chat_id = g.chat_id
                 JOIN messages m ON m.kind = g.kind
                              AND m.owner_id = g.owner_id
                              AND m.chat_id = g.chat_id
                 WHERE c.hidden = 0 AND g.gram = ?1
                   AND LOWER(m.text) LIKE ?2 ESCAPE '\\'
                 GROUP BY c.kind, c.owner_id, c.chat_id
                 ORDER BY c.updated_at_ms DESC
                 LIMIT ?3",
            )?;
            let rows = stmt.query_map(params![query, pattern, limit], row_to_hit)?;
            collect_rows(rows)?
        };
        hydrate_search_snippets(conn, &mut hits)?;
        Ok(hits)
    }

    pub(super) fn recent(
        &self,
        store: &Store,
        limit: usize,
    ) -> Result<Vec<ChatSearchHit>, StoreError> {
        self.sync(store)?;
        let limit = limit.clamp(1, 100) as i64;
        let guard = self.lock()?;
        let conn = guard
            .as_ref()
            .ok_or_else(|| StoreError::Card("SQLite 索引已关闭".into()))?;
        let mut stmt = conn.prepare(
            "SELECT kind, owner_id, chat_id, title, owner_name, hidden, updated_at_ms
             FROM chats
             WHERE hidden = 0
             ORDER BY updated_at_ms DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit], |row| {
            let kind: String = row.get(0)?;
            let owner_id: String = row.get(1)?;
            let chat_id: String = row.get(2)?;
            let title: String = row.get(3)?;
            let owner_name: String = row.get(4)?;
            let updated_at_ms: i64 = row.get(6)?;
            let hit = ChatSearchHit {
                kind,
                character_id: None,
                group_id: None,
                chat_id,
                title,
                owner_name,
                message_index: 0,
                matched_messages: 0,
                snippet: String::new(),
                updated_at_ms: updated_at_ms.max(0) as u64,
            };
            Ok(hit_with_owner(hit, &owner_id))
        })?;
        let mut hits = collect_rows(rows)?;
        drop(stmt);
        hydrate_recent_last_messages(conn, &mut hits)?;
        Ok(hits)
    }

    pub(super) fn rebuild(&self, store: &Store) -> Result<(), StoreError> {
        {
            let conn = self.lock()?;
            conn.execute_batch("DELETE FROM messages_fts; DELETE FROM messages; DELETE FROM chats;")?;
        }
        self.sync(store)
    }

    fn sync(&self, store: &Store) -> Result<(), StoreError> {
        let current = current_entries(store)?;
        let existing = {
            let conn = self.lock()?;
            let mut stmt = conn.prepare("SELECT kind, owner_id, chat_id, mtime_ms, size FROM chats")?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    (row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?),
                    (row.get::<_, i64>(3)? as u64, row.get::<_, i64>(4)? as u64),
                ))
            })?;
            let mut map = HashMap::new();
            for row in rows {
                let (key, stamp) = row?;
                map.insert(key, stamp);
            }
            map
        };

        let mut seen = HashSet::new();
        for entry in &current {
            let key = (entry.kind.to_string(), entry.owner_id.clone(), entry.chat_id.clone());
            seen.insert(key.clone());
            let changed = existing
                .get(&key)
                .is_none_or(|(mtime, size, owner_name)| {
                    *mtime != entry.mtime_ms
                        || *size != entry.size
                        || owner_name != &entry.owner_name
                });
            if changed {
                let chat = match read_chat_file(&entry.path) {
                    Ok(chat) => chat,
                    Err(StoreError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => {
                        continue;
                    }
                    Err(err) => {
                        // 单个损坏/暂时不可读的聊天不应让整个搜索或最近列表回退失败。
                        // 保留旧索引条目，等文件修复后 mtime/size 变化会再次触发同步。
                        tracing::warn!(
                            path = %entry.path.display(),
                            kind = %entry.kind,
                            error = %err,
                            "同步聊天索引时跳过不可读文件"
                        );
                        continue;
                    }
                };
                let mut guard = self.lock()?;
                let conn = Self::connection(&mut guard)?;
                upsert_chat(conn, entry, &chat)?;
            }
        }

        let stale: Vec<Key> = existing
            .keys()
            .filter(|key| !seen.contains(*key))
            .cloned()
            .collect();
        if !stale.is_empty() {
            let mut guard = self.lock()?;
            let conn = Self::connection(&mut guard)?;
            let tx = conn.transaction()?;
            for key in stale {
                delete_key(&tx, &key)?;
            }
            tx.commit()?;
        }
        Ok(())
    }
}

fn collect_rows<T>(rows: T) -> Result<Vec<ChatSearchHit>, StoreError>
where
    T: Iterator<Item = rusqlite::Result<ChatSearchHit>>,
{
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

fn row_to_hit(row: &rusqlite::Row<'_>) -> rusqlite::Result<ChatSearchHit> {
    let kind: String = row.get(0)?;
    let owner_id: String = row.get(1)?;
    let chat_id: String = row.get(2)?;
    let title: String = row.get(3)?;
    let owner_name: String = row.get(4)?;
    let matched: i64 = row.get(5)?;
    let index: i64 = row.get(6)?;
    let updated_at_ms: i64 = row.get(7)?;
    let hit = ChatSearchHit {
        kind,
        character_id: None,
        group_id: None,
        chat_id,
        title,
        owner_name,
        message_index: index.max(0) as usize,
        matched_messages: matched.max(0) as usize,
        snippet: String::new(),
        updated_at_ms: updated_at_ms.max(0) as u64,
    };
    Ok(hit_with_owner(hit, &owner_id))
}

fn hit_with_owner(mut hit: ChatSearchHit, owner_id: &str) -> ChatSearchHit {
    if hit.kind == "group" {
        hit.group_id = Some(owner_id.to_string());
    } else {
        hit.character_id = Some(owner_id.to_string());
    }
    hit
}

fn current_entries(store: &Store) -> Result<Vec<Entry>, StoreError> {
    let mut out = Vec::new();
    for card in store.list_characters()? {
        for chat_id in store.list_chats(&card.id)? {
            let path = store.chat_path(&card.id, &chat_id);
            let Some((mtime_ms, size)) = file_stamp(&path) else {
                continue;
            };
            out.push(Entry {
                kind: "character",
                owner_id: card.id.clone(),
                owner_name: card.name.clone(),
                chat_id,
                path,
                mtime_ms,
                size,
            });
        }
    }
    for group in store.list_groups()? {
        for chat_id in store.list_group_chats(&group.id)? {
            let path = store.group_chat_path(&group.id, &chat_id);
            let Some((mtime_ms, size)) = file_stamp(&path) else {
                continue;
            };
            out.push(Entry {
                kind: "group",
                owner_id: group.id.clone(),
                owner_name: group.name.clone(),
                chat_id,
                path,
                mtime_ms,
                size,
            });
        }
    }
    Ok(out)
}

fn file_stamp(path: &Path) -> Option<(u64, u64)> {
    let metadata = std::fs::metadata(path).ok()?;
    // 用纳秒而不是毫秒：同一毫秒内等长的两次写入（尤其测试和脚本）原先会
    // 被判成“没变化”，搜索索引就会一直停在旧内容。
    let mtime_ns = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    Some((mtime_ns, metadata.len()))
}

fn upsert_chat(conn: &mut Connection, entry: &Entry, chat: &ChatFile) -> Result<(), StoreError> {
    let tx = conn.transaction()?;
    let key = (
        entry.kind.to_string(),
        entry.owner_id.clone(),
        entry.chat_id.clone(),
    );
    delete_key(&tx, &key)?;
    tx.execute(
        "INSERT INTO chats(kind, owner_id, chat_id, title, owner_name, hidden, updated_at_ms, mtime_ms, size)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            entry.kind,
            entry.owner_id,
            entry.chat_id,
            chat_title(&chat.header, &entry.chat_id),
            entry.owner_name,
            chat.settings().hidden as i64,
            entry.mtime_ms as i64,
            entry.mtime_ms as i64,
            entry.size as i64,
        ],
    )?;
    let mut bigram_stmt = tx.prepare(
        "INSERT OR IGNORE INTO message_bigrams(kind, owner_id, chat_id, idx, bigram)
         VALUES(?1, ?2, ?3, ?4, ?5)",
    )?;
    let mut short_grams: HashSet<String> = HashSet::new();
    for (idx, message) in chat.messages.iter().enumerate() {
        let text = message.active_text();
        if message.is_hidden() || text.trim().is_empty() {
            continue;
        }
        tx.execute(
            "INSERT INTO messages(kind, owner_id, chat_id, idx, text) VALUES(?1, ?2, ?3, ?4, ?5)",
            params![entry.kind, entry.owner_id, entry.chat_id, idx as i64, text],
        )?;
        tx.execute(
            "INSERT INTO messages_fts(text, kind, owner_id, chat_id, idx) VALUES(?1, ?2, ?3, ?4, ?5)",
            params![text, entry.kind, entry.owner_id, entry.chat_id, idx as i64],
        )?;
        for bigram in cjk_bigrams(text) {
            bigram_stmt.execute(params![
                entry.kind,
                entry.owner_id,
                entry.chat_id,
                idx as i64,
                bigram
            ])?;
        }
        let lowered: Vec<char> = text.to_lowercase().chars().collect();
        for ch in &lowered {
            short_grams.insert(ch.to_string());
        }
        for pair in lowered.windows(2) {
            short_grams.insert(pair.iter().copied().collect());
        }
    }
    drop(bigram_stmt);
    let mut gram_stmt = tx.prepare(
        "INSERT OR IGNORE INTO chat_grams(kind, owner_id, chat_id, gram)
         VALUES(?1, ?2, ?3, ?4)",
    )?;
    for gram in short_grams {
        gram_stmt.execute(params![entry.kind, entry.owner_id, entry.chat_id, gram])?;
    }
    drop(gram_stmt);
    tx.commit()?;
    Ok(())
}

fn delete_key(conn: &Connection, key: &Key) -> Result<(), StoreError> {
    conn.execute(
        "DELETE FROM messages_fts WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
        params![key.0, key.1, key.2],
    )?;
    conn.execute(
        "DELETE FROM messages WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
        params![key.0, key.1, key.2],
    )?;
    conn.execute(
        "DELETE FROM message_bigrams WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
        params![key.0, key.1, key.2],
    )?;
    conn.execute(
        "DELETE FROM chat_grams WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
        params![key.0, key.1, key.2],
    )?;
    conn.execute(
        "DELETE FROM chats WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
        params![key.0, key.1, key.2],
    )?;
    Ok(())
}

fn hit_owner(hit: &ChatSearchHit) -> &str {
    hit.character_id
        .as_deref()
        .or(hit.group_id.as_deref())
        .unwrap_or("")
}

/// 一次查询补齐所有命中的 snippet，避免每条命中再查一次 messages。
fn hydrate_search_snippets(
    conn: &Connection,
    hits: &mut [ChatSearchHit],
) -> Result<(), StoreError> {
    if hits.is_empty() {
        return Ok(());
    }
    let mut clauses = Vec::with_capacity(hits.len());
    let mut values = Vec::with_capacity(hits.len() * 4);
    for (slot, hit) in hits.iter().enumerate() {
        let base = slot * 4;
        clauses.push(format!(
            "(kind = ?{} AND owner_id = ?{} AND chat_id = ?{} AND idx = ?{})",
            base + 1,
            base + 2,
            base + 3,
            base + 4
        ));
        values.push(Value::Text(hit.kind.clone()));
        values.push(Value::Text(hit_owner(hit).to_string()));
        values.push(Value::Text(hit.chat_id.clone()));
        values.push(Value::Integer(hit.message_index as i64));
    }
    let sql = format!(
        "SELECT kind, owner_id, chat_id, idx, text FROM messages WHERE {}",
        clauses.join(" OR ")
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(values.iter()), |row| {
        Ok((
            (
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
            ),
            row.get::<_, String>(4)?,
        ))
    })?;
    let mut texts: HashMap<(String, String, String, i64), String> =
        HashMap::with_capacity(hits.len());
    for row in rows {
        let (key, text) = row?;
        texts.insert(key, text);
    }
    for hit in hits {
        let key = (
            hit.kind.clone(),
            hit_owner(hit).to_string(),
            hit.chat_id.clone(),
            hit.message_index as i64,
        );
        if let Some(text) = texts.remove(&key) {
            hit.snippet = clip_snippet(&text);
        }
    }
    Ok(())
}

/// 最近列表的最后一条消息也一次批量取回；100 个会话不再发 100 条 SQL。
fn hydrate_recent_last_messages(
    conn: &Connection,
    hits: &mut [ChatSearchHit],
) -> Result<(), StoreError> {
    if hits.is_empty() {
        return Ok(());
    }
    let mut clauses = Vec::with_capacity(hits.len());
    let mut values = Vec::with_capacity(hits.len() * 3);
    for (slot, hit) in hits.iter().enumerate() {
        let base = slot * 3;
        clauses.push(format!(
            "(kind = ?{} AND owner_id = ?{} AND chat_id = ?{})",
            base + 1,
            base + 2,
            base + 3
        ));
        values.push(Value::Text(hit.kind.clone()));
        values.push(Value::Text(hit_owner(hit).to_string()));
        values.push(Value::Text(hit.chat_id.clone()));
    }
    let sql = format!(
        "SELECT m.kind, m.owner_id, m.chat_id, m.idx, m.text
         FROM messages m
         JOIN (
             SELECT kind, owner_id, chat_id, MAX(idx) AS idx
             FROM messages
             WHERE {}
             GROUP BY kind, owner_id, chat_id
         ) latest
           ON m.kind = latest.kind
          AND m.owner_id = latest.owner_id
          AND m.chat_id = latest.chat_id
          AND m.idx = latest.idx",
        clauses.join(" OR ")
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(values.iter()), |row| {
        Ok((
            (
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ),
            (row.get::<_, i64>(3)?, row.get::<_, String>(4)?),
        ))
    })?;
    let mut latest: HashMap<(String, String, String), (usize, String)> =
        HashMap::with_capacity(hits.len());
    for row in rows {
        let (key, (idx, text)) = row?;
        latest.insert(key, (idx.max(0) as usize, text));
    }
    for hit in hits {
        let key = (
            hit.kind.clone(),
            hit_owner(hit).to_string(),
            hit.chat_id.clone(),
        );
        if let Some((index, text)) = latest.remove(&key) {
            hit.message_index = index;
            hit.snippet = clip_snippet(&text);
        }
    }
    Ok(())
}

fn is_cjk(ch: char) -> bool {
    matches!(ch,
        '\u{3400}'..='\u{4DBF}'
        | '\u{4E00}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}'
        | '\u{20000}'..='\u{2FA1F}'
    )
}

fn is_two_cjk_query(query: &str) -> bool {
    let mut chars = query.chars();
    matches!((chars.next(), chars.next(), chars.next()), (Some(a), Some(b), None) if is_cjk(a) && is_cjk(b))
}

/// 只保留相邻两个汉字；英文/数字短查询仍走 LIKE，避免把整本英文聊天
/// 拆成二元组塞进索引。
fn cjk_bigrams(text: &str) -> HashSet<String> {
    let chars: Vec<char> = text.to_lowercase().chars().collect();
    let mut out = HashSet::new();
    for pair in chars.windows(2) {
        if is_cjk(pair[0]) && is_cjk(pair[1]) {
            out.insert(pair.iter().copied().collect());
        }
    }
    out
}

fn migrate_bigram_index(conn: &Connection) -> Result<(), StoreError> {
    const VERSION: &str = "1";
    let current: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'bigrams'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if current.as_deref() == Some(VERSION) {
        return Ok(());
    }
    // 旧索引没有二元组表内容；索引本来就是可重建缓存，直接清空等下一次
    // sync 全量回填，避免两字查询漏掉历史消息。
    conn.execute_batch(
        "DELETE FROM messages_fts; DELETE FROM messages; DELETE FROM message_bigrams;
         DELETE FROM chat_grams; DELETE FROM chats;",
    )?;
    conn.execute(
        "INSERT OR REPLACE INTO meta(key, value) VALUES('bigrams', ?1)",
        params![VERSION],
    )?;
    Ok(())
}

fn migrate_chat_gram_index(conn: &Connection) -> Result<(), StoreError> {
    const VERSION: &str = "1";
    let current: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = 'chat_grams'", [], |row| {
            row.get(0)
        })
        .optional()?;
    if current.as_deref() == Some(VERSION) {
        return Ok(());
    }
    // chat_grams 是新增的会话级候选表，旧索引没有内容；整体清空后由下一次
    // sync 重建，避免单字/英文短查询漏掉历史消息。
    conn.execute_batch(
        "DELETE FROM messages_fts; DELETE FROM messages; DELETE FROM message_bigrams;
         DELETE FROM chat_grams; DELETE FROM chats;",
    )?;
    conn.execute(
        "INSERT OR REPLACE INTO meta(key, value) VALUES('chat_grams', ?1)",
        params![VERSION],
    )?;
    Ok(())
}

fn escape_like(query: &str) -> String {
    let mut out = String::with_capacity(query.len());
    for ch in query.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use dimworld_domain::{CharacterCard, ChatMessage};

    fn temp_store() -> (Store, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "troupe-index-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        let store = Store::new(&root).expect("create store");
        (store, root)
    }

    fn seed_card(store: &Store, id: &str, name: &str) {
        let card = CharacterCard {
            id: id.into(),
            name: name.into(),
            ..Default::default()
        };
        store.save_character_json(&card).unwrap();
    }

    fn seed_chat(store: &Store, character: &str, chat_id: &str, text: &str) {
        let mut chat = ChatFile::default();
        chat.messages.push(ChatMessage::user("U", text));
        store.save_chat(character, chat_id, &chat).unwrap();
    }

    #[test]
    fn short_query_falls_back_to_like_and_finds_chat() {
        let (store, root) = temp_store();
        seed_card(&store, "hero", "英雄");
        seed_chat(&store, "hero", "main", "我们去北境封锁线看看");

        let hits = store.search_chats("北境", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].chat_id, "main");
        assert!(hits[0].snippet.contains("北境"), "{:?}", hits[0].snippet);

        // 三个字走 FTS5 trigram，结果应与短查询一致。
        let hits = store.search_chats("北境封", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].chat_id, "main");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn one_and_two_char_non_cjk_queries_use_chat_gram_candidates() {
        let (store, root) = temp_store();
        seed_card(&store, "hero", "英雄");
        seed_chat(&store, "hero", "main", "北境 Moonlight over the pass");
        seed_chat(&store, "hero", "other", "南方的雨");

        let one = store.search_chats("北", 10).unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].chat_id, "main");
        assert!(one[0].snippet.contains('北'), "{:?}", one[0].snippet);

        let two = store.search_chats("mo", 10).unwrap();
        assert_eq!(two.len(), 1);
        assert_eq!(two[0].chat_id, "main");
        assert!(two[0].snippet.contains("Moonlight"), "{:?}", two[0].snippet);

        let index = store.index.as_ref().expect("index");
        let guard = index.conn.lock().unwrap();
        let conn = guard.as_ref().expect("open index");
        let chat_grams: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM chat_grams WHERE gram IN ('北', 'mo')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(chat_grams, 2, "单字和英文二字应写入会话级 gram 表");
        drop(guard);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn bad_chat_file_is_skipped_without_failing_search() {
        let (store, root) = temp_store();
        seed_card(&store, "hero", "英雄");
        seed_chat(&store, "hero", "good", "这是一条可搜索的北境消息");
        let bad = store.chat_path("hero", "damaged");
        fs::write(&bad, b"{not-json").unwrap();
        assert!(bad.exists());

        let hits = store.search_chats("北境", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].chat_id, "good");
        // 最近列表也不能因为一个坏文件整体失败。
        let recent = store.recent_chats(10).unwrap();
        assert!(recent.iter().any(|hit| hit.chat_id == "good"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn recent_list_returns_last_message_snippet() {
        let (store, root) = temp_store();
        seed_card(&store, "hero", "英雄");
        let mut chat = ChatFile::default();
        chat.messages.push(ChatMessage::user("U", "第一句"));
        chat.messages.push(ChatMessage::assistant("英雄", "最后一句"));
        store.save_chat("hero", "main", &chat).unwrap();

        let recent = store.recent_chats(10).unwrap();
        let hit = recent.iter().find(|hit| hit.chat_id == "main").unwrap();
        assert!(hit.snippet.contains("最后一句"), "{:?}", hit.snippet);
        assert_eq!(hit.message_index, 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn write_after_search_is_visible_immediately() {
        let (store, root) = temp_store();
        seed_card(&store, "hero", "英雄");
        seed_chat(&store, "hero", "main", "北境封锁线");
        assert_eq!(store.search_chats("北境", 10).unwrap().len(), 1);

        // 第二次搜索在 TTL 内；但 save_chat 会把索引标记为 dirty，
        // 必须立刻看到新会话，不能等索引同步间隔。
        seed_chat(&store, "hero", "second", "北境另一条消息");
        assert_eq!(store.search_chats("北境", 10).unwrap().len(), 2);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn external_edit_is_visible_after_sync_interval() {
        let (store, root) = temp_store();
        seed_card(&store, "hero", "英雄");
        seed_chat(&store, "hero", "main", "北境封锁线");
        assert_eq!(store.search_chats("北境", 10).unwrap().len(), 1);

        // 模拟外部编辑器改文件：不经过 Store::save_chat，因此不能依赖 dirty 标记。
        let path = store.chat_path("hero", "main");
        let raw = fs::read_to_string(&path).unwrap();
        fs::write(&path, raw.replace("北境", "南境")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(150));

        let hits = store.search_chats("南境", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].chat_id, "main");
        assert!(store.search_chats("北境", 10).unwrap().is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn deleting_chat_removes_it_from_index() {
        let (store, root) = temp_store();
        seed_card(&store, "hero", "英雄");
        seed_chat(&store, "hero", "main", "北境封锁线");
        assert_eq!(store.search_chats("北境", 10).unwrap().len(), 1);

        store.delete_chat("hero", "main").unwrap();
        assert!(store.search_chats("北境", 10).unwrap().is_empty());
        assert!(store.recent_chats(10).unwrap().is_empty());
        let _ = fs::remove_dir_all(root);
    }
}


