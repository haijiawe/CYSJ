// 从 lib.rs 拆出：输入/输出结构、token 计数与校准、上下文窗口。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

/// 世界书计时的扫描位置。`current_len` 是算上本轮待发送用户消息后的条数，
/// `after_len` 是回复落盘后的条数；只有真正提交成功才用它推进 sticky/cooldown。
#[derive(Debug, Clone, Copy, Default)]
pub struct WorldInfoTiming {
    pub current_len: usize,
    pub after_len: usize,
}

/// token 计数方式。`estimate` 是原来的字符估算，另外两种是 OpenAI 真实 BPE。
/// 精确计数只对匹配这些编码的模型成立；其他模型需要显式选择或回退估算。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum TokenizerKind {
    Estimate,
    Cl100k,
    #[default]
    O200k,
}

impl TokenizerKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Estimate => "estimate",
            Self::Cl100k => "cl100k_base",
            Self::O200k => "o200k_base",
        }
    }

    pub fn is_exact(self) -> bool {
        !matches!(self, Self::Estimate)
    }

    /// 从模型名推断 OpenAI 编码；无法确定的模型保留估算，避免假装精确。
    pub fn detect(model: &str) -> Self {
        let model = model.to_ascii_lowercase();
        if model.contains("gpt-4o")
            || model.contains("gpt-4.1")
            || model.contains("gpt-5")
            || model.starts_with("o1")
            || model.starts_with("o3")
            || model.starts_with("o4")
            || model.contains("gpt-oss")
        {
            Self::O200k
        } else if model.contains("gpt-3.5")
            || model.contains("gpt-4")
            || model.contains("text-embedding")
        {
            Self::Cl100k
        } else {
            Self::Estimate
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "estimate" | "chars" => Some(Self::Estimate),
            "cl100k" | "cl100k_base" => Some(Self::Cl100k),
            "o200k" | "o200k_base" => Some(Self::O200k),
            _ => None,
        }
    }
}

/// 时钟快照。编译器保持纯函数，不直接读系统时间；由 core 在构建上下文时填入。
/// 字段预格式化，避免 prompt crate 依赖时区库。
#[derive(Debug, Clone, Default)]
pub struct MacroTime {
    pub time: String,
    pub date: String,
    pub weekday: String,
    pub isotime: String,
    pub isodate: String,
}

/// 预算与扫描参数。独立于预设，方便不同模型切换。
#[derive(Debug, Clone)]
pub struct PromptSettings {
    pub max_context: usize,
    pub reserved_tokens: usize,
    pub world_info_budget_ratio: f32,
    /// 世界书预算的绝对上限（token）；0 表示只按比例，不封顶。
    /// 大窗口下 25% 可能是十几万 token，一本大书会把历史挤掉，所以留一个硬顶。
    pub world_info_budget_cap: usize,
    /// 概率条目的随机种子偏移。0 = 固定种子（同轮可复现）；非 0 = 每次生成重 roll。
    pub world_info_roll_nonce: u64,
    pub scan_depth: usize,
    pub tokenizer: TokenizerKind,
    /// 估算乘子（见 `TokenizerCalibration`）；1.0 表示未校准。
    pub estimate_scale: f32,
    pub recursive_world_info: bool,
    pub max_recursion_steps: usize,
    /// 大于 0 时，首次扫描激活数不足就逐步加深聊天窗口重扫，直到达到该数量或深度上限。
    pub min_activations: usize,
    /// 最小激活加深的绝对深度上限；0 表示可以一直加深到整段聊天。
    pub min_activations_depth_max: usize,
    pub use_group_scoring: bool,
    /// 提示词区块顺序；空时回落到默认主链。
    pub prompt_order: Vec<PromptSection>,
    /// Instruct 包装；`enabled=false` 时不改变正文。
    pub instruct: InstructSettings,
    /// 聊天的世界书计时快照；空表示旧聊天或没有计时条目。
    pub timed_world_info: TimedWorldInfo,
    /// 本轮扫描位置；context 预览只读，不写回。
    pub world_info_timing: WorldInfoTiming,
    /// 生成时刻；`{{time}}` / `{{date}}` 等宏使用。
    pub now: MacroTime,
    /// 自定义提示词条目；空列表等于关闭 Prompt Manager 扩展。
    pub custom_prompts: Vec<CustomPrompt>,
    /// 变量宏容器：chat 是本地变量，global 是全局变量。
    pub variables: VariableStore,
    /// 当前模型名，供 `{{model}}` 使用。
    pub model: String,
    /// 本轮生成类型：normal / continue / regenerate / swipe / quiet。
    /// 只给 `{{lastGenerationType}}` 用；空串按 `normal` 处理。
    pub generation_type: String,
    /// 距最近一次用户发言的可读时长（如「5 分钟」）；算不出来时为空。
    pub idle_duration: String,
    /// 群聊名；单聊为空。`{{group}}` / `{{groupNotMuted}}` 使用。
    pub group_name: String,
    /// 群成员名（不含当前发言者）；`{{notChar}}` 使用。
    pub group_members: Vec<String>,
    /// 未被静音的群成员名；`{{groupNotMuted}}` 使用。
    pub group_not_muted: Vec<String>,
    /// 当前发言者之外的全部成员名；`{{notChar}}` 使用。
    pub not_char: Vec<String>,
    /// 额外深度提示；群聊 APPEND 模式汇总全体成员 depth prompt 时使用。
    pub extra_depth_prompts: Vec<DepthPrompt>,
    /// API 层语义召回预先命中的世界书 UID；这些条目即使没有关键词也强制激活。
    pub vectorized_world_info: Vec<u64>,
    /// `target = world_info` 的正则规则：只在拼提示词时替换条目正文，不改条目本身。
    pub world_info_regex_rules: Vec<RegexRule>,
}

