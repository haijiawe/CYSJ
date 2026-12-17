//! 数据目录备份、恢复与安全回滚。

use crate::*;

impl Store {
    // ---------- 备份与恢复 ----------

    /// 把除 `backups/` 之外的 data 目录复制成一个快照。快照是普通目录，
    /// 用户可以自己拷到移动硬盘；恢复时会先自动再做一份 `restore-safety`。
    pub fn create_backup(&self, label: &str) -> Result<BackupInfo, StoreError> {
        let now = current_time_ms();
        let safe_label = safe_id(label);
        let base = if safe_label.is_empty() {
            format!("backup-{now}")
        } else {
            format!("backup-{now}-{safe_label}")
        };
        let mut id = base.clone();
        let mut n = 2;
        while self.backup_path(&id).exists() {
            id = format!("{base}-{n}");
            n += 1;
        }
        let target = self.backup_path(&id);
        fs::create_dir_all(&target)?;
        let db = self.db();
        // 消息库走 SQLite 自己的快照导出，不能直接复制定时变化的 db/wal/shm。
        let mut skip_names = vec!["messages.db-wal", "messages.db-shm"];
        if db.is_some() {
            skip_names.push("messages.db");
        }
        if let Err(err) = copy_tree_filtered(
            &self.root,
            &target,
            Some(&self.backups_dir()),
            &self.root,
            &skip_names,
        ) {
            let _ = fs::remove_dir_all(&target);
            return Err(err);
        }
        if let Some(db) = db
            && let Err(err) = db.backup_to(&target.join("messages.db"))
        {
            let _ = fs::remove_dir_all(&target);
            return Err(err);
        }
        let (files, bytes) = path_stats(&target)?;
        let info = BackupInfo {
            id,
            label: label.trim().to_string(),
            created_at_ms: now,
            files,
            bytes,
        };
        self.write_backup_meta(&info)?;
        Ok(info)
    }

