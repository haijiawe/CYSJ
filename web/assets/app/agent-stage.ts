import { EVENTS } from "../events.ts";
// 在主舞台内打开 Agent，不提供独立页面。
//
// 标记片段由 /agent-shell.html 提供，只把 `.agent-shell` 取回来放进主舞台右侧层，
// 再把样式与脚本按需启用，避免两套表单/审批逻辑漂移。
import { $ } from "./dom.ts";
import { closeStageOverlays } from "./shell.ts";
import { errorMessage } from "./api.ts";


const AGENT_URL = new URL("../../agent-shell.html", import.meta.url).toString();
const STYLES_ID = "agentStyles";
// 右栏加载已构建的 Agent bundle；不带手写版本号，静态资源策略会让浏览器每次校验新鲜度。
// 不能直接 import agent.ts：生产目录只发布 dist，不发布源码，动态 import 会 404。
const DOCK_WIDTH_KEY = "dimworld.agentDockWidth";
const DOCK_COLLAPSED_KEY = "dimworld.agentDockCollapsed";
const DOCK_MIN_WIDTH = 300;
const DOCK_MAX_WIDTH = 640;
const DESKTOP_QUERY = "(min-width: 961px)";

function isDesktopLayout() {
  return typeof window.matchMedia === "function" && window.matchMedia(DESKTOP_QUERY).matches;
}

let stage: HTMLElement | null = null;
let agentBtn: HTMLButtonElement | null = null;
let agentStub: HTMLButtonElement | null = null;
let opening: Promise<void> | null = null;
let shellLoaded = false;
let agentLoaded = false;
let stageResizeObserver: ResizeObserver | null = null;

function dockWidthBounds() {
  const viewport = Math.max(320, window.innerWidth || 0);
  return {
    min: Math.min(DOCK_MIN_WIDTH, Math.round(viewport * 0.55)),
    max: Math.max(DOCK_MIN_WIDTH, Math.min(DOCK_MAX_WIDTH, Math.round(viewport * 0.72))),
  };
}

function updateResizer(width: number) {
  const handle = stage?.querySelector(".agent-stage-resizer");
  if (!handle) return;
  const { min, max } = dockWidthBounds();
  const value = Math.round(width || stage?.getBoundingClientRect().width || 0);
  handle.setAttribute("aria-valuemin", String(min));
  handle.setAttribute("aria-valuemax", String(max));
  handle.setAttribute("aria-valuenow", String(value));
  handle.setAttribute("aria-valuetext", `${value} 像素`);
}

function applyDockWidth(width: number, { persist = false }: { persist?: boolean } = {}) {
  if (!stage) return 0;
  const { min, max } = dockWidthBounds();
  const next = Math.max(min, Math.min(max, Math.round(width)));
  document.documentElement.style.setProperty("--agent-dock-w", `${next}px`);
  updateResizer(next);
  if (persist) {
    try {
      localStorage.setItem(DOCK_WIDTH_KEY, String(next));
    } catch {}
  }
  return next;
}

function restoreDockWidth() {
  try {
    const saved = Number(localStorage.getItem(DOCK_WIDTH_KEY));
    if (Number.isFinite(saved) && saved > 0) applyDockWidth(saved);
  } catch {}
}

function resetDockWidth() {
  document.documentElement.style.removeProperty("--agent-dock-w");
  try {
    localStorage.removeItem(DOCK_WIDTH_KEY);
  } catch {}
  updateResizer(stage?.getBoundingClientRect().width || 0);
}

function onDockResizeKey(event: KeyboardEvent) {
  if (!stage) return;
  const current = stage.getBoundingClientRect().width;
  const step = event.shiftKey ? 48 : 16;
  if (event.key === "ArrowLeft") {
    applyDockWidth(current + step, { persist: true });
  } else if (event.key === "ArrowRight") {
    applyDockWidth(current - step, { persist: true });
  } else if (event.key === "Home") {
    resetDockWidth();
  } else {
    return;
  }
  event.preventDefault();
}

