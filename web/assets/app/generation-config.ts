import { EVENTS } from "../events.ts";
// 工作台 · 生成配置：模型、采样参数、提示词顺序与自定义提示词
import { escapeAttr, escapeHtml, html, getJSON, postJSON, providerDisplayName, toast, trustedHtml } from "./api.ts";
import { state } from "./state.ts";
import { $, $$ } from "./dom.ts";
import { effective, userDisplayName } from "./format.ts";
import { formatLogitBias, numberOrNull, templateToInput } from "./setting-codec.ts";
import { setDisabledState } from "./memory.ts";
import type { ChatMessage, ContextInfo, CustomPromptEntry, UsageSummary } from "./types.ts";

export const SAMPLING_OVERRIDE_KEYS = [
  "temperature",
  "top_p",
  "top_k",
  "min_p",
  "repetition_penalty",
  "dynatemp_range",
  "dynatemp_exponent",
  "max_tokens",
  "frequency_penalty",
  "presence_penalty",
  "reasoning_effort",
  "logit_bias",
];

import { loadUsage, usageLabel, renderUsageChip, renderUsageBody, setUsagePopover, bindUsagePopover as bindUsagePopoverImpl } from "./generation-usage.ts";
export { usageLabel, renderUsageChip, renderUsageBody, setUsagePopover };
export async function refreshUsage() {
  await loadUsage();
  renderPreset();
}
export function bindUsagePopover() {
  bindUsagePopoverImpl(() => {
    refreshUsage().catch((err: unknown) => console.warn("刷新用量失败", err));
  });
}
export function hasSamplingOverrides() {
  return SAMPLING_OVERRIDE_KEYS.some(
    (key: string) => state.chatSettings?.[key] !== null && state.chatSettings?.[key] !== undefined,
  );
}

export const FALLBACK_PROMPT_ORDER = [
  "system",
  "world_before",
  "persona",
  "character_description",
  "character_personality",
  "scenario",
  "world_after",
  "world_an_top",
  "author_note",
  "world_an_bottom",
  "examples_before",
  "examples",
  "examples_after",
  "memory",
  "chat_history",
  "post_history",
];

export const FALLBACK_PROMPT_LABELS: Record<string, string> = {
  system: "主指令",
  world_before: "世界书 before",
  persona: "Persona",
  character_description: "角色描述",
  character_personality: "角色人格",
  scenario: "场景",
  world_after: "世界书 after",
  world_an_top: "世界书 ANTop",
  author_note: "作者注",
  world_an_bottom: "世界书 ANBottom",
  examples_before: "对话示例 before",
  examples: "对话示例",
  examples_after: "对话示例 after",
  memory: "记忆摘要",
  chat_history: "聊天历史",
  post_history: "后置指令",
};

export function promptSections() {
  const configured = state.globalSettings?.prompt_sections;
  if (Array.isArray(configured) && configured.length) {
    return configured
      .filter((item) => item && item.id)
      .map((item) => ({ id: item.id, label: item.label || item.id }));
  }
  return FALLBACK_PROMPT_ORDER.map((id: string) => ({ id, label: FALLBACK_PROMPT_LABELS[id] }));
}

export function promptSectionLabel(id: string) {
  return promptSections().find((item) => item.id === id)?.label || id;
}

export function defaultPromptOrder() {
  const serverOrder = state.globalSettings?.prompt_order;
  return Array.isArray(serverOrder) && serverOrder.length
    ? serverOrder.slice()
    : FALLBACK_PROMPT_ORDER.slice();
}

export function currentPromptOrder() {
  if (Array.isArray(state.promptOrderDraft)) return state.promptOrderDraft.slice();
  const chatOrder = state.chatSettings?.prompt_order;
  if (Array.isArray(chatOrder) && chatOrder.length) return chatOrder.slice();
  return defaultPromptOrder();
}

export function defaultInstruct() {
  const configured = state.globalSettings?.instruct;
  if (configured && typeof configured === "object") return configured;
  return {
    enabled: false,
    system_prefix: "",
    system_suffix: "",
    user_prefix: "",
    user_suffix: "",
    assistant_prefix: "",
    assistant_suffix: "",
  };
}

