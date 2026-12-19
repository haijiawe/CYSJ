use super::part1c::*;
use super::*;

#[tokio::test]
async fn auto_update_state_supports_group_chats() {
    let app = new_lyra_app(Arc::new(JsonModel {
        output: json!({
            "scene": {
                "day": 4,
                "time_of_day": "夜里",
                "location": "旅店二楼",
                "present": ["lyra"],
                "recent_events": ["走廊尽头传来脚步声"],
                "notes": ""
            },
            "beliefs": []
        })
        .to_string(),
        seen: Default::default(),
    }));
    app.store
        .save_group(&dimworld_domain::Group {
            id: "inn".into(),
            name: "旅店".into(),
            members: vec!["lyra".into()],
            ..Default::default()
        })
        .unwrap();
    app.store
        .save_group_chat(
            "inn",
            "night",
            &dimworld_domain::ChatFile {
                messages: vec![dimworld_domain::ChatMessage::user("user", "楼上有人吗？")],
                ..Default::default()
            },
        )
        .unwrap();

    scene::auto_update_state(&app.state, scene::ChatTarget::Group("inn".into()), "night")
        .await
        .unwrap();

    let chat = app.store.load_group_chat("inn", "night").unwrap();
    assert_eq!(chat.scene_state().unwrap().location, "旅店二楼");
    assert_eq!(chat.messages.len(), 1);
}

