//! HTTP/SSE 层。
//!
//! 两种复用方式：
//! 1. 单独跑：`dimworld-cli` 调 [`router`] + `axum::serve`；
//! 2. 挂进已有服务：`app.nest("/Dimworld", dimworld_api::router(state))`。

use std::collections::{BTreeMap, HashMap};
use std::convert::Infallible;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use axum::body::Bytes;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    middleware::{self, Next},
};
pub use dimworld_agent::Hooks as AgentHooks;
use dimworld_agent::{AgentCancellation, AgentSteer, Hooks, Tool};
use dimworld_contract::{
    AsrResponse, BackupListResponse, BackupResponse, BackupSummary, BookmarksResponse,
    BranchChatResponse, CharacterAssetSummary, CharacterAssetsResponse, CharacterImportResponse,
    CharacterSummary, ChatIdResponse, ChatWriteResponse, CountResponse, CreatedChatResponse,
    ExtensionInfo, ExtensionScope, ExtensionsResponse, ExtractMemoryResponse, GenerateMode,
    GenerateRequest, GroupGreetingItem, GroupGreetingsResponse, GroupSummarizeResponse,
    GroupVectorIndexResponse, Health, ImageResponse, ImportResponse, MemoryGraphResponse,
    MemoryListResponse, MemoryOverviewResponse, MemoryRecordResponse, MemoryScopeSummary,
    OkResponse, PromptSectionInfo, ProviderSummary, ProvidersResponse, RecallResponse,
    RestoreBackupResponse, SceneCamera, ServerInfo, ServiceFlags, SettingsResponse, StreamEvent,
    SummarizeResponse, TimelineDay, TimelineResponse, TranslateResponse, TtsResponse,
    UsageResponse, VectorHitSummary, VectorHitsResponse, VectorIndexResponse, VectorIndexState,
    VectorStatus, WorldCreatedResponse, WorldSavedResponse,
};
use dimworld_core::{
    ChatContextInput, Engine, EngineError, ExtractedFact, GroupContextInput,
    apply_character_regex_scripts, apply_edit_regex, apply_regex_rules,
    strip_leading_assistant_tag, validate_regex,
};
use dimworld_domain::{
    ActorProfile, CharacterCard, ChatFile, ChatMessage, ChatSettings, DEFAULT_PROMPT_ORDER, Group,
    GroupMemberProfile, InstructSettings, MemoryBundle, MemoryHit, MemoryKind, MemoryRecord,
    MemoryScope, MemorySource, MemoryStatus, MemoryVisibility, Persona, PromptSection, QuickReply,
    RegexRule, RegexTarget, WorldInfoBook, WorldInfoEntry,
};
use dimworld_ext::{ExtensionError, ExtensionHost, ExtensionManifest};
use dimworld_llm::{ChatDelta, provider_catalog, provider_info};
use dimworld_services::{
    BrowserPort, EmbeddingPort, EmbeddingRequest, ImagePort, ImageRequest, OcrPort, ServiceError,
    StreamingAsrPort, TranscriptionPort, TtsPort, TtsRequest, VectorEntry, VectorStore,
};
use dimworld_store::{
    ChatSearchHit, StoreError, UsageRecord, UsageSummary, current_day_index, current_time_ms,
    safe_id,
};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::RwLock as AsyncRwLock;

use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

/// 可选加载角色卡：不存在时按“无角色卡”继续；损坏/IO 失败记告警，不再静默吞掉。
pub(crate) fn load_optional_character(
    store: &dimworld_store::Store,
    id: &str,
) -> Option<CharacterCard> {
    match store.load_character(id) {
        Ok(card) => Some(card),
        Err(StoreError::NotFound(_)) => None,
        Err(err) => {
            tracing::warn!(character = %id, error = %err, "加载角色卡失败，按无角色卡继续");
            None
        }
    }
}

pub(crate) fn load_optional_actor(store: &dimworld_store::Store, id: &str) -> Option<ActorProfile> {
    match store.load_actor(id) {
        Ok(actor) => Some(actor),
        Err(StoreError::NotFound(_)) => None,
        Err(err) => {
            tracing::warn!(actor = %id, error = %err, "加载角色设定失败，按默认设定继续");
            None
        }
    }
}

pub(crate) fn load_optional_group(store: &dimworld_store::Store, id: &str) -> Option<Group> {
    match store.load_group(id) {
        Ok(group) => Some(group),
        Err(StoreError::NotFound(_)) => None,
        Err(err) => {
            tracing::warn!(group = %id, error = %err, "加载群聊场景失败，按缺省继续");
            None
        }
    }
}

/// 媒体/记忆能力集合。任一端口为 `None` 时对应接口返回 503，
/// 不会让核心聊天因为没配 TTS key 而启动失败。
#[derive(Clone)]
pub struct MediaServices {
    pub tts: Option<Arc<dyn TtsPort>>,
    pub image: Option<Arc<dyn ImagePort>>,
    pub transcription: Option<Arc<dyn TranscriptionPort>>,
    pub streaming_asr: Option<Arc<dyn StreamingAsrPort>>,
    pub ocr: Option<Arc<dyn OcrPort>>,
    pub browser: Option<Arc<dyn BrowserPort>>,
    pub embedding: Option<Arc<dyn EmbeddingPort>>,
    pub vectors: Arc<VectorStore>,
    pub tts_voice: String,
    pub image_model: String,
    pub image_local: bool,
    pub image_cloud: bool,
    /// 云端是否为免 Key 的免费后端（Pollinations）。
    pub image_free: bool,
    pub image_default: String,
    pub embedding_model: String,
    /// 语义召回实际使用的向量来源：`openai`（远程兼容接口）、`hash`（本地哈希兜底，
    /// 只反映词形相似而非真实语义）或 `none`。[/api/server] 原样回传给前端提示。
    pub embedding_provider: String,
}

impl MediaServices {
    pub fn disabled(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            tts: None,
            image: None,
            transcription: None,
            streaming_asr: None,
            ocr: None,
            browser: None,
            embedding: None,
            // 与 CLI 的 `VectorStore::new(store.vectors_dir())` 保持一致；
            // 调用方传数据根目录，而不是已经拼好的 vectors 目录。
            vectors: Arc::new(VectorStore::new(root.join("vectors"))),
            tts_voice: "alloy".into(),
            image_model: "gpt-image-1".into(),
            image_local: false,
            image_cloud: false,
            image_free: false,
            image_default: "auto".into(),
            embedding_model: "text-embedding-3-small".into(),
            embedding_provider: "none".into(),
        }
    }
}

