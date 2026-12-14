//! 提示词编译器。整个复刻项目的心脏：把角色卡 + 世界书 + 历史，编译成一次请求的 messages。
//!
//! 设计约束：
//! - 纯函数：不读文件、不发请求，可以用 golden 向量钉死语义；
//! - token 预算可用真实 BPE 计数（cl100k / o200k），未知模型回退字符估算；
//! - 默认顺序固定，但允许会话级 `prompt_order` 任意重排。

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use dimworld_domain::{
    CharacterCard, ChatMessage, CustomPrompt, DEFAULT_PROMPT_ORDER, DepthPrompt, GenerationPreset,
    InstructSettings, LEGACY_DEFAULT_PROMPT_ORDER, PromptPosition, PromptSection, TimedWorldInfo,
    VariableStore, WorldInfoEntry,
};
use serde::{Deserialize, Serialize};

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
}

impl Default for PromptSettings {
    fn default() -> Self {
        Self {
            max_context: 327_680,
            reserved_tokens: 512,
            world_info_budget_ratio: 0.25,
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
            group_name: String::new(),
            group_members: Vec::new(),
            group_not_muted: Vec::new(),
            not_char: Vec::new(),
            extra_depth_prompts: Vec::new(),
            vectorized_world_info: Vec::new(),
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
    pub preset: &'a GenerationPreset,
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
struct WorldInfoExtra<'a> {
    persona_description: &'a str,
    character_description: &'a str,
    character_personality: &'a str,
    character_depth_prompt: &'a str,
    scenario: &'a str,
    creator_notes: &'a str,
}

impl<'a> WorldInfoExtra<'a> {
    fn from_input(input: &'a PromptInput<'a>) -> Self {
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

    fn for_entry(&self, entry: &WorldInfoEntry) -> String {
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
    fn new(role: &str, content: impl Into<String>) -> Self {
        Self {
            role: role.to_string(),
            content: content.into(),
            name: None,
        }
    }

    fn named(role: &str, name: &str, content: impl Into<String>) -> Self {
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
    if has(&[
        "deepseek", "qwen", "llama", "mistral", "glm", "kimi", "moonshot",
    ]) {
        return Some(128_000);
    }
    None
}

fn apply_macros(text: &str, char_name: &str, user_name: &str) -> String {
    // 角色卡来自 PNG，Windows 下可能是 CRLF；进提示词前统一成 LF。
    // 不统一会在逐字对比时每个换行多一个 `\r`，还会影响 token 估算。
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    normalized
        .replace("{{char}}", char_name)
        .replace("<BOT>", char_name)
        .replace("{{user}}", user_name)
        .replace("<USER>", user_name)
}

struct MacroContext<'a> {
    char_name: &'a str,
    user_name: &'a str,
    persona_description: &'a str,
    character: &'a CharacterCard,
    chat: &'a [ChatMessage],
    preset: &'a GenerationPreset,
    settings: &'a PromptSettings,
    user_input: &'a str,
    memory_summary: Option<&'a str>,
    world_before: &'a [String],
    world_after: &'a [String],
    anchor_before: &'a str,
    anchor_after: &'a str,
    mes_examples: &'a str,
    variables: Rc<RefCell<VariableStore>>,
}

fn macro_random_u64(label: &str) -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut hash = 0xcbf29ce484222325u64;
    for byte in label.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    splitmix64(hash ^ nanos ^ (label.len() as u64).wrapping_mul(0x9e3779b97f4a7c15))
}

fn macro_value(inner: &str, ctx: &MacroContext<'_>) -> Option<String> {
    let inner = inner.trim();
    if inner.is_empty() {
        return Some(String::new());
    }
    if inner.starts_with("//") || inner.trim_start().starts_with("comment") {
        return Some(String::new());
    }
    let mut split = inner.splitn(2, ':');
    let name = split.next().unwrap_or("").trim().to_ascii_lowercase();
    let rest = split.next().unwrap_or("").trim();
    // `{{random::A::B}}` 在第一个冒号处切开后会剩下 `:A::B`，先去掉分隔符
    // 留下的前导冒号，再按 `::` 拆参数。
    let rest = rest.strip_prefix(':').unwrap_or(rest);
    let args: Vec<&str> = if rest.is_empty() {
        Vec::new()
    } else if rest.contains("::") {
        rest.split("::").collect()
    } else {
        vec![rest]
    };
    let value = match name.as_str() {
        "char" => ctx.char_name.to_string(),
        "user" => ctx.user_name.to_string(),
        "persona" => ctx.persona_description.to_string(),
        "description" | "chardescription" => ctx.character.description.clone(),
        "personality" | "charpersonality" => ctx.character.personality.clone(),
        "scenario" | "charscenario" => ctx.character.scenario.clone(),
        "chardepthprompt" => ctx
            .character
            .depth_prompt
            .as_ref()
            .map(|prompt| prompt.prompt.clone())
            .unwrap_or_default(),
        "charcreatornotes" => ctx.character.creator_notes.clone(),
        "charfirstmessage" => ctx.character.first_mes.clone(),
        "charversion" => ctx.character.character_version.clone(),
        "mesexamples" | "mes_examples" => ctx.character.mes_example.clone(),
        "mesexamplesraw" => ctx.mes_examples.to_string(),
        "wibefore" => ctx.world_before.join("\n"),
        "wiafter" => ctx.world_after.join("\n"),
        "anchorbefore" => ctx.anchor_before.to_string(),
        "anchorafter" => ctx.anchor_after.to_string(),
        "trim" => String::new(),
        "reverse" => args.to_vec().join("::").chars().rev().collect(),
        "group" => ctx.settings.group_name.clone(),
        "groupnotmuted" => ctx.settings.group_not_muted.join(", "),
        "notchar" => ctx.settings.not_char.join(", "),
        "model" => ctx.settings.model.clone(),
        "isMobile" | "ismobile" => "false".into(),
        "lastgenerationtype" => "normal".into(),
        "hasextension" => "false".into(),
        "firstdisplayedmessageid" | "firstincludedmessageid" => "0".into(),
        "original" => String::new(),
        "idleduration" | "timediff" => String::new(),
        "datetimeformat" | "datetimeformatdescription" => ctx.settings.now.isodate.clone(),
        // 变量宏：add/get/set/inc/dec/delete/has 及 key 版本。
        "getvar" => variable_get(rest, false, ctx),
        "getglobalvar" => variable_get(rest, true, ctx),
        "getvarkey" => variable_get_key(rest, false, ctx),
        "getglobalvarkey" => variable_get_key(rest, true, ctx),
        "setvar" => variable_set(rest, false, ctx),
        "setglobalvar" => variable_set(rest, true, ctx),
        "setvarkey" => variable_set_key(rest, false, ctx),
        "setglobalvarkey" => variable_set_key(rest, true, ctx),
        "addvar" => variable_add(rest, false, ctx),
        "addglobalvar" => variable_add(rest, true, ctx),
        "incvar" => variable_inc(rest, 1, false, ctx),
        "incglobalvar" => variable_inc(rest, 1, true, ctx),
        "decvar" => variable_inc(rest, -1, false, ctx),
        "decglobalvar" => variable_inc(rest, -1, true, ctx),
        "deletevar" => {
            ctx.variables.borrow_mut().delete_local(rest.trim());
            String::new()
        }
        "deleteglobalvar" | "delglobalvar" => {
            ctx.variables.borrow_mut().delete_global(rest.trim());
            String::new()
        }
        "hasvar" => ctx
            .variables
            .borrow()
            .local(rest.trim())
            .is_some()
            .to_string(),
        "hasglobalvar" => ctx
            .variables
            .borrow()
            .global(rest.trim())
            .is_some()
            .to_string(),
        "charprompt" => ctx
            .character
            .effective_system_prompt(&ctx.preset.system_prompt),
        "system" => ctx
            .character
            .effective_system_prompt(&ctx.preset.system_prompt),
        "charinstruction" => ctx
            .character
            .effective_post_history_instructions(&ctx.preset.post_history_instructions),
        "input" => ctx.user_input.to_string(),
        "lastmessage" => ctx
            .chat
            .iter()
            .rev()
            .find(|m| !m.is_system && !m.is_hidden() && !m.active_text().trim().is_empty())
            .map(|m| m.active_text().to_string())
            .unwrap_or_default(),
        "lastusermessage" => ctx
            .chat
            .iter()
            .rev()
            .find(|m| {
                m.is_user && !m.is_system && !m.is_hidden() && !m.active_text().trim().is_empty()
            })
            .map(|m| m.active_text().to_string())
            .unwrap_or_default(),
        "lastcharmessage" => ctx
            .chat
            .iter()
            .rev()
            .find(|m| {
                !m.is_user && !m.is_system && !m.is_hidden() && !m.active_text().trim().is_empty()
            })
            .map(|m| m.active_text().to_string())
            .unwrap_or_default(),
        "lastmessageid" => ctx.chat.len().saturating_sub(1).to_string(),
        "lastswipeid" => ctx
            .chat
            .last()
            .map(|m| m.swipes.len().max(1).to_string())
            .unwrap_or_default(),
        "currentswipeid" => ctx
            .chat
            .last()
            .map(|m| (m.swipe_id + 1).to_string())
            .unwrap_or_default(),
        "allchatrange" => {
            if ctx.chat.is_empty() {
                String::new()
            } else {
                format!("0-{}", ctx.chat.len() - 1)
            }
        }
        "maxprompt" | "maxprompttokens" => ctx.settings.max_context.to_string(),
        "maxcontext" | "maxcontexttokens" => ctx.settings.max_context.to_string(),
        "maxresponse" | "maxresponsetokens" => ctx.preset.max_tokens.max(0).to_string(),
        "memory" => ctx.memory_summary.unwrap_or("").to_string(),
        "time" => ctx.settings.now.time.clone(),
        "date" => ctx.settings.now.date.clone(),
        "weekday" => ctx.settings.now.weekday.clone(),
        "isotime" => ctx.settings.now.isotime.clone(),
        "isodate" => ctx.settings.now.isodate.clone(),
        "newline" => "\n".into(),
        "space" => " ".into(),
        "noop" => String::new(),
        "roll" => macro_roll(rest, ctx),
        "random" | "pick" => {
            let choices: Vec<&str> = args
                .iter()
                .flat_map(|part| part.split(','))
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect();
            if choices.is_empty() {
                String::new()
            } else {
                let seed = macro_random_u64(&format!("{}:{}", inner, ctx.user_input));
                choices[(seed as usize) % choices.len()].to_string()
            }
        }
        "if" => {
            let condition = args.first().copied().unwrap_or("").trim();
            let then_value = args.get(1).copied().unwrap_or("");
            let else_value = args.get(2).copied().unwrap_or("");
            let truthy = !condition.is_empty()
                && !matches!(
                    condition.to_ascii_lowercase().as_str(),
                    "0" | "false" | "no" | "off" | "null"
                );
            if truthy {
                then_value.to_string()
            } else {
                else_value.to_string()
            }
        }
        _ => return None,
    };
    Some(value)
}

fn macro_value_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Bool(flag) => flag.to_string(),
        serde_json::Value::Number(number) => number.to_string(),
        other => other.to_string(),
    }
}

fn variable_get(rest: &str, global: bool, ctx: &MacroContext<'_>) -> String {
    let name = rest.trim();
    let store = ctx.variables.borrow();
    let value = if global {
        store.global(name)
    } else {
        store.local(name)
    };
    value.map(macro_value_text).unwrap_or_default()
}

fn variable_get_key(rest: &str, global: bool, ctx: &MacroContext<'_>) -> String {
    let mut split = rest.splitn(2, "::");
    let name = split.next().unwrap_or("").trim();
    let key = split.next().unwrap_or("").trim();
    let store = ctx.variables.borrow();
    let value = if global {
        store.global_key(name, key)
    } else {
        store.local_key(name, key)
    };
    value.unwrap_or_default()
}

fn variable_set(rest: &str, global: bool, ctx: &MacroContext<'_>) -> String {
    let mut split = rest.splitn(2, "::");
    let name = split.next().unwrap_or("").trim();
    let value = split.next().unwrap_or("");
    if name.is_empty() {
        return String::new();
    }
    let parsed = serde_json::from_str::<serde_json::Value>(value)
        .ok()
        .filter(|value| !value.is_null())
        .unwrap_or_else(|| serde_json::Value::String(value.to_string()));
    let text = macro_value_text(&parsed);
    let mut store = ctx.variables.borrow_mut();
    if global {
        store.set_global(name, parsed);
    } else {
        store.set_local(name, parsed);
    }
    text
}

fn variable_set_key(rest: &str, global: bool, ctx: &MacroContext<'_>) -> String {
    let mut split = rest.splitn(3, "::");
    let name = split.next().unwrap_or("").trim();
    let key = split.next().unwrap_or("").trim();
    let value = split.next().unwrap_or("");
    if name.is_empty() || key.is_empty() {
        return String::new();
    }
    let mut store = ctx.variables.borrow_mut();
    if global {
        store.set_global_key(name, key, value);
    } else {
        store.set_local_key(name, key, value);
    }
    value.to_string()
}

fn variable_add(rest: &str, global: bool, ctx: &MacroContext<'_>) -> String {
    let mut split = rest.splitn(2, "::");
    let name = split.next().unwrap_or("").trim();
    let value = split.next().unwrap_or("");
    if name.is_empty() {
        return String::new();
    }
    let mut store = ctx.variables.borrow_mut();
    if global {
        store.add_global(name, value)
    } else {
        store.add_local(name, value)
    }
}

fn variable_inc(rest: &str, delta: i64, global: bool, ctx: &MacroContext<'_>) -> String {
    let name = rest.trim();
    if name.is_empty() {
        return String::new();
    }
    let mut store = ctx.variables.borrow_mut();
    if global {
        store.inc_global(name, delta)
    } else {
        store.inc_local(name, delta)
    }
}

/// 展开常用宏。未知宏原样保留，避免吞掉卡作者写错的占位符。
fn expand_macros(text: &str, ctx: &MacroContext<'_>) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let with_blocks = expand_if_blocks(&normalized, ctx);
    expand_macro_tokens(&with_blocks, ctx, 3)
}

fn macro_tag_at(text: &str, start: usize) -> Option<(usize, &str)> {
    if !text.get(start..).is_some_and(|tail| tail.starts_with("{{")) {
        return None;
    }
    let end = start + 2 + text[start + 2..].find("}}")?;
    Some((end, &text[start + 2..end]))
}

fn strip_macro_name<'a>(inner: &'a str, name: &str) -> Option<&'a str> {
    let trimmed = inner.trim();
    if trimmed.len() >= name.len()
        && trimmed
            .get(..name.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(name))
    {
        Some(&trimmed[name.len()..])
    } else {
        None
    }
}

