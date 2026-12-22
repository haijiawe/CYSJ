//! 契约层：HTTP/SSE 的请求与响应形状。
//!
//! 单独成 crate 的原因：前端和别的 Rust 项目都能只依赖这一层，不用把
//! store / llm 的实现拖进去。前端目前是原生 JS（`web/assets`，无构建步骤），
//! 不是 React；后续打开 `ts-rs` feature 可生成 `web/assets/contracts.d.ts`。
//!
//! 边界：这里放的是**跨端稳定、值得在编译期钉死**的形状——请求体、SSE 事件、
//! 各种写入类响应、设置与实际能力清单。`dimworld-api` 里原本 54 个 handler 直接
//! 返回 `serde_json::Value`，现在只剩两个上下文预览（调试接口，`stats` 跟着
//! 提示词分段策略走）。
//!
//! 仍然透传 `Value` 的只有两类：聊天 `header`、书签这类原样数据和插件侧
//! schema（`dimworld-ext` 的扩展摘要、token 账本的按模型分组）。硬包一层只会把
//! 兼容性搞坏。

use dimworld_domain::{
    ActorBelief, CharacterCard, ChatSettings, InstructSettings, MemoryHit, MemoryRecord,
    MemoryScope, PromptSection, RelationshipChange, SceneState,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterSummary {
    pub id: String,
    pub name: String,
    pub avatar_url: String,
    pub tags: Vec<String>,
    pub creator: String,
    /// 是否真的有 PNG 头像；JSON 卡没有头像时前端回退到首字圆牌。
    #[serde(default)]
    pub has_avatar: bool,
    /// 是否有用户上传的侧车头像；用于决定“恢复默认”按钮是否显示。
    #[serde(default)]
    pub has_custom_avatar: bool,
    /// 角色卡音色；群聊里按发言者选择 TTS 音色，避免每次都要先打开角色卡。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    /// 第一张「主立绘」的访问地址；没有上传时不返回。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portrait_url: Option<String>,
    /// 第一张「三视图」的访问地址；没有上传时不返回。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turnaround_url: Option<String>,
}

impl From<&CharacterCard> for CharacterSummary {
    fn from(card: &CharacterCard) -> Self {
        Self {
            id: card.id.clone(),
            name: card.name.clone(),
            avatar_url: format!("api/characters/{}/avatar", card.id),
            tags: card.tags.clone(),
            creator: card.creator.clone(),
            has_avatar: false,
            has_custom_avatar: false,
            voice: card.voice.clone(),
            portrait_url: None,
            turnaround_url: None,
        }
    }
}

/// 角色立绘资产列表里的一项；`url` 直接指向图片字节接口。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CharacterAssetSummary {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub bytes: u64,
    pub updated_at_ms: u64,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterAssetsResponse {
    pub assets: Vec<CharacterAssetSummary>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GenerateMode {
    #[default]
    Normal,
    Regenerate,
    Continue,
    /// 沿用既有约定 `/impersonate`：AI 以玩家口吻代写下一句，结果只随 SSE done 回给
    /// 前端填进输入框，不落盘、不进聊天记录。
    Impersonate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenerateRequest {
    pub character_id: String,
    pub chat_id: String,
    #[serde(default)]
    pub user_input: String,
    #[serde(default)]
    pub mode: GenerateMode,
    /// 仅 `mode=regenerate` 使用：指定要重写的 assistant 消息下标。
    /// 缺省时沿用旧行为，重生成最后一条 assistant。
    #[serde(default)]
    pub regenerate_index: Option<usize>,
    /// 仅 `mode=impersonate` 使用：对应既有规则 `/impersonate <提示>` 的附加要求，
    /// 作为最后一条 system 控制提示注入。
    #[serde(default)]
    pub impersonate_instruction: Option<String>,
    #[serde(default)]
    pub author_note: Option<String>,
    /// 互动小说模式：输出仍落成一条普通 assistant 消息，但额外解析成
    /// 可持久化的场景/动作/对白/内心节拍，供前端按场景页排版。
    #[serde(default)]
    pub novel: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportResponse {
    pub id: String,
    pub name: String,
}

/// 群聊自由接话时，本轮被广播的演员。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneCastMember {
    pub id: String,
    pub name: String,
}

/// 旁白这一拍的镜头卡。它不是正文，只描述镜头选择和场面调度。
///
/// 字段全部可选：模型偶尔只写正文，前端仍按普通旁白渲染；但只要模型给出
/// 镜头，就按同一套字段落盘，避免把“景别/焦点/声音/光”写回散文里。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneCamera {
    /// detail / close / medium / wide；保留字符串，兼容模型自造的细分景别。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub shot: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub focus: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sound: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub light: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub movement: String,
}

impl SceneCamera {
    pub fn is_empty(&self) -> bool {
        self.shot.is_empty()
            && self.focus.is_empty()
            && self.sound.is_empty()
            && self.light.is_empty()
            && self.movement.is_empty()
    }
}

/// SSE 事件。`type` 字段用于前端分派，避免前端解析裸文本。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    Delta {
        text: String,
    },
    /// 上游 reasoning_content；前端单独展示，不写入聊天正文。
    Reasoning {
        text: String,
    },
    Done {
        text: String,
        message_count: usize,
        /// 本轮实际激活的世界书 UID；前端据此执行 automationId 快捷回复。
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        activated_world_info: Vec<u64>,
    },
    Error {
        message: String,
    },
    /// 自由接话开始：这几位演员收到了同一条玩家消息。
    SceneStart {
        cast: Vec<SceneCastMember>,
        /// 这一拍如果新生成了开场/转场旁白，放在演员之前显示。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        narrator: Option<String>,
    },
    /// 旁白在演员生成期间才写好；前端把它插到本轮用户消息之前。
    SceneNarration {
        text: String,
        /// 这一拍的镜头卡；旧版/纯文本旁白没有。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        camera: Option<SceneCamera>,
    },
    /// 另一条分线开始自行推进；前端在这里插一个地点分隔。
    SceneSideStart {
        location: String,
    },
    /// 某位演员开始生成；前端建立这一条草稿消息，不显示呼吸点动画。
    ActorStart {
        speaker_id: String,
        speaker_name: String,
        index: usize,
    },
    /// 某位演员已经生成的正文片段；前端直接追加到这条草稿里。
    ActorDelta {
        speaker_id: String,
        speaker_name: String,
        text: String,
    },
    /// 某位演员改口：用这段文本替换当前草稿，而不是追加。
    /// 空字符串表示先清空，随后继续发 `actor_delta`。
    ActorReplace {
        speaker_id: String,
        speaker_name: String,
        text: String,
    },
    /// 某位演员的上游 reasoning；前端单独显示为“思考过程”，不写入正文。
    ActorReasoning {
        speaker_id: String,
        speaker_name: String,
        text: String,
    },
    /// 某位演员已经落盘一条消息。
    ActorDone {
        speaker_id: String,
        speaker_name: String,
        text: String,
        message_count: usize,
        /// 这条消息在回谁；空表示对玩家或全场说。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_to: Option<String>,
        /// 如果这是一句只给某个人听的低声话，这里写目标名；空表示公开。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        aside_to: Option<String>,
        /// 这次发言的形态：full / reaction / nonverbal；空表示旧客户端未上报。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn_type: Option<String>,
        /// 这条发言属于哪个对话簇；同一轮公开回复共享 turn-N，
        /// 两人低声往返共享 aside-N-...。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<String>,
    },
    /// 某位演员这一拍主动选择不接话。前端用它清掉 typing。
    ActorPass {
        speaker_id: String,
        speaker_name: String,
    },
    /// 某位演员调用或落盘失败。和主动 pass 分开，前端必须让玩家看见；
    /// 不能再把上游错误伪装成“角色不想说话”。
    ActorError {
        speaker_id: String,
        speaker_name: String,
        message: String,
    },
    /// 一轮自由接话结束。`spoke` 是实际开口人数，`failed` 是调用失败人数。
    SceneDone {
        message_count: usize,
        spoke: usize,
        failed: usize,
    },
}