function startDockResize(event: PointerEvent) {
  if (!stage || (event.button !== undefined && event.button !== 0)) return;
  event.preventDefault();
  const handle = event.currentTarget as HTMLElement;
  const startX = event.clientX;
  const startWidth = stage.getBoundingClientRect().width;
  const pointerId = event.pointerId;
  try {
    handle.setPointerCapture?.(pointerId);
  } catch {}
  document.body.classList.add("agent-resizing");
  let finished = false;
  let pendingWidth = startWidth;

  const move = (moveEvent: PointerEvent) => {
    pendingWidth = applyDockWidth(startWidth + startX - moveEvent.clientX);
  };
  const finish = () => {
    if (finished) return;
    finished = true;
    document.body.classList.remove("agent-resizing");
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", finish);
    window.removeEventListener("pointercancel", finish);
    applyDockWidth(pendingWidth, { persist: true });
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", finish);
  window.addEventListener("pointercancel", finish);
}

function ensureResizer() {
  if (!stage || stage.querySelector(".agent-stage-resizer")) return;
  const handle = document.createElement("button");
  handle.type = "button";
  handle.className = "agent-stage-resizer";
  handle.setAttribute("role", "separator");
  handle.setAttribute("aria-orientation", "vertical");
  handle.setAttribute("aria-label", "调整 Agent 面板宽度");
  handle.title = "拖动调整宽度，双击恢复默认";
  handle.addEventListener("pointerdown", startDockResize);
  handle.addEventListener("dblclick", (event: MouseEvent) => {
    event.preventDefault();
    resetDockWidth();
  });
  handle.addEventListener("keydown", onDockResizeKey);
  stage.append(handle);
  if (!stageResizeObserver && typeof ResizeObserver === "function") {
    stageResizeObserver = new ResizeObserver(() => {
      updateResizer(stage?.getBoundingClientRect().width || 0);
    });
    stageResizeObserver.observe(stage);
  }
  updateResizer(stage.getBoundingClientRect().width || 0);
  requestAnimationFrame(() => updateResizer(stage?.getBoundingClientRect().width || 0));
}

const AGENT_CSS_HREF = new URL("assets/dist/agent.bundle.css", document.baseURI).href;

function setStyles(active: boolean) {
  let link = document.getElementById(STYLES_ID) as HTMLLinkElement | null;
  if (active && !link) {
    link = document.createElement("link");
    link.id = STYLES_ID;
    link.rel = "stylesheet";
    link.href = AGENT_CSS_HREF;
    document.head.append(link);
  }
  if (link) link.media = active ? "all" : "not all";
}

function setAgentButton(active: boolean) {
  if (!agentBtn) return;
  const desktop = isDesktopLayout();
  agentBtn.classList.toggle("on", active);
  agentBtn.setAttribute("aria-expanded", String(active));
  agentStub?.setAttribute("aria-expanded", String(active));
  if (desktop) {
    agentBtn.setAttribute("title", active ? "Agent 已停靠在右侧" : "打开 Agent 工作台");
    agentBtn.removeAttribute("aria-current");
  } else {
    agentBtn.setAttribute("title", active ? "收起 Agent 工作台" : "进入 Agent 工作台");
    if (active) agentBtn.setAttribute("aria-current", "page");
    else agentBtn.removeAttribute("aria-current");
  }
}

function readDockCollapsed() {
  try {
    return localStorage.getItem(DOCK_COLLAPSED_KEY) === "1";
  } catch {
    return false;
  }
}

function saveDockCollapsed(collapsed: boolean) {
  try {
    if (collapsed) localStorage.setItem(DOCK_COLLAPSED_KEY, "1");
    else localStorage.removeItem(DOCK_COLLAPSED_KEY);
  } catch {}
}

/** 桌面端收起：保留右侧竖栏入口，主舞台自动让出宽度。 */
function applyCollapsedDock() {
  const app = $("#appRoot");
  if (!stage || !app) return;
  app.classList.add("agent-collapsed");
  stage.hidden = true;
  stage.classList.remove("open");
  document.body.classList.remove("agent-stage-open");
  setStyles(false);
  setAgentButton(false);
  agentStub?.setAttribute("aria-expanded", "false");
  agentStub?.setAttribute("title", "展开助手");
  agentStub?.setAttribute("aria-label", "展开助手");
}

function collapseAgent() {
  if (!stage || stage.hidden) return;
  if (!isDesktopLayout()) {
    closeAgent();
    return;
  }
  closeStageOverlays();
  applyCollapsedDock();
  saveDockCollapsed(true);
  agentStub?.focus({ preventScroll: true });
}

function showLoading() {
  if (!stage || shellLoaded) return;
  const note = document.createElement("div");
  note.className = "agent-stage-loading";
  const text = document.createElement("p");
  text.textContent = "正在装载 Agent 工作台…";
  note.append(text);
  stage.replaceChildren(note);
}

let shellPromise: Promise<void> | null = null;

function loadShell() {
  if (!stage || shellLoaded) return Promise.resolve();
  if (shellPromise) return shellPromise;
  showLoading();
  shellPromise = (async () => {
    const response = await fetch(AGENT_URL, {
      credentials: "same-origin",
      cache: "no-cache",
      headers: { accept: "text/html" },
    });
    if (!response.ok) throw new Error(`Agent 片段返回 ${response.status}`);
    const html = await response.text();
    const doc = new DOMParser().parseFromString(html, "text/html");
    const shell = doc.querySelector(".agent-shell");
    if (!shell) throw new Error("Agent 片段缺少 .agent-shell");
    shell.querySelector(".agent-topbar")?.remove();
    document.adoptNode(shell);
    stage.replaceChildren(shell);
    const headActions = shell.querySelector(".head-actions");
    if (headActions) {
      const browser = document.createElement("button");
      browser.type = "button";
      browser.id = "agentBrowserToggle";
      browser.className = "ghost-btn agent-stage-browser-btn";
      browser.textContent = "浏览器";
      browser.title = "打开/收起内置浏览器";
      browser.dataset.browserToggle = "";
      browser.setAttribute("aria-controls", "agentBrowserDock");
      browser.setAttribute("aria-expanded", "false");
      // 点击行为由 Agent bundle 按 #agentBrowserToggle 绑定，这里不再转发事件，避免一次点击切换两次。
      const close = document.createElement("button");
      close.type = "button";
      close.className = "agent-stage-close";
      close.title = "收起助手到右侧栏";
      close.setAttribute("aria-label", "收起助手到右侧栏");
      close.innerHTML = '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="3" y="4" width="18" height="16" rx="3"/><path d="M15 4v16"/><path d="m8 9 3 3-3 3"/></svg>';
      close.addEventListener("click", () => {
        if (isDesktopLayout()) collapseAgent();
        else closeAgent();
      });
      headActions.append(browser, close);
    }
    ensureResizer();
    shellLoaded = true;
  })().finally(() => {
    shellPromise = null;
  });
  return shellPromise;
}

async function loadAgentApp() {
  if (agentLoaded) return;
  // 用绝对 URL 动态 import；不带手写版本号，由静态资源缓存策略保证新鲜度。
  // esbuild 看到变量会保留运行时 import，不再尝试把它打进主包。
  const url = new URL("../dist/agent.bundle.js", import.meta.url).href;
  await import(url);
  agentLoaded = true;
}

function showError(message: string) {
  if (!stage) return;
  shellLoaded = false;
  const box = document.createElement("div");
  box.className = "agent-stage-error";
  const text = document.createElement("p");
  text.textContent = `Agent 工作台装载失败：${message}`;
  const hint = document.createElement("p");
  hint.textContent = "请刷新页面重试。";
  box.append(text, hint);
  stage.replaceChildren(box);
}

export function openAgent() {
  if (!stage) return;
  // 打开 Agent 时收起后台/设定师/幕间等浮层；设定师是 Agent 的预设
  // 角色，回到通用 Agent 时只收起角色浮层，不再切换整列宽度。
  closeStageOverlays();
  $("#appRoot")?.classList.remove("agent-collapsed");
  if (isDesktopLayout()) saveDockCollapsed(false);
  agentStub?.setAttribute("title", "展开助手");
  agentStub?.setAttribute("aria-label", "展开助手");
  setAgentButton(true);
  if (!stage.hidden) {
    stage.focus({ preventScroll: true });
    return;
  }
  setStyles(true);
  document.body.classList.add("agent-stage-open");
  stage.hidden = false;
  const customWidth = parseFloat(document.documentElement.style.getPropertyValue("--agent-dock-w"));
  if (Number.isFinite(customWidth)) applyDockWidth(customWidth);
  stage.tabIndex = -1;
  stage.focus({ preventScroll: true });

  if (shellLoaded) {
    ensureResizer();
    updateResizer(stage.getBoundingClientRect().width);
    requestAnimationFrame(() => updateResizer(stage?.getBoundingClientRect().width || 0));
    if (!agentLoaded) {
      loadAgentApp().catch((err: unknown) => {
        console.error("Agent 工作台脚本装载失败", err);
        showError(errorMessage(err) || String(err));
      });
    }
    return;
  }
  if (opening) return;
  opening = loadShell()
    .then(() => {
      if (stage && !stage.hidden) {
        return loadAgentApp().catch((err: unknown) => {
          console.error("Agent 工作台脚本装载失败", err);
          showError(errorMessage(err) || String(err));
        });
      }
    })
    .catch((err: unknown) => {
      console.error("Agent 工作台页面装载失败", err);
      showError(errorMessage(err) || String(err));
    })
    .finally(() => {
      opening = null;
    });
}

export function closeAgent() {
  if (!stage || stage.hidden) return;
  const hadFocus = stage.contains(document.activeElement)
    || !!$("#creatorPanel")?.contains(document.activeElement);
  closeStageOverlays();
  stage.hidden = true;
  $("#appRoot")?.classList.remove("agent-collapsed");
  document.body.classList.remove("agent-stage-open");
  setStyles(false);
  setAgentButton(false);
  if (hadFocus) agentBtn?.focus({ preventScroll: true });
}

function warmShell() {
  if (!stage || shellLoaded || !stage.hidden) return;
  const run = () => {
    if (stage?.hidden && !shellLoaded) loadShell().catch((err: unknown) => { console.warn("后台操作失败，已忽略", err); });
  };
  if ("requestIdleCallback" in window) {
    window.requestIdleCallback(run, { timeout: 2500 });
  } else {
    globalThis.setTimeout(run, 1500);
  }
}

export function initAgentStage() {
  stage = $<HTMLElement>("#agentStage");
  agentBtn = $<HTMLButtonElement>("#agentBtn");
  agentStub = $<HTMLButtonElement>("#deckAgentStub");
  if (!stage || !agentBtn) return;

  restoreDockWidth();
  window.addEventListener("resize", () => {
    const raw = document.documentElement.style.getPropertyValue("--agent-dock-w");
    if (!raw || stage?.hidden) return;
    const width = parseFloat(raw);
    if (Number.isFinite(width)) applyDockWidth(width);
  });

  agentStub?.addEventListener("click", (event: MouseEvent) => {
    event.preventDefault();
    openAgent();
    agentStub?.blur();
  });
  agentBtn.addEventListener("click", (event: MouseEvent) => {
    event.preventDefault();
    // 桌面端 Agent 常驻右侧：按钮只负责聚焦，不再关闭面板。
    if (isDesktopLayout()) {
      openAgent();
      return;
    }
    if (!stage?.hidden) {
      closeAgent();
      return;
    }
    openAgent();
  });
  $("#drawerAgentBtn")?.addEventListener("click", (event: MouseEvent) => {
    event.preventDefault();
    openAgent();
  });

  $("#panelMenuBtn")?.addEventListener("click", () => {
    if (!isDesktopLayout()) closeAgent();
  }, { capture: true });
  document.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key !== "Escape" || stage?.hidden) return;
    if (document.querySelector(".app.creator-from-agent")) {
      document.dispatchEvent(new CustomEvent(EVENTS.closeCreator));
      return;
    }
    if (isDesktopLayout()) return;
    closeAgent();
  });
  document.addEventListener(EVENTS.openCreator, () => {
    // 设定师复用 Agent 的右侧列，不再关掉 Agent 再单开一列。
    setAgentButton(true);
  });
  document.addEventListener(EVENTS.openAgent, () => {
    if (stage) openAgent();
  });

  // 入口链接即使还没被脚本接管，也先落回主舞台的 ?agent=1，而不是跳到
  // 独立 /agent 页。脚本启动后在这里自动打开右栏，并把参数从地址栏清掉。
  const params = new URLSearchParams(location.search);
  if (params.get("agent") === "1") {
    params.delete("agent");
    const query = params.toString();
    history.replaceState(null, "", `${location.pathname}${query ? `?${query}` : ""}${location.hash}`);
    openAgent();
  } else if (isDesktopLayout()) {
    // 桌面端默认停靠右侧；用户上次主动收起时保留竖栏，不强行展开。
    if (readDockCollapsed()) applyCollapsedDock();
    else openAgent();
  }
  if (typeof window.matchMedia === "function") {
    const mq = window.matchMedia(DESKTOP_QUERY);
    const syncDock = () => {
      if (mq.matches) {
        if (readDockCollapsed()) applyCollapsedDock();
        else {
          $("#appRoot")?.classList.remove("agent-collapsed");
          openAgent();
        }
      } else if (stage && !stage.hidden) {
        closeAgent();
      }
    };
    if (typeof mq.addEventListener === "function") mq.addEventListener("change", syncDock);
    else mq.addListener(syncDock);
  }
  warmShell();
}










