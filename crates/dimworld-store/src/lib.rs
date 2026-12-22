//! 文件存储层。目录布局沿用 `data/default-user` 式的约定，旧数据可以原样搬进来：
//!
//! ```text
//! data/
//!   characters/<id>.png|json
//!   chats/<character_id>/<chat_id>.jsonl
//!   groups/<group_id>.json
//!   group_chats/<group_id>/<chat_id>.jsonl
//!   worlds/<name>.json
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
    ActorProfile, CharacterCard, ChatFile, ChatLineageNode, ChatMessage, Group, MemoryKind,
    MemoryRecord, MemoryScope, MemorySource, MemoryVisibility, Persona, QuickReply, RegexRule,
    VariableStore, WorldInfoBook,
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
    /// 记忆向量缓存的读写锁，与记忆正文锁分开：保存记忆时会顺手清理向量缓存，
    /// 共用一把非重入锁会在调用点自锁。
    memory_vector_lock: Arc<Mutex<()>>,
    /// 聊天正文的常驻索引。真源是 JSONL 或消息库，这里只是省掉重复解析。
    search_cache: Arc<Mutex<ChatTextCache>>,
    /// 可选的消息库。`None` 时聊天正文照旧走 `chats/**/*.jsonl`；
    /// `Some` 时正文真源换成 SQLite，JSONL 退化成导入/导出格式。
    /// 用 `Arc<RwLock<..>>` 是为了在整库恢复时能先关掉连接、替换文件再重新打开。
    messages: Arc<RwLock<Option<Arc<MessageDb>>>>,
}

mod store;
pub use store::MemoryVectorEntry;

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
        chat.migrate_schema();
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
    .map(|mut chat| {
        chat.migrate_schema();
        chat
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
        // 绝大多数消息读盘时已补过 id，只有缺 id 的旧消息才需要 clone 一份补写。
        if msg.id.trim().is_empty() {
            let mut msg = msg.clone();
            msg.ensure_id();
            out.push_str(&serde_json::to_string(&msg)?);
        } else {
            out.push_str(&serde_json::to_string(msg)?);
        }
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
