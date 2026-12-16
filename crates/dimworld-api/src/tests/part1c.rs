// part1 的后续用例，拆分只为控制单文件长度。

use super::*;

#[tokio::test]
pub(super) async fn enforce_token_quota_counts_active_holds_without_blocking_worker() {
    let app = test_app_with_limits(ApiLimits::daily_token_limit(100));
    enforce_token_quota(&app.state).await.expect("空账本应放行");

    let reservation = reserve_token_quota_for(&app.state, 100)
        .await
        .expect("整额预扣应成功");
    let err = enforce_token_quota(&app.state)
        .await
        .expect_err("在途预扣占满额度后应拒绝");
    assert_eq!(err.status, StatusCode::TOO_MANY_REQUESTS);

    reservation.settle().await;
    enforce_token_quota(&app.state)
        .await
        .expect("结算后应恢复放行");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
pub(super) async fn quota_reservation_concurrent_requests_stay_under_limit() {
    let app = test_app_with_limits(ApiLimits::daily_token_limit(100));
    // 用独立 OS 线程并发打同一个账本：每个线程自带 current_thread runtime，
    // 压真实跨线程竞争；预扣和显式结算内部已切到 spawn_blocking。
    let start = Arc::new(std::sync::Barrier::new(10));
    let after = Arc::new(std::sync::Barrier::new(10));
    let (tx, rx) = std::sync::mpsc::channel();
    let mut handles = Vec::new();
    for _ in 0..10 {
        let state = Arc::clone(&app.state);
        let start = Arc::clone(&start);
        let after = Arc::clone(&after);
        let tx = tx.clone();
        handles.push(std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("test runtime");
            start.wait();
            let reservation = match rt.block_on(reserve_token_quota_for(&state, 30)) {
                Ok(reservation) => {
                    tx.send(true).expect("report accepted");
                    Some(reservation)
                }
                Err(_) => {
                    tx.send(false).expect("report rejected");
                    None
                }
            };
            // 所有线程都完成预扣判断后再统一释放，成功者不能提前 Drop。
            after.wait();
            drop(reservation);
        }));
    }
    drop(tx);

    let mut accepted = 0usize;
    let mut rejected = 0usize;
    for _ in 0..10 {
        if rx.recv().expect("quota result") {
            accepted += 1;
        } else {
            rejected += 1;
        }
    }
    assert_eq!(accepted, 3, "100 额度、每笔 30，只能成功 3 笔");
    assert_eq!(rejected, 7);

    for handle in handles {
        handle.join().expect("quota thread");
    }
}

