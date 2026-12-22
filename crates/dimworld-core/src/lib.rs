//! 门面层：把存储、提示词编译、模型端口装成一个 [`Engine`]。
//!
//! 复用方只需要：
//! ```ignore
//! let engine = Engine::new(store, model, EngineConfig::default());
//! let build = engine.build_context("seraphina", "default", "你好", None)?;
//! let request = engine.chat_request(&build.plan);
//! ```
//! 不需要自己拼 prompt，也不需要知道文件怎么落盘。

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use dimworld_domain::{
    ActorBelief, CharacterCard, ChatFile, ChatMessage, ChatSettings, DEFAULT_PROMPT_ORDER,
    GenerationConfig, Group, InstructSettings, MemoryBundle, MemoryKind, MemoryScope,
    PromptSection, RegexRule, RegexTarget, WorldInfoEntry,
};
use dimworld_llm::{ChatDelta, ChatRequest, InMessage, LlmError, ModelPort};
use dimworld_prompt::{
    MacroTime, PromptInput, PromptPlan, PromptSettings, TokenizerKind, WorldInfoTiming,
    compile_continue_with_memory, compile_impersonate_with_memory, compile_with_memory,
    count_tokens_scaled,
};
use dimworld_store::{Store, StoreError};
use serde::{Deserialize, Serialize};

pub mod expression;
pub mod performance;
#[path = "time/story_time.rs"]
pub mod story_time;

mod clock;
mod engine;
mod text_rules;

pub use clock::{macro_time_now, roll_nonce};
pub use text_rules::{
    apply_character_regex_scripts, apply_edit_regex, apply_regex_rules, rewrite_history_with_regex,
    rewrite_history_with_regex_for_character, strip_leading_assistant_tag, validate_regex,
};

pub(crate) use text_rules::{clip_chars, is_story_outline_world_info, parse_extracted_facts};

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub model: String,
    /// 记忆抽取专用模型；空时跟主模型。推理型主模型容易把预算烧在思考上，
    /// 抽取这类结构化任务应该给一个不思考的便宜模型。
    pub memory_model: Option<String>,
    /// 仅用于 `/api/server` 展示；真正的网络地址在 ModelPort 实现里。
    pub api_base: String,
    pub max_context: usize,
    pub reserved_tokens: usize,
    pub world_info_budget_ratio: f32,
    /// 世界书预算的绝对上限（token）；0 表示不封顶，只按比例。
    pub world_info_budget_cap: usize,
    /// 每次生成重掷世界书概率条目。关闭时同一轮输入结果固定，便于回放与评测。
    pub world_info_random_each_generation: bool,
    pub scan_depth: usize,
    /// 预算计数方式；默认模型 gpt-4o-mini 对应 o200k_base。
    pub tokenizer: TokenizerKind,
    /// 估算乘子：上游返回 usage 后学到的"实测/估算"，只作用于 `TokenizerKind::Estimate`。
    /// 1.0 表示未校准。
    pub estimate_scale: f32,
    /// 是否把世界书激活内容再喂给下一轮扫描。
    pub recursive_world_info: bool,
    pub max_recursion_steps: usize,
    /// 首次扫描激活不足时逐步加深，直到达到该数量；0 关闭。
    pub world_info_min_activations: usize,
    /// 最小激活加深的绝对深度上限；0 表示到聊天开头。
    pub world_info_min_activations_depth_max: usize,
    /// 世界书分组评分默认开关；条目自己的 `useGroupScoring` 仍可覆盖。
    pub world_info_use_group_scoring: bool,
    pub preset: GenerationConfig,
    /// 默认世界书名；角色同名世界书会自动合并。
    pub world_name: String,
    /// 用户显示名（{{user}} 宏）。
    pub user_name: String,
    /// 用户 persona 描述，作为 system 注入。
    pub persona_description: String,
    /// 作者注释的 depth，默认 4。
    pub author_note_depth: usize,
    /// 单聊生成前是否先跑一拍导演（BeatContract）。默认关闭，CLI 开启。
    pub beat_plan: bool,
    /// 自动摘要触发点：已用 token 达到窗口的这个比例时压缩。
    pub summary_trigger_ratio: f32,
    /// 压缩后保留的最近原文比例；其余进摘要。
    pub summary_keep_ratio: f32,
    /// 上次压缩后至少新增窗口的这个比例，才允许再次压缩。
    pub summary_min_new_ratio: f32,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            model: "gpt-4o-mini".into(),
            memory_model: None,
            api_base: String::new(),
            // 512K：模型本身支持 1M，但 512K 是实测语义仍稳、延迟还可控的
            // 上限；到 70% 就自动摘要，把常用工作集压在 360K 左右。
            max_context: 524_288,
            reserved_tokens: 512,
            world_info_budget_ratio: 0.25,
            world_info_budget_cap: 0,
            world_info_random_each_generation: false,
            scan_depth: 2,
            tokenizer: TokenizerKind::O200k,
            estimate_scale: 1.0,
            recursive_world_info: false,
            max_recursion_steps: 3,
            world_info_min_activations: 0,
            world_info_min_activations_depth_max: 0,
            world_info_use_group_scoring: true,
            preset: GenerationConfig::default(),
            world_name: "default".into(),
            user_name: "User".into(),
            persona_description: String::new(),
            author_note_depth: 4,
            beat_plan: false,
            summary_trigger_ratio: 0.70,
            summary_keep_ratio: 0.15,
            summary_min_new_ratio: 0.25,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Model(#[from] LlmError),
    #[error("没有可摘要的历史消息；先多聊几句，或调低保留条数")]
    NotEnoughHistory,
    #[error("模型返回了空摘要")]
    EmptySummary,
    #[error("模型返回了空翻译")]
    EmptyTranslation,
    #[error("角色 {0} 不在群聊里")]
    GroupMemberNotFound(String),
    #[error("模型返回的记忆不是合法 JSON：{0}")]
    BadMemoryOutput(String),
}

