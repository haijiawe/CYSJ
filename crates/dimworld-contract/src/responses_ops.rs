//! 记忆、设置、媒体、扩展与服务商相关响应 DTO。

use super::*;

/// 某一层记忆的记录列表。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryListResponse {
    pub scope: MemoryScope,
    /// 这一层的归属键，前端拿它做缓存分区。
    pub owner: String,
    pub records: Vec<MemoryRecord>,
}

/// 新建或更新单条记忆。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryRecordResponse {
    pub record: MemoryRecord,
}

/// 记忆图谱的节点：中心角色、实体，或一条记忆。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryGraphNode {
    pub id: String,
    pub label: String,
    /// character / user / relationship / task / item / event / state / fact
    pub kind: String,
    pub detail: String,
    pub importance: u8,
    /// 对应记忆记录 id；中心角色和实体节点为空。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryGraphEdge {
    pub source: String,
    pub target: String,
    pub label: String,
    pub kind: String,
}

/// 按作用域聚合的关系/任务/物品/事件图。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryGraphResponse {
    pub scope: MemoryScope,
    pub owner: String,
    pub nodes: Vec<MemoryGraphNode>,
    pub edges: Vec<MemoryGraphEdge>,
    pub counts: std::collections::BTreeMap<String, usize>,
}

/// 手动摘要的结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SummarizeResponse {
    pub summary: String,
    pub covered_messages: usize,
    pub total_messages: usize,
    pub keep_recent: usize,
}

/// 群聊摘要，比单聊多一条落盘后的记忆记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupSummarizeResponse {
    pub summary: String,
    pub covered_messages: usize,
    pub total_messages: usize,
    pub keep_recent: usize,
    pub memory: Option<MemoryRecord>,
}

/// 抽取事实的结果。`facts` 的字段定义在 `dimworld-core::ExtractedFact`，
/// core 不进契约层（会把 engine 拖进前端依赖），所以这里只钉住外层。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractMemoryResponse {
    pub facts: Vec<serde_json::Value>,
    pub records: Vec<MemoryRecord>,
    pub count: usize,
    pub transcript_messages: usize,
}

/// 一个提示词段的展示信息。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptSectionInfo {
    pub id: String,
    pub label: String,
}

/// 后端侧配置了哪些能力。前端据此决定要不要显示 TTS、生图、语义检索入口。
///
/// 三个 `*_model` / `*_voice` 是空串表示「没配」，和 CLI 参数的默认值一致，
/// 不改成 `Option`——那会让前端多一层判空。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceFlags {
    pub tts: bool,
    pub asr: bool,
    /// 是否支持 `/api/asr/stream` 的实时 PCM 推流。
    pub streaming_asr: bool,
    pub image: bool,
    /// 本地 Intel 文生图是否已通过 AIPC 门槛并注册。
    #[serde(default)]
    pub image_local: bool,
    /// 云端 OpenAI 兼容图像端口是否已配置。
    #[serde(default)]
    pub image_cloud: bool,
    /// 云端是否为免 Key 的免费后端（Pollinations FLUX）。
    #[serde(default)]
    pub image_free: bool,
    /// `auto` / `local` / `cloud`；`auto` 优先本地、失败回退云端。
    #[serde(default)]
    pub image_default: String,
    pub embedding: bool,
    pub embedding_model: String,
    pub tts_voice: String,
    pub image_model: String,
}

