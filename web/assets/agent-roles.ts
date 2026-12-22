import { EVENTS } from "./events.ts";
import { errorMessage, escapeHtml, getJSON, html, postJSON, putJSON, toast, trustedHtml } from "./shared.ts";
import { $, BUILTIN_AGENT_ROLE_IDS, el, ROLE_META } from "./agent-shell.ts";
import type { AgentRoleProfile, AgentRoleView } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import {
  closeModelMenu,
  effortLabel,
  formatContext,
  globalModelName,
  modelInfo,
  reasoningOptionsFor,
  renderModelMenu,
  renderModelSeat,
  renderProviders,
  roleDisplayName,
  roleProfile,
  setModelSettingsTab,
  shortModel,
} from "./agent-models.ts";
import type { TeamRunResult } from "./agent-types.ts";
// 角色设置、模型商与事件 Agent：后台面板的「角色」页。

function roleMetaFor(role: string) {
  const fixed = ROLE_META[role];
  if (fixed) return fixed;
  const character = state.agentCharacters.find((item) => item.id === role);
  const name = character?.name || role || "通用助手";
  return { name, avatar: Array.from(name.trim())[0] || "角" };
}

import { createAgentRolePicker } from "./agent-role-picker.ts";
const agentRolePicker = createAgentRolePicker({ roleMetaFor, renderRoleSettings });
const { renderComposerAgentSwitch, renderRolePickerOptions, updateRoleMenuMeta, roleParts, closeRoleMenus, setRole, initRolePickers, collectionInitial } = agentRolePicker;
export { renderComposerAgentSwitch, renderRolePickerOptions, updateRoleMenuMeta, roleParts, closeRoleMenus, setRole, initRolePickers };
function baseRoleViews(): AgentRoleView[] {
  const fromServer = state.roleSettings?.roles || [];
  const visibleIds = BUILTIN_AGENT_ROLE_IDS.filter((id) => !["watch", "event", "team"].includes(id));
  return visibleIds.map((id) => {
    const existing = fromServer.find((item) => item.id === id);
    if (existing) return existing;
    return {
      id,
      name: ROLE_META[id].name,
      global: false,
      model: null,
      reasoning_effort: null,
      max_context: null,
      effective_model: globalModelName(),
      source: id === "agent" ? "global" : "fallback",
    };
  });
}

function characterRoleViews(): AgentRoleView[] {
  const fromServer = state.roleSettings?.roles || [];
  const builtinIds: readonly string[] = BUILTIN_AGENT_ROLE_IDS;
  return state.agentCharacters
    .filter((item) => item.id && !builtinIds.includes(item.id))
    .map((character) => {
      const profile = fromServer.find((item) => item.id === character.id);
      return {
        id: character.id,
        name: character.name || character.id,
        global: false,
        model: profile?.model ?? null,
        reasoning_effort: profile?.reasoning_effort ?? null,
        max_context: profile?.max_context ?? null,
        effective_model: String(profile?.effective_model || profile?.model || globalModelName()),
        source: profile?.source || "fallback",
      };
    });
}

const MANUAL_MODEL_VALUE = "__manual__";

function selectedRoleModelValue() {
  const selected = String(el.roleSettingsModel?.value || "").trim();
  if (selected === MANUAL_MODEL_VALUE) {
    return String(el.roleSettingsModelCustom?.value || "").trim();
  }
  return selected;
}

