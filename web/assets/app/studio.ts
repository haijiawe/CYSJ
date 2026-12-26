// 片场总控台外壳接线：只增强既有入口、绑定真实数据回显与打开真实面板，
// 不接管对话、Agent、后台、设定师与幕间的业务逻辑。
import { EVENTS } from "../events.ts";
import { setTheme } from "../theme.ts";
import { toast } from "./api.ts";
import { openCapabilityGuide } from "./capabilities.ts";

function qs<T extends Element = HTMLElement>(selector: string): T | null {
  return document.querySelector<T>(selector);
}

function clean(value: string | null | undefined): string {
  return (value || "").replace(/\s+/g, " ").trim();
}

function textOf(selector: string, fallback = ""): string {
  return clean(qs(selector)?.textContent) || fallback;
}

function setText(id: string, value: string): void {
  const el = document.getElementById(id);
  if (el && value && el.textContent !== value) el.textContent = value;
}

function click(selector: string): boolean {
  const el = qs(selector);
  if (!el) return false;
  el.click();
  return true;
}

function markGroup(group: ParentNode | null, active: Element | null): void {
  if (!group) return;
  group.querySelectorAll(".on").forEach((el) => el.classList.remove("on"));
  active?.classList.add("on");
}

function syncTheme(): void {
  setText("studioThemePill", "星夜放映");
  setText("studioStatusTheme", "主题 星夜放映");
}

function setLedgerOpen(open: boolean): void {
  document.body.classList.toggle("studio-ledger-open", open);
  for (const btn of document.querySelectorAll<HTMLElement>("[data-studio-ledger-toggle]")) {
    btn.setAttribute("aria-expanded", open ? "true" : "false");
  }
}

function closeLedger(): void {
  if (document.body.classList.contains("studio-ledger-open")) setLedgerOpen(false);
}

function openInspectorTab(tab: string, trigger?: Element | null): void {
  const app = qs("#appRoot");
  if (!app) return;
  if (!app.classList.contains("inspector-open")) click("#cleanInspectorBtn");
  closeLedger();
  window.setTimeout(() => {
    click(`#cleanInspTabs [data-clean-tab="${tab}"]`);
  }, 30);
  if (trigger) {
    const card = trigger.closest(".studio-lcard");
    markGroup(card, trigger);
    if (trigger.closest(".studio-ledger-tabs")) markGroup(trigger.closest(".studio-ledger-tabs"), trigger);
  }
}

function openSettingsTab(tab: string, trigger?: Element | null): void {
  if (click(`.right-tabs .tab[data-tab="${tab}"]`)) {
    closeLedger();
    if (trigger) markGroup(trigger.closest(".studio-lcard"), trigger);
  }
}

function openAdminTab(tab: string): void {
  closeLedger();
  const target = `#admin/${tab}`;
  if (location.hash === target) window.dispatchEvent(new HashChangeEvent("hashchange"));
  else location.hash = target;
}

function openCreatorKind(kind: string, trigger?: Element | null): void {
  closeLedger();
  const panel = qs("#creatorPanel");
  const open = panel && panel.getAttribute("aria-hidden") === "false";
  if (open) {
    click(`#creatorTabs [data-kind="${kind}"]`);
    return;
  }
  document.dispatchEvent(new CustomEvent(EVENTS.openCreator, {
    detail: { kind, fromAgent: true },
  }));
  window.setTimeout(() => click(`#creatorTabs [data-kind="${kind}"]`), 40);
  if (trigger) markGroup(trigger.closest(".studio-lcard"), trigger);
}

function openInterTab(tab: string, trigger?: Element | null): void {
  closeLedger();
  const box = qs("#intermission");
  if (box && box.hidden) click("#interBtn");
  window.setTimeout(() => click(`#interTabs [data-inter="${tab}"]`), 40);
  if (trigger) {
    const card = trigger.closest(".studio-lcard");
    markGroup(card, trigger);
    if (trigger.closest(".studio-ledger-tabs")) markGroup(trigger.closest(".studio-ledger-tabs"), trigger);
  }
}

function focusAssistant(): void {
  qs("#appRoot")?.classList.remove("agent-collapsed");
  const stage = qs("#agentStage");
  if (stage?.hidden) click("#agentBtn");
  const editor = qs<HTMLElement>("#composerEditor");
  if (editor) editor.focus({ preventScroll: true });
  qs("#agentStage")?.scrollIntoView({ block: "nearest" });
}

