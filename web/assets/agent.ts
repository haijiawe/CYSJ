import { formatTime, pretty, shortId, statusClass, statusLabel } from "./agent-text.ts";
import { installSlashCommands, slashHooks, syncSlashMenu, takeSlashCommand, toggleSlashMenu } from "./agent-slash.ts";
import {
  appendStep,
  decideApproval,
  deleteHistoryRun,
  historyItemHtml,
  imageGallery,
  loadApprovals,
  loadHistory,
  loadMoreHistory,
  loadRun,
  renderApprovals,
  renderAnswerBody,
  renderHistory,
  renderHooks,
  renderRun,
  renderSuggestionAvailability,
  renderToolCatalog,
  renderToolCount,
  renderToolPicker,
  resetTrace,
  stepHtml,
  traceMetaHtml,
} from "./agent-render.ts";
import {
  closeRoleMenus,
  collectRoleProfile,
  initRolePickers,
  loadEventAgents,
  modelHintText,
  openEventAgents,
  openRoleSettings,
  openTeamDialog,
  providerLabel,
  refreshRoleModelFields,
  refreshRoleSettings,
  renderRoleSettings,
  roleParts,
  runAgentTeam,
  saveEventAgents,
  saveRoleSettings,
  setRole,
  teamRoles,
  updateRoleMenuMeta,
} from "./agent-roles.ts";
// Agent 工作台：运行表单、SSE 轨迹、逐次审批、历史与恢复。
// 刻意不引入框架：复用舞台的 shared.js / sse.js 和同一套访问令牌约定。

import {
  apiUrl,
  assetUrl,
  clearToken,
  deleteJSON,
  downloadFile,
  escapeHtml,
  getJSON,
  patchJSON,
  postJSON,
  putJSON,
  readToken,
  askToken,
  toast,
  withToken,
  errorMessage,
} from "./shared.ts";
import { readSSE } from "./sse.ts";
import { historyGoalLabel } from "./agent-history-label.ts";
import {
  createComposerEditor,
  type ComposerChipView,
  type ComposerEditor,
} from "./composer-editor.ts";
import {
  imageRefsFromObservation,
  imageRefsFromText,
  resolveImageSrc,
  stripImageTokens,
} from "./agent-media.ts";
import { initAgentVoice } from "./agent-voice.ts";
import { initAgentWatch } from "./agent-watch.ts";
import { initAgentBoard } from "./agent-board.ts";
import { initThemePicker, THEMES, cycleTheme } from "./theme.ts";
import "./agent-media-status.ts";
import type {
  AgentAction,
  AgentApproval,
  AgentConversationTurn,
  AgentRun,
  AgentRunRequestBody,
  AgentStatus,
  AgentStep,
  AgentStreamEvent,
  AgentTool,
  McpBackup,
  McpInspectData,
  McpPrompt,
  McpResource,
  McpServer,
  McpStatus,
  TeamRunResult,
} from "./agent-types.ts";
import { $, el, ROLE_META } from "./agent-shell.ts";
import type {
  AgentElement,
  AgentModelInfo,
  AgentRoleProfile,
  AgentRolesResponse,
  AgentRoleView,
  ComposerAttachment,
  ProviderDraft,
  ProviderListResponse,
  ProviderModelDraft,
  ProviderView,
} from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import {
  loadTools,
  loadMcpStatus,
  loadMcpBackups,
  resetMcpEditor,
  editMcpServer,
  addMcpServer,
  removeMcpServer,
  toggleMcpServer,
  testMcpServer,
  startMcpOAuth,
  setMcpConfigPath,
  clearMcpConfigPath,
  exportMcpConfig,
  importMcpConfig,
  restoreMcpBackup,
  openMcpInspect,
  loadMcpInspect,
  readMcpResource,
  getMcpPrompt,
  reloadMcpConfig,
  setToolsLoadedHandler,
} from "./agent-mcp.ts";
import type { PermissionSnapshot } from "./agent-composer.ts";
import {
  PERMISSION_PRESETS,
  autosizeGoal,
  loadPermissionMode,
  rememberPermissionMode,
  showComposerNotice,
  composerUploadsPending,
  composerDraftEmpty,
  composerPrimaryMode,
  renderComposerPrimary,
  renderComposerHint,
  renderComposerQueue,
  syncComposerState,
  intakeComposerFiles,
  retryComposerAttachment,
  removeComposerAttachment,
  clearComposerAttachments,
  renderContextMeter,
  renderContextPop,
  toggleContextPop,
  permissionSnapshot,
  currentPermissionMode,
  permissionModeInfo,
} from "./agent-composer.ts";
import {
  closeModelMenu,
  effortLabel,
  formatContext,
  renderModelMenu,
  structSyncProviderModels,
  deleteProvider,
  editProvider,
  globalModelName,
  initAgentModels,
  modelInfo,
  openModelMenu,
  probeProvider,
  providerProtocolLabel,
  reasoningOptionsFor,
  renderModelSeat,
  renderProviderModels,
  renderProviders,
  roleDisplayName,
  roleProfile,
  saveModelSeat,
  saveProvider,
  setModelSettingsTab,
  shortModel,
  syncProviderInputs,
} from "./agent-models.ts";



export type RunBody = ReturnType<typeof formBody>;

/* 输入框里的 `/` 指令台由 installSlashCommands() 装好，把两个入口挂在这里，
 * 这样 onComposerInput 与 submitComposer 不用知道菜单和命令表的存在。 */
/** 工具条那颗 `/` 按钮：打开、收起，或把空草稿铺成命令入口。 */
export interface QueuedGoal {
  id: number;
  label: string;
  body: RunBody;
}

export interface PendingSubmit {
  body: RunBody;
  label: string;
  controller: AbortController;
  runId: string | null;
  startedAt: number;
}


let composerObserver: ResizeObserver | null = null;

function emitAgentVoiceEvent(name: string, detail: Record<string, unknown> = {}) {
  try {
    window.dispatchEvent(new CustomEvent(name, { detail }));
  } catch {}
}

const CODING_MODE_INFO = {
  label: "编程",
  detail: "文件、索引、Git、诊断、测试与自动修复；写操作和命令逐次审批",
};

const PROFILE_LABELS: Record<string, string> = {
  all: "全部工具",
  roleplay: "角色扮演",
  creator: "设定创作",
  engineering: "工程",
  general: "通用助理",
  watch: "项目值守",
  watch_write: "项目值守（可写）",
};

const PROTOCOL_KEY = "dimworld.agent.protocol.";


function rememberProtocol(runId: string, protocol: string) {
  if (!runId || !protocol) return;
  try {
    localStorage.setItem(`${PROTOCOL_KEY}${runId}`, protocol);
  } catch {
    /* 隐私模式下 localStorage 可能不可写 */
  }
}

function recallProtocol(runId: string) {
  try {
    return localStorage.getItem(`${PROTOCOL_KEY}${runId}`) || "";
  } catch {
    return "";
  }
}

const CONVERSATION_KEY = "dimworld.agent.conversation";

function loadConversation(): AgentConversationTurn[] {
  try {
    const raw: unknown = JSON.parse(sessionStorage.getItem(CONVERSATION_KEY) || "[]");
    if (!Array.isArray(raw)) return [];
    return raw
      .filter((item): item is { role: "user" | "assistant"; content: unknown } => (
        Boolean(item)
        && typeof item === "object"
        && ((item as { role?: unknown }).role === "user" || (item as { role?: unknown }).role === "assistant")
      ))
      .map((item) => ({ role: item.role, content: String(item.content || "").trim() }))
      .filter((item) => item.content)
      .slice(-12);
  } catch {
    return [];
  }
}

function saveConversation() {
  try {
    if (state.conversation.length) {
      sessionStorage.setItem(CONVERSATION_KEY, JSON.stringify(state.conversation.slice(-12)));
    } else {
      sessionStorage.removeItem(CONVERSATION_KEY);
    }
  } catch {
    /* 会话存储不可用时不影响运行 */
  }
}

function resetConversation() {
  state.conversation = [];
  saveConversation();
}

function rememberRun(run: AgentRun) {
  if (!run || !run.goal) return;
  const answer = String(run.answer || "").trim();
  if (!answer) return;
  const last = state.conversation[state.conversation.length - 1];
  if (last?.role === "assistant" && last.content === answer) return;
  state.conversation.push({ role: "user", content: String(run.goal).trim() });
  state.conversation.push({ role: "assistant", content: answer });
  state.conversation = state.conversation.slice(-12);
  saveConversation();
}

