// Agent 工作台共享的外壳：DOM 引用表和界面类型。
// 从 agent.ts 拆出来的第一块，因为 el 表被模型座位、服务商、输入框几块同时用，
// 放在这里之后谁再拆出去都能直接 import，不用绕回主文件。
export type AgentElement = HTMLElement & {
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

export const $ = (id: string): AgentElement => document.getElementById(id) as AgentElement;

export interface AgentRoleProfile {
  model?: string | null;
  reasoning_effort?: string | null;
  max_context?: number | null;
}

export interface AgentRoleView extends AgentRoleProfile {
  id: string;
  name: string;
  global: boolean;
  effective_model: string;
  source: string;
}

export interface AgentRolesResponse {
  global: { model: string; max_context?: number | null };
  roles: AgentRoleView[];
}

export interface AgentCharacterSummary {
  id: string;
  name?: string;
}

export interface AgentModelInfo {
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

export interface ComposerAttachment {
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

export interface ProviderModelDraft {
  id: string;
  display_name?: string;
  context_length?: number | null;
  max_output_tokens?: number | null;
  reasoning?: boolean;
  reasoning_levels?: string[];
  tool_call?: boolean;
}

export interface ProviderView {
  id: string;
  name: string;
  protocol: string;
  base_url: string;
  model_count: number;
  has_key: boolean;
  builtin: boolean;
  models: ProviderModelDraft[];
}

export interface ProviderListResponse {
  default: ProviderView;
  providers: ProviderView[];
  protocols: string[];
  fallbacks?: string[];
}

export interface ProviderDraft {
  id: string | null;
  builtin: boolean;
  name: string;
  protocol: string;
  base_url: string;
  has_key: boolean;
  models: ProviderModelDraft[];
}

/** 角色种子元数据；模型座位与角色菜单共用。 */
export const ROLE_META: Record<string, { name: string; avatar: string }> = {
  agent: { name: "通用 Agent", avatar: "✦" },
  creator: { name: "设定师", avatar: "✎" },
  director: { name: "导演", avatar: "▶" },
  watch: { name: "项目值守", avatar: "◷" },
  event: { name: "事件 Agent", avatar: "⚡" },
  team: { name: "多 Agent 会诊", avatar: "⋈" },
};
export const BUILTIN_AGENT_ROLE_IDS = ["agent", "creator", "director", "watch", "event", "team"] as const;
export function isBuiltinAgentRole(role: string): boolean {
  return (BUILTIN_AGENT_ROLE_IDS as readonly string[]).includes(role);
}
export function isRoleplayRole(role: string): boolean {
  return !isBuiltinAgentRole(role);
}
export const REASONING_LABELS: Record<string, string> = {
  none: "不推理",
  low: "低",
  medium: "中",
  high: "高",
  xhigh: "很高",
  max: "最大",
};
export const el = {
  form: $("runForm"),
  goal: $("goal"),
  composer: $("composer"),
  composerBox: $("composerBox"),
  composerEditor: $("composerEditor"),
  composerGhost: $("composerGhost"),
  composerAddBtn: $("composerAddBtn"),
  composerFileInput: $("composerFileInput"),
  composerNotice: $("composerNotice"),
  roleplayModeChip: $("roleplayModeChip"),
  composerAgentWrap: $("composerAgentWrap"),
  composerAgentBtn: $("composerAgentBtn"),
  composerAgentMenu: $("composerAgentMenu"),
  composerAgentAvatar: $("composerAgentAvatar"),
  composerAgentName: $("composerAgentName"),
  shellSceneTitle: $("shellSceneTitle"),
  shellSceneMeta: $("shellSceneMeta"),
  settingsSubtitle: $("settingsSubtitle"),
  roleplayToolsSection: $("roleplayToolsSection"),
  roleplayToolList: $("roleplayToolList"),
  roleplayToolCount: $("roleplayToolCount"),
  threadEmptyTitle: $("threadEmptyTitle"),
  threadLead: $("threadLead"),
  builtinSuggestions: $("builtinSuggestions"),
  roleplaySuggestions: $("roleplaySuggestions"),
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
  roleSettingsModelHint: $("roleSettingsModelHint"),
  roleSettingsModelCustomField: $("roleSettingsModelCustomField"),
  roleSettingsModelCustom: $("roleSettingsModelCustom"),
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