#[tokio::test]
async fn state_extract_rejects_non_json_without_saving() {
    let app = new_lyra_app(Arc::new(JsonModel {
        output: "这不是 JSON".into(),
        seen: Default::default(),
    }));
    seed_chat(
        &app,
        vec![dimworld_domain::ChatMessage::user("user", "我走进旅店。")],
    );
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/chats/lyra/default/state/extract",
        Some(json!({ "limit": 10 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert!(chat.scene_state().is_none());
    assert!(chat.actor_beliefs().is_empty());
}

#[tokio::test]
async fn generate_normal_streams_reply_and_persists_both_messages() {
    let app = new_lyra_app(Arc::new(JsonModel {
        output: "风从北边来。".into(),
        seen: Default::default(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "user_input": "  你好  ",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let raw = body["raw"].as_str().unwrap_or_default();
    assert!(raw.contains("\"type\":\"delta\""), "{raw}");
    assert!(raw.contains("风从北边来。"), "{raw}");
    assert!(raw.contains("\"type\":\"done\""), "{raw}");

    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert_eq!(chat.messages.len(), 2);
    assert!(chat.messages[0].is_user);
    assert_eq!(chat.messages[0].active_text(), "你好");
    assert!(!chat.messages[1].is_user);
    assert_eq!(chat.messages[1].active_text(), "风从北边来。");
}

#[tokio::test]
async fn generate_normal_runs_single_director_without_creating_cast() {
    let systems = Arc::new(std::sync::Mutex::new(Vec::new()));
    let users = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = test_app_with_director(
        Arc::new(PromptRecordingModel {
            outputs: vec![
                json!({
                    "action": "add_event",
                    "payload": {
                        "event": "门外传来两短一长的敲门声",
                        "observable": "门板被敲了三下，掌柜抬头看向门口"
                    }
                })
                .to_string(),
                "我听见门外有人敲了三下。".into(),
            ],
            systems: systems.clone(),
            users: users.clone(),
        }),
        "full",
    );
    app.store
        .save_character_json(&dimworld_domain::CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            ..Default::default()
        })
        .unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "user_input": "今晚还做生意吗？",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let systems = systems.lock().unwrap();
    assert_eq!(systems.len(), 2, "单聊导演应先跑一次，再跑角色回复");
    assert!(
        systems[0].contains("禁止使用 add_character"),
        "单聊导演提示词必须禁用加人"
    );
    assert!(
        systems[1].contains("[当前舞台]") && systems[1].contains("门外传来两短一长的敲门声"),
        "舞台注必须进入角色系统提示词"
    );
    drop(systems);

    let users = users.lock().unwrap();
    assert_eq!(users.len(), 2);
    assert!(
        users[0].contains("\"recent\"")
            && users[0].contains("\"who\": \"玩家\"")
            && users[0].contains("今晚还做生意吗？"),
        "导演应先看到这一轮玩家消息，再决定舞台动作"
    );
    assert!(
        users[0].contains("\"scene\": \"未标注\""),
        "单聊没有场景时不能把角色名写进 scene"
    );
    drop(users);

    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert_eq!(chat.messages.len(), 2);
    assert_eq!(chat.messages[1].active_text(), "我听见门外有人敲了三下。");
    let director = &chat.header["chat_metadata"]["dimworld_director"];
    assert_eq!(director["events"][0], "门外传来两短一长的敲门声");
    assert_eq!(director["last_actions"][0], "add_event");
    assert_eq!(director["turns_in_scene"], 1);
    assert_eq!(director["scene"], "未标注");
    assert!(
        app.store.load_group("single:lyra:default").is_err(),
        "单聊导演不能凭空创建群"
    );
}

#[tokio::test]
async fn generate_normal_drops_single_director_add_character() {
    let app = test_app_with_director(
        Arc::new(JsonModel {
            output: json!({
                "action": "add_character",
                "payload": {
                    "name": "门外来客",
                    "surface_role": "陌生人"
                }
            })
            .to_string(),
            seen: Default::default(),
        }),
        "full",
    );
    app.store
        .save_character_json(&dimworld_domain::CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            ..Default::default()
        })
        .unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "user_input": "有人吗？",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let chat = app.store.load_chat("lyra", "default").unwrap();
    let director = &chat.header["chat_metadata"]["dimworld_director"];
    assert_eq!(director["last_actions"][0], "add_event");
    assert!(
        director["events"][0]
            .as_str()
            .unwrap_or_default()
            .contains("门外来客"),
        "单聊把 add_character 降级成可观察事件，而不是丢掉"
    );
    assert_eq!(
        director["runtime_characters"].as_array().unwrap().len(),
        0,
        "单聊不能保留无法发言的运行时来客"
    );
    assert_eq!(
        app.store.list_characters().unwrap().len(),
        1,
        "单聊导演不能创建角色卡"
    );
}

#[tokio::test]
async fn generate_regenerate_appends_swipe_and_keeps_previous_text() {
    let app = new_lyra_app(Arc::new(JsonModel {
        output: "新回复".into(),
        seen: Default::default(),
    }));
    seed_chat(
        &app,
        vec![
            dimworld_domain::ChatMessage::user("你", "旧提问"),
            dimworld_domain::ChatMessage::assistant("Lyra", "旧回复"),
        ],
    );

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "mode": "regenerate",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert_eq!(chat.messages.len(), 2, "重生成不该新增消息");
    let reply = &chat.messages[1];
    assert_eq!(
        reply.swipes,
        vec!["旧回复".to_string(), "新回复".to_string()]
    );
    assert_eq!(reply.swipe_id, 1);
    assert_eq!(reply.active_text(), "新回复");
}

#[tokio::test]
async fn generate_continue_merges_into_last_assistant_message() {
    let app = new_lyra_app(Arc::new(JsonModel {
        output: "后半".into(),
        seen: Default::default(),
    }));
    seed_chat(
        &app,
        vec![
            dimworld_domain::ChatMessage::user("你", "旧提问"),
            dimworld_domain::ChatMessage::assistant("Lyra", "前半"),
        ],
    );

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "mode": "continue",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert_eq!(chat.messages.len(), 2);
    assert_eq!(chat.messages[1].active_text(), "前半后半");
}

#[tokio::test]
async fn generate_continue_does_not_duplicate_tail_message() {
    let app = new_lyra_app(Arc::new(JsonModel {
        output: "后半".into(),
        seen: Default::default(),
    }));
    // 先把 story_day 补齐：否则 persist 会走「整份保存」分支，盖住追加路径。
    let mut messages = vec![
        dimworld_domain::ChatMessage::user("你", "旧提问"),
        dimworld_domain::ChatMessage::assistant("Lyra", "前半"),
    ];
    dimworld_core::story_time::stamp_story_days(&mut messages);
    seed_chat(&app, messages);

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "mode": "continue",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert_eq!(chat.messages.len(), 2, "继续不该多出一条消息");
    assert_eq!(chat.messages[1].active_text(), "前半后半");
}

#[tokio::test]
async fn generate_regenerate_does_not_duplicate_tail_message() {
    let app = new_lyra_app(Arc::new(JsonModel {
        output: "新回复".into(),
        seen: Default::default(),
    }));
    let mut messages = vec![
        dimworld_domain::ChatMessage::user("你", "旧提问"),
        dimworld_domain::ChatMessage::assistant("Lyra", "旧回复"),
    ];
    dimworld_core::story_time::stamp_story_days(&mut messages);
    seed_chat(&app, messages);

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "mode": "regenerate",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert_eq!(chat.messages.len(), 2, "重生成不该多出一条消息");
    assert_eq!(chat.messages[1].active_text(), "新回复");
}

#[tokio::test]
async fn generate_reports_upstream_failure_after_user_message_is_saved() {
    let app = new_lyra_app(Arc::new(FailingModel));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "user_input": "在吗",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let raw = body["raw"].as_str().unwrap_or_default();
    assert!(raw.contains("\"type\":\"error\""), "{raw}");
    assert!(raw.contains("上游炸了"), "{raw}");

    // 用户输入在开流前落盘：上游挂掉只丢回复，不丢输入。
    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert_eq!(chat.messages.len(), 1);
    assert!(chat.messages[0].is_user);
    assert_eq!(chat.messages[0].active_text(), "在吗");
}

#[tokio::test]
async fn generate_keeps_reasoning_out_of_message_text() {
    let app = new_lyra_app(Arc::new(ReasoningModel));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "user_input": "说说看",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let raw = body["raw"].as_str().unwrap_or_default();
    assert!(raw.contains("\"type\":\"reasoning\""), "{raw}");
    assert!(raw.contains("\"type\":\"done\""), "{raw}");

    let chat = app.store.load_chat("lyra", "default").unwrap();
    let reply = &chat.messages[1];
    assert_eq!(reply.active_text(), "那就这样。");
    assert_eq!(reply.reasoning(), Some("先想想"));
}

#[tokio::test]
async fn generate_rejects_reasoning_only_reply_without_saving_it() {
    let app = new_lyra_app(Arc::new(ReasoningOnlyModel));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "user_input": "说说看",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let raw = body["raw"].as_str().unwrap_or_default();
    assert!(raw.contains("\"type\":\"error\""), "{raw}");
    assert!(raw.contains("没有正文"), "{raw}");
    assert!(!raw.contains("\"type\":\"done\""), "{raw}");

    // 用户输入保留，空回复不落盘。
    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert_eq!(chat.messages.len(), 1);
    assert!(chat.messages[0].is_user);
}

#[tokio::test]
async fn generate_retries_once_when_first_reply_has_only_reasoning() {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let app = new_lyra_app(Arc::new(ReasoningThenContentModel {
        calls: calls.clone(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "user_input": "说说看",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    let raw = body["raw"].as_str().unwrap_or_default();
    assert!(raw.contains("这次有正文了。"), "{raw}");
    // 第一次尝试的 reasoning 也允许即时下发；失败后重试的 reasoning 继续追加。
    assert!(raw.contains("第一次只想了很久。"), "{raw}");
    assert!(raw.contains("第二次想清楚了。"), "{raw}");

    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert_eq!(chat.messages.len(), 2);
    assert_eq!(chat.messages[1].active_text(), "这次有正文了。");
}

/// 计次模型：生成一次、抽取一次，用调用次数证明后台任务真的跑了。
struct CountingModel {
    calls: Arc<std::sync::atomic::AtomicUsize>,
    output: String,
}

#[async_trait::async_trait]
impl ModelPort for CountingModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        if is_mind_self_edit(&request) {
            return Ok(mind_self_edit_stream());
        }
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
            ChatDelta::Content(self.output.clone()),
        )])))
    }
}

/// 断开连接后，流被 drop 时把旗子立起来。
struct DropFlag(Arc<std::sync::atomic::AtomicBool>);

impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// 每 20ms 吐一个字，永不结束：客户端一走，任务必须自己收摊。
struct DripModel {
    dropped: Arc<std::sync::atomic::AtomicBool>,
}

#[async_trait::async_trait]
impl ModelPort for DripModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        if is_mind_self_edit(&request) {
            return Ok(mind_self_edit_stream());
        }
        let guard = DropFlag(self.dropped.clone());
        let stream = futures_util::stream::unfold((guard, 0usize), |(guard, i)| async move {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            Some((Ok(ChatDelta::Content(format!("{i}"))), (guard, i + 1)))
        });
        Ok(ChatStream::new(stream))
    }
}