function seedConversationFromRun(run: AgentRun) {
  if (!run || !run.goal) {
    resetConversation();
    return;
  }
  const answer = String(run.answer || "").trim();
  state.conversation = answer
    ? [
        { role: "user", content: String(run.goal).trim() },
        { role: "assistant", content: answer },
      ]
    : [{ role: "user", content: String(run.goal).trim() }];
  saveConversation();
}

function applyRunLimits(run: AgentRun) {
  const limits = run?.limits;
  if (!limits) return;
  if (Number.isInteger(limits.max_steps)) el.maxSteps.value = String(limits.max_steps);
  if (Number.isInteger(limits.max_tool_calls)) {
    el.maxToolCalls.value = String(limits.max_tool_calls);
  }
  el.allowWrite.checked = Boolean(limits.allow_write);
  el.allowNetwork.checked = Boolean(limits.allow_network);
  el.allowProcess.checked = Boolean(limits.allow_process);
  el.allowFilesystem.checked = Boolean(limits.allow_filesystem);
  if (el.autoRepair) el.autoRepair.checked = Boolean(limits.auto_repair);
  if (el.profile) {
    const profile = String(limits.tool_profile || "all");
    if (el.profile.value !== profile) {
      el.profile.value = profile;
      void loadTools();
    }
  }
  updatePermissionSummary();
}


/* ── 命令的参数提示 ─────────────────────────────────────
 *
 * 命令词打完、空格也打了、参数还没写时，在光标右侧挂一句灰字，说清这个参数
 * 要填什么。用绝对定位而不是插进 contenteditable，编辑器文本和隐藏镜像永远干净。
 */

const SLASH_GHOST_HINTS: Record<string, string> = {
  plan: "写要做的目标，回车就铺底稿",
  theme: "主题名：paper / night / sakura / sky",
};

let composerGhostFrame = 0;

function isCoarsePointer(): boolean {
  try {
    return window.matchMedia("(pointer: coarse)").matches;
  } catch {
    return false;
  }
}

function placeComposerGhost(hint: string): void {
  const ghost = el.composerGhost;
  const box = el.composerBox;
  const editor = el.composerEditor;
  if (!ghost || !box || !editor) return;
  ghost.textContent = hint;
  ghost.hidden = false;
  const boxRect = box.getBoundingClientRect();
  let caret: DOMRect | null = null;
  const selection = window.getSelection();
  if (selection && selection.rangeCount) {
    const range = selection.getRangeAt(0);
    if (editor.contains(range.endContainer)) {
      const rects = range.getClientRects();
      caret = rects.length ? rects[rects.length - 1] : range.getBoundingClientRect();
    }
  }
  if (!caret || (!caret.height && !caret.width)) {
    const editorRect = editor.getBoundingClientRect();
    caret = new DOMRect(editorRect.left + 2, editorRect.top + 4, 0, 18);
  }
  const ghostWidth = ghost.offsetWidth || 0;
  const left = Math.min(caret.right - boxRect.left + 3, boxRect.width - ghostWidth - 10);
  const top = caret.top - boxRect.top + (caret.height - 18) / 2;
  ghost.style.left = `${Math.max(6, left)}px`;
  ghost.style.top = `${Math.max(3, top)}px`;
}

function syncComposerGhost(): void {
  const ghost = el.composerGhost;
  if (!ghost) return;
  const text = el.goal?.value ?? "";
  const body = text.startsWith("/") && !text.includes("\n") ? text.slice(1) : null;
  const gap = body === null ? -1 : body.search(/\s/);
  if (body === null || gap < 0) {
    ghost.hidden = true;
    return;
  }
  const name = body.slice(0, gap).toLowerCase();
  const arg = body.slice(gap + 1);
  const hint = SLASH_GHOST_HINTS[name];
  if (!hint || arg.trim()) {
    ghost.hidden = true;
    return;
  }
  placeComposerGhost(hint);
}

function onComposerInput() {
  autosizeGoal();
  renderComposerPrimary();
  renderComposerHint();
  renderContextMeter();
  syncSlashMenu();
  syncComposerGhost();
  if (state.contextPopOpen) renderContextPop();
}

/// 写回草稿：编辑器与隐藏镜像同步，输入框状态跟着一起刷新。
function setComposerText(text: string) {
  state.composer?.setText(text);
  if (el.goal) el.goal.value = text;
  onComposerInput();
}

function focusComposer() {
  state.composer?.focus();
}

function toolAllowedByPermissions(tool: AgentTool, permissions: PermissionSnapshot = permissionSnapshot()) {
  if (tool.permission === "write" && !permissions.write) return false;
  return (tool.capabilities || []).every((capability) => (
    !(capability in permissions) || permissions[capability]
  ));
}

function setPermissionMode(mode: string, remember = true) {
  const preset = PERMISSION_PRESETS[mode];
  if (!preset) return;
  if (remember) rememberPermissionMode(mode);
  state.codingMode = false;
  el.allowWrite.checked = preset.write;
  el.allowNetwork.checked = preset.network;
  el.allowProcess.checked = preset.process;
  el.allowFilesystem.checked = preset.filesystem;
  updatePermissionSummary();
  renderToolPicker();
}

function applyCodingMode() {
  setPermissionMode("full");
  state.codingMode = true;
  if (el.profile) el.profile.value = "engineering";
  if (el.maxSteps) el.maxSteps.value = "24";
  if (el.maxToolCalls) el.maxToolCalls.value = "24";
  if (el.autoRepair) el.autoRepair.checked = true;
  void loadTools();
  updatePermissionSummary();
  toast("已切到编程模式：文件、索引、Git、诊断、测试；测试失败会自动继续修复，写操作和命令仍逐次审批。");
  el.goal?.focus();
}

function closePermissionMenu(restoreFocus = false) {
  if (!el.permissionMenu) return;
  const wasOpen = !el.permissionMenu.hidden;
  el.permissionMenu.hidden = true;
  el.permissionSummary?.setAttribute("aria-expanded", "false");
  if (wasOpen && restoreFocus) el.permissionSummary?.focus({ preventScroll: true });
}

function openPermissionMenu() {
  if (!el.permissionMenu || !el.permissionSummary) return;
  el.permissionMenu.hidden = false;
  el.permissionSummary.setAttribute("aria-expanded", "true");
  requestAnimationFrame(() => {
    if (el.permissionMenu.hidden) return;
    const active = el.permissionMenu.querySelector(".permission-option.is-on");
    (active || el.permissionMenu.querySelector("[data-permission-mode]"))?.focus();
  });
}

function updatePermissionSummary() {
  if (!el.permissionSummary) return;
  const mode = currentPermissionMode();
  const info = state.codingMode && mode === "full"
    ? CODING_MODE_INFO
    : permissionModeInfo(mode);
  const total = state.tools.length;
  const selected = state.tools.filter((tool) => (
    toolAllowedByPermissions(tool) && !state.disabledTools.has(tool.name)
  )).length;
  const profileLabel = PROFILE_LABELS[el.profile?.value] || PROFILE_LABELS.all;
  el.permissionSummary.textContent =
    total > 0 ? `${info.label} · ${selected}/${total} 工具 · ${profileLabel}` : "正在读取工具…";
  el.permissionSummary.dataset.mode = mode;
  el.permissionSummary.title = `${info.label}：${info.detail}`;
  el.permissionSummary.setAttribute("aria-label", `权限：${info.label}；${info.detail}`);
  el.permissionModes.forEach((button) => {
    const on = button.dataset.permissionMode === mode;
    button.classList.toggle("is-on", on);
    button.setAttribute("aria-checked", String(on));
  });
  renderSuggestionAvailability();
}

function openSettings(section: string) {
  if (!el.settingsDialog) return;
  if (!el.settingsDialog.open) el.settingsDialog.showModal();
  if (!section) return;
  const target = section === "tools"
    ? $("toolsSection")
    : section === "permissions"
      ? $("permissionsSection")
      : el.settingsDialog.querySelector(".settings-section");
  if (!target) return;
  requestAnimationFrame(() => {
    const body = el.settingsDialog.querySelector(".dialog-body");
    if (!body) return;
    const top = target.getBoundingClientRect().top
      - body.getBoundingClientRect().top
      + body.scrollTop
      - 8;
    body.scrollTo({ top: Math.max(0, top), behavior: "smooth" });
  });
}