impl Default for PromptSettings {
    fn default() -> Self {
        Self {
            max_context: 327_680,
            reserved_tokens: 512,
            world_info_budget_ratio: 0.25,
            world_info_budget_cap: 0,
            world_info_roll_nonce: 0,
            scan_depth: 2,
            tokenizer: TokenizerKind::O200k,
            estimate_scale: 1.0,
            recursive_world_info: false,
            max_recursion_steps: 3,
            min_activations: 0,
            min_activations_depth_max: 0,
            use_group_scoring: true,
            prompt_order: DEFAULT_PROMPT_ORDER.to_vec(),
            instruct: InstructSettings::default(),
            timed_world_info: TimedWorldInfo::default(),
            world_info_timing: WorldInfoTiming::default(),
            now: MacroTime::default(),
            custom_prompts: Vec::new(),
            variables: VariableStore::default(),
            model: String::new(),
            generation_type: String::new(),
            idle_duration: String::new(),
            group_name: String::new(),
            group_members: Vec::new(),
            group_not_muted: Vec::new(),
            not_char: Vec::new(),
            extra_depth_prompts: Vec::new(),
            vectorized_world_info: Vec::new(),
            world_info_regex_rules: Vec::new(),
        }
    }
}

/// 输入全部用引用，避免 compile 时复制大对象。
pub struct PromptInput<'a> {
    pub character: &'a CharacterCard,
    pub persona_name: &'a str,
    /// 用户 persona 描述。默认作为 system 放在角色描述之前。
    pub persona_description: &'a str,
    pub chat: &'a [ChatMessage],
    pub world_info: &'a [WorldInfoEntry],
    pub preset: &'a GenerationConfig,
    pub user_input: &'a str,
    pub author_note: Option<&'a str>,
    pub author_note_depth: usize,
    /// 作者注间隔；1=每轮，0=关闭，N=每 N 条。
    pub author_note_interval: usize,
    /// 0=剧情内 1=聊天深度 2=主提示词前。
    pub author_note_position: i64,
    /// 0=system 1=user 2=assistant。
    pub author_note_role: i64,
    pub settings: PromptSettings,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct WorldInfoExtra<'a> {
    pub(crate) persona_description: &'a str,
    pub(crate) character_description: &'a str,
    pub(crate) character_personality: &'a str,
    pub(crate) character_depth_prompt: &'a str,
    pub(crate) scenario: &'a str,
    pub(crate) creator_notes: &'a str,
}

impl<'a> WorldInfoExtra<'a> {
    pub(crate) fn from_input(input: &'a PromptInput<'a>) -> Self {
        Self {
            persona_description: input.persona_description,
            character_description: &input.character.description,
            character_personality: &input.character.personality,
            character_depth_prompt: input
                .character
                .depth_prompt
                .as_ref()
                .map(|prompt| prompt.prompt.as_str())
                .unwrap_or(""),
            scenario: &input.character.scenario,
            creator_notes: &input.character.creator_notes,
        }
    }

