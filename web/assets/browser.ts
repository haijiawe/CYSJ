// 项目内置浏览器：轮询受控 Chrome 的截图与可交互元素。
// 目标网站不嵌 iframe——跨站页面会被 X-Frame-Options / CSP 拦掉；这里走 CDP 截图，
// 点击、输入和 Agent 的 browser.* 共用同一个 Chrome 会话。
// `?embed=1` 时由 /agent 的右侧分栏承载，页面会隐藏自己的顶栏并把状态回传给父页面。

import { errorMessage, apiUrl, assetUrl, getJSON, postJSON, toast } from "./shared.ts";
import { initThemePicker } from "./theme.ts";
import { askConfirm } from "./dialog-overlay.ts";

// 嵌入态的 class 已由 head 里的 browser-embed.js 在首屏样式前加好，这里只读取。
const embed = document.documentElement.classList.contains("browser-embed");
const $ = <T extends HTMLElement = HTMLElement>(id: string): T => document.getElementById(id) as T;

interface BrowserElementInfo {
  tag?: string;
  selector?: string;
  text?: string;
  name?: string;
  href?: string;
  type?: string;
  [key: string]: unknown;
}

interface BrowserScreenshot {
  url?: string;
  viewport_width?: number;
  viewport_height?: number;
  width?: number;
  height?: number;
  [key: string]: unknown;
}

interface BrowserPageState {
  url?: string;
  title?: string;
  screenshot?: BrowserScreenshot | null;
  elements?: BrowserElementInfo[];
  [key: string]: unknown;
}

const el = {
  back: $<HTMLButtonElement>("browserBack"),
  forward: $<HTMLButtonElement>("browserForward"),
  reload: $<HTMLButtonElement>("browserReload"),
  scrollUp: $<HTMLButtonElement>("browserScrollUp"),
  scrollDown: $<HTMLButtonElement>("browserScrollDown"),
  addressForm: $<HTMLFormElement>("browserAddressForm"),
  address: $<HTMLInputElement>("browserAddress"),
  status: $("browserStatus"),
  newTab: $<HTMLButtonElement>("browserNewTab"),
  shotWrap: $("browserShotWrap"),
  shot: $<HTMLImageElement>("browserShot"),
  empty: $("browserEmpty"),
  shotHint: $("browserShotHint"),
  viewportMeta: $("browserViewportMeta"),
  elements: $("browserElements"),
  elementCount: $("browserElementCount"),
  typeText: $<HTMLInputElement>("browserTypeText"),
  typeSend: $<HTMLButtonElement>("browserTypeSend"),
  typeSubmit: $<HTMLInputElement>("browserTypeSubmit"),
  closeChrome: $<HTMLButtonElement>("browserCloseChrome"),
};

const state = {
  busy: false,
  polling: false,
  selected: null as string | null,
  addressDirty: false,
  viewport: { width: 0, height: 0 },
  currentUrl: "",
  title: "",
  lastError: "",
};

function setStatus(text: string, kind = "ok") {
  const label = el.status?.querySelector("span");
  if (label) label.textContent = text;
  el.status?.classList.toggle("is-error", kind === "error");
  el.status?.classList.toggle("is-busy", kind === "busy");
}

/// 嵌入 /agent 时把当前页面状态回传给父页面，父页面只做标题/状态展示，
/// 不复制任何浏览器操作，避免出现第二套会话。
function notifyParent(extra: Record<string, unknown> = {}) {
  if (!embed || window.parent === window) return;
  try {
    window.parent.postMessage(
      {
        type: "dimworld-browser-state",
        url: state.currentUrl,
        title: state.title,
        busy: state.busy,
        error: state.lastError,
        ...extra,
      },
      window.location.origin,
    );
  } catch {}
}

function setBusy(value: boolean) {
  el.typeSend.disabled = value;
  el.back.disabled = value;
  el.forward.disabled = value;
  el.reload.disabled = value;
  el.scrollUp.disabled = value;
  el.scrollDown.disabled = value;
}

