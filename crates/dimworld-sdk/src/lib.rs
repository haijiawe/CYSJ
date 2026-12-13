//! 拿走即用的门面。
//!
//! `dimworld-sdk` 把 `Store + Engine + 四协议 + 媒体 + 扩展 + axum HTTP/SSE`
//! 装成一个 crate、一个 builder。宿主要么直接 `serve` 成独立服务，要么
//! `router()` nest 进自己的 axum；只想要纯库时可以从这里继续往下拿
//! `engine`、`compiler`、`domain` 等模块。
//!
//! ```no_run
//! use std::error::Error;
//! use dimworld_sdk::{tokio, DimworldBuilder};
//!
//! #[tokio::main]
//! async fn main() -> Result<(), Box<dyn Error>> {
//!     DimworldBuilder::new("./data")
//!         .provider("openai", "https://api.openai.com/v1", std::env::var("OPENAI_API_KEY")?)
//!         .model_name("gpt-4o-mini")
//!         .web_dir("./web")
//!         .daily_token_limit(1_000_000)
//!         .build()?
//!         .serve("127.0.0.1:8000")
//!         .await?;
//!     Ok(())
//! }
//! ```
//!
//! 依赖只写这一条：
//!
//! ```toml
//! [dependencies]
//! dimworld-sdk = { path = "../dimworld/crates/dimworld-sdk" }
//! ```
//!
//! 不想把整个仓库放进宿主时，在仓库根运行
//! `.\tools\export-shared.ps1 -Crate dimworld-sdk -OutDir <宿主>\vendor\Dimworld`，
//! 再把路径改成 `vendor/Dimworld/crates/dimworld-sdk`。所有内部 crate 都是
//! 自包含 Cargo.toml，导出目录也自带独立 workspace。
//!
//! 数据目录仍是普通文件，不要求数据库；`web/` 可以整份复制到宿主，
//! 前端资源用相对路径，nest 在 `/Dimworld` 下也能找到 `/Dimworld/assets/*`。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use dimworld_api::{ApiLimits, ApiState, MediaServices};
use dimworld_core::{Engine, EngineConfig};
use dimworld_ext::ExtensionHost;
use dimworld_llm::{ModelPort, ProviderKind, create_provider, provider_info};
use dimworld_store::{Store, StoreError};

pub use dimworld_api as api;
pub use dimworld_contract as contract;
pub use dimworld_core as engine;
pub use dimworld_domain as domain;
pub use dimworld_ext as extensions;
pub use dimworld_llm as protocols;
pub use dimworld_prompt as compiler;
pub use dimworld_services as media;
pub use dimworld_store as storage;

/// 实现自定义 [`ModelPort`] 时需要的属性宏；宿主不必再单独声明 `async-trait`。
pub use async_trait::async_trait;
/// 让宿主直接用 SDK 锁定的 axum，不额外引入另一个版本。
pub use axum;
/// 方便一条依赖就能跑 `#[tokio::main]`。
pub use tokio;

#[derive(Debug, thiserror::Error)]
pub enum DimworldError {
    #[error("未配置模型：先调用 provider(...) 或 custom_model(...)")]
    MissingModel,
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("服务启动失败: {0}")]
    Io(#[from] std::io::Error),
}

/// 组装一个可运行实例需要的全部配置。
///
/// 只强制三件事：数据目录、模型、模型名。其余走默认值，按需覆盖。
pub struct DimworldBuilder {
    data_dir: PathBuf,
    provider_id: String,
    model: Option<Arc<dyn ModelPort>>,
    engine_config: EngineConfig,
    web_dir: PathBuf,
    limits: ApiLimits,
    services: Option<MediaServices>,
    auth_token: Option<String>,
}

