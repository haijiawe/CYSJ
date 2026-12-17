//! 单聊会话：读取、检索、快照、导入导出与消息写入。

use crate::*;

impl Store {
    // ---------- 聊天 ----------

    /// 逻辑地址 → 磁盘路径。消息库模式下这个路径只用来做导入和快照。
    fn chat_file(&self, kind: ChatKind, owner_id: &str, chat_id: &str) -> PathBuf {
        match kind {
            ChatKind::Character => self.chat_path(owner_id, chat_id),
            ChatKind::Group => self.group_chat_path(owner_id, chat_id),
        }
    }

    fn kind_of_dir(kind: &str) -> ChatKind {
        if kind == "groups" {
            ChatKind::Group
        } else {
            ChatKind::Character
        }
    }

    /// 对外（接口、缓存键）用的会话种类名。
    fn kind_key(kind: ChatKind) -> &'static str {
        match kind {
            ChatKind::Character => "character",
            ChatKind::Group => "group",
        }
    }

    /// 列一个目录下的 `.jsonl` 会话名。
    pub(super) fn list_chat_files(&self, dir: &Path) -> Result<Vec<String>, StoreError> {
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("jsonl"))
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            {
                out.push(stem.to_string());
            }
        }
        out.sort();
        Ok(out)
    }

    /// 消息库模式下读一份会话；库里没有就退回文件并**就地迁移**进库。
    /// 迁移是「读一次、写一次库」，用户不用手动跑命令，老数据也照常打开。
    pub(super) fn load_chat_backed(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
    ) -> Result<ChatFile, StoreError> {
        let owner = safe_id(owner_id);
        let chat_id = safe_id(chat_id);
        let Some(db) = self.db() else {
            unreachable!("load_chat_backed 只在消息库模式下调用");
        };
        if let Some(chat) = db.load_chat(kind, &owner, &chat_id)? {
            return Ok(chat);
        }
        let path = self.chat_file(kind, &owner, &chat_id);
        match fs::read(&path) {
            Ok(_) => {
                // 用只读版本：迁移只往库里写，不去改写用户的 JSONL。
                let chat = read_chat_file(&path)?;
                db.replace_chat(kind, &owner, &chat_id, &chat)?;
                Ok(chat)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(ChatFile::default()),
            Err(err) => Err(err.into()),
        }
    }

    /// 消息库模式下写一份会话（整份覆盖）。
    pub(super) fn save_chat_backed(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
        chat: &ChatFile,
    ) -> Result<(), StoreError> {
        let Some(db) = self.db() else {
            return write_chat_file(&self.chat_file(kind, owner_id, chat_id), chat);
        };
        db.replace_chat(kind, &safe_id(owner_id), &safe_id(chat_id), chat)
    }

    pub fn list_chats(&self, character_id: &str) -> Result<Vec<String>, StoreError> {
        let mut out = self.list_chat_files(&self.chats_dir(character_id))?;
        if let Some(db) = self.db() {
            for id in db.list_chats(ChatKind::Character, &safe_id(character_id))? {
                if !out.iter().any(|known| known == &id) {
                    out.push(id);
                }
            }
            out.sort();
        }
        Ok(out)
    }

    pub fn load_chat(&self, character_id: &str, chat_id: &str) -> Result<ChatFile, StoreError> {
        if self.db().is_some() {
            return self.load_chat_backed(ChatKind::Character, character_id, chat_id);
        }
        let path = self.chat_path(character_id, chat_id);
        // 直接读、按 NotFound 回退，避免 `exists()` 与 `read` 之间的窗口：
        // 并发写正在 rename 时，中间的“文件不存在”不能当成错误。
        match fs::read(&path) {
            Ok(_) => load_session_file(&path),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(ChatFile::default()),
            Err(err) => Err(err.into()),
        }
    }

    /// 跨角色和群聊搜索聊天正文。返回按更新时间倒序的摘要，`limit` 为 0 时默认 30。
    pub fn search_chats(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<ChatSearchHit>, StoreError> {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let mut hits = self.collect_chat_hits(Some(&query), limit.clamp(1, 100))?;
        hits.sort_by_key(|hit| std::cmp::Reverse(hit.updated_at_ms));
        hits.truncate(limit.clamp(1, 100));
        Ok(hits)
    }

    /// 最近聊过的会话；不区分单聊/群聊，按文件更新时间倒序。
    pub fn recent_chats(&self, limit: usize) -> Result<Vec<ChatSearchHit>, StoreError> {
        let mut hits = self.collect_chat_hits(None, limit.clamp(1, 100))?;
        hits.sort_by_key(|hit| std::cmp::Reverse(hit.updated_at_ms));
        hits.truncate(limit.clamp(1, 100));
        Ok(hits)
    }

    fn collect_chat_hits(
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

    /// 缓存规模，供诊断接口读取（会话数、缓存字符数）。
    pub fn chat_index_stats(&self) -> (usize, usize) {
        memory_guard(&self.search_cache).stats()
    }

    pub fn save_chat(
        &self,
        character_id: &str,
        chat_id: &str,
        chat: &ChatFile,
    ) -> Result<(), StoreError> {
        self.save_chat_backed(ChatKind::Character, character_id, chat_id, chat)
    }

    /// 显式给当前会话留一份快照。批量改消息、覆盖整份会话前调用；
    /// 快照失败时调用方应中止写入。
    pub fn snapshot_chat(&self, character_id: &str, chat_id: &str) -> Result<(), StoreError> {
        let path = self.chat_path(character_id, chat_id);
        self.snapshot_chat_file(&path, "characters", character_id, chat_id)
    }

    /// 导出原始 JSONL 字节，保留 header 与所有消息字段，不经过二次序列化。
    pub fn export_chat_bytes(
        &self,
        character_id: &str,
        chat_id: &str,
    ) -> Result<Vec<u8>, StoreError> {
        if let Some(db) = self.db() {
            let owner = safe_id(character_id);
            let chat = safe_id(chat_id);
            if let Some(text) = db.export_jsonl(ChatKind::Character, &owner, &chat)? {
                return Ok(text.into_bytes());
            }
        }
        let path = self.chat_path(character_id, chat_id);
        if !path.exists() {
            return Err(StoreError::NotFound(format!("会话 {chat_id}")));
        }
        Ok(fs::read(path)?)
    }

    /// 会话文件是否已存在（按 safe_id 清洗后的名字算）。
    pub fn chat_exists(&self, character_id: &str, chat_id: &str) -> bool {
        if let Some(db) = self.db()
            && db
                .exists(
                    ChatKind::Character,
                    &safe_id(character_id),
                    &safe_id(chat_id),
                )
                .unwrap_or(false)
        {
            return true;
        }
        self.chat_path(character_id, chat_id).exists()
    }

    /// 覆盖或删除前把旧会话复制到 `chat-snapshots/`，每个会话最多保留 10 份。
    /// 快照失败就中止写入，不能为了导入把原会话静默丢掉。
    pub(super) fn snapshot_chat_file(
        &self,
        path: &Path,
        kind: &str,
        owner_id: &str,
        chat_id: &str,
    ) -> Result<(), StoreError> {
        // 消息库模式下会话可能已经不在文件里（迁移后只写库），
        // 直接 copy 会留一份过期内容，所以从库里导出一份 JSONL。
        let exported = match self.db() {
            Some(db) => db
                .export_jsonl(
                    Self::kind_of_dir(kind),
                    &safe_id(owner_id),
                    &safe_id(chat_id),
                )?
                .map(String::into_bytes),
            None => None,
        };
        if exported.is_none() && !path.is_file() {
            return Ok(());
        }
        let dir = self
            .root
            .join("chat-snapshots")
            .join(kind)
            .join(safe_id(owner_id));
        fs::create_dir_all(&dir)?;
        let target = dir.join(format!(
            "{}-{}-{}-{}.jsonl",
            safe_id(chat_id),
            current_time_ms(),
            std::process::id(),
            Uuid::new_v4().simple()
        ));
        match exported {
            Some(bytes) => atomic_write(&target, &bytes)?,
            None => {
                fs::copy(path, &target)?;
            }
        }
        self.prune_chat_snapshots(&dir)?;
        Ok(())
    }

    fn prune_chat_snapshots(&self, dir: &Path) -> Result<(), StoreError> {
        let mut snapshots = Vec::new();
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("jsonl") {
                snapshots.push(path);
            }
        }
        const KEEP: usize = 10;
        if snapshots.len() <= KEEP {
            return Ok(());
        }
        snapshots.sort_by_key(|path| fs::metadata(path).and_then(|meta| meta.modified()).ok());
        for path in &snapshots[..snapshots.len() - KEEP] {
            let _ = fs::remove_file(path);
        }
        Ok(())
    }

    /// 某条会话的快照目录：`chat-snapshots/<kind>/<owner>/`。
    fn chat_snapshots_dir(&self, kind: &str, owner_id: &str) -> PathBuf {
        self.root
            .join("chat-snapshots")
            .join(kind)
            .join(safe_id(owner_id))
    }

    /// 列出一条会话留下的快照，按时间从新到旧。
    ///
    /// 快照是覆盖类操作（删除、回滚、导入、恢复）自动留的，文件名形如
    /// `<会话>-<毫秒时间戳>-<进程号>-<uuid>.jsonl`，id 直接用文件主干。
    pub fn list_chat_snapshots(
        &self,
        character_id: &str,
        chat_id: &str,
    ) -> Result<Vec<ChatSnapshotInfo>, StoreError> {
        let dir = self.chat_snapshots_dir("characters", character_id);
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let prefix = format!("{}-", safe_id(chat_id));
        let mut out = Vec::new();
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if path.extension().and_then(|ext| ext.to_str()) != Some("jsonl") {
                continue;
            }
            // 只认属于这条会话的快照：同目录下还躺着别的会话的快照。
            if !stem.starts_with(&prefix) {
                continue;
            }
            let created_at_ms = stem[prefix.len()..]
                .split('-')
                .next()
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0);
            out.push(ChatSnapshotInfo {
                id: stem.to_string(),
                created_at_ms,
                bytes: fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0),
            });
        }
        out.sort_by(|a, b| b.created_at_ms.cmp(&a.created_at_ms).then(b.id.cmp(&a.id)));
        Ok(out)
    }

    /// 用某个快照覆盖回会话。覆盖前先给当前状态留一份快照，恢复本身也能反悔。
    pub fn restore_chat_snapshot(
        &self,
        character_id: &str,
        chat_id: &str,
        snapshot_id: &str,
    ) -> Result<ChatFile, StoreError> {
        let id = snapshot_id.trim();
        if id.is_empty() || id.contains(['/', '\\']) || id.contains("..") {
            return Err(StoreError::NotFound(format!("快照 {snapshot_id}")));
        }
        let prefix = format!("{}-", safe_id(chat_id));
        if !id.starts_with(&prefix) {
            return Err(StoreError::NotFound(format!("快照 {snapshot_id}")));
        }
        let source = self
            .chat_snapshots_dir("characters", character_id)
            .join(format!("{id}.jsonl"));
        if !source.is_file() {
            return Err(StoreError::NotFound(format!("快照 {snapshot_id}")));
        }
        let path = self.chat_path(character_id, chat_id);
        self.snapshot_chat_file(&path, "characters", character_id, chat_id)?;
        // 复用写入路径：先落到临时文件再 rename，中途断电不会留下半截会话。
        let chat = parse_chat_bytes(&fs::read(&source)?)?;
        self.save_chat_backed(ChatKind::Character, character_id, chat_id, &chat)?;
        Ok(chat)
    }

    /// 导入 JSONL 聊天记录；`overwrite=false` 时拒绝覆盖已有会话。
    pub fn import_chat_bytes(
        &self,
        character_id: &str,
        chat_id: &str,
        bytes: &[u8],
        overwrite: bool,
    ) -> Result<ChatFile, StoreError> {
        let path = self.chat_path(character_id, chat_id);
        let exists = self.chat_exists(character_id, chat_id);
        if exists && !overwrite {
            return Err(StoreError::Conflict(format!("会话 {chat_id}")));
        }
        let mut chat = ensure_importable_chat(parse_chat_bytes(bytes)?)?;
        backfill_message_ids(&mut chat);
        if exists {
            self.snapshot_chat_file(&path, "characters", character_id, chat_id)?;
        }
        self.save_chat_backed(ChatKind::Character, character_id, chat_id, &chat)?;
        Ok(chat)
    }
    /// 重命名会话文件，返回清洗后的新 id。已有同名会话时拒绝覆盖。
    pub fn rename_chat(
        &self,
        character_id: &str,
        chat_id: &str,
        new_name: &str,
    ) -> Result<String, StoreError> {
        let new_id = safe_id(new_name);
        if new_id.is_empty() {
            return Err(StoreError::Card("会话名不能为空".into()));
        }
        if let Some(db) = self.db() {
            let owner = safe_id(character_id);
            let old = safe_id(chat_id);
            if !db.exists(ChatKind::Character, &owner, &old)? {
                return Err(StoreError::NotFound(format!("会话 {chat_id}")));
            }
            if new_id != old && db.exists(ChatKind::Character, &owner, &new_id)? {
                return Err(StoreError::Conflict(format!("会话 {new_id}")));
            }
            db.rename_chat(ChatKind::Character, &owner, &old, &new_id)?;
            self.after_rename(character_id, &old, &new_id)?;
            return Ok(new_id);
        }
        let from = self.chat_path(character_id, chat_id);
        if !from.exists() {
            return Err(StoreError::NotFound(format!("会话 {chat_id}")));
        }
        let to = self.chat_path(character_id, &new_id);
        if to.exists() && from != to {
            return Err(StoreError::Conflict(format!("会话 {new_id}")));
        }
        fs::rename(&from, &to)?;
        // 向量索引和对话记忆跟着会话走；这两类副产物损坏或不存在都不影响
        // 主聊天文件重命名，但记忆必须改 scope，否则会继续写到旧会话下。
        self.after_rename(character_id, chat_id, &new_id)?;
        Ok(new_id)
    }

    /// 会话改名后，把跟着它走的副产物（向量索引、chat scope 记忆）搬到新名字下。
    fn after_rename(
        &self,
        character_id: &str,
        chat_id: &str,
        new_id: &str,
    ) -> Result<(), StoreError> {
        let old_vector = self
            .vectors_dir()
            .join(safe_id(character_id))
            .join(format!("{}.json", safe_id(chat_id)));
        let new_vector = self
            .vectors_dir()
            .join(safe_id(character_id))
            .join(format!("{}.json", safe_id(new_id)));
        if old_vector.exists() {
            let _ = fs::rename(old_vector, new_vector);
        }
        self.move_chat_memory(character_id, chat_id, new_id)?;
        Ok(())
    }

    /// 删除会话及其向量索引和 chat scope 记忆；索引/记忆删除失败不阻塞
    /// 会话删除，因为主聊天文件才是用户看到的真源。
    pub fn delete_chat(&self, character_id: &str, chat_id: &str) -> Result<(), StoreError> {
        let path = self.chat_path(character_id, chat_id);
        let exists = self.chat_exists(character_id, chat_id);
        if !exists {
            return Err(StoreError::NotFound(format!("会话 {chat_id}")));
        }
        self.snapshot_chat_file(&path, "characters", character_id, chat_id)?;
        if let Some(db) = self.db() {
            db.delete_chat(
                ChatKind::Character,
                &safe_id(character_id),
                &safe_id(chat_id),
            )?;
        }
        if path.exists() {
            fs::remove_file(path)?;
        }
        let vector = self
            .vectors_dir()
            .join(safe_id(character_id))
            .join(format!("{}.json", safe_id(chat_id)));
        if vector.exists() {
            let _ = fs::remove_file(vector);
        }
        self.delete_chat_memory(character_id, chat_id)?;
        Ok(())
    }

    pub fn append_message(
        &self,
        character_id: &str,
        chat_id: &str,
        message: ChatMessage,
    ) -> Result<ChatFile, StoreError> {
        let mut chat = self.load_chat(character_id, chat_id)?;
        chat.messages.push(message);
        self.save_chat(character_id, chat_id, &chat)?;
        Ok(chat)
    }

    /// 消息库模式下追加/改单条之前，先确认库里已经有这个会话的元数据：
    /// 老会话还躺在 JSONL 里时先就地迁移，全新会话则补一条默认 header。
    pub(super) fn ensure_db_chat(
        &self,
        kind: ChatKind,
        owner_id: &str,
        chat_id: &str,
    ) -> Result<(), StoreError> {
        let Some(db) = self.db() else {
            return Ok(());
        };
        let owner = safe_id(owner_id);
        let chat_id = safe_id(chat_id);
        if db.exists(kind, &owner, &chat_id)? {
            return Ok(());
        }
        let path = self.chat_file(kind, &owner, &chat_id);
        if path.is_file() {
            let chat = read_chat_file(&path)?;
            return db.replace_chat(kind, &owner, &chat_id, &chat);
        }
        db.put_header(kind, &owner, &chat_id, &ChatFile::default().header)
    }

    /// 只追加一条消息行。聊天文件本身是 JSONL，追加一行就是合法文件：
    /// 不重读历史、不重写已有内容，单轮落盘成本与历史长度无关。
    /// header 不受影响，所以变量/计时世界书这类 header 变更仍走 `save_chat`。
    pub fn append_chat_line(
        &self,
        character_id: &str,
        chat_id: &str,
        message: &ChatMessage,
    ) -> Result<(), StoreError> {
        if let Some(db) = self.db() {
            let kind = ChatKind::Character;
            self.ensure_db_chat(kind, character_id, chat_id)?;
            db.append(kind, &safe_id(character_id), &safe_id(chat_id), message)?;
            return Ok(());
        }
        let path = self.chat_path(character_id, chat_id);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut line = String::new();
        let size = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        if size == 0 {
            // 空文件时先补 header，否则第一条消息会被当成 header 解析。
            line.push_str(&serde_json::to_string(&ChatFile::default().header)?);
            line.push('\n');
        }
        line.push_str(&serde_json::to_string(message)?);
        line.push('\n');
        let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
        file.write_all(line.as_bytes())?;
        Ok(())
    }

    /// 改一条，只回改完的这一条和改动后的总条数。
    ///
    /// `update_message` 为了兼容老调用方会整份读回来；前端改一个字只要那一条，
    /// 这里在库模式下是「读一行、写一行、数一下」，不再把几万条重读一遍。
    ///
    /// 改写正文、切候选项这类操作**不留快照**：删掉/回滚才是真丢数据，改字改坏了
    /// 重新打一遍就行。会话上万条以后，一份快照等于导一次整份 JSONL，为改错字
    /// 写一份上 G 的备份不划算。
    pub fn update_message_one<F>(
        &self,
        character_id: &str,
        chat_id: &str,
        index: usize,
        update: F,
    ) -> Result<(ChatMessage, usize), StoreError>
    where
        F: FnOnce(&mut ChatMessage),
    {
        if self.db().is_some() {
            let kind = ChatKind::Character;
            self.ensure_db_chat(kind, character_id, chat_id)?;
            let owner = safe_id(character_id);
            let chat = safe_id(chat_id);
            let db = self.db().expect("已确认在消息库模式");
            let Some(mut message) = db.message_at(kind, &owner, &chat, index)? else {
                return Err(StoreError::NotFound(format!("消息 {index}")));
            };
            update(&mut message);
            db.put_at(kind, &owner, &chat, index, &message)?;
            let total = db.count(kind, &owner, &chat)?;
            return Ok((message, total));
        }
        let mut chat = self.load_chat(character_id, chat_id)?;
        let message = chat
            .messages
            .get_mut(index)
            .ok_or_else(|| StoreError::NotFound(format!("消息 {index}")))?;
        update(message);
        let updated = message.clone();
        let total = chat.messages.len();
        self.save_chat(character_id, chat_id, &chat)?;
        Ok((updated, total))
    }

    pub fn update_message<F>(
        &self,
        character_id: &str,
        chat_id: &str,
        index: usize,
        update: F,
    ) -> Result<ChatFile, StoreError>
    where
        F: FnOnce(&mut ChatMessage),
    {
        if self.db().is_some() {
            let kind = ChatKind::Character;
            self.ensure_db_chat(kind, character_id, chat_id)?;
            let owner = safe_id(character_id);
            let chat = safe_id(chat_id);
            let db = self.db().expect("已确认在消息库模式");
            let Some(mut message) = db.message_at(kind, &owner, &chat, index)? else {
                return Err(StoreError::NotFound(format!("消息 {index}")));
            };
            update(&mut message);
            db.put_at(kind, &owner, &chat, index, &message)?;
            return self.load_chat(character_id, chat_id);
        }
        let mut chat = self.load_chat(character_id, chat_id)?;
        if index >= chat.messages.len() {
            return Err(StoreError::NotFound(format!("消息 {index}")));
        }
        // 改字不留快照：真丢数据的是删除和回滚，那里才留。
        let message = chat
            .messages
            .get_mut(index)
            .ok_or_else(|| StoreError::NotFound(format!("消息 {index}")))?;
        update(message);
        self.save_chat(character_id, chat_id, &chat)?;
        Ok(chat)
    }

    pub fn delete_message(
        &self,
        character_id: &str,
        chat_id: &str,
        index: usize,
    ) -> Result<ChatFile, StoreError> {
        if self.db().is_some() {
            let kind = ChatKind::Character;
            self.ensure_db_chat(kind, character_id, chat_id)?;
            let owner = safe_id(character_id);
            let chat = safe_id(chat_id);
            let db = self.db().expect("已确认在消息库模式");
            if db.message_at(kind, &owner, &chat, index)?.is_none() {
                return Err(StoreError::NotFound(format!("消息 {index}")));
            }
            let path = self.chat_path(character_id, chat_id);
            self.snapshot_chat_file(&path, "characters", character_id, chat_id)?;
            db.delete_at(kind, &owner, &chat, index)?;
            return self.load_chat(character_id, chat_id);
        }
        let mut chat = self.load_chat(character_id, chat_id)?;
        if index >= chat.messages.len() {
            return Err(StoreError::NotFound(format!("消息 {index}")));
        }
        let path = self.chat_path(character_id, chat_id);
        self.snapshot_chat_file(&path, "characters", character_id, chat_id)?;
        chat.messages.remove(index);
        self.save_chat(character_id, chat_id, &chat)?;
        Ok(chat)
    }

    /// 按消息 id 找下标。`raw` 也接受旧数据的 `idx-<下标>` 兜底写法；
    /// 找不到返回 `None`，由调用方决定是 400 还是 404。
    pub fn message_index_by_id(
        &self,
        character_id: &str,
        chat_id: &str,
        raw: &str,
    ) -> Result<Option<usize>, StoreError> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Ok(None);
        }
        if self.db().is_some() {
            let kind = ChatKind::Character;
            let owner = safe_id(character_id);
            let chat = safe_id(chat_id);
            let db = self.db().expect("已确认在消息库模式");
            if let Some(index) = db.index_of_id(kind, &owner, &chat, raw)? {
                return Ok(Some(index));
            }
            // 旧数据的 `idx-<下标>` 兜底：只在真的存在这个下标时才算命中。
            let Some(rest) = raw.strip_prefix("idx-") else {
                return Ok(None);
            };
            let Some(index) = rest.parse::<usize>().ok() else {
                return Ok(None);
            };
            if db.message_at(kind, &owner, &chat, index)?.is_some() {
                return Ok(Some(index));
            }
            return Ok(None);
        }
        let chat = self.load_chat(character_id, chat_id)?;
        Ok(chat
            .messages
            .iter()
            .enumerate()
            .find(|(index, message)| message.matches_id(raw, *index))
            .map(|(index, _)| index))
    }

    /// 回到第 `keep_through` 条消息（含），后面的消息全部丢弃。
    /// 落盘前先留快照，快照失败就中止，不能为了回滚把原会话静默截掉。
    /// 已经在末尾时原样返回，不写盘也不产生快照。
    pub fn rollback_chat(
        &self,
        character_id: &str,
        chat_id: &str,
        keep_through: usize,
    ) -> Result<ChatFile, StoreError> {
        if self.db().is_some() {
            let kind = ChatKind::Character;
            self.ensure_db_chat(kind, character_id, chat_id)?;
            let owner = safe_id(character_id);
            let chat = safe_id(chat_id);
            let db = self.db().expect("已确认在消息库模式");
            let len = db.count(kind, &owner, &chat)?;
            if keep_through >= len {
                return Err(StoreError::NotFound(format!("消息 {keep_through}")));
            }
            if keep_through + 1 == len {
                return self.load_chat(character_id, chat_id);
            }
            let path = self.chat_path(character_id, chat_id);
            self.snapshot_chat_file(&path, "characters", character_id, chat_id)?;
            db.truncate_after(kind, &owner, &chat, keep_through)?;
            return self.load_chat(character_id, chat_id);
        }
        let mut chat = self.load_chat(character_id, chat_id)?;
        if keep_through >= chat.messages.len() {
            return Err(StoreError::NotFound(format!("消息 {keep_through}")));
        }
        if keep_through + 1 == chat.messages.len() {
            return Ok(chat);
        }
        let path = self.chat_path(character_id, chat_id);
        self.snapshot_chat_file(&path, "characters", character_id, chat_id)?;
        chat.messages.truncate(keep_through + 1);
        self.save_chat(character_id, chat_id, &chat)?;
        Ok(chat)
    }
}
