//! 会话分支与消息血缘。

use crate::*;

impl Store {
    // ---------- 分支 ----------

    /// 从 `message_index` 处快照出一个新聊天，即创建分支：
    /// 新聊天复制 `0..=index`，源消息 `extra.branches` 记录分支名，
    /// header 写入 `main_chat` 和 `integrity`。
    pub fn create_branch(
        &self,
        character_id: &str,
        chat_id: &str,
        message_index: usize,
        branch_name: Option<&str>,
    ) -> Result<String, StoreError> {
        let chat = self.load_chat(character_id, chat_id)?;
        if message_index >= chat.messages.len() {
            return Err(StoreError::NotFound(format!("消息 {message_index}")));
        }
        let existing = self.list_chats(character_id)?;
        let base_name = branch_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(safe_id)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                let chat = safe_id(chat_id);
                if chat.is_empty() {
                    "branch".to_string()
                } else {
                    format!("{chat}_branch")
                }
            });
        let mut name = base_name.clone();
        let mut n = 2;
        while existing.iter().any(|id| id == &name) {
            name = format!("{base_name}_{n}");
            n += 1;
        }

        // 分支 header 在源 header 上加三条标记：主会话、完整性校验、分叉点。
        let mut header = chat.header.clone();
        if !header.is_object() {
            header = serde_json::json!({});
        }
        let header_obj = header.as_object_mut().expect("header 已确保为对象");
        let metadata = header_obj
            .entry("chat_metadata")
            .or_insert_with(|| serde_json::json!({}));
        if !metadata.is_object() {
            *metadata = serde_json::json!({});
        }
        let metadata = metadata
            .as_object_mut()
            .expect("chat_metadata 已确保为对象");
        metadata.insert("main_chat".into(), serde_json::json!(chat_id));
        metadata.insert(
            "integrity".into(),
            serde_json::json!(Uuid::new_v4().to_string()),
        );
        metadata.insert("branch_name".into(), serde_json::json!(name));
        // 记下分叉点，前端画检查点链时不用靠"分支当前长度"倒推（分支之后还会变长）。
        metadata.insert("branch_index".into(), serde_json::json!(message_index));
        // 先把能确定在分支点之前的记忆复制到新会话；没有消息范围的旧记忆
        // 只在从最后一条分支时复制，避免把“未来事实”带进早期分支。
        let branch_is_at_tail = message_index + 1 == chat.messages.len();
        let copied = self.clone_chat_memory(
            character_id,
            chat_id,
            &name,
            message_index,
            branch_is_at_tail,
        )?;
        let branch = match self.db() {
            // 库里直接复制前缀，不用把整份会话读进内存再写一遍。
            Some(db) => {
                let kind = ChatKind::Character;
                let owner = safe_id(character_id);
                match db.clone_prefix(kind, &owner, &safe_id(chat_id), &name, Some(message_index)) {
                    Ok(mut branch) => {
                        branch.header = header;
                        branch
                    }
                    Err(err) => {
                        if copied > 0 {
                            let _ = self.delete_chat_memory(character_id, &name);
                        }
                        return Err(err);
                    }
                }
            }
            None => ChatFile {
                header,
                messages: chat.messages[..=message_index].to_vec(),
                ..Default::default()
            },
        };
        if let Err(err) = self.save_chat_backed(ChatKind::Character, character_id, &name, &branch) {
            if copied > 0 {
                let _ = self.delete_chat_memory(character_id, &name);
            }
            return Err(err);
        }

        // 源消息上记一笔分支名，检查点链从这里长出去。
        if self.db().is_some() {
            let kind = ChatKind::Character;
            let owner = safe_id(character_id);
            let source = safe_id(chat_id);
            let db = self.db().expect("已确认在消息库模式");
            if let Some(mut message) = db.message_at(kind, &owner, &source, message_index)? {
                if !message.extra.is_object() {
                    message.extra = serde_json::json!({});
                }
                let extra = message.extra.as_object_mut().expect("extra 已确保为对象");
                let branches = extra
                    .entry("branches")
                    .or_insert_with(|| serde_json::json!([]));
                if !branches.is_array() {
                    *branches = serde_json::json!([]);
                }
                branches
                    .as_array_mut()
                    .expect("branches 已确保为数组")
                    .push(serde_json::json!(name));
                db.put_at(kind, &owner, &source, message_index, &message)?;
            }
            return Ok(name);
        }

        let mut source = chat;
        let message = source
            .messages
            .get_mut(message_index)
            .ok_or_else(|| StoreError::NotFound(format!("消息 {message_index}")))?;
        if !message.extra.is_object() {
            message.extra = serde_json::json!({});
        }
        let extra = message.extra.as_object_mut().expect("extra 已确保为对象");
        let branches = extra
            .entry("branches")
            .or_insert_with(|| serde_json::json!([]));
        if !branches.is_array() {
            *branches = serde_json::json!([]);
        }
        branches
            .as_array_mut()
            .expect("branches 已确保为数组")
            .push(serde_json::json!(name));
        self.save_chat(character_id, chat_id, &source)?;
        Ok(name)
    }

    /// 分支谱系：把该角色下所有会话汇总成一层节点，前端据此画"检查点链"。
    ///
    /// 主会话 `parent` 为空；分支从 `chat_metadata.main_chat` / `branch_index`
    /// 取父会话和分叉点。老分支没有 `branch_index` 时 `branch_at` 为 `None`，
    /// 仍然能挂到父会话下面。
    pub fn chat_lineage(&self, character_id: &str) -> Result<Vec<ChatLineageNode>, StoreError> {
        let mut nodes = Vec::new();
        for chat_id in self.list_chats(character_id)? {
            let Ok(chat) = self.load_chat(character_id, &chat_id) else {
                continue;
            };
            let metadata = chat.header.get("chat_metadata");
            let text = |key: &str| {
                metadata
                    .and_then(|value| value.get(key))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string)
            };
            nodes.push(ChatLineageNode {
                chat_id,
                branch_name: text("branch_name").unwrap_or_default(),
                parent: text("main_chat"),
                branch_at: metadata
                    .and_then(|value| value.get("branch_index"))
                    .and_then(Value::as_u64)
                    .map(|index| index as usize),
                messages: chat.messages.len(),
                children: 0,
            });
        }
        let parents: Vec<String> = nodes
            .iter()
            .filter_map(|node| node.parent.clone())
            .collect();
        for node in &mut nodes {
            node.children = parents
                .iter()
                .filter(|parent| **parent == node.chat_id)
                .count();
        }
        nodes.sort_by(|a, b| a.chat_id.cmp(&b.chat_id));
        Ok(nodes)
    }
}
