//! 数据目录布局、初始化与消息库句柄。

use crate::*;

impl Store {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, StoreError> {
        let store = Self {
            root: root.into(),
            usage_lock: Arc::new(Mutex::new(())),
            memory_lock: Arc::new(Mutex::new(())),
            memory_vector_lock: Arc::new(Mutex::new(())),
            search_cache: Arc::new(Mutex::new(ChatTextCache::default())),
            messages: Arc::new(RwLock::new(None)),
        };
        store.ensure_dirs()?;
        Ok(store)
    }

    pub(super) fn ensure_dirs(&self) -> Result<(), StoreError> {
        for dir in [
            self.characters_dir(),
            self.character_assets_dir(),
            self.chats_dir_all(),
            self.worlds_dir(),
            self.novel_projects_dir(),
            self.novel_sources_dir(),
            self.groups_dir(),
            self.group_chats_dir_all(),
            self.root.join("media"),
            self.root.join("vectors"),
            self.usage_dir(),
            self.memory_dir(),
            self.memory_index_dir(),
            self.actors_dir(),
            self.backups_dir(),
            self.locks_dir(),
        ] {
            fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    /// 打开（或新建）消息库，把会话正文的真源切到 SQLite。
    /// 老的 `chats/**/*.jsonl` 不会被删：第一次被读到时就地导入，
    /// 之后只写库，文件留在原地当备份。
    pub fn with_messages_db(
        root: impl Into<PathBuf>,
        db: Arc<MessageDb>,
    ) -> Result<Self, StoreError> {
        let store = Self::new(root)?;
        *store
            .messages
            .write()
            .unwrap_or_else(|err| err.into_inner()) = Some(db);
        Ok(store)
    }

    pub fn messages_db(&self) -> Option<Arc<MessageDb>> {
        self.db()
    }

    pub(super) fn db(&self) -> Option<Arc<MessageDb>> {
        self.messages
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .clone()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn chats_dir_all(&self) -> PathBuf {
        self.root.join("chats")
    }

    pub fn worlds_dir(&self) -> PathBuf {
        self.root.join("worlds")
    }

    /// 角色立绘资产根目录：每个角色一个子目录，放 `manifest.json` 与 PNG。
    pub fn character_assets_dir(&self) -> PathBuf {
        self.root.join("character_assets")
    }

    pub fn groups_dir(&self) -> PathBuf {
        self.root.join("groups")
    }

    pub fn group_chats_dir_all(&self) -> PathBuf {
        self.root.join("group_chats")
    }

    pub fn usage_dir(&self) -> PathBuf {
        self.root.join("usage")
    }

    pub fn usage_path(&self) -> PathBuf {
        self.usage_dir().join("usage.jsonl")
    }

    pub fn media_dir(&self) -> PathBuf {
        self.root.join("media")
    }

    pub fn vectors_dir(&self) -> PathBuf {
        self.root.join("vectors")
    }

    pub fn memory_dir(&self) -> PathBuf {
        self.root.join("memory")
    }

    pub fn memory_index_dir(&self) -> PathBuf {
        self.memory_dir().join("index")
    }

    pub fn actors_dir(&self) -> PathBuf {
        self.root.join("actors")
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.root.join("backups")
    }

    pub fn locks_dir(&self) -> PathBuf {
        self.root.join("locks")
    }

    pub fn backup_path(&self, backup_id: &str) -> PathBuf {
        let id = safe_id(backup_id);
        // safe_id 对纯符号会返回空串；直接 join("") 会落到 backups/ 根目录，
        // 后续删除/恢复就会把整个备份库当成目标。空 ID 永远指向一个不存在的
        // 哨兵路径，让所有调用方一致地得到 NotFound。
        if id.is_empty() {
            return self.backups_dir().join(".invalid-backup-id");
        }
        self.backups_dir().join(id)
    }

    /// 备份摘要的旁车文件，放在 `backups/` 内；恢复复制时整个备份目录会被排除，
    /// 不会把摘要当成数据复制回 data 根目录。
    pub(crate) fn backup_meta_path(&self, backup_id: &str) -> PathBuf {
        self.backups_dir()
            .join(format!("{}.json", safe_id(backup_id)))
    }

    pub fn quick_replies_path(&self) -> PathBuf {
        self.root.join("quick_replies.json")
    }

    pub fn regex_rules_path(&self) -> PathBuf {
        self.root.join("regex_rules.json")
    }

    pub fn personas_path(&self) -> PathBuf {
        self.root.join("personas.json")
    }

    pub fn variables_path(&self) -> PathBuf {
        self.root.join("variables.json")
    }

    pub fn chats_dir(&self, character_id: &str) -> PathBuf {
        self.chats_dir_all().join(safe_id(character_id))
    }

    pub fn chat_path(&self, character_id: &str, chat_id: &str) -> PathBuf {
        self.chats_dir(character_id)
            .join(format!("{}.jsonl", safe_id(chat_id)))
    }
}
