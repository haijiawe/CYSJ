// Agent 工作台 · 角色、模型座位、服务商与设置弹窗事件绑定。
import { el } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import {
  closeRoleMenus,
  collectRoleProfile,
  initRolePickers,
  loadEventAgents,
  openEventAgents,
  openRoleSettings,
  refreshModelCatalog,
  refreshRoleModelFields,
  renderRoleSettings,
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
import { errorMessage } from "./shared.ts";

export function bindModelRoleEvents(): void {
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
}