function normalizeAddress(raw: unknown) {
  let value = String(raw || "").trim();
  if (!value) return "";
  if (/^https?:\/\//i.test(value)) return value;
  if (/^(localhost|127\.0\.0\.1|\[::1\])(:\d+)?(\/|$)/i.test(value)) return `http://${value}`;
  if (/^[\w.-]+:\d+(\/|$)/.test(value)) return `http://${value}`;
  return `https://${value}`;
}

function displayUrl(url: unknown) {
  const text = String(url || "");
  return text === "about:blank" ? "" : text;
}

function setEmpty(title: string, detail: string) {
  el.empty.hidden = false;
  el.shot.hidden = true;
  el.shotHint.hidden = true;
  el.shotWrap.classList.remove("is-clickable");
  const heading = el.empty.querySelector("h2");
  const paragraph = el.empty.querySelector("p");
  if (heading && title) heading.textContent = title;
  if (paragraph && detail) paragraph.textContent = detail;
}

function renderElements(elements: BrowserElementInfo[], blank = false) {
  const list = Array.isArray(elements) ? elements.slice(0, 60) : [];
  el.elementCount.textContent = String(list.length);
  el.elements.replaceChildren();
  if (!list.length) {
    const empty = document.createElement("p");
    empty.className = "browser-side-empty";
    empty.textContent = blank
      ? "打开一个页面后，这里会出现可操作元素。"
      : "这个页面没有可操作元素；可以直接点左侧画面。";
    el.elements.append(empty);
    return;
  }
  for (const item of list) {
    const tag = String(item?.tag || "?").toLowerCase();
    const selector = String(item?.selector || "");
    if (!selector) continue;
    const text = String(item?.text || item?.name || item?.href || "").replace(/\s+/g, " ").trim();
    const row = document.createElement("div");
    row.className = "browser-element";
    row.dataset.selector = selector;

    const tagEl = document.createElement("span");
    tagEl.className = "browser-element-tag";
    tagEl.textContent = tag;

    const copy = document.createElement("div");
    copy.className = "browser-element-copy";
    const title = document.createElement("b");
    title.textContent = text || "(无文字)";
    title.title = text || selector;
    const sub = document.createElement("small");
    sub.textContent = selector;
    sub.title = selector;
    copy.append(title, sub);

    const button = document.createElement("button");
    button.type = "button";
    const isInput = tag === "input" || tag === "textarea" || tag === "select";
    const isChoice = tag === "input" && /^(checkbox|radio|file|submit|button)$/i.test(String(item?.type || ""));
    if (isInput && !isChoice) {
      button.textContent = state.selected === selector ? "已选中" : "选中";
      button.classList.toggle("is-on", state.selected === selector);
      button.addEventListener("click", () => {
        state.selected = selector;
        el.typeText.placeholder = `填入 ${textareaLabel(item)}`;
        el.typeText.focus();
        renderElements(elements);
      });
    } else {
      button.textContent = "点击";
      button.addEventListener("click", () => {
        void act({ action: "click", selector }, "正在点击…");
      });
    }

    row.append(tagEl, copy, button);
    el.elements.append(row);
  }
}

function textareaLabel(item: BrowserElementInfo) {
  const text = String(item?.text || item?.name || "").replace(/\s+/g, " ").trim();
  return text ? `“${text.slice(0, 24)}”` : String(item?.tag || "输入框");
}

function applyState(data: BrowserPageState) {
  const screenshot = data?.screenshot || null;
  const url = String(data?.url || "");
  const isBlank = !url || url === "about:blank";
  if (url !== state.currentUrl) state.selected = null;
  state.currentUrl = url;
  state.title = String(data?.title || "").trim();
  if (document.activeElement !== el.address || !state.addressDirty) {
    el.address.value = displayUrl(url);
    if (document.activeElement !== el.address) state.addressDirty = false;
  }
  el.newTab.disabled = !displayUrl(url);

  if (screenshot?.url && !isBlank) {
    const width = Number(screenshot.viewport_width || screenshot.width || 0);
    const height = Number(screenshot.viewport_height || screenshot.height || 0);
    state.viewport = { width, height };
    el.viewportMeta.textContent = width && height ? `${width} × ${height}` : "";
    const nextSrc = assetUrl(screenshot.url);
    if (el.shot.src !== nextSrc) {
      el.shot.src = nextSrc;
    }
    el.shot.hidden = false;
    el.empty.hidden = true;
    el.shotHint.hidden = false;
    el.shotWrap.classList.add("is-clickable");
  } else {
    el.shot.hidden = true;
    el.shotHint.hidden = true;
    el.shotWrap.classList.remove("is-clickable");
    setEmpty("还没有打开页面", "地址栏输入网址，或让 Agent 调用 browser.open。它打开的页面会出现在这里。");
    el.viewportMeta.textContent = "";
  }

  renderElements(data.elements || [], isBlank);
  if (isBlank) {
    setStatus("受控 Chrome 已就绪 · 输入网址", "ok");
    state.lastError = "";
    notifyParent();
    return;
  }
  const host = (() => {
    try {
      return new URL(url).host || "新标签页";
    } catch {
      return "新标签页";
    }
  })();
  setStatus(`已连接 · ${host}`, "ok");
  state.lastError = "";
  notifyParent();
}

async function refresh({ silent = false }: { silent?: boolean } = {}) {
  if (state.busy || state.polling) return;
  state.polling = true;
  try {
    const data = await getJSON<BrowserPageState>("api/agent/browser");
    applyState(data);
  } catch (error: unknown) {
    const message = errorMessage(error) || "浏览器连接失败";
    if (!silent || message !== state.lastError) {
      setStatus(message, "error");
      if (!state.currentUrl) {
        setEmpty(
          "浏览器不可用",
          `${message}。检查本机 Chrome/Node 是否可用，以及运行设置 → 工具目录里的 browser 扩展是否开启。`,
        );
      }
    }
    state.lastError = message;
    notifyParent({ error: message });
  } finally {
    state.polling = false;
  }
}

async function act(payload: Record<string, unknown>, busyText = "正在操作…") {
  if (state.busy) return;
  state.busy = true;
  setBusy(true);
  setStatus(busyText, "busy");
  notifyParent({ busy: true });
  try {
    const data = await postJSON<{ state?: BrowserPageState }>("api/agent/browser/action", payload);
    if (data?.state) applyState(data.state);
    else if (payload.action === "close") {
      state.currentUrl = "";
      state.title = "";
      state.selected = null;
      el.address.value = "";
      setEmpty("受控 Chrome 已关闭", "下次打开页面时会重新启动一个受控 Chrome。");
      setStatus("已关闭", "ok");
      el.viewportMeta.textContent = "";
      renderElements([], true);
      notifyParent();
    }
  } catch (error: unknown) {
    toast(errorMessage(error) || "浏览器操作失败", true);
    setStatus(errorMessage(error) || "浏览器操作失败", "error");
    notifyParent({ error: errorMessage(error) || "浏览器操作失败" });
  } finally {
    state.busy = false;
    setBusy(false);
    notifyParent({ busy: false });
  }
}

function bind() {
  el.address.addEventListener("input", () => {
    state.addressDirty = true;
  });
  el.addressForm.addEventListener("submit", (event: SubmitEvent) => {
    event.preventDefault();
    const url = normalizeAddress(el.address.value);
    if (!url) return;
    state.addressDirty = false;
    el.address.value = url;
    void act({ action: "open", url }, "正在打开…");
  });

  el.back.addEventListener("click", () => void act({ action: "back" }, "正在后退…"));
  el.forward.addEventListener("click", () => void act({ action: "forward" }, "正在前进…"));
  el.reload.addEventListener("click", () => void act({ action: "reload" }, "正在刷新…"));
  el.scrollUp.addEventListener("click", () => void act({ action: "scroll", dy: -600 }, "正在向上滚动…"));
  el.scrollDown.addEventListener("click", () => void act({ action: "scroll", dy: 600 }, "正在向下滚动…"));

  el.newTab.addEventListener("click", () => {
    if (!displayUrl(state.currentUrl)) return;
    window.open(state.currentUrl, "_blank", "noopener,noreferrer");
  });

  el.shot.addEventListener("click", (event: MouseEvent) => {
    if (!state.viewport.width || !state.viewport.height) return;
    const rect = el.shot.getBoundingClientRect();
    if (!rect.width || !rect.height) return;
    const x = ((event.clientX - rect.left) / rect.width) * state.viewport.width;
    const y = ((event.clientY - rect.top) / rect.height) * state.viewport.height;
    void act({ action: "click_at", x, y }, "正在点击画面…");
  });

  let wheelDelta = 0;
  let wheelTimer = 0;
  el.shotWrap.addEventListener(
    "wheel",
    (event: WheelEvent) => {
      if (!state.currentUrl || state.currentUrl === "about:blank") return;
      event.preventDefault();
      wheelDelta += event.deltaY;
      window.clearTimeout(wheelTimer);
      wheelTimer = window.setTimeout(() => {
        const dy = Math.max(-1200, Math.min(1200, wheelDelta));
        wheelDelta = 0;
        if (!dy) return;
        let point: { x: number; y: number } | null = null;
        if (state.viewport.width && state.viewport.height) {
          const rect = el.shot.getBoundingClientRect();
          if (rect.width && rect.height) {
            point = {
              x: Math.max(0, Math.min(state.viewport.width, ((event.clientX - rect.left) / rect.width) * state.viewport.width)),
              y: Math.max(0, Math.min(state.viewport.height, ((event.clientY - rect.top) / rect.height) * state.viewport.height)),
            };
          }
        }
        void act({ action: "scroll", dy, ...(point || {}) }, "正在滚动…");
      }, 180);
    },
    { passive: false },
  );

  el.typeSend.addEventListener("click", () => {
    if (!state.selected) {
      toast("先在右侧元素列表里点一个输入框的“选中”", true);
      el.typeText.focus();
      return;
    }
    const text = el.typeText.value;
    if (!text) {
      toast("先输入要填入的文字", true);
      el.typeText.focus();
      return;
    }
    void act(
      {
        action: "type",
        selector: state.selected,
        text,
        submit: Boolean(el.typeSubmit.checked),
      },
      "正在填入…",
    );
  });

  el.typeText.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Enter") {
      event.preventDefault();
      el.typeSend.click();
    }
  });

  el.closeChrome.addEventListener("click", async () => {
    if (!(await askConfirm("关闭受控 Chrome？Agent 正在浏览的页面也会一起关闭。", { title: "关闭受控 Chrome", confirmLabel: "关闭" }))) return;
    void act({ action: "close" }, "正在关闭…");
  });

  document.querySelectorAll<HTMLElement>("[data-browser-open]").forEach((button) => {
    button.addEventListener("click", () => {
      const url = button.dataset.browserOpen;
      if (url) void act({ action: "open", url }, "正在打开…");
    });
  });

  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) void refresh({ silent: true });
  });

  window.addEventListener("message", (event: MessageEvent) => {
    if (event.origin !== window.location.origin || event.source !== window.parent) return;
    if (event.data?.type === "dimworld-browser-refresh") void refresh({ silent: true });
  });
}

bind();
initThemePicker();
void refresh();
window.setInterval(() => {
  if (!document.hidden) void refresh({ silent: true });
}, 1500);
