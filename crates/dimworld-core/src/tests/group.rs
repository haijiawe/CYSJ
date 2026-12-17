//! Core 测试：group

use super::engine::NullModel;
use super::*;

#[test]
fn group_prompt_keeps_speaker_names_and_floor_summary() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    for (id, name) in [("lyra", "Lyra"), ("rowan", "Rowan")] {
        store
            .save_character_json(&CharacterCard {
                id: id.into(),
                name: name.into(),
                description: format!("{name} 在旅店。"),
                ..Default::default()
            })
            .unwrap();
    }
    store
        .save_group(&Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            members: vec!["lyra".into(), "rowan".into()],
            ..Default::default()
        })
        .unwrap();
    let mut chat = ChatFile {
        messages: vec![
            ChatMessage::user("Traveler", "Hello"),
            ChatMessage::assistant("Lyra", "No."),
            ChatMessage::assistant("Rowan", "Yes."),
        ],
        ..Default::default()
    };
    chat.record_floor_event(
        FloorEvent {
            turn: 1,
            baton: "Lyra".into(),
            spoke: vec!["Lyra".into()],
            passed: vec!["Rowan".into()],
        },
        24,
    );
    store.save_group_chat("inn", "night", &chat).unwrap();
    let chat = store.load_group_chat("inn", "night").unwrap();

    let engine = Engine::new(store.clone(), Arc::new(NullModel), EngineConfig::default());
    let build = engine
        .build_group_context(GroupContextInput {
            group: &store.load_group("inn").unwrap(),
            speaker_id: "lyra",
            chat: &chat,
            user_input: "Hello",
            author_note: None,
            continue_mode: false,
            generation_type: "normal",
            extra_memory: &[],
            vectorized_world_info: &[],
            memory: None,
            present_ids: None,
        })
        .unwrap();
    let assistant_messages: Vec<_> = build
        .plan
        .messages
        .iter()
        .filter(|message| message.role == "assistant")
        .collect();
    assert_eq!(assistant_messages.len(), 1);
    assert_eq!(assistant_messages[0].content, "No.");
    assert_eq!(assistant_messages[0].name.as_deref(), Some("Lyra"));
    assert!(
        build
            .plan
            .messages
            .iter()
            .any(|message| { message.role == "user" && message.content == "[Rowan] Yes." })
    );
    let all = build
        .plan
        .messages
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(all.contains("第1轮：Lyra开口；Rowan没有开口。"), "{all}");
    let request = engine.chat_request_for(&build);
    let request_assistants: Vec<_> = request
        .messages
        .iter()
        .filter(|message| message.role == "assistant")
        .collect();
    assert_eq!(request_assistants.len(), 1);
    assert_eq!(request_assistants[0].name.as_deref(), Some("Lyra"));
    assert!(
        request
            .messages
            .iter()
            .any(|message| { message.role == "user" && message.content == "[Rowan] Yes." })
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn extracted_fact_drops_in_world_time() {
    let raw = r#"[{"kind":"promise","text":"Seraphina 答应三天后回来。","importance":80,"confidence":0.9,"time":"第 3 天傍晚"}]"#;
    let facts = parse_extracted_facts(raw).unwrap();
    assert_eq!(facts.len(), 1);
    assert!(
        facts[0].in_world_time.is_none(),
        "时间已从叙事面移除，记忆不再保存故事内时间"
    );

    // 没有时间字段时不能硬凑一个，也不能因为缺字段整条丢掉。
    let without = parse_extracted_facts(r#"[{"kind":"fact","text":"她叫 Seraphina。"}]"#).unwrap();
    assert_eq!(without.len(), 1);
    assert!(without[0].in_world_time.is_none());
}

#[test]
fn location_summary_visibility_ignores_other_places() {
    let mut message = ChatMessage::assistant("霍恩", "插销从外头能推开。");
    message.extra = serde_json::json!({ "dimworld_scene_location": "大钟楼齿轮室" });
    assert!(message_visible_in_location(&message, "齿轮室"));
    assert!(!message_visible_in_location(&message, "锅炉房"));

    message.extra["dimworld_scene_location_also"] = serde_json::json!(["锅炉房"]);
    assert!(message_visible_in_location(&message, "锅炉房"));

    let mut legacy = ChatMessage::assistant("福斯", "钟停了。");
    legacy.extra = serde_json::json!({});
    assert!(message_visible_in_location(&legacy, "锅炉房"));
}

#[test]
fn humanize_duration_formats_units() {
    assert_eq!(humanize_duration(30), "不到 1 分钟");
    assert_eq!(humanize_duration(600), "10 分钟");
    assert_eq!(humanize_duration(5_400), "1 小时");
    assert_eq!(humanize_duration(3 * 86_400), "3 天");
}

#[test]
fn send_date_parsing_handles_utc_local_and_offset() {
    let day = days_from_civil(2026, 12, 15) * 86_400;
    assert_eq!(
        parse_send_date_text("2026-12-15T10:00:00Z"),
        Some(SendStamp::Utc(day + 36_000))
    );
    assert_eq!(
        parse_send_date_text("2026-12-15 10:00:00"),
        Some(SendStamp::Local(day + 36_000))
    );
    // +08:00 的 18:00 就是 UTC 10:00。
    assert_eq!(
        parse_send_date_text("2026-12-15T18:00:00+08:00"),
        Some(SendStamp::Utc(day + 36_000))
    );
    assert_eq!(parse_send_date_text("不是日期"), None);
}

#[test]
fn idle_duration_reads_last_answered_user_turn() {
    let now_ms = now_epoch_seconds() * 1_000;
    let mut answered = ChatMessage::user("User", "在吗");
    answered.send_date = serde_json::json!(now_ms - 2 * 86_400_000);
    let chat = ChatFile {
        header: serde_json::json!({}),
        timing_len_hint: None,
        messages: vec![answered, ChatMessage::assistant("Lyra", "在。")],
    };
    assert_eq!(idle_duration_label(&chat), "2 天");

    // 最后一条用户消息还没被接，不算“上次说话”。
    let mut pending = ChatMessage::user("User", "又来了");
    pending.send_date = serde_json::json!(now_ms);
    let mut messages = chat.messages.clone();
    messages.push(pending);
    let chat = ChatFile {
        header: serde_json::json!({}),
        timing_len_hint: None,
        messages,
    };
    assert_eq!(idle_duration_label(&chat), "2 天");

    // 没有时间戳就返回空串，不编数字。
    let chat = ChatFile {
        header: serde_json::json!({}),
        timing_len_hint: None,
        messages: vec![
            ChatMessage::user("User", "早"),
            ChatMessage::assistant("Lyra", "早。"),
        ],
    };
    assert_eq!(idle_duration_label(&chat), "");
}

#[test]
fn regex_both_does_not_leak_into_world_info_or_reasoning() {
    let both = RegexRule {
        id: "both".into(),
        name: "两端点".into(),
        pattern: "龙".into(),
        replacement: "蛟".into(),
        enabled: true,
        target: RegexTarget::Both,
        ..Default::default()
    };
    // 旧的 both 只覆盖用户输入 + AI 输出；世界书和推理不能被顺带改写。
    assert_eq!(
        apply_regex_rules(std::slice::from_ref(&both), "龙", RegexTarget::UserInput),
        "蛟"
    );
    assert_eq!(
        apply_regex_rules(std::slice::from_ref(&both), "龙", RegexTarget::Assistant),
        "蛟"
    );
    assert_eq!(
        apply_regex_rules(std::slice::from_ref(&both), "龙", RegexTarget::WorldInfo),
        "龙"
    );
    assert_eq!(
        apply_regex_rules(std::slice::from_ref(&both), "龙", RegexTarget::Reasoning),
        "龙"
    );

    let world = RegexRule {
        id: "wi".into(),
        target: RegexTarget::WorldInfo,
        ..both.clone()
    };
    assert_eq!(
        apply_regex_rules(std::slice::from_ref(&world), "龙", RegexTarget::WorldInfo),
        "蛟"
    );
    assert_eq!(
        apply_regex_rules(std::slice::from_ref(&world), "龙", RegexTarget::Assistant),
        "龙"
    );

    let reasoning = RegexRule {
        id: "rs".into(),
        target: RegexTarget::Reasoning,
        ..both
    };
    assert_eq!(
        apply_regex_rules(
            std::slice::from_ref(&reasoning),
            "龙",
            RegexTarget::Reasoning
        ),
        "蛟"
    );
    assert_eq!(
        apply_regex_rules(
            std::slice::from_ref(&reasoning),
            "龙",
            RegexTarget::UserInput
        ),
        "龙"
    );
}

#[test]
fn prompt_only_rules_shape_prompt_copy_only() {
    let rules = vec![RegexRule {
        id: "prompt".into(),
        name: "只改提示词".into(),
        pattern: "龙".into(),
        replacement: "蛟".into(),
        enabled: true,
        target: RegexTarget::Assistant,
        min_depth: 0,
        max_depth: 5,
        display_only: false,
        prompt_only: true,
        run_on_edit: false,
    }];
    // 输出端点（落盘正文/推理/代写）跳过 prompt_only。
    assert_eq!(
        apply_regex_rules(&rules, "这里有龙。", RegexTarget::Assistant),
        "这里有龙。"
    );
    let messages = vec![ChatMessage::assistant("Lyra", "这里有龙。")];
    let rewritten = rewrite_history_with_regex(&rules, &messages);
    assert_eq!(rewritten[0].mes, "这里有蛟。", "历史副本按提示词阶段改写");
    assert_eq!(messages[0].mes, "这里有龙。", "原消息不变");
}

#[test]
fn character_prompt_only_script_skips_output_and_applies_to_prompt() {
    let card = CharacterCard::from_card_json(&serde_json::json!({
        "data": {
            "name": "Lyra",
            "extensions": {
                "regex_scripts": [
                    {"scriptName": "只改提示", "findRegex": "/Lyra/g", "replaceString": "莱拉", "placement": [2, 5], "promptOnly": true, "disabled": false}
                ]
            }
        }
    }));
    assert_eq!(
        apply_character_regex_scripts(&card, "Lyra 笑了", RegexTarget::Assistant),
        "Lyra 笑了",
        "输出阶段跳过 promptOnly"
    );
    assert_eq!(
        dimworld_domain::apply_character_regex_scripts_for_prompt(
            &card,
            "Lyra 笑了",
            RegexTarget::Assistant
        ),
        "莱拉 笑了"
    );
}
