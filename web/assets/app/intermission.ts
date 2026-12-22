import { EVENTS } from "../events.ts";
// 工作台 · 幕间：回看 / 书签 / 时间线 / 分支 / 小结。
//
// 只读当前会话，不改盘；分支按钮调现有 branch 接口，然后切到新会话。
import { errorMessage, deleteJSON, escapeHtml, html, trustedHtml, getJSON, postJSON, toast } from "./api.ts";
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import { chatPath, messageText } from "./format.ts";
import { loadChat } from "./chats.ts";
import { askConfirm } from "./dialogs.ts";
import type { ChatMessage } from "./types.ts";

interface Bookmark {
  id?: string;
  message_index?: number;
  label?: string;
  preview?: string;
  created_at?: string | number;
  [key: string]: unknown;
}

interface TimelineDay {
  from?: number;
  day?: number;
  count?: number;
  preview?: string;
  [key: string]: unknown;
}

interface TimelineCache {
  days?: TimelineDay[];
  total?: number;
  current_day?: number | null;
  [key: string]: unknown;
}

const TITLES: Record<string, string> = {
  reel: "本场回看",
  bookmarks: "书签",
  timeline: "时间线",
  branch: "分叉点",
  summary: "本场小结",
};

const SUBS: Record<string, string> = {
  reel: "按时间排列本场镜头，方便快速回看。",
  bookmarks: "书签记录想回来的位置，可以随时跳回或删除。",
  timeline: "按消息里的故事日聚合，不调用模型。",
  branch: "从历史节点切出新会话，方便走另一条剧情线。",
  summary: "根据本场对话整理小结，不调用模型。",
};

function emptyWithBack(title: string, body: string) {
  return `<div class="inter-empty"><b>${title}</b>${body}<div class="inter-empty-actions"><button type="button" data-inter-close>回到舞台</button></div></div>`;
}
let currentTab = "reel";
let lastFocus: HTMLElement | null = null;
let bookmarksCache: Bookmark[] | null = null;
let timelineCache: TimelineCache | null = null;
let bookmarksLoading = false;
let timelineLoading = false;

function messages() {
  return state.chat?.messages || [];
}

function pad(value: unknown) {
  return String(value).padStart(2, "0");
}

function timecode(msg: ChatMessage, index: number) {
  const date = new Date(msg.send_date || 0);
  if (!Number.isNaN(date.getTime()) && date.getFullYear() > 1970) {
    return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
  }
  return `00:00:${pad(index)}`;
}

function speaker(msg: ChatMessage) {
  if (msg.is_system) return "旁白";
  if (msg.is_user) return "你";
  return msg.name || state.character?.name || "角色";
}

function roleLabel(msg: ChatMessage) {
  if (msg.is_system) return "narration";
  if (msg.is_user) return "you";
  return "cast";
}

function shotHtml(msg: ChatMessage, index: number, extra = "", clickable = false) {
  const text = messageText(msg);
  const hidden = msg.extra?.dimworld_hidden;
  return `<div class="shot${clickable ? " shot-click" : ""}" data-shot-index="${index}">
    <div class="shot-time">${timecode(msg, index)}</div>
    <div class="shot-card${msg.is_system ? " narration" : ""}">
      <div class="shot-speaker">
        <span class="shot-name">${escapeHtml(speaker(msg))}</span>
        <span class="shot-role">${roleLabel(msg)}</span>
        ${hidden ? '<span class="shot-role">已隐藏</span>' : ""}
      </div>
      <div class="shot-text clamp">${hidden ? "已隐藏，不进入上下文" : escapeHtml(text).replace(/\n/g, "<br>")}</div>
      ${extra}
    </div>
  </div>`;
}

function renderReel() {
  const list = messages();
  if (!list.length) {
    return emptyWithBack("还没有可回看的镜头", "先在本场说一句话，或者点“继续”让角色开口。");
  }
  return `<div class="inter-lead">点击任意镜头跳回正文；加书签只记位置，不进入上下文。</div><div class="inter-list">${list
    .map((msg, index) =>
      shotHtml(
        msg,
        index,
        `<div class="draft-actions"><button class="continue-btn shot-action" type="button" data-bookmark-index="${index}">加书签</button></div>`,
        true,
      ),
    )
    .join("")}</div>`;
}

function canUseChatMeta() {
  return Boolean(state.character && state.chatId);
}

