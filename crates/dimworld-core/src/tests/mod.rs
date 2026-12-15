use std::sync::Arc;

use dimworld_llm::{ChatRequest, ChatStream, LlmError};
use dimworld_store::write_card_png;
use uuid::Uuid;

use super::*;
use dimworld_domain::{
    ActorBelief, FloorEvent, MemoryHit, MemoryRecord, Persona, SceneState, TimedWorldEffect,
    TimedWorldInfo, WorldInfoBook,
};

struct NullModel;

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

struct SummaryModel {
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
    store
        .save_preset(
            "ordered",
            &GenerationPreset {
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
        )
        .unwrap();
    store
        .save_character_json(&CharacterCard {
            id: "hero".into(),
            name: "Hero".into(),
            description: "CARD-DESC".into(),
            ..Default::default()
        })
        .unwrap();
    let engine = Engine::new(store, Arc::new(NullModel), EngineConfig::default());
    let mut chat = ChatFile::default();
    chat.set_settings(&ChatSettings {
        preset_name: Some("ordered".into()),
        ..Default::default()
    });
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
        "预设未列出的 System 区块不应注入：{system}"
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
fn chat_preset_binding_changes_sampling_and_prompt_defaults() {
    let root = std::env::temp_dir().join(format!("dimworld-core-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    store
        .save_preset(
            "night",
            &GenerationPreset {
                temperature: 0.55,
                story_string: "NIGHT-STORY".into(),
                context_template: "[{{role}}] {{message}}".into(),
                custom_prompts: vec![dimworld_domain::CustomPrompt {
                    id: "preset-rule".into(),
                    name: "预设规则".into(),
                    content: "PRESET-RULE".into(),
                    role: "system".into(),
                    section: PromptSection::System,
                    position: dimworld_domain::PromptPosition::Before,
                    order: 1,
                    depth: None,
                    enabled: true,
                }],
                ..Default::default()
            },
        )
        .unwrap();
    let engine = Engine::new(store.clone(), Arc::new(NullModel), EngineConfig::default());
    let mut chat = ChatFile::default();
    chat.set_settings(&ChatSettings {
        preset_name: Some("night".into()),
        ..Default::default()
    });
    let preset = engine.effective_preset(&chat);
    assert_eq!(preset.temperature, 0.55);
    assert_eq!(preset.story_string, "NIGHT-STORY");
    let settings = engine.effective_settings(&chat);
    assert_eq!(settings.temperature, 0.55);
    assert_eq!(settings.custom_prompts.len(), 1);
    assert_eq!(settings.custom_prompts[0].content, "PRESET-RULE");

    store
        .save_character_json(&CharacterCard {
            id: "hero".into(),
            name: "Hero".into(),
            description: "CARD-DESC".into(),
            ..Default::default()
        })
        .unwrap();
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
    assert!(system.contains("NIGHT-STORY"), "system={system}");
    assert!(system.contains("PRESET-RULE"));

    let _ = std::fs::remove_dir_all(&root);
}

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
