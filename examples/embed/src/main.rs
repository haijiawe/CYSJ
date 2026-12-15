//! 演示“别的项目怎么把 dimworld 拿走用”：
//! - 宿主自己的路由 `/host/ping` 不动；
//! - Dimworld 的完整 HTTP/SSE 能力挂在 `/Dimworld` 下；
//! - 底层 Engine 也可以不经 HTTP 直接调用（见 dimworld-core 的 API）。
//!
//! 先从仓库根目录跑 `cargo run -p embed-example`，然后访问：
//!   http://127.0.0.1:18001/host/ping
//!   http://127.0.0.1:18001/Dimworld/

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use axum::{Router, routing::get};
use dimworld_api::{ApiState, MediaServices, router};
use dimworld_core::{Engine, EngineConfig};
use dimworld_ext::ExtensionHost;
use dimworld_llm::OpenAiCompatible;
use dimworld_store::Store;
use tower_http::services::ServeFile;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let store = Store::new("./data").context("初始化数据目录失败")?;
    let api_base = std::env::var("OPENAI_BASE_URL")
        .unwrap_or_else(|_| "https://api.openai.com/v1".to_string());
    let model = Arc::new(OpenAiCompatible::new(
        api_base.clone(),
        std::env::var("OPENAI_API_KEY").unwrap_or_default(),
    ));
    let config = EngineConfig {
        api_base,
        ..Default::default()
    };
    let vectors = store.vectors_dir();
    let engine = Engine::new(store, model, config);
    let state = Arc::new(ApiState {
        engine: Arc::new(engine),
        web_dir: PathBuf::from("./web"),
        agent_workspace: PathBuf::from("./data/agent-workspace"),
        provider_id: "openai".into(),
        services: MediaServices::disabled(vectors),
        extensions: Arc::new(ExtensionHost::new("./data")),
        limits: dimworld_api::ApiLimits::default(),
        auth_token: None,
        browser_allow_local: false,
        maintenance: Arc::new(tokio::sync::RwLock::new(())),
        cors_origins: Vec::new(),
        agent_tools: Vec::new(),
        mcp_tools: Arc::new(std::sync::RwLock::new(Vec::new())),
        mcp_config_path: Arc::new(std::sync::RwLock::new(None)),
        mcp_status: Arc::new(std::sync::Mutex::new(
            dimworld_api::McpRuntimeStatus::default(),
        )),
        mcp_oauth_pending: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        agent_cancellations: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        agent_steers: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        agent_approvals: Arc::new(dimworld_api::AgentApprovalHub::new()),
        agent_hooks: Arc::new(std::sync::RwLock::new(dimworld_api::AgentHooks::none())),
        watch: Arc::new(dimworld_api::WatchService::new("./data")),
        director_enabled: false,
        director_mode: String::new(),
        providers: None,
    });

    let app = router(state.clone());
    dimworld_api::spawn_watch_worker(state);
    let host = Router::new()
        .route("/host/ping", get(|| async { "pong" }))
        // axum 的 nest 把 `/Dimworld` 映射到内层 `/`，但 `/Dimworld/` 不会自动落到内层首页；
        // 挂在前缀下时，前端首页需要宿主显式提供（API 路由本身不受影响）。
        .route_service("/Dimworld/", ServeFile::new("./web/index.html"))
        .nest("/Dimworld", app);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:18001").await?;
    println!("host:   http://127.0.0.1:18001/host/ping");
    println!("Dimworld: http://127.0.0.1:18001/Dimworld/");
    axum::serve(listener, host).await?;
    Ok(())
}
