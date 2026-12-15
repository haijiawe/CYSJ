use super::*;

#[test]
fn memory_record_effectiveness_respects_status_and_window() {
    let mut record = MemoryRecord {
        text: "北边的路被雪封了".into(),
        ..Default::default()
    };
    assert!(record.is_effective_at(1_000));
    record.valid_from_ms = Some(2_000);
    assert!(!record.is_effective_at(1_000));
    assert!(record.is_effective_at(2_000));
    record.valid_to_ms = Some(3_000);
    assert!(!record.is_effective_at(3_000));
    record.status = MemoryStatus::Archived;
    assert!(!record.is_effective_at(2_500));
    record.status = MemoryStatus::Active;
    assert!(record.is_effective_at(2_500));
}

#[test]
fn memory_audit_appends_actor_and_note() {
    let mut record = MemoryRecord::default();
    record.audit("create", Some("api".into()), Some("测试".into()));
    assert_eq!(record.audit.len(), 1);
    assert_eq!(record.audit[0].action, "create");
    assert_eq!(record.audit[0].actor.as_deref(), Some("api"));
    assert!(record.audit[0].at_ms > 0);
}

#[test]
fn memory_visibility_honors_actor_faction_and_owner_fallback() {
    let mut record = MemoryRecord {
        scope: MemoryScope::Group {
            group_id: "night".into(),
        },
        text: "北边的路被雪封了".into(),
        ..Default::default()
    };
    assert!(record.is_visible_to("lyra", None));
    record.visibility = MemoryVisibility::Private;
    assert!(!record.is_visible_to("lyra", None));
    record.visible_to = vec!["lyra".into()];
    assert!(record.is_visible_to("lyra", None));
    assert!(!record.is_visible_to("rowan", None));
    record.visibility = MemoryVisibility::Faction;
    record.visible_to = vec!["night-watch".into()];
    assert!(record.is_visible_to("rowan", Some("night-watch")));
    assert!(!record.is_visible_to("rowan", Some("thieves")));
    record.visibility = MemoryVisibility::CharacterOnly;
    record.visible_to.clear();
    record.scope = MemoryScope::GroupMember {
        group_id: "night".into(),
        character_id: "lyra".into(),
    };
    assert!(record.is_visible_to("lyra", None));
    assert!(!record.is_visible_to("rowan", None));
}

#[test]
fn chat_settings_roundtrip_keeps_custom_header_fields() {
    let mut chat = ChatFile::default();
    chat.header["custom"] = serde_json::json!("keep-me");
    let settings = ChatSettings {
        user_name: Some("旅人".into()),
        persona_description: Some("A traveler.".into()),
        memory_summary: Some("They met at the forest inn.".into()),
        author_note: Some("Stay in character.".into()),
        author_note_depth: Some(3),
        temperature: Some(1.1),
        top_p: Some(0.95),
        max_tokens: Some(320),
        frequency_penalty: Some(0.2),
        presence_penalty: Some(0.1),
        persona_id: Some("traveler".into()),
        hidden: true,
        disabled_world_info: vec![2, 7],
        prompt_order: Some(vec![
            PromptSection::Persona,
            PromptSection::ChatHistory,
            PromptSection::System,
        ]),
        instruct: Some(InstructSettings {
            enabled: true,
            user_prefix: "### Instruction:\n".into(),
            user_suffix: "\n\n".into(),
            ..Default::default()
        }),
        vector_memory_enabled: Some(true),
        ..Default::default()
    };
    chat.set_settings(&settings);
    assert_eq!(chat.settings(), settings);
    assert_eq!(chat.header["custom"], "keep-me");
    let temperature = chat.header["chat_metadata"]["dimworld_rust_settings"]["temperature"]
        .as_f64()
        .unwrap();
    assert!((temperature - 1.1).abs() < 0.0001);
}

#[test]
fn parses_embedded_character_book() {
    let value = serde_json::json!({
        "data": {
            "name": "Seraphina",
            "character_book": {
                "name": "Eldoria",
                "entries": [{
                    "id": 0,
                    "keys": ["dragon", "forest"],
                    "secondary_keys": [],
                    "content": "Dragons live in the forest.",
                    "comment": "lore",
                    "insertion_order": 100,
                    "enabled": true,
                    "position": "before_char",
                    "constant": false,
                    "selective": true
                }]
            }
        }
    });
    let card = CharacterCard::from_card_json(&value);
    let entries = card.character_book_entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].key, vec!["dragon", "forest"]);
    assert_eq!(entries[0].order, 100);
    assert!(!entries[0].disable);
    assert_eq!(entries[0].position_number(), 0);
    assert!(card.character_book.is_some());
}