fn default_summary_trigger_ratio() -> f32 {
    0.70
}

fn default_summary_keep_ratio() -> f32 {
    0.15
}

fn default_summary_min_new_ratio() -> f32 {
    0.25
}

/// 未校准的估算乘子：1.0 等价于旧的字符估算口径。
fn default_estimate_scale() -> f32 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerInfo {
    pub model: String,
    pub data_dir: String,
    pub api_base: String,
    pub max_context: usize,
    /// 自动摘要触发比例。
    #[serde(default = "default_summary_trigger_ratio")]
    pub summary_trigger_ratio: f32,
    /// 压缩后保留的最近原文比例。
    #[serde(default = "default_summary_keep_ratio")]
    pub summary_keep_ratio: f32,
    /// 再次压缩所需的新增比例。
    #[serde(default = "default_summary_min_new_ratio")]
    pub summary_min_new_ratio: f32,
    /// `estimate` / `cl100k_base` / `o200k_base`
    pub tokenizer: String,
    pub tokenizer_exact: bool,
    /// 估算乘子（`tokenizer=estimate` 时才有意义）；1.0 表示还没校准过。
    #[serde(default = "default_estimate_scale")]
    pub estimate_scale: f32,
    /// 已积累的校准样本数：0 表示从未拿到过上游 usage。
    #[serde(default)]
    pub tokenizer_samples: u64,
    /// 语义召回实际使用的向量来源：`openai` / `hash`（本地哈希兜底，非真实语义）/ `none`。
    #[serde(default)]
    pub embedding_provider: String,
    /// 当前 embedding 模型名（`embedding_provider=openai` 时有意义）。
    #[serde(default)]
    pub embedding_model: String,
}