fn if_block_condition(inner: &str) -> Option<&str> {
    let rest = strip_macro_name(inner, "if")?;
    if rest.trim_start().starts_with(':') {
        return None;
    }
    Some(rest.trim())
}

fn is_if_close(inner: &str) -> bool {
    let trimmed = inner.trim();
    trimmed.len() == 3
        && trimmed
            .get(1..)
            .is_some_and(|name| name.eq_ignore_ascii_case("if"))
        && trimmed.starts_with('/')
}

fn is_else_tag(inner: &str) -> bool {
    inner.trim().eq_ignore_ascii_case("else")
}

struct IfBlock<'a> {
    then_branch: &'a str,
    else_branch: Option<&'a str>,
    next: usize,
}

/// 从开标签之后扫描配对的 `{{/if}}`，并记录同层的 `{{else}}`。
fn find_if_block(text: &str, open_end: usize) -> Option<IfBlock<'_>> {
    let mut depth = 1usize;
    let mut cursor = open_end;
    let mut else_range: Option<(usize, usize)> = None;
    while let Some(rel) = text[cursor..].find("{{") {
        let start = cursor + rel;
        let (end, inner) = macro_tag_at(text, start)?;
        if let Some(rest) = strip_macro_name(inner, "if") {
            if !rest.trim_start().starts_with(':') {
                depth += 1;
            }
        } else if is_if_close(inner) {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                let (then_end, else_branch) = match else_range {
                    Some((else_start, else_end)) => (else_start, Some(&text[else_end..start])),
                    None => (start, None),
                };
                return Some(IfBlock {
                    then_branch: &text[open_end..then_end],
                    else_branch,
                    next: end + 2,
                });
            }
        } else if is_else_tag(inner) && depth == 1 && else_range.is_none() {
            else_range = Some((start, end + 2));
        }
        cursor = end + 2;
    }
    None
}

fn macro_condition(raw: &str, ctx: &MacroContext<'_>) -> bool {
    let mut condition = raw.trim();
    let mut inverted = false;
    if let Some(rest) = condition.strip_prefix('!') {
        inverted = true;
        condition = rest.trim();
    }
    let mut resolved = expand_macro_tokens(condition, ctx, 3);
    resolved = resolved.trim().to_string();
    if !condition.contains(' ')
        && !condition.contains("{{")
        && let Some(value) = macro_value(condition, ctx)
    {
        resolved = value;
    }
    let falsy = resolved.trim().is_empty()
        || matches!(
            resolved.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no" | "null" | "disabled"
        );
    if inverted { falsy } else { !falsy }
}

/// 只删除配对的 `{{if}}...{{else}}...{{/if}}` 块，其他宏留给后面的通用展开。
fn expand_if_blocks(text: &str, ctx: &MacroContext<'_>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    while let Some(rel) = text[cursor..].find("{{") {
        let start = cursor + rel;
        let Some((end, inner)) = macro_tag_at(text, start) else {
            break;
        };
        out.push_str(&text[cursor..start]);
        if let Some(condition) = if_block_condition(inner)
            && let Some(block) = find_if_block(text, end + 2)
        {
            let chosen = if macro_condition(condition, ctx) {
                block.then_branch
            } else {
                block.else_branch.unwrap_or("")
            };
            out.push_str(&expand_if_blocks(chosen, ctx));
            cursor = block.next;
            continue;
        }
        out.push_str(&text[start..end + 2]);
        cursor = end + 2;
    }
    out.push_str(&text[cursor..]);
    out
}

fn expand_macro_tokens(text: &str, ctx: &MacroContext<'_>, rounds: usize) -> String {
    let mut out = text.replace("\r\n", "\n").replace('\r', "\n");
    for _ in 0..rounds {
        let mut changed = false;
        let mut result = String::with_capacity(out.len());
        let mut cursor = 0usize;
        while let Some(start) = out[cursor..].find("{{") {
            let start = cursor + start;
            result.push_str(&out[cursor..start]);
            let Some(end) = out[start + 2..].find("}}") else {
                result.push_str(&out[start..]);
                cursor = out.len();
                break;
            };
            let end = start + 2 + end;
            let inner = &out[start + 2..end];
            if let Some(value) = macro_value(inner, ctx) {
                result.push_str(&value);
                changed = true;
            } else {
                result.push_str(&out[start..end + 2]);
            }
            cursor = end + 2;
        }
        result.push_str(&out[cursor..]);
        out = result
            .replace("<BOT>", ctx.char_name)
            .replace("<USER>", ctx.user_name);
        if !changed {
            break;
        }
    }
    out
}

