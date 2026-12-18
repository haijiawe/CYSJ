//! 提示词编译测试：activation

use super::*;

#[test]
fn world_info_recursion_and_recursion_flags() {
    let card = card();
    let preset = GenerationConfig::default();
    let entries = vec![
        WorldInfoEntry {
            uid: 20,
            key: vec!["dragon".into()],
            content: "The dragon guards the sunstone.".into(),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 21,
            key: vec!["sunstone".into()],
            content: "The sunstone is old.".into(),
            ..Default::default()
        },
    ];
    let compile_with = |recursive: bool, mutate: fn(&mut [WorldInfoEntry])| {
        let mut entries = entries.clone();
        mutate(&mut entries);
        compile(&PromptInput {
            character: &card,
            persona_name: "Traveler",
            persona_description: "",
            chat: &[],
            world_info: &entries,
            preset: &preset,
            user_input: "dragon",
            author_note: None,
            author_note_depth: 0,
            author_note_interval: 1,
            author_note_position: 0,
            author_note_role: 0,
            settings: PromptSettings {
                recursive_world_info: recursive,
                tokenizer: TokenizerKind::Estimate,
                ..settings()
            },
        })
    };

    let plan = compile_with(true, |_| {});
    assert!(plan.activated_world_info.contains(&20));
    assert!(plan.activated_world_info.contains(&21));

    let plan = compile_with(false, |_| {});
    assert!(plan.activated_world_info.contains(&20));
    assert!(!plan.activated_world_info.contains(&21));

    let plan = compile_with(true, |entries| entries[1].exclude_recursion = true);
    assert!(!plan.activated_world_info.contains(&21));

    let plan = compile_with(true, |entries| entries[0].prevent_recursion = true);
    assert!(!plan.activated_world_info.contains(&21));

    let plan = compile_with(true, |entries| {
        entries[1].delay_until_recursion = serde_json::json!(true)
    });
    assert!(plan.activated_world_info.contains(&21));
}

#[test]
fn world_info_group_override_and_scoring() {
    let card = card();
    let preset = GenerationConfig::default();
    let base = WorldInfoEntry {
        key: vec!["relic".into()],
        content: "Low priority relic.".into(),
        group: "relic_group".into(),
        ..Default::default()
    };
    let mut override_entries = vec![
        WorldInfoEntry {
            uid: 30,
            order: 100,
            ..base.clone()
        },
        WorldInfoEntry {
            uid: 31,
            order: 200,
            group_override: true,
            content: "High priority relic.".into(),
            ..base.clone()
        },
    ];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &override_entries,
        preset: &preset,
        user_input: "relic",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            tokenizer: TokenizerKind::Estimate,
            ..settings()
        },
    });
    assert_eq!(plan.activated_world_info, vec![31]);

    override_entries[1].group_override = false;
    override_entries[1].key = vec!["relic".into(), "sword".into()];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &override_entries,
        preset: &preset,
        user_input: "relic sword",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            tokenizer: TokenizerKind::Estimate,
            use_group_scoring: true,
            ..settings()
        },
    });
    assert_eq!(plan.activated_world_info, vec![31]);
}

#[test]
fn world_info_probability_gates_activation() {
    let card = card();
    let preset = GenerationConfig::default();
    let entries = vec![
        WorldInfoEntry {
            uid: 40,
            key: vec!["relic".into()],
            probability: 0,
            use_probability: true,
            content: "Never.".into(),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 41,
            key: vec!["relic".into()],
            probability: 100,
            use_probability: true,
            content: "Always.".into(),
            ..Default::default()
        },
    ];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &entries,
        preset: &preset,
        user_input: "relic",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            tokenizer: TokenizerKind::Estimate,
            ..settings()
        },
    });
    assert!(!plan.activated_world_info.contains(&40));
    assert!(plan.activated_world_info.contains(&41));
}

#[test]
fn world_info_probability_rerolls_only_when_nonce_changes() {
    let card = card();
    let entries: Vec<WorldInfoEntry> = (0..6)
        .map(|index| WorldInfoEntry {
            uid: 50 + index,
            key: vec!["relic".into()],
            probability: 50,
            use_probability: true,
            content: format!("Half chance {index}."),
            ..Default::default()
        })
        .collect();
    let compile_with = |nonce: u64| {
        compile(&PromptInput {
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
                tokenizer: TokenizerKind::Estimate,
                world_info_roll_nonce: nonce,
                ..settings()
            },
        })
        .activated_world_info
    };
    assert_eq!(compile_with(0), compile_with(0), "nonce=0 必须可复现");
    let base = compile_with(0);
    let differs = (1..=12).any(|nonce| compile_with(nonce) != base);
    assert!(differs, "重 roll 打开后，12 次里应至少换出一组不同结果");
}

