//! 聊天历史深度消息构建

use super::*;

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