#[derive(Clone)]
pub struct ApiState {
    pub engine: Arc<Engine>,
    pub web_dir: PathBuf,
    /// 通用 Agent 文件工具的根目录。CLI 可用 `--agent-workspace` 指向项目目录；
    /// 缺省仍是 `<data-dir>/agent-workspace`，不默认开放整块磁盘。
    pub agent_workspace: PathBuf,
    /// 当前厂商 id，用于 `/api/server` 和设置页展示。
    pub provider_id: String,
    pub services: MediaServices,
    /// 内置扩展清单与开关；请求处理前用它做能力闸门。
    pub extensions: Arc<ExtensionHost>,
    /// 进程级预算。默认不限额，CLI 可通过 `--daily-token-limit` 打开。
    pub limits: ApiLimits,
    /// 可选的访问令牌。`None` 表示不校验，请求直接放行。
    ///
    /// 默认不设是刻意的：本机单人用不该先配凭据才能开。但只要端口暴露到
    /// 局域网，就该给它一个值——否则同网段任何人能读写全部数据、还能调用
    /// 模型消耗额度。
    pub auth_token: Option<String>,
    /// 是否允许用户在页面内置浏览器中打开回环或私网地址。默认关闭；
    /// Agent 浏览器工具不继承这个开关，始终只读公网，避免提示注入把
    /// 工具变成内网读取器。
    pub browser_allow_local: bool,
    /// 整库维护闸：备份恢复持写锁，普通 API 请求持读锁。
    ///
    /// 恢复会删掉并重写整个 data 目录；没有这把锁时，生成、保存角色或写记忆
    /// 的请求可以和恢复并发，出现“刚写入又被覆盖”的状态不一致。
    pub maintenance: Arc<AsyncRwLock<()>>,
    /// 允许跨域调用 API 的前端来源白名单，例如 `http://localhost:5173`。
    ///
    /// 默认空 = 不发任何 CORS 头，只有本服务自己托管的页面（同源）能调。
    /// 之前是 `CorsLayer::permissive()`：任何网页都能读 `/api/characters`
    /// 这类响应，配合关掉鉴权的默认值等于把数据摆在公网上。
    pub cors_origins: Vec<HeaderValue>,
    /// 宿主注入的 Agent 工具。API 不自行启动进程或浏览器。
    pub agent_tools: Vec<Arc<dyn Tool>>,
    /// 运行时可替换的 MCP 工具；`/api/agent/mcp/reload` 会整体换掉这一组。
    pub mcp_tools: Arc<RwLock<Vec<Arc<dyn Tool>>>>,
    /// 启动时传入的 MCP 配置文件；运行时可切换，切换成功才生效。
    pub mcp_config_path: Arc<RwLock<Option<PathBuf>>>,
    /// 最近一次 MCP 加载的连接与失败摘要。
    pub mcp_status: Arc<Mutex<McpRuntimeStatus>>,
    /// 正在等待 OAuth 回调的授权请求，按 state 索引。
    pub mcp_oauth_pending: Arc<Mutex<HashMap<String, PendingMcpOAuth>>>,
    /// 当前进程内正在运行的 Agent 取消令牌。
    pub agent_cancellations: Arc<Mutex<HashMap<String, AgentCancellation>>>,
    /// 当前进程内正在运行的 Agent 插话收件箱。
    pub agent_steers: Arc<Mutex<HashMap<String, AgentSteer>>>,
    /// 写工具审批信箱；仅流式运行会挂 gate。
    pub agent_approvals: Arc<AgentApprovalHub>,
    /// 生产装配的五相位 Agent 钩子。默认空；CLI 从
    /// `<data-dir>/agent-hooks.json` 装载，测试和 SDK 可直接为空。
    pub agent_hooks: Arc<RwLock<Hooks>>,
    /// 项目值守任务队列。独立于角色 Agent，只读调查任务落在这里。
    pub watch: Arc<WatchService>,
    /// 是否启用暗场导演。CLI `--director` 或 `dimworld_DIRECTOR=1`。
    pub director_enabled: bool,
    /// 导演预算模式：`full` / `economy` / `off`；空串按 economy。
    pub director_mode: String,
    /// 用户新增的模型服务商；测试或 SDK 未装配时为 None。
    pub providers: Option<Arc<ProviderRegistry>>,
}

impl ApiState {
    /// 把同步存储/文件 I/O 放到阻塞线程池，避免占住 async worker。
    /// 新版 API 模块统一走这个入口，旧版 lib 没有它，这里补一个兼容实现。
    pub async fn blocking<F, R>(self: &Arc<Self>, f: F) -> Result<R, ApiError>
    where
        F: FnOnce(&ApiState) -> Result<R, ApiError> + Send + 'static,
        R: Send + 'static,
    {
        let state = Arc::clone(self);
        tokio::task::spawn_blocking(move || f(&state))
            .await
            .map_err(|err| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("后台存储任务失败: {err}"),
                )
            })?
    }
}

#[derive(Debug, Clone, Default)]
pub struct ApiLimits {
    /// 按 UTC 天累计的成功生成 prompt+completion token 上限；0/None 关闭。
    pub daily_token_limit: Option<u64>,
    /// 每 token（取不到时按来源）每分钟允许的 API 请求数；0/None 关闭。
    pub rate_limit_per_minute: Option<u32>,
}

impl ApiLimits {
    pub fn daily_token_limit(limit: u64) -> Self {
        Self {
            daily_token_limit: (limit > 0).then_some(limit),
            rate_limit_per_minute: None,
        }
    }

    pub fn with_rate_limit_per_minute(mut self, limit: u32) -> Self {
        self.rate_limit_per_minute = (limit > 0).then_some(limit);
        self
    }
}

#[derive(Debug)]
struct RateWindow {
    started: Instant,
    hits: u32,
}

/// 进程内固定窗口限流。只保护 HTTP 入口，不替代上游配额；
/// 多进程部署时每个进程各自计数，若要全局额度应在反向代理层再做一层。
#[derive(Debug)]
struct RateLimiter {
    limit: u32,
    windows: Mutex<HashMap<String, RateWindow>>,
}

