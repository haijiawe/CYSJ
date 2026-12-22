// Agent 角色选择器、输入框助手切换与角色切换状态同步。
import { EVENTS } from "./events.ts";
import { html } from "./shared.ts";
import { BUILTIN_AGENT_ROLE_IDS, el, ROLE_META } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import { closeModelMenu, globalModelName, renderModelSeat, roleProfile, shortModel } from "./agent-models.ts";

export interface AgentRolePickerDeps {
  roleMetaFor: (role: string) => { name: string; avatar: string };
  renderRoleSettings: () => void;
}

export function createAgentRolePicker(deps: AgentRolePickerDeps) {
  const { roleMetaFor, renderRoleSettings } = deps;
const COMPOSER_AGENTS: Array<{ id: string; desc: string }> = [
  { id: "agent", desc: "日常对话、读设定、查资料与整理" },
  { id: "creator", desc: "助手里的创作工作台：成团、世界、小说与考证" },
  { id: "director", desc: "场间调度与剧情推进" },
];

function closeComposerAgentMenu(restoreFocus = false) {
  if (!el.composerAgentMenu) return;
  const wasOpen = !el.composerAgentMenu.hidden;
  el.composerAgentMenu.hidden = true;
  el.composerAgentBtn?.setAttribute("aria-expanded", "false");
  if (wasOpen && restoreFocus) el.composerAgentBtn?.focus({ preventScroll: true });
}

function renderComposerAgentSwitch() {
  if (!el.composerAgentBtn || !el.composerAgentMenu) return;
  const current = roleMetaFor(state.role);
  if (el.composerAgentAvatar) el.composerAgentAvatar.textContent = current.avatar;
  if (el.composerAgentName) el.composerAgentName.textContent = current.name;
  el.composerAgentBtn.title = `切换助手（当前：${current.name}）`;
  el.composerAgentBtn.setAttribute("aria-label", `切换助手，当前：${current.name}`);
  const builtinOptions = COMPOSER_AGENTS.map((item) => {
    const meta = ROLE_META[item.id];
    const on = state.role === item.id;
    return html`<button class="composer-agent-option${on ? " is-on" : ""}" type="button" role="menuitemradio"
      aria-checked="${on}" data-composer-agent="${item.id}">
      <span class="composer-agent-option-icon" aria-hidden="true">${meta.avatar}</span>
      <span class="composer-agent-option-copy"><b>${meta.name}</b><small>${item.desc}</small></span>
      <span class="composer-agent-option-check" aria-hidden="true">✓</span>
    </button>`;
  });
  el.composerAgentMenu.innerHTML = html`
    <div class="composer-agent-menu-title">切换助手</div>
    <div class="composer-agent-group-label">助手模式 · 设定师负责结构化创作</div>
    <div class="composer-agent-group">${builtinOptions}</div>`;
}

function initComposerAgentSwitch() {
  const wrap = el.composerAgentWrap;
  const btn = el.composerAgentBtn;
  const menu = el.composerAgentMenu;
  if (!wrap || !btn || !menu) return;
  const open = () => {
    closeRoleMenus();
    closeModelMenu();
    menu.hidden = false;
    btn.setAttribute("aria-expanded", "true");
    requestAnimationFrame(() => {
      if (menu.hidden) return;
      (menu.querySelector<HTMLElement>(".is-on") || menu.querySelector<HTMLElement>("[data-composer-agent]"))?.focus();
    });
  };
  btn.addEventListener("click", (event: MouseEvent) => {
    event.stopPropagation();
    if (menu.hidden) open();
    else closeComposerAgentMenu();
  });
  menu.addEventListener("click", (event: MouseEvent) => {
    const option = (event.target as HTMLElement).closest<HTMLElement>("[data-composer-agent]");
    if (!option) return;
    event.stopPropagation();
    closeComposerAgentMenu();
    const nextRole = option.dataset.composerAgent || "agent";
    if (nextRole === "creator") {
      document.dispatchEvent(new CustomEvent(EVENTS.openCreator));
      return;
    }
    document.dispatchEvent(new CustomEvent(EVENTS.openAgent));
    setRole(nextRole);
  });
  menu.addEventListener("keydown", (event: KeyboardEvent) => {
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
    const options = [...menu.querySelectorAll<HTMLElement>("[data-composer-agent]")];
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
  document.addEventListener("click", (event: MouseEvent) => {
    if (!(event.target as HTMLElement).closest("#composerAgentWrap")) closeComposerAgentMenu();
  });
  document.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key !== "Escape" || menu.hidden) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    closeComposerAgentMenu(true);
  }, true);
}