#[test]
fn parses_character_depth_prompt() {
    let value = serde_json::json!({
        "data": {
            "name": "Seraphina",
            "extensions": {
                "depth_prompt": {
                    "prompt": "Stay in character.",
                    "depth": 3,
                    "role": "assistant"
                }
            }
        }
    });
    let card = CharacterCard::from_card_json(&value);
    let depth = card.depth_prompt.as_ref().unwrap();
    assert_eq!(depth.prompt, "Stay in character.");
    assert_eq!(depth.normalized_depth(), 3);
    assert_eq!(depth.normalized_role(), "assistant");
}

#[test]
fn group_strategy_round_robin_and_mention() {
    let mut group = Group::new("inn", "北境旅店");
    group.members = vec!["Lyra".into(), "Rowan".into()];
    group.speaker_strategy = GroupSpeakerStrategy::RoundRobin;
    let empty = ChatFile::default();
    assert_eq!(group.pick_speaker(&empty, "").as_deref(), Some("Lyra"));

    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage {
        is_user: true,
        mes: "hello".into(),
        ..Default::default()
    });
    chat.messages.push(ChatMessage {
        mes: "first reply".into(),
        ..Default::default()
    });
    assert_eq!(group.pick_speaker(&chat, "").as_deref(), Some("Rowan"));

    group.speaker_strategy = GroupSpeakerStrategy::Mention;
    assert_eq!(
        group.pick_speaker(&empty, "@Rowan 你怎么看？").as_deref(),
        Some("Rowan")
    );
    // 没有点名时退回轮转，不把群聊卡死。
    assert_eq!(group.pick_speaker(&empty, "继续").as_deref(), Some("Lyra"));
}

#[test]
fn group_round_robin_skips_last_speaker_only_when_self_responses_disabled() {
    let mut group = Group::new("inn", "北境旅店");
    group.members = vec!["Lyra".into(), "Rowan".into()];
    group.speaker_strategy = GroupSpeakerStrategy::RoundRobin;
    // 默认关闭连续发言；这里先显式打开，验证轮转会允许最后说话者再接。
    group.allow_self_responses = true;
    let profiles = vec![
        member("Lyra", "莱拉", "旅店老板娘"),
        member("Rowan", "罗文", "雪原猎手"),
    ];
    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage {
        name: "Rowan".into(),
        mes: "北门封了。".into(),
        ..Default::default()
    });
    chat.messages.push(ChatMessage {
        name: "Lyra".into(),
        mes: "那就先住下。".into(),
        ..Default::default()
    });
    // spoken=2，轮转本会再选 Lyra；关闭连续发言后跳到 Rowan。
    assert_eq!(
        group.pick_speaker_profiled(&chat, "", &profiles).as_deref(),
        Some("Lyra")
    );
    group.allow_self_responses = false;
    assert_eq!(
        group.pick_speaker_profiled(&chat, "", &profiles).as_deref(),
        Some("Rowan")
    );
    // 只剩一个可用成员时不能卡死。
    group.disabled_members = vec!["Rowan".into()];
    assert_eq!(
        group.pick_speaker_profiled(&chat, "", &profiles).as_deref(),
        Some("Lyra")
    );
}

#[test]
fn group_manual_does_not_guess_speaker_and_old_json_defaults_to_manual() {
    let group: Group = serde_json::from_value(serde_json::json!({
        "id": "inn",
        "name": "北境旅店",
        "members": ["Lyra"]
    }))
    .unwrap();
    assert_eq!(group.speaker_strategy, GroupSpeakerStrategy::Manual);
    assert!(group.member_config.is_empty());
    assert!(group.pick_speaker(&ChatFile::default(), "").is_none());
}

fn member(id: &str, name: &str, description: &str) -> GroupMemberProfile {
    GroupMemberProfile {
        id: id.into(),
        name: name.into(),
        description: description.into(),
        ..Default::default()
    }
}

#[test]
fn group_smart_prefers_semantic_match_and_display_name_mention() {
    let mut group = Group::new("inn", "北境旅店");
    group.members = vec!["Lyra".into(), "Rowan".into()];
    group.speaker_strategy = GroupSpeakerStrategy::Smart;
    let profiles = vec![
        member("Lyra", "莱拉", "城里的吟游诗人，擅长音乐与传闻"),
        member("Rowan", "罗文", "雪原猎手，擅长弓与追踪"),
    ];
    assert_eq!(
        group
            .pick_speaker_profiled(&ChatFile::default(), "雪原上有什么动静？", &profiles)
            .as_deref(),
        Some("Rowan")
    );
    assert_eq!(
        group
            .pick_speaker_profiled(&ChatFile::default(), "@罗文 你来带路", &profiles)
            .as_deref(),
        Some("Rowan")
    );
}

