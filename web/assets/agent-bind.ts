import { EVENTS } from "./events.ts";
// 从 agent.ts 拆出的 DOM 事件接线：把页面上所有监听一次性挂好。
//
// 它要回调 agent.ts 里的动作（提交、取消、开设置……），这些动作统一走
// indHooks 注入，避免 agent-bind ←→ agent.ts 的循环依赖。

import { installSlashCommands, toggleSlashMenu } from "./agent-slash.ts";
import { $, el, isRoleplayRole } from "./agent-shell.ts";
import {
  closeRoleMenus,
  collectRoleProfile,
  initRolePickers,
  loadEventAgents,
  openEventAgents,
  openRoleSettings,
  openTeamDialog,
  refreshModelCatalog,
  refreshRoleModelFields,
  renderRoleSettings,
  runAgentTeam,
  saveEventAgents,
  saveRoleSettings,
} from "./agent-roles.ts";
import {
  applyProviderPreset,
  closeModelMenu,
  deleteProvider,
  editProvider,
  openModelMenu,
  probeProvider,
  renderModelMenu,
  renderProviderModels,
  renderProviders,
  saveModelSeat,
  saveProvider,
  setModelSettingsTab,
  structSyncProviderModels,
} from "./agent-models.ts";
import {
  addMcpServer,
  clearMcpConfigPath,
  editMcpServer,
  exportMcpConfig,
  getMcpPrompt,
  importMcpConfig,
  loadMcpBackups,
  loadMcpInspect,
  loadMcpStatus,
  loadTools,
  openMcpInspect,
  readMcpResource,
  reloadMcpConfig,
  removeMcpServer,
  resetMcpEditor,
  restoreMcpBackup,
  setMcpConfigPath,
  startMcpOAuth,
  testMcpServer,
  toggleMcpServer,
} from "./agent-mcp.ts";
import {
  composerPrimaryMode,
  intakeComposerFiles,
  removeComposerAttachment,
  renderComposerQueue,
  retryComposerAttachment,
  showComposerNotice,
  syncComposerState,
  toggleContextPop,
} from "./agent-composer.ts";
import {
  decideApproval,
  deleteHistoryRun,
  loadHistory,
  loadMoreHistory,
  loadRun,
  renderToolCount,
  renderToolPicker,
} from "./agent-render.ts";
import { errorMessage } from "./shared.ts";
import { createComposerEditor } from "./composer-editor.ts";
import { state } from "./agent-state.ts";
import type { AgentRunRequestBody, AgentStreamEvent } from "./agent-types.ts";

interface BindHooks {
  setBrowserDock(open: boolean, options?: { focus?: boolean }): void;
  updateBrowserPageLabel(data: { url?: string; title?: string; error?: string }): void;
  setBrowserAgentLabel(text: string, mode?: string): void;
  submitComposer(): void;
  cancelRun(): void;
  startRun(kind: string, preset?: { body: AgentRunRequestBody; label: string }): void;
  onComposerInput(): void;
  steerComposer(): void;
  syncComposerGhost(): void;
  scheduleComposerGhost(): void;
  focusComposer(): void;
  startNewChat(): void;
  openSettings(section: string): void;
  openPermissionMenu(): void;
  closePermissionMenu(restoreFocus?: boolean): void;
  setPermissionMode(mode: string, remember?: boolean): void;
  closeSettings(): void;
  toggleSidebar(open: boolean): void;
  copyAnswer(): void;
  setComposerText(text: string): void;
  updatePermissionSummary(): void;
  applyCodingMode(): void;
}

export const bindHooks: BindHooks = {
  setBrowserDock: () => {},
  updateBrowserPageLabel: () => {},
  setBrowserAgentLabel: () => {},
  submitComposer: () => {},
  cancelRun: () => {},
  startRun: () => {},
  onComposerInput: () => {},
  steerComposer: () => {},
  syncComposerGhost: () => {},
  scheduleComposerGhost: () => {},
  focusComposer: () => {},
  startNewChat: () => {},
  openSettings: () => {},
  openPermissionMenu: () => {},
  closePermissionMenu: () => {},
  setPermissionMode: () => {},
  closeSettings: () => {},
  toggleSidebar: () => {},
  copyAnswer: () => {},
  setComposerText: () => {},
  updatePermissionSummary: () => {},
  applyCodingMode: () => {},
};

