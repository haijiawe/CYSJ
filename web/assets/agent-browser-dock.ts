// Agent 工作台 · 浏览器浮层与状态栏文案。
import { el } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
export function setBrowserAgentLabel(text: string, mode = "idle") {
  if (!el.browserAgent) return;
  const label = el.browserAgent.querySelector("span");
  if (label) label.textContent = text;
  el.browserAgent.classList.toggle("is-busy", mode === "busy");
  el.browserAgent.classList.toggle("is-active", mode === "active");
}

export function setBrowserDock(open: boolean, { focus = false }: { focus?: boolean } = {}) {
  if (!el.browserDock) return;
  el.browserDock.hidden = !open;
  el.agentBody?.classList.toggle("browser-open", open);
  document.querySelectorAll<HTMLElement>("[data-browser-toggle]").forEach((button) => {
    button.setAttribute("aria-expanded", String(open));
    button.classList.toggle("on", open);
  });
  if (el.browserScrim) el.browserScrim.hidden = !open;

  if (open) {
    if (!state.browserDockLoaded && el.browserFrame) {
      state.browserDockLoaded = true;
      el.browserFrame.src = "./browser?embed=1";
    }
    setBrowserAgentLabel(
      state.browserToolActive ? "Agent 正在操作浏览器" : state.streaming ? "Agent 运行中" : "Agent 待命",
      state.browserToolActive ? "active" : state.streaming ? "busy" : "idle",
    );
    if (focus) window.setTimeout(() => el.browserFrame?.focus(), 60);
  } else {
    if (state.browserDockLoaded && el.browserFrame) {
      state.browserDockLoaded = false;
      el.browserFrame.src = "about:blank";
    }
    if (el.browserPage) el.browserPage.textContent = "还没有打开页面";
    setBrowserAgentLabel("Agent 待命");
  }
}

export function updateBrowserPageLabel(data: { url?: string; title?: string; error?: string }) {
  if (!el.browserPage) return;
  const url = String(data?.url || "");
  if (!url || url === "about:blank") {
    el.browserPage.textContent = data?.error ? "浏览器不可用" : "还没有打开页面";
    return;
  }
  let host = "";
  try {
    host = new URL(url).host;
  } catch {}
  const title = String(data?.title || "").trim();
  el.browserPage.textContent = title ? `${title}${host ? ` · ${host}` : ""}` : host || url;
}

export function setPageStatus(text: string, mode = "ok") {
  const label = el.agentStatus.querySelector("span");
  if (label) label.textContent = text;
  el.agentStatus.classList.toggle("busy", mode === "busy");
  el.agentStatus.classList.toggle("error", mode === "error");
  if (mode === "busy") {
    setBrowserAgentLabel(
      state.browserToolActive ? "Agent 正在操作浏览器" : "Agent 运行中",
      state.browserToolActive ? "active" : "busy",
    );
  } else {
    setBrowserAgentLabel("Agent 待命");
  }
}


