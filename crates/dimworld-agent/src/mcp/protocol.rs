//! MCP tools/list 响应解析与工具结果文本提取。

use super::client::DiscoveredTool;
use super::*;

pub(super) struct McpToolsPage {
    pub(super) tools: Vec<DiscoveredTool>,
    pub(super) next_cursor: Option<String>,
}

pub(super) fn parse_tools(
    result: &Value,
    permission: ToolPermission,
    tool_prefix: &str,
    capabilities: &[ToolCapability],
) -> Result<McpToolsPage, McpError> {
    let tools = result
        .get("tools")
        .and_then(Value::as_array)
        .ok_or_else(|| McpError::Protocol("tools/list result 缺少 tools 数组".into()))?;
    let mut specs = Vec::with_capacity(tools.len());
    for tool in tools {
        let name = tool
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| McpError::Protocol("MCP 工具缺少非空 name".into()))?;
        let description = tool
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let input_schema = tool
            .get("inputSchema")
            .cloned()
            .unwrap_or_else(|| json!({"type": "object"}));
        if !input_schema.is_object() {
            return Err(McpError::Protocol(format!(
                "MCP 工具 {name} 的 inputSchema 不是对象"
            )));
        }
        let annotations = tool.get("annotations");
        let read_only = annotations
            .and_then(|value| value.get("readOnlyHint"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let destructive = annotations
            .and_then(|value| value.get("destructiveHint"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let permission = if read_only {
            ToolPermission::Read
        } else if destructive {
            ToolPermission::Write
        } else {
            permission
        };
        specs.push(DiscoveredTool {
            remote_name: name.to_string(),
            spec: ToolSpec::new(
                format!("{tool_prefix}{name}"),
                description,
                input_schema,
                permission,
            )
            .with_capabilities(capabilities.to_vec()),
        });
    }
    let next_cursor = result
        .get("nextCursor")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|cursor| !cursor.is_empty())
        .map(str::to_string);
    Ok(McpToolsPage {
        tools: specs,
        next_cursor,
    })
}

pub(super) fn content_text(result: &Value) -> String {
    result
        .get("content")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}