#[test]
fn group_default_disallows_self_responses() {
    let group = Group::new("inn", "北境旅店");
    assert!(!group.allow_self_responses);
    let parsed: Group = serde_json::from_value(serde_json::json!({
        "id": "inn",
        "name": "北境旅店",
        "members": ["Lyra", "Rowan"]
    }))
    .unwrap();
    assert!(!parsed.allow_self_responses);
}

#[test]
fn group_smart_lets_addressed_member_answer_next() {
    let mut group = Group::new("inn", "北境旅店");
    group.members = vec!["Lyra".into(), "Rowan".into(), "Mira".into()];
    group.speaker_strategy = GroupSpeakerStrategy::Smart;
    let profiles = vec![
        member("Lyra", "莱拉", "城里的吟游诗人"),
        member("Rowan", "罗文", "雪原猎手"),
        member("Mira", "米拉", "丹房执事，管册子"),
    ];
    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage {
        name: "莱拉".into(),
        mes: "罗文，你先去看看那两行脚印。".into(),
        ..Default::default()
    });
    assert_eq!(
        group.pick_speaker_profiled(&chat, "", &profiles).as_deref(),
        Some("Rowan")
    );

    // 被点到的人接完话，再点下一位，而不是自己接自己。
    chat.messages.push(ChatMessage {
        name: "罗文".into(),
        mes: "脚印是新的。米拉，把册子翻到昨夜那页。".into(),
        ..Default::default()
    });
    assert_eq!(
        group.pick_speaker_profiled(&chat, "", &profiles).as_deref(),
        Some("Mira")
    );
}

#[test]
fn group_smart_ignores_self_name_in_own_line() {
    let mut group = Group::new("inn", "北境旅店");
    group.members = vec!["Lyra".into(), "Rowan".into()];
    group.speaker_strategy = GroupSpeakerStrategy::Smart;
    group.allow_self_responses = false;
    let profiles = vec![
        member("Lyra", "莱拉", "城里的吟游诗人"),
        member("Rowan", "罗文", "雪原猎手"),
    ];
    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage {
        name: "罗文".into(),
        mes: "罗文在此，谁也别动。".into(),
        ..Default::default()
    });
    assert_ne!(
        group.pick_speaker_profiled(&chat, "", &profiles).as_deref(),
        Some("Rowan")
    );
}

#[test]
fn group_smart_respects_cooldown_but_never_blocks_everyone() {
    let mut group = Group::new("inn", "北境旅店");
    group.members = vec!["Lyra".into(), "Rowan".into()];
    group.speaker_strategy = GroupSpeakerStrategy::Smart;
    group.member_config.insert(
        "Lyra".into(),
        GroupMemberConfig {
            weight: 10,
            cooldown: 2,
            ..Default::default()
        },
    );
    let profiles = vec![
        member("Lyra", "莱拉", "城里的吟游诗人，擅长音乐与传闻"),
        member("Rowan", "罗文", "雪原猎手，擅长弓与追踪"),
    ];
    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage {
        is_user: true,
        mes: "莱拉，唱首歌".into(),
        ..Default::default()
    });
    chat.messages.push(ChatMessage {
        name: "Lyra".into(),
        mes: "……".into(),
        ..Default::default()
    });
    // 莱拉刚说话，且语义虽然命中也要先冷却；只剩罗文可选。
    assert_eq!(
        group
            .pick_speaker_profiled(&chat, "莱拉，唱首歌", &profiles)
            .as_deref(),
        Some("Rowan")
    );
    group.member_config.insert(
        "Rowan".into(),
        GroupMemberConfig {
            weight: 1,
            cooldown: 2,
            ..Default::default()
        },
    );
    chat.messages.push(ChatMessage {
        name: "Rowan".into(),
        mes: "……".into(),
        ..Default::default()
    });
    // 两人都在冷却时仍必须有人开口，不能返回空。
    assert!(
        group
            .pick_speaker_profiled(&chat, "谁来说说", &profiles)
            .is_some()
    );
}

