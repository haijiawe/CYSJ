use dimworld_agent::{ToolContext, load_mcp_config};
use serde_json::json;

#[tokio::test]
async fn config_file_spawns_stdio_and_injects_prefixed_tool() {
    let executable = env!("CARGO_BIN_EXE_mcp_test_server");
    let root = std::env::temp_dir().join(format!("dimworld-mcp-config-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let config_path = root.join("mcp.json");
    let config = json!({
        "servers": [{
            "name": "fixture",
            "transport": "stdio",
            "command": executable,
            "permission": "read",
            "tool_prefix": "test.",
            "timeout_ms": 10000,
            "capabilities": ["process"]
        }]
    });
    std::fs::write(&config_path, serde_json::to_vec_pretty(&config).unwrap()).unwrap();

    let report = load_mcp_config(&config_path)
        .await
        .expect("配置文件应启动 stdio server");
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert_eq!(report.connected.len(), 1);
    assert_eq!(report.tools.len(), 1);
    assert_eq!(report.tools[0].spec().name, "test.echo");
    assert_eq!(
        report.tools[0].spec().capabilities,
        vec![dimworld_agent::ToolCapability::Process]
    );
    let output = report.tools[0]
        .call(json!({"text": "配置加载"}), &ToolContext::default())
        .await
        .expect("MCP 工具应可调用");
    assert_eq!(output["content"][0]["text"], "echo: 配置加载");

    drop(report);
    let _ = std::fs::remove_dir_all(&root);
}