fn wrap_context_template(template: &str, name: &str, role: &str, message: &str) -> String {
    template
        .replace("{{name}}", name)
        .replace("{{role}}", role)
        .replace("{{message}}", message)
}

fn macro_roll(arg: &str, ctx: &MacroContext<'_>) -> String {
    let spec = arg.trim();
    if spec.is_empty() {
        return String::new();
    }
    let (count, sides) = if let Some((a, b)) = spec.split_once('d') {
        (
            a.trim().parse::<u64>().unwrap_or(1).clamp(1, 100),
            b.trim().parse::<u64>().unwrap_or(6).clamp(1, 1000),
        )
    } else if let Some((a, b)) = spec.split_once('w') {
        (
            a.trim().parse::<u64>().unwrap_or(1).clamp(1, 100),
            b.trim().parse::<u64>().unwrap_or(6).clamp(1, 1000),
        )
    } else {
        (1, spec.parse::<u64>().unwrap_or(6).clamp(1, 1000))
    };
    let mut total = 0u64;
    let mut rolls = Vec::new();
    let seed = macro_random_u64(&format!("{}:{}:{}", ctx.user_input, ctx.chat.len(), spec));
    for index in 0..count {
        let value = splitmix64(seed ^ index.wrapping_mul(0x9e3779b97f4a7c15)) % sides + 1;
        total += value;
        rolls.push(value.to_string());
    }
    if count == 1 {
        total.to_string()
    } else {
        format!("{} ({})", total, rolls.join(" + "))
    }
}

fn flag(value: &Option<serde_json::Value>, default: bool) -> bool {
    value.as_ref().and_then(|v| v.as_bool()).unwrap_or(default)
}

fn contains_key(hay: &str, needle: &str, case_sensitive: bool, whole_words: bool) -> bool {
    if needle.is_empty() {
        return false;
    }
    let hay = if case_sensitive {
        hay.to_string()
    } else {
        hay.to_lowercase()
    };
    let needle = if case_sensitive {
        needle.to_string()
    } else {
        needle.to_lowercase()
    };
    if !whole_words {
        return hay.contains(&needle);
    }
    match hay.find(&needle) {
        Some(idx) => {
            let before_ok = idx == 0
                || !hay[..idx]
                    .chars()
                    .next_back()
                    .map(|c| c.is_alphanumeric() || c == '_')
                    .unwrap_or(false);
            let end = idx + needle.len();
            let after_ok = end >= hay.len()
                || !hay[end..]
                    .chars()
                    .next()
                    .map(|c| c.is_alphanumeric() || c == '_')
                    .unwrap_or(false);
            before_ok && after_ok
        }
        None => false,
    }
}

fn entry_primary_match(
    entry: &WorldInfoEntry,
    scan_text: &str,
    char_name: &str,
    user_name: &str,
) -> bool {
    if entry.constant {
        return true;
    }
    if entry.key.is_empty() {
        return false;
    }
    let case_sensitive = flag(&entry.case_sensitive, false);
    let whole_words = flag(&entry.match_whole_words, false);
    entry.key.iter().any(|key| {
        let key = apply_macros(key, char_name, user_name);
        contains_key(scan_text, &key, case_sensitive, whole_words)
    })
}

fn secondary_match(
    entry: &WorldInfoEntry,
    scan_text: &str,
    char_name: &str,
    user_name: &str,
) -> bool {
    if !entry.selective || entry.keysecondary.is_empty() {
        return true;
    }
    let case_sensitive = flag(&entry.case_sensitive, false);
    let whole_words = flag(&entry.match_whole_words, false);
    let mut any = false;
    let mut all = true;
    for key in &entry.keysecondary {
        let key = apply_macros(key, char_name, user_name);
        let matched = contains_key(scan_text, &key, case_sensitive, whole_words);
        any |= matched;
        all &= matched;
    }
    // 与 world_info_logic 的数值约定一致：
    // 0=AND_ANY, 1=NOT_ALL, 2=NOT_ANY, 3=AND_ALL。
    match entry.selective_logic {
        1 => !all,
        2 => !any,
        3 => all,
        _ => any,
    }
}

fn entry_triggers(
    entry: &WorldInfoEntry,
    scan_text: &str,
    char_name: &str,
    user_name: &str,
) -> bool {
    // constant 条目先于主键/次级键直接激活，不该被 secondary 拦下。
    entry.constant
        || (entry_primary_match(entry, scan_text, char_name, user_name)
            && secondary_match(entry, scan_text, char_name, user_name))
}

fn primary_key_score(
    entry: &WorldInfoEntry,
    scan_text: &str,
    char_name: &str,
    user_name: &str,
) -> usize {
    let case_sensitive = flag(&entry.case_sensitive, false);
    let whole_words = flag(&entry.match_whole_words, false);
    entry
        .key
        .iter()
        .filter(|key| {
            let key = apply_macros(key, char_name, user_name);
            contains_key(scan_text, &key, case_sensitive, whole_words)
        })
        .count()
}

fn secondary_key_score(
    entry: &WorldInfoEntry,
    scan_text: &str,
    char_name: &str,
    user_name: &str,
) -> usize {
    let case_sensitive = flag(&entry.case_sensitive, false);
    let whole_words = flag(&entry.match_whole_words, false);
    entry
        .keysecondary
        .iter()
        .filter(|key| {
            let key = apply_macros(key, char_name, user_name);
            contains_key(scan_text, &key, case_sensitive, whole_words)
        })
        .count()
}

/// 分组评分用的匹配分数。负逻辑只贡献主键分，正逻辑按同一套规则合并。
fn match_score(entry: &WorldInfoEntry, scan_text: &str, char_name: &str, user_name: &str) -> usize {
    let primary = primary_key_score(entry, scan_text, char_name, user_name);
    let secondary = secondary_key_score(entry, scan_text, char_name, user_name);
    if entry.selective && !entry.keysecondary.is_empty() {
        match entry.selective_logic {
            0 => primary + secondary,
            3 if secondary == entry.keysecondary.len() => primary + secondary,
            _ => primary,
        }
    } else {
        primary
    }
}