#[test]
fn group_member_config_round_trips_and_weights_are_clamped() {
    let mut group = Group::new("inn", "北境旅店");
    group.members = vec!["Lyra".into()];
    group.speaker_strategy = GroupSpeakerStrategy::Smart;
    group.member_config.insert(
        "Lyra".into(),
        GroupMemberConfig {
            weight: 0,
            cooldown: 3,
            ..Default::default()
        },
    );
    let json = serde_json::to_value(&group).unwrap();
    assert_eq!(json["speaker_strategy"], "smart");
    assert_eq!(json["member_config"]["Lyra"]["cooldown"], 3);
    assert_eq!(group.member_config["Lyra"].normalized_weight(), 1);
}

#[test]
fn group_natural_strategy_honours_talkativeness_and_rerolls() {
    let mut group = Group::new("inn", "北境旅店");
    group.members = vec!["Lyra".into(), "Rowan".into(), "Mute".into()];
    group.speaker_strategy = GroupSpeakerStrategy::Natural;
    group.member_config.insert(
        "Lyra".into(),
        GroupMemberConfig {
            talkativeness: 100,
            ..Default::default()
        },
    );
    group.member_config.insert(
        "Rowan".into(),
        GroupMemberConfig {
            talkativeness: 50,
            ..Default::default()
        },
    );
    group.member_config.insert(
        "Mute".into(),
        GroupMemberConfig {
            talkativeness: 0,
            ..Default::default()
        },
    );
    let chat = ChatFile::default();
    let mut seen = std::collections::BTreeSet::new();
    for roll in 1..=64u64 {
        let picked = group
            .pick_speaker_rolled(&chat, "", &[], roll)
            .expect("natural 策略必须给出一个发言者");
        assert_ne!(picked, "Mute", "talkativeness = 0 的人不该被自动选中");
        seen.insert(picked);
    }
    assert!(seen.contains("Lyra"), "100% 的成员必须出现过");
    assert!(seen.len() >= 2, "不同重掷应换人，至少出现两个不同发言者");
    assert_eq!(
        group.pick_speaker_rolled(&chat, "", &[], 7),
        group.pick_speaker_rolled(&chat, "", &[], 7),
        "同一个 roll 必须可复现"
    );
}

#[test]
fn group_natural_strategy_still_speaks_when_nobody_volunteers() {
    let mut group = Group::new("inn", "北境旅店");
    group.members = vec!["Lyra".into(), "Rowan".into()];
    group.speaker_strategy = GroupSpeakerStrategy::Natural;
    for member in ["Lyra", "Rowan"] {
        group.member_config.insert(
            member.into(),
            GroupMemberConfig {
                talkativeness: 0,
                ..Default::default()
            },
        );
    }
    let chat = ChatFile::default();
    let picked = group.pick_speaker_rolled(&chat, "", &[], 3);
    assert!(
        picked.as_deref() == Some("Lyra") || picked.as_deref() == Some("Rowan"),
        "全员 talkativeness = 0 时仍要有人开口，避免群聊卡死"
    );
}

#[test]
fn group_member_talkativeness_defaults_and_round_trips() {
    let config = GroupMemberConfig::default();
    assert_eq!(config.activation_percent(), 50);
    let clamped = GroupMemberConfig {
        talkativeness: 250,
        ..Default::default()
    };
    assert_eq!(clamped.activation_percent(), 100);
    let mut group = Group::new("inn", "北境旅店");
    group.speaker_strategy = GroupSpeakerStrategy::Natural;
    group.members = vec!["Lyra".into()];
    group.member_config.insert(
        "Lyra".into(),
        GroupMemberConfig {
            talkativeness: 80,
            ..Default::default()
        },
    );
    let json = serde_json::to_value(&group).unwrap();
    assert_eq!(json["speaker_strategy"], "natural");
    assert_eq!(json["member_config"]["Lyra"]["talkativeness"], 80);
    let back: Group = serde_json::from_value(json).unwrap();
    assert_eq!(back, group);
}

#[test]
fn timed_world_info_round_trips_through_chat_header() {
    let mut chat = ChatFile::default();
    let mut info = TimedWorldInfo::default();
    info.sticky.insert(7, TimedWorldEffect { start: 2, end: 5 });
    info.cooldown
        .insert(8, TimedWorldEffect { start: 2, end: 9 });
    chat.set_timed_world_info(&info);
    assert_eq!(chat.timed_world_info(), info);
    assert!(chat.header["chat_metadata"]["timedWorldInfo"].is_object());
}

