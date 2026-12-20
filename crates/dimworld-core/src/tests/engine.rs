//! Core 测试：engine

use super::*;
use dimworld_domain::RelationshipChange;

pub(super) struct NullModel;

#[async_trait::async_trait]
impl ModelPort for NullModel {
    async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
        Ok(ChatStream::new(futures_util::stream::empty()))
    }
}

#[tokio::test]
async fn summarizes_group_without_leaking_whispers() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    for (id, name) in [("lyra", "Lyra"), ("rowan", "Rowan")] {
        let card = CharacterCard {
            id: id.into(),
            name: name.into(),
            ..Default::default()
        };
        store.save_character_json(&card).unwrap();
    }
    let group = Group {
        id: "inn".into(),
        name: "北境旅店".into(),
        members: vec!["lyra".into(), "rowan".into()],
        ..Default::default()
    };
    store.save_group(&group).unwrap();
    let mut secret = ChatMessage::user("User", "我只告诉 Lyra：钥匙在钟楼。");
    secret.set_visibility(true, &["lyra".to_string()]);
    let chat = ChatFile {
        header: serde_json::json!({ "user_name": "User", "character_name": "北境旅店" }),
        messages: vec![
            ChatMessage::assistant("Lyra", "炉火很旺。"),
            ChatMessage::user("User", "今晚住店。"),
            secret,
            ChatMessage::assistant("Rowan", "我去牵马。"),
            ChatMessage::user("User", "明早出发。"),
        ],
        ..Default::default()
    };
    store.save_group_chat("inn", "night", &chat).unwrap();

    let seen = Arc::new(std::sync::Mutex::new(String::new()));
    let engine = Engine::new(
        store,
        Arc::new(SummaryModel { seen: seen.clone() }),
        EngineConfig::default(),
    );
    let shared = engine
        .summarize_group_memory("inn", "night", 1, None)
        .await
        .unwrap();
    assert!(shared.summary.contains("traveler"));
    let shared_prompt = seen.lock().unwrap().clone();
    assert!(!shared_prompt.contains("钥匙在钟楼"));

    let member = engine
        .summarize_group_memory("inn", "night", 1, Some("lyra"))
        .await
        .unwrap();
    assert!(member.summary.contains("traveler"));
    let member_prompt = seen.lock().unwrap().clone();
    assert!(member_prompt.contains("钥匙在钟楼"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn builds_prompt_from_disk() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let card = serde_json::json!({
        "data": { "name": "Seraphina", "description": "A knight.", "first_mes": "Well met." }
    });
    let png = write_card_png(&card.to_string(), 1).unwrap();
    store.import_png(&png, Some("seraphina")).unwrap();

    let engine = Engine::new(store, Arc::new(NullModel), EngineConfig::default());
    let build = engine
        .build_context("seraphina", "default", "Hello", None)
        .unwrap();
    assert_eq!(build.plan.messages.last().unwrap().content, "Hello");
    assert!(build.plan.messages[0].content.contains("Seraphina"));

    let _ = std::fs::remove_dir_all(&root);
}

pub(super) struct SummaryModel {
    seen: Arc<std::sync::Mutex<String>>,
}

#[async_trait::async_trait]
impl ModelPort for SummaryModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        if let Some(user) = request.messages.get(1) {
            *self.seen.lock().unwrap() = user.content.clone();
        }
        Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
            ChatDelta::Content(
                "The traveler met Seraphina and promised to deliver a letter.".to_string(),
            ),
        )])))
    }
}