const ONBOARD_KEY = "dimworld.studio.onboard.v1";

function onboardDone(): boolean {
  try {
    return localStorage.getItem(ONBOARD_KEY) === "1";
  } catch {
    return false;
  }
}

function showOnboard(): void {
  try {
    localStorage.removeItem(ONBOARD_KEY);
  } catch {
    // 存储不可用时仅本次显示。
  }
  const bar = document.getElementById("studioOnboard");
  if (bar) {
    bar.dataset.pinned = "1";
    bar.hidden = false;
  }
}

function dismissOnboard(): void {
  try {
    localStorage.setItem(ONBOARD_KEY, "1");
  } catch {
    // 存储不可用时只隐藏本次。
  }
  const bar = document.getElementById("studioOnboard");
  if (bar) {
    delete bar.dataset.pinned;
    bar.hidden = true;
  }
}

/** 有真实会话且不在空态时才显示一次性开演指南，避免和首屏引导卡重复。 */
function syncOnboard(): void {
  const bar = document.getElementById("studioOnboard");
  if (!bar) return;
  if (bar.dataset.pinned === "1") return;
  if (onboardDone()) {
    if (!bar.hidden) bar.hidden = true;
    return;
  }
  const title = clean(document.getElementById("chatTitle")?.textContent);
  const hasStage = Boolean(title) && title !== "未选择角色" && title !== "未选择场景" && title !== "—";
  const onEmptyState = Boolean(document.querySelector("#messages .empty-state"));
  bar.hidden = !hasStage || onEmptyState;
}

function bindActions(): void {
  document.addEventListener("click", (event: MouseEvent) => {
    const target = event.target as HTMLElement | null;
    if (!target) return;

    const ledgerToggle = target.closest<HTMLElement>("[data-studio-ledger-toggle]");
    if (ledgerToggle) {
      event.preventDefault();
      const wasOpen = document.body.classList.contains("studio-ledger-open");
      setLedgerOpen(!wasOpen);
      return;
    }

    const onboard = target.closest<HTMLElement>("[data-studio-onboard]");
    if (onboard) {
      event.preventDefault();
      const action = onboard.dataset.studioOnboard;
      if (action === "dismiss") dismissOnboard();
      else if (action === "creator") {
        click("#cleanInspClose");
        openCreatorKind("ensemble");
      } else if (action === "show") {
        showOnboard();
        const menuBtn = document.getElementById("panelMenuBtn");
        if (menuBtn?.getAttribute("aria-expanded") === "true") menuBtn.click();
      }
      return;
    }

    const proxy = target.closest<HTMLElement>("[data-studio-proxy]");
    if (proxy) {
      const selector = proxy.dataset.studioProxy;
      if (selector) {
        event.preventDefault();
        closeLedger();
        click(selector);
      }
      return;
    }

    const action = target.closest<HTMLElement>("[data-studio-action]");
    if (action?.dataset.studioAction === "assistant") {
      event.preventDefault();
      focusAssistant();
      markGroup(qs(".studio-topnav"), action);
      return;
    }

    const insp = target.closest<HTMLElement>("[data-studio-inspector-tab]");
    if (insp?.dataset.studioInspectorTab) {
      event.preventDefault();
      openInspectorTab(insp.dataset.studioInspectorTab, insp);
      return;
    }

    const settings = target.closest<HTMLElement>("[data-studio-settings-tab]");
    if (settings?.dataset.studioSettingsTab) {
      event.preventDefault();
      openSettingsTab(settings.dataset.studioSettingsTab, settings);
      return;
    }

    const admin = target.closest<HTMLElement>("[data-studio-admin]");
    if (admin?.dataset.studioAdmin) {
      event.preventDefault();
      openAdminTab(admin.dataset.studioAdmin);
      return;
    }

    const creator = target.closest<HTMLElement>("[data-studio-creator]");
    if (creator?.dataset.studioCreator) {
      event.preventDefault();
      openCreatorKind(creator.dataset.studioCreator, creator);
      return;
    }

    const inter = target.closest<HTMLElement>("[data-studio-inter-tab]");
    if (inter?.dataset.studioInterTab) {
      event.preventDefault();
      openInterTab(inter.dataset.studioInterTab, inter);
      return;
    }

    const nav = target.closest<HTMLElement>("[data-studio-nav]");
    if (nav) {
      markGroup(qs(".studio-topnav"), nav);
    }
  });

  document.addEventListener(EVENTS.themechange, syncTheme);
  document.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Escape") closeLedger();
  });
}