function renderBookmarks() {
  if (!canUseChatMeta()) {
    return emptyWithBack("书签只支持单聊", "群聊没有单会话消息索引；切到角色单聊后可以在这里跳回。");
  }
  if (bookmarksLoading) {
    return `<div class="inter-empty"><b>正在读取书签</b>书签存在会话元数据里，不改聊天正文。</div>`;
  }
  if (bookmarksCache === null) {
    void loadBookmarks();
    return `<div class="inter-empty"><b>正在读取书签</b>书签存在会话元数据里，不改聊天正文。</div>`;
  }
  if (!bookmarksCache.length) {
    return emptyWithBack("还没有书签", "在“回看”里给任意镜头加书签，之后可以在这里跳回。");
  }
  return `<div class="inter-list">${bookmarksCache
    .map((item) => {
      const index = Number(item.message_index) || 0;
      const label = item.label ? ` · ${item.label}` : "";
      return `<div class="shot inter-bookmark">
        <div class="shot-time">#${index}</div>
        <div class="shot-card">
          <div class="shot-speaker"><span class="shot-name">${escapeHtml(item.label || "书签")}</span><span class="shot-role">${escapeHtml(formatBookmarkTime(item.created_at))}${label}</span></div>
          <div class="shot-text">${escapeHtml(item.preview || "（没有预览）")}</div>
          <div class="draft-actions">
            <button class="continue-btn" type="button" data-bookmark-jump="${index}">跳到这条</button>
            <button class="ghost-link" type="button" data-bookmark-delete="${escapeHtml(item.id || "")}">删除书签</button>
          </div>
        </div>
      </div>`;
    })
    .join("")}</div>`;
}

function renderTimeline() {
  if (!canUseChatMeta()) {
    return emptyWithBack("时间线只支持单聊", "群聊按角色各自保存消息时间，暂不聚合。");
  }
  if (timelineLoading) {
    return `<div class="inter-empty"><b>正在读取时间线</b>按消息里的故事日聚合，不调用模型。</div>`;
  }
  if (timelineCache === null) {
    void loadTimeline();
    return `<div class="inter-empty"><b>正在读取时间线</b>按消息里的故事日聚合，不调用模型。</div>`;
  }
  const days = timelineCache.days || [];
  if (!days.length) {
    return emptyWithBack("还没有故事日", "消息带上 story day 标记后，这里会按天聚合。");
  }
  const current = timelineCache.current_day;
  return `<div class="inter-list">
    <div class="inter-timeline-head">共 ${Number(timelineCache.total) || 0} 条消息${current != null ? ` · 当前第 ${escapeHtml(String(current))} 天` : ""}</div>
    ${days
      .map(
        (day) => `<div class="shot inter-timeline" data-timeline-from="${Number(day.from) || 0}">
          <div class="shot-time">DAY ${escapeHtml(String(day.day))}</div>
          <div class="shot-card">
            <div class="shot-speaker"><span class="shot-name">第 ${escapeHtml(String(day.day))} 天</span><span class="shot-role">${Number(day.count) || 0} 条</span></div>
            <div class="shot-text">${escapeHtml(day.preview || "（没有预览）")}</div>
            <div class="draft-actions"><button class="continue-btn" type="button" data-timeline-jump="${Number(day.from) || 0}">跳到当天开头</button></div>
          </div>
        </div>`,
      )
      .join("")}
  </div>`;
}

function formatBookmarkTime(value: unknown) {
  const raw = Number(value);
  if (!Number.isFinite(raw) || raw <= 0) return "已保存";
  const ms = raw < 1_000_000_000_000 ? raw * 1000 : raw;
  return new Date(ms).toLocaleString("zh-CN", { hour12: false });
}

function renderBranch() {
  const list = messages();
  if (!list.length) {
    return emptyWithBack("还没有可分叉的节点", "分叉会从你选中的那条消息切出去，原会话不动。");
  }
  return `<div class="inter-lead">选一条消息从这里切出新会话，原会话会保留。</div><div class="inter-list">${list
    .map((msg, index) =>
      shotHtml(
        msg,
        index,
        `<div class="draft-actions"><button class="continue-btn shot-action" type="button" data-branch-index="${index}">从这处分叉</button></div>`,
      ),
    )
    .join("")}</div>`;
}

