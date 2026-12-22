//! 消息正文的 SQLite 存储。
//!
//! 为什么要有它：会话长到几万条以后，JSONL 的「整份读 + 整份重写」成了硬上限。
//! 实测 13.7 MB（5 万条）时读一次 608 ms、改一条 903 ms，而纯磁盘读只要 9 ms——
//! 时间全花在反复 parse/序列化整份文件上。消息进库之后，改一条是单行 UPDATE，
//! 按 id 找一个走唯一索引，都是一次 B 树查找的量级。
//!
//! 两个关键设计（都是被百万条实测逼出来的）：
//!
//! 1. **顺序键与对外下标分离**。`seq` 永久递增、删了也不动；对外仍然是 0 起连续
//!    下标。删中间一条只打墓碑，不搬后面的行——否则百万条时要 UPDATE 一百万行，
//!    实测 22.5 秒。
//! 2. **墓碑只在必要时才计入**。`chat_meta.tombstones` 为 0 时 `seq` 就等于对外
//!    下标，读路径直接按主键定位；一旦有墓碑，读取才改用 `ORDER BY seq OFFSET` /
//!    `COUNT(*)` 算排名。
//!
//! 边界（刻意保持）：
//! - 这里只存「消息正文 + header」，不碰角色卡、世界书、预设；
//! - `ChatFile` 仍是上层唯一的数据形状，接口契约不变；
//! - JSONL 变成导入/导出的交换格式，不再是每次写入都要重写的真源；
//! - 消息整条以 JSON 存 `message` 列，domain 里加字段不用改 schema。

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use dimworld_domain::{ChatFile, ChatMessage};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use crate::StoreError;

/// 会话类型：角色单聊和群聊各占一个命名空间。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatKind {
    Character,
    Group,
}

impl ChatKind {
    fn as_str(self) -> &'static str {
        match self {
            ChatKind::Character => "character",
            ChatKind::Group => "group",
        }
    }
}

/// 回滚时一次删多少行。分批发删是为了别把 WAL 撑成几个 G，也避免单事务
/// 崩在中途时留下半截。
const TRUNCATE_BATCH: usize = 50_000;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS chat_meta (
    kind          TEXT    NOT NULL,
    owner_id      TEXT    NOT NULL,
    chat_id       TEXT    NOT NULL,
    header        TEXT    NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    -- 会话里有没有墓碑（删中间一条留下的空洞）。没有时 seq 就等于对外的
    -- 下标，读路径可以直接按主键定位；有了才需要算排名。
    tombstones    INTEGER NOT NULL DEFAULT 0,
    -- 每写一次 +1。搜索缓存拿它当版本戳，比文件的 mtime+长度更准：
    -- 同一毫秒内连写两次也不会漏掉失效。
    revision      INTEGER NOT NULL DEFAULT 0,
    -- 未删除的条数。`COUNT(*)` 在 WITHOUT ROWID 表上要扫完整个会话
    -- （40 万条实测 9 秒），所以改成写路径维护、读路径直接取。
    message_count INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (kind, owner_id, chat_id)
);
CREATE TABLE IF NOT EXISTS messages (
    kind     TEXT    NOT NULL,
    owner_id TEXT    NOT NULL,
    chat_id  TEXT    NOT NULL,
    -- 永久递增的顺序键。删中间一条只打墓碑、不搬后面的行。
    seq      INTEGER NOT NULL,
    id       TEXT    NOT NULL,
    message  TEXT    NOT NULL,
    deleted  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (kind, owner_id, chat_id, seq)
);
CREATE UNIQUE INDEX IF NOT EXISTS messages_by_id
    ON messages (kind, owner_id, chat_id, id);
"#;

/// 老库补列。`CREATE TABLE IF NOT EXISTS` 不会给已存在的表加字段，
/// 所以新增列必须在这里手工 ALTER 一次，否则老 db 一打开就报「no such column」。
fn migrate_columns(conn: &Connection) -> Result<(), StoreError> {
    let mut stmt = conn
        .prepare("PRAGMA table_info(chat_meta)")
        .map_err(db_error)?;
    let names = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(db_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_error)?;
    if !names.iter().any(|name| name == "revision") {
        conn.execute(
            "ALTER TABLE chat_meta ADD COLUMN revision INTEGER NOT NULL DEFAULT 0",
            [],
        )
        .map_err(db_error)?;
    }
    if !names.iter().any(|name| name == "message_count") {
        conn.execute(
            "ALTER TABLE chat_meta ADD COLUMN message_count INTEGER NOT NULL DEFAULT 0",
            [],
        )
        .map_err(db_error)?;
        // 老库没有这个数：回填一次。这一步要扫全表，但只在升级后第一次打开时发生。
        conn.execute(
            "UPDATE chat_meta SET message_count = (
                SELECT COUNT(*) FROM messages m
                WHERE m.kind = chat_meta.kind
                  AND m.owner_id = chat_meta.owner_id
                  AND m.chat_id = chat_meta.chat_id
                  AND m.deleted = 0
            )",
            [],
        )
        .map_err(db_error)?;
    }
    Ok(())
}

