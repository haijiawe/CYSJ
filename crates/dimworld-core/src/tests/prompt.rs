//! Core 测试：prompt

use super::engine::NullModel;
use super::*;

#[test]
fn persona_binding_wins_over_manual_fields_until_unbound() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    store
        .save_personas(&[Persona {
            id: "bard".into(),
            name: "阿尔玛".into(),
            description: "一个爱打听消息的吟游诗人。".into(),
        }])
        .unwrap();
    let engine = Engine::new(store, Arc::new(NullModel), EngineConfig::default());
    let mut chat = ChatFile::default();
    chat.set_settings(&ChatSettings {
        user_name: Some("备用旅人".into()),
        persona_description: Some("备用描述".into()),
        persona_id: Some("bard".into()),
        ..Default::default()
    });
    let bound = engine.effective_settings(&chat);
    assert_eq!(bound.user_name, "阿尔玛");
    assert_eq!(bound.persona_description, "一个爱打听消息的吟游诗人。");

    chat.set_settings(&ChatSettings {
        user_name: Some("备用旅人".into()),
        persona_description: Some("备用描述".into()),
        persona_id: None,
        ..Default::default()
    });
    let unbound = engine.effective_settings(&chat);
    assert_eq!(unbound.user_name, "备用旅人");
    assert_eq!(unbound.persona_description, "备用描述");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn regenerate_timing_hint_uses_original_chat_length() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let card = serde_json::json!({
        "data": { "name": "Seraphina", "description": "A knight.", "first_mes": "Well met." }
    });
    let png = write_card_png(&card.to_string(), 1).unwrap();
    store.import_png(&png, Some("seraphina")).unwrap();

    let book: WorldInfoBook = serde_json::from_value(serde_json::json!({
        "entries": {
            "99": {
                "uid": 99,
                "key": ["余烬"],
                "content": "余烬还在燃烧。",
                "sticky": 2
            }
        }
    }))
    .unwrap();
    store.save_world("default", &book).unwrap();

    let mut chat = ChatFile {
        messages: vec![
            ChatMessage::user("Traveler", "one"),
            ChatMessage::assistant("Seraphina", "two"),
            ChatMessage::user("Traveler", "无关"),
            ChatMessage::assistant("Seraphina", "余烬"),
        ],
        ..Default::default()
    };
    let mut timed = TimedWorldInfo::default();
    timed
        .sticky
        .insert(99, TimedWorldEffect { start: 2, end: 4 });
    chat.set_timed_world_info(&timed);

    // 模拟 regenerate：历史截断到目标前，但按原聊天的 4 条 + 待发送 1 条评估。
    let mut history = chat.clone();
    history.timing_len_hint = Some(chat.messages.len() + 1);
    history.messages.truncate(2);

    let engine = Engine::new(store, Arc::new(NullModel), EngineConfig::default());
    let build = engine
        .build_context_from_chat_extra("seraphina", &history, "无关", None, false, &[])
        .unwrap();
    assert!(
        !build.plan.activated_world_info.contains(&99),
        "sticky 应该按原聊天长度到期，而不是按截断后的历史续命"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn chat_request_carries_sampling_and_message_names() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let mut config = EngineConfig::default();
    config.preset.temperature = 1.0;
    config.preset.top_p = 0.9;
    config.preset.frequency_penalty = 0.4;
    config.preset.presence_penalty = 0.2;
    config.preset.stop = vec!["\nUser:".into()];
    config.preset.max_tokens = 300;
    let engine = Engine::new(store, Arc::new(NullModel), config);

    let plan = PromptPlan {
        messages: vec![dimworld_prompt::PromptMessage {
            role: "system".into(),
            content: "example".into(),
            name: Some("example_assistant".into()),
        }],
        stats: Default::default(),
        activated_world_info: Vec::new(),
        budget_tokens: 0,
        timed_world_info: Default::default(),
        variables: Default::default(),
    };
    let request = engine.chat_request(&plan);
    assert_eq!(request.temperature, 1.0);
    assert_eq!(request.top_p, 0.9);
    assert_eq!(request.frequency_penalty, 0.4);
    assert_eq!(request.presence_penalty, 0.2);
    assert_eq!(request.stop, vec!["\nUser:"]);
    assert_eq!(request.max_tokens, Some(300));
    assert_eq!(
        request.messages[0].name.as_deref(),
        Some("example_assistant")
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn leading_assistant_role_tags_are_stripped_without_touching_scene_tags() {
    assert_eq!(
        strip_leading_assistant_tag("[assistant|塞拉菲娜] （抬眼看了看）有。"),
        "（抬眼看了看）有。"
    );
    assert_eq!(
        strip_leading_assistant_tag("  [char|Lyra]\n\nHello there."),
        "Hello there."
    );
    assert_eq!(
        strip_leading_assistant_tag("【assistant|塞拉菲娜】 雨夜。"),
        "雨夜。"
    );
    assert_eq!(
        strip_leading_assistant_tag("[assistant|塞拉菲娜]"),
        "[assistant|塞拉菲娜]"
    );
    assert_eq!(
        strip_leading_assistant_tag("[场景] 雨夜旅店。"),
        "[场景] 雨夜旅店。"
    );
    assert_eq!(
        strip_leading_assistant_tag("[OOC] 保留这段。"),
        "[OOC] 保留这段。"
    );
    assert_eq!(
        strip_leading_assistant_tag("（抬眼看了看）有。"),
        "（抬眼看了看）有。"
    );
}

#[test]
fn regex_rules_respect_target_and_skip_invalid_patterns() {
    let rules = vec![
        RegexRule {
            id: "ooc".into(),
            name: "去旁白".into(),
            pattern: r"（OOC：.*?）".into(),
            replacement: String::new(),
            enabled: true,
            target: RegexTarget::Assistant,
            ..Default::default()
        },
        RegexRule {
            id: "space".into(),
            name: "双空格".into(),
            pattern: r"  +".into(),
            replacement: " ".into(),
            enabled: true,
            target: RegexTarget::Both,
            ..Default::default()
        },
        RegexRule {
            id: "broken".into(),
            name: "坏规则".into(),
            pattern: "(".into(),
            replacement: "x".into(),
            enabled: true,
            target: RegexTarget::Both,
            ..Default::default()
        },
    ];
    let assistant = apply_regex_rules(&rules, "你好（OOC：测试）  世界", RegexTarget::Assistant);
    assert_eq!(assistant, "你好 世界");
    let user = apply_regex_rules(&rules, "你好（OOC：保留）  世界", RegexTarget::UserInput);
    assert_eq!(user, "你好（OOC：保留） 世界");
    assert!(validate_regex("(").is_err());
    assert!(validate_regex(r"（OOC：.*?）").is_ok());
}

#[test]
fn history_regex_only_touches_messages_inside_depth_window() {
    let rules = vec![RegexRule {
        id: "think".into(),
        name: "剥 think".into(),
        pattern: r"(?s)<!--think-->.*?<!--/think-->".into(),
        replacement: String::new(),
        enabled: true,
        target: RegexTarget::Assistant,
        min_depth: 0,
        max_depth: 2,
        display_only: false,
        prompt_only: false,
        run_on_edit: false,
    }];
    let think = |tag: &str| format!("正文{tag}<!--think-->内心{tag}<!--/think-->");
    let messages = vec![
        ChatMessage::assistant("Lyra", think("A")),
        ChatMessage::user("Traveler", think("B")),
        ChatMessage::assistant("Lyra", think("C")),
        ChatMessage::assistant("Lyra", think("D")),
    ];
    let rewritten = rewrite_history_with_regex(&rules, &messages);
    // 深度 1、2 由近到远是 D、C；只改 assistant，且不写回原切片。
    assert_eq!(rewritten[3].mes, "正文D");
    assert_eq!(rewritten[2].mes, "正文C");
    assert_eq!(
        rewritten[1].mes,
        think("B"),
        "user 消息不受 assistant 规则影响"
    );
    assert_eq!(rewritten[0].mes, think("A"), "深度 3 超出窗口");
    assert_eq!(messages[3].mes, think("D"), "原消息不被改写");
}

#[test]
fn history_regex_skips_rules_without_depth_and_system_messages() {
    let plain = vec![
        RegexRule {
            id: "strip".into(),
            name: "去星号".into(),
            pattern: r"\*".into(),
            replacement: String::new(),
            enabled: true,
            target: RegexTarget::Both,
            min_depth: 0,
            max_depth: 0,
            display_only: false,
            prompt_only: false,
            run_on_edit: false,
        },
        RegexRule {
            id: "off".into(),
            name: "关掉的".into(),
            pattern: r"#".into(),
            replacement: String::new(),
            enabled: false,
            target: RegexTarget::Both,
            min_depth: 0,
            max_depth: 5,
            display_only: false,
            prompt_only: false,
            run_on_edit: false,
        },
    ];
    let messages = vec![
        ChatMessage::assistant("Lyra", "*笑*"),
        ChatMessage::system("旁白", "*灯亮*"),
    ];
    let rewritten = rewrite_history_with_regex(&plain, &messages);
    assert_eq!(rewritten[0].mes, "*笑*", "max_depth=0 不碰历史");
    assert_eq!(rewritten[1].mes, "*灯亮*", "系统消息不被改写");

    // 深度下限：min_depth=2 时不改最近一条。
    let deep = vec![RegexRule {
        id: "old".into(),
        name: "只改旧消息".into(),
        pattern: r"\*".into(),
        replacement: String::new(),
        enabled: true,
        target: RegexTarget::Both,
        min_depth: 2,
        max_depth: 4,
        display_only: false,
        prompt_only: false,
        run_on_edit: false,
    }];
    let messages = vec![
        ChatMessage::assistant("Lyra", "*旧*"),
        ChatMessage::assistant("Lyra", "*新*"),
    ];
    let rewritten = rewrite_history_with_regex(&deep, &messages);
    assert_eq!(rewritten[0].mes, "旧");
    assert_eq!(rewritten[1].mes, "*新*");
}

#[test]
fn display_only_rules_never_touch_prompt_or_saved_text() {
    let rules = vec![
        RegexRule {
            id: "display".into(),
            name: "只改显示".into(),
            pattern: r"\*".into(),
            replacement: String::new(),
            enabled: true,
            target: RegexTarget::Both,
            min_depth: 0,
            max_depth: 0,
            display_only: true,
            prompt_only: false,
            run_on_edit: false,
        },
        RegexRule {
            id: "deep-display".into(),
            name: "只改显示（历史）".into(),
            pattern: r"#".into(),
            replacement: String::new(),
            enabled: true,
            target: RegexTarget::Both,
            min_depth: 0,
            max_depth: 5,
            display_only: true,
            prompt_only: false,
            run_on_edit: false,
        },
    ];
    // 两个端点都不套：display_only 留着给前端渲染层。
    assert_eq!(
        apply_regex_rules(&rules, "*笑* #tag", RegexTarget::Assistant),
        "*笑* #tag"
    );
    assert_eq!(
        apply_regex_rules(&rules, "*笑* #tag", RegexTarget::UserInput),
        "*笑* #tag"
    );
    let messages = vec![
        ChatMessage::assistant("Lyra", "*笑*"),
        ChatMessage::assistant("Lyra", "#尾"),
    ];
    let rewritten = rewrite_history_with_regex(&rules, &messages);
    assert_eq!(rewritten[0].mes, "*笑*");
    assert_eq!(rewritten[1].mes, "#尾");
}

#[test]
fn character_regex_respects_placement_and_skips_bad_patterns() {
    let card = CharacterCard::from_card_json(&serde_json::json!({
        "data": {
            "name": "Lyra",
            "extensions": {
                "regex_scripts": [
                    {"scriptName": "改名", "findRegex": "/Lyra/g", "replaceString": "莱拉", "placement": [2], "disabled": false},
                    {"scriptName": "坏正则", "findRegex": "(", "replaceString": "x", "placement": [1, 2], "disabled": false}
                ]
            }
        }
    }));
    assert_eq!(
        apply_character_regex_scripts(&card, "Lyra 笑了", RegexTarget::Assistant),
        "莱拉 笑了"
    );
    assert_eq!(
        apply_character_regex_scripts(&card, "Lyra 问", RegexTarget::UserInput),
        "Lyra 问"
    );
    assert_eq!(
        apply_character_regex_scripts(&card, "Lyra 笑了", RegexTarget::Both),
        "莱拉 笑了"
    );
}

#[test]
fn character_regex_depth_and_edit_switches_follow_tavern() {
    let card = CharacterCard::from_card_json(&serde_json::json!({
        "data": {
            "name": "Lyra",
            "extensions": {
                "regex_scripts": [
                    {"scriptName": "深度窗口", "findRegex": "龙", "replaceString": "蛟", "placement": [2], "minDepth": 1, "maxDepth": 2, "runOnEdit": true},
                    {"scriptName": "编辑关", "findRegex": "月", "replaceString": "月改", "placement": [2], "runOnEdit": false},
                    {"scriptName": "编辑开", "findRegex": "星", "replaceString": "星改", "placement": [2], "runOnEdit": true},
                    {"scriptName": "只提示词", "findRegex": "云", "replaceString": "雾", "placement": [2], "runOnEdit": true, "promptOnly": true},
                    {"scriptName": "旁白", "findRegex": "夜", "replaceString": "暮", "placement": [3], "runOnEdit": true}
                ]
            }
        }
    }));
    assert_eq!(
        dimworld_domain::apply_character_regex_scripts_for_prompt_at_depth(
            &card,
            "龙",
            RegexTarget::Assistant,
            Some(0)
        ),
        "龙",
        "depth 0 小于 minDepth 1"
    );
    assert_eq!(
        dimworld_domain::apply_character_regex_scripts_for_prompt_at_depth(
            &card,
            "龙",
            RegexTarget::Assistant,
            Some(1)
        ),
        "蛟"
    );
    assert_eq!(
        dimworld_domain::apply_character_regex_scripts_for_prompt_at_depth(
            &card,
            "龙",
            RegexTarget::Assistant,
            Some(2)
        ),
        "蛟"
    );
    assert_eq!(
        dimworld_domain::apply_character_regex_scripts_for_prompt_at_depth(
            &card,
            "龙",
            RegexTarget::Assistant,
            Some(3)
        ),
        "龙",
        "depth 3 大于 maxDepth 2"
    );
    assert_eq!(
        apply_character_regex_scripts(&card, "龙", RegexTarget::Assistant),
        "蛟",
        "输出阶段不按深度过滤"
    );
    assert_eq!(
        dimworld_domain::apply_character_regex_scripts_on_edit(
            &card,
            "龙 月 星 云",
            RegexTarget::Assistant
        ),
        "蛟 月 星改 云",
        "编辑只跑 runOnEdit 且非 promptOnly 的脚本，深度字段不参与"
    );
    assert_eq!(
        dimworld_domain::apply_character_regex_scripts_on_edit(
            &card,
            "夜",
            RegexTarget::SlashCommand
        ),
        "暮",
        "placement 3 对应旁白/斜杠命令作用域"
    );
    assert_eq!(
        dimworld_domain::apply_character_regex_scripts_for_prompt(
            &card,
            "云",
            RegexTarget::Assistant
        ),
        "雾",
        "promptOnly 在提示词阶段仍生效"
    );
}

#[test]
fn history_card_scripts_apply_with_tavern_depth() {
    let card = CharacterCard::from_card_json(&serde_json::json!({
        "data": {
            "name": "Lyra",
            "extensions": {
                "regex_scripts": [
                    {"scriptName": "最近两条", "findRegex": "龙", "replaceString": "蛟", "placement": [2], "minDepth": 0, "maxDepth": 1}
                ]
            }
        }
    }));
    let messages = vec![
        ChatMessage::assistant("Lyra", "龙1"),
        ChatMessage::assistant("Lyra", "龙2"),
        ChatMessage::assistant("Lyra", "龙3"),
    ];
    let rewritten = rewrite_history_with_regex_for_character(&[], Some(&card), &messages);
    assert_eq!(rewritten[0].mes, "龙1", "depth 2 超出 maxDepth 1");
    assert_eq!(rewritten[1].mes, "蛟2");
    assert_eq!(rewritten[2].mes, "蛟3", "depth 0 = 最后一条历史消息");
    assert_eq!(messages[2].mes, "龙3", "只改副本");
}

#[test]
fn edit_regex_only_runs_run_on_edit_normal_rules() {
    let rule = |id: &str, pattern: &str, replacement: &str, target: RegexTarget| RegexRule {
        id: id.into(),
        name: id.into(),
        pattern: pattern.into(),
        replacement: replacement.into(),
        enabled: true,
        target,
        min_depth: 0,
        max_depth: 0,
        display_only: false,
        prompt_only: false,
        run_on_edit: true,
    };
    let rules = vec![
        rule("开", "龙", "蛟", RegexTarget::Assistant),
        RegexRule {
            run_on_edit: false,
            ..rule("关", "月", "月改", RegexTarget::Assistant)
        },
        RegexRule {
            prompt_only: true,
            ..rule("只提示词", "星", "星改", RegexTarget::Assistant)
        },
        RegexRule {
            display_only: true,
            ..rule("只显示", "风", "风改", RegexTarget::Assistant)
        },
        rule("旁白", "夜", "暮", RegexTarget::SlashCommand),
    ];
    assert_eq!(
        apply_edit_regex(&rules, None, "龙 月 星 风 夜", RegexTarget::Assistant),
        "蛟 月 星 风 夜"
    );
    assert_eq!(
        apply_edit_regex(&rules, None, "龙 夜", RegexTarget::SlashCommand),
        "龙 暮"
    );
    assert_eq!(
        apply_regex_rules(&rules, "龙 夜", RegexTarget::SlashCommand),
        "龙 暮",
        "输出阶段跳过 promptOnly / displayOnly，旁白规则只认 slash_command"
    );
}
