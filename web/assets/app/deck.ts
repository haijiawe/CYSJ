import { EVENTS } from "../events.ts";
// C 版「星图指挥舱」外壳交互：左轨导航、顶部预设、右侧概览卡片、底部动作条与命令面板。
// 只增强既有工作台的入口与布局，不接管聊天/会话/后台原有业务逻辑。
import { $, $$ } from "./dom.ts";
import { toast } from "./api.ts";
import { EXPRESSION_STYLES, expressionStyleLabel, getExpressionStyle, setExpressionStyle } from "./expressions.ts";
import { setCast } from "./shell.ts";
import { openCapabilityGuide } from "./capabilities.ts";
import { openStarterLibrary } from "./starter-library.ts";
import { openReadingSettings } from "./reading.ts";

interface DeckCommand {
  label: string;
  hint: string;
  group: string;
  run: () => void;
}

function click(selector: string): boolean {
  const el = document.querySelector<HTMLElement>(selector);
  if (!el) return false;
  el.click();
  return true;
}

/** 页签显隐过渡期间 focus 会被浏览器忽略，等真正可见后再落焦点。 */
function focusWhenReady(selector: string) {
  let tries = 0;
  const attempt = () => {
    const el = document.querySelector<HTMLElement>(selector);
    if (el && el.getClientRects().length && getComputedStyle(el).visibility !== "hidden") {
      el.focus({ preventScroll: true });
      if (document.activeElement === el) return;
    }
    if (tries++ < 30) window.requestAnimationFrame(attempt);
  };
  window.requestAnimationFrame(attempt);
}

function openAgentWindow() {
  const app = $("#appRoot");
  app?.classList.remove("agent-collapsed");
  const stage = $("#agentStage");
  if (stage?.hidden) {
    click("#agentBtn");
  } else {
    stage?.focus({ preventScroll: true });
  }
}

function toggleCast(force?: boolean) {
  const app = $("#appRoot");
  if (!app) return;
  const open = app.classList.contains("cast-open");
  if (force === true && !open) setCast(true);
  else if (force === false && open) setCast(false);
}

function openPanelTab(tab: string) {
  closeInspector();
  toggleCast(false);
  click(`.tab[data-tab="${tab}"]`);
  setRailActive("settings");
  focusWhenReady(".right-tabs .tab.active");
}

function openAdmin(tab = "worlds") {
  const target = `#admin/${tab}`;
  if (location.hash !== target) location.hash = target;
  else window.dispatchEvent(new HashChangeEvent("hashchange"));
}

function openWorldEditor() {
  openPanelTab("world");
  window.setTimeout(() => click("#worldEditorBtn"), 80);
}

function openCreatorKind(kind: string) {
  document.dispatchEvent(new CustomEvent(EVENTS.openCreator, {
    detail: { kind, fromAgent: true },
  }));
}

const INSPECTOR_TABS = ["scene", "memory", "world", "runtime"] as const;

function setInspectorTab(tab: string) {
  const target = INSPECTOR_TABS.includes(tab as (typeof INSPECTOR_TABS)[number]) ? tab : "scene";
  $$<HTMLElement>("#cleanInspTabs [data-clean-tab]").forEach((btn) => {
    const active = btn.dataset.cleanTab === target;
    btn.classList.toggle("on", active);
    btn.setAttribute("aria-selected", String(active));
  });
  $$<HTMLElement>(".clean-inspector .dk-card").forEach((card) => card.classList.toggle("is-active", card.dataset.deckCard === target));
}

function openInspector(tab = "scene") {
  const app = $("#appRoot");
  if (!app) return;
  if ($("#backstagePanel")?.classList.contains("open")) click("#rightCloseBtn");
  setInspectorTab(tab);
  app.classList.add("inspector-open");
  $("#cleanInspector")?.setAttribute("aria-hidden", "false");
  const scrim = $("#cleanInspScrim");
  if (scrim) scrim.hidden = false;
  $("#cleanInspectorBtn")?.classList.add("on");
  $("#cleanInspectorBtn")?.setAttribute("aria-expanded", "true");
  toggleCast(false);
  focusWhenReady($("#cleanInspector")?.classList.contains("is-empty")
    ? "#cleanInspector .clean-insp-empty-actions button"
    : "#cleanInspTabs [data-clean-tab].on");
}