#[test]
fn floor_log_keeps_recent_turns_and_older_passes() {
    let mut chat = ChatFile::default();
    for turn in 1..=10 {
        chat.record_floor_event(
            FloorEvent {
                turn,
                baton: "艾琳".into(),
                spoke: vec!["艾琳".into(), "巴伦".into()],
                passed: if turn == 2 {
                    vec!["米拉".into()]
                } else {
                    Vec::new()
                },
            },
            24,
        );
    }
    let summary = chat.floor_summary(3, 2).expect("floor summary");
    assert!(summary.contains("第8轮：艾琳、巴伦开口。"));
    assert!(summary.contains("第10轮：艾琳、巴伦开口。"));
    assert!(summary.contains("[更早的让话记录]"));
    assert!(summary.contains("第2轮：艾琳、巴伦开口；米拉没有开口。"));

    // 同一 turn 重试时覆盖，不重复追加。
    chat.record_floor_event(
        FloorEvent {
            turn: 10,
            baton: "米拉".into(),
            spoke: vec!["艾琳".into()],
            passed: vec!["巴伦".into(), "米拉".into()],
        },
        24,
    );
    assert_eq!(chat.floor_log().len(), 10);
    let summary = chat.floor_summary(1, 0).expect("floor summary");
    assert!(summary.contains("第10轮：艾琳开口；巴伦、米拉没有开口。"));
}

#[test]
fn floor_log_caps_entries_without_touching_other_header_fields() {
    let mut chat = ChatFile::default();
    chat.header["custom"] = serde_json::json!("keep-me");
    for turn in 1..=30 {
        chat.record_floor_event(
            FloorEvent {
                turn,
                baton: "艾琳".into(),
                spoke: vec!["艾琳".into()],
                passed: Vec::new(),
            },
            5,
        );
    }
    assert_eq!(chat.floor_log().len(), 5);
    assert_eq!(chat.floor_log()[0].turn, 26);
    assert_eq!(chat.header["custom"], "keep-me");
}

#[test]
fn world_info_delay_until_recursion_accepts_bool_and_number() {
    let book: WorldInfoBook = serde_json::from_value(serde_json::json!({
        "entries": {
            "0": {"delayUntilRecursion": true},
            "1": {"delayUntilRecursion": 3},
            "2": {},
            "3": {"delayUntilRecursion": false}
        }
    }))
    .unwrap();
    assert_eq!(book.entries["0"].delay_until_recursion_level(), 1);
    assert_eq!(book.entries["1"].delay_until_recursion_level(), 3);
    assert_eq!(book.entries["2"].delay_until_recursion_level(), 0);
    assert_eq!(book.entries["3"].delay_until_recursion_level(), 0);
}

#[test]
fn group_only_greetings_and_card_regex_roundtrip() {
    let card = CharacterCard::from_card_json(&serde_json::json!({
        "spec": "chara_card_v2",
        "data": {
            "name": "Lyra",
            "first_mes": "单聊开场",
            "group_only_greetings": ["群开场一", "群开场二"],
            "extensions": {
                "regex_scripts": [{
                    "scriptName": "替换名字",
                    "findRegex": "/Lyra/g",
                    "replaceString": "莱拉",
                    "placement": [2],
                    "disabled": false,
                    "trimStrings": [],
                    "minDepth": 1,
                    "maxDepth": 3,
                    "runOnEdit": true
                }]
            }
        }
    }));
    assert_eq!(card.group_only_greetings.len(), 2);
    assert_eq!(card.regex_scripts.len(), 1);
    assert_eq!(card.regex_scripts[0].find, "/Lyra/g");
    assert_eq!(card.regex_scripts[0].placement, vec![2]);

    let exported = card.to_card_json();
    assert_eq!(exported["data"]["group_only_greetings"][1], "群开场二");
    assert_eq!(
        exported["data"]["extensions"]["regex_scripts"][0]["scriptName"],
        "替换名字"
    );
    assert_eq!(
        exported["data"]["extensions"]["regex_scripts"][0]["runOnEdit"],
        true
    );
    assert_eq!(
        exported["data"]["extensions"]["regex_scripts"][0]["minDepth"],
        1
    );
    assert_eq!(
        exported["data"]["extensions"]["regex_scripts"][0]["maxDepth"],
        3
    );
}

