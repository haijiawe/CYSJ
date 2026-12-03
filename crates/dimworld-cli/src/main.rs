//! 可执行入口。默认只听 `127.0.0.1`，避免把带密钥的代理暴露到局域网。

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use dimworld_api::{
    ApiLimits, ApiState, McpRuntimeStatus, MediaServices, parse_cors_origins, router,
};
use dimworld_core::{Engine, EngineConfig};
use dimworld_ext::ExtensionHost;
use dimworld_llm::{RetryPolicy, RetryingModel, create_provider};
use dimworld_prompt::TokenizerKind;
use dimworld_services::{
    EmbeddingPort, HashEmbedding, ImagePort, OpenAiEmbedding, OpenAiImage, OpenAiTts, TtsPort,
    VectorStore,
};
use dimworld_store::Store;
use tracing_subscriber::EnvFilter;

#[derive(Debug)]
struct Args {
    data_dir: PathBuf,
    web_dir: PathBuf,
    host: String,
    port: u16,
    provider: String,
    api_base: String,
    api_key: String,
    model: String,
    max_context: usize,
    tokenizer: String,
    recursive_world_info: bool,
    max_recursion_steps: usize,
    world_info_min_activations: usize,
    world_info_min_activations_depth_max: usize,
    world_info_group_scoring: bool,
    user_name: String,
    persona_description: String,
    author_note_depth: usize,
    tts_base: String,
    tts_key: String,
    tts_model: String,
    tts_voice: String,
    image_base: String,
    image_key: String,
    image_model: String,
    embedding_base: String,
    embedding_key: String,
    embedding_model: String,
    local_embedding: bool,
    retry_attempts: u32,
    retry_base_ms: u64,
    daily_token_limit: u64,
    /// 访问令牌。空串表示不校验。
    token: String,
    /// 可选的 MCP server 配置文件；启动时连接并注入工具目录。
    mcp_config: Option<PathBuf>,
    /// 启用暗场导演；不设时读 `dimworld_DIRECTOR`。
    director: bool,
    /// 导演预算模式；不设时读 `dimworld_DIRECTOR_MODE`。
    director_mode: Option<String>,
    /// 允许跨域调用 API 的前端来源，可重复。空表示只认同源页面。
    cors_origin: Vec<String>,
}

