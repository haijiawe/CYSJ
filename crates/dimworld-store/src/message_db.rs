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

/// 当前消息库 schema 版本，写在 SQLite 的 `PRAGMA user_version` 里。
/// 后续改表结构时递增版本并在事务里逐步迁移；比反复查 `PRAGMA table_info`
/// 更适合长期演进，也能拒绝打开被更新版本程序写过的库。
const SCHEMA_VERSION: i64 = 1;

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

/// 建表/补列/写版本号放在同一个显式事务里，避免 ALTER 中途崩溃留下半升级库。
/// 老库（user_version=0）仍会幂等走一遍补列与计数回填，然后升到当前版本。
fn initialize_schema(conn: &mut Connection) -> Result<(), StoreError> {
    let current: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(db_error)?;
    if current > SCHEMA_VERSION {
        return Err(StoreError::Import(format!(
            "消息库版本 {current} 高于当前程序支持的 {SCHEMA_VERSION}，请先升级 CYSJ 再打开该数据目录"
        )));
    }
    let tx = conn.transaction().map_err(db_error)?;
    tx.execute_batch(SCHEMA).map_err(db_error)?;
    {
        let tx_conn: &Connection = &tx;
        migrate_columns(tx_conn)?;
    }
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)
        .map_err(db_error)?;
    tx.commit().map_err(db_error)?;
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

#[path = "message_db_chats.rs"]
mod chats;

#[path = "message_db_read.rs"]
mod read;

#[path = "message_db_mutate.rs"]
mod mutate;