impl RateLimiter {
    fn new(limit: u32) -> Option<Arc<Self>> {
        (limit > 0).then(|| {
            Arc::new(Self {
                limit,
                windows: Mutex::new(HashMap::new()),
            })
        })
    }

    fn allow(&self, key: &str) -> bool {
        let now = Instant::now();
        // 限流窗口是纯统计，锁中毒也照旧计数：宁可继续限流，不要因为一次 panic 把请求全放过去。
        let mut windows = self.windows.lock().unwrap_or_else(|err| err.into_inner());
        if windows.len() > 10_000 {
            windows.retain(|_, window| now.duration_since(window.started).as_secs() < 60);
        }
        let window = windows.entry(key.to_string()).or_insert(RateWindow {
            started: now,
            hits: 0,
        });
        if now.duration_since(window.started).as_secs() >= 60 {
            window.started = now;
            window.hits = 0;
        }
        if window.hits >= self.limit {
            return false;
        }
        window.hits += 1;
        true
    }
}

fn rate_limit_key(request: &Request) -> String {
    let authorization = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim())
        .and_then(|value| {
            value
                .strip_prefix("Bearer ")
                .or_else(|| value.strip_prefix("bearer "))
        });
    let header_token = request
        .headers()
        .get("x-dimworld-token")
        .and_then(|value| value.to_str().ok());
    let query_token = request.uri().query().and_then(|query| {
        query.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key == "token").then_some(value)
        })
    });
    if let Some(token) = authorization.or(header_token).or(query_token) {
        return format!("token:{token}");
    }
    // 未带令牌的请求仍会被 require_token 拒绝；这里单独计数，避免匿名请求
    // 把某个真实 token 的窗口打满。
    let peer = request
        .headers()
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("anonymous");
    format!("peer:{peer}")
}

async fn rate_limit(limiter: Arc<RateLimiter>, request: Request, next: Next) -> Response {
    // 探活不能被限流：负载均衡/容器健康检查频率高，429 会被当成实例不健康。
    if request.uri().path() == "/api/health" {
        return next.run(request).await;
    }
    if !limiter.allow(&rate_limit_key(&request)) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, "60")],
            Json(json!({"error": "请求过于频繁，请稍后再试"})),
        )
            .into_response();
    }
    next.run(request).await
}

/// 最近一次 MCP 配置加载的结果摘要。只保存可展示信息，不持有工具句柄。
#[derive(Debug, Clone, Default)]
pub struct McpRuntimeStatus {
    pub connected: Vec<String>,
    pub failures: Vec<String>,
    pub last_loaded_ms: Option<u64>,
}

impl McpRuntimeStatus {
    pub fn new(connected: Vec<String>, failures: Vec<String>, last_loaded_ms: Option<u64>) -> Self {
        Self {
            connected,
            failures,
            last_loaded_ms,
        }
    }
}

/// 一次等待回调的 MCP OAuth 授权。只保存短生命周期状态，不落盘。
#[derive(Debug, Clone)]
pub struct PendingMcpOAuth {
    pub server: String,
    pub verifier: String,
    pub redirect_uri: String,
    pub created_ms: u64,
}

mod agent;
#[path = "agent/approval.rs"]
mod agent_approval;
#[path = "agent/coding/mod.rs"]
mod agent_coding;
#[path = "agent/creator.rs"]
mod agent_creator;
#[path = "agent/general.rs"]
mod agent_general;
#[path = "agent/aux_stream.rs"]
mod aux_stream;
#[path = "browser/ui.rs"]
mod browser_ui;
#[path = "creation/consistency.rs"]
mod consistency;
#[path = "chat/continuity.rs"]
mod continuity;
#[path = "creation/creator.rs"]
mod creator;
#[path = "chat/ensemble.rs"]
mod ensemble;
pub mod hooks;
#[path = "settings/mcp.rs"]
mod mcp_admin;
#[path = "chat/narrator.rs"]
mod narrator;
#[path = "creation/novel/mod.rs"]
mod novel;
#[path = "chat/relationship.rs"]
mod relationship;
use dimworld_core::{expression, performance};
#[path = "memory/recall.rs"]
mod recall;
#[path = "creation/research.rs"]
mod research;
mod router;
#[path = "search_text.rs"]
mod search_text;
pub use router::router;
mod store_async;
use store_async::StoreBlocking;
#[path = "tokenizer.rs"]
pub mod tokenizer;

pub use agent::{ProviderRegistry, WatchService, spawn_watch_worker};
pub use agent_approval::AgentApprovalHub;
pub use mcp_admin::{clear_mcp_client_cache, load_persisted_mcp_config, save_persisted_mcp_config};
use recall::*;

/// 启动或重载前刷新配置里的 OAuth token，并把轮换后的 token 写回磁盘。
/// 返回实际写回的 server 数；错误以字符串返回，调用方可以降级为只记日志。
pub async fn refresh_mcp_config_oauth_tokens(path: &FsPath) -> Result<usize, String> {
    mcp_admin::refresh_all_oauth_tokens(path)
        .await
        .map_err(|err| err.message().to_string())
}

/// 检查当前 MCP 配置里的 OAuth token；真的刷新了才重载工具。
///
/// 这样长时间运行的进程不需要人工点“重载”：后台任务在 access token 过期前
/// 刷新并写回，下一次 Agent 运行就会拿到新注册的工具。
pub async fn refresh_mcp_runtime_tokens(state: &Arc<ApiState>) -> Result<bool, String> {
    let path = state
        .mcp_config_path
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let Some(path) = path else {
        return Ok(false);
    };
    let refreshed = refresh_mcp_config_oauth_tokens(&path).await?;
    if refreshed == 0 {
        return Ok(false);
    }
    let report = agent::reload_mcp_runtime(state)
        .await
        .map_err(|err| err.message().to_string())?;
    if !report
        .get("applied")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        tracing::warn!(
            path = %path.display(),
            failures = ?report.get("failures"),
            "MCP OAuth 已续期，但重载未完全成功，保留旧工具"
        );
    }
    Ok(true)
}