fn entry_groups(entry: &WorldInfoEntry) -> Vec<String> {
    entry
        .group
        .split(',')
        .map(str::trim)
        .filter(|g| !g.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn probability_seed(base: &str, entries: &[WorldInfoEntry]) -> u64 {
    // 用 FNV-1a 固定种子，保证同一轮输入可复现；概率仍会随聊天推进变化。
    let mut hash = 0xcbf29ce484222325u64;
    for byte in base.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    for entry in entries {
        for byte in entry.uid.to_le_bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        for byte in entry.content.bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    hash
}

fn splitmix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e3779b97f4a7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

fn probability_passes(entry: &WorldInfoEntry, seed: u64, round: usize) -> bool {
    if !entry.use_probability || entry.probability >= 100 {
        return true;
    }
    if entry.probability <= 0 {
        return false;
    }
    let roll = (splitmix64(
        seed ^ (entry.uid.wrapping_mul(0x9e3779b97f4a7c15))
            ^ (round as u64).wrapping_mul(0xd1b54a32d192ed03),
    ) % 100) as i64;
    roll < entry.probability
}

fn entry_group_weight(entry: &WorldInfoEntry) -> i64 {
    if entry.group_weight <= 0 {
        100
    } else {
        entry.group_weight
    }
}

fn entry_scan_depth(entry: &WorldInfoEntry, default_depth: usize) -> usize {
    match &entry.scan_depth {
        Some(serde_json::Value::Number(value)) => value
            .as_u64()
            .map(|value| value as usize)
            .unwrap_or(default_depth),
        Some(serde_json::Value::String(value)) => value.parse().unwrap_or(default_depth),
        _ => default_depth,
    }
}

fn scan_text(chat: &[ChatMessage], depth: usize, user_input: &str) -> String {
    let start = chat.len().saturating_sub(depth);
    let mut text = String::new();
    for message in &chat[start..] {
        text.push_str(message.active_text());
        text.push('\n');
    }
    text.push_str(user_input);
    text
}

/// 按条目自己的 `scanDepth` 扫描聊天；0 表示只看本轮输入，超过聊天长度按全量。
/// 每轮只按实际需要的深度建一次字符串，避免每个条目重复拼历史。
struct ScanTexts {
    default_depth: usize,
    cap: usize,
    texts: BTreeMap<usize, String>,
    entry_texts: BTreeMap<u64, String>,
}

impl ScanTexts {
    fn new(
        chat: &[ChatMessage],
        user_input: &str,
        recursion_text: &str,
        entries: &[WorldInfoEntry],
        default_depth: usize,
        extra: &WorldInfoExtra,
    ) -> Self {
        let cap = chat.len();
        let default_depth = default_depth.min(cap);
        let mut depths: HashSet<usize> = HashSet::from([default_depth]);
        for entry in entries {
            depths.insert(entry_scan_depth(entry, default_depth).min(cap));
        }
        let mut texts = BTreeMap::new();
        for depth in depths {
            let mut text = scan_text(chat, depth, user_input);
            if !recursion_text.is_empty() {
                text.push('\n');
                text.push_str(recursion_text);
            }
            texts.insert(depth, text);
        }
        let mut entry_texts = BTreeMap::new();
        for entry in entries {
            let depth = entry_scan_depth(entry, default_depth).min(cap);
            let base = texts.get(&depth).map(String::as_str).unwrap_or("");
            let mut text = base.to_string();
            let extra = extra.for_entry(entry);
            if !extra.is_empty() {
                text.push('\n');
                text.push_str(&extra);
            }
            entry_texts.insert(entry.uid, text);
        }
        Self {
            default_depth,
            cap,
            texts,
            entry_texts,
        }
    }

    fn text_for(&self, entry: &WorldInfoEntry) -> &str {
        self.entry_texts
            .get(&entry.uid)
            .map(String::as_str)
            .or_else(|| {
                self.texts
                    .get(&entry_scan_depth(entry, self.default_depth).min(self.cap))
                    .map(String::as_str)
            })
            .or_else(|| self.texts.values().next().map(String::as_str))
            .unwrap_or("")
    }
}

/// 一轮世界书扫描的公共输入。递归的每一层这些值都一样，聚合起来免得
/// 每次调用都要摆 8 个位置参数。
#[derive(Clone, Copy)]
struct WorldScanInput<'a, 'b> {
    entries: &'a [WorldInfoEntry],
    chat: &'a [ChatMessage],
    user_input: &'a str,
    char_name: &'a str,
    user_name: &'a str,
    settings: &'a PromptSettings,
    extra: &'a WorldInfoExtra<'b>,
}

fn filter_inclusion_groups(
    candidates: &mut Vec<usize>,
    input: &WorldScanInput<'_, '_>,
    active: &HashSet<usize>,
    scan: &ScanTexts,
    seed: u64,
) {
    let WorldScanInput {
        entries,
        char_name,
        user_name,
        settings,
        ..
    } = *input;
    if candidates.len() < 2 {
        return;
    }
    let active_groups: HashSet<String> = active
        .iter()
        .flat_map(|idx| entry_groups(&entries[*idx]))
        .collect();
    let mut group_names: Vec<String> = candidates
        .iter()
        .flat_map(|idx| entry_groups(&entries[*idx]))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    group_names.sort();

    for group in group_names {
        let mut group_entries: Vec<usize> = candidates
            .iter()
            .copied()
            .filter(|idx| entry_groups(&entries[*idx]).iter().any(|g| g == &group))
            .collect();
        if group_entries.len() < 2 {
            continue;
        }
        if active_groups.contains(&group) {
            // 该组已经在前一轮激活，当前轮所有候选都让位。
            candidates.retain(|idx| !group_entries.contains(idx));
            continue;
        }

        // 1) groupOverride：优先级最高的条目直接获胜。
        let priorities: Vec<usize> = group_entries
            .iter()
            .copied()
            .filter(|idx| entries[*idx].group_override)
            .collect();
        if let Some(winner) = priorities.into_iter().max_by(|a, b| {
            entries[*a]
                .order
                .cmp(&entries[*b].order)
                .then_with(|| entries[*b].uid.cmp(&entries[*a].uid))
        }) {
            group_entries.retain(|idx| *idx != winner);
            candidates.retain(|idx| !group_entries.contains(idx));
            continue;
        }

        // 2) 分组评分：同组里保留匹配分最高的一批；只有开启评分的条目不参与淘汰。
        let use_scoring = settings.use_group_scoring
            || group_entries
                .iter()
                .any(|idx| flag(&entries[*idx].use_group_scoring, false));
        if use_scoring {
            let scores: Vec<(usize, usize)> = group_entries
                .iter()
                .map(|idx| {
                    (
                        *idx,
                        match_score(
                            &entries[*idx],
                            scan.text_for(&entries[*idx]),
                            char_name,
                            user_name,
                        ),
                    )
                })
                .collect();
            let max_score = scores.iter().map(|(_, score)| *score).max().unwrap_or(0);
            let losers: Vec<usize> = scores
                .into_iter()
                .filter(|(idx, score)| {
                    flag(&entries[*idx].use_group_scoring, settings.use_group_scoring)
                        && *score < max_score
                })
                .map(|(idx, _)| idx)
                .collect();
            group_entries.retain(|idx| !losers.contains(idx));
            candidates.retain(|idx| !losers.contains(idx));
        }

        // 3) 没有 override 的组按 groupWeight 加权随机；没有权重的旧条目按 100。
        if group_entries.len() > 1 {
            let total_weight: i64 = group_entries
                .iter()
                .map(|idx| entry_group_weight(&entries[*idx]))
                .sum();
            if total_weight > 0 {
                let roll = (splitmix64(seed ^ group.len() as u64) % total_weight as u64) as i64;
                let mut current = 0i64;
                let mut winner = *group_entries.last().unwrap();
                for idx in &group_entries {
                    current += entry_group_weight(&entries[*idx]);
                    if roll < current {
                        winner = *idx;
                        break;
                    }
                }
                group_entries.retain(|idx| *idx != winner);
                candidates.retain(|idx| !group_entries.contains(idx));
            }
        }
    }
}

fn scan_world_info<'a>(
    input: WorldScanInput<'a, '_>,
    timed: &mut TimedWorldInfo,
) -> Vec<&'a WorldInfoEntry> {
    let WorldScanInput {
        entries,
        chat,
        user_input,
        settings,
        ..
    } = input;
    let seed = probability_seed(&scan_text(chat, settings.scan_depth, user_input), entries);
    let base_timed = timed.clone();
    let mut best_timed = base_timed.clone();
    let mut best = scan_world_info_once(&input, settings.scan_depth, seed, &mut best_timed);
    if settings.min_activations > 0 {
        let max_depth = if settings.min_activations_depth_max > 0 {
            settings.min_activations_depth_max.min(chat.len())
        } else {
            chat.len()
        };
        let mut depth = settings.scan_depth.saturating_add(1);
        while best.len() < settings.min_activations && depth <= max_depth {
            let mut trial_timed = base_timed.clone();
            let trial = scan_world_info_once(&input, depth, seed, &mut trial_timed);
            if trial.len() > best.len() {
                best = trial;
                best_timed = trial_timed;
            }
            if best.len() >= settings.min_activations {
                break;
            }
            depth = depth.saturating_add(1);
        }
    }
    *timed = best_timed;
    best
}

fn scan_world_info_once<'a>(
    input: &WorldScanInput<'a, '_>,
    scan_depth: usize,
    seed: u64,
    timed: &mut TimedWorldInfo,
) -> Vec<&'a WorldInfoEntry> {
    let WorldScanInput {
        entries,
        chat,
        user_input,
        char_name,
        user_name,
        settings,
        extra,
    } = *input;
    let recursive = settings.recursive_world_info;
    let delayed_levels: Vec<usize> = entries
        .iter()
        .map(WorldInfoEntry::delay_until_recursion_level)
        .filter(|level| *level > 0)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let max_rounds = if recursive || !delayed_levels.is_empty() {
        settings
            .max_recursion_steps
            .max(delayed_levels.len())
            .max(1)
    } else {
        0
    };
    let current_len = settings.world_info_timing.current_len;
    timed.prune(current_len);
    let mut active: Vec<usize> = Vec::new();
    let mut active_set: HashSet<usize> = HashSet::new();
    let mut newly_activated: Vec<u64> = Vec::new();
    let mut failed_probability: HashSet<usize> = HashSet::new();
    let mut recursion_text = String::new();

    // sticky 条目先无条件放回；它不重新触发概率，也不重置计时。
    for (idx, entry) in entries.iter().enumerate() {
        if entry.is_enabled() && timed.is_sticky(entry.uid, current_len) {
            active.push(idx);
            active_set.insert(idx);
            if !entry.prevent_recursion {
                let content = apply_macros(&entry.content, char_name, user_name);
                recursion_text.push_str(&content);
                recursion_text.push('\n');
            }
        }
    }

    for round in 0..=max_rounds {
        let current_delay_level = if round == 0 {
            0
        } else {
            delayed_levels
                .get((round - 1).min(delayed_levels.len().saturating_sub(1)))
                .copied()
                .unwrap_or(0)
        };
        let has_more_delay_levels = !delayed_levels.is_empty() && round < delayed_levels.len();
        let scan = ScanTexts::new(
            chat,
            user_input,
            &recursion_text,
            entries,
            scan_depth,
            extra,
        );
        let mut candidates: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(idx, entry)| {
                let delay_level = entry.delay_until_recursion_level();
                entry.is_enabled()
                    && !active_set.contains(idx)
                    && !failed_probability.contains(idx)
                    && !(round > 0 && entry.exclude_recursion)
                    && !(delay_level > 0 && (round == 0 || delay_level > current_delay_level))
                    && !(entry.delay > 0 && current_len < entry.delay as usize)
                    && !timed.is_cooling(entry.uid, current_len)
                    && (settings.vectorized_world_info.contains(&entry.uid)
                        || entry_triggers(entry, scan.text_for(entry), char_name, user_name))
            })
            .map(|(idx, _)| idx)
            .collect();
        if candidates.is_empty() {
            if has_more_delay_levels {
                continue;
            }
            break;
        }
        candidates.sort_by_key(|idx| (entries[*idx].order, entries[*idx].uid));
        filter_inclusion_groups(
            &mut candidates,
            input,
            &active_set,
            &scan,
            seed ^ round as u64,
        );

        let mut added_this_round = false;
        for idx in candidates {
            let entry = &entries[idx];
            if !settings.vectorized_world_info.contains(&entry.uid)
                && !probability_passes(entry, seed, round)
            {
                failed_probability.insert(idx);
                continue;
            }
            active_set.insert(idx);
            active.push(idx);
            newly_activated.push(entry.uid);
            added_this_round = true;
            if !entry.prevent_recursion {
                let content = apply_macros(&entry.content, char_name, user_name);
                recursion_text.push_str(&content);
                recursion_text.push('\n');
            }
        }
        if !added_this_round && !has_more_delay_levels {
            break;
        }
        if !recursive && delayed_levels.is_empty() {
            break;
        }
    }

    let collected: Vec<&WorldInfoEntry> = active.into_iter().map(|idx| &entries[idx]).collect();
    timed.record(
        entries,
        &newly_activated,
        settings
            .world_info_timing
            .after_len
            .max(settings.world_info_timing.current_len),
    );
    collected
}