export function setInputValue(id: string, value: unknown) {
  const el = $(`#${id}`) as HTMLInputElement | HTMLTextAreaElement | null;
  if (!el) return;
  if (typeof value === "number" && Number.isFinite(value)) {
    el.value = Number(value.toFixed(4)).toString();
    return;
  }
  el.value = value == null ? "" : String(value);
}

export function renderPromptOrder() {
  const list = $("#promptOrderList");
  if (!list) return;
  const order = currentPromptOrder();
  const sections = promptSections();
  const available = sections.filter((item) => !order.includes(item.id));
  const enabled = !!state.character && !!state.chatId;

  list.innerHTML = html`${order.length
    ? order.map(
          (id: string, index: number) => html`
        <div class="prompt-order-row" data-section="${id}">
          <span class="prompt-order-pos">${index + 1}</span>
          <span class="prompt-order-name">${promptSectionLabel(id)}</span>
          <span class="prompt-order-code">${id}</span>
          <span class="prompt-order-controls">
            <button type="button" data-order-action="up" aria-label="上移" ${index === 0 ? "disabled" : ""}>↑</button>
            <button type="button" data-order-action="down" aria-label="下移" ${index === order.length - 1 ? "disabled" : ""}>↓</button>
            <button type="button" class="danger" data-order-action="remove" aria-label="移除" ${order.length === 1 ? "disabled" : ""}>×</button>
          </span>
        </div>`
        )
    : html`<div class="field-text dim">未启用任何区块；请至少加入一个。</div>`}`;
  if (!enabled) $$<HTMLButtonElement>("button", list).forEach((button) => { button.disabled = true; });

  const select = $("#promptAddSelect") as HTMLSelectElement | null;
  const addBtn = $("#promptAddBtn") as HTMLButtonElement | null;
  if (select) {
    select.innerHTML = html`${available.length
      ? available.map(
            (item) => html`<option value="${item.id}">${item.label}</option>`
          )
      : html`<option value="">全部区块都已加入</option>`}`;
    select.disabled = !enabled || !available.length;
  }
  if (addBtn) addBtn.disabled = !enabled || !available.length;
  const reset = $("#promptResetBtn");
  if (reset) reset.disabled = !enabled;

  const badge = $("#promptOrderBadge");
  if (badge) {
    const saved = Array.isArray(state.chatSettings?.prompt_order)
      ? state.chatSettings.prompt_order
      : defaultPromptOrder();
    const dirty = JSON.stringify(order) !== JSON.stringify(saved);
    badge.textContent = dirty ? "待保存" : "会话级";
    badge.classList.toggle("on", dirty);
  }
}

export function movePromptSection(id: string, delta: number) {
  const order = currentPromptOrder();
  const from = order.indexOf(id);
  const to = from + delta;
  if (from < 0 || to < 0 || to >= order.length) return;
  [order[from], order[to]] = [order[to], order[from]];
  state.promptOrderDraft = order;
  renderPromptOrder();
}

export function removePromptSection(id: string) {
  const order = currentPromptOrder();
  if (order.length <= 1) return;
  state.promptOrderDraft = order.filter((item) => item !== id);
  renderPromptOrder();
}

export function addPromptSection() {
  const select = $("#promptAddSelect");
  const id = select?.value;
  if (!id) return;
  const order = currentPromptOrder();
  if (order.includes(id)) return;
  order.push(id);
  state.promptOrderDraft = order;
  renderPromptOrder();
}

export function resetPromptOrder() {
  state.promptOrderDraft = defaultPromptOrder();
  renderPromptOrder();
}

export function currentCustomPrompts(): CustomPromptEntry[] {
  if (Array.isArray(state.customPromptDraft)) return state.customPromptDraft.map((item) => ({ ...item }));
  return Array.isArray(state.chatSettings?.custom_prompts)
    ? state.chatSettings.custom_prompts.map((item) => ({ ...item }))
    : [];
}