function closeSettings() {
  if (el.settingsDialog?.open) el.settingsDialog.close();
}

function toggleSidebar(open: boolean) {
  if (!el.agentBody) return;
  el.agentBody.classList.toggle("sidebar-open", open);
  if (el.sidebarScrim) el.sidebarScrim.hidden = !open;
  if (el.historyToggle) el.historyToggle.setAttribute("aria-expanded", String(open));
}

function setThreadForRun(goal: string) {
  if (el.threadEmpty) el.threadEmpty.hidden = true;
  if (el.goalMessage) el.goalMessage.hidden = false;
  if (el.goalMessageText) el.goalMessageText.textContent = goal || "";
  if (el.agentTurn) el.agentTurn.hidden = false;
}

/** 运行中被采纳的插话：在对话区补一条用户气泡，标出它是中途插的。 */
function appendSteerNote(text: string): void {
  const host = el.goalMessage?.parentElement;
  const body = String(text || "").trim();
  if (!host || !body) return;
  const node = document.createElement("div");
  node.className = "message user-message thread-steer";
  const avatar = document.createElement("div");
  avatar.className = "message-avatar";
  avatar.setAttribute("aria-hidden", "true");
  avatar.textContent = "插";
  const content = document.createElement("div");
  content.className = "message-content";
  const paragraph = document.createElement("p");
  paragraph.textContent = body;
  const tag = document.createElement("small");
  tag.className = "thread-steer-tag";
  tag.textContent = "运行中插话";
  content.append(paragraph, tag);
  node.append(avatar, content);
  const turn = el.agentTurn;
  host.insertBefore(node, turn && host.contains(turn) ? turn : null);
  el.agentThread?.scrollTo({ top: el.agentThread.scrollHeight, behavior: "smooth" });
}

function startNewChat() {
  if (state.streaming) {
    toast("当前任务还在执行，先停止或等它结束。", true);
    return;
  }
  if (document.querySelector(".app.creator-from-agent")) {
    document.dispatchEvent(new CustomEvent("dimworld:open-agent"));
  }
  state.epoch += 1;
  state.run = null;
  state.runId = null;
  state.selectedRunId = null;
  state.queued = [];
  state.lastFailure = null;
  state.pendingSubmit = null;
  renderComposerQueue();
  state.pendingApprovals.clear();
  state.approvalErrors.clear();
  state.cancelRequested = false;
  resetConversation();
  el.traceList.innerHTML = "";
  el.answerPanel.hidden = true;
  el.traceMeta.hidden = true;
  el.traceEmpty.hidden = true;
  el.threadEmpty.hidden = false;
  el.goalMessage.hidden = true;
  el.agentTurn.hidden = true;
  el.traceTitle.textContent = "新任务";
  el.traceSub.textContent = "给 Agent 一个目标，它会拆解步骤、调用工具，写操作会先请你批准。";
  el.traceSub.hidden = true;
  setComposerText("");
  if (state.attachments.length) clearComposerAttachments(false);
  setPageStatus("准备就绪", "ok");
  setStreamingUi(false);
  renderApprovals();
  toggleSidebar(false);
  focusComposer();
}

async function copyAnswer() {
  const text = (el.answerBody.textContent || "").trim();
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    toast("回答已复制。");
  } catch {
    toast("复制失败，请手动选择文本。", true);
  }
}

function setBrowserAgentLabel(text: string, mode = "idle") {
  if (!el.browserAgent) return;
  const label = el.browserAgent.querySelector("span");
  if (label) label.textContent = text;
  el.browserAgent.classList.toggle("is-busy", mode === "busy");
  el.browserAgent.classList.toggle("is-active", mode === "active");
}

function setBrowserDock(open: boolean, { focus = false }: { focus?: boolean } = {}) {
  if (!el.browserDock) return;
  el.browserDock.hidden = !open;
  el.agentBody?.classList.toggle("browser-open", open);
  document.querySelectorAll<HTMLElement>("[data-browser-toggle]").forEach((button) => {
    button.setAttribute("aria-expanded", String(open));
    button.classList.toggle("on", open);
  });
  if (el.browserScrim) el.browserScrim.hidden = !open;

  if (open) {
    if (!state.browserDockLoaded && el.browserFrame) {
      state.browserDockLoaded = true;
      el.browserFrame.src = "./browser?embed=1";
    }
    setBrowserAgentLabel(
      state.browserToolActive ? "Agent 正在操作浏览器" : state.streaming ? "Agent 运行中" : "Agent 待命",
      state.browserToolActive ? "active" : state.streaming ? "busy" : "idle",
    );
    if (focus) window.setTimeout(() => el.browserFrame?.focus(), 60);
  } else {
    if (state.browserDockLoaded && el.browserFrame) {
      state.browserDockLoaded = false;
      el.browserFrame.src = "about:blank";
    }
    if (el.browserPage) el.browserPage.textContent = "还没有打开页面";
    setBrowserAgentLabel("Agent 待命");
  }
}

function updateBrowserPageLabel(data: { url?: string; title?: string; error?: string }) {
  if (!el.browserPage) return;
  const url = String(data?.url || "");
  if (!url || url === "about:blank") {
    el.browserPage.textContent = data?.error ? "浏览器不可用" : "还没有打开页面";
    return;
  }
  let host = "";
  try {
    host = new URL(url).host;
  } catch {}
  const title = String(data?.title || "").trim();
  el.browserPage.textContent = title ? `${title}${host ? ` · ${host}` : ""}` : host || url;
}

function setPageStatus(text: string, mode = "ok") {
  const label = el.agentStatus.querySelector("span");
  if (label) label.textContent = text;
  el.agentStatus.classList.toggle("busy", mode === "busy");
  el.agentStatus.classList.toggle("error", mode === "error");
  if (mode === "busy") {
    setBrowserAgentLabel(
      state.browserToolActive ? "Agent 正在操作浏览器" : "Agent 运行中",
      state.browserToolActive ? "active" : "busy",
    );
  } else {
    setBrowserAgentLabel("Agent 待命");
  }
}

function setStreamingUi(streaming: boolean) {
  // 运行中在发送键旁边单独立一颗停止键（参考实现的 stop + primary 并存），
  // 主键留给「排队发送 / 继续」，不再一个人兼两种意思。
  el.cancelBtn.hidden = !(streaming || state.pendingSubmit);
  el.cancelBtn.disabled = state.cancelRequested;
  el.cancelTraceBtn.hidden = !state.runId || !(state.run?.status === "running" || streaming);
  el.cancelTraceBtn.disabled = state.cancelRequested;
  el.resumeBtn.hidden = streaming || !state.runId || state.run?.status !== "running";
  el.cancelBtn.textContent = state.cancelRequested ? "正在停止…" : "停止";
  el.cancelTraceBtn.textContent = state.cancelRequested ? "正在停止…" : "停止";
  renderComposerPrimary();
  renderComposerHint();
  renderHistory();
}

function clearStreamPreview() {
  state.streamText = "";
  el.answerBody.replaceChildren();
  el.answerPanel.hidden = true;
}

let streamScrollFrame = 0;

function scheduleStreamScroll() {
  if (streamScrollFrame) return;
  streamScrollFrame = requestAnimationFrame(() => {
    streamScrollFrame = 0;
    el.agentThread?.scrollTo({ top: el.agentThread.scrollHeight, behavior: "auto" });
  });
}

function pushStreamText(text: string) {
  const piece = String(text || "");
  if (!piece) return;
  if (!state.streamText) {
    el.answerPanel.hidden = false;
    el.answerStatus.textContent = "生成中";
    el.answerStatus.className = "status-chip running";
    setPageStatus("生成中", "busy");
    // 首个 token 才清空旧答复；后续只追加文本节点，避免每来一个 token
    // 都把整段字符串重新写回 DOM。
    el.answerBody.replaceChildren();
  }
  state.streamText += piece;
  el.answerBody.append(document.createTextNode(piece));
  scheduleStreamScroll();
}

