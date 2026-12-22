//! 可执行入口。默认只听 `127.0.0.1`，避免把带密钥的代理暴露到局域网。

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use dimworld_agent::{FileAgentRunStore, Hooks};
use dimworld_api::{
    ApiLimits, ApiState, McpRuntimeStatus, MediaServices, parse_cors_origins, router,
};
use dimworld_core::{Engine, EngineConfig};
use dimworld_ext::ExtensionHost;
use dimworld_llm::{RetryPolicy, RetryingModel, create_provider, discover_public_context_window};
use dimworld_prompt::TokenizerKind;
use dimworld_services::{
    CdpBrowser, ComfyUiImage, EmbeddingPort, HashEmbedding, ImageBackend, ImagePort,
    LocalSkillMedia, OcrPort, OpenAiEmbedding, OpenAiImage, OpenAiTts, PollinationsImage,
    RoutedImage, StreamingAsrPort, TranscriptionPort, TtsPort, VectorStore, WindowsSpeechMedia,
};
use dimworld_store::Store;
use tracing_subscriber::EnvFilter;

/// 环境变量统一按“大写优先、小写兼容”读取。历史版本只认 `dimworld_*`，
/// 部署文档写的是 `DIMWORLD_*`；两种都保留，避免升级后配置静默失效。
fn env_any(names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| {
        std::env::var(name)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    })
}

fn env_or(names: &[&str], default: &str) -> String {
    env_any(names).unwrap_or_else(|| default.to_string())
}