function renderSummary() {
  const list = messages().filter((m) => !m.extra?.dimworld_hidden);
  if (!list.length) {
    return emptyWithBack("本场还是空的", "说过的话才会进小结，这里不调用模型。");
  }
  const people = [...new Set(list.filter((m) => !m.is_system).map(speaker))];
  const place = state.character?.scenario || "未设置场景";
  const lastAssistant = [...list].reverse().find((m) => !m.is_user && !m.is_system && !m.extra?.dimworld_hidden);
  const unresolved = lastAssistant ? messageText(lastAssistant).trim().slice(0, 160) : "还没有角色开口。";
  return `<div class="summary-grid">
    <div class="summary-card">
      <h3>本场</h3>
      <p>${escapeHtml(place)}</p>
      <div class="summary-chips">
        <span class="summary-chip">消息 ${list.length}</span>
        <span class="summary-chip">在场 ${people.length}</span>
      </div>
    </div>
    <div class="summary-card">
      <h3>人物</h3>
      <div class="summary-chips">${people.map((name) => `<span class="summary-chip">${escapeHtml(name)}</span>`).join("") || '<span class="summary-chip">—</span>'}</div>
    </div>
    <div class="summary-card">
      <h3>地点</h3>
      <p>${escapeHtml(state.character?.name || "—")} · ${escapeHtml(place)}</p>
    </div>
    <div class="summary-card">
      <h3>未解</h3>
      <p>${escapeHtml(unresolved)}</p>
    </div>
  </div>`;
}

function render() {
  const body = $("#interBody");
  if (!body) return;
  $("#interTitle").textContent = TITLES[currentTab] || TITLES.reel;
  const sub = $("#interSub");
  if (sub) sub.textContent = SUBS[currentTab] || SUBS.reel;
  body.innerHTML = html`${currentTab === "branch"
    ? trustedHtml(renderBranch())
    : currentTab === "summary"
      ? trustedHtml(renderSummary())
      : currentTab === "bookmarks"
        ? trustedHtml(renderBookmarks())
        : currentTab === "timeline"
          ? trustedHtml(renderTimeline())
          : trustedHtml(renderReel())}`;
  document.querySelectorAll<HTMLElement>("#interTabs [data-inter]").forEach((button) => {
    const on = button.dataset.inter === currentTab;
    button.classList.toggle("on", on);
    button.setAttribute("aria-selected", String(on));
    button.tabIndex = on ? 0 : -1;
  });
}

function selectInterTab(tab: string, focus = false) {
  currentTab = TITLES[tab] ? tab : "reel";
  render();
  if (focus) {
    document.querySelector<HTMLElement>(`#interTabs [data-inter="${currentTab}"]`)?.focus();
  }
}

async function loadBookmarks() {
  if (!canUseChatMeta()) {
    bookmarksCache = [];
    return;
  }
  if (bookmarksLoading) return;
  bookmarksLoading = true;
  if (currentTab === "bookmarks") render();
  try {
    const data = await getJSON<{ bookmarks?: Bookmark[] }>(`${chatPath()}/bookmarks`);
    bookmarksCache = Array.isArray(data.bookmarks) ? data.bookmarks : [];
  } catch (err: unknown) {
    bookmarksCache = [];
    toast(`读取书签失败：${errorMessage(err)}`, true);
  } finally {
    bookmarksLoading = false;
    if (currentTab === "bookmarks") render();
  }
}

async function loadTimeline() {
  if (!canUseChatMeta()) {
    timelineCache = { days: [], total: 0, current_day: null };
    return;
  }
  if (timelineLoading) return;
  timelineLoading = true;
  if (currentTab === "timeline") render();
  try {
    timelineCache = await getJSON<TimelineCache>(`${chatPath()}/timeline`);
  } catch (err: unknown) {
    timelineCache = { days: [], total: 0, current_day: null };
    toast(`读取时间线失败：${errorMessage(err)}`, true);
  } finally {
    timelineLoading = false;
    if (currentTab === "timeline") render();
  }
}

async function addBookmark(index: number) {
  if (!state.character || !state.chatId) return;
  try {
    await postJSON(`${chatPath()}/bookmarks`, { message_index: index });
    bookmarksCache = null;
    toast("已加书签，可在幕间“书签”里跳回");
  } catch (err: unknown) {
    toast(`加书签失败：${errorMessage(err)}`, true);
  }
}

async function removeBookmark(id: string | undefined) {
  if (!state.character || !state.chatId || !id) return;
  if (!(await askConfirm("删除这条书签？", { title: "删除书签", confirmLabel: "删除" }))) return;
  try {
    await deleteJSON(`${chatPath()}/bookmarks/${encodeURIComponent(id)}`);
    bookmarksCache = null;
    await loadBookmarks();
    toast("书签已删除");
  } catch (err: unknown) {
    toast(`删除书签失败：${errorMessage(err)}`, true);
  }
}

export function invalidateIntermissionCaches() {
  bookmarksCache = null;
  timelineCache = null;
}