/// `/api/health` 的响应。探活脚本只认这两个字段，别往里加必填项。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Health {
    pub ok: bool,
    pub service: String,
}

/// 一个会话的向量索引状态。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorStatus {
    pub entries: usize,
    pub model: String,
    /// 有没有配嵌入服务；没配时索引只能靠本地哈希向量，语义检索会退化。
    pub embedding_configured: bool,
}

/// 故事内时间轴上连续的一段。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineDay {
    /// 故事内第几天，可带小数。
    pub day: f64,
    pub from: usize,
    pub to: usize,
    pub count: usize,
    /// 段首消息的前 40 个字，给前端列表用。
    pub preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineResponse {
    pub character_id: String,
    pub chat_id: String,
    /// 最后一条带时间标记的消息是哪天；一条都没有时为 null。
    pub current_day: Option<f64>,
    pub total: usize,
    pub days: Vec<TimelineDay>,
}

// ---------------------------------------------------------------------------
// 写入类响应
//
// 这些结构原来都是 `json!({...})`，字段拼错了编译器不会管，前端改一行、
// 后端改一行就悄悄漂移。定成结构体以后，前端对照 `docs/openapi.yaml`、
// Rust 侧对照这里，两边都有落点。
//
// 仍然留 `serde_json::Value` 的地方只有两类：一是聊天 header 这类原样数据，
// 书签），二是随算法演进的中间结果（提示词统计、检索命中项）。这两类硬包
// 只会把兼容性搞坏，不是欠债。
// ---------------------------------------------------------------------------

/// 只有成功标记的响应。失败一律是 4xx/5xx + `{"error": "..."}`。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct OkResponse {
    pub ok: bool,
}

impl Default for OkResponse {
    fn default() -> Self {
        Self { ok: true }
    }
}

/// 保存会话正文后的响应；`messages` 是落盘后的条数。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatWriteResponse {
    pub ok: bool,
    pub messages: usize,
}

/// 新建会话后的响应；`messages` 是开场白写进去之后的条数。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatedChatResponse {
    pub ok: bool,
    pub chat_id: String,
    pub messages: usize,
}

/// 改名一类「只是换了个 id」的响应。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatIdResponse {
    pub ok: bool,
    pub chat_id: String,
}

/// 分支会话：除新 id 外还回源会话与分叉点，前端据此跳转。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BranchChatResponse {
    pub ok: bool,
    pub chat_id: String,
    pub source_chat: String,
    pub message_index: usize,
}

/// 批量写入（快捷回复、正则、人格）之后的条数。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CountResponse {
    pub ok: bool,
    pub count: usize,
}

/// 新建世界书；`name` 是 `safe_id` 清洗后的文件名，可能和请求里的名字不同。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldCreatedResponse {
    pub ok: bool,
    pub name: String,
    pub entries: usize,
}

