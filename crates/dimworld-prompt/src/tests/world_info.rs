//! 提示词编译测试：world_info

use super::*;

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
        preset: &GenerationConfig::default(),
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
        preset: &GenerationConfig::default(),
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
    let preset = GenerationConfig::default();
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
        preset: &GenerationConfig::default(),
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
    let preset = GenerationConfig::default();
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
        preset: &GenerationConfig::default(),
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
    let preset = GenerationConfig {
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
        preset: &GenerationConfig::default(),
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
        preset: &GenerationConfig::default(),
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
        preset: &GenerationConfig::default(),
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
        Some(1_000_000)
    );
    assert_eq!(context_window_hint("deepseek-v3"), Some(128_000));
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
        preset: &GenerationConfig::default(),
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
    let preset = GenerationConfig::default();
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
