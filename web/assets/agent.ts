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

/// 工作台把输入框、对话框、表单和 iframe 收在同一个 el 表里；
/// 这个交叉接口只声明这些控件实际被调用的成员，避免退回宽泛类型。
type AgentElement = HTMLElement & {
  value: string;
  checked: boolean;
  disabled: boolean;
  placeholder: string;
  src: string;
  files: FileList | null;
  open: boolean;
  showModal(): void;
  close(): void;
  requestSubmit(): void;
  contentWindow: Window | null;
};

const $ = (id: string): AgentElement => document.getElementById(id) as AgentElement;

interface AgentRoleProfile {
  model?: string | null;
  reasoning_effort?: string | null;
  max_context?: number | null;
}

interface AgentRoleView extends AgentRoleProfile {
  id: string;
  name: string;
  global: boolean;
  effective_model: string;
  source: string;
}

interface AgentRolesResponse {
  global: { model: string; max_context?: number | null };
  roles: AgentRoleView[];
}

interface AgentModelInfo {
  id: string;
  display_name?: string;
  context_length?: number | null;
  context_window?: number | null;
  max_input_tokens?: number | null;
  max_output_tokens?: number | null;
  reasoning?: boolean;
  reasoning_levels?: string[];
  tool_call?: boolean;
}

interface ComposerAttachment {
  key: string;
  name: string;
  size: number;
  mediaType: string;
  kind: string;
  status: "uploading" | "ready" | "error";
  progress: number;
  error?: string;
  id?: string;
  path?: string;
  file: File;
  previewUrl?: string;
  xhr?: XMLHttpRequest;
}

interface ProviderModelDraft {
  id: string;
  display_name?: string;
  context_length?: number | null;
  max_output_tokens?: number | null;
  reasoning?: boolean;
  reasoning_levels?: string[];
  tool_call?: boolean;
}

interface ProviderView {
  id: string;
  name: string;
  protocol: string;
  base_url: string;
  model_count: number;
  has_key: boolean;
  builtin: boolean;
  models: ProviderModelDraft[];
}

interface ProviderListResponse {
  default: ProviderView;
  providers: ProviderView[];
  protocols: string[];
}

interface ProviderDraft {
  id: string | null;
  builtin: boolean;
  name: string;
  protocol: string;
  base_url: string;
  has_key: boolean;
  models: ProviderModelDraft[];
}

const REASONING_LABELS: Record<string, string> = {
  none: "不推理",
  low: "低",
  medium: "中",
  high: "高",
  xhigh: "很高",
  max: "最大",
};

const el = {
  form: $("runForm"),
  goal: $("goal"),
  composer: $("composer"),
  composerBox: $("composerBox"),
  composerEditor: $("composerEditor"),
  composerGhost: $("composerGhost"),
  composerAddBtn: $("composerAddBtn"),
  composerFileInput: $("composerFileInput"),
  composerNotice: $("composerNotice"),
  composerQueue: $("composerQueue"),
  composerHint: $("composerHint"),
  contextMeterBtn: $("contextMeterBtn"),
  contextMeterFill: $("contextMeterFill"),
  contextMeterLabel: $("contextMeterLabel"),
  contextPop: $("contextPop"),
  system: $("system"),
  protocol: $("protocol"),
  maxSteps: $("maxSteps"),
  maxToolCalls: $("maxToolCalls"),
  profile: $("agentProfile"),
  allowWrite: $("allowWrite"),
  allowNetwork: $("allowNetwork"),
  allowProcess: $("allowProcess"),
  allowFilesystem: $("allowFilesystem"),
  autoRepair: $("autoRepair"),
  codingModeBtn: $("codingModeBtn"),
  toolPicker: $("toolPicker"),
  toolCount: $("toolCount"),
  toolWorkspace: $("toolWorkspace"),
  startBtn: $("startBtn"),
  cancelBtn: $("cancelBtn"),
  cancelTraceBtn: $("cancelTraceBtn"),
  resumeBtn: $("resumeBtn"),
  refreshHistory: $("refreshHistory"),
  historyList: $("historyList"),
  historySectionLabel: $("historySectionLabel"),
  newChatBtn: $("agentNewChatBtn"),
  newChatLabel: $("newChatLabel"),
  traceTitle: $("traceTitle"),
  traceSub: $("traceSub"),
  rolePickers: [...document.querySelectorAll<HTMLElement>("[data-role-picker]")],
  roleSettingsBtn: $("agentRoleSettingsBtn"),
  roleSettingsDialog: $("roleSettingsDialog"),
  closeRoleSettings: $("closeRoleSettings"),
  roleSettingsName: $("roleSettingsName"),
  roleSettingsSource: $("roleSettingsSource"),
  roleSettingsNote: $("roleSettingsNote"),
  roleSettingsTarget: $("roleSettingsTarget"),
  roleSettingsFields: $("roleSettingsFields"),
  roleSettingsModel: $("roleSettingsModel"),
  roleSettingsModelList: $("roleSettingsModelList"),
  roleSettingsReasoning: $("roleSettingsReasoning"),
  roleSettingsContext: $("roleSettingsContext"),
  roleSettingsDetail: $("roleSettingsDetail"),
  roleSettingsError: $("roleSettingsError"),
  roleSettingsStatus: $("roleSettingsStatus"),
  roleSettingsReset: $("roleSettingsReset"),
  roleSettingsSave: $("roleSettingsSave"),
  modelSeat: $("agentModelSeat"),
  modelBtn: $("agentModelBtn"),
  modelMenu: $("agentModelMenu"),
  modelName: $("agentModelName"),
  modelEffort: $("agentModelEffort"),
  modelRoleList: $("modelRoleList"),
  modelSettingsTabs: [...document.querySelectorAll<HTMLElement>("[data-model-settings-tab]")],
  modelProvidersPane: $("modelProvidersPane"),
  modelWorkspacesPane: $("modelWorkspacesPane"),
  roleSettingsFooterActions: $("roleSettingsFooterActions"),
  modelProviderList: $("modelProviderList"),
  modelProviderAdd: $("modelProviderAdd"),
  providerAddChoices: $("providerAddChoices"),
  providerCatalog: $("providerCatalog"),
  providerEditor: $("modelProviderEditor"),
  providerEditorTitle: $("providerEditorTitle"),
  providerEditorSub: $("providerEditorSub"),
  providerEditorBadge: $("providerEditorBadge"),
  providerName: $("providerName"),
  providerId: $("providerId"),
  providerProtocol: $("providerProtocol"),
  providerBase: $("providerBase"),
  providerKey: $("providerKey"),
  providerKeyHint: $("providerKeyHint"),
  providerModelCount: $("providerModelCount"),
  providerProbe: $("providerProbe"),
  providerProbeStatus: $("providerProbeStatus"),
  providerModels: $("providerModels"),
  providerModelAdd: $("providerModelAdd"),
  providerError: $("providerError"),
  providerDelete: $("providerDelete"),
  providerCancel: $("providerCancel"),
  providerSave: $("providerSave"),
  eventsBtn: $("agentEventsBtn"),
  eventsDialog: $("agentEventsDialog"),
  closeEvents: $("closeAgentEvents"),
  eventsJson: $("agentEventsJson"),
  eventsError: $("agentEventsError"),
  eventsStatus: $("agentEventsStatus"),
  eventsReload: $("agentEventsReload"),
  eventsSave: $("agentEventsSave"),
  traceMeta: $("traceMeta"),
  traceEmpty: $("traceEmpty"),
  traceList: $("traceList"),
  answerPanel: $("answerPanel"),
  answerStatus: $("answerStatus"),
  answerBody: $("answerBody"),
  approvalList: $("approvalList"),
  approvalDock: $("approvalDock"),
  approvalDockCount: $("approvalDockCount"),
  toolList: $("toolList"),
  refreshTools: $("refreshTools"),
  mcpDot: $("mcpDot"),
  mcpStatusText: $("mcpStatusText"),
  mcpStatusHint: $("mcpStatusHint"),
  mcpConfigError: $("mcpConfigError"),
  mcpConfigPath: $("mcpConfigPath"),
  setMcpConfigPath: $("setMcpConfigPath"),
  clearMcpConfigPath: $("clearMcpConfigPath"),
  refreshMcpStatus: $("refreshMcpStatus"),
  exportMcp: $("exportMcp"),
  importMcp: $("importMcp"),
  mcpBackups: $("mcpBackups"),
  mcpBackupCount: $("mcpBackupCount"),
  mcpBackupList: $("mcpBackupList"),
  refreshMcpBackups: $("refreshMcpBackups"),
  reloadMcp: $("reloadMcp"),
  mcpServerList: $("mcpServerList"),
  mcpAdd: $("mcpAdd"),
  mcpEditorSummary: $("mcpEditorSummary"),
  mcpServerJson: $("mcpServerJson"),
  addMcpServer: $("addMcpServer"),
  cancelMcpEdit: $("cancelMcpEdit"),
  mcpInspectDialog: $("mcpInspectDialog"),
  mcpInspectTitle: $("mcpInspectTitle"),
  mcpInspectSub: $("mcpInspectSub"),
  mcpInspectBody: $("mcpInspectBody"),
  closeMcpInspect: $("closeMcpInspect"),
  mcpTabResources: $("mcpTabResources"),
  mcpTabPrompts: $("mcpTabPrompts"),
  agentStatus: $("agentStatus"),
  agentThread: $("agentThread"),
  threadEmpty: $("threadEmpty"),
  goalMessage: $("goalMessage"),
  goalMessageText: $("goalMessageText"),
  agentTurn: $("agentTurn"),
  settingsDialog: $("settingsDialog"),
  closeSettings: $("closeSettings"),
  closeSettingsBottom: $("closeSettingsBottom"),
  permissionSummary: $("permissionSummary"),
  permissionMenu: $("permissionMenu"),
  permissionModes: [...document.querySelectorAll<HTMLElement>("[data-permission-mode]")],
  permissionPresets: [...document.querySelectorAll<HTMLElement>(".permission-preset-grid [data-permission-mode]")],
  copyAnswerBtn: $("copyAnswerBtn"),
  sidebar: $("agentSidebar"),
  sidebarScrim: $("sidebarScrim"),
  sidebarClose: $("sidebarClose"),
  historyToggle: $("historyToggle"),
  agentBody: $("agentBody"),
  teamBtn: $("agentTeamBtn"),
  teamDialog: $("teamDialog"),
  teamDialogClose: $("teamDialogClose"),
  teamDialogCancel: $("teamDialogCancel"),
  teamGoal: $("teamGoal"),
  teamRoles: $("teamRoles"),
  teamSynthesize: $("teamSynthesize"),
  teamResult: $("teamResult"),
  teamStatus: $("teamStatus"),
  teamRunBtn: $("teamRunBtn"),
  browserDock: $("agentBrowserDock"),
  browserToggle: $("agentBrowserToggle"),
  browserFrame: $("agentBrowserFrame"),
  browserScrim: $("agentBrowserScrim"),
  browserClose: $("agentBrowserClose"),
  browserPage: $("agentBrowserPage"),
  browserAgent: $("agentBrowserAgent"),
  threadBrowserBtn: $("threadBrowserBtn"),
};

type RunBody = ReturnType<typeof formBody>;

/* 输入框里的 `/` 指令台由 installSlashCommands() 装好，把两个入口挂在这里，
 * 这样 onComposerInput 与 submitComposer 不用知道菜单和命令表的存在。 */
let syncSlashMenu: () => void = () => {};
let takeSlashCommand: (text: string) => boolean = () => false;
/** 工具条那颗 `/` 按钮：打开、收起，或把空草稿铺成命令入口。 */
let toggleSlashMenu: () => void = () => {};interface QueuedGoal {
  id: number;
  label: string;
  body: RunBody;
}

interface PendingSubmit {
  body: RunBody;
  label: string;
  controller: AbortController;
  runId: string | null;
  startedAt: number;
}

const state = {
  role: "agent",
  roleSettings: null as AgentRolesResponse | null,
  roleSettingsTarget: "",
  providers: null as ProviderListResponse | null,
  settingsTab: "providers" as "providers" | "workspaces",
  providerEditing: null as ProviderDraft | null,
  providerAddMode: "" as "" | "catalog" | "custom",
  providerBusy: false,
  providerProbeBusy: false,
  providerError: "",
  providerDeleteArmed: "",
  models: [] as AgentModelInfo[],
  modelsError: "",
  modelMenuView: "root" as "root" | "model" | "effort",
  modelMenuQuery: "",
  modelMenuSaving: false,
  modelMenuPending: "",
  modelMenuError: "",
  providerName: "",
  providerBase: "",
  roleSettingsSaving: false,
  streaming: false,
  streamText: "",
  serverMaxContext: 0,
  attachments: [] as ComposerAttachment[],
  composer: null as ComposerEditor | null,
  contextPopOpen: false,
  runId: null as string | null,
  run: null as AgentRun | null,
  selectedRunId: null as string | null,
  pendingApprovals: new Map<string, AgentApproval>(),
  approvalBusy: new Set<string>(),
  approvalErrors: new Map<string, string>(),
  disabledTools: new Set<string>(),
  codingMode: false,
  tools: [] as AgentTool[],
  mcp: null as McpStatus | null,
  mcpBusy: false,
  mcpError: "",
  mcpReloadFailures: [] as string[],
  mcpEditingName: "",
  mcpInspectServer: "",
  mcpInspectTab: "resources",
  mcpBackups: [] as McpBackup[],
  epoch: 0,
  cancelRequested: false,
  isResume: false,
  queued: [] as QueuedGoal[],
  pendingSubmit: null as PendingSubmit | null,
  lastFailure: null as { body: RunBody; label: string } | null,
  submitSeq: 0,
  history: [] as AgentRun[],
  historyOffset: 0,
  historyTotal: 0,
  historyLoading: false,
  context: window.__dimworldAgentContext || null,
  conversation: [] as AgentConversationTurn[],
  browserDockLoaded: false,
  browserToolActive: false,
};

let composerObserver: ResizeObserver | null = null;

function emitAgentVoiceEvent(name: string, detail: Record<string, unknown> = {}) {
  try {
    window.dispatchEvent(new CustomEvent(name, { detail }));
  } catch {}
}

const STATUS_LABELS: Record<string, string> = {
  running: "运行中",
  completed: "已完成",
  cancelled: "已取消",
  max_steps: "步数用尽",
  max_tool_calls: "工具调用用尽",
  failed: "失败",
  timeout: "超时",
};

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

interface PermissionPreset {
  write: boolean;
  network: boolean;
  process: boolean;
  filesystem: boolean;
  label: string;
  detail: string;
}

const PERMISSION_PRESETS: Record<string, PermissionPreset> = {
  read: {
    write: false,
    network: false,
    process: false,
    filesystem: false,
    label: "只读",
    detail: "查询与规划，不改动任何东西",
  },
  standard: {
    write: true,
    network: true,
    process: false,
    filesystem: true,
    label: "标准",
    detail: "联网搜索、网页与工作区文件；写入逐次确认；内置浏览器需“全部能力”",
  },
  full: {
    write: true,
    network: true,
    process: true,
    filesystem: true,
    label: "全部能力",
    detail: "联网、进程、文件工具；写操作仍逐次审批",
  },
};

const PERMISSION_KEY = "dimworld.agent.permissionMode";

function loadPermissionMode(): string {
  try {
    const saved = localStorage.getItem(PERMISSION_KEY) || "";
    if (PERMISSION_PRESETS[saved]) return saved;
  } catch {
    /* 隐私模式下读取失败时回退到标准 */
  }
  return "standard";
}

function rememberPermissionMode(mode: string) {
  try {
    localStorage.setItem(PERMISSION_KEY, mode);
  } catch {
    /* 隐私模式下 localStorage 可能不可写 */
  }
}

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

function statusLabel(status: string | undefined) {
  return STATUS_LABELS[status || ""] || status || "未知";
}

function statusClass(status: string | undefined) {
  return ["running", "completed", "failed", "timeout"].includes(status || "")
    ? status
    : status === "cancelled"
      ? "failed"
      : "";
}

function pretty(value: unknown) {
  if (value === undefined) return "";
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
}