#[derive(Clone)]
pub struct Engine {
    pub store: Store,
    pub model: Arc<dyn ModelPort>,
    pub config: EngineConfig,
}

#[derive(Debug, Clone)]
pub struct PromptBuild {
    pub character: CharacterCard,
    pub chat: ChatFile,
    pub plan: PromptPlan,
    pub settings: GenerationSettings,
    /// 本轮实际带进 prompt 的记忆包；API 的“本轮注入”面板直接读它。
    pub memory: MemoryBundle,
}

/// 自动摘要结果。覆盖条数可能少于“旧消息总数”：超长时从最近的一段开始取。
#[derive(Debug, Clone)]
pub struct MemorySummary {
    pub summary: String,
    pub covered_messages: usize,
    pub total_messages: usize,
    pub keep_recent: usize,
    /// 生成这段摘要的模型调用实际返回的 token 用量，供 API 层记入用量表。
    pub usage: Option<dimworld_llm::ChatUsage>,
}

/// 模型抽取出来的一条候选记忆。API 负责去重、写入和决定作用域。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtractedFact {
    pub kind: MemoryKind,
    pub text: String,
    pub subject: Option<String>,
    pub importance: u8,
    pub confidence: f32,
    pub supersedes: Vec<String>,
    /// 对话里明确出现的故事内时间，原样记录，没出现就不填。
    pub in_world_time: Option<String>,
}

impl Default for ExtractedFact {
    fn default() -> Self {
        Self {
            kind: MemoryKind::Fact,
            text: String::new(),
            subject: None,
            importance: 70,
            confidence: 0.75,
            supersedes: Vec::new(),
            in_world_time: None,
        }
    }
}

/// 一次生成实际使用的设置：聊天级覆盖 + EngineConfig 默认。
#[derive(Debug, Clone)]
pub struct GenerationSettings {
    pub user_name: String,
    pub persona_description: String,
    pub memory_summary: Option<String>,
    pub author_note_depth: usize,
    pub author_note: Option<String>,
    pub author_note_interval: usize,
    pub author_note_position: i64,
    pub author_note_role: i64,
    pub scenario_override: Option<String>,
    pub system_prompt_override: Option<String>,
    pub world_id: Option<String>,
    pub temperature: f32,
    pub top_p: f32,
    pub max_tokens: u32,
    pub frequency_penalty: f32,
    pub presence_penalty: f32,
    pub top_k: i64,
    pub min_p: f32,
    pub repetition_penalty: f32,
    pub dynatemp_range: f32,
    pub dynatemp_exponent: f32,
    pub logit_bias: std::collections::BTreeMap<String, f32>,
    pub reasoning_effort: Option<String>,
    pub stop: Vec<String>,
    pub disabled_world_info: Vec<u64>,
    pub prompt_order: Vec<PromptSection>,
    pub custom_prompts: Vec<dimworld_domain::CustomPrompt>,
    pub instruct: InstructSettings,
    pub vector_memory_enabled: bool,
    pub relationship_log_in_prompt: bool,
}

/// 群聊 APPEND / APPEND_DISABLED：把成员卡字段拼到当前发言者卡上。
/// 前缀/后缀支持 `<FIELDNAME>` 与 `{{char}}`；为空时只保留空行分隔。
#[derive(Default)]
struct GroupMergedFields {
    description: Vec<String>,
    personality: Vec<String>,
    scenario: Vec<String>,
    examples: Vec<String>,
}