export function isIntermissionOpen() {
  const el = $("#intermission");
  return !!el && !el.hidden;
}

export function openIntermission(tab = "reel", focusTarget: HTMLElement | null = null) {
  const el = $("#intermission");
  if (!el) return;
  lastFocus = focusTarget || (document.activeElement instanceof HTMLElement ? document.activeElement : null);
  currentTab = tab;
  render();
  el.hidden = false;
  el.setAttribute("aria-hidden", "false");
  document.body.classList.add("inter-open");
  $("#interCloseBtn")?.focus();
}

export function closeIntermission() {
  const el = $("#intermission");
  if (!el || el.hidden) return;
  el.hidden = true;
  el.setAttribute("aria-hidden", "true");
  document.body.classList.remove("inter-open");
  if (lastFocus instanceof HTMLElement) lastFocus.focus();
}

async function branchAt(index: number) {
  if (!state.character || !state.chatId) return;
  try {
    const result = await postJSON<{ chat_id: string }>(
      `api/chats/${encodeURIComponent(state.character!.id)}/${encodeURIComponent(state.chatId)}/branch`,
      { message_index: index },
    );
    toast(`已从这条分叉：${result.chat_id}`);
    closeIntermission();
    await loadChat(state.character!.id, result.chat_id);
  } catch (err: unknown) {
    toast(`分叉失败：${errorMessage(err)}`, true);
  }
}

function jumpToShot(index: number) {
  closeIntermission();
  const row = document.querySelector(`.msg[data-index="${index}"]`);
  if (!row) return;
  row.scrollIntoView({ block: "center", behavior: "smooth" });
  row.classList.add("flash");
  setTimeout(() => row.classList.remove("flash"), 1200);
}

export function initIntermission() {
  document.addEventListener(EVENTS.chatLoaded, () => {
    invalidateIntermissionCaches();
    if (isIntermissionOpen()) render();
  });
  $("#interTabs")?.addEventListener("click", (event: MouseEvent) => {
    if (!(event.target instanceof Element)) return;
    const button = event.target.closest<HTMLElement>("[data-inter]");
    if (!button) return;
    selectInterTab(button.dataset.inter || "reel");
  });
  $("#interTabs")?.addEventListener("keydown", (event: KeyboardEvent) => {
    const tabs = [...document.querySelectorAll<HTMLElement>("#interTabs [data-inter]")];
    if (!tabs.length) return;
    const index = tabs.indexOf(document.activeElement as HTMLElement);
    let next = -1;
    if (event.key === "ArrowRight" || event.key === "ArrowDown") next = (Math.max(index, 0) + 1) % tabs.length;
    else if (event.key === "ArrowLeft" || event.key === "ArrowUp") next = (index <= 0 ? tabs.length : index) - 1;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = tabs.length - 1;
    if (next < 0) return;
    event.preventDefault();
    selectInterTab(tabs[next]?.dataset.inter || "reel", true);
  });
  $("#interCloseBtn")?.addEventListener("click", closeIntermission);
  $("#interBody")?.addEventListener("click", (event: MouseEvent) => {
    if (!(event.target instanceof Element)) return;
    if (event.target.closest("[data-inter-close]")) {
      closeIntermission();
      $("#composerInput")?.focus();
      return;
    }
    const bookmark = event.target.closest("[data-bookmark-index]");
    if (bookmark) {
      event.stopPropagation();
      addBookmark(Number(bookmark.dataset.bookmarkIndex)).catch((err: unknown) => toast(`加书签失败：${errorMessage(err)}`, true));
      return;
    }
    const remove = event.target.closest("[data-bookmark-delete]");
    if (remove) {
      event.stopPropagation();
      removeBookmark(remove.dataset.bookmarkDelete);
      return;
    }
    const jumpBookmark = event.target.closest("[data-bookmark-jump]");
    if (jumpBookmark) {
      jumpToShot(Number(jumpBookmark.dataset.bookmarkJump));
      return;
    }
    const timeline = event.target.closest("[data-timeline-jump], [data-timeline-from]");
    if (timeline) {
      jumpToShot(Number(timeline.dataset.timelineJump ?? timeline.dataset.timelineFrom));
      return;
    }
    const branch = event.target.closest("[data-branch-index]");
    if (branch) {
      event.stopPropagation();
      branchAt(Number(branch.dataset.branchIndex)).catch((err: unknown) => console.warn("切换分支失败", err));
      return;
    }
    const shot = event.target.closest("[data-shot-index]");
    if (shot) jumpToShot(Number(shot.dataset.shotIndex));
  });
}