#[tokio::test]
pub(super) async fn quota_reservation_is_shared_across_state_instances() {
    let app = test_app_with_limits(ApiLimits::daily_token_limit(100));
    // 同一数据目录、不同 ApiState，模拟第二个服务进程看到同一账本。
    let mut other = (*app.state).clone();
    other.limits = ApiLimits::daily_token_limit(100);
    let other = Arc::new(other);

    let first = reserve_token_quota_for(&app.state, 80)
        .await
        .expect("首笔预扣应成功");
    let err = match reserve_token_quota_for(&other, 30).await {
        Ok(_) => panic!("第二个实例不能穿透同一配额账本"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::TOO_MANY_REQUESTS);
    drop(first);
    let again = reserve_token_quota_for(&other, 30)
        .await
        .expect("释放后第二个实例应可预扣");
    again.settle().await;
}

#[tokio::test]
pub(super) async fn usage_endpoint_reports_today_and_quota_blocks_generation() {
    let app = test_app();
    let (status, body) = call(&app, Method::GET, "/api/usage", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["summary"]["total_tokens"], 0);
    assert!(body["daily_token_limit"].is_null());

    app.store
        .append_usage(&UsageRecord {
            kind: "chat".into(),
            model: "gpt-4o-mini".into(),
            character: "Lyra".into(),
            chat: "default".into(),
            prompt_tokens: 100,
            completion_tokens: 20,
            ..Default::default()
        })
        .unwrap();
    let (_, body) = call(&app, Method::GET, "/api/usage", None).await;
    assert_eq!(body["summary"]["total_tokens"], 120);
    assert_eq!(body["summary"]["by_model"]["gpt-4o-mini"]["requests"], 1);

    let limited = test_app_with_limits(ApiLimits::daily_token_limit(10));
    limited
        .store
        .append_usage(&UsageRecord {
            prompt_tokens: 11,
            ..Default::default()
        })
        .unwrap();
    let (status, body) = call(
        &limited,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "Lyra",
            "chat_id": "default",
            "user_input": "hi"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert!(body["error"].as_str().unwrap_or("").contains("配额"));
}

#[tokio::test]
pub(super) async fn request_rate_limit_returns_429_after_budget() {
    let app = test_app_with_limits(ApiLimits::default().with_rate_limit_per_minute(2));
    for _ in 0..2 {
        let (status, body) = call(&app, Method::GET, "/api/usage", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (status, body) = call(&app, Method::GET, "/api/usage", None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert!(body["error"].as_str().unwrap_or("").contains("频繁"));
}

#[tokio::test]
pub(super) async fn group_generate_requires_speaker_when_manual() {
    let app = test_app();
    app.store
        .save_group(&Group {
            id: "inn".into(),
            name: "北境旅店".into(),
            members: vec!["Lyra".into(), "Rowan".into()],
            ..Group::default()
        })
        .unwrap();
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/groups/inn/chats/night-1/generate",
        Some(json!({ "speaker_id": null, "user_input": "有人吗？" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap_or("").contains("speaker_id"));
}

/// 按调用顺序吐不同文本，用来验证「一轮没推进、下一轮推进一天」。
pub(super) struct SeqModel {
    outputs: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<String>>>,
}

#[async_trait::async_trait]
impl ModelPort for SeqModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        if is_mind_self_edit(&request) {
            return Ok(mind_self_edit_stream());
        }
        let text = self
            .outputs
            .lock()
            .map(|mut queue| queue.pop_front().unwrap_or_default())
            .unwrap_or_default();
        Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
            ChatDelta::Content(text),
        )])))
    }
}

#[tokio::test]
pub(super) async fn generate_stamps_story_day_and_timeline_reads_it() {
    let outputs = std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::from(
        vec![
            "她擦着杯子，抬头看了一眼门口。".to_string(),
            "第二天清晨，雪停了，路上没有人。".to_string(),
        ],
    )));
    let app = test_app_with_model(
        std::sync::Arc::new(SeqModel { outputs }),
        ApiLimits::default(),
    );
    app.store
        .save_character_json(&dimworld_domain::CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            ..Default::default()
        })
        .unwrap();

    for input in ["你好", "今天怎么样"] {
        let (status, body) = call(
            &app,
            Method::POST,
            "/api/generate",
            Some(json!({
                "character_id": "lyra",
                "chat_id": "default",
                "user_input": input,
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    let chat = app.store.load_chat("lyra", "default").unwrap();
    let days: Vec<Option<f64>> = chat
        .messages
        .iter()
        .map(dimworld_core::story_time::story_day)
        .collect();
    // 「第二天」出现在最后一轮回复里，所以前三条都停在第 0 天。
    assert_eq!(days, vec![Some(0.0), Some(0.0), Some(0.0), Some(1.0)]);

    let (status, body) = call(&app, Method::GET, "/api/chats/lyra/default/timeline", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["current_day"], 1.0);
    let slices = body["days"].as_array().unwrap();
    assert_eq!(slices.len(), 2);
    assert_eq!(slices[0]["day"], 0.0);
    assert_eq!(slices[0]["count"], 3);
    assert_eq!(slices[1]["day"], 1.0);
    assert_eq!(slices[1]["from"], 3);
}

/// 上游直接失败：SSE 里要有 error 帧，已经落盘的用户消息不能回滚。
pub(super) struct FailingModel;

#[async_trait::async_trait]
impl ModelPort for FailingModel {
    async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
        Err(LlmError::Upstream(500, "上游炸了".into()))
    }
}

/// 推理与正文分帧：推理只进 reasoning，正文才进 mes。
pub(super) struct ReasoningModel;

#[async_trait::async_trait]
impl ModelPort for ReasoningModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        if is_mind_self_edit(&request) {
            return Ok(mind_self_edit_stream());
        }
        Ok(ChatStream::new(futures_util::stream::iter(vec![
            Ok(ChatDelta::Reasoning("先想想".into())),
            Ok(ChatDelta::Content("那就这样。".into())),
        ])))
    }
}

/// 只推理、不吐正文：模拟上游把预算耗在推理上或空流收尾。
pub(super) struct ReasoningOnlyModel;

#[async_trait::async_trait]
impl ModelPort for ReasoningOnlyModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        if is_mind_self_edit(&request) {
            return Ok(mind_self_edit_stream());
        }
        Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
            ChatDelta::Reasoning("我先想想怎么回答。".into()),
        )])))
    }
}

