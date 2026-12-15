use super::part1b::{novel_chapter_two_draft, novel_import_draft, novel_world_entries};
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
    let suggestion = advanced["next"]["suggestion"].as_str().unwrap();
    assert!(suggestion.contains("乘务室"), "{suggestion}");
    assert!(
        suggestion.contains("本场目标：在列车长敲门之前决定关不关灯"),
        "{suggestion}"
    );
    assert!(
        suggestion.contains("开场切入：查票结束后回到乘务室"),
        "{suggestion}"
    );
    assert!(suggestion.contains("结束信号：灯绳被拉动"), "{suggestion}");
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
            "review_state": { "角色|林晚|description": "ignored", "角色|阿萤|description": "accepted" }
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
    assert_eq!(
        restored["review_state"]["角色|阿萤|description"],
        "accepted"
    );

    let (status, rejected) = call(
        &app,
        Method::POST,
        "/api/creator/novel/projects",
        Some(json!({
            "id": project_id,
            "draft": draft.clone(),
            "review_state": { "角色|林晚|description": "maybe" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{rejected}");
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
            }],
            "message_count": 9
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
    assert_eq!(
        saved_group.metadata["novel"]["facts_synced_message_count"],
        9
    );
    assert_eq!(applied["message_count"], 9);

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
