//! API 集成测试：part3

use super::*;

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