    pub(crate) fn for_entry(&self, entry: &WorldInfoEntry) -> String {
        let mut out = String::new();
        if entry.match_persona_description && !self.persona_description.trim().is_empty() {
            out.push_str(self.persona_description);
            out.push('\n');
        }
        if entry.match_character_description && !self.character_description.trim().is_empty() {
            out.push_str(self.character_description);
            out.push('\n');
        }
        if entry.match_character_personality && !self.character_personality.trim().is_empty() {
            out.push_str(self.character_personality);
            out.push('\n');
        }
        if entry.match_character_depth_prompt && !self.character_depth_prompt.trim().is_empty() {
            out.push_str(self.character_depth_prompt);
            out.push('\n');
        }
        if entry.match_scenario && !self.scenario.trim().is_empty() {
            out.push_str(self.scenario);
            out.push('\n');
        }
        if entry.match_creator_notes && !self.creator_notes.trim().is_empty() {
            out.push_str(self.creator_notes);
            out.push('\n');
        }
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PromptMessage {
    /// system / user / assistant
    pub role: String,
    pub content: String,
    /// 仅示例对话使用：example_user / example_assistant。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl PromptMessage {
    pub(crate) fn new(role: &str, content: impl Into<String>) -> Self {
        Self {
            role: role.to_string(),
            content: content.into(),
            name: None,
        }
    }

    pub(crate) fn named(role: &str, name: &str, content: impl Into<String>) -> Self {
        Self {
            role: role.to_string(),
            content: content.into(),
            name: Some(name.to_string()),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PromptStats {
    pub total_tokens: usize,
    pub system_tokens: usize,
    pub world_info_tokens: usize,
    pub memory_tokens: usize,
    pub example_tokens: usize,
    /// 因预算不足被整段丢弃的示例对话块数（按 `<START>` 分块）。
    #[serde(default)]
    pub examples_trimmed: usize,
    pub history_tokens: usize,
    pub history_messages: usize,
    pub dropped_history: usize,
    /// `estimate` / `cl100k_base` / `o200k_base`
    pub tokenizer: String,
    pub exact_tokens: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptPlan {
    pub messages: Vec<PromptMessage>,
    pub stats: PromptStats,
    pub activated_world_info: Vec<u64>,
    pub budget_tokens: usize,
    /// 本轮编译后的计时快照；生成成功时由 API 写回聊天 header。
    pub timed_world_info: TimedWorldInfo,
    /// 变量宏执行后的本地/全局变量；本地写回聊天，全局写回 variables.json。
    pub variables: VariableStore,
}

/// 粗略 token 估算：ASCII 约 0.28 token/字符，CJK 约 1 token/字符。
/// 这是未知模型的安全回退，不替代模型自带 tokenizer。
pub fn estimate_tokens(text: &str) -> usize {
    let mut acc = 0.0f32;
    for ch in text.chars() {
        acc += if ch.is_ascii() { 0.28 } else { 1.0 };
    }
    acc.ceil() as usize
}

/// 当前提示词使用的计数入口。`estimate` 保持旧口径；另外两种走真实 BPE。
pub fn count_tokens(text: &str, tokenizer: TokenizerKind) -> usize {
    match tokenizer {
        TokenizerKind::Estimate => estimate_tokens(text),
        TokenizerKind::Cl100k => {
            tiktoken_rs::cl100k_base_singleton().count_with_special_tokens(text)
        }
        TokenizerKind::O200k => tiktoken_rs::o200k_base_singleton().count_with_special_tokens(text),
    }
}

/// `estimate_tokens` 的校准版本：`scale` 是"实测 tokens / 估算 tokens"的乘子。
/// `scale = 1.0` 与 `estimate_tokens` 逐位一致，所以没校准过的模型行为不变。
pub fn estimate_tokens_scaled(text: &str, scale: f32) -> usize {
    let base = estimate_tokens(text);
    if !scale.is_finite() || (scale - 1.0).abs() < f32::EPSILON {
        return base;
    }
    ((base as f32) * scale).round().max(1.0) as usize
}

/// 统一计数入口：精确编码不看 `scale`（它本来就是准的），估算按 `scale` 纠偏。
pub fn count_tokens_scaled(text: &str, tokenizer: TokenizerKind, scale: f32) -> usize {
    match tokenizer {
        TokenizerKind::Estimate => estimate_tokens_scaled(text, scale),
        exact => count_tokens(text, exact),
    }
}

/// 校准结果的落盘文件名（相对数据目录）；CLI 与 API 共用同一份。
pub const CALIBRATION_FILE: &str = "tokenizer-calibration.json";

/// 认不出模型族时的保守窗口。宁可提前摘要，也不要让预算永不触发。
pub const FALLBACK_CONTEXT_WINDOW: usize = 131_072;

/// 估算比例的在线校准。
/// 上游返回的 `usage.prompt_tokens` 是这一轮 prompt 的真实 token 数，除以我们自己
/// 的估算值就是这台模型的偏差；EWMA 收住抖动，落盘后下次启动生效。
/// 只对同名模型生效——换模型等于换分词器，历史样本没有参考价值。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenizerCalibration {
    pub model: String,
    pub scale: f32,
    pub samples: u64,
}

impl Default for TokenizerCalibration {
    fn default() -> Self {
        Self {
            model: String::new(),
            scale: 1.0,
            samples: 0,
        }
    }
}

impl TokenizerCalibration {
    /// 单次样本区间：超出多半是缓存命中或上游塞了额外内容，别让它带偏乘子。
    const SAMPLE_MIN: f32 = 0.5;
    const SAMPLE_MAX: f32 = 2.0;
    const MIN_SCALE: f32 = 0.25;
    const MAX_SCALE: f32 = 6.0;
    /// 太短的 prompt 里固定开销占比高，样本噪声大，不参与校准。
    const MIN_ESTIMATE: usize = 64;
    const ALPHA: f32 = 0.2;

    pub fn for_model(model: &str) -> Self {
        Self {
            model: model.to_string(),
            ..Self::default()
        }
    }

    /// 可直接用的乘子；文件被改坏时回落到 1.0，不让脏数据把预算放大。
    pub fn scale(&self) -> f32 {
        if self.scale.is_finite() {
            self.scale.clamp(Self::MIN_SCALE, Self::MAX_SCALE)
        } else {
            1.0
        }
    }

    /// 记一次观测；返回是否真的更新（样本不合格时不更新）。
    pub fn observe(&mut self, estimated: usize, actual: usize) -> bool {
        if estimated < Self::MIN_ESTIMATE || actual == 0 {
            return false;
        }
        let ratio = (actual as f32 / estimated as f32).clamp(Self::SAMPLE_MIN, Self::SAMPLE_MAX);
        let next = if self.samples == 0 {
            ratio
        } else {
            self.scale * (1.0 - Self::ALPHA) + ratio * Self::ALPHA
        };
        self.scale = next.clamp(Self::MIN_SCALE, Self::MAX_SCALE);
        self.samples = self.samples.saturating_add(1);
        true
    }
}

/// 已知模型族的上下文窗口。返回 `None` 表示"不知道"，调用方必须用保守回退：
/// 估小只是提前摘要，估大会让预算永不触发、直接撞上游 400 并丢掉整轮生成。
pub fn context_window_hint(model: &str) -> Option<usize> {
    let model = model.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| model.contains(needle));
    if has(&["gemini"]) {
        return Some(1_048_576);
    }
    if has(&["claude"]) {
        return Some(200_000);
    }
    if model.starts_with("o1")
        || model.starts_with("o3")
        || model.starts_with("o4")
        || has(&["gpt-5"])
    {
        return Some(200_000);
    }
    if has(&["gpt-4.1"]) {
        return Some(1_047_576);
    }
    if has(&["gpt-4o", "gpt-4-turbo", "gpt-4-1106", "gpt-4-0125"]) {
        return Some(128_000);
    }
    if has(&["gpt-3.5"]) {
        return Some(16_385);
    }
    if has(&["gpt-4"]) {
        return Some(8_192);
    }
    // 名字里自带 1m 的部署（qwen2.5-1m 之类）确实开到了百万级。
    if has(&["-1m", "_1m", "1m-"]) {
        return Some(1_000_000);
    }
    // 新一代 DeepSeek V4（含 v4.1-flash）公开目录里是百万级窗口；
    // 老的 v3 仍是 128K，不能再用一条 deepseek 规则把新模型也压回 128K。
    if has(&["deepseek-v4", "deepseekv4", "deepseek-4"]) {
        return Some(1_000_000);
    }
    if has(&[
        "deepseek", "qwen", "llama", "mistral", "glm", "kimi", "moonshot",
    ]) {
        return Some(128_000);
    }
    None
}
