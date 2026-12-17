//! 群组与群聊会话存储。

use crate::*;

impl Store {
    // ---------- 群聊 ----------

    pub fn group_path(&self, group_id: &str) -> PathBuf {
        self.groups_dir()
            .join(format!("{}.json", safe_id(group_id)))
    }

    pub fn group_chat_path(&self, group_id: &str, chat_id: &str) -> PathBuf {
        self.group_chats_dir_all()
            .join(safe_id(group_id))
            .join(format!("{}.jsonl", safe_id(chat_id)))
    }

    pub fn list_groups(&self) -> Result<Vec<Group>, StoreError> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.groups_dir())? {
            let path = entry?.path();
            if !path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            {
                continue;
            }
            if let Ok(group) = self.load_group_path(&path) {
                out.push(group);
            }
        }
        out.sort_by_key(|a| a.name.to_lowercase());
        Ok(out)
    }

    pub fn load_group(&self, id: &str) -> Result<Group, StoreError> {
        let path = self.group_path(id);
        if !path.exists() {
            return Err(StoreError::NotFound(format!("群聊 {id}")));
        }
        self.load_group_path(&path)
    }

    fn load_group_path(&self, path: &Path) -> Result<Group, StoreError> {
        let text = fs::read_to_string(path)?;
        let value: serde_json::Value = serde_json::from_str(&text)?;
        let mut group = Group::from_json_value(&value)?;
        if group.id.trim().is_empty() {
            group.id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
        }
        Ok(group)
    }

    pub fn save_group(&self, group: &Group) -> Result<Group, StoreError> {
        let creating = group.id.trim().is_empty();
        let id = if creating {
            let from_name = safe_id(&group.name);
            if from_name.is_empty() {
                Uuid::new_v4().to_string()
            } else {
                from_name
            }
        } else {
            let clean = safe_id(&group.id);
            if clean.is_empty() {
                return Err(StoreError::Conflict("群聊 ID 清洗后为空".into()));
            }
            clean
        };
        // 同 save_character_json：群名里的符号被 safe_id 去掉后可能撞上已有群，
        // 静默覆盖会让老群的成员和会话设置凭空变成新群的。
        if creating && self.group_path(&id).exists() {
            let who = self.load_group(&id).map(|g| g.name).unwrap_or_default();
            return Err(StoreError::Conflict(if who.is_empty() {
                format!("群聊「{id}」已存在，换一个名字再建")
            } else {
                format!(
                    "群聊「{who}」已占用 ID「{id}」，名称里的符号落盘时会被去掉，换一个名字再建"
                )
            }));
        }
        let mut saved = group.clone();
        saved.id = id;
        let json = serde_json::to_vec_pretty(&saved)?;
        atomic_write(&self.group_path(&saved.id), &json)?;
        Ok(saved)
    }

    pub fn delete_group(&self, id: &str) -> Result<(), StoreError> {
        let id = safe_id(id);
        if id.is_empty() {
            return Err(StoreError::NotFound("群聊 ID 清洗后为空".into()));
        }
        let path = self.group_path(&id);
        if !path.exists() {
            return Err(StoreError::NotFound(format!("群聊 {id}")));
        }
        fs::remove_file(path)?;
        // 群定义没了，群会话也不该作为孤儿留在磁盘上；同一群名重建时不会
        // 突然捡回上一次的旧对话。
        let chats = self.group_chats_dir_all().join(&id);
        if chats.exists() {
            fs::remove_dir_all(chats)?;
        }
        Ok(())
    }

    pub fn list_group_chats(&self, group_id: &str) -> Result<Vec<String>, StoreError> {
        let mut out = self.list_chat_files(&self.group_chats_dir_all().join(safe_id(group_id)))?;
        if let Some(db) = self.db() {
            for id in db.list_chats(ChatKind::Group, &safe_id(group_id))? {
                if !out.iter().any(|known| known == &id) {
                    out.push(id);
                }
            }
            out.sort();
        }
        Ok(out)
    }

    pub fn load_group_chat(&self, group_id: &str, chat_id: &str) -> Result<ChatFile, StoreError> {
        if self.db().is_some() {
            return self.load_chat_backed(ChatKind::Group, group_id, chat_id);
        }
        let path = self.group_chat_path(group_id, chat_id);
        if !path.exists() {
            return Ok(ChatFile::default());
        }
        load_session_file(&path)
    }

    pub fn save_group_chat(
        &self,
        group_id: &str,
        chat_id: &str,
        chat: &ChatFile,
    ) -> Result<(), StoreError> {
        self.save_chat_backed(ChatKind::Group, group_id, chat_id, chat)
    }

    /// 整份覆盖群会话前留快照；群聊单独改一条走下面的单条方法，不必整份重写。
    pub fn snapshot_group_chat(&self, group_id: &str, chat_id: &str) -> Result<(), StoreError> {
        let path = self.group_chat_path(group_id, chat_id);
        self.snapshot_chat_file(&path, "groups", group_id, chat_id)
    }

    /// 改群聊的一条，只回这一条和总条数。语义同 `update_message_one`：
    /// 消息库模式下是读一行、写一行；改字不留快照（删除和回滚才留）。
    pub fn update_group_message_one<F>(
        &self,
        group_id: &str,
        chat_id: &str,
        index: usize,
        update: F,
    ) -> Result<(ChatMessage, usize), StoreError>
    where
        F: FnOnce(&mut ChatMessage),
    {
        if self.db().is_some() {
            let kind = ChatKind::Group;
            self.ensure_db_chat(kind, group_id, chat_id)?;
            let owner = safe_id(group_id);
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
        let mut chat = self.load_group_chat(group_id, chat_id)?;
        let message = chat
            .messages
            .get_mut(index)
            .ok_or_else(|| StoreError::NotFound(format!("消息 {index}")))?;
        update(message);
        let updated = message.clone();
        let total = chat.messages.len();
        self.save_group_chat(group_id, chat_id, &chat)?;
        Ok((updated, total))
    }

    /// 删掉群聊的一条，只回删完还剩多少条。返回轻量结果，避免为了一个数字
    /// 把整份会话重新读一遍（一万条以上就是几百毫秒）。
    pub fn delete_group_message(
        &self,
        group_id: &str,
        chat_id: &str,
        index: usize,
    ) -> Result<usize, StoreError> {
        if self.db().is_some() {
            let kind = ChatKind::Group;
            self.ensure_db_chat(kind, group_id, chat_id)?;
            let owner = safe_id(group_id);
            let chat = safe_id(chat_id);
            let db = self.db().expect("已确认在消息库模式");
            if db.message_at(kind, &owner, &chat, index)?.is_none() {
                return Err(StoreError::NotFound(format!("消息 {index}")));
            }
            self.snapshot_group_chat(group_id, chat_id)?;
            db.delete_at(kind, &owner, &chat, index)?;
            return db.count(kind, &owner, &chat);
        }
        let mut chat = self.load_group_chat(group_id, chat_id)?;
        if index >= chat.messages.len() {
            return Err(StoreError::NotFound(format!("消息 {index}")));
        }
        self.snapshot_group_chat(group_id, chat_id)?;
        chat.messages.remove(index);
        let total = chat.messages.len();
        self.save_group_chat(group_id, chat_id, &chat)?;
        Ok(total)
    }

    /// 群聊就地回滚到第 `keep_through` 条（含），后面的截掉；只回剩余条数。
    pub fn rollback_group_chat(
        &self,
        group_id: &str,
        chat_id: &str,
        keep_through: usize,
    ) -> Result<usize, StoreError> {
        if self.db().is_some() {
            let kind = ChatKind::Group;
            self.ensure_db_chat(kind, group_id, chat_id)?;
            let owner = safe_id(group_id);
            let chat = safe_id(chat_id);
            let db = self.db().expect("已确认在消息库模式");
            let len = db.count(kind, &owner, &chat)?;
            if keep_through >= len {
                return Err(StoreError::NotFound(format!("消息 {keep_through}")));
            }
            if keep_through + 1 == len {
                return Ok(len);
            }
            self.snapshot_group_chat(group_id, chat_id)?;
            db.truncate_after(kind, &owner, &chat, keep_through)?;
            return Ok(keep_through + 1);
        }
        let mut chat = self.load_group_chat(group_id, chat_id)?;
        if keep_through >= chat.messages.len() {
            return Err(StoreError::NotFound(format!("消息 {keep_through}")));
        }
        if keep_through + 1 == chat.messages.len() {
            return Ok(chat.messages.len());
        }
        self.snapshot_group_chat(group_id, chat_id)?;
        chat.messages.truncate(keep_through + 1);
        self.save_group_chat(group_id, chat_id, &chat)?;
        Ok(keep_through + 1)
    }

    pub fn export_group_chat_bytes(
        &self,
        group_id: &str,
        chat_id: &str,
    ) -> Result<Vec<u8>, StoreError> {
        if let Some(db) = self.db() {
            let owner = safe_id(group_id);
            let chat = safe_id(chat_id);
            if let Some(text) = db.export_jsonl(ChatKind::Group, &owner, &chat)? {
                return Ok(text.into_bytes());
            }
        }
        let path = self.group_chat_path(group_id, chat_id);
        if !path.exists() {
            return Err(StoreError::NotFound(format!("群会话 {chat_id}")));
        }
        Ok(fs::read(path)?)
    }

    pub fn group_chat_exists(&self, group_id: &str, chat_id: &str) -> bool {
        if let Some(db) = self.db()
            && db
                .exists(ChatKind::Group, &safe_id(group_id), &safe_id(chat_id))
                .unwrap_or(false)
        {
            return true;
        }
        self.group_chat_path(group_id, chat_id).exists()
    }

    pub fn import_group_chat_bytes(
        &self,
        group_id: &str,
        chat_id: &str,
        bytes: &[u8],
        overwrite: bool,
    ) -> Result<ChatFile, StoreError> {
        let path = self.group_chat_path(group_id, chat_id);
        let exists = self.group_chat_exists(group_id, chat_id);
        if exists && !overwrite {
            return Err(StoreError::Conflict(format!("群会话 {chat_id}")));
        }
        let mut chat = ensure_importable_chat(parse_chat_bytes(bytes)?)?;
        backfill_message_ids(&mut chat);
        if exists {
            self.snapshot_chat_file(&path, "groups", group_id, chat_id)?;
        }
        self.save_chat_backed(ChatKind::Group, group_id, chat_id, &chat)?;
        Ok(chat)
    }

    pub fn rename_group_chat(
        &self,
        group_id: &str,
        chat_id: &str,
        new_name: &str,
    ) -> Result<String, StoreError> {
        let new_id = safe_id(new_name);
        if new_id.is_empty() {
            return Err(StoreError::Card("会话名不能为空".into()));
        }
        if let Some(db) = self.db() {
            let owner = safe_id(group_id);
            let old = safe_id(chat_id);
            if !db.exists(ChatKind::Group, &owner, &old)? {
                return Err(StoreError::NotFound(format!("群会话 {chat_id}")));
            }
            if new_id != old && db.exists(ChatKind::Group, &owner, &new_id)? {
                return Err(StoreError::Conflict(format!("群会话 {new_id}")));
            }
            db.rename_chat(ChatKind::Group, &owner, &old, &new_id)?;
            return Ok(new_id);
        }
        let from = self.group_chat_path(group_id, chat_id);
        if !from.exists() {
            return Err(StoreError::NotFound(format!("群会话 {chat_id}")));
        }
        let to = self.group_chat_path(group_id, &new_id);
        if to.exists() && from != to {
            return Err(StoreError::Conflict(format!("群会话 {new_id}")));
        }
        fs::rename(&from, &to)?;
        Ok(new_id)
    }

    pub fn delete_group_chat(&self, group_id: &str, chat_id: &str) -> Result<(), StoreError> {
        let path = self.group_chat_path(group_id, chat_id);
        if !self.group_chat_exists(group_id, chat_id) {
            return Err(StoreError::NotFound(format!("群会话 {chat_id}")));
        }
        self.snapshot_chat_file(&path, "groups", group_id, chat_id)?;
        if let Some(db) = self.db() {
            db.delete_chat(ChatKind::Group, &safe_id(group_id), &safe_id(chat_id))?;
        }
        if path.exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}
