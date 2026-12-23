// 从 lib.rs 拆出：提示词编译主链。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

#[path = "compile_world.rs"]
mod compile_world;
pub(crate) use compile_world::*;
#[path = "compile_core.rs"]
mod compile_core;
pub(crate) use compile_core::*;
#[path = "compile_history.rs"]
mod compile_history;
pub(crate) use compile_history::*;

#[path = "compile_depth.rs"]
mod compile_depth;
pub(crate) use compile_depth::*;
#[path = "compile_assembly.rs"]
mod compile_assembly;
pub(crate) use compile_assembly::*;
/// 既有约定 `default_impersonation_prompt` 原文；预设未配置 `impersonation_prompt` 时兜底。
pub const DEFAULT_IMPERSONATION_PROMPT: &str = "[Write your next reply from the point of view of {{user}}, using the chat history so far as a guideline for the writing style of {{user}}. Don't write as {{char}} or system. Don't describe actions of {{char}}. ]";

/// 提示词末尾怎么收：
/// - `User`：正常回合，把本轮用户输入作为 user 消息追加；
/// - `Continue`：续写，不追加用户输入，可选追加 `continue_nudge_prompt`；
/// - `Impersonate`：代写玩家发言，不追加用户输入也不加续写提醒，改为在最后追加
///   system 控制提示（impersonation_prompt，随后是 `/impersonate <提示>` 的附加要求）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TailMode {
    User,
    Continue,
    Impersonate,
}

pub fn compile(input: &PromptInput<'_>) -> PromptPlan {
    compile_impl(input, TailMode::User, None)
}

/// 带手动剧情摘要的编译。摘要作为独立的 system 消息放在示例之后、历史之前，
/// 不替代原始消息，也不改角色卡内容。
pub fn compile_with_memory(input: &PromptInput<'_>, memory_summary: Option<&str>) -> PromptPlan {
    compile_impl(input, TailMode::User, memory_summary)
}

/// continue 生成：不追加空的 user 消息，让模型从最后一条 assistant 接着写。
pub fn compile_continue(input: &PromptInput<'_>) -> PromptPlan {
    compile_impl(input, TailMode::Continue, None)
}

pub fn compile_continue_with_memory(
    input: &PromptInput<'_>,
    memory_summary: Option<&str>,
) -> PromptPlan {
    compile_impl(input, TailMode::Continue, memory_summary)
}

/// impersonate 生成（AI 代写玩家下一句）：历史照旧，末尾追加 system 控制提示；
/// `input.user_input` 在这里当附加要求用，不作为玩家消息追加。
pub fn compile_impersonate(input: &PromptInput<'_>) -> PromptPlan {
    compile_impl(input, TailMode::Impersonate, None)
}

pub fn compile_impersonate_with_memory(
    input: &PromptInput<'_>,
    memory_summary: Option<&str>,
) -> PromptPlan {
    compile_impl(input, TailMode::Impersonate, memory_summary)
}

pub(crate) fn normalized_order(order: &[PromptSection]) -> Vec<PromptSection> {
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

pub(crate) fn push_section(
    sections: &mut Vec<(PromptSection, Vec<PromptMessage>)>,
    section: PromptSection,
    messages: Vec<PromptMessage>,
) {
    if messages.iter().any(|m| !m.content.trim().is_empty()) {
        sections.push((section, messages));
    }
}

/// 既有约定的 `personality_format` / `scenario_format` 语义：模板里用占位符表示
/// 字段正文，替换后原样作为该字段；空模板表示不包装。
pub(crate) fn apply_field_format(format: &str, placeholder: &str, text: &str) -> String {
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
pub(crate) struct WorldBuckets {
    pub(crate) before: Vec<String>,
    pub(crate) after: Vec<String>,
    pub(crate) an_top: Vec<String>,
    pub(crate) an_bottom: Vec<String>,
    pub(crate) em_before: Vec<String>,
    pub(crate) em_after: Vec<String>,
    pub(crate) outlet: Vec<String>,
    pub(crate) anchor_before: String,
    pub(crate) anchor_after: String,
}

/// 一轮世界书扫描的产物：分桶正文 + token 记账 + 计时快照。
pub(crate) struct WorldScan {
    pub(crate) buckets: WorldBuckets,
    /// `atDepth` 条目：(depth, role, content)。
    pub(crate) depth: Vec<(usize, String, String)>,
    pub(crate) activated: Vec<u64>,
    pub(crate) tokens: usize,
    pub(crate) timed: TimedWorldInfo,
}

/// 宏展开与 token 计数的统一入口。
///
/// 主链用的是“空世界书”上下文（`{{world_before}}` 之类展开为空）；只有 story string
/// 需要看见本轮激活的世界书正文。这个差别只体现在 `world` 这一层，别为了省事合并。
pub(crate) struct CompileEnv<'a, 'b> {
    pub(crate) input: &'a PromptInput<'b>,
    pub(crate) memory_summary: Option<&'a str>,
    pub(crate) variables: Rc<RefCell<VariableStore>>,
    pub(crate) world: &'a WorldBuckets,
    /// 同一次编译里预算统计和最终 stats 会对同一段文本重复计数。
    pub(crate) token_cache: Rc<RefCell<HashMap<String, usize>>>,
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

/// story string：预设里的开场框架。可能是普通正文，也可能自带 system/user 分区
/// （context template）；`position` 决定它进主链、进历史深度，还是整体接管 system 区块。
pub(crate) struct StoryPlan {
    /// (正文, role)；`None` 表示没配或展开后为空。
    pub(crate) text: Option<(String, &'static str)>,
    pub(crate) is_context: bool,
    pub(crate) is_pre: bool,
    pub(crate) is_depth: bool,
}

pub(crate) fn build_story(input: &PromptInput<'_>, env: &CompileEnv<'_, '_>) -> StoryPlan {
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

pub(crate) struct CoreSections {
    pub(crate) sections: Vec<(PromptSection, Vec<PromptMessage>)>,
    pub(crate) memory_tokens: usize,
}

/// Prompt Manager：自定义条目。指定 depth 的进历史注入，其余按 section/position 插到
/// 内置区块前/后；同一区块内按 order 升序。
pub(crate) fn apply_custom_prompts(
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
pub(crate) struct HistoryInput<'a> {
    /// 已展开的 context template；`None` 表示没配。
    pub(crate) context_template: Option<&'a str>,
    pub(crate) include_history: bool,
    /// 历史可用的 token 预算（总预算减掉固定开销）。
    pub(crate) budget: usize,
    pub(crate) depth_messages: Vec<(usize, PromptMessage)>,
    pub(crate) new_chat_marker: Option<PromptMessage>,
}

#[path = "compile_pipeline.rs"]
mod compile_pipeline;
pub(crate) use compile_pipeline::*;