/// 一个消息库文件。连接用 `Mutex` 挡住并发（rusqlite 的 `Connection` 不是 `Sync`），
/// 写入本身靠 WAL + 单条语句的事务级原子性。
pub struct MessageDb {
    conn: Mutex<Connection>,
    /// 文件库的路径。整份读一个会话时另开一条连接，不跟写路径抢这把锁：
    /// 四十万条的一次整份读要几秒，堵在锁上会把同一时刻的 tail 全压住。
    /// 内存库（测试）没有路径，只能共用主连接。
    path: Option<PathBuf>,
}

impl std::fmt::Debug for MessageDb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MessageDb").finish_non_exhaustive()
    }
}

fn db_error(error: rusqlite::Error) -> StoreError {
    StoreError::Import(format!("消息库: {error}"))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 记一次写入：更新时间 + 版本号。所有改消息的路径都要调，
/// 漏掉一处搜索缓存就会一直返回旧正文。
fn touch(
    conn: &Connection,
    kind: ChatKind,
    owner_id: &str,
    chat_id: &str,
) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE chat_meta SET updated_at_ms = ?4, revision = revision + 1
         WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
        params![kind.as_str(), owner_id, chat_id, now_ms()],
    )
    .map_err(db_error)?;
    Ok(())
}

/// 这个会话有没有墓碑。没有时 `seq` 就是对外下标。
fn tombstones(conn: &Connection, kind: ChatKind, owner_id: &str, chat_id: &str) -> i64 {
    conn.query_row(
        "SELECT tombstones FROM chat_meta WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
        params![kind.as_str(), owner_id, chat_id],
        |row| row.get(0),
    )
    .optional()
    .ok()
    .flatten()
    .unwrap_or(0)
}

/// 把对外下标翻译成 `seq`。越界返回 `None`。
fn seq_of_index(
    conn: &Connection,
    kind: ChatKind,
    owner_id: &str,
    chat_id: &str,
    index: usize,
) -> Result<Option<i64>, StoreError> {
    if tombstones(conn, kind, owner_id, chat_id) == 0 {
        return conn
            .query_row(
                "SELECT seq FROM messages
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3 AND deleted = 0 AND seq = ?4",
                params![kind.as_str(), owner_id, chat_id, index as i64],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error);
    }
    conn.query_row(
        "SELECT seq FROM messages
         WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3 AND deleted = 0
         ORDER BY seq LIMIT 1 OFFSET ?4",
        params![kind.as_str(), owner_id, chat_id, index as i64],
        |row| row.get(0),
    )
    .optional()
    .map_err(db_error)
}

/// 反向：`seq` 现在是第几条（0 起）。有墓碑时要数一下它前面还剩多少条。
fn index_of_seq(
    conn: &Connection,
    kind: ChatKind,
    owner_id: &str,
    chat_id: &str,
    seq: i64,
) -> Result<usize, StoreError> {
    if tombstones(conn, kind, owner_id, chat_id) == 0 {
        return Ok(seq as usize);
    }
    let before: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM messages
             WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3 AND deleted = 0 AND seq < ?4",
            params![kind.as_str(), owner_id, chat_id, seq],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    Ok(before as usize)
}

