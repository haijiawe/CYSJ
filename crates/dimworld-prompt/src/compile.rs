// 从 lib.rs 拆出：提示词编译主链。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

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

/// 世界书条目正文在拼进提示词前过 `target = world_info` 的全局规则和角色卡
/// placement 5 的脚本；`display_only` 规则留给前端显示，后端不碰。
/// `prompt_only` 规则在提示词阶段生效；`depth` 是条目的 atDepth 深度（非 atDepth
/// 条目传 `None`，不按深度过滤），规则 `max_depth > 0` 时按 `min_depth..=max_depth`
/// 过滤（沿用既有约定 world-info.js 把 atDepth 条目的 depth 传给正则引擎）。
fn apply_world_info_regex(
    text: &str,
    rules: &[RegexRule],
    card: &CharacterCard,
    depth: Option<usize>,
) -> String {
    let text = apply_prompt_regex_rules(rules, text, RegexTarget::WorldInfo, depth);
    apply_character_regex_scripts_for_prompt_at_depth(card, &text, RegexTarget::WorldInfo, depth)
}

/// 世界书：先按触发词筛，再按 order 排序；递归开启时把激活内容作为下一轮扫描文本。
/// 预算按 `world_info_budget_ratio` 切一块，再用 `world_info_budget_cap` 封顶；
/// 超出的条目让位，`ignore_budget` 的不吃预算。
pub(crate) fn scan_world_budgeted(input: &PromptInput<'_>, env: &CompileEnv<'_, '_>) -> WorldScan {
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

    // 先按比例切，再被绝对上限压住：`world_info_budget_cap = 0` 时保持旧行为。
    let mut world_budget = ((input.settings.max_context as f32
        - input.settings.reserved_tokens as f32)
        * input.settings.world_info_budget_ratio)
        .max(0.0) as usize;
    if input.settings.world_info_budget_cap > 0 {
        world_budget = world_budget.min(input.settings.world_info_budget_cap);
    }
    let mut buckets = WorldBuckets::default();
    let mut depth: Vec<(usize, String, String)> = Vec::new();
    let mut uids: Vec<u64> = Vec::new();
    let mut tokens = 0usize;

    for entry in activated {
        let content = env.text(&entry.content);
        // 沿用既有约定：世界书正则只在拼提示词时套到条目正文上，不改条目本身；
        // 改完为空就与既有约定一样整条跳过。只有 atDepth 条目参与深度窗口过滤。
        let entry_depth = (entry.position_number() == 4).then(|| entry.depth.max(0) as usize);
        let content = apply_world_info_regex(
            &content,
            &input.settings.world_info_regex_rules,
            input.character,
            entry_depth,
        );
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

/// 内置区块：system / 世界书 before·after / persona / 角色三件套 / 锚点 / 示例 /
/// 剧情摘要 / 越狱提示词。每个区块先独立生成，再按会话顺序拼装；空区块不占位。
///
/// `system_prompt` 和 `persona` 由调用方先展开，是为了让宏副作用（`{{setvar}}`）
/// 的先后顺序和旧实现一致。
pub(crate) fn build_core_sections(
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
pub(crate) fn build_depth_messages(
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

/// 历史从最新往前填，填不下就停：保留最近连续的一段，不跳过某条去拿更旧的。
/// 填完再插 `chat_start`、depth 消息、开场标记，最后压成 ChatHistory 区块。
pub(crate) fn fill_history(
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
pub(crate) fn assemble_messages(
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
pub(crate) fn apply_instruct(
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
pub(crate) fn trim_examples_to_budget(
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

pub(crate) fn compile_impl(
    input: &PromptInput<'_>,
    tail: TailMode,
    memory_summary: Option<&str>,
) -> PromptPlan {
    let append_user = matches!(tail, TailMode::User);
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
        // prompt_only 规则只临时改写送进 prompt 的当前输入副本，不动已保存消息；
        // 当前输入深度按 0 处理（沿用既有约定把最后一条消息的 depth 记为 0）。
        let content = apply_prompt_only_regex_rules(
            &input.settings.world_info_regex_rules,
            &content,
            RegexTarget::UserInput,
            Some(0),
        );
        let content = apply_character_prompt_only_scripts_at_depth(
            input.character,
            &content,
            RegexTarget::UserInput,
            Some(0),
        );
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
    match tail {
        TailMode::User => messages.push(PromptMessage::new("user", user_message_content)),
        TailMode::Continue => {
            // continue 模式：可选地把“接着写”的提醒放在最后一条 assistant 后面。
            // 空配置保持旧行为，让模型直接从最后一条 assistant 续写。
            let nudge = input.preset.continue_nudge_prompt.trim();
            if !nudge.is_empty() {
                messages.push(PromptMessage::new("user", nudge));
            }
        }
        TailMode::Impersonate => {
            // 沿用既有约定：impersonation_prompt 作为最后一条 system 控制提示；没配置时用
            // 内置默认。`/impersonate <提示>` 的附加要求排在它后面。
            let raw = if input.preset.impersonation_prompt.trim().is_empty() {
                DEFAULT_IMPERSONATION_PROMPT
            } else {
                input.preset.impersonation_prompt.as_str()
            };
            let prompt = base.text(raw);
            if !prompt.trim().is_empty() {
                messages.push(PromptMessage::new("system", prompt));
            }
            let instruction = input.user_input.trim();
            if !instruction.is_empty() {
                messages.push(PromptMessage::new("system", base.text(instruction)));
            }
            // 沿用既有约定 `assistant_impersonation`（Claude 的 assistant_prefill）：
            // CYSJ 走 OpenAI 兼容 messages，等价实现为末尾追加一条 assistant 预填消息。
            let prefill = input.preset.assistant_impersonation.trim();
            if !prefill.is_empty() {
                let prefill = base.text(prefill);
                if !prefill.trim().is_empty() {
                    messages.push(PromptMessage::new("assistant", prefill));
                }
            }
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
