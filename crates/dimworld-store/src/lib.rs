//! 文件存储层。目录布局沿用 `data/default-user` 式的约定，旧数据可以原样搬进来：
//!
//! ```text
//! data/
//!   characters/<id>.png|json
//!   chats/<character_id>/<chat_id>.jsonl
//!   groups/<group_id>.json
//!   group_chats/<group_id>/<chat_id>.jsonl
//!   worlds/<name>.json
//!   presets/<name>.json
//! ```
//!
//! 写文件统一走“临时文件 + rename”，避免流式生成中途崩溃把聊天写坏。

#[path = "cards/png.rs"]
mod png_card;

mod message_db;
pub use message_db::{ChatKind, MessageDb};

mod search_index;

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, OpenOptions, TryLockError};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use dimworld_domain::{
    ActorProfile, CharacterCard, ChatFile, ChatLineageNode, ChatMessage, GenerationPreset, Group,
    MemoryKind, MemoryRecord, MemoryScope, MemorySource, MemoryVisibility, Persona, QuickReply,
    RegexRule, VariableStore, WorldInfoBook,
};
pub use png_card::{read_card_json, update_card_json, write_card_png};
use search_index::{ChatRef, ChatTextCache, Stamp};
use serde::{Deserialize, Serialize};

/// 记忆锁只负责同一进程内「先读后写」的顺序，持锁线程 panic 会让锁中毒，
/// 但盘上的记录本身没坏；此时取回内层继续走，比让整个 store 直接崩掉更合理。
fn memory_guard<T>(lock: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|err| err.into_inner())
}
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON 错误: {0}")]
    Json(#[from] serde_json::Error),
    #[error("角色卡错误: {0}")]
    Card(String),
    #[error("导入错误: {0}")]
    Import(String),
    #[error("找不到: {0}")]
    NotFound(String),
    #[error("已存在: {0}")]
    Conflict(String),
}

/// 生成期租约。按 `数据目录:kind:owner:chat` 同时做进程内互斥和 OS 文件锁，
/// Drop 时自动释放。文件锁覆盖“两个进程打开同一数据目录”的情况；锁文件
/// 保留在 `locks/`，不删除，避免解锁与新建文件之间的 inode 竞态。
#[derive(Debug)]
pub struct ChatGenerationLease {
    key: String,
    file: Option<std::fs::File>,
}

impl Drop for ChatGenerationLease {
    fn drop(&mut self) {
        // 先关闭文件句柄释放 OS 锁，再从进程内集合移除。
        let _ = self.file.take();
        if let Some(leases) = GENERATION_LEASES.get()
            && let Ok(mut leases) = leases.lock()
        {
            leases.remove(&self.key);
        }
    }
}

static GENERATION_LEASES: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn lease_file_name(key: &str) -> String {
    // FNV-1a 64 位：稳定、短、无额外依赖。完整 key 仍留在进程内，
    // 文件名只承担跨进程互斥，哈希碰撞概率足够低。
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in key.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("lease-{hash:016x}.lock")
}

impl Store {
    fn lease_key(&self, kind: &str, owner: &str, chat: &str) -> String {
        let root_key = self
            .root
            .canonicalize()
            .unwrap_or_else(|_| self.root.clone());
        format!("{}:{kind}:{owner}:{chat}", root_key.display())
    }

    pub fn try_lock_generation(
        &self,
        kind: &str,
        owner: &str,
        chat: &str,
    ) -> Result<Option<ChatGenerationLease>, StoreError> {
        let key = self.lease_key(kind, owner, chat);
        let leases = GENERATION_LEASES.get_or_init(|| Mutex::new(HashSet::new()));
        {
            let mut guard = leases
                .lock()
                .map_err(|_| StoreError::Conflict("生成租约锁不可用".into()))?;
            if !guard.insert(key.clone()) {
                return Ok(None);
            }
        }

        let path = self.locks_dir().join(lease_file_name(&key));
        let file = match OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)
        {
            Ok(file) => file,
            Err(err) => {
                if let Ok(mut guard) = leases.lock() {
                    guard.remove(&key);
                }
                return Err(err.into());
            }
        };
        match file.try_lock() {
            Ok(()) => Ok(Some(ChatGenerationLease {
                key,
                file: Some(file),
            })),
            Err(TryLockError::WouldBlock) => {
                if let Ok(mut guard) = leases.lock() {
                    guard.remove(&key);
                }
                Ok(None)
            }
            Err(TryLockError::Error(err)) => {
                if let Ok(mut guard) = leases.lock() {
                    guard.remove(&key);
                }
                Err(err.into())
            }
        }
    }

    /// 这个会话当前是否有生成任务在跑。用于在流式回复结束整份写回前，
    /// 阻止编辑/删除/回滚等修改被过期快照覆盖。
    pub fn generation_active(
        &self,
        kind: &str,
        owner: &str,
        chat: &str,
    ) -> Result<bool, StoreError> {
        let key = self.lease_key(kind, owner, chat);
        let leases = GENERATION_LEASES.get_or_init(|| Mutex::new(HashSet::new()));
        {
            let guard = leases
                .lock()
                .map_err(|_| StoreError::Conflict("生成租约锁不可用".into()))?;
            if guard.contains(&key) {
                return Ok(true);
            }
        }
        let path = self.locks_dir().join(lease_file_name(&key));
        if !path.exists() {
            return Ok(false);
        }
        let file = OpenOptions::new().read(true).write(true).open(&path)?;
        match file.try_lock() {
            Ok(()) => {
                let _ = file.unlock();
                Ok(false)
            }
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(err)) => Err(err.into()),
        }
    }
}