function renderRolePickerOptions() {
  el.rolePickers.forEach((picker) => {
    const box = picker.querySelector<HTMLElement>("[data-role-options]");
    if (!box) return;
    const builtinIds: readonly string[] = BUILTIN_AGENT_ROLE_IDS;
    const characters = state.agentCharacters.filter(
      (item) => item.id && !builtinIds.includes(item.id),
    );
    if (!characters.length) {
      box.innerHTML = html`<p class="agent-role-empty">${state.roleSettings ? "角色库暂无扮演角色。" : "正在读取角色库…"}</p>`;
      return;
    }
    box.innerHTML = html`${characters
      .map((character) => {
        const id = character.id;
        const name = character.name || id;
        const profile = roleProfile(id);
        const model = profile?.model || profile?.effective_model || globalModelName();
        const on = state.role === id;
        return html`<button class="agent-role-option${on ? " is-on" : ""}" type="button" role="menuitemradio"
          aria-checked="${on}" data-agent-role="${id}">
          <span class="agent-role-option-icon" aria-hidden="true">${collectionInitial(name)}</span>
          <span class="agent-role-option-copy"><b>${name}</b><small>${profile?.model ? "独立" : "跟随全局"} · ${shortModel(model)}</small></span>
          <span class="agent-role-check" aria-hidden="true">✓</span>
        </button>`;
      })}`;
  });
}

function collectionInitial(name: string) {
  return Array.from(name.trim())[0] || "角";
}

