// 模型座位与服务商设置。
//
// 这一块从 agent.ts 拆出来，边界是「跟模型/服务商有关的一切」：座位弹层、
// 模型列表、思考档位、服务商卡片与编辑表单。它不碰输入框、不碰轨迹渲染，
// 只通过 initAgentModels 拿到页面状态和三个回调（保存在这里的是引用，不是副本）。

import { el, REASONING_LABELS, ROLE_META } from "./agent-shell.ts";
import {
  deleteJSON,
  errorMessage,
  escapeHtml,
  html,
  trustedHtml,
  getJSON,
  postJSON,
  putJSON,
  toast,
} from "./shared.ts";
import type {
  AgentCharacterSummary,
  AgentModelInfo,
  AgentRoleProfile,
  AgentRolesResponse,
  AgentRoleView,
  ProviderDraft,
  ProviderListResponse,
  ProviderModelDraft,
  ProviderView,
} from "./agent-shell.ts";

/** 页面级 state 里这一块会用到的字段；结构类型，不 import 主文件。 */
type ModelsState = {
  role: string;
  agentCharacters: AgentCharacterSummary[];
  roleSettings: AgentRolesResponse | null;
  providers: ProviderListResponse | null;
  settingsTab: "providers" | "workspaces";
  providerEditing: ProviderDraft | null;
  providerBusy: boolean;
  providerProbeBusy: boolean;
  providerError: string;
  providerDeleteArmed: string;
  models: AgentModelInfo[];
  modelsError: string;
  modelMenuView: "root" | "model" | "effort";
  modelMenuQuery: string;
  modelMenuSaving: boolean;
  modelMenuPending: string;
  modelMenuError: string;
  contextPopOpen: boolean;
};

/** 座位保存后要回到主文件做的三件事，注入进来避免模块之间互相 import。 */
type ModelsHooks = {
  updateRoleMenuMeta: () => void;
  renderRoleSettings: () => void;
  refreshRoleSettings: () => Promise<void>;
  refreshModelCatalog: () => Promise<void>;
  renderContextMeter: () => void;
  renderContextPop: () => void;
};

let state: ModelsState;
let hooks: ModelsHooks = {
  updateRoleMenuMeta: () => {},
  renderRoleSettings: () => {},
  refreshRoleSettings: async () => {},
  refreshModelCatalog: async () => {},
  renderContextMeter: () => {},
  renderContextPop: () => {},
};

import { initAgentProviders, PROVIDER_PROTOCOL_LABELS, providerProtocolLabel, providerModelPrefix, providerCardHtml, renderProviders, applyProviderPreset, providerModelRowHtml, renderProviderModels, syncProviderInputs, editProvider, readProviderModelRows, structSyncProviderModels, collectProviderDraft, saveProvider, probeProvider, deleteProvider } from "./agent-provider-settings.ts";
export function initAgentModels(next: { state: ModelsState; hooks: ModelsHooks }) {
  state = next.state;
  hooks = next.hooks;
  initAgentProviders({ state, hooks });
}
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
  return (
    ROLE_META[role]?.name ||
    state.agentCharacters.find((item) => item.id === role)?.name ||
    roleProfile(role)?.name ||
    role
  );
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
  hooks.renderContextMeter();
  if (state.contextPopOpen) hooks.renderContextPop();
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
  if (view === "model" && (!state.models.length || state.modelsError)) {
    void hooks.refreshModelCatalog().then(() => {
      if (!el.modelMenu?.hidden && state.modelMenuView === "model") renderModelMenu();
    });
  }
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
      <p class="model-menu-foot">${state.models.length ? `${state.models.length} 个可用模型` : `当前跟随 ${escapeHtml(shortModel(globalModelName()))}`} · 只影响当前内置助手或扮演角色的下一次运行</p>`;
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
    hooks.updateRoleMenuMeta();
    hooks.renderRoleSettings();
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
      tab === "providers" ? "密钥只保存在本机数据目录，不回传页面。" : "只影响对应内置助手或扮演角色调用，不改角色卡。";
  }
  if (tab === "providers") renderProviders();
}
export { globalModelName, roleProfile, modelInfo, shortModel, formatContext, effortLabel, roleDisplayName, renderModelSeat, openModelMenu, closeModelMenu, modelMenuHeader, modelGroups, fuzzyScore, modelMatches, renderModelList, renderEffortList, renderModelMenu, saveModelSeat, reasoningOptionsFor, providerProtocolLabel, providerModelPrefix, providerCardHtml, renderProviders, applyProviderPreset, providerModelRowHtml, renderProviderModels, syncProviderInputs, editProvider, readProviderModelRows, structSyncProviderModels, collectProviderDraft, saveProvider, probeProvider, deleteProvider, setModelSettingsTab, PROVIDER_PROTOCOL_LABELS };