function firstUseful(...selectors: string[]): string {
  for (const selector of selectors) {
    const value = textOf(selector);
    if (value && value !== "—" && !value.startsWith("上下文 —")) return value;
  }
  return "—";
}

function syncRecentTasks(): void {
  const main = qs(".agent-stage .agent-main");
  const thread = qs(".agent-stage .agent-thread");
  if (!main || !thread) return;
  const host = thread.querySelector<HTMLElement>(".thread-inner") || thread;
  let box = document.getElementById("studioRecent");
  if (!box) {
    box = document.createElement("section");
    box.id = "studioRecent";
    box.className = "studio-recent";
    host.append(box);
  } else if (box.parentElement !== host) {
    host.append(box);
  }
  const emptyEl = thread.querySelector<HTMLElement>(".thread-empty");
  const empty = Boolean(emptyEl && !emptyEl.hidden && getComputedStyle(emptyEl).display !== "none");
  box.hidden = !empty;
  if (!empty) return;

  const source = [...document.querySelectorAll<HTMLButtonElement>("#historyList .history-item")].slice(0, 4);
  const signature = source.map((item) => item.dataset.runId || item.title || "").join("|");
  if (box.dataset.sig === signature) return;
  box.dataset.sig = signature;
  box.replaceChildren();

  const head = document.createElement("div");
  head.className = "studio-recent-head";
  const title = document.createElement("b");
  title.textContent = "最近任务";
  const count = document.createElement("span");
  count.textContent = source.length ? `最近 ${source.length} 条 · 点击恢复` : "暂无历史任务";
  head.append(title, count);
  box.append(head);

  if (!source.length) {
    const emptyNote = document.createElement("p");
    emptyNote.className = "studio-recent-empty";
    emptyNote.textContent = "完成一次助手任务后，这里会保留可恢复的记录。";
    box.append(emptyNote);
    return;
  }

  const list = document.createElement("div");
  list.className = "studio-recent-list";
  for (const item of source) {
    const runId = item.dataset.runId || "";
    const goalText = clean(item.querySelector(".history-goal")?.textContent) || "未命名任务";
    const fullGoal = clean(item.getAttribute("title")) || goalText;
    const metaParts = [...item.querySelectorAll(".history-meta span")].map((s) => clean(s.textContent)).filter(Boolean);
    const state = metaParts[0] || "任务";
    const dot = item.querySelector(".history-dot");
    const dotClass = clean(dot?.className).replace("history-dot", "").trim();

    const row = document.createElement("button");
    row.type = "button";
    row.className = "studio-recent-item";
    row.title = `打开任务：${fullGoal}`;
    if (runId) row.dataset.studioProxy = `#historyList .history-item[data-run-id="${runId}"]`;

    const mark = document.createElement("i");
    mark.className = `studio-recent-dot ${dotClass || (state.includes("失败") ? "failed" : "completed")}`.trim();
    const copy = document.createElement("span");
    copy.className = "studio-recent-copy";
    const name = document.createElement("b");
    name.textContent = fullGoal;
    const meta = document.createElement("small");
    meta.textContent = metaParts.join(" · ") || state;
    copy.append(name, meta);
    row.append(mark, copy);
    list.append(row);
  }
  box.append(list);
}

