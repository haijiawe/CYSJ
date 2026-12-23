//! HTTP 响应、状态摘要与 SSE 之外的契约 DTO。

use super::*;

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

#[path = "responses_ops.rs"]
mod ops;
pub use ops::*;