/// `/api/settings` 的响应。它是前端启动时第一个要读的东西，字段名改动
/// 会直接炸工作台，所以全部钉死。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsResponse {
    pub model: String,
    pub api_base: String,
    pub max_context: usize,
    pub reserved_tokens: usize,
    pub scan_depth: usize,
    pub world_info_budget_ratio: f32,
    /// 世界书预算绝对上限（token）；0 表示不封顶。
    #[serde(default)]
    pub world_info_budget_cap: usize,
    /// 是否每次生成重掷概率条目。
    #[serde(default)]
    pub world_info_random_each_generation: bool,
    pub tokenizer: String,
    pub tokenizer_exact: bool,
    /// 估算乘子；`tokenizer=estimate` 时表示"实测/估算"的当前取值。
    #[serde(default = "default_estimate_scale")]
    pub estimate_scale: f32,
    pub recursive_world_info: bool,
    pub max_recursion_steps: usize,
    pub world_info_min_activations: usize,
    pub world_info_min_activations_depth_max: usize,
    pub world_info_group_scoring: bool,
    pub daily_token_limit: Option<u64>,
    /// 每令牌每分钟请求上限；null 表示不限。
    #[serde(default)]
    pub rate_limit_per_minute: Option<u32>,
    pub prompt_order: Vec<PromptSection>,
    pub prompt_sections: Vec<PromptSectionInfo>,
    pub instruct: InstructSettings,
    /// 新会话的默认设置，前端拿它填表单。
    pub defaults: ChatSettings,
    pub provider: String,
    pub services: ServiceFlags,
    /// 扩展清单的形状由 `dimworld-ext`（插件自己的 schema）决定，这里原样透传。
    pub extensions: serde_json::Value,
}

/// 群专用开场白的一个候选。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupGreetingItem {
    pub member_id: String,
    pub member_name: String,
    pub text: String,
    /// 在该成员 `group_only_greetings` 里的下标；回退到 `first_mes` 时是 0。
    pub index: usize,
    /// `group` = 群专用开场白，`first_mes` = 成员首条问候。
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupGreetingsResponse {
    pub items: Vec<GroupGreetingItem>,
}

/// TTS 合成结果。`url` 是服务自身托管的相对路径。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtsResponse {
    pub url: String,
    pub mime: String,
    pub bytes: usize,
}

/// 语音转写结果。`language` 回显请求语言；模型自动检测时保持原值。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsrResponse {
    pub text: String,
    pub language: String,
    pub bytes: usize,
}

/// 翻译结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranslateResponse {
    pub text: String,
    pub target_language: String,
}

/// 生图结果。`remote=false` 表示图存在本地 `media/images`，`remote=true`
/// 表示上游直接给了 URL。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageResponse {
    /// 上游直接给 URL 时才有；本地落盘的那支填的是相对路径。
    pub url: Option<String>,
    pub remote: bool,
    /// 实际出图后端：`local` / `cloud`；旧客户端可忽略。
    #[serde(default)]
    pub backend: Option<String>,
    pub revised_prompt: Option<String>,
}

/// token 用量。`summary` 由 store 的账本算出（按模型分组），形状随账本演进而
/// 不属于契约层，原样透传。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageResponse {
    pub utc_day_index: u64,
    pub summary: serde_json::Value,
    pub daily_token_limit: Option<u64>,
    pub remaining_tokens: Option<u64>,
}

/// 某一层记忆的统计。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryScopeSummary {
    pub scope: MemoryScope,
    pub owner: String,
    pub label: String,
    pub count: usize,
    pub tokens: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryOverviewResponse {
    pub scopes: Vec<MemoryScopeSummary>,
}

/// 按关键词召回的结果。`hits` 里带分数和理由，前端直接展示。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecallResponse {
    pub scope: MemoryScope,
    pub hits: Vec<MemoryHit>,
}

/// 扩展的作用面。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionScope {
    Backend,
    Frontend,
    Both,
}

/// 扩展清单里的一项。字段和 `dimworld_ext::ExtensionManifest` 一一对应，
/// 但独立钉一份：插件侧的清单可以加字段，不该直接改变前端契约。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionInfo {
    pub id: String,
    pub label: String,
    pub description: String,
    pub scope: ExtensionScope,
    pub endpoints: Vec<String>,
    pub enabled: bool,
    /// 内置扩展不能删，只能开关。
    pub builtin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionsResponse {
    pub extensions: Vec<ExtensionInfo>,
    /// 计数摘要由 `dimworld-ext` 自己算，属于插件侧 schema，原样透传。
    pub summary: serde_json::Value,
}

/// 一个可选厂商。`default_base_url` / `default_model` 是默认值，用户可覆盖。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderSummary {
    pub id: String,
    pub label: String,
    pub protocol: String,
    pub default_base_url: String,
    pub default_model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProvidersResponse {
    pub current: String,
    pub current_label: String,
    pub catalog: Vec<ProviderSummary>,
    pub note: String,
}
