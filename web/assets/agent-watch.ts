// 项目值守：挂在 Agent 工作台右侧的常驻协作栏。
// 角色 Agent 负责演戏，这里接项目任务；不绑 actor、chat 或 role。

import { errorMessage, getJSON, postJSON, toast } from "./shared.ts";
import type { AgentRun } from "./agent-types.ts";
import { askConfirm } from "./dialog-overlay.ts";
import { formatTime } from "./agent-text.ts";

import {
  MODE_LABELS,
  statusLabel,
  statusTone,
  taskMode,
  taskTitle,
  shortId,
  type ApprovalPreview,
  type PendingWatchApproval,
  type WatchCreateResponse,
  type WatchMode,
  type WatchStatus,
  type WatchTab,
  type WatchTask,
  type WatchTaskDetail,
  type WatchTaskList,
  type WatchTaskSummary,
} from "./agent-watch-types.ts";
const $id = <T extends HTMLElement>(id: string): T | null =>
  document.getElementById(id) as T | null;

import { node, renderAnswer } from "./agent-watch-markdown.ts";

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


import { createWatchContext } from "./agent-watch-context.ts";
const watchContext = createWatchContext({ state, el });
const {
  isVisible,
  textOf,
  focusLabel,
  isSensitiveField,
  fieldValue,
  dialogueTitle,
  captureContextRows,
  renderContextRows,
  refreshContext,
  serializeContext,
} = watchContext;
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

import { createWatchRender } from "./agent-watch-render.ts";
const watchRender = createWatchRender({ state, el });
const { renderList, renderDetail } = watchRender;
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
