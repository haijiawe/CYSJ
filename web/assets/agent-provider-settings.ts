// 模型座位 · 服务商模板、卡片、编辑表单、探测与删除。
import { el } from "./agent-shell.ts";
import { deleteJSON, errorMessage, escapeHtml, html, postJSON, putJSON, toast } from "./shared.ts";
import type { ProviderDraft, ProviderModelDraft, ProviderView } from "./agent-shell.ts";

type ProviderState = {
  providers: import("./agent-shell.ts").ProviderListResponse | null;
  providerEditing: ProviderDraft | null;
  providerBusy: boolean;
  providerProbeBusy: boolean;
  providerError: string;
  providerDeleteArmed: string;
};

type ProviderHooks = {
  refreshRoleSettings: () => Promise<void>;
};

let state: ProviderState;
let hooks: ProviderHooks = { refreshRoleSettings: async () => {} };

export function initAgentProviders(next: { state: ProviderState; hooks: ProviderHooks }) {
  state = next.state;
  hooks = next.hooks;
}
export const PROVIDER_PROTOCOL_LABELS: Record<string, string> = {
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
  return html`${PROVIDER_PRESETS.map((preset) => html`<button class="provider-preset${preset.id === selected ? " is-on" : ""}" type="button" data-provider-preset="${preset.id}" title="${preset.base_url}">
    <b>${preset.name}</b>
    <small>${preset.note}</small>
  </button>`)}`;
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
export function applyProviderPreset(presetId: string) {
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

export function providerProtocolLabel(protocol: string) {
  return PROVIDER_PROTOCOL_LABELS[protocol] || protocol || "内置";
}

export function providerModelPrefix(providerId: string) {
  return providerId ? `${providerId}/` : "";
}

export function providerCardHtml(provider: ProviderView) {
  const key = provider.has_key
    ? html`<span class="provider-state is-ok">密钥已存</span>`
    : html`<span class="provider-state is-warn">缺密钥</span>`;
  return html`<article class="provider-card" role="listitem" data-provider-card="${provider.id}">
    <div class="provider-card-main">
      <div class="provider-card-title">
        <b>${provider.name}</b>
        <span class="provider-protocol">${providerProtocolLabel(provider.protocol)}</span>
        ${key}
      </div>
      <p class="provider-card-meta"><span>${provider.id}/…</span><span>${provider.model_count} 个模型</span></p>
      <p class="provider-card-base">${provider.base_url || "未填 Base URL"}</p>
    </div>
    <button class="btn small" type="button" data-provider-edit="${provider.id}">编辑</button>
  </article>`;
}

export function renderProviders() {
  if (!el.modelProviderList) return;
  const data = state.providers;
  if (!data) {
    el.modelProviderList.innerHTML = html`<p class="provider-empty">没有读到服务商列表。服务端可能还是旧版本。</p>`;
    if (el.modelProviderAdd) el.modelProviderAdd.hidden = true;
    return;
  }
  if (el.modelProviderAdd) el.modelProviderAdd.hidden = Boolean(state.providerEditing);
  const custom = data.providers;
  el.modelProviderList.innerHTML = custom.length
    ? html`${custom.map((item) => providerCardHtml(item))}`
    : html`<div class="provider-empty-wrap">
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

export function providerModelRowHtml(model: ProviderModelDraft, index: number) {
  const levels = (model.reasoning_levels || []).join(", ");
  return html`<div class="provider-model-row" data-provider-model-row="${index}">
    <input data-provider-model-field="id" value="${model.id}" placeholder="模型 id" autocomplete="off" spellcheck="false" aria-label="模型 id">
    <input data-provider-model-field="display_name" value="${model.display_name || ""}" placeholder="显示名" autocomplete="off" spellcheck="false" aria-label="显示名">
    <input data-provider-model-field="context_length" value="${model.context_length ? String(model.context_length) : ""}" placeholder="上下文" inputmode="numeric" aria-label="上下文">
    <input data-provider-model-field="reasoning_levels" value="${levels}" placeholder="思考档位 low, high" autocomplete="off" spellcheck="false" aria-label="思考档位">
    <label class="provider-model-tool"><input data-provider-model-field="tool_call" type="checkbox"${model.tool_call ? " checked" : ""}> 工具</label>
    <button class="provider-model-remove" type="button" data-provider-model-remove="${index}" aria-label="移除模型">×</button>
  </div>`;
}

export function renderProviderModels() {
  if (!el.providerModels || !state.providerEditing) return;
  const models = state.providerEditing.models;
  el.providerModels.innerHTML = models.length
    ? html`${models.map((model, index) => providerModelRowHtml(model, index))}`
    : html`<p class="provider-empty">还没有模型。可以点“探测模型”自动拉，或手动添加。</p>`;
  if (el.providerModelCount) el.providerModelCount.textContent = `${models.length} 个`;
}

export function syncProviderInputs() {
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
    el.providerProtocol.innerHTML = html`${options
      .map((item) => html`<option value="${item}">${providerProtocolLabel(item)}</option>`)}`;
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

export function editProvider(provider: ProviderView | null) {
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

export function readProviderModelRows(): ProviderModelDraft[] {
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

export function structSyncProviderModels() {
  if (!state.providerEditing) return;
  state.providerEditing.models = readProviderModelRows();
}

export function collectProviderDraft(): ProviderDraft {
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

export async function saveProvider() {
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

export async function probeProvider() {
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

export async function deleteProvider() {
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