function roleModelSelectHtml(selected: string) {
  const known = state.models.some((item) => item.id === selected);
  const manual = Boolean(selected) && !known;
  const options = [`<option value=""${selected ? "" : " selected"}>跟随全局 · ${escapeHtml(globalModelName())}</option>`];
  const groups = new Map<string, typeof state.models>();
  for (const item of state.models) {
    const id = String(item.id || "").trim();
    if (!id) continue;
    const slash = id.indexOf("/");
    const provider = slash > 0 ? id.slice(0, slash) : "网关";
    const list = groups.get(provider) || [];
    list.push(item);
    groups.set(provider, list);
  }
  for (const [provider, items] of [...groups.entries()].sort((a, b) => a[0].localeCompare(b[0]))) {
    const rows = items.map((item) => {
      const id = String(item.id || "");
      const context = item.context_length || item.context_window || item.max_input_tokens || 0;
      const name = item.display_name && item.display_name !== id ? `${id} · ${item.display_name}` : id;
      const label = context > 0 ? `${name} · 上下文 ${formatContext(context)}` : name;
      return `<option value="${escapeHtml(id)}"${id === selected ? " selected" : ""}>${escapeHtml(label)}</option>`;
    }).join("");
    options.push(`<optgroup label="${escapeHtml(provider)}">${rows}</optgroup>`);
  }
  const manualLabel = manual ? `手动输入 · ${selected}` : "手动输入模型 ID…";
  options.push(`<option value="${escapeHtml(MANUAL_MODEL_VALUE)}"${manual ? " selected" : ""}>${escapeHtml(manualLabel)}</option>`);
  return options.join("");
}

