//! API 集成测试：part1

use super::*;

use super::part1c::*;
use super::part3::*;
use super::*;

#[tokio::test]
async fn generate_group_scene_explicit_speakers_ignore_message_cap() {
    let app = group_app(Arc::new(JsonModel {
        output: "炉火很旺。".into(),
        seen: Default::default(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/scene",
        Some(json!({
            "user_input": "你们都说说。",
            "speaker_ids": ["lyra", "rowan"],
            "max_messages": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let chat = app.store.load_group_chat("inn", "night").unwrap();
    let speakers: Vec<_> = chat.messages[1..]
        .iter()
        .filter_map(|message| message.speaker_id())
        .collect();
    assert_eq!(speakers, vec!["lyra", "rowan"]);
}

#[tokio::test]
async fn generate_group_records_timed_world_info() {
    let app = group_app(Arc::new(JsonModel {
        output: "灯芯还够三夜。".into(),
        seen: Default::default(),
    }));
    let mut entries = std::collections::BTreeMap::new();
    entries.insert(
        "0".to_string(),
        dimworld_domain::WorldInfoEntry {
            uid: 2,
            key: vec!["灯".into()],
            content: "灯油只剩三夜。".into(),
            sticky: 3,
            ..Default::default()
        },
    );
    app.store
        .save_world("lighthouse", &dimworld_domain::WorldInfoBook { entries })
        .unwrap();
    let mut group = app.store.load_group("inn").unwrap();
    group.world_id = Some("lighthouse".into());
    app.store.save_group(&group).unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/generate",
        Some(json!({ "speaker_id": "lyra", "user_input": "灯还亮着吗" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let chat = app.store.load_group_chat("inn", "night").unwrap();
    assert!(
        chat.timed_world_info().sticky.contains_key(&2),
        "群聊没有把 sticky 写进 header: {:?}",
        chat.timed_world_info()
    );
}

#[tokio::test]
async fn generate_group_reports_failure_after_saving_user_turn() {
    let app = group_app(Arc::new(FailingModel));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/generate",
        Some(json!({ "speaker_id": "lyra", "user_input": "在吗" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let raw = body["raw"].as_str().unwrap_or_default();
    assert!(raw.contains("\"type\":\"error\""), "{raw}");
    assert!(raw.contains("上游炸了"), "{raw}");

    let chat = app.store.load_group_chat("inn", "night").unwrap();
    assert_eq!(chat.messages.len(), 1, "失败时不该留下空的角色回复");
    assert!(chat.messages[0].is_user);
    assert_eq!(chat.messages[0].active_text(), "在吗");
}

#[tokio::test]
async fn group_private_message_is_only_visible_to_target() {
    let app = group_app(Arc::new(JsonModel {
        output: "钥匙在钟楼，我记住了。".into(),
        seen: Default::default(),
    }));
    for (id, name) in [("lyra", "Lyra"), ("rowan", "Rowan")] {
        let card = CharacterCard {
            id: id.into(),
            name: name.into(),
            description: format!("{name} 是北境旅店的常客。"),
            ..Default::default()
        };
        app.store.save_character_json(&card).unwrap();
    }
    let group = Group {
        id: "inn".into(),
        name: "北境旅店".into(),
        members: vec!["lyra".into(), "rowan".into()],
        ..Default::default()
    };
    app.store.save_group(&group).unwrap();
    app.store
        .save_group_chat("inn", "night-1", &ChatFile::default())
        .unwrap();

    let (status, _) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night-1/generate",
        Some(json!({
            "speaker_id": null,
            "user_input": "我只告诉你一个人：钥匙在钟楼。",
            "private_to": "lyra"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;

    let chat = app.store.load_group_chat("inn", "night-1").unwrap();
    assert_eq!(chat.messages.len(), 2);
    let user = &chat.messages[0];
    assert!(user.is_user);
    assert!(user.is_visible_to("lyra"));
    assert!(!user.is_visible_to("rowan"));
    let assistant = &chat.messages[1];
    assert_eq!(assistant.speaker_id(), Some("lyra"));
    assert!(assistant.is_visible_to("lyra"));
    assert!(!assistant.is_visible_to("rowan"));

    let (status, _) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night-1/generate",
        Some(json!({ "user_input": "", "continue_group": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    let chat = app.store.load_group_chat("inn", "night-1").unwrap();
    assert_eq!(chat.messages.len(), 3);
    let continued = &chat.messages[2];
    assert!(!continued.is_user);
    assert_eq!(continued.speaker_id(), Some("lyra"));
    assert!(continued.is_visible_to("lyra"));
    assert!(!continued.is_visible_to("rowan"));
}

#[tokio::test]
async fn imports_native_preset_and_exports_it() {
    let app = test_app();
    let (status, body) = call(
            &app,
            Method::POST,
            "/api/presets/import",
            Some(json!({
                    "name": "导入 预设",
                    "data": {
                        "temperature": 0.42,
                        "system_prompt": "IMPORTED MAIN",
                        "post_history_instructions": "IMPORTED JAIL",
                        "chat_start": "***",
                        "prompts": [
                            { "identifier": "main", "name": "Main", "content": "IMPORTED MAIN" },
                            { "identifier": "jailbreak", "name": "Jailbreak", "content": "IMPORTED JAIL" }
                        ],
                        "prompt_order_groups": [
                            { "character_id": 100001, "order": [
                                { "identifier": "main", "enabled": true },
                                { "identifier": "jailbreak", "enabled": true }
                            ] }
                        ]
                    }
                }
            )),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["name"], "导入_预设");
    assert_eq!(body["preset"]["chat_start"], "***");
    assert_eq!(body["preset"]["system_prompt"], "IMPORTED MAIN");
    assert_eq!(body["preset"]["post_history_instructions"], "IMPORTED JAIL");

    let (status, exported) = call(
        &app,
        Method::GET,
        "/api/presets/%E5%AF%BC%E5%85%A5_%E9%A2%84%E8%AE%BE/export",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(exported["chat_start"], "***");
    assert_eq!(exported["system_prompt"], "IMPORTED MAIN");
    assert_eq!(exported["prompts"].as_array().unwrap().len(), 2);
    assert!(
        !exported["prompt_order_groups"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn rejects_legacy_preset_shape() {
    let app = test_app();
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/presets/import",
        Some(json!({
            "name": "旧预设",
            "data": { "max_tokens": "300", "story_string_position": 1 }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn group_export_uses_native_fields() {
    let app = test_app();
    app.store
        .save_group(&dimworld_domain::Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            members: vec!["Lyra".into(), "Rowan".into()],
            avatar: Some("/img/inn.png".into()),
            speaker_strategy: dimworld_domain::GroupSpeakerStrategy::Smart,
            generation_mode: dimworld_domain::GroupGenerationMode::AppendDisabled,
            generation_mode_join_prefix: "{{char}}：".into(),
            generation_mode_join_suffix: "（END）".into(),
            fav: true,
            hide_muted_sprites: true,
            auto_mode_delay_ms: 5000,
            ..Default::default()
        })
        .unwrap();
    let (status, exported) = call(&app, Method::GET, "/api/groups/inn/export", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(exported["speaker_strategy"], "smart");
    assert_eq!(exported["generation_mode"], "append_disabled");
    assert_eq!(exported["auto_mode_delay_ms"], 5000);
    assert_eq!(exported["avatar"], "/img/inn.png");
    assert_eq!(exported["generation_mode_join_prefix"], "{{char}}：");
    assert_eq!(exported["hide_muted_sprites"], true);
}

#[tokio::test]
async fn saving_settings_keeps_macro_written_chat_variables() {
    let app = test_app();
    let mut chat = ChatFile::default();
    chat.set_variables(&std::collections::BTreeMap::from([(
        "mood".to_string(),
        serde_json::json!("calm"),
    )]));
    app.store.save_chat("Lyra", "default", &chat).unwrap();

    let (status, saved) = call(
        &app,
        Method::PUT,
        "/api/chats/Lyra/default/settings",
        Some(serde_json::json!({ "temperature": 0.55 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["temperature"], 0.55);
    assert_eq!(saved["variables"]["mood"], "calm");

    let (status, loaded) = call(&app, Method::GET, "/api/chats/Lyra/default/settings", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(loaded["variables"]["mood"], "calm");
}

#[tokio::test]
async fn system_narration_is_persisted_for_single_and_group() {
    let app = test_app();
    app.store
        .save_chat("Lyra", "default", &ChatFile::default())
        .unwrap();
    app.store
        .save_group(&dimworld_domain::Group::new("inn", "旅店"))
        .unwrap();
    app.store
        .save_group_chat("inn", "night-1", &ChatFile::default())
        .unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/chats/Lyra/default/messages/system",
        Some(json!({ "text": "风雪压低了屋顶。" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let last = &body["message"];
    assert_eq!(last["is_system"], true);
    assert_eq!(last["mes"], "风雪压低了屋顶。");
    assert_eq!(body["total"], 1);
    let stored = app.store.load_chat("Lyra", "default").unwrap();
    assert!(stored.messages.last().unwrap().is_system);

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night-1/messages/system",
        Some(json!({ "text": "壁炉里的火忽然暗了一下。", "name": "旁白" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let last = body["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(last["is_system"], true);
    assert_eq!(last["name"], "旁白");
    let stored = app.store.load_group_chat("inn", "night-1").unwrap();
    assert!(stored.messages.last().unwrap().is_system);
}

#[test]
fn memory_near_duplicate_requires_high_overlap() {
    assert!(memory_texts_near_duplicate(
        "阿尔答应过lyra春天前还清酒钱",
        "阿尔答应过lyra在春天前还清酒钱"
    ));
    assert!(memory_texts_near_duplicate(
        "钟楼的钥匙丢了一把",
        "钟楼的钥匙丢了一把"
    ));
    assert!(!memory_texts_near_duplicate(
        "阿尔明天去北门",
        "阿尔明天不去北门"
    ));
    assert!(!memory_texts_near_duplicate("阿尔怕火", "阿尔不怕火"));
}

#[tokio::test]
async fn group_chat_rename_delete_over_http() {
    let app = test_app();
    app.store
        .save_group_chat("inn", "night-1", &ChatFile::default())
        .unwrap();
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night-1/rename",
        Some(json!({ "name": "first-night" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["chat_id"], "first-night");
    let (status, _) = call(
        &app,
        Method::DELETE,
        "/api/groups/inn/chats/first-night",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn versioned_html_only_stamps_real_assets() {
    let dir = std::env::temp_dir().join(format!("dimworld-ver-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("assets/app.js"), "x").unwrap();

    let html = r#"<link href="assets/app.css"><script src="assets/app.js"></script><a href="https://cdn/x.js">"#;
    let out = versioned_html(&dir, html).await;
    assert!(out.contains("assets/app.js?v="), "{out}");
    // 文件不存在时不加版本，不能因为一个资源缺失就让页面打不开。
    assert!(out.contains("assets/app.css\""), "{out}");
    // 外部链接不碰。
    assert!(out.contains("https://cdn/x.js"), "{out}");
    let version = out
        .split("app.js?v=")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap();
    assert!(!version.is_empty() && version.chars().all(|c| c.is_ascii_digit()));

    // 已经带查询串的原样保留，不叠第二层。
    let marked = r#"<script src="assets/app.js?v=1"></script>"#;
    assert_eq!(versioned_html(&dir, marked).await, marked);

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn static_pages_cache_validation_and_compression() {
    let app = test_app();
    let web = app.state.web_dir.clone();
    std::fs::create_dir_all(web.join("assets/dist")).unwrap();
    std::fs::write(
        web.join("index.html"),
        "<!doctype html><script src=\"assets/dist/app.js\"></script>",
    )
    .unwrap();
    std::fs::write(
        web.join("assets/dist/app.js"),
        "console.log('dimworld compression probe');\n".repeat(20),
    )
    .unwrap();

    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/")
                .header("accept-encoding", "gzip")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CACHE_CONTROL).unwrap(),
        "no-cache"
    );
    assert_eq!(
        response.headers().get(header::CONTENT_ENCODING).unwrap(),
        "gzip"
    );
    assert!(
        response
            .headers()
            .get_all(header::VARY)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .any(|value| value.to_ascii_lowercase().contains("accept-encoding")),
        "missing Vary: Accept-Encoding in {:?}",
        response.headers()
    );
    let etag = response.headers().get(header::ETAG).unwrap().clone();
    let last_modified = response
        .headers()
        .get(header::LAST_MODIFIED)
        .unwrap()
        .clone();
    assert!(!etag.to_str().unwrap().is_empty());
    assert!(!last_modified.to_str().unwrap().is_empty());

    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/")
                .header("if-none-match", etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
    assert_eq!(
        response.headers().get(header::CACHE_CONTROL).unwrap(),
        "no-cache"
    );

    let versioned = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/dist/app.js?v=123")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(versioned.status(), StatusCode::OK);
    assert_eq!(
        versioned.headers().get(header::CACHE_CONTROL).unwrap(),
        "public, max-age=31536000, immutable"
    );

    let unversioned = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/dist/app.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unversioned.status(), StatusCode::OK);
    assert_eq!(
        unversioned.headers().get(header::CACHE_CONTROL).unwrap(),
        "no-cache"
    );

    // 静态资源支持 Range，可被音频/视频和断点读取复用。
    let ranged = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/dist/app.js")
                .header("range", "bytes=0-9")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ranged.status(), StatusCode::PARTIAL_CONTENT);
    let content_range = ranged
        .headers()
        .get(header::CONTENT_RANGE)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(content_range.starts_with("bytes 0-9/"), "{content_range}");
    assert_eq!(
        ranged.headers().get(header::ACCEPT_RANGES).unwrap(),
        "bytes"
    );

    // 源码文件可以被构建读取，但不能从静态目录直接下发。
    std::fs::write(web.join("assets/app.ts"), "export const probe = 1;\n").unwrap();
    for uri in [
        "/assets/app.ts",
        "/assets/app.ts?v=1",
        "/assets/app%2Ets",
        "/assets/app.%74%73",
        "/assets/app.%74s",
        "/assets/app%2e%74%73",
    ] {
        let source = app
            .router
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(source.status(), StatusCode::NOT_FOUND, "{uri}");
    }

    std::fs::remove_dir_all(web).ok();
}
