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

use dimworld_domain::{
    ActorBelief, CharacterCard, ChatFile, ChatMessage, ChatSettings, DEFAULT_PROMPT_ORDER,
    GenerationPreset, Group, InstructSettings, MemoryBundle, MemoryKind, MemoryScope,
    PromptSection, RegexRule, RegexTarget, WorldInfoEntry,
};
use dimworld_llm::{ChatDelta, ChatRequest, InMessage, LlmError, ModelPort};
use dimworld_prompt::{
    MacroTime, PromptInput, PromptPlan, PromptSettings, TokenizerKind, WorldInfoTiming,
    compile_continue_with_memory, compile_with_memory, count_tokens,
};
use dimworld_store::{Store, StoreError};
use serde::{Deserialize, Serialize};

pub mod story_time;

#[cfg(windows)]
#[repr(C)]
struct WinSystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[cfg(windows)]
unsafe extern "system" {
    fn GetLocalTime(time: *mut WinSystemTime);
}

/// 宏使用的时间快照。Windows 走 `GetLocalTime`，Unix 走 `localtime_r`，
/// 都是本地时区——宏是给人看的，「现在是下午三点」指玩家本地三点。
/// 只认这两种平台：其它平台回退 UTC，不为了一个宏引入时区数据库。
///
/// Unix 分支在 Ubuntu 22.04 / glibc 2.35 上实测过（2026-11-29）：
/// `TZ=America/New_York` 得 EST(-0500)、`TZ=Europe/Berlin` 得 CET(+0100)、
/// `TZ=UTC0` 得 UTC，说明它确实按 `TZ` 走而不是恒定 UTC。注意两点：
/// 一是 glibc 只在 `tzset` 之后读一次 `TZ`，进程内改环境变量不会自动生效
/// （本项目启动后不改，够用）；二是如果镜像的 `zoneinfo/Etc/UTC` 被换成
/// 别的地区数据，`TZ=UTC` 会显示错的偏移——那是镜像问题，不是实现问题。
pub fn macro_time_now() -> MacroTime {
    #[cfg(windows)]
    {
        let mut raw = WinSystemTime {
            year: 0,
            month: 0,
            day_of_week: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        };
        unsafe { GetLocalTime(&mut raw) };
        let weekday = WEEKDAYS
            .get(raw.day_of_week as usize)
            .copied()
            .unwrap_or("Sunday");
        MacroTime {
            time: format!("{:02}:{:02}", raw.hour, raw.minute),
            date: format!("{:04}-{:02}-{:02}", raw.year, raw.month, raw.day),
            weekday: weekday.into(),
            isotime: format!("{:02}:{:02}", raw.hour, raw.minute),
            isodate: format!("{:04}-{:02}-{:02}", raw.year, raw.month, raw.day),
        }
    }
    #[cfg(all(not(windows), unix))]
    {
        let seconds = unix_now_seconds();
        let (year, month, day, hour, minute, weekday) = unix_local_parts(seconds);
        MacroTime {
            time: format!("{hour:02}:{minute:02}"),
            date: format!("{year:04}-{month:02}-{day:02}"),
            weekday: weekday.into(),
            isotime: format!("{hour:02}:{minute:02}"),
            isodate: format!("{year:04}-{month:02}-{day:02}"),
        }
    }
    #[cfg(all(not(windows), not(unix)))]
    {
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let days = seconds.div_euclid(86_400);
        let secs = seconds.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        let hour = secs / 3_600;
        let minute = (secs % 3_600) / 60;
        MacroTime {
            time: format!("{hour:02}:{minute:02}"),
            date: format!("{year:04}-{month:02}-{day:02}"),
            weekday: weekday_from_days(days).into(),
            isotime: format!("{hour:02}:{minute:02}"),
            isodate: format!("{year:04}-{month:02}-{day:02}"),
        }
    }
}

const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

#[cfg(not(windows))]
fn unix_now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 1970-01-01 是周四，所以 `days % 7 == 0` 对应 Thursday。
#[cfg(not(windows))]
fn weekday_from_days(days: i64) -> &'static str {
    const ORDER: [&str; 7] = [
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
    ];
    ORDER[(days.rem_euclid(7)) as usize]
}

/// 取本地年月日时分与星期；`localtime_r` 失败（TZ 坏、容器缺 zoneinfo）时
/// 退回 UTC，宁可差几个小时也不要让宏渲染直接崩掉。
#[cfg(all(not(windows), unix))]
fn unix_local_parts(seconds: i64) -> (i64, u32, u32, u32, u32, &'static str) {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let stamp: libc::time_t = seconds as libc::time_t;
    let local = unsafe { libc::localtime_r(&stamp, &mut tm) };
    if local.is_null() {
        let days = seconds.div_euclid(86_400);
        let secs = seconds.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        return (
            year,
            month,
            day,
            (secs / 3_600) as u32,
            ((secs % 3_600) / 60) as u32,
            weekday_from_days(days),
        );
    }
    (
        tm.tm_year as i64 + 1900,
        tm.tm_mon as u32 + 1,
        tm.tm_mday as u32,
        tm.tm_hour as u32,
        tm.tm_min as u32,
        WEEKDAYS[(tm.tm_wday.rem_euclid(7)) as usize],
    )
}

#[cfg(not(windows))]
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + i64::from(m <= 2), m as u32, d as u32)
}

fn clip_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let clipped: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{clipped}…")
}

/// 校验用户写的正则，API 保存规则时先过这一关，避免坏规则拖垮生成。
pub fn validate_regex(pattern: &str) -> Result<(), String> {
    regex::Regex::new(pattern)
        .map(|_| ())
        .map_err(|err| format!("正则无效: {err}"))
}

/// 模型有时会模仿上下文模板的发言者标签，把
/// `[assistant|角色]` / `【char|角色】` 原样吐到正文开头。这里只清理
/// 明确属于 assistant/char/bot 一类角色的前导标签，不碰 `[OOC]`、
/// `[场景]` 这类正常正文。
pub fn strip_leading_assistant_tag(text: &str) -> String {
    let trimmed = text.trim_start();
    let parsed = trimmed
        .strip_prefix('[')
        .and_then(|body| body.split_once(']'))
        .or_else(|| {
            trimmed
                .strip_prefix('【')
                .and_then(|body| body.split_once('】'))
        });
    let Some((tag, rest)) = parsed else {
        return text.to_string();
    };
    let role = tag
        .split(['|', ':', '/', '：'])
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if !matches!(
        role.as_str(),
        "assistant" | "char" | "character" | "bot" | "model" | "ai"
    ) {
        return text.to_string();
    }
    let body = rest.trim_start();
    if body.is_empty() {
        text.to_string()
    } else {
        body.to_string()
    }
}

/// 角色卡自带 regex：placement 1=用户输入，2=AI 输出。
/// 正则写成 `/pattern/flags` 或裸 pattern；坏规则跳过，不影响整轮生成。
pub fn apply_character_regex_scripts(
    card: &CharacterCard,
    text: &str,
    target: RegexTarget,
) -> String {
    let mut out = text.to_string();
    for script in &card.regex_scripts {
        if !script.enabled {
            continue;
        }
        let placement = match target {
            RegexTarget::UserInput => 1,
            RegexTarget::Assistant => 2,
            // Both 是为了给测试/调用方一个不区分端点的入口；按全部脚本执行。
            RegexTarget::Both => 0,
        };
        if placement != 0 && !script.placement.is_empty() && !script.placement.contains(&placement)
        {
            continue;
        }
        let Some(pattern) = compile_card_regex(&script.find) else {
            continue;
        };
        out = pattern
            .replace_all(&out, script.replace.as_str())
            .into_owned();
    }
    out
}

fn compile_card_regex(find: &str) -> Option<regex::Regex> {
    let find = find.trim();
    let (body, flags) = if find.starts_with('/') {
        find.rfind('/')
            .map(|end| (&find[1..end], &find[end + 1..]))?
    } else {
        (find, "")
    };
    let mut prefix = String::new();
    if flags.contains('i') {
        prefix.push_str("(?i)");
    }
    if flags.contains('m') {
        prefix.push_str("(?m)");
    }
    if flags.contains('s') {
        prefix.push_str("(?s)");
    }
    regex::Regex::new(&format!("{prefix}{body}")).ok()
}

/// 按作用位置套用规则。单条坏规则直接跳过，不影响其它规则和整轮生成。
pub fn apply_regex_rules(rules: &[RegexRule], text: &str, target: RegexTarget) -> String {
    let mut out = text.to_string();
    for rule in rules {
        if !rule.enabled {
            continue;
        }
        let applies = rule.target == target || rule.target == RegexTarget::Both;
        if !applies {
            continue;
        }
        let Ok(re) = regex::Regex::new(&rule.pattern) else {
            continue;
        };
        out = re.replace_all(&out, rule.replacement.as_str()).into_owned();
    }
    out
}