/// 一次成功生成的最小用量记录。只记录 token 数，不保存提示词正文。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UsageRecord {
    /// UTC 天数，从 1970-01-01 起算；按天聚合和每日配额都用它。
    pub day_index: u64,
    pub timestamp_ms: u64,
    /// `chat` 或 `group`。
    pub kind: String,
    pub model: String,
    pub character: String,
    pub chat: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

impl UsageRecord {
    pub fn total_tokens(&self) -> u64 {
        self.prompt_tokens.saturating_add(self.completion_tokens)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UsageTotals {
    pub requests: u64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UsageSummary {
    pub day_index: u64,
    pub requests: u64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub by_model: BTreeMap<String, UsageTotals>,
}

impl UsageSummary {
    fn add(&mut self, record: &UsageRecord) {
        self.requests = self.requests.saturating_add(1);
        self.prompt_tokens = self.prompt_tokens.saturating_add(record.prompt_tokens);
        self.completion_tokens = self
            .completion_tokens
            .saturating_add(record.completion_tokens);
        self.total_tokens = self.total_tokens.saturating_add(record.total_tokens());
        let entry = self.by_model.entry(record.model.clone()).or_default();
        entry.requests = entry.requests.saturating_add(1);
        entry.prompt_tokens = entry.prompt_tokens.saturating_add(record.prompt_tokens);
        entry.completion_tokens = entry
            .completion_tokens
            .saturating_add(record.completion_tokens);
        entry.total_tokens = entry.total_tokens.saturating_add(record.total_tokens());
    }
}

/// 当前 UTC 天数。这里不引入日期库：每日配额只需要稳定的日界线，
/// 用量接口同时返回 `day_index`，不伪装成本地日历日期。
pub fn current_day_index() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() / 86_400)
        .unwrap_or(0)
}

/// 记忆记录用的毫秒时间戳。没有引入 chrono：排序只需要单调的时间。
pub fn current_time_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct BackupInfo {
    pub id: String,
    pub label: String,
    pub created_at_ms: u64,
    pub files: u64,
    pub bytes: u64,
}

/// 某条会话的一份快照。`id` 是文件名主干，恢复时原样回传。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ChatSnapshotInfo {
    pub id: String,
    pub created_at_ms: u64,
    pub bytes: u64,
}

/// 跨角色/群的聊天检索结果。只带一条命中摘要，避免把整段聊天塞给侧栏。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatSearchHit {
    /// `character` 或 `group`。
    pub kind: String,
    pub character_id: Option<String>,
    pub group_id: Option<String>,
    pub chat_id: String,
    pub title: String,
    /// 角色名或群名。
    pub owner_name: String,
    pub message_index: usize,
    pub matched_messages: usize,
    pub snippet: String,
    pub updated_at_ms: u64,
}

/// 会话的一段消息。给分页接口和前端虚拟滚动用：几万条的会话不该整份吐给前端。
#[derive(Debug, Clone, Default)]
pub struct ChatPage {
    pub header: Value,
    pub total: usize,
    pub offset: usize,
    pub messages: Vec<ChatMessage>,
}

/// 文件存储的唯一入口。
///
/// 全部方法都是同步 `std::fs`，跑在调用方线程上。这是按“本地目录、单用户、单文件
/// 都小”的前提选的：省掉一层 async 包装，读写逻辑能直着写。代价是阻塞——axum
/// handler 目前直接调这些方法，等于在 tokio worker 上做一次短阻塞，本地单人使用
/// 感知不到。
///
/// 要接并发请求、网络盘或大文件之前，先在这一层外面加 `spawn_blocking` 适配，
/// 别逐个把方法改成 async：调用方要的是“读完给我”，不关心底下是线程池还是 epoll。
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
    usage_lock: Arc<Mutex<()>>,
    memory_lock: Arc<Mutex<()>>,
    /// 聊天正文的常驻索引。真源是 JSONL 或消息库，这里只是省掉重复解析。
    search_cache: Arc<Mutex<ChatTextCache>>,
    /// 可选的消息库。`None` 时聊天正文照旧走 `chats/**/*.jsonl`；
    /// `Some` 时正文真源换成 SQLite，JSONL 退化成导入/导出格式。
    /// 用 `Arc<RwLock<..>>` 是为了在整库恢复时能先关掉连接、替换文件再重新打开。
    messages: Arc<RwLock<Option<Arc<MessageDb>>>>,
}

impl Store {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, StoreError> {
        let store = Self {
            root: root.into(),
            usage_lock: Arc::new(Mutex::new(())),
            memory_lock: Arc::new(Mutex::new(())),
            search_cache: Arc::new(Mutex::new(ChatTextCache::default())),
            messages: Arc::new(RwLock::new(None)),
        };
        store.ensure_dirs()?;
        Ok(store)
    }

