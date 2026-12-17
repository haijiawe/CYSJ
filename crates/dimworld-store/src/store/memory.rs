//! 长期记忆的按范围读写、迁移与清理。

use crate::*;

impl Store {
    // ---------- 记忆库 ----------

    /// 每个 scope 一个 JSONL 文件。路径对用户可读，也方便直接备份。
    pub fn memory_path(&self, scope: &MemoryScope) -> PathBuf {
        let base = self.memory_dir();
        match scope {
            MemoryScope::Global => base.join("global.jsonl"),
            MemoryScope::Character { character_id } => base
                .join("characters")
                .join(format!("{}.jsonl", safe_id(character_id))),
            MemoryScope::Chat {
                character_id,
                chat_id,
            } => base
                .join("chats")
                .join(safe_id(character_id))
                .join(format!("{}.jsonl", safe_id(chat_id))),
            MemoryScope::Group { group_id } => base
                .join("groups")
                .join(safe_id(group_id))
                .join("shared.jsonl"),
            MemoryScope::GroupMember {
                group_id,
                character_id,
            } => base
                .join("groups")
                .join(safe_id(group_id))
                .join("members")
                .join(format!("{}.jsonl", safe_id(character_id))),
            MemoryScope::World { world_id } => base
                .join("worlds")
                .join(format!("{}.jsonl", safe_id(world_id))),
        }
    }

