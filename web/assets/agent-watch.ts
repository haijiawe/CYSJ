// 项目值守：独立于角色 Agent 的只读任务面板。
// 角色 Agent 负责演戏，这里只接项目调查任务；不绑 actor、chat 或 role。

import { errorMessage, getJSON, postJSON, toast } from "./shared.ts";
import type { AgentRun } from "./agent-types.ts";

type WatchStatus = "queued" | "running" | "completed" | "failed" | "cancelled";
type WatchMode = "read" | "write";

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

interface PendingWatchApproval {
  approval_id: string;
  run_id: string;
  tool: string;
  arguments: unknown;
  step: number;
  actor_id?: string;
  chat_id?: string;
  requested_at_ms: number;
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
  loadingList: boolean;
  loadingDetail: boolean;
  creating: boolean;
  decidingApproval: boolean;
  lastApprovalKey: string;
  pollTimer: number;
} = {
  initialized: false,
  tasks: [],
  selectedId: "",
  detail: null,
  workspace: "",
  mode: "read",
  loadingList: false,
  loadingDetail: false,
  creating: false,
  decidingApproval: false,
  lastApprovalKey: "",
  pollTimer: 0,
};

const el = {
  open: $id<HTMLButtonElement>("agentWatchBtn"),
  dialog: $id<HTMLDialogElement>("watchDialog"),
  close: $id<HTMLButtonElement>("watchClose"),
  closeBottom: $id<HTMLButtonElement>("watchCloseBottom"),
  refresh: $id<HTMLButtonElement>("watchRefresh"),
  create: $id<HTMLButtonElement>("watchCreateBtn"),
  goal: $id<HTMLTextAreaElement>("watchGoal"),
  modeTag: $id<HTMLElement>("watchModeTag"),
  modeHint: $id<HTMLElement>("watchModeHint"),
  modeButtons: Array.from(document.querySelectorAll<HTMLButtonElement>("[data-watch-mode]")),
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
  if (el.dialog?.open) {
    setStatus(write ? "可写 · 写操作逐次审批" : "只读 · 不修改项目");
  }
}

function startPolling() {
  stopPolling();
  state.pollTimer = window.setInterval(() => {
    if (!el.dialog?.open) return;
    void loadList({ quiet: true });
    if (state.selectedId) void loadDetail(state.selectedId, { quiet: true });
  }, 3000);
}

function stopPolling() {
  if (state.pollTimer) {
    window.clearInterval(state.pollTimer);
    state.pollTimer = 0;
  }
}

function renderList() {
  if (!el.list) return;
  el.list.replaceChildren();
  if (!state.tasks.length) {
    el.list.append(node("p", "watch-empty", "还没有任务。写一个目标，值守会按任务权限调查或执行。"));
    if (el.queue) el.queue.textContent = "0 个任务";
    return;
  }
  if (el.queue) {
    const active = state.tasks.filter(
      (task) => task.status === "queued" || task.status === "running",
    ).length;
    el.queue.textContent = active
      ? `${active} 个进行中 · 共 ${state.tasks.length} 个`
      : `共 ${state.tasks.length} 个`;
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
    const approve = node("button", "btn primary", "批准");
    approve.type = "button";
    approve.dataset.watchApprove = approval.approval_id;
    approve.dataset.runId = approval.run_id;
    const reject = node("button", "btn danger-btn", "拒绝");
    reject.type = "button";
    reject.dataset.watchReject = approval.approval_id;
    reject.dataset.runId = approval.run_id;
    actions.append(approve, reject);
    card.append(actions);

    card.append(node("pre", "watch-approval-args", approvalArgumentText(approval.arguments)));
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
      mode === "write" ? "可写 · 逐次审批" : "只读",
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
      ? "这是项目值守，不是角色 Agent；它不读角色记忆。写/执行工具会逐次请求你的批准，未批准不会执行。"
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
    if (el.workspace) {
      el.workspace.textContent = state.workspace ? `工作区 ${state.workspace}` : "工作区未配置";
      el.workspace.title = state.workspace;
    }
    if (state.selectedId && !state.tasks.some((task) => task.id === state.selectedId)) {
      state.selectedId = "";
      state.detail = null;
      renderDetail();
    }
    renderList();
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
    if (data.workspace && el.workspace) {
      state.workspace = data.workspace;
      el.workspace.textContent = `工作区 ${data.workspace}`;
      el.workspace.title = data.workspace;
    }
    renderDetail();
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
    if (state.selectedId && state.selectedId !== id) void loadDetail(state.selectedId);
  }
}

function selectTask(id: string) {
  state.selectedId = id;
  state.detail = null;
  state.lastApprovalKey = "";
  renderDetail();
  renderList();
  void loadDetail(id);
}

async function createTask() {
  if (!el.goal || state.creating) return;
  const goal = el.goal.value.trim();
  if (!goal) {
    setError("先写一个任务目标。");
    el.goal.focus();
    return;
  }
  const mode = state.mode;
  if (
    mode === "write" &&
    !window.confirm(
      "这是可写任务：值守可以修改工作区文件、运行命令和测试。每个写/执行动作都会停下来等你批准。继续创建？",
    )
  ) {
    return;
  }
  state.creating = true;
  if (el.create) el.create.disabled = true;
  setError();
  setStatus(mode === "write" ? "正在创建可写任务…" : "正在交给值守…");
  try {
    const data = await postJSON<WatchCreateResponse>("/api/agent/watch/tasks", {
      goal,
      mode,
    });
    el.goal.value = "";
    state.selectedId = data.task.id;
    state.detail = null;
    state.lastApprovalKey = "";
    toast(mode === "write" ? "可写任务已进入队列，遇到写操作会请求批准" : "任务已进入项目值守队列");
    await loadList();
    await loadDetail(data.task.id);
    startPolling();
  } catch (err) {
    setError(errorMessage(err));
    setStatus("创建任务失败", true);
  } finally {
    state.creating = false;
    if (el.create) el.create.disabled = false;
  }
}

async function cancelTask(id: string) {
  if (!id) return;
  if (!window.confirm("取消这个项目值守任务？当前运行会被停止。")) return;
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

async function decideApproval(
  runId: string,
  approvalId: string,
  approve: boolean,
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
    toast(approve ? "已批准，值守继续" : "已拒绝，值守会改走别的步骤");
    await loadList();
    if (state.selectedId) await loadDetail(state.selectedId);
  } catch (err) {
    setError(errorMessage(err));
    setStatus(approve ? "批准失败" : "拒绝失败", true);
  } finally {
    state.decidingApproval = false;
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

function openDialog() {
  if (!el.dialog) return;
  if (!el.dialog.open) el.dialog.showModal();
  setError();
  setMode(state.mode);
  setStatus("待命 · 写操作逐次审批");
  void loadList();
  startPolling();
  window.setTimeout(() => el.goal?.focus(), 40);
}

function closeDialog() {
  stopPolling();
  if (el.dialog?.open) el.dialog.close();
}

export function initAgentWatch() {
  if (state.initialized || !el.dialog) return;
  state.initialized = true;
  setMode(state.mode);

  el.open?.addEventListener("click", openDialog);
  el.close?.addEventListener("click", closeDialog);
  el.closeBottom?.addEventListener("click", closeDialog);
  el.refresh?.addEventListener("click", () => {
    void loadList();
    if (state.selectedId) void loadDetail(state.selectedId);
  });
  el.create?.addEventListener("click", () => void createTask());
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
  el.dialog.addEventListener("click", (event: MouseEvent) => {
    if (event.target === el.dialog) closeDialog();
  });
  el.dialog.addEventListener("close", stopPolling);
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