    fn ensure_dirs(&self) -> Result<(), StoreError> {
        for dir in [
            self.characters_dir(),
            self.chats_dir_all(),
            self.worlds_dir(),
            self.novel_projects_dir(),
            self.novel_sources_dir(),
            self.root.join("presets"),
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

    fn db(&self) -> Option<Arc<MessageDb>> {
        self.messages
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .clone()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn characters_dir(&self) -> PathBuf {
        self.root.join("characters")
    }

    /// 用户上传的角色主头像与角色卡 PNG 分开存：角色卡 PNG 里还有 `chara`/`ccv3`
    /// 元数据，直接覆盖会丢卡；独立文件也让“换图”不影响角色数据。
    pub fn character_avatar_path(&self, id: &str) -> PathBuf {
        self.characters_dir()
            .join(format!("{}.avatar.png", safe_id(id)))
    }

    pub fn has_character_avatar(&self, id: &str) -> bool {
        self.character_avatar_path(id).exists()
            || self
                .characters_dir()
                .join(format!("{}.png", safe_id(id)))
                .exists()
    }

    /// 只统计用户上传的侧车头像；角色卡 PNG 是默认头像，不算“自定义”。
    pub fn has_custom_character_avatar(&self, id: &str) -> bool {
        self.character_avatar_path(id).exists()
    }

    pub fn save_character_avatar(&self, id: &str, bytes: &[u8]) -> Result<(), StoreError> {
        if bytes.len() < 8 || !bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a])
        {
            return Err(StoreError::Card("头像必须是 PNG 图片".into()));
        }
        let id = safe_id(id);
        if id.is_empty() {
            return Err(StoreError::NotFound("角色 id 为空".into()));
        }
        self.load_character(&id)?;
        atomic_write(&self.character_avatar_path(&id), bytes)
    }

    pub fn delete_character_avatar(&self, id: &str) -> Result<(), StoreError> {
        let path = self.character_avatar_path(id);
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    pub fn chats_dir_all(&self) -> PathBuf {
        self.root.join("chats")
    }

    pub fn worlds_dir(&self) -> PathBuf {
        self.root.join("worlds")
    }

    /// 小说项目/草稿与章节记录；一个项目一个 JSON，不把整本书塞进世界书。
    pub fn novel_projects_dir(&self) -> PathBuf {
        self.root.join("novel_projects")
    }

    /// 小说章节原文索引：按内容哈希存正文与元信息，供整本拆章和全文检索。
    pub fn novel_sources_dir(&self) -> PathBuf {
        self.root.join("novel_sources")
    }

    fn novel_source_paths(&self, hash: &str) -> (PathBuf, PathBuf) {
        let safe = safe_id(hash);
        let dir = self.novel_sources_dir();
        (
            dir.join(format!("{safe}.txt")),
            dir.join(format!("{safe}.json")),
        )
    }

    pub fn save_novel_source(
        &self,
        hash: &str,
        meta: &Value,
        text: &str,
    ) -> Result<(), StoreError> {
        let hash = safe_id(hash);
        if hash.is_empty() || !hash.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return Err(StoreError::Conflict("小说原文哈希无效".into()));
        }
        let (text_path, meta_path) = self.novel_source_paths(&hash);
        let mut meta = meta.clone();
        if let Some(object) = meta.as_object_mut() {
            object.insert("hash".into(), Value::String(hash.clone()));
            object.insert("chars".into(), serde_json::json!(text.chars().count()));
        }
        atomic_write(&text_path, text.as_bytes())?;
        atomic_write(&meta_path, &serde_json::to_vec_pretty(&meta)?)
    }

    pub fn load_novel_source(&self, hash: &str) -> Result<Value, StoreError> {
        let (text_path, meta_path) = self.novel_source_paths(hash);
        if !text_path.exists() || !meta_path.exists() {
            return Err(StoreError::NotFound(format!("小说原文 {hash}")));
        }
        let meta = fs::read_to_string(meta_path)?;
        let mut value: Value = serde_json::from_str(&meta)?;
        let text = fs::read_to_string(text_path)?;
        value["content"] = Value::String(text);
        Ok(value)
    }

    /// 只列出元信息（不读正文），全文搜索时再按需打开 `.txt`。
    pub fn list_novel_sources(&self) -> Result<Vec<Value>, StoreError> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.novel_sources_dir())? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let text = fs::read_to_string(&path)?;
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                out.push(value);
            }
        }
        out.sort_by(|a, b| {
            b.get("indexed_at_ms")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .cmp(&a.get("indexed_at_ms").and_then(Value::as_u64).unwrap_or(0))
        });
        Ok(out)
    }

    pub fn read_novel_source_text(&self, hash: &str) -> Result<String, StoreError> {
        let (text_path, _) = self.novel_source_paths(hash);
        if !text_path.exists() {
            return Err(StoreError::NotFound(format!("小说原文 {hash}")));
        }
        Ok(fs::read_to_string(text_path)?)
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

    pub fn presets_dir(&self) -> PathBuf {
        self.root.join("presets")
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
    fn backup_meta_path(&self, backup_id: &str) -> PathBuf {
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

    // ---------- 角色卡 ----------

    pub fn list_characters(&self) -> Result<Vec<CharacterCard>, StoreError> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.characters_dir())? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if ext != "png" && ext != "json" {
                continue;
            }
            // 旧版本的表情差分文件也放在 characters/ 下；它不是角色卡，
            // 不排除会把“白石凛.expressions”解析成一张 Unnamed 角色卡。
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".expressions.json"))
            {
                continue;
            }
            if let Ok(card) = self.load_character_path(&path) {
                out.push(card);
            }
        }
        out.sort_by_key(|a| a.name.to_lowercase());
        Ok(out)
    }

    pub fn load_character(&self, id: &str) -> Result<CharacterCard, StoreError> {
        let png = self.characters_dir().join(format!("{}.png", safe_id(id)));
        if let Some(bytes) = read_optional(&png)? {
            return card_from_bytes(&png, &bytes);
        }
        let json = self.characters_dir().join(format!("{}.json", safe_id(id)));
        if let Some(bytes) = read_optional(&json)? {
            return card_from_bytes(&json, &bytes);
        }
        Err(StoreError::NotFound(format!("角色卡 {id}")))
    }

    fn load_character_path(&self, path: &Path) -> Result<CharacterCard, StoreError> {
        let bytes = fs::read(path)?;
        card_from_bytes(path, &bytes)
    }

    /// 导入 PNG 角色卡；`id_hint` 为空时按名字生成文件名。
    pub fn import_png(
        &self,
        bytes: &[u8],
        id_hint: Option<&str>,
    ) -> Result<CharacterCard, StoreError> {
        let value = read_card_json(bytes)?;
        let mut card = CharacterCard::from_card_json(&value);
        let id = id_hint
            .map(safe_id)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                let from_name = safe_id(&card.name);
                if from_name.is_empty() {
                    Uuid::new_v4().to_string()
                } else {
                    from_name
                }
            });
        fs::write(self.characters_dir().join(format!("{id}.png")), bytes)?;
        // 新导入的卡自带头像；旧的自定义头像不能盖住它。
        let _ = fs::remove_file(self.character_avatar_path(&id));
        card.id = id;
        Ok(card)
    }

    pub fn save_character_json(&self, card: &CharacterCard) -> Result<CharacterCard, StoreError> {
        let creating = card.id.trim().is_empty();
        let id = if creating {
            let from_name = safe_id(&card.name);
            if from_name.is_empty() {
                Uuid::new_v4().to_string()
            } else {
                from_name
            }
        } else {
            safe_id(&card.id)
        };
        // 新建时 ID 由名字派生，而 safe_id 会丢掉符号：「阿澈❤」和「阿澈!」都落到
        // 「阿澈」。不拦的话第二个角色会直接覆盖第一个的文件，用户只看到角色莫名
        // 换了人。改名（card.id 非空）不在此列，那是用户明确指定目标。
        if creating {
            let png = self.characters_dir().join(format!("{id}.png"));
            let json = self.characters_dir().join(format!("{id}.json"));
            if png.exists() || json.exists() {
                let who = self.load_character(&id).map(|c| c.name).unwrap_or_default();
                return Err(StoreError::Conflict(if who.is_empty() {
                    format!("角色「{id}」已存在，换一个名字再建")
                } else {
                    format!(
                        "角色「{who}」已占用 ID「{id}」，名称里的符号落盘时会被去掉，换一个名字再建"
                    )
                }));
            }
        }
        let mut saved = card.clone();
        saved.id = id.clone();
        let json = serde_json::to_vec_pretty(&saved.to_card_json())?;
        let png = self.characters_dir().join(format!("{id}.png"));
        if png.exists() {
            // 已有头像卡：只换 chara 块，保留像素头像。
            let bytes = fs::read(&png)?;
            let updated = update_card_json(&bytes, &serde_json::to_string(&saved.to_card_json())?)?;
            atomic_write(&png, &updated)?;
        } else {
            atomic_write(&self.characters_dir().join(format!("{id}.json")), &json)?;
        }
        Ok(saved)
    }

    /// 导出成 PNG 角色卡（自定义头像 + chara 块；没有头像时用 1x1 占位）。
    pub fn export_character_png(&self, id: &str) -> Result<Vec<u8>, StoreError> {
        let card = self.load_character(id)?;
        let json = serde_json::to_string(&card.to_card_json())?;
        let avatar = self.character_avatar_path(id);
        if avatar.exists() {
            let bytes = fs::read(avatar)?;
            return update_card_json(&bytes, &json);
        }
        // 没有自定义头像时，角色卡自带的 PNG 才是用户看到的头像；直接从它
        // 复制一份并重写 `chara` 块，不能退回 1x1 占位把原图丢掉。
        let card_png = self.characters_dir().join(format!("{}.png", safe_id(id)));
        if card_png.exists() {
            let bytes = fs::read(card_png)?;
            return update_card_json(&bytes, &json);
        }
        write_card_png(&json, 1)
    }

    /// 删除角色卡文件；聊天记录保留在 `chats/<id>`，便于误删后恢复。
    pub fn delete_character(&self, id: &str) -> Result<(), StoreError> {
        let id = safe_id(id);
        let mut removed = false;
        for ext in ["png", "json"] {
            let path = self.characters_dir().join(format!("{id}.{ext}"));
            if path.exists() {
                fs::remove_file(path)?;
                removed = true;
            }
        }
        let avatar = self.character_avatar_path(&id);
        if avatar.exists() {
            fs::remove_file(avatar)?;
            removed = true;
        }
        if removed {
            Ok(())
        } else {
            Err(StoreError::NotFound(format!("角色卡 {id}")))
        }
    }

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
    fn list_chat_files(&self, dir: &Path) -> Result<Vec<String>, StoreError> {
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
    fn load_chat_backed(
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
    fn save_chat_backed(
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
    fn snapshot_chat_file(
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
    fn ensure_db_chat(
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

    // ---------- actor sidecar ----------

    pub fn actor_path(&self, actor_id: &str) -> PathBuf {
        self.actors_dir()
            .join(format!("{}.json", safe_id(actor_id)))
    }

    pub fn load_actor(&self, actor_id: &str) -> Result<ActorProfile, StoreError> {
        let path = self.actor_path(actor_id);
        if !path.exists() {
            return Err(StoreError::NotFound(format!("actor {actor_id}")));
        }
        let text = fs::read_to_string(path)?;
        let mut profile: ActorProfile = serde_json::from_str(&text)?;
        profile.id = actor_id.to_string();
        restrict_actor_memory_policy(&mut profile);
        Ok(profile)
    }

    pub fn save_actor(&self, profile: &ActorProfile) -> Result<ActorProfile, StoreError> {
        let id = if profile.id.trim().is_empty() {
            let from_name = safe_id(&profile.display_name);
            if from_name.is_empty() {
                Uuid::new_v4().to_string()
            } else {
                from_name
            }
        } else {
            let clean = safe_id(&profile.id);
            if clean.is_empty() {
                return Err(StoreError::Conflict("actor ID 清洗后为空".into()));
            }
            clean
        };
        let mut saved = profile.clone();
        saved.id = id;
        restrict_actor_memory_policy(&mut saved);
        atomic_write(
            &self.actor_path(&saved.id),
            &serde_json::to_vec_pretty(&saved)?,
        )?;
        Ok(saved)
    }

    pub fn list_actors(&self) -> Result<Vec<ActorProfile>, StoreError> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.actors_dir())? {
            let path = entry?.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                && let Ok(text) = fs::read_to_string(&path)
                && let Ok(mut profile) = serde_json::from_str::<ActorProfile>(&text)
            {
                if profile.id.trim().is_empty() {
                    profile.id = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or_default()
                        .to_string();
                }
                restrict_actor_memory_policy(&mut profile);
                out.push(profile);
            }
        }
        out.sort_by(|a, b| {
            a.display_name
                .to_lowercase()
                .cmp(&b.display_name.to_lowercase())
        });
        Ok(out)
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

    // ---------- token 用量 ----------

    /// 追加一条用量记录。文件只追加不重写；进程内互斥避免多路流式生成
    /// 同时写同一行时交叉。跨进程仍建议只跑一个 Dimworld 服务实例。
    pub fn append_usage(&self, record: &UsageRecord) -> Result<(), StoreError> {
        let _guard = self
            .usage_lock
            .lock()
            .map_err(|_| StoreError::Card("用量账本锁已中毒".into()))?;
        let mut record = record.clone();
        if record.day_index == 0 {
            record.day_index = current_day_index();
        }
        if record.timestamp_ms == 0 {
            record.timestamp_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_millis() as u64)
                .unwrap_or(0);
        }
        let line = serde_json::to_string(&record)?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.usage_path())?;
        writeln!(file, "{line}")?;
        Ok(())
    }

    /// 读取并聚合指定 UTC 天数的用量。坏行跳过，不让一条残缺记录导致
    /// 整个配额接口 500；如果文件不存在，返回全零。
    pub fn usage_summary(&self, day_index: u64) -> Result<UsageSummary, StoreError> {
        let path = self.usage_path();
        let mut summary = UsageSummary {
            day_index,
            ..Default::default()
        };
        if !path.exists() {
            return Ok(summary);
        }
        let text = fs::read_to_string(path)?;
        for line in text.lines() {
            let Ok(record) = serde_json::from_str::<UsageRecord>(line) else {
                continue;
            };
            if record.day_index == day_index {
                summary.add(&record);
            }
        }
        Ok(summary)
    }

    // ---------- 快捷回复与正则规则 ----------

    pub fn load_quick_replies(&self) -> Result<Vec<QuickReply>, StoreError> {
        let path = self.quick_replies_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
    }

    pub fn save_quick_replies(&self, items: &[QuickReply]) -> Result<(), StoreError> {
        atomic_write(
            &self.quick_replies_path(),
            &serde_json::to_vec_pretty(items)?,
        )
    }

    pub fn load_regex_rules(&self) -> Result<Vec<RegexRule>, StoreError> {
        let path = self.regex_rules_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
    }

    pub fn save_regex_rules(&self, items: &[RegexRule]) -> Result<(), StoreError> {
        atomic_write(&self.regex_rules_path(), &serde_json::to_vec_pretty(items)?)
    }

    // ---------- Persona ----------

    pub fn load_personas(&self) -> Result<Vec<Persona>, StoreError> {
        let path = self.personas_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
    }

    pub fn save_personas(&self, items: &[Persona]) -> Result<(), StoreError> {
        atomic_write(&self.personas_path(), &serde_json::to_vec_pretty(items)?)
    }

    // ---------- 全局变量 ----------

    pub fn load_global_variables(&self) -> Result<BTreeMap<String, Value>, StoreError> {
        let path = self.variables_path();
        match fs::read_to_string(&path) {
            Ok(text) => Ok(serde_json::from_str(&text)?),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(err) => Err(err.into()),
        }
    }

    pub fn save_global_variables(
        &self,
        variables: &BTreeMap<String, Value>,
    ) -> Result<(), StoreError> {
        let path = self.variables_path();
        let bytes = serde_json::to_vec_pretty(variables)?;
        // 变量多半没变（普通对话没有变量宏），每轮都重写只会制造无谓的
        // rename 窗口和磁盘写；内容相同直接跳过。
        if fs::read(&path).is_ok_and(|existing| existing == bytes) {
            return Ok(());
        }
        atomic_write(&path, &bytes)
    }

    pub fn load_variable_store(&self, chat: &ChatFile) -> Result<VariableStore, StoreError> {
        Ok(VariableStore {
            chat: chat.variables(),
            global: self.load_global_variables()?,
        })
    }

    // ---------- 预设 ----------

    pub fn list_presets(&self) -> Result<Vec<String>, StoreError> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.presets_dir())? {
            let path = entry?.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            {
                out.push(stem.to_string());
            }
        }
        out.sort();
        Ok(out)
    }

    pub fn load_preset(&self, name: &str) -> Result<GenerationPreset, StoreError> {
        let path = self.presets_dir().join(format!("{}.json", safe_id(name)));
        if !path.exists() {
            return Err(StoreError::NotFound(format!("预设 {name}")));
        }
        let value: serde_json::Value = serde_json::from_str(&fs::read_to_string(path)?)?;
        Ok(serde_json::from_value(value)?)
    }

    pub fn save_preset(&self, name: &str, preset: &GenerationPreset) -> Result<(), StoreError> {
        let json = serde_json::to_vec_pretty(preset)?;
        atomic_write(
            &self.presets_dir().join(format!("{}.json", safe_id(name))),
            &json,
        )
    }

    /// 预设名清洗后会不会撞上已有文件。新建（POST）用它拦冲突，
    /// 保存（PUT）不用——那本来就是覆盖语义。
    pub fn preset_exists(&self, name: &str) -> bool {
        self.presets_dir()
            .join(format!("{}.json", safe_id(name)))
            .exists()
    }

    pub fn delete_preset(&self, name: &str) -> Result<(), StoreError> {
        let path = self.presets_dir().join(format!("{}.json", safe_id(name)));
        if !path.exists() {
            return Err(StoreError::NotFound(format!("预设 {name}")));
        }
        fs::remove_file(path)?;
        Ok(())
    }

    // ---------- 世界书 ----------

    pub fn load_world(&self, name: &str) -> Result<WorldInfoBook, StoreError> {
        let path = self.worlds_dir().join(format!("{}.json", safe_id(name)));
        if !path.exists() {
            return Ok(WorldInfoBook::default());
        }
        let text = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn save_world(&self, name: &str, book: &WorldInfoBook) -> Result<(), StoreError> {
        let json = serde_json::to_vec_pretty(book)?;
        atomic_write(
            &self.worlds_dir().join(format!("{}.json", safe_id(name))),
            &json,
        )
    }

    pub fn world_exists(&self, name: &str) -> bool {
        self.worlds_dir()
            .join(format!("{}.json", safe_id(name)))
            .exists()
    }

    pub fn delete_world(&self, name: &str) -> Result<(), StoreError> {
        let path = self.worlds_dir().join(format!("{}.json", safe_id(name)));
        if !path.exists() {
            return Err(StoreError::NotFound(format!("世界书 {name}")));
        }
        fs::remove_file(path)?;
        Ok(())
    }

    // ---------- 小说项目 ----------

    fn novel_project_path(&self, id: &str) -> PathBuf {
        self.novel_projects_dir()
            .join(format!("{}.json", safe_id(id)))
    }

    pub fn save_novel_project(&self, id: &str, project: &Value) -> Result<(), StoreError> {
        if safe_id(id).trim().is_empty() {
            return Err(StoreError::Conflict("小说项目 id 不能为空".into()));
        }
        let json = serde_json::to_vec_pretty(project)?;
        atomic_write(&self.novel_project_path(id), &json)
    }

    pub fn load_novel_project(&self, id: &str) -> Result<Value, StoreError> {
        let path = self.novel_project_path(id);
        if !path.exists() {
            return Err(StoreError::NotFound(format!("小说项目 {id}")));
        }
        let text = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn list_novel_projects(&self) -> Result<Vec<Value>, StoreError> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.novel_projects_dir())? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let text = fs::read_to_string(&path)?;
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                out.push(value);
            }
        }
        out.sort_by(|a, b| {
            b.get("updated_at_ms")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .cmp(&a.get("updated_at_ms").and_then(Value::as_u64).unwrap_or(0))
        });
        Ok(out)
    }

    pub fn delete_novel_project(&self, id: &str) -> Result<(), StoreError> {
        let path = self.novel_project_path(id);
        if !path.exists() {
            return Err(StoreError::NotFound(format!("小说项目 {id}")));
        }
        fs::remove_file(path)?;
        Ok(())
    }
}