fn env_parse<T: std::str::FromStr>(names: &[&str], default: T) -> T {
    env_any(names)
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

fn env_flag(names: &[&str], default: bool) -> bool {
    env_any(names)
        .map(|value| {
            matches!(
                value.to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(default)
}

#[derive(Debug)]
struct Args {
    data_dir: PathBuf,
    web_dir: PathBuf,
    /// 通用 Agent 文件工具的根目录；缺省为 `<data-dir>/agent-workspace`。
    agent_workspace: Option<PathBuf>,
    host: String,
    port: u16,
    provider: String,
    api_base: String,
    api_key: String,
    model: String,
    memory_model: String,
    max_context: usize,
    tokenizer: String,
    recursive_world_info: bool,
    max_recursion_steps: usize,
    world_info_budget_cap: usize,
    world_info_random_each_generation: bool,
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
    /// 启用免 Key 的免费云端文生图（Pollinations）。
    free_image: bool,
    free_image_base: String,
    free_image_model: String,
    /// `auto` / `local` / `cloud`；auto 优先本地，失败回退云端。
    image_mode: String,
    /// ComfyUI HTTP 地址；配置后作为本地图像后端。
    comfy_base: String,
    /// ComfyUI checkpoint 文件名；留空时从 CheckpointLoaderSimple 自动选第一个。
    comfy_checkpoint: String,
    /// 可选的 ComfyUI API workflow JSON；支持 prompt/negative/width/height/seed/checkpoint 模板变量。
    comfy_workflow: Option<PathBuf>,
    /// 可选的 ComfyUI 图片编辑 workflow JSON；支持 prompt/negative/seed/image 模板变量。
    comfy_edit_workflow: Option<PathBuf>,
    /// ComfyUI 负面提示词；留空时用内置的低质量/水印排除词。
    comfy_negative: String,
    /// 本地 Intel AI PC 技能根目录；仅当本机通过技能自带 AIPC 检查时注册媒体工具。
    local_skills: Option<PathBuf>,
    embedding_base: String,
    embedding_key: String,
    embedding_model: String,
    local_embedding: bool,
    retry_attempts: u32,
    retry_base_ms: u64,
    daily_token_limit: u64,
    /// 每个令牌每分钟允许的 API 请求数；0 表示不限。
    rate_limit_per_minute: u32,
    /// 运行历史最多保留多少条；0 表示不自动清理。
    agent_run_retention: usize,
    /// 会话正文存进 SQLite（`<data_dir>/messages.db`）而不是每个会话一个 JSONL。
    /// 默认开启：老 JSONL 首次读到时就地导入并且不改写原文件；用 `--no-messages-db` 可退回纯文件模式。
    messages_db: bool,
    /// 访问令牌。空串表示不校验。
    token: String,
    /// 允许用户在页面内置浏览器中打开回环/私网地址；Agent 工具始终只读公网。
    allow_browser_local: bool,
    /// 非回环监听且没有 token 时仍允许启动；默认拒绝。
    allow_insecure_remote: bool,
    /// 可选的 MCP server 配置文件；启动时连接并注入工具目录。
    mcp_config: Option<PathBuf>,
    /// 启用暗场导演；不设时读 `dimworld_DIRECTOR`。
    director: bool,
    /// 导演预算模式；不设时读 `dimworld_DIRECTOR_MODE`。
    director_mode: Option<String>,
    /// 单聊生成前先跑一拍导演，产出 BeatContract；默认关闭。
    beat_plan: bool,
    /// 自动摘要触发比例；到窗口的这个比例就压缩。
    summary_trigger_ratio: f32,
    /// 压缩后保留的最近原文比例。
    summary_keep_ratio: f32,
    /// 上次压缩后至少新增窗口的这个比例，才再次压缩。
    summary_min_new_ratio: f32,
    /// 允许跨域调用 API 的前端来源，可重复。空表示只认同源页面。
    cors_origin: Vec<String>,
}

impl Default for Args {
    fn default() -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Self {
            data_dir: cwd.join("data"),
            web_dir: cwd.join("web"),
            agent_workspace: env_any(&["DIMWORLD_AGENT_WORKSPACE", "dimworld_AGENT_WORKSPACE"])
                .map(PathBuf::from)
                .filter(|path| !path.as_os_str().is_empty()),
            host: "127.0.0.1".into(),
            port: 8000,
            provider: env_or(&["DIMWORLD_PROVIDER", "dimworld_PROVIDER"], "openai"),
            api_base: env_or(
                &["DIMWORLD_API_BASE", "OPENAI_BASE_URL", "dimworld_API_BASE"],
                "https://api.openai.com/v1",
            ),
            api_key: env_any(&["DIMWORLD_API_KEY", "OPENAI_API_KEY", "dimworld_API_KEY"])
                .unwrap_or_default(),
            model: env_or(&["DIMWORLD_MODEL", "dimworld_MODEL"], "gpt-4o-mini"),
            memory_model: env_or(&["DIMWORLD_MEMORY_MODEL", "dimworld_MEMORY_MODEL"], ""),
            // 0 = 没显式指定；等模型名解析完再按模型族推断窗口。
            max_context: env_parse(&["DIMWORLD_MAX_CONTEXT", "dimworld_MAX_CONTEXT"], 0usize),
            tokenizer: env_or(&["DIMWORLD_TOKENIZER", "dimworld_TOKENIZER"], "auto"),
            recursive_world_info: env_flag(
                &["DIMWORLD_WI_RECURSIVE", "dimworld_WI_RECURSIVE"],
                false,
            ),
            max_recursion_steps: env_parse(
                &[
                    "DIMWORLD_WI_MAX_RECURSION_STEPS",
                    "dimworld_WI_MAX_RECURSION_STEPS",
                ],
                3usize,
            ),
            world_info_min_activations: env_parse(
                &["DIMWORLD_WI_MIN_ACTIVATIONS", "dimworld_WI_MIN_ACTIVATIONS"],
                0usize,
            ),
            world_info_budget_cap: env_parse(
                &["DIMWORLD_WI_BUDGET_CAP", "dimworld_WI_BUDGET_CAP"],
                0usize,
            ),
            world_info_random_each_generation: env_flag(
                &["DIMWORLD_WI_REROLL", "dimworld_WI_REROLL"],
                false,
            ),
            world_info_min_activations_depth_max: env_parse(
                &[
                    "DIMWORLD_WI_MIN_ACTIVATIONS_DEPTH_MAX",
                    "dimworld_WI_MIN_ACTIVATIONS_DEPTH_MAX",
                ],
                0usize,
            ),
            world_info_group_scoring: env_flag(
                &["DIMWORLD_WI_GROUP_SCORING", "dimworld_WI_GROUP_SCORING"],
                true,
            ),
            user_name: "User".into(),
            persona_description: String::new(),
            author_note_depth: 4,
            tts_base: env_or(&["DIMWORLD_TTS_BASE_URL", "dimworld_TTS_BASE_URL"], ""),
            tts_key: env_any(&["DIMWORLD_TTS_API_KEY", "dimworld_TTS_API_KEY"]).unwrap_or_default(),
            tts_model: env_or(
                &["DIMWORLD_TTS_MODEL", "dimworld_TTS_MODEL"],
                "gpt-4o-mini-tts",
            ),
            tts_voice: env_or(&["DIMWORLD_TTS_VOICE", "dimworld_TTS_VOICE"], "alloy"),
            image_base: env_or(&["DIMWORLD_IMAGE_BASE_URL", "dimworld_IMAGE_BASE_URL"], ""),
            image_key: env_any(&["DIMWORLD_IMAGE_API_KEY", "dimworld_IMAGE_API_KEY"])
                .unwrap_or_default(),
            image_model: env_or(
                &["DIMWORLD_IMAGE_MODEL", "dimworld_IMAGE_MODEL"],
                "gpt-image-1",
            ),
            free_image: env_flag(&["DIMWORLD_FREE_IMAGE", "dimworld_FREE_IMAGE"], false),
            free_image_base: env_or(
                &[
                    "DIMWORLD_FREE_IMAGE_BASE_URL",
                    "dimworld_FREE_IMAGE_BASE_URL",
                ],
                "https://image.pollinations.ai",
            ),
            free_image_model: env_or(
                &["DIMWORLD_FREE_IMAGE_MODEL", "dimworld_FREE_IMAGE_MODEL"],
                "sana",
            ),
            image_mode: env_or(&["DIMWORLD_IMAGE_MODE", "dimworld_IMAGE_MODE"], "auto"),
            comfy_base: env_or(
                &[
                    "DIMWORLD_COMFY_BASE_URL",
                    "DIMWORLD_COMFY_BASE",
                    "dimworld_COMFY_BASE_URL",
                ],
                "",
            ),
            comfy_checkpoint: env_or(
                &["DIMWORLD_COMFY_CHECKPOINT", "dimworld_COMFY_CHECKPOINT"],
                "",
            ),
            comfy_workflow: env_any(&["DIMWORLD_COMFY_WORKFLOW", "dimworld_COMFY_WORKFLOW"])
                .map(PathBuf::from)
                .filter(|path| !path.as_os_str().is_empty()),
            comfy_edit_workflow: env_any(&[
                "DIMWORLD_COMFY_EDIT_WORKFLOW",
                "dimworld_COMFY_EDIT_WORKFLOW",
            ])
            .map(PathBuf::from)
            .filter(|path| !path.as_os_str().is_empty()),
            comfy_negative: env_or(&["DIMWORLD_COMFY_NEGATIVE", "dimworld_COMFY_NEGATIVE"], ""),
            local_skills: env_any(&["DIMWORLD_LOCAL_SKILLS_DIR", "dimworld_LOCAL_SKILLS_DIR"])
                .map(PathBuf::from)
                .filter(|path| !path.as_os_str().is_empty()),
            embedding_base: env_or(
                &["DIMWORLD_EMBEDDING_BASE_URL", "dimworld_EMBEDDING_BASE_URL"],
                "",
            ),
            embedding_key: env_any(&["DIMWORLD_EMBEDDING_API_KEY", "dimworld_EMBEDDING_API_KEY"])
                .unwrap_or_default(),
            embedding_model: env_or(
                &["DIMWORLD_EMBEDDING_MODEL", "dimworld_EMBEDDING_MODEL"],
                "text-embedding-3-small",
            ),
            local_embedding: env_flag(
                &["DIMWORLD_LOCAL_EMBEDDING", "dimworld_LOCAL_EMBEDDING"],
                false,
            ),
            retry_attempts: env_parse(
                &["DIMWORLD_RETRY_ATTEMPTS", "dimworld_RETRY_ATTEMPTS"],
                3u32,
            ),
            retry_base_ms: env_parse(
                &["DIMWORLD_RETRY_BASE_MS", "dimworld_RETRY_BASE_MS"],
                500u64,
            ),
            daily_token_limit: env_parse(
                &["DIMWORLD_DAILY_TOKEN_LIMIT", "dimworld_DAILY_TOKEN_LIMIT"],
                0u64,
            ),
            rate_limit_per_minute: env_parse(
                &[
                    "DIMWORLD_RATE_LIMIT_PER_MINUTE",
                    "dimworld_RATE_LIMIT_PER_MINUTE",
                ],
                0u32,
            ),
            agent_run_retention: env_parse(
                &[
                    "DIMWORLD_AGENT_RUN_RETENTION",
                    "dimworld_AGENT_RUN_RETENTION",
                ],
                500usize,
            ),
            messages_db: env_flag(&["DIMWORLD_MESSAGES_DB", "dimworld_MESSAGES_DB"], true),
            token: env_any(&["DIMWORLD_TOKEN", "dimworld_TOKEN"]).unwrap_or_default(),
            allow_browser_local: env_flag(
                &[
                    "DIMWORLD_ALLOW_BROWSER_LOCAL",
                    "dimworld_ALLOW_BROWSER_LOCAL",
                ],
                false,
            ),
            allow_insecure_remote: env_flag(
                &[
                    "DIMWORLD_ALLOW_INSECURE_REMOTE",
                    "dimworld_ALLOW_INSECURE_REMOTE",
                ],
                false,
            ),
            mcp_config: env_any(&["DIMWORLD_MCP_CONFIG", "dimworld_MCP_CONFIG"])
                .map(PathBuf::from)
                .filter(|path| !path.as_os_str().is_empty()),
            director: env_flag(&["DIMWORLD_DIRECTOR", "dimworld_DIRECTOR"], false),
            director_mode: env_any(&["DIMWORLD_DIRECTOR_MODE", "dimworld_DIRECTOR_MODE"]),
            beat_plan: env_flag(&["DIMWORLD_BEAT_PLAN", "dimworld_BEAT_PLAN"], false),
            summary_trigger_ratio: env_parse(
                &[
                    "DIMWORLD_SUMMARY_TRIGGER_RATIO",
                    "dimworld_SUMMARY_TRIGGER_RATIO",
                ],
                0.70f32,
            ),
            summary_keep_ratio: env_parse(
                &["DIMWORLD_SUMMARY_KEEP_RATIO", "dimworld_SUMMARY_KEEP_RATIO"],
                0.15f32,
            ),
            summary_min_new_ratio: env_parse(
                &[
                    "DIMWORLD_SUMMARY_MIN_NEW_RATIO",
                    "dimworld_SUMMARY_MIN_NEW_RATIO",
                ],
                0.25f32,
            ),
            cors_origin: env_any(&["DIMWORLD_CORS_ORIGIN", "dimworld_CORS_ORIGIN"])
                .map(|value| {
                    value
                        .split(',')
                        .map(str::trim)
                        .filter(|origin| !origin.is_empty())
                        .map(str::to_string)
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
            "--agent-workspace" => args.agent_workspace = Some(PathBuf::from(value()?)),
            "--host" => args.host = value()?,
            "--port" => args.port = value()?.parse().context("--port 需要数字")?,
            "--provider" => args.provider = value()?,
            "--api-base" => args.api_base = value()?,
            "--api-key" => args.api_key = value()?,
            "--model" => args.model = value()?,
            "--memory-model" => args.memory_model = value()?,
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
            "--wi-budget-cap" => {
                args.world_info_budget_cap =
                    value()?.parse().context("--wi-budget-cap 需要 token 数")?
            }
            "--wi-reroll" => args.world_info_random_each_generation = true,
            "--no-wi-reroll" => args.world_info_random_each_generation = false,
            "--wi-min-activations-depth-max" => {
                args.world_info_min_activations_depth_max = value()?
                    .parse()
                    .context("--wi-min-activations-depth-max 需要数字")?
            }
            "--user-name" => args.user_name = value()?,
            "--token" => args.token = value()?,
            "--allow-browser-local" => args.allow_browser_local = true,
            "--no-allow-browser-local" => args.allow_browser_local = false,
            "--allow-insecure-remote" => args.allow_insecure_remote = true,
            "--messages-db" => args.messages_db = true,
            "--no-messages-db" => args.messages_db = false,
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
            "--beat-plan" => args.beat_plan = true,
            "--no-beat-plan" => args.beat_plan = false,
            "--summary-trigger" => {
                args.summary_trigger_ratio = value()?
                    .parse()
                    .context("--summary-trigger 需要 0.1–0.95 的小数")?
            }
            "--summary-keep" => {
                args.summary_keep_ratio = value()?
                    .parse()
                    .context("--summary-keep 需要 0.05–0.5 的小数")?
            }
            "--summary-min-new" => {
                args.summary_min_new_ratio = value()?
                    .parse()
                    .context("--summary-min-new 需要 0.05–0.9 的小数")?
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
            "--free-image" => args.free_image = true,
            "--free-image-base" => args.free_image_base = value()?,
            "--free-image-model" => args.free_image_model = value()?,
            "--image-mode" => args.image_mode = value()?,
            "--comfy-base" => args.comfy_base = value()?,
            "--comfy-checkpoint" => args.comfy_checkpoint = value()?,
            "--comfy-workflow" => args.comfy_workflow = Some(PathBuf::from(value()?)),
            "--comfy-edit-workflow" => args.comfy_edit_workflow = Some(PathBuf::from(value()?)),
            "--comfy-negative" => args.comfy_negative = value()?,
            "--local-skills" => args.local_skills = Some(PathBuf::from(value()?)),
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
            "--rate-limit-per-minute" => {
                args.rate_limit_per_minute = value()?
                    .parse()
                    .context("--rate-limit-per-minute 需要数字")?
            }
            "--agent-run-retention" => {
                args.agent_run_retention =
                    value()?.parse().context("--agent-run-retention 需要数字")?
            }
            "--help" | "-h" => {
                println!(
                    "Dimworld · server\n\n\
                     用法: dimworld-cli [--data-dir PATH] [--web-dir PATH] [--host 127.0.0.1]\n\
                     \x20             [--port 8000] [--provider openai|deepseek|claude|makersuite|custom]\n\
                     \x20             [--agent-workspace PATH]\n\
                     \x20             [--api-base URL] [--api-key KEY]\n\
                     \x20             [--model NAME] [--max-context 128000]\n\
                     \x20             [--summary-trigger 0.70] [--summary-keep 0.15] [--summary-min-new 0.25]\n\
                     \x20             [--tokenizer auto|estimate|cl100k|o200k]\n\
                     \x20             [--wi-recursive] [--wi-max-recursion-steps 3]\n\
                     \x20             [--wi-min-activations 0] [--wi-min-activations-depth-max 0]\n\
                     \x20             [--wi-budget-cap 0] [--wi-reroll|--no-wi-reroll]\n\
                     \x20             [--wi-group-scoring|--no-wi-group-scoring]\n\
                     \x20             [--user-name User] [--persona TEXT] [--author-note-depth 4]\n\
                     \x20             [--tts-base URL] [--tts-key KEY] [--tts-model NAME] [--tts-voice alloy]\n\
                     \x20             [--image-base URL] [--image-key KEY] [--image-model NAME]\n\
                     \x20             [--free-image] [--free-image-base URL] [--free-image-model sana|turbo]\n\
                     \x20             [--image-mode auto|local|cloud]\n\
                     \x20             [--embedding-base URL] [--embedding-key KEY] [--embedding-model NAME]\n\
                     \x20             [--local-embedding] [--retry-attempts 3] [--retry-base-ms 500]\n\
                     \x20             [--daily-token-limit 0] [--rate-limit-per-minute 0]\n\
                     \x20             [--agent-run-retention 500] [--token SECRET]\n\
                     \x20             [--allow-browser-local] [--allow-insecure-remote]\n\
                     \x20             [--mcp-config PATH]\n\
                     \x20             [--director|--no-director] [--director-mode full|economy|off]\n\
                     \x20             [--beat-plan|--no-beat-plan]\n\
                     \x20             [--cors-origin http://localhost:5173 ...]\n\
                     \x20             [--messages-db|--no-messages-db]  # 会话正文存 SQLite\n\n\
                     环境变量（大写优先，小写 dimworld_* 兼容）:\n\
                     \x20         DIMWORLD_API_KEY / DIMWORLD_API_BASE / OPENAI_API_KEY / OPENAI_BASE_URL /\n\
                     \x20         DIMWORLD_MODEL / DIMWORLD_PROVIDER / DIMWORLD_MAX_CONTEXT /\n\
                     \x20         DIMWORLD_SUMMARY_TRIGGER_RATIO / DIMWORLD_SUMMARY_KEEP_RATIO /\n\
                     \x20         DIMWORLD_SUMMARY_MIN_NEW_RATIO /\n\
                     \x20         DIMWORLD_TOKENIZER / DIMWORLD_WI_* / DIMWORLD_RETRY_* /\n\
                     \x20         DIMWORLD_DAILY_TOKEN_LIMIT / DIMWORLD_RATE_LIMIT_PER_MINUTE /\n\
                     \x20         DIMWORLD_AGENT_RUN_RETENTION / DIMWORLD_TOKEN / DIMWORLD_CORS_ORIGIN /\n\
                     \x20         DIMWORLD_ALLOW_BROWSER_LOCAL / DIMWORLD_ALLOW_INSECURE_REMOTE /\n\
                     \x20         DIMWORLD_MESSAGES_DB /\n\
                     \x20         DIMWORLD_AGENT_WORKSPACE / DIMWORLD_MCP_CONFIG /\n\
                     \x20         DIMWORLD_DIRECTOR / DIMWORLD_DIRECTOR_MODE / DIMWORLD_BEAT_PLAN /\n\
                     \x20         DIMWORLD_TTS_* / DIMWORLD_IMAGE_* / DIMWORLD_FREE_IMAGE_* / DIMWORLD_EMBEDDING_*\n\n\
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

    // 指标注册表是懒初始化的，uptime 从它建好那一刻算起；这里先踢一脚，
    // 让 /api/metrics 报的是进程启动时长，而不是“第一次有人看指标之后过了多久”。
    dimworld_agent::metrics::init();

    let args = parse_args()?;
    if args.token.trim().is_empty() && !is_loopback(&args.host) && !args.allow_insecure_remote {
        anyhow::bail!(
            "拒绝在非回环地址 {} 上无令牌启动：同网段任何人都能读写全部数据、消耗模型额度。\
             请加 --token/DIMWORLD_TOKEN，或显式加 --allow-insecure-remote 承担风险。",
            args.host
        );
    }
    if args.api_key.is_empty() {
        tracing::warn!("未设置 OPENAI_API_KEY，生成请求会被上游拒绝（服务仍可启动）");
    }

    let store = if args.messages_db {
        let db_path = args.data_dir.join("messages.db");
        let db = std::sync::Arc::new(
            dimworld_store::MessageDb::open(&db_path)
                .with_context(|| format!("无法打开消息库 {}", db_path.display()))?,
        );
        tracing::info!("会话正文使用消息库 {}", db_path.display());
        Store::with_messages_db(&args.data_dir, db)
            .with_context(|| format!("无法初始化数据目录 {}", args.data_dir.display()))?
    } else {
        Store::new(&args.data_dir)
            .with_context(|| format!("无法初始化数据目录 {}", args.data_dir.display()))?
    };
    // 本地插件钩子：只读 data/hooks.json，没配置就是空表。
    dimworld_api::hooks::init(&args.data_dir);

    if args.agent_run_retention > 0 {
        let run_store = FileAgentRunStore::new(args.data_dir.join("agent_runs"));
        match run_store.prune(args.agent_run_retention) {
            Ok(0) => {}
            Ok(removed) => tracing::info!("已清理 {removed} 条旧 Agent 运行轨迹"),
            Err(err) => tracing::warn!(error = %err, "清理 Agent 运行轨迹失败，保留现有文件"),
        }
    }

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
    let default_model: Arc<dyn dimworld_llm::ModelPort> =
        Arc::new(RetryingModel::new(provider_model, policy));
    let model_router = Arc::new(dimworld_llm::ProviderRouter::new(default_model));
    let providers = Arc::new(dimworld_api::ProviderRegistry::open(
        &args.data_dir,
        model_router.clone(),
        args.provider.clone(),
        resolved_base.clone(),
        policy,
    ));
    let model: Arc<dyn dimworld_llm::ModelPort> = model_router;
    // 窗口优先级：显式参数 > 端点自报（/models 的 context_length）> 公共目录
    // （OpenRouter / models.dev）> 模型族推断 > 保守回退。端点自报最可信；
    // 本地代理不报窗口时，用公共目录里的同名模型兜底，而不是套旧家族常量。
    let (max_context, window_source) = if args.max_context > 0 {
        (args.max_context, "flag")
    } else if let Some(reported) = discover_context_window(&model, &args.model).await {
        (reported, "provider")
    } else if let Some((reported, source)) = discover_public_context_window(&args.model).await {
        (reported, source)
    } else if let Some(hint) = dimworld_prompt::context_window_hint(&args.model) {
        (hint, "model")
    } else {
        (dimworld_prompt::FALLBACK_CONTEXT_WINDOW, "fallback")
    };
    let calibration = load_calibration(&args.data_dir, &args.model);
    let estimate_scale = calibration.scale();
    tracing::info!(
        model = %args.model,
        max_context,
        window_source,
        estimate_scale,
        samples = calibration.samples,
        "上下文窗口与 token 估算口径"
    );
    let mut config = EngineConfig {
        model: args.model.clone(),
        memory_model: (!args.memory_model.trim().is_empty()).then(|| args.memory_model.clone()),
        api_base: resolved_base.clone(),
        max_context,
        estimate_scale,
        tokenizer: TokenizerKind::parse(&args.tokenizer)
            .unwrap_or_else(|| TokenizerKind::detect(&args.model)),
        recursive_world_info: args.recursive_world_info,
        max_recursion_steps: args.max_recursion_steps.max(1),
        world_info_budget_cap: args.world_info_budget_cap,
        world_info_random_each_generation: args.world_info_random_each_generation,
        world_info_min_activations: args.world_info_min_activations,
        world_info_min_activations_depth_max: args.world_info_min_activations_depth_max,
        world_info_use_group_scoring: args.world_info_group_scoring,
        user_name: args.user_name.clone(),
        persona_description: args.persona_description.clone(),
        author_note_depth: args.author_note_depth,
        beat_plan: args.beat_plan,
        summary_trigger_ratio: args.summary_trigger_ratio.clamp(0.30, 0.95),
        summary_keep_ratio: args
            .summary_keep_ratio
            .clamp(0.05, 0.40)
            .min(args.summary_trigger_ratio.clamp(0.30, 0.95) * 0.5),
        summary_min_new_ratio: args.summary_min_new_ratio.clamp(0.05, 0.90),
        ..Default::default()
    };
    config.preset.max_context = max_context;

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
    let mut tts: Option<Arc<dyn TtsPort>> = if !tts_base.trim().is_empty() {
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
    if args.free_image && !args.image_base.trim().is_empty() {
        anyhow::bail!(
            "--free-image 不能和 --image-base 同时使用；免费云端和自定义图像端点只能选一个"
        );
    }
    let free_image = args.free_image;
    let cloud_image: Option<Arc<dyn ImagePort>> = if free_image {
        Some(Arc::new(PollinationsImage::new(
            args.free_image_base.clone(),
            args.free_image_model.clone(),
        )))
    } else if !image_base.trim().is_empty() {
        Some(Arc::new(OpenAiImage::new(
            image_base,
            image_key,
            args.image_model.clone(),
        )))
    } else {
        None
    };
    let mut local_image: Option<Arc<dyn ImagePort>> = None;
    let mut transcription: Option<Arc<dyn TranscriptionPort>> = None;
    let mut streaming_asr: Option<Arc<dyn StreamingAsrPort>> = None;
    let mut ocr: Option<Arc<dyn OcrPort>> = None;

    // ComfyUI 是通用本地后端，不要求 Intel AIPC。配置了地址才探测，
    // 探测失败不阻塞启动；auto 模式仍有云端可用。
    if !args.comfy_base.trim().is_empty() {
        let load_workflow = |path: Option<&std::path::Path>| match path {
            Some(path) => match std::fs::read_to_string(path) {
                Ok(text) => match serde_json::from_str::<serde_json::Value>(&text) {
                    Ok(value) if value.is_object() => Some(value),
                    Ok(_) => {
                        tracing::warn!(path = %path.display(), "ComfyUI workflow 不是 JSON 对象；忽略");
                        None
                    }
                    Err(error) => {
                        tracing::warn!(path = %path.display(), %error, "ComfyUI workflow JSON 无效；忽略");
                        None
                    }
                },
                Err(error) => {
                    tracing::warn!(path = %path.display(), %error, "读取 ComfyUI workflow 失败；忽略");
                    None
                }
            },
            None => None,
        };
        let workflow = load_workflow(args.comfy_workflow.as_deref());
        let edit_workflow = load_workflow(args.comfy_edit_workflow.as_deref());
        let checkpoint = (!args.comfy_checkpoint.trim().is_empty())
            .then(|| args.comfy_checkpoint.trim().to_string());
        match ComfyUiImage::connect_with_edit(
            args.comfy_base.clone(),
            checkpoint,
            workflow,
            edit_workflow,
            Some(args.comfy_negative.clone()),
        )
        .await
        {
            Ok(comfy) => {
                local_image = Some(Arc::new(comfy));
                tracing::info!(base = %args.comfy_base, "ComfyUI 本地图像后端已启用");
            }
            Err(error) => tracing::warn!(
                base = %args.comfy_base,
                %error,
                "ComfyUI 不可用；不注册本地 image.generate"
            ),
        }
    }

    if let Some(local_root) = args.local_skills.as_deref() {
        let local = LocalSkillMedia::new(local_root)
            .map_err(|error| anyhow::anyhow!("初始化本地媒体技能失败: {error}"))?;
        let local = Arc::new(local);
        if tts.is_none() {
            match local.skill_aipc_supported("local-tts").await {
                Ok(true) => {
                    tts = Some(local.clone());
                    tracing::info!("本地 Intel TTS 已启用");
                }
                Ok(false) => tracing::warn!(
                    path = %local_root.display(),
                    "本地 TTS 技能存在，但技能自身的 AIPC 检查未通过；不注册 tts.speak"
                ),
                Err(error) => {
                    tracing::warn!(%error, "本地 TTS AIPC 检查失败；不注册 tts.speak")
                }
            }
        }
        if local_image.is_none() {
            match local.skill_aipc_supported("local-txt2img").await {
                Ok(true) => {
                    local_image = Some(local.clone());
                    tracing::info!("本地 Intel 文生图已启用");
                }
                Ok(false) => tracing::warn!(
                    path = %local_root.display(),
                    "本地文生图技能存在，但技能自身的 AIPC 检查未通过；不注册本地 image.generate"
                ),
                Err(error) => tracing::warn!(
                    path = %local_root.display(),
                    %error,
                    "本地文生图 AIPC 检查失败；不注册本地 image.generate"
                ),
            }
        }

        if transcription.is_none() {
            match local.skill_aipc_supported("local-asr").await {
                Ok(true) => {
                    transcription = Some(local.clone());
                    tracing::info!("本地 Intel ASR 已启用");
                }
                Ok(false) => tracing::warn!(
                    "本地 ASR 技能存在，但技能自身的 AIPC 检查未通过；不注册 asr.transcribe"
                ),
                Err(error) => {
                    tracing::warn!(%error, "本地 ASR AIPC 检查失败；不注册 asr.transcribe")
                }
            }
        }
        if ocr.is_none() {
            match local.skill_aipc_supported("local-ocr-npu").await {
                Ok(true) => {
                    ocr = Some(local.clone());
                    tracing::info!("本地 Intel OCR 已启用");
                }
                Ok(false) => tracing::warn!(
                    "本地 OCR 技能存在，但技能自身的 AIPC 检查未通过；不注册 ocr.extract"
                ),
                Err(error) => {
                    tracing::warn!(%error, "本地 OCR AIPC 检查失败；不注册 ocr.extract")
                }
            }
        }
    }

    // Intel AIPC 技能不可用时，Windows 自带的 SAPI 仍能提供离线 TTS/ASR。
    // 它不是“降级成占位”：真实合成 WAV、真实识别中文语音，只是音色和
    // 识别精度受系统语音包限制。
    if tts.is_none() || transcription.is_none() {
        match WindowsSpeechMedia::new_at(args.data_dir.join("windows-speech")) {
            Ok(windows) => {
                let windows = Arc::new(windows);
                match windows.probe().await {
                    Ok(caps) => {
                        if tts.is_none() && caps.tts {
                            tts = Some(windows.clone());
                            tracing::info!("Windows 离线 SAPI TTS 已启用");
                        }
                        if transcription.is_none() && caps.asr {
                            transcription = Some(windows.clone());
                            tracing::info!("Windows 离线 SAPI ASR 已启用");
                        }
                        if caps.asr {
                            streaming_asr = Some(windows.clone());
                            tracing::info!("Windows 离线 SAPI 流式 ASR 已启用");
                        }
                        if !caps.tts && !caps.asr {
                            tracing::warn!("Windows SAPI 没有可用的语音包；TTS/ASR 不注册");
                        }
                    }
                    Err(error) => tracing::warn!(%error, "Windows SAPI 探测失败；TTS/ASR 不注册"),
                }
            }
            Err(error) => tracing::warn!(%error, "Windows SAPI 初始化失败；TTS/ASR 不注册"),
        }
    }

    let image_mode = ImageBackend::parse(Some(&args.image_mode))?;
    let image_local = local_image.is_some();
    let image_cloud = cloud_image.is_some();
    let image: Option<Arc<dyn ImagePort>> = if image_local || image_cloud {
        Some(Arc::new(RoutedImage::new(
            local_image,
            cloud_image,
            image_mode,
        )?))
    } else {
        None
    };
    if image_local || image_cloud {
        tracing::info!(
            local = image_local,
            cloud = image_cloud,
            free = free_image,
            default = image_mode.as_str(),
            "图像后端已注册"
        );
    } else {
        tracing::warn!("没有可用的图像后端；image.generate 不注册");
    }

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
    let use_remote_embedding = !args.local_embedding
        && !embedding_base.trim().is_empty()
        && !embedding_key.trim().is_empty();
    let embedding: Arc<dyn EmbeddingPort> = if use_remote_embedding {
        Arc::new(OpenAiEmbedding::new(
            embedding_base,
            embedding_key,
            args.embedding_model.clone(),
        ))
    } else {
        if !args.local_embedding {
            tracing::warn!(
                "未配置 embedding 接口（--embedding-base/--embedding-key 或 DIMWORLD_EMBEDDING_*），\
                 语义召回回退为本地哈希向量：只能反映词形相似，不是真实语义"
            );
        }
        Arc::new(HashEmbedding::default())
    };

    let services = MediaServices {
        tts,
        image,
        transcription,
        streaming_asr,
        ocr,
        browser: Some(Arc::new(CdpBrowser::new(args.data_dir.join("browser")))),
        embedding: Some(embedding),
        vectors: Arc::new(VectorStore::new(store.vectors_dir())),
        tts_voice: args.tts_voice.clone(),
        image_model: if free_image {
            args.free_image_model.clone()
        } else {
            args.image_model.clone()
        },
        image_local,
        image_cloud,
        image_free: free_image,
        image_default: image_mode.as_str().to_string(),
        embedding_model: args.embedding_model.clone(),
        embedding_provider: if use_remote_embedding {
            "openai".into()
        } else {
            "hash".into()
        },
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
    let agent_hooks = match Hooks::from_config_path(&args.data_dir.join("agent-hooks.json")) {
        Ok(hooks) => hooks,
        Err(error) => {
            tracing::error!("Agent 钩子配置加载失败，按空钩子启动: {error}");
            Hooks::none()
        }
    };
    let state = Arc::new(ApiState {
        engine: Arc::new(engine),
        web_dir: args.web_dir.clone(),
        agent_workspace: args
            .agent_workspace
            .clone()
            .unwrap_or_else(|| args.data_dir.join("agent-workspace")),
        provider_id: args.provider.clone(),
        services,
        extensions: Arc::new(ExtensionHost::new(&args.data_dir)),
        limits: ApiLimits::daily_token_limit(args.daily_token_limit)
            .with_rate_limit_per_minute(args.rate_limit_per_minute),
        auth_token: (!args.token.trim().is_empty()).then(|| args.token.clone()),
        browser_allow_local: args.allow_browser_local,
        maintenance: Arc::new(tokio::sync::RwLock::new(())),
        cors_origins: parse_cors_origins(&args.cors_origin),
        agent_tools: Vec::new(),
        mcp_tools: Arc::new(std::sync::RwLock::new(mcp_tools)),
        mcp_config_path: Arc::new(std::sync::RwLock::new(mcp_config_path)),
        mcp_status: Arc::new(std::sync::Mutex::new(mcp_status)),
        mcp_oauth_pending: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        agent_cancellations: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        agent_steers: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        agent_approvals: Arc::new(dimworld_api::AgentApprovalHub::new()),
        agent_hooks: Arc::new(std::sync::RwLock::new(agent_hooks)),
        watch: Arc::new(dimworld_api::WatchService::new(&args.data_dir)),
        director_enabled: args.director,
        director_mode: args.director_mode.clone().unwrap_or_default(),
        providers: Some(providers),
    });

    let app = router(state.clone());
    dimworld_api::spawn_mcp_token_refresh(state.clone());
    dimworld_api::spawn_watch_worker(state.clone());
    let addr = format!("{}:{}", args.host, args.port);
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .with_context(|| format!("端口被占用或无法绑定: {addr}"))?;

    tracing::info!("Dimworld 已启动: http://{addr}");
    tracing::info!("数据目录: {}", args.data_dir.display());
    tracing::info!("前端目录: {}", args.web_dir.display());
    tracing::info!("Agent 文件工作区: {}", state.agent_workspace.display());
    tracing::info!("模型: {} @ {}", args.model, args.api_base);
    if args.token.trim().is_empty() {
        if is_loopback(&args.host) {
            tracing::info!("鉴权: 关闭（只监听回环地址）");
        } else {
            // 默认情况下非回环无 token 会在启动前被拒绝；能走到这里说明显式开了
            // --allow-insecure-remote，仍然把风险说清楚。
            tracing::warn!(
                "鉴权: 关闭，而监听地址 {0} 不是回环，且已通过 --allow-insecure-remote 放行。任何能访问该端口的主机都能读写全部数据、消耗模型额度。",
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

/// 读数据目录里的校准文件；模型换了或文件坏了就从 1.0 重新学。
fn load_calibration(
    data_dir: &std::path::Path,
    model: &str,
) -> dimworld_prompt::TokenizerCalibration {
    let path = data_dir.join(dimworld_prompt::CALIBRATION_FILE);
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return dimworld_prompt::TokenizerCalibration::for_model(model);
    };
    match serde_json::from_str::<dimworld_prompt::TokenizerCalibration>(&raw) {
        Ok(mut calibration) if calibration.model == model => {
            calibration.scale = calibration.scale();
            calibration
        }
        Ok(other) => {
            tracing::info!(
                saved_model = %other.model,
                "校准样本属于别的模型，按新模型重新学"
            );
            dimworld_prompt::TokenizerCalibration::for_model(model)
        }
        Err(err) => {
            tracing::warn!(%err, "token 校准文件解析失败，按未校准处理");
            dimworld_prompt::TokenizerCalibration::for_model(model)
        }
    }
}

/// 问一次端点"这个模型多大窗口"。拿不到（离线、协议不支持、模型不在目录里）
/// 就返回 None，交给模型族推断兜底。3 秒超时，启动不能被它拖住。
async fn discover_context_window(
    model: &Arc<dyn dimworld_llm::ModelPort>,
    id: &str,
) -> Option<usize> {
    let catalog = tokio::time::timeout(std::time::Duration::from_secs(3), model.list_models())
        .await
        .ok()?
        .ok()?;
    let wanted = id.trim().to_ascii_lowercase();
    if wanted.is_empty() {
        return None;
    }
    // 目录里的 id 常带自己的厂商前缀（工作台写 workbuddy-ai/xxx，端点报
    // workbuddy/xxx 或 auto/xxx），所以还要按最后一段模型名匹配。
    let tail = wanted.rsplit('/').next().unwrap_or(&wanted).to_string();
    let matched: Vec<&dimworld_llm::ModelCatalogEntry> = catalog
        .iter()
        .filter(|entry| {
            let other = entry.id.to_ascii_lowercase();
            if other.is_empty() {
                return false;
            }
            other == wanted
                || other.ends_with(&wanted)
                || wanted.ends_with(&other)
                || other.rsplit('/').next() == Some(tail.as_str())
        })
        .collect();
    if matched.is_empty() {
        return None;
    }
    // 同族多条命中时取最小窗口：宁可早摘要，也不要按最大的那个把 prompt 撑爆。
    let best = matched
        .iter()
        .flat_map(|entry| {
            [
                entry.context_length,
                entry.context_window,
                entry.max_input_tokens,
            ]
        })
        .flatten()
        .filter(|value| (8_000..=4_194_304).contains(value))
        .min()?;
    Some(best as usize)
}
