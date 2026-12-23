//! CLI 参数定义与环境变量默认值。

use std::path::PathBuf;

use anyhow::Context;

use super::{env_any, env_flag, env_or, env_parse};

#[derive(Debug)]
pub(super) struct Args {
    pub(super) data_dir: PathBuf,
    pub(super) web_dir: PathBuf,
    /// 通用 Agent 文件工具的根目录；缺省为 `<data-dir>/agent-workspace`。
    pub(super) agent_workspace: Option<PathBuf>,
    pub(super) host: String,
    pub(super) port: u16,
    pub(super) provider: String,
    pub(super) api_base: String,
    pub(super) api_key: String,
    pub(super) model: String,
    pub(super) memory_model: String,
    pub(super) max_context: usize,
    pub(super) tokenizer: String,
    pub(super) recursive_world_info: bool,
    pub(super) max_recursion_steps: usize,
    pub(super) world_info_budget_cap: usize,
    pub(super) world_info_random_each_generation: bool,
    pub(super) world_info_min_activations: usize,
    pub(super) world_info_min_activations_depth_max: usize,
    pub(super) world_info_group_scoring: bool,
    pub(super) user_name: String,
    pub(super) persona_description: String,
    pub(super) author_note_depth: usize,
    pub(super) tts_base: String,
    pub(super) tts_key: String,
    pub(super) tts_model: String,
    pub(super) tts_voice: String,
    pub(super) image_base: String,
    pub(super) image_key: String,
    pub(super) image_model: String,
    /// 启用免 Key 的免费云端文生图（Pollinations）。
    pub(super) free_image: bool,
    pub(super) free_image_base: String,
    pub(super) free_image_model: String,
    /// `auto` / `local` / `cloud`；auto 优先本地，失败回退云端。
    pub(super) image_mode: String,
    /// ComfyUI HTTP 地址；配置后作为本地图像后端。
    pub(super) comfy_base: String,
    /// ComfyUI checkpoint 文件名；留空时从 CheckpointLoaderSimple 自动选第一个。
    pub(super) comfy_checkpoint: String,
    /// 可选的 ComfyUI API workflow JSON；支持 prompt/negative/width/height/seed/checkpoint 模板变量。
    pub(super) comfy_workflow: Option<PathBuf>,
    /// 可选的 ComfyUI 图片编辑 workflow JSON；支持 prompt/negative/seed/image 模板变量。
    pub(super) comfy_edit_workflow: Option<PathBuf>,
    /// ComfyUI 负面提示词；留空时用内置的低质量/水印排除词。
    pub(super) comfy_negative: String,
    /// 本地 Intel AI PC 技能根目录；仅当本机通过技能自带 AIPC 检查时注册媒体工具。
    pub(super) local_skills: Option<PathBuf>,
    pub(super) embedding_base: String,
    pub(super) embedding_key: String,
    pub(super) embedding_model: String,
    pub(super) local_embedding: bool,
    pub(super) retry_attempts: u32,
    pub(super) retry_base_ms: u64,
    pub(super) daily_token_limit: u64,
    /// 每个令牌每分钟允许的 API 请求数；0 表示不限。
    pub(super) rate_limit_per_minute: u32,
    /// 运行历史最多保留多少条；0 表示不自动清理。
    pub(super) agent_run_retention: usize,
    /// 会话正文存进 SQLite（`<data_dir>/messages.db`）而不是每个会话一个 JSONL。
    /// 默认开启：老 JSONL 首次读到时就地导入并且不改写原文件；用 `--no-messages-db` 可退回纯文件模式。
    pub(super) messages_db: bool,
    /// 访问令牌。空串表示不校验。
    pub(super) token: String,
    /// 允许用户在页面内置浏览器中打开回环/私网地址；Agent 工具始终只读公网。
    pub(super) allow_browser_local: bool,
    /// 非回环监听且没有 token 时仍允许启动；默认拒绝。
    pub(super) allow_insecure_remote: bool,
    /// 可选的 MCP server 配置文件；启动时连接并注入工具目录。
    pub(super) mcp_config: Option<PathBuf>,
    /// 启用暗场导演；不设时读 `dimworld_DIRECTOR`。
    pub(super) director: bool,
    /// 导演预算模式；不设时读 `dimworld_DIRECTOR_MODE`。
    pub(super) director_mode: Option<String>,
    /// 单聊生成前先跑一拍导演，产出 BeatContract；默认关闭。
    pub(super) beat_plan: bool,
    /// 自动摘要触发比例；到窗口的这个比例就压缩。
    pub(super) summary_trigger_ratio: f32,
    /// 压缩后保留的最近原文比例。
    pub(super) summary_keep_ratio: f32,
    /// 上次压缩后至少新增窗口的这个比例，才再次压缩。
    pub(super) summary_min_new_ratio: f32,
    /// 允许跨域调用 API 的前端来源，可重复。空表示只认同源页面。
    pub(super) cors_origin: Vec<String>,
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

pub(super) fn parse_args() -> anyhow::Result<Args> {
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
