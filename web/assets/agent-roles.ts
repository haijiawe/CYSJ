import { EVENTS } from "./events.ts";
import { errorMessage, escapeHtml, getJSON, postJSON, putJSON, toast } from "./shared.ts";
import { $, el, ROLE_META } from "./agent-shell.ts";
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

export function updateRoleMenuMeta() {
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



export function renderRoleSettings() {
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
  renderRoleSettings();
  renderProviders();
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

export function refreshRoleModelFields() {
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


export function roleParts(picker: HTMLElement) {
  return {
    trigger: picker.querySelector<HTMLElement>("[data-role-trigger]"),
    menu: picker.querySelector<HTMLElement>("[data-role-menu]"),
    avatar: picker.querySelector<HTMLElement>("[data-role-avatar]"),
    name: picker.querySelector<HTMLElement>("[data-role-name]"),
  };
}

export function closeRoleMenus(except: HTMLElement | null = null) {
  el.rolePickers.forEach((picker) => {
    if (picker === except) return;
    const { trigger, menu } = roleParts(picker);
    if (menu) menu.hidden = true;
    trigger?.setAttribute("aria-expanded", "false");
  });
}

export function setRole(role: string) {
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

export function initRolePickers() {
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
        document.dispatchEvent(new CustomEvent(EVENTS.openCreator));
        return;
      }
      document.dispatchEvent(new CustomEvent(EVENTS.openAgent));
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
  document.addEventListener(EVENTS.openCreator, () => setRole("creator"));
  document.addEventListener(EVENTS.creatorOpened, () => setRole("creator"));
  document.addEventListener(EVENTS.creatorClosed, () => {
    closeRoleMenus();
    setRole("agent");
  });
  setRole(document.querySelector(".app")?.classList.contains("creator-open") ? "creator" : "agent");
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

export function openTeamDialog() {
  if (!el.teamDialog) return;
  if (!el.teamDialog.open) el.teamDialog.showModal();
  if (el.teamGoal && !el.teamGoal.value.trim()) {
    el.teamGoal.value = el.goal?.value?.trim() || "";
  }
  el.teamGoal?.focus();
}