export function customPromptRow(prompt: CustomPromptEntry, index: number, total: number) {
  const sections = promptSections()
    .map((item) => `<option value="${escapeAttr(item.id)}"${item.id === prompt.section ? " selected" : ""}>${escapeHtml(item.label)}</option>`)
    .join("");
  const roles = ([["system", "system"], ["user", "user"], ["assistant", "assistant"]] as Array<[string, string]>)
    .map(([id, label]) => `<option value="${id}"${prompt.role === id ? " selected" : ""}>${label}</option>`)
    .join("");
  const depth = prompt.depth === null || prompt.depth === undefined ? "" : String(prompt.depth);
  return `<div class="custom-prompt-item" data-custom-id="${escapeAttr(prompt.id || `custom-${index}`)}">
        <div class="custom-prompt-head">
          <input class="field-input custom-prompt-name" data-custom-field="name" maxlength="80" placeholder="条目名" value="${escapeAttr(prompt.name || "")}">
          <select class="field-input" data-custom-field="role" aria-label="提示词角色">${roles}</select>
          <select class="field-input" data-custom-field="section" aria-label="插入区块">${sections}</select>
          <select class="field-input" data-custom-field="position" aria-label="插入位置">
            <option value="before"${prompt.position === "before" ? " selected" : ""}>区块前</option>
            <option value="after"${prompt.position !== "before" ? " selected" : ""}>区块后</option>
          </select>
          <input class="field-input custom-prompt-depth" data-custom-field="depth" type="number" min="0" max="1000" step="1" placeholder="深度" value="${escapeAttr(depth)}" title="填了深度就注入最近消息，不再按区块插入">
          <label class="check-inline"><input type="checkbox" data-custom-field="enabled"${prompt.enabled !== false ? " checked" : ""}>启用</label>
          <span class="custom-prompt-controls">
            <button type="button" data-custom-move="-1" aria-label="上移" ${index === 0 ? "disabled" : ""}>↑</button>
            <button type="button" data-custom-move="1" aria-label="下移" ${index === total - 1 ? "disabled" : ""}>↓</button>
            <button type="button" class="danger" data-custom-remove aria-label="移除">×</button>
          </span>
        </div>
        <textarea class="field-input custom-prompt-content" data-custom-field="content" rows="3" maxlength="4000" placeholder="提示词内容，支持 {{char}} / {{user}} / {{time}} 等宏">${escapeHtml(prompt.content || "")}</textarea>
      </div>`;
}

export function renderCustomPrompts() {
  const list = $("#customPromptList");
  if (!list) return;
  const prompts = currentCustomPrompts();
  list.innerHTML = html`${prompts.length
    ? prompts.map((prompt, index) => trustedHtml(customPromptRow(prompt, index, prompts.length)))
    : html`<div class="field-text dim">没有自定义条目。添加后会出现在 Prompt Manager 对应区块，或按深度注入历史。</div>`}`;
  const enabled = !!state.character && !!state.chatId;
  if (!enabled) $$<HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement | HTMLButtonElement>("input, select, textarea, button", list).forEach((el) => { el.disabled = true; });
  const addBtn = $("#customPromptAddBtn");
  if (addBtn) addBtn.disabled = !enabled;
  const badge = $("#customPromptBadge");
  if (badge) {
    const saved = Array.isArray(state.chatSettings?.custom_prompts) ? state.chatSettings.custom_prompts : [];
    badge.textContent = JSON.stringify(prompts) !== JSON.stringify(saved) ? "待保存" : "会话级";
    badge.classList.toggle("on", JSON.stringify(prompts) !== JSON.stringify(saved));
  }
}