    pub fn load_memory(&self, scope: &MemoryScope) -> Result<Vec<MemoryRecord>, StoreError> {
        let path = self.memory_path(scope);
        if !path.exists() {
            return Ok(Vec::new());
        }
        let text = fs::read_to_string(&path)?;
        let mut out = Vec::new();
        for (line_no, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let mut record: MemoryRecord = serde_json::from_str(line).map_err(|err| {
                StoreError::Card(format!(
                    "记忆文件 {} 第 {} 行解析失败: {err}",
                    path.display(),
                    line_no + 1
                ))
            })?;
            // 文件路径就是权威 scope；即使旧记录里 scope 为空或写错，也按文件纠正。
            record.scope = scope.clone();
            if record.id.trim().is_empty() {
                record.id = format!("legacy-{}-{}", safe_id(&scope.owner_key()), line_no);
            }
            if record.created_at_ms == 0 {
                record.created_at_ms = current_time_ms();
            }
            if record.updated_at_ms == 0 {
                record.updated_at_ms = record.created_at_ms;
            }
            out.push(record);
        }
        out.sort_by(|a, b| {
            b.updated_at_ms
                .cmp(&a.updated_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(out)
    }

    /// 新增或更新一条记忆。空 id 自动生成；空 created/updated 自动补时间。
    pub fn save_memory_record(&self, record: &MemoryRecord) -> Result<MemoryRecord, StoreError> {
        if record.text.trim().is_empty() {
            return Err(StoreError::Card("记忆内容不能为空".into()));
        }
        let _guard = memory_guard(&self.memory_lock);
        let mut records = self.load_memory(&record.scope)?;
        let now = current_time_ms();
        let mut saved = record.clone();
        if saved.id.trim().is_empty() {
            saved.id = Uuid::new_v4().to_string();
        }
        if saved.created_at_ms == 0 {
            saved.created_at_ms = now;
        }
        saved.updated_at_ms = now.max(saved.created_at_ms);
        saved.importance = saved.importance.min(100);
        saved.confidence = saved.confidence.clamp(0.0, 1.0);
        if let Some(existing) = records.iter_mut().find(|item| item.id == saved.id) {
            *existing = saved.clone();
        } else {
            records.push(saved.clone());
        }
        self.write_memory(&record.scope, &records)?;
        Ok(saved)
    }

    /// 整段重写。抽取/合并/迁移时一次写多条，避免多次读写。
    pub fn save_memory_records(
        &self,
        scope: &MemoryScope,
        records: &[MemoryRecord],
    ) -> Result<(), StoreError> {
        let _guard = memory_guard(&self.memory_lock);
        let mut normalized = Vec::with_capacity(records.len());
        let now = current_time_ms();
        for record in records {
            let mut item = record.clone();
            item.scope = scope.clone();
            if item.id.trim().is_empty() {
                item.id = Uuid::new_v4().to_string();
            }
            if item.created_at_ms == 0 {
                item.created_at_ms = now;
            }
            if item.updated_at_ms == 0 {
                item.updated_at_ms = item.created_at_ms;
            }
            item.importance = item.importance.min(100);
            item.confidence = item.confidence.clamp(0.0, 1.0);
            normalized.push(item);
        }
        self.write_memory(scope, &normalized)
    }

    pub fn delete_memory(&self, scope: &MemoryScope, id: &str) -> Result<bool, StoreError> {
        let _guard = memory_guard(&self.memory_lock);
        let records = self.load_memory(scope)?;
        if !records.iter().any(|record| record.id == id) {
            return Ok(false);
        }
        let kept: Vec<_> = records
            .into_iter()
            .filter(|record| record.id != id)
            .collect();
        self.write_memory(scope, &kept)?;
        Ok(true)
    }

    /// 隐私删除：物理移除记录，并清掉同 scope 其它记录里对它的
    /// `supersedes` 引用，避免删除后仍能从覆盖链里看到 id。
    pub fn purge_memory(&self, scope: &MemoryScope, id: &str) -> Result<bool, StoreError> {
        let _guard = memory_guard(&self.memory_lock);
        let mut records = self.load_memory(scope)?;
        let before = records.len();
        records.retain(|record| record.id != id);
        if records.len() == before {
            return Ok(false);
        }
        for record in &mut records {
            record.supersedes.retain(|item| item != id);
        }
        self.write_memory(scope, &records)?;
        Ok(true)
    }

    /// 会话重命名时迁移 chat scope 记忆，并把记录里的 scope/source chat_id
    /// 一起改掉。只移动一个文件不够，因为 scope 也存在于每条记录内部。
    pub fn move_chat_memory(
        &self,
        character_id: &str,
        old_chat_id: &str,
        new_chat_id: &str,
    ) -> Result<bool, StoreError> {
        let _guard = memory_guard(&self.memory_lock);
        let old_scope = MemoryScope::Chat {
            character_id: character_id.to_string(),
            chat_id: old_chat_id.to_string(),
        };
        let new_scope = MemoryScope::Chat {
            character_id: character_id.to_string(),
            chat_id: new_chat_id.to_string(),
        };
        let old_path = self.memory_path(&old_scope);
        if !old_path.exists() {
            return Ok(false);
        }
        let records = self.load_memory(&old_scope)?;
        let mut moved: Vec<_> = records
            .into_iter()
            .map(|record| {
                let mut item = record;
                item.scope = new_scope.clone();
                if item.source.chat_kind.is_empty() {
                    item.source.chat_kind = "chat".into();
                }
                if item.source.character_id.is_none() {
                    item.source.character_id = Some(character_id.to_string());
                }
                item.source.chat_id = new_chat_id.to_string();
                item
            })
            .collect();
        // 目标记忆文件可能来自已删除会话的残留；合并时按 id 去重，避免
        // 重命名后旧残留抢先覆盖本次迁移的记录。
        for record in self.load_memory(&new_scope)? {
            if !moved.iter().any(|item| item.id == record.id) {
                moved.push(record);
            }
        }
        self.write_memory(&new_scope, &moved)?;
        fs::remove_file(old_path)?;
        self.cleanup_empty_parents(&old_scope);
        Ok(true)
    }

    /// 删除单个会话的 chat scope 记忆。
    pub fn delete_chat_memory(
        &self,
        character_id: &str,
        chat_id: &str,
    ) -> Result<bool, StoreError> {
        let _guard = memory_guard(&self.memory_lock);
        let scope = MemoryScope::Chat {
            character_id: character_id.to_string(),
            chat_id: chat_id.to_string(),
        };
        let path = self.memory_path(&scope);
        if !path.exists() {
            return Ok(false);
        }
        fs::remove_file(path)?;
        self.cleanup_empty_parents(&scope);
        Ok(true)
    }

    /// 分支复制 chat scope 记忆。只复制消息范围结束于分支点之前的记录；
    /// `include_unbounded` 用于兼容没有 `source.message_to` 的旧记录，仅在
    /// 从最后一条消息分支时带上，避免早期分支看到未来事实。
    pub fn clone_chat_memory(
        &self,
        character_id: &str,
        source_chat_id: &str,
        target_chat_id: &str,
        message_index: usize,
        include_unbounded: bool,
    ) -> Result<usize, StoreError> {
        let _guard = memory_guard(&self.memory_lock);
        let source_scope = MemoryScope::Chat {
            character_id: character_id.to_string(),
            chat_id: source_chat_id.to_string(),
        };
        let target_scope = MemoryScope::Chat {
            character_id: character_id.to_string(),
            chat_id: target_chat_id.to_string(),
        };
        let records = self.load_memory(&source_scope)?;
        let mut copied = 0usize;
        let mut out = Vec::new();
        for record in records {
            let within = match record.source.message_to {
                Some(to) => to <= message_index,
                None => include_unbounded,
            };
            if !within
                || record
                    .source
                    .message_from
                    .is_some_and(|from| from > message_index)
            {
                continue;
            }
            let mut item = record;
            item.id = Uuid::new_v4().to_string();
            item.scope = target_scope.clone();
            item.supersedes.clear();
            if item.source.chat_kind.is_empty() {
                item.source.chat_kind = "chat".into();
            }
            item.source.character_id = Some(character_id.to_string());
            item.source.chat_id = target_chat_id.to_string();
            out.push(item);
            copied += 1;
        }
        self.write_memory(&target_scope, &out)?;
        Ok(copied)
    }

    /// 群被删除时清掉群共享与全部成员私有记忆；群聊记录本身保留在
    /// `group_chats/` 下，用户仍可手动导出，避免连带删掉原始对话。
    pub fn delete_group_memory(&self, group_id: &str) -> Result<bool, StoreError> {
        let dir = self.memory_dir().join("groups").join(safe_id(group_id));
        if !dir.exists() {
            return Ok(false);
        }
        fs::remove_dir_all(dir)?;
        Ok(true)
    }

    /// 世界书删除时清掉 world scope 记忆。
    pub fn delete_world_memory(&self, world_id: &str) -> Result<bool, StoreError> {
        let _guard = memory_guard(&self.memory_lock);
        let scope = MemoryScope::World {
            world_id: world_id.to_string(),
        };
        let path = self.memory_path(&scope);
        if !path.exists() {
            return Ok(false);
        }
        fs::remove_file(path)?;
        self.cleanup_empty_parents(&scope);
        Ok(true)
    }

    /// 删除 actor 侧车。角色卡删除时只清 actor，不删聊天和记忆；这保持了
    /// 原有“删卡不删档”的恢复路径。
    pub fn delete_actor(&self, actor_id: &str) -> Result<bool, StoreError> {
        let path = self.actor_path(actor_id);
        if !path.exists() {
            return Ok(false);
        }
        fs::remove_file(path)?;
        Ok(true)
    }

    fn cleanup_empty_parents(&self, scope: &MemoryScope) {
        let Some(parent) = self.memory_path(scope).parent().map(Path::to_path_buf) else {
            return;
        };
        if !parent.exists() {
            return;
        }
        // 只允许清理 memory 目录下的空目录，绝不能向上删到 data/。
        let memory_root = self.memory_dir();
        let mut current = parent;
        while current.starts_with(&memory_root) && current != memory_root {
            if fs::read_dir(&current).is_ok_and(|mut entries| entries.next().is_none()) {
                let Some(next) = current.parent().map(Path::to_path_buf) else {
                    break;
                };
                let _ = fs::remove_dir(&current);
                current = next;
            } else {
                break;
            }
        }
    }

    /// 把旧 `ChatSettings.memory_summary` 迁移成一条 chat scope 摘要。
    /// 已有摘要记录时返回 false，不重复生成。
    pub fn import_chat_summary(
        &self,
        character_id: &str,
        chat_id: &str,
        summary: &str,
    ) -> Result<bool, StoreError> {
        let summary = summary.trim();
        if summary.is_empty() {
            return Ok(false);
        }
        let scope = MemoryScope::Chat {
            character_id: character_id.to_string(),
            chat_id: chat_id.to_string(),
        };
        let records = self.load_memory(&scope)?;
        if records
            .iter()
            .any(|record| record.kind == MemoryKind::Summary)
        {
            return Ok(false);
        }
        let record = MemoryRecord {
            scope: scope.clone(),
            kind: MemoryKind::Summary,
            text: summary.to_string(),
            importance: 85,
            confidence: 1.0,
            visibility: MemoryVisibility::Shared,
            source: MemorySource {
                chat_kind: "chat".into(),
                character_id: Some(character_id.to_string()),
                chat_id: chat_id.to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        self.save_memory_record(&record)?;
        Ok(true)
    }

    fn write_memory(
        &self,
        scope: &MemoryScope,
        records: &[MemoryRecord],
    ) -> Result<(), StoreError> {
        let mut out = String::new();
        for record in records {
            let mut item = record.clone();
            item.scope = scope.clone();
            out.push_str(&serde_json::to_string(&item)?);
            out.push('\n');
        }
        atomic_write(&self.memory_path(scope), out.as_bytes())
    }
}