/// 递归复制目录与普通文件；`skip_root_names` 只对 `root` 直属条目生效，
/// 用于备份时排除正在使用的 SQLite 文件，避免误伤子目录里的同名文件。
fn copy_tree_filtered(
    src: &Path,
    dst: &Path,
    skip: Option<&Path>,
    root: &Path,
    skip_root_names: &[&str],
) -> Result<(u64, u64), StoreError> {
    fs::create_dir_all(dst)?;
    let mut files = 0u64;
    let mut bytes = 0u64;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        if skip.is_some_and(|skip| path == skip) {
            continue;
        }
        if src == root
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with(".restore-") || skip_root_names.contains(&name)
                })
        {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            let name = entry.file_name();
            let child = dst.join(&name);
            let (child_files, child_bytes) =
                copy_tree_filtered(&path, &child, skip, root, skip_root_names)?;
            files += child_files;
            bytes += child_bytes;
        } else if file_type.is_file() {
            let name = entry.file_name();
            fs::copy(&path, dst.join(&name))?;
            files += 1;
            bytes += entry.metadata()?.len();
        }
    }
    Ok((files, bytes))
}

fn fresh_restore_temp(root: &Path, prefix: &str) -> PathBuf {
    let stamp = current_time_ms();
    let mut path = root.join(format!("{prefix}{stamp}"));
    let mut n = 2;
    while path.exists() {
        path = root.join(format!("{prefix}{stamp}-{n}"));
        n += 1;
    }
    path
}