#[test]
fn group_json_reads_native_fields() {
    let group = Group::from_json_value(&serde_json::json!({
        "id": "inn",
        "name": "北境旅店",
        "members": ["Lyra", "Rowan"],
        "avatar": "/img/inn.png",
        "speaker_strategy": "smart",
        "generation_mode": "append_disabled",
        "auto_mode_delay_ms": 5000,
        "generation_mode_join_prefix": "{{char}}：",
        "generation_mode_join_suffix": "（{{char}}）",
        "fav": true,
        "hide_muted_sprites": true,
        "chat_id": "night-1",
        "chats": ["night-1", "night-2"]
    }))
    .unwrap();
    assert_eq!(group.speaker_strategy, GroupSpeakerStrategy::Smart);
    assert_eq!(group.generation_mode, GroupGenerationMode::AppendDisabled);
    assert_eq!(group.auto_mode_delay_ms, 5000);
    assert_eq!(group.avatar.as_deref(), Some("/img/inn.png"));
    assert!(group.fav);
    assert!(group.hide_muted_sprites);
    assert_eq!(group.chat_id.as_deref(), Some("night-1"));
    assert_eq!(group.chats, vec!["night-1", "night-2"]);
}

#[test]
fn group_json_rejects_legacy_numeric_generation_mode() {
    let error = Group::from_json_value(&serde_json::json!({
        "id": "inn",
        "name": "北境旅店",
        "generation_mode": 2
    }));
    assert!(error.is_err());
}

#[test]
fn chat_metadata_maps_native_author_note_and_clears_removed_values() {
    let mut chat = ChatFile {
        header: serde_json::json!({
            "chat_metadata": {
                "note_prompt": "保持克制。",
                "note_interval": 3,
                "note_depth": 2,
                "note_position": 1,
                "note_role": 2,
                "scenario": "暴风雪封山。",
                "system_prompt": "Stay in character.",
                "world_info": ["frost"],
                "persona": "traveler",
                "preset": "导入 预设",
                "variables": { "weather": "snow", "trust": 3 }
            }
        }),
        ..Default::default()
    };
    let settings = chat.settings();
    assert_eq!(settings.author_note.as_deref(), Some("保持克制。"));
    assert_eq!(settings.author_note_interval, Some(3));
    assert_eq!(settings.author_note_depth, Some(2));
    assert_eq!(settings.author_note_position, Some(1));
    assert_eq!(settings.author_note_role, Some(2));
    assert_eq!(settings.scenario_override.as_deref(), Some("暴风雪封山。"));
    assert_eq!(
        settings.system_prompt_override.as_deref(),
        Some("Stay in character.")
    );
    assert_eq!(settings.world_id.as_deref(), Some("frost"));
    assert_eq!(settings.variables.as_ref().unwrap()["weather"], "snow");

    chat.set_settings(&ChatSettings {
        author_note_interval: Some(0),
        author_note_position: Some(2),
        author_note_role: Some(1),
        scenario_override: None,
        system_prompt_override: Some("New system".into()),
        world_id: None,
        ..settings
    });
    let metadata = chat.header["chat_metadata"].as_object().unwrap();
    assert_eq!(metadata["note_interval"], 0);
    assert_eq!(metadata["note_position"], 2);
    assert_eq!(metadata["note_role"], 1);
    assert!(metadata.get("scenario").is_none());
    assert!(metadata.get("world_info").is_none());
    assert_eq!(metadata["system_prompt"], "New system");
}

#[test]
fn legacy_default_prompt_order_upgrades_to_named_blocks() {
    let mut chat = ChatFile::default();
    let stored = serde_json::to_value(ChatSettings {
        prompt_order: Some(LEGACY_DEFAULT_PROMPT_ORDER.to_vec()),
        ..Default::default()
    })
    .unwrap();
    chat.header = serde_json::json!({
        "chat_metadata": { "dimworld_rust_settings": stored }
    });
    assert_eq!(
        chat.settings().prompt_order.unwrap(),
        DEFAULT_PROMPT_ORDER.to_vec()
    );

    chat.header = serde_json::json!({
        "chat_metadata": {
            "dimworld_rust_settings": {
                "prompt_order": ["persona", "chat_history", "system"]
            }
        }
    });
    assert_eq!(
        chat.settings().prompt_order.unwrap(),
        vec![
            PromptSection::Persona,
            PromptSection::ChatHistory,
            PromptSection::System
        ]
    );
}

#[test]
fn world_entry_position_role_and_character_filter() {
    let entry: WorldInfoEntry = serde_json::from_value(serde_json::json!({
        "uid": 7,
        "key": ["snow"],
        "content": "雪线以北没有回程。",
        "position": 4,
        "role": 2,
        "depth": 3,
        "outletName": "lore",
        "characterFilter": {
            "isExclude": false,
            "names": ["Lyra", "Rowan"],
            "tags": ["north"]
        },
        "extensions": { "position": 4 }
    }))
    .unwrap();
    assert_eq!(entry.position_number(), 4);
    assert_eq!(entry.role_name(), "assistant");
    assert!(entry.applies_to_character("Lyra", "莱拉", &[]));
    assert!(!entry.applies_to_character("Mira", "米拉", &[]));
    assert!(entry.applies_to_character("Mira", "米拉", &["north".into()]));
}