fn parse_extracted_facts(text: &str) -> Result<Vec<ExtractedFact>, EngineError> {
    let text = text.trim();
    let start = text
        .find('[')
        .ok_or_else(|| EngineError::BadMemoryOutput("找不到 JSON 数组".into()))?;
    let end = text
        .rfind(']')
        .ok_or_else(|| EngineError::BadMemoryOutput("找不到 JSON 数组结尾".into()))?;
    if end <= start {
        return Err(EngineError::BadMemoryOutput("JSON 数组为空".into()));
    }
    let value: serde_json::Value = serde_json::from_str(&text[start..=end])
        .map_err(|err| EngineError::BadMemoryOutput(err.to_string()))?;
    let items = value
        .as_array()
        .ok_or_else(|| EngineError::BadMemoryOutput("顶层不是数组".into()))?;
    let mut facts = Vec::new();
    for item in items.iter().take(20) {
        let text = item
            .get("text")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .trim();
        if text.is_empty() {
            continue;
        }
        let kind = item
            .get("kind")
            .cloned()
            .and_then(|value| serde_json::from_value::<MemoryKind>(value).ok())
            .unwrap_or(MemoryKind::Fact);
        let subject = item
            .get("subject")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let importance = item
            .get("importance")
            .and_then(|value| value.as_u64())
            .unwrap_or(70)
            .min(100) as u8;
        let confidence = item
            .get("confidence")
            .and_then(|value| value.as_f64())
            .unwrap_or(0.75)
            .clamp(0.0, 1.0) as f32;
        let supersedes = item
            .get("supersedes")
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|value| value.as_str())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let in_world_time = item
            .get("time")
            .or_else(|| item.get("in_world_time"))
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        facts.push(ExtractedFact {
            kind,
            text: text.to_string(),
            subject,
            importance,
            confidence,
            supersedes,
            in_world_time,
        });
    }
    Ok(facts)
}

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub model: String,
    /// 仅用于 `/api/server` 展示；真正的网络地址在 ModelPort 实现里。
    pub api_base: String,
    pub max_context: usize,
    pub reserved_tokens: usize,
    pub world_info_budget_ratio: f32,
    pub scan_depth: usize,
    /// 预算计数方式；默认模型 gpt-4o-mini 对应 o200k_base。
    pub tokenizer: TokenizerKind,
    /// 是否把世界书激活内容再喂给下一轮扫描。
    pub recursive_world_info: bool,
    pub max_recursion_steps: usize,
    /// 首次扫描激活不足时逐步加深，直到达到该数量；0 关闭。
    pub world_info_min_activations: usize,
    /// 最小激活加深的绝对深度上限；0 表示到聊天开头。
    pub world_info_min_activations_depth_max: usize,
    /// 世界书分组评分默认开关；条目自己的 `useGroupScoring` 仍可覆盖。
    pub world_info_use_group_scoring: bool,
    pub preset: GenerationPreset,
    /// 默认世界书名；角色同名世界书会自动合并。
    pub world_name: String,
    /// 用户显示名（{{user}} 宏）。
    pub user_name: String,
    /// 用户 persona 描述，作为 system 注入。
    pub persona_description: String,
    /// 作者注释的 depth，默认 4。
    pub author_note_depth: usize,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            model: "gpt-4o-mini".into(),
            api_base: String::new(),
            max_context: 8192,
            reserved_tokens: 512,
            world_info_budget_ratio: 0.25,
            scan_depth: 2,
            tokenizer: TokenizerKind::O200k,
            recursive_world_info: false,
            max_recursion_steps: 3,
            world_info_min_activations: 0,
            world_info_min_activations_depth_max: 0,
            world_info_use_group_scoring: true,
            preset: GenerationPreset::default(),
            world_name: "default".into(),
            user_name: "User".into(),
            persona_description: String::new(),
            author_note_depth: 4,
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
    fn from_preset(preset: &dimworld_domain::GenerationPreset) -> Self {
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
    pub memory: &'a MemoryBundle,
    pub extra_memory: &'a [String],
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
    pub extra_memory: &'a [String],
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

impl Engine {
    pub fn new(store: Store, model: Arc<dyn ModelPort>, config: EngineConfig) -> Self {
        Self {
            store,
            model,
            config,
        }
    }

    /// 用引擎当前 tokenizer 计数。API 记账和上下文预览都走同一把尺子。
    pub fn count_tokens(&self, text: &str) -> usize {
        count_tokens(text, self.config.tokenizer)
    }

    /// 读角色卡/聊天/世界书 → 编译本轮 prompt。
    pub fn build_context(
        &self,
        character_id: &str,
        chat_id: &str,
        user_input: &str,
        author_note: Option<&str>,
    ) -> Result<PromptBuild, EngineError> {
        let chat = self.store.load_chat(character_id, chat_id)?;
        self.build_context_from_chat(character_id, &chat, user_input, author_note, false)
    }

    /// continue：不追加 user 消息，让模型从最后一条 assistant 接着写。
    pub fn build_context_continue(
        &self,
        character_id: &str,
        chat_id: &str,
        author_note: Option<&str>,
    ) -> Result<PromptBuild, EngineError> {
        let chat = self.store.load_chat(character_id, chat_id)?;
        self.build_context_from_chat(character_id, &chat, "", author_note, true)
    }

    /// 用当前模型把“旧消息 + 已有摘要”压缩成一段新的长期摘要。
    ///
    /// 这里只生成候选文本，不写回聊天；由 API/UI 让用户确认后再保存到
    /// `ChatSettings.memory_summary`。最近的 `keep_recent` 条消息留给正常上下文，
    /// 不进入摘要请求。
    pub async fn summarize_memory(
        &self,
        character_id: &str,
        chat_id: &str,
        keep_recent: usize,
    ) -> Result<MemorySummary, EngineError> {
        let character = self.store.load_character(character_id)?;
        let chat = self.store.load_chat(character_id, chat_id)?;
        let settings = self.effective_settings(&chat);
        let keep_recent = keep_recent.min(200);

        let history: Vec<_> = chat
            .messages
            .iter()
            .filter(|m| !m.is_system && !m.active_text().trim().is_empty())
            .collect();
        if history.len() <= keep_recent {
            return Err(EngineError::NotEnoughHistory);
        }
        let older = &history[..history.len() - keep_recent];
        let user_name = settings.user_name.as_str();
        let char_name = character.name.as_str();
        let previous = settings
            .memory_summary
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        // 摘要请求本身也要有预算；优先保留更近的旧消息，避免把整个旧历史
        // 一次性塞给上游。单条消息过长时截断，不让一条水聊占满预算。
        let prompt_budget = self.config.max_context.saturating_sub(1600).max(600);
        let mut used_tokens = previous
            .map(|text| count_tokens(text, self.config.tokenizer))
            .unwrap_or(0)
            + 48;
        let mut selected: Vec<String> = Vec::new();
        for message in older.iter().rev() {
            let speaker = if message.is_user {
                user_name
            } else {
                char_name
            };
            let text = clip_chars(message.active_text(), 1800);
            let line = format!("{speaker}：{text}");
            let cost = count_tokens(&line, self.config.tokenizer);
            if used_tokens + cost > prompt_budget && !selected.is_empty() {
                break;
            }
            used_tokens += cost;
            selected.push(line);
        }
        selected.reverse();

        let mut payload = String::new();
        if let Some(summary) = previous {
            payload.push_str("已有长期摘要：\n");
            payload.push_str(summary);
            payload.push_str("\n\n");
        }
        payload.push_str("待压缩的旧消息：\n");
        payload.push_str(&selected.join("\n"));
        payload.push_str(
            "\n\n请把已有摘要与新消息合并成新的长期摘要。只输出摘要正文，不要标题、分析或前后说明。",
        );

        let request = ChatRequest {
            model: self.config.model.clone(),
            messages: vec![
                InMessage::new(
                    "system",
                    "你是角色扮演对话的长期记忆压缩器。只记录已发生的事实：人物、关系、地点、目标、承诺、物品、伤势和未解决的冲突。不要写对白、心理描写或评价，不要编造；使用原对话的主要语言；第三人称，按时间顺序，尽量简短，保留专有名词。",
                ),
                InMessage::new("user", payload),
            ],
            temperature: 0.2,
            top_p: 0.9,
            max_tokens: Some(700),
            frequency_penalty: 0.0,
            presence_penalty: 0.0,
            top_k: None,
            min_p: 0.0,
            repetition_penalty: 1.0,
            dynatemp_range: 0.0,
            dynatemp_exponent: 1.0,
            logit_bias: std::collections::BTreeMap::new(),
            reasoning_effort: None,
            stop: Vec::new(),
            tools: Vec::new(),
        };

        let mut stream = self.model.stream_chat(request).await?;
        let mut text = String::new();
        while let Some(chunk) = stream.next().await {
            if let ChatDelta::Content(piece) = chunk? {
                text.push_str(&piece);
            }
        }
        let summary = text.trim().trim_start_matches("摘要：").trim().to_string();
        if summary.is_empty() {
            return Err(EngineError::EmptySummary);
        }

        Ok(MemorySummary {
            summary,
            covered_messages: selected.len(),
            total_messages: history.len(),
            keep_recent,
        })
    }

    /// 群聊摘要。`member` 为 None 时只读公开消息，产出群共享记忆；
    /// 指定成员时读“该成员能看到的公开 + 悄悄话”，产出成员私有记忆。
    pub async fn summarize_group_memory(
        &self,
        group_id: &str,
        chat_id: &str,
        keep_recent: usize,
        member: Option<&str>,
    ) -> Result<MemorySummary, EngineError> {
        let group = self.store.load_group(group_id)?;
        let chat = self.store.load_group_chat(group_id, chat_id)?;
        let keep_recent = keep_recent.min(200);
        let visible: Vec<_> = chat
            .messages
            .iter()
            .filter(|m| !m.is_system && !m.active_text().trim().is_empty())
            .filter(|m| match member {
                Some(id) => m.is_visible_to(id),
                None => m.is_visible_to(""),
            })
            .collect();
        if visible.len() <= keep_recent {
            return Err(EngineError::NotEnoughHistory);
        }
        let older = &visible[..visible.len() - keep_recent];
        let scope = match member {
            Some(id) => MemoryScope::GroupMember {
                group_id: group.id.clone(),
                character_id: id.to_string(),
            },
            None => MemoryScope::Group {
                group_id: group.id.clone(),
            },
        };
        let previous = self
            .store
            .load_memory(&scope)
            .unwrap_or_default()
            .into_iter()
            .filter(|record| record.kind == MemoryKind::Summary)
            .max_by_key(|record| record.updated_at_ms)
            .map(|record| record.text);
        let user_name = chat
            .header
            .get("user_name")
            .and_then(|value| value.as_str())
            .unwrap_or("User")
            .to_string();
        let prompt_budget = self.config.max_context.saturating_sub(1600).max(600);
        let mut used_tokens = previous
            .as_deref()
            .map(|text| count_tokens(text, self.config.tokenizer))
            .unwrap_or(0)
            + 48;
        let mut selected: Vec<String> = Vec::new();
        for message in older.iter().rev() {
            let speaker = if message.is_user {
                user_name.as_str()
            } else {
                message.name.as_str()
            };
            let text = clip_chars(message.active_text(), 1600);
            let line = format!("{speaker}：{text}");
            let cost = count_tokens(&line, self.config.tokenizer);
            if used_tokens + cost > prompt_budget && !selected.is_empty() {
                break;
            }
            used_tokens += cost;
            selected.push(line);
        }
        selected.reverse();

        let mut payload = String::new();
        payload.push_str(&format!("群聊：{}\n", group.name));
        if let Some(summary) = previous {
            payload.push_str("已有群摘要：\n");
            payload.push_str(&summary);
            payload.push_str("\n\n");
        }
        payload.push_str("待压缩的消息：\n");
        payload.push_str(&selected.join("\n"));
        payload.push_str(
            "\n\n请输出新的摘要。只写群内共同经历的事实：谁做了什么、关系变化、承诺、冲突、地点与物品状态。不要写对白、心理描写或评价；不要编造；使用原对话的主要语言；第三人称，按时间顺序。",
        );
        let request = ChatRequest {
            model: self.config.model.clone(),
            messages: vec![
                InMessage::new(
                    "system",
                    if member.is_some() {
                        "你是多人角色扮演的成员私有记忆压缩器。只记录该成员亲眼所见、亲耳所听或自己做过的事，不要把别人的悄悄话写进来。"
                    } else {
                        "你是多人角色扮演群聊的共享记忆压缩器。只记录所有成员都看见的公开事实，不要包含任何悄悄话。"
                    },
                ),
                InMessage::new("user", payload),
            ],
            temperature: 0.2,
            top_p: 0.9,
            max_tokens: Some(700),
            frequency_penalty: 0.0,
            presence_penalty: 0.0,
            top_k: None,
            min_p: 0.0,
            repetition_penalty: 1.0,
            dynatemp_range: 0.0,
            dynatemp_exponent: 1.0,
            logit_bias: std::collections::BTreeMap::new(),
            reasoning_effort: None,
            stop: Vec::new(),
            tools: Vec::new(),
        };
        let mut stream = self.model.stream_chat(request).await?;
        let mut text = String::new();
        while let Some(chunk) = stream.next().await {
            if let ChatDelta::Content(piece) = chunk? {
                text.push_str(&piece);
            }
        }
        let summary = text.trim().trim_start_matches("摘要：").trim().to_string();
        if summary.is_empty() {
            return Err(EngineError::EmptySummary);
        }
        Ok(MemorySummary {
            summary,
            covered_messages: selected.len(),
            total_messages: visible.len(),
            keep_recent,
        })
    }

    /// 从一段已经按可见性过滤过的 transcript 里抽取候选事实。
    /// 不写盘，不决定 scope；调用方负责去重和保存。
    pub async fn extract_memory_facts(
        &self,
        transcript: &str,
        context_hint: &str,
    ) -> Result<Vec<ExtractedFact>, EngineError> {
        let transcript = transcript.trim();
        if transcript.is_empty() {
            return Err(EngineError::NotEnoughHistory);
        }
        let system = "你是角色扮演长期记忆抽取器。只抽取对话里明确发生、明确说出的事实：身份、关系、承诺、偏好、秘密、地点/物品/伤势变化。不要写对白、心理描写、推测或评价，不要编造。使用原对话的主要语言。只输出 JSON 数组，不要 Markdown、标题或解释。数组元素格式：{\"kind\":\"fact|event|relationship|promise|preference|secret|world_state\",\"text\":\"第三人称一句话\",\"subject\":\"user|character:<id>|group:<id>|world:<id>|null\",\"importance\":0到100,\"confidence\":0到1,\"time\":\"故事内时间原样照抄\",\"supersedes\":[\"旧记忆 id\"]}。time 只填对话里明确写出的故事内时间（如“第 3 天傍晚”“冬月初七”“三天后”），照抄原文不要换算成日期；没有明确时间就省略这个字段，不要猜。只有新事实明确否定、替换或更新某条已知记忆时才填 supersedes，否则省略该字段；没有可抽取的事实就输出 []。";
        let payload = format!(
            "上下文：{context_hint}\n\n只能从下面的 transcript 抽取；不要引用 transcript 之外的信息。\n\n{transcript}"
        );
        let request = ChatRequest {
            model: self.config.model.clone(),
            messages: vec![
                InMessage::new("system", system),
                InMessage::new("user", payload),
            ],
            temperature: 0.15,
            top_p: 0.9,
            max_tokens: Some(900),
            frequency_penalty: 0.0,
            presence_penalty: 0.0,
            top_k: None,
            min_p: 0.0,
            repetition_penalty: 1.0,
            dynatemp_range: 0.0,
            dynatemp_exponent: 1.0,
            logit_bias: std::collections::BTreeMap::new(),
            reasoning_effort: None,
            stop: Vec::new(),
            tools: Vec::new(),
        };
        let mut stream = self.model.stream_chat(request).await?;
        let mut text = String::new();
        while let Some(chunk) = stream.next().await {
            if let ChatDelta::Content(piece) = chunk? {
                text.push_str(&piece);
            }
        }
        parse_extracted_facts(&text)
    }

    /// 用当前模型翻译一段文本。它不写聊天，只返回候选译文；
    /// 保留原文中的专有名词、语气和换行，不添加解释。
    pub async fn translate(
        &self,
        text: &str,
        target_language: &str,
    ) -> Result<String, EngineError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(EngineError::EmptyTranslation);
        }
        let language = if target_language.trim().is_empty() {
            "简体中文"
        } else {
            target_language.trim()
        };
        let request = ChatRequest {
            model: self.config.model.clone(),
            messages: vec![
                InMessage::new(
                    "system",
                    "你是角色扮演对话的翻译器。只输出译文，不要标题、解释、注释或前后说明。保留原文的换行、称谓、专有名词、语气和角色口吻；不要改写剧情，不要添加原文没有的信息。",
                ),
                InMessage::new(
                    "user",
                    format!("把下面这段文本翻译成{language}：\n\n{text}"),
                ),
            ],
            temperature: 0.2,
            top_p: 0.9,
            max_tokens: Some(1200),
            frequency_penalty: 0.0,
            presence_penalty: 0.0,
            top_k: None,
            min_p: 0.0,
            repetition_penalty: 1.0,
            dynatemp_range: 0.0,
            dynatemp_exponent: 1.0,
            logit_bias: std::collections::BTreeMap::new(),
            reasoning_effort: None,
            stop: Vec::new(),
            tools: Vec::new(),
        };
        let mut stream = self.model.stream_chat(request).await?;
        let mut output = String::new();
        while let Some(chunk) = stream.next().await {
            if let ChatDelta::Content(piece) = chunk? {
                output.push_str(&piece);
            }
        }
        let translated = output
            .trim()
            .trim_start_matches("译文：")
            .trim()
            .to_string();
        if translated.is_empty() {
            return Err(EngineError::EmptyTranslation);
        }
        Ok(translated)
    }

    /// 从传入的聊天快照编译，调用方可以传“截断掉最后一条回复”的副本来做 regenerate。
    pub fn build_context_from_chat(
        &self,
        character_id: &str,
        chat: &ChatFile,
        user_input: &str,
        author_note: Option<&str>,
        continue_mode: bool,
    ) -> Result<PromptBuild, EngineError> {
        self.build_context_from_chat_extra(
            character_id,
            chat,
            user_input,
            author_note,
            continue_mode,
            &[],
        )
    }

    /// 与 [`Engine::build_context_from_chat`] 相同，但额外注入向量记忆片段。
    /// 检索本身是异步的，所以由 API/宿主先查再传，核心编译器保持同步。
    pub fn build_context_from_chat_extra(
        &self,
        character_id: &str,
        chat: &ChatFile,
        user_input: &str,
        author_note: Option<&str>,
        continue_mode: bool,
        extra_memory: &[String],
    ) -> Result<PromptBuild, EngineError> {
        self.build_context_from_chat_memory(ChatContextInput {
            character_id,
            chat,
            user_input,
            author_note,
            continue_mode,
            memory: &MemoryBundle::default(),
            extra_memory,
        })
    }

    /// 单聊的多作用域记忆入口。`memory` 由 API 按 global/character/chat 召回。
    pub fn build_context_from_chat_memory(
        &self,
        input: ChatContextInput<'_>,
    ) -> Result<PromptBuild, EngineError> {
        let mut character = self.store.load_character(input.character_id)?;
        let actor = self.store.load_actor(input.character_id).ok();
        let actor_world = actor.as_ref().and_then(|actor| actor.world_id.as_deref());
        // 单聊也把阵营当作角色身份的一部分。群聊在 roster 里单独注入，
        // 这里只处理单聊，避免同一段设定重复两次。
        if let Some(faction) = actor
            .as_ref()
            .and_then(|actor| actor.faction.as_deref())
            .map(str::trim)
            .filter(|faction| !faction.is_empty())
        {
            let line = format!("【阵营】{faction}");
            if character.description.trim().is_empty() {
                character.description = line;
            } else {
                character.description = format!("{}\n\n{line}", character.description.trim_end());
            }
        }
        self.build_context_with_card(&character, actor_world, None, input)
    }

    /// 群聊：以发言者的角色卡为主，把群成员名单作为额外 system 片段注入。
    /// 群聊历史仍然按普通聊天文件保存，发言者由 API 显式指定。
    pub fn build_group_context(
        &self,
        input: GroupContextInput<'_>,
    ) -> Result<PromptBuild, EngineError> {
        self.build_group_context_with_memory(input)
    }

    /// 群聊的多作用域记忆入口。`memory` 只应包含当前发言者可见的
    /// `group_member` 私有记忆；其他成员的私有记忆由 API 过滤掉。
    pub fn build_group_context_with_memory(
        &self,
        input: GroupContextInput<'_>,
    ) -> Result<PromptBuild, EngineError> {
        let GroupContextInput {
            group,
            speaker_id,
            chat,
            user_input,
            author_note,
            continue_mode,
            extra_memory,
            memory,
            present_ids,
        } = input;
        let empty_memory = MemoryBundle::default();
        let memory = memory.unwrap_or(&empty_memory);
        if !group.contains_member(speaker_id) {
            return Err(EngineError::GroupMemberNotFound(speaker_id.to_string()));
        }
        let present_ids: &[String] = present_ids.unwrap_or(group.members.as_slice());
        let mut speaker = self.store.load_character(speaker_id)?;
        let speaker_actor = self.store.load_actor(speaker_id).ok();
        let speaker_label = speaker_actor
            .as_ref()
            .map(|actor| actor.display_name.trim())
            .filter(|name| !name.is_empty())
            .unwrap_or(&speaker.name)
            .to_string();
        let mut roster = Vec::new();
        let mut merged_fields = GroupMergedFields::default();
        let include_disabled = group.generation_mode.includes_disabled_cards();
        for member_id in present_ids {
            if member_id == speaker_id {
                continue;
            }
            if let Ok(card) = self.store.load_character(member_id) {
                let actor = self.store.load_actor(member_id).ok();
                let label = actor
                    .as_ref()
                    .map(|actor| actor.display_name.trim())
                    .filter(|name| !name.is_empty())
                    .unwrap_or(&card.name);
                let faction = actor
                    .as_ref()
                    .and_then(|actor| actor.faction.as_deref())
                    .map(str::trim)
                    .filter(|faction| !faction.is_empty())
                    .map(|faction| format!("，阵营：{faction}"))
                    .unwrap_or_default();
                let desc = clip_chars(card.description.trim(), 220);
                roster.push(format!("- {label}（{}）{faction}：{desc}", card.id));
                if group.generation_mode.merges_cards()
                    && (!group.disabled_members.contains(member_id) || include_disabled)
                {
                    merged_fields.push(&card, group);
                }
            }
        }
        if group.generation_mode.merges_cards() {
            merged_fields.apply(&mut speaker);
        }
        let mut group_note = format!(
            "\n\n[群聊场景]\n群名：{}。\n当前发言者：{}。\n在场角色：\n{}",
            group.name,
            speaker_label,
            roster.join("\n")
        );
        if let Some(faction) = speaker_actor
            .as_ref()
            .and_then(|actor| actor.faction.as_deref())
            .map(str::trim)
            .filter(|faction| !faction.is_empty())
        {
            group_note.push_str(&format!("\n当前发言者阵营：{faction}。"));
        }
        if let Some(scene) = group
            .scene_name
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            group_note.push_str(&format!("\n当前场景：{scene}。"));
        }
        if let Some(scenario) = group
            .scenario
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            group_note.push_str(&format!("\n场景设定：{scenario}"));
        }
        if let Some(world) = group
            .world_id
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            group_note.push_str(&format!("\n所属世界：{world}。"));
        }
        group_note.push_str(
            "\n请只写当前发言者这一轮的动作与对白，不要替其他角色说话，不要复述整段群聊。保持各角色称呼与关系一致。",
        );
        if speaker.description.trim().is_empty() {
            speaker.description = group_note.trim().to_string();
        } else {
            speaker.description.push_str(&group_note);
        }
        // 群聊历史里可能有“只对某个成员可见”的悄悄话；当前发言者
        // 只能看到公开消息和自己可见的消息。世界书计时仍按可见历史估算。
        let mut visible_chat = chat.clone();
        visible_chat.messages.retain(|message| {
            !message.is_hidden()
                && message.is_visible_to(speaker_id)
                && message_in_presence(message, speaker_id)
        });
        visible_chat.timing_len_hint = Some(visible_chat.messages.len() + 1);
        let world_id = group.world_id.clone().or_else(|| {
            speaker_actor
                .as_ref()
                .and_then(|actor| actor.world_id.clone())
        });
        // 演员看得到“谁让过话”，才不会把“每轮三个人都接”当成群聊默认。
        // 存在 header 里而不是聊天正文里，避免把舞台记录显示给玩家。
        let author_note_with_floor = match (author_note, chat.floor_summary(8, 4)) {
            (Some(note), Some(floor)) => Some(format!("{note}\n\n{floor}")),
            (Some(note), None) => Some(note.to_string()),
            (None, Some(floor)) => Some(floor),
            (None, None) => None,
        };
        self.build_context_with_card(
            &speaker,
            world_id.as_deref(),
            Some(group),
            ChatContextInput {
                character_id: speaker_id,
                chat: &visible_chat,
                user_input,
                author_note: author_note_with_floor.as_deref(),
                continue_mode,
                memory,
                extra_memory,
            },
        )
    }

    fn build_context_with_card(
        &self,
        character: &CharacterCard,
        world_id: Option<&str>,
        group: Option<&Group>,
        input: ChatContextInput<'_>,
    ) -> Result<PromptBuild, EngineError> {
        let ChatContextInput {
            character_id,
            chat,
            user_input,
            author_note,
            continue_mode,
            memory,
            extra_memory,
        } = input;
        let preset = self.effective_preset(chat);
        let mut settings = self.effective_settings_with_preset(chat, preset.clone());
        if chat.settings().prompt_order.is_none()
            && let Some(order) = preset.prompt_order_for_character(character_id)
        {
            settings.prompt_order = order;
        }
        // `chat_metadata.scenario` / `system_prompt` 只覆盖本会话。
        let mut effective_character = character.clone();
        if let Some(scenario) = settings
            .scenario_override
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            effective_character.scenario = scenario.to_string();
        }
        if let Some(system_prompt) = settings
            .system_prompt_override
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            effective_character.system_prompt = system_prompt.to_string();
        }
        // 场景状态和角色认知是“这一场”的硬事实，追加在角色场景之后。
        // 只注入当前发言角色自己的 belief，避免群聊里互相看穿底牌。
        let mut scene_block = chat
            .scene_state()
            .map(|state| format!("【当前场景状态】\n{}", state.render()))
            .unwrap_or_default();
        let beliefs = chat.beliefs_for(character_id);
        if !beliefs.is_empty() {
            let lines = beliefs
                .iter()
                .map(ActorBelief::render)
                .collect::<Vec<_>>()
                .join("\n");
            if !scene_block.is_empty() {
                scene_block.push_str("\n\n");
            }
            scene_block.push_str("【角色认知】\n");
            scene_block.push_str(&lines);
        }
        if !scene_block.is_empty() {
            let scenario = effective_character.scenario.trim_end();
            let scene_block = clip_chars(&scene_block, 6000);
            effective_character.scenario = if scenario.is_empty() {
                scene_block
            } else {
                format!("{scenario}\n\n{scene_block}")
            };
        }
        let world_id = settings.world_id.as_deref().or(world_id);
        let mut entries = self.world_info_for_card(&effective_character, character_id, world_id)?;
        entries.retain(|entry| !settings.disabled_world_info.contains(&entry.uid));
        entries.retain(|entry| {
            entry.applies_to_character(
                &effective_character.id,
                &effective_character.name,
                &effective_character.tags,
            )
        });
        let variables = self.store.load_variable_store(chat)?;

        let prompt_settings = PromptSettings {
            max_context: preset.max_context.max(1),
            reserved_tokens: self.config.reserved_tokens,
            world_info_budget_ratio: self.config.world_info_budget_ratio,
            scan_depth: self.config.scan_depth,
            tokenizer: self.config.tokenizer,
            recursive_world_info: self.config.recursive_world_info,
            max_recursion_steps: self.config.max_recursion_steps,
            min_activations: self.config.world_info_min_activations,
            min_activations_depth_max: self.config.world_info_min_activations_depth_max,
            use_group_scoring: self.config.world_info_use_group_scoring,
            prompt_order: settings.prompt_order.clone(),
            instruct: settings.instruct.clone(),
            timed_world_info: chat.timed_world_info(),
            world_info_timing: WorldInfoTiming {
                current_len: chat
                    .timing_len_hint
                    .unwrap_or(chat.messages.len() + usize::from(!continue_mode)),
                after_len: chat
                    .timing_len_hint
                    .map(|len| len + 1)
                    .unwrap_or(if continue_mode {
                        chat.messages.len()
                    } else {
                        chat.messages.len() + 2
                    }),
            },
            now: macro_time_now(),
            custom_prompts: settings.custom_prompts.clone(),
            variables,
            model: self.config.model.clone(),
            group_name: String::new(),
            group_members: Vec::new(),
            group_not_muted: Vec::new(),
            not_char: Vec::new(),
            extra_depth_prompts: Vec::new(),
        };
        let mut prompt_settings = prompt_settings;
        if let Some(group) = group {
            let include_disabled = group.generation_mode.includes_disabled_cards();
            let mut members = Vec::new();
            let mut not_muted = Vec::new();
            let mut extra_depth = Vec::new();
            for member_id in &group.members {
                if member_id == character_id {
                    continue;
                }
                let Ok(card) = self.store.load_character(member_id) else {
                    continue;
                };
                let disabled = group.disabled_members.contains(member_id);
                if disabled && !include_disabled {
                    continue;
                }
                members.push(card.name.clone());
                if !disabled {
                    not_muted.push(card.name.clone());
                }
                if group.generation_mode.merges_cards()
                    && let Some(depth) = card.depth_prompt.clone()
                {
                    extra_depth.push(depth);
                }
            }
            prompt_settings.group_name = group.name.clone();
            prompt_settings.not_char = members.clone();
            prompt_settings.group_members = members;
            prompt_settings.group_not_muted = not_muted;
            prompt_settings.extra_depth_prompts = extra_depth;
        }
        let author_note = author_note
            .map(ToOwned::to_owned)
            .or_else(|| settings.author_note.clone());
        let author_note = author_note.as_deref();

        let input = PromptInput {
            character: &effective_character,
            persona_name: &settings.user_name,
            persona_description: &settings.persona_description,
            chat: &chat.messages,
            world_info: &entries,
            preset: &preset,
            user_input,
            author_note,
            author_note_depth: settings.author_note_depth,
            author_note_interval: settings.author_note_interval,
            author_note_position: settings.author_note_position,
            author_note_role: settings.author_note_role,
            settings: prompt_settings,
        };
        let memory_text = render_memory(memory, settings.memory_summary.as_deref(), extra_memory);
        // 问「昨天」这类相对时间时，把那段原始记录附在记忆后面。
        // 追加而不是替换最近历史：一句话里的「她」还得靠最近几轮才定位得到。
        let memory_text = match story_time::transcript_for_query(&chat.messages, user_input) {
            Some(transcript) => Some(match memory_text {
                Some(text) => format!("{text}\n\n{transcript}"),
                None => transcript,
            }),
            None => memory_text,
        };
        let plan = {
            let memory = memory_text.as_deref();
            if continue_mode {
                compile_continue_with_memory(&input, memory)
            } else {
                compile_with_memory(&input, memory)
            }
        };

        // 变量宏是生成副作用：本地变量写回聊天 header，全局变量写回
        // data/variables.json；即使随后请求失败，也与防抖语义一致。
        let mut chat_out = chat.clone();
        chat_out.set_variables(&plan.variables.chat);
        self.store.save_global_variables(&plan.variables.global)?;

        Ok(PromptBuild {
            character: character.clone(),
            chat: chat_out,
            plan,
            settings,
            memory: memory.clone(),
        })
    }

    /// 合并聊天级覆盖和默认配置。UI 改的是 ChatSettings，真正生效在这里。
    /// 绑定 persona 时，persona 的名称/描述优先于会话里手填的 user_name。
    /// 会话绑定的预设优先；预设被删除或读取失败时回落到服务启动预设。
    pub fn effective_preset(&self, chat: &ChatFile) -> GenerationPreset {
        let name = chat.settings().preset_name;
        name.filter(|name| !name.trim().is_empty())
            .and_then(|name| self.store.load_preset(&name).ok())
            .unwrap_or_else(|| self.config.preset.clone())
    }

    pub fn effective_settings(&self, chat: &ChatFile) -> GenerationSettings {
        let preset = self.effective_preset(chat);
        self.effective_settings_with_preset(chat, preset)
    }

    fn effective_settings_with_preset(
        &self,
        chat: &ChatFile,
        preset: GenerationPreset,
    ) -> GenerationSettings {
        let overrides = chat.settings();
        let persona = overrides.persona_id.as_deref().and_then(|id| {
            self.store
                .load_personas()
                .ok()?
                .into_iter()
                .find(|persona| persona.id == id)
        });
        let user_name = persona
            .as_ref()
            .map(|persona| persona.name.clone())
            .or_else(|| overrides.user_name.clone())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| self.config.user_name.clone());
        let persona_description = persona
            .as_ref()
            .map(|persona| persona.description.clone())
            .or(overrides.persona_description.clone())
            .unwrap_or_else(|| self.config.persona_description.clone());
        let mut custom_prompts = preset.custom_prompts.clone();
        custom_prompts.extend(overrides.custom_prompts);
        GenerationSettings {
            user_name,
            persona_description,
            memory_summary: overrides.memory_summary.filter(|v| !v.trim().is_empty()),
            author_note_depth: overrides
                .author_note_depth
                .unwrap_or(self.config.author_note_depth),
            author_note: overrides.author_note,
            author_note_interval: overrides.author_note_interval.unwrap_or(1),
            author_note_position: overrides.author_note_position.unwrap_or(0),
            author_note_role: overrides.author_note_role.unwrap_or(0),
            scenario_override: overrides.scenario_override,
            system_prompt_override: overrides.system_prompt_override,
            world_id: overrides.world_id,
            temperature: overrides.temperature.unwrap_or(preset.temperature),
            top_p: overrides.top_p.unwrap_or(preset.top_p),
            max_tokens: overrides
                .max_tokens
                .unwrap_or_else(|| preset.max_tokens.max(1) as u32),
            frequency_penalty: overrides
                .frequency_penalty
                .unwrap_or(preset.frequency_penalty),
            presence_penalty: overrides
                .presence_penalty
                .unwrap_or(preset.presence_penalty),
            top_k: overrides.top_k.unwrap_or(preset.top_k),
            min_p: overrides.min_p.unwrap_or(preset.min_p),
            repetition_penalty: overrides
                .repetition_penalty
                .unwrap_or(preset.repetition_penalty),
            dynatemp_range: overrides.dynatemp_range.unwrap_or(preset.dynatemp_range),
            dynatemp_exponent: overrides
                .dynatemp_exponent
                .unwrap_or(preset.dynatemp_exponent),
            logit_bias: overrides
                .logit_bias
                .unwrap_or_else(|| preset.logit_bias.clone()),
            reasoning_effort: overrides
                .reasoning_effort
                .or_else(|| preset.reasoning_effort.clone()),
            stop: {
                let mut stop = preset.stop.clone();
                if let Some(instruct) = preset
                    .instruct
                    .as_ref()
                    .filter(|instruct| instruct.enabled && instruct.sequences_as_stop_strings)
                    && !instruct.stop_sequence.trim().is_empty()
                    && !stop.iter().any(|item| item == &instruct.stop_sequence)
                {
                    stop.push(instruct.stop_sequence.clone());
                }
                stop
            },
            disabled_world_info: overrides.disabled_world_info,
            prompt_order: overrides
                .prompt_order
                .unwrap_or_else(|| DEFAULT_PROMPT_ORDER.to_vec()),
            custom_prompts,
            instruct: overrides
                .instruct
                .filter(|instruct| instruct.enabled)
                .or_else(|| preset.instruct.clone())
                .unwrap_or_default(),
            vector_memory_enabled: overrides.vector_memory_enabled.unwrap_or(true),
        }
    }

    /// 给 UI 的默认值；聊天级没有覆盖时就是这些。
    pub fn default_chat_settings(&self) -> ChatSettings {
        ChatSettings {
            user_name: Some(self.config.user_name.clone()),
            persona_description: Some(self.config.persona_description.clone()),
            persona_id: None,
            preset_name: None,
            hidden: false,
            memory_summary: None,
            author_note: None,
            author_note_depth: Some(self.config.author_note_depth),
            author_note_interval: Some(1),
            author_note_position: Some(0),
            author_note_role: Some(0),
            scenario_override: None,
            system_prompt_override: None,
            world_id: None,
            variables: None,
            temperature: Some(self.config.preset.temperature),
            top_p: Some(self.config.preset.top_p),
            max_tokens: Some(self.config.preset.max_tokens.max(1) as u32),
            frequency_penalty: Some(self.config.preset.frequency_penalty),
            presence_penalty: Some(self.config.preset.presence_penalty),
            top_k: Some(self.config.preset.top_k),
            min_p: Some(self.config.preset.min_p),
            repetition_penalty: Some(self.config.preset.repetition_penalty),
            dynatemp_range: Some(self.config.preset.dynatemp_range),
            dynatemp_exponent: Some(self.config.preset.dynatemp_exponent),
            logit_bias: None,
            reasoning_effort: self.config.preset.reasoning_effort.clone(),
            disabled_world_info: Vec::new(),
            prompt_order: Some(DEFAULT_PROMPT_ORDER.to_vec()),
            custom_prompts: Vec::new(),
            instruct: Some(InstructSettings::default()),
            vector_memory_enabled: Some(true),
            auto_summarize_after: Some(0),
            auto_vector_index: Some(true),
        }
    }

    /// 合并默认世界书、角色卡内嵌世界书、角色同名世界书，以及演员档案绑定的世界书；
    /// 这条列表也用于舞台右栏的世界书面板，必须和生成时的实际来源一致。
    /// 按 key+content 去重。
    pub fn world_info(&self, character_id: &str) -> Result<Vec<WorldInfoEntry>, EngineError> {
        let character = self.store.load_character(character_id)?;
        let actor_world = self
            .store
            .load_actor(character_id)
            .ok()
            .and_then(|actor| actor.world_id);
        self.world_info_for_card(&character, character_id, actor_world.as_deref())
    }

    /// 群聊上下文预览/调试用的合并世界书：群世界优先，没有时才用发言者
    /// actor 的 world_id；角色卡内嵌书和默认书始终在。
    pub fn group_world_info(
        &self,
        group: &Group,
        speaker_id: &str,
    ) -> Result<Vec<WorldInfoEntry>, EngineError> {
        let speaker = self.store.load_character(speaker_id)?;
        let world_id = group.world_id.clone().or_else(|| {
            self.store
                .load_actor(speaker_id)
                .ok()
                .and_then(|actor| actor.world_id)
        });
        self.world_info_for_card(&speaker, speaker_id, world_id.as_deref())
    }

    fn world_info_for_card(
        &self,
        character: &CharacterCard,
        character_id: &str,
        world_id: Option<&str>,
    ) -> Result<Vec<WorldInfoEntry>, EngineError> {
        let default_book = self.store.load_world(&self.config.world_name)?;
        let character_book = if character_id == self.config.world_name {
            Default::default()
        } else {
            self.store.load_world(character_id)?
        };
        let extra_book = match world_id.map(str::trim).filter(|id| !id.is_empty()) {
            Some(id) if id != character_id && id != self.config.world_name => {
                self.store.load_world(id)?
            }
            _ => Default::default(),
        };
        let mut entries: Vec<_> = default_book.entries.into_values().collect();
        entries.extend(character.character_book_entries());
        entries.extend(character_book.entries.into_values());
        entries.extend(extra_book.entries.into_values());
        let mut seen = std::collections::HashSet::new();
        entries.retain(|e| seen.insert(format!("{}|{}", e.key.join(","), e.content)));
        Ok(entries)
    }

    pub fn chat_request(&self, plan: &PromptPlan) -> ChatRequest {
        self.request_with_settings(plan, SamplingParams::from_preset(&self.config.preset))
    }

    pub fn chat_request_for(&self, build: &PromptBuild) -> ChatRequest {
        self.request_with_settings(&build.plan, SamplingParams::from_settings(&build.settings))
    }

    fn request_with_settings(&self, plan: &PromptPlan, sampling: SamplingParams) -> ChatRequest {
        ChatRequest {
            model: self.config.model.clone(),
            messages: plan
                .messages
                .iter()
                .map(|m| {
                    if let Some(name) = &m.name {
                        InMessage::named(m.role.clone(), name.clone(), m.content.clone())
                    } else {
                        InMessage::new(m.role.clone(), m.content.clone())
                    }
                })
                .collect(),
            temperature: sampling.temperature,
            top_p: sampling.top_p,
            max_tokens: if sampling.max_tokens > 0 {
                Some(sampling.max_tokens as u32)
            } else {
                None
            },
            frequency_penalty: sampling.frequency_penalty,
            presence_penalty: sampling.presence_penalty,
            top_k: sampling.top_k,
            min_p: sampling.min_p,
            repetition_penalty: sampling.repetition_penalty,
            dynatemp_range: sampling.dynatemp_range,
            dynatemp_exponent: sampling.dynatemp_exponent,
            logit_bias: sampling.logit_bias,
            reasoning_effort: sampling.reasoning_effort,
            stop: sampling.stop,
            tools: Vec::new(),
        }
    }

    /// 生成前先把用户消息落盘：即使上游失败，用户输入也不会丢。
    pub fn commit_user(
        &self,
        character_id: &str,
        chat_id: &str,
        text: &str,
    ) -> Result<ChatFile, EngineError> {
        self.commit_user_as(character_id, chat_id, text, &self.config.user_name)
    }

    pub fn commit_user_as(
        &self,
        character_id: &str,
        chat_id: &str,
        text: &str,
        user_name: &str,
    ) -> Result<ChatFile, EngineError> {
        let chat =
            self.store
                .append_message(character_id, chat_id, ChatMessage::user(user_name, text))?;
        Ok(chat)
    }

    /// 生成结束后把助手消息落盘，返回最新聊天。
    pub fn commit_assistant(
        &self,
        character_id: &str,
        chat_id: &str,
        text: &str,
    ) -> Result<ChatFile, EngineError> {
        let name = self
            .store
            .load_character(character_id)
            .map(|c| c.name)
            .unwrap_or_else(|_| "Assistant".into());
        let mut message = ChatMessage::assistant(name, text);
        message.set_emotion_from_text();
        let chat = self.store.append_message(character_id, chat_id, message)?;
        Ok(chat)
    }

    /// continue 的结果接在最后一条 assistant 上，不新起一条消息。
    pub fn commit_continuation(
        &self,
        character_id: &str,
        chat_id: &str,
        text: &str,
    ) -> Result<ChatFile, EngineError> {
        let mut chat = self.store.load_chat(character_id, chat_id)?;
        let Some(index) = chat
            .messages
            .iter()
            .rposition(|m| !m.is_user && !m.is_system)
        else {
            return self.commit_assistant(character_id, chat_id, text);
        };
        let message = &mut chat.messages[index];
        let active = message.active_text().to_string();
        let merged = format!("{active}{text}");
        if message.swipes.is_empty() {
            message.swipes = vec![active];
            message.swipe_id = 0;
        }
        if let Some(slot) = message.swipes.get_mut(message.swipe_id) {
            *slot = merged.clone();
        }
        message.mes = merged;
        message.set_emotion_from_text();
        self.store.save_chat(character_id, chat_id, &chat)?;
        Ok(chat)
    }
}