#[test]
fn world_info_probability_uses_default_depth_and_active_swipe() {
    let card = card();
    let preset = GenerationConfig::default();
    let chat = [
        ChatMessage::user("Traveler", "old map"),
        ChatMessage {
            swipes: vec!["ignored".into(), "星门".into()],
            swipe_id: 1,
            ..ChatMessage::assistant("Seraphina", "unselected")
        },
    ];
    let entries = [
        WorldInfoEntry {
            uid: 51,
            key: vec!["relic".into()],
            scan_depth: Some(serde_json::json!(0)),
            order: 20,
            probability: 50,
            use_probability: true,
            sticky: 2,
            content: "Lucky relic.".into(),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 52,
            key: vec!["星门".into()],
            order: 10,
            cooldown: 3,
            content: "The gate is open.".into(),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 53,
            key: vec!["old map".into()],
            scan_depth: Some(serde_json::json!(2)),
            order: 30,
            content: "An old map.".into(),
            ..Default::default()
        },
    ];
    for (scan_depth, activated) in [(0, &[53][..]), (1, &[52, 53]), (99, &[52, 51, 53])] {
        let plan = compile(&PromptInput {
            character: &card,
            persona_name: "Traveler",
            persona_description: "",
            chat: &chat,
            world_info: &entries,
            preset: &preset,
            user_input: "relic",
            author_note: None,
            author_note_depth: 0,
            author_note_interval: 1,
            author_note_position: 0,
            author_note_role: 0,
            settings: PromptSettings {
                scan_depth,
                world_info_timing: WorldInfoTiming {
                    current_len: 2,
                    after_len: 4,
                },
                tokenizer: TokenizerKind::Estimate,
                ..settings()
            },
        });
        assert_eq!(plan.activated_world_info, activated);
        for entry in &entries {
            assert_eq!(
                plan.messages
                    .iter()
                    .any(|m| m.content.contains(&entry.content)),
                activated.contains(&entry.uid),
            );
        }
        assert_eq!(
            plan.timed_world_info
                .sticky
                .get(&51)
                .map(|e| (e.start, e.end)),
            (scan_depth == 99).then_some((4, 6)),
        );
        assert_eq!(
            plan.timed_world_info
                .cooldown
                .get(&52)
                .map(|e| (e.start, e.end)),
            (scan_depth != 0).then_some((4, 7)),
        );
    }
}

#[test]
fn history_overflow_stops_at_newest_contiguous_suffix() {
    let card = CharacterCard {
        description: "Desc".into(),
        mes_example: String::new(),
        ..card()
    };
    let chat = vec![
        ChatMessage::user("Traveler", "old_small"),
        ChatMessage::assistant("Seraphina", "x".repeat(3000)),
        ChatMessage::user("Traveler", "new_small"),
    ];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &[],
        preset: &GenerationConfig::default(),
        user_input: "next",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            max_context: 600,
            reserved_tokens: 0,
            tokenizer: TokenizerKind::Estimate,
            ..Default::default()
        },
    });

    let contents: Vec<_> = plan.messages.iter().map(|m| m.content.as_str()).collect();
    assert!(contents.contains(&"new_small"));
    assert!(!contents.contains(&"old_small"));
    assert!(plan.stats.dropped_history >= 2);
}

#[test]
fn author_note_uses_configured_depth() {
    let card = CharacterCard {
        description: "Desc".into(),
        mes_example: String::new(),
        ..card()
    };
    let chat = vec![
        ChatMessage::user("Traveler", "one"),
        ChatMessage::assistant("Seraphina", "two"),
    ];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &[],
        preset: &GenerationConfig::default(),
        user_input: "three",
        author_note: Some("Stay quiet."),
        author_note_depth: 2,
        author_note_interval: 1,
        author_note_position: 1,
        author_note_role: 0,
        settings: PromptSettings {
            max_context: 4096,
            reserved_tokens: 0,
            ..Default::default()
        },
    });

    let contents: Vec<_> = plan.messages.iter().map(|m| m.content.as_str()).collect();
    let note_at = contents.iter().position(|c| *c == "Stay quiet.").unwrap();
    assert_eq!(contents[note_at + 1], "one");
    assert_eq!(contents[note_at + 2], "two");
}