export function bind(): void {
  el.browserToggle?.addEventListener("click", () => bindHooks.setBrowserDock(Boolean(el.browserDock?.hidden)));
  document.addEventListener(EVENTS.toggleBrowser, () => {
    bindHooks.setBrowserDock(Boolean(el.browserDock?.hidden));
  });
  el.browserClose?.addEventListener("click", () => bindHooks.setBrowserDock(false));
  el.browserScrim?.addEventListener("click", () => bindHooks.setBrowserDock(false));
  el.threadBrowserBtn?.addEventListener("click", () => bindHooks.setBrowserDock(true));
  window.addEventListener("message", (event: MessageEvent) => {
    if (event.origin !== window.location.origin) return;
    if (event.source !== el.browserFrame?.contentWindow) return;
    const data = event.data;
    if (!data || data.type !== "dimworld-browser-state") return;
    bindHooks.updateBrowserPageLabel(data);
    if (data.busy && state.browserToolActive) {
      bindHooks.setBrowserAgentLabel("Agent 正在操作浏览器", "active");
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
    bindHooks.submitComposer();
  });
  el.cancelBtn.addEventListener("click", () => void bindHooks.cancelRun());
  el.cancelTraceBtn.addEventListener("click", () => void bindHooks.cancelRun());
  el.resumeBtn.addEventListener("click", () => void bindHooks.startRun("resume"));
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
      onText: (text: string) => {
        if (el.goal) el.goal.value = text;
      },
      onChange: () => {
        bindHooks.onComposerInput();
      },
      onSubmit: () => el.form.requestSubmit(),
      onSteer: () => void bindHooks.steerComposer(),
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
    bindHooks.scheduleComposerGhost();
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
    bindHooks.focusComposer();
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
    bindHooks.submitComposer();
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
    button.addEventListener("click", () => bindHooks.startNewChat());
  });
  document.querySelectorAll<HTMLElement>("[data-open-settings]").forEach((button) => {
    button.addEventListener("click", () => bindHooks.openSettings(button.dataset.openSettings || ""));
  });

  el.permissionSummary?.addEventListener("click", () => {
    if (el.permissionMenu?.hidden) bindHooks.openPermissionMenu();
    else bindHooks.closePermissionMenu();
  });
  el.permissionMenu?.addEventListener("click", (event: MouseEvent) => {
    const option = (event.target as HTMLElement).closest<HTMLElement>("[data-permission-mode]");
    if (option) {
      event.stopPropagation();
      bindHooks.setPermissionMode(option.dataset.permissionMode || "");
      bindHooks.closePermissionMenu(true);
      return;
    }
    if ((event.target as HTMLElement).closest("[data-open-settings]")) bindHooks.closePermissionMenu();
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
    button.addEventListener("click", () => bindHooks.setPermissionMode(button.dataset.permissionMode || ""));
  });
  document.addEventListener("click", (event: MouseEvent) => {
    if (!(event.target as HTMLElement).closest(".permission-wrap")) bindHooks.closePermissionMenu();
  });
  document.addEventListener(EVENTS.agentContext, (event: Event) => {
    state.context = event.detail || null;
  });
  document.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key !== "Escape" || !el.permissionMenu || el.permissionMenu.hidden) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    bindHooks.closePermissionMenu(true);
  }, true);

  document.addEventListener(EVENTS.agentRoleChanged, () => {
    if (isRoleplayRole(state.role)) {
      if (el.profile) el.profile.value = "roleplay";
      state.codingMode = false;
    }
    void loadTools();
    bindHooks.updatePermissionSummary();
    bindHooks.onComposerInput();
  });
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
    const preset = (event.target as HTMLElement).closest<HTMLElement>("[data-provider-preset]");
    if (preset) {
      applyProviderPreset(String(preset.dataset.providerPreset || ""));
      return;
    }
    const button = (event.target as HTMLElement).closest<HTMLElement>("[data-provider-edit]");
    if (!button) return;
    const id = String(button.dataset.providerEdit || "");
    const provider =
      state.providers?.providers.find((item) => item.id === id) ||
      (state.providers?.default.id === id ? state.providers.default : undefined);
    if (provider) editProvider(provider);
  });
  document.getElementById("providerPresets")?.addEventListener("click", (event: MouseEvent) => {
    const preset = (event.target as HTMLElement).closest<HTMLElement>("[data-provider-preset]");
    if (!preset) return;
    applyProviderPreset(String(preset.dataset.providerPreset || ""));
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
  el.roleSettingsModel?.addEventListener("change", () => {
    if (String(el.roleSettingsModel?.value || "") === "__manual__") {
      el.roleSettingsModelCustom?.focus();
    }
    refreshRoleModelFields();
  });
  el.roleSettingsModelCustom?.addEventListener("input", refreshRoleModelFields);
  el.roleSettingsModelCustom?.addEventListener("change", refreshRoleModelFields);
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
      void refreshModelCatalog().then(() => renderModelMenu());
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
  el.closeSettings?.addEventListener("click", () => bindHooks.closeSettings());
  el.closeSettingsBottom?.addEventListener("click", () => bindHooks.closeSettings());
  el.settingsDialog?.addEventListener("click", (event: MouseEvent) => {
    if (event.target === el.settingsDialog) bindHooks.closeSettings();
  });

  el.historyToggle?.addEventListener("click", () => {
    bindHooks.toggleSidebar(!el.agentBody.classList.contains("sidebar-open"));
  });
  el.sidebarScrim?.addEventListener("click", () => bindHooks.toggleSidebar(false));
  el.sidebarClose?.addEventListener("click", () => bindHooks.toggleSidebar(false));
  el.copyAnswerBtn?.addEventListener("click", () => void bindHooks.copyAnswer());

  document.querySelectorAll<HTMLElement>("[data-suggestion]").forEach((button) => {
    button.addEventListener("click", () => {
      bindHooks.setComposerText(button.dataset.suggestion || "");
      bindHooks.focusComposer();
    });
  });

  for (const input of [el.allowWrite, el.allowNetwork, el.allowProcess, el.allowFilesystem]) {
    input?.addEventListener("change", () => {
      state.codingMode = false;
      bindHooks.updatePermissionSummary();
      renderToolPicker();
    });
  }

  el.codingModeBtn?.addEventListener("click", () => bindHooks.applyCodingMode());
  el.profile?.addEventListener("change", () => {
    state.codingMode = false;
    if (isRoleplayRole(state.role)) {
      el.profile.value = "roleplay";
    } else {
      state.builtinToolProfile = el.profile.value || "all";
    }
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
      document.dispatchEvent(new CustomEvent(EVENTS.openAgent));
    }
    void loadRun(button.dataset.runId || "");
  });

  el.approvalList.addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-approval-id]");
    if (!button || button.disabled) return;
    void decideApproval(button.dataset.approvalId || "", button.dataset.decision === "approve");
  });
}