/// 把多作用域记忆包、旧摘要和向量片段合成一个 memory 块。
///
/// 同一段文本只出现一次：API 返回的 chat 摘要与 `ChatSettings.memory_summary`
/// 经常会重复，提示词里不应该重复占 token。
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

    let timed = |record: &dimworld_domain::MemoryRecord| -> String {
        match record
            .in_world_time
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(time) => format!("[{time}] {}", record.text.trim()),
            None => record.text.trim().to_string(),
        }
    };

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
mod tests {
    use std::sync::Arc;

    use dimworld_llm::{ChatRequest, ChatStream, LlmError};
    use dimworld_store::write_card_png;
    use uuid::Uuid;

    use super::*;
    use dimworld_domain::{
        ActorBelief, FloorEvent, MemoryHit, MemoryRecord, Persona, SceneState, TimedWorldEffect,
        TimedWorldInfo, WorldInfoBook,
    };

    struct NullModel;

    #[async_trait::async_trait]
    impl ModelPort for NullModel {
        async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
            Ok(ChatStream::new(futures_util::stream::empty()))
        }
    }

    #[tokio::test]
    async fn summarizes_group_without_leaking_whispers() {
        let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        for (id, name) in [("lyra", "Lyra"), ("rowan", "Rowan")] {
            let card = CharacterCard {
                id: id.into(),
                name: name.into(),
                ..Default::default()
            };
            store.save_character_json(&card).unwrap();
        }
        let group = Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            members: vec!["lyra".into(), "rowan".into()],
            ..Default::default()
        };
        store.save_group(&group).unwrap();
        let mut secret = ChatMessage::user("User", "我只告诉 Lyra：钥匙在钟楼。");
        secret.set_visibility(true, &["lyra".to_string()]);
        let chat = ChatFile {
            header: serde_json::json!({ "user_name": "User", "character_name": "北境旅店" }),
            messages: vec![
                ChatMessage::assistant("Lyra", "炉火很旺。"),
                ChatMessage::user("User", "今晚住店。"),
                secret,
                ChatMessage::assistant("Rowan", "我去牵马。"),
                ChatMessage::user("User", "明早出发。"),
            ],
            ..Default::default()
        };
        store.save_group_chat("inn", "night", &chat).unwrap();

        let seen = Arc::new(std::sync::Mutex::new(String::new()));
        let engine = Engine::new(
            store,
            Arc::new(SummaryModel { seen: seen.clone() }),
            EngineConfig::default(),
        );
        let shared = engine
            .summarize_group_memory("inn", "night", 1, None)
            .await
            .unwrap();
        assert!(shared.summary.contains("traveler"));
        let shared_prompt = seen.lock().unwrap().clone();
        assert!(!shared_prompt.contains("钥匙在钟楼"));

        let member = engine
            .summarize_group_memory("inn", "night", 1, Some("lyra"))
            .await
            .unwrap();
        assert!(member.summary.contains("traveler"));
        let member_prompt = seen.lock().unwrap().clone();
        assert!(member_prompt.contains("钥匙在钟楼"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn builds_prompt_from_disk() {
        let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        let card = serde_json::json!({
            "data": { "name": "Seraphina", "description": "A knight.", "first_mes": "Well met." }
        });
        let png = write_card_png(&card.to_string(), 1).unwrap();
        store.import_png(&png, Some("seraphina")).unwrap();

        let engine = Engine::new(store, Arc::new(NullModel), EngineConfig::default());
        let build = engine
            .build_context("seraphina", "default", "Hello", None)
            .unwrap();
        assert_eq!(build.plan.messages.last().unwrap().content, "Hello");
        assert!(build.plan.messages[0].content.contains("Seraphina"));

        let _ = std::fs::remove_dir_all(&root);
    }

    struct SummaryModel {
        seen: Arc<std::sync::Mutex<String>>,
    }

    #[async_trait::async_trait]
    impl ModelPort for SummaryModel {
        async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
            if let Some(user) = request.messages.get(1) {
                *self.seen.lock().unwrap() = user.content.clone();
            }
            Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
                ChatDelta::Content(
                    "The traveler met Seraphina and promised to deliver a letter.".to_string(),
                ),
            )])))
        }
    }

    #[tokio::test]
    async fn summarizes_old_messages_without_recent_tail() {
        let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        let card = serde_json::json!({
            "data": { "name": "Seraphina", "description": "A knight.", "first_mes": "Well met." }
        });
        let png = write_card_png(&card.to_string(), 1).unwrap();
        store.import_png(&png, Some("seraphina")).unwrap();

        let chat = ChatFile {
            messages: vec![
                ChatMessage::assistant("Seraphina", "old greeting"),
                ChatMessage::user("User", "old question one"),
                ChatMessage::assistant("Seraphina", "old answer one"),
                ChatMessage::user("User", "old question two"),
                ChatMessage::assistant("Seraphina", "old answer two"),
                ChatMessage::user("User", "old question three"),
                ChatMessage::user("User", "recent question"),
                ChatMessage::assistant("Seraphina", "recent answer"),
            ],
            ..Default::default()
        };
        store.save_chat("seraphina", "default", &chat).unwrap();

        let seen = Arc::new(std::sync::Mutex::new(String::new()));
        let engine = Engine::new(
            store,
            Arc::new(SummaryModel { seen: seen.clone() }),
            EngineConfig::default(),
        );
        let result = engine
            .summarize_memory("seraphina", "default", 2)
            .await
            .unwrap();

        let payload = seen.lock().unwrap().clone();
        assert!(payload.contains("old question one"));
        assert!(!payload.contains("recent question"));
        assert_eq!(result.covered_messages, 6);
        assert_eq!(result.total_messages, 8);
        assert_eq!(result.keep_recent, 2);
        assert!(result.summary.contains("deliver a letter"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn chat_settings_override_engine_defaults() {
        let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        let card = serde_json::json!({
            "data": { "name": "Seraphina", "description": "A knight.", "first_mes": "Well met." }
        });
        let png = write_card_png(&card.to_string(), 1).unwrap();
        store.import_png(&png, Some("seraphina")).unwrap();

        let mut chat = ChatFile::default();
        chat.set_settings(&ChatSettings {
            user_name: Some("旅人".into()),
            persona_description: Some("A quiet traveler.".into()),
            memory_summary: Some("The traveler arrived at the forest inn.".into()),
            temperature: Some(1.15),
            top_p: Some(0.9),
            max_tokens: Some(280),
            disabled_world_info: vec![9],
            prompt_order: Some(vec![
                PromptSection::Persona,
                PromptSection::Memory,
                PromptSection::ChatHistory,
                PromptSection::System,
            ]),
            ..Default::default()
        });
        store.save_chat("seraphina", "default", &chat).unwrap();

        let engine = Engine::new(store, Arc::new(NullModel), EngineConfig::default());
        let build = engine
            .build_context("seraphina", "default", "Hello", None)
            .unwrap();
        assert_eq!(build.settings.user_name, "旅人");
        assert_eq!(build.settings.temperature, 1.15);
        assert_eq!(build.settings.max_tokens, 280);
        assert_eq!(
            build.settings.prompt_order,
            vec![
                PromptSection::Persona,
                PromptSection::Memory,
                PromptSection::ChatHistory,
                PromptSection::System
            ]
        );
        assert_eq!(
            build.plan.messages.first().unwrap().content,
            "A quiet traveler."
        );
        assert!(!build.plan.messages.iter().any(|m| m.content == "A knight."));
        assert!(
            build
                .plan
                .messages
                .iter()
                .any(|m| m.content == "A quiet traveler.")
        );
        assert!(build.plan.messages.iter().any(|m| {
            m.content
                .contains("The traveler arrived at the forest inn.")
        }));
        assert!(build.plan.stats.memory_tokens > 0);
        let request = engine.chat_request_for(&build);
        assert_eq!(request.temperature, 1.15);
        assert_eq!(request.top_p, 0.9);
        assert_eq!(request.max_tokens, Some(280));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn preset_and_chat_custom_prompts_are_merged_in_order() {
        use dimworld_domain::{CustomPrompt, PromptPosition};

        let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        let mut config = EngineConfig::default();
        config.preset.custom_prompts = vec![CustomPrompt {
            id: "preset-rule".into(),
            name: "预设规则".into(),
            content: "PRESET-RULE".into(),
            role: "system".into(),
            section: PromptSection::System,
            position: PromptPosition::Before,
            order: 1,
            depth: None,
            enabled: true,
        }];
        let engine = Engine::new(store, Arc::new(NullModel), config);
        let mut chat = ChatFile::default();
        chat.set_settings(&ChatSettings {
            custom_prompts: vec![CustomPrompt {
                id: "chat-rule".into(),
                name: "会话规则".into(),
                content: "CHAT-RULE".into(),
                role: "system".into(),
                section: PromptSection::System,
                position: PromptPosition::After,
                order: 2,
                depth: None,
                enabled: true,
            }],
            ..Default::default()
        });
        let bound = engine.effective_settings(&chat);
        assert_eq!(bound.custom_prompts.len(), 2);
        assert_eq!(bound.custom_prompts[0].content, "PRESET-RULE");
        assert_eq!(bound.custom_prompts[1].content, "CHAT-RULE");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn preset_prompt_order_applies_until_chat_saves_its_own_order() {
        use dimworld_domain::{
            CustomPrompt, PromptPosition, StPromptOrderEntry, StPromptOrderGroup,
        };
        use serde_json::json;

        let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        store
            .save_preset(
                "ordered",
                &GenerationPreset {
                    custom_prompts: vec![CustomPrompt {
                        id: "main-mark".into(),
                        name: "主指令标记".into(),
                        content: "MAIN-MARK".into(),
                        role: "system".into(),
                        section: PromptSection::System,
                        position: PromptPosition::Before,
                        order: 1,
                        depth: None,
                        enabled: true,
                    }],
                    prompt_order_groups: vec![StPromptOrderGroup {
                        character_id: json!("hero"),
                        order: vec![
                            StPromptOrderEntry {
                                identifier: "chardescription".into(),
                                enabled: true,
                            },
                            StPromptOrderEntry {
                                identifier: "chathistory".into(),
                                enabled: true,
                            },
                        ],
                    }],
                    ..Default::default()
                },
            )
            .unwrap();
        store
            .save_character_json(&CharacterCard {
                id: "hero".into(),
                name: "Hero".into(),
                description: "CARD-DESC".into(),
                ..Default::default()
            })
            .unwrap();
        let engine = Engine::new(store, Arc::new(NullModel), EngineConfig::default());
        let mut chat = ChatFile::default();
        chat.set_settings(&ChatSettings {
            preset_name: Some("ordered".into()),
            ..Default::default()
        });
        let build = engine
            .build_context_from_chat("hero", &chat, "hello", None, false)
            .unwrap();
        let system = build
            .plan
            .messages
            .iter()
            .filter(|message| message.role == "system")
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(system.contains("CARD-DESC"), "system={system}");
        assert!(
            !system.contains("MAIN-MARK"),
            "预设未列出的 System 区块不应注入：{system}"
        );

        let mut settings = chat.settings();
        settings.prompt_order = Some(dimworld_domain::DEFAULT_PROMPT_ORDER.to_vec());
        chat.set_settings(&settings);
        let build = engine
            .build_context_from_chat("hero", &chat, "hello", None, false)
            .unwrap();
        let system = build
            .plan
            .messages
            .iter()
            .filter(|message| message.role == "system")
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(system.contains("MAIN-MARK"), "system={system}");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scene_state_and_private_beliefs_are_injected_into_prompt() {
        let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        store
            .save_character_json(&CharacterCard {
                id: "hero".into(),
                name: "Hero".into(),
                scenario: "CARD-SCENARIO".into(),
                ..Default::default()
            })
            .unwrap();
        let engine = Engine::new(store, Arc::new(NullModel), EngineConfig::default());
        let mut chat = ChatFile::default();
        chat.set_scene_state(&SceneState {
            day: Some(3.0),
            time_of_day: "傍晚".into(),
            location: "北境旅店".into(),
            present: vec!["hero".into(), "user".into()],
            recent_events: vec!["雪停了".into()],
            notes: "炉火烧得很旺".into(),
            image_url: None,
            updated_at_ms: 1,
        });
        chat.set_actor_beliefs(&[
            ActorBelief {
                actor_id: "hero".into(),
                target_id: "user".into(),
                attitude: "戒备但愿意合作".into(),
                trust: 42,
                knows: vec!["用户带着一把旧剑".into()],
                notes: String::new(),
            },
            ActorBelief {
                actor_id: "other".into(),
                target_id: "user".into(),
                attitude: "完全信任".into(),
                trust: 100,
                knows: vec!["别人的秘密".into()],
                notes: String::new(),
            },
        ]);
        let build = engine
            .build_context_from_chat("hero", &chat, "现在在哪？", None, false)
            .unwrap();
        let system = build
            .plan
            .messages
            .iter()
            .filter(|message| message.role == "system")
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(system.contains("CARD-SCENARIO"), "system={system}");
        assert!(system.contains("【当前场景状态】"), "system={system}");
        assert!(system.contains("第 3 天 · 傍晚"), "system={system}");
        assert!(system.contains("地点：北境旅店"), "system={system}");
        assert!(system.contains("雪停了"), "system={system}");
        assert!(system.contains("【角色认知】"), "system={system}");
        assert!(system.contains("信任：42/100"), "system={system}");
        assert!(system.contains("用户带着一把旧剑"), "system={system}");
        assert!(!system.contains("别人的秘密"), "system={system}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn chat_preset_binding_changes_sampling_and_prompt_defaults() {
        let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        store
            .save_preset(
                "night",
                &GenerationPreset {
                    temperature: 0.55,
                    story_string: "NIGHT-STORY".into(),
                    context_template: "[{{role}}] {{message}}".into(),
                    custom_prompts: vec![dimworld_domain::CustomPrompt {
                        id: "preset-rule".into(),
                        name: "预设规则".into(),
                        content: "PRESET-RULE".into(),
                        role: "system".into(),
                        section: PromptSection::System,
                        position: dimworld_domain::PromptPosition::Before,
                        order: 1,
                        depth: None,
                        enabled: true,
                    }],
                    ..Default::default()
                },
            )
            .unwrap();
        let engine = Engine::new(store.clone(), Arc::new(NullModel), EngineConfig::default());
        let mut chat = ChatFile::default();
        chat.set_settings(&ChatSettings {
            preset_name: Some("night".into()),
            ..Default::default()
        });
        let preset = engine.effective_preset(&chat);
        assert_eq!(preset.temperature, 0.55);
        assert_eq!(preset.story_string, "NIGHT-STORY");
        let settings = engine.effective_settings(&chat);
        assert_eq!(settings.temperature, 0.55);
        assert_eq!(settings.custom_prompts.len(), 1);
        assert_eq!(settings.custom_prompts[0].content, "PRESET-RULE");

        store
            .save_character_json(&CharacterCard {
                id: "hero".into(),
                name: "Hero".into(),
                description: "CARD-DESC".into(),
                ..Default::default()
            })
            .unwrap();
        let build = engine
            .build_context_from_chat("hero", &chat, "hello", None, false)
            .unwrap();
        let system = build
            .plan
            .messages
            .iter()
            .filter(|message| message.role == "system")
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(system.contains("NIGHT-STORY"), "system={system}");
        assert!(system.contains("PRESET-RULE"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn persona_binding_wins_over_manual_fields_until_unbound() {
        let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        store
            .save_personas(&[Persona {
                id: "bard".into(),
                name: "阿尔玛".into(),
                description: "一个爱打听消息的吟游诗人。".into(),
            }])
            .unwrap();
        let engine = Engine::new(store, Arc::new(NullModel), EngineConfig::default());
        let mut chat = ChatFile::default();
        chat.set_settings(&ChatSettings {
            user_name: Some("备用旅人".into()),
            persona_description: Some("备用描述".into()),
            persona_id: Some("bard".into()),
            ..Default::default()
        });
        let bound = engine.effective_settings(&chat);
        assert_eq!(bound.user_name, "阿尔玛");
        assert_eq!(bound.persona_description, "一个爱打听消息的吟游诗人。");

        chat.set_settings(&ChatSettings {
            user_name: Some("备用旅人".into()),
            persona_description: Some("备用描述".into()),
            persona_id: None,
            ..Default::default()
        });
        let unbound = engine.effective_settings(&chat);
        assert_eq!(unbound.user_name, "备用旅人");
        assert_eq!(unbound.persona_description, "备用描述");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn regenerate_timing_hint_uses_original_chat_length() {
        let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        let card = serde_json::json!({
            "data": { "name": "Seraphina", "description": "A knight.", "first_mes": "Well met." }
        });
        let png = write_card_png(&card.to_string(), 1).unwrap();
        store.import_png(&png, Some("seraphina")).unwrap();

        let book: WorldInfoBook = serde_json::from_value(serde_json::json!({
            "entries": {
                "99": {
                    "uid": 99,
                    "key": ["余烬"],
                    "content": "余烬还在燃烧。",
                    "sticky": 2
                }
            }
        }))
        .unwrap();
        store.save_world("default", &book).unwrap();

        let mut chat = ChatFile {
            messages: vec![
                ChatMessage::user("Traveler", "one"),
                ChatMessage::assistant("Seraphina", "two"),
                ChatMessage::user("Traveler", "无关"),
                ChatMessage::assistant("Seraphina", "余烬"),
            ],
            ..Default::default()
        };
        let mut timed = TimedWorldInfo::default();
        timed
            .sticky
            .insert(99, TimedWorldEffect { start: 2, end: 4 });
        chat.set_timed_world_info(&timed);

        // 模拟 regenerate：历史截断到目标前，但按原聊天的 4 条 + 待发送 1 条评估。
        let mut history = chat.clone();
        history.timing_len_hint = Some(chat.messages.len() + 1);
        history.messages.truncate(2);

        let engine = Engine::new(store, Arc::new(NullModel), EngineConfig::default());
        let build = engine
            .build_context_from_chat_extra("seraphina", &history, "无关", None, false, &[])
            .unwrap();
        assert!(
            !build.plan.activated_world_info.contains(&99),
            "sticky 应该按原聊天长度到期，而不是按截断后的历史续命"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn chat_request_carries_sampling_and_message_names() {
        let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        let mut config = EngineConfig::default();
        config.preset.temperature = 1.0;
        config.preset.top_p = 0.9;
        config.preset.frequency_penalty = 0.4;
        config.preset.presence_penalty = 0.2;
        config.preset.stop = vec!["\nUser:".into()];
        config.preset.max_tokens = 300;
        let engine = Engine::new(store, Arc::new(NullModel), config);

        let plan = PromptPlan {
            messages: vec![dimworld_prompt::PromptMessage {
                role: "system".into(),
                content: "example".into(),
                name: Some("example_assistant".into()),
            }],
            stats: Default::default(),
            activated_world_info: Vec::new(),
            budget_tokens: 0,
            timed_world_info: Default::default(),
            variables: Default::default(),
        };
        let request = engine.chat_request(&plan);
        assert_eq!(request.temperature, 1.0);
        assert_eq!(request.top_p, 0.9);
        assert_eq!(request.frequency_penalty, 0.4);
        assert_eq!(request.presence_penalty, 0.2);
        assert_eq!(request.stop, vec!["\nUser:"]);
        assert_eq!(request.max_tokens, Some(300));
        assert_eq!(
            request.messages[0].name.as_deref(),
            Some("example_assistant")
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn leading_assistant_role_tags_are_stripped_without_touching_scene_tags() {
        assert_eq!(
            strip_leading_assistant_tag("[assistant|塞拉菲娜] （抬眼看了看）有。"),
            "（抬眼看了看）有。"
        );
        assert_eq!(
            strip_leading_assistant_tag("  [char|Lyra]\n\nHello there."),
            "Hello there."
        );
        assert_eq!(
            strip_leading_assistant_tag("【assistant|塞拉菲娜】 雨夜。"),
            "雨夜。"
        );
        assert_eq!(
            strip_leading_assistant_tag("[assistant|塞拉菲娜]"),
            "[assistant|塞拉菲娜]"
        );
        assert_eq!(
            strip_leading_assistant_tag("[场景] 雨夜旅店。"),
            "[场景] 雨夜旅店。"
        );
        assert_eq!(
            strip_leading_assistant_tag("[OOC] 保留这段。"),
            "[OOC] 保留这段。"
        );
        assert_eq!(
            strip_leading_assistant_tag("（抬眼看了看）有。"),
            "（抬眼看了看）有。"
        );
    }

    #[test]
    fn regex_rules_respect_target_and_skip_invalid_patterns() {
        let rules = vec![
            RegexRule {
                id: "ooc".into(),
                name: "去旁白".into(),
                pattern: r"（OOC：.*?）".into(),
                replacement: String::new(),
                enabled: true,
                target: RegexTarget::Assistant,
            },
            RegexRule {
                id: "space".into(),
                name: "双空格".into(),
                pattern: r"  +".into(),
                replacement: " ".into(),
                enabled: true,
                target: RegexTarget::Both,
            },
            RegexRule {
                id: "broken".into(),
                name: "坏规则".into(),
                pattern: "(".into(),
                replacement: "x".into(),
                enabled: true,
                target: RegexTarget::Both,
            },
        ];
        let assistant =
            apply_regex_rules(&rules, "你好（OOC：测试）  世界", RegexTarget::Assistant);
        assert_eq!(assistant, "你好 世界");
        let user = apply_regex_rules(&rules, "你好（OOC：保留）  世界", RegexTarget::UserInput);
        assert_eq!(user, "你好（OOC：保留） 世界");
        assert!(validate_regex("(").is_err());
        assert!(validate_regex(r"（OOC：.*?）").is_ok());
    }

    #[test]
    fn character_regex_respects_placement_and_skips_bad_patterns() {
        let card = CharacterCard::from_card_json(&serde_json::json!({
            "data": {
                "name": "Lyra",
                "extensions": {
                    "regex_scripts": [
                        {"scriptName": "改名", "findRegex": "/Lyra/g", "replaceString": "莱拉", "placement": [2], "disabled": false},
                        {"scriptName": "坏正则", "findRegex": "(", "replaceString": "x", "placement": [1, 2], "disabled": false}
                    ]
                }
            }
        }));
        assert_eq!(
            apply_character_regex_scripts(&card, "Lyra 笑了", RegexTarget::Assistant),
            "莱拉 笑了"
        );
        assert_eq!(
            apply_character_regex_scripts(&card, "Lyra 问", RegexTarget::UserInput),
            "Lyra 问"
        );
        assert_eq!(
            apply_character_regex_scripts(&card, "Lyra 笑了", RegexTarget::Both),
            "莱拉 笑了"
        );
    }

    #[test]
    fn chat_overrides_replace_scenario_and_system_without_touching_card() {
        let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        let card = CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            description: "Runs the inn.".into(),
            scenario: "Old scenario".into(),
            system_prompt: "Card system".into(),
            ..Default::default()
        };
        store.save_character_json(&card).unwrap();
        let mut chat = ChatFile::default();
        chat.set_settings(&ChatSettings {
            scenario_override: Some("New scenario".into()),
            system_prompt_override: Some("Chat system".into()),
            ..Default::default()
        });
        store.save_chat("lyra", "default", &chat).unwrap();

        let engine = Engine::new(store.clone(), Arc::new(NullModel), EngineConfig::default());
        let build = engine
            .build_context("lyra", "default", "Hello", None)
            .unwrap();
        let system = build
            .plan
            .messages
            .iter()
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(system.contains("Chat system"));
        assert!(system.contains("New scenario"));
        assert!(!system.contains("Old scenario"));
        assert!(!system.contains("Card system"));
        assert_eq!(
            store.load_character("lyra").unwrap().scenario,
            "Old scenario"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn group_append_merges_member_fields_and_global_variables_persist() {
        let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        for (id, name, desc) in [
            ("lyra", "Lyra", "Runs the inn."),
            ("rowan", "Rowan", "Tracks snow."),
        ] {
            store
                .save_character_json(&CharacterCard {
                    id: id.into(),
                    name: name.into(),
                    description: desc.into(),
                    ..Default::default()
                })
                .unwrap();
        }
        store
            .save_group(&Group {
                id: "inn".into(),
                name: "北境旅店".into(),
                members: vec!["lyra".into(), "rowan".into()],
                generation_mode: dimworld_domain::GroupGenerationMode::Append,
                generation_mode_join_prefix: "{{char}}：".into(),
                ..Default::default()
            })
            .unwrap();
        let preset = GenerationPreset {
            system_prompt: "{{setglobalvar::weather::snow}}Weather is set.".into(),
            ..Default::default()
        };
        store.save_preset("vars", &preset).unwrap();
        let mut chat = ChatFile::default();
        chat.set_settings(&ChatSettings {
            preset_name: Some("vars".into()),
            ..Default::default()
        });
        store.save_group_chat("inn", "night", &chat).unwrap();

        let engine = Engine::new(store.clone(), Arc::new(NullModel), EngineConfig::default());
        let build = engine
            .build_group_context(GroupContextInput {
                group: &store.load_group("inn").unwrap(),
                speaker_id: "lyra",
                chat: &chat,
                user_input: "Hello",
                author_note: None,
                continue_mode: false,
                extra_memory: &[],
                memory: None,
                present_ids: None,
            })
            .unwrap();
        let system = build
            .plan
            .messages
            .iter()
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(system.contains("Rowan：Tracks snow."));
        assert_eq!(
            store.load_global_variables().unwrap()["weather"],
            serde_json::json!("snow")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn roleplay_contract_benchmark_keeps_identity_memory_and_recent_turns() {
        let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        store
            .save_character_json(&CharacterCard {
                id: "lyra".into(),
                name: "Lyra".into(),
                description: "IDENTITY_LYRA 是北境旅店老板，不知道现代科技。".into(),
                personality: "PERSONA_LYRA 克制、警觉，先观察再回答。".into(),
                ..Default::default()
            })
            .unwrap();
        store
            .save_actor(&dimworld_domain::ActorProfile {
                id: "lyra".into(),
                display_name: "Lyra".into(),
                faction: Some("FACTION_LYRA 北境商会".into()),
                ..Default::default()
            })
            .unwrap();
        let mut chat = ChatFile::default();
        for index in 0..60 {
            chat.messages
                .push(ChatMessage::user("User", format!("turn {index}")));
            chat.messages
                .push(ChatMessage::assistant("Lyra", format!("reply {index}")));
        }
        chat.messages
            .push(ChatMessage::user("User", "BENCH_LAST_USER 我回来了"));
        store.save_chat("lyra", "bench", &chat).unwrap();

        let memory = MemoryBundle {
            character: vec![MemoryHit {
                record: MemoryRecord {
                    text: "BENCH_MEMORY_FEAR 用户害怕海。".into(),
                    kind: MemoryKind::Fact,
                    importance: 90,
                    ..Default::default()
                },
                score: 1.0,
                reason: "benchmark".into(),
            }],
            ..Default::default()
        };
        let engine = Engine::new(store.clone(), Arc::new(NullModel), EngineConfig::default());
        let build = engine
            .build_context_from_chat_memory(ChatContextInput {
                character_id: "lyra",
                chat: &chat,
                user_input: "我回来了",
                author_note: None,
                continue_mode: false,
                memory: &memory,
                extra_memory: &[],
            })
            .unwrap();
        let prompt = build
            .plan
            .messages
            .iter()
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(prompt.contains("IDENTITY_LYRA"), "{prompt}");
        assert!(prompt.contains("PERSONA_LYRA"), "{prompt}");
        assert!(prompt.contains("FACTION_LYRA"), "单聊应注入阵营：{prompt}");
        assert!(prompt.contains("BENCH_MEMORY_FEAR"), "{prompt}");
        assert!(prompt.contains("BENCH_LAST_USER"), "{prompt}");
        assert!(
            prompt.contains("不知道现代科技"),
            "知识边界应进入角色设定：{prompt}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn group_presence_filter_hides_messages_from_absent_members() {
        let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        for (id, name) in [("lyra", "Lyra"), ("rowan", "Rowan")] {
            store
                .save_character_json(&CharacterCard {
                    id: id.into(),
                    name: name.into(),
                    description: format!("{name} 在旅店。"),
                    ..Default::default()
                })
                .unwrap();
        }
        store
            .save_group(&Group {
                id: "inn".into(),
                name: "北境旅店".into(),
                members: vec!["lyra".into(), "rowan".into()],
                ..Default::default()
            })
            .unwrap();
        let mut chat = ChatFile::default();
        let mut absent = ChatMessage::assistant("Rowan", "ROWAN_ONLY");
        absent.extra = serde_json::json!({"speaker_id": "rowan", "present": ["rowan"]});
        let mut both = ChatMessage::assistant("Rowan", "BOTH_PRESENT");
        both.extra = serde_json::json!({"speaker_id": "rowan", "present": ["lyra", "rowan"]});
        chat.messages = vec![absent, both];
        store.save_group_chat("inn", "night", &chat).unwrap();

        let present = vec!["lyra".to_string()];
        let engine = Engine::new(store.clone(), Arc::new(NullModel), EngineConfig::default());
        let build = engine
            .build_group_context(GroupContextInput {
                group: &store.load_group("inn").unwrap(),
                speaker_id: "lyra",
                chat: &chat,
                user_input: "Hello",
                author_note: None,
                continue_mode: false,
                extra_memory: &[],
                memory: None,
                present_ids: Some(&present),
            })
            .unwrap();
        let system = build
            .plan
            .messages
            .iter()
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(system.contains("BOTH_PRESENT"), "{system}");
        assert!(!system.contains("ROWAN_ONLY"), "{system}");
        assert!(!system.contains("Rowan（rowan）"), "{system}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn group_prompt_keeps_speaker_names_and_floor_summary() {
        let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        for (id, name) in [("lyra", "Lyra"), ("rowan", "Rowan")] {
            store
                .save_character_json(&CharacterCard {
                    id: id.into(),
                    name: name.into(),
                    description: format!("{name} 在旅店。"),
                    ..Default::default()
                })
                .unwrap();
        }
        store
            .save_group(&Group {
                id: "inn".into(),
                name: "北境旅店".into(),
                members: vec!["lyra".into(), "rowan".into()],
                ..Default::default()
            })
            .unwrap();
        let mut chat = ChatFile {
            messages: vec![
                ChatMessage::user("Traveler", "Hello"),
                ChatMessage::assistant("Lyra", "No."),
                ChatMessage::assistant("Rowan", "Yes."),
            ],
            ..Default::default()
        };
        chat.record_floor_event(
            FloorEvent {
                turn: 1,
                baton: "Lyra".into(),
                spoke: vec!["Lyra".into()],
                passed: vec!["Rowan".into()],
            },
            24,
        );
        store.save_group_chat("inn", "night", &chat).unwrap();
        let chat = store.load_group_chat("inn", "night").unwrap();

        let engine = Engine::new(store.clone(), Arc::new(NullModel), EngineConfig::default());
        let build = engine
            .build_group_context(GroupContextInput {
                group: &store.load_group("inn").unwrap(),
                speaker_id: "lyra",
                chat: &chat,
                user_input: "Hello",
                author_note: None,
                continue_mode: false,
                extra_memory: &[],
                memory: None,
                present_ids: None,
            })
            .unwrap();
        let assistant_messages: Vec<_> = build
            .plan
            .messages
            .iter()
            .filter(|message| message.role == "assistant")
            .collect();
        assert_eq!(assistant_messages.len(), 1);
        assert_eq!(assistant_messages[0].content, "No.");
        assert_eq!(assistant_messages[0].name.as_deref(), Some("Lyra"));
        assert!(
            build
                .plan
                .messages
                .iter()
                .any(|message| { message.role == "user" && message.content == "[Rowan] Yes." })
        );
        let all = build
            .plan
            .messages
            .iter()
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(all.contains("第1轮：Lyra开口；Rowan没有开口。"), "{all}");
        let request = engine.chat_request_for(&build);
        let request_assistants: Vec<_> = request
            .messages
            .iter()
            .filter(|message| message.role == "assistant")
            .collect();
        assert_eq!(request_assistants.len(), 1);
        assert_eq!(request_assistants[0].name.as_deref(), Some("Lyra"));
        assert!(
            request
                .messages
                .iter()
                .any(|message| { message.role == "user" && message.content == "[Rowan] Yes." })
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn extracted_fact_keeps_in_world_time() {
        let raw = r#"[{"kind":"promise","text":"Seraphina 答应三天后回来。","importance":80,"confidence":0.9,"time":"第 3 天傍晚"}]"#;
        let facts = parse_extracted_facts(raw).unwrap();
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].in_world_time.as_deref(), Some("第 3 天傍晚"));

        // 没有时间字段时不能硬凑一个，也不能因为缺字段整条丢掉。
        let without =
            parse_extracted_facts(r#"[{"kind":"fact","text":"她叫 Seraphina。"}]"#).unwrap();
        assert_eq!(without.len(), 1);
        assert!(without[0].in_world_time.is_none());
    }
}
