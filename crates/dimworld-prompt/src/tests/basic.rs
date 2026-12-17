//! 提示词编译测试：basic

use super::*;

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
