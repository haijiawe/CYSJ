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

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, OpenOptions, TryLockError};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use dimworld_domain::{
    ActorProfile, CharacterCard, CharacterExpressions, ChatFile, ChatMessage, GenerationPreset,
    Group, MemoryKind, MemoryRecord, MemoryScope, MemorySource, MemoryVisibility, Persona,
    QuickReply, RegexRule, VariableStore, WorldInfoBook,
};
pub use png_card::{read_card_json, update_card_json, write_card_png};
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
    pub fn try_lock_generation(
        &self,
        kind: &str,
        owner: &str,
        chat: &str,
    ) -> Result<Option<ChatGenerationLease>, StoreError> {
        let root_key = self
            .root
            .canonicalize()
            .unwrap_or_else(|_| self.root.clone());
        let key = format!("{}:{kind}:{owner}:{chat}", root_key.display());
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
}

impl Store {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, StoreError> {
        let store = Self {
            root: root.into(),
            usage_lock: Arc::new(Mutex::new(())),
            memory_lock: Arc::new(Mutex::new(())),
        };
        for dir in [
            store.characters_dir(),
            store.chats_dir_all(),
            store.worlds_dir(),
            store.novel_projects_dir(),
            store.root.join("presets"),
            store.groups_dir(),
            store.group_chats_dir_all(),
            store.root.join("media"),
            store.root.join("vectors"),
            store.usage_dir(),
            store.memory_dir(),
            store.memory_index_dir(),
            store.actors_dir(),
            store.backups_dir(),
            store.locks_dir(),
        ] {
            fs::create_dir_all(dir)?;
        }
        Ok(store)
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
            // 表情集也放在 characters/ 下，但它不是角色卡；不排除会把
            // “白石凛.expressions”解析成一张 Unnamed 角色卡。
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

    pub fn expressions_path(&self, id: &str) -> PathBuf {
        self.characters_dir()
            .join(format!("{}.expressions.json", safe_id(id)))
    }

    /// 读表情集。没有文件不是错误：返回 10 个空占位，后台可以直接补生成。
    pub fn load_expressions(&self, id: &str) -> Result<CharacterExpressions, StoreError> {
        let path = self.expressions_path(id);
        let Some(bytes) = read_optional(&path)? else {
            return Ok(CharacterExpressions::empty(id));
        };
        let mut set: CharacterExpressions = serde_json::from_slice(&bytes)?;
        set.character_id = safe_id(id);
        Ok(set.merged())
    }