fn move_children(
    src: &Path,
    dst: &Path,
    skip: &[&Path],
    moved: &mut Vec<OsString>,
) -> Result<(), StoreError> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        if skip.iter().any(|item| path == *item) {
            continue;
        }
        let name = entry.file_name();
        let target = dst.join(&name);
        if target.exists() {
            return Err(StoreError::Conflict(format!(
                "恢复目标已存在同名条目：{}",
                target.display()
            )));
        }
        fs::rename(&path, &target)?;
        moved.push(name);
    }
    Ok(())
}

fn move_named_back(from: &Path, to: &Path, names: &[OsString]) {
    for name in names {
        let src = from.join(name);
        let dst = to.join(name);
        if src.exists() && !dst.exists() {
            let _ = fs::rename(&src, &dst);
        }
    }
}

fn combine_restore_error(primary: StoreError, reopen: Result<(), StoreError>) -> StoreError {
    match reopen {
        Ok(()) => primary,
        Err(err) => StoreError::Import(format!("{primary}；重新打开消息库失败：{err}")),
    }
}

fn path_stats(path: &Path) -> Result<(u64, u64), StoreError> {
    let mut files = 0u64;
    let mut bytes = 0u64;
    if path.is_file() {
        return Ok((1, path.metadata()?.len()));
    }
    if !path.is_dir() {
        return Ok((0, 0));
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let (child_files, child_bytes) = path_stats(&entry.path())?;
        files += child_files;
        bytes += child_bytes;
    }
    Ok((files, bytes))
}