    fn write_backup_meta(&self, info: &BackupInfo) -> Result<(), StoreError> {
        let path = self.backup_meta_path(&info.id);
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_vec(info)?)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn list_backups(&self) -> Result<Vec<BackupInfo>, StoreError> {
        let dir = self.backups_dir();
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if !path.is_dir() {
                continue;
            }
            let Some(id) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let label = id
                .strip_prefix("backup-")
                .and_then(|rest| rest.split_once('-').map(|(_, label)| label))
                .unwrap_or("")
                .replace('_', " ");
            let created_at_ms = id
                .strip_prefix("backup-")
                .and_then(|rest| rest.split('-').next())
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0);
            // 新备份会写旁车摘要，列表不必每次递归扫全部文件；旧备份或
            // 摘要损坏时退回 path_stats，保证兼容和可自愈。
            let cached = fs::read(self.backup_meta_path(id))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<BackupInfo>(&bytes).ok())
                .filter(|info| info.id == id);
            let info = match cached {
                Some(info) => info,
                None => {
                    let (files, bytes) = path_stats(&path)?;
                    BackupInfo {
                        id: id.to_string(),
                        label,
                        created_at_ms,
                        files,
                        bytes,
                    }
                }
            };
            out.push(info);
        }
        out.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        Ok(out)
    }

    fn messages_slot_put(&self, db: Option<Arc<MessageDb>>) {
        *self.messages.write().unwrap_or_else(|err| err.into_inner()) = db;
    }

    /// 独占取出消息库句柄；若还有别的任务持有 Arc，直接拒绝恢复。
    fn take_messages_db_for_restore(&self) -> Result<Option<Arc<MessageDb>>, StoreError> {
        let mut slot = self.messages.write().unwrap_or_else(|err| err.into_inner());
        let Some(db) = slot.take() else {
            return Ok(None);
        };
        if Arc::strong_count(&db) > 1 {
            *slot = Some(db);
            return Err(StoreError::Conflict(
                "消息库正被其他任务使用，请稍后再恢复".into(),
            ));
        }
        Ok(Some(db))
    }

    fn reopen_messages_db(&self, path: Option<&Path>) -> Result<(), StoreError> {
        let Some(path) = path else {
            return Ok(());
        };
        let db = MessageDb::open(path)?;
        self.messages_slot_put(Some(Arc::new(db)));
        Ok(())
    }

    /// 恢复是破坏性操作：先把快照完整复制到临时目录并校验，再在独占状态
    /// 下关闭消息库、留 `restore-safety`、切换目录；任何一步失败都尽力回滚并
    /// 重新打开原消息库，避免留下半删除数据。调用方必须显式确认。
    pub fn restore_backup(&self, backup_id: &str) -> Result<BackupInfo, StoreError> {
        let source = self.backup_path(backup_id);
        if !source.exists() || !source.is_dir() {
            return Err(StoreError::NotFound(format!("备份 {backup_id}")));
        }
        let staging = fresh_restore_temp(&self.root, ".restore-stage-");
        let rollback = fresh_restore_temp(&self.root, ".restore-old-");

        // 1. 只在临时目录里复制并核对；此阶段完全不碰现有数据。
        let staged_stats = match copy_tree_filtered(
            &source,
            &staging,
            None,
            &source,
            &["messages.db-shm", "locks", "backups"],
        ) {
            Ok(stats) => stats,
            Err(err) => {
                let _ = fs::remove_dir_all(&staging);
                return Err(err);
            }
        };
        let actual_stats = match path_stats(&staging) {
            Ok(stats) => stats,
            Err(err) => {
                let _ = fs::remove_dir_all(&staging);
                return Err(err);
            }
        };
        if actual_stats != staged_stats {
            let _ = fs::remove_dir_all(&staging);
            return Err(StoreError::Import(
                "恢复快照校验失败：临时副本不完整".into(),
            ));
        }

        // 2. 关掉消息库连接，Windows 才能替换被 SQLite 打开的文件。
        let old_db = match self.take_messages_db_for_restore() {
            Ok(db) => db,
            Err(err) => {
                let _ = fs::remove_dir_all(&staging);
                return Err(err);
            }
        };
        let old_db_path = old_db
            .as_ref()
            .and_then(|db| db.path().map(Path::to_path_buf));
        if let Some(db) = old_db.as_ref()
            && let Err(err) = db.checkpoint()
        {
            self.messages_slot_put(old_db);
            let _ = fs::remove_dir_all(&staging);
            return Err(err);
        }
        drop(old_db);

        // 3. 做恢复前安全备份；失败则恢复原连接，现有数据没有被删除。
        let safety = match self.create_backup("restore-safety") {
            Ok(info) => info,
            Err(err) => {
                let reopen = self.reopen_messages_db(old_db_path.as_deref());
                let _ = fs::remove_dir_all(&staging);
                return Err(combine_restore_error(err, reopen));
            }
        };

        // 4. 分两步切换：旧条目先挪进 rollback，新条目再从 staging 挪进根。
        //    backups/ 和 locks/ 原地保留，避免把运行期锁文件搬走。
        let mut moved_old: Vec<OsString> = Vec::new();
        let mut moved_new: Vec<OsString> = Vec::new();
        let swap = (|| -> Result<(), StoreError> {
            let backups = self.backups_dir();
            let locks = self.locks_dir();
            fs::create_dir_all(&rollback)?;
            move_children(
                &self.root,
                &rollback,
                &[&backups, &locks, &staging, &rollback],
                &mut moved_old,
            )?;
            move_children(
                &staging,
                &self.root,
                &[&backups, &locks, &staging, &rollback],
                &mut moved_new,
            )?;
            Ok(())
        })();
        if let Err(err) = swap {
            move_named_back(&self.root, &staging, &moved_new);
            move_named_back(&rollback, &self.root, &moved_old);
            let reopen = self.reopen_messages_db(old_db_path.as_deref());
            let _ = fs::remove_dir_all(&staging);
            let _ = fs::remove_dir_all(&rollback);
            return Err(combine_restore_error(err, reopen));
        }

        // 5. 重建核心目录并重新打开恢复后的消息库；失败则整体回滚。
        let after_swap = self
            .ensure_dirs()
            .and_then(|_| self.reopen_messages_db(old_db_path.as_deref()));
        if let Err(err) = after_swap {
            self.messages_slot_put(None);
            move_named_back(&self.root, &staging, &moved_new);
            move_named_back(&rollback, &self.root, &moved_old);
            let reopen = self.reopen_messages_db(old_db_path.as_deref());
            let _ = fs::remove_dir_all(&staging);
            let _ = fs::remove_dir_all(&rollback);
            return Err(combine_restore_error(err, reopen));
        }

        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_dir_all(&rollback);
        Ok(safety)
    }

    pub fn delete_backup(&self, backup_id: &str) -> Result<(), StoreError> {
        let path = self.backup_path(backup_id);
        if !path.exists() {
            return Err(StoreError::NotFound(format!("备份 {backup_id}")));
        }
        if path.is_dir() {
            fs::remove_dir_all(path)?;
        } else {
            fs::remove_file(path)?;
        }
        match fs::remove_file(self.backup_meta_path(backup_id)) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        Ok(())
    }
}
