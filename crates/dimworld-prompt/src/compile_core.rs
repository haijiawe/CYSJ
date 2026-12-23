//! 提示词核心区块构建

use super::*;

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
