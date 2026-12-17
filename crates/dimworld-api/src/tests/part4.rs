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

struct RuntimeMcpTool;

#[async_trait::async_trait]
impl dimworld_agent::Tool for RuntimeMcpTool {
    fn spec(&self) -> dimworld_agent::ToolSpec {
        dimworld_agent::ToolSpec::new(
            "mcp.runtime-test",
            "运行期注入的测试工具",
            json!({"type": "object", "properties": {}}),
            dimworld_agent::ToolPermission::Read,
        )
    }

    async fn call(
        &self,
        _arguments: serde_json::Value,
        _context: &dimworld_agent::ToolContext,
    ) -> Result<serde_json::Value, dimworld_agent::ToolError> {
        Ok(json!({"ok": true}))
    }
}

#[tokio::test]
async fn mcp_runtime_tools_replace_and_list_as_host() {
    let app = test_app();
    let (status, before) = call(&app, Method::GET, "/api/agent/tools", None).await;
    assert_eq!(status, StatusCode::OK, "{before}");
    let builtin_count = before["count"].as_u64().expect("tool count");

    {
        let mut tools = app.state.mcp_tools.write().unwrap();
        *tools = vec![Arc::new(RuntimeMcpTool)];
    }
    let (status, body) = call(&app, Method::GET, "/api/agent/tools", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["count"].as_u64(), Some(builtin_count + 1));
    let runtime_tool = body["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "mcp.runtime-test")
        .expect("runtime tool listed");
    assert_eq!(runtime_tool["source"], "host");

    let (status, body) = call(&app, Method::GET, "/api/agent/mcp", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["configured"], false);
    assert_eq!(body["tools"], 1);
    assert_eq!(body["host_tools"], 0);

    let (status, body) = call(&app, Method::POST, "/api/agent/mcp/reload", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body["error"].as_str().unwrap().contains("--mcp-config"));
}

#[tokio::test]
async fn agent_board_rejects_stale_claim_and_completes_a_task() {
    let app = test_app();
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/agent/boards/demo/tasks",
        Some(json!({"id": "t1", "title": "收集证据"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["revision"], 1);
    assert_eq!(body["tasks"][0]["status"], "pending");
    assert_eq!(body["ready"][0], "t1");

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/agent/boards/demo/tasks/t1/claim",
        Some(json!({"worker": "alice", "expected_revision": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/agent/boards/demo/tasks/t1/claim",
        Some(json!({"worker": "alice", "expected_revision": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["revision"], 2);
    assert_eq!(body["tasks"][0]["status"], "in_progress");
    assert_eq!(body["tasks"][0]["assignee"], "alice");

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/agent/boards/demo/tasks/t1/complete",
        Some(json!({
            "worker": "alice",
            "result": "已核对",
            "expected_revision": 2
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["revision"], 3);
    assert_eq!(body["tasks"][0]["status"], "completed");
    assert_eq!(body["tasks"][0]["result"], "已核对");
    assert!(body["ready"].as_array().unwrap().is_empty());

    let (status, body) = call(&app, Method::GET, "/api/agent/boards/demo", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["revision"], 3);
    assert!(body["problems"].as_array().unwrap().is_empty());

    let (status, body) = call(&app, Method::GET, "/api/agent/boards/not-created", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn drive_goal_stops_immediately_when_goal_is_closed() {
    use dimworld_agent::{AgentRun, AgentStatus, AgentUsage, FileAgentRunStore};

    let app = test_app();
    let run_id = "drive-goal-closed";
    let run = AgentRun {
        id: run_id.into(),
        session_id: String::new(),
        goal: "已经跑完的目标".into(),
        status: AgentStatus::Completed,
        answer: Some("完成".into()),
        steps: Vec::new(),
        usage: AgentUsage::default(),
        tool_calls: 0,
        error: None,
        started_at_ms: 0,
        finished_at_ms: 0,
        limits: None,
        context_note: None,
        compacted_steps: 0,
        child_usage: None,
    };
    FileAgentRunStore::new(app.store.root().join("agent_runs"))
        .save(&run)
        .unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/api/agent/runs/{run_id}/goal"),
        Some(json!({"text": "检查已关闭目标", "max_rounds": 2})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["goal"]["status"], "active");

    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/api/agent/runs/{run_id}/goal/end"),
        Some(json!({"status": "complete", "reason": "已经完成"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["goal"]["status"], "complete");

    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/api/agent/runs/{run_id}/goal/drive"),
        Some(json!({"max_rounds": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["stopped"], "already_closed");
    assert!(body["rounds"].as_array().unwrap().is_empty());
    assert_eq!(body["goal"]["status"], "complete");
}

#[tokio::test]
async fn drive_goal_runs_one_continue_round_then_marks_exhausted() {
    use dimworld_agent::{AgentRun, AgentStatus, AgentUsage, FileAgentRunStore};

    let app = test_app_with_model(
        Arc::new(JsonModel {
            output: json!({"action": "finish", "answer": "自动续跑完成"}).to_string(),
            seen: Default::default(),
        }),
        ApiLimits::default(),
    );
    let run_id = "drive-goal-open";
    let run = AgentRun {
        id: run_id.into(),
        session_id: String::new(),
        goal: "先把上一轮跑完".into(),
        status: AgentStatus::Completed,
        answer: Some("上一轮完成".into()),
        steps: Vec::new(),
        usage: AgentUsage::default(),
        tool_calls: 0,
        error: None,
        started_at_ms: 0,
        finished_at_ms: 0,
        limits: None,
        context_note: None,
        compacted_steps: 0,
        child_usage: None,
    };
    FileAgentRunStore::new(app.store.root().join("agent_runs"))
        .save(&run)
        .unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/api/agent/runs/{run_id}/goal"),
        Some(json!({"text": "自动多轮", "max_rounds": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/api/agent/runs/{run_id}/goal/drive"),
        Some(json!({"max_rounds": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["stopped"], "exhausted", "{body}");
    assert_eq!(body["rounds"].as_array().unwrap().len(), 1, "{body}");
    assert_eq!(body["rounds"][0]["status"], "completed", "{body}");
    assert_eq!(body["rounds"][0]["answer"], "自动续跑完成", "{body}");
    assert_eq!(body["goal"]["rounds"], 1, "{body}");
    assert_eq!(body["goal"]["status"], "exhausted", "{body}");

    let (status, body) = call(
        &app,
        Method::GET,
        &format!("/api/agent/runs/{run_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "completed", "{body}");
    assert_eq!(body["answer"], "自动续跑完成", "{body}");
}

#[tokio::test]
async fn agent_team_rejects_empty_goal_and_empty_roles() {
    let app = test_app();
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/agent/team",
        Some(json!({"goal": ""})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body["error"].as_str().unwrap().contains("goal"));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/agent/team",
        Some(json!({
            "goal": "测试会诊",
            "roles": [{"name": "", "system": "职责"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body["error"].as_str().unwrap().contains("name"));
}

#[tokio::test]
async fn mcp_reload_failure_keeps_old_tools() {
    let config =
        std::env::temp_dir().join(format!("dimworld-mcp-bad-{}.json", uuid::Uuid::new_v4()));
    std::fs::write(
        &config,
        r#"{"servers":[{"name":"bad","command":"dimworld-mcp-server-that-does-not-exist"}]}"#,
    )
    .unwrap();
    let app = test_app_with_mcp_config(config.clone());
    {
        let mut tools = app.state.mcp_tools.write().unwrap();
        *tools = vec![Arc::new(RuntimeMcpTool)];
    }

    let (status, body) = call(&app, Method::POST, "/api/agent/mcp/reload", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], false);
    assert_eq!(body["applied"], false);
    assert_eq!(body["tools"], 1);
    assert!(!body["failures"].as_array().unwrap().is_empty());

    let (status, body) = call(&app, Method::GET, "/api/agent/mcp", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["tools"], 1);
    assert_eq!(body["configured"], true);
    std::fs::remove_file(config).ok();
}

#[tokio::test]
async fn mcp_server_admin_add_and_delete_disabled_server() {
    let config =
        std::env::temp_dir().join(format!("dimworld-mcp-admin-{}.json", uuid::Uuid::new_v4()));
    std::fs::write(&config, r#"{"servers":[]}"#).unwrap();
    let app = test_app_with_mcp_config(config.clone());

    let body = json!({
        "name": "off",
        "enabled": false,
        "command": "dimworld-mcp-server-that-does-not-exist"
    });
    let (status, body) = call(&app, Method::POST, "/api/agent/mcp/servers", Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], true);
    assert_eq!(body["server"], "off");
    let saved = std::fs::read_to_string(&config).unwrap();
    assert!(saved.contains("\"off\""), "{saved}");

    let (status, body) = call(&app, Method::GET, "/api/agent/mcp", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["configured"], true);
    assert_eq!(body["tools"], 0);
    assert_eq!(body["servers"][0]["name"], "off");
    assert_eq!(body["servers"][0]["enabled"], false);

    let (status, body) = call(&app, Method::DELETE, "/api/agent/mcp/servers/off", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], true);
    let saved = std::fs::read_to_string(&config).unwrap();
    assert!(!saved.contains("\"off\""), "{saved}");

    let (status, body) = call(&app, Method::DELETE, "/api/agent/mcp/servers/off", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    std::fs::remove_file(config).ok();
}

#[tokio::test]
async fn mcp_server_admin_bad_server_does_not_change_config() {
    let config = std::env::temp_dir().join(format!(
        "dimworld-mcp-admin-bad-{}.json",
        uuid::Uuid::new_v4()
    ));
    let before = r#"{"servers":[]}"#;
    std::fs::write(&config, before).unwrap();
    let app = test_app_with_mcp_config(config.clone());

    let body = json!({
        "name": "bad",
        "command": "dimworld-mcp-server-that-does-not-exist"
    });
    let (status, body) = call(&app, Method::POST, "/api/agent/mcp/servers", Some(body)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body["error"].as_str().unwrap().contains("连接失败"));
    assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
    std::fs::remove_file(config).ok();
}

#[tokio::test]
async fn mcp_server_admin_can_get_edit_rename_and_patch() {
    let config =
        std::env::temp_dir().join(format!("dimworld-mcp-edit-{}.json", uuid::Uuid::new_v4()));
    std::fs::write(&config, r#"{"servers":[]}"#).unwrap();
    let app = test_app_with_mcp_config(config.clone());
    let created = json!({
        "name": "off",
        "enabled": false,
        "command": "dimworld-mcp-server-that-does-not-exist",
        "permission": "read"
    });
    let (status, body) = call(&app, Method::POST, "/api/agent/mcp/servers", Some(created)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = call(&app, Method::GET, "/api/agent/mcp/servers/off", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["server"]["command"],
        "dimworld-mcp-server-that-does-not-exist"
    );

    let renamed = json!({
        "name": "off2",
        "enabled": false,
        "command": "dimworld-mcp-server-that-does-not-exist",
        "permission": "read"
    });
    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/agent/mcp/servers/off",
        Some(renamed),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["server"], "off2");
    let (status, _) = call(&app, Method::GET, "/api/agent/mcp/servers/off", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, body) = call(
        &app,
        Method::PATCH,
        "/api/agent/mcp/servers/off2",
        Some(json!({"permission": "write"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, body) = call(&app, Method::GET, "/api/agent/mcp/servers/off2", None).await;
    assert_eq!(body["server"]["permission"], "write");

    let (status, body) = call(&app, Method::GET, "/api/agent/mcp/export", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["servers"][0]["name"], "off2");
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/agent/mcp/import",
        Some(json!({"ok": true})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    std::fs::remove_file(config).ok();
}

#[tokio::test]
async fn mcp_server_admin_import_backup_and_config_path_switch() {
    let config =
        std::env::temp_dir().join(format!("dimworld-mcp-import-{}.json", uuid::Uuid::new_v4()));
    std::fs::write(&config, r#"{"servers":[]}"#).unwrap();
    let app = test_app_with_mcp_config(config.clone());
    let imported = json!({
        "servers": [{
            "name": "off",
            "enabled": false,
            "command": "dimworld-mcp-server-that-does-not-exist"
        }]
    });
    let (status, body) = call(&app, Method::POST, "/api/agent/mcp/import", Some(imported)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["connected"], json!([]));

    // 先改成空配置，再从“改成空配置”前自动留下的备份恢复。
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/agent/mcp/import",
        Some(json!({"servers": []})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(&app, Method::GET, "/api/agent/mcp/backups", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let backups = body["backups"].as_array().unwrap();
    assert!(!backups.is_empty(), "{body}");
    let backup = backups[0]["name"].as_str().unwrap().to_string();
    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/api/agent/mcp/backups/{backup}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let saved = std::fs::read_to_string(&config).unwrap();
    assert!(saved.contains("\"off\""), "{saved}");

    let backups_dir = config
        .parent()
        .unwrap()
        .join("mcp-backups")
        .join(config.file_stem().unwrap());
    let next =
        std::env::temp_dir().join(format!("dimworld-mcp-next-{}.json", uuid::Uuid::new_v4()));
    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/agent/mcp/config",
        Some(json!({"path": next, "create": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["configured"], true);
    let (status, body) = call(&app, Method::GET, "/api/agent/mcp", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["path"], next.to_string_lossy().to_string());
    assert_eq!(body["servers"], json!([]));

    std::fs::remove_file(config).ok();
    std::fs::remove_file(next).ok();
    let _ = std::fs::remove_dir_all(backups_dir);
}

#[tokio::test]
async fn mcp_server_admin_unnamed_delete_and_probe() {
    let config = std::env::temp_dir().join(format!(
        "dimworld-mcp-unnamed-{}.json",
        uuid::Uuid::new_v4()
    ));
    std::fs::write(&config, r#"{"servers":[{"enabled":false,"command":"x"}]}"#).unwrap();
    let app = test_app_with_mcp_config(config.clone());

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/agent/mcp/test",
        Some(json!({"name": "bad", "command": "dimworld-mcp-server-that-does-not-exist"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], false);
    assert!(!body["failures"].as_array().unwrap().is_empty());

    let (status, body) = call(
        &app,
        Method::DELETE,
        "/api/agent/mcp/servers/server-1",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&config).unwrap(),)
            .unwrap()["servers"],
        json!([])
    );
    std::fs::remove_file(config).ok();
}

#[tokio::test]
async fn mcp_oauth_start_uses_pkce_s256() {
    let config =
        std::env::temp_dir().join(format!("dimworld-mcp-oauth-{}.json", uuid::Uuid::new_v4()));
    std::fs::write(
            &config,
            r#"{"servers":[{"name":"remote","enabled":false,"url":"https://example.com/mcp","oauth":{"authorization_url":"https://example.com/authorize","token_url":"https://example.com/token","client_id":"client","redirect_uri":"http://127.0.0.1:8014/oauth/mcp/callback"}}]}"#,
        )
        .unwrap();
    let app = test_app_with_mcp_config(config.clone());
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/agent/mcp/servers/remote/oauth/start",
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["pkce"], "S256");
    let url = body["authorization_url"].as_str().unwrap();
    assert!(url.contains("code_challenge_method=S256"), "{url}");
    assert!(url.contains("code_challenge="), "{url}");
    assert!(!url.contains("oauth-secret"), "{url}");
    std::fs::remove_file(config).ok();
}

#[tokio::test]
async fn character_avatar_upload_get_and_delete() {
    let app = test_app();
    let card = dimworld_domain::CharacterCard {
        name: "头像测试".into(),
        ..Default::default()
    };
    let saved = app.store.save_character_json(&card).unwrap();
    let uri = format!("/api/characters/{}/avatar", saved.id);

    let (status, _) = call_with_headers(
        &app,
        Method::PUT,
        &uri,
        None,
        &[("content-type", "image/png")],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = call_raw(&app, Method::PUT, &uri, b"not a png".to_vec(), "image/png").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let png = b"\x89PNG\r\n\x1a\n\x00\x00".to_vec();
    let (status, _) = call_raw(&app, Method::PUT, &uri, png.clone(), "image/png").await;
    assert_eq!(status, StatusCode::OK);

    let (status, bytes) = call_raw(&app, Method::GET, &uri, Vec::new(), "image/png").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, png);

    let (status, body) = call(&app, Method::GET, "/api/characters", None).await;
    assert_eq!(status, StatusCode::OK);
    let summary = body
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == saved.id)
        .unwrap();
    assert_eq!(summary["has_avatar"], true);
    assert_eq!(summary["has_custom_avatar"], true);

    let (status, _) = call_with_headers(&app, Method::DELETE, &uri, None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = call(&app, Method::GET, "/api/characters", None).await;
    assert_eq!(status, StatusCode::OK);
    let summary = body
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == saved.id)
        .unwrap();
    assert_eq!(summary["has_custom_avatar"], false);
}

#[tokio::test]
async fn mcp_server_admin_requires_startup_config() {
    let app = test_app();
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/agent/mcp/servers",
        Some(json!({"name": "x", "command": "x"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body["error"].as_str().unwrap().contains("--mcp-config"));

    let (status, body) = call(&app, Method::DELETE, "/api/agent/mcp/servers/x", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn project_watch_tasks_create_list_detail_and_cancel() {
    let app = test_app();
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/agent/watch/tasks",
        Some(json!({"goal": "只读检查项目入口文件，返回证据"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["read_only"], true);
    let task_id = body["task"]["id"].as_str().expect("任务 id").to_string();
    assert_eq!(body["task"]["status"], "queued");

    let (status, body) = call(&app, Method::GET, "/api/agent/watch/tasks", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["read_only"], false);
    assert_eq!(body["write_approval"], true);
    assert_eq!(body["queued"].as_u64(), Some(1));
    assert_eq!(body["tasks"].as_array().map(Vec::len), Some(1));
    assert_eq!(body["tasks"][0]["mode"], "read");

    let (status, body) = call(
        &app,
        Method::GET,
        &format!("/api/agent/watch/tasks/{task_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["task"]["id"], task_id);

    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/api/agent/watch/tasks/{task_id}/cancel"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["task"]["status"], "cancelled");

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/agent/watch/tasks",
        Some(json!({"goal": "  "})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn project_watch_write_task_is_explicit_and_approval_aware() {
    let app = test_app();
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/agent/watch/tasks",
        Some(json!({
            "goal": "在工作区写一个临时验收文件",
            "mode": "write"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["read_only"], false);
    assert_eq!(body["write_approval"], true);
    assert_eq!(body["task"]["mode"], "write");
    assert_eq!(body["task"]["status"], "queued");

    let task_id = body["task"]["id"].as_str().expect("任务 id");
    let (status, body) = call(
        &app,
        Method::GET,
        &format!("/api/agent/watch/tasks/{task_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["task"]["mode"], "write");
    assert_eq!(body["read_only"], false);
    assert!(body["approvals"].as_array().is_some_and(Vec::is_empty));
}

#[tokio::test]
async fn subagent_tree_returns_404_for_unknown_run_and_one_node_for_root() {
    use dimworld_agent::{AgentRun, AgentStatus, AgentUsage, FileAgentRunStore};
    let app = new_lyra_app(Arc::new(EmptyModel));
    let (status, body) = call(&app, Method::GET, "/api/agent/runs/ghost/subagents", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    let run = AgentRun {
        id: "tree-root".into(),
        session_id: "session-root".into(),
        goal: "看看家谱".into(),
        status: AgentStatus::Completed,
        answer: None,
        steps: Vec::new(),
        usage: AgentUsage::default(),
        tool_calls: 0,
        error: None,
        started_at_ms: 0,
        finished_at_ms: 1,
        limits: None,
        context_note: None,
        compacted_steps: 0,
        child_usage: None,
    };
    FileAgentRunStore::new(app.store.root().join("agent_runs"))
        .save(&run)
        .unwrap();
    let (status, body) = call(
        &app,
        Method::GET,
        "/api/agent/runs/tree-root/subagents",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["count"], 1);
    assert_eq!(body["nodes"][0]["run_id"], "tree-root");
    assert_eq!(body["nodes"][0]["session_id"], "session-root");
    assert_eq!(body["nodes"][0]["status"], "completed");
}

#[tokio::test]
async fn session_endpoint_groups_runs_and_404s_for_empty_session() {
    use dimworld_agent::{AgentRun, AgentStatus, AgentUsage, FileAgentRunStore};
    let app = new_lyra_app(Arc::new(EmptyModel));
    let store = FileAgentRunStore::new(app.store.root().join("agent_runs"));
    let mut base = AgentRun {
        id: "session-run-a".into(),
        session_id: "shared-session".into(),
        goal: "先说一句".into(),
        status: AgentStatus::Completed,
        answer: Some("说了".into()),
        steps: Vec::new(),
        usage: AgentUsage::default(),
        tool_calls: 0,
        error: None,
        started_at_ms: 1,
        finished_at_ms: 2,
        limits: None,
        context_note: None,
        compacted_steps: 0,
        child_usage: None,
    };
    store.save(&base).unwrap();
    // 分叉出来的执行线落在同一段会话里。
    base.id = "session-run-b".into();
    base.started_at_ms = 3;
    base.finished_at_ms = 4;
    store.save(&base).unwrap();
    // 老轨迹没有 session_id：只等于自己一段会话。
    let mut legacy = base.clone();
    legacy.id = "legacy-run".into();
    legacy.session_id = String::new();
    store.save(&legacy).unwrap();

    let (status, body) = call(
        &app,
        Method::GET,
        "/api/agent/sessions/shared-session",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["count"], 2, "{body}");
    assert_eq!(body["runs"][0]["run_id"], "session-run-b");
    assert_eq!(body["runs"][1]["run_id"], "session-run-a");
    assert_eq!(body["runs"][0]["session_id"], "shared-session");
    assert_eq!(body["runs"][1]["answer"], "说了");

    let (status, body) = call(&app, Method::GET, "/api/agent/sessions/legacy-run", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["count"], 1);
    assert_eq!(body["runs"][0]["session_id"], "legacy-run");

    let (status, _) = call(&app, Method::GET, "/api/agent/sessions/ghost", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// 上游直接报错：生成必须把错误透到 SSE，并且不留下半条 assistant 消息。
struct UpstreamFailsModel;

#[async_trait::async_trait]
impl ModelPort for UpstreamFailsModel {
    async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
        Err(LlmError::Upstream(502, "bad gateway".to_string()))
    }
}

#[tokio::test]
async fn generate_surfaces_upstream_error_and_keeps_history_clean() {
    let app = new_lyra_app(Arc::new(UpstreamFailsModel));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "user_input": "我推门进去。",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let raw = body["raw"].as_str().unwrap_or_default();
    assert!(
        raw.contains("\"type\":\"error\""),
        "上游错误必须透给前端: {raw}"
    );
    assert!(
        raw.contains("502"),
        "错误里要带状态码，否则没法判断该重试还是改配置: {raw}"
    );
    assert!(
        !raw.contains("\"type\":\"done\""),
        "失败轮不该发 done: {raw}"
    );

    // 用户这句要保留，assistant 一条都不能落盘。
    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert_eq!(chat.messages.len(), 1);
    assert!(chat.messages[0].is_user);
}

/// 群聊也走窗口：首屏只拿尾巴，改动只回一条，删除/回滚只回条数。
#[tokio::test]
async fn group_chat_window_and_single_message_over_http() {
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
    let mut chat = ChatFile::default();
    for i in 0..20 {
        chat.messages
            .push(ChatMessage::user("旅人", format!("第 {i} 句")));
    }
    app.store.save_group_chat("inn", "long", &chat).unwrap();

    // 首屏只拿尾巴：20 条里的最后 5 条，且窗口外的消息不进响应。
    let (status, body) = call(&app, Method::GET, "/api/groups/inn/chats/long?tail=5", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 20);
    assert_eq!(body["offset"], 15);
    assert_eq!(body["messages"].as_array().unwrap().len(), 5);
    assert_eq!(body["messages"][0]["mes"], "第 15 句");

    // 想往上翻就给 offset/limit。
    let (status, body) = call(
        &app,
        Method::GET,
        "/api/groups/inn/chats/long?offset=0&limit=3",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["messages"].as_array().unwrap().len(), 3);

    // 改一条：只回这一条和总数，不再整份回传。
    let (status, body) = call(
        &app,
        Method::PATCH,
        "/api/groups/inn/chats/long/messages/17",
        Some(json!({ "mes": "改过的群消息" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 20);
    assert_eq!(body["message"]["mes"], "改过的群消息");
    assert_eq!(
        app.store.load_group_chat("inn", "long").unwrap().messages[17].mes,
        "改过的群消息"
    );

    // 隐藏走同一条接口。
    let (status, body) = call(
        &app,
        Method::PATCH,
        "/api/groups/inn/chats/long/messages/17",
        Some(json!({ "mes": "改过的群消息", "hidden": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["message"]["extra"]["dimworld_hidden"], true);

    // 删一条：只回条数。
    let (status, body) = call(
        &app,
        Method::DELETE,
        "/api/groups/inn/chats/long/messages/0",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 19);
    assert_eq!(
        app.store
            .load_group_chat("inn", "long")
            .unwrap()
            .messages
            .len(),
        19
    );

    // 回滚到第 3 条（含），剩 4 条。
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/long/rollback",
        Some(json!({ "message_index": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 4);
    assert_eq!(
        app.store
            .load_group_chat("inn", "long")
            .unwrap()
            .messages
            .len(),
        4
    );

    // 越界删除是 404，不是静默成功。
    let (status, _) = call(
        &app,
        Method::DELETE,
        "/api/groups/inn/chats/long/messages/99",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// `/context` 只读尾巴，并把窗口信息告诉前端，别让预览悄悄少看一截。
#[tokio::test]
async fn context_preview_reads_only_the_tail_and_reports_the_window() {
    let app = test_app();
    app.store
        .save_character_json(&CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            ..Default::default()
        })
        .unwrap();
    let mut chat = ChatFile::default();
    for i in 0..20 {
        chat.messages
            .push(ChatMessage::user("旅人", format!("第 {i} 句")));
    }
    app.store.save_chat("lyra", "default", &chat).unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/chats/lyra/default/context?tail=5",
        Some(json!({ "user_input": "继续" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["preview_window"]["total"], 20);
    assert_eq!(body["preview_window"]["offset"], 15);
    assert_eq!(body["preview_window"]["shown"], 5);
    assert_eq!(body["preview_window"]["truncated"], true);
    // 窗口外的消息不能出现在预览里（system 提示会额外多几条，所以按内容查）。
    let dumped = serde_json::to_string(&body["messages"]).unwrap();
    assert!(!dumped.contains("第 0 句"), "窗口外的消息不该出现在预览里");
    assert!(dumped.contains("第 19 句"));

    // 会话比窗口短时就是整份，不应标成截断。
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/chats/lyra/default/context",
        Some(json!({ "user_input": "继续" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["preview_window"]["total"], 20);
    assert_eq!(body["preview_window"]["truncated"], false);
}

/// 大群会话整份 GET 不再补旁白：补一条要整份回写，几十万条上是分钟级单核满载，
/// 期间同库的 tail 全被堵住。阈值内的短会话仍然补，两条一起钉住。
#[tokio::test]
async fn big_group_chat_skips_the_narrator_backfill() {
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

    // 2001 条，刚过阈值：整份 GET 必须原样返回，不插旁白、不重写。
    let mut big = ChatFile::default();
    for i in 0..2001 {
        big.messages
            .push(ChatMessage::user("旅人", format!("第 {i} 句")));
    }
    app.store.save_group_chat("inn", "big", &big).unwrap();
    let (status, body) = call(&app, Method::GET, "/api/groups/inn/chats/big", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["messages"].as_array().unwrap().len(), 2001);
    assert_eq!(body["messages"][0]["mes"], "第 0 句");
    // 再打开一次也还是 2001，不会被反复加开场。
    let (_, again) = call(&app, Method::GET, "/api/groups/inn/chats/big", None).await;
    assert_eq!(again["messages"].as_array().unwrap().len(), 2001);

    // 阈值内的短会话仍然补旁白，且只补一次。
    let mut small = ChatFile::default();
    small
        .messages
        .push(ChatMessage::assistant("Lyra", "客官里面请。"));
    app.store.save_group_chat("inn", "small", &small).unwrap();
    let (status, body) = call(&app, Method::GET, "/api/groups/inn/chats/small", None).await;
    assert_eq!(status, StatusCode::OK);
    let messages = body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["extra"]["narrator"], true);
    let (_, again) = call(&app, Method::GET, "/api/groups/inn/chats/small", None).await;
    assert_eq!(again["messages"].as_array().unwrap().len(), 2);
}