/// 启动后台 OAuth 续期任务。每 15 秒检查一次；没有配置路径或 token 仍新鲜时
/// 只做一次轻量的配置读取，不会重连 server。
pub fn spawn_mcp_token_refresh(state: Arc<ApiState>) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(15));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // interval 的第一拍会立即返回；启动阶段已经刷新过，跳过它。
        ticker.tick().await;
        loop {
            ticker.tick().await;
            match refresh_mcp_runtime_tokens(&state).await {
                Ok(true) => tracing::info!("MCP OAuth token 已自动续期并重载工具"),
                Ok(false) => {}
                Err(err) => tracing::warn!(error = %err, "MCP OAuth 后台续期失败，保留旧工具"),
            }
        }
    });
}

/// 静态目录里可能同时放着前端源码（`.ts` 等），只应作为构建输入，
/// 不允许浏览器直接下载；命中源码扩展名时按不存在处理。
fn is_source_asset_path(path: &str) -> bool {
    if path.starts_with("/api/") || path.starts_with("/media/") {
        return false;
    }
    let decoded = percent_decode_path(path).to_ascii_lowercase();
    let name = decoded
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("");
    [".ts", ".tsx", ".mts", ".cts"]
        .iter()
        .any(|ext| name.ends_with(ext))
}

/// 对静态路径做一次完整的 `%XX` 解码，供源码扩展名判断使用；
/// 非法序列按原样保留，非 UTF-8 字节用替换字符兜底。
fn percent_decode_path(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = (bytes[index + 1] as char).to_digit(16);
            let low = (bytes[index + 2] as char).to_digit(16);
            if let (Some(high), Some(low)) = (high, low) {
                out.push(((high << 4) | low) as u8);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn reject_source_files(request: Request, next: Next) -> Response {
    if is_source_asset_path(request.uri().path()) {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    next.run(request).await
}

/// 静态资源缓存策略：
/// - 带 `?v=` 版本参数的前端资源可以长期强缓存；
/// - 其余静态文件和页面每次都向服务端校验（配合 Last-Modified / ETag 走 304），
///   这样动态 import 没有版本串也不会读到旧 bundle；
/// - `/api/`、`/media/` 不套用静态缓存，保留各自语义（SSE、鉴权、媒体数据）。
async fn cache_headers(request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    let versioned = request
        .uri()
        .query()
        .is_some_and(|query| query.split('&').any(|pair| pair.starts_with("v=")));
    let mut response = next.run(request).await;
    if path.starts_with("/api/") || path.starts_with("/media/") {
        return response;
    }
    let cache = if versioned && path.starts_with("/assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    response
        .headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static(cache));
    response
}

/// 给所有响应补一组不改变功能的安全头。
///
/// 页面脚本已经全部外置到同源文件，因此正式页面加 `script-src 'self'`；
/// `ui-layout.html` 是保留的三栏设计原型，仍带内联脚本，只为它保留
/// `'unsafe-inline'`，避免原型页失效。样式和 blob 媒体仍需内联，所以
/// 这里不写 `default-src`，只补脚本兜底和既有的点击劫持、MIME 嗅探、
/// 跨站 referrer、危险插件能力限制。`frame-ancestors 'self'` 与
/// `X-Frame-Options: SAMEORIGIN` 同时保留，兼容老浏览器，也让
/// `/browser?embed=1` 仍能同源嵌入。
async fn security_headers(request: Request, next: Next) -> Response {
    let layout_prototype = request.uri().path() == "/ui-layout.html";
    let mut response = next.run(request).await;
    let csp = if layout_prototype {
        "frame-ancestors 'self'; object-src 'none'; base-uri 'self'; script-src 'self' 'unsafe-inline'"
    } else {
        "frame-ancestors 'self'; object-src 'none'; base-uri 'self'; script-src 'self'"
    };
    let headers = response.headers_mut();
    for (name, value) in [
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "SAMEORIGIN"),
        ("referrer-policy", "strict-origin-when-cross-origin"),
        (
            "permissions-policy",
            "camera=(self), microphone=(self), geolocation=()",
        ),
        ("content-security-policy", csp),
    ] {
        headers
            .entry(HeaderName::from_static(name))
            .or_insert(HeaderValue::from_static(value));
    }
    response
}

/// 跨域策略：没配白名单就一条 CORS 头都不发（同源页面照常用），
/// 配了才放行那几个来源，并且只放 API 需要的头和动作。
fn build_cors(origins: &[HeaderValue]) -> CorsLayer {
    if origins.is_empty() {
        return CorsLayer::new();
    }
    CorsLayer::new()
        .allow_origin(origins.to_vec())
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            HeaderName::from_static("x-dimworld-token"),
        ])
}

