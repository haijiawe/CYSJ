// 在主舞台内打开 Agent，而不是跳到独立页面。
//
// 页面主体仍由 /agent 提供，避免两套表单/审批逻辑漂移；这里只把
// `.agent-shell` 取回来放进舞台层，再把样式与脚本按需启用。
import { $ } from "./dom.js";
import { closeStageOverlays } from "./shell.js";

const AGENT_URL = new URL("../../agent", import.meta.url).toString();
const STYLES_ID = "agentStyles";
// 右栏直接加载源模块；带版本号，避免浏览器把上一次会话的模块缓存带进来。
const AGENT_JS_VERSION = "20261207reviewfix1";
const DOCK_WIDTH_KEY = "dimworld.agentDockWidth";
const DOCK_MIN_WIDTH = 420;
const DOCK_MAX_WIDTH = 820;

let stage = null;
let agentBtn = null;
let opening = null;
let shellLoaded = false;
let agentLoaded = false;
let stageResizeObserver = null;

function dockWidthBounds() {
  const viewport = Math.max(320, window.innerWidth || 0);
  return {
    min: Math.min(DOCK_MIN_WIDTH, Math.round(viewport * 0.55)),
    max: Math.max(DOCK_MIN_WIDTH, Math.min(DOCK_MAX_WIDTH, Math.round(viewport * 0.72))),
  };
}

function updateResizer(width) {
  const handle = stage?.querySelector(".agent-stage-resizer");
  if (!handle) return;
  const { min, max } = dockWidthBounds();
  const value = Math.round(width || stage?.getBoundingClientRect().width || 0);
  handle.setAttribute("aria-valuemin", String(min));
  handle.setAttribute("aria-valuemax", String(max));
  handle.setAttribute("aria-valuenow", String(value));
  handle.setAttribute("aria-valuetext", `${value} 像素`);
}

function applyDockWidth(width, { persist = false } = {}) {
  if (!stage) return 0;
  const { min, max } = dockWidthBounds();
  const next = Math.max(min, Math.min(max, Math.round(width)));
  document.documentElement.style.setProperty("--agent-dock-w", `${next}px`);
  updateResizer(next);
  if (persist) {
    try {
      localStorage.setItem(DOCK_WIDTH_KEY, String(next));
    } catch (_) {}
  }
  return next;
}

function restoreDockWidth() {
  try {
    const saved = Number(localStorage.getItem(DOCK_WIDTH_KEY));
    if (Number.isFinite(saved) && saved > 0) applyDockWidth(saved);
  } catch (_) {}
}

function resetDockWidth() {
  document.documentElement.style.removeProperty("--agent-dock-w");
  try {
    localStorage.removeItem(DOCK_WIDTH_KEY);
  } catch (_) {}
  updateResizer(stage?.getBoundingClientRect().width || 0);
}

