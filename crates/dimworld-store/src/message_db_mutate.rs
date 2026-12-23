//! MessageDb 的消息级写入：追加、替换、删除、截断与克隆前缀。

use super::*;

impl MessageDb {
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
}