function validationBody({ requireGoal }: { requireGoal: boolean }) {
  const goal = el.goal.value.trim();
  const readyAttachments = requireGoal
    ? state.attachments.filter((item) => item.status === "ready" && item.id)
    : [];
  if (requireGoal && composerUploadsPending()) {
    throw new Error("还有文件在上传或没传上去，传完再发。");
  }
  if (requireGoal && !goal && !readyAttachments.length) {
    throw new Error("写一句目标，或先添加附件");
  }
  const maxSteps = Number(el.maxSteps.value);
  const maxToolCalls = Number(el.maxToolCalls.value);
  if (!Number.isInteger(maxSteps) || maxSteps < 1 || maxSteps > 24) {
    throw new Error("最大步数必须是 1–24 的整数");
  }
  if (!Number.isInteger(maxToolCalls) || maxToolCalls < 0 || maxToolCalls > 24) {
    throw new Error("最大工具调用必须是 0–24 的整数");
  }
  const body: AgentRunRequestBody = {
    protocol: el.protocol.value,
    max_steps: maxSteps,
    max_tool_calls: maxToolCalls,
    allow_write: el.allowWrite.checked,
    allow_network: el.allowNetwork.checked,
    allow_process: el.allowProcess.checked,
    allow_filesystem: el.allowFilesystem.checked,
    auto_repair: Boolean(el.autoRepair?.checked),
    max_repair_attempts: 3,
    profile: el.profile?.value || "all",
    role: state.role === "creator" ? "creator" : "agent",
  };
  if (requireGoal) body.goal = goal;
  if (readyAttachments.length) {
    body.attachments = readyAttachments.map((item) => ({ id: String(item.id) }));
  }
  const system = el.system.value.trim();
  if (system) body.system = system;
  const denied = state.tools
    .filter((tool) => state.disabledTools.has(tool.name))
    .map((tool) => tool.name);
  if (denied.length) body.denied_tools = denied;
  const context =
    (typeof window.__dimworldGetAgentContext === "function"
      ? window.__dimworldGetAgentContext()
      : null) ||
    state.context ||
    window.__dimworldAgentContext;
  if (context?.kind === "single" && context.actor_id) {
    body.actor_id = String(context.actor_id);
    if (context.chat_id) body.chat_id = String(context.chat_id);
  }
  if (state.conversation.length) {
    body.history = state.conversation.slice(-12);
  }
  return body;
}

function formBody() {
  return validationBody({ requireGoal: true });
}

function resumeBody() {
  return validationBody({ requireGoal: false });
}

async function requestStream(path: string, body: unknown, signal?: AbortSignal) {
  const options: RequestInit = {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
    signal,
  };
  let res = await fetch(apiUrl(path), withToken(options));
  if (res.status === 401) {
    if (!readToken() && !askToken()) throw new Error("需要访问令牌");
    res = await fetch(apiUrl(path), withToken(options));
    if (res.status === 401) {
      clearToken();
      if (!askToken()) throw new Error("需要访问令牌");
      res = await fetch(apiUrl(path), withToken(options));
    }
  }
  if (!res.ok) {
    let message = `${res.status} ${res.statusText}`;
    try {
      const payload = await res.json();
      message = payload.error || message;
    } catch {}
    throw new Error(message);
  }
  if (!res.body) throw new Error("服务端没有返回事件流");
  return res;
}

function handleEvent(event: AgentStreamEvent) {
  if (!event || typeof event !== "object") return;
  // 只接受当前运行的迟到事件；epoch 负责跨运行隔离，run_id 负责同一流内的归属。
  if (event.type !== "started" && event.run_id && state.runId && event.run_id !== state.runId) {
    return;
  }
  switch (event.type) {
    case "started": {
      state.runId = event.run_id;
      state.selectedRunId = event.run_id;
      state.streamText = "";
      rememberProtocol(event.run_id, el.protocol.value);
      if (state.run) {
        state.run.id = event.run_id;
        state.run.goal = event.goal || state.run.goal;
        state.run.started_at_ms = event.started_at_ms || state.run.started_at_ms;
      }
      el.traceTitle.textContent = event.goal || el.traceTitle.textContent;
      el.traceSub.textContent = event.resumed
        ? "正在恢复上次执行，从已有轨迹继续。"
        : "正在执行：步骤会实时追加，写操作会暂停等待你的确认。";
      el.traceSub.hidden = false;
      el.traceMeta.hidden = false;
      el.traceMeta.innerHTML = traceMetaHtml(state.run || { id: "", goal: event.goal || "", status: "running", steps: [], usage: {} });
      state.browserToolActive = false;
      if (!event.resumed && state.attachments.length) clearComposerAttachments(true);
      if (!event.resumed) {
        // 草稿已经变成一条运行，输入框回到空；目标原文留在轨迹标题里。
        setComposerText("");
      }
      setStreamingUi(true);
      setPageStatus("运行中", "busy");
      emitAgentVoiceEvent("cysj:agent-started", { run_id: event.run_id, goal: event.goal || "" });
      break;
    }
    case "steered": {
      appendSteerNote(String(event.text || ""));
      break;
    }
    case "step":
      clearStreamPreview();
      if (event.step) appendStep(event.step);
      if (event.step?.action?.type === "finish") {
        el.answerPanel.hidden = false;
        el.answerStatus.textContent = "已完成";
        el.answerStatus.className = "status-chip completed";
        renderAnswerBody(event.step.action.answer || "");
      }
      break;
    case "token":
      pushStreamText(event.text || "");
      break;
    case "token_reset":
      clearStreamPreview();
      break;
    case "progress": {
      const rawStep = Number(event.step);
      const stepNo = Number.isFinite(rawStep) ? rawStep + 1 : "?";
      const tool = String(event.tool || "").trim();
      const browserTool = tool.startsWith("browser.");
      if (event.phase === "tool" && browserTool) {
        state.browserToolActive = true;
        setBrowserDock(true);
      } else if (state.browserToolActive) {
        state.browserToolActive = false;
      }
      el.traceSub.hidden = false;
      if (event.phase === "tool" && tool) {
        el.traceSub.textContent = `第 ${stepNo} 步 · 正在执行 ${tool}`;
        setPageStatus("执行工具", "busy");
      } else {
        el.traceSub.textContent = `第 ${stepNo} 步 · 模型思考中`;
        setPageStatus("思考中", "busy");
      }
      break;
    }
    case "approval_required": {
      if (!event.approval_id) break;
      state.pendingApprovals.set(event.approval_id, event);
      renderApprovals();
      const card = [...el.approvalList.querySelectorAll("[data-approval-card]")].find(
        (node) => (node as HTMLElement).dataset.approvalCard === event.approval_id,
      );
      card?.scrollIntoView({ block: "nearest" });
      setPageStatus("等待审批", "busy");
      emitAgentVoiceEvent("cysj:agent-approval", { ...event });
      break;
    }
    case "finished": {
      const run = event.run;
      const submitted = state.pendingSubmit;
      state.streaming = false;
      state.pendingSubmit = null;
      state.cancelRequested = false;
      state.browserToolActive = false;
      state.pendingApprovals.clear();
      state.approvalErrors.clear();
      // 只有真的失败/耗尽才给"继续"，主动取消不该被当成可重试。
      const retryable = run ? run.status === "failed" || run.status === "max_steps" || run.status === "max_tool_calls" || run.status === "timeout" : false;
      if (retryable && submitted) state.lastFailure = { body: submitted.body, label: submitted.label };
      else if (!run || run.status === "completed") state.lastFailure = null;
      if (run) {
        rememberRun(run);
        renderRun(run);
      } else {
        setStreamingUi(false);
      }
      setPageStatus(statusLabel(run?.status), run?.status === "completed" ? "ok" : "error");
      renderApprovals();
      void loadHistory();
      syncComposerState();
      flushQueue();
      emitAgentVoiceEvent("cysj:agent-finished", { run });
      break;
    }
    case "error": {
      const submitted = state.pendingSubmit;
      state.streaming = false;
      state.pendingSubmit = null;
      state.browserToolActive = false;
      setStreamingUi(false);
      if (submitted) state.lastFailure = { body: submitted.body, label: submitted.label };
      const message = event.message || "运行异常";
      if (state.run) {
        state.run.status = "failed";
        state.run.error = message;
        renderRun(state.run);
      }
      setPageStatus("运行异常", "error");
      toast(message, true);
      syncComposerState();
      flushQueue();
      emitAgentVoiceEvent("cysj:agent-error", { message });
      break;
    }
    default:
      break;
  }
}

function runLabel(body: RunBody): string {
  const goal = String(body.goal || "").trim();
  if (goal) return goal;
  const count = body.attachments?.length ?? 0;
  return count ? `附件 ${count} 个` : "";
}