/// `mes_example` 解析：按 `<START>` 分块，按 `名字:` 前缀切片。
///
/// 在 chat completion 里把示例做成 `role=system`、`name=example_user/
/// example_assistant` 的消息，前面再放一条 `[Example Chat]`。这样模型能学到
/// 角色的说话方式，但不会把示例里的情节当成当前聊天已经发生的事。
fn parse_examples(raw: &str, char_name: &str, user_name: &str, marker: &str) -> Vec<PromptMessage> {
    let marker = if marker.trim().is_empty() {
        "[Example Chat]"
    } else {
        marker.trim()
    };
    let mut out: Vec<PromptMessage> = Vec::new();
    let user_prefixes = [format!("{}:", user_name), "{{user}}:".to_string()];
    let char_prefixes = [format!("{}:", char_name), "{{char}}:".to_string()];

    for block in raw.split("<START>") {
        let mut block_messages: Vec<PromptMessage> = Vec::new();
        // 每个块的第一行是标题/占位（如 `{Example Dialogue:}`）或空行，跳过。
        let mut lines = block.lines();
        lines.next();
        for line in lines {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = user_prefixes
                .iter()
                .find_map(|prefix| line.strip_prefix(prefix))
            {
                block_messages.push(PromptMessage::named("system", "example_user", rest.trim()));
            } else if let Some(rest) = char_prefixes
                .iter()
                .find_map(|prefix| line.strip_prefix(prefix))
            {
                block_messages.push(PromptMessage::named(
                    "system",
                    "example_assistant",
                    rest.trim(),
                ));
            } else if let Some(last) = block_messages.last_mut() {
                last.content.push('\n');
                last.content.push_str(line);
            }
        }

        if !block_messages.is_empty() {
            out.push(PromptMessage::new("system", marker));
            out.extend(block_messages);
        }
    }
    out
}

fn parse_examples_with_separator(
    raw: &str,
    char_name: &str,
    user_name: &str,
    separator: &str,
    marker: &str,
) -> Vec<PromptMessage> {
    let marker = if marker.trim().is_empty() {
        "[Example Chat]"
    } else {
        marker.trim()
    };
    let base = parse_examples(raw, char_name, user_name, marker);
    if separator.trim().is_empty() || base.is_empty() {
        return base;
    }
    // 每段示例以标记开头；在它之前插入 example_separator。
    let mut out = Vec::new();
    let mut first = true;
    let mut pending: Vec<PromptMessage> = Vec::new();
    for message in base {
        if message.content == marker && !pending.is_empty() {
            if !first {
                out.push(PromptMessage::new("system", separator.trim_end()));
            }
            out.append(&mut pending);
            first = false;
        }
        pending.push(message);
    }
    if !pending.is_empty() {
        if !first {
            out.push(PromptMessage::new("system", separator.trim_end()));
        }
        out.append(&mut pending);
    }
    out
}

fn role_name(role: i64) -> &'static str {
    match role {
        1 => "user",
        2 => "assistant",
        _ => "system",
    }
}

fn apply_story_instruct(content: &str, instruct: &InstructSettings) -> String {
    if !instruct.enabled {
        return content.to_string();
    }
    apply_instruct_sequence(
        content,
        &instruct.story_string_prefix,
        &instruct.story_string_suffix,
        instruct.wrap,
    )
}

fn apply_instruct_sequence(content: &str, prefix: &str, suffix: &str, wrap: bool) -> String {
    let mut out = String::new();
    out.push_str(prefix);
    if wrap && !prefix.is_empty() && !prefix.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(content);
    if wrap && !suffix.is_empty() && !suffix.starts_with('\n') {
        out.push('\n');
    }
    out.push_str(suffix);
    out
}

fn is_story_context_template(story: &str) -> bool {
    [
        "{{description}}",
        "{{personality}}",
        "{{scenario}}",
        "{{persona}}",
        "{{system}}",
        "{{charPrompt}}",
        "{{wiBefore}}",
        "{{wiAfter}}",
        "{{anchorBefore}}",
        "{{anchorAfter}}",
        "{{#if",
    ]
    .iter()
    .any(|marker| story.contains(marker))
}

pub fn compile(input: &PromptInput<'_>) -> PromptPlan {
    compile_impl(input, true, None)
}

/// 带手动剧情摘要的编译。摘要作为独立的 system 消息放在示例之后、历史之前，
/// 不替代原始消息，也不改角色卡内容。
pub fn compile_with_memory(input: &PromptInput<'_>, memory_summary: Option<&str>) -> PromptPlan {
    compile_impl(input, true, memory_summary)
}

/// continue 生成：不追加空的 user 消息，让模型从最后一条 assistant 接着写。
pub fn compile_continue(input: &PromptInput<'_>) -> PromptPlan {
    compile_impl(input, false, None)
}

pub fn compile_continue_with_memory(
    input: &PromptInput<'_>,
    memory_summary: Option<&str>,
) -> PromptPlan {
    compile_impl(input, false, memory_summary)
}

fn normalized_order(order: &[PromptSection]) -> Vec<PromptSection> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for section in order {
        if seen.insert(*section) {
            result.push(*section);
        }
    }
    if result.is_empty() {
        DEFAULT_PROMPT_ORDER.to_vec()
    } else if result.as_slice() == LEGACY_DEFAULT_PROMPT_ORDER {
        // 老会话保存的是 11 区块固定链；升级时补上新增的 AN/EM/作者注区块，
        // 用户自定义过的顺序保持原样。
        DEFAULT_PROMPT_ORDER.to_vec()
    } else {
        result
    }
}

fn push_section(
    sections: &mut Vec<(PromptSection, Vec<PromptMessage>)>,
    section: PromptSection,
    messages: Vec<PromptMessage>,
) {
    if messages.iter().any(|m| !m.content.trim().is_empty()) {
        sections.push((section, messages));
    }
}

/// 酒馆的 `personality_format` / `scenario_format` 语义：模板里用占位符表示
/// 字段正文，替换后原样作为该字段；空模板表示不包装。
fn apply_field_format(format: &str, placeholder: &str, text: &str) -> String {
    if format.trim().is_empty() {
        text.to_string()
    } else {
        format.replace(placeholder, text)
    }
}

/// 世界书按注入位置分桶后的正文。
///
/// `anchor_*` 是 `{{anchor_before}}` / `{{anchor_after}}` 要用的预拼文本：宏上下文里
/// 这两个字段是 `&str`，不能每次展开时临时拼。
#[derive(Default)]
struct WorldBuckets {
    before: Vec<String>,
    after: Vec<String>,
    an_top: Vec<String>,
    an_bottom: Vec<String>,
    em_before: Vec<String>,
    em_after: Vec<String>,
    outlet: Vec<String>,
    anchor_before: String,
    anchor_after: String,
}

/// 一轮世界书扫描的产物：分桶正文 + token 记账 + 计时快照。
struct WorldScan {
    buckets: WorldBuckets,
    /// `atDepth` 条目：(depth, role, content)。
    depth: Vec<(usize, String, String)>,
    activated: Vec<u64>,
    tokens: usize,
    timed: TimedWorldInfo,
}

/// 宏展开与 token 计数的统一入口。
///
/// 主链用的是“空世界书”上下文（`{{world_before}}` 之类展开为空）；只有 story string
/// 需要看见本轮激活的世界书正文。这个差别只体现在 `world` 这一层，别为了省事合并。
struct CompileEnv<'a, 'b> {
    input: &'a PromptInput<'b>,
    memory_summary: Option<&'a str>,
    variables: Rc<RefCell<VariableStore>>,
    world: &'a WorldBuckets,
    /// 同一次编译里预算统计和最终 stats 会对同一段文本重复计数。
    token_cache: Rc<RefCell<HashMap<String, usize>>>,
}

impl CompileEnv<'_, '_> {
    fn ctx(&self) -> MacroContext<'_> {
        MacroContext {
            char_name: self.input.character.name.as_str(),
            user_name: self.input.persona_name,
            persona_description: self.input.persona_description,
            character: self.input.character,
            chat: self.input.chat,
            preset: self.input.preset,
            settings: &self.input.settings,
            user_input: self.input.user_input,
            memory_summary: self.memory_summary,
            world_before: &self.world.before,
            world_after: &self.world.after,
            anchor_before: &self.world.anchor_before,
            anchor_after: &self.world.anchor_after,
            mes_examples: &self.input.character.mes_example,
            variables: self.variables.clone(),
        }
    }

    fn text(&self, text: &str) -> String {
        expand_macros(text, &self.ctx())
    }

    fn tokens(&self, text: &str) -> usize {
        if let Some(cached) = self.token_cache.borrow().get(text) {
            return *cached;
        }
        let count = count_tokens_scaled(
            text,
            self.input.settings.tokenizer,
            self.input.settings.estimate_scale,
        );
        self.token_cache
            .borrow_mut()
            .insert(text.to_string(), count);
        count
    }
}