/// 第一次只推理、第二次正常出正文：验证服务端自动重试且不泄漏
/// 第一次失败的推理内容。
pub(super) struct ReasoningThenContentModel {
    pub(super) calls: Arc<std::sync::atomic::AtomicUsize>,
}

#[async_trait::async_trait]
impl ModelPort for ReasoningThenContentModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        if is_mind_self_edit(&request) {
            return Ok(mind_self_edit_stream());
        }
        let call = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if call == 0 {
            Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
                ChatDelta::Reasoning("第一次只想了很久。".into()),
            )])))
        } else {
            Ok(ChatStream::new(futures_util::stream::iter(vec![
                Ok(ChatDelta::Reasoning("第二次想清楚了。".into())),
                Ok(ChatDelta::Content("这次有正文了。".into())),
            ])))
        }
    }
}

pub(super) fn new_lyra_app(model: Arc<dyn ModelPort>) -> TestApp {
    let app = test_app_with_model(model, ApiLimits::default());
    app.store
        .save_character_json(&dimworld_domain::CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            ..Default::default()
        })
        .unwrap();
    app
}

pub(super) fn seed_chat(app: &TestApp, messages: Vec<dimworld_domain::ChatMessage>) {
    let chat = dimworld_domain::ChatFile {
        messages,
        ..Default::default()
    };
    app.store.save_chat("lyra", "default", &chat).unwrap();
}

