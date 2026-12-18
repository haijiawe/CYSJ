//! 提示词编译测试：scheduling

use super::*;

#[test]
fn world_info_ignore_budget_bypasses_overflow() {
    let card = card();
    let entries = vec![
        WorldInfoEntry {
            uid: 62,
            key: vec!["secret".into()],
            content: "first lore".into(),
            order: 1,
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 63,
            key: vec!["secret".into()],
            content: "second lore".into(),
            order: 2,
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 64,
            key: vec!["secret".into()],
            content: "must include".into(),
            order: 3,
            ignore_budget: true,
            ..Default::default()
        },
    ];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &entries,
        preset: &GenerationConfig::default(),
        user_input: "secret",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            max_context: 4,
            reserved_tokens: 0,
            world_info_budget_ratio: 0.01,
            tokenizer: TokenizerKind::Estimate,
            ..Default::default()
        },
    });
    assert!(plan.activated_world_info.contains(&62));
    assert!(!plan.activated_world_info.contains(&63));
    assert!(plan.activated_world_info.contains(&64));
    let joined: String = plan
        .messages
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!joined.contains("second lore"));
    assert!(joined.contains("must include"));
}

#[test]
fn world_info_sticky_survives_unrelated_turns() {
    let card = card();
    let entries = vec![WorldInfoEntry {
        uid: 70,
        key: vec!["dragon".into()],
        content: "Dragon lore.".into(),
        sticky: 2,
        ..Default::default()
    }];
    let first = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &entries,
        preset: &GenerationConfig::default(),
        user_input: "dragon",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            tokenizer: TokenizerKind::Estimate,
            world_info_timing: WorldInfoTiming {
                current_len: 1,
                after_len: 2,
            },
            ..settings()
        },
    });
    assert_eq!(first.activated_world_info, vec![70]);
    assert!(first.timed_world_info.is_sticky(70, 1));

    let chat = vec![
        ChatMessage::user("Traveler", "hello"),
        ChatMessage::assistant("Seraphina", "hi"),
    ];
    let second = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &entries,
        preset: &GenerationConfig::default(),
        user_input: "nothing related",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            tokenizer: TokenizerKind::Estimate,
            timed_world_info: first.timed_world_info.clone(),
            world_info_timing: WorldInfoTiming {
                current_len: 3,
                after_len: 4,
            },
            ..settings()
        },
    });
    assert_eq!(second.activated_world_info, vec![70]);

    let chat = vec![
        ChatMessage::user("Traveler", "hello"),
        ChatMessage::assistant("Seraphina", "hi"),
        ChatMessage::user("Traveler", "again"),
        ChatMessage::assistant("Seraphina", "yes"),
    ];
    let third = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &entries,
        preset: &GenerationConfig::default(),
        user_input: "nothing related",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            tokenizer: TokenizerKind::Estimate,
            timed_world_info: second.timed_world_info.clone(),
            world_info_timing: WorldInfoTiming {
                current_len: 5,
                after_len: 6,
            },
            ..settings()
        },
    });
    assert!(!third.activated_world_info.contains(&70));
}

#[test]
fn world_info_cooldown_and_delay_gate_activation() {
    let card = card();
    let entries = vec![
        WorldInfoEntry {
            uid: 71,
            key: vec!["dragon".into()],
            content: "cooling lore".into(),
            cooldown: 3,
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 72,
            key: vec!["dragon".into()],
            content: "delayed lore".into(),
            delay: 4,
            ..Default::default()
        },
    ];
    let first = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &entries,
        preset: &GenerationConfig::default(),
        user_input: "dragon",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            tokenizer: TokenizerKind::Estimate,
            world_info_timing: WorldInfoTiming {
                current_len: 1,
                after_len: 2,
            },
            ..settings()
        },
    });
    assert_eq!(first.activated_world_info, vec![71]);
    assert!(!first.activated_world_info.contains(&72));
    assert!(first.timed_world_info.is_cooling(71, 1));

    let chat = vec![
        ChatMessage::user("Traveler", "one"),
        ChatMessage::assistant("Seraphina", "two"),
    ];
    let second = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &entries,
        preset: &GenerationConfig::default(),
        user_input: "dragon",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            tokenizer: TokenizerKind::Estimate,
            timed_world_info: first.timed_world_info.clone(),
            world_info_timing: WorldInfoTiming {
                current_len: 3,
                after_len: 4,
            },
            ..settings()
        },
    });
    assert!(!second.activated_world_info.contains(&71));
    assert!(!second.activated_world_info.contains(&72));

    let chat = vec![
        ChatMessage::user("Traveler", "one"),
        ChatMessage::assistant("Seraphina", "two"),
        ChatMessage::user("Traveler", "three"),
        ChatMessage::assistant("Seraphina", "four"),
    ];
    let third = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &entries,
        preset: &GenerationConfig::default(),
        user_input: "dragon",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            tokenizer: TokenizerKind::Estimate,
            timed_world_info: second.timed_world_info.clone(),
            world_info_timing: WorldInfoTiming {
                current_len: 5,
                after_len: 6,
            },
            ..settings()
        },
    });
    assert!(third.activated_world_info.contains(&71));
    assert!(third.activated_world_info.contains(&72));
}

