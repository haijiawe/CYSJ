use super::*;
use dimworld_domain::WorldInfoBook;

fn card() -> CharacterCard {
    CharacterCard {
        id: "seraphina".into(),
        name: "Seraphina".into(),
        description: "A knight of the silver dawn.".into(),
        personality: "Calm, loyal.".into(),
        scenario: "A Dimworld at midnight.".into(),
        mes_example: "<START>\n{{user}}: Hello.\n{{char}}: Well met, traveler.".into(),
        ..Default::default()
    }
}

fn settings() -> PromptSettings {
    PromptSettings {
        max_context: 2048,
        reserved_tokens: 256,
        ..Default::default()
    }
}

#[test]
fn compiles_in_expected_order() {
    let card = card();
    let preset = GenerationPreset::default();
    let chat = vec![ChatMessage::user("Traveler", "I push the door open.")];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &[],
        preset: &preset,
        user_input: "What do you see?",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });

    assert_eq!(plan.messages.first().unwrap().role, "system");
    assert!(plan.messages.first().unwrap().content.contains("Seraphina"));
    assert_eq!(plan.messages.last().unwrap().role, "user");
    assert_eq!(plan.messages.last().unwrap().content, "What do you see?");
    assert!(
        plan.messages
            .iter()
            .any(|m| m.name.as_deref() == Some("example_assistant"))
    );
}

#[test]
fn memory_summary_is_injected_before_history_and_counted() {
    let card = card();
    let preset = GenerationPreset::default();
    let chat = vec![ChatMessage::user("Traveler", "I push the door open.")];
    let plan = compile_with_memory(
        &PromptInput {
            character: &card,
            persona_name: "Traveler",
            persona_description: "",
            chat: &chat,
            world_info: &[],
            preset: &preset,
            user_input: "What happened before?",
            author_note: None,
            author_note_depth: 0,
            author_note_interval: 1,
            author_note_position: 0,
            author_note_role: 0,
            settings: settings(),
        },
        Some("The traveler entered the glade and met Seraphina."),
    );

    let memory_index = plan
        .messages
        .iter()
        .position(|m| m.content.starts_with("[Memory Summary]"))
        .expect("memory summary should be injected");
    let history_index = plan
        .messages
        .iter()
        .position(|m| m.content == "I push the door open.")
        .expect("history should be present");
    assert!(memory_index < history_index);
    assert!(plan.stats.memory_tokens > 0);
    assert!(plan.stats.total_tokens >= plan.stats.memory_tokens);
}

#[test]
fn splits_system_messages_in_script_order() {
    let card = CharacterCard {
        description: "Desc".into(),
        personality: "Pers".into(),
        scenario: "Scene".into(),
        mes_example: String::new(),
        ..card()
    };
    let entries = vec![
        WorldInfoEntry {
            uid: 1,
            key: vec!["dragon".into()],
            content: "Lore A".into(),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 2,
            key: vec!["dragon".into()],
            content: "Lore B".into(),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 3,
            content: "After".into(),
            constant: true,
            position: serde_json::json!(1),
            ..Default::default()
        },
    ];
    let chat = vec![ChatMessage::assistant("Seraphina", "Greeting")];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &entries,
        preset: &GenerationPreset::default(),
        user_input: "dragon",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });

    let contents: Vec<_> = plan.messages.iter().map(|m| m.content.as_str()).collect();
    assert_eq!(contents[1], "Lore B\nLore A");
    assert_eq!(contents[2], "Desc");
    assert_eq!(contents[3], "Pers");
    assert_eq!(contents[4], "Scene");
    assert_eq!(contents[5], "After");
    assert_eq!(contents[6], "[Start a new Chat]");
    assert_eq!(contents[7], "Greeting");
    assert_eq!(contents.last(), Some(&"dragon"));
}

#[test]
fn macros_are_replaced() {
    let card = card();
    let preset = GenerationPreset {
        system_prompt: "You are {{char}}, talking to {{user}}.".into(),
        ..Default::default()
    };
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &[],
        preset: &preset,
        user_input: "Hi",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });
    let system = &plan.messages[0].content;
    assert!(system.contains("You are Seraphina, talking to Traveler."));
}

