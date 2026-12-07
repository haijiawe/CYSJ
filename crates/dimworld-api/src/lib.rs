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
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{delete, get, post, put};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    middleware::{self, Next},
};
use dimworld_agent::{AgentCancellation, Tool};
use dimworld_contract::{
    AsrResponse, BackupListResponse, BackupResponse, BackupSummary, BookmarksResponse,
    BranchChatResponse, CharacterImportResponse, CharacterSummary, ChatIdResponse,
    ChatWriteResponse, CountResponse, CreatedChatResponse, ExtensionInfo, ExtensionScope,
    ExtensionsResponse, ExtractMemoryResponse, GenerateMode, GenerateRequest, GroupGreetingItem,
    GroupGreetingsResponse, GroupSummarizeResponse, GroupVectorIndexResponse, Health,
    ImageResponse, ImportResponse, MemoryListResponse, MemoryOverviewResponse,
    MemoryRecordResponse, MemoryScopeSummary, OkResponse, PresetSavedResponse, PromptSectionInfo,
    ProviderSummary, ProvidersResponse, RecallResponse, RestoreBackupResponse, ServerInfo,
    ServiceFlags, SettingsResponse, StreamEvent, SummarizeResponse, TimelineDay, TimelineResponse,
    TranslateResponse, TtsResponse, UsageResponse, VectorHitSummary, VectorHitsResponse,
    VectorIndexResponse, VectorIndexState, VectorStatus, WorldCreatedResponse, WorldSavedResponse,
};
use dimworld_core::{
    ChatContextInput, Engine, EngineError, ExtractedFact, GroupContextInput,
    apply_character_regex_scripts, apply_regex_rules, strip_leading_assistant_tag, validate_regex,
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
use tokio::sync::RwLock as AsyncRwLock;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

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
        Self {
            tts: None,
            image: None,
            transcription: None,
            streaming_asr: None,
            ocr: None,
            browser: None,
            embedding: None,
            vectors: Arc::new(VectorStore::new(root)),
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
    /// 写工具审批信箱；仅流式运行会挂 gate。
    pub agent_approvals: Arc<AgentApprovalHub>,
    /// 是否启用暗场导演。CLI `--director` 或 `dimworld_DIRECTOR=1`。
    pub director_enabled: bool,
    /// 导演预算模式：`full` / `economy` / `off`；空串按 economy。
    pub director_mode: String,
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
        let mut windows = self.windows.lock().expect("限流窗口锁");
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
mod agent_approval;
mod agent_coding;
mod agent_creator;
mod agent_general;
mod aux_stream;
mod browser_ui;
mod creator;
mod ensemble;
mod mcp_admin;
mod novel;
mod recall;
mod research;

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
        .route("/api/server", get(server_info))
        .route("/api/usage", get(get_usage))
        .route("/api/agent/run", post(agent::run))
        .route("/api/agent/run/stream", post(agent::run_stream))
        .route("/api/agent/team", post(agent::run_agent_team))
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
        .route("/api/agent/runs", get(agent::list_runs))
        .route(
            "/api/agent/runs/{id}",
            get(agent::get_run).delete(agent::delete_run),
        )
        .route("/api/agent/runs/{id}/cancel", post(agent::cancel_run))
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
        .route("/api/creator/draft", post(creator::draft))
        .route("/api/creator/novel/adopt", post(novel::adopt))
        .route("/api/creator/novel/remix", post(novel::remix))
        .route(
            "/api/creator/novel/projects",
            get(novel::list_projects).post(novel::save_project),
        )
        .route("/api/creator/novel/search", get(novel::search_projects))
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
        .route("/api/expressions", get(expressions::list_all))
        .route(
            "/api/characters/{id}/expressions",
            get(expressions::get_expressions).put(expressions::put_expressions),
        )
        .route(
            "/api/characters/{id}/expressions/generate",
            post(expressions::generate_expressions),
        )
        .route(
            "/api/characters/{id}/expressions/{emotion}/upload",
            post(expressions::upload_expression),
        )
        .route(
            "/api/characters/{id}/expressions/{emotion}",
            delete(expressions::delete_expression),
        )
        .route("/api/characters/{id}/chats", get(list_chats))
        .route("/api/characters/{id}/world-info", get(list_world_info))
        .route("/api/backups", get(list_backups).post(create_backup))
        .route("/api/backups/{id}/restore", post(restore_backup))
        .route("/api/backups/{id}", axum::routing::delete(delete_backup))
        .route("/api/actors", get(list_actors))
        .route("/api/actors/{id}", get(get_actor).put(save_actor))
        .route("/api/chats/search", get(search_chats))
        .route("/api/chats/recent", get(recent_chats))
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
        .route("/api/memory/archive", post(archive_memory))
        .route("/api/memory/purge", post(purge_memory))
        .route("/api/memory/{id}", axum::routing::put(update_memory))
        .route("/api/chats/{character}/{chat}/branch", post(branch_chat))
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
        .layer(middleware::from_fn(security_headers))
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
    _cached_tokens: u64,
) {
    let record = UsageRecord {
        day_index: current_day_index(),
        kind: kind.into(),
        model: engine.config.model.clone(),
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

/// 显式给 `/` 一个 handler：`nest` 之后内层 fallback 不保证生效，
/// 首页由这里读文件，静态资源仍交给 ServeDir。
async fn index_page(State(state): State<Arc<ApiState>>) -> Result<Html<String>, ApiError> {
    page_with_versions(&state.web_dir, "index.html").await
}

async fn backstage_page(State(state): State<Arc<ApiState>>) -> Result<Html<String>, ApiError> {
    page_with_versions(&state.web_dir, "backstage.html").await
}

async fn agent_page(State(state): State<Arc<ApiState>>) -> Result<Html<String>, ApiError> {
    page_with_versions(&state.web_dir, "agent.html").await
}

async fn browser_page(State(state): State<Arc<ApiState>>) -> Result<Html<String>, ApiError> {
    page_with_versions(&state.web_dir, "browser.html").await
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

async fn layout_page(State(state): State<Arc<ApiState>>) -> Result<Html<String>, ApiError> {
    page_with_versions(&state.web_dir, "ui-layout.html").await
}

/// 读一个页面，并给里面引用的本地 js/css 拼上 mtime 版本号。
async fn page_with_versions(
    web_dir: &std::path::Path,
    file: &str,
) -> Result<Html<String>, ApiError> {
    let path = web_dir.join(file);
    let html = tokio::fs::read_to_string(&path).await.map_err(|e| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取 {} 失败: {e}", path.display()),
        )
    })?;
    Ok(Html(versioned_html(web_dir, &html).await))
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
mod characters;
mod director;
mod expressions;
mod generate;
mod groups;
mod media;
mod memory;
mod messages;
mod prefs;
mod scene;
mod system;
mod vectors;

use characters::*;
use generate::*;
use groups::*;
use media::*;
use memory::*;
use messages::*;
use prefs::*;
use system::*;
use vectors::*;
#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Method, Request};
    use dimworld_core::EngineConfig;
    use dimworld_domain::{ActorKind, ActorMemoryPolicy};
    use dimworld_llm::{ChatDelta, ChatRequest, ChatStream, LlmError, ModelPort};
    use dimworld_services::TranscriptionRequest;
    use dimworld_store::Store;
    use http_body_util::BodyExt;
    use std::time::Duration;
    use tower::ServiceExt;

    struct EmptyModel;

    #[async_trait::async_trait]
    impl ModelPort for EmptyModel {
        async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
            Ok(ChatStream::new(futures_util::stream::empty()))
        }
    }

    struct FakeImage {
        prompt: Arc<std::sync::Mutex<String>>,
        bytes: Vec<u8>,
    }

    #[async_trait::async_trait]
    impl ImagePort for FakeImage {
        async fn generate(
            &self,
            request: ImageRequest,
        ) -> Result<dimworld_services::ImageResult, ServiceError> {
            *self.prompt.lock().unwrap() = request.prompt;
            Ok(dimworld_services::ImageResult {
                bytes: Some(self.bytes.clone()),
                url: None,
                revised_prompt: None,
                backend: Some("test".into()),
            })
        }
    }

    struct FakeTranscription {
        seen: Arc<std::sync::Mutex<(String, Vec<u8>)>>,
    }

    #[async_trait::async_trait]
    impl TranscriptionPort for FakeTranscription {
        async fn transcribe(
            &self,
            request: TranscriptionRequest,
        ) -> Result<dimworld_services::TranscriptionResult, ServiceError> {
            let bytes = std::fs::read(&request.path).unwrap_or_default();
            let ext = request
                .path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default()
                .to_string();
            *self.seen.lock().unwrap() = (ext, bytes);
            Ok(dimworld_services::TranscriptionResult {
                text: " 这是一段语音测试。 ".into(),
            })
        }
    }

    struct JsonModel {
        output: String,
        seen: Arc<std::sync::Mutex<String>>,
    }

    #[async_trait::async_trait]
    impl ModelPort for JsonModel {
        async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
            if let Some(user) = request.messages.last() {
                *self.seen.lock().unwrap() = user.content.clone();
            }
            Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
                ChatDelta::Content(self.output.clone()),
            )])))
        }
    }

    struct SequenceModel {
        outputs: Vec<String>,
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }
    #[async_trait::async_trait]
    impl ModelPort for SequenceModel {
        async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
            let index = {
                let mut seen = self.seen.lock().unwrap();
                let index = seen.len();
                if let Some(user) = request.messages.last() {
                    seen.push(user.content.clone());
                }
                index
            };
            let output = self
                .outputs
                .get(index)
                .or_else(|| self.outputs.last())
                .cloned()
                .unwrap_or_default();
            Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
                ChatDelta::Content(output),
            )])))
        }
    }

    struct PromptRecordingModel {
        outputs: Vec<String>,
        systems: Arc<std::sync::Mutex<Vec<String>>>,
        users: Arc<std::sync::Mutex<Vec<String>>>,
    }

    #[async_trait::async_trait]
    impl ModelPort for PromptRecordingModel {
        async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
            let system = request
                .messages
                .iter()
                .filter(|message| message.role == "system")
                .map(|message| message.content.clone())
                .collect::<Vec<_>>()
                .join("\n");
            let user = request
                .messages
                .iter()
                .rev()
                .find(|message| message.role == "user")
                .map(|message| message.content.clone())
                .unwrap_or_default();
            let index = {
                let mut systems = self.systems.lock().unwrap();
                let mut users = self.users.lock().unwrap();
                systems.push(system);
                users.push(user);
                systems.len() - 1
            };
            let output = self
                .outputs
                .get(index)
                .or_else(|| self.outputs.last())
                .cloned()
                .unwrap_or_default();
            Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
                ChatDelta::Content(output),
            )])))
        }
    }

    struct SceneAuditModel {
        outputs: Vec<String>,
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }

    #[async_trait::async_trait]
    impl ModelPort for SceneAuditModel {
        async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
            let joined = request
                .messages
                .iter()
                .map(|message| message.content.clone())
                .collect::<Vec<_>>()
                .join("\n");
            let index = {
                let mut seen = self.seen.lock().unwrap();
                let index = seen.len();
                seen.push(joined);
                index
            };
            let output = self
                .outputs
                .get(index)
                .or_else(|| self.outputs.last())
                .cloned()
                .unwrap_or_default();
            Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
                ChatDelta::Content(output),
            )])))
        }
    }

    struct TestApp {
        router: Router,
        store: Store,
        state: Arc<ApiState>,
        _root: PathBuf,
    }

    impl Drop for TestApp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self._root);
        }
    }

    fn test_app() -> TestApp {
        test_app_with_limits(ApiLimits::default())
    }

    fn test_app_with_limits(limits: ApiLimits) -> TestApp {
        test_app_with_model(Arc::new(EmptyModel), limits)
    }

    fn test_app_with_model(model: Arc<dyn ModelPort>, limits: ApiLimits) -> TestApp {
        test_app_full(model, limits, None, Vec::new())
    }

    /// 只放行指定来源的实例，用来验证跨域策略确实按白名单工作。
    fn test_app_with_cors(origin: &str) -> TestApp {
        test_app_full(
            Arc::new(EmptyModel),
            ApiLimits::default(),
            None,
            vec![HeaderValue::from_str(origin).unwrap()],
        )
    }

    fn test_app_with_token(token: &str) -> TestApp {
        test_app_full(
            Arc::new(EmptyModel),
            ApiLimits::default(),
            Some(token.into()),
            Vec::new(),
        )
    }

    fn test_app_full(
        model: Arc<dyn ModelPort>,
        limits: ApiLimits,
        auth_token: Option<String>,
        cors_origins: Vec<HeaderValue>,
    ) -> TestApp {
        test_app_full_with_mcp(model, limits, auth_token, cors_origins, None)
    }

    fn test_app_with_mcp_config(path: std::path::PathBuf) -> TestApp {
        test_app_full_with_mcp(
            Arc::new(EmptyModel),
            ApiLimits::default(),
            None,
            Vec::new(),
            Some(path),
        )
    }

    fn test_app_with_image(image: Arc<dyn ImagePort>) -> TestApp {
        test_app_full_services(
            Arc::new(EmptyModel),
            ApiLimits::default(),
            None,
            Vec::new(),
            None,
            Some(image),
        )
    }

    fn test_app_with_transcription(transcription: Arc<dyn TranscriptionPort>) -> TestApp {
        let root = std::env::temp_dir().join(format!("dimworld-asr-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let store = Store::new(&root).unwrap();
        let engine = Arc::new(Engine::new(
            store.clone(),
            Arc::new(EmptyModel),
            EngineConfig::default(),
        ));
        let mut services = MediaServices::disabled(&root);
        services.transcription = Some(transcription);
        let state = Arc::new(ApiState {
            engine,
            web_dir: root.join("web"),
            agent_workspace: root.join("agent-workspace"),
            provider_id: "openai".into(),
            services,
            extensions: Arc::new(ExtensionHost::new(&root)),
            limits: ApiLimits::default(),
            auth_token: None,
            browser_allow_local: false,
            maintenance: Arc::new(AsyncRwLock::new(())),
            cors_origins: Vec::new(),
            agent_tools: Vec::new(),
            mcp_tools: Arc::new(RwLock::new(Vec::new())),
            mcp_config_path: Arc::new(RwLock::new(None)),
            mcp_status: Arc::new(Mutex::new(McpRuntimeStatus::default())),
            mcp_oauth_pending: Arc::new(Mutex::new(HashMap::new())),
            agent_cancellations: Arc::new(Mutex::new(HashMap::new())),
            agent_approvals: Arc::new(AgentApprovalHub::new()),
            director_enabled: false,
            director_mode: String::new(),
        });
        TestApp {
            router: router(state.clone()),
            store,
            state,
            _root: root,
        }
    }

    fn test_app_full_with_mcp(
        model: Arc<dyn ModelPort>,
        limits: ApiLimits,
        auth_token: Option<String>,
        cors_origins: Vec<HeaderValue>,
        mcp_config_path: Option<std::path::PathBuf>,
    ) -> TestApp {
        test_app_full_services(
            model,
            limits,
            auth_token,
            cors_origins,
            mcp_config_path,
            None,
        )
    }

    fn test_app_full_services(
        model: Arc<dyn ModelPort>,
        limits: ApiLimits,
        auth_token: Option<String>,
        cors_origins: Vec<HeaderValue>,
        mcp_config_path: Option<std::path::PathBuf>,
        image: Option<Arc<dyn ImagePort>>,
    ) -> TestApp {
        test_app_full_services_director(
            model,
            limits,
            auth_token,
            cors_origins,
            mcp_config_path,
            image,
            false,
            String::new(),
        )
    }

    fn test_app_with_director(model: Arc<dyn ModelPort>, mode: &str) -> TestApp {
        test_app_full_services_director(
            model,
            ApiLimits::default(),
            None,
            Vec::new(),
            None,
            None,
            true,
            mode.to_string(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn test_app_full_services_director(
        model: Arc<dyn ModelPort>,
        limits: ApiLimits,
        auth_token: Option<String>,
        cors_origins: Vec<HeaderValue>,
        mcp_config_path: Option<std::path::PathBuf>,
        image: Option<Arc<dyn ImagePort>>,
        director_enabled: bool,
        director_mode: String,
    ) -> TestApp {
        let root = std::env::temp_dir().join(format!("dimworld-api-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let store = Store::new(&root).unwrap();
        let engine = Arc::new(Engine::new(store.clone(), model, EngineConfig::default()));
        let mut services = MediaServices::disabled(&root);
        services.image = image;
        services.image_model = "fake-image".into();
        let state = Arc::new(ApiState {
            engine,
            web_dir: root.join("web"),
            agent_workspace: root.join("agent-workspace"),
            provider_id: "openai".into(),
            services,
            extensions: Arc::new(ExtensionHost::new(&root)),
            limits,
            auth_token,
            browser_allow_local: false,
            maintenance: Arc::new(AsyncRwLock::new(())),
            cors_origins,
            agent_tools: Vec::new(),
            mcp_tools: Arc::new(RwLock::new(Vec::new())),
            mcp_config_path: Arc::new(RwLock::new(mcp_config_path)),
            mcp_status: Arc::new(Mutex::new(McpRuntimeStatus::default())),
            mcp_oauth_pending: Arc::new(Mutex::new(HashMap::new())),
            agent_cancellations: Arc::new(Mutex::new(HashMap::new())),
            agent_approvals: Arc::new(AgentApprovalHub::new()),
            director_enabled,
            director_mode,
        });
        TestApp {
            router: router(state.clone()),
            store,
            state,
            _root: root,
        }
    }

    async fn call(
        app: &TestApp,
        method: Method,
        uri: &str,
        body: Option<serde_json::Value>,
    ) -> (StatusCode, serde_json::Value) {
        call_with_headers(app, method, uri, body, &[]).await
    }

    async fn call_raw(
        app: &TestApp,
        method: Method,
        uri: &str,
        body: Vec<u8>,
        content_type: &str,
    ) -> (StatusCode, Vec<u8>) {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", content_type);
        if body.is_empty() {
            request = Request::builder().method("GET").uri(uri);
        }
        let response = app
            .router
            .clone()
            .oneshot(request.body(Body::from(body)).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, bytes.to_vec())
    }

    async fn call_with_headers(
        app: &TestApp,
        method: Method,
        uri: &str,
        body: Option<serde_json::Value>,
        headers: &[(&str, &str)],
    ) -> (StatusCode, serde_json::Value) {
        let mut request = Request::builder().method(method).uri(uri);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let body = match body {
            Some(value) => {
                request = request.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        let response = app
            .router
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value = if bytes.is_empty() {
            json!({})
        } else {
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&bytes) }))
        };
        (status, value)
    }

    #[tokio::test]
    async fn backstage_page_serves_redirect_stub_and_legacy_manage_redirects() {
        let app = test_app();
        let web = app._root.join("web");
        std::fs::create_dir_all(&web).unwrap();
        std::fs::write(
            web.join("backstage.html"),
            "<!doctype html><html><body>后台已并入舞台</body></html>",
        )
        .unwrap();

        let (status, body) = call(&app, Method::GET, "/backstage", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body["raw"].as_str().unwrap().contains("后台已并入舞台"));

        let (status, _) = call(&app, Method::GET, "/backstage.html", None).await;
        assert_eq!(status, StatusCode::OK);

        let response = app
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/manage.html")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::PERMANENT_REDIRECT);
        assert_eq!(
            response.headers()[axum::http::header::LOCATION],
            "./#admin/characters"
        );

        let response = app
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/admin.html")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::PERMANENT_REDIRECT);
        assert_eq!(
            response.headers()[axum::http::header::LOCATION],
            "./#admin/characters"
        );
    }

    #[tokio::test]
    async fn creator_draft_returns_structured_json_without_writing_assets() {
        let seen = Arc::new(std::sync::Mutex::new(String::new()));
        let model = Arc::new(JsonModel {
            output: "```json\n{\"name\":\"林砚\",\"tagline\":\"旧书店老板\"}\n```".into(),
            seen: seen.clone(),
        });
        let app = test_app_with_model(model, ApiLimits::default());
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/creator/draft",
            Some(json!({
                "kind": "character",
                "brief": "雨夜书店的老板，克制一点",
                "context": { "scene": "打烊后的书店", "cast": ["林砚"] }
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["draft"]["name"], "林砚");
        assert!(body["notes"].as_str().unwrap().contains("草稿"));
        assert!(body.get("raw").is_none());
        let prompt = seen.lock().unwrap().clone();
        assert!(prompt.contains("雨夜书店的老板"));
        assert!(prompt.contains("打烊后的书店"));
        assert!(app.store.list_characters().unwrap().is_empty());
        let usage = app.store.usage_summary(current_day_index()).unwrap();
        assert_eq!(usage.requests, 1);
        assert!(usage.prompt_tokens > 0);
        assert!(usage.completion_tokens > 0);
    }

    #[tokio::test]
    async fn creator_draft_rejects_when_token_quota_is_too_small() {
        let app = test_app_with_model(
            Arc::new(JsonModel {
                output: r#"{"name":"林砚"}"#.into(),
                seen: Default::default(),
            }),
            ApiLimits::daily_token_limit(1),
        );
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/creator/draft",
            Some(json!({ "kind": "character", "brief": "雨夜书店的老板" })),
        )
        .await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
        assert_eq!(
            app.store
                .usage_summary(current_day_index())
                .unwrap()
                .requests,
            0
        );
    }

    #[tokio::test]
    async fn creator_draft_rejects_empty_brief_and_unknown_kind() {
        let app = test_app();
        let (status, _) = call(
            &app,
            Method::POST,
            "/api/creator/draft",
            Some(json!({ "kind": "character", "brief": "  " })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, _) = call(
            &app,
            Method::POST,
            "/api/creator/draft",
            Some(json!({ "kind": "costume", "brief": "一件戏服" })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn creator_ensemble_returns_world_cast_and_opening_without_writing_assets() {
        let seen = Arc::new(std::sync::Mutex::new(String::new()));
        let model = Arc::new(JsonModel {
            output: r#"{
                "world": {"book_name": "雪灯旅店", "entries": [
                    {"keys": ["雪灯", "旅店"], "content": "灯芯里封着旧年的风，谁提着灯进门，谁就欠旅店一段旧事。"},
                    {"keys": ["门缝", "雪"], "content": "雪从门缝里进来，落到柜台上会化成一行小字，写的是来客没说完的话。"},
                    {"keys": ["账本", "名字"], "content": "账本只认亲笔，写错名字的人第二天会忘了自己为何来。"}
                ]},
                "characters": [
                    {"name": "林砚", "tagline": "守夜人", "description": "守了七年夜的老门房", "personality": "话少，先看鞋上的雪", "scenario": "从门后出来，手里提着那盏雪灯", "first_mes": "门没关，雪先进来了。"},
                    {"name": "阿栖", "tagline": "跑腿的", "description": "替人送信的姑娘", "personality": "嘴快，遇到秘密反而沉默", "scenario": "抱着湿透的信袋冲进门", "first_mes": "你也在等那盏灯？"},
                    {"name": "白鹭", "tagline": "账房", "description": "替旅店记账的年轻人", "personality": "客气，句句不离名字", "scenario": "从柜台后抬起头，笔尖还滴着墨", "first_mes": "名字写在簿上了吗？"}
                ],
                "opening": {"speaker": "林砚", "summary": "雪夜来客", "scene": "北境旅店，午夜，林砚在门后，阿栖刚进门，白鹭在柜台后。", "text": "雪压住门缝，灯芯响了一声。林砚把灯往柜台上放，光里浮着细雪。", "beats": ["写下名字", "问灯从哪里来", "翻开账本"]}
            }"#
            .into(),
            seen: seen.clone(),
        });
        let app = test_app_with_model(model, ApiLimits::default());
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/creator/draft",
            Some(json!({
                "kind": "ensemble",
                "brief": "雪原旅店，三个各怀秘密的人",
                "constraints": { "language": "zh", "max_words": 1200 }
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["kind"], "ensemble");
        assert_eq!(body["draft"]["characters"].as_array().unwrap().len(), 3);
        assert_eq!(body["draft"]["opening"]["speaker"], "林砚");
        assert!(
            body["notes"]
                .as_str()
                .unwrap()
                .contains("世界、角色和第一幕")
        );
        assert!(
            body.get("issues").is_none(),
            "完整草稿不应带检查问题：{body}"
        );
        let prompt = seen.lock().unwrap().clone();
        assert!(prompt.contains("雪原旅店"));
        assert!(app.store.list_characters().unwrap().is_empty());
        assert!(
            !app.store
                .worlds_dir()
                .read_dir()
                .unwrap()
                .any(|entry| entry.is_ok())
        );
    }

    #[tokio::test]
    async fn creator_repairs_a_truncated_draft_once() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let model = Arc::new(SequenceModel {
            outputs: vec![
                r#"{"world":{"book_name":"雪灯","entries":[{"keys":["灯"],"content":"灯亮时说的话会被记下来"#.into(),
                r#"{
                    "world": {"book_name": "雪灯", "entries": [
                        {"keys": ["灯"], "content": "灯亮时说的话会被记下来，成为一笔要还的债。"},
                        {"keys": ["门"], "content": "雪从门缝进来，落到柜台上会化成一行小字。"},
                        {"keys": ["账"], "content": "账本只认亲笔，写错名字的人会忘了自己为何来。"}
                    ]},
                    "characters": [
                        {"name": "林砚", "tagline": "守夜人", "description": "守了七年夜的老门房", "personality": "话少，先看鞋上的雪", "scenario": "从门后出来，手里提着雪灯", "first_mes": "门没关，雪先进来了。"},
                        {"name": "阿栖", "tagline": "跑腿的", "description": "替人送信的姑娘", "personality": "嘴快，遇到秘密反而沉默", "scenario": "抱着湿透的信袋冲进门", "first_mes": "你也在等那盏灯？"},
                        {"name": "白鹭", "tagline": "账房", "description": "替旅店记账的年轻人", "personality": "客气，句句不离名字", "scenario": "从柜台后抬起头，笔尖滴墨", "first_mes": "名字写在簿上了吗？"}
                    ],
                    "opening": {"speaker": "林砚", "summary": "雪夜来客", "scene": "北境旅店，午夜，林砚在门后。", "text": "雪压住门缝，灯芯响了一声。", "beats": ["写名字", "问灯", "翻账本"]}
                }"#
                .into(),
            ],
            seen: seen.clone(),
        });
        let app = test_app_with_model(model, ApiLimits::default());
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/creator/draft",
            Some(json!({
                "kind": "ensemble",
                "brief": "雪原旅店，三个各怀秘密的人",
                "constraints": { "language": "zh", "max_words": 1200 }
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["draft"]["characters"].as_array().unwrap().len(), 3);
        assert!(body["notes"].as_str().unwrap().contains("自修"));
        assert!(
            body.get("issues").is_none(),
            "自修后应该没有检查问题：{body}"
        );
        let prompts = seen.lock().unwrap().clone();
        assert_eq!(prompts.len(), 2, "应该只自修一次");
        assert!(prompts[1].contains("上一版不是完整 JSON"));
        assert!(prompts[1].contains("上一版原文"));
    }

    #[tokio::test]
    async fn novel_import_returns_story_bible_without_writing_assets() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let model = Arc::new(SequenceModel {
            outputs: vec![
                json!({
                    "summary": "末班车上捡到没有影子的少女",
                    "tone": "都市怪谈轻喜剧",
                    "characters": [
                        {"name": "林晚", "identity": "列车员", "traits": "怕黑嘴硬", "relationships": "捡到阿萤", "voice": "吐槽", "key_lines": ["票呢？"]},
                        {"name": "阿萤", "identity": "乘客", "traits": "天然", "relationships": "跟着林晚", "voice": "短句", "key_lines": ["别开灯。"]}
                    ],
                    "settings": [{"name": "末班车", "kind": "规则", "detail": "零点后只停靠有人真心想下车的站", "keys": ["末班车"]}],
                    "events": [{"chapter": "第一章", "what": "查票", "turn": "发现没有影子"}],
                    "scenes": [{"name": "末班车查票", "place": "车厢", "cast": ["林晚", "阿萤"], "what": "查票", "hook": "灯灭了"}]
                }).to_string(),
                json!({
                    "title": "长夜列车",
                    "kind": "single",
                    "logline": "一个怕黑的列车员，在末班车上捡到一位自称乘客的少女。",
                    "units": [
                        {"name": "末班车", "kind": "act", "summary": "林晚查票时捡到没有影子的阿萤。", "must_keep": ["阿萤没有影子"], "characters": ["林晚", "阿萤"], "scenes": [{"name": "末班车查票", "place": "车厢", "why": "两人第一次交锋"}]},
                        {"name": "终点站", "kind": "act", "summary": "两人在乘务室面对列车长，决定谁下车。", "must_keep": ["乘务室的灯不能关"], "characters": ["林晚", "阿萤"], "scenes": [{"name": "乘务室", "place": "乘务室", "why": "决定关不关灯"}]}
                    ],
                    "characters": [
                        {"name": "林晚", "role": "主角", "first_seen": "末班车"},
                        {"name": "阿萤", "role": "关键异类", "first_seen": "末班车"}
                    ],
                    "scene_target": 2,
                    "character_target": 2
                }).to_string(),
                json!({
                    "characters": [
                        {"name": "林晚", "aliases": ["小林子"], "tier": "core", "identity": "列车员", "first_seen": "末班车", "appearance": "", "relationships": [{"target": "阿萤", "relation": "捡到她"}], "evidence": "林晚捏着票夹", "speakable": true},
                        {"name": "阿萤", "aliases": [], "tier": "core", "identity": "乘客", "first_seen": "末班车", "appearance": "白色裙角", "relationships": [{"target": "林晚", "relation": "跟着他"}], "evidence": "座位下露出一截白色裙角", "speakable": true},
                        {"name": "列车长", "aliases": [], "tier": "support", "identity": "列车长", "first_seen": "终点站", "appearance": "", "relationships": [], "evidence": "门外传来列车长的声音", "speakable": true}
                    ],
                    "unresolved": []
                }).to_string(),
                json!({
                    "title": "长夜列车",
                    "logline": "一个怕黑的列车员，在末班车上捡到一位自称乘客的少女。",
                    "genre": ["都市", "怪谈", "轻喜剧"],
                    "tone": "轻喜剧",
                    "world": {
                        "book_name": "长夜列车",
                        "entries": novel_world_entries()
                    },
                    "outline": [
                        {"act": "第一幕", "title": "末班车", "summary": "林晚查票时捡到没有影子的阿萤。", "beats": ["查票", "发现没有影子", "藏进乘务室"], "unit": "末班车"},
                        {"act": "第二幕", "title": "终点站", "summary": "两人面对列车长，决定谁下车。", "beats": ["谈判", "关灯", "补票"], "unit": "终点站"}
                    ]
                }).to_string(),
                json!({
                    "characters": novel_import_draft()["characters"].clone()
                }).to_string(),
                json!({
                    "scenes": [
                        {"name": "末班车查票", "unit": "末班车", "mode": "group", "cast": ["林晚", "阿萤"], "scene": "午夜，旧站发出的末班车，车厢灯一闪一闪。", "goal": "查清阿萤的票，决定要不要把她藏起来。", "opening": "灯闪了一下。林晚捏着票夹，看见最后一排座位下露出一截白色裙角。他敲了敲扶手：“票。”裙角往里缩了缩。", "speaker": "林晚"},
                        {"name": "乘务室", "unit": "终点站", "mode": "single", "cast": ["林晚"], "scene": "列车尾部的乘务室，门反锁，灯绳垂在手边。", "goal": "在列车长敲门之前决定关不关灯。", "opening": "林晚把门反锁，灯绳就在手边。门外传来列车长的声音：“小林子，乘务室的灯，不能关。”", "speaker": "林晚"}
                    ]
                }).to_string(),
                json!({
                    "issues": []
                }).to_string(),
            ],
            seen: seen.clone(),
        });
        let app = test_app_with_model(model, ApiLimits::default());
        let text = "午夜十二点，末班车驶进旧站。林晚捏着票夹，看见最后一排的座位下露出一截白色裙角。他喊了两声，没有人应。".repeat(5);
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/creator/draft",
            Some(json!({
                "kind": "novel",
                "brief": "长夜列车",
                "novel": text,
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["kind"], "novel");
        assert_eq!(body["draft"]["title"], "长夜列车");
        assert_eq!(
            body["draft"]["characters"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .len(),
            2,
            "{body}"
        );
        assert!(
            body["draft"]["meta"]["world_entry_count"]
                .as_u64()
                .unwrap_or(0)
                >= 5,
            "{body}"
        );
        assert_eq!(body["draft"]["start"]["scene"], "末班车查票");
        assert!(
            !body["draft"]["start"]["opening"]
                .as_str()
                .unwrap_or_default()
                .is_empty(),
            "{body}"
        );
        assert_eq!(body["draft"]["scenes"].as_array().unwrap().len(), 2);
        assert_eq!(
            body["draft"]["character_graph"]["characters"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert!(body.get("issues").is_none(), "{body}");
        assert!(body["notes"].as_str().unwrap().contains("分析 Agent 拆出"));
        assert!(
            body["notes"]
                .as_str()
                .unwrap()
                .contains("角色图谱收录 3 人")
        );
        assert!(app.store.list_characters().unwrap().is_empty());
        assert!(app.store.list_groups().unwrap().is_empty());
        assert!(!app.store.world_exists("长夜列车"));
        let prompts = seen.lock().unwrap().clone();
        assert_eq!(
            prompts.len(),
            7,
            "应该是一次分块 + 分析 + 角色图谱 + 世界观大纲 + 角色 + 场景 + 审稿"
        );
        assert!(prompts[0].contains("第 1/1 段"));
        assert!(prompts[1].contains("分析规则"), "{prompts:#?}");
        assert!(prompts[2].contains("角色图谱"), "{prompts:#?}");
        assert!(prompts[3].contains("分析 Agent 的故事单元"));
        assert!(prompts[4].contains("人物与故事单元"));
        assert!(prompts[4].contains("角色图谱"));
        assert!(prompts[5].contains("角色表"));
        assert!(prompts[6].contains("审稿"), "{prompts:#?}");
    }

    #[tokio::test]
    async fn novel_import_rejects_short_text_and_bad_adopt_draft() {
        let app = test_app();
        let (status, _) = call(
            &app,
            Method::POST,
            "/api/creator/draft",
            Some(json!({ "kind": "novel", "brief": "太短", "novel": "只有几十个字。" })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let mut weak = novel_import_draft();
        weak["scenes"][0]["cast"] = json!(["不存在的人"]);
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/creator/novel/adopt",
            Some(json!({ "draft": weak })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(app.store.list_characters().unwrap().is_empty());
    }

    #[tokio::test]
    async fn novel_adopt_writes_world_cast_and_group_scenes() {
        let app = test_app();
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/creator/novel/adopt",
            Some(json!({ "draft": novel_import_draft() })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let world = body["world"].as_str().unwrap();
        assert!(app.store.world_exists(world));
        assert_eq!(body["characters"].as_array().unwrap().len(), 2);
        assert_eq!(body["scenes"].as_array().unwrap().len(), 2);
        assert!(body["entries"].as_u64().unwrap() >= 5);
        let starter = body["starter"].as_str().expect("采用结果必须返回起始场景");
        assert_eq!(body["scenes"][0]["starter"], true);
        assert_eq!(body["scenes"][0]["id"], starter);
        assert_eq!(body["scenes"][1]["starter"], false);
        assert_eq!(app.store.list_characters().unwrap().len(), 2);
        assert_eq!(app.store.list_groups().unwrap().len(), 2);
        for group in app.store.list_groups().unwrap() {
            assert_eq!(group.world_id.as_deref(), Some(world));
            assert!(!group.members.is_empty());
            assert_eq!(group.metadata["novel"]["source_title"], "长夜列车");
            assert!(group.metadata["novel"]["entry"].as_str().is_some());
            assert!(group.metadata["novel"]["exit"].as_str().is_some());
            let chats = app.store.list_group_chats(&group.id).unwrap();
            assert!(chats.contains(&"opening".to_string()), "{chats:?}");
            let chat = app.store.load_group_chat(&group.id, "opening").unwrap();
            let state = chat.scene_state().expect("采用时应写入场景状态");
            assert!(!state.location.is_empty(), "{state:?}");
            assert!(!state.present.is_empty(), "{state:?}");
            if group.id == starter {
                assert_eq!(state.location, "末班车车厢");
                assert_eq!(state.time_of_day, "午夜");
                assert_eq!(state.present.len(), 2);
            }
        }
    }

    #[tokio::test]
    async fn novel_scene_advance_marks_current_and_returns_next() {
        let app = test_app();
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/creator/novel/adopt",
            Some(json!({ "draft": novel_import_draft() })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let first = body["scenes"][0]["id"].as_str().unwrap().to_string();
        let second = body["scenes"][1]["id"].as_str().unwrap().to_string();

        let (status, advanced) = call(
            &app,
            Method::POST,
            &format!("/api/groups/{first}/next-scene"),
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{advanced}");
        assert_eq!(advanced["position"], 1);
        assert_eq!(advanced["total"], 2);
        assert_eq!(advanced["next"]["id"], second);
        let current = app.store.load_group(&first).unwrap();
        assert!(
            current.metadata["novel"]["completed_at_ms"]
                .as_i64()
                .is_some()
        );

        let (status, last) = call(
            &app,
            Method::POST,
            &format!("/api/groups/{second}/next-scene"),
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{last}");
        assert_eq!(last["next"], serde_json::Value::Null);
        assert_eq!(last["position"], 2);
    }

    #[tokio::test]
    async fn novel_project_restore_keeps_current_draft_as_version() {
        let app = test_app();
        let draft = novel_import_draft();
        let (status, saved) = call(
            &app,
            Method::POST,
            "/api/creator/novel/projects",
            Some(json!({ "draft": draft, "note": "导入" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let project_id = saved["id"].as_str().unwrap().to_string();

        let mut changed = draft.clone();
        changed["title"] = json!("长夜列车·改编");
        let (status, updated) = call(
            &app,
            Method::POST,
            "/api/creator/novel/projects",
            Some(json!({
                "id": project_id,
                "draft": changed,
                "note": "改编",
                "review_state": { "角色|林晚|description": "ignored" }
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{updated}");

        let (status, restored) = call(
            &app,
            Method::POST,
            &format!("/api/creator/novel/projects/{project_id}/restore"),
            Some(json!({ "version": 0 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{restored}");
        assert_eq!(restored["draft"]["title"], "长夜列车");
        assert_eq!(restored["review_state"]["角色|林晚|description"], "ignored");
        assert_eq!(restored["versions"].as_array().unwrap().len(), 2);
        assert_eq!(restored["versions"][1]["note"], "回滚前自动保存");

        let (status, _) = call(
            &app,
            Method::POST,
            &format!("/api/creator/novel/projects/{project_id}/restore"),
            Some(json!({ "version": 99 })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn novel_project_search_matches_draft_and_title() {
        let app = test_app();
        let (status, first) = call(
            &app,
            Method::POST,
            "/api/creator/novel/projects",
            Some(json!({ "draft": novel_import_draft(), "note": "导入" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{first}");
        let (status, second) = call(
            &app,
            Method::POST,
            "/api/creator/novel/projects",
            Some(json!({
                "draft": { "title": "另一本", "logline": "完全不同的故事" },
                "note": "导入"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{second}");

        let (status, body) = call(
            &app,
            Method::GET,
            "/api/creator/novel/search?q=%E9%98%BF%E8%90%A4",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["count"], 1);
        assert_eq!(body["results"][0]["title"], "长夜列车");
        assert!(
            body["results"][0]["matched_in"]
                .as_str()
                .is_some_and(|value| !value.is_empty())
        );

        let (status, body) = call(
            &app,
            Method::GET,
            "/api/creator/novel/search?q=%E5%8F%A6%E4%B8%80%E6%9C%AC",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["count"], 1);
        assert_eq!(body["results"][0]["title"], "另一本");
        assert_eq!(body["results"][0]["matched_in"], "书名");
    }

    #[tokio::test]
    async fn novel_scene_facts_merge_into_worldbook_with_evidence() {
        let app = test_app();
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/creator/novel/adopt",
            Some(json!({ "draft": novel_import_draft() })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let world = body["world"].as_str().unwrap();
        let group = body["scenes"][0]["id"].as_str().unwrap();
        let before = app.store.load_world(world).unwrap().entries.len();

        let (status, applied) = call(
            &app,
            Method::POST,
            &format!("/api/groups/{group}/novel/distill/apply"),
            Some(json!({
                "entries": [{
                    "comment": "车票背面",
                    "keys": ["车票", "票面"],
                    "content": "林晚在查票时确认票面会浮现乘客最想忘记的事。",
                    "kind": "item",
                    "evidence": "票呢？别告诉我你又坐过站了。",
                    "priority": 70
                }]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{applied}");
        assert_eq!(applied["added"], 1);
        let book = app.store.load_world(world).unwrap();
        assert_eq!(book.entries.len(), before + 1);
        let entry = book
            .entries
            .values()
            .find(|entry| entry.comment == "车票背面")
            .expect("应写入新世界书条目");
        assert_eq!(entry.extensions["novel"]["fact"], true);
        assert_eq!(
            entry.extensions["novel"]["evidence"],
            "票呢？别告诉我你又坐过站了。"
        );
        let saved_group = app.store.load_group(group).unwrap();
        assert!(
            saved_group.metadata["novel"]["facts_synced_at_ms"]
                .as_i64()
                .is_some()
        );

        let (status, merged) = call(
            &app,
            Method::POST,
            &format!("/api/groups/{group}/novel/distill/apply"),
            Some(json!({
                "entries": [{
                    "comment": "车票背面",
                    "keys": ["车票"],
                    "content": "补票时也必须回答票面问题。",
                    "kind": "rule",
                    "evidence": "无票乘客必须说出一个真实目的地。"
                }]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{merged}");
        assert_eq!(merged["added"], 0);
        assert_eq!(merged["updated"], 1);
        let book = app.store.load_world(world).unwrap();
        let entry = book
            .entries
            .values()
            .find(|entry| entry.comment == "车票背面")
            .unwrap();
        assert!(
            entry
                .content
                .contains("【本场补充】补票时也必须回答票面问题。")
        );

        let (status, _) = call(
            &app,
            Method::POST,
            &format!("/api/groups/{group}/novel/distill/apply"),
            Some(json!({
                "entries": [{
                    "comment": "无证据",
                    "keys": ["无证据"],
                    "content": "这句话没有证据。"
                }]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn novel_undo_restores_append_world_and_removes_chapter_assets() {
        let app = test_app();
        let draft = novel_import_draft();
        let (status, saved) = call(
            &app,
            Method::POST,
            "/api/creator/novel/projects",
            Some(json!({ "draft": draft, "note": "导入" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let project_id = saved["id"].as_str().unwrap();
        let (status, first) = call(
            &app,
            Method::POST,
            "/api/creator/novel/adopt",
            Some(json!({ "draft": draft, "project_id": project_id })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{first}");
        let world = first["world"].as_str().unwrap();
        let first_entries = first["entries"].as_u64().unwrap();
        let (status, second) = call(
            &app,
            Method::POST,
            "/api/creator/novel/adopt",
            Some(json!({
                "draft": novel_chapter_two_draft(),
                "target_world": world,
                "project_id": project_id
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{second}");
        assert_eq!(app.store.list_groups().unwrap().len(), 4);

        let (status, undone) = call(
            &app,
            Method::POST,
            &format!("/api/creator/novel/projects/{project_id}/undo"),
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{undone}");
        assert_eq!(undone["undone"]["append"], true);
        assert_eq!(undone["remaining_chapters"], 1);
        assert_eq!(app.store.list_groups().unwrap().len(), 2);
        assert_eq!(app.store.list_characters().unwrap().len(), 2);
        let book = app.store.load_world(world).unwrap();
        assert_eq!(book.entries.len() as u64, first_entries);

        let (status, undone) = call(
            &app,
            Method::POST,
            &format!("/api/creator/novel/projects/{project_id}/undo"),
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{undone}");
        assert_eq!(undone["undone"]["append"], false);
        assert_eq!(undone["remaining_chapters"], 0);
        assert!(!app.store.world_exists(world));
        assert!(app.store.list_groups().unwrap().is_empty());
        assert!(app.store.list_characters().unwrap().is_empty());

        let (status, again) = call(
            &app,
            Method::POST,
            &format!("/api/creator/novel/projects/{project_id}/undo"),
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{again}");
    }

    #[tokio::test]
    async fn novel_undo_can_rewind_to_an_earlier_chapter() {
        let app = test_app();
        let draft = novel_import_draft();
        let (status, saved) = call(
            &app,
            Method::POST,
            "/api/creator/novel/projects",
            Some(json!({ "draft": draft, "note": "导入" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let project_id = saved["id"].as_str().unwrap();
        let (status, first) = call(
            &app,
            Method::POST,
            "/api/creator/novel/adopt",
            Some(json!({ "draft": draft, "project_id": project_id })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{first}");
        let world = first["world"].as_str().unwrap();
        let (status, second) = call(
            &app,
            Method::POST,
            "/api/creator/novel/adopt",
            Some(json!({
                "draft": novel_chapter_two_draft(),
                "target_world": world,
                "project_id": project_id
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{second}");

        let (status, undone) = call(
            &app,
            Method::POST,
            &format!("/api/creator/novel/projects/{project_id}/undo"),
            Some(json!({ "chapter_index": 1 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{undone}");
        assert_eq!(undone["remaining_chapters"], 0);
        assert_eq!(undone["undone_chapters"].as_array().unwrap().len(), 2);
        assert_eq!(undone["undone_chapters"][0]["index"], 1);
        assert_eq!(undone["undone_chapters"][1]["index"], 2);
        assert!(!app.store.world_exists(world));
        assert!(app.store.list_groups().unwrap().is_empty());
        assert!(app.store.list_characters().unwrap().is_empty());

        let (status, project) = call(
            &app,
            Method::GET,
            &format!("/api/creator/novel/projects/{project_id}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{project}");
        assert!(project["chapters"].as_array().unwrap().is_empty());
        assert_eq!(project["adopted_world"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn novel_adopt_appends_chapter_and_records_project() {
        let app = test_app();
        let draft = novel_import_draft();
        let (status, saved) = call(
            &app,
            Method::POST,
            "/api/creator/novel/projects",
            Some(json!({ "draft": draft, "note": "导入" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let project_id = saved["id"].as_str().expect("保存草稿应返回项目 id");

        let (status, first) = call(
            &app,
            Method::POST,
            "/api/creator/novel/adopt",
            Some(json!({ "draft": draft, "project_id": project_id })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{first}");
        let world = first["world"].as_str().unwrap();
        assert_eq!(first["append"], false);
        assert_eq!(first["chapter_index"], 1);

        let second_draft = novel_chapter_two_draft();
        let (status, second) = call(
            &app,
            Method::POST,
            "/api/creator/novel/adopt",
            Some(json!({
                "draft": second_draft,
                "target_world": world,
                "project_id": project_id
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{second}");
        assert_eq!(second["append"], true);
        assert_eq!(second["chapter_index"], 2);
        assert_eq!(second["world"], world);
        assert_eq!(second["characters"].as_array().unwrap().len(), 2);
        assert_eq!(second["characters"][0]["reused"], true);
        assert_eq!(second["characters"][0]["name"], "林晚");
        assert_eq!(second["scenes"].as_array().unwrap().len(), 2);
        assert_eq!(app.store.list_characters().unwrap().len(), 2);
        assert_eq!(app.store.list_groups().unwrap().len(), 4);
        assert!(app.store.world_exists(world));
        let second_groups: Vec<_> = app
            .store
            .list_groups()
            .unwrap()
            .into_iter()
            .filter(|group| {
                group
                    .metadata
                    .pointer("/novel/chapter_index")
                    .and_then(serde_json::Value::as_u64)
                    == Some(2)
            })
            .collect();
        assert_eq!(second_groups.len(), 2);
        for group in &second_groups {
            assert_eq!(group.metadata["novel"]["project_id"], project_id);
            assert_eq!(group.metadata["novel"]["chapter_title"], "长夜列车·第二章");
        }

        let (status, project) = call(
            &app,
            Method::GET,
            &format!("/api/creator/novel/projects/{project_id}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{project}");
        assert_eq!(project["chapters"].as_array().unwrap().len(), 2);
        assert_eq!(project["adopted_world"], world);
        assert_eq!(project["title"], "长夜列车");
        assert_eq!(project["chapters"][1]["index"], 2);

        let (status, duplicate) = call(
            &app,
            Method::POST,
            "/api/creator/novel/adopt",
            Some(json!({
                "draft": second_draft,
                "target_world": world,
                "project_id": project_id
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{duplicate}");

        let (status, list) = call(&app, Method::GET, "/api/creator/novel/projects", None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(list["projects"].as_array().unwrap().len(), 1);
        assert_eq!(list["projects"][0]["chapter_count"], 2);

        let (status, _) = call(
            &app,
            Method::DELETE,
            &format!("/api/creator/novel/projects/{project_id}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, list) = call(&app, Method::GET, "/api/creator/novel/projects", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(list["projects"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn novel_adopt_rolls_back_when_chapter_record_cannot_be_saved() {
        let app = test_app();
        let draft = novel_import_draft();
        let (status, saved) = call(
            &app,
            Method::POST,
            "/api/creator/novel/projects",
            Some(json!({ "draft": draft, "note": "回滚测试" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let project_id = saved["id"].as_str().unwrap();
        let (status, first) = call(
            &app,
            Method::POST,
            "/api/creator/novel/adopt",
            Some(json!({ "draft": draft, "project_id": project_id })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{first}");
        let world = first["world"].as_str().unwrap().to_string();
        let before_world = serde_json::to_value(app.store.load_world(&world).unwrap()).unwrap();
        let before_groups = app.store.list_groups().unwrap().len();
        let before_characters = app.store.list_characters().unwrap().len();
        let before_actors = app.store.list_actors().unwrap().len();

        // 把项目记录路径改成目录，模拟章节记录写入失败；采用过程必须完整回滚，
        // 不能留下半更新的世界、场景或角色。
        let project_path = app
            ._root
            .join("novel_projects")
            .join(format!("{project_id}.json"));
        std::fs::remove_file(&project_path).unwrap();
        std::fs::create_dir(&project_path).unwrap();

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/creator/novel/adopt",
            Some(json!({
                "draft": novel_chapter_two_draft(),
                "target_world": world,
                "project_id": project_id
            })),
        )
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
        assert!(
            body["error"].as_str().unwrap_or_default().contains("回滚"),
            "{body}"
        );
        assert_eq!(
            serde_json::to_value(app.store.load_world(&world).unwrap()).unwrap(),
            before_world
        );
        assert_eq!(app.store.list_groups().unwrap().len(), before_groups);
        assert_eq!(
            app.store.list_characters().unwrap().len(),
            before_characters
        );
        assert_eq!(app.store.list_actors().unwrap().len(), before_actors);
    }

    fn novel_world_entries() -> serde_json::Value {
        json!([
            {"comment": "长夜列车", "kind": "era", "keys": ["长夜列车", "末班车"], "content": "长夜列车是一列只在午夜后发车的城际列车，车厢永远停在第十三号站台，乘客上车后不能在中途打开车窗，否则会被站台遗忘。", "constant": true, "priority": 95, "evidence": "末班车从第十三站台发车"},
            {"comment": "车票规则", "kind": "rule", "keys": ["车票", "补票"], "content": "车票背面写着乘客最想忘记的一件事，查票时不能替别人回答票面问题；无票乘客必须说出一个真实目的地，否则列车会多出一节车厢。", "constant": false, "priority": 90, "evidence": "车票背面有字"},
            {"comment": "乘务室", "kind": "place", "keys": ["乘务室", "灯绳"], "content": "乘务室在第三节车厢尽头，灯绳只能由当班列车员拉动；灯灭后车厢里会多出一位乘客，重新点灯也不能让这位乘客消失。", "constant": false, "priority": 65, "evidence": "乘务室的灯不能关"},
            {"comment": "列车段", "kind": "faction", "keys": ["列车段", "老列车长"], "content": "列车段是长夜列车的运营者，老列车长负责处理无票乘客和失踪车厢；他们知道列车的部分规则，但不会向新列车员解释全部真相。", "constant": false, "priority": 65, "evidence": "老列车长在终点站等"},
            {"comment": "无影乘客", "kind": "conflict", "keys": ["无影乘客", "没有影子"], "content": "无影乘客是长夜列车最危险的异常：他们没有影子，能坐在任何空座上，却不能被查票；一旦被列车员确认身份，就会开始追问列车员自己的名字。", "constant": false, "priority": 55, "evidence": "阿萤没有影子"},
            {"comment": "旧事故", "kind": "history", "keys": ["旧事故", "第十三站台"], "content": "十三年前，长夜列车在第十三站台发生过一次脱轨事故，官方记录说无人伤亡；列车段内部却把那天称为“少了一车人”，旧车票至今仍在乘务室抽屉里。", "constant": false, "priority": 35, "evidence": "乘务室抽屉里的旧车票"}
        ])
    }

    fn novel_import_draft() -> serde_json::Value {
        json!({
            "title": "长夜列车",
            "logline": "一个怕黑的列车员，在末班车上捡到一位自称乘客的少女。",
            "genre": ["都市", "怪谈", "轻喜剧"],
            "tone": "轻喜剧",
            "world": {
                "book_name": "长夜列车",
                "entries": novel_world_entries()
            },
            "outline": [
                {"act": "第一幕", "title": "末班车", "summary": "林晚查票时捡到没有影子的阿萤。", "beats": ["查票", "发现没有影子", "藏进乘务室"]},
                {"act": "第二幕", "title": "终点站", "summary": "两人面对列车长，决定谁下车。", "beats": ["谈判", "关灯", "补票"]}
            ],
            "characters": [
                {"name": "林晚", "tagline": "末班车列车员", "description": "怕黑，嘴硬，值最后一班车。", "personality": "吐槽役，越怕越要装镇定。", "scenario": "午夜车厢里查票。", "first_mes": "票呢？别告诉我你又坐过站了。", "mes_example": "{{user}}: 没票。\n{{char}}: 那就下车。……别真下，外面更黑。", "tags": ["主角", "列车员"], "faction": "铁路局"},
                {"name": "阿萤", "tagline": "没有影子的乘客", "description": "自称坐过站，裙角总是湿的。", "personality": "天然，短句，怕光。", "scenario": "躲在末班车最后一排座位下。", "first_mes": "别开灯。……你也没看见我的影子，对吧？", "mes_example": "{{user}}: 你是谁？\n{{char}}: 乘客。买过票的那种。", "tags": ["女主", "怪谈"], "faction": "无"}
            ],
            "scenes": [
                {"name": "末班车查票", "mode": "group", "cast": ["林晚", "阿萤"], "place": "末班车车厢", "time": "午夜", "scene": "午夜，旧站发出的末班车，车厢灯一闪一闪。", "goal": "查清阿萤的票，决定要不要把她藏起来。", "entry": "列车员开始查票", "exit": "阿萤说出目的地", "opening": "灯闪了一下。林晚捏着票夹，看见最后一排座位下露出一截白色裙角。他敲了敲扶手：“票。”裙角往里缩了缩。", "speaker": "林晚", "starter": true},
                {"name": "乘务室", "mode": "single", "cast": ["林晚"], "place": "乘务室", "time": "午夜", "scene": "列车尾部的乘务室，门反锁，灯绳垂在手边。", "goal": "在列车长敲门之前决定关不关灯。", "entry": "查票结束后回到乘务室", "exit": "灯绳被拉动", "opening": "林晚把门反锁，灯绳就在手边。门外传来列车长的声音：“小林子，乘务室的灯，不能关。”", "speaker": "林晚", "starter": false}
            ]
        })
    }

    fn novel_chapter_two_draft() -> serde_json::Value {
        let mut draft = novel_import_draft();
        draft["title"] = json!("长夜列车·第二章");
        draft["logline"] = json!("林晚在无站牌的终点站月台，决定要不要让阿萤下车。");
        draft["world"]["entries"][0]["content"] = json!(
            "长夜列车这一夜没有按时刻表发车，第十三号站台的钟停在零点；上车的人都说自己买过票，但没有一个人记得票价。"
        );
        draft["world"]["entries"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "comment": "终点站月台",
                "kind": "place",
                "keys": ["终点站", "月台"],
                "content": "终点站月台没有站牌，只有一盏一直亮着的灯；列车员如果在这里下车，就会忘记自己值过哪一班车。月台广播每隔一会儿就重复一遍“请全体乘客下车”，但站台上始终只有列车员一个人，检票机却不断打印出新的车票。",
                "constant": false,
                "priority": 60,
                "evidence": "列车停在无站牌的月台"
            }));
        draft["outline"] = json!([
            {"act": "第三幕", "title": "无站牌月台", "summary": "林晚发现终点站没有站牌，阿萤却说自己到家了。", "beats": ["停车", "看见灯", "阿萤要下车"]},
            {"act": "第四幕", "title": "灯下选择", "summary": "林晚在放行和留下阿萤之间做决定。", "beats": ["查最后一张票", "阿萤说出目的地", "列车重新发车"]}
        ]);
        draft["characters"][0]["description"] =
            json!("怕黑，嘴硬，值最后一班车；这一章开始怀疑自己也是乘客。");
        draft["characters"][1]["description"] =
            json!("自称坐过站，裙角总是湿的；在终点站月台突然说自己到家了。");
        draft["scenes"] = json!([
            {"name": "无站牌月台", "mode": "group", "cast": ["林晚", "阿萤"], "place": "终点站月台", "time": "零点", "scene": "列车停在没有站牌的月台，唯一一盏灯亮着。", "goal": "确认阿萤是不是真的到家了。", "entry": "列车在终点站停稳", "exit": "阿萤走下车门", "opening": "车门打开，月台上没有站牌。阿萤提着湿透的裙角站起来：“我到了。”林晚看见灯下的影子只有自己一个。", "speaker": "林晚", "starter": true},
            {"name": "灯下补票", "mode": "single", "cast": ["林晚"], "place": "终点站月台", "time": "零点", "scene": "月台灯下，检票机还亮着。", "goal": "决定给阿萤补一张什么票。", "entry": "阿萤下车后，林晚留在灯下", "exit": "检票机吞掉最后一张票", "opening": "检票机在灯下发出轻响。林晚摸出最后一张空白票，背面慢慢浮出一行字。", "speaker": "林晚", "starter": false}
        ]);
        draft
    }

    #[tokio::test]
    async fn token_gate_covers_api_but_not_health() {
        // 没配令牌时一切照旧，不能因为加了闸门就让本地单机用户先配凭据。
        let open = test_app();
        let (status, _) = call(&open, Method::GET, "/api/characters", None).await;
        assert_eq!(status, StatusCode::OK);

        let gated = test_app_with_token("s3cret");
        let (status, _) = call(&gated, Method::GET, "/api/characters", None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, _) = call_with_headers(
            &gated,
            Method::GET,
            "/api/characters",
            None,
            &[("x-dimworld-token", "wrong")],
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        let (status, _) = call_with_headers(
            &gated,
            Method::GET,
            "/api/characters",
            None,
            &[("x-dimworld-token", "s3cret")],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = call_with_headers(
            &gated,
            Method::GET,
            "/api/characters",
            None,
            &[("authorization", "Bearer s3cret")],
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        // 探活不该要凭据，否则外部健康检查全废。
        let (status, _) = call(&gated, Method::GET, "/api/health", None).await;
        assert_eq!(status, StatusCode::OK);

        // 头像这类 <img src> 只能把令牌放查询串。
        let (status, _) = call(&gated, Method::GET, "/api/characters?token=s3cret", None).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = call(&gated, Method::GET, "/api/characters?token=wrong", None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn maintenance_gate_holds_read_lock_until_stream_body_is_dropped() {
        let app = test_app();
        let state = Arc::clone(&app.state);
        let router = Router::new()
            .route(
                "/api/hold",
                get(|| async {
                    (
                        StatusCode::OK,
                        axum::body::Body::from_stream(futures_util::stream::pending::<
                            Result<Bytes, Infallible>,
                        >()),
                    )
                }),
            )
            .layer(middleware::from_fn_with_state(
                Arc::clone(&state),
                maintenance_gate,
            ));
        let response = router
            .oneshot(
                Request::builder()
                    .uri("/api/hold")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        // 响应体还开着时，恢复写锁必须拿不到。
        assert!(
            tokio::time::timeout(Duration::from_millis(50), state.maintenance.write())
                .await
                .is_err(),
            "未读完的响应体必须继续持有读锁"
        );
        drop(response);
        assert!(
            tokio::time::timeout(Duration::from_millis(200), state.maintenance.write())
                .await
                .is_ok(),
            "响应体释放后写锁必须可获取"
        );
    }

    #[tokio::test]
    async fn media_files_follow_the_same_token_gate() {
        // TTS 音频和生成图也在 /media 下，不能因为不是 /api 就绕过令牌。
        let gated = test_app_with_token("s3cret");
        let media = gated.store.media_dir();
        std::fs::create_dir_all(&media).unwrap();
        std::fs::write(media.join("auth-probe.txt"), "media-body").unwrap();

        let (status, _) = call(&gated, Method::GET, "/media/auth-probe.txt", None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        let (status, body) = call(
            &gated,
            Method::GET,
            "/media/auth-probe.txt?token=s3cret",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["raw"], "media-body");

        let open = test_app();
        let open_media = open.store.media_dir();
        std::fs::create_dir_all(&open_media).unwrap();
        std::fs::write(open_media.join("auth-probe.txt"), "open-body").unwrap();
        let (status, _) = call(&open, Method::GET, "/media/auth-probe.txt", None).await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn cors_stays_shut_unless_an_origin_is_configured() {
        // 默认不发表头：同源页面照常用，别人的网页读不到响应体。
        let closed = test_app();
        let request = Request::builder()
            .method(Method::GET)
            .uri("/api/health")
            .header("origin", "http://evil.example")
            .body(Body::empty())
            .unwrap();
        let response = closed.router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response
                .headers()
                .get("access-control-allow-origin")
                .is_none(),
            "没配白名单时不该出现 allow-origin"
        );

        // 配了白名单才放行那一个来源。
        let allowed = test_app_with_cors("http://localhost:5173");
        let request = Request::builder()
            .method(Method::GET)
            .uri("/api/health")
            .header("origin", "http://localhost:5173")
            .body(Body::empty())
            .unwrap();
        let response = allowed.router.clone().oneshot(request).await.unwrap();
        assert_eq!(
            response
                .headers()
                .get("access-control-allow-origin")
                .unwrap(),
            "http://localhost:5173"
        );
    }

    #[tokio::test]
    async fn creating_with_a_name_that_cleans_into_an_existing_file_is_a_conflict() {
        let app = test_app();

        // 预设：POST 是新建，撞名要 409；PUT 是覆盖，照旧 200。
        let (status, value) = call(
            &app,
            Method::POST,
            "/api/presets",
            Some(json!({ "name": "我的预设~", "preset": {} })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(value["name"], "我的预设");

        let (status, value) = call(
            &app,
            Method::POST,
            "/api/presets",
            Some(json!({ "name": "我的预设!", "preset": {} })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{value}");

        let (status, _) = call(
            &app,
            Method::PUT,
            "/api/presets/%E6%88%91%E7%9A%84%E9%A2%84%E8%AE%BE",
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        // 世界书：POST 一个清洗后同名的名字要 409，PUT 覆盖才能过。
        let book = json!({ "entries": {} });
        let (status, value) = call(
            &app,
            Method::POST,
            "/api/worlds/%E5%8C%97%E5%A2%83~",
            Some(book.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(value["name"], "北境");

        let (status, value) = call(
            &app,
            Method::POST,
            "/api/worlds/%E5%8C%97%E5%A2%83%21",
            Some(book.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{value}");

        let (status, _) = call(
            &app,
            Method::PUT,
            "/api/worlds/%E5%8C%97%E5%A2%83",
            Some(book),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        // 会话：已有 ab 时，a.b 会被 safe_id 改写成 ab，必须拦住而不是覆盖。
        app.store
            .save_chat("Lyra", "ab", &ChatFile::default())
            .unwrap();
        let empty_chat = serde_json::to_value(ChatFile::default()).unwrap();
        let (status, value) = call(
            &app,
            Method::POST,
            "/api/chats/Lyra/a.b",
            Some(empty_chat.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{value}");

        // 改写后不撞名的还能建。
        let (status, value) =
            call(&app, Method::POST, "/api/chats/Lyra/c.d", Some(empty_chat)).await;
        assert_eq!(status, StatusCode::OK, "{value}");
    }

    #[tokio::test]
    async fn chat_rename_delete_over_http() {
        let app = test_app();
        app.store
            .save_chat("Lyra", "default", &ChatFile::default())
            .unwrap();

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/chats/Lyra/default/rename",
            Some(json!({ "name": "snow-road" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["chat_id"], "snow-road");
        assert_eq!(app.store.list_chats("Lyra").unwrap(), vec!["snow-road"]);

        let (status, _) = call(
            &app,
            Method::POST,
            "/api/chats/Lyra/snow-road/rename",
            Some(json!({ "name": "default" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, _) = call(&app, Method::DELETE, "/api/chats/Lyra/default", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(app.store.list_chats("Lyra").unwrap().is_empty());

        let (status, _) = call(&app, Method::DELETE, "/api/chats/Lyra/default", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn quick_replies_and_regex_rules_validate_over_http() {
        let app = test_app();
        let replies = json!([
            { "id": "continue", "label": "继续", "message": "请继续。" }
        ]);
        let (status, _) = call(&app, Method::PUT, "/api/quick-replies", Some(replies)).await;
        assert_eq!(status, StatusCode::OK);
        let (status, body) = call(&app, Method::GET, "/api/quick-replies", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body[0]["label"], "继续");

        let bad = json!([
            { "id": "oops", "name": "坏规则", "pattern": "(", "replacement": "", "enabled": true, "target": "both" }
        ]);
        let (status, _) = call(&app, Method::PUT, "/api/regex-rules", Some(bad)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let good = json!([
            { "id": "strip-ooc", "name": "去旁白", "pattern": "（OOC：.*?）", "replacement": "", "enabled": true, "target": "assistant" }
        ]);
        let (status, _) = call(&app, Method::PUT, "/api/regex-rules", Some(good)).await;
        assert_eq!(status, StatusCode::OK);
        let (status, body) = call(&app, Method::GET, "/api/regex-rules", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body[0]["target"], "assistant");
    }

    #[tokio::test]
    async fn quota_reservation_blocks_concurrent_overcommit() {
        let app = test_app_with_limits(ApiLimits::daily_token_limit(100));
        let first = match reserve_token_quota_for(&app.state, 80).await {
            Ok(reservation) => reservation,
            Err(err) => panic!("首笔预扣应成功: {}", err.message),
        };
        let err = match reserve_token_quota_for(&app.state, 30).await {
            Ok(_) => panic!("第二笔不能穿透剩余额度"),
            Err(err) => err,
        };
        assert_eq!(err.status, StatusCode::TOO_MANY_REQUESTS);
        drop(first);

        match reserve_token_quota_for(&app.state, 30).await {
            Ok(reservation) => reservation.settle().await,
            Err(err) => panic!("首笔释放后应可重新预扣: {}", err.message),
        }
    }

    #[tokio::test]
    async fn enforce_token_quota_counts_active_holds_without_blocking_worker() {
        let app = test_app_with_limits(ApiLimits::daily_token_limit(100));
        enforce_token_quota(&app.state).await.expect("空账本应放行");

        let reservation = reserve_token_quota_for(&app.state, 100)
            .await
            .expect("整额预扣应成功");
        let err = enforce_token_quota(&app.state)
            .await
            .expect_err("在途预扣占满额度后应拒绝");
        assert_eq!(err.status, StatusCode::TOO_MANY_REQUESTS);

        reservation.settle().await;
        enforce_token_quota(&app.state)
            .await
            .expect("结算后应恢复放行");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn quota_reservation_concurrent_requests_stay_under_limit() {
        let app = test_app_with_limits(ApiLimits::daily_token_limit(100));
        // 用独立 OS 线程并发打同一个账本：每个线程自带 current_thread runtime，
        // 压真实跨线程竞争；预扣和显式结算内部已切到 spawn_blocking。
        let start = Arc::new(std::sync::Barrier::new(10));
        let after = Arc::new(std::sync::Barrier::new(10));
        let (tx, rx) = std::sync::mpsc::channel();
        let mut handles = Vec::new();
        for _ in 0..10 {
            let state = Arc::clone(&app.state);
            let start = Arc::clone(&start);
            let after = Arc::clone(&after);
            let tx = tx.clone();
            handles.push(std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("test runtime");
                start.wait();
                let reservation = match rt.block_on(reserve_token_quota_for(&state, 30)) {
                    Ok(reservation) => {
                        tx.send(true).expect("report accepted");
                        Some(reservation)
                    }
                    Err(_) => {
                        tx.send(false).expect("report rejected");
                        None
                    }
                };
                // 所有线程都完成预扣判断后再统一释放，成功者不能提前 Drop。
                after.wait();
                drop(reservation);
            }));
        }
        drop(tx);

        let mut accepted = 0usize;
        let mut rejected = 0usize;
        for _ in 0..10 {
            if rx.recv().expect("quota result") {
                accepted += 1;
            } else {
                rejected += 1;
            }
        }
        assert_eq!(accepted, 3, "100 额度、每笔 30，只能成功 3 笔");
        assert_eq!(rejected, 7);

        for handle in handles {
            handle.join().expect("quota thread");
        }
    }

    #[tokio::test]
    async fn quota_reservation_is_shared_across_state_instances() {
        let app = test_app_with_limits(ApiLimits::daily_token_limit(100));
        // 同一数据目录、不同 ApiState，模拟第二个服务进程看到同一账本。
        let mut other = (*app.state).clone();
        other.limits = ApiLimits::daily_token_limit(100);
        let other = Arc::new(other);

        let first = reserve_token_quota_for(&app.state, 80)
            .await
            .expect("首笔预扣应成功");
        let err = match reserve_token_quota_for(&other, 30).await {
            Ok(_) => panic!("第二个实例不能穿透同一配额账本"),
            Err(err) => err,
        };
        assert_eq!(err.status, StatusCode::TOO_MANY_REQUESTS);
        drop(first);
        let again = reserve_token_quota_for(&other, 30)
            .await
            .expect("释放后第二个实例应可预扣");
        again.settle().await;
    }

    #[tokio::test]
    async fn usage_endpoint_reports_today_and_quota_blocks_generation() {
        let app = test_app();
        let (status, body) = call(&app, Method::GET, "/api/usage", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["summary"]["total_tokens"], 0);
        assert!(body["daily_token_limit"].is_null());

        app.store
            .append_usage(&UsageRecord {
                kind: "chat".into(),
                model: "gpt-4o-mini".into(),
                character: "Lyra".into(),
                chat: "default".into(),
                prompt_tokens: 100,
                completion_tokens: 20,
                ..Default::default()
            })
            .unwrap();
        let (_, body) = call(&app, Method::GET, "/api/usage", None).await;
        assert_eq!(body["summary"]["total_tokens"], 120);
        assert_eq!(body["summary"]["by_model"]["gpt-4o-mini"]["requests"], 1);

        let limited = test_app_with_limits(ApiLimits::daily_token_limit(10));
        limited
            .store
            .append_usage(&UsageRecord {
                prompt_tokens: 11,
                ..Default::default()
            })
            .unwrap();
        let (status, body) = call(
            &limited,
            Method::POST,
            "/api/generate",
            Some(json!({
                "character_id": "Lyra",
                "chat_id": "default",
                "user_input": "hi"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
        assert!(body["error"].as_str().unwrap_or("").contains("配额"));
    }

    #[tokio::test]
    async fn request_rate_limit_returns_429_after_budget() {
        let app = test_app_with_limits(ApiLimits::default().with_rate_limit_per_minute(2));
        for _ in 0..2 {
            let (status, body) = call(&app, Method::GET, "/api/usage", None).await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
        let (status, body) = call(&app, Method::GET, "/api/usage", None).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
        assert!(body["error"].as_str().unwrap_or("").contains("频繁"));
    }

    #[tokio::test]
    async fn group_generate_requires_speaker_when_manual() {
        let app = test_app();
        app.store
            .save_group(&Group {
                id: "inn".into(),
                name: "北境旅店".into(),
                members: vec!["Lyra".into(), "Rowan".into()],
                ..Group::default()
            })
            .unwrap();
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night-1/generate",
            Some(json!({ "speaker_id": null, "user_input": "有人吗？" })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body["error"].as_str().unwrap_or("").contains("speaker_id"));
    }

    /// 按调用顺序吐不同文本，用来验证「一轮没推进、下一轮推进一天」。
    struct SeqModel {
        outputs: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<String>>>,
    }

    #[async_trait::async_trait]
    impl ModelPort for SeqModel {
        async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
            let text = self
                .outputs
                .lock()
                .map(|mut queue| queue.pop_front().unwrap_or_default())
                .unwrap_or_default();
            Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
                ChatDelta::Content(text),
            )])))
        }
    }

    #[tokio::test]
    async fn generate_stamps_story_day_and_timeline_reads_it() {
        let outputs = std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::from(
            vec![
                "她擦着杯子，抬头看了一眼门口。".to_string(),
                "第二天清晨，雪停了，路上没有人。".to_string(),
            ],
        )));
        let app = test_app_with_model(
            std::sync::Arc::new(SeqModel { outputs }),
            ApiLimits::default(),
        );
        app.store
            .save_character_json(&dimworld_domain::CharacterCard {
                id: "lyra".into(),
                name: "Lyra".into(),
                ..Default::default()
            })
            .unwrap();

        for input in ["你好", "今天怎么样"] {
            let (status, body) = call(
                &app,
                Method::POST,
                "/api/generate",
                Some(json!({
                    "character_id": "lyra",
                    "chat_id": "default",
                    "user_input": input,
                })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }

        let chat = app.store.load_chat("lyra", "default").unwrap();
        let days: Vec<Option<f64>> = chat
            .messages
            .iter()
            .map(dimworld_core::story_time::story_day)
            .collect();
        // 「第二天」出现在最后一轮回复里，所以前三条都停在第 0 天。
        assert_eq!(days, vec![Some(0.0), Some(0.0), Some(0.0), Some(1.0)]);

        let (status, body) =
            call(&app, Method::GET, "/api/chats/lyra/default/timeline", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["current_day"], 1.0);
        let slices = body["days"].as_array().unwrap();
        assert_eq!(slices.len(), 2);
        assert_eq!(slices[0]["day"], 0.0);
        assert_eq!(slices[0]["count"], 3);
        assert_eq!(slices[1]["day"], 1.0);
        assert_eq!(slices[1]["from"], 3);
    }

    /// 上游直接失败：SSE 里要有 error 帧，已经落盘的用户消息不能回滚。
    struct FailingModel;

    #[async_trait::async_trait]
    impl ModelPort for FailingModel {
        async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
            Err(LlmError::Upstream(500, "上游炸了".into()))
        }
    }

    /// 推理与正文分帧：推理只进 reasoning，正文才进 mes。
    struct ReasoningModel;

    #[async_trait::async_trait]
    impl ModelPort for ReasoningModel {
        async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
            Ok(ChatStream::new(futures_util::stream::iter(vec![
                Ok(ChatDelta::Reasoning("先想想".into())),
                Ok(ChatDelta::Content("那就这样。".into())),
            ])))
        }
    }

    /// 只推理、不吐正文：模拟上游把预算耗在推理上或空流收尾。
    struct ReasoningOnlyModel;

    #[async_trait::async_trait]
    impl ModelPort for ReasoningOnlyModel {
        async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
            Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
                ChatDelta::Reasoning("我先想想怎么回答。".into()),
            )])))
        }
    }

    /// 第一次只推理、第二次正常出正文：验证服务端自动重试且不泄漏
    /// 第一次失败的推理内容。
    struct ReasoningThenContentModel {
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl ModelPort for ReasoningThenContentModel {
        async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
            let call = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if call == 0 {
                Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
                    ChatDelta::Reasoning("第一次只想了很久。".into()),
                )])))
            } else {
                Ok(ChatStream::new(futures_util::stream::iter(vec![
                    Ok(ChatDelta::Reasoning("第二次想清楚了。".into())),
                    Ok(ChatDelta::Content("这次有正文了。".into())),
                ])))
            }
        }
    }

    fn new_lyra_app(model: Arc<dyn ModelPort>) -> TestApp {
        let app = test_app_with_model(model, ApiLimits::default());
        app.store
            .save_character_json(&dimworld_domain::CharacterCard {
                id: "lyra".into(),
                name: "Lyra".into(),
                ..Default::default()
            })
            .unwrap();
        app
    }

    fn seed_chat(app: &TestApp, messages: Vec<dimworld_domain::ChatMessage>) {
        let chat = dimworld_domain::ChatFile {
            messages,
            ..Default::default()
        };
        app.store.save_chat("lyra", "default", &chat).unwrap();
    }

    #[tokio::test]
    async fn expressions_generate_svg_and_persist_for_every_emotion() {
        let app = new_lyra_app(Arc::new(EmptyModel));
        let (status, body) =
            call(&app, Method::GET, "/api/characters/lyra/expressions", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["items"].as_array().unwrap().len(), 10);
        assert!(body["items"][0]["url"].is_null());

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/characters/lyra/expressions/generate",
            Some(json!({ "engine": "svg", "overwrite": true })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let items = body["items"].as_array().unwrap();
        assert_eq!(items.len(), 10);
        for item in items {
            let url = item["url"].as_str().unwrap();
            assert!(url.starts_with("media/expressions/lyra/"), "{url}");
            assert!(url.ends_with(".svg"), "{url}");
            assert_eq!(item["source"], "svg");
        }
        let first_url = items[0]["url"].as_str().unwrap().to_string();
        let (status, bytes) = call_raw(
            &app,
            Method::GET,
            &format!("/{first_url}"),
            Vec::new(),
            "text/plain",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(String::from_utf8_lossy(&bytes).starts_with("<svg"));

        // 换一个 Store 实例重新读，证明不是内存里假装保存。
        let reopened = Store::new(&app._root).unwrap();
        let saved = reopened.load_expressions("lyra").unwrap();
        assert_eq!(
            saved.items.iter().filter(|item| item.url.is_some()).count(),
            10
        );
        assert_eq!(saved.character_id, "lyra");
    }

    #[tokio::test]
    async fn expressions_put_rejects_remote_urls_and_keeps_palette() {
        let app = new_lyra_app(Arc::new(EmptyModel));
        let (status, body) = call(
            &app,
            Method::PUT,
            "/api/characters/lyra/expressions",
            Some(json!({
                "hair_style": "twin",
                "palette": {
                    "hair": "#112233",
                    "eye": "not-a-color",
                    "skin": "#ffeeee",
                    "outfit": "#445566",
                    "accent": "#ff00aa"
                },
                "items": [
                    { "emotion": "smile", "url": "https://evil.example/x.png" },
                    { "emotion": "sad", "url": "media/expressions/lyra/ok.png" }
                ]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["palette"]["hair"], "#112233");
        assert_eq!(body["palette"]["eye"], "#6ec8ff");
        assert_eq!(body["hair_style"], "twin");
        let items = body["items"].as_array().unwrap();
        let smile = items
            .iter()
            .find(|item| item["emotion"] == "smile")
            .unwrap();
        assert!(smile["url"].is_null());
        let sad = items.iter().find(|item| item["emotion"] == "sad").unwrap();
        assert_eq!(sad["url"], "media/expressions/lyra/ok.png");
    }

    #[tokio::test]
    async fn expression_upload_and_delete_round_trip() {
        let app = new_lyra_app(Arc::new(EmptyModel));
        let png = vec![
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x01, 0x02, 0x03,
        ];
        let (status, bytes) = call_raw(
            &app,
            Method::POST,
            "/api/characters/lyra/expressions/smile/upload",
            png.clone(),
            "image/png",
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        let url = body["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["emotion"] == "smile")
            .unwrap()["url"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(url.starts_with("media/expressions/lyra/"));
        assert!(url.ends_with(".png"));

        let (status, raw) = call_raw(&app, Method::GET, &format!("/{url}"), Vec::new(), "").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(raw, png);

        let (status, body) = call(
            &app,
            Method::DELETE,
            "/api/characters/lyra/expressions/smile",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let smile = body["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["emotion"] == "smile")
            .unwrap();
        assert!(smile["url"].is_null());
        let (status, _) = call_raw(&app, Method::GET, &format!("/{url}"), Vec::new(), "").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn expression_image_generation_without_service_is_503() {
        let app = new_lyra_app(Arc::new(EmptyModel));
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/characters/lyra/expressions/generate",
            Some(json!({ "engine": "image", "emotions": ["smile"] })),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
        assert!(body["error"].as_str().unwrap().contains("图像服务"));
    }

    #[tokio::test]
    async fn expression_image_generation_saves_model_bytes() {
        let prompt = Arc::new(std::sync::Mutex::new(String::new()));
        let bytes = vec![
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x11, 0x22, 0x33,
        ];
        let app = test_app_with_image(Arc::new(FakeImage {
            prompt: prompt.clone(),
            bytes: bytes.clone(),
        }));
        app.store
            .save_character_json(&CharacterCard {
                id: "lyra".into(),
                name: "Lyra".into(),
                ..Default::default()
            })
            .unwrap();
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/characters/lyra/expressions/generate",
            Some(json!({ "engine": "image", "emotions": ["smile"], "overwrite": true })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let smile = body["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["emotion"] == "smile")
            .unwrap();
        let url = smile["url"].as_str().unwrap();
        assert!(url.ends_with(".png"));
        assert_eq!(smile["source"], "image");
        let stored = std::fs::read(app._root.join(url)).unwrap();
        assert_eq!(stored, bytes);
        let seen = prompt.lock().unwrap().clone();
        assert!(seen.contains("Lyra"));
        assert!(seen.contains("smile"));
    }

    #[tokio::test]
    async fn chat_state_round_trips_through_header() {
        let app = new_lyra_app(Arc::new(EmptyModel));
        seed_chat(&app, Vec::new());
        let (status, body) = call(
            &app,
            Method::PUT,
            "/api/chats/lyra/default/state",
            Some(json!({
                "scene": {
                    "day": 3.0,
                    "time_of_day": "傍晚",
                    "location": "北境旅店",
                    "present": ["lyra", "user"],
                    "recent_events": ["雪停了"],
                    "notes": "炉火很旺"
                },
                "beliefs": [{
                    "actor_id": "lyra",
                    "target_id": "user",
                    "attitude": "戒备但愿意合作",
                    "trust": 42,
                    "knows": ["用户带着一把旧剑"],
                    "notes": ""
                }]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["scene"]["location"], "北境旅店");
        assert_eq!(body["beliefs"][0]["trust"], 42);
        assert!(body["scene"]["updated_at_ms"].as_u64().unwrap() > 0);

        let (status, body) = call(&app, Method::GET, "/api/chats/lyra/default/state", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["scene"]["time_of_day"], "傍晚");
        assert_eq!(body["beliefs"][0]["actor_id"], "lyra");

        let chat = app.store.load_chat("lyra", "default").unwrap();
        assert!(chat.scene_state().is_some());
        assert_eq!(chat.beliefs_for("lyra").len(), 1);
        assert_eq!(chat.messages.len(), 0);

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/chats/lyra/default/state/image",
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
        assert!(body["error"].as_str().unwrap().contains("图像服务"));

        // 全量写空 = 清掉状态，不留下空对象。
        let (status, body) = call(
            &app,
            Method::PUT,
            "/api/chats/lyra/default/state",
            Some(json!({ "scene": {}, "beliefs": [] })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let chat = app.store.load_chat("lyra", "default").unwrap();
        assert!(chat.scene_state().is_none());
        assert!(chat.actor_beliefs().is_empty());
    }

    #[tokio::test]
    async fn state_extract_previews_model_result_without_saving() {
        let app = new_lyra_app(Arc::new(JsonModel {
            output: json!({
                "scene": {
                    "day": 2,
                    "time_of_day": "傍晚",
                    "location": "旅店",
                    "present": ["lyra", "user"],
                    "recent_events": ["用户推门进入"],
                    "notes": ""
                },
                "beliefs": [{
                    "actor_id": "lyra",
                    "target_id": "user",
                    "attitude": "警觉",
                    "trust": 10,
                    "knows": [],
                    "notes": ""
                }]
            })
            .to_string(),
            seen: Default::default(),
        }));
        seed_chat(
            &app,
            vec![dimworld_domain::ChatMessage::user(
                "user",
                "我推开旅店的门，风雪灌了进来。",
            )],
        );
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/chats/lyra/default/state/extract",
            Some(json!({ "limit": 10 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["scene"]["location"], "旅店");
        assert_eq!(body["scene"]["day"], 2.0);
        assert_eq!(body["beliefs"][0]["attitude"], "警觉");
        assert!(body["scene"]["updated_at_ms"].as_u64().unwrap() > 0);
        // 推断只是预览，用户点保存才写 header。
        let chat = app.store.load_chat("lyra", "default").unwrap();
        assert!(chat.scene_state().is_none());
        assert!(chat.actor_beliefs().is_empty());
    }

    #[tokio::test]
    async fn auto_scene_state_writes_after_generation_when_enabled() {
        let app = new_lyra_app(Arc::new(SequenceModel {
            outputs: vec![
                "风雪停了。".into(),
                json!({
                    "scene": {
                        "day": 3,
                        "time_of_day": "清晨",
                        "location": "北境旅店",
                        "present": ["lyra", "user"],
                        "recent_events": ["风雪停了"],
                        "notes": ""
                    },
                    "beliefs": [{
                        "actor_id": "lyra",
                        "target_id": "user",
                        "attitude": "放松了一点",
                        "trust": 35,
                        "knows": [],
                        "notes": ""
                    }]
                })
                .to_string(),
            ],
            seen: Default::default(),
        }));
        app.store
            .save_actor(&dimworld_domain::ActorProfile {
                id: "lyra".into(),
                memory_policy: dimworld_domain::ActorMemoryPolicy {
                    auto_scene: true,
                    ..Default::default()
                },
                ..Default::default()
            })
            .unwrap();
        let mut chat = app.store.load_chat("lyra", "default").unwrap();
        chat.set_actor_beliefs(&[dimworld_domain::ActorBelief {
            actor_id: "lyra".into(),
            target_id: "other".into(),
            attitude: "旧关系".into(),
            trust: 5,
            ..Default::default()
        }]);
        app.store.save_chat("lyra", "default", &chat).unwrap();

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/generate",
            Some(json!({
                "character_id": "lyra",
                "chat_id": "default",
                "user_input": "风雪终于停了。",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let mut saved = None;
        for _ in 0..100 {
            let chat = app.store.load_chat("lyra", "default").unwrap();
            if chat.scene_state().is_some() {
                saved = Some(chat);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        let chat = saved.expect("自动场景更新没有写回聊天");
        assert_eq!(chat.messages.len(), 2, "状态更新不该改消息数");
        let scene = chat.scene_state().unwrap();
        assert_eq!(scene.location, "北境旅店");
        assert_eq!(scene.day, Some(3.0));
        let beliefs = chat.beliefs_for("lyra");
        let user_belief = beliefs
            .iter()
            .find(|belief| belief.target_id == "user")
            .expect("没有写入 user 的新认知");
        assert_eq!(user_belief.trust, 35);
        assert!(
            beliefs.iter().any(|belief| belief.target_id == "other"),
            "自动更新不该清掉未提到的旧认知"
        );
    }

    #[tokio::test]
    async fn auto_update_state_supports_group_chats() {
        let app = new_lyra_app(Arc::new(JsonModel {
            output: json!({
                "scene": {
                    "day": 4,
                    "time_of_day": "夜里",
                    "location": "旅店二楼",
                    "present": ["lyra"],
                    "recent_events": ["走廊尽头传来脚步声"],
                    "notes": ""
                },
                "beliefs": []
            })
            .to_string(),
            seen: Default::default(),
        }));
        app.store
            .save_group(&dimworld_domain::Group {
                id: "inn".into(),
                name: "旅店".into(),
                members: vec!["lyra".into()],
                ..Default::default()
            })
            .unwrap();
        app.store
            .save_group_chat(
                "inn",
                "night",
                &dimworld_domain::ChatFile {
                    messages: vec![dimworld_domain::ChatMessage::user("user", "楼上有人吗？")],
                    ..Default::default()
                },
            )
            .unwrap();

        scene::auto_update_state(&app.state, scene::ChatTarget::Group("inn".into()), "night")
            .await
            .unwrap();

        let chat = app.store.load_group_chat("inn", "night").unwrap();
        assert_eq!(chat.scene_state().unwrap().location, "旅店二楼");
        assert_eq!(chat.messages.len(), 1);
    }

    #[tokio::test]
    async fn state_extract_rejects_non_json_without_saving() {
        let app = new_lyra_app(Arc::new(JsonModel {
            output: "这不是 JSON".into(),
            seen: Default::default(),
        }));
        seed_chat(
            &app,
            vec![dimworld_domain::ChatMessage::user("user", "我走进旅店。")],
        );
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/chats/lyra/default/state/extract",
            Some(json!({ "limit": 10 })),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        let chat = app.store.load_chat("lyra", "default").unwrap();
        assert!(chat.scene_state().is_none());
        assert!(chat.actor_beliefs().is_empty());
    }

    #[tokio::test]
    async fn generate_normal_streams_reply_and_persists_both_messages() {
        let app = new_lyra_app(Arc::new(JsonModel {
            output: "风从北边来。".into(),
            seen: Default::default(),
        }));
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/generate",
            Some(json!({
                "character_id": "lyra",
                "chat_id": "default",
                "user_input": "  你好  ",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let raw = body["raw"].as_str().unwrap_or_default();
        assert!(raw.contains("\"type\":\"delta\""), "{raw}");
        assert!(raw.contains("风从北边来。"), "{raw}");
        assert!(raw.contains("\"type\":\"done\""), "{raw}");

        let chat = app.store.load_chat("lyra", "default").unwrap();
        assert_eq!(chat.messages.len(), 2);
        assert!(chat.messages[0].is_user);
        assert_eq!(chat.messages[0].active_text(), "你好");
        assert!(!chat.messages[1].is_user);
        assert_eq!(chat.messages[1].active_text(), "风从北边来。");
    }

    #[tokio::test]
    async fn generate_normal_runs_single_director_without_creating_cast() {
        let systems = Arc::new(std::sync::Mutex::new(Vec::new()));
        let users = Arc::new(std::sync::Mutex::new(Vec::new()));
        let app = test_app_with_director(
            Arc::new(PromptRecordingModel {
                outputs: vec![
                    json!({
                        "action": "add_event",
                        "payload": {
                            "event": "门外传来两短一长的敲门声",
                            "observable": "门板被敲了三下，掌柜抬头看向门口"
                        }
                    })
                    .to_string(),
                    "我听见门外有人敲了三下。".into(),
                ],
                systems: systems.clone(),
                users: users.clone(),
            }),
            "full",
        );
        app.store
            .save_character_json(&dimworld_domain::CharacterCard {
                id: "lyra".into(),
                name: "Lyra".into(),
                ..Default::default()
            })
            .unwrap();

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/generate",
            Some(json!({
                "character_id": "lyra",
                "chat_id": "default",
                "user_input": "今晚还做生意吗？",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let systems = systems.lock().unwrap();
        assert_eq!(systems.len(), 2, "单聊导演应先跑一次，再跑角色回复");
        assert!(
            systems[0].contains("禁止使用 add_character"),
            "单聊导演提示词必须禁用加人"
        );
        assert!(
            systems[1].contains("[当前舞台]") && systems[1].contains("门外传来两短一长的敲门声"),
            "舞台注必须进入角色系统提示词"
        );
        drop(systems);

        let users = users.lock().unwrap();
        assert_eq!(users.len(), 2);
        assert!(
            users[0].contains("\"recent\"")
                && users[0].contains("\"who\": \"玩家\"")
                && users[0].contains("今晚还做生意吗？"),
            "导演应先看到这一轮玩家消息，再决定舞台动作"
        );
        assert!(
            users[0].contains("\"scene\": \"未标注\"") && users[0].contains("\"time\": \"未标注\""),
            "单聊没有场景时不能把角色名写进 scene/time"
        );
        drop(users);

        let chat = app.store.load_chat("lyra", "default").unwrap();
        assert_eq!(chat.messages.len(), 2);
        assert_eq!(chat.messages[1].active_text(), "我听见门外有人敲了三下。");
        let director = &chat.header["chat_metadata"]["dimworld_director"];
        assert_eq!(director["events"][0], "门外传来两短一长的敲门声");
        assert_eq!(director["last_actions"][0], "add_event");
        assert_eq!(director["turns_in_scene"], 1);
        assert_eq!(director["scene"], "未标注");
        assert_eq!(director["time"], "未标注");
        assert!(
            app.store.load_group("single:lyra:default").is_err(),
            "单聊导演不能凭空创建群"
        );
    }

    #[tokio::test]
    async fn generate_normal_drops_single_director_add_character() {
        let app = test_app_with_director(
            Arc::new(JsonModel {
                output: json!({
                    "action": "add_character",
                    "payload": {
                        "name": "门外来客",
                        "surface_role": "陌生人"
                    }
                })
                .to_string(),
                seen: Default::default(),
            }),
            "full",
        );
        app.store
            .save_character_json(&dimworld_domain::CharacterCard {
                id: "lyra".into(),
                name: "Lyra".into(),
                ..Default::default()
            })
            .unwrap();

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/generate",
            Some(json!({
                "character_id": "lyra",
                "chat_id": "default",
                "user_input": "有人吗？",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let chat = app.store.load_chat("lyra", "default").unwrap();
        let director = &chat.header["chat_metadata"]["dimworld_director"];
        assert_eq!(director["last_actions"][0], "add_event");
        assert!(
            director["events"][0]
                .as_str()
                .unwrap_or_default()
                .contains("门外来客"),
            "单聊把 add_character 降级成可观察事件，而不是丢掉"
        );
        assert_eq!(
            director["runtime_characters"].as_array().unwrap().len(),
            0,
            "单聊不能保留无法发言的运行时来客"
        );
        assert_eq!(
            app.store.list_characters().unwrap().len(),
            1,
            "单聊导演不能创建角色卡"
        );
    }

    #[tokio::test]
    async fn generate_regenerate_appends_swipe_and_keeps_previous_text() {
        let app = new_lyra_app(Arc::new(JsonModel {
            output: "新回复".into(),
            seen: Default::default(),
        }));
        seed_chat(
            &app,
            vec![
                dimworld_domain::ChatMessage::user("你", "旧提问"),
                dimworld_domain::ChatMessage::assistant("Lyra", "旧回复"),
            ],
        );

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/generate",
            Some(json!({
                "character_id": "lyra",
                "chat_id": "default",
                "mode": "regenerate",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let chat = app.store.load_chat("lyra", "default").unwrap();
        assert_eq!(chat.messages.len(), 2, "重生成不该新增消息");
        let reply = &chat.messages[1];
        assert_eq!(
            reply.swipes,
            vec!["旧回复".to_string(), "新回复".to_string()]
        );
        assert_eq!(reply.swipe_id, 1);
        assert_eq!(reply.active_text(), "新回复");
    }

    #[tokio::test]
    async fn generate_continue_merges_into_last_assistant_message() {
        let app = new_lyra_app(Arc::new(JsonModel {
            output: "后半".into(),
            seen: Default::default(),
        }));
        seed_chat(
            &app,
            vec![
                dimworld_domain::ChatMessage::user("你", "旧提问"),
                dimworld_domain::ChatMessage::assistant("Lyra", "前半"),
            ],
        );

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/generate",
            Some(json!({
                "character_id": "lyra",
                "chat_id": "default",
                "mode": "continue",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let chat = app.store.load_chat("lyra", "default").unwrap();
        assert_eq!(chat.messages.len(), 2);
        assert_eq!(chat.messages[1].active_text(), "前半后半");
    }

    #[tokio::test]
    async fn generate_continue_does_not_duplicate_tail_message() {
        let app = new_lyra_app(Arc::new(JsonModel {
            output: "后半".into(),
            seen: Default::default(),
        }));
        // 先把 story_day 补齐：否则 persist 会走「整份保存」分支，盖住追加路径。
        let mut messages = vec![
            dimworld_domain::ChatMessage::user("你", "旧提问"),
            dimworld_domain::ChatMessage::assistant("Lyra", "前半"),
        ];
        dimworld_core::story_time::stamp_story_days(&mut messages);
        seed_chat(&app, messages);

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/generate",
            Some(json!({
                "character_id": "lyra",
                "chat_id": "default",
                "mode": "continue",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let chat = app.store.load_chat("lyra", "default").unwrap();
        assert_eq!(chat.messages.len(), 2, "继续不该多出一条消息");
        assert_eq!(chat.messages[1].active_text(), "前半后半");
    }

    #[tokio::test]
    async fn generate_regenerate_does_not_duplicate_tail_message() {
        let app = new_lyra_app(Arc::new(JsonModel {
            output: "新回复".into(),
            seen: Default::default(),
        }));
        let mut messages = vec![
            dimworld_domain::ChatMessage::user("你", "旧提问"),
            dimworld_domain::ChatMessage::assistant("Lyra", "旧回复"),
        ];
        dimworld_core::story_time::stamp_story_days(&mut messages);
        seed_chat(&app, messages);

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/generate",
            Some(json!({
                "character_id": "lyra",
                "chat_id": "default",
                "mode": "regenerate",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let chat = app.store.load_chat("lyra", "default").unwrap();
        assert_eq!(chat.messages.len(), 2, "重生成不该多出一条消息");
        assert_eq!(chat.messages[1].active_text(), "新回复");
    }

    #[tokio::test]
    async fn generate_reports_upstream_failure_after_user_message_is_saved() {
        let app = new_lyra_app(Arc::new(FailingModel));
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/generate",
            Some(json!({
                "character_id": "lyra",
                "chat_id": "default",
                "user_input": "在吗",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let raw = body["raw"].as_str().unwrap_or_default();
        assert!(raw.contains("\"type\":\"error\""), "{raw}");
        assert!(raw.contains("上游炸了"), "{raw}");

        // 用户输入在开流前落盘：上游挂掉只丢回复，不丢输入。
        let chat = app.store.load_chat("lyra", "default").unwrap();
        assert_eq!(chat.messages.len(), 1);
        assert!(chat.messages[0].is_user);
        assert_eq!(chat.messages[0].active_text(), "在吗");
    }

    #[tokio::test]
    async fn generate_keeps_reasoning_out_of_message_text() {
        let app = new_lyra_app(Arc::new(ReasoningModel));
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/generate",
            Some(json!({
                "character_id": "lyra",
                "chat_id": "default",
                "user_input": "说说看",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let raw = body["raw"].as_str().unwrap_or_default();
        assert!(raw.contains("\"type\":\"reasoning\""), "{raw}");
        assert!(raw.contains("\"type\":\"done\""), "{raw}");

        let chat = app.store.load_chat("lyra", "default").unwrap();
        let reply = &chat.messages[1];
        assert_eq!(reply.active_text(), "那就这样。");
        assert_eq!(reply.reasoning(), Some("先想想"));
    }

    #[tokio::test]
    async fn generate_rejects_reasoning_only_reply_without_saving_it() {
        let app = new_lyra_app(Arc::new(ReasoningOnlyModel));
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/generate",
            Some(json!({
                "character_id": "lyra",
                "chat_id": "default",
                "user_input": "说说看",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let raw = body["raw"].as_str().unwrap_or_default();
        assert!(raw.contains("\"type\":\"error\""), "{raw}");
        assert!(raw.contains("没有正文"), "{raw}");
        assert!(!raw.contains("\"type\":\"done\""), "{raw}");

        // 用户输入保留，空回复不落盘。
        let chat = app.store.load_chat("lyra", "default").unwrap();
        assert_eq!(chat.messages.len(), 1);
        assert!(chat.messages[0].is_user);
    }

    #[tokio::test]
    async fn generate_retries_once_when_first_reply_has_only_reasoning() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let app = new_lyra_app(Arc::new(ReasoningThenContentModel {
            calls: calls.clone(),
        }));
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/generate",
            Some(json!({
                "character_id": "lyra",
                "chat_id": "default",
                "user_input": "说说看",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
        let raw = body["raw"].as_str().unwrap_or_default();
        assert!(raw.contains("这次有正文了。"), "{raw}");
        assert!(!raw.contains("第一次只想了很久。"), "{raw}");
        assert!(raw.contains("第二次想清楚了。"), "{raw}");

        let chat = app.store.load_chat("lyra", "default").unwrap();
        assert_eq!(chat.messages.len(), 2);
        assert_eq!(chat.messages[1].active_text(), "这次有正文了。");
    }

    /// 计次模型：生成一次、抽取一次，用调用次数证明后台任务真的跑了。
    struct CountingModel {
        calls: Arc<std::sync::atomic::AtomicUsize>,
        output: String,
    }

    #[async_trait::async_trait]
    impl ModelPort for CountingModel {
        async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
                ChatDelta::Content(self.output.clone()),
            )])))
        }
    }

    /// 断开连接后，流被 drop 时把旗子立起来。
    struct DropFlag(Arc<std::sync::atomic::AtomicBool>);

    impl Drop for DropFlag {
        fn drop(&mut self) {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// 每 20ms 吐一个字，永不结束：客户端一走，任务必须自己收摊。
    struct DripModel {
        dropped: Arc<std::sync::atomic::AtomicBool>,
    }

    #[async_trait::async_trait]
    impl ModelPort for DripModel {
        async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
            let guard = DropFlag(self.dropped.clone());
            let stream = futures_util::stream::unfold((guard, 0usize), |(guard, i)| async move {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                Some((Ok(ChatDelta::Content(format!("{i}"))), (guard, i + 1)))
            });
            Ok(ChatStream::new(stream))
        }
    }

    #[tokio::test]
    async fn generate_records_sticky_world_info_into_chat_header() {
        let app = new_lyra_app(Arc::new(JsonModel {
            output: "灯芯还够三夜。".into(),
            seen: Default::default(),
        }));
        let mut entries = std::collections::BTreeMap::new();
        entries.insert(
            "0".to_string(),
            dimworld_domain::WorldInfoEntry {
                uid: 1,
                key: vec!["灯".into()],
                content: "灯塔的灯油只剩三夜。".into(),
                sticky: 3,
                ..Default::default()
            },
        );
        app.store
            .save_world("lighthouse", &dimworld_domain::WorldInfoBook { entries })
            .unwrap();
        app.store
            .save_actor(&dimworld_domain::ActorProfile {
                id: "lyra".into(),
                world_id: Some("lighthouse".into()),
                ..Default::default()
            })
            .unwrap();

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/generate",
            Some(json!({
                "character_id": "lyra",
                "chat_id": "default",
                "user_input": "灯还亮着吗",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let chat = app.store.load_chat("lyra", "default").unwrap();
        assert!(
            chat.timed_world_info().sticky.contains_key(&1),
            "sticky 没有写进 header: {:?}",
            chat.timed_world_info()
        );
    }

    #[tokio::test]
    async fn generate_runs_auto_extract_in_background_without_touching_the_chat() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let app = new_lyra_app(Arc::new(CountingModel {
            calls: calls.clone(),
            output: "风小了。".into(),
        }));
        app.store
            .save_actor(&dimworld_domain::ActorProfile {
                id: "lyra".into(),
                memory_policy: dimworld_domain::ActorMemoryPolicy {
                    auto_extract: true,
                    ..Default::default()
                },
                ..Default::default()
            })
            .unwrap();

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/generate",
            Some(json!({
                "character_id": "lyra",
                "chat_id": "default",
                "user_input": "外面怎么样",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");

        // 生成一次 + 后台抽取一次；抽取自己失败也只该 warn，不该回写聊天。
        let mut extracted = false;
        for _ in 0..100 {
            if calls.load(std::sync::atomic::Ordering::SeqCst) >= 2 {
                extracted = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert!(extracted, "自动抽取没有调用模型");

        let chat = app.store.load_chat("lyra", "default").unwrap();
        assert_eq!(chat.messages.len(), 2, "后台抽取不该往聊天里写消息");
    }

    #[tokio::test]
    async fn generate_stops_when_client_disconnects() {
        let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let app = new_lyra_app(Arc::new(DripModel {
            dropped: dropped.clone(),
        }));
        let response = app
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/generate")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "character_id": "lyra",
                            "chat_id": "default",
                            "user_input": "一直说下去",
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        // 拿到响应就撒手：body 被 drop，接收端消失，生成任务应当自行结束。
        drop(response);

        let mut stopped = false;
        for _ in 0..150 {
            if dropped.load(std::sync::atomic::Ordering::SeqCst) {
                stopped = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert!(stopped, "客户端断开后上游流没有被 drop");
    }

    #[tokio::test]
    async fn memory_crud_and_scope_isolation_over_http() {
        let app = test_app();
        let global = json!({
            "scope": { "type": "global" },
            "subject": "user",
            "kind": "preference",
            "text": "用户偏好慢热。",
            "importance": 80,
            "confidence": 0.9,
            "visibility": "shared",
            "tags": ["preference"],
            "source": {}
        });
        let (status, body) = call(&app, Method::POST, "/api/memory", Some(global)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let id = body["record"]["id"].as_str().unwrap().to_string();
        assert_eq!(body["record"]["status"], "active");
        assert_eq!(body["record"]["audit"][0]["action"], "create");

        let (status, body) = call(&app, Method::GET, "/api/memory?scope_type=global", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["records"][0]["text"], "用户偏好慢热。");

        let member = json!({
            "scope": { "type": "group_member", "group_id": "night", "character_id": "lyra" },
            "subject": "character:rowan",
            "kind": "relationship",
            "text": "Lyra 欠 Rowan 一次。",
            "importance": 90,
            "confidence": 0.8,
            "visibility": "private",
            "tags": [],
            "source": {}
        });
        let (status, body) = call(&app, Method::POST, "/api/memory", Some(member)).await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let (status, body) = call(
            &app,
            Method::GET,
            "/api/memory?scope_type=group_member&group_id=night&character_id=lyra&subject=character%3Arowan",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["records"].as_array().unwrap().len(), 1);

        let (status, body) = call(
            &app,
            Method::GET,
            "/api/memory?scope_type=group&group_id=night",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["records"].as_array().unwrap().len(), 0);

        let (status, body) = call(
            &app,
            Method::PUT,
            &format!("/api/memory/{id}"),
            Some(json!({
                "scope": { "type": "global" },
                "subject": "user",
                "kind": "preference",
                "text": "用户偏好慢热，也喜欢雪。",
                "importance": 80,
                "confidence": 0.9,
                "visibility": "shared",
                "tags": [],
                "source": {}
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["record"]["text"], "用户偏好慢热，也喜欢雪。");
        assert_eq!(body["record"]["status"], "active");
        assert!(
            body["record"]["audit"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["action"] == "update")
        );

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/memory/archive",
            Some(json!({
                "scope": { "type": "global" },
                "id": id,
                "archived": true,
                "reason": "测试软归档"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["record"]["status"], "archived");
        assert_eq!(
            body["record"]["audit"].as_array().unwrap().last().unwrap()["action"],
            "archive"
        );
        let (status, body) = call(
            &app,
            Method::GET,
            "/api/memory?scope_type=global&status=archived",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["records"].as_array().unwrap().len(), 1);
        let (status, body) = call(
            &app,
            Method::GET,
            "/api/memory?scope_type=global&status=active",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["records"].as_array().unwrap().len(), 0);
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/memory/archive",
            Some(json!({
                "scope": { "type": "global" },
                "id": id,
                "archived": false
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["record"]["status"], "active");

        let (status, body) = call(
            &app,
            Method::DELETE,
            "/api/memory",
            Some(json!({ "scope": { "type": "global" }, "id": id })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (status, body) = call(&app, Method::GET, "/api/memory?scope_type=global", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["records"].as_array().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn asr_uploads_webm_transcribes_and_removes_temp_file() {
        let seen = Arc::new(std::sync::Mutex::new((String::new(), Vec::new())));
        let app = test_app_with_transcription(Arc::new(FakeTranscription { seen: seen.clone() }));
        let payload = b"fake-webm-opus-bytes".to_vec();
        let (status, bytes) = call_raw(
            &app,
            Method::POST,
            "/api/asr?language=Chinese",
            payload.clone(),
            "audio/webm;codecs=opus",
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["text"], "这是一段语音测试。");
        assert_eq!(body["language"], "Chinese");
        assert_eq!(body["bytes"].as_u64().unwrap(), payload.len() as u64);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.0, "webm", "content-type 应映射成 webm 临时文件");
        assert_eq!(seen.1, payload);
        let asr_dir = app.store.media_dir().join("asr");
        assert_eq!(
            std::fs::read_dir(asr_dir).unwrap().count(),
            0,
            "转写完成后必须删掉临时录音"
        );
    }

    #[tokio::test]
    async fn asr_returns_503_without_transcription_service() {
        let app = test_app();
        let (status, bytes) = call_raw(
            &app,
            Method::POST,
            "/api/asr?language=Chinese",
            b"fake".to_vec(),
            "audio/webm",
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert!(body["error"].as_str().unwrap().contains("语音转写"));
    }

    #[tokio::test]
    async fn memory_recall_filters_private_and_faction_then_purges() {
        let app = test_app();
        let create = |text: &str, visibility: &str, visible_to: Value| {
            json!({
                "scope": { "type": "global" },
                "kind": "fact",
                "text": text,
                "importance": 60,
                "confidence": 0.9,
                "visibility": visibility,
                "visible_to": visible_to,
                "tags": [],
                "source": {}
            })
        };
        let (status, shared) = call(
            &app,
            Method::POST,
            "/api/memory",
            Some(create("公开：北塔有灯。", "shared", json!([]))),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{shared}");
        let (status, private) = call(
            &app,
            Method::POST,
            "/api/memory",
            Some(create(
                "私密：钥匙在第三级台阶。",
                "private",
                json!(["lyra"]),
            )),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{private}");
        let private_id = private["record"]["id"].as_str().unwrap().to_string();
        let (status, faction) = call(
            &app,
            Method::POST,
            "/api/memory",
            Some(create(
                "阵营：守夜人知道暗号。",
                "faction",
                json!(["night-watch"]),
            )),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{faction}");

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/memory/recall",
            Some(json!({
                "scope": { "type": "global" },
                "query": "钥匙",
                "actor_id": "lyra",
                "faction": "night-watch",
                "limit": 10
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let texts: Vec<&str> = body["hits"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|hit| hit["record"]["text"].as_str())
            .collect();
        assert!(texts.iter().any(|text| text.contains("公开")));
        assert!(texts.iter().any(|text| text.contains("私密")));
        assert!(texts.iter().any(|text| text.contains("阵营")));

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/memory/recall",
            Some(json!({
                "scope": { "type": "global" },
                "query": "钥匙",
                "actor_id": "rowan",
                "faction": "thieves",
                "limit": 10
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let texts: Vec<&str> = body["hits"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|hit| hit["record"]["text"].as_str())
            .collect();
        assert!(texts.iter().any(|text| text.contains("公开")));
        assert!(!texts.iter().any(|text| text.contains("私密")));
        assert!(!texts.iter().any(|text| text.contains("阵营")));

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/memory",
            Some(json!({
                "scope": { "type": "global" },
                "kind": "fact",
                "text": "公开：钥匙记录已被新记录覆盖。",
                "importance": 50,
                "confidence": 0.8,
                "visibility": "shared",
                "supersedes": [private_id.clone()],
                "tags": [],
                "source": {}
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/memory/purge",
            Some(json!({
                "scope": { "type": "global" },
                "id": private_id,
                "reason": "测试隐私删除"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (status, body) = call(&app, Method::GET, "/api/memory?scope_type=global", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(
            body["records"]
                .as_array()
                .unwrap()
                .iter()
                .all(|record| record["id"].as_str() != Some(private_id.as_str()))
        );
        assert!(
            body["records"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|record| record["text"]
                    .as_str()
                    .is_some_and(|text| text.contains("覆盖")))
                .all(|record| record["supersedes"].as_array().unwrap().is_empty())
        );
    }

    #[tokio::test]
    async fn memory_overview_all_lists_every_container() {
        let app = test_app();
        app.store
            .save_character_json(&CharacterCard {
                id: "lyra".into(),
                name: "Lyra".into(),
                ..Default::default()
            })
            .unwrap();
        app.store
            .save_group(&Group {
                id: "night".into(),
                name: "夜谈".into(),
                members: vec!["lyra".into()],
                ..Default::default()
            })
            .unwrap();
        app.store
            .save_world("rain", &WorldInfoBook::default())
            .unwrap();
        app.store
            .save_chat("lyra", "default", &ChatFile::default())
            .unwrap();

        for (scope, text) in [
            (json!({ "type": "global" }), "全局事实"),
            (
                json!({ "type": "character", "character_id": "lyra" }),
                "角色事实",
            ),
            (json!({ "type": "group", "group_id": "night" }), "群事实"),
            (
                json!({ "type": "group_member", "group_id": "night", "character_id": "lyra" }),
                "成员事实",
            ),
            (json!({ "type": "world", "world_id": "rain" }), "世界事实"),
        ] {
            let (status, body) = call(
                &app,
                Method::POST,
                "/api/memory",
                Some(json!({
                    "scope": scope,
                    "kind": "fact",
                    "text": text,
                    "importance": 50,
                    "confidence": 0.9,
                })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }

        let (status, body) = call(&app, Method::GET, "/api/memory/overview", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["scopes"][0]["label"], "全局");

        let (status, body) = call(&app, Method::GET, "/api/memory/overview?all=true", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let scopes = body["scopes"].as_array().unwrap();
        let count_of = |label: &str| {
            scopes
                .iter()
                .find(|scope| scope["label"] == label)
                .and_then(|scope| scope["count"].as_u64())
        };
        assert_eq!(count_of("全局"), Some(1));
        assert_eq!(count_of("角色 · Lyra"), Some(1));
        assert_eq!(count_of("会话 · Lyra / default"), Some(0));
        assert_eq!(count_of("群 · 夜谈"), Some(1));
        assert_eq!(count_of("成员 · Lyra @ 夜谈"), Some(1));
        assert_eq!(count_of("世界 · rain"), Some(1));
    }

    #[tokio::test]
    async fn group_greetings_selector_and_chat_settings_roundtrip() {
        let app = test_app();
        app.store
            .save_character_json(&CharacterCard {
                id: "lyra".into(),
                name: "Lyra".into(),
                group_only_greetings: vec!["Lyra 的群开场".into(), "Lyra 的第二条群开场".into()],
                ..Default::default()
            })
            .unwrap();
        app.store
            .save_character_json(&CharacterCard {
                id: "rowan".into(),
                name: "Rowan".into(),
                group_only_greetings: vec!["Rowan 的群开场".into()],
                ..Default::default()
            })
            .unwrap();
        app.store
            .save_group(&Group {
                id: "inn".into(),
                name: "北境旅店".into(),
                members: vec!["lyra".into(), "rowan".into()],
                ..Default::default()
            })
            .unwrap();

        let (status, body) = call(&app, Method::GET, "/api/groups/inn/greetings", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["items"].as_array().unwrap().len(), 3);

        let (status, _) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats",
            Some(json!({
                "chat_id": "chosen",
                "greeting": "Rowan 的群开场",
                "speaker_id": "rowan",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let chat = app.store.load_group_chat("inn", "chosen").unwrap();
        assert_eq!(chat.messages.len(), 1);
        assert_eq!(chat.messages[0].name, "Rowan");
        assert_eq!(chat.messages[0].mes, "Rowan 的群开场");
        assert_eq!(chat.messages[0].extra["speaker_id"], "rowan");

        let (status, body) = call(
            &app,
            Method::GET,
            "/api/groups/inn/chats/chosen/settings",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body["auto_summarize_after"].is_null());

        let (status, body) = call(
            &app,
            Method::PUT,
            "/api/groups/inn/chats/chosen/settings",
            Some(json!({ "auto_summarize_after": 6, "auto_vector_index": false })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["auto_summarize_after"], 6);
        let chat = app.store.load_group_chat("inn", "chosen").unwrap();
        let settings = chat.settings();
        assert_eq!(settings.auto_summarize_after, Some(6));
        assert_eq!(settings.auto_vector_index, Some(false));
    }

    #[tokio::test]
    async fn extract_group_facts_dedupes_and_keeps_private_out() {
        let seen = Arc::new(std::sync::Mutex::new(String::new()));
        let model = Arc::new(JsonModel {
            output: r#"[{"kind":"fact","text":"Lyra 欠 Rowan 一枚银币。","subject":"character:lyra","importance":82,"confidence":0.9}]"#.into(),
            seen: seen.clone(),
        });
        let app = test_app_with_model(model, ApiLimits::default());
        for (id, name) in [("lyra", "Lyra"), ("rowan", "Rowan")] {
            app.store
                .save_character_json(&CharacterCard {
                    id: id.into(),
                    name: name.into(),
                    ..Default::default()
                })
                .unwrap();
        }
        let group = Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            members: vec!["lyra".into(), "rowan".into()],
            ..Default::default()
        };
        app.store.save_group(&group).unwrap();
        let mut secret = ChatMessage::user("User", "我只告诉 Lyra：钥匙在钟楼。");
        secret.set_visibility(true, &["lyra".to_string()]);
        let chat = ChatFile {
            header: json!({ "user_name": "User", "character_name": "北境旅店" }),
            messages: vec![
                ChatMessage::user("User", "今晚住店，Lyra 欠 Rowan 一枚银币。"),
                secret,
            ],
            ..Default::default()
        };
        app.store.save_group_chat("inn", "night", &chat).unwrap();

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night/memory/extract",
            Some(json!({ "limit": 40 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["count"], 1);
        assert!(!seen.lock().unwrap().contains("钥匙在钟楼"));
        let shared = app
            .store
            .load_memory(&MemoryScope::Group {
                group_id: "inn".into(),
            })
            .unwrap();
        assert_eq!(shared.len(), 1);

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night/memory/extract",
            Some(json!({ "limit": 40 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["count"], 1);
        let shared = app
            .store
            .load_memory(&MemoryScope::Group {
                group_id: "inn".into(),
            })
            .unwrap();
        assert_eq!(shared.len(), 1);

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night/memory/extract",
            Some(json!({ "limit": 40, "member_id": "lyra" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["count"], 1);
        assert!(seen.lock().unwrap().contains("钥匙在钟楼"));
        let private = app
            .store
            .load_memory(&MemoryScope::GroupMember {
                group_id: "inn".into(),
                character_id: "lyra".into(),
            })
            .unwrap();
        assert_eq!(private.len(), 1);
    }

    #[tokio::test]
    async fn actors_sidecar_roundtrip_over_http() {
        let app = test_app();
        let card = CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            ..Default::default()
        };
        app.store.save_character_json(&card).unwrap();

        let (status, body) = call(&app, Method::GET, "/api/actors", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body.as_array().unwrap().len(), 1);
        assert_eq!(body[0]["display_name"], "Lyra");

        let profile = json!({
            "id": "lyra",
            "kind": "npc",
            "display_name": "Lyra",
            "world_id": "frost",
            "faction": "inn",
            "auto_speak": false,
            "memory_policy": {
                "allow_global": true,
                "allow_character": true,
                "allow_group_shared": true,
                "allow_group_private": true,
                "auto_extract": false
            }
        });
        let (status, saved) = call(&app, Method::PUT, "/api/actors/lyra", Some(profile)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(saved["kind"], "npc");
        assert_eq!(saved["auto_speak"], false);

        let (status, loaded) = call(&app, Method::GET, "/api/actors/lyra", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(loaded["world_id"], "frost");
        assert_eq!(loaded["auto_speak"], false);
        let actor: ActorProfile = serde_json::from_value(loaded).unwrap();
        assert_eq!(actor.kind, ActorKind::Npc);
        assert!(!actor.memory_policy.auto_extract);
        assert!(!actor.memory_policy.auto_scene);
        assert_eq!(actor.memory_policy, ActorMemoryPolicy::default());

        let book = json!({
            "entries": {
                "0": { "uid": 1, "key": ["frost"], "content": "Frost gate.", "position": 0, "depth": 4 }
            }
        });
        let (status, saved) = call(&app, Method::PUT, "/api/worlds/frost", Some(book)).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let (status, body) = call(&app, Method::GET, "/api/characters/lyra/world-info", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(
            body.as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["content"] == "Frost gate.")
        );
    }

    #[tokio::test]
    async fn group_auto_continue_does_not_add_user_message() {
        let app = group_app(Arc::new(JsonModel {
            output: "炉火更旺了。".into(),
            seen: Default::default(),
        }));
        for (id, name) in [("lyra", "Lyra"), ("rowan", "Rowan")] {
            app.store
                .save_character_json(&CharacterCard {
                    id: id.into(),
                    name: name.into(),
                    ..Default::default()
                })
                .unwrap();
        }
        let group = Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            members: vec!["lyra".into(), "rowan".into()],
            speaker_strategy: dimworld_domain::GroupSpeakerStrategy::RoundRobin,
            ..Default::default()
        };
        app.store.save_group(&group).unwrap();
        let chat = ChatFile {
            messages: vec![ChatMessage::assistant("Lyra", "炉火很旺。")],
            ..Default::default()
        };
        app.store.save_group_chat("inn", "night", &chat).unwrap();

        let (status, _) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night/generate",
            Some(json!({ "user_input": "", "continue_group": true })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        let chat = app.store.load_group_chat("inn", "night").unwrap();
        assert_eq!(chat.messages.len(), 2);
        assert!(!chat.messages[1].is_user);
        assert_eq!(chat.messages[1].speaker_id(), Some("rowan"));
    }

    fn group_app(model: Arc<dyn ModelPort>) -> TestApp {
        group_app_with_limits(model, ApiLimits::default())
    }

    fn group_app_with_limits(model: Arc<dyn ModelPort>, limits: ApiLimits) -> TestApp {
        let app = test_app_with_model(model, limits);
        for (id, name) in [("lyra", "Lyra"), ("rowan", "Rowan")] {
            app.store
                .save_character_json(&CharacterCard {
                    id: id.into(),
                    name: name.into(),
                    ..Default::default()
                })
                .unwrap();
        }
        app.store
            .save_group(&Group {
                id: "inn".into(),
                name: "北境旅店".into(),
                members: vec!["lyra".into(), "rowan".into()],
                speaker_strategy: dimworld_domain::GroupSpeakerStrategy::RoundRobin,
                ..Default::default()
            })
            .unwrap();
        app.store
            .save_group_chat("inn", "night", &ChatFile::default())
            .unwrap();
        app
    }

    #[tokio::test]
    async fn generate_group_persists_user_turn_and_speaker_reply() {
        let app = group_app(Arc::new(JsonModel {
            output: "炉火很旺。".into(),
            seen: Default::default(),
        }));
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night/generate",
            Some(json!({ "speaker_id": "lyra", "user_input": "今晚怎么样" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let raw = body["raw"].as_str().unwrap_or_default();
        assert!(raw.contains("\"type\":\"delta\""), "{raw}");
        assert!(raw.contains("\"type\":\"done\""), "{raw}");

        let chat = app.store.load_group_chat("inn", "night").unwrap();
        assert_eq!(chat.messages.len(), 2);
        assert!(chat.messages[0].is_user);
        assert_eq!(chat.messages[0].active_text(), "今晚怎么样");
        assert_eq!(chat.messages[1].speaker_id(), Some("lyra"));
        assert_eq!(chat.messages[1].active_text(), "炉火很旺。");

        let usage = app.store.usage_summary(current_day_index()).unwrap();
        assert_eq!(usage.requests, 1);
        assert!(usage.prompt_tokens > 0);
        assert!(usage.completion_tokens > 0);
    }

    #[tokio::test]
    async fn generate_group_rejects_second_concurrent_turn() {
        let app = group_app(Arc::new(JsonModel {
            output: "炉火很旺。".into(),
            seen: Default::default(),
        }));
        let lease = app
            .store
            .try_lock_generation("group", "inn", "night")
            .unwrap()
            .expect("first lease");
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night/generate",
            Some(json!({ "speaker_id": "lyra", "user_input": "今晚怎么样" })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert!(
            body["error"]
                .as_str()
                .unwrap_or_default()
                .contains("正在生成"),
            "{body}"
        );
        drop(lease);
    }

    #[tokio::test]
    async fn generate_group_scene_rejects_second_concurrent_turn() {
        let app = group_app(Arc::new(JsonModel {
            output: "炉火很旺。".into(),
            seen: Default::default(),
        }));
        let lease = app
            .store
            .try_lock_generation("group", "inn", "night")
            .unwrap()
            .expect("first lease");
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night/scene",
            Some(json!({ "user_input": "今晚怎么样" })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert!(
            body["error"]
                .as_str()
                .unwrap_or_default()
                .contains("正在生成"),
            "{body}"
        );
        drop(lease);
    }

    #[tokio::test]
    async fn generate_group_scene_fans_out_and_persists_speaker_messages() {
        let app = group_app(Arc::new(JsonModel {
            output: "炉火很旺。".into(),
            seen: Default::default(),
        }));
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night/scene",
            Some(json!({ "user_input": "今晚怎么样" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let raw = body["raw"].as_str().unwrap_or_default();
        assert!(raw.contains("\"type\":\"scene_start\""), "{raw}");
        assert!(raw.contains("\"type\":\"actor_done\""), "{raw}");
        assert!(raw.contains("\"type\":\"scene_done\""), "{raw}");

        let chat = app.store.load_group_chat("inn", "night").unwrap();
        assert_eq!(chat.messages.len(), 3);
        assert!(chat.messages[0].is_user);
        assert_eq!(chat.messages[0].active_text(), "今晚怎么样");
        let speakers: Vec<_> = chat.messages[1..]
            .iter()
            .filter_map(|message| message.speaker_id())
            .collect();
        assert_eq!(speakers, vec!["lyra", "rowan"]);
        let usage = app.store.usage_summary(current_day_index()).unwrap();
        assert_eq!(usage.requests, 2);
        assert!(usage.prompt_tokens > 0);
        assert!(usage.completion_tokens > 0);
    }

    #[tokio::test]
    async fn generate_group_scene_rejects_when_token_quota_is_too_small() {
        let app = group_app_with_limits(
            Arc::new(JsonModel {
                output: "炉火很旺。".into(),
                seen: Default::default(),
            }),
            ApiLimits::daily_token_limit(1),
        );
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night/scene",
            Some(json!({ "user_input": "今晚怎么样" })),
        )
        .await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
        assert_eq!(
            app.store
                .usage_summary(current_day_index())
                .unwrap()
                .requests,
            0
        );
    }

    #[test]
    fn memory_transcript_skips_messages_from_absent_members() {
        let mut chat = ChatFile::default();
        let mut absent = ChatMessage::assistant("Rowan", "ROWAN_ONLY");
        absent.extra = json!({"present": ["rowan"]});
        let mut both = ChatMessage::assistant("Rowan", "BOTH_PRESENT");
        both.extra = json!({"present": ["lyra", "rowan"]});
        chat.messages = vec![absent, both];
        let transcript = memory_transcript(&chat, "User", Some("lyra"), 40);
        assert!(
            transcript.text().contains("BOTH_PRESENT"),
            "{}",
            transcript.text()
        );
        assert!(
            !transcript.text().contains("ROWAN_ONLY"),
            "{}",
            transcript.text()
        );
    }

    #[tokio::test]
    async fn generate_group_scene_lets_later_actors_hear_earlier_lines() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let app = group_app(Arc::new(SceneAuditModel {
            outputs: vec![
                r#"{"speak":true,"text":"我先说。"}"#.into(),
                r#"{"speak":false}"#.into(),
            ],
            seen: seen.clone(),
        }));
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night/scene",
            Some(json!({ "user_input": "今晚怎么样" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let raw = body["raw"].as_str().unwrap_or_default();
        assert!(raw.contains("\"type\":\"actor_pass\""), "{raw}");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert!(seen[0].contains("今晚怎么样"), "{}", seen[0]);
        assert!(seen[1].contains("[本轮已说]"), "{}", seen[1]);
        assert!(seen[1].contains("Lyra：我先说。"), "{}", seen[1]);
    }

    #[tokio::test]
    async fn generate_group_scene_writes_actor_private_memory_when_enabled() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let app = group_app(Arc::new(SequenceModel {
            outputs: vec![
                r#"{"speak":true,"text":"我记住了。"}"#.into(),
                r#"[{"kind":"fact","text":"玩家把铜钥匙埋在井台第三块石板下面。","importance":90,"confidence":0.95}]"#.into(),
            ],
            seen: seen.clone(),
        }));
        let mut actor = ActorProfile {
            id: "lyra".into(),
            ..Default::default()
        };
        actor.memory_policy.auto_extract = true;
        app.store.save_actor(&actor).unwrap();

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night/scene",
            Some(json!({
                "user_input": "记住：我把铜钥匙埋在井台第三块石板下面。",
                "speaker_ids": ["lyra"],
                "max_messages": 1
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let memories = app
            .store
            .load_memory(&dimworld_domain::MemoryScope::GroupMember {
                group_id: "inn".into(),
                character_id: "lyra".into(),
            })
            .unwrap();
        assert!(
            memories.iter().any(|memory| memory.text.contains("铜钥匙")),
            "{memories:?}"
        );
    }

    #[tokio::test]
    async fn generate_group_scene_skips_memory_writeback_for_private_turns() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let app = group_app(Arc::new(SequenceModel {
            outputs: vec![r#"{"speak":true,"text":"我不会说出去。"}"#.into()],
            seen: seen.clone(),
        }));
        let mut actor = ActorProfile {
            id: "lyra".into(),
            ..Default::default()
        };
        actor.memory_policy.auto_extract = true;
        app.store.save_actor(&actor).unwrap();

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night/scene",
            Some(json!({
                "user_input": "别告诉别人，钥匙在井台下面。",
                "private_to": "lyra",
                "max_messages": 1
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let memories = app
            .store
            .load_memory(&dimworld_domain::MemoryScope::GroupMember {
                group_id: "inn".into(),
                character_id: "lyra".into(),
            })
            .unwrap();
        assert!(memories.is_empty(), "{memories:?}");
    }

    #[tokio::test]
    async fn generate_group_scene_explicit_speakers_ignore_message_cap() {
        let app = group_app(Arc::new(JsonModel {
            output: "炉火很旺。".into(),
            seen: Default::default(),
        }));
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night/scene",
            Some(json!({
                "user_input": "你们都说说。",
                "speaker_ids": ["lyra", "rowan"],
                "max_messages": 1
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let chat = app.store.load_group_chat("inn", "night").unwrap();
        let speakers: Vec<_> = chat.messages[1..]
            .iter()
            .filter_map(|message| message.speaker_id())
            .collect();
        assert_eq!(speakers, vec!["lyra", "rowan"]);
    }

    #[tokio::test]
    async fn generate_group_records_timed_world_info() {
        let app = group_app(Arc::new(JsonModel {
            output: "灯芯还够三夜。".into(),
            seen: Default::default(),
        }));
        let mut entries = std::collections::BTreeMap::new();
        entries.insert(
            "0".to_string(),
            dimworld_domain::WorldInfoEntry {
                uid: 2,
                key: vec!["灯".into()],
                content: "灯油只剩三夜。".into(),
                sticky: 3,
                ..Default::default()
            },
        );
        app.store
            .save_world("lighthouse", &dimworld_domain::WorldInfoBook { entries })
            .unwrap();
        let mut group = app.store.load_group("inn").unwrap();
        group.world_id = Some("lighthouse".into());
        app.store.save_group(&group).unwrap();

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night/generate",
            Some(json!({ "speaker_id": "lyra", "user_input": "灯还亮着吗" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let chat = app.store.load_group_chat("inn", "night").unwrap();
        assert!(
            chat.timed_world_info().sticky.contains_key(&2),
            "群聊没有把 sticky 写进 header: {:?}",
            chat.timed_world_info()
        );
    }

    #[tokio::test]
    async fn generate_group_reports_failure_after_saving_user_turn() {
        let app = group_app(Arc::new(FailingModel));
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night/generate",
            Some(json!({ "speaker_id": "lyra", "user_input": "在吗" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let raw = body["raw"].as_str().unwrap_or_default();
        assert!(raw.contains("\"type\":\"error\""), "{raw}");
        assert!(raw.contains("上游炸了"), "{raw}");

        let chat = app.store.load_group_chat("inn", "night").unwrap();
        assert_eq!(chat.messages.len(), 1, "失败时不该留下空的角色回复");
        assert!(chat.messages[0].is_user);
        assert_eq!(chat.messages[0].active_text(), "在吗");
    }

    #[tokio::test]
    async fn group_private_message_is_only_visible_to_target() {
        let app = group_app(Arc::new(JsonModel {
            output: "钥匙在钟楼，我记住了。".into(),
            seen: Default::default(),
        }));
        for (id, name) in [("lyra", "Lyra"), ("rowan", "Rowan")] {
            let card = CharacterCard {
                id: id.into(),
                name: name.into(),
                description: format!("{name} 是北境旅店的常客。"),
                ..Default::default()
            };
            app.store.save_character_json(&card).unwrap();
        }
        let group = Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            members: vec!["lyra".into(), "rowan".into()],
            ..Default::default()
        };
        app.store.save_group(&group).unwrap();
        app.store
            .save_group_chat("inn", "night-1", &ChatFile::default())
            .unwrap();

        let (status, _) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night-1/generate",
            Some(json!({
                "speaker_id": null,
                "user_input": "我只告诉你一个人：钥匙在钟楼。",
                "private_to": "lyra"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;

        let chat = app.store.load_group_chat("inn", "night-1").unwrap();
        assert_eq!(chat.messages.len(), 2);
        let user = &chat.messages[0];
        assert!(user.is_user);
        assert!(user.is_visible_to("lyra"));
        assert!(!user.is_visible_to("rowan"));
        let assistant = &chat.messages[1];
        assert_eq!(assistant.speaker_id(), Some("lyra"));
        assert!(assistant.is_visible_to("lyra"));
        assert!(!assistant.is_visible_to("rowan"));

        let (status, _) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night-1/generate",
            Some(json!({ "user_input": "", "continue_group": true })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        let chat = app.store.load_group_chat("inn", "night-1").unwrap();
        assert_eq!(chat.messages.len(), 3);
        let continued = &chat.messages[2];
        assert!(!continued.is_user);
        assert_eq!(continued.speaker_id(), Some("lyra"));
        assert!(continued.is_visible_to("lyra"));
        assert!(!continued.is_visible_to("rowan"));
    }

    #[tokio::test]
    async fn imports_native_preset_and_exports_it() {
        let app = test_app();
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/presets/import",
            Some(json!({
                    "name": "导入 预设",
                    "data": {
                        "temperature": 0.42,
                        "system_prompt": "IMPORTED MAIN",
                        "post_history_instructions": "IMPORTED JAIL",
                        "chat_start": "***",
                        "prompts": [
                            { "identifier": "main", "name": "Main", "content": "IMPORTED MAIN" },
                            { "identifier": "jailbreak", "name": "Jailbreak", "content": "IMPORTED JAIL" }
                        ],
                        "prompt_order_groups": [
                            { "character_id": 100001, "order": [
                                { "identifier": "main", "enabled": true },
                                { "identifier": "jailbreak", "enabled": true }
                            ] }
                        ]
                    }
                }
            )),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["name"], "导入_预设");
        assert_eq!(body["preset"]["chat_start"], "***");
        assert_eq!(body["preset"]["system_prompt"], "IMPORTED MAIN");
        assert_eq!(body["preset"]["post_history_instructions"], "IMPORTED JAIL");

        let (status, exported) = call(
            &app,
            Method::GET,
            "/api/presets/%E5%AF%BC%E5%85%A5_%E9%A2%84%E8%AE%BE/export",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(exported["chat_start"], "***");
        assert_eq!(exported["system_prompt"], "IMPORTED MAIN");
        assert_eq!(exported["prompts"].as_array().unwrap().len(), 2);
        assert!(
            !exported["prompt_order_groups"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn rejects_legacy_preset_shape() {
        let app = test_app();
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/presets/import",
            Some(json!({
                "name": "旧预设",
                "data": { "max_tokens": "300", "story_string_position": 1 }
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }

    #[tokio::test]
    async fn group_export_uses_native_fields() {
        let app = test_app();
        app.store
            .save_group(&dimworld_domain::Group {
                id: "inn".into(),
                name: "北境旅店".into(),
                members: vec!["Lyra".into(), "Rowan".into()],
                avatar: Some("/img/inn.png".into()),
                speaker_strategy: dimworld_domain::GroupSpeakerStrategy::Smart,
                generation_mode: dimworld_domain::GroupGenerationMode::AppendDisabled,
                generation_mode_join_prefix: "{{char}}：".into(),
                generation_mode_join_suffix: "（END）".into(),
                fav: true,
                hide_muted_sprites: true,
                auto_mode_delay_ms: 5000,
                ..Default::default()
            })
            .unwrap();
        let (status, exported) = call(&app, Method::GET, "/api/groups/inn/export", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(exported["speaker_strategy"], "smart");
        assert_eq!(exported["generation_mode"], "append_disabled");
        assert_eq!(exported["auto_mode_delay_ms"], 5000);
        assert_eq!(exported["avatar"], "/img/inn.png");
        assert_eq!(exported["generation_mode_join_prefix"], "{{char}}：");
        assert_eq!(exported["hide_muted_sprites"], true);
    }

    #[tokio::test]
    async fn saving_settings_keeps_macro_written_chat_variables() {
        let app = test_app();
        let mut chat = ChatFile::default();
        chat.set_variables(&std::collections::BTreeMap::from([(
            "mood".to_string(),
            serde_json::json!("calm"),
        )]));
        app.store.save_chat("Lyra", "default", &chat).unwrap();

        let (status, saved) = call(
            &app,
            Method::PUT,
            "/api/chats/Lyra/default/settings",
            Some(serde_json::json!({ "temperature": 0.55 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(saved["temperature"], 0.55);
        assert_eq!(saved["variables"]["mood"], "calm");

        let (status, loaded) =
            call(&app, Method::GET, "/api/chats/Lyra/default/settings", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(loaded["variables"]["mood"], "calm");
    }

    #[tokio::test]
    async fn system_narration_is_persisted_for_single_and_group() {
        let app = test_app();
        app.store
            .save_chat("Lyra", "default", &ChatFile::default())
            .unwrap();
        app.store
            .save_group(&dimworld_domain::Group::new("inn", "旅店"))
            .unwrap();
        app.store
            .save_group_chat("inn", "night-1", &ChatFile::default())
            .unwrap();

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/chats/Lyra/default/messages/system",
            Some(json!({ "text": "风雪压低了屋顶。" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let last = body["messages"].as_array().unwrap().last().unwrap();
        assert_eq!(last["is_system"], true);
        assert_eq!(last["mes"], "风雪压低了屋顶。");
        let stored = app.store.load_chat("Lyra", "default").unwrap();
        assert!(stored.messages.last().unwrap().is_system);

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night-1/messages/system",
            Some(json!({ "text": "壁炉里的火忽然暗了一下。", "name": "旁白" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let last = body["messages"].as_array().unwrap().last().unwrap();
        assert_eq!(last["is_system"], true);
        assert_eq!(last["name"], "旁白");
        let stored = app.store.load_group_chat("inn", "night-1").unwrap();
        assert!(stored.messages.last().unwrap().is_system);
    }

    #[test]
    fn memory_near_duplicate_requires_high_overlap() {
        assert!(memory_texts_near_duplicate(
            "阿尔答应过lyra春天前还清酒钱",
            "阿尔答应过lyra在春天前还清酒钱"
        ));
        assert!(memory_texts_near_duplicate(
            "钟楼的钥匙丢了一把",
            "钟楼的钥匙丢了一把"
        ));
        assert!(!memory_texts_near_duplicate(
            "阿尔明天去北门",
            "阿尔明天不去北门"
        ));
        assert!(!memory_texts_near_duplicate("阿尔怕火", "阿尔不怕火"));
    }

    #[tokio::test]
    async fn group_chat_rename_delete_over_http() {
        let app = test_app();
        app.store
            .save_group_chat("inn", "night-1", &ChatFile::default())
            .unwrap();
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/groups/inn/chats/night-1/rename",
            Some(json!({ "name": "first-night" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["chat_id"], "first-night");
        let (status, _) = call(
            &app,
            Method::DELETE,
            "/api/groups/inn/chats/first-night",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn versioned_html_only_stamps_real_assets() {
        let dir = std::env::temp_dir().join(format!("dimworld-ver-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("assets/app.js"), "x").unwrap();

        let html = r#"<link href="assets/app.css"><script src="assets/app.js"></script><a href="https://cdn/x.js">"#;
        let out = versioned_html(&dir, html).await;
        assert!(out.contains("assets/app.js?v="), "{out}");
        // 文件不存在时不加版本，不能因为一个资源缺失就让页面打不开。
        assert!(out.contains("assets/app.css\""), "{out}");
        // 外部链接不碰。
        assert!(out.contains("https://cdn/x.js"), "{out}");
        let version = out
            .split("app.js?v=")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap();
        assert!(!version.is_empty() && version.chars().all(|c| c.is_ascii_digit()));

        // 已经带查询串的原样保留，不叠第二层。
        let marked = r#"<script src="assets/app.js?v=1"></script>"#;
        assert_eq!(versioned_html(&dir, marked).await, marked);

        std::fs::remove_dir_all(&dir).ok();
    }

    struct RuntimeMcpTool;

    #[async_trait::async_trait]
    impl dimworld_agent::Tool for RuntimeMcpTool {
        fn spec(&self) -> dimworld_agent::ToolSpec {
            dimworld_agent::ToolSpec::new(
                "mcp.runtime-test",
                "运行期注入的测试工具",
                json!({"type": "object", "properties": {}}),
                dimworld_agent::ToolPermission::Read,
            )
        }

        async fn call(
            &self,
            _arguments: serde_json::Value,
            _context: &dimworld_agent::ToolContext,
        ) -> Result<serde_json::Value, dimworld_agent::ToolError> {
            Ok(json!({"ok": true}))
        }
    }

    #[tokio::test]
    async fn mcp_runtime_tools_replace_and_list_as_host() {
        let app = test_app();
        let (status, before) = call(&app, Method::GET, "/api/agent/tools", None).await;
        assert_eq!(status, StatusCode::OK, "{before}");
        let builtin_count = before["count"].as_u64().expect("tool count");

        {
            let mut tools = app.state.mcp_tools.write().unwrap();
            *tools = vec![Arc::new(RuntimeMcpTool)];
        }
        let (status, body) = call(&app, Method::GET, "/api/agent/tools", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["count"].as_u64(), Some(builtin_count + 1));
        let runtime_tool = body["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == "mcp.runtime-test")
            .expect("runtime tool listed");
        assert_eq!(runtime_tool["source"], "host");

        let (status, body) = call(&app, Method::GET, "/api/agent/mcp", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["configured"], false);
        assert_eq!(body["tools"], 1);
        assert_eq!(body["host_tools"], 0);

        let (status, body) = call(&app, Method::POST, "/api/agent/mcp/reload", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(body["error"].as_str().unwrap().contains("--mcp-config"));
    }

    #[tokio::test]
    async fn agent_team_rejects_empty_goal_and_empty_roles() {
        let app = test_app();
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/agent/team",
            Some(json!({"goal": ""})),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(body["error"].as_str().unwrap().contains("goal"));
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/agent/team",
            Some(json!({
                "goal": "测试会诊",
                "roles": [{"name": "", "system": "职责"}]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(body["error"].as_str().unwrap().contains("name"));
    }

    #[tokio::test]
    async fn mcp_reload_failure_keeps_old_tools() {
        let config =
            std::env::temp_dir().join(format!("dimworld-mcp-bad-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(
            &config,
            r#"{"servers":[{"name":"bad","command":"dimworld-mcp-server-that-does-not-exist"}]}"#,
        )
        .unwrap();
        let app = test_app_with_mcp_config(config.clone());
        {
            let mut tools = app.state.mcp_tools.write().unwrap();
            *tools = vec![Arc::new(RuntimeMcpTool)];
        }

        let (status, body) = call(&app, Method::POST, "/api/agent/mcp/reload", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["ok"], false);
        assert_eq!(body["applied"], false);
        assert_eq!(body["tools"], 1);
        assert!(!body["failures"].as_array().unwrap().is_empty());

        let (status, body) = call(&app, Method::GET, "/api/agent/mcp", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["tools"], 1);
        assert_eq!(body["configured"], true);
        std::fs::remove_file(config).ok();
    }

    #[tokio::test]
    async fn mcp_server_admin_add_and_delete_disabled_server() {
        let config =
            std::env::temp_dir().join(format!("dimworld-mcp-admin-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(&config, r#"{"servers":[]}"#).unwrap();
        let app = test_app_with_mcp_config(config.clone());

        let body = json!({
            "name": "off",
            "enabled": false,
            "command": "dimworld-mcp-server-that-does-not-exist"
        });
        let (status, body) = call(&app, Method::POST, "/api/agent/mcp/servers", Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["ok"], true);
        assert_eq!(body["server"], "off");
        let saved = std::fs::read_to_string(&config).unwrap();
        assert!(saved.contains("\"off\""), "{saved}");

        let (status, body) = call(&app, Method::GET, "/api/agent/mcp", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["configured"], true);
        assert_eq!(body["tools"], 0);
        assert_eq!(body["servers"][0]["name"], "off");
        assert_eq!(body["servers"][0]["enabled"], false);

        let (status, body) = call(&app, Method::DELETE, "/api/agent/mcp/servers/off", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["ok"], true);
        let saved = std::fs::read_to_string(&config).unwrap();
        assert!(!saved.contains("\"off\""), "{saved}");

        let (status, body) = call(&app, Method::DELETE, "/api/agent/mcp/servers/off", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
        std::fs::remove_file(config).ok();
    }

    #[tokio::test]
    async fn mcp_server_admin_bad_server_does_not_change_config() {
        let config = std::env::temp_dir().join(format!(
            "dimworld-mcp-admin-bad-{}.json",
            uuid::Uuid::new_v4()
        ));
        let before = r#"{"servers":[]}"#;
        std::fs::write(&config, before).unwrap();
        let app = test_app_with_mcp_config(config.clone());

        let body = json!({
            "name": "bad",
            "command": "dimworld-mcp-server-that-does-not-exist"
        });
        let (status, body) = call(&app, Method::POST, "/api/agent/mcp/servers", Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(body["error"].as_str().unwrap().contains("连接失败"));
        assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
        std::fs::remove_file(config).ok();
    }

    #[tokio::test]
    async fn mcp_server_admin_can_get_edit_rename_and_patch() {
        let config =
            std::env::temp_dir().join(format!("dimworld-mcp-edit-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(&config, r#"{"servers":[]}"#).unwrap();
        let app = test_app_with_mcp_config(config.clone());
        let created = json!({
            "name": "off",
            "enabled": false,
            "command": "dimworld-mcp-server-that-does-not-exist",
            "permission": "read"
        });
        let (status, body) =
            call(&app, Method::POST, "/api/agent/mcp/servers", Some(created)).await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let (status, body) = call(&app, Method::GET, "/api/agent/mcp/servers/off", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            body["server"]["command"],
            "dimworld-mcp-server-that-does-not-exist"
        );

        let renamed = json!({
            "name": "off2",
            "enabled": false,
            "command": "dimworld-mcp-server-that-does-not-exist",
            "permission": "read"
        });
        let (status, body) = call(
            &app,
            Method::PUT,
            "/api/agent/mcp/servers/off",
            Some(renamed),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["server"], "off2");
        let (status, _) = call(&app, Method::GET, "/api/agent/mcp/servers/off", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (status, body) = call(
            &app,
            Method::PATCH,
            "/api/agent/mcp/servers/off2",
            Some(json!({"permission": "write"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (_, body) = call(&app, Method::GET, "/api/agent/mcp/servers/off2", None).await;
        assert_eq!(body["server"]["permission"], "write");

        let (status, body) = call(&app, Method::GET, "/api/agent/mcp/export", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["servers"][0]["name"], "off2");
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/agent/mcp/import",
            Some(json!({"ok": true})),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        std::fs::remove_file(config).ok();
    }

    #[tokio::test]
    async fn mcp_server_admin_import_backup_and_config_path_switch() {
        let config =
            std::env::temp_dir().join(format!("dimworld-mcp-import-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(&config, r#"{"servers":[]}"#).unwrap();
        let app = test_app_with_mcp_config(config.clone());
        let imported = json!({
            "servers": [{
                "name": "off",
                "enabled": false,
                "command": "dimworld-mcp-server-that-does-not-exist"
            }]
        });
        let (status, body) =
            call(&app, Method::POST, "/api/agent/mcp/import", Some(imported)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["connected"], json!([]));

        // 先改成空配置，再从“改成空配置”前自动留下的备份恢复。
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/agent/mcp/import",
            Some(json!({"servers": []})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (status, body) = call(&app, Method::GET, "/api/agent/mcp/backups", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let backups = body["backups"].as_array().unwrap();
        assert!(!backups.is_empty(), "{body}");
        let backup = backups[0]["name"].as_str().unwrap().to_string();
        let (status, body) = call(
            &app,
            Method::POST,
            &format!("/api/agent/mcp/backups/{backup}/restore"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let saved = std::fs::read_to_string(&config).unwrap();
        assert!(saved.contains("\"off\""), "{saved}");

        let backups_dir = config
            .parent()
            .unwrap()
            .join("mcp-backups")
            .join(config.file_stem().unwrap());
        let next =
            std::env::temp_dir().join(format!("dimworld-mcp-next-{}.json", uuid::Uuid::new_v4()));
        let (status, body) = call(
            &app,
            Method::PUT,
            "/api/agent/mcp/config",
            Some(json!({"path": next, "create": true})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["configured"], true);
        let (status, body) = call(&app, Method::GET, "/api/agent/mcp", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["path"], next.to_string_lossy().to_string());
        assert_eq!(body["servers"], json!([]));

        std::fs::remove_file(config).ok();
        std::fs::remove_file(next).ok();
        let _ = std::fs::remove_dir_all(backups_dir);
    }

    #[tokio::test]
    async fn mcp_server_admin_unnamed_delete_and_probe() {
        let config = std::env::temp_dir().join(format!(
            "dimworld-mcp-unnamed-{}.json",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&config, r#"{"servers":[{"enabled":false,"command":"x"}]}"#).unwrap();
        let app = test_app_with_mcp_config(config.clone());

        let (status, body) = call(
            &app,
            Method::POST,
            "/api/agent/mcp/test",
            Some(json!({"name": "bad", "command": "dimworld-mcp-server-that-does-not-exist"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["ok"], false);
        assert!(!body["failures"].as_array().unwrap().is_empty());

        let (status, body) = call(
            &app,
            Method::DELETE,
            "/api/agent/mcp/servers/server-1",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&config).unwrap(),)
                .unwrap()["servers"],
            json!([])
        );
        std::fs::remove_file(config).ok();
    }

    #[tokio::test]
    async fn mcp_oauth_start_uses_pkce_s256() {
        let config =
            std::env::temp_dir().join(format!("dimworld-mcp-oauth-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(
            &config,
            r#"{"servers":[{"name":"remote","enabled":false,"url":"https://example.com/mcp","oauth":{"authorization_url":"https://example.com/authorize","token_url":"https://example.com/token","client_id":"client","redirect_uri":"http://127.0.0.1:8014/oauth/mcp/callback"}}]}"#,
        )
        .unwrap();
        let app = test_app_with_mcp_config(config.clone());
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/agent/mcp/servers/remote/oauth/start",
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["pkce"], "S256");
        let url = body["authorization_url"].as_str().unwrap();
        assert!(url.contains("code_challenge_method=S256"), "{url}");
        assert!(url.contains("code_challenge="), "{url}");
        assert!(!url.contains("oauth-secret"), "{url}");
        std::fs::remove_file(config).ok();
    }

    #[tokio::test]
    async fn character_avatar_upload_get_and_delete() {
        let app = test_app();
        let card = dimworld_domain::CharacterCard {
            name: "头像测试".into(),
            ..Default::default()
        };
        let saved = app.store.save_character_json(&card).unwrap();
        let uri = format!("/api/characters/{}/avatar", saved.id);

        let (status, _) = call_with_headers(
            &app,
            Method::PUT,
            &uri,
            None,
            &[("content-type", "image/png")],
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, _) =
            call_raw(&app, Method::PUT, &uri, b"not a png".to_vec(), "image/png").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let png = b"\x89PNG\r\n\x1a\n\x00\x00".to_vec();
        let (status, _) = call_raw(&app, Method::PUT, &uri, png.clone(), "image/png").await;
        assert_eq!(status, StatusCode::OK);

        let (status, bytes) = call_raw(&app, Method::GET, &uri, Vec::new(), "image/png").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(bytes, png);

        let (status, body) = call(&app, Method::GET, "/api/characters", None).await;
        assert_eq!(status, StatusCode::OK);
        let summary = body
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == saved.id)
            .unwrap();
        assert_eq!(summary["has_avatar"], true);
        assert_eq!(summary["has_custom_avatar"], true);

        let (status, _) = call_with_headers(&app, Method::DELETE, &uri, None, &[]).await;
        assert_eq!(status, StatusCode::OK);
        let (status, body) = call(&app, Method::GET, "/api/characters", None).await;
        assert_eq!(status, StatusCode::OK);
        let summary = body
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == saved.id)
            .unwrap();
        assert_eq!(summary["has_custom_avatar"], false);
    }

    #[tokio::test]
    async fn mcp_server_admin_requires_startup_config() {
        let app = test_app();
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/agent/mcp/servers",
            Some(json!({"name": "x", "command": "x"})),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(body["error"].as_str().unwrap().contains("--mcp-config"));

        let (status, body) = call(&app, Method::DELETE, "/api/agent/mcp/servers/x", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
}