fn parse_chat_bytes(bytes: &[u8]) -> Result<ChatFile, StoreError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|error| StoreError::Import(format!("聊天文件不是 UTF-8：{error}")))?
        .trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return Ok(ChatFile::default());
    }

    // 先接受完整的 ChatFile JSON；JSONL 不是单个 JSON，解析失败后再按行解析。
    if let Ok(mut chat) = serde_json::from_str::<ChatFile>(text) {
        if !chat.header.is_object() {
            return Err(StoreError::Import("聊天 header 必须是 JSON 对象".into()));
        }
        backfill_message_ids(&mut chat);
        return Ok(chat);
    }

    let mut lines = text
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty());
    let (first_index, first) = lines
        .next()
        .ok_or_else(|| StoreError::Import("聊天文件为空".into()))?;
    let first_value: Value = serde_json::from_str(first).map_err(|error| {
        StoreError::Import(format!("第 {} 行不是合法 JSON：{error}", first_index + 1))
    })?;

    // 兼容没有 header、直接以消息开头的 JSONL；真正的 header 不应带 mes 字段。
    let (header, messages) = if first_value.get("mes").and_then(Value::as_str).is_some() {
        (
            ChatFile::default().header,
            vec![parse_chat_message_value(first_value, first_index + 1)?],
        )
    } else {
        if !first_value.is_object() {
            return Err(StoreError::Import("聊天 header 必须是 JSON 对象".into()));
        }
        (first_value, Vec::new())
    };

    let mut messages = messages;
    for (index, line) in lines {
        let value: Value = serde_json::from_str(line).map_err(|error| {
            StoreError::Import(format!("第 {} 行不是合法 JSON：{error}", index + 1))
        })?;
        messages.push(parse_chat_message_value(value, index + 1)?);
    }
    Ok(ChatFile {
        header,
        messages,
        ..Default::default()
    })
}

