//! API 集成测试：part2

use super::*;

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
