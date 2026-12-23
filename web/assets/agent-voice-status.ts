// Agent 语音 · 运行状态中文标签。
const STATUS_LABELS: Record<string, string> = {
  completed: "已完成",
  running: "运行中",
  cancelled: "已取消",
  max_steps: "步数用尽",
  max_tool_calls: "工具调用用尽",
  failed: "失败",
  timeout: "超时",
};

export function runStatusLabel(status: string | undefined | null): string {
  return STATUS_LABELS[String(status || "")] || "结束";
}