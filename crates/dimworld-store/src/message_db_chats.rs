//! MessageDb 的会话级管理：列表、计数、导出、header、删除、重命名与最近会话。

use super::*;

impl MessageDb {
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
