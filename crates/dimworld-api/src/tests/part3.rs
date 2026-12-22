use super::part1c::*;
use super::*;

#[tokio::test]
async fn legacy_group_scene_opening_is_repaired_to_narrator() {
    let app = test_app();
    app.store
        .save_character_json(&CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            ..Default::default()
        })
        .unwrap();
    app.store
        .save_group(&Group {
            id: "inn".into(),
            name: "雪夜旅店".into(),
            scene_name: Some("雪夜旅店".into()),
            members: vec!["lyra".into()],
            scenario: Some("雪夜旅店，门外有人敲门。".into()),
            ..Default::default()
        })
        .unwrap();
    app.store
        .save_group_chat(
            "inn",
            "legacy",
            &ChatFile {
                messages: vec![ChatMessage::assistant("Lyra", "雪夜旅店，门外有人敲门。")],
                ..Default::default()
            },
        )
        .unwrap();

    let (status, body) = call(&app, Method::GET, "/api/groups/inn/chats/legacy", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["messages"].as_array().unwrap().len(), 1);
    assert_eq!(body["messages"][0]["name"], "旁白");
    assert_eq!(body["messages"][0]["mes"], "雪夜旅店，门外有人敲门。");
    assert_eq!(body["messages"][0]["extra"]["narrator"], true);

    let saved = app.store.load_group_chat("inn", "legacy").unwrap();
    assert_eq!(saved.messages.len(), 1);
    assert_eq!(saved.messages[0].name, "旁白");

    // 第二次打开不能重复补开场。
    let (status, body) = call(&app, Method::GET, "/api/groups/inn/chats/legacy", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["messages"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn legacy_group_character_greeting_gets_narrator_prefix() {
    let app = test_app();
    app.store
        .save_character_json(&CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            ..Default::default()
        })
        .unwrap();
    app.store
        .save_group(&Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            scene_name: Some("雪夜旅店".into()),
            members: vec!["lyra".into()],
            scenario: Some("雪夜旅店，门外有人敲门。".into()),
            ..Default::default()
        })
        .unwrap();
    app.store
        .save_group_chat(
            "inn",
            "greeting",
            &ChatFile {
                messages: vec![ChatMessage::assistant("Lyra", "Lyra 的群开场")],
                ..Default::default()
            },
        )
        .unwrap();

    let (status, body) = call(&app, Method::GET, "/api/groups/inn/chats/greeting", None).await;
    assert_eq!(status, StatusCode::OK);
    let messages = body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["name"], "旁白");
    assert_eq!(messages[0]["extra"]["narrator"], true);
    assert_eq!(messages[1]["name"], "Lyra");
}