/** 运行中按 Enter：目标进队列，等这一轮结束接着发，不打断当前进度。 */
function enqueueGoal(): void {
  let body: RunBody;
  try {
    body = formBody();
  } catch (err) {
    toast(errorMessage(err), true);
    return;
  }
  const label = runLabel(body);
  if (!label) return;
  state.queued.push({ id: ++state.submitSeq, label, body });
  setComposerText("");
  clearComposerAttachments();
  renderComposerQueue();
  syncComposerState();
  toast(`已排队：这一轮结束后接着发（${state.queued.length} 条等待）。`);
}

function flushQueue(): void {
  if (state.streaming || state.pendingSubmit) return;
  const next = state.queued.shift();
  renderComposerQueue();
  if (!next) return;
  void startRun("new", { body: next.body, label: next.label });
}

/** 主按钮 / Enter / 表单提交的唯一入口：空闲就发，跑着就排队，失败后空草稿就继续。 */
function submitComposer(): void {
  if (takeSlashCommand(el.goal.value)) return;
  if (state.pendingSubmit) {
    // 提交阶段按 Enter 也别把输入吃掉：有草稿就排队，等这一轮开始/结束再发。
    if (composerDraftEmpty()) return;
    enqueueGoal();
    return;
  }
  if (state.streaming) {
    if (composerDraftEmpty()) return;
    enqueueGoal();
    return;
  }
  if (state.lastFailure && composerDraftEmpty()) {
    const failed = state.lastFailure;
    state.lastFailure = null;
    syncComposerState();
    void startRun("new", { body: failed.body, label: failed.label });
    return;
  }
  void startRun("new");
}

/** 运行中插话：把草稿塞进正在跑的这一轮，改方向，而不是排队等下一轮。 */
async function steerComposer(): Promise<void> {
  if (!state.streaming) {
    submitComposer();
    return;
  }
  const text = (el.goal?.value ?? "").trim();
  if (!text) {
    toast("运行中插话要先写一句。");
    return;
  }
  const runId = state.pendingSubmit?.runId || state.runId;
  if (!runId) {
    toast("还没拿到这一轮的 id，等第一条事件到了再插话。");
    return;
  }
  try {
    await postJSON(`/api/agent/runs/${encodeURIComponent(runId)}/steer`, { text });
    const hadAttachments = state.attachments.length > 0;
    if (hadAttachments) clearComposerAttachments(true);
    setComposerText("");
    toast(
      hadAttachments
        ? "已插话：附件没跟着走，这一步只送了文字。"
        : "已插话：Agent 下一步就会看见。",
    );
  } catch (err) {
    toast(`插话没送进去：${errorMessage(err)}`, true);
  }
}

async function startRun(kind: string, preset?: { body: RunBody; label: string }) {
  if (state.streaming || state.pendingSubmit) return;
  let body: RunBody;
  if (preset) {
    body = preset.body;
  } else {
    try {
      body = kind === "resume" ? resumeBody() : formBody();
    } catch (err) {
      toast(errorMessage(err), true);
      return;
    }
  }
  const runId = kind === "resume" ? state.runId : null;
  if (kind === "resume" && !runId) {
    toast("没有可恢复的运行。", true);
    return;
  }

  const label = preset?.label ?? runLabel(body);
  const controller = new AbortController();
  state.pendingSubmit = {
    body,
    label,
    controller,
    runId: kind === "resume" ? String(runId) : null,
    startedAt: Date.now(),
  };
  // 同步消费提交资格：禁用按钮只表达状态，不作为唯一闸门。
  state.streaming = true;
  state.cancelRequested = false;
  state.isResume = kind === "resume";
  const epoch = ++state.epoch;
  if (kind === "new") {
    resetTrace(label);
    state.selectedRunId = null;
  } else {
    state.pendingApprovals.clear();
    state.approvalErrors.clear();
    el.traceSub.textContent = "正在恢复运行…";
    el.traceSub.hidden = false;
  }
  setStreamingUi(true);
  setPageStatus(kind === "resume" ? "恢复中" : "提交中", "busy");
  renderComposerPrimary();

  try {
    const path =
      kind === "resume"
        ? `/api/agent/runs/${encodeURIComponent(String(runId))}/resume/stream`
        : "/api/agent/run/stream";
    const res = await requestStream(path, body, controller.signal);
    // 运行 id 先由响应头给到：提交阶段就能取消，不必等第一条事件。
    const headerRunId = res.headers.get("x-agent-run-id");
    if (headerRunId && state.pendingSubmit && epoch === state.epoch) {
      state.pendingSubmit.runId = headerRunId;
      if (!state.runId) state.runId = headerRunId;
    }
    await readSSE<AgentStreamEvent>(res, (event) => {
      if (epoch !== state.epoch) return;
      handleEvent(event);
    });
    if (epoch === state.epoch && state.streaming) {
      state.streaming = false;
      setStreamingUi(false);
      setPageStatus("连接结束", "error");
      toast("事件流结束，但没有收到 finished；请刷新轨迹确认最终状态。", true);
      if (state.runId) await loadRun(state.runId);
      emitAgentVoiceEvent("cysj:agent-error", { message: "事件流结束，但没有收到最终结果。" });
    }
  } catch (err) {
    if (epoch !== state.epoch) return;
    state.streaming = false;
    if (controller.signal.aborted) {
      setStreamingUi(false);
      setPageStatus("已停止", "warn");
      toast("已停止这一次发送。");
    } else {
      state.lastFailure = { body, label };
      setStreamingUi(false);
      setPageStatus("连接失败", "error");
      toast(`启动失败：${errorMessage(err)}`, true);
      if (state.run) {
        state.run.status = "failed";
        state.run.error = errorMessage(err);
        renderRun(state.run);
      }
      emitAgentVoiceEvent("cysj:agent-error", { message: errorMessage(err) });
    }
  } finally {
    if (epoch === state.epoch) {
      state.streaming = false;
      state.pendingSubmit = null;
      setStreamingUi(false);
      syncComposerState();
      // 主动停止时不自动续发队列，让用户决定下一步。
      if (!controller.signal.aborted) flushQueue();
    }
  }
}

async function cancelRun() {
  const pending = state.pendingSubmit;
  if (pending) {
    // 提交阶段：本地中止请求；已经拿到 run id 的再通知服务端停下。
    pending.controller.abort();
    const knownId = pending.runId;
    state.pendingSubmit = null;
    state.streaming = false;
    state.cancelRequested = true;
    // 主动停止不是失败，别让"继续"挂在那儿。
    state.lastFailure = null;
    setStreamingUi(false);
    setPageStatus("已停止", "warn");
    el.traceSub.textContent = "已停止：这一次没有发出去。";
    el.traceSub.hidden = false;
    renderComposerPrimary();
    syncComposerState();
    if (knownId) {
      void postJSON(`/api/agent/runs/${encodeURIComponent(knownId)}/cancel`, {}).catch(() => {});
    }
    return;
  }
  const id = state.runId;
  if (!id || state.cancelRequested) return;
  state.cancelRequested = true;
  setStreamingUi(state.streaming);
  setPageStatus("正在取消", "busy");
  try {
    await postJSON(`/api/agent/runs/${encodeURIComponent(id)}/cancel`, {});
    toast("取消请求已提交。");
    if (!state.streaming) await loadRun(id);
  } catch (err) {
    state.cancelRequested = false;
    setStreamingUi(state.streaming);
    setPageStatus("取消失败", "error");
    toast(`取消失败：${errorMessage(err)}`, true);
  }
}

async function refreshSelectedRun() {
  if (!state.runId) return;
  try {
    const run = await getJSON(`/api/agent/runs/${encodeURIComponent(state.runId)}`);
    renderRun(run);
  } catch {}
}