#[test]
fn world_info_min_activations_deepens_scan_window() {
    let card = card();
    let entries = vec![
        WorldInfoEntry {
            uid: 40,
            key: vec!["ember".into()],
            content: "Old ember lore.".into(),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 41,
            key: vec!["frost".into()],
            content: "Recent frost lore.".into(),
            ..Default::default()
        },
    ];
    let chat = vec![
        ChatMessage::user("Traveler", "The ember was here."),
        ChatMessage::assistant("Seraphina", "one"),
        ChatMessage::user("Traveler", "The frost was here."),
        ChatMessage::assistant("Seraphina", "two"),
    ];
    let compile_at = |depth_max| {
        compile(&PromptInput {
            character: &card,
            persona_name: "Traveler",
            persona_description: "",
            chat: &chat,
            world_info: &entries,
            preset: &GenerationConfig::default(),
            user_input: "quiet",
            author_note: None,
            author_note_depth: 0,
            author_note_interval: 1,
            author_note_position: 0,
            author_note_role: 0,
            settings: PromptSettings {
                scan_depth: 0,
                min_activations: 2,
                min_activations_depth_max: depth_max,
                tokenizer: TokenizerKind::Estimate,
                ..settings()
            },
        })
    };

    let full = compile_at(4);
    assert!(full.activated_world_info.contains(&40));
    assert!(full.activated_world_info.contains(&41));

    let capped = compile_at(3);
    assert!(!capped.activated_world_info.contains(&40));
    assert!(capped.activated_world_info.contains(&41));
}

#[test]
fn world_info_delay_until_recursion_respects_numeric_levels() {
    let card = card();
    let entries = vec![
        WorldInfoEntry {
            uid: 50,
            key: vec!["relic".into()],
            content: "The dragon wakes.".into(),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 51,
            key: vec!["dragon".into()],
            content: "Second recursion level.".into(),
            delay_until_recursion: serde_json::json!(2),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 52,
            key: vec!["dragon".into()],
            content: "First recursion level.".into(),
            delay_until_recursion: serde_json::json!(1),
            ..Default::default()
        },
    ];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &entries,
        preset: &GenerationConfig::default(),
        user_input: "relic",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            recursive_world_info: true,
            max_recursion_steps: 2,
            tokenizer: TokenizerKind::Estimate,
            ..settings()
        },
    });
    assert!(plan.activated_world_info.contains(&50));
    assert!(plan.activated_world_info.contains(&51));
    assert!(plan.activated_world_info.contains(&52));
}

#[test]
fn world_info_delay_level_advances_without_new_entries() {
    let card = card();
    let entries = vec![
        WorldInfoEntry {
            uid: 53,
            key: vec!["relic".into()],
            content: "The dragon wakes.".into(),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 54,
            key: vec!["absent".into()],
            content: "Never matches.".into(),
            delay_until_recursion: serde_json::json!(1),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 55,
            key: vec!["dragon".into()],
            content: "Second level should still run.".into(),
            delay_until_recursion: serde_json::json!(2),
            ..Default::default()
        },
    ];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &entries,
        preset: &GenerationConfig::default(),
        user_input: "relic",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            recursive_world_info: true,
            max_recursion_steps: 1,
            tokenizer: TokenizerKind::Estimate,
            ..settings()
        },
    });
    assert!(plan.activated_world_info.contains(&53));
    assert!(!plan.activated_world_info.contains(&54));
    assert!(plan.activated_world_info.contains(&55));
}