/// 世界书：先按触发词筛，再按 order 排序；递归开启时把激活内容作为下一轮扫描文本。
/// 预算按 `world_info_budget_ratio` 切一块，超出的条目让位；`ignore_budget` 的不吃预算。
fn scan_world_budgeted(input: &PromptInput<'_>, env: &CompileEnv<'_, '_>) -> WorldScan {
    let world_extra = WorldInfoExtra::from_input(input);
    let mut timed = input.settings.timed_world_info.clone();
    let mut activated = scan_world_info(
        WorldScanInput {
            entries: input.world_info,
            chat: input.chat,
            user_input: input.user_input,
            char_name: input.character.name.as_str(),
            user_name: input.persona_name,
            settings: &input.settings,
            extra: &world_extra,
        },
        &mut timed,
    );
    activated.sort_by_key(|entry| entry.order);

    let world_budget = ((input.settings.max_context as f32 - input.settings.reserved_tokens as f32)
        * input.settings.world_info_budget_ratio)
        .max(0.0) as usize;
    let mut buckets = WorldBuckets::default();
    let mut depth: Vec<(usize, String, String)> = Vec::new();
    let mut uids: Vec<u64> = Vec::new();
    let mut tokens = 0usize;

    for entry in activated {
        let content = env.text(&entry.content);
        if content.trim().is_empty() {
            continue;
        }
        let cost = env.tokens(&content);
        if !entry.ignore_budget && tokens + cost > world_budget && !uids.is_empty() {
            continue;
        }
        tokens += cost;
        uids.push(entry.uid);
        // world_info_position：0 before / 1 after / 2 ANTop / 3 ANBottom /
        // 4 atDepth / 5 EMTop / 6 EMBottom / 7 outlet。未知值退回 before。
        match entry.position_number() {
            2 => buckets.an_top.insert(0, content),
            3 => buckets.an_bottom.insert(0, content),
            4 => depth.push((
                entry.depth.max(0) as usize,
                entry.role_name().to_string(),
                content,
            )),
            5 => buckets.em_before.insert(0, content),
            6 => buckets.em_after.insert(0, content),
            7 => buckets.outlet.insert(0, content),
            1 => buckets.after.insert(0, content),
            _ => buckets.before.insert(0, content),
        }
    }

    buckets.anchor_before = buckets.an_top.join("\n");
    buckets.anchor_after = buckets.an_bottom.join("\n");
    WorldScan {
        buckets,
        depth,
        activated: uids,
        tokens,
        timed,
    }
}

/// story string：预设里的开场框架。可能是普通正文，也可能自带 system/user 分区
/// （context template）；`position` 决定它进主链、进历史深度，还是整体接管 system 区块。
struct StoryPlan {
    /// (正文, role)；`None` 表示没配或展开后为空。
    text: Option<(String, &'static str)>,
    is_context: bool,
    is_pre: bool,
    is_depth: bool,
}

fn build_story(input: &PromptInput<'_>, env: &CompileEnv<'_, '_>) -> StoryPlan {
    let story_raw = input.preset.story_string.trim();
    let is_context = is_story_context_template(story_raw);
    let is_depth = input.preset.story_string_position == 1;
    let is_pre = is_context && matches!(input.preset.story_string_position, 0 | 2);
    let text = if story_raw.is_empty() {
        None
    } else {
        let mut content = env.text(story_raw);
        if input.preset.trim_sentences {
            content = content
                .lines()
                .map(str::trim_end)
                .collect::<Vec<_>>()
                .join("\n");
        }
        if input.preset.single_line {
            content = content
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
        }
        let content = content.trim_end().to_string();
        if content.trim().is_empty() {
            None
        } else {
            let content = apply_story_instruct(&content, &input.settings.instruct);
            Some((content, role_name(input.preset.story_string_role)))
        }
    };
    StoryPlan {
        text,
        is_context,
        is_pre,
        is_depth,
    }
}

struct CoreSections {
    sections: Vec<(PromptSection, Vec<PromptMessage>)>,
    memory_tokens: usize,
}

/// 内置区块：system / 世界书 before·after / persona / 角色三件套 / 锚点 / 示例 /
/// 剧情摘要 / 越狱提示词。每个区块先独立生成，再按会话顺序拼装；空区块不占位。
///
/// `system_prompt` 和 `persona` 由调用方先展开，是为了让宏副作用（`{{setvar}}`）
/// 的先后顺序和旧实现一致。
fn build_core_sections(
    input: &PromptInput<'_>,
    env: &CompileEnv<'_, '_>,
    world: &WorldBuckets,
    story: &StoryPlan,
    order: &[PromptSection],
    system_prompt: String,
    persona: &str,
) -> CoreSections {
    // 越狱提示词在 story 之后、角色描述之前展开。
    let jailbreak = env.text(
        &input
            .character
            .effective_post_history_instructions(&input.preset.post_history_instructions),
    );

    let mut sections: Vec<(PromptSection, Vec<PromptMessage>)> = Vec::new();
    if !story.is_context {
        if !system_prompt.trim().is_empty() {
            push_section(
                &mut sections,
                PromptSection::System,
                vec![PromptMessage::new("system", system_prompt)],
            );
        }
        if !world.before.is_empty() {
            push_section(
                &mut sections,
                PromptSection::WorldBefore,
                vec![PromptMessage::new("system", world.before.join("\n"))],
            );
        }
        // Persona 的默认位置是普通提示词项；其它位置在下面按锚点插入。
        if !persona.trim().is_empty() && input.preset.persona_position == 0 {
            push_section(
                &mut sections,
                PromptSection::Persona,
                vec![PromptMessage::new("system", persona.trim_end())],
            );
        }
        for (section, value) in [
            (
                PromptSection::CharacterDescription,
                &input.character.description,
            ),
            (
                PromptSection::CharacterPersonality,
                &input.character.personality,
            ),
            (PromptSection::Scenario, &input.character.scenario),
        ] {
            // story string 已经承担角色描述时，别把卡里的 description 再塞一遍。
            if section == PromptSection::CharacterDescription
                && story.text.is_some()
                && !story.is_pre
                && !story.is_depth
                && !story.is_context
            {
                continue;
            }
            let text = env.text(value);
            let text = match section {
                PromptSection::CharacterPersonality => apply_field_format(
                    &env.text(&input.preset.personality_format),
                    "{{personality}}",
                    &text,
                ),
                PromptSection::Scenario => apply_field_format(
                    &env.text(&input.preset.scenario_format),
                    "{{scenario}}",
                    &text,
                ),
                _ => text,
            };
            if !text.trim().is_empty() {
                push_section(
                    &mut sections,
                    section,
                    vec![PromptMessage::new("system", text.trim_end())],
                );
            }
        }
        if !world.after.is_empty() {
            push_section(
                &mut sections,
                PromptSection::WorldAfter,
                vec![PromptMessage::new("system", world.after.join("\n"))],
            );
        }
    }
    if let Some((story_content, role)) = story.text.as_ref()
        && !story.is_pre
        && !story.is_depth
        && !story.is_context
    {
        push_section(
            &mut sections,
            PromptSection::CharacterDescription,
            vec![PromptMessage::new(role, story_content.clone())],
        );
    }
    // persona_position=1：跟在角色描述（或 story string）后面，而不是作为独立
    // Persona 区块出现在描述之前。没有角色描述可挂时，创建一个描述区块。
    if input.preset.persona_position == 1 && !persona.trim().is_empty() {
        let message = PromptMessage::new(role_name(input.preset.persona_role), persona.trim_end());
        if let Some((_, block)) = sections
            .iter_mut()
            .find(|(section, _)| *section == PromptSection::CharacterDescription)
        {
            block.push(message);
        } else {
            sections.push((PromptSection::CharacterDescription, vec![message]));
        }
    }
    if !story.is_context {
        if !world.an_top.is_empty() {
            push_section(
                &mut sections,
                PromptSection::WorldAnTop,
                vec![PromptMessage::new("system", world.an_top.join("\n"))],
            );
        }
        if !world.an_bottom.is_empty() {
            push_section(
                &mut sections,
                PromptSection::WorldAnBottom,
                vec![PromptMessage::new("system", world.an_bottom.join("\n"))],
            );
        }
    }
    if !world.em_before.is_empty() {
        push_section(
            &mut sections,
            PromptSection::ExamplesBefore,
            vec![PromptMessage::new("system", world.em_before.join("\n"))],
        );
    }

    // 示例对话：system few-shot；example_separator 在每段示例之间插入。
    let examples = if input.settings.instruct.enabled && input.settings.instruct.skip_examples {
        Vec::new()
    } else {
        parse_examples_with_separator(
            &env.text(&input.character.mes_example),
            &input.character.name,
            input.persona_name,
            &input.preset.example_separator,
            &input.preset.new_example_chat_prompt,
        )
    };
    push_section(&mut sections, PromptSection::Examples, examples);

    if !world.em_after.is_empty() {
        push_section(
            &mut sections,
            PromptSection::ExamplesAfter,
            vec![PromptMessage::new("system", world.em_after.join("\n"))],
        );
    }
    if !world.outlet.is_empty() {
        push_section(
            &mut sections,
            PromptSection::ExamplesAfter,
            vec![PromptMessage::new("system", world.outlet.join("\n"))],
        );
    }

    // 手动剧情摘要：只作为上下文，不替代原文。
    let mut memory_tokens = 0usize;
    if let Some(summary) = env.memory_summary.map(|summary| env.text(summary))
        && !summary.trim().is_empty()
    {
        let content = format!("[Memory Summary]\n{}", summary.trim());
        memory_tokens = if order.contains(&PromptSection::Memory) {
            env.tokens(&content)
        } else {
            0
        };
        push_section(
            &mut sections,
            PromptSection::Memory,
            vec![PromptMessage::new("system", content)],
        );
    }

    if !jailbreak.trim().is_empty() {
        push_section(
            &mut sections,
            PromptSection::PostHistory,
            vec![PromptMessage::new("system", jailbreak)],
        );
    }

    CoreSections {
        sections,
        memory_tokens,
    }
}

/// 按 depth 注入聊天历史的消息：story string、作者注释、角色深度提示、扩展深度提示、
/// `atDepth` 世界书。作者注还可能落在主提示词前或独立区块，这里一并落位。
fn build_depth_messages(
    input: &PromptInput<'_>,
    env: &CompileEnv<'_, '_>,
    world_depth: Vec<(usize, String, String)>,
    story: &StoryPlan,
    persona: &str,
    sections: &mut Vec<(PromptSection, Vec<PromptMessage>)>,
    pre_messages: &mut Vec<PromptMessage>,
) -> Vec<(usize, PromptMessage)> {
    let mut depth_messages: Vec<(usize, PromptMessage)> = Vec::new();
    if story.is_depth
        && let Some((story_content, role)) = story.text.as_ref()
    {
        depth_messages.push((
            input.preset.story_string_depth,
            PromptMessage::new(role, story_content.clone()),
        ));
    }

    let note_text = input
        .author_note
        .map(|note| env.text(note))
        .filter(|note| !note.trim().is_empty());
    let note_interval = input.author_note_interval;
    let note_active = note_text.is_some()
        && note_interval > 0
        && (note_interval == 1 || input.chat.len().is_multiple_of(note_interval));
    if note_active {
        let note = PromptMessage::new(
            role_name(input.author_note_role),
            note_text.unwrap_or_default().trim_end(),
        );
        match input.author_note_position {
            1 => depth_messages.push((input.author_note_depth, note)),
            2 => pre_messages.insert(0, note),
            _ => push_section(sections, PromptSection::AuthorNote, vec![note]),
        }
    }

    // persona_position=2/3/4：作者注上/下，或对话深度。位置 0/1 已在核心区块
    // 处理，9 表示不注入。这里复用已经展开过宏的 persona，避免二次执行 setvar。
    if !persona.trim().is_empty() {
        let message = PromptMessage::new(role_name(input.preset.persona_role), persona.trim_end());
        match input.preset.persona_position {
            2 | 3 => {
                if let Some((_, block)) = sections
                    .iter_mut()
                    .find(|(section, _)| *section == PromptSection::AuthorNote)
                {
                    if input.preset.persona_position == 2 {
                        block.insert(0, message);
                    } else {
                        block.push(message);
                    }
                } else {
                    sections.push((PromptSection::AuthorNote, vec![message]));
                }
            }
            4 => depth_messages.push((input.preset.persona_depth, message)),
            _ => {}
        }
    }

    if let Some(depth) = &input.character.depth_prompt {
        let content = env.text(&depth.prompt);
        if !content.trim().is_empty() {
            depth_messages.push((
                depth.normalized_depth(),
                PromptMessage::new(depth.normalized_role(), content.trim()),
            ));
        }
    }
    for prompt in &input.settings.extra_depth_prompts {
        let content = env.text(&prompt.prompt);
        if !content.trim().is_empty() {
            depth_messages.push((
                prompt.normalized_depth(),
                PromptMessage::new(prompt.normalized_role(), content.trim()),
            ));
        }
    }
    for (depth, role, content) in world_depth {
        depth_messages.push((depth, PromptMessage::new(&role, content)));
    }

    depth_messages
}

/// Prompt Manager：自定义条目。指定 depth 的进历史注入，其余按 section/position 插到
/// 内置区块前/后；同一区块内按 order 升序。
fn apply_custom_prompts(
    input: &PromptInput<'_>,
    env: &CompileEnv<'_, '_>,
    sections: &mut Vec<(PromptSection, Vec<PromptMessage>)>,
    depth_messages: &mut Vec<(usize, PromptMessage)>,
) {
    let mut before_slots: HashMap<PromptSection, usize> = HashMap::new();
    let mut custom_sections: Vec<(PromptSection, PromptPosition, i64, PromptMessage)> = Vec::new();
    for prompt in input
        .settings
        .custom_prompts
        .iter()
        .filter(|prompt| prompt.enabled)
    {
        let content = env.text(&prompt.content);
        if content.trim().is_empty() {
            continue;
        }
        let role = match prompt.role.trim().to_ascii_lowercase().as_str() {
            "user" => "user",
            "assistant" => "assistant",
            _ => "system",
        };
        let message = PromptMessage::new(role, content.trim_end());
        if let Some(depth) = prompt.depth {
            depth_messages.push((depth, message));
        } else {
            custom_sections.push((prompt.section, prompt.position, prompt.order, message));
        }
    }
    custom_sections.sort_by_key(|(_, _, order, _)| *order);
    for (section, position, _, message) in custom_sections {
        if let Some(index) = sections.iter().position(|(s, _)| *s == section) {
            let block = &mut sections[index].1;
            match position {
                PromptPosition::Before => {
                    let slot = before_slots.entry(section).or_insert(0);
                    let at = (*slot).min(block.len());
                    block.insert(at, message);
                    *slot += 1;
                }
                PromptPosition::After => block.push(message),
            }
        } else {
            let mut block = Vec::new();
            match position {
                PromptPosition::Before => {
                    before_slots.insert(section, 1);
                    block.push(message);
                }
                PromptPosition::After => block.push(message),
            }
            sections.push((section, block));
        }
    }
}

/// 历史填充的输入。参数太多，捆成结构体，免得调用点读不出谁是谁。
struct HistoryInput<'a> {
    /// 已展开的 context template；`None` 表示没配。
    context_template: Option<&'a str>,
    include_history: bool,
    /// 历史可用的 token 预算（总预算减掉固定开销）。
    budget: usize,
    depth_messages: Vec<(usize, PromptMessage)>,
    new_chat_marker: Option<PromptMessage>,
}