/// 把 `--cors-origin http://localhost:5173` 这类字符串解析成白名单。
/// 解析不了的跳过并告警：一个写错的来源不该让整个服务起不来。
pub fn parse_cors_origins(origins: &[String]) -> Vec<HeaderValue> {
    origins
        .iter()
        .filter_map(|raw| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return None;
            }
            match HeaderValue::from_str(trimmed) {
                Ok(value) => Some(value),
                Err(_) => {
                    tracing::warn!(origin = trimmed, "忽略无法解析的 CORS 来源");
                    None
                }
            }
        })
        .collect()
}

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    pub(crate) fn message(&self) -> &str {
        &self.message
    }

    fn from_store(err: StoreError) -> Self {
        if matches!(err, StoreError::Io(_)) {
            tracing::error!(error = %err, "存储 IO 失败");
        }
        match err {
            StoreError::NotFound(_) => Self::new(StatusCode::NOT_FOUND, err.to_string()),
            StoreError::Conflict(_) => Self::new(StatusCode::CONFLICT, err.to_string()),
            StoreError::Card(_) | StoreError::Import(_) | StoreError::Json(_) => {
                Self::new(StatusCode::BAD_REQUEST, err.to_string())
            }
            StoreError::Io(_) => Self::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
        }
    }

    fn from_engine(err: EngineError) -> Self {
        match err {
            EngineError::Store(inner) => Self::from_store(inner),
            EngineError::Model(inner) => Self::new(StatusCode::BAD_GATEWAY, inner.to_string()),
            EngineError::NotEnoughHistory
            | EngineError::EmptyTranslation
            | EngineError::GroupMemberNotFound(_) => {
                Self::new(StatusCode::BAD_REQUEST, err.to_string())
            }
            EngineError::EmptySummary | EngineError::BadMemoryOutput(_) => {
                Self::new(StatusCode::BAD_GATEWAY, err.to_string())
            }
        }
    }

    fn from_service(err: ServiceError) -> Self {
        match err {
            ServiceError::Upstream(_, _) | ServiceError::Http(_) => {
                Self::new(StatusCode::BAD_GATEWAY, err.to_string())
            }
            ServiceError::Io(_) | ServiceError::Json(_) => {
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string())
            }
            ServiceError::Protocol(_) => Self::new(StatusCode::BAD_GATEWAY, err.to_string()),
            ServiceError::Timeout(_) => Self::new(StatusCode::GATEWAY_TIMEOUT, err.to_string()),
            ServiceError::Unavailable(_) => {
                Self::new(StatusCode::SERVICE_UNAVAILABLE, err.to_string())
            }
        }
    }

    fn from_extension(err: ExtensionError) -> Self {
        match err {
            ExtensionError::NotFound(_) => Self::new(StatusCode::NOT_FOUND, err.to_string()),
            ExtensionError::Io(_) | ExtensionError::Json(_) => {
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string())
            }
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

/// 生成前检查按 UTC 天累计的 token 配额。已用量、其他进程的预扣和本进程
/// 在途请求一起算，避免两个服务实例同时看到“还有余量”后一起穿透限额。
pub(crate) async fn enforce_token_quota(state: &Arc<ApiState>) -> Result<(), ApiError> {
    let Some(limit) = state.limits.daily_token_limit else {
        return Ok(());
    };
    let day = current_day_index();
    // 账本读写是同步文件锁，放到阻塞线程池，避免占住 async worker。
    state
        .blocking(move |state| {
            with_quota_ledger(state, |ledger| {
                let used = state
                    .engine
                    .store
                    .usage_summary(day)
                    .map_err(ApiError::from_store)?
                    .total_tokens;
                let reserved = ledger
                    .holds
                    .values()
                    .fold(0u64, |sum, hold| sum.saturating_add(hold.tokens));
                let committed = used.saturating_add(reserved);
                if committed >= limit {
                    return Err(ApiError::new(
                        StatusCode::TOO_MANY_REQUESTS,
                        format!("今日 token 配额已用完：{committed}/{limit}（已含在途预扣）"),
                    ));
                }
                Ok(())
            })
        })
        .await
}

/// 跨进程预扣凭据持久化在 `usage/quota-reservations.json`，用
/// `locks/quota.lock` 串行化读写。预扣记录带 20 分钟租期：正常结算会立即
/// 删除，进程崩溃时最多占用 20 分钟，不会永久吃掉额度。
const QUOTA_HOLD_TTL_MS: u64 = 20 * 60 * 1_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct QuotaHold {
    tokens: u64,
    expires_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct QuotaLedger {
    day_index: u64,
    holds: BTreeMap<String, QuotaHold>,
}

impl Default for QuotaLedger {
    fn default() -> Self {
        Self {
            day_index: current_day_index(),
            holds: BTreeMap::new(),
        }
    }
}

fn quota_lock_path(state: &ApiState) -> PathBuf {
    state.engine.store.locks_dir().join("quota.lock")
}

fn quota_ledger_path(state: &ApiState) -> PathBuf {
    state
        .engine
        .store
        .usage_dir()
        .join("quota-reservations.json")
}

fn write_quota_ledger(path: &FsPath, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// 在 OS 文件锁内读改写配额账本。锁只覆盖很短的 JSON 读写，不覆盖生成。
fn with_quota_ledger<R>(
    state: &ApiState,
    f: impl FnOnce(&mut QuotaLedger) -> Result<R, ApiError>,
) -> Result<R, ApiError> {
    let usage_dir = state.engine.store.usage_dir();
    std::fs::create_dir_all(&usage_dir)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    let lock_path = quota_lock_path(state);
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    lock.lock()
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;

    let path = quota_ledger_path(state);
    let mut ledger = if path.exists() {
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => QuotaLedger::default(),
        }
    } else {
        QuotaLedger::default()
    };
    let day = current_day_index();
    if ledger.day_index != day {
        ledger = QuotaLedger {
            day_index: day,
            holds: BTreeMap::new(),
        };
    }
    let now = current_time_ms();
    ledger.holds.retain(|_, hold| hold.expires_at_ms > now);

    let result = f(&mut ledger);
    if result.is_ok() {
        let bytes = serde_json::to_vec(&ledger)
            .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
        if let Err(err) = write_quota_ledger(&path, &bytes) {
            return Err(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("写入配额账本失败: {err}"),
            ));
        }
    }
    result
}

fn release_quota_hold(state: &ApiState, id: &str) {
    let result = with_quota_ledger(state, |ledger| {
        ledger.holds.remove(id);
        Ok::<(), ApiError>(())
    });
    if let Err(err) = result {
        tracing::warn!(error = %err.message, hold = id, "释放 token 预扣失败");
    }
}

/// 运行期配额凭据：请求前按估算值预扣，结束后用实际 token 记账并释放差额。
pub(crate) struct QuotaReservation {
    state: Arc<ApiState>,
    actual: Mutex<Option<u64>>,
    hold_id: Mutex<Option<String>>,
}

impl Drop for QuotaReservation {
    fn drop(&mut self) {
        self.release_blocking();
    }
}

impl QuotaReservation {
    /// 只释放预扣，不写用量。调用方已经自己记账时用这个（例如单聊/群聊）。
    pub async fn settle(&self) {
        self.release_async().await;
    }

    /// 释放预扣，并把本次实际 token 记为 `agent` 用量。
    pub async fn settle_agent(&self) {
        let actual = self
            .actual
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(tokens) = actual.filter(|tokens| *tokens > 0) {
            record_generation_usage_tokens(&self.state.engine, "agent", "", "", tokens, 0, 0).await;
        }
        self.release_async().await;
    }

    /// 显式结算走这里：文件锁读写放到阻塞线程池。
    async fn release_async(&self) {
        let id = self
            .hold_id
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        let Some(id) = id else {
            return;
        };
        let state = Arc::clone(&self.state);
        let hold_id = id.clone();
        let result = state
            .blocking(move |state| {
                with_quota_ledger(state, |ledger| {
                    ledger.holds.remove(&hold_id);
                    Ok::<(), ApiError>(())
                })
            })
            .await;
        if let Err(err) = result {
            tracing::warn!(error = %err.message, hold = id, "释放 token 预扣失败");
        }
    }

    /// Drop 不能 await，只能同步兜底；正常结算路径都应先走 `release_async`。
    fn release_blocking(&self) {
        let id = self
            .hold_id
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(id) = id {
            release_quota_hold(&self.state, &id);
        }
    }

    pub fn record_actual(&self, tokens: u64) {
        *self
            .actual
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(tokens);
    }
}

pub(crate) async fn reserve_token_quota_for(
    state: &Arc<ApiState>,
    estimated: u64,
) -> Result<QuotaReservation, ApiError> {
    let reservation = QuotaReservation {
        state: Arc::clone(state),
        actual: Mutex::new(None),
        hold_id: Mutex::new(None),
    };
    let Some(limit) = state.limits.daily_token_limit else {
        return Ok(reservation);
    };
    let day = current_day_index();
    let estimate = estimated.max(1);
    let id = uuid::Uuid::new_v4().to_string();
    let hold_id_for_ledger = id.clone();
    // 账本用同步文件锁；放到阻塞线程池，避免高并发预扣把 tokio worker 占住。
    state
        .blocking(move |state| {
            with_quota_ledger(state, |ledger| {
                let used = state
                    .engine
                    .store
                    .usage_summary(day)
                    .map_err(ApiError::from_store)?
                    .total_tokens;
                let active = ledger
                    .holds
                    .values()
                    .fold(0u64, |sum, hold| sum.saturating_add(hold.tokens));
                let Some(committed) = used
                    .checked_add(active)
                    .and_then(|value| value.checked_add(estimate))
                else {
                    return Err(ApiError::new(
                        StatusCode::TOO_MANY_REQUESTS,
                        "token 配额预扣溢出",
                    ));
                };
                if committed > limit {
                    return Err(ApiError::new(
                        StatusCode::TOO_MANY_REQUESTS,
                        format!(
                            "今日 token 配额不足：已用 {used}，在途 {active}，本次预估 {estimate}，上限 {limit}"
                        ),
                    ));
                }
                ledger.holds.insert(
                    hold_id_for_ledger,
                    QuotaHold {
                        tokens: estimate,
                        expires_at_ms: current_time_ms().saturating_add(QUOTA_HOLD_TTL_MS),
                    },
                );
                Ok(())
            })
        })
        .await?;
    *reservation
        .hold_id
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(id);
    Ok(reservation)
}

/// 后台写回会话抢生成租约：短时间内重试，避免和其它后台写回的毫秒级临界区
/// （场景更新、摘要、心智复盘、记忆抽取）撞车时就直接放弃；如果租约被前台
/// 长生成持有，重试窗口过后仍然返回 None（调用方按“会话正在生成”跳过）。
pub(crate) async fn acquire_generation_lease(
    state: &Arc<ApiState>,
    kind: &'static str,
    owner: &str,
    chat_id: &str,
    max_wait: std::time::Duration,
) -> Option<dimworld_store::ChatGenerationLease> {
    let deadline = std::time::Instant::now() + max_wait;
    loop {
        let owner = owner.to_string();
        let chat = chat_id.to_string();
        let lease = state
            .blocking(move |state| {
                state
                    .engine
                    .store
                    .try_lock_generation(kind, &owner, &chat)
                    .map_err(ApiError::from_store)
            })
            .await;
        match lease {
            Ok(Some(lease)) => return Some(lease),
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    return None;
                }
                tokio::time::sleep(std::time::Duration::from_millis(120)).await;
            }
            Err(err) => {
                tracing::warn!(error = %err.message(), chat = chat_id, "后台任务抢会话租约失败");
                return None;
            }
        }
    }
}