impl MessageDb {
    /// 打开（或新建）消息库，顺手把 PRAGMA 调成适合「单进程 + 频繁小写」的组合：
    /// WAL 让读不挡写，`synchronous=NORMAL` 在掉电时最多丢最后几条而不是整库，
    /// `busy_timeout` 兜住两个线程撞在一起的那几毫秒。
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path).map_err(db_error)?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(db_error)?;
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(db_error)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(db_error)?;
        conn.execute_batch(SCHEMA).map_err(db_error)?;
        migrate_columns(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            path: Some(path.to_path_buf()),
        })
    }

    /// 内存库，测试用。
    pub fn in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory().map_err(db_error)?;
        conn.execute_batch(SCHEMA).map_err(db_error)?;
        migrate_columns(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            path: None,
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// 把 WAL 里尚未落主文件的页压回 `messages.db`，并尽量截空 WAL，
    /// 让后面拷贝/替换数据库文件时拿到一致快照。仍有其他连接占用时返回冲突。
    pub fn checkpoint(&self) -> Result<(), StoreError> {
        let conn = self.lock();
        let busy: i64 = conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))
            .map_err(db_error)?;
        if busy != 0 {
            return Err(StoreError::Conflict(
                "消息库仍有其他连接在读，暂时无法完成检查点".into(),
            ));
        }
        Ok(())
    }

    /// 用 SQLite 自己的 `VACUUM INTO` 导出一份一致的单文件快照。
    pub fn backup_to(&self, target: &Path) -> Result<(), StoreError> {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if target.exists() {
            std::fs::remove_file(target)?;
        }
        let conn = self.lock();
        let target = target.to_string_lossy().into_owned();
        conn.execute("VACUUM INTO ?1", params![target])
            .map_err(db_error)?;
        Ok(())
    }

    /// 另开一条连接读大块数据。WAL 下读不挡写，也不需要跟主连接排队；
    /// 没有文件路径时返回 `None`，调用方退回共用主连接。
    fn open_reader(&self) -> Result<Option<Connection>, StoreError> {
        let Some(path) = &self.path else {
            return Ok(None);
        };
        let conn = Connection::open(path).map_err(db_error)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(db_error)?;
        Ok(Some(conn))
    }

    /// 批量导入期间关掉 fsync：迁移几十万条老消息时能快一个数量级。
    /// 只在「可以从 JSONL 重建」的阶段调用，导完记得 `tune_for_runtime`。
    pub fn tune_for_bulk_import(&self) -> Result<(), StoreError> {
        let conn = self.lock();
        conn.pragma_update(None, "synchronous", "OFF")
            .map_err(db_error)?;
        conn.pragma_update(None, "journal_mode", "MEMORY")
            .map_err(db_error)?;
        Ok(())
    }

    pub fn tune_for_runtime(&self) -> Result<(), StoreError> {
        let conn = self.lock();
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(db_error)?;
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(db_error)?;
        conn.pragma_update(None, "wal_autocheckpoint", 1000)
            .map_err(db_error)?;
        Ok(())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|err| err.into_inner())
    }

    /// 整份覆盖：header + 全部消息。导入、迁移、快照恢复都走这里。
    pub fn replace_chat(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
        chat: &ChatFile,
    ) -> Result<(), StoreError> {
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(db_error)?;
        tx.execute(
            "INSERT INTO chat_meta (kind, owner_id, chat_id, header, updated_at_ms, tombstones, message_count)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)
             ON CONFLICT(kind, owner_id, chat_id) DO UPDATE SET
                header = excluded.header,
                updated_at_ms = excluded.updated_at_ms,
                tombstones = 0,
                message_count = excluded.message_count,
                revision = chat_meta.revision + 1",
            params![
                kind.as_str(),
                owner_id,
                chat_id,
                serde_json::to_string(&chat.header)?,
                now_ms(),
                chat.messages.len() as i64
            ],
        )
        .map_err(db_error)?;
        tx.execute(
            "DELETE FROM messages WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
            params![kind.as_str(), owner_id, chat_id],
        )
        .map_err(db_error)?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO messages (kind, owner_id, chat_id, seq, id, message, deleted)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
                )
                .map_err(db_error)?;
            for (seq, message) in chat.messages.iter().enumerate() {
                let mut message = message.clone();
                message.ensure_id();
                stmt.execute(params![
                    kind.as_str(),
                    owner_id,
                    chat_id,
                    seq as i64,
                    message.resolve_id(seq),
                    serde_json::to_string(&message)?,
                ])
                .map_err(db_error)?;
            }
        }
        tx.commit().map_err(db_error)?;
        Ok(())
    }

    /// 读回一份 `ChatFile`。没有这个会话时返回 `None`（调用方决定是建空会话还是 404）。
    ///
    /// 文件库走一条独立读连接（WAL 下读不挡写，也不用跟主连接的互斥锁排队），
    /// 内存库只能共用主连接。整份读一个几十万条的会话要几百毫秒到几秒，
    /// 实测 360 万条、1 GB 时占着锁会把同一时刻的 tail 压到近百秒。
    pub fn load_chat(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
    ) -> Result<Option<ChatFile>, StoreError> {
        match self.open_reader()? {
            Some(conn) => self.load_chat_on(&conn, kind, owner_id, chat_id),
            None => {
                let conn = self.lock();
                self.load_chat_on(&conn, kind, owner_id, chat_id)
            }
        }
    }

    /// 在给定连接上读一份会话：先取 header，再按批取原始行。
    /// 按批是为了压低内存峰值——1 GB 会话整份收成字符串向量再解析，峰值要到三倍文件大小。
    /// 批与批之间用 `seq >` 游标而不是 OFFSET——WITHOUT ROWID 表上 OFFSET 是逐行走，越翻越慢。
    fn load_chat_on(
        &self,
        conn: &Connection,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
    ) -> Result<Option<ChatFile>, StoreError> {
        const BATCH: i64 = 20_000;

        let header: Option<String> = conn
            .query_row(
                "SELECT header FROM chat_meta WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
                params![kind.as_str(), owner_id, chat_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?;
        let Some(header) = header else {
            return Ok(None);
        };

        let mut messages: Vec<ChatMessage> = Vec::new();
        let mut cursor: i64 = -1;
        loop {
            let mut stmt = conn
                .prepare(
                    "SELECT seq, message FROM messages
                     WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3
                       AND deleted = 0 AND seq > ?4
                     ORDER BY seq LIMIT ?5",
                )
                .map_err(db_error)?;
            let mapped = stmt
                .query_map(
                    params![kind.as_str(), owner_id, chat_id, cursor, BATCH],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
                )
                .map_err(db_error)?;
            let mut batch = Vec::new();
            for row in mapped {
                batch.push(row.map_err(db_error)?);
            }
            if batch.is_empty() {
                break;
            }
            let short = (batch.len() as i64) < BATCH;
            for (seq, raw) in batch {
                messages.push(serde_json::from_str::<ChatMessage>(&raw)?);
                cursor = seq;
            }
            if short {
                break;
            }
        }
        let mut chat = ChatFile {
            header: serde_json::from_str(&header)?,
            messages,
            ..Default::default()
        };
        chat.migrate_schema();
        Ok(Some(chat))
    }

    pub fn exists(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
    ) -> Result<bool, StoreError> {
        let conn = self.lock();
        let hit: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM chat_meta WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
                params![kind.as_str(), owner_id, chat_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?;
        Ok(hit.is_some())
    }

    /// 只取一条。没有墓碑时是一次主键定位。
    pub fn message_at(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
        index: usize,
    ) -> Result<Option<ChatMessage>, StoreError> {
        let conn = self.lock();
        let Some(seq) = seq_of_index(&conn, kind, owner_id, chat_id, index)? else {
            return Ok(None);
        };
        let raw: Option<String> = conn
            .query_row(
                "SELECT message FROM messages
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3 AND seq = ?4",
                params![kind.as_str(), owner_id, chat_id, seq],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?;
        raw.map(|raw| serde_json::from_str::<ChatMessage>(&raw))
            .transpose()
            .map_err(Into::into)
    }

    /// 按消息 id 找对外下标。`seq` 走唯一索引，有墓碑时才多一次计数。
    pub fn index_of_id(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
        id: &str,
    ) -> Result<Option<usize>, StoreError> {
        let conn = self.lock();
        let seq: Option<i64> = conn
            .query_row(
                "SELECT seq FROM messages
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3 AND id = ?4 AND deleted = 0",
                params![kind.as_str(), owner_id, chat_id, id],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?;
        match seq {
            Some(seq) => Ok(Some(index_of_seq(&conn, kind, owner_id, chat_id, seq)?)),
            None => Ok(None),
        }
    }

    pub fn count(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
    ) -> Result<usize, StoreError> {
        let conn = self.lock();
        let cached: Option<i64> = conn
            .query_row(
                "SELECT message_count FROM chat_meta
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
                params![kind.as_str(), owner_id, chat_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?;
        let Some(cached) = cached else {
            return Ok(0);
        };
        if cached > 0 {
            return Ok(cached as usize);
        }
        // 缓存是 0：要么真的一条都没有，要么是这一步之前的老库没回填过。
        // 兜底查一次真值并写回去——空会话每次走这条，但空会话的 COUNT 是 0 行，
        // 代价可以忽略；有内容的会话只会走第一次。
        let live: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM messages
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3 AND deleted = 0",
                params![kind.as_str(), owner_id, chat_id],
                |row| row.get(0),
            )
            .map_err(db_error)?;
        if live > 0 {
            conn.execute(
                "UPDATE chat_meta SET message_count = ?4
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
                params![kind.as_str(), owner_id, chat_id, live],
            )
            .map_err(db_error)?;
        }
        Ok(live as usize)
    }

    /// 取一段：`offset` 起 `limit` 条。给分页接口和前端虚拟滚动用。
    pub fn page(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<(usize, ChatMessage)>, StoreError> {
        let conn = self.lock();
        let mut out = Vec::new();
        if offset == 0 && limit == 0 {
            return Ok(out);
        }
        if tombstones(&conn, kind, owner_id, chat_id) == 0 {
            // 没有墓碑：seq 就是下标，主键区间扫，不用 OFFSET。
            let mut stmt = conn
                .prepare(
                    "SELECT seq, message FROM messages
                     WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3 AND deleted = 0
                       AND seq >= ?4 AND seq < ?5
                     ORDER BY seq",
                )
                .map_err(db_error)?;
            let rows = stmt
                .query_map(
                    params![
                        kind.as_str(),
                        owner_id,
                        chat_id,
                        offset as i64,
                        (offset + limit) as i64
                    ],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
                )
                .map_err(db_error)?;
            for row in rows {
                let (seq, raw) = row.map_err(db_error)?;
                out.push((seq as usize, serde_json::from_str::<ChatMessage>(&raw)?));
            }
            return Ok(out);
        }
        let mut stmt = conn
            .prepare(
                "SELECT message FROM messages
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3 AND deleted = 0
                 ORDER BY seq LIMIT ?4 OFFSET ?5",
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map(
                params![
                    kind.as_str(),
                    owner_id,
                    chat_id,
                    limit as i64,
                    offset as i64
                ],
                |row| row.get::<_, String>(0),
            )
            .map_err(db_error)?;
        for (step, row) in rows.enumerate() {
            let raw = row.map_err(db_error)?;
            out.push((offset + step, serde_json::from_str::<ChatMessage>(&raw)?));
        }
        Ok(out)
    }

    /// 追加一条，返回它的对外下标。
    pub fn append(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
        message: &ChatMessage,
    ) -> Result<usize, StoreError> {
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(db_error)?;
        let next: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(seq) + 1, 0) FROM messages
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
                params![kind.as_str(), owner_id, chat_id],
                |row| row.get(0),
            )
            .map_err(db_error)?;
        let mut message = message.clone();
        message.ensure_id();
        tx.execute(
            "INSERT INTO messages (kind, owner_id, chat_id, seq, id, message, deleted)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
            params![
                kind.as_str(),
                owner_id,
                chat_id,
                next,
                message.resolve_id(next as usize),
                serde_json::to_string(&message)?
            ],
        )
        .map_err(db_error)?;
        // 会话行可能还不存在（直接 append 一个没有 header 的新会话），
        // 所以用 UPSERT 而不是 UPDATE：少了这一行，缓存的条数就没人维护。
        tx.execute(
            "INSERT INTO chat_meta (kind, owner_id, chat_id, header, updated_at_ms, tombstones, message_count)
             VALUES (?1, ?2, ?3, '{}', ?4, 0, 1)
             ON CONFLICT(kind, owner_id, chat_id) DO UPDATE SET
                updated_at_ms = excluded.updated_at_ms,
                revision = revision + 1,
                message_count = message_count + 1",
            params![kind.as_str(), owner_id, chat_id, now_ms()],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        index_of_seq(&conn, kind, owner_id, chat_id, next)
    }

    /// 批量追加：一个事务写一批。导入 JSONL、老数据迁移走这里，
    /// 比一条一个事务快两个数量级。
    pub fn append_batch(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
        messages: &[ChatMessage],
    ) -> Result<usize, StoreError> {
        if messages.is_empty() {
            return Ok(0);
        }
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(db_error)?;
        let mut next: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(seq) + 1, 0) FROM messages
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
                params![kind.as_str(), owner_id, chat_id],
                |row| row.get(0),
            )
            .map_err(db_error)?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO messages (kind, owner_id, chat_id, seq, id, message, deleted)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
                )
                .map_err(db_error)?;
            for message in messages {
                let mut message = message.clone();
                message.ensure_id();
                stmt.execute(params![
                    kind.as_str(),
                    owner_id,
                    chat_id,
                    next,
                    message.resolve_id(next as usize),
                    serde_json::to_string(&message)?,
                ])
                .map_err(db_error)?;
                next += 1;
            }
        }
        let added = messages.len() as i64;
        tx.execute(
            "INSERT INTO chat_meta (kind, owner_id, chat_id, header, updated_at_ms, tombstones, message_count)
             VALUES (?1, ?2, ?3, '{}', ?4, 0, ?5)
             ON CONFLICT(kind, owner_id, chat_id) DO UPDATE SET
                updated_at_ms = excluded.updated_at_ms,
                revision = revision + 1,
                message_count = message_count + ?5",
            params![kind.as_str(), owner_id, chat_id, now_ms(), added],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(messages.len())
    }

    /// 覆盖某一条（对外下标不变、id 不变）。
    pub fn put_at(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
        index: usize,
        message: &ChatMessage,
    ) -> Result<(), StoreError> {
        let mut message = message.clone();
        message.ensure_id();
        let conn = self.lock();
        let Some(seq) = seq_of_index(&conn, kind, owner_id, chat_id, index)? else {
            return Err(StoreError::NotFound(format!("第 {index} 条消息")));
        };
        conn.execute(
            "UPDATE messages SET message = ?5, id = ?6
             WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3 AND seq = ?4",
            params![
                kind.as_str(),
                owner_id,
                chat_id,
                seq,
                serde_json::to_string(&message)?,
                message.resolve_id(index)
            ],
        )
        .map_err(db_error)?;
        touch(&conn, kind, owner_id, chat_id)?;
        Ok(())
    }

    /// 删一条。删尾巴是物理删除、常数级；删中间只打墓碑，不搬后面的行。
    pub fn delete_at(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
        index: usize,
    ) -> Result<bool, StoreError> {
        let mut conn = self.lock();
        let Some(seq) = seq_of_index(&conn, kind, owner_id, chat_id, index)? else {
            return Ok(false);
        };
        let tail: Option<i64> = conn
            .query_row(
                "SELECT MAX(seq) FROM messages
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3 AND deleted = 0",
                params![kind.as_str(), owner_id, chat_id],
                |row| row.get(0),
            )
            .map_err(db_error)?;
        let tx = conn.transaction().map_err(db_error)?;
        if tail == Some(seq) {
            // 删尾巴不会产生空洞，标记保持原样。
            tx.execute(
                "DELETE FROM messages
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3 AND seq = ?4",
                params![kind.as_str(), owner_id, chat_id, seq],
            )
            .map_err(db_error)?;
        } else {
            // 删中间：只打墓碑，并把「seq 不再等于下标」记下来。
            // 这里刻意不做 COUNT(*) 全表统计——百万行上那是几十秒的量级。
            tx.execute(
                "UPDATE messages SET deleted = 1
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3 AND seq = ?4",
                params![kind.as_str(), owner_id, chat_id, seq],
            )
            .map_err(db_error)?;
            tx.execute(
                "UPDATE chat_meta SET tombstones = 1
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
                params![kind.as_str(), owner_id, chat_id],
            )
            .map_err(db_error)?;
        }
        touch(&tx, kind, owner_id, chat_id)?;
        // 两种删法（物理删尾、打墓碑）都会让「未删除条数」少一。
        tx.execute(
            "UPDATE chat_meta SET message_count = MAX(message_count - 1, 0)
             WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
            params![kind.as_str(), owner_id, chat_id],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(true)
    }

    /// 截断：保留 `0..=index`，后面的全删。回滚用。
    /// 分批发删，避免百万行一个事务把 WAL 撑爆。
    pub fn truncate_after(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
        index: usize,
    ) -> Result<usize, StoreError> {
        let mut conn = self.lock();
        let Some(seq) = seq_of_index(&conn, kind, owner_id, chat_id, index)? else {
            return Ok(0);
        };
        // 删前总数直接取缓存的 `message_count`，不再全表数一遍。
        let visible_before: i64 = conn
            .query_row(
                "SELECT message_count FROM chat_meta
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
                params![kind.as_str(), owner_id, chat_id],
                |row| row.get(0),
            )
            .map_err(db_error)?;
        // 删大量行时唯一索引的逐行维护才是大头（百万行实测 60 秒以上）。
        // 先把索引摘掉、删完再建，重建只跟剩下的行数有关。
        // 判断「删得多不多」用 seq 差值，别再数一遍行。
        let heavy = {
            let tail_seq: Option<i64> = conn
                .query_row(
                    "SELECT MAX(seq) FROM messages
                     WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
                    params![kind.as_str(), owner_id, chat_id],
                    |row| row.get(0),
                )
                .map_err(db_error)?;
            tail_seq.unwrap_or(seq) - seq > TRUNCATE_BATCH as i64
        };
        if heavy {
            conn.execute("DROP INDEX IF EXISTS messages_by_id", [])
                .map_err(db_error)?;
        }
        loop {
            let tx = conn.transaction().map_err(db_error)?;
            let batch = tx
                .execute(
                    "DELETE FROM messages WHERE rowid IN (
                        SELECT rowid FROM messages
                        WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3 AND seq > ?4
                        LIMIT ?5
                    )",
                    params![kind.as_str(), owner_id, chat_id, seq, TRUNCATE_BATCH as i64],
                )
                .map_err(db_error)?;
            tx.commit().map_err(db_error)?;
            if batch < TRUNCATE_BATCH {
                break;
            }
        }
        if heavy {
            conn.execute(
                "CREATE UNIQUE INDEX IF NOT EXISTS messages_by_id
                    ON messages (kind, owner_id, chat_id, id)",
                [],
            )
            .map_err(db_error)?;
        }
        // 截断只从尾巴删，不会制造新空洞：原来没墓碑就还是没有，
        // 原来有就保守地留着（读取走排名路径，慢一点但一定对）。
        // 截断之后可见的正好是 `0..=index`，共 index+1 条，不必再数一遍。
        let visible_after: i64 = index as i64 + 1;
        conn.execute(
            "UPDATE chat_meta SET message_count = ?4
             WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
            params![kind.as_str(), owner_id, chat_id, visible_after],
        )
        .map_err(db_error)?;
        touch(&conn, kind, owner_id, chat_id)?;
        Ok((visible_before - visible_after).max(0) as usize)
    }
    /// 分叉：把 `from_chat` 的前 `0..=upto` 条复制成 `to_chat`，再克隆 header。
    /// 新会话的 `seq` 重排成 0 起连续，不带墓碑。
    pub fn clone_prefix(
        &self,
        kind: ChatKind,
        owner_id: &str,
        from_chat: &str,
        to_chat: &str,
        upto: Option<usize>,
    ) -> Result<ChatFile, StoreError> {
        // 事务必须在自己的作用域里结束：`load_chat` 还要再拿一次同一把锁。
        {
            let mut conn = self.lock();
            let tx = conn.transaction().map_err(db_error)?;
            let header: String = tx
                .query_row(
                    "SELECT header FROM chat_meta WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
                    params![kind.as_str(), owner_id, from_chat],
                    |row| row.get(0),
                )
                .map_err(|_| StoreError::NotFound(format!("会话 {from_chat}")))?;
            tx.execute(
                "INSERT INTO chat_meta (kind, owner_id, chat_id, header, updated_at_ms, tombstones, message_count)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0, 0)
                 ON CONFLICT(kind, owner_id, chat_id) DO UPDATE SET
                    header = excluded.header,
                    updated_at_ms = excluded.updated_at_ms,
                    tombstones = 0,
                    message_count = 0",
                params![kind.as_str(), owner_id, to_chat, header, now_ms()],
            )
            .map_err(db_error)?;
            tx.execute(
                "DELETE FROM messages WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
                params![kind.as_str(), owner_id, to_chat],
            )
            .map_err(db_error)?;
            // `upto` 是对外下标，得先翻译成 seq：有墓碑时两者不等。
            // 用窗口函数把 seq 压成 0 起连续：子会话从此没有空洞。
            let upto_seq = match upto {
                Some(index) => match seq_of_index(&tx, kind, owner_id, from_chat, index)? {
                    Some(seq) => Some(seq),
                    None => {
                        return Err(StoreError::NotFound(format!(
                            "会话 {from_chat} 第 {index} 条"
                        )));
                    }
                },
                None => None,
            };
            let sql = "INSERT INTO messages (kind, owner_id, chat_id, seq, id, message, deleted)
                 SELECT kind, owner_id, ?4,
                        ROW_NUMBER() OVER (ORDER BY seq) - 1, id, message, 0
                 FROM messages
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3 AND deleted = 0
                   AND (?5 IS NULL OR seq <= ?5)
                 ORDER BY seq";
            tx.execute(
                sql,
                params![kind.as_str(), owner_id, from_chat, to_chat, upto_seq],
            )
            .map_err(db_error)?;
            // 复制了多少条由上面这条语句自己报，不用再数。
            let copied = tx.changes() as i64;
            tx.execute(
                "UPDATE chat_meta SET message_count = ?4
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
                params![kind.as_str(), owner_id, to_chat, copied],
            )
            .map_err(db_error)?;
            tx.commit().map_err(db_error)?;
        }
        self.load_chat(kind, owner_id, to_chat)?
            .ok_or_else(|| StoreError::NotFound(format!("会话 {to_chat}")))
    }

    /// 这个角色/群下面有哪些会话，按名字排序。
    pub fn list_chats(&self, kind: ChatKind, owner_id: &str) -> Result<Vec<String>, StoreError> {
        let conn = self.lock();
        let mut stmt = conn
            .prepare(
                "SELECT chat_id FROM chat_meta
                 WHERE kind = ?1 AND owner_id = ?2 ORDER BY chat_id",
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map(params![kind.as_str(), owner_id], |row| {
                row.get::<_, String>(0)
            })
            .map_err(db_error)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(db_error)?);
        }
        Ok(out)
    }

    /// 会话总数。迁移进度、后台统计用。
    pub fn chat_count(&self) -> Result<usize, StoreError> {
        let conn = self.lock();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM chat_meta", [], |row| row.get(0))
            .map_err(db_error)?;
        Ok(count as usize)
    }

    /// 导出成 JSONL：第一行 header，其余每行一条消息。和以前的文件格式一致，
    /// 所以导入接口、下载按钮、快照文件都能直接复用。
    pub fn export_jsonl(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
    ) -> Result<Option<String>, StoreError> {
        let Some(chat) = self.load_chat(kind, owner_id, chat_id)? else {
            return Ok(None);
        };
        let mut out = String::new();
        out.push_str(&serde_json::to_string(&chat.header)?);
        out.push('\n');
        for (index, message) in chat.messages.iter().enumerate() {
            let mut message = message.clone();
            message.ensure_id();
            out.push_str(&serde_json::to_string(&message)?);
            if index + 1 != chat.messages.len() {
                out.push('\n');
            }
        }
        Ok(Some(out))
    }

    /// 写入 header（不改消息）。会话还没建时用于先落一条元数据。
    pub fn put_header(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
        header: &Value,
    ) -> Result<(), StoreError> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO chat_meta (kind, owner_id, chat_id, header, updated_at_ms, tombstones, message_count)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, 0)
             ON CONFLICT(kind, owner_id, chat_id) DO UPDATE SET
                header = excluded.header,
                updated_at_ms = excluded.updated_at_ms,
                revision = chat_meta.revision + 1",
            params![
                kind.as_str(),
                owner_id,
                chat_id,
                serde_json::to_string(header)?,
                now_ms()
            ],
        )
        .map_err(db_error)?;
        Ok(())
    }

    /// 版本号 + 更新时间。搜索缓存拿它当失效戳，列表页拿更新时间排序。
    /// 会话不存在时返回 `None`。
    pub fn meta(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
    ) -> Result<Option<(u64, u64, Value)>, StoreError> {
        let conn = self.lock();
        let row: Option<(i64, i64, String)> = conn
            .query_row(
                "SELECT revision, updated_at_ms, header FROM chat_meta
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
                params![kind.as_str(), owner_id, chat_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(db_error)?;
        let Some((revision, updated_at_ms, header)) = row else {
            return Ok(None);
        };
        Ok(Some((
            revision.max(0) as u64,
            updated_at_ms.max(0) as u64,
            serde_json::from_str(&header)?,
        )))
    }

    /// 整个会话删掉（元数据 + 全部消息）。
    pub fn delete_chat(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
    ) -> Result<(), StoreError> {
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(db_error)?;
        tx.execute(
            "DELETE FROM messages WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
            params![kind.as_str(), owner_id, chat_id],
        )
        .map_err(db_error)?;
        tx.execute(
            "DELETE FROM chat_meta WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
            params![kind.as_str(), owner_id, chat_id],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(())
    }

    /// 改会话 id（重命名）。消息行跟着换，`seq`、`id` 都不动。
    pub fn rename_chat(
        &self,
        kind: ChatKind,
        owner_id: &str,
        from: &str,
        to: &str,
    ) -> Result<(), StoreError> {
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(db_error)?;
        let changed = tx
            .execute(
                "UPDATE chat_meta SET chat_id = ?4, updated_at_ms = ?5, revision = revision + 1
                 WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
                params![kind.as_str(), owner_id, from, to, now_ms()],
            )
            .map_err(db_error)?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("会话 {from}")));
        }
        tx.execute(
            "UPDATE messages SET chat_id = ?4
             WHERE kind = ?1 AND owner_id = ?2 AND chat_id = ?3",
            params![kind.as_str(), owner_id, from, to],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(())
    }

    /// 一个角色/群下的会话元数据，按更新时间倒序（最近聊过的在前）。
    pub fn recent(
        &self,
        kind: ChatKind,
        owner_id: &str,
        limit: usize,
    ) -> Result<Vec<(String, u64, Value)>, StoreError> {
        let conn = self.lock();
        let mut stmt = conn
            .prepare(
                "SELECT chat_id, updated_at_ms, header FROM chat_meta
                 WHERE kind = ?1 AND owner_id = ?2
                 ORDER BY updated_at_ms DESC LIMIT ?3",
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map(
                params![kind.as_str(), owner_id, limit.max(1) as i64],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )
            .map_err(db_error)?;
        let mut out = Vec::new();
        for row in rows {
            let (chat_id, updated_at_ms, header) = row.map_err(db_error)?;
            out.push((
                chat_id,
                updated_at_ms.max(0) as u64,
                serde_json::from_str::<Value>(&header)?,
            ));
        }
        Ok(out)
    }
}