function closeInspector() {
  const app = $("#appRoot");
  if (!app) return;
  app.classList.remove("inspector-open");
  $("#cleanInspector")?.setAttribute("aria-hidden", "true");
  const scrim = $("#cleanInspScrim");
  if (scrim) scrim.hidden = true;
  $("#cleanInspectorBtn")?.classList.remove("on");
  $("#cleanInspectorBtn")?.setAttribute("aria-expanded", "false");
}

function toggleInspector(tab?: string) {
  const app = $("#appRoot");
  if (!app) return;
  if (app.classList.contains("inspector-open") && (!tab || $("#cleanInspTabs [data-clean-tab].on")?.getAttribute("data-clean-tab") === tab)) {
    closeInspector();
  } else {
    openInspector(tab || $("#cleanInspTabs [data-clean-tab].on")?.getAttribute("data-clean-tab") || "scene");
  }
}

function focusCard(name: string) {
  if (INSPECTOR_TABS.includes(name as (typeof INSPECTOR_TABS)[number])) openInspector(name);
  $$<HTMLElement>(".clean-inspector [data-deck-card]").forEach((card) => card.classList.toggle("is-flash", card.dataset.deckCard === name));
  window.setTimeout(() => $$<HTMLElement>(".clean-inspector [data-deck-card]").forEach((card) => card.classList.remove("is-flash")), 800);
}

function setRailActive(key: string) {
  $$<HTMLElement>("#deckRail [data-deck-rail]").forEach((btn) => {
    const active = btn.dataset.deckRail === key;
    btn.classList.toggle("on", active);
    btn.setAttribute("aria-pressed", String(active));
  });
}

function closeCreatorIfOpen() {
  if ($("#appRoot")?.classList.contains("creator-open")) click("#creatorCloseBtn");
}

function handleRail(key: string) {
  const app = $("#appRoot");
  if (key !== "agent") closeCreatorIfOpen();
  if ((key === "scene" || key === "inspector") && $("#backstagePanel")?.classList.contains("open")) click("#rightCloseBtn");
  setRailActive(key);
  if (key === "chat") {
    closeInspector();
    toggleCast(false);
    if ($("#backstagePanel")?.classList.contains("open")) click("#rightCloseBtn");
  } else if (key === "scene") {
    closeInspector();
    if (app.classList.contains("cast-open")) {
      toggleCast(false);
      setRailActive("chat");
    } else {
      toggleCast(true);
    }
  } else if (key === "memory") {
    toggleCast(false);
    openInspector("memory");
  } else if (key === "world") {
    toggleCast(false);
    openInspector("world");
  } else if (key === "inspector") {
    toggleCast(false);
    if (app.classList.contains("inspector-open")) {
      closeInspector();
      setRailActive("chat");
    } else {
      openInspector("scene");
      setRailActive("inspector");
    }
  } else if (key === "novel") {
    openCreatorKind("novel");
  } else if (key === "agent") {
    closeInspector();
    openAgentWindow();
  } else if (key === "media") {
    openPanelTab("tools");
  } else if (key === "more") {
    openPalette();
  } else if (key === "admin") {
    openAdmin("characters");
  } else if (key === "settings") {
    if ($("#backstagePanel")?.classList.contains("open")) {
      click("#rightCloseBtn");
      setRailActive("chat");
    } else {
      closeInspector();
      toggleCast(false);
      const active = (document.querySelector<HTMLElement>(".right-tabs .tab.active")?.dataset.tab) || "character";
      click(`.tab[data-tab="${active}"]`);
      setRailActive("settings");
      focusWhenReady(".right-tabs .tab.active");
    }
  }
}

