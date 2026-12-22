// Agent 值守 · 数据类型与状态文案辅助。
import type { AgentRun } from "./agent-types.ts";

export type WatchStatus = "queued" | "running" | "completed" | "failed" | "cancelled";
export type WatchMode = "read" | "write";
export type WatchTab = "now" | "tasks";

export interface WatchTaskSummary {
  id: string;
  goal: string;
  goal_chars: number;
  mode: WatchMode;
  status: WatchStatus;
  created_at_ms: number;
  started_at_ms: number;
  finished_at_ms: number;
  run_id: string | null;
  error: string | null;
  steps: number;
  tool_calls: number;
  answer_chars: number;
  attempts: number;
}

export interface WatchTask {
  id: string;
  goal: string;
  context?: string | null;
  mode: WatchMode;
  status: WatchStatus;
  created_at_ms: number;
  started_at_ms: number;
  finished_at_ms: number;
  run_id: string | null;
  answer: string | null;
  error: string | null;
  steps: number;
  tool_calls: number;
  prompt_tokens: number;
  completion_tokens: number;
  attempts: number;
}

export interface ApprovalPreview {
  kind?: string;
  path?: string | null;
  headline?: string;
  diff?: string | null;
  detail?: string | null;
  truncated?: boolean;
}

export interface PendingWatchApproval {
  approval_id: string;
  run_id: string;
  tool: string;
  arguments: unknown;
  step: number;
  actor_id?: string;
  chat_id?: string;
  requested_at_ms: number;
  preview?: ApprovalPreview;
}

export interface WatchTaskList {
  tasks: WatchTaskSummary[];
  active: number;
  queued: number;
  workspace: string;
  max_tasks: number;
  read_only: boolean;
  write_approval: boolean;
  modes: WatchMode[];
}

export interface WatchTaskDetail {
  task: WatchTask;
  run: AgentRun | null;
  workspace: string;
  read_only: boolean;
  write_approval: boolean;
  approvals: PendingWatchApproval[];
}

export interface WatchCreateResponse {
  task: WatchTask;
  read_only: boolean;
  write_approval: boolean;
}


const STATUS_LABELS: Record<WatchStatus, string> = {
  queued: "排队中",
  running: "调查中",
  completed: "已完成",
  failed: "失败",
  cancelled: "已取消",
};

export const MODE_LABELS: Record<WatchMode, string> = {
  read: "只读",
  write: "可写",
};

export function taskMode(task: { mode?: string }): WatchMode {
  return task.mode === "write" ? "write" : "read";
}

export function statusLabel(status: string): string {
  return STATUS_LABELS[status as WatchStatus] || status || "未知";
}

export function statusTone(status: string): string {
  if (status === "queued") return "is-queued";
  if (status === "running") return "is-running";
  if (status === "completed") return "is-completed";
  if (status === "failed") return "is-failed";
  return "is-cancelled";
}


export function shortId(value: unknown): string {
  const id = String(value || "");
  return id.length > 14 ? `${id.slice(0, 8)}…${id.slice(-4)}` : id || "—";
}

export function taskTitle(task: { goal: string }): string {
  const firstLine = task.goal.split(/\r?\n/).map((line) => line.trim()).find(Boolean) || "未命名任务";
  return firstLine.length > 42 ? `${firstLine.slice(0, 42)}…` : firstLine;
}