#[test]
fn hidden_message_stays_out_of_active_text_semantics() {
    let mut message = ChatMessage::assistant("Lyra", "原始回复");
    assert!(!message.is_hidden());
    message.set_hidden(true);
    assert!(message.is_hidden());
    assert_eq!(message.active_text(), "原始回复");
    message.set_hidden(false);
    assert!(!message.is_hidden());

    assert_eq!(message.reasoning(), None);
    message.set_reasoning("先算 3×4×2。");
    assert_eq!(message.reasoning(), Some("先算 3×4×2。"));
    message.set_reasoning("  ");
    assert_eq!(message.reasoning(), None);
}

#[test]
fn character_voice_round_trips_through_extensions() {
    let value = serde_json::json!({
        "spec": "chara_card_v2",
        "data": {
            "name": "Lyra",
            "extensions": { "dimworld_voice": "nova" }
        }
    });
    let card = CharacterCard::from_card_json(&value);
    assert_eq!(card.voice.as_deref(), Some("nova"));
    let exported = card.to_card_json();
    assert_eq!(
        exported["data"]["extensions"]["dimworld_voice"],
        serde_json::json!("nova")
    );
}

#[test]
fn emotion_inference_is_stable_and_writes_message_extra() {
    assert_eq!(infer_emotion("哈哈哈，笑死我了"), "laugh");
    assert_eq!(infer_emotion("我有点困，先睡了"), "sleepy");
    assert_eq!(infer_emotion("嗯。"), "neutral");

    let mut message = ChatMessage::assistant("Lyra", "她脸红了，别过脸去。");
    assert_eq!(message.emotion(), None);
    message.set_emotion_from_text();
    assert_eq!(message.emotion(), Some("shy"));
}

#[test]
fn scene_location_summaries_normalize_place_aliases() {
    let mut scene = SceneState {
        location: "大钟楼齿轮室".into(),
        ..Default::default()
    };
    scene.set_location_summary("齿轮室", "霍恩发现后楼梯插销从外头能推开。", 7);
    assert_eq!(
        scene.location_summary("大钟楼齿轮室"),
        Some("霍恩发现后楼梯插销从外头能推开。")
    );
    assert_eq!(scene.location_summary_count("大钟楼齿轮室"), 7);
    assert_eq!(scene.location_summary("锅炉房"), None);
    scene.actor_locations.insert("aida".into(), "锅炉房".into());
    assert!(!scene.is_empty());
}

#[test]
fn story_clock_advances_across_midnight_and_stays_readable() {
    let mut scene = SceneState {
        day: Some(3.0),
        time_of_day: "傍晚".into(),
        ..Default::default()
    };
    // 旧数据没有 clock_minutes，按文字推算：第 3 天 18:00。
    assert_eq!(scene.story_clock(), 2 * 1440 + 18 * 60);
    assert_eq!(scene.story_time_label(), "第 3 天 黄昏 18:00");

    let shift = scene.advance_story_clock(8 * 60);
    assert_eq!(shift.crossed_days, 1);
    assert_eq!(scene.day, Some(4.0));
    assert_eq!(scene.time_of_day, "深夜");
    assert_eq!(scene.story_clock(), 3 * 1440 + 2 * 60);
    assert!(shift.to_label.starts_with("第 4 天"));

    // 同一天内推进不涨天数，正午边界按叙事习惯归到“正午”。
    let mut noon = SceneState::default();
    noon.set_story_clock(1440 + 11 * 60 + 30);
    assert_eq!(noon.time_of_day, "正午");
    let shift = noon.advance_story_clock(90);
    assert_eq!(shift.crossed_days, 0);
    assert_eq!(noon.day, Some(2.0));
    assert_eq!(noon.time_of_day, "午后");

    // 场景块只保留地点、在场和事件，不再把时间或天气带进提示词。
    noon.location = "钟楼".into();
    noon.weather = "细雨".into();
    let rendered = noon.render();
    assert!(!rendered.contains("13:00"), "{rendered}");
    assert!(!rendered.contains("天气："), "{rendered}");
    assert!(rendered.contains("地点：钟楼"), "{rendered}");
}

