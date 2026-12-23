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

mod api_error;
pub use api_error::ApiError;
mod http_middleware;
use http_middleware::{build_cors, cache_headers, maintenance_gate, reject_source_files, require_token, security_headers};
pub use http_middleware::parse_cors_origins;
#[cfg(test)]
use http_middleware::host_allowed_without_token;

mod quota;
pub(crate) use quota::*;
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