/// 新版调用方按 token 数记账；旧账本没有 cached 列，这里忽略缓存命中数。
pub(crate) async fn record_generation_usage_tokens(
    engine: &Engine,
    kind: &str,
    character: &str,
    chat: &str,
    prompt_tokens: u64,
    completion_tokens: u64,
    cached_tokens: u64,
) {
    record_generation_usage_tokens_for(
        engine,
        &engine.config.model,
        kind,
        character,
        chat,
        prompt_tokens,
        completion_tokens,
        cached_tokens,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn record_generation_usage_tokens_for(
    engine: &Engine,
    model: &str,
    kind: &str,
    character: &str,
    chat: &str,
    prompt_tokens: u64,
    completion_tokens: u64,
    _cached_tokens: u64,
) {
    let record = UsageRecord {
        day_index: current_day_index(),
        kind: kind.into(),
        model: model.into(),
        character: character.into(),
        chat: chat.into(),
        prompt_tokens,
        completion_tokens,
        ..Default::default()
    };
    if let Err(err) = engine.store.append_usage(&record) {
        tracing::warn!(error = %err, kind, character, chat, "写入 token 用量账本失败");
    }
}

/// 整库维护闸：除了正在执行的备份恢复，所有 API 请求先拿读锁。
///
/// 恢复接口自己拿写锁，所以这里必须跳过它，否则会自己等自己。普通请求
/// 从进入 handler 到响应体被读完都持读锁；SSE 生成在 handler 返回后仍由
/// 响应体继续持有读锁。
async fn maintenance_gate(
    State(state): State<Arc<ApiState>>,
    req: Request,
    next: Next,
) -> Response {
    if is_restore_request(&req) || req.uri().path() == "/api/health" {
        return next.run(req).await;
    }
    let guard = Arc::clone(&state.maintenance).read_owned().await;
    let response = next.run(req).await;
    // 把读锁挂到响应体上：SSE 生成会在 handler 返回后继续跑，只有等响应体
    // 被客户端读完/断开，恢复才能拿到写锁。只守 handler 会留下一个空窗。
    let (parts, body) = response.into_parts();
    let body = axum::body::Body::from_stream(body.into_data_stream().map(move |chunk| {
        let _hold = &guard;
        chunk
    }));
    Response::from_parts(parts, body)
}

fn is_restore_request(req: &Request) -> bool {
    req.method() == Method::POST
        && req.uri().path().starts_with("/api/backups/")
        && req.uri().path().ends_with("/restore")
}

/// 配了令牌才校验的中间件。
///
/// 拦 `/api/*` 和 `/media/*`：健康检查放过（探活不该先配凭据），静态页面
/// 也放过（页面得先加载出来，才谈得上输入令牌）。`/media` 单独挂了这层。
async fn require_token(State(state): State<Arc<ApiState>>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let protected = path.starts_with("/api/") || path == "/media" || path.starts_with("/media/");
    let Some(expected) = state.auth_token.as_deref() else {
        // 无令牌模式只防 DNS rebinding：恶意网页把自己的域名解析到 127.0.0.1 后，
        // 浏览器发出的请求 Host 是那个域名。这里拒绝域名 Host，放行空 Host、
        // localhost / 回环地址和 IP 字面量（局域网用 IP 直连不受影响）。
        if protected && path != "/api/health" {
            let host = req
                .headers()
                .get(header::HOST)
                .and_then(|v| v.to_str().ok());
            if !host_allowed_without_token(host) {
                return ApiError::new(
                    StatusCode::FORBIDDEN,
                    "Host 不在允许范围；跨域名访问请先配置访问令牌",
                )
                .into_response();
            }
        }
        return next.run(req).await;
    };
    if !protected || path == "/api/health" {
        return next.run(req).await;
    }
    let bearer = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let header_token = req
        .headers()
        .get("x-dimworld-token")
        .and_then(|v| v.to_str().ok());
    // 头像这类 <img src> 没法带自定义头，只认查询串里的令牌。
    // 也只在 GET 上收，避免写操作把令牌落在 URL 记录里。
    let query_token = (req.method() == Method::GET)
        .then(|| query_param(req.uri().query(), "token"))
        .flatten();
    match bearer.or(header_token).or(query_token.as_deref()) {
        Some(token) if constant_time_eq(token.as_bytes(), expected.as_bytes()) => {
            next.run(req).await
        }
        _ => ApiError::new(StatusCode::UNAUTHORIZED, "需要访问令牌").into_response(),
    }
}

/// 无令牌模式下判断 Host 是否可放行：空、localhost、回环地址或 IP 字面量放行；
/// 普通域名（DNS rebinding 的典型特征）拒绝。
fn host_allowed_without_token(host_header: Option<&str>) -> bool {
    let Some(raw) = host_header else {
        return true;
    };
    let host = raw.trim();
    if host.is_empty() {
        return true;
    }
    let hostname = if let Some(rest) = host.strip_prefix('[') {
        match rest.split_once(']') {
            Some((inner, _)) => inner,
            None => return false,
        }
    } else {
        match host.rsplit_once(':') {
            Some((name, port)) if port.chars().all(|ch| ch.is_ascii_digit()) => name,
            _ => host,
        }
    };
    let lower = hostname.to_ascii_lowercase();
    if lower == "localhost" || lower.ends_with(".localhost") || lower == "::1" {
        return true;
    }
    lower.parse::<std::net::IpAddr>().is_ok()
}

/// 避免按字节短路比较访问令牌；长度不同也走完整循环。
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    let mut difference = left.len() ^ right.len();
    let length = left.len().max(right.len());
    for index in 0..length {
        let left_byte = left.get(index).copied().unwrap_or(0);
        let right_byte = right.get(index).copied().unwrap_or(0);
        difference |= (left_byte ^ right_byte) as usize;
    }
    difference == 0
}

/// 从 `a=1&b=2` 里取一个值，只处理 `%XX` 与 `+`，够 `?token=` 用。
fn query_param(query: Option<&str>, key: &str) -> Option<String> {
    for pair in query?.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name != key {
            continue;
        }
        let bytes = value.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut index = 0;
        while index < bytes.len() {
            match bytes[index] {
                b'%' if index + 2 < bytes.len() => {
                    let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
                    match hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                        Some(byte) => {
                            out.push(byte);
                            index += 3;
                        }
                        None => {
                            out.push(bytes[index]);
                            index += 1;
                        }
                    }
                }
                b'+' => {
                    out.push(b' ');
                    index += 1;
                }
                byte => {
                    out.push(byte);
                    index += 1;
                }
            }
        }
        return Some(String::from_utf8_lossy(&out).into_owned());
    }
    None
}