#[tokio::test]
pub(super) async fn expressions_generate_svg_and_persist_for_every_emotion() {
    let app = new_lyra_app(Arc::new(EmptyModel));
    let (status, body) = call(&app, Method::GET, "/api/characters/lyra/expressions", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["items"].as_array().unwrap().len(), 10);
    assert!(body["items"][0]["url"].is_null());

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/characters/lyra/expressions/generate",
        Some(json!({ "engine": "svg", "overwrite": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 10);
    for item in items {
        let url = item["url"].as_str().unwrap();
        assert!(url.starts_with("media/expressions/lyra/"), "{url}");
        assert!(url.ends_with(".svg"), "{url}");
        assert_eq!(item["source"], "svg");
    }
    let first_url = items[0]["url"].as_str().unwrap().to_string();
    let (status, bytes) = call_raw(
        &app,
        Method::GET,
        &format!("/{first_url}"),
        Vec::new(),
        "text/plain",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&bytes).starts_with("<svg"));

    // 换一个 Store 实例重新读，证明不是内存里假装保存。
    let reopened = Store::new(&app._root).unwrap();
    let saved = reopened.load_expressions("lyra").unwrap();
    assert_eq!(
        saved.items.iter().filter(|item| item.url.is_some()).count(),
        10
    );
    assert_eq!(saved.character_id, "lyra");
}

#[tokio::test]
pub(super) async fn expressions_put_rejects_remote_urls_and_keeps_palette() {
    let app = new_lyra_app(Arc::new(EmptyModel));
    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/characters/lyra/expressions",
        Some(json!({
            "hair_style": "twin",
            "palette": {
                "hair": "#112233",
                "eye": "not-a-color",
                "skin": "#ffeeee",
                "outfit": "#445566",
                "accent": "#ff00aa"
            },
            "items": [
                { "emotion": "smile", "url": "https://evil.example/x.png" },
                { "emotion": "sad", "url": "media/expressions/lyra/ok.png" }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["palette"]["hair"], "#112233");
    assert_eq!(body["palette"]["eye"], "#6ec8ff");
    assert_eq!(body["hair_style"], "twin");
    let items = body["items"].as_array().unwrap();
    let smile = items
        .iter()
        .find(|item| item["emotion"] == "smile")
        .unwrap();
    assert!(smile["url"].is_null());
    let sad = items.iter().find(|item| item["emotion"] == "sad").unwrap();
    assert_eq!(sad["url"], "media/expressions/lyra/ok.png");
}

#[tokio::test]
pub(super) async fn expression_upload_and_delete_round_trip() {
    let app = new_lyra_app(Arc::new(EmptyModel));
    let png = vec![
        0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x01, 0x02, 0x03,
    ];
    let (status, bytes) = call_raw(
        &app,
        Method::POST,
        "/api/characters/lyra/expressions/smile/upload",
        png.clone(),
        "image/png",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    let url = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["emotion"] == "smile")
        .unwrap()["url"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(url.starts_with("media/expressions/lyra/"));
    assert!(url.ends_with(".png"));

    let (status, raw) = call_raw(&app, Method::GET, &format!("/{url}"), Vec::new(), "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(raw, png);

    let (status, body) = call(
        &app,
        Method::DELETE,
        "/api/characters/lyra/expressions/smile",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let smile = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["emotion"] == "smile")
        .unwrap();
    assert!(smile["url"].is_null());
    let (status, _) = call_raw(&app, Method::GET, &format!("/{url}"), Vec::new(), "").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
pub(super) async fn expression_image_generation_without_service_is_503() {
    let app = new_lyra_app(Arc::new(EmptyModel));
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/characters/lyra/expressions/generate",
        Some(json!({ "engine": "image", "emotions": ["smile"] })),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(body["error"].as_str().unwrap().contains("图像服务"));
}

#[tokio::test]
pub(super) async fn expression_image_generation_saves_model_bytes() {
    let prompt = Arc::new(std::sync::Mutex::new(String::new()));
    let bytes = vec![
        0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x11, 0x22, 0x33,
    ];
    let app = test_app_with_image(Arc::new(FakeImage {
        prompt: prompt.clone(),
        bytes: bytes.clone(),
    }));
    app.store
        .save_character_json(&CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            ..Default::default()
        })
        .unwrap();
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/characters/lyra/expressions/generate",
        Some(json!({ "engine": "image", "emotions": ["smile"], "overwrite": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let smile = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["emotion"] == "smile")
        .unwrap();
    let url = smile["url"].as_str().unwrap();
    assert!(url.ends_with(".png"));
    assert_eq!(smile["source"], "image");
    let stored = std::fs::read(app._root.join(url)).unwrap();
    assert_eq!(stored, bytes);
    let seen = prompt.lock().unwrap().clone();
    assert!(seen.contains("Lyra"));
    assert!(seen.contains("smile"));
}

#[tokio::test]
pub(super) async fn expression_image_edit_uses_reference_and_saves_asset() {
    let prompt = Arc::new(std::sync::Mutex::new(String::new()));
    let bytes = vec![
        0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x44, 0x55, 0x66,
    ];
    let app = test_app_with_image(Arc::new(FakeImage {
        prompt: prompt.clone(),
        bytes: bytes.clone(),
    }));
    app.store
        .save_character_json(&CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            ..Default::default()
        })
        .unwrap();
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/characters/lyra/expressions/generate",
        Some(json!({ "engine": "image_edit", "emotions": ["smile"], "overwrite": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let smile = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["emotion"] == "smile")
        .unwrap();
    assert_eq!(smile["source"], "image_edit");
    let url = smile["url"].as_str().unwrap();
    assert_eq!(&std::fs::read(app._root.join(url)).unwrap(), &bytes);
    let seen = prompt.lock().unwrap().clone();
    assert!(seen.contains("same character identity"), "{seen}");
    assert!(seen.contains("smile"), "{seen}");
}

#[tokio::test]
pub(super) async fn novel_whole_book_index_and_fulltext_search_work() {
    let app = new_lyra_app(Arc::new(EmptyModel));
    let chapter_one = format!(
        "第一章 初遇\n{}雪夜密道在城西。",
        "夜色压在屋檐上。".repeat(12)
    );
    let chapter_two = format!(
        "第二章 追踪\n{}线索指向旧钟楼。",
        "风从巷口吹过。".repeat(12)
    );
    let novel = format!("{chapter_one}\n{chapter_two}");
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/creator/novel/books/index",
        Some(json!({ "title": "雪夜记", "novel": novel })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let chapters = body["chapters"].as_array().unwrap();
    assert_eq!(chapters.len(), 2);
    let first_hash = chapters[0]["source_hash"].as_str().unwrap().to_string();
    let (status, source) = call(
        &app,
        Method::GET,
        &format!("/api/creator/novel/sources/{first_hash}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{source}");
    assert!(source["content"].as_str().unwrap().contains("雪夜密道"));
    let (status, hits) = call(
        &app,
        Method::GET,
        "/api/creator/novel/search?q=%E9%9B%AA%E5%A4%9C%E5%AF%86%E9%81%93",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{hits}");
    let results = hits["results"].as_array().unwrap();
    assert!(
        results.iter().any(|hit| {
            hit["source_hash"] == first_hash.as_str()
                && hit["matched_in"] == "章节正文"
                && hit["chapter_index"] == 1
        }),
        "{hits}"
    );
}

#[tokio::test]
pub(super) async fn chat_state_round_trips_through_header() {
    let app = new_lyra_app(Arc::new(EmptyModel));
    seed_chat(&app, Vec::new());
    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/chats/lyra/default/state",
        Some(json!({
            "scene": {
                "day": 3.0,
                "time_of_day": "傍晚",
                "location": "北境旅店",
                "present": ["lyra", "user"],
                "recent_events": ["雪停了"],
                "notes": "炉火很旺"
            },
            "beliefs": [{
                "actor_id": "lyra",
                "target_id": "user",
                "attitude": "戒备但愿意合作",
                "trust": 42,
                "knows": ["用户带着一把旧剑"],
                "notes": ""
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["scene"]["location"], "北境旅店");
    assert_eq!(body["beliefs"][0]["trust"], 42);
    assert!(body["scene"]["updated_at_ms"].as_u64().unwrap() > 0);

    let (status, body) = call(&app, Method::GET, "/api/chats/lyra/default/state", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["scene"]["time_of_day"], "");
    assert_eq!(body["scene"]["weather"], "");
    assert_eq!(body["beliefs"][0]["actor_id"], "lyra");

    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert!(chat.scene_state().is_some());
    assert_eq!(chat.beliefs_for("lyra").len(), 1);
    assert_eq!(chat.messages.len(), 0);

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/chats/lyra/default/state/image",
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(body["error"].as_str().unwrap().contains("图像服务"));

    // 全量写空 = 清掉状态，不留下空对象。
    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/chats/lyra/default/state",
        Some(json!({ "scene": {}, "beliefs": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert!(chat.scene_state().is_none());
    assert!(chat.actor_beliefs().is_empty());
}

#[tokio::test]
pub(super) async fn state_extract_previews_model_result_without_saving() {
    let app = new_lyra_app(Arc::new(JsonModel {
        output: json!({
            "scene": {
                "day": 2,
                "time_of_day": "傍晚",
                "location": "旅店",
                "present": ["lyra", "user"],
                "recent_events": ["用户推门进入"],
                "notes": ""
            },
            "beliefs": [{
                "actor_id": "lyra",
                "target_id": "user",
                "attitude": "警觉",
                "trust": 10,
                "knows": [],
                "notes": ""
            }]
        })
        .to_string(),
        seen: Default::default(),
    }));
    seed_chat(
        &app,
        vec![dimworld_domain::ChatMessage::user(
            "user",
            "我推开旅店的门，风雪灌了进来。",
        )],
    );
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/chats/lyra/default/state/extract",
        Some(json!({ "limit": 10 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["scene"]["location"], "旅店");
    assert!(body["scene"]["day"].is_null(), "时间字段不再返回");
    assert_eq!(body["scene"]["time_of_day"], "", "时间字段不再返回");
    assert_eq!(body["beliefs"][0]["attitude"], "警觉");
    assert!(body["scene"]["updated_at_ms"].as_u64().unwrap() > 0);
    // 推断只是预览，用户点保存才写 header。
    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert!(chat.scene_state().is_none());
    assert!(chat.actor_beliefs().is_empty());
}

#[tokio::test]
pub(super) async fn auto_scene_state_writes_after_generation_when_enabled() {
    let app = new_lyra_app(Arc::new(SequenceModel {
        outputs: vec![
            "风雪停了。".into(),
            json!({
                "scene": {
                    "day": 3,
                    "time_of_day": "清晨",
                    "location": "北境旅店",
                    "present": ["lyra", "user"],
                    "recent_events": ["风雪停了"],
                    "notes": ""
                },
                "beliefs": [{
                    "actor_id": "lyra",
                    "target_id": "user",
                    "attitude": "放松了一点",
                    "trust": 35,
                    "knows": [],
                    "notes": ""
                }]
            })
            .to_string(),
        ],
        seen: Default::default(),
    }));
    app.store
        .save_actor(&dimworld_domain::ActorProfile {
            id: "lyra".into(),
            memory_policy: dimworld_domain::ActorMemoryPolicy {
                auto_scene: true,
                ..Default::default()
            },
            ..Default::default()
        })
        .unwrap();
    let mut chat = app.store.load_chat("lyra", "default").unwrap();
    chat.set_actor_beliefs(&[dimworld_domain::ActorBelief {
        actor_id: "lyra".into(),
        target_id: "other".into(),
        attitude: "旧关系".into(),
        trust: 5,
        ..Default::default()
    }]);
    app.store.save_chat("lyra", "default", &chat).unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/generate",
        Some(json!({
            "character_id": "lyra",
            "chat_id": "default",
            "user_input": "风雪终于停了。",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let mut saved = None;
    for _ in 0..100 {
        let chat = app.store.load_chat("lyra", "default").unwrap();
        if chat.scene_state().is_some() {
            saved = Some(chat);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let chat = saved.expect("自动场景更新没有写回聊天");
    assert_eq!(chat.messages.len(), 2, "状态更新不该改消息数");
    let scene = chat.scene_state().unwrap();
    assert_eq!(scene.location, "北境旅店");
    assert_eq!(scene.day, None, "时间字段应被清掉");
    assert!(scene.time_of_day.is_empty(), "时间字段应被清掉");
    let beliefs = chat.beliefs_for("lyra");
    let user_belief = beliefs
        .iter()
        .find(|belief| belief.target_id == "user")
        .expect("没有写入 user 的新认知");
    assert_eq!(user_belief.trust, 35);
    assert!(
        beliefs.iter().any(|belief| belief.target_id == "other"),
        "自动更新不该清掉未提到的旧认知"
    );
}