#[test]
fn clock_can_be_hidden_without_losing_the_story_state() {
    let mut scene = SceneState::default();
    scene.set_story_clock(1440 + 13 * 60);
    scene.location = "钟楼".into();
    scene.weather = "细雨".into();

    let hidden = scene.render_with_time(false);
    assert!(!hidden.contains("第 2 天"), "{hidden}");
    assert!(!hidden.contains("13:00"), "{hidden}");
    assert!(!hidden.contains("天气："), "{hidden}");
    assert!(hidden.contains("地点：钟楼"), "{hidden}");
    // 只是不渲染，时钟本身不能被抹掉，旧数据仍可读。
    assert_eq!(scene.story_clock(), 1440 + 13 * 60);
    assert!(!scene.render().contains("13:00"));
}

#[test]
fn weather_follows_the_place_and_remembers_each_sky() {
    let mut scene = SceneState {
        location: "码头".into(),
        ..Default::default()
    };
    scene.set_weather_at("码头", "细雨");
    assert_eq!(scene.weather, "细雨");
    assert_eq!(scene.weather_at("码头"), Some("细雨"));

    // 换到没记录过的酒馆：同一片天继续罩着，并记到酒馆。
    scene.location = "酒馆".into();
    scene.adopt_location_weather();
    assert_eq!(scene.weather, "细雨");
    assert_eq!(scene.weather_at("酒馆"), Some("细雨"));

    // 天道让山里下雪：当前在酒馆，不该被山里的雪影响。
    scene.set_weather_at("山口", "大雪");
    assert_eq!(scene.weather, "细雨");

    // 回码头恢复码头那场雨；去山口换成雪；再回酒馆还是雨。
    scene.location = "码头".into();
    scene.adopt_location_weather();
    assert_eq!(scene.weather, "细雨");
    scene.location = "山口".into();
    scene.adopt_location_weather();
    assert_eq!(scene.weather, "大雪");
    scene.location = "酒馆".into();
    scene.adopt_location_weather();
    assert_eq!(scene.weather, "细雨");

    // 地点别名归一，不会为“山口·垭口”再存一份。
    assert_eq!(scene.weather_at("山口·垭口"), Some("大雪"));
    scene.location = "山口·垭口".into();
    scene.adopt_location_weather();
    assert_eq!(scene.weather, "大雪");
    assert_eq!(scene.location_weather.len(), 3);

    // 清掉当前地点的天气后，不会在下次换场时又冒出来。
    scene.clear_weather_at("山口·垭口");
    assert_eq!(scene.weather, "");
    assert_eq!(scene.weather_at("山口"), None);
}

#[test]
fn scene_clock_labels_cover_periods() {
    assert_eq!(clock_label(0), "第 1 天 深夜 0:00");
    assert_eq!(clock_label(6 * 60), "第 1 天 清晨 6:00");
    assert_eq!(clock_label(1440 + 20 * 60 + 5), "第 2 天 夜晚 20:05");
}

#[test]
fn chat_message_ids_are_stable_and_backward_compatible() {
    // 新消息自带 id，连发两条不重复。
    let first = ChatMessage::user("Traveler", "推门进去。");
    let second = ChatMessage::assistant("Lyra", "门后是雪。");
    assert!(!first.id.is_empty());
    assert_ne!(first.id, second.id);
    assert_eq!(first.resolve_id(0), first.id);

    // 老 JSONL 没有 id 列：解析出来是空串，取的时候按下标兜底。
    let legacy: ChatMessage =
        serde_json::from_str(r#"{"name":"Lyra","mes":"旧消息","is_user":false}"#).unwrap();
    assert!(legacy.id.is_empty());
    assert_eq!(legacy.resolve_id(3), "idx-3");
    assert!(legacy.matches_id("idx-3", 3));
    assert!(!legacy.matches_id("idx-4", 3));
    assert!(!legacy.matches_id(&first.id, 3));

    // 有 id 的消息按 id 认，不受位置影响。
    assert!(first.matches_id(&first.id, 7));
    assert!(!first.matches_id("idx-0", 0));

    // 缺 id 时补一个新的；已有 id 不会被覆盖。
    let mut missing = legacy.clone();
    assert!(missing.ensure_id());
    let filled = missing.id.clone();
    assert!(!filled.is_empty());
    assert!(!missing.ensure_id());
    assert_eq!(missing.id, filled);

    // 空 id 不写进文件，旧文件重写后才会带上。
    let json = serde_json::to_string(&legacy).unwrap();
    assert!(!json.contains("\"id\""));
}
