// Agent 面板的纯展示小工具：状态标签、JSON 折叠、时间与 id 截断。

const STATUS_LABELS: Record<string, string> = {
  running: "运行中",
  completed: "已完成",
  cancelled: "已取消",
  max_steps: "步数用尽",
  max_tool_calls: "工具调用用尽",
  failed: "失败",
  timeout: "超时",
};

export function statusLabel(status: string | undefined) {
  return STATUS_LABELS[status || ""] || status || "未知";
}

export function statusClass(status: string | undefined) {
  return ["running", "completed", "failed", "timeout"].includes(status || "")
    ? status
    : status === "cancelled"
      ? "failed"
      : "";
}

export function pretty(value: unknown) {
  if (value === undefined) return "";
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
}

export function formatTime(ms: unknown) {
  const value = Number(ms);
  if (!Number.isFinite(value) || value <= 0) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "—";
  return date.toLocaleString("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function shortId(id: unknown) {
  const text = String(id || "");
  return text.length > 14 ? `${text.slice(0, 8)}…${text.slice(-4)}` : text || "—";
}