#[test]
fn generation_type_and_idle_duration_macros_render() {
    let card = card();
    let preset = GenerationPreset {
        system_prompt: "type={{lastGenerationType}} idle={{idleDuration}}".into(),
        ..Default::default()
    };
    let mut settings = settings();
    settings.generation_type = "swipe".into();
    settings.idle_duration = "12 分钟".into();
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &[],
        preset: &preset,
        user_input: "Hi",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings,
    });
    let system = &plan.messages[0].content;
    assert!(system.contains("type=swipe"), "{system}");
    assert!(system.contains("idle=12 分钟"), "{system}");
}

#[test]
fn last_generation_type_defaults_to_normal() {
    let card = card();
    let preset = GenerationPreset {
        system_prompt: "type={{lastGenerationType}}".into(),
        ..Default::default()
    };
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &[],
        preset: &preset,
        user_input: "Hi",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });
    assert!(plan.messages[0].content.contains("type=normal"));
}

#[test]
fn world_info_budget_cap_trims_activation() {
    let card = card();
    let entries = vec![
        WorldInfoEntry {
            uid: 90,
            key: vec!["dragon".into()],
            content: "Dragon lore one two three four five six seven eight nine ten.".into(),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 91,
            key: vec!["dragon".into()],
            content:
                "Dragon lore eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen."
                    .into(),
            ..Default::default()
        },
    ];
    let base = PromptSettings {
        max_context: 400,
        reserved_tokens: 0,
        world_info_budget_ratio: 0.25,
        tokenizer: TokenizerKind::Estimate,
        ..Default::default()
    };
    let compile_with = |settings: PromptSettings| {
        compile(&PromptInput {
            character: &card,
            persona_name: "Traveler",
            persona_description: "",
            chat: &[],
            world_info: &entries,
            preset: &GenerationPreset::default(),
            user_input: "dragon",
            author_note: None,
            author_note_depth: 0,
            author_note_interval: 1,
            author_note_position: 0,
            author_note_role: 0,
            settings,
        })
        .activated_world_info
    };
    assert_eq!(compile_with(base.clone()), vec![90, 91]);
    let capped = PromptSettings {
        world_info_budget_cap: 1,
        ..base
    };
    assert_eq!(compile_with(capped), vec![90]);
}

#[test]
fn variable_macros_write_back_local_and_global_values() {
    let card = card();
    let preset = GenerationPreset {
            system_prompt: "{{setvar::mood::tense}}{{getvar::mood}}|{{setglobalvar::weather::snow}}{{getglobalvar::weather}}|{{addvar::count::2}}{{getvar::count}}"
                .into(),
            ..Default::default()
        };
    let mut settings = settings();
    settings.variables = VariableStore {
        chat: BTreeMap::from([("count".to_string(), serde_json::json!(1))]),
        global: BTreeMap::from([("weather".to_string(), serde_json::json!("rain"))]),
    };
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &[],
        preset: &preset,
        user_input: "Hi",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings,
    });
    assert!(
        plan.messages[0].content.contains("tense")
            && plan.messages[0].content.contains("snow")
            && plan.messages[0].content.contains('3'),
        "{}",
        plan.messages[0].content
    );
    assert_eq!(plan.variables.chat["mood"], serde_json::json!("tense"));
    assert_eq!(plan.variables.chat["count"], serde_json::json!(3));
    assert_eq!(plan.variables.global["weather"], serde_json::json!("snow"));
}

#[test]
fn macro_if_roll_and_unknown_are_expanded() {
    let card = card();
    let preset = GenerationPreset {
        system_prompt: "{{char}}|{{user}}|{{if::0::YES::NO}}|{{roll:1d1}}|{{unknown::x}}".into(),
        ..Default::default()
    };
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &[],
        preset: &preset,
        user_input: "Hi",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });
    let system = &plan.messages[0].content;
    assert!(system.contains("Seraphina|Traveler|NO|1|{{unknown::x}}"));
}

#[test]
fn macro_if_blocks_support_else_nesting_and_inversion() {
    let card = card();
    let preset = GenerationPreset {
            system_prompt: "{{if description}}D{{else}}N{{/if}}|{{if !description}}EMPTY{{/if}}|{{if 0}}Y{{else}}Z{{/if}}|{{if personality}}A{{if 0}}B{{else}}C{{/if}}{{/if}}"
                .into(),
            ..Default::default()
        };
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &[],
        preset: &preset,
        user_input: "Hi",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });
    let system = &plan.messages[0].content;
    assert_eq!(system, "D||Z|AC");
}