function bind() {
  el.browserToggle?.addEventListener("click", () => setBrowserDock(Boolean(el.browserDock?.hidden)));
  document.addEventListener("dimworld:toggle-browser", () => {
    setBrowserDock(Boolean(el.browserDock?.hidden));
  });
  el.browserClose?.addEventListener("click", () => setBrowserDock(false));
  el.browserScrim?.addEventListener("click", () => setBrowserDock(false));
  el.threadBrowserBtn?.addEventListener("click", () => setBrowserDock(true));
  window.addEventListener("message", (event: MessageEvent) => {
    if (event.origin !== window.location.origin) return;
    if (event.source !== el.browserFrame?.contentWindow) return;
    const data = event.data;
    if (!data || data.type !== "dimworld-browser-state") return;
    updateBrowserPageLabel(data);
    if (data.busy && state.browserToolActive) {
      setBrowserAgentLabel("Agent 正在操作浏览器", "active");
    }
  });
  el.teamBtn?.addEventListener("click", openTeamDialog);
  el.teamDialogClose?.addEventListener("click", () => el.teamDialog?.close());
  el.teamDialogCancel?.addEventListener("click", () => el.teamDialog?.close());
  el.teamRunBtn?.addEventListener("click", () => void runAgentTeam());
  el.teamDialog?.addEventListener("click", (event: MouseEvent) => {
    if (event.target === el.teamDialog) el.teamDialog.close();
  });
  el.form.addEventListener("submit", (event: SubmitEvent) => {
    event.preventDefault();
    submitComposer();
  });
  el.cancelBtn.addEventListener("click", () => void cancelRun());
  el.cancelTraceBtn.addEventListener("click", () => void cancelRun());
  el.resumeBtn.addEventListener("click", () => void startRun("resume"));
  el.refreshHistory.addEventListener("click", () => void loadHistory());
  el.refreshTools.addEventListener("click", () => {
    void loadTools();
    void loadMcpStatus();
  });
  el.reloadMcp?.addEventListener("click", () => void reloadMcpConfig());
  el.refreshMcpStatus?.addEventListener("click", () => {
    void loadMcpStatus();
    void loadMcpBackups();
  });
  el.setMcpConfigPath?.addEventListener("click", () => void setMcpConfigPath());
  el.clearMcpConfigPath?.addEventListener("click", () => void clearMcpConfigPath());
  el.exportMcp?.addEventListener("click", () => void exportMcpConfig());
  el.importMcp?.addEventListener("change", () => {
    const file = el.importMcp.files?.[0];
    el.importMcp.value = "";
    if (file) void importMcpConfig(file);
  });
  el.refreshMcpBackups?.addEventListener("click", () => void loadMcpBackups());
  el.addMcpServer?.addEventListener("click", () => void addMcpServer());
  el.cancelMcpEdit?.addEventListener("click", resetMcpEditor);
  el.mcpServerList?.addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button");
    if (!button || button.disabled) return;
    if (button.dataset.mcpDelete !== undefined) {
      void removeMcpServer(button.dataset.mcpDelete || "");
      return;
    }
    if (button.dataset.mcpEdit !== undefined) {
      editMcpServer(button.dataset.mcpEdit || "");
      return;
    }
    if (button.dataset.mcpTest !== undefined) {
      void testMcpServer(button.dataset.mcpTest || "");
      return;
    }
    if (button.dataset.mcpToggle !== undefined) {
      void toggleMcpServer(button.dataset.mcpToggle || "", button.dataset.enabled === "true");
      return;
    }
    if (button.dataset.mcpOauth !== undefined) {
      void startMcpOAuth(button.dataset.mcpOauth || "");
      return;
    }
    if (button.dataset.mcpInspect !== undefined) {
      openMcpInspect(button.dataset.mcpInspect || "", button.dataset.mcpTab || "resources");
    }
  });
  el.mcpBackupList?.addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-mcp-restore]");
    if (!button || button.disabled) return;
    void restoreMcpBackup(button.dataset.mcpRestore || "");
  });
  el.closeMcpInspect?.addEventListener("click", () => el.mcpInspectDialog?.close());
  el.mcpTabResources?.addEventListener("click", () => {
    state.mcpInspectTab = "resources";
    openMcpInspect(state.mcpInspectServer, "resources");
  });
  el.mcpTabPrompts?.addEventListener("click", () => {
    state.mcpInspectTab = "prompts";
    openMcpInspect(state.mcpInspectServer, "prompts");
  });
  el.mcpInspectBody?.addEventListener("click", (event: MouseEvent) => {
    const back = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-mcp-inspect-back]");
    if (back) {
      void loadMcpInspect();
      return;
    }
    const read = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-mcp-read-resource]");
    if (read) {
      void readMcpResource(read.dataset.mcpReadResource || "");
      return;
    }
    const prompt = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-mcp-get-prompt]");
    if (prompt) {
      void getMcpPrompt(prompt.dataset.mcpGetPrompt || "");
    }
  });

  if (el.composerEditor) {
    state.composer = createComposerEditor({
      element: el.composerEditor,
      maxLength: 8000,
      onChange: (text: string) => {
        if (el.goal) el.goal.value = text;
        onComposerInput();
      },
      onSubmit: () => el.form.requestSubmit(),
      onSteer: () => void steerComposer(),
      onFiles: (files: File[]) => intakeComposerFiles(files),
      onChipAction: (key: string, action: "remove" | "retry") => {
        if (action === "retry") retryComposerAttachment(key);
        else removeComposerAttachment(key);
      },
      onLimit: () => showComposerNotice("最多 8000 字，超出的已经截掉。", "error", 4000),
    });
  }

  installSlashCommands();

  // 左侧那颗 `+` 就是命令台入口：点一下铺出 `/`，再点收起；附件在 /files 里。
  el.composerAddBtn?.addEventListener("click", (event: MouseEvent) => {
    event.stopPropagation();
    toggleSlashMenu();
  });

  // 光标移动时重排命令提示；只在提示确实亮着的时候算。
  document.addEventListener("selectionchange", () => {
    if (!el.composerGhost || el.composerGhost.hidden) return;
    window.cancelAnimationFrame(composerGhostFrame);
    composerGhostFrame = window.requestAnimationFrame(() => syncComposerGhost());
  });
  el.composerEditor?.addEventListener("blur", () => {
    if (el.composerGhost) el.composerGhost.hidden = true;
  });

  // 框内滚到边缘后把滚轮交给对话区，短草稿不把滚动手势困住（参考实现的 wheel 接力）。
  el.composerEditor?.addEventListener("wheel", (event: WheelEvent) => {
    const editor = el.composerEditor;
    if (!editor) return;
    if (editor.scrollHeight <= editor.clientHeight + 1) return;
    const atTop = editor.scrollTop <= 0;
    const atBottom = editor.scrollTop + editor.clientHeight >= editor.scrollHeight - 1;
    if (!(event.deltaY < 0 && atTop) && !(event.deltaY > 0 && atBottom)) return;
    const thread = el.agentThread;
    if (!thread) return;
    const before = thread.scrollTop;
    thread.scrollTop = before + event.deltaY;
    if (thread.scrollTop !== before) event.preventDefault();
  }, { passive: false });

  el.composerFileInput?.addEventListener("change", () => {
    const picked = el.composerFileInput.files ? [...el.composerFileInput.files] : [];
    el.composerFileInput.value = "";
    if (picked.length) intakeComposerFiles(picked);
  });

  let composerDragDepth = 0;
  el.composerBox?.addEventListener("dragenter", (event: DragEvent) => {
    event.preventDefault();
    composerDragDepth += 1;
    el.composerBox.classList.add("is-dropping");
  });
  el.composerBox?.addEventListener("dragover", (event: DragEvent) => {
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "copy";
  });
  el.composerBox?.addEventListener("dragleave", () => {
    composerDragDepth = Math.max(0, composerDragDepth - 1);
    if (!composerDragDepth) el.composerBox.classList.remove("is-dropping");
  });
  el.composerBox?.addEventListener("drop", (event: DragEvent) => {
    event.preventDefault();
    composerDragDepth = 0;
    el.composerBox.classList.remove("is-dropping");
    const files = event.dataTransfer?.files ? [...event.dataTransfer.files] : [];
    if (files.length) intakeComposerFiles(files);
  });

  // 卡片外粘贴文件也收（参考实现的文档级 intake 路由）；编辑器自己的粘贴已经 preventDefault，这里跳过。
  document.addEventListener("paste", (event: ClipboardEvent) => {
    if (event.defaultPrevented) return;
    const files = event.clipboardData?.files ? [...event.clipboardData.files] : [];
    if (!files.length) return;
    const target = event.target as HTMLElement | null;
    if (target && (target.isContentEditable || target.closest("input, textarea, [contenteditable='true']"))) return;
    event.preventDefault();
    intakeComposerFiles(files);
    focusComposer();
  });

  // 点工具栏按钮不该把光标从编辑器里抢走（参考实现的 keepFocus）。
  el.composerBox?.addEventListener("mousedown", (event: MouseEvent) => {
    const target = event.target as HTMLElement | null;
    if (!target || !target.closest("button, [role='button'], a")) return;
    event.preventDefault();
  });

  el.contextMeterBtn?.addEventListener("click", () => toggleContextPop());
  document.addEventListener("pointerdown", (event: PointerEvent) => {
    const target = event.target as HTMLElement;
    if (state.contextPopOpen && !target.closest("#contextPop") && !target.closest("#contextMeterBtn")) {
      toggleContextPop(false);
    }
  });
  document.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    if (state.contextPopOpen) toggleContextPop(false);
  });

  el.startBtn.addEventListener("click", (event: MouseEvent) => {
    event.preventDefault();
    const mode = composerPrimaryMode();
    if (mode === "wait" || mode === "idle") return;
    submitComposer();
  });
  el.composerQueue?.addEventListener("click", (event: MouseEvent) => {
    const drop = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-queue-drop]");
    if (!drop) return;
    const id = Number(drop.dataset.queueDrop);
    state.queued = state.queued.filter((item) => item.id !== id);
    renderComposerQueue();
    syncComposerState();
  });

  syncComposerState();

  document.querySelectorAll<HTMLElement>("[data-new-chat]").forEach((button) => {
    button.addEventListener("click", startNewChat);
  });
  document.querySelectorAll<HTMLElement>("[data-open-settings]").forEach((button) => {
    button.addEventListener("click", () => openSettings(button.dataset.openSettings || ""));
  });

  el.permissionSummary?.addEventListener("click", () => {
    if (el.permissionMenu?.hidden) openPermissionMenu();
    else closePermissionMenu();
  });
  el.permissionMenu?.addEventListener("click", (event: MouseEvent) => {
    const option = (event.target as HTMLElement).closest<HTMLElement>("[data-permission-mode]");
    if (option) {
      event.stopPropagation();
      setPermissionMode(option.dataset.permissionMode || "");
      closePermissionMenu(true);
      return;
    }
    if ((event.target as HTMLElement).closest("[data-open-settings]")) closePermissionMenu();
  });
  el.permissionMenu?.addEventListener("keydown", (event: KeyboardEvent) => {
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
    const options = [...el.permissionMenu.querySelectorAll("[data-permission-mode]")];
    if (!options.length) return;
    const current = options.findIndex((option) => option === document.activeElement);
    let next = current;
    if (event.key === "Home") next = 0;
    else if (event.key === "End") next = options.length - 1;
    else if (current < 0) next = event.key === "ArrowUp" ? options.length - 1 : 0;
    else if (event.key === "ArrowDown") next = (current + 1) % options.length;
    else next = (current - 1 + options.length) % options.length;
    event.preventDefault();
    options[next].focus();
  });
  el.permissionPresets.forEach((button) => {
    button.addEventListener("click", () => setPermissionMode(button.dataset.permissionMode || ""));
  });
  document.addEventListener("click", (event: MouseEvent) => {
    if (!(event.target as HTMLElement).closest(".permission-wrap")) closePermissionMenu();
  });
  document.addEventListener("dimworld:agent-context", (event: Event) => {
    state.context = event.detail || null;
  });
  document.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key !== "Escape" || !el.permissionMenu || el.permissionMenu.hidden) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    closePermissionMenu(true);
  }, true);

  initRolePickers();
  el.eventsBtn?.addEventListener("click", openEventAgents);
  el.closeEvents?.addEventListener("click", () => el.eventsDialog?.close());
  el.eventsDialog?.addEventListener("click", (event: MouseEvent) => {
    if (event.target === el.eventsDialog) el.eventsDialog.close();
  });
  el.eventsReload?.addEventListener("click", () => void loadEventAgents());
  el.eventsSave?.addEventListener("click", () => void saveEventAgents());
  el.roleSettingsBtn?.addEventListener("click", () => openRoleSettings("workspaces"));
  for (const tab of el.modelSettingsTabs) {
    tab.addEventListener("click", () => setModelSettingsTab(tab.dataset.modelSettingsTab === "workspaces" ? "workspaces" : "providers"));
  }
  // 添加服务商不再分档：点一下直接进自定义表单，地址与密钥自己填。
  el.modelProviderAdd?.addEventListener("click", () => {
    state.providerError = "";
    editProvider(null);
  });
  el.modelProviderList?.addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest<HTMLElement>("[data-provider-edit]");
    if (!button) return;
    const id = String(button.dataset.providerEdit || "");
    const provider =
      state.providers?.providers.find((item) => item.id === id) ||
      (state.providers?.default.id === id ? state.providers.default : undefined);
    if (provider) editProvider(provider);
  });
  el.providerCancel?.addEventListener("click", () => {
    state.providerEditing = null;
    state.providerError = "";
    state.providerDeleteArmed = "";
    if (el.providerDelete) el.providerDelete.textContent = "删除服务商";
    renderProviders();
  });
  el.providerSave?.addEventListener("click", () => void saveProvider());
  el.providerProbe?.addEventListener("click", () => void probeProvider());
  el.providerDelete?.addEventListener("click", () => void deleteProvider());
  el.providerModelAdd?.addEventListener("click", () => {
    if (!state.providerEditing) return;
    structSyncProviderModels();
    state.providerEditing.models.push({ id: "", reasoning_levels: [], tool_call: true });
    renderProviderModels();
    renderProviders();
    const rows = el.providerModels?.querySelectorAll<HTMLElement>("[data-provider-model-row]");
    rows?.[rows.length - 1]?.querySelector<HTMLInputElement>('[data-provider-model-field="id"]')?.focus();
  });
  el.providerModels?.addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest<HTMLElement>("[data-provider-model-remove]");
    if (!button || !state.providerEditing) return;
    structSyncProviderModels();
    const index = Number(button.dataset.providerModelRemove || "-1");
    if (index < 0) return;
    state.providerEditing.models.splice(index, 1);
    renderProviderModels();
    renderProviders();
  });
  el.closeRoleSettings?.addEventListener("click", () => el.roleSettingsDialog?.close());
  el.roleSettingsDialog?.addEventListener("click", (event: MouseEvent) => {
    if (event.target === el.roleSettingsDialog) el.roleSettingsDialog.close();
  });
  el.roleSettingsSave?.addEventListener("click", () => {
    try {
      void saveRoleSettings(collectRoleProfile());
    } catch (err) {
      if (el.roleSettingsError) {
        el.roleSettingsError.hidden = false;
        el.roleSettingsError.textContent = String(errorMessage(err));
      }
    }
  });
  el.roleSettingsReset?.addEventListener("click", () => {
    void saveRoleSettings({ model: null, reasoning_effort: null, max_context: null });
  });
  el.roleSettingsModel?.addEventListener("change", refreshRoleModelFields);
  el.roleSettingsModel?.addEventListener("input", refreshRoleModelFields);
  el.roleSettingsTarget?.addEventListener("change", () => {
    state.roleSettingsTarget = String(el.roleSettingsTarget.value || state.role);
    renderRoleSettings();
  });
  el.modelRoleList?.addEventListener("click", (event: MouseEvent) => {
    const card = (event.target as HTMLElement).closest<HTMLElement>("[data-role-card]");
    if (!card) return;
    state.roleSettingsTarget = card.dataset.roleCard || state.role;
    renderRoleSettings();
  });
  el.modelBtn?.addEventListener("click", (event: MouseEvent) => {
    event.stopPropagation();
    if (el.modelMenu?.hidden) openModelMenu("root");
    else closeModelMenu();
  });
  el.modelMenu?.addEventListener("click", (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    event.stopPropagation();
    if (target.closest("[data-model-retry]")) {
      void (async () => {
        await refreshRoleSettings();
        renderModelMenu();
      })();
      return;
    }
    if (target.closest("[data-model-close]")) {
      closeModelMenu();
      el.modelBtn?.focus({ preventScroll: true });
      return;
    }
    if (target.closest("[data-model-back]")) {
      openModelMenu("root");
      return;
    }
    if (target.closest("[data-model-settings]")) {
      closeModelMenu();
      openRoleSettings();
      return;
    }
    const go = target.closest<HTMLElement>("[data-model-go]");
    if (go) {
      openModelMenu(go.dataset.modelGo === "effort" ? "effort" : "model");
      return;
    }
    const modelPick = target.closest<HTMLElement>("[data-model-pick]");
    if (modelPick) {
      const id = String(modelPick.dataset.modelPick || "");
      void saveModelSeat({ model: id || null, reasoning_effort: null });
      return;
    }
    const effortPick = target.closest<HTMLElement>("[data-effort-pick]");
    if (effortPick) void saveModelSeat({ reasoning_effort: String(effortPick.dataset.effortPick || "") || null });
  });
  el.modelMenu?.addEventListener("input", (event: Event) => {
    const input = (event.target as HTMLElement).closest<HTMLInputElement>("[data-model-search]");
    if (!input) return;
    state.modelMenuQuery = input.value;
    renderModelMenu();
    requestAnimationFrame(() => {
      const next = el.modelMenu?.querySelector<HTMLInputElement>("[data-model-search]");
      if (!next) return;
      next.focus({ preventScroll: true });
      next.setSelectionRange(next.value.length, next.value.length);
    });
  });
  el.modelMenu?.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Escape" || (event.key === "Tab" && event.shiftKey)) {
      event.preventDefault();
      event.stopPropagation();
      if (state.modelMenuView === "root") closeModelMenu(true);
      else openModelMenu("root");
      return;
    }
    const typingSearch = document.activeElement?.matches?.("[data-model-search]") === true;
    if (
      state.modelMenuView === "model" &&
      !typingSearch &&
      event.key.length === 1 &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey
    ) {
      event.preventDefault();
      state.modelMenuQuery = event.key;
      renderModelMenu();
      requestAnimationFrame(() => {
        const next = el.modelMenu?.querySelector<HTMLInputElement>("[data-model-search]");
        next?.focus({ preventScroll: true });
        next?.setSelectionRange(1, 1);
      });
      return;
    }
    if (event.key === "Tab") {
      const options = [...(el.modelMenu?.querySelectorAll<HTMLElement>("[data-model-option]") || [])];
      if (!options.length) return;
      event.preventDefault();
      const current = options.findIndex((option) => option === document.activeElement);
      (options[current >= 0 ? current : 0] as HTMLElement | undefined)?.click();
      return;
    }
    if (!["ArrowDown", "ArrowUp", "Home", "End", "Enter"].includes(event.key)) return;
    const options = [...(el.modelMenu?.querySelectorAll<HTMLElement>("[data-model-option]") || [])];
    if (!options.length) return;
    const current = options.findIndex((option) => option === document.activeElement);
    if (event.key === "Enter") {
      if (current >= 0) {
        event.preventDefault();
        options[current].click();
      }
      return;
    }
    let next = current;
    if (event.key === "Home") next = 0;
    else if (event.key === "End") next = options.length - 1;
    else if (current < 0) next = event.key === "ArrowUp" ? options.length - 1 : 0;
    else if (event.key === "ArrowDown") next = (current + 1) % options.length;
    else next = (current - 1 + options.length) % options.length;
    event.preventDefault();
    options[next].focus({ preventScroll: true });
  });
  document.addEventListener("click", (event: MouseEvent) => {
    if (!(event.target as HTMLElement).closest(".agent-model-seat")) closeModelMenu();
  });
  el.closeSettings?.addEventListener("click", closeSettings);
  el.closeSettingsBottom?.addEventListener("click", closeSettings);
  el.settingsDialog?.addEventListener("click", (event: MouseEvent) => {
    if (event.target === el.settingsDialog) closeSettings();
  });

  el.historyToggle?.addEventListener("click", () => {
    toggleSidebar(!el.agentBody.classList.contains("sidebar-open"));
  });
  el.sidebarScrim?.addEventListener("click", () => toggleSidebar(false));
  el.sidebarClose?.addEventListener("click", () => toggleSidebar(false));
  el.copyAnswerBtn?.addEventListener("click", () => void copyAnswer());

  document.querySelectorAll<HTMLElement>("[data-suggestion]").forEach((button) => {
    button.addEventListener("click", () => {
      setComposerText(button.dataset.suggestion || "");
      focusComposer();
    });
  });

  for (const input of [el.allowWrite, el.allowNetwork, el.allowProcess, el.allowFilesystem]) {
    input?.addEventListener("change", () => {
      state.codingMode = false;
      updatePermissionSummary();
      renderToolPicker();
    });
  }

  el.codingModeBtn?.addEventListener("click", applyCodingMode);
  el.profile?.addEventListener("change", () => {
    state.codingMode = false;
    void loadTools();
  });

  el.toolPicker.addEventListener("change", (event: Event) => {
    const input = (event.target as HTMLElement).closest<HTMLInputElement>("input[data-tool-name]");
    if (!input) return;
    const name = input.dataset.toolName || "";
    if (input.checked) state.disabledTools.delete(name);
    else state.disabledTools.add(name);
    renderToolCount();
  });

  el.historyList.addEventListener("click", (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const remove = target.closest<HTMLButtonElement>("button[data-history-delete]");
    if (remove && !remove.disabled) {
      void deleteHistoryRun(remove.dataset.historyDelete || "");
      return;
    }
    const more = target.closest<HTMLButtonElement>("button[data-history-more]");
    if (more && !more.disabled) {
      void loadMoreHistory();
      return;
    }
    const button = target.closest<HTMLButtonElement>("button[data-run-id]");
    if (!button || button.disabled) return;
    if (document.querySelector(".app.creator-from-agent")) {
      document.dispatchEvent(new CustomEvent("dimworld:open-agent"));
    }
    void loadRun(button.dataset.runId || "");
  });

  el.approvalList.addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-approval-id]");
    if (!button || button.disabled) return;
    void decideApproval(button.dataset.approvalId || "", button.dataset.decision === "approve");
  });
}