async fn health() -> Json<Health> {
    Json(Health {
        ok: true,
        service: "dimworld-rust".into(),
    })
}

/// 本地运行指标：工具耗时、检索耗时、压缩次数、检索索引规模。
/// 只输出数字，不含聊天内容；重启清零。
async fn metrics(State(state): State<Arc<ApiState>>) -> Result<Json<serde_json::Value>, ApiError> {
    let snapshot = dimworld_agent::metrics::snapshot();
    let (indexed_chats, indexed_chars) = state
        .engine
        .store
        .run_blocking(|store| store.chat_index_stats())
        .await?;
    Ok(Json(serde_json::json!({
        "uptime_secs": snapshot.uptime_secs,
        "counters": snapshot.counters,
        "timings": snapshot.timings,
        "chat_index": {
            "chats": indexed_chats,
            "chars": indexed_chars,
        },
    })))
}

#[derive(serde::Deserialize)]
pub(crate) struct ClientMetricBody {
    kind: String,
    #[serde(default)]
    duration_ms: Option<u64>,
}

/// 前端只上报少量归一化事件，具体名字由后端白名单决定，避免任意计数键膨胀。
async fn client_metric(
    Json(body): Json<ClientMetricBody>,
) -> Result<Json<serde_json::Value>, ApiError> {
    match body.kind.as_str() {
        "error" => dimworld_agent::metrics::bump("client.error"),
        "rejection" => dimworld_agent::metrics::bump("client.rejection"),
        "long_task" | "slow_request" => {
            let ms = body.duration_ms.unwrap_or(0).min(60_000);
            let name = if body.kind == "long_task" {
                "client.long_task"
            } else {
                "client.request.slow"
            };
            dimworld_agent::metrics::observe(name, std::time::Duration::from_millis(ms), true);
        }
        _ => {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "未知的客户端指标类型",
            ));
        }
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// 显式给 `/` 一个 handler：`nest` 之后内层 fallback 不保证生效，
/// 首页由这里读文件，静态资源仍交给 ServeDir。
async fn index_page(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    page_with_versions(&state.web_dir, "index.html", &headers).await
}

async fn backstage_page(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    page_with_versions(&state.web_dir, "backstage.html", &headers).await
}