    pub fn save_expressions(
        &self,
        set: &CharacterExpressions,
    ) -> Result<CharacterExpressions, StoreError> {
        let mut saved = set.clone().merged();
        saved.character_id = safe_id(&set.character_id);
        if saved.character_id.is_empty() {
            return Err(StoreError::Conflict("表情集缺少角色 id".into()));
        }
        let path = self.expressions_path(&saved.character_id);
        fs::create_dir_all(self.characters_dir())?;
        atomic_write(&path, &serde_json::to_vec_pretty(&saved)?)?;
        Ok(saved)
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

    pub fn list_chats(&self, character_id: &str) -> Result<Vec<String>, StoreError> {
        let dir = self.chats_dir(character_id);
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

    pub fn load_chat(&self, character_id: &str, chat_id: &str) -> Result<ChatFile, StoreError> {
        let path = self.chat_path(character_id, chat_id);
        // 直接读、按 NotFound 回退，避免 `exists()` 与 `read` 之间的窗口：
        // 并发写正在 rename 时，中间的“文件不存在”不能当成错误。
        match fs::read(&path) {
            Ok(bytes) => parse_chat_bytes(&bytes),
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
            for chat_id in self.list_chats(&card.id)? {
                let path = self.chat_path(&card.id, &chat_id);
                // 最近会话列表只需要 header（标题、hidden）和文件时间；
                // 搜索才需要读完整消息。旧实现连 recent 也逐条解析全文，
                // 冷启动时要扫几百个会话文件。
                let (header, hidden, matched) = if query.is_some() {
                    let chat = read_chat_file(&path)?;
                    let hidden = chat.settings().hidden;
                    let matched = collect_matches(&chat.messages, query);
                    (chat.header, hidden, matched)
                } else {
                    let (header, hidden) = read_chat_header(&path)?;
                    (header, hidden, (0, 0, String::new()))
                };
                if hidden {
                    continue;
                }
                if query.is_some() && matched.0 == 0 {
                    continue;
                }
                let updated_at_ms = fs::metadata(&path)
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|duration| duration.as_millis() as u64)
                    .unwrap_or(0);
                let title = chat_title(&header, &chat_id);
                hits.push(ChatSearchHit {
                    kind: "character".into(),
                    character_id: Some(card.id.clone()),
                    group_id: None,
                    chat_id,
                    title,
                    owner_name: card.name.clone(),
                    message_index: matched.1,
                    matched_messages: matched.0,
                    snippet: matched.2,
                    updated_at_ms,
                });
                if query.is_none() && hits.len() >= limit * 4 {
                    continue;
                }
            }
        }
        for group in self.list_groups()? {
            for chat_id in self.list_group_chats(&group.id)? {
                let path = self.group_chat_path(&group.id, &chat_id);
                let (header, hidden, matched) = if query.is_some() {
                    let chat = read_chat_file(&path)?;
                    let hidden = chat.settings().hidden;
                    let matched = collect_matches(&chat.messages, query);
                    (chat.header, hidden, matched)
                } else {
                    let (header, hidden) = read_chat_header(&path)?;
                    (header, hidden, (0, 0, String::new()))
                };
                if hidden {
                    continue;
                }
                if query.is_some() && matched.0 == 0 {
                    continue;
                }
                let updated_at_ms = fs::metadata(&path)
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|duration| duration.as_millis() as u64)
                    .unwrap_or(0);
                let title = chat_title(&header, &chat_id);
                hits.push(ChatSearchHit {
                    kind: "group".into(),
                    character_id: None,
                    group_id: Some(group.id.clone()),
                    chat_id,
                    title,
                    owner_name: group.name.clone(),
                    message_index: matched.1,
                    matched_messages: matched.0,
                    snippet: matched.2,
                    updated_at_ms,
                });
            }
        }
        Ok(hits)
    }

    pub fn save_chat(
        &self,
        character_id: &str,
        chat_id: &str,
        chat: &ChatFile,
    ) -> Result<(), StoreError> {
        write_chat_file(&self.chat_path(character_id, chat_id), chat)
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
        let path = self.chat_path(character_id, chat_id);
        if !path.exists() {
            return Err(StoreError::NotFound(format!("会话 {chat_id}")));
        }
        Ok(fs::read(path)?)
    }