#[test]
fn custom_prompt_is_injected_into_selected_section() {
    let card = card();
    let preset = GenerationPreset::default();
    let mut settings = settings();
    settings.custom_prompts = vec![CustomPrompt {
        id: "rule".into(),
        name: "规则".into(),
        content: "CUSTOM-RULE-42".into(),
        role: "system".into(),
        section: PromptSection::System,
        position: PromptPosition::Before,
        order: 0,
        depth: None,
        enabled: true,
    }];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &[],
        preset: &preset,
        user_input: "Hi",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings,
    });
    assert!(
        plan.messages
            .iter()
            .any(|message| message.content.contains("CUSTOM-RULE-42"))
    );
}

#[test]
fn preset_story_string_replaces_character_blocks() {
    let card = card();
    let preset = GenerationPreset {
        story_string:
            "STORY:{{description}}/{{personality}}/{{scenario}}/{{persona}}/{{char}}/{{user}}"
                .into(),
        ..Default::default()
    };
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "A traveler.",
        chat: &[],
        world_info: &[],
        preset: &preset,
        user_input: "Hi",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });
    let story = plan
        .messages
        .iter()
        .find(|message| message.content.starts_with("STORY:"))
        .expect("story string should be in prompt");
    assert_eq!(
        story.content,
        "STORY:A knight of the silver dawn./Calm, loyal./A Dimworld at midnight./A traveler./Seraphina/Traveler"
    );
    assert!(!plan.messages.iter().any(|message| {
        message.content == "A knight of the silver dawn." || message.content == "Calm, loyal."
    }));
}

#[test]
fn context_template_wraps_history_and_input() {
    let card = card();
    let preset = GenerationPreset {
        context_template: "[{{role}}|{{name}}] {{message}}".into(),
        ..Default::default()
    };
    let chat = vec![
        ChatMessage::user("Traveler", "Hello"),
        ChatMessage::assistant("Seraphina", "Well met."),
    ];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &[],
        preset: &preset,
        user_input: "One room.",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });
    let contents: Vec<_> = plan.messages.iter().map(|m| m.content.as_str()).collect();
    assert!(contents.contains(&"[user|Traveler] Hello"));
    assert!(contents.contains(&"[assistant|Seraphina] Well met."));
    assert_eq!(contents.last(), Some(&"[user|Traveler] One room."));
}

#[test]
fn group_history_keeps_only_current_speaker_as_assistant() {
    let card = card();
    let chat = vec![
        ChatMessage::user("Traveler", "Hello"),
        ChatMessage::assistant("Seraphina", "Well met."),
        ChatMessage::assistant("Rowan", "Evening."),
    ];
    let mut prompt_settings = settings();
    prompt_settings.group_name = "Inn".into();
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &[],
        preset: &GenerationPreset::default(),
        user_input: "One room.",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: prompt_settings,
    });
    let assistants: Vec<_> = plan
        .messages
        .iter()
        .filter(|message| message.role == "assistant")
        .collect();
    assert_eq!(assistants.len(), 1);
    assert_eq!(assistants[0].content, "Well met.");
    assert_eq!(assistants[0].name.as_deref(), Some("Seraphina"));
    let other_as_user = plan
        .messages
        .iter()
        .any(|message| message.role == "user" && message.content == "[Rowan] Evening.");
    assert!(other_as_user, "{:?}", plan.messages);
}

#[test]
fn normalizes_crlf_in_card_text() {
    let card = CharacterCard {
        description: "Line1\r\nLine2".into(),
        personality: String::new(),
        scenario: String::new(),
        mes_example: String::new(),
        ..card()
    };
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &[],
        preset: &GenerationPreset::default(),
        user_input: "Hi",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });
    assert_eq!(plan.messages[1].content, "Line1\nLine2");
}

