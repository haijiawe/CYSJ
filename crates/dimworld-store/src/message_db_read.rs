//! MessageDb 生命周期与读取查询：打开、备份、加载、分页计数。

use super::*;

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

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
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
}