const DECK_COMMANDS: DeckCommand[] = [
  { label: "开演指南", hint: "三步上手：选角色、写一句、让助手帮忙", group: "帮助", run: () => {
    try { localStorage.removeItem("dimworld.studio.onboard.v1"); } catch { /* 忽略存储异常 */ }
    (document.getElementById("studioOnboard") as HTMLElement | null)?.removeAttribute("hidden");
  } },
  { label: "能力速览", hint: "群聊、小说导入、世界书、表情与本地数据", group: "帮助", run: openCapabilityGuide },
  { label: "示例世界与模板库", hint: "8 套直接开演的示例世界，8 个题材模板", group: "创作", run: () => openStarterLibrary("worlds") },
  { label: "打开 / 收起助手窗口", hint: "工具、审批、运行轨迹", group: "助手", run: () => (($("#agentStage") as HTMLElement | null)?.hidden ? openAgentWindow() : click("#agentBtn")) },
  { label: "新建对话", hint: "为当前场景开一条新会话", group: "会话", run: () => { click("#newChatBtn"); } },
  { label: "世界书面板", hint: "当前会话世界书与扫描参数", group: "设定", run: () => openPanelTab("world") },
  { label: "编辑世界书条目", hint: "打开世界书编辑器", group: "设定", run: openWorldEditor },
  { label: "记忆与摘要", hint: "剧情摘要、长期记忆注入", group: "设定", run: () => openPanelTab("memory") },
  { label: "生成配置", hint: "模型、采样、提示词顺序", group: "设定", run: () => openPanelTab("preset") },
  { label: "角色档案", hint: "角色卡与上下文预算", group: "设定", run: () => openPanelTab("character") },
  { label: "文本表情风格", hint: "颜文字 / 小黄脸切换", group: "体验", run: () => { click("#textExpressionBtn"); } },
  { label: "阅读设置", hint: "字号、行距与版心宽度", group: "体验", run: openReadingSettings },
  { label: "小说导入", hint: "整本索引、六段提取与改编", group: "创作", run: () => openCreatorKind("novel") },
  { label: "创作 · 成团", hint: "一句话生成世界、角色与第一幕", group: "创作", run: () => openCreatorKind("ensemble") },
  { label: "设定考证", hint: "查人物、地点、年代与术语", group: "创作", run: () => openCreatorKind("research") },
  { label: "幕间回看", hint: "回看、书签、时间线、分支", group: "会话", run: () => { click("#interBtn"); } },
  { label: "语音与媒体", hint: "TTS、翻译、图像与向量记忆", group: "媒体", run: () => openPanelTab("tools") },
  { label: "角色表情设置", hint: "打开表情风格与语音设置", group: "设置", run: () => openPanelTab("tools") },
  { label: "后台 · 角色库", hint: "角色、群像与数据管理", group: "后台", run: () => openAdmin("characters") },
  { label: "后台 · 场景状态", hint: "编辑场景状态与推断", group: "后台", run: () => openAdmin("scene") },
  { label: "切换角色表情风格", hint: "颜文字 / 小黄脸", group: "体验", run: () => {
    const current = getExpressionStyle();
    const index = EXPRESSION_STYLES.findIndex((item) => item.id === current);
    const next = EXPRESSION_STYLES[(index + 1) % EXPRESSION_STYLES.length];
    if (next) { setExpressionStyle(next.id); toast(`表情风格：${expressionStyleLabel(next.id)}`); }
  } },
  { label: "刷新页面", hint: "重新加载工作台数据", group: "系统", run: () => { click("#refreshBtn"); } },
];

let paletteOpen = false;
let paletteActive = 0;
let paletteReturnFocus: HTMLElement | null = null;

function paletteButtons(): HTMLElement[] {
  return $$<HTMLElement>("#deckPaletteList .deck-palette-item");
}

function setPaletteActive(index: number, scroll = true) {
  const buttons = paletteButtons();
  const input = document.getElementById("deckPaletteInput");
  if (!buttons.length) {
    paletteActive = 0;
    input?.removeAttribute("aria-activedescendant");
    return;
  }
  paletteActive = ((index % buttons.length) + buttons.length) % buttons.length;
  buttons.forEach((btn, i) => {
    const on = i === paletteActive;
    btn.classList.toggle("is-active", on);
    btn.setAttribute("aria-selected", String(on));
  });
  const active = buttons[paletteActive];
  if (active) {
    if (input) input.setAttribute("aria-activedescendant", active.id);
    if (scroll) active.scrollIntoView({ block: "nearest" });
  }
}

function renderPalette(filter = "") {
  const list = $("#deckPaletteList");
  if (!list) return;
  const q = filter.trim().toLowerCase();
  const items = DECK_COMMANDS.filter((c) => !q || `${c.label} ${c.hint} ${c.group}`.toLowerCase().includes(q));
  const count = $("#deckPaletteCount");
  if (count) count.textContent = `${items.length} 项`;
  list.innerHTML = items.length
    ? items.map((c, i) => `<button type="button" class="deck-palette-item" id="deck-cmd-${i}" role="option" aria-selected="false" data-deck-cmd="${DECK_COMMANDS.indexOf(c)}"><span class="dpi-ic" aria-hidden="true">⌘</span><span class="dpi-text"><b>${c.label}</b><span>${c.hint}</span></span><span class="dpi-group">${c.group}</span></button>`).join("")
    : `<div class="deck-palette-empty">没有匹配的命令</div>`;
  $$<HTMLElement>(".deck-palette-item", list).forEach((btn, i) => {
    btn.addEventListener("click", () => {
      const command = DECK_COMMANDS[Number(btn.dataset.deckCmd)];
      closePalette();
      command?.run();
    });
    btn.addEventListener("mouseenter", () => setPaletteActive(i, false));
  });
  setPaletteActive(0, false);
}