/// 旧的独立 Agent 入口不再单独成页，统一回到主舞台右侧常驻 Agent。
async fn agent_entry_redirect() -> Redirect {
    Redirect::to("./?agent=1")
}

async fn browser_page(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    page_with_versions(&state.web_dir, "browser.html", &headers).await
}

/// 旧管理台入口只做永久跳转；后台已并入舞台内的 `#admin` 模式。
/// 用相对路径，`router()` 被 nest 到 `/Dimworld/` 时也能回到宿主下的舞台。
async fn legacy_manage_page() -> Redirect {
    Redirect::permanent("./#admin/characters")
}

/// 旧多租户控制台的入口。源码文件保留作历史参考，但运行时不再加载它，
/// 也不让它去请求已经不存在的 `/api/admin/*`。
async fn legacy_admin_page() -> Redirect {
    Redirect::permanent("./#admin/characters")
}

async fn layout_page(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    page_with_versions(&state.web_dir, "ui-layout.html", &headers).await
}

/// 读一个页面，并给里面引用的本地 js/css 拼上 mtime 版本号。
/// 页面响应带 ETag 与 Last-Modified，命中 If-None-Match / If-Modified-Since 时返回 304。
async fn page_with_versions(
    web_dir: &std::path::Path,
    file: &str,
    request_headers: &HeaderMap,
) -> Result<Response, ApiError> {
    let path = web_dir.join(file);
    let html = tokio::fs::read_to_string(&path).await.map_err(|e| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取 {} 失败: {e}", path.display()),
        )
    })?;
    let modified = tokio::fs::metadata(&path)
        .await
        .ok()
        .and_then(|meta| meta.modified().ok());
    let body = versioned_html(web_dir, &html).await;
    let digest = Sha256::digest(body.as_bytes());
    let etag_hex: String = digest[..12]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let etag = format!("\"{etag_hex}\"");
    let last_modified = modified.map(httpdate::fmt_http_date);
    let not_modified = request_headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| etag_matches(value, &etag))
        || (request_headers.get(header::IF_NONE_MATCH).is_none()
            && modified.is_some_and(|modified| {
                request_headers
                    .get(header::IF_MODIFIED_SINCE)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| httpdate::parse_http_date(value).ok())
                    .is_some_and(|since| {
                        modified
                            .duration_since(since)
                            .is_ok_and(|elapsed| elapsed <= std::time::Duration::from_secs(1))
                    })
            }));
    let mut response = if not_modified {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        Html(body).into_response()
    };
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&etag) {
        headers.insert(header::ETAG, value);
    }
    if let Some(value) = last_modified
        && let Ok(value) = HeaderValue::from_str(&value)
    {
        headers.insert(header::LAST_MODIFIED, value);
    }
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-cache"));
    Ok(response)
}

fn etag_matches(header_value: &str, etag: &str) -> bool {
    header_value.split(',').any(|candidate| {
        let candidate = candidate.trim();
        candidate == "*"
            || candidate == etag
            || candidate
                .strip_prefix("W/")
                .is_some_and(|weak| weak == etag)
    })
}

/// 把 `href="assets/app.css"` 改写成 `assets/app.css?v=<mtime 秒>`。
///
/// 前端没有构建步骤，改完 js/css 浏览器还在用旧缓存是最容易自我怀疑的一类
/// 问题：效果不对，却看不出代码有问题。按文件修改时间拼版本号，改完就失效，
/// 不用人记着去改常量。mtime 读不到时原样返回，不加版本不会让页面打不开。
async fn versioned_html(web_dir: &std::path::Path, html: &str) -> String {
    let mut out = String::with_capacity(html.len() + 64);
    let mut rest = html;
    while let Some(at) = rest.find("assets/") {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let end = tail
            .find(|c: char| c == '"' || c == '\'' || c == '>' || c == '?' || c.is_whitespace())
            .unwrap_or(tail.len());
        let asset = &tail[..end];
        out.push_str(asset);
        let has_query = tail[end..].starts_with('?');
        if !has_query
            && (asset.ends_with(".js") || asset.ends_with(".css"))
            && let Some(version) = asset_version(web_dir, asset).await
        {
            out.push_str("?v=");
            out.push_str(&version);
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

async fn asset_version(web_dir: &std::path::Path, asset: &str) -> Option<String> {
    let path = web_dir.join(asset.trim_start_matches('/'));
    let modified = tokio::fs::metadata(&path).await.ok()?.modified().ok()?;
    let secs = modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(secs.to_string())
}
#[path = "chat/beat.rs"]
mod beat;
mod characters;
#[path = "chat/dedupe.rs"]
mod dedupe;
#[path = "chat/director.rs"]
mod director;
#[path = "chat/generate.rs"]
mod generate;
#[path = "chat/groups.rs"]
mod groups;
mod media;
mod memory;
#[path = "chat/messages.rs"]
mod messages;
#[path = "chat/mind.rs"]
mod mind;
#[path = "chat/novel_ledger.rs"]
mod novel_ledger;
#[path = "chat/novel_turn.rs"]
mod novel_turn;
#[path = "settings/prefs.rs"]
mod prefs;
#[path = "chat/scene.rs"]
mod scene;
#[path = "settings/system.rs"]
mod system;
#[path = "chat/vectorized.rs"]
mod vectorized;
#[path = "memory/vectors.rs"]
mod vectors;

use characters::*;
use dedupe::*;
use generate::*;
use groups::*;
use media::*;
use memory::*;
use messages::*;
use prefs::*;
use system::*;
use vectors::*;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod host_guard_tests {
    use super::host_allowed_without_token;

    #[test]
    fn loopback_and_ip_hosts_are_allowed_without_token() {
        for host in [
            None,
            Some(""),
            Some("localhost"),
            Some("localhost:8014"),
            Some("app.localhost:8014"),
            Some("127.0.0.1:8014"),
            Some("[::1]:8014"),
            Some("192.168.1.20:8014"),
        ] {
            assert!(host_allowed_without_token(host), "应放行 {host:?}");
        }
    }

    #[test]
    fn domain_hosts_are_rejected_without_token() {
        for host in [
            Some("evil.example:8014"),
            Some("localhost.evil.com:8014"),
        ] {
            assert!(!host_allowed_without_token(host), "应拒绝 {host:?}");
        }
    }
}
