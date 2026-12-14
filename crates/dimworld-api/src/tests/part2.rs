use super::part1::*;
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
        .save_world("lighthouse", &dimworld_domain::WorldInfoBook { entries })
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

fn group_app(model: Arc<dyn ModelPort>) -> TestApp {
    group_app_with_limits(model, ApiLimits::default())
}

fn group_app_with_limits(model: Arc<dyn ModelPort>, limits: ApiLimits) -> TestApp {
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

fn group_app_with_director(model: Arc<dyn ModelPort>, mode: &str) -> TestApp {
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
    let chat = app.store.load_group_chat("inn", "night").unwrap();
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
    let last = body["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(last["is_system"], true);
    assert_eq!(last["mes"], "风雪压低了屋顶。");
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
    assert_eq!(body["nodes"][0]["status"], "completed");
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
