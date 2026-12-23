//! 提示词编译主流程编排。

use super::*;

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