#[tokio::test]
async fn summarizes_old_messages_without_recent_tail() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let card = serde_json::json!({
        "data": { "name": "Seraphina", "description": "A knight.", "first_mes": "Well met." }
    });
    let png = write_card_png(&card.to_string(), 1).unwrap();
    store.import_png(&png, Some("seraphina")).unwrap();

    let chat = ChatFile {
        messages: vec![
            ChatMessage::assistant("Seraphina", "old greeting"),
            ChatMessage::user("User", "old question one"),
            ChatMessage::assistant("Seraphina", "old answer one"),
            ChatMessage::user("User", "old question two"),
            ChatMessage::assistant("Seraphina", "old answer two"),
            ChatMessage::user("User", "old question three"),
            ChatMessage::user("User", "recent question"),
            ChatMessage::assistant("Seraphina", "recent answer"),
        ],
        ..Default::default()
    };
    store.save_chat("seraphina", "default", &chat).unwrap();

    let seen = Arc::new(std::sync::Mutex::new(String::new()));
    let engine = Engine::new(
        store,
        Arc::new(SummaryModel { seen: seen.clone() }),
        EngineConfig::default(),
    );
    let result = engine
        .summarize_memory("seraphina", "default", 2)
        .await
        .unwrap();

    let payload = seen.lock().unwrap().clone();
    assert!(payload.contains("old question one"));
    assert!(!payload.contains("recent question"));
    assert_eq!(result.covered_messages, 6);
    assert_eq!(result.total_messages, 8);
    assert_eq!(result.keep_recent, 2);
    assert!(result.summary.contains("deliver a letter"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn chat_settings_override_engine_defaults() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let card = serde_json::json!({
        "data": { "name": "Seraphina", "description": "A knight.", "first_mes": "Well met." }
    });
    let png = write_card_png(&card.to_string(), 1).unwrap();
    store.import_png(&png, Some("seraphina")).unwrap();

    let mut chat = ChatFile::default();
    chat.set_settings(&ChatSettings {
        user_name: Some("旅人".into()),
        persona_description: Some("A quiet traveler.".into()),
        memory_summary: Some("The traveler arrived at the forest inn.".into()),
        temperature: Some(1.15),
        top_p: Some(0.9),
        max_tokens: Some(280),
        disabled_world_info: vec![9],
        prompt_order: Some(vec![
            PromptSection::Persona,
            PromptSection::Memory,
            PromptSection::ChatHistory,
            PromptSection::System,
        ]),
        ..Default::default()
    });
    store.save_chat("seraphina", "default", &chat).unwrap();

    let engine = Engine::new(store, Arc::new(NullModel), EngineConfig::default());
    let build = engine
        .build_context("seraphina", "default", "Hello", None)
        .unwrap();
    assert_eq!(build.settings.user_name, "旅人");
    assert_eq!(build.settings.temperature, 1.15);
    assert_eq!(build.settings.max_tokens, 280);
    assert_eq!(
        build.settings.prompt_order,
        vec![
            PromptSection::Persona,
            PromptSection::Memory,
            PromptSection::ChatHistory,
            PromptSection::System
        ]
    );
    assert_eq!(
        build.plan.messages.first().unwrap().content,
        "A quiet traveler."
    );
    assert!(!build.plan.messages.iter().any(|m| m.content == "A knight."));
    assert!(
        build
            .plan
            .messages
            .iter()
            .any(|m| m.content == "A quiet traveler.")
    );
    assert!(build.plan.messages.iter().any(|m| {
        m.content
            .contains("The traveler arrived at the forest inn.")
    }));
    assert!(build.plan.stats.memory_tokens > 0);
    let request = engine.chat_request_for(&build);
    assert_eq!(request.temperature, 1.15);
    assert_eq!(request.top_p, 0.9);
    assert_eq!(request.max_tokens, Some(280));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn preset_and_chat_custom_prompts_are_merged_in_order() {
    use dimworld_domain::{CustomPrompt, PromptPosition};

    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let mut config = EngineConfig::default();
    config.preset.custom_prompts = vec![CustomPrompt {
        id: "preset-rule".into(),
        name: "预设规则".into(),
        content: "PRESET-RULE".into(),
        role: "system".into(),
        section: PromptSection::System,
        position: PromptPosition::Before,
        order: 1,
        depth: None,
        enabled: true,
    }];
    let engine = Engine::new(store, Arc::new(NullModel), config);
    let mut chat = ChatFile::default();
    chat.set_settings(&ChatSettings {
        custom_prompts: vec![CustomPrompt {
            id: "chat-rule".into(),
            name: "会话规则".into(),
            content: "CHAT-RULE".into(),
            role: "system".into(),
            section: PromptSection::System,
            position: PromptPosition::After,
            order: 2,
            depth: None,
            enabled: true,
        }],
        ..Default::default()
    });
    let bound = engine.effective_settings(&chat);
    assert_eq!(bound.custom_prompts.len(), 2);
    assert_eq!(bound.custom_prompts[0].content, "PRESET-RULE");
    assert_eq!(bound.custom_prompts[1].content, "CHAT-RULE");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn preset_prompt_order_applies_until_chat_saves_its_own_order() {
    use dimworld_domain::{CustomPrompt, PromptPosition, StPromptOrderEntry, StPromptOrderGroup};
    use serde_json::json;

    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let config = EngineConfig {
        preset: GenerationConfig {
            custom_prompts: vec![CustomPrompt {
                id: "main-mark".into(),
                name: "主指令标记".into(),
                content: "MAIN-MARK".into(),
                role: "system".into(),
                section: PromptSection::System,
                position: PromptPosition::Before,
                order: 1,
                depth: None,
                enabled: true,
            }],
            prompt_order_groups: vec![StPromptOrderGroup {
                character_id: json!("hero"),
                order: vec![
                    StPromptOrderEntry {
                        identifier: "chardescription".into(),
                        enabled: true,
                    },
                    StPromptOrderEntry {
                        identifier: "chathistory".into(),
                        enabled: true,
                    },
                ],
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    store
        .save_character_json(&CharacterCard {
            id: "hero".into(),
            name: "Hero".into(),
            description: "CARD-DESC".into(),
            ..Default::default()
        })
        .unwrap();
    let engine = Engine::new(store, Arc::new(NullModel), config);
    let mut chat = ChatFile::default();
    let build = engine
        .build_context_from_chat("hero", &chat, "hello", None, false)
        .unwrap();
    let system = build
        .plan
        .messages
        .iter()
        .filter(|message| message.role == "system")
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(system.contains("CARD-DESC"), "system={system}");
    assert!(
        !system.contains("MAIN-MARK"),
        "默认编排未列出的 System 区块不应注入：{system}"
    );

    let mut settings = chat.settings();
    settings.prompt_order = Some(dimworld_domain::DEFAULT_PROMPT_ORDER.to_vec());
    chat.set_settings(&settings);
    let build = engine
        .build_context_from_chat("hero", &chat, "hello", None, false)
        .unwrap();
    let system = build
        .plan
        .messages
        .iter()
        .filter(|message| message.role == "system")
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(system.contains("MAIN-MARK"), "system={system}");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn scene_state_and_private_beliefs_are_injected_into_prompt() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    store
        .save_character_json(&CharacterCard {
            id: "hero".into(),
            name: "Hero".into(),
            scenario: "CARD-SCENARIO".into(),
            ..Default::default()
        })
        .unwrap();
    let engine = Engine::new(store, Arc::new(NullModel), EngineConfig::default());
    let mut chat = ChatFile::default();
    chat.set_scene_state(&SceneState {
        day: Some(3.0),
        time_of_day: "傍晚".into(),
        location: "北境旅店".into(),
        present: vec!["hero".into(), "user".into()],
        recent_events: vec!["雪停了".into()],
        notes: "炉火烧得很旺".into(),
        image_url: None,
        updated_at_ms: 1,
        ..Default::default()
    });
    chat.set_actor_beliefs(&[
        ActorBelief {
            actor_id: "hero".into(),
            target_id: "user".into(),
            attitude: "戒备但愿意合作".into(),
            trust: 42,
            knows: vec!["用户带着一把旧剑".into()],
            notes: String::new(),
        },
        ActorBelief {
            actor_id: "other".into(),
            target_id: "user".into(),
            attitude: "完全信任".into(),
            trust: 100,
            knows: vec!["别人的秘密".into()],
            notes: String::new(),
        },
    ]);
    let build = engine
        .build_context_from_chat("hero", &chat, "现在在哪？", None, false)
        .unwrap();
    let system = build
        .plan
        .messages
        .iter()
        .filter(|message| message.role == "system")
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(system.contains("CARD-SCENARIO"), "system={system}");
    assert!(system.contains("【当前场景状态】"), "system={system}");
    assert!(!system.contains("第 3 天"), "时间不应进入提示词：{system}");
    assert!(!system.contains("傍晚"), "时间不应进入提示词：{system}");
    assert!(system.contains("地点：北境旅店"), "system={system}");
    assert!(system.contains("雪停了"), "system={system}");
    assert!(system.contains("【角色认知】"), "system={system}");
    assert!(system.contains("信任：42/100"), "system={system}");
    assert!(system.contains("用户带着一把旧剑"), "system={system}");
    assert!(!system.contains("别人的秘密"), "system={system}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn relationship_log_prompt_is_optional_and_scoped_to_current_speaker() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    store
        .save_character_json(&CharacterCard {
            id: "hero".into(),
            name: "沈照微".into(),
            ..Default::default()
        })
        .unwrap();
    store
        .save_character_json(&CharacterCard {
            id: "other".into(),
            name: "阿岚".into(),
            ..Default::default()
        })
        .unwrap();
    let engine = Engine::new(store, Arc::new(NullModel), EngineConfig::default());
    let mut chat = ChatFile::default();
    chat.set_relationship_log(&[
        RelationshipChange {
            at_ms: 1,
            source: "auto_scene".into(),
            kind: "shift".into(),
            actor_id: "hero".into(),
            target_id: "user".into(),
            before_trust: 20,
            after_trust: 45,
            trust_delta: 25,
            before_attitude: "观望".into(),
            after_attitude: "信任".into(),
            summary: "对 user 信任 20→45（+25）；态度：信任".into(),
        },
        RelationshipChange {
            at_ms: 2,
            source: "auto_scene".into(),
            kind: "formed".into(),
            actor_id: "other".into(),
            target_id: "hero".into(),
            after_trust: 90,
            trust_delta: 90,
            after_attitude: "依赖".into(),
            summary: "形成对 hero 的认知：信任 90，依赖".into(),
            ..Default::default()
        },
    ]);
    let mut settings = ChatSettings {
        user_name: Some("旅人".into()),
        relationship_log_in_prompt: Some(true),
        ..Default::default()
    };
    chat.set_settings(&settings);
    let build = engine
        .build_context_from_chat("hero", &chat, "你怎么看我？", None, false)
        .unwrap();
    let system = build
        .plan
        .messages
        .iter()
        .filter(|message| message.role == "system")
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(system.contains("【最近关系变化】"), "system={system}");
    assert!(
        system.contains("对旅人：信任 20→45（+25）"),
        "system={system}"
    );
    assert!(system.contains("态度：信任"), "system={system}");
    assert!(
        !system.contains("阿岚"),
        "其他角色的私有关系变化不应泄露：{system}"
    );

    settings.relationship_log_in_prompt = Some(false);
    chat.set_settings(&settings);
    let build = engine
        .build_context_from_chat("hero", &chat, "你怎么看我？", None, false)
        .unwrap();
    let system = build
        .plan
        .messages
        .iter()
        .filter(|message| message.role == "system")
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !system.contains("【最近关系变化】"),
        "默认关闭时不应注入：{system}"
    );
    let _ = std::fs::remove_dir_all(&root);
}