function openPalette() {
  const box = $("#deckPalette");
  const input = $<HTMLInputElement>("#deckPaletteInput");
  if (!box || !input) return;
  paletteReturnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  paletteOpen = true;
  box.hidden = false;
  input.value = "";
  renderPalette();
  input.focus();
}

function closePalette() {
  const box = $("#deckPalette");
  if (!box) return;
  const wasOpen = paletteOpen || !box.hidden;
  paletteOpen = false;
  box.hidden = true;
  document.getElementById("deckPaletteInput")?.removeAttribute("aria-activedescendant");
  if (!wasOpen) return;
  const restore = paletteReturnFocus;
  paletteReturnFocus = null;
  if (restore && restore.isConnected) restore.focus({ preventScroll: true });
}

function readText(selector: string, fallback = "—"): string {
  const value = document.querySelector(selector)?.textContent?.trim();
  return value && value !== "—" ? value : fallback;
}

function copyChips(fromSelector: string, to: HTMLElement | null, limit = 6) {
  if (!to) return;
  const source = document.querySelector(fromSelector);
  if (!source) {
    to.innerHTML = "";
    return;
  }
  const chips = Array.from(source.children).map((el) => el.textContent?.trim() || "").filter(Boolean).slice(0, limit);
  const html = chips.map((text) => `<span class="dk-chip">${text.replace(/[&<>"]/g, (ch) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[ch] || ch))}</span>`).join("");
  if (to.innerHTML !== html) to.innerHTML = html;
}

let syncQueued = false;

function setText(id: string, value: string) {
  const el = document.getElementById(id);
  if (el && el.textContent !== value) el.textContent = value;
}

function syncDeck() {
  const noScene = readText("#scenePlace", "未设置场景") === "未设置场景" && readText("#sceneChat", "—") === "—";
  const inspector = document.getElementById("cleanInspector");
  if (inspector) inspector.classList.toggle("is-empty", noScene);
  const emptyHint = document.getElementById("cleanInspEmpty");
  if (emptyHint) emptyHint.hidden = !noScene;
  syncQueued = false;
  setText("deckScenePlace", readText("#scenePlace", "未设置场景"));
  setText("deckSceneChat", readText("#sceneChat"));
  setText("deckSceneWorld", readText("#sceneWorld"));
  setText("deckSceneMeta", readText("#sceneChatCount", "实时注入"));
  setText("deckMemorySummary", readText("#memoryActiveLabel"));
  setText("deckMemoryBadge", readText("#memoryBadge"));
  setText("deckMemoryInjected", readText("#memoryInjectedCount"));
  setText("deckWorldActive", readText("#worldActiveLabel"));
  setText("deckWorldCount", readText("#worldCountLabel"));
  setText("deckUsage", readText("#usageChip"));
  const used = readText("#contextUsed");
  const max = readText("#contextMax");
  setText("deckContextText", used === "—" && max === "—" ? "—" : `${used} / ${max}`);
  setText("deckContextPct", readText("#contextPercent"));
  setText("deckModel", readText("#sceneModel"));
  setText("deckLiveStatus", readText("#statusText", "连接中…"));
  setText("deckTopContext", readText("#contextPercent"));
  setText("deckChatCount", readText("#sceneChat", "舞台对话"));

  const pct = readText("#contextPercent", "0%").replace("%", "");
  const num = Number.parseFloat(pct);
  const bar = document.getElementById("deckContextBar");
  if (bar && Number.isFinite(num)) bar.style.width = `${Math.max(0, Math.min(100, num))}%`;
  const memBar = document.getElementById("deckMemoryBar");
  if (memBar) {
    const injected = document.querySelectorAll("#memoryInjected .memory-injected-row").length;
    memBar.style.width = `${Math.min(100, injected * 14)}%`;
  }
  const sceneChips = document.getElementById("deckSceneChips");
  if (sceneChips) {
    const names = Array.from(document.querySelectorAll<HTMLOptionElement>("#sceneSpeaker option"))
      .filter((opt) => opt.value)
      .map((opt) => opt.textContent?.trim() || "")
      .filter(Boolean)
      .slice(0, 3);
    const extra = readText("#scenePlace", "") === "未设置场景" ? [] : ["状态已注入"];
    const list = [...names, ...extra];
    const html = list.map((text) => `<span class="dk-chip">${text.replace(/[&<>"]/g, (ch) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[ch] || ch))}</span>`).join("");
    if (sceneChips.innerHTML !== html) sceneChips.innerHTML = html;
  }
  copyChips("#worldChips", document.getElementById("deckWorldChips"));
}

