//! 提示词编译测试：advanced

use super::*;

#[test]
fn persona_position_at_depth_enters_history_not_top() {
    let card = card();
    let preset = GenerationConfig {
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
    let preset = GenerationConfig {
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
    let preset = GenerationConfig {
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
    let preset = GenerationConfig {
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
    let preset = GenerationConfig {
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
    let preset = GenerationConfig::default();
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
    let preset = GenerationConfig {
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
    let preset = GenerationConfig::default();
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
    let preset = GenerationConfig::default();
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
