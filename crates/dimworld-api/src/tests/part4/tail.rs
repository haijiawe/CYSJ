//! API 集成测试：part4

use super::*;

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