#[test]
fn custom_prompt_order_moves_and_drops_sections() {
    let card = card();
    let chat = vec![
        ChatMessage::assistant("Seraphina", "Greeting"),
        ChatMessage::user("Traveler", "earlier"),
    ];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "A traveler",
        chat: &chat,
        world_info: &[],
        preset: &GenerationConfig::default(),
        user_input: "What next?",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            max_context: 4096,
            reserved_tokens: 0,
            prompt_order: vec![
                PromptSection::Persona,
                PromptSection::ChatHistory,
                PromptSection::System,
            ],
            ..Default::default()
        },
    });

    let contents: Vec<_> = plan.messages.iter().map(|m| m.content.as_str()).collect();
    let persona_at = contents
        .iter()
        .position(|c| *c == "A traveler")
        .expect("persona should be kept");
    let history_at = contents
        .iter()
        .position(|c| *c == "Greeting")
        .expect("history should be kept");
    let system_at = contents
        .iter()
        .position(|c| c.contains("Seraphina"))
        .expect("system should be kept");
    assert!(persona_at < history_at);
    assert!(history_at < system_at);
    assert!(!contents.iter().any(|c| c.contains("Desc")));
    assert!(!contents.iter().any(|c| c.contains("Well met, traveler.")));
    assert_eq!(contents.last(), Some(&"What next?"));
}

#[test]
fn instruct_wrappers_apply_by_role() {
    let card = CharacterCard {
        description: String::new(),
        personality: String::new(),
        scenario: String::new(),
        mes_example: String::new(),
        ..card()
    };
    let chat = vec![
        ChatMessage::assistant("Seraphina", "Greeting"),
        ChatMessage::user("Traveler", "Earlier"),
    ];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &[],
        preset: &GenerationConfig::default(),
        user_input: "What do you see?",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            max_context: 4096,
            reserved_tokens: 0,
            tokenizer: TokenizerKind::Estimate,
            instruct: InstructSettings {
                enabled: true,
                system_prefix: "[S]{{char}} ".into(),
                system_suffix: " [/S]".into(),
                user_prefix: "[U] ".into(),
                user_suffix: " [/U]".into(),
                assistant_prefix: "[A] ".into(),
                assistant_suffix: " [/A]".into(),
                ..Default::default()
            },
            ..Default::default()
        },
    });

    assert!(
        plan.messages
            .first()
            .unwrap()
            .content
            .starts_with("[S]Seraphina ")
    );
    assert_eq!(
        plan.messages.last().unwrap().content,
        "[U] What do you see? [/U]"
    );
    let history: Vec<_> = plan
        .messages
        .iter()
        .filter(|m| m.role != "system")
        .map(|m| m.content.as_str())
        .collect();
    assert_eq!(
        history,
        vec![
            "[A] Greeting [/A]",
            "[U] Earlier [/U]",
            "[U] What do you see? [/U]"
        ]
    );
}

#[test]
fn world_book_deserializes_import_format() {
    let raw = serde_json::json!({
        "entries": {
            "0": {
                "uid": 0,
                "key": ["dragon"],
                "content": "Dragons hoard gold.",
                "order": 10,
                "position": 0,
                "disable": false
            }
        }
    });
    let book: WorldInfoBook = serde_json::from_value(raw).unwrap();
    assert_eq!(book.entries.len(), 1);
    assert_eq!(book.entries["0"].key, vec!["dragon".to_string()]);
}

#[test]
fn world_info_per_entry_scan_depth_overrides_global() {
    let card = card();
    let chat = vec![
        ChatMessage::assistant("Seraphina", "The dragon slept here."),
        ChatMessage::user("Traveler", "recent"),
    ];
    let entries = vec![
        WorldInfoEntry {
            uid: 60,
            key: vec!["dragon".into()],
            content: "Dragon lore.".into(),
            scan_depth: Some(serde_json::json!(2)),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 61,
            key: vec!["dragon".into()],
            content: "Should not trigger.".into(),
            ..Default::default()
        },
    ];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &entries,
        preset: &GenerationConfig::default(),
        user_input: "current",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            scan_depth: 0,
            tokenizer: TokenizerKind::Estimate,
            ..settings()
        },
    });
    assert!(plan.activated_world_info.contains(&60));
    assert!(!plan.activated_world_info.contains(&61));
    assert!(
        plan.messages
            .iter()
            .any(|message| message.content.contains("Dragon lore."))
    );
}