fn parse_chat_message_value(value: Value, line: usize) -> Result<ChatMessage, StoreError> {
    if !value.get("mes").is_some_and(Value::is_string) {
        return Err(StoreError::Import(format!(
            "第 {line} 行不是合法聊天消息：缺少字符串 mes"
        )));
    }
    serde_json::from_value(value)
        .map_err(|error| StoreError::Import(format!("第 {line} 行不是合法聊天消息：{error}")))
}

fn ensure_importable_chat(chat: ChatFile) -> Result<ChatFile, StoreError> {
    if chat.messages.is_empty() {
        return Err(StoreError::Import("聊天文件没有消息".into()));
    }
    Ok(chat)
}

fn read_chat_header(path: &Path) -> Result<(Value, bool), StoreError> {
    let file = fs::File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut first = String::new();
    if reader.read_line(&mut first)? == 0 {
        return Ok((ChatFile::default().header, false));
    }
    let first = first.trim_start_matches('\u{feff}').trim();
    if first.is_empty() {
        return Ok((ChatFile::default().header, false));
    }
    let Ok(value) = serde_json::from_str::<Value>(first) else {
        // 兼容老式的“多行完整 JSON”文件：首行不是独立 JSON 时才回退整读。
        let chat = read_chat_file(path)?;
        let hidden = chat.settings().hidden;
        return Ok((chat.header, hidden));
    };
    // 极老的文件第一行直接是消息，没有 header。
    if value.get("mes").is_some() {
        return Ok((ChatFile::default().header, false));
    }
    let header = value.get("header").cloned().unwrap_or(value);
    if !header.is_object() {
        return Ok((ChatFile::default().header, false));
    }
    let chat = ChatFile {
        header: header.clone(),
        ..Default::default()
    };
    Ok((header, chat.settings().hidden))
}