impl GroupMergedFields {
    fn push(&mut self, card: &CharacterCard, group: &Group) {
        for (target, field, label) in [
            (
                &mut self.description,
                card.description.as_str(),
                "Description",
            ),
            (
                &mut self.personality,
                card.personality.as_str(),
                "Personality",
            ),
            (&mut self.scenario, card.scenario.as_str(), "Scenario"),
            (
                &mut self.examples,
                card.mes_example.as_str(),
                "Example Messages",
            ),
        ] {
            let value = field.trim();
            if value.is_empty() {
                continue;
            }
            let prefix =
                group_field_transform(&group.generation_mode_join_prefix, label, &card.name);
            let suffix =
                group_field_transform(&group.generation_mode_join_suffix, label, &card.name);
            let body = value
                .replace("{{char}}", &card.name)
                .replace("<BOT>", &card.name);
            let prefix = if prefix.trim().is_empty() {
                "\n\n".to_string()
            } else {
                prefix
            };
            target.push(format!("{prefix}{body}{suffix}"));
        }
    }

    fn apply(self, card: &mut CharacterCard) {
        for (target, values) in [
            (&mut card.description, self.description),
            (&mut card.personality, self.personality),
            (&mut card.scenario, self.scenario),
            (&mut card.mes_example, self.examples),
        ] {
            for value in values {
                if !target.trim().is_empty() {
                    target.push('\n');
                }
                target.push_str(&value);
            }
        }
    }
}

fn group_field_transform(template: &str, field: &str, name: &str) -> String {
    template
        .replace("<FIELDNAME>", field)
        .replace("{{char}}", name)
        .replace("<BOT>", name)
}

struct SamplingParams {
    temperature: f32,
    top_p: f32,
    max_tokens: i64,
    frequency_penalty: f32,
    presence_penalty: f32,
    top_k: Option<i64>,
    min_p: f32,
    repetition_penalty: f32,
    dynatemp_range: f32,
    dynatemp_exponent: f32,
    logit_bias: std::collections::BTreeMap<String, f32>,
    reasoning_effort: Option<String>,
    stop: Vec<String>,
}

impl SamplingParams {
    fn from_preset(preset: &dimworld_domain::GenerationConfig) -> Self {
        Self {
            temperature: preset.temperature,
            top_p: preset.top_p,
            max_tokens: preset.max_tokens,
            frequency_penalty: preset.frequency_penalty,
            presence_penalty: preset.presence_penalty,
            top_k: (preset.top_k > 0).then_some(preset.top_k),
            min_p: preset.min_p,
            repetition_penalty: preset.repetition_penalty,
            dynatemp_range: preset.dynatemp_range,
            dynatemp_exponent: preset.dynatemp_exponent,
            logit_bias: preset.logit_bias.clone(),
            reasoning_effort: preset.reasoning_effort.clone(),
            stop: preset.stop.clone(),
        }
    }

    fn from_settings(settings: &GenerationSettings) -> Self {
        Self {
            temperature: settings.temperature,
            top_p: settings.top_p,
            max_tokens: settings.max_tokens as i64,
            frequency_penalty: settings.frequency_penalty,
            presence_penalty: settings.presence_penalty,
            top_k: (settings.top_k > 0).then_some(settings.top_k),
            min_p: settings.min_p,
            repetition_penalty: settings.repetition_penalty,
            dynatemp_range: settings.dynatemp_range,
            dynatemp_exponent: settings.dynatemp_exponent,
            logit_bias: settings.logit_bias.clone(),
            reasoning_effort: settings.reasoning_effort.clone(),
            stop: settings.stop.clone(),
        }
    }
}

/// 单聊上下文构建的入参。字段全是借用，聚合起来是为了让调用点读得出
/// 「这段上下文从哪来」，而不是对着一串位置参数数顺序。
pub struct ChatContextInput<'a> {
    pub character_id: &'a str,
    pub chat: &'a ChatFile,
    pub user_input: &'a str,
    pub author_note: Option<&'a str>,
    pub continue_mode: bool,
    /// 本轮生成类型（normal / continue / regenerate / swipe / quiet），
    /// 只影响 `{{lastGenerationType}}`。空串按 normal。
    pub generation_type: &'a str,
    pub memory: &'a MemoryBundle,
    pub extra_memory: &'a [String],
    /// API 层语义召回命中的世界书 UID，编译时强制激活。
    pub vectorized_world_info: &'a [u64],
}