/// 覆盖保存世界书。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldSavedResponse {
    pub ok: bool,
    pub entries: usize,
}

/// 一次导入多张角色卡的结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterImportResponse {
    pub imported: Vec<ImportResponse>,
    pub count: usize,
}

/// 单聊向量索引重建。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorIndexResponse {
    pub ok: bool,
    pub entries: usize,
    pub model: String,
}

/// 群聊向量索引重建，多一个参与索引的消息条数。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupVectorIndexResponse {
    pub entries: usize,
    pub model: String,
    pub indexed_messages: usize,
}

/// 群聊向量索引的当前状态。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorIndexState {
    pub entries: usize,
    pub model: String,
}

/// 一条向量检索命中。`services::VectorHit` 是内部形状，这里独立钉一份，
/// 避免前端跟着 services 的重构走。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorHitSummary {
    pub id: String,
    pub text: String,
    pub score: f32,
    /// 索引时写入的元数据，原样返回。
    pub metadata: serde_json::Value,
}

/// 向量检索结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorHitsResponse {
    pub hits: Vec<VectorHitSummary>,
}

/// 书签列表。书签存在聊天 header 里，原样返回。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookmarksResponse {
    pub bookmarks: Vec<serde_json::Value>,
}

/// 单聊/群聊共用的场景状态与角色认知。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChatStateResponse {
    #[serde(default)]
    pub scene: SceneState,
    #[serde(default)]
    pub beliefs: Vec<ActorBelief>,
    /// 只读：这一场的因果链快照，供后台“场景状态”页展示与排查。
    #[serde(default)]
    pub causal: Vec<serde_json::Value>,
    /// 只读：没有开口的角色在这一拍暗中做了什么；只给本人提示词使用。
    #[serde(default)]
    pub offscreen: Vec<serde_json::Value>,
    /// 只读：角色当前计划，来自导演暗线沉淀，供后台时间线展示。
    #[serde(default)]
    pub plans: Vec<serde_json::Value>,
    /// 只读：最近的角色关系变化（谁对谁、信任从多少到多少、来源）。
    #[serde(default)]
    pub relationship_log: Vec<RelationshipChange>,
}

/// 写入整份场景状态。`scene`/`beliefs` 都是全量替换，不做增量合并。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChatStateUpdate {
    #[serde(default)]
    pub scene: SceneState,
    #[serde(default)]
    pub beliefs: Vec<ActorBelief>,
}

/// 一条一致性问题：严重级别、机器可读 code、中文说明与证据。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsistencyIssue {
    pub code: String,
    /// `error` / `warning` / `info`。
    pub severity: String,
    pub message: String,
    #[serde(default)]
    pub evidence: serde_json::Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConsistencyCounts {
    pub error: usize,
    pub warning: usize,
    pub info: usize,
    pub total: usize,
}

/// 创作者一致性检查结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsistencyCheckResponse {
    pub ok: bool,
    pub checked: serde_json::Value,
    pub counts: ConsistencyCounts,
    pub issues: Vec<ConsistencyIssue>,
}

/// 一份备份的概要。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupSummary {
    pub id: String,
    pub label: String,
    pub created_at_ms: u64,
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupListResponse {
    pub backups: Vec<BackupSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupResponse {
    pub backup: BackupSummary,
}

/// 从备份恢复；`safety_backup` 是恢复前自动打的那份，失败时可以退回去。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreBackupResponse {
    pub ok: bool,
    pub safety_backup: BackupSummary,
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_event_shape_is_stable() {
        let value = serde_json::to_value(StreamEvent::Delta { text: "hi".into() }).unwrap();
        assert_eq!(value["type"], "delta");
        assert_eq!(value["text"], "hi");
    }

    #[test]
    fn write_responses_keep_their_keys() {
        assert_eq!(
            serde_json::to_string(&OkResponse::default()).unwrap(),
            r#"{"ok":true}"#
        );
        let value = serde_json::to_value(ChatWriteResponse {
            ok: true,
            messages: 3,
        })
        .unwrap();
        assert_eq!(value["messages"], 3);
        assert_eq!(value["ok"], true);
    }
}