#[test]
fn world_info_triggers_on_keyword_and_constant() {
    let card = card();
    let preset = GenerationPreset::default();
    let entries = vec![
        WorldInfoEntry {
            uid: 1,
            key: vec!["silver".into()],
            content: "The silver dawn order is at war.".into(),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 2,
            key: vec![],
            keysecondary: vec!["never-present".into()],
            content: "It is always raining.".into(),
            constant: true,
            selective: true,
            selective_logic: 3,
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
        user_input: "Tell me about the silver blade.",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });
    assert!(plan.activated_world_info.contains(&1));
    assert!(plan.activated_world_info.contains(&2));
    let system = plan
        .messages
        .iter()
        .filter(|m| m.role == "system")
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(system.contains("silver dawn"));
    assert!(system.contains("always raining"));
}

#[test]
fn vectorized_world_info_is_forced_active_without_keyword() {
    let card = card();
    let entries = vec![
        WorldInfoEntry {
            uid: 1,
            key: vec!["silver".into()],
            content: "The silver dawn order is at war.".into(),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 7,
            key: vec!["semantic-only".into()],
            content: "The hidden heir carries the old seal.".into(),
            vectorized: true,
            ..Default::default()
        },
    ];
    let mut settings = settings();
    settings.vectorized_world_info = vec![7];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &entries,
        preset: &GenerationPreset::default(),
        user_input: "Who is the heir?",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings,
    });
    assert!(plan.activated_world_info.contains(&7));
    let system = plan
        .messages
        .iter()
        .filter(|m| m.role == "system")
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(system.contains("hidden heir"));
}

#[test]
fn history_is_trimmed_by_budget() {
    let card = card();
    let preset = GenerationPreset::default();
    let chat: Vec<ChatMessage> = (0..40)
        .map(|i| ChatMessage::user("Traveler", format!("message {i} with some padding text")))
        .collect();
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &[],
        preset: &preset,
        user_input: "continue",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            max_context: 512,
            reserved_tokens: 256,
            ..Default::default()
        },
    });
    assert!(plan.stats.dropped_history > 0);
    assert!(
        !plan
            .messages
            .iter()
            .any(|m| m.content.contains("message 0 "))
    );
    assert!(
        plan.messages
            .iter()
            .any(|m| m.content.contains("message 39"))
    );
}

#[test]
fn examples_are_system_named_messages() {
    let card = CharacterCard {
        mes_example: "<START>\nTraveler: Hello.\nSeraphina: Well met.".into(),
        ..card()
    };
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &[],
        preset: &GenerationPreset::default(),
        user_input: "Hi",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });

    let examples: Vec<_> = plan
        .messages
        .iter()
        .filter(|m| m.name.as_deref().is_some_and(|n| n.starts_with("example_")))
        .collect();
    assert_eq!(examples.len(), 2);
    assert!(examples.iter().all(|m| m.role == "system"));
    assert_eq!(examples[0].name.as_deref(), Some("example_user"));
    assert_eq!(examples[1].name.as_deref(), Some("example_assistant"));
    assert!(
        plan.messages
            .iter()
            .any(|m| m.role == "system" && m.content == "[Example Chat]")
    );
}

#[test]
fn character_phi_overrides_preset() {
    let card = CharacterCard {
        post_history_instructions: "CARD PHI".into(),
        ..card()
    };
    let preset = GenerationPreset {
        post_history_instructions: "PRESET PHI".into(),
        ..Default::default()
    };
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &[],
        preset: &preset,
        user_input: "Hi",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });

    let phi: Vec<_> = plan
        .messages
        .iter()
        .filter(|m| m.content.contains("PHI"))
        .map(|m| m.content.as_str())
        .collect();
    assert_eq!(phi, vec!["CARD PHI"]);
    assert_eq!(plan.messages.last().unwrap().content, "Hi");
}

#[test]
fn continue_does_not_append_empty_user_message() {
    let chat = vec![
        ChatMessage::user("Traveler", "Hello"),
        ChatMessage::assistant("Seraphina", "Well met"),
    ];
    let plan = compile_continue(&PromptInput {
        character: &card(),
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &[],
        preset: &GenerationPreset::default(),
        user_input: "",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });
    assert_eq!(plan.messages.last().unwrap().content, "Well met");
    assert_eq!(plan.messages.last().unwrap().role, "assistant");
}