function onDockResizeKey(event) {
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

function startDockResize(event) {
  if (!stage || (event.button !== undefined && event.button !== 0)) return;
  event.preventDefault();
  const handle = event.currentTarget;
  const startX = event.clientX;
  const startWidth = stage.getBoundingClientRect().width;
  const pointerId = event.pointerId;
  try {
    handle.setPointerCapture?.(pointerId);
  } catch (_) {}
  document.body.classList.add("agent-resizing");
  let finished = false;
  let pendingWidth = startWidth;

  const move = (moveEvent) => {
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
  handle.addEventListener("dblclick", (event) => {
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

function setStyles(active) {
  const link = document.getElementById(STYLES_ID);
  if (link) link.media = active ? "all" : "not all";
}

function syncViewButtons() {
  const read = $(".app")?.classList.contains("is-read");
  const stageBtn = $("#stageViewBtn");
  const readBtn = $("#readViewBtn");
  stageBtn?.classList.toggle("on", !read);
  readBtn?.classList.toggle("on", read);
  stageBtn?.setAttribute("aria-pressed", String(!read));
  readBtn?.setAttribute("aria-pressed", String(read));
}

function setAgentButton(active) {
  if (!agentBtn) return;
  agentBtn.classList.toggle("on", active);
  agentBtn.setAttribute("aria-expanded", String(active));
  agentBtn.setAttribute("title", active ? "收起 Agent 工作台" : "进入 Agent 工作台");
  if (active) agentBtn.setAttribute("aria-current", "page");
  else agentBtn.removeAttribute("aria-current");
}

function showLoading() {
  if (!stage || shellLoaded) return;
  const note = document.createElement("div");
  note.className = "agent-stage-loading";
  const text = document.createElement("p");
  text.textContent = "正在装载 Agent 工作台…";
  const fallback = document.createElement("a");
  fallback.href = "./agent";
  fallback.textContent = "一直停在这里？在独立页面打开";
  note.append(text, fallback);
  stage.replaceChildren(note);
}

let shellPromise = null;

function loadShell() {
  if (!stage || shellLoaded) return Promise.resolve();
  if (shellPromise) return shellPromise;
  showLoading();
  shellPromise = (async () => {
    const response = await fetch(AGENT_URL, {
      credentials: "same-origin",
      headers: { accept: "text/html" },
    });
    if (!response.ok) throw new Error(`Agent 页面返回 ${response.status}`);
    const html = await response.text();
    const doc = new DOMParser().parseFromString(html, "text/html");
    const shell = doc.querySelector(".agent-shell");
    if (!shell) throw new Error("Agent 页面缺少 .agent-shell");
    shell.querySelector(".agent-topbar")?.remove();
    document.adoptNode(shell);
    stage.replaceChildren(shell);
    const headActions = shell.querySelector(".head-actions");
    if (headActions) {
      const browser = document.createElement("button");
      browser.type = "button";
      browser.className = "ghost-btn agent-stage-browser-btn";
      browser.textContent = "浏览器";
      browser.title = "打开/收起内置浏览器";
      browser.dataset.browserToggle = "";
      browser.setAttribute("aria-controls", "agentBrowserDock");
      browser.setAttribute("aria-expanded", "false");
      browser.addEventListener("click", () => {
        document.dispatchEvent(new CustomEvent("dimworld:toggle-browser"));
      });
      const close = document.createElement("button");
      close.type = "button";
      close.className = "agent-stage-close";
      close.textContent = "×";
      close.title = "收起 Agent 工作台";
      close.setAttribute("aria-label", "收起 Agent 工作台");
      close.addEventListener("click", closeAgent);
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
  // 用绝对 URL 带版本号，绕开动态 import 的模块缓存；esbuild 看到变量
  // 会保留运行时 import，不再尝试把它打进主包。
  const url = new URL(`../agent.js?v=${AGENT_JS_VERSION}`, import.meta.url).href;
  await import(url);
  agentLoaded = true;
}

function showError(message) {
  if (!stage) return;
  shellLoaded = false;
  const box = document.createElement("div");
  box.className = "agent-stage-error";
  const text = document.createElement("p");
  text.textContent = `Agent 工作台装载失败：${message}`;
  const fallback = document.createElement("a");
  fallback.href = "./agent";
  fallback.textContent = "在独立页面打开";
  box.append(text, fallback);
  stage.replaceChildren(box);
}

export function openAgent() {
  if (!stage) return;
  // 打开 Agent 时收起后台/设定师/幕间等浮层；设定师是 Agent 的预设
  // 角色，回到通用 Agent 时只收起角色浮层，不再切换整列宽度。
  closeStageOverlays();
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
  $("#stageViewBtn")?.classList.remove("on");
  $("#readViewBtn")?.classList.remove("on");

  if (shellLoaded) {
    ensureResizer();
    updateResizer(stage.getBoundingClientRect().width);
    requestAnimationFrame(() => updateResizer(stage?.getBoundingClientRect().width || 0));
    if (!agentLoaded) {
      loadAgentApp().catch((err) => {
        console.error("Agent 工作台脚本装载失败", err);
        showError(err.message || String(err));
      });
    }
    return;
  }
  if (opening) return;
  opening = loadShell()
    .then(() => {
      if (stage && !stage.hidden) {
        return loadAgentApp().catch((err) => {
          console.error("Agent 工作台脚本装载失败", err);
          showError(err.message || String(err));
        });
      }
    })
    .catch((err) => {
      console.error("Agent 工作台页面装载失败", err);
      showError(err.message || String(err));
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
  document.body.classList.remove("agent-stage-open");
  setStyles(false);
  setAgentButton(false);
  syncViewButtons();
  if (hadFocus) agentBtn?.focus({ preventScroll: true });
}

function warmShell() {
  if (!stage || shellLoaded || !stage.hidden) return;
  const run = () => {
    if (stage?.hidden && !shellLoaded) loadShell().catch(() => {});
  };
  if ("requestIdleCallback" in window) {
    window.requestIdleCallback(run, { timeout: 2500 });
  } else {
    window.setTimeout(run, 1500);
  }
}

export function initAgentStage() {
  stage = $("#agentStage");
  agentBtn = $("#agentBtn");
  if (!stage || !agentBtn) return;

  restoreDockWidth();
  window.addEventListener("resize", () => {
    const raw = document.documentElement.style.getPropertyValue("--agent-dock-w");
    if (!raw || stage.hidden) return;
    const width = parseFloat(raw);
    if (Number.isFinite(width)) applyDockWidth(width);
  });

  agentBtn.addEventListener("click", (event) => {
    if (!stage.hidden) {
      event.preventDefault();
      closeAgent();
      return;
    }
    // 没有脚本兜底时，保留 href 的独立页入口。
    event.preventDefault();
    openAgent();
  });
  for (const link of document.querySelectorAll(".menu-agent-link, #drawerAgentBtn")) {
    link.addEventListener("click", (event) => {
      event.preventDefault();
      openAgent();
    });
  }

  $("#stageViewBtn")?.addEventListener("click", closeAgent);
  $("#readViewBtn")?.addEventListener("click", closeAgent);
  for (const id of ["#interBtn", "#backstageBtn", "#panelMenuBtn"]) {
    $(id)?.addEventListener("click", closeAgent);
  }
  document.addEventListener("keydown", (event) => {
    if (event.key !== "Escape" || stage.hidden) return;
    if (document.querySelector(".app.creator-from-agent")) {
      document.dispatchEvent(new CustomEvent("dimworld:close-creator"));
      return;
    }
    closeAgent();
  });
  document.addEventListener("dimworld:open-creator", () => {
    // 设定师复用 Agent 的右侧列，不再关掉 Agent 再单开一列。
    setAgentButton(true);
  });
  document.addEventListener("dimworld:open-agent", () => {
    if (stage) openAgent();
  });

  // 入口链接即使还没被脚本接管，也先落回主舞台的 ?agent=1，而不是跳到
  // 独立 /agent 页。脚本启动后在这里自动打开右栏，并把参数从地址栏清掉。
  if (new URLSearchParams(location.search).get("agent") === "1") {
    history.replaceState(null, "", `${location.pathname}${location.hash}`);
    openAgent();
  }
  warmShell();
}