function syncData(): void {
  syncRecentTasks();
  syncOnboard();
  const contextRaw = textOf("#tokenText").replace(/^上下文\s*/, "");
  const contextLabel = contextRaw ? `上下文 ${contextRaw}` : "上下文 —";
  const tokenValue = contextRaw || "—";

  const place = firstUseful("#scenePlace", "#deckScenePlace", "#chatTitle");
  const world = firstUseful("#sceneWorld", "#deckWorldActive", "#worldActiveLabel");
  const memory = firstUseful("#deckMemorySummary", "#memoryBadge", "#memoryInjectedCount");
  const runtime = firstUseful("#deckContextText", "#tokenText", "#deckContextPct");
  const chatTitle = firstUseful("#chatTitle");
  const expressionSelect = qs<HTMLSelectElement>("#setExpressionStyle");
  const expressionLabel = clean(expressionSelect?.selectedOptions?.[0]?.textContent);
  const model = firstUseful("#sceneModel", "#modelBadge", "#agentModelName", "#deckModel");
  const statusText = firstUseful("#statusText", "#agentStatus");
  const agentStatus = firstUseful("#agentStatus", "#statusText");
  const contextPct = firstUseful("#contextPercent", "#deckContextPct");
  const sceneChat = firstUseful("#sceneChat", "#chatSelect");
  const recentCount = firstUseful("#recentCount");
  const sceneChatCount = firstUseful("#sceneChatCount");
  const usage = textOf("#usageChip").replace(/^Token\s*/, "");

  const kicker = qs(".studio-stage-kicker");
  if (kicker) {
    const subParts = [...document.querySelectorAll("#chatSub > span")].map((s) => clean(s.textContent)).filter(Boolean);
    // 没有会话时 chatSub 本身已经是引导语；kicker 只保留栏目名，避免上下两行说同一句话。
    const session = subParts.length > 1 ? subParts[subParts.length - 1] : "";
    const kickerText = session ? `主舞台 · ${session}` : "主舞台 · 当前会话";
    if (kicker.textContent !== kickerText) kicker.textContent = kickerText;
  }

  setText("studioLedgerPlace", place);
  setText("studioLedgerWorld", world);
  setText("studioLedgerMemory", memory);
  setText("studioLedgerRuntime", runtime === tokenValue ? contextLabel : runtime);
  setText("studioLedgerContext", contextLabel);
  setText("studioLedgerRole", expressionLabel && expressionLabel !== "—" ? `${chatTitle} · ${expressionLabel}` : chatTitle);
  setText("studioLedgerModel", model);
  setText("studioLedgerBranch", `已记录会话 ${recentCount} · 当前场景 ${sceneChatCount}\n回看、书签、时间线、分支与小结统一收在幕间。`);

  setText("studioStageContext", contextLabel);
  const stop = qs<HTMLElement>("#stopBtn");
  const streaming = Boolean(stop && !stop.hidden);
  const stateEl = qs("#studioStageState");
  if (stateEl) {
    const stateText = streaming ? "流式输出中" : (statusText === "已连接" ? "待命中" : statusText);
    if (stateEl.textContent !== stateText) stateEl.textContent = stateText;
    stateEl.classList.toggle("cyan", streaming);
  }

  setText("studioStatusConn", `● ${statusText}`);
  qs("#studioStatusConn")?.classList.toggle("on", statusText.includes("已连接") || statusText.includes("完成"));
  setText("studioStatusStage", `舞台：${chatTitle === "—" ? "未选择场景" : chatTitle}${sceneChat && sceneChat !== "—" ? ` · ${sceneChat}` : ""}`);
  setText("studioStatusAgent", `助手：${agentStatus}`);
  setText("studioStatusToken", usage || "—");
  setText("studioStatusContext", contextPct !== "—" ? contextPct : tokenValue);
}

let started = false;

export function initStudio(): void {
  if (started || !document.body.classList.contains("studio-ui")) return;
  started = true;
  // 片场总控台只保留「星夜放映」这一套深色配色；不再暴露点了没变化的主题轮换按钮。
  setTheme("night");
  syncTheme();
  bindActions();
  // 更多菜单会拦截冒泡，指南开关单独直绑，点完后收起菜单。
  document.querySelector<HTMLElement>('#backstageMenu [data-studio-onboard="show"]')?.addEventListener("click", () => {
    showOnboard();
    const menuBtn = document.getElementById("panelMenuBtn");
    if (menuBtn?.getAttribute("aria-expanded") === "true") menuBtn.click();
  });
  document.querySelector<HTMLElement>('#backstageMenu [data-open-capabilities]')?.addEventListener("click", () => {
    openCapabilityGuide();
  });
  syncData();
  window.setTimeout(syncData, 500);
  window.setTimeout(syncData, 1500);
  window.setInterval(() => {
    if (!document.hidden) syncData();
  }, 800);
}