#[test]
fn world_info_matches_only_sources_enabled_on_the_entry() {
    let card = card();
    let entries = vec![
        WorldInfoEntry {
            uid: 61,
            key: vec!["silver dawn".into()],
            content: "The order of the silver dawn.".into(),
            match_character_description: true,
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 62,
            key: vec!["silver dawn".into()],
            content: "This should stay asleep.".into(),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 63,
            key: vec!["legend".into()],
            content: "Only a legend.".into(),
            match_persona_description: true,
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 64,
            key: vec!["quiet traveler".into()],
            content: "The quiet traveler is known here.".into(),
            match_persona_description: true,
            ..Default::default()
        },
    ];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "A quiet traveler.",
        chat: &[ChatMessage::user("Traveler", "Hello.")],
        world_info: &entries,
        preset: &GenerationConfig::default(),
        user_input: "Hello.",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });
    assert!(plan.activated_world_info.contains(&61));
    assert!(!plan.activated_world_info.contains(&62));
    assert!(!plan.activated_world_info.contains(&63));
    assert!(plan.activated_world_info.contains(&64));
}

#[test]
fn trims_example_blocks_before_history_when_context_is_tight() {
    let filler = "雪落在窗台上，".repeat(20);
    let mes_example = (1..=5)
        .map(|index| {
            format!("<START>\n{{{{user}}}}: 第{index}段问题，{filler}\n{{{{char}}}}: 第{index}段回答，{filler}")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let card = CharacterCard {
        mes_example,
        ..card()
    };
    let long_user = "走进客栈，".repeat(10);
    let long_assistant = "抬头看他，".repeat(10);
    let chat = vec![
        ChatMessage::user("Traveler", long_user),
        ChatMessage::assistant("Seraphina", long_assistant),
        ChatMessage::user("Traveler", "来一间房。"),
    ];
    let mut tight = settings();
    tight.max_context = 1_500;
    tight.reserved_tokens = 0;
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &[],
        preset: &GenerationConfig::default(),
        user_input: "还有房吗？",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: tight,
    });
    assert!(
        plan.stats.examples_trimmed > 0,
        "tight budget should drop trailing example blocks"
    );
    assert!(
        plan.messages.iter().any(|m| m.content == "来一间房。"),
        "trimming examples must leave room for recent history"
    );
    assert!(plan.stats.example_tokens > 0);
}

#[test]
fn keeps_all_examples_when_context_is_roomy() {
    let card = CharacterCard {
        mes_example: "<START>\n{{user}}: 一\n{{char}}: 二\n<START>\n{{user}}: 三\n{{char}}: 四"
            .into(),
        ..card()
    };
    let mut roomy = settings();
    roomy.max_context = 8_192;
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[ChatMessage::user("Traveler", "Hello.")],
        world_info: &[],
        preset: &GenerationConfig::default(),
        user_input: "Hello.",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: roomy,
    });
    assert_eq!(plan.stats.examples_trimmed, 0);
    assert_eq!(
        plan.messages
            .iter()
            .filter(|m| m.name.as_deref() == Some("example_assistant"))
            .count(),
        2
    );
}

#[test]
fn persona_position_after_char_keeps_traveller_after_description() {
    let card = card();
    let preset = GenerationConfig {
        persona_position: 1,
        ..Default::default()
    };
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "A traveller in a red cloak.",
        chat: &[ChatMessage::user("Traveler", "Hello.")],
        world_info: &[],
        preset: &preset,
        user_input: "Hello.",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });
    let contents: Vec<&str> = plan.messages.iter().map(|m| m.content.as_str()).collect();
    let description = contents
        .iter()
        .position(|c| c.contains("A knight"))
        .unwrap();
    let persona = contents
        .iter()
        .position(|c| c.contains("red cloak"))
        .unwrap();
    let personality = contents
        .iter()
        .position(|c| c.contains("Calm, loyal"))
        .unwrap();
    assert!(description < persona && persona < personality);
}
