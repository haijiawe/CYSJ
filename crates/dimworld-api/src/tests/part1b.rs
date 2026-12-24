// part1 的后续用例，拆分只为控制单文件长度。

use super::*;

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

    // 查询串令牌只给媒体/头像/流式 GET 用；普通 JSON API 不能把令牌塞 URL。
    let (status, _) = call(&gated, Method::GET, "/api/characters?token=s3cret", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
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
pub(super) async fn create_backup_takes_write_guard_without_deadlocking() {
    let app = test_app();
    let chat = dimworld_domain::ChatFile {
        messages: vec![dimworld_domain::ChatMessage::user("Traveler", "备份一致性")],
        ..Default::default()
    };
    app.store.save_chat("hero", "main", &chat).unwrap();
    let (status, body) = tokio::time::timeout(
        Duration::from_secs(5),
        call(
            &app,
            Method::POST,
            "/api/backups",
            Some(json!({"label": "lock-check"})),
        ),
    )
    .await
    .expect("创建备份不应在维护锁上自锁");
    assert_eq!(status, StatusCode::OK);
    let id = body["backup"]["id"].as_str().expect("备份 id");
    assert!(!id.is_empty());
    // 请求结束后维护写锁应能重新拿到，证明锁已释放。
    assert!(
        tokio::time::timeout(Duration::from_millis(200), app.state.maintenance.write())
            .await
            .is_ok()
    );
}

#[tokio::test]
pub(super) async fn concurrent_chat_writes_and_backups_keep_header_message_consistent() {
    let app = test_app();
    let chat_at = |generation: usize| dimworld_domain::ChatFile {
        header: json!({"chat_metadata": {"title": format!("gen-{generation}")}}),
        messages: vec![dimworld_domain::ChatMessage::user(
            "Traveler",
            format!("gen-{generation}"),
        )],
        ..Default::default()
    };
    app.store.save_chat("hero", "main", &chat_at(0)).unwrap();

    let writer = async {
        for generation in 1..=20usize {
            let (status, body) = call(
                &app,
                Method::POST,
                "/api/chats/hero/main",
                Some(serde_json::to_value(chat_at(generation)).unwrap()),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "写入第 {generation} 代: {body}");
            tokio::task::yield_now().await;
        }
    };
    let backupper = async {
        for index in 0..4usize {
            tokio::time::sleep(Duration::from_millis(3)).await;
            let (status, body) = call(
                &app,
                Method::POST,
                "/api/backups",
                Some(json!({"label": format!("stress-{index}")})),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "第 {index} 次备份: {body}");
        }
    };
    tokio::join!(writer, backupper);

    let backups_dir = app.store.root().join("backups");
    let mut checked = 0usize;
    for entry in std::fs::read_dir(&backups_dir).unwrap() {
        let dir = entry.unwrap().path();
        if !dir.is_dir() {
            continue;
        }
        let chat_path = dir.join("chats/hero/main.jsonl");
        let text = std::fs::read_to_string(&chat_path)
            .unwrap_or_else(|err| panic!("备份 {} 缺少会话正文: {err}", dir.display()));
        let mut lines = text.lines();
        let header: serde_json::Value =
            serde_json::from_str(lines.next().expect("header 行")).unwrap();
        let message: serde_json::Value =
            serde_json::from_str(lines.next().expect("message 行")).unwrap();
        let title = header["chat_metadata"]["title"].as_str().expect("标题");
        let mes = message["mes"].as_str().expect("正文");
        assert_eq!(
            title,
            mes,
            "备份 {} 的 header 与消息正文来自不同写入代",
            dir.display()
        );
        assert_eq!(lines.count(), 0, "写入的是一问一答，不应有多余行");
        checked += 1;
    }
    assert!(checked >= 2, "并发期间应至少完成 2 次备份，实际 {checked}");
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

    let (status, _) = call(
        &gated,
        Method::POST,
        "/media/auth-probe.txt?token=s3cret",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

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
    assert_eq!(body["message"]["mes"], "编辑后的新正文");
    assert_eq!(body["total"], 1);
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
pub(super) async fn rollback_endpoint_cuts_chat_in_place() {
    let app = test_app();
    let mut chat = ChatFile::default();
    for text in ["one", "two", "three", "four"] {
        chat.messages.push(ChatMessage::user("Traveler", text));
    }
    app.store.save_chat("lyra", "default", &chat).unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/chats/lyra/default/rollback",
        Some(serde_json::json!({ "message_index": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 2);
    assert_eq!(
        app.store
            .load_chat("lyra", "default")
            .unwrap()
            .messages
            .len(),
        2
    );

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/chats/lyra/default/rollback",
        Some(serde_json::json!({ "message_index": 7 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(
        app.store
            .load_chat("lyra", "default")
            .unwrap()
            .messages
            .len(),
        2
    );
}

#[tokio::test]
pub(super) async fn snapshots_endpoint_lists_and_restores() {
    let app = test_app();
    let mut chat = ChatFile::default();
    for text in ["one", "two", "three"] {
        chat.messages.push(ChatMessage::user("Traveler", text));
    }
    app.store.save_chat("lyra", "default", &chat).unwrap();

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/chats/lyra/default/rollback",
        Some(serde_json::json!({ "message_index": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = call(&app, Method::GET, "/api/chats/lyra/default/snapshots", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let list = body.as_array().expect("返回快照数组");
    assert_eq!(list.len(), 1);
    let id = list[0]["id"].as_str().unwrap().to_string();

    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/api/chats/lyra/default/snapshots/{id}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["messages"].as_array().map(Vec::len), Some(3));
    assert_eq!(
        app.store
            .load_chat("lyra", "default")
            .unwrap()
            .messages
            .len(),
        3
    );

    let (status, _) = call(
        &app,
        Method::POST,
        "/api/chats/lyra/default/snapshots/default-1-2-nope/restore",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
pub(super) async fn chat_lineage_endpoint_lists_branch_tree() {
    let app = test_app();
    let mut chat = ChatFile::default();
    for text in ["one", "two", "three"] {
        chat.messages.push(ChatMessage::user("Traveler", text));
    }
    app.store.save_chat("lyra", "default", &chat).unwrap();
    app.store
        .create_branch("lyra", "default", 1, Some("alt"))
        .unwrap();
    app.store
        .create_branch("lyra", "alt", 1, Some("alt_deep"))
        .unwrap();

    let (status, body) = call(&app, Method::GET, "/api/characters/lyra/chat-lineage", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let nodes = body.as_array().expect("返回节点数组");
    assert_eq!(nodes.len(), 3);
    let main = nodes
        .iter()
        .find(|node| node["chat_id"] == "default")
        .unwrap();
    assert_eq!(main["parent"], serde_json::Value::Null);
    assert_eq!(main["children"], 1);
    let alt = nodes.iter().find(|node| node["chat_id"] == "alt").unwrap();
    assert_eq!(alt["parent"], "default");
    assert_eq!(alt["branch_at"], 1);
    assert_eq!(alt["branch_name"], "alt");
    assert_eq!(alt["children"], 1);
    let deep = nodes
        .iter()
        .find(|node| node["chat_id"] == "alt_deep")
        .unwrap();
    assert_eq!(deep["parent"], "alt");
    assert_eq!(deep["children"], 0);

    let (status, body) = call(
        &app,
        Method::GET,
        "/api/characters/unknown/chat-lineage",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body.as_array().map(Vec::len), Some(0));
}

/// 消息级 id：读出来要带、且互不相同；改/删/回滚/分叉都能按 id 定位；
/// 认不出的 id 一律 404，纯数字下标照旧。
#[tokio::test]
pub(super) async fn messages_can_be_addressed_by_id() {
    let app = test_app();
    let mut chat = ChatFile::default();
    for text in ["one", "two", "three"] {
        chat.messages.push(ChatMessage::user("Traveler", text));
    }
    app.store.save_chat("lyra", "default", &chat).unwrap();

    let (status, body) = call(&app, Method::GET, "/api/chats/lyra/default", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let ids: Vec<String> = body["messages"]
        .as_array()
        .expect("返回消息数组")
        .iter()
        .map(|message| message["id"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(ids.len(), 3);
    assert!(ids.iter().all(|id| !id.is_empty()), "{body}");
    assert_ne!(ids[0], ids[1]);
    assert_ne!(ids[1], ids[2]);

    // 改：按 id 命中第 2 条。
    let (status, body) = call(
        &app,
        Method::PATCH,
        &format!("/api/chats/lyra/default/messages/{}", ids[1]),
        Some(serde_json::json!({ "mes": "two（改）" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["message"]["mes"], "two（改）");
    assert_eq!(body["message"]["id"], ids[1]);
    assert_eq!(body["total"], 3);

    // 分叉：按 id 定位，返回的 message_index 要对得上。
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/chats/lyra/default/branch",
        Some(serde_json::json!({ "message_id": ids[1], "name": "by-id" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["message_index"], 1);
    assert_eq!(body["source_chat"], "default");
    assert_eq!(body["chat_id"], "by-id");

    // 删除：按 id 删掉第 3 条，剩下的还是那两条。
    let (status, body) = call(
        &app,
        Method::DELETE,
        &format!("/api/chats/lyra/default/messages/{}", ids[2]),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 2);
    // 回读整份，确认删掉的确实是第 3 条，不是别的。
    let (status, body) = call(&app, Method::GET, "/api/chats/lyra/default", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let left: Vec<String> = body["messages"]
        .as_array()
        .expect("返回消息数组")
        .iter()
        .map(|message| message["id"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(left, vec![ids[0].clone(), ids[1].clone()]);

    // 认不出的 id：改、删、回滚都是 404，不能悄悄改到别的消息上。
    for (method, path, body) in [
        (
            Method::PATCH,
            "/api/chats/lyra/default/messages/ghost-id".to_string(),
            Some(serde_json::json!({ "mes": "不该落地" })),
        ),
        (
            Method::DELETE,
            "/api/chats/lyra/default/messages/ghost-id".to_string(),
            None,
        ),
    ] {
        let (status, body) = call(&app, method, &path, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path} -> {body}");
    }
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/chats/lyra/default/rollback",
        Some(serde_json::json!({ "message_id": "ghost-id" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    // 回滚：按 id 留到第 1 条为止。
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/chats/lyra/default/rollback",
        Some(serde_json::json!({ "message_id": ids[0] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 1);

    // 纯数字下标还必须能用（老客户端不变）。
    let (status, body) = call(
        &app,
        Method::PATCH,
        "/api/chats/lyra/default/messages/0",
        Some(serde_json::json!({ "mes": "one（改）" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["message"]["mes"], "one（改）");

    // 书签也按 id 定位：消息被截掉之后书签仍能说清自己指的是哪一条。
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/chats/lyra/default/bookmarks",
        Some(serde_json::json!({ "message_id": ids[0], "label": "开场" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let bookmarks = body["bookmarks"].as_array().expect("返回书签数组");
    assert_eq!(bookmarks.len(), 1);
    assert_eq!(bookmarks[0]["message_index"], 0);
    assert_eq!(bookmarks[0]["message_id"], ids[0]);
    assert_eq!(bookmarks[0]["label"], "开场");
}