function updateRoleMenuMeta() {
  renderRolePickerOptions();
  renderComposerAgentSwitch();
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
  const nextRole = role || "agent";
  const meta = roleMetaFor(nextRole);
  const creator = nextRole === "creator";
  const previousRole = state.role || "agent";
  const builtinIds: readonly string[] = BUILTIN_AGENT_ROLE_IDS;
  const nextBuiltin = builtinIds.includes(nextRole);
  const previousBuiltin = builtinIds.includes(previousRole);
  if (creator && previousRole !== "creator") state.roleBeforeCreator = previousRole;
  state.role = nextRole;
  if (el.historySectionLabel) {
    el.historySectionLabel.textContent = creator ? "通用助手任务" : "最近任务";
  }
  if (el.newChatLabel) el.newChatLabel.textContent = creator ? "新助手任务" : "新任务";
  el.newChatBtn?.setAttribute("title", creator ? "新建通用助手任务" : "新建任务");
  const kindLabel = nextBuiltin ? "内置助手" : "角色扮演";
  document.querySelectorAll<HTMLElement>(".sidebar-workspace-label").forEach((label) => {
    label.textContent = kindLabel;
  });
  document.body.classList.toggle("roleplay-mode", !nextBuiltin);
  if (el.roleplayModeChip) el.roleplayModeChip.hidden = nextBuiltin;
  if (el.shellSceneTitle) el.shellSceneTitle.textContent = nextBuiltin ? "通用任务执行" : "角色扮演聊天";
  if (el.shellSceneMeta) el.shellSceneMeta.textContent = nextBuiltin ? "目标 · 工具 · 审批" : "对话 · 记忆 · 世界书 · 场景";
  if (el.roleplayToolsSection) el.roleplayToolsSection.hidden = nextBuiltin;
  document.querySelectorAll<HTMLElement>(".sidebar-foot-group .sidebar-foot-label").forEach((label, index) => {
    if (index === 1) label.textContent = nextBuiltin ? "工具" : "设置";
  });
  if (el.builtinSuggestions) el.builtinSuggestions.hidden = !nextBuiltin;
  if (el.roleplaySuggestions) el.roleplaySuggestions.hidden = nextBuiltin;
  if (el.threadEmptyTitle) {
    el.threadEmptyTitle.textContent = nextBuiltin ? "助手能帮你做什么？" : "想和这个角色从哪聊起？";
  }
  if (el.threadLead) {
    el.threadLead.textContent = nextBuiltin
      ? "可以读当前聊天、记忆和世界书，帮你续写、总结或整理设定；涉及写入时会先请你确认。"
      : "角色扮演只做聊天相关的事：陪角色对话、查记忆、读世界书和场景；不调用文件、命令和联网工具。";
  }
  if (el.settingsSubtitle) {
    el.settingsSubtitle.textContent = nextBuiltin
      ? "只影响下一次运行，不会写入角色设定。"
      : "角色扮演只调整模型、聊天工具与上下文；不会开放文件、命令和联网。";
  }
  if (el.profile) {
    if (nextBuiltin) {
      if (!previousBuiltin) el.profile.value = state.builtinToolProfile || "all";
    } else {
      if (previousBuiltin) state.builtinToolProfile = el.profile.value || "all";
      el.profile.value = "roleplay";
      state.codingMode = false;
    }
  } else if (!nextBuiltin) {
    state.codingMode = false;
  }
  renderRolePickerOptions();
  renderComposerAgentSwitch();
  el.rolePickers.forEach((picker) => {
    const { trigger, avatar, name } = roleParts(picker);
    if (!trigger) return;
    trigger.classList.toggle("is-creator", creator);
    trigger.classList.toggle("is-builtin", nextBuiltin);
    trigger.setAttribute("aria-label", `切换内置助手或扮演角色，当前：${meta.name}`);
    if (avatar) avatar.textContent = meta.avatar;
    if (name) name.textContent = meta.name;
    picker.querySelectorAll<HTMLElement>("[data-agent-role]").forEach((option) => {
      const on = option.dataset.agentRole === nextRole;
      option.classList.toggle("is-on", on);
      option.setAttribute("aria-checked", String(on));
    });
  });
  const generalBtn = document.getElementById("agentGeneralRoleBtn");
  if (generalBtn) {
    const general = nextRole === "agent";
    generalBtn.classList.toggle("is-on", general);
    generalBtn.setAttribute("aria-pressed", String(general));
  }
  if (el.roleSettingsBtn) {
    el.roleSettingsBtn.title = `${meta.name} 的模型与思考设置`;
    el.roleSettingsBtn.setAttribute("aria-label", `${meta.name} 的模型与思考设置`);
  }
  if (el.roleSettingsDialog?.open) renderRoleSettings();
  renderModelSeat();
  closeModelMenu();
  document.dispatchEvent(new CustomEvent(EVENTS.agentRoleChanged, {
    detail: { role: nextRole, builtin: nextBuiltin },
  }));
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
      const generalBtn = picker.closest(".workspace-role-row")?.querySelector<HTMLElement>("[data-role-general]");
      if (generalBtn) generalBtn.hidden = true;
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
      const nextRole = option.dataset.agentRole || "agent";
      if (nextRole === "creator") {
        // 主舞台的设定师有自己的抽屉，不能把右侧 Agent 的角色也改成「设定师」，
        // 否则界面上会同时出现两个「设定师」。只有没有独立抽屉的页面才切换角色。
        if (!document.getElementById("creatorPanel")) setRole("creator");
        document.dispatchEvent(new CustomEvent(EVENTS.openCreator));
        return;
      }
      document.dispatchEvent(new CustomEvent(EVENTS.openAgent));
      setRole(nextRole);
    });
    const generalBtn = picker.closest(".workspace-role-row")?.querySelector<HTMLElement>("[data-role-general]");
    generalBtn?.addEventListener("click", () => {
      closeRoleMenus();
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
  initComposerAgentSwitch();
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
  // 设定师抽屉由左侧入口独立控制；右侧 Agent 保持原角色，避免出现两个「设定师」。
  if (!document.getElementById("creatorPanel")) {
    document.addEventListener(EVENTS.openCreator, () => setRole("creator"));
    document.addEventListener(EVENTS.creatorOpened, () => setRole("creator"));
    document.addEventListener(EVENTS.creatorClosed, () => {
      closeRoleMenus();
      setRole(state.roleBeforeCreator || "agent");
    });
    setRole(document.querySelector(".app")?.classList.contains("creator-open") ? "creator" : "agent");
  } else {
    setRole("agent");
  }
}



  return {
    renderComposerAgentSwitch,
    renderRolePickerOptions,
    updateRoleMenuMeta,
    roleParts,
    closeRoleMenus,
    setRole,
    initRolePickers,
    collectionInitial,
  };
}