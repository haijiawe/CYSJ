//! 会话检索与分页读取。

use crate::*;

impl Store {
    /// 最近聊过的会话；不区分单聊/群聊，按文件更新时间倒序。
    pub fn recent_chats(&self, limit: usize) -> Result<Vec<ChatSearchHit>, StoreError> {
        let mut hits = self.collect_chat_hits(None, limit.clamp(1, 100))?;
        hits.sort_by_key(|hit| std::cmp::Reverse(hit.updated_at_ms));
        hits.truncate(limit.clamp(1, 100));
        Ok(hits)
    }

    pub(super) fn collect_chat_hits(
        &self,
        query: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ChatSearchHit>, StoreError> {
        let mut hits = Vec::new();
        for card in self.list_characters()? {
            hits.extend(self.owner_chat_hits(
                ChatKind::Character,
                &card.id,
                &card.name,
                query,
                limit,
            )?);
        }
        for group in self.list_groups()? {
            hits.extend(self.owner_chat_hits(
                ChatKind::Group,
                &group.id,
                &group.name,
                query,
                limit,
            )?);
        }
        Ok(hits)
    }

    /// 一个角色/群下面的所有会话摘要。搜正文时走常驻索引，列最近会话时
    /// 只读 header——两者都不需要把整份会话解析进内存。
    fn owner_chat_hits(
        &self,
        kind: ChatKind,
        owner_id: &str,
        owner_name: &str,
        query: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ChatSearchHit>, StoreError> {
        let chat_ids = match kind {
            ChatKind::Character => self.list_chats(owner_id)?,
            ChatKind::Group => self.list_group_chats(owner_id)?,
        };
        let kind_str = if kind == ChatKind::Group {
            "group"
        } else {
            "character"
        };
        let mut hits = Vec::new();
        for chat_id in chat_ids {
            let path = self.chat_file(kind, owner_id, &chat_id);
            let updated_at_ms = self.chat_updated_at(kind, owner_id, &chat_id, &path);
            let owner = ChatRef {
                kind: kind_str,
                character_id: (kind == ChatKind::Character).then(|| owner_id.to_string()),
                group_id: (kind == ChatKind::Group).then(|| owner_id.to_string()),
                chat_id: chat_id.clone(),
                owner_name: owner_name.to_string(),
                updated_at_ms,
            };
            if let Some(query) = query {
                if let Some(hit) = self.search_chat_index(kind, owner_id, &path, query, owner) {
                    hits.push(hit);
                }
                continue;
            }
            // 最近会话列表只需要 header（标题、hidden）和时间；
            // 搜索才需要读完整消息。旧实现连 recent 也逐条解析全文，
            // 冷启动时要扫几百个会话文件。
            let (header, hidden) = self.chat_header(kind, owner_id, &chat_id, &path)?;
            if hidden {
                continue;
            }
            let title = chat_title(&header, &chat_id);
            if hits.len() >= limit.saturating_mul(4) {
                break;
            }
            hits.push(ChatSearchHit {
                kind: kind_str.to_string(),
                character_id: owner.character_id.clone(),
                group_id: owner.group_id.clone(),
                chat_id,
                title,
                owner_name: owner_name.to_string(),
                message_index: 0,
                matched_messages: 0,
                snippet: String::new(),
                updated_at_ms,
            });
        }
        Ok(hits)
    }

    /// 会话的更新时间：消息库写在 `chat_meta` 里，文件模式用 mtime。
    fn chat_updated_at(&self, kind: ChatKind, owner_id: &str, chat_id: &str, path: &Path) -> u64 {
        if let Some(db) = self.db()
            && let Ok(Some((_, updated_at_ms, _))) =
                db.meta(kind, &safe_id(owner_id), &safe_id(chat_id))
        {
            return updated_at_ms;
        }
        file_mtime_ms(path)
    }

    /// 分页的公共实现：消息库模式走 SQL，文件模式用调用方给的整份读取函数切片。
    fn page_of(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
        offset: usize,
        limit: usize,
        load_file: impl FnOnce() -> Result<ChatFile, StoreError>,
    ) -> Result<ChatPage, StoreError> {
        let limit = limit.clamp(1, 2000);
        if self.db().is_some() {
            self.ensure_db_chat(kind, owner_id, chat_id)?;
            let owner = safe_id(owner_id);
            let chat = safe_id(chat_id);
            let db = self.db().expect("已确认在消息库模式");
            let (_, _, header) = db
                .meta(kind, &owner, &chat)?
                .ok_or_else(|| StoreError::NotFound(format!("会话 {chat_id}")))?;
            let total = db.count(kind, &owner, &chat)?;
            let offset = offset.min(total);
            let rows = db.page(kind, &owner, &chat, offset, limit)?;
            return Ok(ChatPage {
                header,
                total,
                offset,
                messages: rows.into_iter().map(|(_, message)| message).collect(),
            });
        }
        let chat = load_file()?;
        let total = chat.messages.len();
        let offset = offset.min(total);
        let messages = chat.messages.into_iter().skip(offset).take(limit).collect();
        Ok(ChatPage {
            header: chat.header,
            total,
            offset,
            messages,
        })
    }

    /// 最后 `limit` 条。首屏用它：不用先知道总数就能一次拿到位。
    fn tail_of(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
        limit: usize,
        load_file: impl FnOnce() -> Result<ChatFile, StoreError>,
    ) -> Result<ChatPage, StoreError> {
        let limit = limit.clamp(1, 2000);
        if self.db().is_none() {
            let chat = load_file()?;
            let total = chat.messages.len();
            let offset = total.saturating_sub(limit);
            let messages = chat.messages.into_iter().skip(offset).collect();
            return Ok(ChatPage {
                header: chat.header,
                total,
                offset,
                messages,
            });
        }
        self.ensure_db_chat(kind, owner_id, chat_id)?;
        let total = {
            let db = self.db().expect("已确认在消息库模式");
            db.count(kind, &safe_id(owner_id), &safe_id(chat_id))?
        };
        let offset = total.saturating_sub(limit);
        self.page_of(kind, owner_id, chat_id, offset, limit, load_file)
    }

    /// 只读会话 header（标题、变量、`settings`）。消息库模式完全不碰消息行，
    /// 文件模式只解析第一行。`memory_summary`、`vector_memory_enabled` 这类
    /// 只在 settings 里的东西走这里——别为了一个开关把几十万条正文读一遍。
    pub fn load_chat_header(&self, character_id: &str, chat_id: &str) -> Result<Value, StoreError> {
        self.header_of(ChatKind::Character, character_id, chat_id)
    }

    /// 群会话的 header，语义同 `load_chat_header`。
    pub fn load_group_chat_header(
        &self,
        group_id: &str,
        chat_id: &str,
    ) -> Result<Value, StoreError> {
        self.header_of(ChatKind::Group, group_id, chat_id)
    }

    fn header_of(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
    ) -> Result<Value, StoreError> {
        let path = self.chat_file(kind, owner_id, chat_id);
        if let Some(db) = self.db() {
            let owner = safe_id(owner_id);
            let chat = safe_id(chat_id);
            // 老会话还躺在 JSONL 里：先搬进库，和读消息时一个路子。
            if db.meta(kind, &owner, &chat)?.is_none() {
                self.load_chat_backed(kind, &owner, &chat)?;
            }
        }
        let (header, _) = self.chat_header(kind, owner_id, chat_id, &path)?;
        Ok(header)
    }

    /// 会话的一段消息，语义同 `load_chat_page`。
    pub fn load_chat_page(
        &self,
        character_id: &str,
        chat_id: &str,
        offset: usize,
        limit: usize,
    ) -> Result<ChatPage, StoreError> {
        self.page_of(
            ChatKind::Character,
            character_id,
            chat_id,
            offset,
            limit,
            || self.load_chat(character_id, chat_id),
        )
    }

    /// 会话最后 `limit` 条。首屏就该用这个：不用先知道总数，一次请求就能
    /// 把「最近的几百条」拿到，剩下的点“更早”再往前翻。
    pub fn load_chat_tail(
        &self,
        character_id: &str,
        chat_id: &str,
        limit: usize,
    ) -> Result<ChatPage, StoreError> {
        self.tail_of(ChatKind::Character, character_id, chat_id, limit, || {
            self.load_chat(character_id, chat_id)
        })
    }

    /// 群会话的一段消息，语义同 `load_chat_page`。
    pub fn load_group_chat_page(
        &self,
        group_id: &str,
        chat_id: &str,
        offset: usize,
        limit: usize,
    ) -> Result<ChatPage, StoreError> {
        self.page_of(ChatKind::Group, group_id, chat_id, offset, limit, || {
            self.load_group_chat(group_id, chat_id)
        })
    }

    /// 群会话最后 `limit` 条。群聊首屏也走这个，不再整份读。
    pub fn load_group_chat_tail(
        &self,
        group_id: &str,
        chat_id: &str,
        limit: usize,
    ) -> Result<ChatPage, StoreError> {
        self.tail_of(ChatKind::Group, group_id, chat_id, limit, || {
            self.load_group_chat(group_id, chat_id)
        })
    }

    /// 会话 header 与 hidden 标记。消息库模式直接读 `chat_meta.header`，
    /// 不为了一个标题把几万条消息读出来。
    fn chat_header(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
        path: &Path,
    ) -> Result<(Value, bool), StoreError> {
        if let Some(db) = self.db()
            && let Some((_, _, header)) = db.meta(kind, &safe_id(owner_id), &safe_id(chat_id))?
        {
            let hidden = header
                .get("settings")
                .and_then(|settings| settings.get("hidden"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            return Ok((header, hidden));
        }
        read_chat_header(path)
    }

    /// 走常驻正文索引检索一个会话。会话没了或解析不了就跳过，
    /// 不让一个坏会话把整次检索带崩。
    fn search_chat_index(
        &self,
        kind: ChatKind,
        owner_id: &str,
        path: &Path,
        query: &str,
        owner: ChatRef,
    ) -> Option<ChatSearchHit> {
        let mut cache = memory_guard(&self.search_cache);
        if let Some(db) = self.db() {
            let owner_id = safe_id(owner_id);
            let chat_id = safe_id(&owner.chat_id);
            // 还没搬进库的老会话先就地迁移，否则搜索会「看不见」它。
            let mut meta = db.meta(kind, &owner_id, &chat_id).ok().flatten();
            if meta.is_none() {
                self.load_chat_backed(kind, &owner_id, &chat_id).ok()?;
                meta = db.meta(kind, &owner_id, &chat_id).ok().flatten();
            }
            let (revision, _, _) = meta?;
            let count = db.count(kind, &owner_id, &chat_id).ok().unwrap_or(0) as u64;
            let key = format!("{}:{owner_id}:{chat_id}", Self::kind_key(kind));
            let db = self.db()?;
            let chat_id_for_load = chat_id.clone();
            return cache.search(
                &key,
                Stamp::new(revision, count),
                move || {
                    db.load_chat(kind, &owner_id, &chat_id_for_load)
                        .ok()
                        .flatten()
                },
                query,
                owner,
            );
        }
        let stamp = Stamp::of_file(path)?;
        let key = path.display().to_string();
        let path = path.to_path_buf();
        cache.search(
            &key,
            stamp,
            move || read_chat_file(&path).ok(),
            query,
            owner,
        )
    }
}
