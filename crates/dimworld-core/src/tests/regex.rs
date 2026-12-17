//! Core 测试：regex

use super::engine::NullModel;
use super::*;

#[test]
fn chat_overrides_replace_scenario_and_system_without_touching_card() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let card = CharacterCard {
        id: "lyra".into(),
        name: "Lyra".into(),
        description: "Runs the inn.".into(),
        scenario: "Old scenario".into(),
        system_prompt: "Card system".into(),
        ..Default::default()
    };
    store.save_character_json(&card).unwrap();
    let mut chat = ChatFile::default();
    chat.set_settings(&ChatSettings {
        scenario_override: Some("New scenario".into()),
        system_prompt_override: Some("Chat system".into()),
        ..Default::default()
    });
    store.save_chat("lyra", "default", &chat).unwrap();

    let engine = Engine::new(store.clone(), Arc::new(NullModel), EngineConfig::default());
    let build = engine
        .build_context("lyra", "default", "Hello", None)
        .unwrap();
    let system = build
        .plan
        .messages
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(system.contains("Chat system"));
    assert!(system.contains("New scenario"));
    assert!(!system.contains("Old scenario"));
    assert!(!system.contains("Card system"));
    assert_eq!(
        store.load_character("lyra").unwrap().scenario,
        "Old scenario"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn group_append_merges_member_fields_and_global_variables_persist() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    for (id, name, desc) in [
        ("lyra", "Lyra", "Runs the inn."),
        ("rowan", "Rowan", "Tracks snow."),
    ] {
        store
            .save_character_json(&CharacterCard {
                id: id.into(),
                name: name.into(),
                description: desc.into(),
                ..Default::default()
            })
            .unwrap();
    }
    store
        .save_group(&Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            members: vec!["lyra".into(), "rowan".into()],
            generation_mode: dimworld_domain::GroupGenerationMode::Append,
            generation_mode_join_prefix: "{{char}}：".into(),
            ..Default::default()
        })
        .unwrap();
    let preset = GenerationPreset {
        system_prompt: "{{setglobalvar::weather::snow}}Weather is set.".into(),
        ..Default::default()
    };
    store.save_preset("vars", &preset).unwrap();
    let mut chat = ChatFile::default();
    chat.set_settings(&ChatSettings {
        preset_name: Some("vars".into()),
        ..Default::default()
    });
    store.save_group_chat("inn", "night", &chat).unwrap();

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
    let system = build
        .plan
        .messages
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(system.contains("Rowan：Tracks snow."));
    assert_eq!(
        store.load_global_variables().unwrap()["weather"],
        serde_json::json!("snow")
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn group_second_person_scenario_tells_actor_the_player_is_you() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    store
        .save_character_json(&CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            description: "北境旅店老板。".into(),
            ..Default::default()
        })
        .unwrap();
    store
        .save_group(&Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            members: vec!["lyra".into()],
            scenario: Some("陆无咎发现你私藏魔修，剑鞘抵住你的后背。".into()),
            ..Default::default()
        })
        .unwrap();
    let chat = ChatFile::default();
    store.save_group_chat("inn", "night", &chat).unwrap();
    let engine = Engine::new(store.clone(), Arc::new(NullModel), EngineConfig::default());
    let build = engine
        .build_group_context(GroupContextInput {
            group: &store.load_group("inn").unwrap(),
            speaker_id: "lyra",
            chat: &chat,
            user_input: "你们是谁？",
            author_note: None,
            continue_mode: false,
            generation_type: "normal",
            extra_memory: &[],
            vectorized_world_info: &[],
            memory: None,
            present_ids: None,
        })
        .unwrap();
    let system = build
        .plan
        .messages
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        system.contains("场景设定里的“你”就是你本人"),
        "第二人称场景应把“你”绑定为玩家：{system}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn group_actor_prompt_does_not_receive_the_shared_chat_summary() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    store
        .save_character_json(&CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            description: "北境旅店老板。".into(),
            ..Default::default()
        })
        .unwrap();
    store
        .save_group(&Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            members: vec!["lyra".into()],
            ..Default::default()
        })
        .unwrap();
    let mut chat = ChatFile::default();
    chat.set_settings(&ChatSettings {
        memory_summary: Some("群共享秘密：祭坛在井底。".into()),
        ..Default::default()
    });
    store.save_group_chat("inn", "night", &chat).unwrap();
    let engine = Engine::new(store.clone(), Arc::new(NullModel), EngineConfig::default());
    let build = engine
        .build_group_context(GroupContextInput {
            group: &store.load_group("inn").unwrap(),
            speaker_id: "lyra",
            chat: &chat,
            user_input: "井底有什么？",
            author_note: None,
            continue_mode: false,
            generation_type: "normal",
            extra_memory: &[],
            vectorized_world_info: &[],
            memory: None,
            present_ids: None,
        })
        .unwrap();
    let system = build
        .plan
        .messages
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !system.contains("群共享秘密"),
        "演员不能拿到群共享摘要：{system}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn group_third_person_scenario_does_not_invent_a_player_persona() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    store
        .save_character_json(&CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            description: "北境旅店老板。".into(),
            ..Default::default()
        })
        .unwrap();
    store
        .save_group(&Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            members: vec!["lyra".into()],
            scenario: Some("Lyra 在柜台后擦杯子，雪压在窗沿。".into()),
            ..Default::default()
        })
        .unwrap();
    let chat = ChatFile::default();
    store.save_group_chat("inn", "night", &chat).unwrap();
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
    let system = build
        .plan
        .messages
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !system.contains("场景设定里的“你”就是你本人"),
        "第三人称场景不应凭空生成玩家身份：{system}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn roleplay_contract_benchmark_keeps_identity_memory_and_recent_turns() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    store
        .save_character_json(&CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            description: "IDENTITY_LYRA 是北境旅店老板，不知道现代科技。".into(),
            personality: "PERSONA_LYRA 克制、警觉，先观察再回答。".into(),
            ..Default::default()
        })
        .unwrap();
    store
        .save_actor(&dimworld_domain::ActorProfile {
            id: "lyra".into(),
            display_name: "Lyra".into(),
            faction: Some("FACTION_LYRA 北境商会".into()),
            ..Default::default()
        })
        .unwrap();
    let mut chat = ChatFile::default();
    for index in 0..60 {
        chat.messages
            .push(ChatMessage::user("User", format!("turn {index}")));
        chat.messages
            .push(ChatMessage::assistant("Lyra", format!("reply {index}")));
    }
    chat.messages
        .push(ChatMessage::user("User", "BENCH_LAST_USER 我回来了"));
    store.save_chat("lyra", "bench", &chat).unwrap();

    let memory = MemoryBundle {
        character: vec![MemoryHit {
            record: MemoryRecord {
                text: "BENCH_MEMORY_FEAR 用户害怕海。".into(),
                kind: MemoryKind::Fact,
                importance: 90,
                ..Default::default()
            },
            score: 1.0,
            reason: "benchmark".into(),
        }],
        ..Default::default()
    };
    let engine = Engine::new(store.clone(), Arc::new(NullModel), EngineConfig::default());
    let build = engine
        .build_context_from_chat_memory(ChatContextInput {
            character_id: "lyra",
            chat: &chat,
            user_input: "我回来了",
            author_note: None,
            continue_mode: false,
            generation_type: "normal",
            memory: &memory,
            extra_memory: &[],
            vectorized_world_info: &[],
        })
        .unwrap();
    let prompt = build
        .plan
        .messages
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(prompt.contains("IDENTITY_LYRA"), "{prompt}");
    assert!(prompt.contains("PERSONA_LYRA"), "{prompt}");
    assert!(prompt.contains("FACTION_LYRA"), "单聊应注入阵营：{prompt}");
    assert!(prompt.contains("BENCH_MEMORY_FEAR"), "{prompt}");
    assert!(prompt.contains("BENCH_LAST_USER"), "{prompt}");
    assert!(
        prompt.contains("不知道现代科技"),
        "知识边界应进入角色设定：{prompt}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn group_presence_filter_hides_messages_from_absent_members() {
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
    let mut chat = ChatFile::default();
    let mut absent = ChatMessage::assistant("Rowan", "ROWAN_ONLY");
    absent.extra = serde_json::json!({"speaker_id": "rowan", "present": ["rowan"]});
    let mut both = ChatMessage::assistant("Rowan", "BOTH_PRESENT");
    both.extra = serde_json::json!({"speaker_id": "rowan", "present": ["lyra", "rowan"]});
    chat.messages = vec![absent, both];
    store.save_group_chat("inn", "night", &chat).unwrap();

    let present = vec!["lyra".to_string()];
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
            present_ids: Some(&present),
        })
        .unwrap();
    let system = build
        .plan
        .messages
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(system.contains("BOTH_PRESENT"), "{system}");
    assert!(!system.contains("ROWAN_ONLY"), "{system}");
    assert!(!system.contains("Rowan（rowan）"), "{system}");
    let _ = std::fs::remove_dir_all(&root);
}