export function renderRoleSettings() {
  if (!el.roleSettingsDialog) return;
  const workspaces = baseRoleViews();
  const characterRoles = characterRoleViews();
  const availableRoles = [...workspaces, ...characterRoles];
  const preferred = state.roleSettingsTarget || state.role || "agent";
  let role = availableRoles.some((item) => item.id === preferred)
    ? preferred
    : availableRoles.some((item) => item.id === state.role)
      ? state.role
      : "agent";
  state.roleSettingsTarget = role;
  if (el.roleSettingsTarget) {
    el.roleSettingsTarget.innerHTML = html`${availableRoles
      .map((item) => html`<option value="${item.id}">${item.name || item.id}</option>`)}`;
    el.roleSettingsTarget.value = role;
  }
  if (el.modelRoleList) {
    const cardHtml = (item: AgentRoleView) => {
      const effective = String(item.effective_model || globalModelName());
      const followed = !item.model;
      const builtinIds: readonly string[] = BUILTIN_AGENT_ROLE_IDS;
      const builtin = builtinIds.includes(item.id);
      const avatar = builtin
        ? roleMetaFor(item.id).avatar
        : collectionInitial(item.name || item.id);
      return html`<button class="model-role-card${builtin ? " is-builtin" : ""} ${item.id === role ? "is-on" : ""}" type="button"
          data-role-card="${item.id}" aria-pressed="${item.id === role}">
          <span class="model-role-avatar" aria-hidden="true">${avatar}</span>
          <span class="model-role-copy">
            <b>${item.name || item.id}</b>
            <small>${shortModel(effective)} · ${effortLabel(item.reasoning_effort)}</small>
          </span>
          <span class="model-role-state">${followed ? "跟随全局" : "独立"}</span>
        </button>`;
    };
    el.modelRoleList.innerHTML = html`
      <div class="model-role-group-label">内置助手（系统功能，非扮演）</div>
      <div class="model-role-group">${workspaces.map(cardHtml)}</div>
      <div class="model-role-group-label">角色扮演（角色库）</div>
      ${characterRoles.length
        ? html`<div class="model-role-group">${characterRoles.map(cardHtml)}</div>`
        : html`<p class="model-role-empty">角色库暂无扮演角色。</p>`}`;
  }
  const view = roleProfile(role);
  const profile = view || {
    id: role,
    name: roleMetaFor(role).name,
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

  if (el.roleSettingsName) el.roleSettingsName.textContent = roleMetaFor(role).name;
  if (el.roleSettingsSource) {
    el.roleSettingsSource.textContent = followed ? "跟随全局" : "独立配置";
    el.roleSettingsSource.classList.toggle("is-follow", followed);
  }
  if (el.roleSettingsNote) {
    const builtinIds: readonly string[] = BUILTIN_AGENT_ROLE_IDS;
    const kind = builtinIds.includes(role) ? "内置助手" : "扮演角色";
    el.roleSettingsNote.textContent = followed
      ? `没有单独指定模型，当前使用全局的 ${globalModelName()}。`
      : `这个${kind}有独立模型；清空模型即可重新跟随全局。`;
  }
  if (el.roleSettingsFields) {
    el.roleSettingsFields.classList.toggle("is-readonly", state.roleSettingsSaving);
  }
  if (el.roleSettingsModel) {
    el.roleSettingsModel.disabled = state.roleSettingsSaving;
    el.roleSettingsModel.innerHTML = trustedHtml(roleModelSelectHtml(model));
    el.roleSettingsModel.title = modelHintText(effective);
  }
  if (el.roleSettingsModelHint) {
    el.roleSettingsModelHint.textContent = state.modelsError
      ? "模型目录读取失败，可手动输入"
      : state.models.length
        ? `${state.models.length} 个上游模型可选`
        : "上游没有返回模型，可手动输入";
  }
  if (el.roleSettingsModelCustom) {
    el.roleSettingsModelCustom.disabled = state.roleSettingsSaving;
    if (String(el.roleSettingsModel?.value || "") === MANUAL_MODEL_VALUE) {
      el.roleSettingsModelCustom.value = model;
    }
  }
  if (el.roleSettingsModelCustomField) {
    el.roleSettingsModelCustomField.hidden = String(el.roleSettingsModel?.value || "") !== MANUAL_MODEL_VALUE;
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
    el.roleSettingsDetail.innerHTML = html`<b>${effective}</b> · 上下文 ${formatContext(info?.context_length || info?.context_window || info?.max_input_tokens || 0)} · 最大输出 ${formatContext(info?.max_output_tokens || 0)} · ${info?.tool_call ? "支持工具调用" : "未声明工具调用"} · 上下文上限只约束 Agent 轨迹拼接`;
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
      state.settingsTab === "providers" ? "密钥只保存在本机数据目录，不回传页面。" : "只影响对应内置助手或扮演角色调用，不改角色卡。";
  }
  renderModelSeat();
  renderProviders();
}

export function modelHintText(modelId: string) {
  const info = modelInfo(modelId);
  if (!info) return modelId || "留空跟随全局模型";
  return [
    info.display_name && info.display_name !== info.id ? info.display_name : "",
    `上下文 ${formatContext(info.context_length || info.context_window || info.max_input_tokens || 0)}`,
    info.reasoning === false ? "不支持思考强度" : "可调思考强度",
  ].filter(Boolean).join(" · ");
}

export async function refreshRoleSettings() {
  // 角色配置先单独落地：模型列表要走网关卡，网关慢或掉线时不能把座位标题一起拖住。
  const [rolesResult, charactersResult] = await Promise.allSettled([
    getJSON("/api/agent/roles"),
    getJSON("/api/characters"),
  ]);
  if (rolesResult.status === "fulfilled") {
    state.roleSettings = rolesResult.value;
  } else {
    state.roleSettings = null;
    toast(`读取角色设置失败：${errorMessage(rolesResult.reason)}`, true);
  }
  if (charactersResult.status === "fulfilled") {
    const raw = charactersResult.value as unknown;
    const list = Array.isArray(raw)
      ? raw
      : raw && typeof raw === "object" && Array.isArray((raw as { characters?: unknown }).characters)
        ? ((raw as { characters: unknown[] }).characters)
        : [];
    state.agentCharacters = list
      .filter((item): item is { id: string; name?: string } => Boolean(item && typeof item === "object" && String((item as { id?: unknown }).id || "").trim()))
      .map((item) => ({ id: String(item.id).trim(), name: item.name ? String(item.name) : undefined }));
  } else {
    state.agentCharacters = [];
  }
  updateRoleMenuMeta();
  renderModelSeat();
  renderRoleSettings();
  if (el.modelMenu && !el.modelMenu.hidden) renderModelMenu();

  // 目录类信息各自兜底，慢的那个只影响自己的面板。
  await refreshModelCatalog();
}

/** 只刷新模型目录与模型相关设置；打开模型选择列表时可直接重拉上游。 */
export async function refreshModelCatalog() {
  const [models, settings, providers, server] = await Promise.all([
    getJSON("/api/models").then((value) => ({ value, error: "" })).catch((err) => ({ value: null, error: errorMessage(err) })),
    getJSON("/api/settings").catch((err: unknown) => { console.warn("可选数据读取失败，使用空值", err); return null; }),
    getJSON("/api/agent/providers").catch((err: unknown) => { console.warn("可选数据读取失败，使用空值", err); return null; }),
    getJSON("/api/server").catch((err: unknown) => { console.warn("可选数据读取失败，使用空值", err); return null; }),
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
  renderModelSeat();
  renderRoleSettings();
  renderProviders();
  if (el.modelMenu && !el.modelMenu.hidden) renderModelMenu();
}

export function providerLabel(id: string) {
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

export async function loadEventAgents() {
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

export function openEventAgents() {
  if (!el.eventsDialog) return;
  if (el.eventsJson && !el.eventsJson.value.trim()) el.eventsJson.value = "[]";
  el.eventsDialog.showModal();
  void loadEventAgents();
}

export async function saveEventAgents() {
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

export function openRoleSettings(tab: "providers" | "workspaces" = "providers") {
  if (!el.roleSettingsDialog) return;
  state.roleSettingsTarget = state.role;
  state.providerEditing = null;
  state.providerError = "";
  setModelSettingsTab(tab);
  renderRoleSettings();
  el.roleSettingsDialog.showModal();
  void refreshRoleSettings();
}

export async function saveRoleSettings(profile: AgentRoleProfile) {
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

export function collectRoleProfile(): AgentRoleProfile {
  const model = selectedRoleModelValue();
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

export function refreshRoleModelFields() {
  const selected = String(el.roleSettingsModel?.value || "").trim();
  const manual = selected === MANUAL_MODEL_VALUE;
  if (el.roleSettingsModelCustomField) el.roleSettingsModelCustomField.hidden = !manual;
  const model = selectedRoleModelValue();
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
    el.roleSettingsDetail.innerHTML = html`<b>${effective}</b> · 上下文 ${formatContext(info?.context_length || info?.context_window || info?.max_input_tokens || 0)} · 最大输出 ${formatContext(info?.max_output_tokens || 0)} · ${info?.tool_call ? "支持工具调用" : "未声明工具调用"}${!model ? " · 留空 = 跟随全局模型" : ""} · 上下文上限只约束 Agent 轨迹拼接`;
  }
  const nativeContext = info?.context_length || info?.context_window || info?.max_input_tokens || 0;
  if (el.roleSettingsContext) {
    el.roleSettingsContext.placeholder = nativeContext
      ? `模型窗口 ${formatContext(nativeContext)}；留空不额外限制`
      : "例如 200000；留空不额外限制";
  }
}


export function teamRoles(): Array<{ name: string; system: string }> {
  return [...((el.teamRoles as HTMLElement | null)?.querySelectorAll<HTMLElement>(".team-role") || [])]
    .map((role) => ({
      name: role.querySelector<HTMLInputElement>("[data-team-name]")?.value.trim() || "",
      system: role.querySelector<HTMLTextAreaElement>("[data-team-system]")?.value.trim() || "",
    }))
    .filter((role) => role.name && role.system);
}

export function renderTeamResult(data: TeamRunResult) {
  if (!el.teamResult) return;
  const members = Array.isArray(data.members) ? data.members : [];
  el.teamResult.hidden = false;
  el.teamResult.innerHTML = html`
    <div class="team-result-head"><b>主编结论</b><span class="muted">${members.filter((member) => member.status === "completed").length}/${members.length} 名成员完成 · ${Number(data.usage) || 0} token</span></div>
    <div class="team-answer">${data.answer || "没有返回结论"}</div>
    ${data.synthesis_error ? html`<p class="muted">主编综合失败：${data.synthesis_error}</p>` : ""}
    <div class="team-member-grid">${members.map((member) => html`
      <article class="team-member">
        <header><b>${member.name || "成员"}</b><span>${member.status || ""} · ${Number(member.steps) || 0} 步 · ${Number(member.tool_calls) || 0} 工具</span></header>
        <p>${member.answer || member.error || "没有返回内容"}</p>
      </article>`)}</div>`;
}

export async function runAgentTeam() {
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
    toast("当前助手任务还在执行，先停止或等它结束", true);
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

export function openTeamDialog() {
  if (!el.teamDialog) return;
  if (!el.teamDialog.open) el.teamDialog.showModal();
  if (el.teamGoal && !el.teamGoal.value.trim()) {
    el.teamGoal.value = el.goal?.value?.trim() || "";
  }
  el.teamGoal?.focus();
}