#[tokio::test]
async fn extract_group_facts_dedupes_and_keeps_private_out() {
    let seen = Arc::new(std::sync::Mutex::new(String::new()));
    let model = Arc::new(JsonModel {
            output: r#"[{"kind":"fact","text":"Lyra 欠 Rowan 一枚银币。","subject":"character:lyra","importance":82,"confidence":0.9}]"#.into(),
            seen: seen.clone(),
        });
    let app = test_app_with_model(model, ApiLimits::default());
    for (id, name) in [("lyra", "Lyra"), ("rowan", "Rowan")] {
        app.store
            .save_character_json(&CharacterCard {
                id: id.into(),
                name: name.into(),
                ..Default::default()
            })
            .unwrap();
    }
    let group = Group {
        id: "inn".into(),
        name: "北境旅店".into(),
        members: vec!["lyra".into(), "rowan".into()],
        ..Default::default()
    };
    app.store.save_group(&group).unwrap();
    let mut secret = ChatMessage::user("User", "我只告诉 Lyra：钥匙在钟楼。");
    secret.set_visibility(true, &["lyra".to_string()]);
    let chat = ChatFile {
        header: json!({ "user_name": "User", "character_name": "北境旅店" }),
        messages: vec![
            ChatMessage::user("User", "今晚住店，Lyra 欠 Rowan 一枚银币。"),
            secret,
        ],
        ..Default::default()
    };
    app.store.save_group_chat("inn", "night", &chat).unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/memory/extract",
        Some(json!({ "limit": 40 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 1);
    assert!(!seen.lock().unwrap().contains("钥匙在钟楼"));
    let shared = app
        .store
        .load_memory(&MemoryScope::Group {
            group_id: "inn".into(),
        })
        .unwrap();
    assert_eq!(shared.len(), 1);

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/memory/extract",
        Some(json!({ "limit": 40 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 1);
    let shared = app
        .store
        .load_memory(&MemoryScope::Group {
            group_id: "inn".into(),
        })
        .unwrap();
    assert_eq!(shared.len(), 1);

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/memory/extract",
        Some(json!({ "limit": 40, "member_id": "lyra" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 1);
    assert!(seen.lock().unwrap().contains("钥匙在钟楼"));
    let private = app
        .store
        .load_memory(&MemoryScope::GroupMember {
            group_id: "inn".into(),
            character_id: "lyra".into(),
        })
        .unwrap();
    assert_eq!(private.len(), 1);
}

#[tokio::test]
async fn actors_sidecar_roundtrip_over_http() {
    let app = test_app();
    let card = CharacterCard {
        id: "lyra".into(),
        name: "Lyra".into(),
        ..Default::default()
    };
    app.store.save_character_json(&card).unwrap();

    let (status, body) = call(&app, Method::GET, "/api/actors", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["display_name"], "Lyra");

    let profile = json!({
        "id": "lyra",
        "kind": "npc",
        "display_name": "Lyra",
        "world_id": "frost",
        "faction": "inn",
        "model": "workbuddy/glm-5.3-flash",
        "reasoning_effort": "high",
        "auto_speak": false,
        "memory_policy": {
            "allow_global": true,
            "allow_character": true,
            "allow_group_shared": true,
            "allow_group_private": true,
            "auto_extract": false
        }
    });
    let (status, saved) = call(&app, Method::PUT, "/api/actors/lyra", Some(profile)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["kind"], "npc");
    assert_eq!(saved["auto_speak"], false);
    assert_eq!(saved["reasoning_effort"], "high");
    // 演员不能持有全局/群共享记忆；即使 PUT 传 true 也必须落成 false。
    assert_eq!(saved["memory_policy"]["allow_global"], false);
    assert_eq!(saved["memory_policy"]["allow_group_shared"], false);

    let (status, loaded) = call(&app, Method::GET, "/api/actors/lyra", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(loaded["world_id"], "frost");
    assert_eq!(loaded["model"], "workbuddy/glm-5.3-flash");
    assert_eq!(loaded["reasoning_effort"], "high");
    assert_eq!(loaded["auto_speak"], false);
    let actor: ActorProfile = serde_json::from_value(loaded).unwrap();
    assert_eq!(actor.kind, ActorKind::Npc);
    assert!(!actor.memory_policy.auto_extract);
    assert!(!actor.memory_policy.auto_scene);
    assert!(!actor.memory_policy.allow_global);
    assert!(!actor.memory_policy.allow_group_shared);
    assert_eq!(actor.memory_policy, ActorMemoryPolicy::default());

    let book = json!({
        "entries": {
            "0": { "uid": 1, "key": ["frost"], "content": "Frost gate.", "position": 0, "depth": 4 }
        }
    });
    let (status, saved) = call(&app, Method::PUT, "/api/worlds/frost", Some(book)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, body) = call(&app, Method::GET, "/api/characters/lyra/world-info", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body.as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["content"] == "Frost gate.")
    );
}

#[tokio::test]
async fn group_auto_continue_does_not_add_user_message() {
    let app = group_app(Arc::new(JsonModel {
        output: "炉火更旺了。".into(),
        seen: Default::default(),
    }));
    for (id, name) in [("lyra", "Lyra"), ("rowan", "Rowan")] {
        app.store
            .save_character_json(&CharacterCard {
                id: id.into(),
                name: name.into(),
                ..Default::default()
            })
            .unwrap();
    }
    let group = Group {
        id: "inn".into(),
        name: "北境旅店".into(),
        members: vec!["lyra".into(), "rowan".into()],
        speaker_strategy: dimworld_domain::GroupSpeakerStrategy::RoundRobin,
        ..Default::default()
    };
    app.store.save_group(&group).unwrap();
    let chat = ChatFile {
        messages: vec![ChatMessage::assistant("Lyra", "炉火很旺。")],
        ..Default::default()
    };
    app.store.save_group_chat("inn", "night", &chat).unwrap();

    let (status, _) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/generate",
        Some(json!({ "user_input": "", "continue_group": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    let chat = app.store.load_group_chat("inn", "night").unwrap();
    assert_eq!(chat.messages.len(), 2);
    assert!(!chat.messages[1].is_user);
    assert_eq!(chat.messages[1].speaker_id(), Some("rowan"));
}

pub(super) fn group_app(model: Arc<dyn ModelPort>) -> TestApp {
    group_app_with_limits(model, ApiLimits::default())
}

pub(super) fn group_app_with_limits(model: Arc<dyn ModelPort>, limits: ApiLimits) -> TestApp {
    let app = test_app_with_model(model, limits);
    for (id, name) in [("lyra", "Lyra"), ("rowan", "Rowan")] {
        app.store
            .save_character_json(&CharacterCard {
                id: id.into(),
                name: name.into(),
                ..Default::default()
            })
            .unwrap();
    }
    app.store
        .save_group(&Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            members: vec!["lyra".into(), "rowan".into()],
            speaker_strategy: dimworld_domain::GroupSpeakerStrategy::RoundRobin,
            ..Default::default()
        })
        .unwrap();
    app.store
        .save_group_chat("inn", "night", &ChatFile::default())
        .unwrap();
    app
}

pub(super) fn group_app_with_director(model: Arc<dyn ModelPort>, mode: &str) -> TestApp {
    let app = test_app_with_director(model, mode);
    for (id, name) in [("lyra", "Lyra"), ("rowan", "Rowan")] {
        app.store
            .save_character_json(&CharacterCard {
                id: id.into(),
                name: name.into(),
                ..Default::default()
            })
            .unwrap();
    }
    app.store
        .save_group(&Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            members: vec!["lyra".into(), "rowan".into()],
            ..Default::default()
        })
        .unwrap();
    app.store
        .save_group_chat("inn", "night", &ChatFile::default())
        .unwrap();
    app
}

#[tokio::test]
async fn generate_group_persists_user_turn_and_speaker_reply() {
    let app = group_app(Arc::new(JsonModel {
        output: "炉火很旺。".into(),
        seen: Default::default(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/generate",
        Some(json!({ "speaker_id": "lyra", "user_input": "今晚怎么样" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let raw = body["raw"].as_str().unwrap_or_default();
    assert!(raw.contains("\"type\":\"delta\""), "{raw}");
    assert!(raw.contains("\"type\":\"done\""), "{raw}");

    let chat = app.store.load_group_chat("inn", "night").unwrap();
    assert_eq!(chat.messages.len(), 2);
    assert!(chat.messages[0].is_user);
    assert_eq!(chat.messages[0].active_text(), "今晚怎么样");
    assert_eq!(chat.messages[1].speaker_id(), Some("lyra"));
    assert_eq!(chat.messages[1].active_text(), "炉火很旺。");

    let usage = app.store.usage_summary(current_day_index()).unwrap();
    assert_eq!(usage.requests, 1);
    assert!(usage.prompt_tokens > 0);
    assert!(usage.completion_tokens > 0);
}

#[tokio::test]
async fn generate_group_retries_once_when_first_reply_has_only_reasoning() {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let app = group_app(Arc::new(ReasoningThenContentModel {
        calls: calls.clone(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/generate",
        Some(json!({ "speaker_id": "lyra", "user_input": "今晚怎么样" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    let raw = body["raw"].as_str().unwrap_or_default();
    assert!(raw.contains("这次有正文了。"), "{raw}");
    // 第一次尝试的 reasoning 也允许即时下发；失败后重试的 reasoning 继续追加。
    assert!(raw.contains("第一次只想了很久。"), "{raw}");
    assert!(raw.contains("第二次想清楚了。"), "{raw}");

    let chat = app.store.load_group_chat("inn", "night").unwrap();
    assert_eq!(chat.messages.len(), 2);
    assert_eq!(chat.messages[1].speaker_id(), Some("lyra"));
    assert_eq!(chat.messages[1].active_text(), "这次有正文了。");
}

#[tokio::test]
async fn generate_group_forwards_composer_author_note() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = group_app(Arc::new(SceneAuditModel {
        outputs: vec!["好。".into()],
        seen: seen.clone(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/generate",
        Some(json!({
            "speaker_id": "lyra",
            "user_input": "在吗",
            "author_note": "【输出语言】请用英文（English）回复。"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    let prompts = seen.lock().unwrap();
    assert!(
        prompts
            .iter()
            .any(|prompt| prompt.contains("请用英文（English）回复")),
        "author_note 没有进入群聊提示词：{prompts:?}"
    );
}

#[tokio::test]
async fn generate_group_rejects_second_concurrent_turn() {
    let app = group_app(Arc::new(JsonModel {
        output: "炉火很旺。".into(),
        seen: Default::default(),
    }));
    let lease = app
        .store
        .try_lock_generation("group", "inn", "night")
        .unwrap()
        .expect("first lease");
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/generate",
        Some(json!({ "speaker_id": "lyra", "user_input": "今晚怎么样" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(
        body["error"]
            .as_str()
            .unwrap_or_default()
            .contains("正在生成"),
        "{body}"
    );
    drop(lease);
}

#[tokio::test]
async fn generate_group_scene_rejects_second_concurrent_turn() {
    let app = group_app(Arc::new(JsonModel {
        output: "炉火很旺。".into(),
        seen: Default::default(),
    }));
    let lease = app
        .store
        .try_lock_generation("group", "inn", "night")
        .unwrap()
        .expect("first lease");
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({ "user_input": "今晚怎么样" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(
        body["error"]
            .as_str()
            .unwrap_or_default()
            .contains("正在生成"),
        "{body}"
    );
    drop(lease);
}

#[tokio::test]
async fn generate_group_scene_fans_out_and_persists_speaker_messages() {
    let app = group_app(Arc::new(JsonModel {
        output: "炉火很旺。".into(),
        seen: Default::default(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({ "user_input": "今晚怎么样" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let raw = body["raw"].as_str().unwrap_or_default();
    assert!(raw.contains("\"type\":\"scene_start\""), "{raw}");
    assert!(raw.contains("\"type\":\"actor_done\""), "{raw}");
    assert!(raw.contains("\"type\":\"scene_done\""), "{raw}");

    let chat = app.store.load_group_chat("inn", "night").unwrap();
    assert_eq!(chat.messages.len(), 3);
    assert!(chat.messages[0].is_user);
    assert_eq!(chat.messages[0].active_text(), "今晚怎么样");
    let speakers: Vec<_> = chat.messages[1..]
        .iter()
        .filter_map(|message| message.speaker_id())
        .collect();
    assert_eq!(speakers, vec!["lyra", "rowan"]);
    let usage = app.store.usage_summary(current_day_index()).unwrap();
    assert_eq!(usage.requests, 2);
    assert!(usage.prompt_tokens > 0);
    assert!(usage.completion_tokens > 0);
}

#[tokio::test]
async fn generate_group_scene_surfaces_actor_failure_instead_of_silent_pass() {
    let app = group_app(Arc::new(FailingModel));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({ "user_input": "今晚怎么样" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let raw = body["raw"].as_str().unwrap_or_default();
    let events: Vec<Value> = raw
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    assert!(
        events.iter().any(|event| event["type"] == "actor_error"),
        "{raw}"
    );
    assert!(
        !events.iter().any(|event| event["type"] == "actor_pass"),
        "{raw}"
    );
    let done = events
        .iter()
        .find(|event| event["type"] == "scene_done")
        .unwrap_or_else(|| panic!("缺少 scene_done: {raw}"));
    assert!(done["failed"].as_u64().unwrap_or(0) > 0, "{raw}");
    let chat = app.store.load_group_chat("inn", "night").unwrap();
    assert_eq!(chat.messages.len(), 1);
    assert!(chat.messages[0].is_user);
}

#[tokio::test]
async fn generate_group_scene_uses_each_actors_own_model() {
    let models = Arc::new(std::sync::Mutex::new(Vec::new()));
    let efforts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = group_app(Arc::new(ModelRecordingModel {
        output: json!({"speak":true,"text":"炉火很旺。","turn_type":"full"}).to_string(),
        models: models.clone(),
        efforts: efforts.clone(),
    }));
    for (id, name, model) in [
        ("lyra", "Lyra", "test/lyra-model"),
        ("rowan", "Rowan", "test/rowan-model"),
    ] {
        app.store
            .save_actor(&ActorProfile {
                id: id.into(),
                display_name: name.into(),
                model: Some(model.into()),
                ..Default::default()
            })
            .unwrap();
    }
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({ "user_input": "今晚怎么样" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let mut used = models.lock().unwrap().clone();
    used.sort();
    used.dedup();
    assert_eq!(
        used,
        vec![
            "test/lyra-model".to_string(),
            "test/rowan-model".to_string()
        ],
        "每个角色应该用自己的模型"
    );
    let usage = app.store.usage_summary(current_day_index()).unwrap();
    assert!(usage.by_model.contains_key("test/lyra-model"), "{usage:?}");
    assert!(usage.by_model.contains_key("test/rowan-model"), "{usage:?}");
    assert!(
        efforts
            .lock()
            .unwrap()
            .iter()
            .all(|effort| effort.is_none()),
        "没给角色设思路强度时不应再补默认 high，应保持未发送"
    );

    // 每个开口的角色都要用自己的模型跑完复盘，并把卡标记成“自写”。
    // 复盘在 Done 之后转后台跑，测试里轮询等它落盘，避免并行负载下偶发抢跑。
    let mut chat = app.store.load_group_chat("inn", "night").unwrap();
    for _ in 0..80 {
        let ready = ["lyra", "rowan"].iter().all(|id| {
            let card = &chat.header["chat_metadata"]["dimworld_mind"]["actors"][id];
            card["self_authored"] == true && card["desire"] == "把门闩好"
        });
        if ready {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        chat = app.store.load_group_chat("inn", "night").unwrap();
    }
    for id in ["lyra", "rowan"] {
        let card = &chat.header["chat_metadata"]["dimworld_mind"]["actors"][id];
        assert_eq!(card["self_authored"], true, "{id} 的心智卡没有经过自写");
        assert_eq!(card["desire"], "把门闩好", "{id} 的自写内容没有落盘");
    }
}

#[tokio::test]
async fn generate_group_scene_uses_each_actors_own_reasoning_effort() {
    let models = Arc::new(std::sync::Mutex::new(Vec::new()));
    let efforts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = group_app(Arc::new(ModelRecordingModel {
        output: json!({"speak":true,"text":"炉火很旺。","turn_type":"full"}).to_string(),
        models,
        efforts: efforts.clone(),
    }));
    for (id, name, effort) in [("lyra", "Lyra", "high"), ("rowan", "Rowan", "medium")] {
        app.store
            .save_actor(&ActorProfile {
                id: id.into(),
                display_name: name.into(),
                reasoning_effort: Some(effort.into()),
                ..Default::default()
            })
            .unwrap();
    }
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({ "user_input": "今晚怎么样" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let mut used = efforts.lock().unwrap().clone();
    used.sort();
    used.dedup();
    assert_eq!(
        used,
        vec![Some("high".to_string()), Some("medium".to_string())],
        "每个角色应该用自己的思路强度，不能再被强制 low"
    );
}

#[tokio::test]
async fn generate_group_scene_emits_narration_without_blocking_actor_start() {
    let app = group_app(Arc::new(NarratorRouteModel));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({
            "user_input": "今晚怎么样",
            "narrate_before": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let raw = body["raw"].as_str().unwrap_or_default();
    let start_at = raw.find("\"type\":\"scene_start\"").expect("scene_start");
    let narration_at = raw
        .find("\"type\":\"scene_narration\"")
        .expect("旁白应在演员生成期间补发");
    let actor_at = raw.find("\"type\":\"actor_start\"").expect("actor_start");
    let done_at = raw.find("\"type\":\"scene_done\"").expect("scene_done");
    assert!(start_at < narration_at, "{raw}");
    assert!(actor_at < done_at && narration_at < done_at, "{raw}");

    let chat = app.store.load_group_chat("inn", "night").unwrap();
    assert_eq!(chat.messages.len(), 4, "{:?}", chat.messages);
    let narrator = &chat.messages[0];
    assert_eq!(
        narrator
            .extra
            .get("narrator")
            .and_then(|value| value.as_bool()),
        Some(true)
    );
    assert!(chat.messages[1].is_user);
    assert_eq!(chat.messages[1].active_text(), "今晚怎么样");
    assert_eq!(narrator.active_text(), "灯影在墙上晃了一下。");
}

#[tokio::test]
async fn generate_group_scene_named_actor_leaves_room_for_a_short_reaction() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = group_app(Arc::new(SceneAuditModel {
        outputs: vec![
            r#"{"speak":true,"text":"炉火很旺。","turn_type":"full"}"#.into(),
            r#"{"speak":true,"text":"柴快没了。","turn_type":"reaction","to":"Lyra"}"#.into(),
        ],
        seen: seen.clone(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({ "user_input": "Lyra，今晚怎么样？" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let chat = app.store.load_group_chat("inn", "night").unwrap();
    let speakers: Vec<_> = chat.messages[1..]
        .iter()
        .filter_map(|message| message.speaker_id())
        .collect();
    assert_eq!(speakers, vec!["lyra", "rowan"]);
    let reaction = chat.messages.last().expect("应有反应");
    assert_eq!(
        reaction
            .extra
            .get("dimworld_turn_type")
            .and_then(|v| v.as_str()),
        Some("reaction")
    );
    assert_eq!(
        reaction
            .extra
            .get("dimworld_reply_to")
            .and_then(|v| v.as_str()),
        Some("Lyra")
    );
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert!(seen[1].contains("本轮你只做反应"), "{}", seen[1]);
}

#[tokio::test]
async fn generate_group_scene_rejects_a_long_answer_from_a_non_addressed_actor() {
    let app = group_app(Arc::new(SceneAuditModel {
        outputs: vec![
            r#"{"speak":true,"text":"炉火很旺。","turn_type":"full"}"#.into(),
            r#"{"speak":true,"text":"我觉得这件事要从长计议，先看看柴够不够，再决定今晚怎么安排，另外还得问问其他人有没有别的想法，免得临时出岔子。","turn_type":"full"}"#.into(),
        ],
        seen: Default::default(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({ "user_input": "Lyra，今晚怎么样？" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let chat = app.store.load_group_chat("inn", "night").unwrap();
    assert_eq!(
        chat.messages
            .iter()
            .filter_map(|message| message.speaker_id())
            .collect::<Vec<_>>(),
        vec!["lyra"]
    );
}

#[tokio::test]
async fn generate_group_scene_persists_perspective_in_chat_header() {
    let app = group_app(Arc::new(JsonModel {
        output: "炉火很旺。".into(),
        seen: Default::default(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({
            "user_input": "今晚怎么样",
            "perspective": "third_limited"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let chat = app.store.load_group_chat("inn", "night").unwrap();
    assert_eq!(
        chat.header
            .pointer("/chat_metadata/dimworld_perspective")
            .and_then(|value| value.as_str()),
        Some("third_limited")
    );
}

#[tokio::test]
async fn narrate_persists_perspective_in_chat_header() {
    let app = group_app(Arc::new(JsonModel {
        output: r#"{"text":"灯影在墙上晃了一下。"}"#.into(),
        seen: Default::default(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/narrate",
        Some(json!({ "perspective": "third_omniscient" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let chat = app.store.load_group_chat("inn", "night").unwrap();
    assert_eq!(
        chat.header
            .pointer("/chat_metadata/dimworld_perspective")
            .and_then(|value| value.as_str()),
        Some("third_omniscient")
    );
    let narrator = chat.messages.last().expect("旁白应写入一条消息");
    assert_eq!(
        narrator.extra.get("perspective").and_then(|v| v.as_str()),
        Some("third_omniscient")
    );
}

#[tokio::test]
async fn generate_group_scene_rejects_when_token_quota_is_too_small() {
    let app = group_app_with_limits(
        Arc::new(JsonModel {
            output: "炉火很旺。".into(),
            seen: Default::default(),
        }),
        ApiLimits::daily_token_limit(1),
    );
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({ "user_input": "今晚怎么样" })),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(
        app.store
            .usage_summary(current_day_index())
            .unwrap()
            .requests,
        0
    );
}

#[test]
fn memory_transcript_skips_messages_from_absent_members() {
    let mut chat = ChatFile::default();
    let mut absent = ChatMessage::assistant("Rowan", "ROWAN_ONLY");
    absent.extra = json!({"present": ["rowan"]});
    let mut both = ChatMessage::assistant("Rowan", "BOTH_PRESENT");
    both.extra = json!({"present": ["lyra", "rowan"]});
    let mut aside = ChatMessage::assistant("Lyra", "ASIDE_ONLY");
    aside.extra = json!({
        "present": ["lyra", "rowan"],
        "dimworld_earshot": ["lyra", "rowan"],
        "dimworld_aside_to": "Rowan"
    });
    chat.messages = vec![absent, both, aside];
    let transcript = memory_transcript(&chat, "User", Some("lyra"), 40);
    assert!(
        transcript.text().contains("BOTH_PRESENT"),
        "{}",
        transcript.text()
    );
    assert!(
        transcript.text().contains("ASIDE_ONLY"),
        "{}",
        transcript.text()
    );
    assert!(
        !transcript.text().contains("ROWAN_ONLY"),
        "{}",
        transcript.text()
    );
    let public = memory_transcript(&chat, "User", None, 40);
    assert!(
        !public.text().contains("ASIDE_ONLY"),
        "群级记忆不能收低声话：{}",
        public.text()
    );
}

#[tokio::test]
async fn generate_group_scene_parallel_actors_share_pre_beat_context() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = group_app(Arc::new(SceneAuditModel {
        outputs: vec![
            r#"{"speak":true,"text":"我先说。"}"#.into(),
            r#"{"speak":false}"#.into(),
        ],
        seen: seen.clone(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({ "user_input": "今晚怎么样" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let raw = body["raw"].as_str().unwrap_or_default();
    assert!(raw.contains("\"type\":\"actor_pass\""), "{raw}");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "{seen:?}");
    // 同拍并发生成：两个人都拿到玩家这句话，但都听不到对方还没说出口的答案。
    assert!(seen[0].contains("今晚怎么样"), "{}", seen[0]);
    assert!(seen[1].contains("今晚怎么样"), "{}", seen[1]);
    assert!(seen[0].contains("[同时发生]"), "{}", seen[0]);
    assert!(seen[1].contains("[同时发生]"), "{}", seen[1]);
    // 基础提示词里会提到 [本轮已说]，这里校验真正的同拍台词没有出现。
    assert!(!seen[1].contains("Lyra：我先说。"), "{}", seen[1]);
}

#[tokio::test]
async fn generate_group_scene_director_runs_without_losing_actor_lines() {
    let app = group_app_with_director(Arc::new(DirectorRouteModel), "full");
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({
            "user_input": "今晚怎么样？",
            "max_messages": 2
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let raw = body["raw"].as_str().unwrap_or_default();
    assert!(raw.contains("\"type\":\"scene_done\""), "{raw}");

    let chat = app.store.load_group_chat("inn", "night").unwrap();
    assert!(chat.messages.first().is_some_and(|message| message.is_user));
    assert!(
        chat.messages
            .iter()
            .any(|message| message.speaker_id().is_some()),
        "演员台词被导演状态覆盖了：{:?}",
        chat.messages
    );
    // 导演合并在后台完成，不阻塞 scene_done；测试给它一个很短的空档。
    let mut chat = chat;
    for _ in 0..50 {
        let director = &chat.header["chat_metadata"]["dimworld_director"];
        if director["events"].as_array().is_some_and(|events| {
            events
                .iter()
                .any(|event| event.as_str().is_some_and(|text| text.contains("敲门声")))
        }) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        chat = app.store.load_group_chat("inn", "night").unwrap();
    }
    let director = &chat.header["chat_metadata"]["dimworld_director"];
    assert!(
        director["events"].as_array().is_some_and(|events| events
            .iter()
            .any(|event| { event.as_str().is_some_and(|text| text.contains("敲门声")) })),
        "导演状态没有合并回最新 chat：{director}"
    );
}

#[tokio::test]
async fn generate_group_scene_persists_aside_earshot() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = group_app(Arc::new(SceneAuditModel {
        outputs: vec![r#"{"speak":true,"text":"只让你听见。","to":"玩家","aside":true}"#.into()],
        seen: seen.clone(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({
            "user_input": "你过来，我有话问你。",
            "speaker_ids": ["lyra"],
            "max_messages": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let raw = body["raw"].as_str().unwrap_or_default();
    assert!(raw.contains("\"aside_to\""), "{raw}");
    assert!(raw.contains("\"turn_type\":\"full\""), "{raw}");
    assert!(raw.contains("\"thread_id\":\"turn-"), "{raw}");
    let chat = app.store.load_group_chat("inn", "night").unwrap();
    let reply = chat
        .messages
        .iter()
        .find(|message| message.speaker_id() == Some("lyra"))
        .expect("演员消息应落盘");
    assert_eq!(reply.extra["dimworld_aside_to"], "你");
    assert_eq!(reply.extra["dimworld_reply_to"], "你");
    assert_eq!(reply.extra["dimworld_turn_type"], "full");
    assert_eq!(reply.extra["dimworld_thread"], "turn-1");
    let earshot = reply.extra["dimworld_earshot"]
        .as_array()
        .expect("低声话应带听觉范围");
    assert!(earshot.iter().any(|id| id == "lyra"));
    assert!(earshot.iter().any(|id| id == "user"));
    assert!(!earshot.iter().any(|id| id == "rowan"));
}

#[tokio::test]
async fn generate_group_scene_continues_private_thread_for_two_extra_turns() {
    let app = group_app(Arc::new(SceneAuditModel {
        outputs: vec![
            r#"{"speak":true,"text":"今晚谁在门外？","to":"Rowan","aside":true}"#.into(),
            r#"{"speak":true,"text":"巡夜的师兄。","to":"Lyra","aside":true}"#.into(),
            r#"{"speak":true,"text":"别点灯。","to":"Rowan","aside":true}"#.into(),
            r#"{"speak":true,"text":"我知道。","to":"Lyra","aside":true}"#.into(),
        ],
        seen: Default::default(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({ "user_input": "Lyra，你压低声音问 Rowan，今晚谁在门外。" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let chat = app.store.load_group_chat("inn", "night").unwrap();
    let speakers: Vec<_> = chat.messages[1..]
        .iter()
        .filter_map(|message| message.speaker_id())
        .collect();
    assert_eq!(speakers, vec!["lyra", "rowan", "lyra", "rowan"]);
    let threads: Vec<_> = chat.messages[1..]
        .iter()
        .map(|message| {
            message.extra["dimworld_thread"]
                .as_str()
                .unwrap_or_default()
        })
        .collect();
    assert!(threads.iter().all(|thread| thread.starts_with("aside-")));
    assert!(threads.windows(2).all(|pair| pair[0] == pair[1]));
}

#[tokio::test]
async fn generate_group_scene_derives_aside_from_stage_direction() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = group_app(Arc::new(SceneAuditModel {
        outputs: vec![r#"（压低声音）你过来，我只跟你说。"#.into()],
        seen: seen.clone(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({
            "user_input": "Lyra，你压低声音，只让 Rowan 一个人听见。",
            "speaker_ids": ["lyra"],
            "max_messages": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let chat = app.store.load_group_chat("inn", "night").unwrap();
    let reply = chat
        .messages
        .iter()
        .find(|message| message.speaker_id() == Some("lyra"))
        .expect("演员消息应落盘");
    assert_eq!(reply.extra["dimworld_aside_to"], "Rowan");
    let earshot = reply.extra["dimworld_earshot"]
        .as_array()
        .expect("舞台指令应补出听觉范围");
    assert!(earshot.iter().any(|id| id == "lyra"));
    assert!(earshot.iter().any(|id| id == "rowan"));
    let user_message = chat
        .messages
        .iter()
        .find(|message| message.is_user)
        .expect("玩家消息应落盘");
    let user_earshot = user_message.extra["dimworld_earshot"]
        .as_array()
        .expect("舞台指令本身也必须限制听觉范围，不能把低声内容公开给其他人");
    assert!(user_earshot.iter().any(|id| id == "lyra"));
    assert!(user_earshot.iter().any(|id| id == "rowan"));
}

#[tokio::test]
async fn generate_group_scene_writes_actor_private_memory_when_enabled() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = group_app(Arc::new(SequenceModel {
            outputs: vec![
                r#"{"speak":true,"text":"我记住了。"}"#.into(),
                r#"[{"kind":"fact","text":"玩家把铜钥匙埋在井台第三块石板下面。","importance":90,"confidence":0.95}]"#.into(),
            ],
            seen: seen.clone(),
        }));
    let mut actor = ActorProfile {
        id: "lyra".into(),
        ..Default::default()
    };
    actor.memory_policy.auto_extract = true;
    app.store.save_actor(&actor).unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({
            "user_input": "记住：我把铜钥匙埋在井台第三块石板下面。",
            "speaker_ids": ["lyra"],
            "max_messages": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let memories = app
        .store
        .load_memory(&dimworld_domain::MemoryScope::GroupMember {
            group_id: "inn".into(),
            character_id: "lyra".into(),
        })
        .unwrap();
    assert!(
        memories.iter().any(|memory| memory.text.contains("铜钥匙")),
        "{memories:?}"
    );
}

#[tokio::test]
async fn generate_group_scene_skips_memory_writeback_for_private_turns() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = group_app(Arc::new(SequenceModel {
        outputs: vec![r#"{"speak":true,"text":"我不会说出去。"}"#.into()],
        seen: seen.clone(),
    }));
    let mut actor = ActorProfile {
        id: "lyra".into(),
        ..Default::default()
    };
    actor.memory_policy.auto_extract = true;
    app.store.save_actor(&actor).unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({
            "user_input": "别告诉别人，钥匙在井台下面。",
            "private_to": "lyra",
            "max_messages": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let memories = app
        .store
        .load_memory(&dimworld_domain::MemoryScope::GroupMember {
            group_id: "inn".into(),
            character_id: "lyra".into(),
        })
        .unwrap();
    assert!(memories.is_empty(), "{memories:?}");
}