function formatTime(ms: unknown) {
  if (!ms) return "—";
  const date = new Date(Number(ms));
  if (Number.isNaN(date.getTime())) return "—";
  return date.toLocaleString("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function autosizeGoal() {
  const editor = state.composer;
  if (!editor) return;
  const width = editor.element.getBoundingClientRect().width;
  if (width < 80) return;
  editor.setPlaceholder(
    state.attachments.length > 0
      ? (width < 500 ? "补一句要怎么处理…" : "可以直接发送，或补一句想让我怎么处理这些文件")
      : width < 500
        ? "给 Agent 一个目标…"
        : "给 Agent 一个目标，例如：先查最近的聊天，再总结北境相关设定",
  );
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

/* ── 输入框的 `/` 指令台 ─────────────────────────────────
 *
 * 不是塞给模型的咒语，是工作台自己的捷径：敲 `/` 就地跳面板、改状态、铺底稿，
 * 不必再去顶栏翻按钮。中英文都能匹配（`/停` 与 `/stop` 是同一个）；
 * 参数按「命令 空格 内容」走，只有铺底稿型的命令会改写输入框，其余立刻执行。
 */

type SlashCommand = {
  id: string;
  word: string;
  label: string;
  hint: string;
  words: string[];
  run?: () => void;
  text?: (arg: string) => string;
};

function installSlashCommands(): void {
  const root = $("composerSlash");
  const list = $("composerSlashList");
  const foot = $("composerSlashFoot");
  if (!root || !list || !foot) return;

  const entries: SlashCommand[] = [
    {
      id: "stage",
      word: "stage",
      label: "回主舞台",
      hint: "跳回次元世界，接着上一场演",
      words: ["舞台", "主页", "次元世界", "回去"],
      run: () => { window.location.href = apiUrl(""); },
    },
    {
      id: "cast",
      word: "cast",
      label: "角色卡",
      hint: "主舞台的人物列：导入新卡、改头像、改口吻",
      words: ["角色", "人物", "角色卡", "人设"],
      run: () => { window.location.href = apiUrl("?tab=character"); },
    },
    {
      id: "world",
      word: "world",
      label: "世界书",
      hint: "关键词怎么触发、哪些条目常驻",
      words: ["世界", "世界书", "设定集", "lore"],
      run: () => { window.location.href = apiUrl("?tab=world"); },
    },
    {
      id: "memory",
      word: "memory",
      label: "长期记忆",
      hint: "抽出来的旧账，按人按群翻",
      words: ["记忆", "回忆", "旧账", "memory"],
      run: () => { window.location.href = apiUrl("?tab=memory"); },
    },
    {
      id: "preset",
      word: "preset",
      label: "预设",
      hint: "系统提示、越狱串、采样参数都在这儿",
      words: ["预设", "提示词", "prompt"],
      run: () => { window.location.href = apiUrl("?tab=preset"); },
    },
    {
      id: "new",
      word: "new",
      label: "新任务",
      hint: "清掉这一轮，开一条新对话",
      words: ["新", "新任务", "清空对话", "reset"],
      run: () => startNewChat(),
    },
    {
      id: "stop",
      word: "stop",
      label: "停止",
      hint: "停下正在跑的这一轮",
      words: ["停", "停止", "取消", "cancel"],
      run: () => {
        if (!state.streaming && !state.pendingSubmit) {
          toast("现在没有在跑的任务。");
          return;
        }
        void cancelRun();
      },
    },
    {
      id: "retry",
      word: "retry",
      label: "重试上一条",
      hint: "把上一次的目标填回输入框",
      words: ["重试", "再来", "again"],
      run: () => {
        const goal = String(state.run?.goal || "").trim();
        if (!goal) {
          toast("还没有可以重试的目标。");
          return;
        }
        setComposerText(goal);
        toast("上一次的目标已填回，回车就重发。");
      },
    },
    {
      id: "plan",
      word: "plan",
      label: "先列计划",
      hint: "把目标包成「先列步骤，再动手」",
      words: ["计划", "先计划", "拆解"],
      text: (arg: string) => (
        arg
          ? `先列出你准备怎么完成，再开始执行。目标：${arg}`
          : "先列出你准备怎么完成这个任务，再开始执行。"
      ),
    },
    {
      id: "clear",
      word: "clear",
      label: "清空草稿",
      hint: "只清输入框，不动对话",
      words: ["清空", "清", "删掉"],
      run: () => {
        setComposerText("");
        toast("草稿已清空。");
      },
    },
    {
      id: "files",
      word: "files",
      label: "添加文件",
      hint: "打开文件选择，也能直接拖进来",
      words: ["附件", "文件", "上传", "file"],
      run: () => el.composerFileInput?.click(),
    },
    {
      id: "coding",
      word: "coding",
      label: "编程模式",
      hint: "文件、Git、测试，步数拉到 24",
      words: ["编程", "代码", "工程"],
      run: () => el.codingModeBtn?.click(),
    },
    {
      id: "run",
      word: "run",
      label: "运行设置",
      hint: "步数、工具画像、权限细项",
      words: ["设置", "运行设置", "步数", "权限"],
      run: () => openSettings("run"),
    },
    {
      id: "tools",
      word: "tools",
      label: "工具目录",
      hint: "看这次到底开了哪些工具",
      words: ["工具", "工具目录"],
      run: () => openSettings("tools"),
    },
    {
      id: "model",
      word: "model",
      label: "模型座位",
      hint: "换模型、调思考强度",
      words: ["模型", "换模型", "思考"],
      run: () => openModelMenu("root"),
    },
    {
      id: "browser",
      word: "browser",
      label: "内置浏览器",
      hint: "打开右侧那个受控浏览器",
      words: ["浏览器", "网页", "打开网页"],
      run: () => setBrowserDock(true, { focus: true }),
    },
    {
      id: "watch",
      word: "watch",
      label: "项目值守",
      hint: "带着当前现场去查项目",
      words: ["值守", "项目值守", "卡住"],
      run: () => document.getElementById("agentWatchBtn")?.click(),
    },
    {
      id: "team",
      word: "team",
      label: "多 Agent 会诊",
      hint: "几个视角并行读一遍再合",
      words: ["会诊", "多agent", "评审"],
      run: () => openTeamDialog(),
    },
    {
      id: "voice",
      word: "voice",
      label: "语音",
      hint: "开口说，说完自动发",
      words: ["语音", "说话", "麦克风", "朗读"],
      run: () => document.getElementById("agentVoiceBtn")?.click(),
    },
    {
      id: "theme",
      word: "theme",
      label: "换主题",
      hint: "轮到下一个界面场景",
      words: ["主题", "皮肤", "场景"],
      run: () => {
        const id = cycleTheme();
        const meta = THEMES.find((theme) => theme.id === id);
        toast(`主题：${meta?.name || id}`);
      },
    },
    {
      id: "help",
      word: "help",
      label: "全部命令",
      hint: "把清单重新摊开",
      words: ["帮助", "命令", "?"],
      run: () => {
        index = 0;
        render("");
      },
    },
  ];

  let open = false;
  let index = 0;
  let items: SlashCommand[] = [];
  let lastQuery = "";

  // 分组只影响空查询时的视觉节奏；过滤时按匹配度排，不插小标题。
  const GROUPS: Record<string, string> = {
    stage: "去舞台", cast: "去舞台", world: "去舞台", memory: "去舞台", preset: "去舞台",
    new: "动手", stop: "动手", retry: "动手", plan: "动手", clear: "动手",
    files: "输入", coding: "输入",
    run: "面板", tools: "面板", model: "面板", browser: "面板",
    watch: "面板", team: "面板", voice: "面板", theme: "画面",
    help: "其它",
  };

  /** 把输入框文字读成「命令 + 参数」；不是命令输入就返回 null。 */
  function parseInput(text: string): { name: string; arg: string | null } | null {
    if (!text.startsWith("/") || text.includes("\n") || text.length > 64) return null;
    const body = text.slice(1);
    const gap = body.search(/\s/);
    if (gap < 0) return { name: body.trim().toLowerCase(), arg: null };
    return { name: body.slice(0, gap).toLowerCase(), arg: body.slice(gap + 1).trim() };
  }

  function findEntry(name: string): SlashCommand | null {
    if (!name) return null;
    return entries.find((entry) => (
      entry.word === name || entry.words.some((word) => word.toLowerCase() === name)
    )) || null;
  }

  function match(query: string): SlashCommand[] {
    if (!query) return entries.slice();
    const q = query.toLowerCase();
    const hits: Array<{ entry: SlashCommand; score: number }> = [];
    for (const entry of entries) {
      let score = -1;
      if (entry.word.startsWith(q)) score = 0;
      else if (entry.words.some((word) => word.toLowerCase().startsWith(q))) score = 1;
      else if (entry.word.includes(q) || entry.words.some((word) => word.toLowerCase().includes(q) || word.includes(query))) score = 2;
      else if (entry.label.includes(query) || entry.hint.includes(query)) score = 3;
      if (score >= 0) hits.push({ entry, score });
    }
    return hits.sort((a, b) => a.score - b.score).map((hit) => hit.entry);
  }

  function render(query: string): void {
    items = match(query);
    index = Math.min(index, Math.max(items.length - 1, 0));
    if (!items.length) {
      list.innerHTML = `<p class="composer-slash-empty">没有这条命令 · 试试 <b>/help</b></p>`;
      foot.textContent = "";
      root.hidden = false;
      open = true;
      el.composerAddBtn?.setAttribute("aria-expanded", "true");
      return;
    }
    let html = "";
    let lastGroup = "";
    items.forEach((entry, i) => {
      if (!query) {
        const group = GROUPS[entry.id] || "其它";
        if (group !== lastGroup) {
          lastGroup = group;
          html += `<p class="composer-slash-group" role="presentation">${group}</p>`;
        }
      }
      html += (
        `<button type="button" class="composer-slash-item${i === index ? " is-on" : ""}" role="option"`
        + ` data-slash="${entry.id}" aria-selected="${i === index}">`
        + `<span class="composer-slash-word">/${entry.word}</span>`
        + `<span class="composer-slash-copy"><b>${entry.label}</b><small>${entry.hint}</small></span>`
        + `</button>`
      );
    });
    list.innerHTML = html;
    foot.textContent = query
      ? `${items.length} 条 · Enter 执行`
      : `共 ${items.length} 条 · 滚动看全 · Enter 执行`;
    root.hidden = false;
    open = true;
    el.composerAddBtn?.setAttribute("aria-expanded", "true");
  }

  function close(): void {
    if (!open) return;
    open = false;
    items = [];
    lastQuery = "";
    root.hidden = true;
    list.innerHTML = "";
    foot.textContent = "";
    el.composerAddBtn?.setAttribute("aria-expanded", "false");
  }

  function move(delta: number): void {
    if (!items.length) return;
    index = (index + delta + items.length) % items.length;
    // 列表里夹着分组标题，按 [data-slash] 取按钮，索引才和 items 对齐。
    const nodes = Array.from(list.querySelectorAll<HTMLElement>("[data-slash]"));
    nodes.forEach((node, i) => {
      const on = i === index;
      node.classList.toggle("is-on", on);
      node.setAttribute("aria-selected", String(on));
    });
    nodes[index]?.scrollIntoView({ block: "nearest" });
  }

  function complete(): void {
    const entry = items[index];
    if (!entry) return;
    setComposerText(`/${entry.word} `);
    close();
    focusComposer();
  }

  function execute(entry: SlashCommand, arg: string | null): void {
    if (entry.text) {
      setComposerText(entry.text(arg ?? ""));
      close();
      focusComposer();
      toast(`/${entry.word} 铺好了底稿，改完再发。`);
      return;
    }
    setComposerText("");
    close();
    focusComposer();
    entry.run?.();
  }

  syncSlashMenu = () => {
    if (!state.composer) return;
    const parsed = parseInput(el.goal.value);
    if (!parsed || parsed.arg !== null) {
      close();
      return;
    }
    // 只有查询词变了才把光标复位；同一批候选项里按 ↓ 选中的位置不该被重渲染吃掉。
    if (parsed.name !== lastQuery) {
      index = 0;
      lastQuery = parsed.name;
    }
    render(parsed.name);
  };

  takeSlashCommand = (text: string) => {
    const parsed = parseInput(text);
    if (!parsed || parsed.arg === null) return false;
    const entry = findEntry(parsed.name);
    if (!entry?.text) return false;
    execute(entry, parsed.arg);
    return true;
  };

  toggleSlashMenu = () => {
    if (open) {
      close();
      return;
    }
    const text = el.goal?.value ?? "";
    if (!text.trim()) {
      setComposerText("/");
      focusComposer();
      return;
    }
    if (!text.startsWith("/")) {
      toast("命令会替换当前草稿：先清空输入框，或在开头敲 /");
      return;
    }
    focusComposer();
    syncSlashMenu();
  };

  list.addEventListener("click", (event: MouseEvent) => {
    const item = (event.target as HTMLElement).closest<HTMLElement>("[data-slash]");
    if (!item) return;
    event.preventDefault();
    event.stopPropagation();
    const entry = entries.find((candidate) => candidate.id === item.dataset.slash);
    if (entry) execute(entry, null);
  });

  // 鼠标扫过就跟键盘选中同步，避免「看着 A 按回车执行 B」。
  list.addEventListener("mousemove", (event: MouseEvent) => {
    const item = (event.target as HTMLElement).closest<HTMLElement>("[data-slash]");
    if (!item) return;
    const at = items.findIndex((entry) => entry.id === item.dataset.slash);
    if (at >= 0 && at !== index) move(at - index);
  });

  // 捕获阶段拦在编辑器自己身上：先于它的 Enter 提交和撤回，焦点在哪也只会有一份处理。
  el.composerEditor?.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.isComposing || event.keyCode === 229) return;
    const key = event.key;
    if (!open) {
      // 移动端 Esc 收键盘：菜单没开时把焦点交还系统，草稿原样留着。
      if (key === "Escape" && isCoarsePointer()) el.composerEditor?.blur();
      return;
    }
    if (key === "ArrowDown" || key === "ArrowUp") {
      event.preventDefault();
      event.stopPropagation();
      move(key === "ArrowDown" ? 1 : -1);
      return;
    }
    if (key === "Tab") {
      event.preventDefault();
      event.stopPropagation();
      complete();
      return;
    }
    if (key === "Enter" && !event.shiftKey) {
      if (!items.length) {
        close();
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      const entry = items[index];
      if (entry) execute(entry, null);
      return;
    }
    if (key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close();
    }
  }, true);

  document.addEventListener("mousedown", (event: MouseEvent) => {
    if (!open) return;
    const target = event.target as Node;
    if (root.contains(target) || el.composerEditor?.contains(target)) return;
    close();
  });
}

/* ── 输入框附件 ─────────────────────────────────────────
 *
 * 附件先落到 Agent 工作区 `_attachments/<id>/`，再把 id 交给运行请求；
 * 服务端按 id 反查真实路径写进 system，所以 Agent 能用文件工具真的读到。
 * 上传中/失败/就绪三态都摆在 chip 上，失败可重试，也能单独移除。
 */

const ATTACH_LIMIT_BYTES = 32 * 1024 * 1024;
const ATTACH_LIMIT_COUNT = 12;
const ATTACH_TOKEN_ESTIMATE = 240;