async function init() {
  // 渲染模块需要改 UI 的几个动作由这里注入，避免它反向依赖本文件。
  renderHooks.clearStreamPreview = clearStreamPreview;
  renderHooks.setThreadForRun = setThreadForRun;
  renderHooks.setComposerText = setComposerText;
  renderHooks.setStreamingUi = setStreamingUi;
  renderHooks.setBrowserDock = setBrowserDock;
  renderHooks.toolAllowedByPermissions = toolAllowedByPermissions;
  renderHooks.updatePermissionSummary = updatePermissionSummary;
  renderHooks.setPageStatus = setPageStatus;
  renderHooks.applyRunLimits = applyRunLimits;
  renderHooks.seedConversationFromRun = seedConversationFromRun;
  renderHooks.recallProtocol = recallProtocol;
  renderHooks.toggleSidebar = toggleSidebar;
  slashHooks.cancelRun = cancelRun;
  slashHooks.focusComposer = focusComposer;
  slashHooks.isCoarsePointer = isCoarsePointer;
  slashHooks.openSettings = openSettings;
  slashHooks.setBrowserDock = setBrowserDock;
  slashHooks.setComposerText = setComposerText;
  slashHooks.startNewChat = startNewChat;
  // MCP 模块拉完工具目录后回调这里重画选择器，避免它反向 import 本文件。
  setToolsLoadedHandler(() => {
    renderToolPicker();
    renderToolCatalog();
    renderSuggestionAvailability();
  });
  initAgentModels({
    state,
    hooks: { updateRoleMenuMeta, renderRoleSettings, refreshRoleSettings, renderContextMeter, renderContextPop },
  });
  bind();
  initThemePicker();
  setPermissionMode(loadPermissionMode(), false);
  initAgentWatch();
initAgentBoard();
  if (new URLSearchParams(window.location.search).get("pane") === "browser") {
    setBrowserDock(true);
  }
  state.conversation = loadConversation();
  setPageStatus("准备就绪", "ok");
  renderApprovals();
  updatePermissionSummary();
  autosizeGoal();
  requestAnimationFrame(() => autosizeGoal());
  if (el.composer && "ResizeObserver" in window) {
    composerObserver = new ResizeObserver(() => autosizeGoal());
    composerObserver.observe(el.composer);
  }
  await Promise.all([loadTools(), loadMcpStatus(), loadHistory(), refreshRoleSettings()]);
}

const agentVoiceBridge = {
  isStreaming: () => state.streaming,
  submitGoal(goal: string) {
    const text = String(goal || "").trim();
    if (!text || state.streaming) return false;
    setComposerText(text);
    void startRun("new");
    return true;
  },
  currentAnswer: () => String(state.run?.answer || state.streamText || "").trim(),
  currentStatus: () => String(state.run?.status || ""),
  currentError: () => String(state.run?.error || ""),
  cancel: () => void cancelRun(),
};

window.__cysjAgentVoiceBridge = agentVoiceBridge;
initAgentVoice(agentVoiceBridge);

void init();