/// 历史从最新往前填，填不下就停：保留最近连续的一段，不跳过某条去拿更旧的。
/// 填完再插 `chat_start`、depth 消息、开场标记，最后压成 ChatHistory 区块。
fn fill_history(
    input: &PromptInput<'_>,
    env: &CompileEnv<'_, '_>,
    sections: &mut Vec<(PromptSection, Vec<PromptMessage>)>,
    plan: HistoryInput<'_>,
) -> (usize, usize) {
    if !plan.include_history {
        return (0, 0);
    }
    let is_group =
        !input.settings.group_name.trim().is_empty() || !input.settings.group_members.is_empty();
    let mut history: Vec<PromptMessage> = Vec::new();
    let mut history_tokens = 0usize;
    let mut dropped = 0usize;
    for (index, msg) in input.chat.iter().rev().enumerate() {
        if msg.is_hidden() {
            continue;
        }
        let text = msg.active_text();
        if text.trim().is_empty() {
            continue;
        }
        let content = env.text(text);
        let reply_to = msg
            .extra
            .get("dimworld_reply_to")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|target| !target.is_empty());
        let content = match reply_to {
            Some(target) => format!("{content}（回{target}）"),
            None => content,
        };
        let name = if msg.name.trim().is_empty() {
            if msg.is_user {
                input.persona_name
            } else {
                input.character.name.as_str()
            }
        } else {
            msg.name.as_str()
        };
        let role = if msg.is_system {
            "system"
        } else if msg.is_user {
            "user"
        } else {
            "assistant"
        };
        let content = if let Some(template) = plan.context_template {
            wrap_context_template(template, name, role, &content)
        } else {
            content
        };
        let is_other_group_speaker = is_group
            && role == "assistant"
            && !name.trim().is_empty()
            && name != input.character.name;
        let content = if is_other_group_speaker {
            // 每个演员只把自己的历史当成 assistant；其他演员的发言作为
            // user 提供，并保留名字标记。这样不会把所有历史都喂成
            // “一个 assistant 写完整场戏”的格式。
            format!("[{}] {content}", name.trim())
        } else {
            content
        };
        let cost = env.tokens(&content);
        if history_tokens + cost > plan.budget {
            dropped += input.chat.len().saturating_sub(index);
            break;
        }
        history_tokens += cost;
        if is_other_group_speaker {
            history.push(PromptMessage::new("user", content));
        } else if is_group && role == "assistant" && !name.trim().is_empty() {
            history.push(PromptMessage::named(role, name, content));
        } else {
            history.push(PromptMessage::new(role, content));
        }
    }
    history.reverse();

    // `chat_start` 位于示例之后、历史之前。
    let chat_start = env.text(&input.preset.chat_start);
    if !chat_start.trim().is_empty() {
        history.insert(0, PromptMessage::new("system", chat_start.trim_end()));
    }

    // depth 越大越靠前；从大到小插，避免一次插入把另一个 depth 的位置挤偏。
    let mut depth_messages = plan.depth_messages;
    depth_messages.sort_by_key(|(depth, _)| std::cmp::Reverse(*depth));
    for (depth, message) in depth_messages {
        let insert_at = history.len().saturating_sub(depth);
        history.insert(insert_at, message);
    }

    if let Some(marker) = plan.new_chat_marker {
        history.insert(0, marker);
    }
    push_section(sections, PromptSection::ChatHistory, history);
    (history_tokens, dropped)
}

/// 按会话顺序拼装；未出现在顺序里的区块等于关闭。
fn assemble_messages(
    order: &[PromptSection],
    mut sections: Vec<(PromptSection, Vec<PromptMessage>)>,
    pre_messages: Vec<PromptMessage>,
) -> Vec<PromptMessage> {
    let mut messages = pre_messages;
    for section in order {
        if let Some(index) = sections.iter().position(|(s, _)| s == section) {
            let (_, block) = sections.remove(index);
            messages.extend(block);
        }
    }
    messages
}