function humanFileSize(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

function attachmentKindLabel(kind: string): string {
  const labels: Record<string, string> = {
    image: "图片",
    text: "文本",
    pdf: "PDF",
    audio: "音频",
    video: "视频",
  };
  return labels[kind] || "文件";
}

function attachmentIcon(kind: string): string {
  switch (kind) {
    case "image": return "图";
    case "text": return "文";
    case "pdf": return "PDF";
    case "audio": return "声";
    case "video": return "影";
    default: return "件";
  }
}

function guessAttachmentKind(file: File): string {
  const type = (file.type || "").toLowerCase();
  if (type.startsWith("image/")) return "image";
  if (type === "application/pdf") return "pdf";
  if (type.startsWith("audio/")) return "audio";
  if (type.startsWith("video/")) return "video";
  if (type.startsWith("text/") || /(json|xml|javascript|typescript)/.test(type)) return "text";
  const ext = (file.name.split(".").pop() || "").toLowerCase();
  if (["md", "markdown", "txt", "log", "csv", "json", "yaml", "yml", "toml", "rs", "py", "ts", "tsx", "js", "html", "css", "sh"].includes(ext)) {
    return "text";
  }
  if (["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"].includes(ext)) return "image";
  return "file";
}

let composerNoticeTimer = 0;
let composerNoticeSeq = 0;
let lastUploadNotice = "";

function showComposerNotice(text: string, level: "info" | "error" = "info", autoClearMs = 0) {
  const node = el.composerNotice;
  if (!node) return;
  window.clearTimeout(composerNoticeTimer);
  composerNoticeSeq += 1;
  const seq = composerNoticeSeq;
  if (!text) {
    node.hidden = true;
    node.textContent = "";
    node.dataset.level = "";
    return;
  }
  node.hidden = false;
  node.textContent = text;
  node.dataset.level = level;
  if (autoClearMs > 0) {
    composerNoticeTimer = window.setTimeout(() => {
      if (seq !== composerNoticeSeq) return;
      showComposerNotice("");
    }, autoClearMs);
  }
}

function composerChipHtml(item: ComposerAttachment): { html: string; title: string } {
  const thumb = item.kind === "image" && item.previewUrl
    ? `<span class="composer-chip-thumb has-image" style="background-image:url('${escapeHtml(item.previewUrl)}')"></span>`
    : `<span class="composer-chip-thumb" data-kind="${escapeHtml(item.kind)}">${escapeHtml(attachmentIcon(item.kind))}</span>`;
  const status = item.status === "uploading"
    ? `<span class="composer-chip-pulse" aria-hidden="true"></span>`
    : item.status === "error"
      ? `<span class="composer-chip-error" aria-hidden="true"></span>`
      : "";
  const retry = item.status === "error"
    ? `<button type="button" class="composer-chip-retry" data-attach-action="retry">重试</button>`
    : "";
  const progress = item.status === "uploading"
    ? `<span class="composer-chip-progress"><i style="width:${Math.max(2, Math.round(item.progress))}%"></i></span>`
    : "";
  const html = [
    thumb,
    `<span class="composer-chip-name">${escapeHtml(item.name)}</span>`,
    status,
    retry,
    `<button type="button" class="composer-chip-remove" data-attach-action="remove" aria-label="移除 ${escapeHtml(item.name)}">×</button>`,
    progress,
  ].join("");
  const title = item.status === "error"
    ? (item.error || "上传失败")
    : item.status === "uploading"
      ? `上传中 ${Math.round(item.progress)}%`
      : `${humanFileSize(item.size)} · ${attachmentKindLabel(item.kind)}`;
  return { html, title };
}

function renderComposerAttachments() {
  if (!state.composer) return;
  const views: ComposerChipView[] = state.attachments.map((item) => {
    const chip = composerChipHtml(item);
    return { key: item.key, status: item.status, html: chip.html, title: chip.title };
  });
  state.composer.syncChips(views);
}

function updateComposerUploadNotice() {
  const uploading = state.attachments.filter((item) => item.status === "uploading").length;
  const failed = state.attachments.filter((item) => item.status === "error").length;
  const key = `${uploading}:${failed}`;
  if (key === lastUploadNotice) return;
  lastUploadNotice = key;
  if (uploading) {
    showComposerNotice(`${uploading} 个文件正在上传，传完才能发。`, "info");
  } else if (failed) {
    showComposerNotice(`${failed} 个文件没传上去，点“重试”或先移除。`, "error", 6000);
  } else {
    showComposerNotice("");
  }
}

function composerHasReadyAttachment(): boolean {
  return state.attachments.some((item) => item.status === "ready");
}

function composerUploadsPending(): boolean {
  return state.attachments.some((item) => item.status !== "ready");
}

function composerDraftEmpty(): boolean {
  return !el.goal.value.trim() && !composerHasReadyAttachment();
}

/** 主按钮此刻代表什么动作：停止 / 排队 / 继续 / 发送 / 什么都不做。 */
function composerPrimaryMode(): "wait" | "queue" | "continue" | "send" | "idle" {
  if (state.streaming || state.pendingSubmit) {
    // 运行中主键只负责“排队发送”，空草稿就退回等待态；停止交给左边那颗独立键。
    if (state.cancelRequested || composerDraftEmpty()) return "wait";
    return "queue";
  }
  if (composerDraftEmpty()) return state.lastFailure ? "continue" : "idle";
  return "send";
}

function renderComposerPrimary() {
  const btn = el.startBtn;
  if (!btn) return;
  const submitting = state.pendingSubmit !== null;
  const running = state.streaming || submitting;
  const canceling = running && state.cancelRequested;
  const draftEmpty = composerDraftEmpty();
  const waitMode = running && (canceling || draftEmpty);
  const queueMode = running && !canceling && !draftEmpty;
  const continueMode = !running && draftEmpty && state.lastFailure !== null;
  const sendMode = !running && !draftEmpty;
  const blockedByUploads = composerUploadsPending();

  let disabled = false;
  if (waitMode) disabled = true;
  else if (!queueMode && !continueMode && !sendMode) disabled = true;
  else if (blockedByUploads) disabled = true;

  btn.classList.toggle("is-wait", waitMode);
  btn.classList.toggle("is-busy", canceling);
  btn.classList.toggle("is-queue", queueMode);
  btn.classList.toggle("is-continue", continueMode);
  btn.classList.toggle("is-idle", !waitMode && !queueMode && !continueMode && !sendMode);
  btn.disabled = disabled;
  btn.setAttribute("aria-disabled", disabled ? "true" : "false");

  const label = waitMode ? "运行中" : queueMode ? "排队发送" : continueMode ? "继续" : "发送";
  btn.setAttribute("aria-label", label);
  btn.setAttribute(
    "title",
    waitMode
      ? canceling
        ? "正在停止…"
        : "这一轮在跑，停止按左边那颗"
      : queueMode
        ? "这一轮跑完后接着发"
        : continueMode
          ? "重跑上一次失败的目标"
          : "发送",
  );
  const glyph = btn.querySelector<HTMLElement>(".composer-primary-glyph");
  if (glyph) glyph.textContent = waitMode ? (canceling ? "◌" : "·") : queueMode ? "⇥" : continueMode ? "▶" : "↑";
}

function renderComposerHint() {
  const hint = el.composerHint;
  if (!hint) return;
  if (state.pendingSubmit) {
    // 拿到 run id 之后就已经能插话了，不必等第一条事件；空草稿仍然只是防重复提交。
    hint.textContent = state.pendingSubmit.runId && !composerDraftEmpty()
      ? "运行中 · Enter 排队 · Ctrl+Enter 插话"
      : "正在提交…Enter 会排队，不会重复提交";
    return;
  }
  if (state.streaming) {
    if (state.cancelRequested) hint.textContent = "正在停止…";
    else if (!composerDraftEmpty()) hint.textContent = "运行中 · Enter 排队 · Ctrl+Enter 插话";
    else hint.textContent = "运行中 · Enter 不会重复提交";
    return;
  }
  if (composerUploadsPending()) {
    hint.textContent = "文件传完再发";
    return;
  }
  if (state.lastFailure && composerDraftEmpty()) {
    hint.textContent = "上一次没跑成 · Enter 重试";
    return;
  }
  hint.textContent = "Enter 发送 · Shift + Enter 换行";
}

/** 排队条：常驻在胶囊上方，不用弹窗；每条能单独撤掉。 */
function renderComposerQueue() {
  const box = el.composerQueue;
  if (!box) return;
  if (!state.queued.length) {
    box.hidden = true;
    box.replaceChildren();
    return;
  }
  const head = document.createElement("span");
  head.className = "composer-queue-head";
  head.textContent = `排队 ${state.queued.length}`;
  const nodes: HTMLElement[] = [head];
  for (const item of state.queued.slice(0, 4)) {
    const chip = document.createElement("span");
    chip.className = "composer-queue-item";
    chip.title = item.label;
    const text = document.createElement("span");
    text.className = "composer-queue-text";
    text.textContent = item.label;
    const drop = document.createElement("button");
    drop.type = "button";
    drop.className = "composer-queue-drop";
    drop.dataset.queueDrop = String(item.id);
    drop.setAttribute("aria-label", "移出队列");
    drop.textContent = "×";
    chip.append(text, drop);
    nodes.push(chip);
  }
  if (state.queued.length > 4) {
    const more = document.createElement("span");
    more.className = "composer-queue-item";
    more.textContent = `还有 ${state.queued.length - 4} 条`;
    nodes.push(more);
  }
  box.replaceChildren(...nodes);
  box.hidden = false;
}

function syncComposerState() {
  renderComposerPrimary();
  renderComposerHint();
  updateComposerUploadNotice();
  renderContextMeter();
  renderContextPop();
  autosizeGoal();
}

function intakeComposerFiles(files: File[]) {
  if (!files.length) return;
  if (state.streaming) {
    showComposerNotice("这一轮还在跑，先停下再加附件。", "error", 5000);
    return;
  }
  const room = ATTACH_LIMIT_COUNT - state.attachments.length;
  if (room <= 0) {
    showComposerNotice(`一次最多带 ${ATTACH_LIMIT_COUNT} 个附件。`, "error", 5000);
    return;
  }
  if (files.length > room) {
    showComposerNotice(`一次最多带 ${ATTACH_LIMIT_COUNT} 个附件，多出的没加。`, "error", 5000);
  }
  for (const file of files.slice(0, room)) {
    if (!file.size) {
      showComposerNotice(`「${file.name}」是空文件，没有加上。`, "error", 5000);
      continue;
    }
    if (file.size > ATTACH_LIMIT_BYTES) {
      showComposerNotice(`「${file.name}」超过 ${humanFileSize(ATTACH_LIMIT_BYTES)}，没有加上。`, "error", 6000);
      continue;
    }
    const item: ComposerAttachment = {
      key: `a${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`,
      name: file.name || "attachment.bin",
      size: file.size,
      mediaType: file.type || "application/octet-stream",
      kind: guessAttachmentKind(file),
      status: "uploading",
      progress: 0,
      file,
    };
    if (item.kind === "image") item.previewUrl = URL.createObjectURL(file);
    state.attachments.push(item);
    const chip = composerChipHtml(item);
    state.composer?.insertChip({ key: item.key, status: item.status, html: chip.html, title: chip.title });
    void uploadComposerAttachment(item);
  }
  renderComposerAttachments();
  syncComposerState();
}

function uploadComposerAttachment(item: ComposerAttachment): Promise<void> {
  return new Promise((resolve) => {
    item.status = "uploading";
    item.progress = 0;
    item.error = undefined;
    const xhr = new XMLHttpRequest();
    item.xhr = xhr;
    const settle = (status: "ready" | "error", error?: string) => {
      item.status = status;
      item.error = error;
      if (item.xhr === xhr) item.xhr = undefined;
      renderComposerAttachments();
      syncComposerState();
      resolve();
    };
    xhr.open("POST", apiUrl(`api/agent/attachments?name=${encodeURIComponent(item.name)}`));
    const token = readToken();
    if (token) xhr.setRequestHeader("x-dimworld-token", token);
    xhr.setRequestHeader(
      "Content-Type",
      item.mediaType && item.mediaType !== "application/octet-stream" ? item.mediaType : "application/octet-stream",
    );
    xhr.timeout = 120_000;
    xhr.upload.onprogress = (event) => {
      if (!event.lengthComputable || !event.total) return;
      item.progress = Math.min(99, (event.loaded / event.total) * 100);
      renderComposerAttachments();
    };
    xhr.onload = () => {
      if (xhr.status >= 200 && xhr.status < 300) {
        try {
          const payload = JSON.parse(xhr.responseText || "{}") as {
            id?: string;
            path?: string;
            kind?: string;
            media_type?: string;
          };
          if (!payload.id) throw new Error("服务端没有返回附件 id");
          item.id = payload.id;
          item.path = payload.path;
          if (payload.kind) item.kind = payload.kind;
          if (payload.media_type) item.mediaType = payload.media_type;
          item.progress = 100;
          settle("ready");
        } catch (err) {
          settle("error", errorMessage(err));
        }
        return;
      }
      let message = `上传失败（${xhr.status}）`;
      try {
        const payload = JSON.parse(xhr.responseText || "{}") as { error?: string };
        if (payload.error) message = payload.error;
      } catch {}
      if (xhr.status === 401) message = "需要访问令牌";
      if (xhr.status === 413) message = `文件超过 ${humanFileSize(ATTACH_LIMIT_BYTES)}`;
      settle("error", message);
    };
    xhr.onerror = () => settle("error", "网络中断，没能传上去");
    xhr.ontimeout = () => settle("error", "上传超时");
    xhr.onabort = () => {
      if (item.status === "uploading") settle("error", "已取消");
    };
    xhr.send(item.file);
  });
}

function retryComposerAttachment(key: string) {
  const item = state.attachments.find((entry) => entry.key === key);
  if (!item || item.status === "uploading") return;
  if (item.id) {
    item.id = undefined;
    item.path = undefined;
  }
  item.status = "uploading";
  item.error = undefined;
  item.progress = 0;
  renderComposerAttachments();
  syncComposerState();
  void uploadComposerAttachment(item).then(() => {});
}

function removeComposerAttachment(key: string, keepServer = false) {
  const index = state.attachments.findIndex((item) => item.key === key);
  if (index < 0) return;
  const [item] = state.attachments.splice(index, 1);
  item.xhr?.abort();
  if (item.previewUrl) URL.revokeObjectURL(item.previewUrl);
  if (item.id && !keepServer) {
    void fetch(apiUrl(`api/agent/attachments/${encodeURIComponent(item.id)}`), withToken({ method: "DELETE" }))
      .catch(() => {});
  }
  renderComposerAttachments();
  syncComposerState();
  if (el.goal) autosizeGoal();
}

/// 运行真正开始后清空草稿附件；服务端文件保留，Agent 还要按路径读。
function clearComposerAttachments(keepServer = true) {
  for (const item of state.attachments) {
    item.xhr?.abort();
    if (item.previewUrl) URL.revokeObjectURL(item.previewUrl);
    if (item.id && !keepServer) {
      void fetch(apiUrl(`api/agent/attachments/${encodeURIComponent(item.id)}`), withToken({ method: "DELETE" }))
        .catch(() => {});
    }
  }
  state.attachments = [];
  lastUploadNotice = "";
  renderComposerAttachments();
  syncComposerState();
}

/* ── 上下文用量 ─────────────────────────────────────────
 *
 * 后端会按角色 max_context 与模型窗口裁剪提示词；这里只是把“这轮大概
 * 会占多少”摆在输入框下面，让人知道什么时候该清历史或换模型。
 */

function estimateTokens(text: string): number {
  if (!text) return 0;
  let cjk = 0;
  let other = 0;
  for (const ch of text) {
    if (/[\u3400-\u9fff\u3040-\u30ff\uac00-\ud7af]/.test(ch)) cjk += 1;
    else other += 1;
  }
  return cjk + Math.ceil(other / 4);
}

function activeContextModel(): AgentModelInfo | null {
  const profile = roleProfile(state.role);
  const id = String(profile?.effective_model || profile?.model || globalModelName() || "");
  if (!id) return null;
  const exact = state.models.find((model) => model.id === id);
  if (exact) return exact;
  const tail = id.split("/").pop();
  return state.models.find((model) => model.id.split("/").pop() === tail) || null;
}

function contextBudget(): { limit: number; used: number; roleLimit: number | null; info: AgentModelInfo | null; known: boolean } {
  const info = activeContextModel();
  const roleLimit = roleProfile(state.role)?.max_context ?? null;
  const native = Number(info?.context_length || info?.context_window || info?.max_input_tokens || 0);
  // 后端默认预算来自 config.max_context；模型窗口只是能力上限。
  const fallback = Number(state.serverMaxContext || 0);
  const known = Boolean((roleLimit && roleLimit > 0) || fallback > 0 || native > 0);
  const limit = roleLimit && roleLimit > 0 ? roleLimit : fallback > 0 ? fallback : native > 0 ? native : 128_000;
  const historyTokens = estimateTokens(state.conversation.map((turn) => turn.content).join("\n"));
  const goalTokens = estimateTokens(el.goal.value);
  const readyCount = state.attachments.filter((item) => item.status === "ready").length;
  const used = historyTokens + goalTokens + readyCount * ATTACH_TOKEN_ESTIMATE;
  return { limit, used, roleLimit, info, known };
}

function formatTokenCount(value: number): string {
  if (value >= 1000) return `${(value / 1000).toFixed(value >= 10_000 ? 0 : 1)}K`;
  return String(value);
}

function renderContextMeter() {
  const fill = el.contextMeterFill;
  const label = el.contextMeterLabel;
  if (!fill || !label) return;
  const { limit, used, known } = contextBudget();
  const ratio = limit > 0 ? Math.min(1, used / limit) : 0;
  fill.style.width = `${Math.max(used > 0 ? 2 : 0, ratio * 100)}%`;
  el.contextMeterBtn.classList.toggle("is-warm", ratio >= 0.8);
  if (!known) {
    label.textContent = used > 0 ? `上下文 ${formatTokenCount(used)}` : "上下文 --";
    el.contextMeterBtn.setAttribute("title", "还在读模型和角色设置");
    return;
  }
  label.textContent = used > 0
    ? `上下文 ${formatTokenCount(used)} / ${formatTokenCount(limit)}`
    : `上下文窗口 ${formatTokenCount(limit)}`;
  el.contextMeterBtn.setAttribute(
    "title",
    `本轮大约占 ${Math.round(ratio * 100)}% 的上下文窗口；点开看明细`,
  );
}

function renderContextPop() {
  const pop = el.contextPop;
  if (!pop) return;
  if (!state.contextPopOpen) {
    pop.hidden = true;
    return;
  }
  const budget = contextBudget();
  const historyTokens = estimateTokens(state.conversation.map((turn) => turn.content).join("\n"));
  const goalTokens = estimateTokens(el.goal.value);
  const ready = state.attachments.filter((item) => item.status === "ready");
  const attachTokens = ready.length * ATTACH_TOKEN_ESTIMATE;
  const ratio = budget.limit > 0 ? Math.min(1, budget.used / budget.limit) : 0;
  pop.innerHTML = `
    <div class="context-pop-head"><span>上下文估算</span><small>按字数折算，不是账单</small></div>
    <div class="context-pop-meter"><i style="width:${Math.max(ratio * 100, budget.used > 0 ? 2 : 0)}%"></i></div>
    <dl class="context-pop-rows">
      <div><dt>当前模型</dt><dd>${escapeHtml(budget.info?.display_name || budget.info?.id || globalModelName() || "全局模型")}</dd></div>
      <div><dt>窗口上限</dt><dd>${formatTokenCount(budget.limit)}${budget.roleLimit ? " · 角色设置" : ""}</dd></div>
      <div><dt>历史 ${state.conversation.length} 条</dt><dd>约 ${formatTokenCount(historyTokens)}</dd></div>
      <div><dt>本轮目标</dt><dd>约 ${formatTokenCount(goalTokens)}</dd></div>
      <div><dt>附件 ${ready.length} 个</dt><dd>约 ${formatTokenCount(attachTokens)}</dd></div>
    </dl>
    <p class="context-pop-note">只算输入框和对话；系统提示、工具结果与记忆由后端按预算裁剪。</p>`;
  pop.hidden = false;
}

function toggleContextPop(open?: boolean) {
  state.contextPopOpen = open ?? !state.contextPopOpen;
  el.contextMeterBtn.setAttribute("aria-expanded", state.contextPopOpen ? "true" : "false");
  renderContextPop();
}

interface PermissionSnapshot {
  write: boolean;
  network: boolean;
  process: boolean;
  filesystem: boolean;
  [key: string]: boolean;
}

function permissionSnapshot(): PermissionSnapshot {
  return {
    write: Boolean(el.allowWrite?.checked),
    network: Boolean(el.allowNetwork?.checked),
    process: Boolean(el.allowProcess?.checked),
    filesystem: Boolean(el.allowFilesystem?.checked),
  };
}

function currentPermissionMode() {
  const snapshot = permissionSnapshot();
  return Object.entries(PERMISSION_PRESETS).find(([, preset]) => (
    preset.write === snapshot.write
    && preset.network === snapshot.network
    && preset.process === snapshot.process
    && preset.filesystem === snapshot.filesystem
  ))?.[0] || "custom";
}

function permissionModeInfo(mode: string): { label: string; detail: string } {
  return PERMISSION_PRESETS[mode] || {
    label: "自定义",
    detail: "细项已在运行设置中调整；写操作始终逐次审批",
  };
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

function shortId(id: unknown) {
  const text = String(id || "");
  return text.length > 14 ? `${text.slice(0, 8)}…${text.slice(-4)}` : text || "—";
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
  // 运行中在发送键旁边单独立一颗停止键（DSH 的 stop + primary 并存），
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

function resetTrace(goal: string) {
  // 新的一轮才清掉上一轮的插话气泡：运行结束重绘时它们要留在对话里。
  el.agentThread?.querySelectorAll(".thread-steer").forEach((node) => node.remove());
  state.run = {
    id: "",
    goal,
    status: "running",
    answer: null,
    steps: [],
    usage: { prompt_tokens: 0, completion_tokens: 0, cached_tokens: 0 },
    tool_calls: 0,
    error: null,
    started_at_ms: Date.now(),
    finished_at_ms: 0,
  };
  state.browserToolActive = false;
  state.pendingApprovals.clear();
  state.approvalErrors.clear();
  state.runId = null;
  el.traceList.innerHTML = "";
  clearStreamPreview();
  el.traceEmpty.hidden = true;
  el.traceTitle.textContent = goal;
  el.traceSub.textContent = "正在连接运行层…";
  el.traceSub.hidden = false;
  el.traceMeta.hidden = true;
  setThreadForRun(goal);
  setComposerText("");
  renderApprovals();
}

function traceMetaHtml(run: AgentRun) {
  const usage = run.usage || {};
  const total = Number(usage.prompt_tokens || 0) + Number(usage.completion_tokens || 0);
  return [
    `<span><strong>状态</strong>${escapeHtml(statusLabel(run.status))}</span>`,
    `<span><strong>步数</strong>${Number(run.steps?.length || 0)}</span>`,
    `<span><strong>工具</strong>${Number(run.tool_calls || 0)}</span>`,
    `<span><strong>Token</strong>${total}</span>`,
    `<span><strong>Run</strong>${escapeHtml(shortId(run.id))}</span>`,
    `<span><strong>开始</strong>${escapeHtml(formatTime(run.started_at_ms))}</span>`,
  ].join("");
}

function imageFigure(ref: unknown, label = "生成图片") {
  const src = resolveImageSrc(ref, assetUrl);
  const figure = document.createElement("figure");
  figure.className = "agent-image";
  const link = document.createElement("a");
  link.href = src;
  link.target = "_blank";
  link.rel = "noopener noreferrer";
  const image = document.createElement("img");
  image.src = src;
  image.alt = label;
  image.loading = "eager";
  image.decoding = "async";
  image.addEventListener("error", () => figure.classList.add("is-broken"), { once: true });
  link.append(image);
  const caption = document.createElement("figcaption");
  caption.textContent = label;
  figure.append(link, caption);
  return figure;
}

function imageGallery(refs: unknown[]) {
  const gallery = document.createElement("div");
  gallery.className = "agent-image-gallery";
  refs.slice(0, 6).forEach((ref, index) => {
    gallery.append(imageFigure(ref, index === 0 ? "生成图片" : `生成图片 ${index + 1}`));
  });
  if (refs.length > 6) {
    const more = document.createElement("p");
    more.className = "agent-image-more";
    more.textContent = `还有 ${refs.length - 6} 张图片未展开`;
    gallery.append(more);
  }
  return gallery;
}

/// 答案区保留纯文本换行，同时把图片引用转成可点击的缩略图。
/// 只接受受控的本地 media/ 路径和 http(s) 图片，不把任意 HTML 塞进 innerHTML。
function appendTextWithLineBreaks(container: HTMLElement, text: string) {
  String(text || "")
    .split("\n")
    .forEach((line, index) => {
      if (index) container.append(document.createElement("br"));
      if (line) container.append(document.createTextNode(line));
    });
}

/// 把回答里的 http(s) URL 变成可点击链接；只创建文本节点和 a 元素，不注入 HTML。
function appendTextWithLinks(container: HTMLElement, text: string) {
  const raw = String(text || "");
  const urlPattern = /https?:\/\/[^\s<>"']+/g;
  let cursor = 0;
  for (const match of raw.matchAll(urlPattern)) {
    appendTextWithLineBreaks(container, raw.slice(cursor, match.index));
    const token = match[0];
    const url = token.replace(/[，。！？；：、）】》"'”’]+$/u, "");
    if (url) {
      const link = document.createElement("a");
      link.href = url;
      link.textContent = url;
      link.target = "_blank";
      link.rel = "noopener noreferrer";
      container.append(link);
    }
    if (url.length < token.length) {
      appendTextWithLineBreaks(container, token.slice(url.length));
    }
    cursor = match.index + token.length;
  }
  appendTextWithLineBreaks(container, raw.slice(cursor));
}

function renderAnswerBody(text: string) {
  const raw = String(text || "");
  const refs = imageRefsFromText(raw);
  const clean = stripImageTokens(raw);
  el.answerBody.replaceChildren();
  if (clean) {
    const body = document.createElement("div");
    body.className = "answer-text";
    appendTextWithLinks(body, clean);
    el.answerBody.append(body);
  }
  if (refs.length) el.answerBody.append(imageGallery(refs));
}

function stepImagesHtml(step: AgentStep) {
  const refs = imageRefsFromObservation(step?.observation);
  if (!refs.length) return "";
  return `<div class="step-images">${refs
    .slice(0, 4)
    .map((ref) => {
      const src = escapeHtml(resolveImageSrc(ref, assetUrl));
      return `<a href="${src}" target="_blank" rel="noopener noreferrer"><img src="${src}" alt="工具生成图片" loading="eager" decoding="async"></a>`;
    })
    .join("")}</div>`;
}

function renderRun(run: AgentRun) {
  state.run = run;
  state.streamText = "";
  state.runId = run.id || state.runId;
  state.selectedRunId = run.id || state.selectedRunId;
  el.traceTitle.textContent = run.goal || "未命名任务";
  el.traceSub.textContent =
    run.status === "running"
      ? "正在执行：步骤会实时追加，写操作会暂停等待你的确认。"
      : `任务${statusLabel(run.status)}，共 ${run.steps?.length || 0} 步。`;
  el.traceSub.hidden = false;
  setThreadForRun(run.goal || "未命名任务");
  el.traceMeta.hidden = false;
  el.traceMeta.innerHTML = traceMetaHtml(run);
  el.traceEmpty.hidden = true;
  el.traceList.innerHTML = (run.steps || []).map(stepHtml).join("");
  el.answerPanel.hidden = !run.answer && !run.error;
  el.answerStatus.textContent = statusLabel(run.status);
  el.answerStatus.className = `status-chip ${statusClass(run.status)}`;
  renderAnswerBody(run.answer || run.error || "");
  setStreamingUi(state.streaming);
  renderHistory();
  renderApprovals();
  if (
    (run.steps || []).some(
      (step) => step?.action?.type === "tool" && String(step.action.name || "").startsWith("browser."),
    )
  ) {
    setBrowserDock(true);
  }
}

function actionChip(action: AgentAction | undefined) {
  const type = action?.type || "unknown";
  const label =
    type === "tool" ? "Tool" : type === "finish" ? "Finish" : type === "denied" ? "Denied" : "Invalid";
  return `<span class="action-chip ${escapeHtml(type)}">${label}</span>`;
}

function actionBody(action: AgentAction | undefined) {
  if (!action) return "";
  if (action.type === "tool") {
    return `
      <div class="step-top">
        ${actionChip(action)}
        <span class="step-tool">${escapeHtml(action.name || "未知工具")}</span>
      </div>
      <details class="step-detail">
        <summary>参数</summary>
        <pre class="step-pre">${escapeHtml(pretty(action.arguments))}</pre>
      </details>`;
  }
  if (action.type === "finish") {
    return `
      <div class="step-top">${actionChip(action)}<span class="step-tool">最终回答</span></div>`;
  }
  if (action.type === "denied") {
    return `
      <div class="step-top">${actionChip(action)}<span class="step-tool">${escapeHtml(action.name || "")}</span></div>
      <div class="step-block"><span class="step-error">${escapeHtml(action.reason || "工具调用被拒绝")}</span></div>`;
  }
  return `
    <div class="step-top">${actionChip(action)}<span class="step-tool">模型动作无效</span></div>
    <div class="step-block"><span class="step-error">${escapeHtml(action.message || "无法解析模型动作")}</span></div>`;
}

function stepHtml(step: AgentStep) {
  const observation =
    step.observation === undefined || step.observation === null
      ? ""
      : `<details class="observation"><summary>查看观察结果</summary><pre>${escapeHtml(
          pretty(step.observation),
        )}</pre></details>${stepImagesHtml(step)}`;
  const error = step.error
    ? `<div class="step-block"><span class="step-error">${escapeHtml(step.error)}</span></div>`
    : "";
  const thought = step.thought
    ? `<p class="step-thought">${escapeHtml(step.thought)}</p>`
    : "";
  return `
    <li class="trace-step">
      <div class="step-rail"><span class="step-index">${Number(step.index ?? 0) + 1}</span></div>
      <div class="step-body">
        ${actionBody(step.action)}
        ${thought}
        ${observation}
        ${error}
        <div class="step-duration">${Number(step.duration_ms || 0)} ms</div>
      </div>
    </li>`;
}

function appendStep(step: AgentStep) {
  el.traceEmpty.hidden = true;
  const template = document.createElement("template");
  template.innerHTML = stepHtml(step).trim();
  const node = template.content.firstElementChild;
  if (!node) return;
  el.traceList.append(node);
  if (state.run) {
    state.run.steps = [...(state.run.steps || []), step];
    state.run.tool_calls = Number(state.run.tool_calls || 0) + (step.action?.type === "tool" ? 1 : 0);
    state.run.usage = state.run.usage || {};
    el.traceMeta.innerHTML = traceMetaHtml(state.run);
  }
  if (step.action?.type === "tool" && String(step.action.name || "").startsWith("browser.")) {
    setBrowserDock(true);
  }
  if (el.agentThread) {
    el.agentThread.scrollTo({ top: el.agentThread.scrollHeight, behavior: "smooth" });
  }
}

function renderApprovals() {
  const approvals = [...state.pendingApprovals.values()].sort(
    (a, b) => Number(a.requested_at_ms || 0) - Number(b.requested_at_ms || 0),
  );
  const count = approvals.length;
  if (el.approvalDockCount) el.approvalDockCount.textContent = String(count);
  if (el.approvalDock) el.approvalDock.hidden = count === 0;
  if (!count) {
    el.approvalList.innerHTML = "";
    return;
  }
  el.approvalList.innerHTML = approvals
    .map((approval) => {
      const busy = state.approvalBusy.has(approval.approval_id);
      const error = state.approvalErrors.get(approval.approval_id);
      return `
        <article class="approval-card" data-approval-card="${escapeHtml(approval.approval_id)}">
          <div class="approval-card-head">
            <h3>${escapeHtml(approval.tool)}</h3>
            <span class="approval-step">第 ${Number(approval.step ?? 0) + 1} 步</span>
          </div>
          <pre class="approval-args">${escapeHtml(pretty(approval.arguments))}</pre>
          <div class="approval-actions">
            <button class="primary-btn" type="button" data-approval-id="${escapeHtml(approval.approval_id)}" data-decision="approve" ${busy ? "disabled" : ""}>批准</button>
            <button class="danger-btn" type="button" data-approval-id="${escapeHtml(approval.approval_id)}" data-decision="deny" ${busy ? "disabled" : ""}>拒绝</button>
          </div>
          <p class="approval-note">只放行这一次工具调用；不会把整轮运行变为可写。</p>
          ${error ? `<p class="approval-error">${escapeHtml(error)}</p>` : ""}
        </article>`;
    })
    .join("");
}

async function decideApproval(approvalId: string, approve: boolean) {
  if (state.approvalBusy.has(approvalId)) return;
  const approval = state.pendingApprovals.get(approvalId);
  if (!approval) return;
  state.approvalBusy.add(approvalId);
  state.approvalErrors.delete(approvalId);
  renderApprovals();
  try {
    await postJSON(
      `/api/agent/runs/${encodeURIComponent(approval.run_id)}/approvals/${encodeURIComponent(approvalId)}`,
      { approve },
    );
    state.pendingApprovals.delete(approvalId);
    toast(approve ? "已批准，运行继续。" : "已拒绝，运行会记录一次拒绝观察。");
  } catch (err) {
    state.approvalErrors.set(approvalId, errorMessage(err));
    toast(`审批失败：${errorMessage(err)}`, true);
  } finally {
    state.approvalBusy.delete(approvalId);
    renderApprovals();
  }
}

async function loadTools() {
  try {
    const profile = el.profile?.value || "all";
    const data = await getJSON(`/api/agent/tools?profile=${encodeURIComponent(profile)}`);
    state.tools = Array.isArray(data.tools) ? data.tools : [];
    if (el.toolWorkspace) {
      const workspace = String(data.workspace || "").trim();
      const drafts = String(data.draft_workspace || "").trim();
      el.toolWorkspace.textContent = workspace
        ? `文件工作区：${workspace}${drafts && drafts !== workspace ? `；草稿箱：${drafts}` : ""}`
        : "文件工作区：未配置";
    }
    renderToolPicker();
    renderToolCatalog();
    renderSuggestionAvailability();
  } catch (err) {
    el.toolPicker.innerHTML = `<p class="muted">工具目录读取失败：${escapeHtml(errorMessage(err))}</p>`;
    el.toolList.innerHTML = `<p class="muted">暂时无法读取工具目录。</p>`;
    toast(`工具目录读取失败：${errorMessage(err)}`, true);
  }
}

function formatMcpTime(ms: unknown) {
  if (!ms) return "";
  const time = new Date(Number(ms));
  return Number.isNaN(time.getTime()) ? "" : time.toLocaleTimeString("zh-CN", { hour12: false });
}

function renderMcpStatus() {
  if (!el.mcpStatusText || !el.mcpStatusHint || !el.mcpDot || !el.reloadMcp) return;
  const data = state.mcp;
  const configured = Boolean(data?.configured);
  if (el.mcpConfigPath && data?.path && document.activeElement !== el.mcpConfigPath) {
    el.mcpConfigPath.value = data.path;
  }
  if (el.mcpConfigError) {
    el.mcpConfigError.hidden = !data?.config_error;
    el.mcpConfigError.textContent = data?.config_error ? `配置读取失败：${data.config_error}` : "";
  }
  if (el.mcpAdd) el.mcpAdd.hidden = !configured;
  if (!configured && state.mcpEditingName) resetMcpEditor();
  el.reloadMcp.textContent = state.mcpBusy ? "重载中…" : "重载";
  el.reloadMcp.disabled = !configured || state.mcpBusy;
  if (el.setMcpConfigPath) el.setMcpConfigPath.disabled = state.mcpBusy;
  if (el.clearMcpConfigPath) el.clearMcpConfigPath.disabled = !configured || state.mcpBusy;
  if (el.exportMcp) el.exportMcp.disabled = !configured;
  if (el.importMcp) el.importMcp.disabled = state.mcpBusy;
  if (el.refreshMcpBackups) el.refreshMcpBackups.disabled = !configured;

  renderMcpServers();
  renderMcpBackups();

  if (state.mcpError) {
    el.mcpDot.className = "mcp-dot warn";
    el.mcpStatusText.textContent = "MCP 状态读取失败";
    el.mcpStatusHint.textContent = state.mcpError;
    return;
  }
  if (!data) {
    el.mcpDot.className = "mcp-dot";
    el.mcpStatusText.textContent = "MCP 状态读取中…";
    el.mcpStatusHint.textContent = "正在读取运行时 MCP 配置。";
    return;
  }
  if (!configured) {
    el.mcpDot.className = "mcp-dot";
    el.mcpStatusText.textContent = "MCP 未配置";
    el.mcpStatusHint.textContent = "在下方填写配置文件绝对路径，点“切换 / 创建”即可启用 MCP。";
    return;
  }
  const connected = Array.isArray(data.connected) ? data.connected.length : 0;
  const failures = Array.isArray(data.failures) ? data.failures : [];
  const total = connected + failures.length;
  if (state.mcpReloadFailures.length) {
    el.mcpDot.className = "mcp-dot warn";
    el.mcpStatusText.textContent = `MCP ${data.tools || 0} 个工具 · 重载失败，已保留旧工具`;
    el.mcpStatusHint.textContent = `失败：${state.mcpReloadFailures.slice(0, 2).join("；")}`;
    return;
  }
  el.mcpDot.className = failures.length ? "mcp-dot warn" : "mcp-dot ok";
  el.mcpStatusText.textContent = `MCP ${data.tools || 0} 个工具 · ${connected}/${total} 个 server`;
  const loaded = formatMcpTime(data.last_loaded_ms);
  el.mcpStatusHint.textContent = failures.length
    ? `失败：${failures.slice(0, 2).join("；")}`
    : loaded
      ? `最近加载 ${loaded}；可编辑、测试或启停单个 server。`
      : "可编辑、测试或启停单个 server。";
}

async function loadMcpStatus() {
  state.mcpReloadFailures = [];
  try {
    state.mcp = await getJSON("/api/agent/mcp");
    state.mcpError = "";
  } catch (err) {
    state.mcp = null;
    state.mcpError = errorMessage(err);
  }
  renderMcpStatus();
  if (state.mcp?.configured) void loadMcpBackups();
}

function mcpServerMeta(server: McpServer) {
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

function renderMcpServers() {
  if (!el.mcpServerList) return;
  const data = state.mcp;
  const configured = Boolean(data?.configured);
  if (!configured) {
    el.mcpServerList.innerHTML = "";
    return;
  }
  const servers = Array.isArray(data?.servers) ? data.servers : [];
  if (!servers.length) {
    el.mcpServerList.innerHTML = '<p class="mcp-server-empty">还没有 MCP server，展开下方“新增 server”添加。</p>';
    return;
  }
  el.mcpServerList.innerHTML = servers
    .map((server) => {
      const name = String(server.name || "").trim();
      const enabled = server.enabled !== false;
      const stateClass = !enabled ? "" : server.connected ? "ok" : server.last_error ? "warn" : "";
      const title = name || "未命名";
      const buttons = [
        `<button class="text-btn" type="button" data-mcp-edit="${escapeHtml(name)}">编辑</button>`,
        `<button class="text-btn" type="button" data-mcp-test="${escapeHtml(name)}">测试</button>`,
        `<button class="text-btn" type="button" data-mcp-toggle="${escapeHtml(name)}" data-enabled="${enabled ? "false" : "true"}">${enabled ? "停用" : "启用"}</button>`,
        server.oauth
          ? `<button class="text-btn" type="button" data-mcp-oauth="${escapeHtml(name)}">${server.oauth_authorized ? "重新授权" : "授权"}</button>`
          : "",
        `<button class="text-btn" type="button" data-mcp-inspect="${escapeHtml(name)}" data-mcp-tab="resources">资源</button>`,
        `<button class="text-btn" type="button" data-mcp-inspect="${escapeHtml(name)}" data-mcp-tab="prompts">提示词</button>`,
        `<button class="text-btn" type="button" data-mcp-delete="${escapeHtml(name)}">删除</button>`,
      ]
        .filter(Boolean)
        .join("");
      return `
        <div class="mcp-server-item">
          <div class="mcp-server-main">
            <span class="mcp-server-state ${stateClass}" title="${server.connected ? "已连接" : server.last_error ? "连接失败" : enabled ? "未连接" : "已停用"}"></span>
            <span class="mcp-server-name" title="${escapeHtml(title)}">${escapeHtml(title)}</span>
            <span class="mcp-server-meta">${escapeHtml(mcpServerMeta(server))}</span>
          </div>
          <div class="mcp-server-actions">${buttons}</div>
          ${server.last_error ? `<p class="mcp-server-error">${escapeHtml(server.last_error)}</p>` : ""}
        </div>`;
    })
    .join("");
}

function renderMcpBackups() {
  if (!el.mcpBackupList || !el.mcpBackupCount) return;
  const backups = Array.isArray(state.mcpBackups) ? state.mcpBackups : [];
  el.mcpBackupCount.textContent = String(backups.length);
  if (!state.mcp?.configured) {
    el.mcpBackupList.innerHTML = "";
    return;
  }
  if (!backups.length) {
    el.mcpBackupList.innerHTML = '<p class="mcp-server-empty">还没有备份；每次写配置前会自动备份。</p>';
    return;
  }
  el.mcpBackupList.innerHTML = backups
    .map((backup) => {
      const name = String(backup.name || "");
      const time = formatMcpTime(backup.modified_ms);
      const size = Number(backup.bytes) ? `${Math.max(1, Math.round(Number(backup.bytes) / 1024))} KB` : "";
      return `
        <div class="mcp-backup-item">
          <span title="${escapeHtml(name)}">${escapeHtml(name)}</span>
          <small>${escapeHtml([time, size].filter(Boolean).join(" · "))}</small>
          <button class="text-btn" type="button" data-mcp-restore="${escapeHtml(name)}">恢复</button>
        </div>`;
    })
    .join("");
}

async function loadMcpBackups() {
  if (!state.mcp?.configured) {
    state.mcpBackups = [];
    renderMcpBackups();
    return;
  }
  try {
    const data = await getJSON("/api/agent/mcp/backups");
    state.mcpBackups = Array.isArray(data.backups) ? data.backups : [];
  } catch {
    state.mcpBackups = [];
  }
  renderMcpBackups();
}

function resetMcpEditor() {
  state.mcpEditingName = "";
  if (el.mcpServerJson) el.mcpServerJson.value = "";
  if (el.mcpEditorSummary) el.mcpEditorSummary.textContent = "新增 server";
  if (el.addMcpServer) el.addMcpServer.textContent = "校验并保存";
  if (el.cancelMcpEdit) el.cancelMcpEdit.hidden = true;
}

function editMcpServer(name: string) {
  if (!name) return;
  void (async () => {
    try {
      const data = await getJSON(`/api/agent/mcp/servers/${encodeURIComponent(name)}`);
      state.mcpEditingName = name;
      if (el.mcpServerJson) el.mcpServerJson.value = JSON.stringify(data.server, null, 2);
      if (el.mcpEditorSummary) el.mcpEditorSummary.textContent = `编辑 ${name}`;
      if (el.addMcpServer) el.addMcpServer.textContent = "保存修改";
      if (el.cancelMcpEdit) el.cancelMcpEdit.hidden = false;
      if (el.mcpAdd) el.mcpAdd.open = true;
      el.mcpServerJson?.focus();
    } catch (err) {
      toast(`读取 MCP server 失败：${errorMessage(err)}`, true);
    }
  })();
}

async function addMcpServer() {
  const text = el.mcpServerJson?.value.trim() || "";
  if (!text) {
    toast("先粘贴 MCP server JSON。", true);
    return;
  }
  let body;
  try {
    body = JSON.parse(text);
  } catch (err) {
    toast(`JSON 无效：${errorMessage(err)}`, true);
    return;
  }
  if (!body || typeof body !== "object" || Array.isArray(body) || !String(body.name || "").trim()) {
    toast("server JSON 必须是对象，并带非空 name。", true);
    return;
  }
  const button = el.addMcpServer;
  if (button?.disabled) return;
  const editing = state.mcpEditingName;
  if (button) {
    button.disabled = true;
    button.textContent = editing ? "保存中…" : "连接中…";
  }
  try {
    const data = editing
      ? await putJSON(`/api/agent/mcp/servers/${encodeURIComponent(editing)}`, body)
      : await postJSON("/api/agent/mcp/servers", body);
    toast(editing ? `MCP server ${data.server || body.name} 已更新。` : `MCP server ${data.server || body.name} 已保存。`);
    resetMcpEditor();
    await Promise.all([loadTools(), loadMcpStatus()]);
  } catch (err) {
    toast(`${editing ? "更新" : "保存"} MCP server 失败：${errorMessage(err)}`, true);
  } finally {
    if (button) {
      button.disabled = false;
      button.textContent = editing ? "保存修改" : "校验并保存";
    }
  }
}

async function removeMcpServer(name: string) {
  if (!name) return;
  if (!window.confirm(`删除 MCP server「${name}」？`)) return;
  try {
    await deleteJSON(`/api/agent/mcp/servers/${encodeURIComponent(name)}`);
    if (state.mcpEditingName === name) resetMcpEditor();
    toast(`MCP server ${name} 已删除。`);
    await Promise.all([loadTools(), loadMcpStatus()]);
  } catch (err) {
    toast(`删除 MCP server 失败：${errorMessage(err)}`, true);
  }
}

async function toggleMcpServer(name: string, enabled: boolean) {
  if (!name) return;
  try {
    await patchJSON(`/api/agent/mcp/servers/${encodeURIComponent(name)}`, { enabled });
    toast(`MCP server ${name} 已${enabled ? "启用" : "停用"}。`);
    await Promise.all([loadTools(), loadMcpStatus()]);
  } catch (err) {
    toast(`切换 MCP server 失败：${errorMessage(err)}`, true);
  }
}

async function testMcpServer(name: string) {
  if (!name) return;
  toast(`正在测试 ${name}…`);
  try {
    const data = await postJSON(`/api/agent/mcp/servers/${encodeURIComponent(name)}/test`, {});
    if (data.ok) {
      toast(`${name} 连接成功：${data.tools || 0} 个工具。`);
    } else {
      const failures = Array.isArray(data.failures) ? data.failures : [];
      toast(`${name} 连接失败：${failures[0] || "未知错误"}`, true);
    }
  } catch (err) {
    toast(`测试 MCP server 失败：${errorMessage(err)}`, true);
  }
}

async function startMcpOAuth(name: string) {
  if (!name) return;
  const popup = window.open("about:blank", "dimworld-mcp-oauth");
  try {
    const data = await postJSON(`/api/agent/mcp/servers/${encodeURIComponent(name)}/oauth/start`, {});
    if (!data.authorization_url) throw new Error("后端没有返回授权地址");
    if (popup) popup.location.href = data.authorization_url;
    else window.location.href = data.authorization_url;
    toast(`已打开 ${name} 的授权页面，完成后回到这里刷新。`);
  } catch (err) {
    if (popup) popup.close();
    toast(`发起 MCP 授权失败：${errorMessage(err)}`, true);
  }
}

async function setMcpConfigPath() {
  const path = el.mcpConfigPath?.value.trim() || "";
  if (!path) {
    toast("先填写 MCP 配置文件绝对路径。", true);
    return;
  }
  if (el.setMcpConfigPath?.disabled) return;
  if (el.setMcpConfigPath) {
    el.setMcpConfigPath.disabled = true;
    el.setMcpConfigPath.textContent = "切换中…";
  }
  try {
    const data = await putJSON("/api/agent/mcp/config", { path, create: true });
    toast(`MCP 配置已切换到 ${data.path || path}。`);
    state.mcpEditingName = "";
    await Promise.all([loadTools(), loadMcpStatus()]);
  } catch (err) {
    toast(`切换 MCP 配置失败：${errorMessage(err)}`, true);
  } finally {
    if (el.setMcpConfigPath) {
      el.setMcpConfigPath.disabled = false;
      el.setMcpConfigPath.textContent = "切换 / 创建";
    }
  }
}

async function clearMcpConfigPath() {
  if (!state.mcp?.configured) return;
  if (!window.confirm("清除当前 MCP 配置路径？已加载的 MCP 工具会一并移除。")) return;
  try {
    await putJSON("/api/agent/mcp/config", { path: null });
    toast("MCP 配置路径已清除。");
    state.mcpBackups = [];
    if (el.mcpConfigPath) el.mcpConfigPath.value = "";
    resetMcpEditor();
    await Promise.all([loadTools(), loadMcpStatus()]);
  } catch (err) {
    toast(`清除 MCP 配置失败：${errorMessage(err)}`, true);
  }
}

async function exportMcpConfig() {
  if (!state.mcp?.configured) return;
  try {
    await downloadFile("/api/agent/mcp/export", "mcp-config.json");
    toast("MCP 配置已导出。");
  } catch (err) {
    toast(`导出 MCP 配置失败：${errorMessage(err)}`, true);
  }
}

async function importMcpConfig(file: File) {
  if (!file) return;
  let root;
  try {
    root = JSON.parse(await file.text());
  } catch (err) {
    toast(`导入文件不是有效 JSON：${errorMessage(err)}`, true);
    return;
  }
  const configRoot =
    root && typeof root === "object" && root.config && typeof root.config === "object"
      ? root.config
      : root;
  const count = Array.isArray(configRoot?.servers)
    ? configRoot.servers.length
    : configRoot?.mcpServers && typeof configRoot.mcpServers === "object"
      ? Object.keys(configRoot.mcpServers).length
      : 0;
  if (!count && !window.confirm("这份配置没有 server，仍要导入并清空当前配置吗？")) return;
  if (!window.confirm(`导入 ${count} 个 MCP server？导入前会先全部试连，失败不会改配置。`)) return;
  try {
    const data = await postJSON("/api/agent/mcp/import", root);
    toast(`MCP 配置已导入：${data.tools || 0} 个工具。`);
    resetMcpEditor();
    await Promise.all([loadTools(), loadMcpStatus()]);
  } catch (err) {
    toast(`导入 MCP 配置失败：${errorMessage(err)}`, true);
  }
}

async function restoreMcpBackup(name: string) {
  if (!name) return;
  if (!window.confirm(`恢复备份「${name}」？当前配置会先自动备份。`)) return;
  try {
    await postJSON(`/api/agent/mcp/backups/${encodeURIComponent(name)}/restore`, {});
    toast("MCP 配置已从备份恢复。");
    await Promise.all([loadTools(), loadMcpStatus()]);
  } catch (err) {
    toast(`恢复 MCP 备份失败：${errorMessage(err)}`, true);
  }
}

function openMcpInspect(name: string, tab = "resources") {
  state.mcpInspectServer = name;
  state.mcpInspectTab = tab === "prompts" ? "prompts" : "resources";
  if (!el.mcpInspectDialog) return;
  if (!el.mcpInspectDialog.open) el.mcpInspectDialog.showModal();
  if (el.mcpInspectTitle) el.mcpInspectTitle.textContent = `${name} · ${state.mcpInspectTab === "prompts" ? "提示词" : "资源"}`;
  if (el.mcpInspectSub) el.mcpInspectSub.textContent = "每次打开都按需连接 server，结果只读。";
  el.mcpTabResources?.classList.toggle("is-active", state.mcpInspectTab === "resources");
  el.mcpTabPrompts?.classList.toggle("is-active", state.mcpInspectTab === "prompts");
  void loadMcpInspect();
}

async function loadMcpInspect() {
  if (!el.mcpInspectBody) return;
  const name = state.mcpInspectServer;
  if (!name) return;
  const tab = state.mcpInspectTab;
  if (el.mcpInspectTitle) el.mcpInspectTitle.textContent = `${name} · ${tab === "prompts" ? "提示词" : "资源"}`;
  el.mcpInspectBody.innerHTML = '<p class="muted">正在连接 server…</p>';
  try {
    const data = await getJSON(
      `/api/agent/mcp/servers/${encodeURIComponent(name)}/${tab === "prompts" ? "prompts" : "resources"}`,
    );
    const items = tab === "prompts" ? data.result?.prompts : data.result?.resources;
    if (!Array.isArray(items) || !items.length) {
      el.mcpInspectBody.innerHTML = `<p class="muted">这个 server 没有暴露${tab === "prompts" ? "提示词" : "资源"}。</p>`;
      return;
    }
    el.mcpInspectBody.innerHTML = items
      .map((item) => {
        const title = item.name || item.uri || "未命名";
        const description = item.description || item.mimeType || "";
        const argumentNote = tab === "prompts" && Array.isArray(item.arguments)
          ? item.arguments.map((arg: { name?: string }) => arg.name).filter(Boolean).join(", ")
          : "";
        const action = tab === "prompts"
          ? `<button class="text-btn" type="button" data-mcp-get-prompt="${escapeHtml(item.name || "")}">取提示词</button>`
          : `<button class="text-btn" type="button" data-mcp-read-resource="${escapeHtml(item.uri || "")}">读取</button>`;
        return `
          <div class="mcp-inspect-item">
            <h4>${escapeHtml(title)}</h4>
            ${description ? `<p>${escapeHtml(description)}</p>` : ""}
            ${argumentNote ? `<p>参数：${escapeHtml(argumentNote)}</p>` : ""}
            ${item.uri ? `<p>${escapeHtml(item.uri)}</p>` : ""}
            ${action}
          </div>`;
      })
      .join("");
  } catch (err) {
    el.mcpInspectBody.innerHTML = `<p class="mcp-error">${escapeHtml(errorMessage(err))}</p>`;
  }
}

async function readMcpResource(uri: string) {
  if (!uri || !state.mcpInspectServer) return;
  if (el.mcpInspectBody) el.mcpInspectBody.innerHTML = '<p class="muted">正在读取资源…</p>';
  try {
    const data = await postJSON(
      `/api/agent/mcp/servers/${encodeURIComponent(state.mcpInspectServer)}/resources/read`,
      { uri },
    );
    if (el.mcpInspectBody) {
      el.mcpInspectBody.innerHTML = `
        <button class="text-btn" type="button" data-mcp-inspect-back="1">← 返回列表</button>
        <h4 class="mcp-inspect-title">${escapeHtml(uri)}</h4>
        <pre class="mcp-inspect-pre">${escapeHtml(JSON.stringify(data.result, null, 2))}</pre>`;
    }
  } catch (err) {
    toast(`读取资源失败：${errorMessage(err)}`, true);
    if (el.mcpInspectBody) el.mcpInspectBody.innerHTML = `<p class="mcp-error">${escapeHtml(errorMessage(err))}</p>`;
  }
}

async function getMcpPrompt(name: string) {
  if (!name || !state.mcpInspectServer) return;
  const raw = window.prompt(`提示词「${name}」的参数 JSON：`, "{}");
  if (raw === null) return;
  let args;
  try {
    args = JSON.parse(raw || "{}");
  } catch (err) {
    toast(`参数 JSON 无效：${errorMessage(err)}`, true);
    return;
  }
  try {
    const data = await postJSON(
      `/api/agent/mcp/servers/${encodeURIComponent(state.mcpInspectServer)}/prompts/get`,
      { name, arguments: args },
    );
    if (el.mcpInspectBody) {
      el.mcpInspectBody.innerHTML = `
        <button class="text-btn" type="button" data-mcp-inspect-back="1">← 返回列表</button>
        <h4 class="mcp-inspect-title">${escapeHtml(name)}</h4>
        <pre class="mcp-inspect-pre">${escapeHtml(JSON.stringify(data.result, null, 2))}</pre>`;
    }
  } catch (err) {
    toast(`取提示词失败：${errorMessage(err)}`, true);
  }
}

async function reloadMcpConfig() {
  if (state.mcpBusy) return;
  state.mcpBusy = true;
  let failed = false;
  renderMcpStatus();
  try {
    const data = await postJSON("/api/agent/mcp/reload", {});
    if (data.ok) {
      state.mcpReloadFailures = [];
      toast("MCP 已重载。");
      await loadTools();
    } else {
      failed = true;
      state.mcpReloadFailures = Array.isArray(data.failures) && data.failures.length
        ? data.failures
        : ["重载未生效"];
      toast("MCP 重载失败，已保留旧工具。", true);
    }
  } catch (err) {
    toast(`MCP 重载失败：${errorMessage(err)}`, true);
  } finally {
    state.mcpBusy = false;
    if (failed) renderMcpStatus();
    else await loadMcpStatus();
  }
}

function renderSuggestionAvailability() {
  const names = new Set(
    state.tools
      .filter((tool) => toolAllowedByPermissions(tool))
      .map((tool) => tool.name),
  );
  document.querySelectorAll<HTMLElement>("[data-requires-tool]").forEach((button) => {
    button.hidden = !names.has(button.dataset.requiresTool || "");
  });
}

function renderToolCount() {
  if (!state.tools.length) {
    el.toolCount.textContent = "0";
    updatePermissionSummary();
    return;
  }
  const selected = state.tools.filter((tool) => (
    toolAllowedByPermissions(tool) && !state.disabledTools.has(tool.name)
  )).length;
  el.toolCount.textContent = `${selected}/${state.tools.length}`;
  updatePermissionSummary();
}

function renderToolPicker() {
  if (!el.toolPicker) return;
  if (!state.tools.length) {
    el.toolPicker.innerHTML = '<p class="muted">没有可用工具。</p>';
    renderToolCount();
    return;
  }
  renderToolCount();
  el.toolPicker.innerHTML = state.tools
    .map((tool) => {
      const allowed = toolAllowedByPermissions(tool);
      const checked = allowed && !state.disabledTools.has(tool.name);
      const badges = [
        tool.permission === "write" ? "写" : "读",
        ...(tool.capabilities || []),
        tool.source === "host" ? "宿主" : "",
        allowed ? "" : "当前权限不可用",
      ]
        .filter(Boolean)
        .join(" · ");
      return `
        <label class="tool-check${allowed ? "" : " is-unavailable"}">
          <input type="checkbox" data-tool-name="${escapeHtml(tool.name)}" ${checked ? "checked" : ""} ${allowed ? "" : "disabled"}>
          <span>
            <span class="tool-name">${escapeHtml(tool.name)}</span>
            <span class="tool-note">${escapeHtml(tool.description || "")}${badges ? ` · ${escapeHtml(badges)}` : ""}</span>
          </span>
        </label>`;
    })
    .join("");
}

function renderToolCatalog() {
  if (!state.tools.length) {
    el.toolList.innerHTML = '<p class="muted">没有可用工具。</p>';
    return;
  }
  el.toolList.innerHTML = state.tools
    .map((tool) => {
      const badges = [
        `<span class="tool-badge ${tool.permission === "write" ? "write" : ""}">${tool.permission === "write" ? "写工具" : "读工具"}</span>`,
        ...(tool.capabilities || []).map(
          (capability) => `<span class="tool-badge">${escapeHtml(capability)}</span>`,
        ),
        tool.source === "host" ? '<span class="tool-badge host">宿主注入</span>' : "",
      ]
        .filter(Boolean)
        .join("");
      return `
        <div class="tool-item">
          <div class="tool-item-head"><span class="tool-item-name">${escapeHtml(tool.name)}</span></div>
          <p class="tool-item-desc">${escapeHtml(tool.description || "")}</p>
          <div class="tool-badges">${badges}</div>
        </div>`;
    })
    .join("");
}

function historyItemHtml(run: AgentRun) {
  const active = run.id === state.selectedRunId;
  const goal = run.goal || "未命名运行";
  return `
    <div class="history-row">
      <button class="history-item" type="button" data-run-id="${escapeHtml(run.id)}" aria-current="${active}" title="${escapeHtml(goal)}" ${state.streaming ? "disabled" : ""}>
        <span class="history-dot ${escapeHtml(statusClass(run.status))}"></span>
        <span class="history-copy">
          <span class="history-goal">${escapeHtml(historyGoalLabel(goal))}</span>
          <span class="history-meta">
            <span>${escapeHtml(statusLabel(run.status))}</span>
            <span>${Number(run.steps?.length || 0)} 步</span>
            <span>${escapeHtml(formatTime(run.started_at_ms))}</span>
          </span>
        </span>
      </button>
      <button class="history-del" type="button" data-history-delete="${escapeHtml(run.id)}" title="删除这条运行轨迹" aria-label="删除这条运行轨迹">×</button>
    </div>`;
}

function renderHistory() {
  if (!state.history) state.history = [];
  if (!state.history.length) {
    el.historyList.innerHTML = '<p class="muted">还没有任务记录。</p>';
    return;
  }
  const more = state.history.length < state.historyTotal
    ? `<button class="history-more" type="button" data-history-more ${state.historyLoading ? "disabled" : ""}>${state.historyLoading ? "加载中…" : `加载更多（${state.history.length}/${state.historyTotal}）`}</button>`
    : `<p class="history-end">已显示全部 ${state.historyTotal} 条</p>`;
  el.historyList.innerHTML = state.history.map(historyItemHtml).join("") + more;
}

async function loadHistory({ append = false }: { append?: boolean } = {}) {
  if (state.historyLoading) return;
  state.historyLoading = true;
  if (append) renderHistory();
  try {
    const offset = append ? state.history.length : 0;
    const data = await getJSON(`/api/agent/runs?limit=30&offset=${offset}`);
    const runs = Array.isArray(data.runs) ? data.runs : [];
    state.history = append ? [...(state.history || []), ...runs] : runs;
    state.historyOffset = state.history.length;
    state.historyTotal = Number(data.total) || state.history.length;
    state.historyLoading = false;
    renderHistory();
  } catch (err) {
    state.historyLoading = false;
    el.historyList.innerHTML = `<p class="muted">运行历史读取失败：${escapeHtml(errorMessage(err))}</p>`;
    if (append) toast(`加载更多失败：${errorMessage(err)}`, true);
  }
}

async function deleteHistoryRun(id: string) {
  if (!id || state.streaming) {
    toast("当前运行还在继续；先取消或等它结束，再删除历史。", true);
    return;
  }
  if (!confirm(`删除运行「${shortId(id)}」？轨迹文件会从磁盘移除，不可恢复。`)) return;
  try {
    await deleteJSON(`/api/agent/runs/${encodeURIComponent(id)}`);
    if (state.selectedRunId === id) {
      state.selectedRunId = null;
      state.run = null;
    }
    await loadHistory();
    setPageStatus(`已删除 ${shortId(id)}`, "ok");
    toast("运行轨迹已删除");
  } catch (err) {
    toast(`删除运行失败：${errorMessage(err)}`, true);
  }
}

async function loadMoreHistory() {
  if (state.historyLoading || state.history.length >= state.historyTotal) return;
  await loadHistory({ append: true });
}

async function loadRun(id: string) {
  if (state.streaming) {
    toast("当前运行还在继续；先取消或等它结束，再切换历史。", true);
    return;
  }
  try {
    const run = await getJSON(`/api/agent/runs/${encodeURIComponent(id)}`);
    state.epoch += 1;
    state.pendingApprovals.clear();
    state.approvalErrors.clear();
    state.isResume = false;
    state.cancelRequested = false;
    applyRunLimits(run);
    seedConversationFromRun(run);
    const protocol = recallProtocol(run.id);
    if (protocol) el.protocol.value = protocol;
    renderRun(run);
    setPageStatus(`已载入 ${shortId(run.id)}`, "ok");
    toggleSidebar(false);
    await loadApprovals(id);
  } catch (err) {
    toast(`载入运行失败：${errorMessage(err)}`, true);
  }
}

async function loadApprovals(runId: string) {
  try {
    const data = await getJSON(`/api/agent/runs/${encodeURIComponent(runId)}/approvals`);
    for (const approval of data.approvals || []) {
      state.pendingApprovals.set(approval.approval_id, approval);
    }
    renderApprovals();
  } catch {
    // 历史详情不因审批列表不可读而失败；页面仍可看轨迹。
  }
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

const ROLE_META: Record<string, { name: string; avatar: string }> = {
  agent: { name: "通用 Agent", avatar: "通" },
  creator: { name: "设定师", avatar: "设" },
};

function globalModelName() {
  return state.roleSettings?.global.model || "全局模型";
}

function roleProfile(role: string = state.role): AgentRoleView | null {
  return state.roleSettings?.roles?.find((item) => item.id === role) || null;
}

function modelInfo(modelId: string) {
  return state.models.find((item) => item.id === modelId) || null;
}

function shortModel(modelId: unknown) {
  const value = String(modelId || "").trim();
  if (!value) return "全局模型";
  const slash = value.lastIndexOf("/");
  return slash >= 0 ? value.slice(slash + 1) : value;
}

function formatContext(value: unknown) {
  const number = Number(value || 0);
  if (!Number.isFinite(number) || number <= 0) return "未声明";
  if (number >= 1_000_000) return `${(number / 1_000_000).toFixed(number % 1_000_000 ? 1 : 0)}M`;
  if (number >= 1_000) return `${Math.round(number / 1_000)}K`;
  return String(number);
}

function effortLabel(value: unknown) {
  const key = String(value || "").trim();
  return key ? REASONING_LABELS[key] || key : "默认";
}

function roleDisplayName(role: string) {
  return roleProfile(role)?.name || ROLE_META[role]?.name || role;
}

/** 输入框右侧那枚“模型座位”：一行同时显示模型和思考强度。 */
function renderModelSeat() {
  if (!el.modelBtn || !el.modelName || !el.modelEffort) return;
  const profile = roleProfile(state.role);
  const effective = String(profile?.effective_model || profile?.model || globalModelName());
  el.modelName.textContent = shortModel(effective);
  el.modelEffort.textContent = effortLabel(profile?.reasoning_effort);
  el.modelBtn.classList.toggle("is-busy", state.modelMenuSaving);
  el.modelBtn.classList.toggle("is-follow", !profile?.model);
  renderContextMeter();
  if (state.contextPopOpen) renderContextPop();
  el.modelBtn.disabled = state.modelMenuSaving;
  el.modelBtn.setAttribute(
    "title",
    `${roleDisplayName(state.role)} · ${effective} · 思考 ${effortLabel(profile?.reasoning_effort)}`,
  );
  if (!el.modelMenu?.hidden) renderModelMenu();
}

function openModelMenu(view: "root" | "model" | "effort" = "root") {
  if (!el.modelMenu || !el.modelBtn) return;
  state.modelMenuView = view;
  state.modelMenuQuery = "";
  state.modelMenuError = "";
  el.modelMenu.hidden = false;
  el.modelBtn.setAttribute("aria-expanded", "true");
  renderModelMenu();
  requestAnimationFrame(() => {
    const target = el.modelMenu?.querySelector<HTMLElement>(
      view === "root"
        ? "[data-model-option]"
        : "[data-model-option].is-on, [data-model-option]",
    );
    target?.focus({ preventScroll: true });
  });
}

function closeModelMenu(restoreFocus = false) {
  if (!el.modelMenu || !el.modelBtn) return;
  el.modelMenu.hidden = true;
  el.modelBtn.setAttribute("aria-expanded", "false");
  state.modelMenuView = "root";
  state.modelMenuQuery = "";
  if (restoreFocus) el.modelBtn.focus({ preventScroll: true });
}

function modelMenuHeader(title: string, back: boolean) {
  return `<div class="model-menu-head">
    ${back ? `<button class="model-menu-back" type="button" data-model-back aria-label="返回">‹</button>` : `<span class="model-menu-mark" aria-hidden="true">◇</span>`}
    <div class="model-menu-title"><b>${escapeHtml(title)}</b><small>${escapeHtml(roleDisplayName(state.role))}</small></div>
    <button class="model-menu-close" type="button" data-model-close aria-label="关闭">×</button>
  </div>`;
}

function modelGroups() {
  const groups = new Map<string, AgentModelInfo[]>();
  for (const item of state.models) {
    const id = String(item.id || "").trim();
    if (!id) continue;
    const slash = id.indexOf("/");
    const provider = slash > 0 ? id.slice(0, slash) : "网关";
    const list = groups.get(provider) || [];
    list.push(item);
    groups.set(provider, list);
  }
  return [...groups.entries()].sort((a, b) => a[0].localeCompare(b[0]));
}

function fuzzyScore(haystack: string, query: string): number | null {
  const hay = haystack.toLowerCase();
  const needle = query.toLowerCase().replace(/\s+/g, "");
  if (!needle) return 0;
  if (hay.startsWith(needle)) return 0;
  let score = hay.length * 0.01;
  let from = 0;
  let last = -2;
  for (const char of needle) {
    const index = hay.indexOf(char, from);
    if (index < 0) return null;
    if (index === last + 1) score -= 2;
    else score += index - from;
    if (index === 0 || /[\s/_.-]/.test(hay[index - 1] || "")) score -= 3;
    last = index;
    from = index + 1;
  }
  return score;
}

function modelMatches(id: string, display: string, query: string) {
  if (!query) return true;
  return fuzzyScore(`${id} ${display}`, query) !== null;
}

function renderModelList() {
  const profile = roleProfile(state.role);
  const selected = String(profile?.model || "");
  const query = state.modelMenuQuery.trim();
  const pending = state.modelMenuPending;
  const globalPending = pending === "__global";
  const globalCheck = globalPending ? `<span class="model-option-spinner" aria-label="切换中"></span>` : `<span class="model-option-check" aria-hidden="true"></span>`;
  const rows: string[] = [];
  if (selected === "") {
    rows.push(`<button class="model-option is-on" type="button" role="option" aria-selected="true"
      data-model-option data-model-pick=""><span class="model-option-copy"><b>跟随全局</b><small>${escapeHtml(globalModelName())}</small></span>${globalPending ? `<span class="model-option-spinner" aria-label="切换中"></span>` : `<span class="model-option-check" aria-hidden="true">✓</span>`}</button>`);
  } else if (!query) {
    rows.push(`<button class="model-option" type="button" role="option" aria-selected="false"
      data-model-option data-model-pick=""><span class="model-option-copy"><b>跟随全局</b><small>${escapeHtml(globalModelName())}</small></span>${globalCheck}</button>`);
  }
  let visible = 0;
  for (const [provider, items] of modelGroups()) {
    const matched = items
      .map((item, order) => {
        const id = String(item.id || "");
        const slash = id.indexOf("/");
        const bare = slash >= 0 ? id.slice(slash + 1) : id;
        const score = fuzzyScore(`${bare} ${item.display_name || ""}`, query);
        return { item, order, score };
      })
      .filter((entry) => entry.score !== null)
      .sort((a, b) => (a.score as number) - (b.score as number) || a.order - b.order);
    if (!matched.length) continue;
    rows.push(`<p class="model-group-label">${escapeHtml(provider)}</p>`);
    for (const { item } of matched) {
      const id = String(item.id || "");
      const on = id === selected;
      const isPending = pending === id;
      visible += 1;
      const info = [
        item.display_name && item.display_name !== id ? item.display_name : "",
        formatContext(item.context_length || item.context_window || item.max_input_tokens || 0),
        item.reasoning === false ? "不推理" : "",
      ].filter(Boolean).join(" · ");
      rows.push(`<button class="model-option ${on ? "is-on" : ""}" type="button" role="option" aria-selected="${on}"
        data-model-option data-model-pick="${escapeHtml(id)}">
        <span class="model-option-copy"><b>${escapeHtml(shortModel(id))}</b><small>${escapeHtml(info || id)}</small></span>
        ${isPending ? `<span class="model-option-spinner" aria-label="切换中"></span>` : `<span class="model-option-check" aria-hidden="true">${on ? "✓" : ""}</span>`}
      </button>`);
    }
  }
  if (!visible && query && selected === "") {
    rows.push(`<p class="model-empty">没有匹配的模型。可以直接在设置里手填型号。</p>`);
  }
  if (!visible && !state.models.length && state.modelsError) {
    rows.push(`<p class="model-empty">模型目录没加载出来。${escapeHtml(state.modelsError)}</p>`);
  }
  return `<div class="model-list" role="listbox" aria-label="模型">${rows.join("")}</div>`;
}

function renderEffortList() {
  const profile = roleProfile(state.role);
  const effective = String(profile?.effective_model || globalModelName());
  const info = modelInfo(effective);
  const current = String(profile?.reasoning_effort || "");
  if (info?.reasoning === false) {
    return `<p class="model-empty">${escapeHtml(shortModel(effective))} 不声明思考强度，只能用模型默认行为。</p>`;
  }
  const levels = Array.isArray(info?.reasoning_levels)
    ? info.reasoning_levels.map((item) => String(item).trim()).filter(Boolean)
    : [];
  const values = levels.slice();
  if (current && !values.includes(current)) values.unshift(current);
  const pending = state.modelMenuPending;
  const defaultKey = "effort:";
  const rows = [`<button class="model-option ${current ? "" : "is-on"}" type="button" role="option" aria-selected="${!current}"
    data-model-option data-effort-pick=""><span class="model-option-copy"><b>默认</b><small>交给模型和网关决定</small></span>${pending === defaultKey ? `<span class="model-option-spinner" aria-label="切换中"></span>` : `<span class="model-option-check" aria-hidden="true">${current ? "" : "✓"}</span>`}</button>`];
  for (const value of values) {
    const on = value === current;
    rows.push(`<button class="model-option ${on ? "is-on" : ""}" type="button" role="option" aria-selected="${on}"
      data-model-option data-effort-pick="${escapeHtml(value)}">
      <span class="model-option-copy"><b>${escapeHtml(REASONING_LABELS[value] || value)}</b><small>${escapeHtml(value)}</small></span>
      ${pending === `effort:${value}` ? `<span class="model-option-spinner" aria-label="切换中"></span>` : `<span class="model-option-check" aria-hidden="true">${on ? "✓" : ""}</span>`}
    </button>`);
  }
  return `<div class="model-list" role="listbox" aria-label="思考强度">${rows.join("")}</div>`;
}

function renderModelMenu() {
  if (!el.modelMenu) return;
  const profile = roleProfile(state.role);
  const effective = String(profile?.effective_model || globalModelName());
  const effort = effortLabel(profile?.reasoning_effort);
  let html = "";
  if (state.modelMenuView === "model") {
    const search = state.models.length > 4
      ? `<div class="model-search">
        <input data-model-search type="search" autocomplete="off" spellcheck="false" placeholder="搜索模型" value="${escapeHtml(state.modelMenuQuery)}" aria-label="搜索模型">
      </div>`
      : "";
    html = `${modelMenuHeader("模型", true)}
      ${search}
      ${state.modelsError ? `<div class="model-menu-error is-inline" role="alert"><span>模型目录没加载出来</span><button type="button" data-model-retry>重试</button></div>` : ""}
      ${renderModelList()}`;
  } else if (state.modelMenuView === "effort") {
    html = `${modelMenuHeader("思考强度", true)}
      <p class="model-subnote">${escapeHtml(shortModel(effective))} · 下一次运行生效</p>
      ${renderEffortList()}`;
  } else {
    html = `${modelMenuHeader("模型与思考", false)}
      <button class="model-entry" type="button" data-model-option data-model-go="model">
        <span class="model-entry-key">模型</span>
        <span class="model-entry-value">${escapeHtml(shortModel(effective))}</span>
        <span class="model-entry-arrow" aria-hidden="true">›</span>
      </button>
      <button class="model-entry" type="button" data-model-option data-model-go="effort">
        <span class="model-entry-key">思考</span>
        <span class="model-entry-value">${escapeHtml(effort)}</span>
        <span class="model-entry-arrow" aria-hidden="true">›</span>
      </button>
      <button class="model-menu-settings" type="button" data-model-option data-model-settings>模型设置…</button>
      <p class="model-menu-foot">${state.models.length} 个可用模型 · 只影响当前工作区的下一次运行</p>`;
  }
  if (state.modelMenuError) {
    html += `<p class="model-menu-error" role="alert">${escapeHtml(state.modelMenuError)}</p>`;
  }
  el.modelMenu.innerHTML = html;
}

async function saveModelSeat(partial: AgentRoleProfile) {
  if (state.modelMenuSaving) return;
  const target = state.role;
  const current = roleProfile(target);
  const profile: AgentRoleProfile = {
    model: current?.model ?? null,
    reasoning_effort: current?.reasoning_effort ?? null,
    max_context: current?.max_context ?? null,
    ...partial,
  };
  state.modelMenuSaving = true;
  state.modelMenuError = "";
  state.modelMenuPending = "model" in partial
    ? (partial.model || "__global")
    : `effort:${partial.reasoning_effort || ""}`;
  renderModelSeat();
  if (!el.modelMenu?.hidden) renderModelMenu();
  try {
    state.roleSettings = await putJSON(`/api/agent/roles/${encodeURIComponent(target)}`, profile);
    state.modelMenuSaving = false;
    state.modelMenuPending = "";
    updateRoleMenuMeta();
    renderRoleSettings();
    renderModelSeat();
    closeModelMenu(true);
    toast(`${roleDisplayName(target)}已切到 ${shortModel(profile.model || globalModelName())}`);
  } catch (err) {
    state.modelMenuSaving = false;
    state.modelMenuPending = "";
    state.modelMenuError = `切换失败：${errorMessage(err)}`;
    renderModelSeat();
    renderModelMenu();
    toast(state.modelMenuError, true);
  }
}

function updateRoleMenuMeta() {
  el.rolePickers.forEach((picker) => {
    picker.querySelectorAll<HTMLElement>("[data-agent-role]").forEach((option) => {
      const id = option.dataset.agentRole;
      const small = option.querySelector("small");
      if (!small) return;
      if (id === "agent") {
        const profile = roleProfile("agent");
        const model = profile?.model || globalModelName();
        small.textContent = `${profile?.model ? "独立" : "全局"} · ${shortModel(model)}`;
        option.setAttribute("title", "通用 Agent 的模型可在输入框右侧直接切换");
      } else {
        const profile = roleProfile(id);
        const model = profile?.model || globalModelName();
        small.textContent = `${profile?.model ? "独立" : "跟随全局"} · ${shortModel(model)}`;
        option.setAttribute("title", profile?.model ? "此角色使用独立模型" : "尚未单独指定模型，当前跟随全局");
      }
    });
  });
}

function reasoningOptionsFor(modelId: string, current: string) {
  const model = modelInfo(modelId);
  const levels = Array.isArray(model?.reasoning_levels)
    ? model.reasoning_levels.map((item) => String(item).trim()).filter(Boolean)
    : [];
  const values = [...levels];
  if (current && !values.includes(current)) values.unshift(current);
  const options = [`<option value="">${model?.reasoning === false ? "模型不支持思考强度" : "跟随模型默认（不指定）"}</option>`];
  for (const value of values) {
    options.push(`<option value="${escapeHtml(value)}">${escapeHtml(REASONING_LABELS[value] || value)} · ${escapeHtml(value)}</option>`);
  }
  return { options: options.join(""), levels, disabled: model?.reasoning === false };
}

const PROVIDER_PROTOCOL_LABELS: Record<string, string> = {
  "openai-compatible": "OpenAI 兼容",
  "text-completion": "Text Completion",
  anthropic: "Anthropic",
  gemini: "Gemini",
};

function providerProtocolLabel(protocol: string) {
  return PROVIDER_PROTOCOL_LABELS[protocol] || protocol || "内置";
}

/** 内置目录：地址和协议按各家官方写法预填，选完只剩密钥要填。
 *  Anthropic 是按 `{base}/messages` 拼的，所以带 /v1；Gemini 用的是 v1beta。 */
type ProviderTemplate = {
  id: string;
  name: string;
  protocol: "openai-compatible" | "text-completion" | "anthropic" | "gemini";
  base_url: string;
  note: string;
};

const PROVIDER_TEMPLATES: ProviderTemplate[] = [
  { id: "openai", name: "OpenAI", protocol: "openai-compatible", base_url: "https://api.openai.com/v1", note: "官方直连" },
  { id: "deepseek", name: "DeepSeek", protocol: "openai-compatible", base_url: "https://api.deepseek.com/v1", note: "官方直连" },
  { id: "moonshot", name: "Moonshot", protocol: "openai-compatible", base_url: "https://api.moonshot.cn/v1", note: "Kimi 系列" },
  { id: "zhipu", name: "智谱 GLM", protocol: "openai-compatible", base_url: "https://open.bigmodel.cn/api/paas/v4", note: "GLM 系列" },
  { id: "openrouter", name: "OpenRouter", protocol: "openai-compatible", base_url: "https://openrouter.ai/api/v1", note: "聚合中转" },
  { id: "claude", name: "Anthropic Claude", protocol: "anthropic", base_url: "https://api.anthropic.com/v1", note: "Claude 系列" },
  { id: "makersuite", name: "Google Gemini", protocol: "gemini", base_url: "https://generativelanguage.googleapis.com/v1beta", note: "Gemini 系列" },
  { id: "custom", name: "本地端点", protocol: "openai-compatible", base_url: "http://127.0.0.1:11434/v1", note: "Ollama / LM Studio" },
];

function providerModelPrefix(providerId: string) {
  return providerId ? `${providerId}/` : "";
}

function builtinModelCount() {
  const custom = new Set((state.providers?.providers || []).map((item) => providerModelPrefix(item.id)));
  return state.models.filter((item) => {
    for (const prefix of custom) if (item.id.startsWith(prefix)) return false;
    return true;
  }).length;
}

function providerCardHtml(provider: ProviderView, builtin: boolean) {
  const count = builtin ? builtinModelCount() : provider.model_count;
  const key = builtin
    ? `<span class="provider-state is-ok">服务端密钥</span>`
    : provider.has_key
      ? `<span class="provider-state is-ok">密钥已存</span>`
      : `<span class="provider-state is-warn">缺密钥</span>`;
  const idLine = builtin ? "默认路由，未加前缀的模型都走这里" : `${provider.id}/…`;
  return `<article class="provider-card${builtin ? " is-builtin" : ""}" role="listitem" data-provider-card="${escapeHtml(provider.id)}">
    <div class="provider-card-main">
      <div class="provider-card-title">
        <b>${escapeHtml(provider.name)}</b>
        ${builtin ? "" : `<span class="provider-protocol">${escapeHtml(providerProtocolLabel(provider.protocol))}</span>`}
        ${builtin ? `<span class="provider-builtin-pill">内置</span>` : ""}
        ${key}
      </div>
      <p class="provider-card-meta"><span>${escapeHtml(idLine)}</span><span>${count} 个模型</span></p>
      <p class="provider-card-base">${escapeHtml(provider.base_url || "未填 Base URL")}</p>
    </div>
    ${
      builtin
        ? `<span class="provider-card-lock" title="由启动参数提供">只读</span>`
        : `<button class="btn small" type="button" data-provider-edit="${escapeHtml(provider.id)}">编辑</button>`
    }
  </article>`;
}

function providerCatalogHtml(): string {
  return PROVIDER_TEMPLATES.map((item) => (
    `<button class="provider-catalog-item" type="button" role="listitem" data-provider-template="${escapeHtml(item.id)}">`
    + `<span class="provider-catalog-mark" aria-hidden="true">${escapeHtml(item.name.slice(0, 1))}</span>`
    + `<span class="provider-catalog-copy"><b>${escapeHtml(item.name)}</b><small>${escapeHtml(item.base_url)}</small></span>`
    + `<span class="provider-catalog-note">${escapeHtml(item.note)}</span>`
    + `</button>`
  )).join("");
}

function renderProviders() {
  if (!el.modelProviderList) return;
  const data = state.providers;
  if (!data) {
    el.modelProviderList.innerHTML = `<p class="provider-empty">没有读到服务商列表。服务端可能还是旧版本。</p>`;
    if (el.modelProviderAdd) el.modelProviderAdd.hidden = true;
    if (el.providerAddChoices) el.providerAddChoices.hidden = true;
    if (el.providerCatalog) el.providerCatalog.hidden = true;
    return;
  }
  const choosing = !state.providerEditing;
  if (el.modelProviderAdd) el.modelProviderAdd.hidden = !choosing || state.providerAddMode !== "";
  if (el.providerAddChoices) el.providerAddChoices.hidden = !choosing || state.providerAddMode !== "";
  if (el.providerCatalog) {
    const show = choosing && state.providerAddMode === "catalog";
    el.providerCatalog.hidden = !show;
    if (show) el.providerCatalog.innerHTML = providerCatalogHtml();
  }
  el.modelProviderList.innerHTML = [
    providerCardHtml(data.default, true),
    ...data.providers.map((item) => providerCardHtml(item, false)),
  ].join("");
  if (el.providerEditor) el.providerEditor.hidden = !state.providerEditing;
  if (state.providerEditing) {
    if (el.providerEditorTitle) el.providerEditorTitle.textContent = state.providerEditing.id ? "编辑服务商" : "添加服务商";
    if (el.providerEditorBadge) {
      el.providerEditorBadge.textContent = state.providerEditing.id ? state.providerEditing.id : "新建";
      el.providerEditorBadge.classList.toggle("is-warn", !state.providerEditing.has_key);
    }
    if (el.providerDelete) el.providerDelete.hidden = !state.providerEditing.id;
    if (el.providerSave) {
      el.providerSave.disabled = state.providerBusy;
      el.providerSave.textContent = state.providerBusy ? "保存中…" : "保存";
    }
    if (el.providerProbe) {
      el.providerProbe.disabled = state.providerProbeBusy;
      el.providerProbe.textContent = state.providerProbeBusy ? "探测中…" : "探测模型";
    }
  }
  if (el.providerError) el.providerError.hidden = !state.providerError;
  if (el.providerError && state.providerError) el.providerError.textContent = state.providerError;
}

function providerModelRowHtml(model: ProviderModelDraft, index: number) {
  const levels = (model.reasoning_levels || []).join(", ");
  return `<div class="provider-model-row" data-provider-model-row="${index}">
    <input data-provider-model-field="id" value="${escapeHtml(model.id)}" placeholder="模型 id" autocomplete="off" spellcheck="false" aria-label="模型 id">
    <input data-provider-model-field="display_name" value="${escapeHtml(model.display_name || "")}" placeholder="显示名" autocomplete="off" spellcheck="false" aria-label="显示名">
    <input data-provider-model-field="context_length" value="${model.context_length ? String(model.context_length) : ""}" placeholder="上下文" inputmode="numeric" aria-label="上下文">
    <input data-provider-model-field="reasoning_levels" value="${escapeHtml(levels)}" placeholder="思考档位 low, high" autocomplete="off" spellcheck="false" aria-label="思考档位">
    <label class="provider-model-tool"><input data-provider-model-field="tool_call" type="checkbox"${model.tool_call ? " checked" : ""}> 工具</label>
    <button class="provider-model-remove" type="button" data-provider-model-remove="${index}" aria-label="移除模型">×</button>
  </div>`;
}

function renderProviderModels() {
  if (!el.providerModels || !state.providerEditing) return;
  const models = state.providerEditing.models;
  el.providerModels.innerHTML = models.length
    ? models.map((model, index) => providerModelRowHtml(model, index)).join("")
    : `<p class="provider-empty">还没有模型。可以点“探测模型”自动拉，或手动添加。</p>`;
  if (el.providerModelCount) el.providerModelCount.textContent = `${models.length} 个`;
}

function syncProviderInputs() {
  const draft = state.providerEditing;
  if (!draft) return;
  if (el.providerName) el.providerName.value = draft.name;
  if (el.providerId) {
    el.providerId.value = draft.id || "";
    el.providerId.disabled = Boolean(draft.id);
  }
  if (el.providerProtocol) {
    const options = state.providers?.protocols?.length
      ? state.providers.protocols
      : Object.keys(PROVIDER_PROTOCOL_LABELS);
    el.providerProtocol.innerHTML = options
      .map((item) => `<option value="${escapeHtml(item)}">${escapeHtml(providerProtocolLabel(item))}</option>`)
      .join("");
    el.providerProtocol.value = draft.protocol || options[0] || "openai-compatible";
  }
  if (el.providerBase) el.providerBase.value = draft.base_url;
  if (el.providerKey) {
    el.providerKey.value = "";
    el.providerKey.placeholder = draft.has_key ? "已保存，留空不修改" : "sk-…";
  }
  if (el.providerKeyHint) el.providerKeyHint.textContent = draft.has_key ? "已保存，留空不修改" : "只写不读";
  if (el.providerProbeStatus) el.providerProbeStatus.textContent = "";
  renderProviderModels();
}

function editProvider(provider: ProviderView | null, template?: ProviderTemplate) {
  state.providerError = "";
  state.providerDeleteArmed = "";
  state.providerAddMode = "";
  state.providerEditing = provider
    ? {
        id: provider.id,
        builtin: false,
        name: provider.name,
        protocol: provider.protocol || "openai-compatible",
        base_url: provider.base_url,
        has_key: provider.has_key,
        models: provider.models.map((model) => ({ ...model })),
      }
    : {
        id: null,
        builtin: false,
        name: template?.name || "",
        protocol: template?.protocol || "openai-compatible",
        base_url: template?.base_url || "",
        has_key: false,
        models: [],
      };
  syncProviderInputs();
  renderProviders();
  el.providerName?.focus();
}

function readProviderModelRows(): ProviderModelDraft[] {
  const rows = [...el.providerModels?.querySelectorAll<HTMLElement>("[data-provider-model-row]") || []];
  return rows.map((row) => {
    const read = (field: string) =>
      row.querySelector<HTMLInputElement>(`[data-provider-model-field="${field}"]`);
    const context = Number(String(read("context_length")?.value || "").trim() || 0);
    const levels = String(read("reasoning_levels")?.value || "")
      .split(/[,，\s]+/)
      .map((item) => item.trim())
      .filter(Boolean);
    return {
      id: String(read("id")?.value || "").trim(),
      display_name: String(read("display_name")?.value || "").trim() || undefined,
      context_length: Number.isFinite(context) && context > 0 ? Math.round(context) : undefined,
      reasoning: levels.length > 0,
      reasoning_levels: levels,
      tool_call: Boolean(read("tool_call")?.checked),
    } satisfies ProviderModelDraft;
  });
}

function structSyncProviderModels() {
  if (!state.providerEditing) return;
  state.providerEditing.models = readProviderModelRows();
}

function collectProviderDraft(): ProviderDraft {
  const draft = state.providerEditing;
  if (!draft) throw new Error("没有正在编辑的服务商");
  draft.name = String(el.providerName?.value || "").trim();
  draft.protocol = String(el.providerProtocol?.value || "").trim();
  draft.base_url = String(el.providerBase?.value || "").trim();
  if (!draft.name) throw new Error("服务商名称不能为空");
  if (!draft.base_url) throw new Error("Base URL 不能为空");
  if (!/^https?:\/\//i.test(draft.base_url)) throw new Error("Base URL 要以 http:// 或 https:// 开头");
  const models = readProviderModelRows();
  models.forEach((model, index) => {
    if (!model.id) throw new Error(`第 ${index + 1} 个模型缺 id`);
  });
  const seen = new Set<string>();
  for (const model of models) {
    if (seen.has(model.id)) throw new Error(`模型 ${model.id} 重复`);
    seen.add(model.id);
  }
  draft.models = models;
  return draft;
}

async function saveProvider() {
  if (state.providerBusy) return;
  state.providerError = "";
  let draft: ProviderDraft;
  try {
    draft = collectProviderDraft();
  } catch (err) {
    state.providerError = errorMessage(err);
    renderProviders();
    return;
  }
  state.providerBusy = true;
  renderProviders();
  const requestedId = draft.id ? "" : String(el.providerId?.value || "").trim();
  const body = {
    id: draft.id ? undefined : requestedId || undefined,
    name: draft.name,
    protocol: draft.protocol,
    base_url: draft.base_url,
    api_key: String(el.providerKey?.value || "").trim() || undefined,
    clear_api_key: false,
    models: draft.models,
  };
  try {
    if (draft.id) {
      await putJSON(`/api/agent/providers/${encodeURIComponent(draft.id)}`, body);
    } else {
      await postJSON("/api/agent/providers", body);
    }
    toast(draft.id ? "服务商已更新" : "服务商已添加");
    state.providerEditing = null;
    state.providerBusy = false;
    await refreshRoleSettings();
    renderProviders();
  } catch (err) {
    state.providerBusy = false;
    state.providerError = errorMessage(err);
    renderProviders();
  }
}

async function probeProvider() {
  if (state.providerProbeBusy) return;
  state.providerError = "";
  const protocol = String(el.providerProtocol?.value || "").trim();
  const baseUrl = String(el.providerBase?.value || "").trim();
  if (!baseUrl) {
    state.providerError = "先填 Base URL 再探测";
    renderProviders();
    return;
  }
  state.providerProbeBusy = true;
  if (el.providerProbeStatus) el.providerProbeStatus.textContent = "正在拉模型目录…";
  renderProviders();
  try {
    const result = await postJSON("/api/agent/providers/probe", {
      provider_id: state.providerEditing?.id || undefined,
      protocol,
      base_url: baseUrl,
      api_key: String(el.providerKey?.value || "").trim() || undefined,
    });
    const models = Array.isArray(result?.models) ? result.models : [];
    if (!state.providerEditing) return;
    const existing = new Set(state.providerEditing.models.map((item) => item.id));
    for (const model of models) {
      const id = String(model?.id || "").trim();
      if (!id || existing.has(id)) continue;
      existing.add(id);
      state.providerEditing.models.push({
        id,
        display_name: String(model?.display_name || "").trim() || undefined,
        context_length: Number(model?.context_length) || undefined,
        max_output_tokens: Number(model?.max_output_tokens) || undefined,
        reasoning: Array.isArray(model?.reasoning_levels) && model.reasoning_levels.length > 0,
        reasoning_levels: Array.isArray(model?.reasoning_levels) ? model.reasoning_levels : [],
        tool_call: Boolean(model?.tool_call),
      });
    }
    if (el.providerProbeStatus) {
      el.providerProbeStatus.textContent = models.length
        ? `拉到 ${models.length} 个模型，已并入清单`
        : "端点没有返回模型";
    }
    renderProviderModels();
    renderProviders();
  } catch (err) {
    state.providerError = `探测失败：${errorMessage(err)}`;
    if (el.providerProbeStatus) el.providerProbeStatus.textContent = "";
    renderProviders();
  } finally {
    state.providerProbeBusy = false;
    if (el.providerProbe) {
      el.providerProbe.disabled = false;
      el.providerProbe.textContent = "探测模型";
    }
  }
}

async function deleteProvider() {
  const draft = state.providerEditing;
  if (!draft?.id || state.providerBusy) return;
  if (state.providerDeleteArmed !== draft.id) {
    state.providerDeleteArmed = draft.id;
    if (el.providerDelete) el.providerDelete.textContent = "再点一次确认删除";
    setTimeout(() => {
      if (state.providerDeleteArmed !== draft.id) return;
      state.providerDeleteArmed = "";
      if (el.providerDelete) el.providerDelete.textContent = "删除服务商";
    }, 4_000);
    return;
  }
  state.providerBusy = true;
  state.providerDeleteArmed = "";
  if (el.providerDelete) el.providerDelete.textContent = "删除中…";
  try {
    await deleteJSON(`/api/agent/providers/${encodeURIComponent(draft.id)}`);
    toast("服务商已删除");
    state.providerEditing = null;
    state.providerBusy = false;
    await refreshRoleSettings();
    renderProviders();
  } catch (err) {
    state.providerBusy = false;
    state.providerError = errorMessage(err);
    if (el.providerDelete) el.providerDelete.textContent = "删除服务商";
    renderProviders();
  }
}

function setModelSettingsTab(tab: "providers" | "workspaces") {
  state.settingsTab = tab;
  for (const button of el.modelSettingsTabs) {
    const on = button.dataset.modelSettingsTab === tab;
    button.classList.toggle("is-on", on);
    button.setAttribute("aria-selected", on ? "true" : "false");
  }
  if (el.modelProvidersPane) el.modelProvidersPane.hidden = tab !== "providers";
  if (el.modelWorkspacesPane) el.modelWorkspacesPane.hidden = tab !== "workspaces";
  if (el.roleSettingsFooterActions) el.roleSettingsFooterActions.hidden = tab !== "workspaces";
  if (el.roleSettingsStatus) {
    el.roleSettingsStatus.textContent =
      tab === "providers" ? "密钥只保存在本机数据目录，不回传页面。" : "只影响 Agent 运行，不改角色卡。";
  }
  if (tab === "providers") renderProviders();
}

function renderRoleSettings() {
  if (!el.roleSettingsDialog) return;
  const fallbackRole = state.role === "creator" ? "creator" : "agent";
  const availableRoles = state.roleSettings?.roles?.length
    ? state.roleSettings.roles
    : [
        { id: "agent", name: "通用 Agent", global: false },
        { id: "creator", name: "设定师", global: false },
      ];
  let role = state.roleSettingsTarget || fallbackRole;
  if (!availableRoles.some((item) => item.id === role)) role = fallbackRole;
  state.roleSettingsTarget = role;
  if (el.roleSettingsTarget) {
    el.roleSettingsTarget.innerHTML = availableRoles
      .map((item) => `<option value="${escapeHtml(item.id)}">${escapeHtml(item.name || item.id)}</option>`)
      .join("");
    el.roleSettingsTarget.value = role;
  }
  if (el.modelRoleList) {
    el.modelRoleList.innerHTML = availableRoles
      .map((item) => {
        const view = item as AgentRoleView;
        const effective = String(view.effective_model || globalModelName());
        const followed = !view.model;
        return `<button class="model-role-card ${item.id === role ? "is-on" : ""}" type="button" role="listitem"
          data-role-card="${escapeHtml(item.id)}" aria-pressed="${item.id === role}">
          <span class="model-role-avatar" aria-hidden="true">${escapeHtml((item.name || item.id).slice(0, 1))}</span>
          <span class="model-role-copy">
            <b>${escapeHtml(item.name || item.id)}</b>
            <small>${escapeHtml(shortModel(effective))} · ${escapeHtml(effortLabel(view.reasoning_effort))}</small>
          </span>
          <span class="model-role-state">${followed ? "跟随全局" : "独立"}</span>
        </button>`;
      })
      .join("");
  }
  const view = roleProfile(role);
  const profile = view || {
    id: role,
    name: role === "creator" ? "设定师" : "通用 Agent",
    global: false,
    model: null,
    reasoning_effort: null,
    max_context: null,
    effective_model: globalModelName(),
    source: "global",
  };
  const model = String(profile.model || "");
  const effective = String(profile.effective_model || globalModelName());
  const info = modelInfo(effective);
  const followed = !model;

  if (el.roleSettingsName) el.roleSettingsName.textContent = profile.name;
  if (el.roleSettingsSource) {
    el.roleSettingsSource.textContent = followed ? "跟随全局" : "独立配置";
    el.roleSettingsSource.classList.toggle("is-follow", followed);
  }
  if (el.roleSettingsNote) {
    el.roleSettingsNote.textContent = followed
      ? `没有单独指定模型，当前使用全局的 ${globalModelName()}。`
      : "这个工作区有独立模型；清空模型即可重新跟随全局。";
  }
  if (el.roleSettingsFields) {
    el.roleSettingsFields.classList.toggle("is-readonly", state.roleSettingsSaving);
  }
  if (el.roleSettingsModel) {
    el.roleSettingsModel.disabled = state.roleSettingsSaving;
    el.roleSettingsModel.value = model;
    el.roleSettingsModel.placeholder = `留空跟随全局：${globalModelName()}`;
    el.roleSettingsModel.title = modelHintText(effective);
  }
  if (el.roleSettingsModelList) {
    el.roleSettingsModelList.innerHTML = state.models
      .map((item) => {
        const label = [item.id, item.display_name].filter(Boolean).join(" · ");
        return `<option value="${escapeHtml(item.id)}" label="${escapeHtml(label)}"></option>`;
      })
      .join("");
  }
  if (el.roleSettingsReasoning) {
    const { options, disabled } = reasoningOptionsFor(model || effective, profile.reasoning_effort || "");
    el.roleSettingsReasoning.innerHTML = options;
    el.roleSettingsReasoning.value = profile.reasoning_effort || "";
    el.roleSettingsReasoning.disabled = state.roleSettingsSaving || disabled;
  }
  if (el.roleSettingsContext) {
    el.roleSettingsContext.disabled = state.roleSettingsSaving;
    el.roleSettingsContext.value = profile.max_context ? String(profile.max_context) : "";
    const nativeContext = info?.context_length || info?.context_window || info?.max_input_tokens || 0;
    el.roleSettingsContext.placeholder = nativeContext
      ? `模型窗口 ${formatContext(nativeContext)}；留空不额外限制`
      : "例如 200000；留空不额外限制";
  }
  if (el.roleSettingsDetail) {
    const bits = [
      `<b>${escapeHtml(effective)}</b>`,
      `上下文 ${formatContext(info?.context_length || info?.context_window || info?.max_input_tokens || 0)}`,
      `最大输出 ${formatContext(info?.max_output_tokens || 0)}`,
      info?.tool_call ? "支持工具调用" : "未声明工具调用",
    ];
    bits.push("上下文上限只约束 Agent 轨迹拼接");
    el.roleSettingsDetail.innerHTML = bits.join(" · ");
  }
  if (el.roleSettingsError) {
    el.roleSettingsError.hidden = true;
    el.roleSettingsError.textContent = "";
  }
  if (el.roleSettingsSave) {
    el.roleSettingsSave.disabled = state.roleSettingsSaving;
    el.roleSettingsSave.textContent = state.roleSettingsSaving ? "保存中…" : "保存";
  }
  if (el.roleSettingsReset) {
    el.roleSettingsReset.disabled = state.roleSettingsSaving || followed;
  }
  if (el.roleSettingsStatus) {
    el.roleSettingsStatus.textContent =
      state.settingsTab === "providers" ? "密钥只保存在本机数据目录，不回传页面。" : "只影响 Agent 运行，不改角色卡。";
  }
  renderModelSeat();
  renderProviders();
}

function modelHintText(modelId: string) {
  const info = modelInfo(modelId);
  if (!info) return modelId || "留空跟随全局模型";
  return [
    info.display_name && info.display_name !== info.id ? info.display_name : "",
    `上下文 ${formatContext(info.context_length || info.context_window || info.max_input_tokens || 0)}`,
    info.reasoning === false ? "不支持思考强度" : "可调思考强度",
  ].filter(Boolean).join(" · ");
}

async function refreshRoleSettings() {
  // 角色配置先单独落地：模型列表要走网关卡，网关慢或掉线时不能把座位标题一起拖住。
  try {
    state.roleSettings = await getJSON("/api/agent/roles");
  } catch (err) {
    state.roleSettings = null;
    toast(`读取角色设置失败：${errorMessage(err)}`, true);
  }
  updateRoleMenuMeta();
  renderModelSeat();
  renderRoleSettings();
  if (el.modelMenu && !el.modelMenu.hidden) renderModelMenu();

  // 目录类信息各自兜底，慢的那个只影响自己的面板。
  const [models, settings, providers, server] = await Promise.all([
    getJSON("/api/models").then((value) => ({ value, error: "" })).catch((err) => ({ value: null, error: errorMessage(err) })),
    getJSON("/api/settings").catch(() => null),
    getJSON("/api/agent/providers").catch(() => null),
    getJSON("/api/server").catch(() => null),
  ]);
  state.models = Array.isArray(models.value?.models) ? models.value.models : [];
  state.modelsError = models.error;
  state.providers = providers && Array.isArray(providers.providers) ? providers : null;
  const serverContext = Number(server?.max_context);
  state.serverMaxContext = Number.isFinite(serverContext) && serverContext > 0 ? serverContext : 0;
  const provider = String(settings?.provider || "").trim();
  state.providerName = provider ? providerLabel(provider) : "模型网关";
  state.providerBase = String(settings?.api_base || "").trim();
  updateRoleMenuMeta();
  renderRoleSettings();
  renderProviders();
}

function providerLabel(id: string) {
  const labels: Record<string, string> = {
    openai: "OpenAI",
    deepseek: "DeepSeek",
    moonshot: "Moonshot",
    openrouter: "OpenRouter",
    anthropic: "Anthropic",
    gemini: "Gemini",
    siliconflow: "SiliconFlow",
    custom: "自定义服务",
  };
  return labels[id] || id;
}

async function loadEventAgents() {
  if (!el.eventsJson) return;
  if (el.eventsError) el.eventsError.hidden = true;
  if (el.eventsStatus) el.eventsStatus.textContent = "读取订阅…";
  try {
    const payload = await getJSON("/api/agent/events");
    const events = Array.isArray(payload?.events) ? payload.events : [];
    el.eventsJson.value = JSON.stringify(events, null, 2);
    if (el.eventsStatus) el.eventsStatus.textContent = `${events.length} 条订阅 · 聊天完成后触发`;
  } catch (err) {
    if (el.eventsError) {
      el.eventsError.hidden = false;
      el.eventsError.textContent = `读取失败：${errorMessage(err)}`;
    }
    if (el.eventsStatus) el.eventsStatus.textContent = "读取失败";
  }
}

function openEventAgents() {
  if (!el.eventsDialog) return;
  if (el.eventsJson && !el.eventsJson.value.trim()) el.eventsJson.value = "[]";
  el.eventsDialog.showModal();
  void loadEventAgents();
}

async function saveEventAgents() {
  if (!el.eventsJson) return;
  if (el.eventsError) el.eventsError.hidden = true;
  let events: unknown;
  try {
    events = JSON.parse(el.eventsJson.value || "[]");
  } catch (err) {
    if (el.eventsError) {
      el.eventsError.hidden = false;
      el.eventsError.textContent = `JSON 无效：${errorMessage(err)}`;
    }
    return;
  }
  if (!Array.isArray(events)) {
    if (el.eventsError) {
      el.eventsError.hidden = false;
      el.eventsError.textContent = "订阅清单必须是数组";
    }
    return;
  }
  if (el.eventsStatus) el.eventsStatus.textContent = "保存中…";
  try {
    const payload = await postJSON("/api/agent/events", events);
    const saved = Array.isArray(payload?.events) ? payload.events : events;
    el.eventsJson.value = JSON.stringify(saved, null, 2);
    if (el.eventsStatus) el.eventsStatus.textContent = `已保存 ${saved.length} 条 · 下一轮聊天生效`;
    toast("事件 Agent 订阅已保存");
  } catch (err) {
    if (el.eventsError) {
      el.eventsError.hidden = false;
      el.eventsError.textContent = `保存失败：${errorMessage(err)}`;
    }
    if (el.eventsStatus) el.eventsStatus.textContent = "保存失败";
  }
}

function openRoleSettings(tab: "providers" | "workspaces" = "providers") {
  if (!el.roleSettingsDialog) return;
  state.roleSettingsTarget = state.role;
  state.providerEditing = null;
  state.providerAddMode = "";
  state.providerError = "";
  setModelSettingsTab(tab);
  renderRoleSettings();
  el.roleSettingsDialog.showModal();
  void refreshRoleSettings();
}

async function saveRoleSettings(profile: AgentRoleProfile) {
  if (state.roleSettingsSaving) return;
  const target = state.roleSettingsTarget || state.role;
  state.roleSettingsSaving = true;
  renderRoleSettings();
  try {
    state.roleSettings = await putJSON(`/api/agent/roles/${encodeURIComponent(target)}`, profile);
    toast(`${roleDisplayName(target)}模型已保存`);
    state.roleSettingsSaving = false;
    updateRoleMenuMeta();
    renderRoleSettings();
    renderModelSeat();
  } catch (err) {
    state.roleSettingsSaving = false;
    if (el.roleSettingsError) {
      el.roleSettingsError.hidden = false;
      el.roleSettingsError.textContent = String(errorMessage(err));
    }
    if (el.roleSettingsSave) el.roleSettingsSave.textContent = "保存";
    toast(`保存失败：${errorMessage(err)}`, true);
  }
}

function collectRoleProfile(): AgentRoleProfile {
  const model = String(el.roleSettingsModel?.value || "").trim();
  const effort = String(el.roleSettingsReasoning?.value || "").trim();
  const contextRaw = String(el.roleSettingsContext?.value || "").trim();
  const maxContext = contextRaw ? Number(contextRaw) : null;
  if (maxContext !== null && (!Number.isFinite(maxContext) || maxContext < 1_024 || maxContext > 2_000_000)) {
    throw new Error("上下文上限要在 1024–2000000 token 之间，或留空");
  }
  return {
    model: model || null,
    reasoning_effort: effort || null,
    max_context: maxContext ? Math.round(maxContext) : null,
  };
}

function refreshRoleModelFields() {
  const model = String(el.roleSettingsModel?.value || "").trim();
  const effective = model || globalModelName();
  const current = String(el.roleSettingsReasoning?.value || "");
  const { options, disabled } = reasoningOptionsFor(effective, current);
  if (el.roleSettingsReasoning) {
    el.roleSettingsReasoning.innerHTML = options;
    el.roleSettingsReasoning.value = current;
    el.roleSettingsReasoning.disabled = Boolean(el.roleSettingsFields?.classList.contains("is-readonly") || disabled);
  }
  const info = modelInfo(effective);
  if (el.roleSettingsDetail) {
    const bits = [
      `<b>${escapeHtml(effective)}</b>`,
      `上下文 ${formatContext(info?.context_length || info?.context_window || info?.max_input_tokens || 0)}`,
      `最大输出 ${formatContext(info?.max_output_tokens || 0)}`,
      info?.tool_call ? "支持工具调用" : "未声明工具调用",
    ];
    if (!model) bits.push("留空 = 跟随全局模型");
    bits.push("上下文上限只约束 Agent 轨迹拼接");
    el.roleSettingsDetail.innerHTML = bits.join(" · ");
  }
  const nativeContext = info?.context_length || info?.context_window || info?.max_input_tokens || 0;
  if (el.roleSettingsContext) {
    el.roleSettingsContext.placeholder = nativeContext
      ? `模型窗口 ${formatContext(nativeContext)}；留空不额外限制`
      : "例如 200000；留空不额外限制";
  }
}


function roleParts(picker: HTMLElement) {
  return {
    trigger: picker.querySelector<HTMLElement>("[data-role-trigger]"),
    menu: picker.querySelector<HTMLElement>("[data-role-menu]"),
    avatar: picker.querySelector<HTMLElement>("[data-role-avatar]"),
    name: picker.querySelector<HTMLElement>("[data-role-name]"),
  };
}

function closeRoleMenus(except: HTMLElement | null = null) {
  el.rolePickers.forEach((picker) => {
    if (picker === except) return;
    const { trigger, menu } = roleParts(picker);
    if (menu) menu.hidden = true;
    trigger?.setAttribute("aria-expanded", "false");
  });
}

function setRole(role: string) {
  const meta = ROLE_META[role] || ROLE_META.agent;
  const creator = role === "creator";
  state.role = creator ? "creator" : "agent";
  if (el.historySectionLabel) {
    el.historySectionLabel.textContent = creator ? "通用 Agent 任务" : "最近任务";
  }
  if (el.newChatLabel) el.newChatLabel.textContent = creator ? "新 Agent 任务" : "新任务";
  el.newChatBtn?.setAttribute("title", creator ? "新建通用 Agent 任务" : "新建任务");
  el.rolePickers.forEach((picker) => {
    const { trigger, avatar, name } = roleParts(picker);
    if (!trigger) return;
    trigger.classList.toggle("is-creator", creator);
    trigger.setAttribute("aria-label", `切换工作区，当前：${meta.name}`);
    if (avatar) avatar.textContent = meta.avatar;
    if (name) name.textContent = meta.name;
    picker.querySelectorAll<HTMLElement>("[data-agent-role]").forEach((option) => {
      const on = option.dataset.agentRole === role;
      option.classList.toggle("is-on", on);
      option.setAttribute("aria-checked", String(on));
    });
  });
  if (el.roleSettingsBtn) {
    el.roleSettingsBtn.title = `${meta.name} 的模型与思考设置`;
    el.roleSettingsBtn.setAttribute("aria-label", `${meta.name} 的模型与思考设置`);
  }
  updateRoleMenuMeta();
  if (el.roleSettingsDialog?.open) renderRoleSettings();
  renderModelSeat();
  closeModelMenu();
}

function initRolePickers() {
  if (!el.rolePickers.length) return;
  // 主舞台的 Agent 右栏没有常驻 #creatorPanel，但角色切换和角色设置仍然要可用；
  // 只有独立 /agent 页面（没有 agentStage，也没有 creatorPanel）才隐藏。
  const standaloneAgentPage = !document.getElementById("agentStage") && !document.getElementById("creatorPanel");
  el.rolePickers.forEach((picker) => {
    if (standaloneAgentPage) {
      picker.hidden = true;
      if (el.roleSettingsBtn) el.roleSettingsBtn.hidden = true;
      return;
    }
    const { trigger, menu } = roleParts(picker);
    if (!trigger || !menu) return;
    trigger.addEventListener("click", (event: MouseEvent) => {
      event.stopPropagation();
      const willOpen = menu.hidden;
      if (willOpen) closeRoleMenus(picker);
      else closeRoleMenus();
      menu.hidden = !willOpen;
      trigger.setAttribute("aria-expanded", String(willOpen));
      if (willOpen) {
        requestAnimationFrame(() => {
          if (!menu.hidden) menu.querySelector<HTMLElement>(".is-on")?.focus();
        });
      }
    });
    menu.addEventListener("click", (event: MouseEvent) => {
      const option = (event.target as HTMLElement).closest<HTMLElement>("[data-agent-role]");
      if (!option) return;
      event.stopPropagation();
      closeRoleMenus();
      if (option.dataset.agentRole === "creator") {
        setRole("creator");
        document.dispatchEvent(new CustomEvent("dimworld:open-creator"));
        return;
      }
      document.dispatchEvent(new CustomEvent("dimworld:open-agent"));
      setRole("agent");
    });
    menu.addEventListener("keydown", (event: KeyboardEvent) => {
      if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
      const options = [...menu.querySelectorAll<HTMLElement>("[data-agent-role]")];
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
    picker.addEventListener("focusout", (event: FocusEvent) => {
      if (!picker.contains(event.relatedTarget as Node | null)) closeRoleMenus();
    });
  });
  document.addEventListener("click", (event: MouseEvent) => {
    if (!(event.target as HTMLElement).closest("[data-role-picker]")) closeRoleMenus();
  });
  document.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    const openPicker = el.rolePickers.find((picker) => !roleParts(picker).menu?.hidden);
    if (!openPicker) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    closeRoleMenus();
    roleParts(openPicker).trigger?.focus();
  }, true);
  document.addEventListener("dimworld:open-creator", () => setRole("creator"));
  document.addEventListener("dimworld:creator-opened", () => setRole("creator"));
  document.addEventListener("dimworld:creator-closed", () => {
    closeRoleMenus();
    setRole("agent");
  });
  setRole(document.querySelector(".app")?.classList.contains("creator-open") ? "creator" : "agent");
}

function teamRoles(): Array<{ name: string; system: string }> {
  return [...((el.teamRoles as HTMLElement | null)?.querySelectorAll<HTMLElement>(".team-role") || [])]
    .map((role) => ({
      name: role.querySelector<HTMLInputElement>("[data-team-name]")?.value.trim() || "",
      system: role.querySelector<HTMLTextAreaElement>("[data-team-system]")?.value.trim() || "",
    }))
    .filter((role) => role.name && role.system);
}

function renderTeamResult(data: TeamRunResult) {
  if (!el.teamResult) return;
  const members = Array.isArray(data.members) ? data.members : [];
  el.teamResult.hidden = false;
  el.teamResult.innerHTML = `
    <div class="team-result-head"><b>主编结论</b><span class="muted">${members.filter((member) => member.status === "completed").length}/${members.length} 名成员完成 · ${Number(data.usage) || 0} token</span></div>
    <div class="team-answer">${escapeHtml(data.answer || "没有返回结论")}</div>
    ${data.synthesis_error ? `<p class="muted">主编综合失败：${escapeHtml(data.synthesis_error)}</p>` : ""}
    <div class="team-member-grid">${members.map((member) => `
      <article class="team-member">
        <header><b>${escapeHtml(member.name || "成员")}</b><span>${escapeHtml(member.status || "")} · ${Number(member.steps) || 0} 步 · ${Number(member.tool_calls) || 0} 工具</span></header>
        <p>${escapeHtml(member.answer || member.error || "没有返回内容")}</p>
      </article>`).join("")}</div>`;
}

async function runAgentTeam() {
  const goal = el.teamGoal?.value?.trim() || "";
  const roles = teamRoles();
  if (!goal) {
    toast("先写一个会诊目标", true);
    el.teamGoal?.focus();
    return;
  }
  if (!roles.length) {
    toast("至少保留一名成员，并填写名称和职责", true);
    return;
  }
  if (state.streaming) {
    toast("当前单 Agent 任务还在执行，先停止或等它结束", true);
    return;
  }
  if (el.teamRunBtn) {
    el.teamRunBtn.disabled = true;
    el.teamRunBtn.textContent = "会诊中…";
  }
  if (el.teamStatus) el.teamStatus.textContent = `${roles.length} 名成员并行执行中，可能需要几十秒…`;
  el.teamResult.hidden = true;
  try {
    const data = await postJSON("api/agent/team", {
      goal,
      roles,
      max_steps: Math.min(8, Math.max(3, Number(el.maxSteps?.value) || 5)),
      synthesize: el.teamSynthesize?.checked !== false,
      profile: el.profile?.value || "general",
    });
    renderTeamResult(data);
    if (el.teamStatus) el.teamStatus.textContent = `完成 ${Number(data.completed) || 0}/${roles.length} 名成员`;
    toast("多 Agent 会诊完成");
  } catch (err) {
    if (el.teamStatus) el.teamStatus.textContent = "会诊失败";
    toast(`会诊失败：${errorMessage(err)}`, true);
  } finally {
    if (el.teamRunBtn) {
      el.teamRunBtn.disabled = false;
      el.teamRunBtn.textContent = "开始会诊";
    }
  }
}

function openTeamDialog() {
  if (!el.teamDialog) return;
  if (!el.teamDialog.open) el.teamDialog.showModal();
  if (el.teamGoal && !el.teamGoal.value.trim()) {
    el.teamGoal.value = el.goal?.value?.trim() || "";
  }
  el.teamGoal?.focus();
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

  // 框内滚到边缘后把滚轮交给对话区，短草稿不把滚动手势困住（DSH 的 wheel 接力）。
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

  // 卡片外粘贴文件也收（DSH 的文档级 intake 路由）；编辑器自己的粘贴已经 preventDefault，这里跳过。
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

  // 点工具栏按钮不该把光标从编辑器里抢走（DSH 的 keepFocus）。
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
  // 添加服务商先让你选「内置目录 / 自定义端点」，跟 DSH 的两档添加一致。
  el.modelProviderAdd?.addEventListener("click", () => {
    state.providerAddMode = "";
    state.providerError = "";
    renderProviders();
    el.providerAddChoices?.querySelector<HTMLElement>("[data-provider-add-mode='catalog']")?.focus();
  });
  el.providerAddChoices?.addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest<HTMLElement>("[data-provider-add-mode]");
    if (!button) return;
    const mode = button.dataset.providerAddMode;
    if (mode === "catalog") {
      state.providerAddMode = "catalog";
      renderProviders();
      return;
    }
    editProvider(null);
  });
  el.providerCatalog?.addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest<HTMLElement>("[data-provider-template]");
    if (!button) return;
    const template = PROVIDER_TEMPLATES.find((item) => item.id === button.dataset.providerTemplate);
    if (template) editProvider(null, template);
  });
  el.modelProviderList?.addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest<HTMLElement>("[data-provider-edit]");
    if (!button) return;
    const id = String(button.dataset.providerEdit || "");
    const provider = state.providers?.providers.find((item) => item.id === id);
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
  bind();
  initThemePicker();
  setPermissionMode(loadPermissionMode(), false);
  initAgentWatch();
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