function scheduleSync() {
  if (syncQueued) return;
  syncQueued = true;
  window.requestAnimationFrame(syncDeck);
}

export function initDeck() {
  const app = $("#appRoot");
  if (!app) return;
  app.dataset.deckPreset = "roleplay";

  // 左侧导航轨
  $$<HTMLElement>("#deckRail [data-deck-rail]").forEach((btn) => {
    btn.addEventListener("click", () => handleRail(btn.dataset.deckRail || ""));
  });

  // 顶部按钮
  $("#deckCmdBtn")?.addEventListener("click", () => (paletteOpen ? closePalette() : openPalette()));
  $("#deckAdminBtn")?.addEventListener("click", () => openAdmin("characters"));
  $("#cleanInspBackBtn")?.addEventListener("click", closeInspector);
  const openCreatorFromMenu = () => {
    if ($("#appRoot")?.classList.contains("creator-open")) {
      click("#creatorCloseBtn");
      setRailActive("chat");
      return;
    }
    closeInspector();
    toggleCast(false);
    if ($("#backstagePanel")?.classList.contains("open")) click("#rightCloseBtn");
    openCreatorKind("ensemble");
    setRailActive("chat");
  };
  $("#topCreatorBtn")?.addEventListener("click", openCreatorFromMenu);
  $("#compactCreatorBtn")?.addEventListener("click", openCreatorFromMenu);
  setRailActive("chat");
  $("#castToggle")?.addEventListener("click", () => {
    closeInspector();
    if ($("#backstagePanel")?.classList.contains("open")) click("#rightCloseBtn");
    setRailActive("scene");
  });
  $("#castCloseBtn")?.addEventListener("click", () => {
    if (!$("#appRoot")?.classList.contains("inspector-open")) setRailActive("chat");
  });
  $("#castScrim")?.addEventListener("click", () => setRailActive("chat"));
  $("#rightCloseBtn")?.addEventListener("click", () => setRailActive("chat"));
  $("#backstageScrim")?.addEventListener("click", () => setRailActive("chat"));

  // 场景信息抽屉
  $("#cleanInspectorBtn")?.addEventListener("click", () => {
    const willOpen = !$("#appRoot")?.classList.contains("inspector-open");
    toggleInspector();
    setRailActive(willOpen ? "inspector" : "chat");
  });
  $("#cleanInspClose")?.addEventListener("click", () => {
    closeInspector();
    setRailActive("chat");
  });
  $("#cleanInspScrim")?.addEventListener("click", () => {
    closeInspector();
    setRailActive("chat");
  });
  const bindTabKeys = (tabs: HTMLElement[]) => {
    tabs.forEach((btn, index) => {
      btn.addEventListener("keydown", (event: KeyboardEvent) => {
        if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
        event.preventDefault();
        let next = index;
        if (event.key === "ArrowRight") next = (index + 1) % tabs.length;
        else if (event.key === "ArrowLeft") next = (index - 1 + tabs.length) % tabs.length;
        else if (event.key === "Home") next = 0;
        else if (event.key === "End") next = tabs.length - 1;
        const target = tabs[next];
        target?.focus();
        target?.click();
      });
    });
  };
  const inspTabs = $$<HTMLElement>("#cleanInspTabs [data-clean-tab]");
  inspTabs.forEach((btn) => {
    btn.addEventListener("click", () => setInspectorTab(btn.dataset.cleanTab || "scene"));
  });
  bindTabKeys(inspTabs);
  setInspectorTab("scene");
  bindTabKeys($$<HTMLElement>(".right-tabs .tab"));
  $$<HTMLElement>("[data-deck-go]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const target = btn.dataset.deckGo || "";
      if (target === "scene") { closeInspector(); openAdmin("scene"); }
      else if (target === "worldbook") { closeInspector(); openWorldEditor(); }
      else if (["world", "memory", "tools", "preset"].includes(target)) { closeInspector(); openPanelTab(target); }
    });
  });
  $$<HTMLElement>("[data-deck-rail-jump]").forEach((btn) => {
    btn.addEventListener("click", () => { closeInspector(); toggleCast(true); });
  });

  // 底部快捷动作条
  $$<HTMLElement>("#deckDock [data-deck-act]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const act = btn.dataset.deckAct || "";
      if (act === "narrate") click("#narrateBtn");
      else if (act === "continue") click("#continueBtn");
      else if (act === "voice") click("#voiceBtn");
      else if (act === "expression") click("#textExpressionBtn");
      else if (act === "novel") openCreatorKind("novel");
      else if (act === "ensemble") openCreatorKind("ensemble");
      else if (act === "agent") openAgentWindow();
      else if (act === "palette") openPalette();
      else if (act === "image") {
        openPanelTab("tools");
        window.setTimeout(() => $("#imageGenerateBtn")?.scrollIntoView({ block: "center", behavior: "smooth" }), 120);
      }
    });
  });

  // 命令面板
  const palette = $("#deckPalette");
  palette?.addEventListener("click", (event) => {
    if (event.target === palette) closePalette();
  });
  $<HTMLInputElement>("#deckPaletteInput")?.addEventListener("input", (event) => {
    renderPalette((event.target as HTMLInputElement).value);
  });
  palette?.addEventListener("keydown", (event: KeyboardEvent) => {
    if (!paletteOpen) return;
    if (event.key === "Tab") {
      const inputEl = document.getElementById("deckPaletteInput") as HTMLElement | null;
      const focusables = [inputEl, ...paletteButtons()].filter((el): el is HTMLElement => !!el);
      if (!focusables.length) return;
      const current = focusables.indexOf(document.activeElement as HTMLElement);
      if (current === -1) {
        event.preventDefault();
        focusables[0]?.focus();
      } else if (event.shiftKey && current <= 0) {
        event.preventDefault();
        focusables[focusables.length - 1]?.focus();
      } else if (!event.shiftKey && current === focusables.length - 1) {
        event.preventDefault();
        focusables[0]?.focus();
      }
      return;
    }
    if (event.key === "ArrowDown" || event.key === "ArrowUp" || event.key === "Home" || event.key === "End") {
      const buttons = paletteButtons();
      if (!buttons.length) return;
      event.preventDefault();
      if (event.key === "ArrowDown") setPaletteActive(paletteActive + 1);
      else if (event.key === "ArrowUp") setPaletteActive(paletteActive - 1);
      else if (event.key === "Home") setPaletteActive(0);
      else setPaletteActive(buttons.length - 1);
      if (document.activeElement instanceof HTMLElement && document.activeElement.classList.contains("deck-palette-item")) {
        paletteButtons()[paletteActive]?.focus({ preventScroll: true });
      }
      return;
    }
    if (event.key === "Enter" && event.target === document.getElementById("deckPaletteInput")) {
      const active = paletteButtons()[paletteActive];
      if (!active) return;
      event.preventDefault();
      active.click();
    }
  });
  document.addEventListener("keydown", (event) => {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
      event.preventDefault();
      if (paletteOpen) closePalette();
      else openPalette();
    } else if (event.key === "Escape" && paletteOpen) {
      event.preventDefault();
      closePalette();
    } else if (event.key === "Escape" && app.classList.contains("inspector-open") && $("#backstageMenu")?.hidden) {
      closeInspector();
      setRailActive("chat");
    }
  });

  // 桌面端 Agent 常驻右侧，不再注入收起按钮或竖条；小屏仍沿用原开关。

  // 场景/记忆/世界/上下文等文本变化时同步到卡片。
  const observed = [
    "#messages", "#scenePlace", "#sceneWorld", "#sceneChat", "#sceneChatCount", "#sceneSpeaker",
    "#worldActiveLabel", "#worldChips", "#worldCountLabel", "#memoryActiveLabel", "#memoryBadge",
    "#memoryInjectedCount", "#memoryInjected", "#contextUsed", "#contextMax", "#contextPercent",
    "#usageChip", "#sceneModel", "#statusText", "#meterFill",
  ];
  const observer = new MutationObserver(scheduleSync);
  observed.forEach((selector) => {
    document.querySelectorAll(selector).forEach((el) => {
      observer.observe(el, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ["style", "class"] });
    });
  });
  window.addEventListener("resize", scheduleSync);
  syncDeck();
}