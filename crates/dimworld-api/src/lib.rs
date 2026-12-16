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
    BranchChatResponse, CharacterImportResponse, CharacterSummary, ChatIdResponse,
    ChatWriteResponse, CountResponse, CreatedChatResponse, ExtensionInfo, ExtensionScope,
    ExtensionsResponse, ExtractMemoryResponse, GenerateMode, GenerateRequest, GroupGreetingItem,
    GroupGreetingsResponse, GroupSummarizeResponse, GroupVectorIndexResponse, Health,
    ImageResponse, ImportResponse, MemoryGraphResponse, MemoryListResponse, MemoryOverviewResponse,
    MemoryRecordResponse, MemoryScopeSummary, OkResponse, PresetSavedResponse, PromptSectionInfo,
    ProviderSummary, ProvidersResponse, RecallResponse, RestoreBackupResponse, SceneCamera,
    ServerInfo, ServiceFlags, SettingsResponse, StreamEvent, SummarizeResponse, TimelineDay,
    TimelineResponse, TranslateResponse, TtsResponse, UsageResponse, VectorHitSummary,
    VectorHitsResponse, VectorIndexResponse, VectorIndexState, VectorStatus, WorldCreatedResponse,
    WorldSavedResponse,
};
use dimworld_core::{
    ChatContextInput, Engine, EngineError, ExtractedFact, GroupContextInput,
    apply_character_regex_scripts, apply_edit_regex, apply_regex_rules,
    strip_leading_assistant_tag, validate_regex,
};
use dimworld_domain::{
    ActorProfile, CharacterCard, ChatFile, ChatMessage, ChatSettings, DEFAULT_PROMPT_ORDER,
    GenerationPreset, Group, GroupMemberProfile, InstructSettings, MemoryBundle, MemoryHit,
    MemoryKind, MemoryRecord, MemoryScope, MemorySource, MemoryStatus, MemoryVisibility, Persona,
    PromptSection, QuickReply, RegexRule, RegexTarget, WorldInfoBook, WorldInfoEntry,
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
#[path = "chat/performance.rs"]
mod performance;
#[path = "memory/recall.rs"]
mod recall;
#[path = "creation/research.rs"]
mod research;
#[path = "search_text.rs"]
mod search_text;
#[path = "tokenizer.rs"]
pub mod tokenizer;

pub use agent::{ProviderRegistry, WatchService, spawn_watch_worker};
pub use agent_approval::AgentApprovalHub;
pub use mcp_admin::{clear_mcp_client_cache, load_persisted_mcp_config, save_persisted_mcp_config};
use recall::rank_memory_records;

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

pub fn router(state: Arc<ApiState>) -> Router {
    let web_dir = state.web_dir.clone();
    let media_dir = state.engine.store.media_dir();
    // `/media` 里的 TTS 音频和生成图也是用户数据，不能因为不是 `/api` 就裸奔。
    // 单独挂一层，避免把 OAuth 回调和静态页面一起拦掉。
    let media = Router::new()
        .nest_service("/media", ServeDir::new(media_dir))
        .layer(middleware::from_fn_with_state(state.clone(), require_token));
    let mut api = Router::new()
        .route("/", get(index_page))
        .route("/index.html", get(index_page))
        .route("/backstage", get(backstage_page))
        .route("/backstage.html", get(backstage_page))
        .route("/agent", get(agent_page))
        .route("/agent.html", get(agent_page))
        .route("/browser", get(browser_page))
        .route("/browser.html", get(browser_page))
        .route("/manage.html", get(legacy_manage_page))
        .route("/admin", get(legacy_admin_page))
        .route("/admin.html", get(legacy_admin_page))
        .route("/ui-layout.html", get(layout_page))
        .route("/api/health", get(health))
        .route("/api/metrics", get(metrics))
        .route("/api/server", get(server_info))
        .route("/api/usage", get(get_usage))
        .route("/api/agent/run", post(agent::run))
        .route("/api/agent/run/stream", post(agent::run_stream))
        .route("/api/agent/roles", get(agent::list_roles))
        .route(
            "/api/agent/roles/{id}",
            axum::routing::put(agent::save_role),
        )
        .route("/api/agent/team", post(agent::run_agent_team))
        .route(
            "/api/agent/events",
            get(agent::list_events).post(agent::save_events),
        )
        .route(
            "/api/agent/watch/tasks",
            get(agent::watch::list_tasks).post(agent::watch::create_task),
        )
        .route("/api/agent/watch/tasks/{id}", get(agent::watch::get_task))
        .route(
            "/api/agent/watch/tasks/{id}/cancel",
            post(agent::watch::cancel_task),
        )
        .route("/api/agent/tools", get(agent::list_tools))
        .route("/api/agent/browser", get(browser_ui::state))
        .route("/api/agent/browser/action", post(browser_ui::action))
        .route("/api/agent/browser/screenshot", get(browser_ui::screenshot))
        .route("/api/agent/mcp", get(agent::mcp_status))
        .route("/api/agent/mcp/reload", post(agent::mcp_reload))
        .route("/api/agent/mcp/servers", post(mcp_admin::upsert_server))
        .route("/api/agent/mcp/test", post(mcp_admin::test_server))
        .route("/api/agent/mcp/import", post(mcp_admin::import_config))
        .route("/api/agent/mcp/export", get(mcp_admin::export_config))
        .route("/api/agent/mcp/config", put(mcp_admin::set_config_path))
        .route("/api/agent/mcp/backups", get(mcp_admin::list_backups))
        .route(
            "/api/agent/mcp/backups/{name}/restore",
            post(mcp_admin::restore_backup),
        )
        .route(
            "/api/agent/mcp/servers/{name}",
            get(mcp_admin::get_server)
                .put(mcp_admin::put_server)
                .patch(mcp_admin::patch_server)
                .delete(mcp_admin::delete_server),
        )
        .route(
            "/api/agent/mcp/servers/{name}/test",
            post(mcp_admin::test_named_server),
        )
        .route(
            "/api/agent/mcp/servers/{name}/oauth/start",
            post(mcp_admin::start_oauth),
        )
        .route(
            "/api/agent/mcp/servers/{name}/resources",
            get(mcp_admin::list_resources),
        )
        .route(
            "/api/agent/mcp/servers/{name}/resources/read",
            post(mcp_admin::read_resource),
        )
        .route(
            "/api/agent/mcp/servers/{name}/prompts",
            get(mcp_admin::list_prompts),
        )
        .route(
            "/api/agent/mcp/servers/{name}/prompts/get",
            post(mcp_admin::get_prompt),
        )
        .route(
            "/api/agent/mcp/servers/{name}/notifications",
            get(mcp_admin::server_notifications),
        )
        .route(
            "/api/agent/mcp/servers/{name}/refresh",
            post(mcp_admin::refresh_server_tools),
        )
        .route("/api/agent/runs", get(agent::list_runs))
        .route("/api/agent/runs/search", get(agent::search_runs))
        .route("/api/agent/runs/{id}/subagents", get(agent::subagent_tree))
        .route("/api/agent/sessions/{id}", get(agent::get_session))
        .route(
            "/api/agent/runs/{id}",
            get(agent::get_run).delete(agent::delete_run),
        )
        .route("/api/agent/runs/{id}/cancel", post(agent::cancel_run))
        .route("/api/agent/runs/{id}/steer", post(agent::steer_run))
        .route("/api/agent/runs/{id}/approvals", get(agent::list_approvals))
        .route(
            "/api/agent/runs/{id}/approvals/{approval_id}",
            post(agent::decide_approval),
        )
        .route("/api/agent/runs/{id}/resume", post(agent::resume_run))
        .route(
            "/api/agent/runs/{id}/resume/stream",
            post(agent::resume_run_stream),
        )
        .route("/api/agent/runs/{id}/fork", post(agent::fork_run))
        .route(
            "/api/agent/runs/{id}/context",
            get(agent::list_context).post(agent::compress_context),
        )
        .route(
            "/api/agent/runs/{id}/context/search",
            get(agent::search_context),
        )
        .route(
            "/api/agent/runs/{id}/context/{block_id}",
            get(agent::get_context_block),
        )
        .route("/api/agent/hooks", get(agent::get_agent_hooks))
        .route("/api/agent/runs/{id}/hooks", get(agent::list_hooks))
        .route(
            "/api/agent/runs/{id}/goal",
            get(agent::get_goal).post(agent::create_goal),
        )
        .route(
            "/api/agent/runs/{id}/goal/continue",
            post(agent::continue_goal),
        )
        .route("/api/agent/runs/{id}/goal/end", post(agent::end_goal))
        .route("/api/agent/runs/{id}/goal/drive", post(agent::drive_goal))
        .route("/api/agent/boards", get(agent::board::list_boards))
        .route("/api/agent/boards/{name}", get(agent::board::get_board))
        .route(
            "/api/agent/boards/{name}/tasks",
            post(agent::board::add_task),
        )
        .route(
            "/api/agent/boards/{name}/tasks/{task_id}",
            patch(agent::board::edit_task),
        )
        .route(
            "/api/agent/boards/{name}/tasks/{task_id}/claim",
            post(agent::board::claim_task),
        )
        .route(
            "/api/agent/boards/{name}/tasks/{task_id}/complete",
            post(agent::board::complete_task),
        )
        .route(
            "/api/agent/boards/{name}/tasks/{task_id}/reopen",
            post(agent::board::reopen_task),
        )
        .route(
            "/api/agent/boards/{name}/tasks/{task_id}/reassign",
            post(agent::board::reassign_task),
        )
        .route("/api/creator/draft", post(creator::draft))
        .route("/api/creator/novel/adopt", post(novel::adopt))
        .route("/api/creator/novel/remix", post(novel::remix))
        .route(
            "/api/creator/novel/projects",
            get(novel::list_projects).post(novel::save_project),
        )
        .route("/api/creator/novel/search", get(novel::search_projects))
        .route("/api/creator/novel/books/index", post(novel::index_book))
        .route("/api/creator/novel/sources/{hash}", get(novel::get_source))
        .route("/api/creator/research/search", post(research::search))
        .route("/api/creator/research/fetch", post(research::fetch))
        .route("/api/creator/research/note", post(research::save_note))
        .route("/api/agent/workspace/files", get(research::list_workspace))
        .route(
            "/api/agent/workspace/file",
            get(research::read_workspace_file),
        )
        .route(
            "/api/creator/novel/projects/{id}",
            get(novel::get_project).delete(novel::delete_project),
        )
        .route(
            "/api/creator/novel/projects/{id}/restore",
            post(novel::restore_project),
        )
        .route(
            "/api/creator/novel/projects/{id}/undo",
            post(novel::undo_adopt),
        )
        .route("/api/providers", get(list_providers))
        .route("/api/extensions", get(list_extensions))
        .route("/api/extensions/reload", post(reload_extensions))
        .route(
            "/api/extensions/{id}",
            axum::routing::post(toggle_extension),
        )
        .route(
            "/api/characters",
            get(list_characters).post(create_character),
        )
        .route("/api/characters/import", post(import_character))
        .route("/api/characters/import-json", post(import_character_json))
        .route(
            "/api/characters/{id}",
            get(get_character)
                .put(update_character)
                .delete(delete_character),
        )
        .route(
            "/api/characters/{id}/avatar",
            get(get_avatar).put(put_avatar).delete(delete_avatar),
        )
        .route("/api/characters/{id}/export", get(export_character))
        .route("/api/characters/{id}/chats", get(list_chats))
        .route("/api/characters/{id}/chat-lineage", get(chat_lineage))
        .route("/api/characters/{id}/world-info", get(list_world_info))
        .route("/api/backups", get(list_backups).post(create_backup))
        .route("/api/backups/{id}/restore", post(restore_backup))
        .route("/api/backups/{id}", axum::routing::delete(delete_backup))
        .route("/api/actors", get(list_actors))
        .route("/api/actors/{id}", get(get_actor).put(save_actor))
        .route("/api/chats/search", get(search_chats))
        .route("/api/chats/recent", get(recent_chats))
        .route("/api/hooks", get(hooks::list_hooks).put(hooks::save_hooks))
        .route("/api/hooks/reload", post(hooks::reload_hooks))
        .route(
            "/api/chats/{character}/{chat}/settings",
            get(get_chat_settings).put(save_chat_settings),
        )
        .route(
            "/api/chats/{character}/{chat}/context",
            post(context_preview),
        )
        .route(
            "/api/chats/{character}/{chat}/memory/summarize",
            post(summarize_memory),
        )
        .route(
            "/api/chats/{character}/{chat}/memory/extract",
            post(extract_chat_memory),
        )
        .route(
            "/api/memory",
            get(list_memory).post(create_memory).delete(delete_memory),
        )
        .route("/api/memory/recall", post(recall_memory_api))
        .route("/api/memory/overview", get(memory_overview))
        .route("/api/memory/graph", get(memory_graph))
        .route("/api/memory/archive", post(archive_memory))
        .route("/api/memory/purge", post(purge_memory))
        .route("/api/memory/{id}", axum::routing::put(update_memory))
        .route("/api/chats/{character}/{chat}/branch", post(branch_chat))
        .route(
            "/api/chats/{character}/{chat}/rollback",
            post(rollback_chat),
        )
        .route(
            "/api/chats/{character}/{chat}/snapshots",
            get(list_chat_snapshots),
        )
        .route(
            "/api/chats/{character}/{chat}/snapshots/{snapshot}/restore",
            post(restore_chat_snapshot),
        )
        .route(
            "/api/chats/{character}/{chat}/vectors/index",
            post(index_vectors),
        )
        .route(
            "/api/chats/{character}/{chat}/vectors/search",
            post(search_vectors),
        )
        .route(
            "/api/chats/{character}/{chat}/vectors/status",
            get(vector_status),
        )
        .route("/api/chats/{character}/{chat}/timeline", get(chat_timeline))
        .route(
            "/api/chats/{character}/{chat}/messages/{index}",
            axum::routing::patch(update_message).delete(delete_message),
        )
        .route(
            "/api/chats/{character}/{chat}/messages",
            axum::routing::put(batch_update_messages),
        )
        .route(
            "/api/chats/{character}/{chat}/messages/system",
            post(append_system_message),
        )
        .route(
            "/api/chats/{character}/{chat}/messages/{index}/swipe",
            post(set_swipe),
        )
        .route(
            "/api/chats/{character}/{chat}/messages/{index}/story-day",
            axum::routing::put(set_message_story_day),
        )
        .route(
            "/api/chats/{character}/{chat}/messages/{index}/swipes",
            post(add_swipe),
        )
        .route(
            "/api/chats/{character}/{chat}/messages/{index}/swipes/{swipe}",
            delete(delete_swipe),
        )
        .route(
            "/api/chats/{character}/{chat}/bookmarks",
            get(list_bookmarks).post(add_bookmark),
        )
        .route(
            "/api/chats/{character}/{chat}/bookmarks/{bookmark}",
            delete(remove_bookmark),
        )
        .route(
            "/api/chats/{character}/{chat}/state",
            get(scene::get_character_state).put(scene::put_character_state),
        )
        .route(
            "/api/chats/{character}/{chat}/state/extract",
            post(scene::extract_character_state),
        )
        .route(
            "/api/chats/{character}/{chat}/state/image",
            post(scene::generate_character_scene_image),
        )
        .route(
            "/api/chats/{character}/{chat}",
            get(get_chat).post(save_chat).delete(delete_chat),
        )
        .route("/api/chats/{character}/{chat}/export", get(export_chat))
        .route("/api/chats/{character}/{chat}/import", post(import_chat))
        .route("/api/chats/{character}/{chat}/rename", post(rename_chat))
        .route("/api/groups", get(list_groups).post(create_group))
        .route("/api/groups/duplicates", get(list_duplicate_members))
        .route(
            "/api/groups/{id}/merge-duplicates",
            post(merge_duplicate_members),
        )
        .route("/api/groups/import", post(import_group))
        .route(
            "/api/groups/{id}",
            get(get_group).put(update_group).delete(delete_group),
        )
        .route("/api/groups/{id}/export", get(export_group))
        .route("/api/groups/{id}/greetings", get(list_group_greetings))
        .route("/api/groups/{id}/next-scene", post(novel::next_novel_scene))
        .route("/api/groups/{id}/novel/distill", post(novel::distill_scene))
        .route(
            "/api/groups/{id}/novel/distill/apply",
            post(novel::apply_scene_facts),
        )
        .route(
            "/api/groups/{id}/chats",
            get(list_group_chats).post(create_group_chat),
        )
        .route(
            "/api/groups/{id}/chats/{chat}",
            get(get_group_chat)
                .put(save_group_chat)
                .delete(delete_group_chat),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/state",
            get(scene::get_group_state).put(scene::put_group_state),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/state/extract",
            post(scene::extract_group_state),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/state/image",
            post(scene::generate_group_scene_image),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/export",
            get(export_group_chat),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/import",
            post(import_group_chat),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/rename",
            post(rename_group_chat),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/generate",
            post(generate_group),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/scene",
            post(ensemble::generate_group_scene),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/narrate",
            post(narrator::generate_scene_narrator),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/context",
            post(group_context_preview),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/settings",
            get(get_group_chat_settings).put(save_group_chat_settings),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/messages/system",
            post(append_group_system_message),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/messages/{index}",
            patch(update_group_message).delete(delete_group_message),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/rollback",
            post(rollback_group_chat),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/vectors/index",
            post(index_group_vectors),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/vectors/status",
            get(group_vector_status),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/vectors/search",
            post(search_group_vectors),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/memory/summarize",
            post(summarize_group_memory),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/memory/extract",
            post(extract_group_memory),
        )
        .route(
            "/api/quick-replies",
            get(list_quick_replies).put(save_quick_replies),
        )
        .route(
            "/api/regex-rules",
            get(list_regex_rules).put(save_regex_rules),
        )
        .route("/api/personas", get(list_personas).put(save_personas))
        .route("/api/worlds", get(list_worlds))
        .route(
            "/api/worlds/{name}",
            get(get_world)
                .post(create_world)
                .put(save_world)
                .delete(delete_world),
        )
        .route("/api/worlds/{name}/export", get(export_world))
        .route("/api/presets", get(list_presets).post(create_preset))
        .route("/api/presets/import", post(import_preset))
        .route(
            "/api/presets/{name}",
            get(get_preset)
                .post(save_preset)
                .put(save_preset)
                .delete(delete_preset),
        )
        .route("/api/presets/{name}/export", get(export_preset))
        .route("/api/tts", post(tts))
        .route("/api/asr", post(asr))
        .route("/api/asr/stream", get(asr_stream))
        .route("/api/translate", post(translate))
        .route("/api/images/generate", post(generate_image))
        .route("/api/generate", post(generate))
        .route("/api/models", get(list_models))
        .route(
            "/api/agent/attachments",
            post(agent::attachments::upload_attachment),
        )
        .route(
            "/api/agent/attachments/{id}",
            delete(agent::attachments::delete_attachment),
        )
        .route(
            "/api/agent/attachments/{id}/raw",
            get(agent::attachments::read_attachment),
        )
        .route(
            "/api/agent/providers",
            get(agent::providers::list_providers).post(agent::providers::create_provider_route),
        )
        .route(
            "/api/agent/providers/probe",
            post(agent::providers::probe_provider_route),
        )
        .route(
            "/api/agent/providers/fallbacks",
            get(agent::providers::get_fallbacks).put(agent::providers::set_fallbacks_route),
        )
        .route(
            "/api/agent/providers/{id}",
            put(agent::providers::update_provider_route)
                .delete(agent::providers::delete_provider_route),
        )
        .route("/api/settings", get(get_settings))
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        .layer(middleware::from_fn_with_state(state.clone(), require_token))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            maintenance_gate,
        ));
    if let Some(limiter) = RateLimiter::new(state.limits.rate_limit_per_minute.unwrap_or(0)) {
        api = api.layer(middleware::from_fn(move |request, next| {
            let limiter = Arc::clone(&limiter);
            async move { rate_limit(limiter, request, next).await }
        }));
    }
    // OAuth 回调由浏览器直接打开，拿不到自定义鉴权头；靠一次性 state 防伪。
    api.route("/oauth/mcp/callback", get(mcp_admin::oauth_callback))
        .layer(build_cors(&state.cors_origins))
        .layer(TraceLayer::new_for_http())
        .merge(media)
        .with_state(state)
        .fallback_service(ServeDir::new(web_dir))
        .layer(middleware::from_fn(reject_source_files))
        .layer(middleware::from_fn(security_headers))
        .layer(middleware::from_fn(cache_headers))
        .layer(CompressionLayer::new())
}

