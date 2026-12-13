use super::*;

#[tokio::test]
pub(super) async fn backstage_page_serves_redirect_stub_and_legacy_manage_redirects() {
    let app = test_app();
    let web = app._root.join("web");
    std::fs::create_dir_all(&web).unwrap();
    std::fs::write(
        web.join("backstage.html"),
        "<!doctype html><html><body>后台已并入舞台</body></html>",
    )
    .unwrap();

    let (status, body) = call(&app, Method::GET, "/backstage", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["raw"].as_str().unwrap().contains("后台已并入舞台"));

    let (status, _) = call(&app, Method::GET, "/backstage.html", None).await;
    assert_eq!(status, StatusCode::OK);

    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/manage.html")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PERMANENT_REDIRECT);
    assert_eq!(
        response.headers()[axum::http::header::LOCATION],
        "./#admin/characters"
    );

    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/admin.html")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PERMANENT_REDIRECT);
    assert_eq!(
        response.headers()[axum::http::header::LOCATION],
        "./#admin/characters"
    );
}

#[tokio::test]
pub(super) async fn creator_draft_returns_structured_json_without_writing_assets() {
    let seen = Arc::new(std::sync::Mutex::new(String::new()));
    let model = Arc::new(JsonModel {
        output: "```json\n{\"name\":\"林砚\",\"tagline\":\"旧书店老板\"}\n```".into(),
        seen: seen.clone(),
    });
    let app = test_app_with_model(model, ApiLimits::default());
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/creator/draft",
        Some(json!({
            "kind": "character",
            "brief": "雨夜书店的老板，克制一点",
            "context": { "scene": "打烊后的书店", "cast": ["林砚"] }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["draft"]["name"], "林砚");
    assert!(body["notes"].as_str().unwrap().contains("草稿"));
    assert!(body.get("raw").is_none());
    let prompt = seen.lock().unwrap().clone();
    assert!(prompt.contains("雨夜书店的老板"));
    assert!(prompt.contains("打烊后的书店"));
    assert!(app.store.list_characters().unwrap().is_empty());
    let usage = app.store.usage_summary(current_day_index()).unwrap();
    assert_eq!(usage.requests, 1);
    assert!(usage.prompt_tokens > 0);
    assert!(usage.completion_tokens > 0);
}

#[tokio::test]
pub(super) async fn creator_draft_rejects_when_token_quota_is_too_small() {
    let app = test_app_with_model(
        Arc::new(JsonModel {
            output: r#"{"name":"林砚"}"#.into(),
            seen: Default::default(),
        }),
        ApiLimits::daily_token_limit(1),
    );
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/creator/draft",
        Some(json!({ "kind": "character", "brief": "雨夜书店的老板" })),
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

#[tokio::test]
pub(super) async fn creator_draft_rejects_empty_brief_and_unknown_kind() {
    let app = test_app();
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/creator/draft",
        Some(json!({ "kind": "character", "brief": "  " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = call(
        &app,
        Method::POST,
        "/api/creator/draft",
        Some(json!({ "kind": "costume", "brief": "一件戏服" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
pub(super) async fn creator_ensemble_returns_world_cast_and_opening_without_writing_assets() {
    let seen = Arc::new(std::sync::Mutex::new(String::new()));
    let model = Arc::new(JsonModel {
            output: r#"{
                "world": {"book_name": "雪灯旅店", "entries": [
                    {"keys": ["雪灯", "旅店"], "content": "灯芯里封着旧年的风，谁提着灯进门，谁就欠旅店一段旧事。"},
                    {"keys": ["门缝", "雪"], "content": "雪从门缝里进来，落到柜台上会化成一行小字，写的是来客没说完的话。"},
                    {"keys": ["账本", "名字"], "content": "账本只认亲笔，写错名字的人第二天会忘了自己为何来。"}
                ]},
                "characters": [
                    {"name": "林砚", "tagline": "守夜人", "description": "守了七年夜的老门房", "personality": "话少，先看鞋上的雪", "scenario": "从门后出来，手里提着那盏雪灯", "first_mes": "门没关，雪先进来了。"},
                    {"name": "阿栖", "tagline": "跑腿的", "description": "替人送信的姑娘", "personality": "嘴快，遇到秘密反而沉默", "scenario": "抱着湿透的信袋冲进门", "first_mes": "你也在等那盏灯？"},
                    {"name": "白鹭", "tagline": "账房", "description": "替旅店记账的年轻人", "personality": "客气，句句不离名字", "scenario": "从柜台后抬起头，笔尖还滴着墨", "first_mes": "名字写在簿上了吗？"}
                ],
                "opening": {"speaker": "林砚", "summary": "雪夜来客", "scene": "北境旅店，午夜，林砚在门后，阿栖刚进门，白鹭在柜台后。", "text": "雪压住门缝，灯芯响了一声。林砚把灯往柜台上放，光里浮着细雪。", "beats": ["写下名字", "问灯从哪里来", "翻开账本"]}
            }"#
            .into(),
            seen: seen.clone(),
        });
    let app = test_app_with_model(model, ApiLimits::default());
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/creator/draft",
        Some(json!({
            "kind": "ensemble",
            "brief": "雪原旅店，三个各怀秘密的人",
            "constraints": { "language": "zh", "max_words": 1200 }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["kind"], "ensemble");
    assert_eq!(body["draft"]["characters"].as_array().unwrap().len(), 3);
    assert_eq!(body["draft"]["opening"]["speaker"], "林砚");
    assert!(
        body["notes"]
            .as_str()
            .unwrap()
            .contains("世界、角色和第一幕")
    );
    assert!(
        body.get("issues").is_none(),
        "完整草稿不应带检查问题：{body}"
    );
    let prompt = seen.lock().unwrap().clone();
    assert!(prompt.contains("雪原旅店"));
    assert!(app.store.list_characters().unwrap().is_empty());
    assert!(
        !app.store
            .worlds_dir()
            .read_dir()
            .unwrap()
            .any(|entry| entry.is_ok())
    );
}

#[tokio::test]
pub(super) async fn creator_repairs_a_truncated_draft_once() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let model = Arc::new(SequenceModel {
            outputs: vec![
                r#"{"world":{"book_name":"雪灯","entries":[{"keys":["灯"],"content":"灯亮时说的话会被记下来"#.into(),
                r#"{
                    "world": {"book_name": "雪灯", "entries": [
                        {"keys": ["灯"], "content": "灯亮时说的话会被记下来，成为一笔要还的债。"},
                        {"keys": ["门"], "content": "雪从门缝进来，落到柜台上会化成一行小字。"},
                        {"keys": ["账"], "content": "账本只认亲笔，写错名字的人会忘了自己为何来。"}
                    ]},
                    "characters": [
                        {"name": "林砚", "tagline": "守夜人", "description": "守了七年夜的老门房", "personality": "话少，先看鞋上的雪", "scenario": "从门后出来，手里提着雪灯", "first_mes": "门没关，雪先进来了。"},
                        {"name": "阿栖", "tagline": "跑腿的", "description": "替人送信的姑娘", "personality": "嘴快，遇到秘密反而沉默", "scenario": "抱着湿透的信袋冲进门", "first_mes": "你也在等那盏灯？"},
                        {"name": "白鹭", "tagline": "账房", "description": "替旅店记账的年轻人", "personality": "客气，句句不离名字", "scenario": "从柜台后抬起头，笔尖滴墨", "first_mes": "名字写在簿上了吗？"}
                    ],
                    "opening": {"speaker": "林砚", "summary": "雪夜来客", "scene": "北境旅店，午夜，林砚在门后。", "text": "雪压住门缝，灯芯响了一声。", "beats": ["写名字", "问灯", "翻账本"]}
                }"#
                .into(),
            ],
            seen: seen.clone(),
        });
    let app = test_app_with_model(model, ApiLimits::default());
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/creator/draft",
        Some(json!({
            "kind": "ensemble",
            "brief": "雪原旅店，三个各怀秘密的人",
            "constraints": { "language": "zh", "max_words": 1200 }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["draft"]["characters"].as_array().unwrap().len(), 3);
    assert!(body["notes"].as_str().unwrap().contains("自修"));
    assert!(
        body.get("issues").is_none(),
        "自修后应该没有检查问题：{body}"
    );
    let prompts = seen.lock().unwrap().clone();
    assert_eq!(prompts.len(), 2, "应该只自修一次");
    assert!(prompts[1].contains("上一版不是完整 JSON"));
    assert!(prompts[1].contains("上一版原文"));
}

#[tokio::test]
pub(super) async fn novel_import_returns_story_bible_without_writing_assets() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let model = Arc::new(SequenceModel {
            outputs: vec![
                json!({
                    "summary": "末班车上捡到没有影子的少女",
                    "tone": "都市怪谈轻喜剧",
                    "characters": [
                        {"name": "林晚", "identity": "列车员", "traits": "怕黑嘴硬", "relationships": "捡到阿萤", "voice": "吐槽", "key_lines": ["票呢？"]},
                        {"name": "阿萤", "identity": "乘客", "traits": "天然", "relationships": "跟着林晚", "voice": "短句", "key_lines": ["别开灯。"]}
                    ],
                    "settings": [{"name": "末班车", "kind": "规则", "detail": "零点后只停靠有人真心想下车的站", "keys": ["末班车"]}],
                    "events": [{"chapter": "第一章", "what": "查票", "turn": "发现没有影子"}],
                    "scenes": [{"name": "末班车查票", "place": "车厢", "cast": ["林晚", "阿萤"], "what": "查票", "hook": "灯灭了"}]
                }).to_string(),
                json!({
                    "title": "长夜列车",
                    "kind": "single",
                    "logline": "一个怕黑的列车员，在末班车上捡到一位自称乘客的少女。",
                    "units": [
                        {"name": "末班车", "kind": "act", "summary": "林晚查票时捡到没有影子的阿萤。", "must_keep": ["阿萤没有影子"], "characters": ["林晚", "阿萤"], "scenes": [{"name": "末班车查票", "place": "车厢", "why": "两人第一次交锋"}]},
                        {"name": "终点站", "kind": "act", "summary": "两人在乘务室面对列车长，决定谁下车。", "must_keep": ["乘务室的灯不能关"], "characters": ["林晚", "阿萤"], "scenes": [{"name": "乘务室", "place": "乘务室", "why": "决定关不关灯"}]}
                    ],
                    "characters": [
                        {"name": "林晚", "role": "主角", "first_seen": "末班车"},
                        {"name": "阿萤", "role": "关键异类", "first_seen": "末班车"}
                    ],
                    "scene_target": 2,
                    "character_target": 2
                }).to_string(),
                json!({
                    "characters": [
                        {"name": "林晚", "aliases": ["小林子"], "tier": "core", "identity": "列车员", "first_seen": "末班车", "appearance": "", "relationships": [{"target": "阿萤", "relation": "捡到她"}], "evidence": "林晚捏着票夹", "speakable": true},
                        {"name": "阿萤", "aliases": [], "tier": "core", "identity": "乘客", "first_seen": "末班车", "appearance": "白色裙角", "relationships": [{"target": "林晚", "relation": "跟着他"}], "evidence": "座位下露出一截白色裙角", "speakable": true},
                        {"name": "列车长", "aliases": [], "tier": "support", "identity": "列车长", "first_seen": "终点站", "appearance": "", "relationships": [], "evidence": "门外传来列车长的声音", "speakable": true}
                    ],
                    "unresolved": []
                }).to_string(),
                json!({
                    "title": "长夜列车",
                    "logline": "一个怕黑的列车员，在末班车上捡到一位自称乘客的少女。",
                    "genre": ["都市", "怪谈", "轻喜剧"],
                    "tone": "轻喜剧",
                    "world": {
                        "book_name": "长夜列车",
                        "entries": novel_world_entries()
                    },
                    "outline": [
                        {"act": "第一幕", "title": "末班车", "summary": "林晚查票时捡到没有影子的阿萤。", "beats": ["查票", "发现没有影子", "藏进乘务室"], "unit": "末班车"},
                        {"act": "第二幕", "title": "终点站", "summary": "两人面对列车长，决定谁下车。", "beats": ["谈判", "关灯", "补票"], "unit": "终点站"}
                    ]
                }).to_string(),
                json!({
                    "characters": novel_import_draft()["characters"].clone()
                }).to_string(),
                json!({
                    "scenes": [
                        {"name": "末班车查票", "unit": "末班车", "mode": "group", "cast": ["林晚", "阿萤"], "scene": "午夜，旧站发出的末班车，车厢灯一闪一闪。", "goal": "查清阿萤的票，决定要不要把她藏起来。", "opening": "灯闪了一下。林晚捏着票夹，看见最后一排座位下露出一截白色裙角。他敲了敲扶手：“票。”裙角往里缩了缩。", "speaker": "林晚"},
                        {"name": "乘务室", "unit": "终点站", "mode": "single", "cast": ["林晚"], "scene": "列车尾部的乘务室，门反锁，灯绳垂在手边。", "goal": "在列车长敲门之前决定关不关灯。", "opening": "林晚把门反锁，灯绳就在手边。门外传来列车长的声音：“小林子，乘务室的灯，不能关。”", "speaker": "林晚"}
                    ]
                }).to_string(),
                json!({
                    "issues": []
                }).to_string(),
            ],
            seen: seen.clone(),
        });
    let app = test_app_with_model(model, ApiLimits::default());
    let text = "午夜十二点，末班车驶进旧站。林晚捏着票夹，看见最后一排的座位下露出一截白色裙角。他喊了两声，没有人应。".repeat(5);
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/creator/draft",
        Some(json!({
            "kind": "novel",
            "brief": "长夜列车",
            "novel": text,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["kind"], "novel");
    assert_eq!(body["draft"]["title"], "长夜列车");
    assert_eq!(
        body["draft"]["characters"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .len(),
        2,
        "{body}"
    );
    assert!(
        body["draft"]["meta"]["world_entry_count"]
            .as_u64()
            .unwrap_or(0)
            >= 5,
        "{body}"
    );
    assert_eq!(body["draft"]["start"]["scene"], "末班车查票");
    assert!(
        !body["draft"]["start"]["opening"]
            .as_str()
            .unwrap_or_default()
            .is_empty(),
        "{body}"
    );
    assert_eq!(body["draft"]["scenes"].as_array().unwrap().len(), 2);
    assert_eq!(
        body["draft"]["character_graph"]["characters"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert!(body.get("issues").is_none(), "{body}");
    assert!(body["notes"].as_str().unwrap().contains("分析 Agent 拆出"));
    assert!(
        body["notes"]
            .as_str()
            .unwrap()
            .contains("角色图谱收录 3 人")
    );
    assert!(app.store.list_characters().unwrap().is_empty());
    assert!(app.store.list_groups().unwrap().is_empty());
    assert!(!app.store.world_exists("长夜列车"));
    let prompts = seen.lock().unwrap().clone();
    assert_eq!(
        prompts.len(),
        7,
        "应该是一次分块 + 分析 + 角色图谱 + 世界观大纲 + 角色 + 场景 + 审稿"
    );
    assert!(prompts[0].contains("第 1/1 段"));
    assert!(prompts[1].contains("分析规则"), "{prompts:#?}");
    assert!(prompts[2].contains("角色图谱"), "{prompts:#?}");
    assert!(prompts[3].contains("分析 Agent 的故事单元"));
    assert!(prompts[4].contains("人物与故事单元"));
    assert!(prompts[4].contains("角色图谱"));
    assert!(prompts[5].contains("角色表"));
    assert!(prompts[6].contains("审稿"), "{prompts:#?}");
}

#[tokio::test]
pub(super) async fn novel_import_rejects_short_text_and_bad_adopt_draft() {
    let app = test_app();
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/creator/draft",
        Some(json!({ "kind": "novel", "brief": "太短", "novel": "只有几十个字。" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let mut weak = novel_import_draft();
    weak["scenes"][0]["cast"] = json!(["不存在的人"]);
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/creator/novel/adopt",
        Some(json!({ "draft": weak })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(app.store.list_characters().unwrap().is_empty());
}

#[tokio::test]
pub(super) async fn novel_adopt_writes_world_cast_and_group_scenes() {
    let app = test_app();
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/creator/novel/adopt",
        Some(json!({ "draft": novel_import_draft() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let world = body["world"].as_str().unwrap();
    assert!(app.store.world_exists(world));
    assert_eq!(body["characters"].as_array().unwrap().len(), 2);
    assert_eq!(body["scenes"].as_array().unwrap().len(), 2);
    assert!(body["entries"].as_u64().unwrap() >= 5);
    let starter = body["starter"].as_str().expect("采用结果必须返回起始场景");
    assert_eq!(body["scenes"][0]["starter"], true);
    assert_eq!(body["scenes"][0]["id"], starter);
    assert_eq!(body["scenes"][1]["starter"], false);
    assert_eq!(app.store.list_characters().unwrap().len(), 2);
    assert_eq!(app.store.list_groups().unwrap().len(), 2);
    for group in app.store.list_groups().unwrap() {
        assert_eq!(group.world_id.as_deref(), Some(world));
        assert!(!group.members.is_empty());
        assert_eq!(group.metadata["novel"]["source_title"], "长夜列车");
        assert!(group.metadata["novel"]["entry"].as_str().is_some());
        assert!(group.metadata["novel"]["exit"].as_str().is_some());
        let chats = app.store.list_group_chats(&group.id).unwrap();
        assert!(chats.contains(&"opening".to_string()), "{chats:?}");
        let chat = app.store.load_group_chat(&group.id, "opening").unwrap();
        let state = chat.scene_state().expect("采用时应写入场景状态");
        assert!(!state.location.is_empty(), "{state:?}");
        assert!(!state.present.is_empty(), "{state:?}");
        if group.id == starter {
            assert_eq!(state.location, "末班车车厢");
            assert_eq!(state.time_of_day, "午夜");
            assert_eq!(state.present.len(), 2);
        }
    }
}

#[tokio::test]
pub(super) async fn novel_scene_advance_marks_current_and_returns_next() {
    let app = test_app();
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/creator/novel/adopt",
        Some(json!({ "draft": novel_import_draft() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let first = body["scenes"][0]["id"].as_str().unwrap().to_string();
    let second = body["scenes"][1]["id"].as_str().unwrap().to_string();

    let (status, advanced) = call(
        &app,
        Method::POST,
        &format!("/api/groups/{first}/next-scene"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{advanced}");
    assert_eq!(advanced["position"], 1);
    assert_eq!(advanced["total"], 2);
    assert_eq!(advanced["next"]["id"], second);
    let current = app.store.load_group(&first).unwrap();
    assert!(
        current.metadata["novel"]["completed_at_ms"]
            .as_i64()
            .is_some()
    );

    let (status, last) = call(
        &app,
        Method::POST,
        &format!("/api/groups/{second}/next-scene"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{last}");
    assert_eq!(last["next"], serde_json::Value::Null);
    assert_eq!(last["position"], 2);
}

#[tokio::test]
pub(super) async fn novel_project_restore_keeps_current_draft_as_version() {
    let app = test_app();
    let draft = novel_import_draft();
    let (status, saved) = call(
        &app,
        Method::POST,
        "/api/creator/novel/projects",
        Some(json!({ "draft": draft, "note": "导入" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let project_id = saved["id"].as_str().unwrap().to_string();

    let mut changed = draft.clone();
    changed["title"] = json!("长夜列车·改编");
    let (status, updated) = call(
        &app,
        Method::POST,
        "/api/creator/novel/projects",
        Some(json!({
            "id": project_id,
            "draft": changed,
            "note": "改编",
            "review_state": { "角色|林晚|description": "ignored" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");

    let (status, restored) = call(
        &app,
        Method::POST,
        &format!("/api/creator/novel/projects/{project_id}/restore"),
        Some(json!({ "version": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_eq!(restored["draft"]["title"], "长夜列车");
    assert_eq!(restored["review_state"]["角色|林晚|description"], "ignored");
    assert_eq!(restored["versions"].as_array().unwrap().len(), 2);
    assert_eq!(restored["versions"][1]["note"], "回滚前自动保存");

    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/api/creator/novel/projects/{project_id}/restore"),
        Some(json!({ "version": 99 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
pub(super) async fn novel_project_search_matches_draft_and_title() {
    let app = test_app();
    let (status, first) = call(
        &app,
        Method::POST,
        "/api/creator/novel/projects",
        Some(json!({ "draft": novel_import_draft(), "note": "导入" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let (status, second) = call(
        &app,
        Method::POST,
        "/api/creator/novel/projects",
        Some(json!({
            "draft": { "title": "另一本", "logline": "完全不同的故事" },
            "note": "导入"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");

    let (status, body) = call(
        &app,
        Method::GET,
        "/api/creator/novel/search?q=%E9%98%BF%E8%90%A4",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["count"], 1);
    assert_eq!(body["results"][0]["title"], "长夜列车");
    assert!(
        body["results"][0]["matched_in"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );

    let (status, body) = call(
        &app,
        Method::GET,
        "/api/creator/novel/search?q=%E5%8F%A6%E4%B8%80%E6%9C%AC",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["count"], 1);
    assert_eq!(body["results"][0]["title"], "另一本");
    assert_eq!(body["results"][0]["matched_in"], "书名");
}

#[tokio::test]
pub(super) async fn novel_scene_facts_merge_into_worldbook_with_evidence() {
    let app = test_app();
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/creator/novel/adopt",
        Some(json!({ "draft": novel_import_draft() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let world = body["world"].as_str().unwrap();
    let group = body["scenes"][0]["id"].as_str().unwrap();
    let before = app.store.load_world(world).unwrap().entries.len();

    let (status, applied) = call(
        &app,
        Method::POST,
        &format!("/api/groups/{group}/novel/distill/apply"),
        Some(json!({
            "entries": [{
                "comment": "车票背面",
                "keys": ["车票", "票面"],
                "content": "林晚在查票时确认票面会浮现乘客最想忘记的事。",
                "kind": "item",
                "evidence": "票呢？别告诉我你又坐过站了。",
                "priority": 70
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{applied}");
    assert_eq!(applied["added"], 1);
    let book = app.store.load_world(world).unwrap();
    assert_eq!(book.entries.len(), before + 1);
    let entry = book
        .entries
        .values()
        .find(|entry| entry.comment == "车票背面")
        .expect("应写入新世界书条目");
    assert_eq!(entry.extensions["novel"]["fact"], true);
    assert_eq!(
        entry.extensions["novel"]["evidence"],
        "票呢？别告诉我你又坐过站了。"
    );
    let saved_group = app.store.load_group(group).unwrap();
    assert!(
        saved_group.metadata["novel"]["facts_synced_at_ms"]
            .as_i64()
            .is_some()
    );

    let (status, merged) = call(
        &app,
        Method::POST,
        &format!("/api/groups/{group}/novel/distill/apply"),
        Some(json!({
            "entries": [{
                "comment": "车票背面",
                "keys": ["车票"],
                "content": "补票时也必须回答票面问题。",
                "kind": "rule",
                "evidence": "无票乘客必须说出一个真实目的地。"
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{merged}");
    assert_eq!(merged["added"], 0);
    assert_eq!(merged["updated"], 1);
    let book = app.store.load_world(world).unwrap();
    let entry = book
        .entries
        .values()
        .find(|entry| entry.comment == "车票背面")
        .unwrap();
    assert!(
        entry
            .content
            .contains("【本场补充】补票时也必须回答票面问题。")
    );

    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/api/groups/{group}/novel/distill/apply"),
        Some(json!({
            "entries": [{
                "comment": "无证据",
                "keys": ["无证据"],
                "content": "这句话没有证据。"
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
pub(super) async fn novel_undo_restores_append_world_and_removes_chapter_assets() {
    let app = test_app();
    let draft = novel_import_draft();
    let (status, saved) = call(
        &app,
        Method::POST,
        "/api/creator/novel/projects",
        Some(json!({ "draft": draft, "note": "导入" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let project_id = saved["id"].as_str().unwrap();
    let (status, first) = call(
        &app,
        Method::POST,
        "/api/creator/novel/adopt",
        Some(json!({ "draft": draft, "project_id": project_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let world = first["world"].as_str().unwrap();
    let first_entries = first["entries"].as_u64().unwrap();
    let (status, second) = call(
        &app,
        Method::POST,
        "/api/creator/novel/adopt",
        Some(json!({
            "draft": novel_chapter_two_draft(),
            "target_world": world,
            "project_id": project_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(app.store.list_groups().unwrap().len(), 4);

    let (status, undone) = call(
        &app,
        Method::POST,
        &format!("/api/creator/novel/projects/{project_id}/undo"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{undone}");
    assert_eq!(undone["undone"]["append"], true);
    assert_eq!(undone["remaining_chapters"], 1);
    assert_eq!(app.store.list_groups().unwrap().len(), 2);
    assert_eq!(app.store.list_characters().unwrap().len(), 2);
    let book = app.store.load_world(world).unwrap();
    assert_eq!(book.entries.len() as u64, first_entries);

    let (status, undone) = call(
        &app,
        Method::POST,
        &format!("/api/creator/novel/projects/{project_id}/undo"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{undone}");
    assert_eq!(undone["undone"]["append"], false);
    assert_eq!(undone["remaining_chapters"], 0);
    assert!(!app.store.world_exists(world));
    assert!(app.store.list_groups().unwrap().is_empty());
    assert!(app.store.list_characters().unwrap().is_empty());

    let (status, again) = call(
        &app,
        Method::POST,
        &format!("/api/creator/novel/projects/{project_id}/undo"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{again}");
}

#[tokio::test]
pub(super) async fn novel_undo_can_rewind_to_an_earlier_chapter() {
    let app = test_app();
    let draft = novel_import_draft();
    let (status, saved) = call(
        &app,
        Method::POST,
        "/api/creator/novel/projects",
        Some(json!({ "draft": draft, "note": "导入" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let project_id = saved["id"].as_str().unwrap();
    let (status, first) = call(
        &app,
        Method::POST,
        "/api/creator/novel/adopt",
        Some(json!({ "draft": draft, "project_id": project_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let world = first["world"].as_str().unwrap();
    let (status, second) = call(
        &app,
        Method::POST,
        "/api/creator/novel/adopt",
        Some(json!({
            "draft": novel_chapter_two_draft(),
            "target_world": world,
            "project_id": project_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");

    let (status, undone) = call(
        &app,
        Method::POST,
        &format!("/api/creator/novel/projects/{project_id}/undo"),
        Some(json!({ "chapter_index": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{undone}");
    assert_eq!(undone["remaining_chapters"], 0);
    assert_eq!(undone["undone_chapters"].as_array().unwrap().len(), 2);
    assert_eq!(undone["undone_chapters"][0]["index"], 1);
    assert_eq!(undone["undone_chapters"][1]["index"], 2);
    assert!(!app.store.world_exists(world));
    assert!(app.store.list_groups().unwrap().is_empty());
    assert!(app.store.list_characters().unwrap().is_empty());

    let (status, project) = call(
        &app,
        Method::GET,
        &format!("/api/creator/novel/projects/{project_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{project}");
    assert!(project["chapters"].as_array().unwrap().is_empty());
    assert_eq!(project["adopted_world"], serde_json::Value::Null);
}

#[tokio::test]
pub(super) async fn novel_adopt_appends_chapter_and_records_project() {
    let app = test_app();
    let draft = novel_import_draft();
    let (status, saved) = call(
        &app,
        Method::POST,
        "/api/creator/novel/projects",
        Some(json!({ "draft": draft, "note": "导入" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let project_id = saved["id"].as_str().expect("保存草稿应返回项目 id");

    let (status, first) = call(
        &app,
        Method::POST,
        "/api/creator/novel/adopt",
        Some(json!({ "draft": draft, "project_id": project_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let world = first["world"].as_str().unwrap();
    assert_eq!(first["append"], false);
    assert_eq!(first["chapter_index"], 1);

    let second_draft = novel_chapter_two_draft();
    let (status, second) = call(
        &app,
        Method::POST,
        "/api/creator/novel/adopt",
        Some(json!({
            "draft": second_draft,
            "target_world": world,
            "project_id": project_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["append"], true);
    assert_eq!(second["chapter_index"], 2);
    assert_eq!(second["world"], world);
    assert_eq!(second["characters"].as_array().unwrap().len(), 2);
    assert_eq!(second["characters"][0]["reused"], true);
    assert_eq!(second["characters"][0]["name"], "林晚");
    assert_eq!(second["scenes"].as_array().unwrap().len(), 2);
    assert_eq!(app.store.list_characters().unwrap().len(), 2);
    assert_eq!(app.store.list_groups().unwrap().len(), 4);
    assert!(app.store.world_exists(world));
    let second_groups: Vec<_> = app
        .store
        .list_groups()
        .unwrap()
        .into_iter()
        .filter(|group| {
            group
                .metadata
                .pointer("/novel/chapter_index")
                .and_then(serde_json::Value::as_u64)
                == Some(2)
        })
        .collect();
    assert_eq!(second_groups.len(), 2);
    for group in &second_groups {
        assert_eq!(group.metadata["novel"]["project_id"], project_id);
        assert_eq!(group.metadata["novel"]["chapter_title"], "长夜列车·第二章");
    }

    let (status, project) = call(
        &app,
        Method::GET,
        &format!("/api/creator/novel/projects/{project_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{project}");
    assert_eq!(project["chapters"].as_array().unwrap().len(), 2);
    assert_eq!(project["adopted_world"], world);
    assert_eq!(project["title"], "长夜列车");
    assert_eq!(project["chapters"][1]["index"], 2);

    let (status, duplicate) = call(
        &app,
        Method::POST,
        "/api/creator/novel/adopt",
        Some(json!({
            "draft": second_draft,
            "target_world": world,
            "project_id": project_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{duplicate}");

    let (status, list) = call(&app, Method::GET, "/api/creator/novel/projects", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["projects"].as_array().unwrap().len(), 1);
    assert_eq!(list["projects"][0]["chapter_count"], 2);

    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/creator/novel/projects/{project_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, list) = call(&app, Method::GET, "/api/creator/novel/projects", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(list["projects"].as_array().unwrap().is_empty());
}

#[tokio::test]
pub(super) async fn novel_adopt_rolls_back_when_chapter_record_cannot_be_saved() {
    let app = test_app();
    let draft = novel_import_draft();
    let (status, saved) = call(
        &app,
        Method::POST,
        "/api/creator/novel/projects",
        Some(json!({ "draft": draft, "note": "回滚测试" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let project_id = saved["id"].as_str().unwrap();
    let (status, first) = call(
        &app,
        Method::POST,
        "/api/creator/novel/adopt",
        Some(json!({ "draft": draft, "project_id": project_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let world = first["world"].as_str().unwrap().to_string();
    let before_world = serde_json::to_value(app.store.load_world(&world).unwrap()).unwrap();
    let before_groups = app.store.list_groups().unwrap().len();
    let before_characters = app.store.list_characters().unwrap().len();
    let before_actors = app.store.list_actors().unwrap().len();

    // 把项目记录路径改成目录，模拟章节记录写入失败；采用过程必须完整回滚，
    // 不能留下半更新的世界、场景或角色。
    let project_path = app
        ._root
        .join("novel_projects")
        .join(format!("{project_id}.json"));
    std::fs::remove_file(&project_path).unwrap();
    std::fs::create_dir(&project_path).unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/creator/novel/adopt",
        Some(json!({
            "draft": novel_chapter_two_draft(),
            "target_world": world,
            "project_id": project_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert!(
        body["error"].as_str().unwrap_or_default().contains("回滚"),
        "{body}"
    );
    assert_eq!(
        serde_json::to_value(app.store.load_world(&world).unwrap()).unwrap(),
        before_world
    );
    assert_eq!(app.store.list_groups().unwrap().len(), before_groups);
    assert_eq!(
        app.store.list_characters().unwrap().len(),
        before_characters
    );
    assert_eq!(app.store.list_actors().unwrap().len(), before_actors);
}

pub(super) fn novel_world_entries() -> serde_json::Value {
    json!([
        {"comment": "长夜列车", "kind": "era", "keys": ["长夜列车", "末班车"], "content": "长夜列车是一列只在午夜后发车的城际列车，车厢永远停在第十三号站台，乘客上车后不能在中途打开车窗，否则会被站台遗忘。", "constant": true, "priority": 95, "evidence": "末班车从第十三站台发车"},
        {"comment": "车票规则", "kind": "rule", "keys": ["车票", "补票"], "content": "车票背面写着乘客最想忘记的一件事，查票时不能替别人回答票面问题；无票乘客必须说出一个真实目的地，否则列车会多出一节车厢。", "constant": false, "priority": 90, "evidence": "车票背面有字"},
        {"comment": "乘务室", "kind": "place", "keys": ["乘务室", "灯绳"], "content": "乘务室在第三节车厢尽头，灯绳只能由当班列车员拉动；灯灭后车厢里会多出一位乘客，重新点灯也不能让这位乘客消失。", "constant": false, "priority": 65, "evidence": "乘务室的灯不能关"},
        {"comment": "列车段", "kind": "faction", "keys": ["列车段", "老列车长"], "content": "列车段是长夜列车的运营者，老列车长负责处理无票乘客和失踪车厢；他们知道列车的部分规则，但不会向新列车员解释全部真相。", "constant": false, "priority": 65, "evidence": "老列车长在终点站等"},
        {"comment": "无影乘客", "kind": "conflict", "keys": ["无影乘客", "没有影子"], "content": "无影乘客是长夜列车最危险的异常：他们没有影子，能坐在任何空座上，却不能被查票；一旦被列车员确认身份，就会开始追问列车员自己的名字。", "constant": false, "priority": 55, "evidence": "阿萤没有影子"},
        {"comment": "旧事故", "kind": "history", "keys": ["旧事故", "第十三站台"], "content": "十三年前，长夜列车在第十三站台发生过一次脱轨事故，官方记录说无人伤亡；列车段内部却把那天称为“少了一车人”，旧车票至今仍在乘务室抽屉里。", "constant": false, "priority": 35, "evidence": "乘务室抽屉里的旧车票"}
    ])
}

pub(super) fn novel_import_draft() -> serde_json::Value {
    json!({
        "title": "长夜列车",
        "logline": "一个怕黑的列车员，在末班车上捡到一位自称乘客的少女。",
        "genre": ["都市", "怪谈", "轻喜剧"],
        "tone": "轻喜剧",
        "world": {
            "book_name": "长夜列车",
            "entries": novel_world_entries()
        },
        "outline": [
            {"act": "第一幕", "title": "末班车", "summary": "林晚查票时捡到没有影子的阿萤。", "beats": ["查票", "发现没有影子", "藏进乘务室"]},
            {"act": "第二幕", "title": "终点站", "summary": "两人面对列车长，决定谁下车。", "beats": ["谈判", "关灯", "补票"]}
        ],
        "characters": [
            {"name": "林晚", "tagline": "末班车列车员", "description": "怕黑，嘴硬，值最后一班车。", "personality": "吐槽役，越怕越要装镇定。", "scenario": "午夜车厢里查票。", "first_mes": "票呢？别告诉我你又坐过站了。", "mes_example": "{{user}}: 没票。\n{{char}}: 那就下车。……别真下，外面更黑。", "tags": ["主角", "列车员"], "faction": "铁路局"},
            {"name": "阿萤", "tagline": "没有影子的乘客", "description": "自称坐过站，裙角总是湿的。", "personality": "天然，短句，怕光。", "scenario": "躲在末班车最后一排座位下。", "first_mes": "别开灯。……你也没看见我的影子，对吧？", "mes_example": "{{user}}: 你是谁？\n{{char}}: 乘客。买过票的那种。", "tags": ["女主", "怪谈"], "faction": "无"}
        ],
        "scenes": [
            {"name": "末班车查票", "mode": "group", "cast": ["林晚", "阿萤"], "place": "末班车车厢", "time": "午夜", "scene": "午夜，旧站发出的末班车，车厢灯一闪一闪。", "goal": "查清阿萤的票，决定要不要把她藏起来。", "entry": "列车员开始查票", "exit": "阿萤说出目的地", "opening": "灯闪了一下。林晚捏着票夹，看见最后一排座位下露出一截白色裙角。他敲了敲扶手：“票。”裙角往里缩了缩。", "speaker": "林晚", "starter": true},
            {"name": "乘务室", "mode": "single", "cast": ["林晚"], "place": "乘务室", "time": "午夜", "scene": "列车尾部的乘务室，门反锁，灯绳垂在手边。", "goal": "在列车长敲门之前决定关不关灯。", "entry": "查票结束后回到乘务室", "exit": "灯绳被拉动", "opening": "林晚把门反锁，灯绳就在手边。门外传来列车长的声音：“小林子，乘务室的灯，不能关。”", "speaker": "林晚", "starter": false}
        ]
    })
}

pub(super) fn novel_chapter_two_draft() -> serde_json::Value {
    let mut draft = novel_import_draft();
    draft["title"] = json!("长夜列车·第二章");
    draft["logline"] = json!("林晚在无站牌的终点站月台，决定要不要让阿萤下车。");
    draft["world"]["entries"][0]["content"] = json!(
        "长夜列车这一夜没有按时刻表发车，第十三号站台的钟停在零点；上车的人都说自己买过票，但没有一个人记得票价。"
    );
    draft["world"]["entries"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "comment": "终点站月台",
                "kind": "place",
                "keys": ["终点站", "月台"],
                "content": "终点站月台没有站牌，只有一盏一直亮着的灯；列车员如果在这里下车，就会忘记自己值过哪一班车。月台广播每隔一会儿就重复一遍“请全体乘客下车”，但站台上始终只有列车员一个人，检票机却不断打印出新的车票。",
                "constant": false,
                "priority": 60,
                "evidence": "列车停在无站牌的月台"
            }));
    draft["outline"] = json!([
        {"act": "第三幕", "title": "无站牌月台", "summary": "林晚发现终点站没有站牌，阿萤却说自己到家了。", "beats": ["停车", "看见灯", "阿萤要下车"]},
        {"act": "第四幕", "title": "灯下选择", "summary": "林晚在放行和留下阿萤之间做决定。", "beats": ["查最后一张票", "阿萤说出目的地", "列车重新发车"]}
    ]);
    draft["characters"][0]["description"] =
        json!("怕黑，嘴硬，值最后一班车；这一章开始怀疑自己也是乘客。");
    draft["characters"][1]["description"] =
        json!("自称坐过站，裙角总是湿的；在终点站月台突然说自己到家了。");
    draft["scenes"] = json!([
        {"name": "无站牌月台", "mode": "group", "cast": ["林晚", "阿萤"], "place": "终点站月台", "time": "零点", "scene": "列车停在没有站牌的月台，唯一一盏灯亮着。", "goal": "确认阿萤是不是真的到家了。", "entry": "列车在终点站停稳", "exit": "阿萤走下车门", "opening": "车门打开，月台上没有站牌。阿萤提着湿透的裙角站起来：“我到了。”林晚看见灯下的影子只有自己一个。", "speaker": "林晚", "starter": true},
        {"name": "灯下补票", "mode": "single", "cast": ["林晚"], "place": "终点站月台", "time": "零点", "scene": "月台灯下，检票机还亮着。", "goal": "决定给阿萤补一张什么票。", "entry": "阿萤下车后，林晚留在灯下", "exit": "检票机吞掉最后一张票", "opening": "检票机在灯下发出轻响。林晚摸出最后一张空白票，背面慢慢浮出一行字。", "speaker": "林晚", "starter": false}
    ]);
    draft
}

#[tokio::test]
pub(super) async fn token_gate_covers_api_but_not_health() {
    // 没配令牌时一切照旧，不能因为加了闸门就让本地单机用户先配凭据。
    let open = test_app();
    let (status, _) = call(&open, Method::GET, "/api/characters", None).await;
    assert_eq!(status, StatusCode::OK);

    let gated = test_app_with_token("s3cret");
    let (status, _) = call(&gated, Method::GET, "/api/characters", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call_with_headers(
        &gated,
        Method::GET,
        "/api/characters",
        None,
        &[("x-dimworld-token", "wrong")],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _) = call_with_headers(
        &gated,
        Method::GET,
        "/api/characters",
        None,
        &[("x-dimworld-token", "s3cret")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call_with_headers(
        &gated,
        Method::GET,
        "/api/characters",
        None,
        &[("authorization", "Bearer s3cret")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 探活不该要凭据，否则外部健康检查全废。
    let (status, _) = call(&gated, Method::GET, "/api/health", None).await;
    assert_eq!(status, StatusCode::OK);

    // 头像这类 <img src> 只能把令牌放查询串。
    let (status, _) = call(&gated, Method::GET, "/api/characters?token=s3cret", None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&gated, Method::GET, "/api/characters?token=wrong", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
pub(super) async fn maintenance_gate_holds_read_lock_until_stream_body_is_dropped() {
    let app = test_app();
    let state = Arc::clone(&app.state);
    let router = Router::new()
        .route(
            "/api/hold",
            get(|| async {
                (
                    StatusCode::OK,
                    axum::body::Body::from_stream(futures_util::stream::pending::<
                        Result<Bytes, Infallible>,
                    >()),
                )
            }),
        )
        .layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            maintenance_gate,
        ));
    let response = router
        .oneshot(
            Request::builder()
                .uri("/api/hold")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    // 响应体还开着时，恢复写锁必须拿不到。
    assert!(
        tokio::time::timeout(Duration::from_millis(50), state.maintenance.write())
            .await
            .is_err(),
        "未读完的响应体必须继续持有读锁"
    );
    drop(response);
    assert!(
        tokio::time::timeout(Duration::from_millis(200), state.maintenance.write())
            .await
            .is_ok(),
        "响应体释放后写锁必须可获取"
    );
}

#[tokio::test]
pub(super) async fn media_files_follow_the_same_token_gate() {
    // TTS 音频和生成图也在 /media 下，不能因为不是 /api 就绕过令牌。
    let gated = test_app_with_token("s3cret");
    let media = gated.store.media_dir();
    std::fs::create_dir_all(&media).unwrap();
    std::fs::write(media.join("auth-probe.txt"), "media-body").unwrap();

    let (status, _) = call(&gated, Method::GET, "/media/auth-probe.txt", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, body) = call(
        &gated,
        Method::GET,
        "/media/auth-probe.txt?token=s3cret",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["raw"], "media-body");

    let open = test_app();
    let open_media = open.store.media_dir();
    std::fs::create_dir_all(&open_media).unwrap();
    std::fs::write(open_media.join("auth-probe.txt"), "open-body").unwrap();
    let (status, _) = call(&open, Method::GET, "/media/auth-probe.txt", None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
pub(super) async fn cors_stays_shut_unless_an_origin_is_configured() {
    // 默认不发表头：同源页面照常用，别人的网页读不到响应体。
    let closed = test_app();
    let request = Request::builder()
        .method(Method::GET)
        .uri("/api/health")
        .header("origin", "http://evil.example")
        .body(Body::empty())
        .unwrap();
    let response = closed.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .get("access-control-allow-origin")
            .is_none(),
        "没配白名单时不该出现 allow-origin"
    );

    // 配了白名单才放行那一个来源。
    let allowed = test_app_with_cors("http://localhost:5173");
    let request = Request::builder()
        .method(Method::GET)
        .uri("/api/health")
        .header("origin", "http://localhost:5173")
        .body(Body::empty())
        .unwrap();
    let response = allowed.router.clone().oneshot(request).await.unwrap();
    assert_eq!(
        response
            .headers()
            .get("access-control-allow-origin")
            .unwrap(),
        "http://localhost:5173"
    );
}

#[tokio::test]
pub(super) async fn creating_with_a_name_that_cleans_into_an_existing_file_is_a_conflict() {
    let app = test_app();

    // 预设：POST 是新建，撞名要 409；PUT 是覆盖，照旧 200。
    let (status, value) = call(
        &app,
        Method::POST,
        "/api/presets",
        Some(json!({ "name": "我的预设~", "preset": {} })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert_eq!(value["name"], "我的预设");

    let (status, value) = call(
        &app,
        Method::POST,
        "/api/presets",
        Some(json!({ "name": "我的预设!", "preset": {} })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");

    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/presets/%E6%88%91%E7%9A%84%E9%A2%84%E8%AE%BE",
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 世界书：POST 一个清洗后同名的名字要 409，PUT 覆盖才能过。
    let book = json!({ "entries": {} });
    let (status, value) = call(
        &app,
        Method::POST,
        "/api/worlds/%E5%8C%97%E5%A2%83~",
        Some(book.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert_eq!(value["name"], "北境");

    let (status, value) = call(
        &app,
        Method::POST,
        "/api/worlds/%E5%8C%97%E5%A2%83%21",
        Some(book.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");

    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/worlds/%E5%8C%97%E5%A2%83",
        Some(book),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 会话：已有 ab 时，a.b 会被 safe_id 改写成 ab，必须拦住而不是覆盖。
    app.store
        .save_chat("Lyra", "ab", &ChatFile::default())
        .unwrap();
    let empty_chat = serde_json::to_value(ChatFile::default()).unwrap();
    let (status, value) = call(
        &app,
        Method::POST,
        "/api/chats/Lyra/a.b",
        Some(empty_chat.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");

    // 改写后不撞名的还能建。
    let (status, value) = call(&app, Method::POST, "/api/chats/Lyra/c.d", Some(empty_chat)).await;
    assert_eq!(status, StatusCode::OK, "{value}");
}

#[tokio::test]
pub(super) async fn editing_or_deleting_message_drops_its_vector_index() {
    let app = test_app();
    let mut chat = ChatFile::default();
    chat.messages
        .push(ChatMessage::user("Traveler", "编辑前的旧正文"));
    app.store.save_chat("lyra", "default", &chat).unwrap();

    let vector = app.state.services.vectors.index_path("lyra", "default");
    std::fs::create_dir_all(vector.parent().unwrap()).unwrap();

    std::fs::write(&vector, b"[]").unwrap();
    let (status, body) = call(
        &app,
        Method::PATCH,
        "/api/chats/lyra/default/messages/0",
        Some(json!({ "mes": "编辑后的新正文" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["messages"][0]["mes"], "编辑后的新正文");
    assert!(!vector.exists(), "编辑消息后旧向量索引必须删除");

    std::fs::write(&vector, b"[]").unwrap();
    let (status, body) = call(
        &app,
        Method::DELETE,
        "/api/chats/lyra/default/messages/0",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!vector.exists(), "删除消息后旧向量索引必须删除");
}

#[tokio::test]
pub(super) async fn deleting_group_drops_all_group_vector_indexes() {
    let app = test_app();
    let group = Group {
        id: "g".into(),
        name: "测试群".into(),
        ..Default::default()
    };
    app.store.save_group(&group).unwrap();
    app.store
        .save_group_chat("g", "default", &ChatFile::default())
        .unwrap();
    let vectors = app
        .state
        .services
        .vectors
        .index_path("group-g", "default")
        .parent()
        .unwrap()
        .to_path_buf();
    std::fs::create_dir_all(&vectors).unwrap();
    let vector_file = vectors.join("default.json");
    std::fs::write(&vector_file, b"[]").unwrap();

    let (status, body) = call(&app, Method::DELETE, "/api/groups/g/chats/default", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!vector_file.exists(), "删除群会话后对应向量索引必须移除");
    assert!(app.store.load_group("g").is_ok());

    app.store
        .save_group_chat("g", "default-2", &ChatFile::default())
        .unwrap();
    let second_vector = vectors.join("default-2.json");
    std::fs::write(&second_vector, b"[]").unwrap();

    let (status, body) = call(&app, Method::DELETE, "/api/groups/g", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!vectors.exists(), "删除群后整个群向量目录必须移除");
    assert!(app.store.load_group("g").is_err());
}

#[tokio::test]
pub(super) async fn chat_rename_delete_over_http() {
    let app = test_app();
    app.store
        .save_chat("Lyra", "default", &ChatFile::default())
        .unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/chats/Lyra/default/rename",
        Some(json!({ "name": "snow-road" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["chat_id"], "snow-road");
    assert_eq!(app.store.list_chats("Lyra").unwrap(), vec!["snow-road"]);

    let (status, _) = call(
        &app,
        Method::POST,
        "/api/chats/Lyra/snow-road/rename",
        Some(json!({ "name": "default" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = call(&app, Method::DELETE, "/api/chats/Lyra/default", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(app.store.list_chats("Lyra").unwrap().is_empty());

    let (status, _) = call(&app, Method::DELETE, "/api/chats/Lyra/default", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
pub(super) async fn quick_replies_and_regex_rules_validate_over_http() {
    let app = test_app();
    let replies = json!([
        { "id": "continue", "label": "继续", "message": "请继续。" }
    ]);
    let (status, _) = call(&app, Method::PUT, "/api/quick-replies", Some(replies)).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = call(&app, Method::GET, "/api/quick-replies", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body[0]["label"], "继续");

    let bad = json!([
        { "id": "oops", "name": "坏规则", "pattern": "(", "replacement": "", "enabled": true, "target": "both" }
    ]);
    let (status, _) = call(&app, Method::PUT, "/api/regex-rules", Some(bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let good = json!([
        { "id": "strip-ooc", "name": "去旁白", "pattern": "（OOC：.*?）", "replacement": "", "enabled": true, "target": "assistant" }
    ]);
    let (status, _) = call(&app, Method::PUT, "/api/regex-rules", Some(good)).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = call(&app, Method::GET, "/api/regex-rules", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body[0]["target"], "assistant");
}

#[tokio::test]
pub(super) async fn quota_reservation_blocks_concurrent_overcommit() {
    let app = test_app_with_limits(ApiLimits::daily_token_limit(100));
    let first = match reserve_token_quota_for(&app.state, 80).await {
        Ok(reservation) => reservation,
        Err(err) => panic!("首笔预扣应成功: {}", err.message),
    };
    let err = match reserve_token_quota_for(&app.state, 30).await {
        Ok(_) => panic!("第二笔不能穿透剩余额度"),
        Err(err) => err,
    };
    assert_eq!(err.status, StatusCode::TOO_MANY_REQUESTS);
    drop(first);

    match reserve_token_quota_for(&app.state, 30).await {
        Ok(reservation) => reservation.settle().await,
        Err(err) => panic!("首笔释放后应可重新预扣: {}", err.message),
    }
}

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
    async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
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
    async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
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
    async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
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
    async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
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
pub(super) async fn chat_mind_card_can_be_edited_and_reset() {
    let app = new_lyra_app(Arc::new(EmptyModel));
    seed_chat(&app, Vec::new());
    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/chats/lyra/default/mind/lyra",
        Some(json!({
            "desire": "今晚必须问出那把旧剑的来历",
            "fear": "问急了，她会连夜离开",
            "mood": "压着火",
            "unresolved": "她袖口里的那块布是什么"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["card"]["desire"], "今晚必须问出那把旧剑的来历");
    assert_eq!(body["card"]["manual"], true);

    let chat = app.store.load_chat("lyra", "default").unwrap();
    let card = &chat.header["chat_metadata"]["dimworld_mind"]["actors"]["lyra"];
    assert_eq!(card["manual"], true);
    assert_eq!(card["fear"], "问急了，她会连夜离开");

    // 编辑过的卡不能被自动归纳盖掉。
    let (status, body) = call(
        &app,
        Method::DELETE,
        "/api/chats/lyra/default/mind/lyra",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["reset"], true);
    let chat = app.store.load_chat("lyra", "default").unwrap();
    assert!(chat.header["chat_metadata"]["dimworld_mind"]["actors"]
        .as_object()
        .map(|actors| actors.is_empty())
        .unwrap_or(true));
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
    assert_eq!(body["scene"]["time_of_day"], "傍晚");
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
    assert_eq!(body["scene"]["day"], 2.0);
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
    assert_eq!(scene.day, Some(3.0));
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
