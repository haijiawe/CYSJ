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

export function initAgentModels(next: { state: ModelsState; hooks: ModelsHooks }) {
  state = next.state;
  hooks = next.hooks;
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
      <p class="model-menu-foot">${state.models.length ? `${state.models.length} 个可用模型` : `当前跟随 ${escapeHtml(shortModel(globalModelName()))}`} · 只影响当前内置 Agent 或扮演角色的下一次运行</p>`;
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
const PROVIDER_PROTOCOL_LABELS: Record<string, string> = {
  "openai-compatible": "OpenAI 兼容",
  "text-completion": "Text Completion",
  anthropic: "Anthropic",
  gemini: "Gemini",
};

type ProviderPreset = {
  id: string;
  name: string;
  note: string;
  protocol: string;
  base_url: string;
  models: ProviderModelDraft[];
};

/** 常用平台模板：只预填协议、地址和起步模型，密钥由用户自己填。 */
const PROVIDER_PRESETS: ProviderPreset[] = [
  {
    id: "deepseek",
    name: "DeepSeek",
    note: "api.deepseek.com",
    protocol: "openai-compatible",
    base_url: "https://api.deepseek.com/v1",
    models: [
      { id: "deepseek-chat", display_name: "DeepSeek Chat", context_length: 131072, tool_call: true, reasoning: false, reasoning_levels: [] },
      { id: "deepseek-reasoner", display_name: "DeepSeek Reasoner", context_length: 131072, tool_call: true, reasoning: false, reasoning_levels: [] },
    ],
  },
  {
    id: "openai",
    name: "OpenAI",
    note: "api.openai.com",
    protocol: "openai-compatible",
    base_url: "https://api.openai.com/v1",
    models: [
      { id: "gpt-4o-mini", display_name: "GPT-4o mini", context_length: 128000, tool_call: true, reasoning: false, reasoning_levels: [] },
      { id: "gpt-4.1", display_name: "GPT-4.1", context_length: 1047576, tool_call: true, reasoning: false, reasoning_levels: [] },
      { id: "o4-mini", display_name: "o4-mini", context_length: 200000, tool_call: true, reasoning: true, reasoning_levels: ["low", "medium", "high"] },
    ],
  },
  {
    id: "claude",
    name: "Anthropic Claude",
    note: "api.anthropic.com",
    protocol: "anthropic",
    base_url: "https://api.anthropic.com/v1",
    models: [
      { id: "claude-sonnet-4-5", display_name: "Claude Sonnet 4.5", context_length: 200000, tool_call: true, reasoning: true, reasoning_levels: ["low", "medium", "high"] },
    ],
  },
  {
    id: "gemini",
    name: "Google Gemini",
    note: "generativelanguage.googleapis.com",
    protocol: "gemini",
    base_url: "https://generativelanguage.googleapis.com/v1beta",
    models: [
      { id: "gemini-2.5-flash", display_name: "Gemini 2.5 Flash", context_length: 1048576, tool_call: true, reasoning: true, reasoning_levels: ["low", "medium", "high"] },
      { id: "gemini-2.5-pro", display_name: "Gemini 2.5 Pro", context_length: 1048576, tool_call: true, reasoning: true, reasoning_levels: ["low", "medium", "high"] },
    ],
  },
  {
    id: "moonshot",
    name: "Moonshot Kimi",
    note: "api.moonshot.cn",
    protocol: "openai-compatible",
    base_url: "https://api.moonshot.cn/v1",
    models: [
      { id: "moonshot-v1-8k", display_name: "Moonshot 8K", context_length: 8192, tool_call: true, reasoning: false, reasoning_levels: [] },
      { id: "moonshot-v1-32k", display_name: "Moonshot 32K", context_length: 32768, tool_call: true, reasoning: false, reasoning_levels: [] },
      { id: "moonshot-v1-128k", display_name: "Moonshot 128K", context_length: 131072, tool_call: true, reasoning: false, reasoning_levels: [] },
    ],
  },
  {
    id: "siliconflow",
    name: "硅基流动 SiliconFlow",
    note: "api.siliconflow.cn",
    protocol: "openai-compatible",
    base_url: "https://api.siliconflow.cn/v1",
    models: [
      { id: "deepseek-ai/DeepSeek-V3", display_name: "DeepSeek V3", context_length: 65536, tool_call: true, reasoning: false, reasoning_levels: [] },
    ],
  },
  {
    id: "openrouter",
    name: "OpenRouter",
    note: "openrouter.ai",
    protocol: "openai-compatible",
    base_url: "https://openrouter.ai/api/v1",
    models: [
      { id: "openai/gpt-4o-mini", display_name: "GPT-4o mini", context_length: 128000, tool_call: true, reasoning: false, reasoning_levels: [] },
    ],
  },
  {
    id: "dashscope",
    name: "阿里云百炼",
    note: "dashscope.aliyuncs.com",
    protocol: "openai-compatible",
    base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1",
    models: [
      { id: "qwen-plus", display_name: "通义千问 Plus", context_length: 131072, tool_call: true, reasoning: false, reasoning_levels: [] },
      { id: "qwen-max", display_name: "通义千问 Max", context_length: 32768, tool_call: true, reasoning: false, reasoning_levels: [] },
    ],
  },
  {
    id: "zhipu",
    name: "智谱 BigModel",
    note: "open.bigmodel.cn",
    protocol: "openai-compatible",
    base_url: "https://open.bigmodel.cn/api/paas/v4",
    models: [
      { id: "glm-4-plus", display_name: "GLM-4 Plus", context_length: 128000, tool_call: true, reasoning: false, reasoning_levels: [] },
      { id: "glm-4-flash", display_name: "GLM-4 Flash", context_length: 128000, tool_call: true, reasoning: false, reasoning_levels: [] },
    ],
  },
  {
    id: "volcengine",
    name: "火山方舟",
    note: "ark.cn-beijing.volces.com",
    protocol: "openai-compatible",
    base_url: "https://ark.cn-beijing.volces.com/api/v3",
    models: [],
  },
  {
    id: "ollama",
    name: "Ollama 本地",
    note: "127.0.0.1:11434",
    protocol: "openai-compatible",
    base_url: "http://127.0.0.1:11434/v1",
    models: [],
  },
];

function providerPresetButtonsHtml(selected = "") {
  return PROVIDER_PRESETS.map((preset) => `<button class="provider-preset${preset.id === selected ? " is-on" : ""}" type="button" data-provider-preset="${escapeHtml(preset.id)}" title="${escapeHtml(preset.base_url)}">
    <b>${escapeHtml(preset.name)}</b>
    <small>${escapeHtml(preset.note)}</small>
  </button>`).join("");
}

function matchedProviderPreset(draft: ProviderDraft | null) {
  if (!draft) return null;
  const base = String(draft.base_url || "").trim().replace(/\/+$/, "").toLowerCase();
  const name = String(draft.name || "").trim().toLowerCase();
  return (
    PROVIDER_PRESETS.find(
      (preset) =>
        preset.base_url.replace(/\/+$/, "").toLowerCase() === base ||
        preset.name.toLowerCase() === name,
    ) || null
  );
}

/** 把常用平台模板填进新建表单；已存在的 id 自动加序号，保留同一平台多账号。 */
function applyProviderPreset(presetId: string) {
  const preset = PROVIDER_PRESETS.find((item) => item.id === presetId);
  if (!preset) return;
  const existing = new Set((state.providers?.providers || []).map((item) => item.id));
  let providerId = preset.id;
  let suffix = 2;
  while (existing.has(providerId)) {
    providerId = `${preset.id}-${suffix}`;
    suffix += 1;
  }
  state.providerError = "";
  state.providerDeleteArmed = "";
  state.providerEditing = {
    id: null,
    builtin: false,
    name: preset.name,
    protocol: preset.protocol,
    base_url: preset.base_url,
    has_key: false,
    models: preset.models.map((model) => ({
      ...model,
      reasoning_levels: [...(model.reasoning_levels || [])],
    })),
  };
  syncProviderInputs();
  if (el.providerId) el.providerId.value = providerId;
  renderProviders();
  el.providerKey?.focus();
}

function providerProtocolLabel(protocol: string) {
  return PROVIDER_PROTOCOL_LABELS[protocol] || protocol || "内置";
}

function providerModelPrefix(providerId: string) {
  return providerId ? `${providerId}/` : "";
}

function providerCardHtml(provider: ProviderView) {
  const key = provider.has_key
    ? `<span class="provider-state is-ok">密钥已存</span>`
    : `<span class="provider-state is-warn">缺密钥</span>`;
  return `<article class="provider-card" role="listitem" data-provider-card="${escapeHtml(provider.id)}">
    <div class="provider-card-main">
      <div class="provider-card-title">
        <b>${escapeHtml(provider.name)}</b>
        <span class="provider-protocol">${escapeHtml(providerProtocolLabel(provider.protocol))}</span>
        ${key}
      </div>
      <p class="provider-card-meta"><span>${escapeHtml(`${provider.id}/…`)}</span><span>${provider.model_count} 个模型</span></p>
      <p class="provider-card-base">${escapeHtml(provider.base_url || "未填 Base URL")}</p>
    </div>
    <button class="btn small" type="button" data-provider-edit="${escapeHtml(provider.id)}">编辑</button>
  </article>`;
}

function renderProviders() {
  if (!el.modelProviderList) return;
  const data = state.providers;
  if (!data) {
    el.modelProviderList.innerHTML = `<p class="provider-empty">没有读到服务商列表。服务端可能还是旧版本。</p>`;
    if (el.modelProviderAdd) el.modelProviderAdd.hidden = true;
    return;
  }
  if (el.modelProviderAdd) el.modelProviderAdd.hidden = Boolean(state.providerEditing);
  const custom = data.providers;
  el.modelProviderList.innerHTML = custom.length
    ? custom.map((item) => providerCardHtml(item)).join("")
    : `<div class="provider-empty-wrap">
        <p class="provider-empty">还没有添加平台服务商。选一个常用平台填入 API Key 就能接入，也可以点下面“添加服务商”自定义。</p>
        <div class="provider-preset-grid provider-preset-grid-empty" role="group" aria-label="常用模型平台">${providerPresetButtonsHtml()}</div>
      </div>`;
  if (el.providerEditor) el.providerEditor.hidden = !state.providerEditing;
  const presetWrap = document.getElementById("providerPresets");
  const presetGrid = document.getElementById("providerPresetGrid");
  const editingNew = Boolean(state.providerEditing && !state.providerEditing.id);
  if (presetWrap) presetWrap.hidden = !editingNew;
  if (presetGrid) {
    const active = matchedProviderPreset(state.providerEditing);
    presetGrid.innerHTML = editingNew ? providerPresetButtonsHtml(active?.id || "") : "";
  }
  if (state.providerEditing) {
    const active = matchedProviderPreset(state.providerEditing);
    if (el.providerEditorTitle) el.providerEditorTitle.textContent = state.providerEditing.id ? "编辑服务商" : active ? `添加 ${active.name}` : "添加服务商";
    if (el.providerEditorSub) {
      el.providerEditorSub.textContent = state.providerEditing.id
        ? "修改名称、地址、密钥和模型；密钥留空表示不修改"
        : active
          ? `已套用 ${active.name} 模板：填入 API Key 后保存，也可以点“探测模型”拉取账号下的最新模型`
          : "自定义 OpenAI 兼容、Anthropic 或 Gemini 端点";
    }
    if (el.providerEditorBadge) {
      el.providerEditorBadge.textContent = state.providerEditing.id ? state.providerEditing.id : active ? active.id : "新建";
      el.providerEditorBadge.classList.toggle("is-warn", !state.providerEditing.has_key);
    }
    if (el.providerDelete) el.providerDelete.hidden = !state.providerEditing.id || state.providerEditing.builtin;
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

function editProvider(provider: ProviderView | null) {
  state.providerError = "";
  state.providerDeleteArmed = "";
  state.providerEditing = provider
    ? {
        id: provider.id,
        builtin: provider.builtin,
        name: provider.name,
        protocol: provider.protocol || "openai-compatible",
        base_url: provider.base_url,
        has_key: provider.has_key,
        models: provider.models.map((model) => ({ ...model })),
      }
    : {
        id: null,
        builtin: false,
        name: "",
        protocol: "openai-compatible",
        base_url: "",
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
    await hooks.refreshRoleSettings();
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
    await hooks.refreshRoleSettings();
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
      tab === "providers" ? "密钥只保存在本机数据目录，不回传页面。" : "只影响对应内置 Agent 或扮演角色调用，不改角色卡。";
  }
  if (tab === "providers") renderProviders();
}
export { globalModelName, roleProfile, modelInfo, shortModel, formatContext, effortLabel, roleDisplayName, renderModelSeat, openModelMenu, closeModelMenu, modelMenuHeader, modelGroups, fuzzyScore, modelMatches, renderModelList, renderEffortList, renderModelMenu, saveModelSeat, reasoningOptionsFor, providerProtocolLabel, providerModelPrefix, providerCardHtml, renderProviders, applyProviderPreset, providerModelRowHtml, renderProviderModels, syncProviderInputs, editProvider, readProviderModelRows, structSyncProviderModels, collectProviderDraft, saveProvider, probeProvider, deleteProvider, setModelSettingsTab, PROVIDER_PROTOCOL_LABELS };