impl Default for Args {
    fn default() -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Self {
            data_dir: cwd.join("data"),
            web_dir: cwd.join("web"),
            host: "127.0.0.1".into(),
            port: 8000,
            provider: std::env::var("dimworld_PROVIDER").unwrap_or_else(|_| "openai".into()),
            api_base: std::env::var("OPENAI_BASE_URL")
                .unwrap_or_else(|_| "https://api.openai.com/v1".into()),
            api_key: std::env::var("OPENAI_API_KEY").unwrap_or_default(),
            model: std::env::var("dimworld_MODEL").unwrap_or_else(|_| "gpt-4o-mini".into()),
            max_context: 8192,
            tokenizer: std::env::var("dimworld_TOKENIZER").unwrap_or_else(|_| "auto".into()),
            recursive_world_info: std::env::var("dimworld_WI_RECURSIVE")
                .map(|v| matches!(v.as_str(), "1" | "true" | "yes"))
                .unwrap_or(false),
            max_recursion_steps: std::env::var("dimworld_WI_MAX_RECURSION_STEPS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(3),
            world_info_min_activations: std::env::var("dimworld_WI_MIN_ACTIVATIONS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            world_info_min_activations_depth_max: std::env::var(
                "dimworld_WI_MIN_ACTIVATIONS_DEPTH_MAX",
            )
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
            world_info_group_scoring: std::env::var("dimworld_WI_GROUP_SCORING")
                .map(|v| !matches!(v.as_str(), "0" | "false" | "no"))
                .unwrap_or(true),
            user_name: "User".into(),
            persona_description: String::new(),
            author_note_depth: 4,
            tts_base: std::env::var("dimworld_TTS_BASE_URL").unwrap_or_default(),
            tts_key: std::env::var("dimworld_TTS_API_KEY").unwrap_or_default(),
            tts_model: std::env::var("dimworld_TTS_MODEL")
                .unwrap_or_else(|_| "gpt-4o-mini-tts".into()),
            tts_voice: std::env::var("dimworld_TTS_VOICE").unwrap_or_else(|_| "alloy".into()),
            image_base: std::env::var("dimworld_IMAGE_BASE_URL").unwrap_or_default(),
            image_key: std::env::var("dimworld_IMAGE_API_KEY").unwrap_or_default(),
            image_model: std::env::var("dimworld_IMAGE_MODEL")
                .unwrap_or_else(|_| "gpt-image-1".into()),
            embedding_base: std::env::var("dimworld_EMBEDDING_BASE_URL").unwrap_or_default(),
            embedding_key: std::env::var("dimworld_EMBEDDING_API_KEY").unwrap_or_default(),
            embedding_model: std::env::var("dimworld_EMBEDDING_MODEL")
                .unwrap_or_else(|_| "text-embedding-3-small".into()),
            local_embedding: std::env::var("dimworld_LOCAL_EMBEDDING")
                .map(|v| matches!(v.as_str(), "1" | "true" | "yes"))
                .unwrap_or(false),
            retry_attempts: std::env::var("dimworld_RETRY_ATTEMPTS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(3),
            retry_base_ms: std::env::var("dimworld_RETRY_BASE_MS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(500),
            daily_token_limit: std::env::var("dimworld_DAILY_TOKEN_LIMIT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            token: std::env::var("DIMWORLD_TOKEN")
                .or_else(|_| std::env::var("dimworld_TOKEN"))
                .unwrap_or_default(),
            mcp_config: std::env::var("DIMWORLD_MCP_CONFIG")
                .ok()
                .map(PathBuf::from)
                .filter(|path| !path.as_os_str().is_empty()),
            director: std::env::var("dimworld_DIRECTOR")
                .map(|value| {
                    matches!(
                        value.trim().to_ascii_lowercase().as_str(),
                        "1" | "true" | "on" | "yes"
                    )
                })
                .unwrap_or(false),
            director_mode: std::env::var("dimworld_DIRECTOR_MODE")
                .ok()
                .filter(|value| !value.trim().is_empty()),
            cors_origin: std::env::var("dimworld_CORS_ORIGIN")
                .map(|v| {
                    v.split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}

fn parse_args() -> anyhow::Result<Args> {
    let mut args = Args::default();
    let mut iter = std::env::args().skip(1);
    while let Some(flag) = iter.next() {
        let mut value = || iter.next().with_context(|| format!("参数 {flag} 缺少值"));
        match flag.as_str() {
            "--data-dir" => args.data_dir = PathBuf::from(value()?),
            "--web-dir" => args.web_dir = PathBuf::from(value()?),
            "--host" => args.host = value()?,
            "--port" => args.port = value()?.parse().context("--port 需要数字")?,
            "--provider" => args.provider = value()?,
            "--api-base" => args.api_base = value()?,
            "--api-key" => args.api_key = value()?,
            "--model" => args.model = value()?,
            "--max-context" => {
                args.max_context = value()?.parse().context("--max-context 需要数字")?
            }
            "--tokenizer" => args.tokenizer = value()?,
            "--wi-recursive" => args.recursive_world_info = true,
            "--wi-max-recursion-steps" => {
                args.max_recursion_steps = value()?
                    .parse()
                    .context("--wi-max-recursion-steps 需要数字")?
            }
            "--wi-group-scoring" => args.world_info_group_scoring = true,
            "--no-wi-group-scoring" => args.world_info_group_scoring = false,
            "--wi-min-activations" => {
                args.world_info_min_activations =
                    value()?.parse().context("--wi-min-activations 需要数字")?
            }
            "--wi-min-activations-depth-max" => {
                args.world_info_min_activations_depth_max = value()?
                    .parse()
                    .context("--wi-min-activations-depth-max 需要数字")?
            }
            "--user-name" => args.user_name = value()?,
            "--token" => args.token = value()?,
            "--mcp-config" => args.mcp_config = Some(PathBuf::from(value()?)),
            "--director" => args.director = true,
            "--no-director" => args.director = false,
            "--director-mode" => {
                let mode = value()?.trim().to_ascii_lowercase();
                if !matches!(
                    mode.as_str(),
                    "full" | "quality" | "economy" | "eco" | "cheap" | "off" | "none" | "0"
                ) {
                    anyhow::bail!("--director-mode 只支持 full / economy / off");
                }
                args.director = mode != "off" && mode != "none" && mode != "0";
                args.director_mode = Some(mode);
            }
            "--cors-origin" => args.cors_origin.push(value()?),
            "--persona" => args.persona_description = value()?,
            "--author-note-depth" => {
                args.author_note_depth = value()?.parse().context("--author-note-depth 需要数字")?
            }
            "--tts-base" => args.tts_base = value()?,
            "--tts-key" => args.tts_key = value()?,
            "--tts-model" => args.tts_model = value()?,
            "--tts-voice" => args.tts_voice = value()?,
            "--image-base" => args.image_base = value()?,
            "--image-key" => args.image_key = value()?,
            "--image-model" => args.image_model = value()?,
            "--embedding-base" => args.embedding_base = value()?,
            "--embedding-key" => args.embedding_key = value()?,
            "--embedding-model" => args.embedding_model = value()?,
            "--local-embedding" => args.local_embedding = true,
            "--retry-attempts" => {
                args.retry_attempts = value()?.parse().context("--retry-attempts 需要数字")?
            }
            "--retry-base-ms" => {
                args.retry_base_ms = value()?.parse().context("--retry-base-ms 需要数字")?
            }
            "--daily-token-limit" => {
                args.daily_token_limit = value()?.parse().context("--daily-token-limit 需要数字")?
            }
            "--help" | "-h" => {
                println!(
                    "Dimworld · server\n\n\
                     用法: dimworld-cli [--data-dir PATH] [--web-dir PATH] [--host 127.0.0.1]\n\
                     \x20             [--port 8000] [--provider openai|deepseek|claude|makersuite|custom]\n\
                     \x20             [--api-base URL] [--api-key KEY]\n\
                     \x20             [--model NAME] [--max-context 8192]\n\
                     \x20             [--tokenizer auto|estimate|cl100k|o200k]\n\
                     \x20             [--wi-recursive] [--wi-max-recursion-steps 3]\n\
                     \x20             [--wi-min-activations 0] [--wi-min-activations-depth-max 0]\n\
                     \x20             [--wi-group-scoring|--no-wi-group-scoring]\n\
                     \x20             [--user-name User] [--persona TEXT] [--author-note-depth 4]\n\
                     \x20             [--tts-base URL] [--tts-key KEY] [--tts-model NAME] [--tts-voice alloy]\n\
                     \x20             [--image-base URL] [--image-key KEY] [--image-model NAME]\n\
                     \x20             [--embedding-base URL] [--embedding-key KEY] [--embedding-model NAME]\n\
                     \x20             [--local-embedding] [--retry-attempts 3] [--retry-base-ms 500]\n\
                     \x20             [--daily-token-limit 0] [--token SECRET]\n\
                     \x20             [--mcp-config PATH]\n\
                     \x20             [--director|--no-director] [--director-mode full|economy|off]\n\
                     \x20             [--cors-origin http://localhost:5173 ...]\n\n\
                     环境变量: OPENAI_API_KEY / OPENAI_BASE_URL / dimworld_MODEL /\n\
                     \x20         dimworld_PROVIDER / dimworld_TOKENIZER / dimworld_WI_RECURSIVE /\n\
                     \x20         dimworld_WI_MAX_RECURSION_STEPS / dimworld_WI_GROUP_SCORING /\n\
                     \x20         dimworld_WI_MIN_ACTIVATIONS / dimworld_WI_MIN_ACTIVATIONS_DEPTH_MAX /\n\
                     \x20         dimworld_RETRY_ATTEMPTS / dimworld_RETRY_BASE_MS /\n\
                     \x20         dimworld_DAILY_TOKEN_LIMIT / DIMWORLD_TOKEN / dimworld_CORS_ORIGIN /\n\
                     \x20         DIMWORLD_MCP_CONFIG / dimworld_DIRECTOR / dimworld_DIRECTOR_MODE\n\
                     \x20         dimworld_TTS_* / dimworld_IMAGE_* / dimworld_EMBEDDING_*\n\n\
                     协议族: openai-compatible / text-completion / anthropic / gemini；\n\
                     provider 可用 openai、deepseek、moonshot、openrouter、mistralai、groq、\n\
                     xai、fireworks、siliconflow、claude、makersuite、text-generation-webui、\n\
                     koboldai、custom 或直接写四个协议 id。完整目录见 GET /api/providers。"
                );
                std::process::exit(0);
            }
            other => anyhow::bail!("未知参数: {other}（用 --help 查看用法）"),
        }
    }
    Ok(args)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let args = parse_args()?;
    if args.api_key.is_empty() {
        tracing::warn!("未设置 OPENAI_API_KEY，生成请求会被上游拒绝（服务仍可启动）");
    }

    let store = Store::new(&args.data_dir)
        .with_context(|| format!("无法初始化数据目录 {}", args.data_dir.display()))?;

    let provider = dimworld_llm::provider_info(&args.provider);
    let resolved_base = if args.api_base.trim().is_empty() {
        provider
            .map(|p| p.default_base_url)
            .unwrap_or("https://api.openai.com/v1")
            .to_string()
    } else {
        args.api_base.clone()
    };
    let provider_model = create_provider(&args.provider, &resolved_base, &args.api_key);
    let policy = RetryPolicy::new(args.retry_attempts, args.retry_base_ms);
    let model: Arc<dyn dimworld_llm::ModelPort> =
        Arc::new(RetryingModel::new(provider_model, policy));
    let mut config = EngineConfig {
        model: args.model.clone(),
        api_base: resolved_base.clone(),
        max_context: args.max_context,
        tokenizer: TokenizerKind::parse(&args.tokenizer)
            .unwrap_or_else(|| TokenizerKind::detect(&args.model)),
        recursive_world_info: args.recursive_world_info,
        max_recursion_steps: args.max_recursion_steps.max(1),
        world_info_min_activations: args.world_info_min_activations,
        world_info_min_activations_depth_max: args.world_info_min_activations_depth_max,
        world_info_use_group_scoring: args.world_info_group_scoring,
        user_name: args.user_name.clone(),
        persona_description: args.persona_description.clone(),
        author_note_depth: args.author_note_depth,
        ..Default::default()
    };
    config.preset.max_context = args.max_context;

    // 媒体服务可以指向和聊天不同的 OpenAI 兼容端点；没有显式地址时，
    // 只有 OpenAI 主连接会复用主 key，避免把 Claude/Gemini key 发给 OpenAI。
    let openai_main = args.provider == "openai";
    let tts_base = if args.tts_base.trim().is_empty() && openai_main {
        resolved_base.clone()
    } else {
        args.tts_base.clone()
    };
    let tts_key = if args.tts_key.trim().is_empty() && openai_main {
        args.api_key.clone()
    } else {
        args.tts_key.clone()
    };
    let tts: Option<Arc<dyn TtsPort>> = if !tts_base.trim().is_empty() {
        Some(Arc::new(OpenAiTts::new(
            tts_base,
            tts_key,
            args.tts_model.clone(),
            args.tts_voice.clone(),
        )))
    } else {
        None
    };

    let image_base = if args.image_base.trim().is_empty() && openai_main {
        resolved_base.clone()
    } else {
        args.image_base.clone()
    };
    let image_key = if args.image_key.trim().is_empty() && openai_main {
        args.api_key.clone()
    } else {
        args.image_key.clone()
    };
    let image: Option<Arc<dyn ImagePort>> = if !image_base.trim().is_empty() {
        Some(Arc::new(OpenAiImage::new(
            image_base,
            image_key,
            args.image_model.clone(),
        )))
    } else {
        None
    };

    let embedding_base = if args.embedding_base.trim().is_empty() && openai_main {
        resolved_base.clone()
    } else {
        args.embedding_base.clone()
    };
    let embedding_key = if args.embedding_key.trim().is_empty() && openai_main {
        args.api_key.clone()
    } else {
        args.embedding_key.clone()
    };
    let embedding: Arc<dyn EmbeddingPort> = if !args.local_embedding
        && !embedding_base.trim().is_empty()
        && !embedding_key.trim().is_empty()
    {
        Arc::new(OpenAiEmbedding::new(
            embedding_base,
            embedding_key,
            args.embedding_model.clone(),
        ))
    } else {
        Arc::new(HashEmbedding::default())
    };

    let services = MediaServices {
        tts,
        image,
        embedding: Some(embedding),
        vectors: Arc::new(VectorStore::new(store.vectors_dir())),
        tts_voice: args.tts_voice.clone(),
        image_model: args.image_model.clone(),
        embedding_model: args.embedding_model.clone(),
    };
    let engine = Engine::new(store, model, config);
    let mcp_config_path = args
        .mcp_config
        .clone()
        .or_else(|| dimworld_api::load_persisted_mcp_config(&args.data_dir));
    if args.mcp_config.is_none()
        && let Some(path) = &mcp_config_path
    {
        tracing::info!(path = %path.display(), "沿用上次在界面里选择的 MCP 配置路径");
    }
    if let Some(path) = &mcp_config_path
        && let Err(err) = dimworld_api::refresh_mcp_config_oauth_tokens(path).await
    {
        tracing::warn!(path = %path.display(), error = %err, "MCP OAuth 刷新写回失败，继续启动");
    }
    let (mcp_tools, mcp_status) = match mcp_config_path.as_deref() {
        Some(path) => {
            let report = dimworld_agent::load_mcp_config(path)
                .await
                .with_context(|| format!("加载 MCP 配置失败: {}", path.display()))?;
            for failure in &report.failures {
                tracing::warn!(server = %failure, "MCP server 未连接，已跳过");
            }
            for connected in &report.connected {
                tracing::info!(server = %connected, "MCP server 已连接");
            }
            let status = McpRuntimeStatus::new(
                report.connected.clone(),
                report.failures.clone(),
                Some(dimworld_store::current_time_ms()),
            );
            (report.tools, status)
        }
        None => (Vec::new(), McpRuntimeStatus::default()),
    };
    let state = Arc::new(ApiState {
        engine: Arc::new(engine),
        web_dir: args.web_dir.clone(),
        provider_id: args.provider.clone(),
        services,
        extensions: Arc::new(ExtensionHost::new(&args.data_dir)),
        limits: ApiLimits::daily_token_limit(args.daily_token_limit),
        auth_token: (!args.token.trim().is_empty()).then(|| args.token.clone()),
        cors_origins: parse_cors_origins(&args.cors_origin),
        agent_tools: Vec::new(),
        mcp_tools: Arc::new(std::sync::RwLock::new(mcp_tools)),
        mcp_config_path: Arc::new(std::sync::RwLock::new(mcp_config_path)),
        mcp_status: Arc::new(std::sync::Mutex::new(mcp_status)),
        mcp_oauth_pending: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        agent_cancellations: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        agent_approvals: Arc::new(dimworld_api::AgentApprovalHub::new()),
        director_enabled: args.director,
        director_mode: args.director_mode.clone().unwrap_or_default(),
    });

    let app = router(state.clone());
    dimworld_api::spawn_mcp_token_refresh(state);
    let addr = format!("{}:{}", args.host, args.port);
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .with_context(|| format!("端口被占用或无法绑定: {addr}"))?;

    tracing::info!("Dimworld 已启动: http://{addr}");
    tracing::info!("数据目录: {}", args.data_dir.display());
    tracing::info!("前端目录: {}", args.web_dir.display());
    tracing::info!("模型: {} @ {}", args.model, args.api_base);
    if args.token.trim().is_empty() {
        if is_loopback(&args.host) {
            tracing::info!("鉴权: 关闭（只监听回环地址）");
        } else {
            // 不阻止启动，但必须让人看见——否则同网段谁都能读写全部数据。
            tracing::warn!(
                "鉴权: 关闭，而监听地址 {0} 不是回环。任何能访问该端口的主机都能读写全部数据、消耗模型额度。要用 --token 或 dimworld_TOKEN 打开。",
                args.host
            );
        }
    } else {
        tracing::info!("鉴权: 开启（/api/* 需要 Bearer 令牌）");
    }

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("HTTP 服务异常退出")?;
    Ok(())
}

/// 监听地址是不是只在本机。用来决定「没配令牌」是常态还是风险。
fn is_loopback(host: &str) -> bool {
    let h = host.trim().trim_start_matches('[').trim_end_matches(']');
    h == "localhost" || h == "::1" || h.starts_with("127.")
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("收到 Ctrl+C，正在退出");
}
