// 工作台 · 演出 / 阅读两种看法。
//
// 只换排版，不换 DOM：阅读模式全靠 `.app.is-read` 下的 CSS 网格。
// 状态按会话记住，切换时保留滚动位置。
import { $ } from "./dom.js";
import { state } from "./state.js";

const PREFIX = "dimworld:view:";

// `?read=1` 只对本次打开强制一次，不写 localStorage；会话载入后再消费掉。
let forcedView = "";

function storageKey() {
  return `${PREFIX}${state.chatId || "default"}`;
}

function savedView() {
  try {
    return localStorage.getItem(storageKey()) || "stage";
  } catch (_) {
    return "stage";
  }
}

export function applyView(mode) {
  const read = mode === "read";
  $(".app")?.classList.toggle("is-read", read);
  $("#stageViewBtn")?.classList.toggle("on", !read);
  $("#readViewBtn")?.classList.toggle("on", read);
  $("#stageViewBtn")?.setAttribute("aria-pressed", String(!read));
  $("#readViewBtn")?.setAttribute("aria-pressed", String(read));
}

export function setView(mode) {
  forcedView = "";
  const container = $("#messages");
  const top = container?.scrollTop ?? 0;
  applyView(mode);
  try {
    localStorage.setItem(storageKey(), mode);
  } catch (_) {
    // 隐私模式下 localStorage 可能不可写，视图照常切换。
  }
  requestAnimationFrame(() => {
    if (container) container.scrollTop = top;
  });
}

export function initView() {
  $("#stageViewBtn")?.addEventListener("click", () => setView("stage"));
  $("#readViewBtn")?.addEventListener("click", () => setView("read"));
  const saved = savedView();
  const forcedRead = new URLSearchParams(location.search).get("read") === "1";
  if (forcedRead) forcedView = "read";
  applyView(forcedView || saved);
  document.addEventListener("dimworld:chat-loaded", () => {
    if (forcedView) {
      applyView(forcedView);
      forcedView = "";
      return;
    }
    const mode = savedView();
    applyView(mode);
  });
}
