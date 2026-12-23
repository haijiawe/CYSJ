// MCP 展示辅助：时间格式化与服务器摘要元信息。
import type { McpServer } from "./agent-types.ts";

export function formatMcpTime(ms: unknown) {
  if (!ms) return "";
  const time = new Date(Number(ms));
  return Number.isNaN(time.getTime()) ? "" : time.toLocaleTimeString("zh-CN", { hour12: false });
}

export function mcpServerMeta(server: McpServer) {
  return [
    server.transport || "stdio",
    server.enabled === false ? "停用" : "启用",
    server.permission === "write" ? "写" : "读",
    server.tool_prefix ? String(server.tool_prefix) : "",
    Number(server.tool_count) ? `${server.tool_count} 工具` : "",
    server.oauth ? (server.oauth_authorized ? "已授权" : "待授权") : "",
  ]
    .filter(Boolean)
    .join(" · ");
}