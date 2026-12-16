// 项目值守：挂在 Agent 工作台右侧的常驻协作栏。
// 角色 Agent 负责演戏，这里接项目任务；不绑 actor、chat 或 role。

import { errorMessage, getJSON, postJSON, toast } from "./shared.ts";
import type { AgentRun } from "./agent-types.ts";
import { askConfirm } from "./dialog-overlay.ts";

type WatchStatus = "queued" | "running" | "completed" | "failed" | "cancelled";
type WatchMode = "read" | "write";
type WatchTab = "now" | "tasks";

interface WatchTaskSummary {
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

interface WatchTask {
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

interface ApprovalPreview {
  kind?: string;
  path?: string | null;
  headline?: string;
  diff?: string | null;
  detail?: string | null;
  truncated?: boolean;
}

interface PendingWatchApproval {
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

interface WatchTaskList {
  tasks: WatchTaskSummary[];
  active: number;
  queued: number;
  workspace: string;
  max_tasks: number;
  read_only: boolean;
  write_approval: boolean;
  modes: WatchMode[];
}

interface WatchTaskDetail {
  task: WatchTask;
  run: AgentRun | null;
  workspace: string;
  read_only: boolean;
  write_approval: boolean;
  approvals: PendingWatchApproval[];
}

interface WatchCreateResponse {
  task: WatchTask;
  read_only: boolean;
  write_approval: boolean;
}

const $id = <T extends HTMLElement>(id: string): T | null =>
  document.getElementById(id) as T | null;

function node<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = "",
  text = "",
): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  if (className) element.className = className;
  if (text) element.textContent = text;
  return element;
}

const STATUS_LABELS: Record<WatchStatus, string> = {
  queued: "排队中",
  running: "调查中",
  completed: "已完成",
  failed: "失败",
  cancelled: "已取消",
};

const MODE_LABELS: Record<WatchMode, string> = {
  read: "只读",
  write: "可写",
};

function taskMode(task: { mode?: string }): WatchMode {
  return task.mode === "write" ? "write" : "read";
}

function statusLabel(status: string): string {
  return STATUS_LABELS[status as WatchStatus] || status || "未知";
}

function statusTone(status: string): string {
  if (status === "queued") return "is-queued";
  if (status === "running") return "is-running";
  if (status === "completed") return "is-completed";
  if (status === "failed") return "is-failed";
  return "is-cancelled";
}

function formatTime(ms: unknown): string {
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

function shortId(value: unknown): string {
  const id = String(value || "");
  return id.length > 14 ? `${id.slice(0, 8)}…${id.slice(-4)}` : id || "—";
}

function taskTitle(task: { goal: string }): string {
  const firstLine = task.goal.split(/\r?\n/).map((line) => line.trim()).find(Boolean) || "未命名任务";
  return firstLine.length > 42 ? `${firstLine.slice(0, 42)}…` : firstLine;
}

function appendInline(parent: HTMLElement, text: string): void {
  const pattern = /(\*\*[^*]+\*\*|`[^`]+`)/g;
  let last = 0;
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(text))) {
    if (match.index > last) parent.append(document.createTextNode(text.slice(last, match.index)));
    const token = match[0];
    if (token.startsWith("**")) {
      parent.append(node("strong", "", token.slice(2, -2)));
    } else {
      parent.append(node("code", "", token.slice(1, -1)));
    }
    last = match.index + token.length;
  }
  if (last < text.length) parent.append(document.createTextNode(text.slice(last)));
}

function isTableSeparator(line: string): boolean {
  return /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)+\|?\s*$/.test(line);
}

function tableCells(line: string): string[] {
  return line.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((cell) => cell.trim());
}

function renderAnswer(container: HTMLElement, text: string): void {
  container.replaceChildren();
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  let paragraph: string[] = [];
  let list: HTMLUListElement | HTMLOListElement | null = null;
  let listType: "ul" | "ol" | null = null;

  const flushParagraph = () => {
    if (!paragraph.length) return;
    const p = node("p", "watch-rich-p");
    appendInline(p, paragraph.join(" "));
    container.append(p);
    paragraph = [];
  };
  const flushList = () => {
    if (!list) return;
    container.append(list);
    list = null;
    listType = null;
  };
  const flush = () => {
    flushParagraph();
    flushList();
  };

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i].trim();
    if (!line) {
      flush();
      continue;
    }

    if (line.includes("|") && i + 1 < lines.length && isTableSeparator(lines[i + 1])) {
      flush();
      const wrap = node("div", "watch-table-wrap");
      const table = node("table", "watch-table");
      const head = node("thead");
      const headRow = node("tr");
      for (const cell of tableCells(line)) {
        const th = node("th", "", "");
        appendInline(th, cell);
        headRow.append(th);
      }
      head.append(headRow);
      table.append(head);
      const body = node("tbody");
      i += 2;
      while (i < lines.length && lines[i].includes("|") && lines[i].trim()) {
        const row = node("tr");
        for (const cell of tableCells(lines[i])) {
          const td = node("td", "", "");
          appendInline(td, cell);
          row.append(td);
        }
        body.append(row);
        i += 1;
      }
      i -= 1;
      table.append(body);
      wrap.append(table);
      container.append(wrap);
      continue;
    }

    const heading = line.match(/^(#{1,4})\s+(.+)$/);
    if (heading) {
      flush();
      const h = node("h4", "watch-rich-h");
      h.dataset.level = String(heading[1].length);
      appendInline(h, heading[2]);
      container.append(h);
      continue;
    }

    const bullet = line.match(/^[-*]\s+(.+)$/);
    if (bullet) {
      flushParagraph();
      if (listType !== "ul") {
        flushList();
        list = node("ul", "watch-rich-list");
        listType = "ul";
      }
      const li = node("li");
      appendInline(li, bullet[1]);
      list!.append(li);
      continue;
    }

    const ordered = line.match(/^\d+[.)]\s+(.+)$/);
    if (ordered) {
      flushParagraph();
      if (listType !== "ol") {
        flushList();
        list = node("ol", "watch-rich-list watch-rich-list-ordered");
        listType = "ol";
      }
      const li = node("li");
      appendInline(li, ordered[1]);
      list!.append(li);
      continue;
    }

    if (line.startsWith(">")) {
      flush();
      const quote = node("p", "watch-rich-quote");
      appendInline(quote, line.replace(/^>\s?/, ""));
      container.append(quote);
      continue;
    }

    flushList();
    paragraph.push(line);
  }
  flush();
}

const state: {
  initialized: boolean;
  tasks: WatchTaskSummary[];
  selectedId: string;
  detail: WatchTaskDetail | null;
  workspace: string;
  mode: WatchMode;
  tab: WatchTab;
  context: string[];
  lastAction: string;
  loadingList: boolean;
  loadingDetail: boolean;
  creating: boolean;
  decidingApproval: boolean;
  askingHelp: boolean;
  autoApprove: boolean;
  autoTried: Set<string>;
  lastApprovalKey: string;
  pollTimer: number;
  pollInFlight: boolean;
  listSig: string;
  detailSig: string;
} = {
  initialized: false,
  tasks: [],
  selectedId: "",
  detail: null,
  workspace: "",
  mode: "read",
  tab: "now",
  context: [],
  lastAction: "",
  loadingList: false,
  loadingDetail: false,
  creating: false,
  decidingApproval: false,
  askingHelp: false,
  autoApprove: false,
  autoTried: new Set(),
  lastApprovalKey: "",
  pollTimer: 0,
  pollInFlight: false,
  listSig: "",
  detailSig: "",
};

const AUTO_APPROVE_KEY = "dimworld.watch.autoApprove";

function loadAutoApprove(): boolean {
  try {
    return localStorage.getItem(AUTO_APPROVE_KEY) === "1";
  } catch {
    return false;
  }
}

const el = {
  open: $id<HTMLButtonElement>("agentWatchBtn"),
  dialog: $id<HTMLElement>("watchDialog"),
  body: document.querySelector<HTMLElement>(".agent-body"),
  close: $id<HTMLButtonElement>("watchClose"),
  refresh: $id<HTMLButtonElement>("watchRefresh"),
  create: $id<HTMLButtonElement>("watchCreateBtn"),
  goal: $id<HTMLTextAreaElement>("watchGoal"),
  modeTag: $id<HTMLElement>("watchModeTag"),
  modeHint: $id<HTMLElement>("watchModeHint"),
  modeButtons: Array.from(document.querySelectorAll<HTMLButtonElement>("[data-watch-mode]")),
  autoApprove: $id<HTMLButtonElement>("watchAutoApprove"),
  tabButtons: Array.from(document.querySelectorAll<HTMLButtonElement>("[data-watch-tab]")),
  panes: Array.from(document.querySelectorAll<HTMLElement>("[data-watch-pane]")),
  tasksPane: document.querySelector<HTMLElement>('[data-watch-pane="tasks"]'),
  back: $id<HTMLButtonElement>("watchDetailBack"),
  tabCount: $id<HTMLElement>("watchTabCount"),
  dockState: $id<HTMLElement>("watchDockState"),
  contextChips: $id<HTMLElement>("watchContextChips"),
  contextHint: $id<HTMLElement>("watchContextHint"),
  contextRefresh: $id<HTMLButtonElement>("watchContextRefresh"),
  stuckInput: $id<HTMLTextAreaElement>("watchStuckInput"),
  stuckBtn: $id<HTMLButtonElement>("watchStuckBtn"),
  stuckError: $id<HTMLElement>("watchStuckError"),
  error: $id<HTMLElement>("watchError"),
  workspace: $id<HTMLElement>("watchWorkspace"),
  queue: $id<HTMLElement>("watchQueueCount"),
  list: $id<HTMLElement>("watchList"),
  detail: $id<HTMLElement>("watchDetail"),
  detailEmpty: $id<HTMLElement>("watchDetailEmpty"),
  detailBody: $id<HTMLElement>("watchDetailBody"),
  status: $id<HTMLElement>("watchStatus"),
};

function setError(message = "") {
  if (!el.error) return;
  el.error.hidden = !message;
  el.error.textContent = message;
}

function setStatus(message: string, error = false) {
  if (!el.status) return;
  el.status.textContent = message;
  el.status.classList.toggle("is-error", error);
  if (el.dockState) {
    el.dockState.textContent = error
      ? "异常"
      : message.startsWith("等待")
        ? "等你批准"
        : message.startsWith("值班") || message.startsWith("正在")
          ? "值守中"
          : "待命";
    el.dockState.classList.toggle("is-alert", error || message.startsWith("等待"));
    el.dockState.classList.toggle("is-busy", !error && (message.startsWith("值班") || message.startsWith("正在")));
  }
}

function setTab(tab: WatchTab) {
  state.tab = tab;
  for (const button of el.tabButtons) {
    const on = button.dataset.watchTab === tab;
    button.classList.toggle("is-on", on);
    button.setAttribute("aria-selected", String(on));
  }
  for (const pane of el.panes) {
    pane.hidden = pane.dataset.watchPane !== tab;
  }
}

function setStuckError(message = "") {
  if (!el.stuckError) return;
  el.stuckError.hidden = !message;
  el.stuckError.textContent = message;
}

function isVisible(element: HTMLElement): boolean {
  const rect = element.getBoundingClientRect();
  return rect.width > 0 && rect.height > 0 && getComputedStyle(element).visibility !== "hidden";
}

function textOf(element: Element | null): string {
  return (element?.textContent || "").replace(/\s+/g, " ").trim();
}

function focusLabel(element: Element | null): string {
  if (!(element instanceof HTMLElement)) return "";
  const aria = element.getAttribute("aria-label") || "";
  const placeholder = element.getAttribute("placeholder") || "";
  const name = element.getAttribute("name") || "";
  let label = "";
  if (element.id) {
    const explicit = document.querySelector<HTMLLabelElement>(`label[for="${CSS.escape(element.id)}"]`);
    label = textOf(explicit);
  }
  return aria || label || placeholder || name || element.id || element.tagName.toLowerCase();
}

function isSensitiveField(element: Element | null): boolean {
  if (!(element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement || element instanceof HTMLSelectElement)) {
    return false;
  }
  const input = element as HTMLInputElement;
  if (input.type === "password") return true;
  return /(password|passwd|secret|token|api[-_]?key|credential|授权码|密钥|密码)/i.test(
    `${element.id} ${element.getAttribute("name") || ""} ${element.getAttribute("placeholder") || ""}`,
  );
}

function fieldValue(element: Element | null): string {
  if (!(element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement || element instanceof HTMLSelectElement)) {
    return "";
  }
  if (isSensitiveField(element)) return "（已隐藏）";
  const raw = element instanceof HTMLSelectElement
    ? element.selectedOptions[0]?.textContent || element.value
    : element.value;
  const value = String(raw || "").replace(/\s+/g, " ").trim();
  if (!value) return "";
  return value.length > 120 ? `${value.slice(0, 120)}…` : value;
}

function dialogueTitle(dialog: HTMLDialogElement): string {
  const labelledBy = dialog.getAttribute("aria-labelledby");
  if (labelledBy) {
    const label = textOf(document.getElementById(labelledBy));
    if (label) return label;
  }
  return textOf(dialog.querySelector("h2, h1, .dialog-head strong")) || "未命名弹窗";
}

function captureContextRows(): string[] {
  const rows: string[] = [];
  const page = textOf(document.querySelector("#traceTitle")) || document.title || "Agent 工作台";
  rows.push(`页面：${page}`);
  rows.push(`地址：${location.pathname}${location.search}${location.hash}`);

  const dialogs = Array.from(document.querySelectorAll<HTMLDialogElement>("dialog[open]"))
    .filter((dialog) => dialog.id !== "watchDialog" && isVisible(dialog))
    .map(dialogueTitle)
    .filter(Boolean);
  if (dialogs.length) rows.push(`弹窗：${dialogs.join(" / ")}`);

  const panel = textOf(document.querySelector("main .panel.is-active, main [data-panel].is-active"));
  if (panel) rows.push(`面板：${panel}`);

  const active = document.activeElement;
  if (active && active !== document.body && !el.dialog?.contains(active)) {
    const label = focusLabel(active);
    const value = fieldValue(active);
    if (label) rows.push(`焦点：${label}${value ? `（当前值：${value}）` : ""}`);
  }

  const errors = Array.from(
    document.querySelectorAll<HTMLElement>(
      '[role="alert"], .error, .field-error, .form-error, .mcp-error, .role-settings-error, .watch-error',
    ),
  )
    .filter((element) => !el.dialog?.contains(element) && isVisible(element))
    .map((element) => textOf(element))
    .filter(Boolean)
    .slice(0, 3);
  if (errors.length) rows.push(`错误：${errors.join(" / ")}`);

  if (state.lastAction) rows.push(`上一步：${state.lastAction}`);
  return rows;
}

function renderContextRows() {
  if (!el.contextChips) return;
  el.contextChips.replaceChildren();
  if (!state.context.length) {
    el.contextChips.append(node("span", "watch-context-empty", "还没有读取到界面现场。点“刷新”或直接说你卡在哪。"));
    return;
  }
  for (const row of state.context) {
    const [label, ...rest] = row.split("：");
    const chip = node("div", "watch-context-chip");
    chip.append(node("b", "", label || "现场"), node("span", "", rest.join("：")));
    el.contextChips.append(chip);
  }
}

function refreshContext() {
  state.context = captureContextRows();
  renderContextRows();
  if (el.contextHint) {
    el.contextHint.textContent = state.context.length
      ? "这是它现在能看到的现场。密码、密钥和隐藏字段不会带上。"
      : "还没有读取到界面现场；先打开你卡住的面板，再点刷新。";
  }
}

function serializeContext(): string {
  return state.context.length
    ? state.context.join("\n")
    : "当前界面没有提供可读上下文。";
}

function rememberAction(target: HTMLElement) {
  const button = target.closest<HTMLElement>("button, a, [role='button']");
  if (!button || el.dialog?.contains(button)) return;
  const label = textOf(button) || button.getAttribute("aria-label") || button.id || "未命名操作";
  state.lastAction = `点击“${label.slice(0, 60)}”`;
}

function setMode(mode: WatchMode) {
  state.mode = mode;
  const write = mode === "write";
  if (el.modeTag) {
    el.modeTag.textContent = write ? "可写 · 逐次审批" : "只读调查";
    el.modeTag.classList.toggle("is-write", write);
  }
  if (el.modeHint) {
    el.modeHint.textContent = write
      ? "可写：能改文件、跑命令和测试，但每个写/执行动作都会先停下来等你批准。"
      : "只读：不会修改项目，适合查代码、读文档和定位入口。";
  }
  if (el.create) el.create.textContent = write ? "交给值守 · 需审批" : "交给值守";
  for (const button of el.modeButtons) {
    const on = button.dataset.watchMode === mode;
    button.classList.toggle("is-on", on);
    button.setAttribute("aria-pressed", String(on));
  }
  if (el.dialog && !el.dialog.hidden) {
    setStatus(write ? "可写 · 写操作逐次审批" : "只读 · 不修改项目");
  }
}

const ACTIVE_POLL_MS = 3000;
const IDLE_POLL_MS = 12000;

function hasActiveWatchWork(): boolean {
  return (
    state.tasks.some((task) => task.status === "queued" || task.status === "running") ||
    Boolean(state.detail?.approvals?.length) ||
    state.detail?.task?.status === "running" ||
    state.detail?.task?.status === "queued" ||
    state.creating ||
    state.askingHelp
  );
}

async function pollOnce() {
  if (!el.dialog || el.dialog.hidden || document.hidden || state.pollInFlight) return;
  state.pollInFlight = true;
  try {
    await loadList({ quiet: true });
    if (state.selectedId) await loadDetail(state.selectedId, { quiet: true });
  } finally {
    state.pollInFlight = false;
    if (el.dialog && !el.dialog.hidden && !document.hidden) {
      schedulePoll(hasActiveWatchWork() ? ACTIVE_POLL_MS : IDLE_POLL_MS);
    }
  }
}

function schedulePoll(delay: number) {
  stopPolling();
  if (!el.dialog || el.dialog.hidden || document.hidden) return;
  state.pollTimer = window.setTimeout(() => {
    state.pollTimer = 0;
    void pollOnce();
  }, delay);
}

function startPolling() {
  stopPolling();
  schedulePoll(ACTIVE_POLL_MS);
}

function stopPolling() {
  if (state.pollTimer) {
    window.clearTimeout(state.pollTimer);
    state.pollTimer = 0;
  }
}

function renderList() {
  if (!el.list) return;
  el.list.replaceChildren();
  if (!state.tasks.length) {
    el.list.append(node("p", "watch-empty", "还没有任务。写一个目标，值守会按任务权限调查或执行。"));
    if (el.queue) el.queue.textContent = "0 个任务";
    if (el.tabCount) {
      el.tabCount.textContent = "0";
      el.tabCount.classList.remove("is-alert");
    }
    return;
  }
  if (el.queue) {
    const active = state.tasks.filter(
      (task) => task.status === "queued" || task.status === "running",
    ).length;
    el.queue.textContent = active
      ? `${active} 个进行中 · 共 ${state.tasks.length} 个`
      : `共 ${state.tasks.length} 个`;
    if (el.tabCount) {
      el.tabCount.textContent = String(active);
      el.tabCount.classList.toggle("is-alert", active > 0);
    }
  }
  for (const task of state.tasks) {
    const item = node("button", "watch-item");
    item.type = "button";
    item.dataset.watchId = task.id;
    item.classList.toggle("is-on", task.id === state.selectedId);
    item.setAttribute("aria-pressed", String(task.id === state.selectedId));

    const top = node("span", "watch-item-top");
    top.append(node("strong", "watch-item-title", taskTitle(task)));
    top.append(node("span", `watch-status ${statusTone(task.status)}`, statusLabel(task.status)));

    const goal = node("span", "watch-item-goal", task.goal.replace(/\s+/g, " ").trim());
    const meta = node("span", "watch-item-meta");
    const bits = [
      MODE_LABELS[taskMode(task)],
      formatTime(task.created_at_ms),
      `${task.steps} 步`,
      `${task.tool_calls} 工具`,
    ];
    if (task.attempts > 1) bits.push(`第 ${task.attempts} 次`);
    meta.textContent = bits.join(" · ");
    item.append(top, goal, meta);
    el.list.append(item);
  }
}

function appendMetaRow(container: HTMLElement, label: string, value: string) {
  const row = node("div", "watch-meta-row");
  row.append(node("span", "watch-meta-label", label), node("strong", "watch-meta-value", value));
  container.append(row);
}

function renderTrace(container: HTMLElement, run: AgentRun | null) {
  const steps = run?.steps || [];
  const wrap = node("section", "watch-trace");
  const head = node("div", "watch-section-head");
  head.append(node("h3", "", "运行轨迹"));
  head.append(node("span", "watch-trace-count", `${steps.length} 步`));
  wrap.append(head);
  if (!steps.length) {
    wrap.append(node("p", "watch-empty", "运行轨迹还没有落盘。"));
    container.append(wrap);
    return;
  }
  const list = node("ol", "watch-step-list");
  for (const step of steps) {
    const item = node("li", "watch-step");
    const action = step.action;
    let name = "步骤";
    if (action?.type === "tool") name = `工具 · ${action.name}`;
    else if (action?.type === "finish") name = "完成";
    else if (action?.type === "invalid") name = "解析失败";
    else if (action?.type === "denied") name = `拒绝 · ${action.name}`;
    const top = node("div", "watch-step-top");
    top.append(node("span", "watch-step-no", String(step.index + 1).padStart(2, "0")));
    top.append(node("strong", "watch-step-name", name));
    if (Number.isFinite(Number(step.duration_ms))) {
      top.append(node("span", "watch-step-time", `${Number(step.duration_ms)} ms`));
    }
    item.append(top);
    if (step.thought) item.append(node("p", "watch-step-thought", step.thought));
    if (step.error) item.append(node("p", "watch-step-error", step.error));
    list.append(item);
  }
  wrap.append(list);
  container.append(wrap);
}

function approvalArgumentText(value: unknown): string {
  let text = "";
  try {
    text = JSON.stringify(value, null, 2) || String(value ?? "");
  } catch {
    text = String(value ?? "");
  }
  return text.length > 4_000 ? `${text.slice(0, 4_000)}\n…` : text;
}

function renderDiff(container: HTMLElement, diff: string) {
  const pre = node("pre", "watch-diff");
  const lines = diff.split(/\r?\n/).slice(0, 240);
  for (const line of lines) {
    const tone = line.startsWith("+++") || line.startsWith("---") || line.startsWith("@@")
      ? "is-meta"
      : line.startsWith("+")
        ? "is-add"
        : line.startsWith("-")
          ? "is-del"
          : "is-context";
    pre.append(node("span", `watch-diff-line ${tone}`, line || " "));
  }
  container.append(pre);
}

function renderApprovalPreview(card: HTMLElement, approval: PendingWatchApproval) {
  const preview = approval.preview;
  if (!preview) {
    card.append(node("pre", "watch-approval-args", approvalArgumentText(approval.arguments)));
    return;
  }

  const brief = node("div", "watch-approval-brief");
  if (preview.headline) brief.append(node("strong", "watch-approval-headline", preview.headline));
  if (preview.path) brief.append(node("code", "watch-approval-path", preview.path));
  if (preview.detail) brief.append(node("span", "watch-approval-detail", preview.detail));
  card.append(brief);

  if (preview.diff) {
    renderDiff(card, preview.diff);
    if (preview.truncated) card.append(node("p", "watch-approval-truncated", "预览已截断，批准前可展开原始参数核对。"));
  }

  const details = node("details", "watch-approval-raw");
  details.append(node("summary", "", "原始参数"));
  details.append(node("pre", "watch-approval-args", approvalArgumentText(approval.arguments)));
  card.append(details);
}

function renderApprovals(container: HTMLElement, detail: WatchTaskDetail) {
  const approvals = Array.isArray(detail.approvals) ? detail.approvals : [];
  if (!approvals.length) {
    if (taskMode(detail.task) === "write" && detail.task.status === "running") {
      container.append(
        node("p", "watch-approval-idle", "有写/执行动作时，会在这里停下来等你批准。"),
      );
    }
    return;
  }

  const section = node("section", "watch-approvals");
  const head = node("div", "watch-section-head");
  head.append(node("h3", "", "等待你的批准"));
  head.append(node("span", "watch-approval-count", `${approvals.length} 个动作`));
  section.append(head);

  for (const approval of approvals) {
    const card = node("div", "watch-approval");
    card.dataset.approvalId = approval.approval_id;

    const top = node("div", "watch-approval-top");
    top.append(node("strong", "watch-approval-tool", `工具 · ${approval.tool}`));
    top.append(
      node("span", "watch-approval-step", `第 ${Number(approval.step) + 1} 步`),
    );
    card.append(top);

    const actions = node("div", "watch-approval-actions");
    if (state.autoApprove) {
      actions.append(
        node("p", "watch-approval-idle", "自动批准已开启，正在放行这个动作…"),
      );
    } else {
      const approve = node("button", "btn primary", "批准一次");
      approve.type = "button";
      approve.dataset.watchApprove = approval.approval_id;
      approve.dataset.runId = approval.run_id;
      const reject = node("button", "btn danger-btn", "拒绝并停止");
      reject.type = "button";
      reject.dataset.watchReject = approval.approval_id;
      reject.dataset.runId = approval.run_id;
      actions.append(approve, reject);
    }
    card.append(actions);

    renderApprovalPreview(card, approval);
    section.append(card);
  }
  container.append(section);
}

function renderDetail() {
  if (!el.detailBody || !el.detailEmpty) return;
  const detail = state.detail;
  if (!detail) {
    el.detailEmpty.hidden = false;
    el.detailBody.hidden = true;
    el.detailBody.replaceChildren();
    return;
  }
  const task = detail.task;
  el.detailEmpty.hidden = true;
  el.detailBody.hidden = false;
  el.detailBody.replaceChildren();

  const head = node("header", "watch-detail-head");
  const titleWrap = node("div", "watch-detail-title");
  titleWrap.append(node("h3", "", taskTitle(task)));
  const badgeLine = node("div", "watch-detail-badges");
  const waiting = Array.isArray(detail.approvals) && detail.approvals.length > 0;
  badgeLine.append(
    node(
      "span",
      `watch-status ${waiting ? "is-waiting" : statusTone(task.status)}`,
      waiting ? "等待批准" : statusLabel(task.status),
    ),
  );
  const mode = taskMode(task);
  badgeLine.append(
    node(
      "span",
      `watch-badge ${mode === "write" ? "is-write" : ""}`,
      mode === "write" ? (state.autoApprove ? "可写 · 自动批准" : "可写 · 逐次审批") : "只读",
    ),
  );
  if (task.run_id) badgeLine.append(node("span", "watch-badge is-mono", `Run ${shortId(task.run_id)}`));
  titleWrap.append(badgeLine);
  head.append(titleWrap);
  if (task.status === "queued" || task.status === "running") {
    const cancel = node("button", "btn danger-btn watch-cancel", "取消任务");
    cancel.type = "button";
    cancel.dataset.watchCancel = task.id;
    head.append(cancel);
  }
  el.detailBody.append(head);

  renderApprovals(el.detailBody, detail);

  const goal = node("section", "watch-goal");
  goal.append(node("span", "watch-kicker", "任务目标"));
  goal.append(node("p", "", task.goal));
  el.detailBody.append(goal);

  if (task.context) {
    const context = node("section", "watch-goal watch-task-context");
    context.append(node("span", "watch-kicker", "随任务带来的界面现场"));
    context.append(node("p", "", task.context));
    el.detailBody.append(context);
  }

  if (task.answer) {
    const answer = node("section", "watch-answer");
    const answerHead = node("div", "watch-section-head");
    answerHead.append(node("h3", "", "调查结论"));
    const copy = node("button", "watch-copy", "复制");
    copy.type = "button";
    copy.dataset.watchCopy = "1";
    answerHead.append(copy);
    const answerBody = node("div", "watch-answer-body");
    renderAnswer(answerBody, task.answer);
    answer.append(answerHead, answerBody);
    el.detailBody.append(answer);
  } else if (task.status === "completed") {
    el.detailBody.append(node("p", "watch-empty", "运行完成，但没有返回文字结论。"));
  }

  const meta = node("section", "watch-meta");
  appendMetaRow(meta, "创建", formatTime(task.created_at_ms));
  appendMetaRow(meta, "开始", formatTime(task.started_at_ms));
  appendMetaRow(meta, "结束", formatTime(task.finished_at_ms));
  appendMetaRow(meta, "步数", String(task.steps));
  appendMetaRow(meta, "工具", String(task.tool_calls));
  appendMetaRow(
    meta,
    "Token",
    String(Number(task.prompt_tokens || 0) + Number(task.completion_tokens || 0)),
  );
  el.detailBody.append(meta);

  if (task.error) {
    const error = node("p", "watch-task-error", task.error);
    el.detailBody.append(error);
  }

  if (task.status === "running") {
    el.detailBody.append(
      node(
        "p",
        "watch-running-note",
        mode === "write"
          ? "值守正在调查或执行。遇到写/执行动作会停下等待批准，结论落盘后这里会自动刷新。"
          : "值守正在只读调查。结论落盘后，这里会自动刷新。",
      ),
    );
  }

  renderTrace(el.detailBody, detail.run);

  const foot = node("p", "watch-footnote");
  foot.textContent =
    mode === "write"
      ? state.autoApprove
        ? "自动批准已开启：值守的写文件和命令会直接执行，不再逐次询问；只在当前页面打开时生效。"
        : "这是项目值守，不是角色 Agent；它不读角色记忆。写/执行工具会逐次请求你的批准，未批准不会执行。"
      : "这是项目值守，不是角色 Agent；它不读角色记忆，也不会修改文件。只读任务没有审批项。";
  el.detailBody.append(foot);

  const approvalKey = waiting
    ? detail.approvals.map((item) => item.approval_id).join(",")
    : "";
  const freshApproval = approvalKey !== "" && approvalKey !== state.lastApprovalKey;
  state.lastApprovalKey = approvalKey;
  if (freshApproval && window.matchMedia("(max-width: 760px)").matches) {
    window.requestAnimationFrame(() => {
      const scroller = el.detailBody?.parentElement;
      const section = el.detailBody?.querySelector(".watch-approval");
      if (!scroller || !section) return;
      const top =
        section.getBoundingClientRect().top -
        scroller.getBoundingClientRect().top +
        scroller.scrollTop -
        4;
      scroller.scrollTo({ top: Math.max(0, top), behavior: "smooth" });
    });
  }
}

async function loadList({ quiet = false }: { quiet?: boolean } = {}) {
  if (!el.dialog || state.loadingList) return;
  state.loadingList = true;
  if (!quiet) setStatus("正在读取任务…");
  try {
    const data = await getJSON<WatchTaskList>("/api/agent/watch/tasks");
    state.tasks = Array.isArray(data.tasks) ? data.tasks : [];
    state.workspace = String(data.workspace || "");
    const sig = JSON.stringify({ tasks: state.tasks, workspace: state.workspace, active: data.active });
    const changed = !quiet || sig !== state.listSig;
    state.listSig = sig;
    if (changed) {
      if (el.workspace) {
        el.workspace.textContent = state.workspace ? `工作区 ${state.workspace}` : "工作区未配置";
        el.workspace.title = state.workspace;
      }
      if (state.selectedId && !state.tasks.some((task) => task.id === state.selectedId)) {
        clearSelection();
      }
      renderList();
    }
    if (!quiet) {
      setStatus(
        data.active > 0
          ? `值班中 · ${data.active} 个任务未结束`
          : "待命 · 写操作逐次审批",
      );
    }
  } catch (err) {
    if (!quiet) {
      setError(errorMessage(err));
      setStatus("读取任务失败", true);
    }
  } finally {
    state.loadingList = false;
  }
}

async function loadDetail(id: string, { quiet = false }: { quiet?: boolean } = {}) {
  if (!id || state.loadingDetail) return;
  state.loadingDetail = true;
  if (!quiet) setStatus("正在读取任务详情…");
  try {
    const data = await getJSON<WatchTaskDetail>(
      `/api/agent/watch/tasks/${encodeURIComponent(id)}`,
    );
    if (state.selectedId !== id) return;
    state.detail = data;
    const sig = JSON.stringify(data);
    const changed = !quiet || sig !== state.detailSig;
    state.detailSig = sig;
    if (data.workspace && el.workspace) {
      state.workspace = data.workspace;
      el.workspace.textContent = `工作区 ${data.workspace}`;
      el.workspace.title = data.workspace;
    }
    if (changed) renderDetail();
    setStatus(
      data.approvals?.length
        ? "等待你批准写/执行动作"
        : `任务${statusLabel(data.task.status)}`,
    );
  } catch (err) {
    if (!quiet) {
      setError(errorMessage(err));
      setStatus("读取任务详情失败", true);
    }
  } finally {
    state.loadingDetail = false;
    if (state.autoApprove) autoApprovePending();
    if (state.selectedId && state.selectedId !== id) void loadDetail(state.selectedId);
  }
}

function selectTask(id: string) {
  state.selectedId = id;
  state.detail = null;
  state.detailSig = "";
  state.autoTried.clear();
  state.lastApprovalKey = "";
  el.tasksPane?.classList.add("has-detail");
  if (el.back) el.back.hidden = false;
  setTab("tasks");
  renderDetail();
  renderList();
  void loadDetail(id);
}

function clearSelection() {
  state.selectedId = "";
  state.detail = null;
  state.detailSig = "";
  state.lastApprovalKey = "";
  el.tasksPane?.classList.remove("has-detail");
  if (el.back) el.back.hidden = true;
  renderDetail();
  renderList();
}

async function submitTask(
  goal: string,
  mode: WatchMode,
  context: string | undefined,
  options: { clearGoal?: boolean; clearStuck?: boolean } = {},
) {
  if (state.creating) return;
  if (!goal.trim()) return;
  state.creating = true;
  if (el.create) el.create.disabled = true;
  if (el.stuckBtn) el.stuckBtn.disabled = true;
  setError();
  setStuckError();
  setStatus(mode === "write" ? "正在创建可写任务…" : "正在交给值守…");
  try {
    const payload: Record<string, unknown> = { goal: goal.trim(), mode };
    if (context?.trim()) payload.context = context.trim();
    const data = await postJSON<WatchCreateResponse>("/api/agent/watch/tasks", payload);
    if (options.clearGoal && el.goal) el.goal.value = "";
    if (options.clearStuck && el.stuckInput) el.stuckInput.value = "";
    state.selectedId = data.task.id;
    state.detail = null;
    state.detailSig = "";
    state.lastApprovalKey = "";
    el.tasksPane?.classList.add("has-detail");
    if (el.back) el.back.hidden = false;
    setTab("tasks");
    toast(mode === "write" ? "可写任务已进入队列，遇到写操作会请求批准" : "任务已进入项目值守队列");
    await loadList();
    await loadDetail(data.task.id);
    startPolling();
  } catch (err) {
    const message = errorMessage(err);
    if (options.clearStuck) {
      setStuckError(message);
      setStatus("求助任务创建失败", true);
    } else {
      setError(message);
      setStatus("创建任务失败", true);
    }
  } finally {
    state.creating = false;
    if (el.create) el.create.disabled = false;
    if (el.stuckBtn) el.stuckBtn.disabled = false;
  }
}

async function createTask() {
  if (!el.goal) return;
  const goal = el.goal.value.trim();
  if (!goal) {
    setError("先写一个任务目标。");
    el.goal.focus();
    return;
  }
  const mode = state.mode;
  if (
    mode === "write" &&
    !(await askConfirm(
      "这是可写任务：值守可以修改工作区文件、运行命令和测试。每个写/执行动作都会停下来等你批准。继续创建？",
      { title: "创建可写值守任务", confirmLabel: "继续创建" },
    ))
  ) {
    return;
  }
  await submitTask(goal, mode, undefined, { clearGoal: true });
}

async function askForHelp() {
  if (!el.stuckInput || state.askingHelp || state.creating) return;
  const description = el.stuckInput.value.trim();
  if (!description) {
    setStuckError("先用一句话说你卡在哪，例如“保存按钮点了没反应”。");
    el.stuckInput.focus();
    return;
  }
  state.askingHelp = true;
  if (el.stuckBtn) el.stuckBtn.disabled = true;
  setStuckError();
  refreshContext();
  const context = serializeContext();
  const goal = `用户在当前界面卡住了，请先判断卡点，再给出下一步。\n\n用户描述：${description}`;
  try {
    await submitTask(goal, "read", context, { clearStuck: true });
  } finally {
    state.askingHelp = false;
    if (el.stuckBtn) el.stuckBtn.disabled = false;
  }
}

async function cancelTask(id: string) {
  if (!id) return;
  if (!(await askConfirm("取消这个项目值守任务？当前运行会被停止。", { title: "取消值守任务", confirmLabel: "取消任务" }))) return;
  setStatus("正在取消…");
  try {
    await postJSON(`/api/agent/watch/tasks/${encodeURIComponent(id)}/cancel`, {});
    toast("任务已取消");
    await loadList();
    if (state.selectedId === id) await loadDetail(id);
  } catch (err) {
    setError(errorMessage(err));
    setStatus("取消失败", true);
  }
}

function updateAutoApproveButton() {
  if (!el.autoApprove) return;
  el.autoApprove.textContent = state.autoApprove ? "自动批准：开" : "自动批准：关";
  el.autoApprove.classList.toggle("is-on", state.autoApprove);
  el.autoApprove.setAttribute("aria-pressed", String(state.autoApprove));
  el.autoApprove.title = state.autoApprove
    ? "已信任项目值守：写文件和命令会直接执行；点此恢复逐次批准"
    : "开启后，项目值守的写文件和命令会直接执行，不再逐次询问；只在本页打开时生效";
}

function setAutoApprove(on: boolean) {
  state.autoApprove = on;
  if (on) state.autoTried.clear();
  try {
    localStorage.setItem(AUTO_APPROVE_KEY, on ? "1" : "0");
  } catch {
    // 忽略隐私模式下的存储失败。
  }
  updateAutoApproveButton();
  if (on) {
    toast("已信任项目值守：写文件和命令会直接执行。");
    void autoApprovePending();
  } else {
    toast("已关闭自动批准，写操作会再次逐次确认。");
  }
  if (state.selectedId) renderDetail();
}

function autoApprovePending() {
  if (!state.autoApprove || !state.detail || state.decidingApproval) return;
  const approval = (state.detail.approvals || []).find(
    (item) => !state.autoTried.has(item.approval_id),
  );
  if (!approval) return;
  state.autoTried.add(approval.approval_id);
  void decideApproval(approval.run_id, approval.approval_id, true, true);
}

async function decideApproval(
  runId: string,
  approvalId: string,
  approve: boolean,
  quiet = false,
) {
  if (!runId || !approvalId || state.decidingApproval) return;
  state.decidingApproval = true;
  setError();
  setStatus(approve ? "正在批准…" : "正在拒绝…");
  try {
    await postJSON(
      `/api/agent/runs/${encodeURIComponent(runId)}/approvals/${encodeURIComponent(approvalId)}`,
      { approve },
    );
    if (!quiet) toast(approve ? "已批准，值守继续" : "已拒绝，任务已停止");
    await loadList();
    if (state.selectedId) await loadDetail(state.selectedId);
  } catch (err) {
    setError(errorMessage(err));
    setStatus(approve ? "批准失败" : "拒绝失败", true);
    if (quiet) {
      state.autoApprove = false;
      try {
        localStorage.setItem(AUTO_APPROVE_KEY, "0");
      } catch {
        // 忽略隐私模式下的存储失败。
      }
      updateAutoApproveButton();
      if (state.selectedId) renderDetail();
      toast("自动批准失败，已切回逐次确认。", true);
    }
  } finally {
    state.decidingApproval = false;
    if (state.autoApprove) autoApprovePending();
  }
}

async function copyAnswer() {
  const text = state.detail?.task.answer?.trim();
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    toast("结论已复制");
  } catch {
    toast("复制失败，请手动选择文本", true);
  }
}

function openDock() {
  if (!el.dialog) return;
  el.dialog.hidden = false;
  document.body.classList.add("watch-open");
  el.body?.classList.add("watch-open");
  window.requestAnimationFrame(() => el.dialog?.classList.add("is-open"));
  setError();
  setStuckError();
  setMode(state.mode);
  el.tasksPane?.classList.toggle("has-detail", Boolean(state.selectedId));
  if (el.back) el.back.hidden = !state.selectedId;
  setTab(state.selectedId ? "tasks" : "now");
  refreshContext();
  setStatus(state.autoApprove ? "待命 · 自动批准已开启" : "待命 · 写操作逐次审批");
  void loadList();
  startPolling();
  if (state.tab === "now") {
    window.setTimeout(() => el.stuckInput?.focus(), 60);
  }
}

function closeDock() {
  stopPolling();
  if (!el.dialog) return;
  el.dialog.classList.remove("is-open");
  document.body.classList.remove("watch-open");
  el.body?.classList.remove("watch-open");
  window.setTimeout(() => {
    if (el.dialog && !el.dialog.classList.contains("is-open")) el.dialog.hidden = true;
  }, 160);
}

export function initAgentWatch() {
  if (state.initialized || !el.dialog) return;
  state.initialized = true;
  state.autoApprove = loadAutoApprove();
  updateAutoApproveButton();
  setMode(state.mode);
  setTab(state.tab);
  refreshContext();

  el.open?.addEventListener("click", openDock);
  el.close?.addEventListener("click", closeDock);
  el.back?.addEventListener("click", clearSelection);
  el.refresh?.addEventListener("click", () => {
    void loadList();
    if (state.selectedId) void loadDetail(state.selectedId);
  });
  el.create?.addEventListener("click", () => void createTask());
  el.autoApprove?.addEventListener("click", () => setAutoApprove(!state.autoApprove));
  el.stuckBtn?.addEventListener("click", () => void askForHelp());
  el.contextRefresh?.addEventListener("click", refreshContext);
  for (const button of el.tabButtons) {
    button.addEventListener("click", () => {
      setTab(button.dataset.watchTab === "tasks" ? "tasks" : "now");
      if (state.tab === "tasks" && !state.selectedId && !state.tasks.length) void loadList();
    });
  }
  for (const button of el.modeButtons) {
    button.addEventListener("click", () => {
      setMode(button.dataset.watchMode === "write" ? "write" : "read");
    });
  }
  el.goal?.addEventListener("keydown", (event: KeyboardEvent) => {
    if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
      event.preventDefault();
      void createTask();
    }
  });
  el.stuckInput?.addEventListener("keydown", (event: KeyboardEvent) => {
    if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
      event.preventDefault();
      void askForHelp();
    }
  });
  document.addEventListener(
    "click",
    (event: MouseEvent) => {
      if (event.target instanceof HTMLElement) rememberAction(event.target);
    },
    true,
  );
  document.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Escape" && el.dialog && !el.dialog.hidden) closeDock();
  });
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      stopPolling();
    } else if (el.dialog && !el.dialog.hidden && state.pollTimer === 0) {
      startPolling();
    }
  });
  el.list?.addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-watch-id]");
    if (!button || button.disabled) return;
    selectTask(button.dataset.watchId || "");
  });
  el.detailBody?.addEventListener("click", (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const approve = target.closest<HTMLButtonElement>("[data-watch-approve]");
    if (approve) {
      void decideApproval(
        approve.dataset.runId || "",
        approve.dataset.watchApprove || "",
        true,
      );
      return;
    }
    const reject = target.closest<HTMLButtonElement>("[data-watch-reject]");
    if (reject) {
      void decideApproval(
        reject.dataset.runId || "",
        reject.dataset.watchReject || "",
        false,
      );
      return;
    }
    const cancel = target.closest<HTMLButtonElement>("[data-watch-cancel]");
    if (cancel) {
      void cancelTask(cancel.dataset.watchCancel || "");
      return;
    }
    if (target.closest("[data-watch-copy]")) void copyAnswer();
  });
}