export function collectCustomPromptsFromDom() {
  const list = $("#customPromptList");
  if (!list) return currentCustomPrompts();
  return $$(".custom-prompt-item", list).map((row, index) => {
    const el = row as HTMLElement;
    return {
      id: el.dataset.customId || `custom-${index}`,
      name: el.querySelector<HTMLInputElement>('[data-custom-field="name"]')?.value.trim() || `自定义 ${index + 1}`,
      content: el.querySelector<HTMLTextAreaElement>('[data-custom-field="content"]')?.value || "",
      role: el.querySelector<HTMLSelectElement>('[data-custom-field="role"]')?.value || "system",
      section: el.querySelector<HTMLSelectElement>('[data-custom-field="section"]')?.value || "system",
      position: el.querySelector<HTMLSelectElement>('[data-custom-field="position"]')?.value || "after",
      order: index,
      depth: numberOrNull(el.querySelector<HTMLInputElement>('[data-custom-field="depth"]')?.value || ""),
      enabled: !!el.querySelector<HTMLInputElement>('[data-custom-field="enabled"]')?.checked,
    };
  });
}

export function addCustomPrompt() {
  const prompts = collectCustomPromptsFromDom();
  prompts.push({
    id: `custom-${Date.now()}`,
    name: `自定义 ${prompts.length + 1}`,
    content: "",
    role: "system",
    section: "system",
    position: "after",
    order: prompts.length,
    depth: null,
    enabled: true,
  });
  state.customPromptDraft = prompts;
  renderCustomPrompts();
}

export function removeCustomPrompt(id: string) {
  state.customPromptDraft = collectCustomPromptsFromDom().filter((item) => item.id !== id);
  renderCustomPrompts();
}

export function moveCustomPrompt(id: string, delta: number) {
  const prompts = collectCustomPromptsFromDom();
  const from = prompts.findIndex((item) => item.id === id);
  const to = from + delta;
  if (from < 0 || to < 0 || to >= prompts.length) return;
  [prompts[from], prompts[to]] = [prompts[to], prompts[from]];
  state.customPromptDraft = prompts;
  renderCustomPrompts();
}

/** 把 `/api/server` 回传的 embedding 来源翻译成用户能看懂的一句话。 */
function embeddingSummary(): string {
  const provider = state.server?.embedding_provider || "";
  if (provider === "openai") {
    return `远程向量模型 ${state.server?.embedding_model || "—"}`;
  }
  if (provider === "hash") {
    return "本地哈希（仅词形相似，非真实语义）";
  }
  return "未启用";
}

