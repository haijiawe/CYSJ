use std::sync::Arc;

use dimworld_agent::{McpClient, McpServerConfig, ToolContext};
use serde_json::json;

#[tokio::test]
async fn spawn_stdio_server_handshakes_lists_and_calls_tool() {
    let executable = env!("CARGO_BIN_EXE_mcp_test_server");
    let client = Arc::new(
        McpClient::spawn_stdio(McpServerConfig::new(executable).timeout_ms(10_000))
            .await
            .expect("MCP 子进程应完成握手"),
    );

    let specs = client.tool_specs();
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0].name, "echo");

    let tools = client.into_tools();
    assert_eq!(tools.len(), 1);
    let output = tools[0]
        .call(json!({"text": "你好"}), &ToolContext::default())
        .await
        .expect("真实 stdio 子进程应返回工具结果");
    assert_eq!(output["content"][0]["text"], "echo: 你好");
    assert_eq!(output["isError"], false);
}

#[cfg(windows)]
#[tokio::test]
async fn spawn_stdio_app_container_handshakes_lists_and_calls_tool() {
    let executable = env!("CARGO_BIN_EXE_mcp_test_server");
    let work_dir = std::env::temp_dir().join(format!(
        "dimworld-mcp-appcontainer-{}",
        std::process::id()
    ));
    let bin_dir = std::env::temp_dir().join(format!(
        "dimworld-mcp-appcontainer-bin-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&work_dir);
    let _ = std::fs::remove_dir_all(&bin_dir);
    std::fs::create_dir_all(&work_dir).expect("创建 MCP 工作目录");
    std::fs::create_dir_all(&bin_dir).expect("创建 MCP 命令目录");
    let server = bin_dir.join("mcp_test_server.exe");
    std::fs::copy(executable, &server).expect("复制 MCP 测试服务端");
    let client = Arc::new(
        McpClient::spawn_stdio(
            McpServerConfig::new(server.to_string_lossy().to_string())
                .timeout_ms(10_000)
                .work_dir(&work_dir)
                .app_container()
                .app_container_root(&work_dir),
        )
        .await
        .expect("AppContainer MCP 子进程应完成握手"),
    );

    let specs = client.tool_specs();
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0].name, "echo");
    let tools = client.into_tools();
    let output = tools[0]
        .call(json!({"text": "沙箱"}), &ToolContext::default())
        .await
        .expect("AppContainer MCP 子进程应返回工具结果");
    assert_eq!(output["content"][0]["text"], "echo: 沙箱");
    assert_eq!(output["isError"], false);
    drop(tools);
    drop(client);
    let _ = std::fs::remove_dir_all(&bin_dir);
    let _ = std::fs::remove_dir_all(&work_dir);
}