/// 静态目录里可能同时放着前端源码（`.ts` 等），只应作为构建输入，
/// 不允许浏览器直接下载；命中源码扩展名时按不存在处理。
fn is_source_asset_path(path: &str) -> bool {
    if path.starts_with("/api/") || path.starts_with("/media/") {
        return false;
    }
    let decoded = path.to_ascii_lowercase().replace("%2e", ".");
    let name = decoded
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("");
    [".ts", ".tsx", ".mts", ".cts"]
        .iter()
        .any(|ext| name.ends_with(ext))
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
    let Some(expected) = state.auth_token.as_deref() else {
        return next.run(req).await;
    };
    let path = req.uri().path();
    let protected = path.starts_with("/api/") || path == "/media" || path.starts_with("/media/");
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
async fn metrics(State(state): State<Arc<ApiState>>) -> Json<serde_json::Value> {
    let snapshot = dimworld_agent::metrics::snapshot();
    let (indexed_chats, indexed_chars) = state.engine.store.chat_index_stats();
    Json(serde_json::json!({
        "uptime_secs": snapshot.uptime_secs,
        "counters": snapshot.counters,
        "timings": snapshot.timings,
        "chat_index": {
            "chats": indexed_chats,
            "chars": indexed_chars,
        },
    }))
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

async fn agent_page(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    page_with_versions(&state.web_dir, "agent.html", &headers).await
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
#[path = "chat/expression.rs"]
mod expression;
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