#[test]
fn persona_description_is_before_character_block() {
    let card = CharacterCard {
        description: "Desc".into(),
        personality: String::new(),
        scenario: String::new(),
        mes_example: String::new(),
        ..card()
    };
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "A wandering ranger.",
        chat: &[],
        world_info: &[],
        preset: &GenerationPreset::default(),
        user_input: "Hi",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });

    let contents: Vec<_> = plan.messages.iter().map(|m| m.content.as_str()).collect();
    let persona_at = contents
        .iter()
        .position(|c| *c == "A wandering ranger.")
        .unwrap();
    let desc_at = contents.iter().position(|c| *c == "Desc").unwrap();
    assert!(persona_at < desc_at);
}

#[test]
fn character_depth_prompt_is_injected_relative_to_history() {
    let card = CharacterCard {
        description: "Desc".into(),
        depth_prompt: Some(dimworld_domain::DepthPrompt {
            prompt: "Stay in Seraphina's voice.".into(),
            depth: 2,
            role: "system".into(),
        }),
        ..card()
    };
    let chat = vec![
        ChatMessage::user("Traveler", "one"),
        ChatMessage::assistant("Seraphina", "two"),
        ChatMessage::user("Traveler", "three"),
        ChatMessage::assistant("Seraphina", "four"),
    ];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &[],
        preset: &GenerationPreset::default(),
        user_input: "five",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            max_context: 4096,
            reserved_tokens: 0,
            ..Default::default()
        },
    });

    let contents: Vec<_> = plan.messages.iter().map(|m| m.content.as_str()).collect();
    let depth_at = contents
        .iter()
        .position(|c| *c == "Stay in Seraphina's voice.")
        .unwrap();
    // 4 条历史，depth=2：插在倒数第 2 条之前，即 three 之前。
    assert_eq!(contents[depth_at + 1], "three");
    assert_eq!(contents[depth_at + 2], "four");
}

#[test]
fn estimate_scale_moves_only_the_guessed_tokenizer() {
    // scale=1.0 必须与旧口径逐位一致，否则老聊天的预算会整体漂移。
    assert_eq!(estimate_tokens_scaled("hello world", 1.0), 4);
    assert_eq!(estimate_tokens_scaled("中文四字", 1.0), 4);
    // 校准后按乘子放大；向上取整，永远不为 0。
    assert_eq!(estimate_tokens_scaled("hello world", 1.5), 6);
    assert_eq!(estimate_tokens_scaled("a", 0.1), 1);
    // 精确编码不看乘子：它本来就是准的。
    assert_eq!(
        count_tokens_scaled("hello world", TokenizerKind::Cl100k, 3.0),
        2
    );
    assert_eq!(
        count_tokens_scaled("hello world", TokenizerKind::Estimate, 1.5),
        6
    );
}

#[test]
fn calibration_needs_enough_samples_and_converges() {
    let mut calibration = TokenizerCalibration::for_model("deepseek-v4.1-flash");
    assert_eq!(calibration.scale(), 1.0);
    // 太短的样本会把固定开销算成比例误差，直接丢弃。
    assert!(!calibration.observe(30, 60));
    assert_eq!(calibration.samples, 0);
    assert!(calibration.observe(1_000, 1_300));
    assert!((calibration.scale() - 1.3).abs() < 0.001);
    // 换模型重新学：比例回到 1.0。
    let mut other = TokenizerCalibration::for_model("gpt-4o-mini");
    assert_eq!(other.scale(), 1.0);
    assert!(!other.observe(0, 100));
}

#[test]
fn context_window_hint_covers_known_families_and_refuses_unknown() {
    assert_eq!(context_window_hint("gpt-4o-mini"), Some(128_000));
    assert_eq!(context_window_hint("gpt-3.5-turbo"), Some(16_385));
    assert_eq!(context_window_hint("o3-mini"), Some(200_000));
    assert_eq!(context_window_hint("claude-sonnet-4"), Some(200_000));
    assert_eq!(
        context_window_hint("workbuddy-ai/deepseek-v4.1-flash"),
        Some(128_000)
    );
    // gpt-4.1 是 1M，不能被 "gpt-4" 前缀规则错判成 8K。
    assert_eq!(context_window_hint("gpt-4.1-mini"), Some(1_047_576));
    assert_eq!(context_window_hint("qwen2.5-1m-instruct"), Some(1_000_000));
    // 认不出来就必须交回 None，让调用方用保守回退，而不是瞎猜一个大窗口。
    assert_eq!(context_window_hint("some-local-mixture-7b"), None);
    const { assert!(FALLBACK_CONTEXT_WINDOW <= 131_072) };
}