/// 群聊上下文构建的入参。`memory` 只该包含当前发言者可见的
/// `group_member` 私有记忆；其他成员的私有记忆由调用方过滤掉。
#[derive(Clone, Copy)]
pub struct GroupContextInput<'a> {
    pub group: &'a Group,
    pub speaker_id: &'a str,
    pub chat: &'a ChatFile,
    pub user_input: &'a str,
    pub author_note: Option<&'a str>,
    pub continue_mode: bool,
    /// 本轮生成类型，透传给 `{{lastGenerationType}}`。
    pub generation_type: &'a str,
    pub extra_memory: &'a [String],
    /// API 层语义召回命中的世界书 UID，编译时强制激活。
    pub vectorized_world_info: &'a [u64],
    /// 召回好的记忆；`None` 表示这一轮不带记忆。
    pub memory: Option<&'a MemoryBundle>,
    /// 这一轮真正在场的人。`None` 表示沿用旧行为（全员在场）。
    /// `scene` 会传导演 present 映射后的成员 id，用来收紧“在场角色”和公开历史。
    pub present_ids: Option<&'a [String]>,
}

fn message_in_presence(message: &ChatMessage, speaker_id: &str) -> bool {
    message
        .extra
        .get("present")
        .and_then(serde_json::Value::as_array)
        .map(|present| present.iter().any(|id| id.as_str() == Some(speaker_id)))
        .unwrap_or(true)
}

/// 把多作用域记忆包、旧摘要和向量片段合成一个 memory 块。
///
/// 同一段文本只出现一次：API 返回的 chat 摘要与 `ChatSettings.memory_summary`
/// 经常会重复，提示词里不应该重复占 token。
/// 摘要用：一条消息是否属于这个地点。没标地点的旧消息沿用“所有地点都可见”。
fn message_visible_in_location(message: &ChatMessage, location: &str) -> bool {
    let Some(known) = message
        .extra
        .get("dimworld_scene_location")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return true;
    };
    if dimworld_domain::same_place(known, location) {
        return true;
    }
    message
        .extra
        .get("dimworld_scene_location_also")
        .and_then(serde_json::Value::as_array)
        .map(|also| {
            also.iter()
                .filter_map(serde_json::Value::as_str)
                .any(|value| dimworld_domain::same_place(value, location))
        })
        .unwrap_or(false)
}

fn render_memory(bundle: &MemoryBundle, summary: Option<&str>, extra: &[String]) -> Option<String> {
    let mut seen = std::collections::HashSet::new();
    let mut sections: Vec<(&'static str, Vec<String>)> = Vec::new();

    // 去重仍按原文，展示可以带时间前缀：同一条事实在不同时间点重复出现时，
    // 时间前缀会让它看起来是两句不同的话，去重会失效。
    let mut push = |label: &'static str, key: &str, display: String| {
        let key = key.trim();
        if key.is_empty() || !seen.insert(key.to_string()) {
            return;
        }
        if let Some((_, items)) = sections.iter_mut().find(|(name, _)| *name == label) {
            items.push(display);
        } else {
            sections.push((label, vec![display]));
        }
    };

    // 故事内时间已从叙事面移除：记忆只带事实本身，不再加时间前缀。
    let timed =
        |record: &dimworld_domain::MemoryRecord| -> String { record.text.trim().to_string() };

    for hit in &bundle.global {
        push("全局", &hit.record.text, timed(&hit.record));
    }
    for hit in &bundle.character {
        push("角色", &hit.record.text, timed(&hit.record));
    }
    for hit in &bundle.chat {
        push("本会话", &hit.record.text, timed(&hit.record));
    }
    for hit in &bundle.group {
        push("群共享", &hit.record.text, timed(&hit.record));
    }
    for hit in &bundle.group_member {
        push("成员私有", &hit.record.text, timed(&hit.record));
    }
    for hit in &bundle.world {
        push("世界", &hit.record.text, timed(&hit.record));
    }
    if let Some(summary) = summary.map(str::trim).filter(|s| !s.is_empty()) {
        push("会话摘要", summary, summary.to_string());
    }
    for item in extra.iter().map(String::as_str).map(str::trim) {
        if !item.is_empty() {
            push("对话片段", item, item.to_string());
        }
    }

    if sections.is_empty() {
        return None;
    }
    let mut out = String::new();
    for (label, items) in sections {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&format!("[记忆｜{label}]\n"));
        for item in items {
            out.push_str("- ");
            out.push_str(&item);
            out.push('\n');
        }
    }
    Some(out.trim_end().to_string())
}

#[cfg(test)]
mod tests;