#[tokio::test]
async fn generate_records_sticky_world_info_into_chat_header() {
    let app = new_lyra_app(Arc::new(JsonModel {
        output: "灯芯还够三夜。".into(),
        seen: Default::default(),
    }));
    let mut entries = std::collections::BTreeMap::new();
    entries.insert(
        "0".to_string(),
        dimworld_domain::WorldInfoEntry {
            uid: 1,
            key: vec!["灯".into()],
            content: "灯塔的灯油只剩三夜。".into(),
            sticky: 3,
            ..Default::default()
        },
    );
    app.store
        .save_world(
            "lighthouse",
            &dimworld_domain::WorldInfoBook {
                entries,
                ..Default::default()
            },
        )
        .unwrap();
    app.store
        .save_actor(&dimworld_domain::ActorProfile {
            id: "lyra".into(),
            world_id: Some("lighthouse".into()),
            ..Default::default()
        })
        .unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "user_input": "灯还亮着吗",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert!(
        chat.timed_world_info().sticky.contains_key(&1),
        "sticky 没有写进 header: {:?}",
        chat.timed_world_info()
    );
}

#[tokio::test]
async fn generate_runs_auto_extract_in_background_without_touching_the_chat() {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let app = new_lyra_app(Arc::new(CountingModel {
        calls: calls.clone(),
        output: "风小了。".into(),
    }));
    app.store
        .save_actor(&dimworld_domain::ActorProfile {
            id: "lyra".into(),
            memory_policy: dimworld_domain::ActorMemoryPolicy {
                auto_extract: true,
                ..Default::default()
            },
            ..Default::default()
        })
        .unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "user_input": "外面怎么样",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // 生成一次 + 后台抽取一次；抽取自己失败也只该 warn，不该回写聊天。
    let mut extracted = false;
    for _ in 0..100 {
        if calls.load(std::sync::atomic::Ordering::SeqCst) >= 2 {
            extracted = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(extracted, "自动抽取没有调用模型");

    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert_eq!(chat.messages.len(), 2, "后台抽取不该往聊天里写消息");
}

#[tokio::test]
async fn generate_stops_when_client_disconnects() {
    let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let app = new_lyra_app(Arc::new(DripModel {
        dropped: dropped.clone(),
    }));
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/generate")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "character_id": "lyra",
                        "chat_id": "default",
                        "user_input": "一直说下去",
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    // 拿到响应就撒手：body 被 drop，接收端消失，生成任务应当自行结束。
    drop(response);

    let mut stopped = false;
    for _ in 0..150 {
        if dropped.load(std::sync::atomic::Ordering::SeqCst) {
            stopped = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(stopped, "客户端断开后上游流没有被 drop");
}

#[tokio::test]
async fn memory_crud_and_scope_isolation_over_http() {
    let app = test_app();
    let global = json!({
        "scope": { "type": "global" },
        "subject": "user",
        "kind": "preference",
        "text": "用户偏好慢热。",
        "importance": 80,
        "confidence": 0.9,
        "visibility": "shared",
        "tags": ["preference"],
        "source": {}
    });
    let (status, body) = call(&app, Method::POST, "/api/memory", Some(global)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let id = body["record"]["id"].as_str().unwrap().to_string();
    assert_eq!(body["record"]["status"], "active");
    assert_eq!(body["record"]["audit"][0]["action"], "create");

    let (status, body) = call(&app, Method::GET, "/api/memory?scope_type=global", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["records"][0]["text"], "用户偏好慢热。");

    let member = json!({
        "scope": { "type": "group_member", "group_id": "night", "character_id": "lyra" },
        "subject": "character:rowan",
        "kind": "relationship",
        "text": "Lyra 欠 Rowan 一次。",
        "importance": 90,
        "confidence": 0.8,
        "visibility": "private",
        "tags": [],
        "source": {}
    });
    let (status, body) = call(&app, Method::POST, "/api/memory", Some(member)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = call(
            &app,
            Method::GET,
            "/api/memory?scope_type=group_member&group_id=night&character_id=lyra&subject=character%3Arowan",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["records"].as_array().unwrap().len(), 1);

    let (status, body) = call(
        &app,
        Method::GET,
        "/api/memory?scope_type=group&group_id=night",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["records"].as_array().unwrap().len(), 0);

    let (status, body) = call(
        &app,
        Method::PUT,
        &format!("/api/memory/{id}"),
        Some(json!({
            "scope": { "type": "global" },
            "subject": "user",
            "kind": "preference",
            "text": "用户偏好慢热，也喜欢雪。",
            "importance": 80,
            "confidence": 0.9,
            "visibility": "shared",
            "tags": [],
            "source": {}
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["record"]["text"], "用户偏好慢热，也喜欢雪。");
    assert_eq!(body["record"]["status"], "active");
    assert!(
        body["record"]["audit"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["action"] == "update")
    );

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/memory/archive",
        Some(json!({
            "scope": { "type": "global" },
            "id": id,
            "archived": true,
            "reason": "测试软归档"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["record"]["status"], "archived");
    assert_eq!(
        body["record"]["audit"].as_array().unwrap().last().unwrap()["action"],
        "archive"
    );
    let (status, body) = call(
        &app,
        Method::GET,
        "/api/memory?scope_type=global&status=archived",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["records"].as_array().unwrap().len(), 1);
    let (status, body) = call(
        &app,
        Method::GET,
        "/api/memory?scope_type=global&status=active",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["records"].as_array().unwrap().len(), 0);
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/memory/archive",
        Some(json!({
            "scope": { "type": "global" },
            "id": id,
            "archived": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["record"]["status"], "active");

    let (status, body) = call(
        &app,
        Method::DELETE,
        "/api/memory",
        Some(json!({ "scope": { "type": "global" }, "id": id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(&app, Method::GET, "/api/memory?scope_type=global", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["records"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn asr_uploads_webm_transcribes_and_removes_temp_file() {
    let seen = Arc::new(std::sync::Mutex::new((String::new(), Vec::new())));
    let app = test_app_with_transcription(Arc::new(FakeTranscription { seen: seen.clone() }));
    let payload = b"fake-webm-opus-bytes".to_vec();
    let (status, bytes) = call_raw(
        &app,
        Method::POST,
        "/api/asr?language=Chinese",
        payload.clone(),
        "audio/webm;codecs=opus",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["text"], "这是一段语音测试。");
    assert_eq!(body["language"], "Chinese");
    assert_eq!(body["bytes"].as_u64().unwrap(), payload.len() as u64);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.0, "webm", "content-type 应映射成 webm 临时文件");
    assert_eq!(seen.1, payload);
    let asr_dir = app.store.media_dir().join("asr");
    assert_eq!(
        std::fs::read_dir(asr_dir).unwrap().count(),
        0,
        "转写完成后必须删掉临时录音"
    );
}

#[tokio::test]
async fn asr_returns_503_without_transcription_service() {
    let app = test_app();
    let (status, bytes) = call_raw(
        &app,
        Method::POST,
        "/api/asr?language=Chinese",
        b"fake".to_vec(),
        "audio/webm",
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(body["error"].as_str().unwrap().contains("语音转写"));
}

#[tokio::test]
async fn memory_recall_filters_private_and_faction_then_purges() {
    let app = test_app();
    let create = |text: &str, visibility: &str, visible_to: Value| {
        json!({
            "scope": { "type": "global" },
            "kind": "fact",
            "text": text,
            "importance": 60,
            "confidence": 0.9,
            "visibility": visibility,
            "visible_to": visible_to,
            "tags": [],
            "source": {}
        })
    };
    let (status, shared) = call(
        &app,
        Method::POST,
        "/api/memory",
        Some(create("公开：北塔有灯。", "shared", json!([]))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{shared}");
    let (status, private) = call(
        &app,
        Method::POST,
        "/api/memory",
        Some(create(
            "私密：钥匙在第三级台阶。",
            "private",
            json!(["lyra"]),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{private}");
    let private_id = private["record"]["id"].as_str().unwrap().to_string();
    let (status, faction) = call(
        &app,
        Method::POST,
        "/api/memory",
        Some(create(
            "阵营：守夜人知道暗号。",
            "faction",
            json!(["night-watch"]),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{faction}");

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/memory/recall",
        Some(json!({
            "scope": { "type": "global" },
            "query": "钥匙",
            "actor_id": "lyra",
            "faction": "night-watch",
            "limit": 10
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let texts: Vec<&str> = body["hits"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|hit| hit["record"]["text"].as_str())
        .collect();
    assert!(texts.iter().any(|text| text.contains("公开")));
    assert!(texts.iter().any(|text| text.contains("私密")));
    assert!(texts.iter().any(|text| text.contains("阵营")));

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/memory/recall",
        Some(json!({
            "scope": { "type": "global" },
            "query": "钥匙",
            "actor_id": "rowan",
            "faction": "thieves",
            "limit": 10
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let texts: Vec<&str> = body["hits"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|hit| hit["record"]["text"].as_str())
        .collect();
    assert!(texts.iter().any(|text| text.contains("公开")));
    assert!(!texts.iter().any(|text| text.contains("私密")));
    assert!(!texts.iter().any(|text| text.contains("阵营")));

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/memory",
        Some(json!({
            "scope": { "type": "global" },
            "kind": "fact",
            "text": "公开：钥匙记录已被新记录覆盖。",
            "importance": 50,
            "confidence": 0.8,
            "visibility": "shared",
            "supersedes": [private_id.clone()],
            "tags": [],
            "source": {}
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/memory/purge",
        Some(json!({
            "scope": { "type": "global" },
            "id": private_id,
            "reason": "测试隐私删除"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(&app, Method::GET, "/api/memory?scope_type=global", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body["records"]
            .as_array()
            .unwrap()
            .iter()
            .all(|record| record["id"].as_str() != Some(private_id.as_str()))
    );
    assert!(
        body["records"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|record| record["text"]
                .as_str()
                .is_some_and(|text| text.contains("覆盖")))
            .all(|record| record["supersedes"].as_array().unwrap().is_empty())
    );
}

#[tokio::test]
async fn memory_overview_all_lists_every_container() {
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
            id: "night".into(),
            name: "夜谈".into(),
            members: vec!["lyra".into()],
            ..Default::default()
        })
        .unwrap();
    app.store
        .save_world("rain", &WorldInfoBook::default())
        .unwrap();
    app.store
        .save_chat("lyra", "default", &ChatFile::default())
        .unwrap();

    for (scope, text) in [
        (json!({ "type": "global" }), "全局事实"),
        (
            json!({ "type": "character", "character_id": "lyra" }),
            "角色事实",
        ),
        (json!({ "type": "group", "group_id": "night" }), "群事实"),
        (
            json!({ "type": "group_member", "group_id": "night", "character_id": "lyra" }),
            "成员事实",
        ),
        (json!({ "type": "world", "world_id": "rain" }), "世界事实"),
    ] {
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/memory",
            Some(json!({
                "scope": scope,
                "kind": "fact",
                "text": text,
                "importance": 50,
                "confidence": 0.9,
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    let (status, body) = call(&app, Method::GET, "/api/memory/overview", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["scopes"][0]["label"], "全局");

    let (status, body) = call(&app, Method::GET, "/api/memory/overview?all=true", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let scopes = body["scopes"].as_array().unwrap();
    let count_of = |label: &str| {
        scopes
            .iter()
            .find(|scope| scope["label"] == label)
            .and_then(|scope| scope["count"].as_u64())
    };
    assert_eq!(count_of("全局"), Some(1));
    assert_eq!(count_of("角色 · Lyra"), Some(1));
    assert_eq!(count_of("会话 · Lyra / default"), Some(0));
    assert_eq!(count_of("群 · 夜谈"), Some(1));
    assert_eq!(count_of("成员 · Lyra @ 夜谈"), Some(1));
    assert_eq!(count_of("世界 · rain"), Some(1));
}

#[tokio::test]
async fn group_greetings_selector_and_chat_settings_roundtrip() {
    let app = test_app();
    app.store
        .save_character_json(&CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            group_only_greetings: vec!["Lyra 的群开场".into(), "Lyra 的第二条群开场".into()],
            ..Default::default()
        })
        .unwrap();
    app.store
        .save_character_json(&CharacterCard {
            id: "rowan".into(),
            name: "Rowan".into(),
            group_only_greetings: vec!["Rowan 的群开场".into()],
            ..Default::default()
        })
        .unwrap();
    app.store
        .save_group(&Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            members: vec!["lyra".into(), "rowan".into()],
            scenario: Some("雪夜旅店，门外有人敲门。".into()),
            ..Default::default()
        })
        .unwrap();

    let (status, body) = call(&app, Method::GET, "/api/groups/inn/greetings", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"].as_array().unwrap().len(), 3);

    let (status, _) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats",
        Some(json!({
            "chat_id": "chosen",
            "greeting": "Rowan 的群开场",
            "speaker_id": "rowan",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let chat = app.store.load_group_chat("inn", "chosen").unwrap();
    assert_eq!(chat.messages.len(), 1);
    assert_eq!(chat.messages[0].name, "Rowan");
    assert_eq!(chat.messages[0].mes, "Rowan 的群开场");
    assert_eq!(chat.messages[0].extra["speaker_id"], "rowan");

    // 不指定开场白时，有群场景的群会话应由旁白开场，而不是拿角色卡的
    // group_only_greetings 顶上去——后者可能写的是另一幕。
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats",
        Some(json!({ "chat_id": "auto" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let chat = app.store.load_group_chat("inn", "auto").unwrap();
    assert_eq!(chat.messages.len(), 1);
    assert_eq!(chat.messages[0].name, "旁白");
    assert_eq!(chat.messages[0].mes, "雪夜旅店，门外有人敲门。");
    assert_eq!(chat.messages[0].extra["narrator"], true);

    let (status, body) = call(
        &app,
        Method::GET,
        "/api/groups/inn/chats/chosen/settings",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["auto_summarize_after"].is_null());

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/groups/inn/chats/chosen/settings",
        Some(json!({ "auto_summarize_after": 6, "auto_vector_index": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["auto_summarize_after"], 6);
    let chat = app.store.load_group_chat("inn", "chosen").unwrap();
    let settings = chat.settings();
    assert_eq!(settings.auto_summarize_after, Some(6));
    assert_eq!(settings.auto_vector_index, Some(false));
}

struct ExpressionToolModel {
    requests: Arc<std::sync::Mutex<Vec<dimworld_llm::ChatRequest>>>,
}

#[async_trait::async_trait]
impl ModelPort for ExpressionToolModel {
    async fn stream_chat(
        &self,
        request: dimworld_llm::ChatRequest,
    ) -> Result<ChatStream, LlmError> {
        if is_mind_self_edit(&request) {
            return Ok(mind_self_edit_stream());
        }
        let has_tool_result = request
            .messages
            .iter()
            .any(|message| message.role == "tool");
        let has_expression_tool = request
            .tools
            .iter()
            .any(|tool| tool.name == "expression.pick");
        self.requests.lock().unwrap().push(request);
        if has_expression_tool && !has_tool_result {
            Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
                ChatDelta::ToolCall(dimworld_llm::ChatToolCall {
                    index: 0,
                    id: "call_expr".into(),
                    name: "expression.pick".into(),
                    arguments: r#"{"emotion":"touched"}"#.into(),
                }),
            )])))
        } else {
            Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
                ChatDelta::Content("她轻轻点头。".into()),
            )])))
        }
    }
}

#[tokio::test]
async fn generate_uses_model_expression_tool_and_persists_emotion() {
    let requests = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = new_lyra_app(Arc::new(ExpressionToolModel {
        requests: requests.clone(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "user_input": "我回来了。",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let raw = body["raw"].as_str().unwrap_or_default();
    assert!(raw.contains("她轻轻点头。"), "{raw}");

    let recorded = requests.lock().unwrap();
    assert_eq!(recorded.len(), 2, "应该先调用工具，再补一轮正文");
    assert_eq!(
        recorded[0]
            .tools
            .iter()
            .filter(|tool| tool.name == "expression.pick")
            .count(),
        1,
        "首轮请求应带表情工具"
    );
    assert!(
        recorded[0].messages.iter().any(|message| {
            message.role == "system" && message.content.contains("【表情工具】")
        }),
        "系统提示应说明表情工具"
    );
    let tool_message = recorded[1]
        .messages
        .iter()
        .find(|message| message.role == "tool")
        .expect("第二轮应带工具结果");
    assert!(
        tool_message.content.contains("\"emotion\":\"touched\"")
            && tool_message.content.contains("\"ok\":true"),
        "{tool_message:?}"
    );
    drop(recorded);

    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert_eq!(chat.messages.len(), 2);
    let reply = &chat.messages[1];
    assert_eq!(reply.active_text(), "她轻轻点头。");
    assert_eq!(
        reply.extra.get("dimworld_emotion").and_then(|v| v.as_str()),
        Some("touched"),
        "工具给出的情绪应写入消息 extra，而不是靠正文关键词"
    );
}

#[tokio::test]
async fn group_generate_uses_expression_tool_and_persists_emotion() {
    let requests = Arc::new(std::sync::Mutex::new(Vec::new()));
    let app = super::part3::group_app(Arc::new(ExpressionToolModel {
        requests: requests.clone(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night/generate",
        Some(json!({ "speaker_id": "lyra", "user_input": "我回来了。" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let raw = body["raw"].as_str().unwrap_or_default();
    assert!(raw.contains("她轻轻点头。"), "{raw}");

    let chat = app.store.load_group_chat("inn", "night").unwrap();
    let reply = chat
        .messages
        .iter()
        .rev()
        .find(|message| !message.is_user && !message.is_system)
        .expect("群聊应保存角色回复");
    assert_eq!(reply.active_text(), "她轻轻点头。");
    assert_eq!(
        reply.extra.get("dimworld_emotion").and_then(|v| v.as_str()),
        Some("touched"),
        "群聊工具给出的情绪应写入消息 extra"
    );
    assert!(
        requests.lock().unwrap().iter().any(|request| {
            request
                .messages
                .iter()
                .any(|message| message.role == "system" && message.content.contains("【表情工具】"))
        }),
        "群聊请求应带表情工具提示"
    );
}

struct ToolRejectingModel {
    successful: Arc<std::sync::Mutex<usize>>,
}

#[async_trait::async_trait]
impl ModelPort for ToolRejectingModel {
    async fn stream_chat(
        &self,
        request: dimworld_llm::ChatRequest,
    ) -> Result<ChatStream, LlmError> {
        if is_mind_self_edit(&request) {
            return Ok(mind_self_edit_stream());
        }
        if !request.tools.is_empty() {
            return Err(LlmError::Upstream(400, "tools are not supported".into()));
        }
        *self.successful.lock().unwrap() += 1;
        Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
            ChatDelta::Content("她温柔地笑了笑。".into()),
        )])))
    }
}

#[tokio::test]
async fn generate_falls_back_when_upstream_rejects_expression_tool() {
    let successful = Arc::new(std::sync::Mutex::new(0));
    let app = new_lyra_app(Arc::new(ToolRejectingModel {
        successful: successful.clone(),
    }));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "user_input": "你好。",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let raw = body["raw"].as_str().unwrap_or_default();
    assert!(raw.contains("她温柔地笑了笑。"), "{raw}");
    assert_eq!(*successful.lock().unwrap(), 1, "应去掉工具后重试成功");
    let chat = app.store.load_chat("lyra", "default").unwrap();
    let reply = &chat.messages[1];
    assert_eq!(
        reply.extra.get("dimworld_emotion").and_then(|v| v.as_str()),
        Some("smile"),
        "工具不可用时退回关键词情绪推断"
    );
}

#[tokio::test]
async fn chat_mutations_are_rejected_while_generation_lease_is_held() {
    let app = new_lyra_app(Arc::new(EmptyModel));
    seed_chat(
        &app,
        vec![dimworld_domain::ChatMessage::user("user", "原文")],
    );
    let chat_lease = app
        .store
        .try_lock_generation("chat", "lyra", "default")
        .unwrap()
        .expect("应拿到生成租约");
    let (status, body) = call(
        &app,
        Method::PATCH,
        "/api/chats/lyra/default/messages/0",
        Some(json!({ "mes": "生成期间修改" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (status, body) = call(
        &app,
        Method::DELETE,
        "/api/chats/lyra/default/messages/0",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/chats/lyra/default/rollback",
        Some(json!({ "message_index": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    drop(chat_lease);

    let (status, body) = call(
        &app,
        Method::PATCH,
        "/api/chats/lyra/default/messages/0",
        Some(json!({ "mes": "生成结束后修改" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        app.store.load_chat("lyra", "default").unwrap().messages[0].mes,
        "生成结束后修改"
    );

    app.store
        .save_group(&dimworld_domain::Group {
            id: "inn".into(),
            name: "旅店".into(),
            members: vec!["lyra".into()],
            ..Default::default()
        })
        .unwrap();
    app.store
        .save_group_chat(
            "inn",
            "night",
            &dimworld_domain::ChatFile {
                messages: vec![dimworld_domain::ChatMessage::user("user", "群聊原文")],
                ..Default::default()
            },
        )
        .unwrap();
    let group_lease = app
        .store
        .try_lock_generation("group", "inn", "night")
        .unwrap()
        .expect("应拿到群聊生成租约");
    let (status, body) = call(
        &app,
        Method::PATCH,
        "/api/groups/inn/chats/night/messages/0",
        Some(json!({ "mes": "群生成期间修改" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    drop(group_lease);
    let (status, body) = call(
        &app,
        Method::PATCH,
        "/api/groups/inn/chats/night/messages/0",
        Some(json!({ "mes": "群生成结束后修改" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}