#[test]
fn exact_tokenizer_counts_known_text() {
    assert_eq!(count_tokens("hello world", TokenizerKind::Cl100k), 2);
    assert_eq!(count_tokens("hello world", TokenizerKind::O200k), 2);
    assert_eq!(count_tokens("hello world", TokenizerKind::Estimate), 4);
    let plan = compile(&PromptInput {
        character: &card(),
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
        world_info: &[],
        preset: &GenerationPreset::default(),
        user_input: "hello world",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });
    assert_eq!(plan.stats.tokenizer, "o200k_base");
    assert!(plan.stats.exact_tokens);
    assert!(plan.stats.total_tokens > 0);
}

#[test]
fn world_info_secondary_keys_follow_key_logic() {
    let card = card();
    let preset = GenerationPreset::default();
    let entries = vec![
        WorldInfoEntry {
            uid: 10,
            key: vec!["moon".into()],
            keysecondary: vec!["silver".into()],
            selective: true,
            selective_logic: 0,
            content: "AND_ANY".into(),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 11,
            key: vec!["moon".into()],
            keysecondary: vec!["silver".into(), "gold".into()],
            selective: true,
            selective_logic: 3,
            content: "AND_ALL".into(),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 12,
            key: vec!["moon".into()],
            keysecondary: vec!["silver".into()],
            selective: true,
            selective_logic: 2,
            content: "NOT_ANY".into(),
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 13,
            key: vec!["sun".into()],
            keysecondary: vec!["gold".into()],
            selective: true,
            selective_logic: 1,
            content: "NOT_ALL".into(),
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
        user_input: "moon silver sun",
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
    assert!(plan.activated_world_info.contains(&10));
    assert!(!plan.activated_world_info.contains(&11));
    assert!(!plan.activated_world_info.contains(&12));
    assert!(plan.activated_world_info.contains(&13));
}

#[test]
fn world_info_recursion_and_recursion_flags() {
    let card = card();
    let preset = GenerationPreset::default();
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
    let preset = GenerationPreset::default();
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
    let preset = GenerationPreset::default();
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
            preset: &GenerationPreset::default(),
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
    let preset = GenerationPreset::default();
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
        preset: &GenerationPreset::default(),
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
        preset: &GenerationPreset::default(),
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
        preset: &GenerationPreset::default(),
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
        preset: &GenerationPreset::default(),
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
        preset: &GenerationPreset::default(),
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
        preset: &GenerationPreset::default(),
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
        preset: &GenerationPreset::default(),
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
        preset: &GenerationPreset::default(),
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
        preset: &GenerationPreset::default(),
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
        preset: &GenerationPreset::default(),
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
        preset: &GenerationPreset::default(),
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
        preset: &GenerationPreset::default(),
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
            preset: &GenerationPreset::default(),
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
        preset: &GenerationPreset::default(),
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
        preset: &GenerationPreset::default(),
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
        preset: &GenerationPreset::default(),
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
        preset: &GenerationPreset::default(),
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
        preset: &GenerationPreset::default(),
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
    let preset = GenerationPreset {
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

#[test]
fn persona_position_at_depth_enters_history_not_top() {
    let card = card();
    let preset = GenerationPreset {
        persona_position: 4,
        persona_depth: 1,
        ..Default::default()
    };
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "A traveller in a red cloak.",
        chat: &[
            ChatMessage::user("Traveler", "First."),
            ChatMessage::assistant("Seraphina", "Second."),
        ],
        world_info: &[],
        preset: &preset,
        user_input: "Third.",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });
    let persona = plan
        .messages
        .iter()
        .position(|m| m.content.contains("red cloak"))
        .unwrap();
    // depth=1 落在最后一条历史之前，而不是系统提示词区。
    assert!(persona > 2);
    assert!(!plan.messages[0].content.contains("red cloak"));
}

#[test]
fn personality_and_scenario_formats_wrap_fields() {
    let card = card();
    let preset = GenerationPreset {
        personality_format: "[P]{{personality}}[/P]".into(),
        scenario_format: "[S]{{scenario}}[/S]".into(),
        ..Default::default()
    };
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[],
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
    assert!(
        plan.messages
            .iter()
            .any(|m| m.content == "[P]Calm, loyal.[/P]")
    );
    assert!(
        plan.messages
            .iter()
            .any(|m| m.content == "[S]A Dimworld at midnight.[/S]")
    );
}

#[test]
fn custom_chat_and_example_markers_are_used() {
    let card = card();
    let preset = GenerationPreset {
        new_chat_prompt: "[[NEW]]".into(),
        new_example_chat_prompt: "[[EX]]".into(),
        ..Default::default()
    };
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &[ChatMessage::assistant("Seraphina", "The gate opens.")],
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
    assert!(plan.messages.iter().any(|m| m.content == "[[NEW]]"));
    assert!(plan.messages.iter().any(|m| m.content == "[[EX]]"));
}

#[test]
fn impersonate_appends_control_prompt_and_skips_user_message() {
    let card = card();
    let preset = GenerationPreset {
        continue_nudge_prompt: "接着写".into(),
        ..Default::default()
    };
    let chat = vec![
        ChatMessage::user("Traveler", "I push the door open."),
        ChatMessage::assistant("Seraphina", "Well met, traveler."),
    ];
    let mut s = settings();
    s.generation_type = "impersonate".into();
    let plan = compile_impersonate(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &[],
        preset: &preset,
        user_input: "",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: s,
    });

    // 不追加玩家消息，也不追加续写提醒；最后一条是 system 的 impersonation 控制提示。
    let last = plan.messages.last().unwrap();
    assert_eq!(last.role, "system");
    assert!(last.content.contains("from the point of view of Traveler"));
    assert!(last.content.contains("Don't write as Seraphina"));
    assert!(!plan.messages.iter().any(|m| m.content == "接着写"));
    // 附加要求为空时不额外追加 user/system；最后一条就是 impersonation 提示。
}

#[test]
fn impersonate_uses_preset_prompt_and_trailing_instruction() {
    let card = card();
    let preset = GenerationPreset {
        impersonation_prompt: "以 {{user}} 的身份回复，别替 {{char}} 说话。".into(),
        ..Default::default()
    };
    let chat = vec![ChatMessage::assistant("Seraphina", "Well met, traveler.")];
    let plan = compile_impersonate(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &[],
        preset: &preset,
        user_input: "让语气更冷一点",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });

    let len = plan.messages.len();
    assert_eq!(plan.messages[len - 2].role, "system");
    assert_eq!(
        plan.messages[len - 2].content,
        "以 Traveler 的身份回复，别替 Seraphina 说话。"
    );
    assert_eq!(plan.messages[len - 1].role, "system");
    assert_eq!(plan.messages[len - 1].content, "让语气更冷一点");
}
#[test]
fn world_info_regex_rewrites_prompt_content_and_skips_emptied_entries() {
    let card = card();
    let preset = GenerationPreset::default();
    let chat = vec![ChatMessage::user("Traveler", "你好。")];
    let entries = vec![
        WorldInfoEntry {
            uid: 1,
            key: vec!["龙".into()],
            content: "这里有龙。".into(),
            constant: true,
            ..Default::default()
        },
        WorldInfoEntry {
            uid: 2,
            content: "整条都要被删掉。".into(),
            constant: true,
            ..Default::default()
        },
    ];
    let mut s = settings();
    s.world_info_regex_rules = vec![
        RegexRule {
            id: "wi-swap".into(),
            pattern: "龙".into(),
            replacement: "蛟".into(),
            enabled: true,
            target: RegexTarget::WorldInfo,
            ..Default::default()
        },
        RegexRule {
            id: "wi-drop".into(),
            pattern: "^整条.*$".into(),
            replacement: String::new(),
            enabled: true,
            target: RegexTarget::WorldInfo,
            ..Default::default()
        },
        // both 规则不该碰世界书。
        RegexRule {
            id: "both".into(),
            pattern: "你好".into(),
            replacement: "您好".into(),
            enabled: true,
            target: RegexTarget::Both,
            ..Default::default()
        },
    ];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &entries,
        preset: &preset,
        user_input: "在吗",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: s,
    });
    assert!(
        plan.messages
            .iter()
            .any(|m| m.content.contains("这里有蛟。"))
    );
    assert!(
        !plan
            .messages
            .iter()
            .any(|m| m.content.contains("这里有龙。"))
    );
    assert!(!plan.activated_world_info.contains(&2));
    // 原始条目不被改写（编译只改提示词里的副本）。
    assert_eq!(entries[0].content, "这里有龙。");
}