/// 读一份会话文件（单聊/群聊都走这里）：缺 id 的消息当场补，并且把补好的
/// 结果写回文件——否则同一份文件每读一次都会拿到新 id，前端和书签攥着的
/// id 立刻失效。写失败不影响本次读取，只是下次会再生成一批。
fn load_session_file(path: &Path) -> Result<ChatFile, StoreError> {
    let mut chat = parse_chat_bytes(&fs::read(path)?)?;
    if backfill_message_ids(&mut chat) {
        let _ = write_chat_file(path, &chat);
    }
    Ok(chat)
}

fn read_chat_file(path: &Path) -> Result<ChatFile, StoreError> {
    let mut chat = parse_chat_bytes(&fs::read(path)?)?;
    // 只读场景（搜索、导演视图）也要能拿到 id，这里补在内存里，不动文件。
    backfill_message_ids(&mut chat);
    Ok(chat)
}

/// 全局记忆和群共享记忆只属于导演/舞台层。旧 actor sidecar 里可能还写着
/// true，读写时统一收紧，避免演员绕过导演看到全场底牌。
fn restrict_actor_memory_policy(profile: &mut ActorProfile) {
    profile.memory_policy.allow_global = false;
    profile.memory_policy.allow_group_shared = false;
}

fn chat_title(header: &serde_json::Value, chat_id: &str) -> String {
    header
        .get("chat_metadata")
        .and_then(|meta| meta.get("title"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .unwrap_or(chat_id)
        .to_string()
}

fn clip_snippet(text: &str) -> String {
    let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let clipped: String = compact.chars().take(100).collect();
    if compact.chars().count() > 100 {
        format!("{clipped}…")
    } else {
        clipped
    }
}

/// 文件修改时间（毫秒），拿不到就返回 0。排序只用于“最近”展示，不值得报错。
fn file_mtime_ms(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn write_chat_file(path: &Path, chat: &ChatFile) -> Result<(), StoreError> {
    let mut out = String::new();
    out.push_str(&serde_json::to_string(&chat.header)?);
    out.push('\n');
    for msg in &chat.messages {
        // 旧会话没有消息 id：落盘时补上，之后下标变了 id 也不变。
        let mut msg = msg.clone();
        msg.ensure_id();
        out.push_str(&serde_json::to_string(&msg)?);
        out.push('\n');
    }
    atomic_write(path, out.as_bytes())
}

/// 读出来的消息都保证带 id：旧文件缺这一列时补一个。返回是否补过，
/// 补过就顺手写回文件——否则同一份文件每读一次都会拿到新 id，前端和
/// 书签攥着的 id 立刻失效。
fn backfill_message_ids(chat: &mut ChatFile) -> bool {
    let mut filled = false;
    for message in chat.messages.iter_mut() {
        filled |= message.ensure_id();
    }
    filled
}

/// 文件名清洗：保留字母/数字/CJK，其它字符变 `_`，限制长度避免 Windows 路径炸掉。
/// 先把 `%E5%8C%97...` 这类 URL 片段还原成 UTF-8：axum 的路由参数保留百分号编码，
/// 浏览器访问中文角色/群名时路径一定是编码过的。
pub fn safe_id(input: &str) -> String {
    let trimmed = percent_decode(input).trim().to_string();
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if ch.is_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else if ch == ' ' {
            out.push('_');
        }
    }
    // 64 是字节上限，不能直接 String::truncate：中文/emoji 跨过边界时
    // truncate 会 panic。向前退到最近的字符边界，保留完整字符。
    if out.len() > 64 {
        let mut end = 64;
        while end > 0 && !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
    }
    out.trim_matches('_').to_string()
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(high), Some(low)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push(high * 16 + low);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, StoreError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

fn card_from_bytes(path: &Path, bytes: &[u8]) -> Result<CharacterCard, StoreError> {
    let id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string();
    let value = if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    {
        read_card_json(bytes)?
    } else {
        serde_json::from_slice(bytes)?
    };
    let mut card = CharacterCard::from_card_json(&value);
    card.id = id;
    Ok(card)
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // 临时名必须唯一：多个请求同时写同一个文件时，固定 `xxx.tmp` 会互相覆盖，
    // 后到的那个 rename 会拿到“找不到文件”。存成 `xxx.<pid>.<seq>.tmp` 后
    // 每个写入者拿自己的临时名，最后一个 rename 生效，读到的永远是完整 JSON。
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("{}.{seq}.tmp", std::process::id()));
    fs::write(&tmp, bytes)?;
    // `rename` 在 Unix 和 Windows 上都会覆盖目标；先删目标既多一次系统调用，
    // 又会留出一个“文件不存在”的窗口，被并发读取当成空聊天。
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