    /// 会话文件是否已存在（按 safe_id 清洗后的名字算）。
    pub fn chat_exists(&self, character_id: &str, chat_id: &str) -> bool {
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
        if !path.is_file() {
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
        fs::copy(path, &target)?;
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

    /// 导入 JSONL 聊天记录；`overwrite=false` 时拒绝覆盖已有会话。
    pub fn import_chat_bytes(
        &self,
        character_id: &str,
        chat_id: &str,
        bytes: &[u8],
        overwrite: bool,
    ) -> Result<ChatFile, StoreError> {
        let path = self.chat_path(character_id, chat_id);
        if path.exists() && !overwrite {
            return Err(StoreError::Conflict(format!("会话 {chat_id}")));
        }
        let chat = ensure_importable_chat(parse_chat_bytes(bytes)?)?;
        if path.exists() {
            self.snapshot_chat_file(&path, "characters", character_id, chat_id)?;
        }
        write_chat_file(&path, &chat)?;
        Ok(chat)
    }
    /// 重命名会话文件，返回清洗后的新 id。已有同名会话时拒绝覆盖。
    pub fn rename_chat(
        &self,
        character_id: &str,
        chat_id: &str,
        new_name: &str,
    ) -> Result<String, StoreError> {
        let from = self.chat_path(character_id, chat_id);
        if !from.exists() {
            return Err(StoreError::NotFound(format!("会话 {chat_id}")));
        }
        let new_id = safe_id(new_name);
        if new_id.is_empty() {
            return Err(StoreError::Card("会话名不能为空".into()));
        }
        let to = self.chat_path(character_id, &new_id);
        if to.exists() && from != to {
            return Err(StoreError::Conflict(format!("会话 {new_id}")));
        }
        fs::rename(&from, &to)?;
        // 向量索引和对话记忆跟着会话走；这两类副产物损坏或不存在都不影响
        // 主聊天文件重命名，但记忆必须改 scope，否则会继续写到旧会话下。
        let old_vector = self
            .vectors_dir()
            .join(safe_id(character_id))
            .join(format!("{}.json", safe_id(chat_id)));
        let new_vector = self
            .vectors_dir()
            .join(safe_id(character_id))
            .join(format!("{}.json", safe_id(&new_id)));
        if old_vector.exists() {
            let _ = fs::rename(old_vector, new_vector);
        }
        self.move_chat_memory(character_id, chat_id, &new_id)?;
        Ok(new_id)
    }

    /// 删除会话及其向量索引和 chat scope 记忆；索引/记忆删除失败不阻塞
    /// 会话删除，因为主聊天文件才是用户看到的真源。
    pub fn delete_chat(&self, character_id: &str, chat_id: &str) -> Result<(), StoreError> {
        let path = self.chat_path(character_id, chat_id);
        if !path.exists() {
            return Err(StoreError::NotFound(format!("会话 {chat_id}")));
        }
        self.snapshot_chat_file(&path, "characters", character_id, chat_id)?;
        fs::remove_file(path)?;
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

    /// 只追加一条消息行。聊天文件本身是 JSONL，追加一行就是合法文件：
    /// 不重读历史、不重写已有内容，单轮落盘成本与历史长度无关。
    /// header 不受影响，所以变量/计时世界书这类 header 变更仍走 `save_chat`。
    pub fn append_chat_line(
        &self,
        character_id: &str,
        chat_id: &str,
        message: &ChatMessage,
    ) -> Result<(), StoreError> {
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
        let mut chat = self.load_chat(character_id, chat_id)?;
        if index >= chat.messages.len() {
            return Err(StoreError::NotFound(format!("消息 {index}")));
        }
        // 先留旧文件快照，再改内存并落盘；快照失败就不写，避免误改不可回滚。
        let path = self.chat_path(character_id, chat_id);
        self.snapshot_chat_file(&path, "characters", character_id, chat_id)?;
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

        let mut branch = ChatFile {
            header: chat.header.clone(),
            messages: chat.messages[..=message_index].to_vec(),
            ..Default::default()
        };
        if !branch.header.is_object() {
            branch.header = serde_json::json!({});
        }
        let header = branch.header.as_object_mut().expect("header 已确保为对象");
        let metadata = header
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
        if let Err(err) = self.save_chat(character_id, &name, &branch) {
            if copied > 0 {
                let _ = self.delete_chat_memory(character_id, &name);
            }
            return Err(err);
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
        let dir = self.group_chats_dir_all().join(safe_id(group_id));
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

    pub fn load_group_chat(&self, group_id: &str, chat_id: &str) -> Result<ChatFile, StoreError> {
        let path = self.group_chat_path(group_id, chat_id);
        if !path.exists() {
            return Ok(ChatFile::default());
        }
        read_chat_file(&path)
    }

    pub fn save_group_chat(
        &self,
        group_id: &str,
        chat_id: &str,
        chat: &ChatFile,
    ) -> Result<(), StoreError> {
        write_chat_file(&self.group_chat_path(group_id, chat_id), chat)
    }

    /// 整份覆盖群会话前留快照；群聊没有单条消息 API，编辑/删除都走全量保存。
    pub fn snapshot_group_chat(&self, group_id: &str, chat_id: &str) -> Result<(), StoreError> {
        let path = self.group_chat_path(group_id, chat_id);
        self.snapshot_chat_file(&path, "groups", group_id, chat_id)
    }

    pub fn export_group_chat_bytes(
        &self,
        group_id: &str,
        chat_id: &str,
    ) -> Result<Vec<u8>, StoreError> {
        let path = self.group_chat_path(group_id, chat_id);
        if !path.exists() {
            return Err(StoreError::NotFound(format!("群会话 {chat_id}")));
        }
        Ok(fs::read(path)?)
    }

    pub fn group_chat_exists(&self, group_id: &str, chat_id: &str) -> bool {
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
        if path.exists() && !overwrite {
            return Err(StoreError::Conflict(format!("群会话 {chat_id}")));
        }
        let chat = ensure_importable_chat(parse_chat_bytes(bytes)?)?;
        if path.exists() {
            self.snapshot_chat_file(&path, "groups", group_id, chat_id)?;
        }
        write_chat_file(&path, &chat)?;
        Ok(chat)
    }

    pub fn rename_group_chat(
        &self,
        group_id: &str,
        chat_id: &str,
        new_name: &str,
    ) -> Result<String, StoreError> {
        let from = self.group_chat_path(group_id, chat_id);
        if !from.exists() {
            return Err(StoreError::NotFound(format!("群会话 {chat_id}")));
        }
        let new_id = safe_id(new_name);
        if new_id.is_empty() {
            return Err(StoreError::Card("会话名不能为空".into()));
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
        if !path.exists() {
            return Err(StoreError::NotFound(format!("群会话 {chat_id}")));
        }
        self.snapshot_chat_file(&path, "groups", group_id, chat_id)?;
        fs::remove_file(path)?;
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
        let (files, bytes) = copy_tree(&self.root, &target, Some(&self.backups_dir()))?;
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

    /// 恢复是破坏性操作：先做一份 `restore-safety`，再清掉当前 data 内容
    /// （保留 `backups/`），最后把快照复制回来。调用方必须显式确认。
    pub fn restore_backup(&self, backup_id: &str) -> Result<BackupInfo, StoreError> {
        let source = self.backup_path(backup_id);
        if !source.exists() || !source.is_dir() {
            return Err(StoreError::NotFound(format!("备份 {backup_id}")));
        }
        let safety = self.create_backup("restore-safety")?;
        for entry in fs::read_dir(&self.root)? {
            let path = entry?.path();
            if path == self.backups_dir() {
                continue;
            }
            if path.is_dir() {
                fs::remove_dir_all(&path)?;
            } else {
                fs::remove_file(&path)?;
            }
        }
        copy_tree(&source, &self.root, None)?;
        // 保证恢复后核心目录仍然存在，空 data 也能继续启动。
        for dir in [
            self.characters_dir(),
            self.chats_dir_all(),
            self.worlds_dir(),
            self.presets_dir(),
            self.groups_dir(),
            self.group_chats_dir_all(),
            self.media_dir(),
            self.vectors_dir(),
            self.usage_dir(),
            self.memory_dir(),
            self.memory_index_dir(),
            self.actors_dir(),
        ] {
            fs::create_dir_all(dir)?;
        }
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

fn copy_tree(src: &Path, dst: &Path, skip: Option<&Path>) -> Result<(u64, u64), StoreError> {
    fs::create_dir_all(dst)?;
    let mut files = 0u64;
    let mut bytes = 0u64;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        if skip.is_some_and(|skip| path == skip) {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            let name = entry.file_name();
            let child = dst.join(&name);
            let (child_files, child_bytes) = copy_tree(&path, &child, skip)?;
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
    if let Ok(chat) = serde_json::from_str::<ChatFile>(text) {
        if !chat.header.is_object() {
            return Err(StoreError::Import("聊天 header 必须是 JSON 对象".into()));
        }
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

fn read_chat_file(path: &Path) -> Result<ChatFile, StoreError> {
    parse_chat_bytes(&fs::read(path)?)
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

/// 返回（命中条数、最近命中下标、摘要）。
fn collect_matches(messages: &[ChatMessage], query: Option<&str>) -> (usize, usize, String) {
    let mut matched = 0usize;
    let mut index = 0usize;
    let mut snippet = String::new();
    for (i, message) in messages.iter().enumerate() {
        let text = message.active_text();
        if text.trim().is_empty() {
            continue;
        }
        match query {
            Some(query) => {
                if text.to_lowercase().contains(query) {
                    matched += 1;
                    index = i;
                    if snippet.is_empty() {
                        snippet = clip_snippet(text);
                    }
                }
            }
            None => {
                index = i;
                snippet = clip_snippet(text);
            }
        }
    }
    (matched, index, snippet)
}

fn write_chat_file(path: &Path, chat: &ChatFile) -> Result<(), StoreError> {
    let mut out = String::new();
    out.push_str(&serde_json::to_string(&chat.header)?);
    out.push('\n');
    for msg in &chat.messages {
        out.push_str(&serde_json::to_string(msg)?);
        out.push('\n');
    }
    atomic_write(path, out.as_bytes())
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