#[test]
fn impersonate_appends_assistant_prefill_after_instruction() {
    let card = card();
    let preset = GenerationPreset {
        impersonation_prompt: "以 {{user}} 的身份回复。".into(),
        assistant_impersonation: "（{{user}} 压低声音）".into(),
        ..Default::default()
    };
    let chat = vec![ChatMessage::assistant("Seraphina", "Well met, traveler.")];
    let plan = compile_impersonate(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &[],
        preset: &preset,
        user_input: "更冷一点",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: settings(),
    });
    let len = plan.messages.len();
    assert_eq!(plan.messages[len - 2].role, "system");
    assert_eq!(plan.messages[len - 2].content, "更冷一点");
    assert_eq!(plan.messages[len - 1].role, "assistant");
    assert_eq!(plan.messages[len - 1].content, "（Traveler 压低声音）");
}

#[test]
fn world_info_regex_respects_at_depth_window() {
    let card = card();
    let preset = GenerationPreset::default();
    let chat = vec![ChatMessage::user("Traveler", "你好。")];
    let at_depth = |uid: u64, depth: i64, content: &str| WorldInfoEntry {
        uid,
        content: content.into(),
        constant: true,
        position: serde_json::json!(4),
        depth,
        ..Default::default()
    };
    let entries = vec![
        at_depth(1, 2, "近处的龙"),
        at_depth(2, 6, "远处的龙"),
        at_depth(3, 0, "零层的龙"),
        WorldInfoEntry {
            uid: 4,
            content: "说明里的龙".into(),
            constant: true,
            ..Default::default()
        },
    ];
    let mut s = settings();
    s.world_info_regex_rules = vec![RegexRule {
        id: "depth-window".into(),
        pattern: "龙".into(),
        replacement: "蛟".into(),
        enabled: true,
        target: RegexTarget::WorldInfo,
        min_depth: 1,
        max_depth: 3,
        ..Default::default()
    }];
    let plan = compile(&PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &entries,
        preset: &preset,
        user_input: "在吗",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: s,
    });
    let all = plan
        .messages
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(all.contains("近处的蛟"), "depth 2 在窗口内应替换");
    assert!(all.contains("远处的龙"), "depth 6 超出 max_depth 不替换");
    assert!(all.contains("零层的龙"), "depth 0 低于 min_depth 不替换");
    assert!(all.contains("说明里的蛟"), "非 atDepth 条目不按深度过滤");
}