impl DimworldBuilder {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            provider_id: "openai".into(),
            model: None,
            engine_config: EngineConfig::default(),
            web_dir: PathBuf::from("web"),
            limits: ApiLimits::default(),
            services: None,
            auth_token: None,
        }
    }

    /// 用内置 provider 目录创建模型。`base_url` 留空时取该 provider 的默认地址。
    pub fn provider(
        mut self,
        provider_id: impl Into<String>,
        base_url: impl Into<String>,
        api_key: impl Into<String>,
    ) -> Self {
        let provider_id = provider_id.into();
        let api_key = api_key.into();
        let mut base_url = base_url.into();
        if base_url.trim().is_empty() {
            base_url = provider_info(&provider_id)
                .map(|info| info.default_base_url.to_string())
                .unwrap_or_else(|| {
                    ProviderKind::OpenAiCompatible
                        .default_base_url()
                        .to_string()
                });
        }
        self.engine_config.api_base = base_url.clone();
        self.model = Some(create_provider(&provider_id, &base_url, &api_key));
        self.provider_id = provider_id;
        self
    }

    /// 用自定义 [`ModelPort`] 替换内置协议实现；适合私有网关或测试替身。
    pub fn custom_model(
        mut self,
        provider_id: impl Into<String>,
        model: Arc<dyn ModelPort>,
    ) -> Self {
        self.provider_id = provider_id.into();
        self.model = Some(model);
        self
    }

    pub fn model_name(mut self, model: impl Into<String>) -> Self {
        self.engine_config.model = model.into();
        self
    }

    pub fn max_context(mut self, max_context: usize) -> Self {
        self.engine_config.max_context = max_context;
        self
    }

    /// 整体替换引擎配置。建议在 `provider(...)` 之后调用；`api_base` 为空时沿用已设值。
    pub fn engine_config(mut self, mut config: EngineConfig) -> Self {
        if config.api_base.trim().is_empty() {
            config.api_base = self.engine_config.api_base;
        }
        self.engine_config = config;
        self
    }

    /// 静态前端目录。API-only 接入可以留空目录，只访问 `/api/*`。
    pub fn web_dir(mut self, web_dir: impl Into<PathBuf>) -> Self {
        self.web_dir = web_dir.into();
        self
    }

    /// 按 UTC 自然日累计的成功生成 token 上限；0 或不调用表示不限额。
    pub fn daily_token_limit(mut self, limit: u64) -> Self {
        self.limits = ApiLimits::daily_token_limit(limit);
        self
    }

    /// 注入 TTS/图像/嵌入服务；不注入时对应接口返回 503，聊天主链不受影响。
    pub fn media_services(mut self, services: MediaServices) -> Self {
        self.services = Some(services);
        self
    }

    /// 访问令牌。设了之后 `/api/*` 要求 `Authorization: Bearer <token>`
    /// 或 `X-Dimworld-Token`；不设则不校验。
    pub fn auth_token(mut self, token: impl Into<String>) -> Self {
        let token = token.into();
        self.auth_token = (!token.trim().is_empty()).then_some(token);
        self
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn build(self) -> Result<Dimworld, DimworldError> {
        let model = self.model.ok_or(DimworldError::MissingModel)?;
        let data_dir = self.data_dir;
        let store = Store::new(data_dir.clone())?;
        let vectors = store.vectors_dir();
        let engine = Arc::new(Engine::new(store, model, self.engine_config));
        let services = self
            .services
            .unwrap_or_else(|| MediaServices::disabled(vectors));
        let state = Arc::new(ApiState {
            engine: engine.clone(),
            web_dir: self.web_dir,
            agent_workspace: data_dir.join("agent-workspace"),
            provider_id: self.provider_id,
            services,
            extensions: Arc::new(ExtensionHost::new(&data_dir)),
            limits: self.limits,
            auth_token: self.auth_token,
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
            watch: Arc::new(dimworld_api::WatchService::new(&data_dir)),
            director_enabled: false,
            director_mode: String::new(),
            providers: None,
        });
        Ok(Dimworld { engine, state })
    }
}

/// 已组装好的运行实例。持有 Engine 和 HTTP state；可以只取 Engine，也可以直接起服务。
pub struct Dimworld {
    engine: Arc<Engine>,
    state: Arc<ApiState>,
}

impl Dimworld {
    pub fn engine(&self) -> &Arc<Engine> {
        &self.engine
    }

    pub fn store(&self) -> &Store {
        &self.engine.store
    }

    pub fn api_state(&self) -> &Arc<ApiState> {
        &self.state
    }

    /// 完整 axum Router。可以 `nest` 进宿主，也可以交给 `axum::serve`。
    pub fn router(&self) -> axum::Router {
        dimworld_api::router(self.state.clone())
    }

    /// 独立起服务：完整前端、REST、SSE 都在这一个地址下。
    pub async fn serve<A>(self, addr: A) -> Result<(), DimworldError>
    where
        A: tokio::net::ToSocketAddrs,
    {
        let listener = tokio::net::TcpListener::bind(addr).await?;
        dimworld_api::spawn_watch_worker(self.state.clone());
        axum::serve(listener, self.router()).await?;
        Ok(())
    }
}

/// 常用类型一次导入；需要冷门模块时再从 `engine` / `compiler` / `domain` 取。
pub mod prelude {
    pub use crate::{Dimworld, DimworldBuilder, DimworldError};
    pub use dimworld_core::{Engine, EngineConfig, EngineError, PromptBuild};
    pub use dimworld_llm::{
        ChatRequest, ChatStream, InMessage, LlmError, ModelPort, RetryPolicy, RetryingModel,
    };
    pub use dimworld_store::{Store, StoreError};
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use async_trait::async_trait;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use dimworld_llm::{ChatDelta, ChatRequest, ChatStream, LlmError, ModelPort};
    use futures_util::stream;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use super::*;

    struct EchoModel;

    #[async_trait]
    impl ModelPort for EchoModel {
        async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
            Ok(ChatStream::new(stream::iter(vec![Ok(ChatDelta::Content(
                "echo".to_string(),
            ))])))
        }
    }

    fn test_root(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "dimworld-sdk-{}-{}-{}",
            std::process::id(),
            name,
            uuid::Uuid::new_v4()
        ))
    }

    #[test]
    fn build_requires_a_model() {
        let err = DimworldBuilder::new(test_root("missing-model"))
            .build()
            .err()
            .expect("没有模型必须失败");
        assert!(matches!(err, DimworldError::MissingModel));
    }

    #[test]
    fn custom_model_builds_an_engine_without_touching_the_network() {
        let root = test_root("engine");
        let dimworld = DimworldBuilder::new(&root)
            .custom_model("test", Arc::new(EchoModel))
            .model_name("echo")
            .web_dir(root.join("web"))
            .daily_token_limit(128)
            .build()
            .expect("SDK 应该能组装 Engine");
        assert_eq!(dimworld.engine().config.model, "echo");
        assert_eq!(dimworld.api_state().limits.daily_token_limit, Some(128));
        assert_eq!(dimworld.store().root(), root);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn router_works_when_nested_in_a_host_app() {
        let root = test_root("nested");
        let dimworld = DimworldBuilder::new(&root)
            .custom_model("test", Arc::new(EchoModel))
            .web_dir(root.join("web"))
            .build()
            .expect("SDK 应该能组装 Router");
        let app = axum::Router::new().nest("/Dimworld", dimworld.router());
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/Dimworld/api/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("路由应该可调用");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["ok"], true);
        assert_eq!(json["service"], "dimworld-rust");
        let _ = std::fs::remove_dir_all(root);
    }
}