export function renderPreset() {
  renderUsageChip();
  bindUsagePopover();
  const defaults = state.globalSettings || {};
  const chat = state.chatSettings || {};
  const modelRows = $("#modelRows");
  if (modelRows) {
    modelRows.innerHTML = html`
        <div class="model-row"><span>模型商</span><span>${providerDisplayName(defaults.provider, defaults.api_base)}</span></div>
        <div class="model-row"><span>接口协议</span><span>OpenAI 兼容</span></div>
        <div class="model-row"><span>模型</span><span class="model-name">${defaults.model || "—"}</span></div>
        <div class="model-row"><span>API</span><span>${defaults.api_base || "—"}</span></div>
        <div class="model-row"><span>上下文</span><span>${defaults.max_context ?? "—"}</span></div>
        <div class="model-row"><span>回复预留</span><span>${defaults.reserved_tokens ?? "—"}</span></div>
        <div class="model-row"><span>Token 计数</span><span>${defaults.tokenizer || "—"}${defaults.tokenizer_exact ? " · 精确" : " · 估算"}</span></div>
        <div class="model-row"><span>语义召回</span><span>${embeddingSummary()} <button class="ghost-btn" id="rebuildVectorsBtn" type="button">重建全部会话索引</button></span></div>
        <div class="model-row"><span>统计日 Token</span><span>${usageLabel()}</span></div>`;
  }
  const rebuildVectorsBtn = $("#rebuildVectorsBtn") as HTMLButtonElement | null;
  if (rebuildVectorsBtn) {
    rebuildVectorsBtn.onclick = async () => {
      if (!confirm("将按当前嵌入模型重建所有单聊和群聊的向量索引，会话较多时需要一会儿，继续吗？")) return;
      rebuildVectorsBtn.disabled = true;
      const original = rebuildVectorsBtn.textContent || "重建全部会话索引";
      rebuildVectorsBtn.textContent = "正在重建…";
      try {
        const result = await postJSON<{ chats?: number; groups?: number; entries?: number; skipped?: number; failed?: string[] }>(
          "api/memory/vectors/reindex",
          {},
        );
        const failed = Array.isArray(result?.failed) ? result.failed : [];
        toast(
          `向量索引已重建：单聊 ${result?.chats ?? 0} 个、群聊 ${result?.groups ?? 0} 个、共 ${result?.entries ?? 0} 条${result?.skipped ? `，跳过 ${result.skipped} 个空会话` : ""}${failed.length ? `；${failed.length} 个失败：${failed[0]}` : ""}`,
          failed.length > 0,
        );
      } catch (err: unknown) {
        toast(`重建向量索引失败：${err instanceof Error ? err.message : String(err)}`, true);
      } finally {
        rebuildVectorsBtn.disabled = false;
        rebuildVectorsBtn.textContent = original;
      }
    };
  }
  const badge = $("#modelBadge");
  if (badge) badge.textContent = state.server?.model === defaults.model ? "同源" : "已连接";

  setInputValue("setTemperature", effective("temperature"));
  setInputValue("setTopP", effective("top_p"));
  setInputValue("setTopK", effective("top_k"));
  setInputValue("setMinP", effective("min_p"));
  setInputValue("setRepPenalty", effective("repetition_penalty"));
  setInputValue("setDynatemp", effective("dynatemp_range"));
  setInputValue("setDynatempExp", effective("dynatemp_exponent"));
  const effort = $("#setReasoningEffort");
  if (effort) effort.value = String(chat.reasoning_effort || "");
  const bias = $("#setLogitBias");
  if (bias) bias.value = formatLogitBias(chat.logit_bias);
  setInputValue("setMaxTokens", effective("max_tokens"));
  setInputValue("setFrequency", effective("frequency_penalty"));
  setInputValue("setPresence", effective("presence_penalty"));
  const followSampling = $("#setSamplingFollowPreset");
  if (followSampling) followSampling.checked = !hasSamplingOverrides();
  setInputValue("setAuthorDepth", effective("author_note_depth"));
  setInputValue("setAuthorNoteInterval", chat.author_note_interval ?? 1);
  const notePosition = $("#setAuthorNotePosition");
  if (notePosition) notePosition.value = String(chat.author_note_position ?? 0);
  const noteRole = $("#setAuthorNoteRole");
  if (noteRole) noteRole.value = String(chat.author_note_role ?? 0);
  setInputValue("setScenarioOverride", chat.scenario_override ?? "");
  setInputValue("setSystemPromptOverride", chat.system_prompt_override ?? "");
  setInputValue("setChatWorldId", chat.world_id ?? "");
  setInputValue("setUserName", (() => {
    const current = userDisplayName();
    return current === "你" ? "" : current;
  })());
  setInputValue("setPersona", chat.persona_description || "");
  const personaSelect = $("#setPersonaSelect");
  if (personaSelect) {
    const current = String(chat.persona_id || "");
    personaSelect.innerHTML = html`<option value="">使用会话手填</option>${(state.personas || []).map(
      (persona) => html`<option value="${persona.id}"${persona.id === current ? " selected" : ""}>${persona.name}</option>`,
    )}`;
    personaSelect.value = current;
  }
  setInputValue("setAuthorNote", chat.author_note ?? "");
  const instruct = { ...defaultInstruct(), ...(chat.instruct || {}) };
  setInputValue("setInstructSystemPrefix", templateToInput(instruct.system_prefix));
  setInputValue("setInstructSystemSuffix", templateToInput(instruct.system_suffix));
  setInputValue("setInstructUserPrefix", templateToInput(instruct.user_prefix));
  setInputValue("setInstructUserSuffix", templateToInput(instruct.user_suffix));
  setInputValue("setInstructAssistantPrefix", templateToInput(instruct.assistant_prefix));
  setInputValue("setInstructAssistantSuffix", templateToInput(instruct.assistant_suffix));
  const instructEnabled = $("#setInstructEnabled");
  if (instructEnabled) instructEnabled.checked = !!instruct.enabled;
  setDisabledState();
  renderPromptOrder();
  renderCustomPrompts();
}