#[test]
fn prompt_only_rules_shape_prompt_but_not_saved_input() {
    let card = card();
    let preset = GenerationPreset::default();
    let chat = vec![ChatMessage::assistant("Seraphina", "旧回复。")];
    let entries = vec![WorldInfoEntry {
        uid: 1,
        content: "这里有龙。".into(),
        constant: true,
        ..Default::default()
    }];
    let mut s = settings();
    s.world_info_regex_rules = vec![
        RegexRule {
            id: "wi-prompt".into(),
            pattern: "龙".into(),
            replacement: "蛟".into(),
            enabled: true,
            target: RegexTarget::WorldInfo,
            prompt_only: true,
            ..Default::default()
        },
        RegexRule {
            id: "user-prompt".into(),
            pattern: "你好".into(),
            replacement: "您好".into(),
            enabled: true,
            target: RegexTarget::UserInput,
            prompt_only: true,
            ..Default::default()
        },
    ];
    let input = PromptInput {
        character: &card,
        persona_name: "Traveler",
        persona_description: "",
        chat: &chat,
        world_info: &entries,
        preset: &preset,
        user_input: "你好，龙呢",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: s,
    };
    let plan = compile(&input);
    let all = plan
        .messages
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(all.contains("这里有蛟。"));
    let last = plan.messages.last().unwrap();
    assert_eq!(last.role, "user");
    assert_eq!(last.content, "您好，龙呢");
    // 原始输入没被编译改掉；输出阶段也不会套 prompt_only 规则。
    assert_eq!(input.user_input, "你好，龙呢");
}