/// Instruct 包装不改变角色，只给正文加前后缀；前缀里的宏也会展开。
fn apply_instruct(
    messages: &mut [PromptMessage],
    env: &CompileEnv<'_, '_>,
    instruct: &InstructSettings,
) {
    for message in messages {
        let (prefix, suffix) = if message.role == "system" && instruct.system_same_as_user {
            (&instruct.user_prefix, &instruct.user_suffix)
        } else {
            match message.role.as_str() {
                "system" => (&instruct.system_prefix, &instruct.system_suffix),
                "user" => (&instruct.user_prefix, &instruct.user_suffix),
                _ => (&instruct.assistant_prefix, &instruct.assistant_suffix),
            }
        };
        if !prefix.is_empty() || !suffix.is_empty() {
            message.content = apply_instruct_sequence(
                &message.content,
                &env.text(prefix),
                &env.text(suffix),
                instruct.wrap,
            );
        }
    }
}

/// 示例对话按预算整块裁剪：从第一段开始保留能装下的 `<START>` 块，后面的整块
/// 丢弃。返回 (保留的消息, 丢弃的块数)。`[Example Chat]` 是块标记；`example_separator`
/// 归到下一块，避免裁掉块后留下孤立的间隔符。
fn trim_examples_to_budget(
    messages: Vec<PromptMessage>,
    cap: usize,
    separator: &str,
    marker: &str,
    tokens: impl Fn(&str) -> usize,
) -> (Vec<PromptMessage>, usize) {
    if messages.is_empty() {
        return (messages, 0);
    }
    let marker = if marker.trim().is_empty() {
        "[Example Chat]"
    } else {
        marker.trim()
    };
    let sep = separator.trim_end();
    let mut blocks: Vec<Vec<PromptMessage>> = Vec::new();
    for message in messages {
        let marker_message = message.content == marker;
        let separator_message = !sep.is_empty() && message.content == sep;
        let current_complete = blocks
            .last()
            .is_some_and(|block| block.iter().any(|item| item.content == marker));
        if (marker_message || separator_message) && current_complete {
            blocks.push(Vec::new());
        }
        if blocks.is_empty() {
            blocks.push(Vec::new());
        }
        if let Some(block) = blocks.last_mut() {
            block.push(message);
        }
    }
    let total_blocks = blocks.len();
    let mut kept_messages = Vec::new();
    let mut kept_blocks = 0usize;
    let mut spent = 0usize;
    for block in blocks {
        let cost: usize = block.iter().map(|message| tokens(&message.content)).sum();
        if spent.saturating_add(cost) > cap {
            break;
        }
        spent += cost;
        kept_blocks += 1;
        kept_messages.extend(block);
    }
    (kept_messages, total_blocks.saturating_sub(kept_blocks))
}

fn compile_impl(
    input: &PromptInput<'_>,
    append_user: bool,
    memory_summary: Option<&str>,
) -> PromptPlan {
    let variables = Rc::new(RefCell::new(input.settings.variables.clone()));
    let token_cache = Rc::new(RefCell::new(HashMap::new()));
    let empty_world = WorldBuckets::default();
    let base = CompileEnv {
        input,
        memory_summary,
        variables: variables.clone(),
        world: &empty_world,
        token_cache: token_cache.clone(),
    };

    // 顺序可以任意重排；空列表回落到默认主链，重复区块只保留第一次。
    let order = normalized_order(&input.settings.prompt_order);
    let include_history = order.contains(&PromptSection::ChatHistory);

    // 宏展开带副作用（`{{setvar}}` 会写变量），这里的调用顺序和旧实现逐段对齐，别随手挪。
    let system_prompt = base.text(
        &input
            .character
            .effective_system_prompt(&input.preset.system_prompt),
    );

    // 世界书：先按触发词筛，再按 order 排序；递归开启时把激活内容作为下一轮扫描文本。
    let mut scan = scan_world_budgeted(input, &base);
    let world_depth = std::mem::take(&mut scan.depth);

    let persona = base.text(input.persona_description);

    let world = &scan.buckets;
    let story = {
        let world_env = CompileEnv {
            input,
            memory_summary,
            variables: variables.clone(),
            world,
            token_cache: token_cache.clone(),
        };
        build_story(input, &world_env)
    };

    let core = build_core_sections(input, &base, world, &story, &order, system_prompt, &persona);
    let mut sections = core.sections;

    // story string 是 context template 且位置在前时，它排在所有区块之前。
    let mut pre_messages: Vec<PromptMessage> = Vec::new();
    if let Some((story_content, role)) = story.text.as_ref()
        && story.is_pre
    {
        pre_messages.push(PromptMessage::new(role, story_content.clone()));
    }

    let mut depth_messages = build_depth_messages(
        input,
        &base,
        world_depth,
        &story,
        &persona,
        &mut sections,
        &mut pre_messages,
    );
    apply_custom_prompts(input, &base, &mut sections, &mut depth_messages);

    // 聊天以角色开场白开始时，会在历史前插入这个系统标记。
    // 它不是角色内容，但会影响模型对“这是新对话”的判断；跟随聊天历史移动。
    let new_chat_marker = input
        .chat
        .first()
        .is_some_and(|m| !m.is_user && !m.is_system)
        .then(|| {
            let marker = input.preset.new_chat_prompt.trim();
            if marker.is_empty() {
                None
            } else {
                Some(PromptMessage::new("system", marker))
            }
        })
        .flatten();

    // 固定开销只统计实际启用的区块；历史未启用时不计 depth / 开场标记。
    let context_template = input.preset.context_template.trim();
    let rendered_context_template =
        (!context_template.is_empty()).then(|| base.text(context_template));
    let user_message_content = if append_user {
        let content = base.text(input.user_input);
        if let Some(template) = rendered_context_template.as_deref() {
            wrap_context_template(template, input.persona_name, "user", &content)
        } else {
            content
        }
    } else {
        String::new()
    };

    let included_fixed: usize = sections
        .iter()
        .filter(|(section, _)| order.contains(section))
        .flat_map(|(_, messages)| messages)
        .map(|message| base.tokens(&message.content))
        .sum::<usize>();

    let budget = input
        .settings
        .max_context
        .saturating_sub(input.settings.reserved_tokens);

    // 示例对话是唯一允许按预算裁剪的固定段：先算不含示例的固定开销，再给聊天
    // 历史留至少 20% 预算。长示例不再稳定挤掉最近对话；装不下的 `<START>` 块
    // 整块丢弃，块内不截半句。
    let example_index = sections
        .iter()
        .position(|(section, _)| *section == PromptSection::Examples && order.contains(section));
    let example_cost: usize = example_index
        .map(|index| {
            sections[index]
                .1
                .iter()
                .map(|message| base.tokens(&message.content))
                .sum::<usize>()
        })
        .unwrap_or(0);
    let fixed_without_examples = included_fixed.saturating_sub(example_cost)
        + pre_messages
            .iter()
            .map(|message| base.tokens(&message.content))
            .sum::<usize>()
        + if include_history {
            depth_messages
                .iter()
                .map(|(_, message)| base.tokens(&message.content))
                .sum::<usize>()
                + new_chat_marker
                    .as_ref()
                    .map(|message| base.tokens(&message.content))
                    .unwrap_or(0)
        } else {
            0
        }
        + if append_user {
            base.tokens(&user_message_content)
        } else {
            0
        };

    let history_floor = if include_history { budget / 5 } else { 0 };
    let example_budget = budget.saturating_sub(fixed_without_examples + history_floor);
    let mut examples_trimmed = 0usize;
    let mut example_tokens = example_cost;
    if let Some(index) = example_index {
        let (trimmed, dropped) = trim_examples_to_budget(
            std::mem::take(&mut sections[index].1),
            example_budget,
            &input.preset.example_separator,
            &input.preset.new_example_chat_prompt,
            |text| base.tokens(text),
        );
        example_tokens = trimmed
            .iter()
            .map(|message| base.tokens(&message.content))
            .sum::<usize>();
        examples_trimmed = dropped;
        sections[index].1 = trimmed;
    }
    let fixed = fixed_without_examples + example_tokens;

    let history_budget = budget.saturating_sub(fixed);

    let (history_tokens, dropped) = fill_history(
        input,
        &base,
        &mut sections,
        HistoryInput {
            context_template: rendered_context_template.as_deref(),
            include_history,
            budget: history_budget,
            depth_messages,
            new_chat_marker,
        },
    );

    let mut messages = assemble_messages(&order, sections, pre_messages);
    if append_user {
        messages.push(PromptMessage::new("user", user_message_content));
    } else {
        // continue 模式：可选地把“接着写”的提醒放在最后一条 assistant 后面。
        // 空配置保持旧行为，让模型直接从最后一条 assistant 续写。
        let nudge = input.preset.continue_nudge_prompt.trim();
        if !nudge.is_empty() {
            messages.push(PromptMessage::new("user", nudge));
        }
    }
    if input.settings.instruct.enabled {
        apply_instruct(&mut messages, &base, &input.settings.instruct);
    }

    let total_tokens = messages
        .iter()
        .map(|message| base.tokens(&message.content))
        .sum::<usize>();
    let system_tokens = messages
        .iter()
        .filter(|message| message.role == "system")
        .map(|message| base.tokens(&message.content))
        .sum::<usize>();

    PromptPlan {
        stats: PromptStats {
            total_tokens,
            system_tokens,
            world_info_tokens: scan.tokens,
            memory_tokens: core.memory_tokens,
            example_tokens,
            examples_trimmed,
            history_tokens,
            history_messages: messages
                .iter()
                .filter(|message| message.role != "system")
                .count(),
            dropped_history: dropped,
            tokenizer: input.settings.tokenizer.label().to_string(),
            exact_tokens: input.settings.tokenizer.is_exact(),
        },
        messages,
        activated_world_info: scan.activated,
        budget_tokens: budget,
        timed_world_info: scan.timed,
        variables: variables.borrow().clone(),
    }
}

#[cfg(test)]
mod tests;
