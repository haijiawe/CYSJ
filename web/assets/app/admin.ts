// 舞台内的全屏后台：同一个 shell 里切换，不跳独立页面。
// 后台样式和组件在第一次进入时才加载，避免舞台首屏白白下载 100KB+。
import { toast } from "./api.ts";
import { closeStageOverlays } from "./shell.ts";
import { clearGroupSession } from "./state.ts";

let controller: any = null;
let tabs: any = null;
let opened = false;
let pending = false;
let stageTitle = "";
let openToken = 0;
let stylePromise: any = null;
let modulePromise: any = null;

const STAGE_INERT = [".app", "#intermission", "#modal"];
const FOCUSABLE = [
  "a[href]",
  "button:not([disabled])",
  "input:not([disabled]):not([type='hidden'])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  "[contenteditable='true']",
  "[tabindex]:not([tabindex='-1'])",
].join(",");

function view() {
  return document.getElementById("adminView");
}

function tabSet() {
  if (!tabs) {
    tabs = new Set(
      [...document.querySelectorAll("#adminView [data-tab]")]
        .map((button: any) => button.dataset.tab)
        .filter(Boolean),
    );
  }
  return tabs;
}

function normalizeTab(tab: any) {
  return tabSet().has(tab) ? tab : "characters";
}

function tabFromHash() {
  const raw = location.hash.replace(/^#/, "");
  if (!raw) return null;
  const [head, second] = raw.split("/");
  if (head === "admin" || head === "backstage") {
    return normalizeTab(second || "characters");
  }
  return tabSet().has(head) ? head : null;
}

function writeHash(tab: any) {
  const hash = `#admin/${normalizeTab(tab)}`;
  if (location.hash === hash) return;
  history.replaceState(null, "", hash);
}

function setTitle(tab: any) {
  const button = document.querySelector(`#adminView [data-tab="${tab}"]`);
  const label = button?.querySelector("span")?.textContent?.trim()
    || button?.textContent?.trim()
    || "角色库";
  document.title = `后台 · ${label} · 次元世界`;
}

function setStageInert(inert: any) {
  for (const selector of STAGE_INERT) {
    document.querySelector(selector)?.toggleAttribute("inert", inert);
  }
}

function loadStyles() {
  if (stylePromise) return stylePromise;
  stylePromise = new Promise<void>((resolve: any, reject: any) => {
    const link = document.createElement("link");
    link.rel = "stylesheet";
    link.href = new URL("../backstage.css", import.meta.url).href;
    link.dataset.backstageStyle = "";
    link.addEventListener("load", () => resolve(), { once: true });
    link.addEventListener("error", () => {
      link.remove();
      stylePromise = null;
      reject(new Error("后台样式加载失败"));
    }, { once: true });
    // 必须保持在 anime.css 之前，否则会覆盖主题层对后台的覆盖。
    const before = document.querySelector('link[rel="stylesheet"][href$="anime.css"]');
    document.head.insertBefore(link, before || null);
  });
  return stylePromise;
}

function loadModule() {
  if (!modulePromise) {
    const moduleUrl = new URL("../dist/backstage.js?v=20261210strict1", import.meta.url).href;
    modulePromise = import(moduleUrl).catch((error: any) => {
      modulePromise = null;
      throw error;
    });
  }
  return modulePromise;
}

async function ensureBackstage() {
  await loadStyles();
  return loadModule();
}

function handleTabChange(tab: any) {
  if (!opened) return;
  if (tab !== "groups") clearGroupSession();
  writeHash(tab);
  setTitle(tab);
}

function enter(root: any) {
  pending = false;
  if (opened) return;
  closeStageOverlays();
  root.hidden = false;
  opened = true;
  document.body.classList.add("admin-open");
  setStageInert(true);
}

function leave(root: any) {
  opened = false;
  pending = false;
  clearGroupSession();
  root.hidden = true;
  document.body.classList.remove("admin-open");
  setStageInert(false);
  if (tabFromHash()) {
    history.replaceState(null, "", location.pathname + location.search);
  }
  document.title = stageTitle || "次元世界 · 角色扮演工作台";
}

function close() {
  const root = view();
  if (!root) return;
  openToken += 1;
  leave(root);
  document.getElementById("panelMenuBtn")?.focus({ preventScroll: true });
}

async function open(tab: any = "characters") {
  const root = view();
  if (!root) return;
  const modal = document.getElementById("modal");
  if (modal && !modal.hidden) {
    openToken += 1;
    pending = false;
    toast("先关闭当前编辑窗口，再进后台", true);
    if (tabFromHash()) history.replaceState(null, "", location.pathname + location.search);
    return;
  }
  const next = normalizeTab(tab);
  const token = ++openToken;
  pending = true;

  let mod;
  try {
    mod = await ensureBackstage();
  } catch (error: any) {
    if (token !== openToken) return;
    console.error(error);
    close();
    toast("后台加载失败，请刷新后重试", true);
    return;
  }
  if (token !== openToken) return;

  try {
    if (!controller) {
      controller = mod.mountBackstage(root, {
        tab: next,
        onTabChange: handleTabChange,
      });
    } else if (controller.getTab() !== next) {
      controller.setTab(next);
    }
  } catch (error: any) {
    if (token !== openToken) return;
    console.error(error);
    close();
    toast("后台初始化失败，请刷新后重试", true);
    return;
  }
  if (token !== openToken) return;

  enter(root);
  writeHash(next);
  setTitle(next);
  requestAnimationFrame(() => {
    if (!opened) return;
    const active = root.querySelector(".bs-item.active") || root;
    active.focus?.({ preventScroll: true });
  });
}

function syncFromHash() {
  const tab = tabFromHash();
  if (tab) {
    open(tab).catch((error: any) => console.error(error));
  } else if (opened || pending) {
    close();
  }
}

function focusables(root: any) {
  return [...root.querySelectorAll(FOCUSABLE)].filter((element: any) => (
    !element.closest("[hidden]")
    && !element.closest('[aria-hidden="true"]')
    && element.getClientRects().length > 0
  ));
}

function onKeydown(event: any) {
  if (!opened || event.defaultPrevented) return;
  if (event.key === "Escape") {
    event.preventDefault();
    close();
    return;
  }
  if (event.key !== "Tab") return;
  const root = view();
  if (!root) return;
  const items = focusables(root);
  if (!items.length) {
    event.preventDefault();
    root.focus({ preventScroll: true });
    return;
  }
  const active = document.activeElement;
  if (!root.contains(active)) {
    event.preventDefault();
    (event.shiftKey ? items[items.length - 1] : items[0]).focus();
  } else if (event.shiftKey && active === items[0]) {
    event.preventDefault();
    items[items.length - 1].focus();
  } else if (!event.shiftKey && active === items[items.length - 1]) {
    event.preventDefault();
    items[0].focus();
  }
}

function onFocusIn(event: any) {
  if (!opened) return;
  const root = view();
  if (root && !root.contains(event.target)) {
    root.focus({ preventScroll: true });
  }
}

export function initAdmin() {
  stageTitle = document.title;
  document.getElementById("adminCloseBtn")?.addEventListener("click", close);
  document.getElementById("adminBackBtn")?.addEventListener("click", close);
  document.addEventListener("keydown", onKeydown);
  document.addEventListener("focusin", onFocusIn);
  window.addEventListener("hashchange", syncFromHash);
  syncFromHash();
}
