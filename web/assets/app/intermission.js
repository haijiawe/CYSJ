// 工作台 · 幕间：回看 / 分支 / 小结。
//
// 只读当前会话，不改盘；分支按钮调现有 branch 接口，然后切到新会话。
import { escapeHtml, postJSON, toast } from "./api.js";
import { state } from "./state.js";
import { $ } from "./dom.js";
import { messageText } from "./format.js";
import { loadChat } from "./chats.js";

const TITLES = { reel: "本场回看", branch: "分叉点", summary: "本场小结" };
let currentTab = "reel";
let lastFocus = null;

function messages() {
  return state.chat?.messages || [];
}

function pad(value) {
  return String(value).padStart(2, "0");
}

function timecode(msg, index) {
  const date = new Date(msg.send_date);
  if (!Number.isNaN(date.getTime()) && date.getFullYear() > 1970) {
    return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
  }
  return `00:00:${pad(index)}`;
}

function speaker(msg) {
  if (msg.is_system) return "旁白";
  if (msg.is_user) return "你";
  return msg.name || state.character?.name || "角色";
}

function roleLabel(msg) {
  if (msg.is_system) return "narration";
  if (msg.is_user) return "you";
  return "cast";
}

function shotHtml(msg, index, extra = "") {
  const text = messageText(msg);
  const hidden = msg.extra?.dimworld_hidden;
  return `<div class="shot" data-shot-index="${index}">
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
    return `<div class="inter-empty"><b>还没有可回看的镜头</b>先在本场说一句话，或者点“继续”让角色开口。</div>`;
  }
  return `<div class="inter-list">${list.map((msg, index) => shotHtml(msg, index)).join("")}</div>`;
}

function renderBranch() {
  const list = messages();
  if (!list.length) {
    return `<div class="inter-empty"><b>还没有可分叉的节点</b>分叉会从你选中的那条消息切出去，原会话不动。</div>`;
  }
  return `<div class="inter-list">${list
    .map((msg, index) =>
      shotHtml(
        msg,
        index,
        `<div class="draft-actions"><button class="continue-btn" type="button" data-branch-index="${index}">从这处分叉</button><span class="ghost-link">原会话保留</span></div>`,
      ),
    )
    .join("")}</div>`;
}

function renderSummary() {
  const list = messages().filter((m) => !m.extra?.dimworld_hidden);
  if (!list.length) {
    return `<div class="inter-empty"><b>本场还是空的</b>说过的话才会进小结，这里不调用模型。</div>`;
  }
  const people = [...new Set(list.filter((m) => !m.is_system).map(speaker))];
  const place = state.character?.scenario || "未设置场景";
  const days = [...new Set(list.map((m) => m.extra?.story_day).filter((d) => Number.isFinite(d)))];
  const lastAssistant = [...list].reverse().find((m) => !m.is_user && !m.is_system && !m.extra?.dimworld_hidden);
  const unresolved = lastAssistant ? messageText(lastAssistant).trim().slice(0, 160) : "还没有角色开口。";
  return `<div class="summary-grid">
    <div class="summary-card">
      <h3>本场</h3>
      <p>${escapeHtml(place)}</p>
      <div class="summary-chips">
        <span class="summary-chip">消息 ${list.length}</span>
        <span class="summary-chip">在场 ${people.length}</span>
        <span class="summary-chip">${days.length ? `第 ${days[days.length - 1]} 天` : "未标故事日"}</span>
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
  body.innerHTML = currentTab === "branch" ? renderBranch() : currentTab === "summary" ? renderSummary() : renderReel();
  document.querySelectorAll("#interTabs [data-inter]").forEach((button) => {
    button.classList.toggle("on", button.dataset.inter === currentTab);
    button.setAttribute("aria-selected", String(button.dataset.inter === currentTab));
  });
}

export function isIntermissionOpen() {
  const el = $("#intermission");
  return !!el && !el.hidden;
}

export function openIntermission(tab = "reel", focusTarget = null) {
  const el = $("#intermission");
  if (!el) return;
  lastFocus = focusTarget || document.activeElement;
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

async function branchAt(index) {
  if (!state.character || !state.chatId) return;
  try {
    const result = await postJSON(
      `api/chats/${encodeURIComponent(state.character.id)}/${encodeURIComponent(state.chatId)}/branch`,
      { message_index: index },
    );
    toast(`已从这条分叉：${result.chat_id}`);
    closeIntermission();
    await loadChat(state.character.id, result.chat_id);
  } catch (err) {
    toast(`分叉失败：${err.message}`, true);
  }
}

function jumpToShot(index) {
  closeIntermission();
  const row = document.querySelector(`.msg[data-index="${index}"]`);
  if (!row) return;
  row.scrollIntoView({ block: "center", behavior: "smooth" });
  row.classList.add("flash");
  setTimeout(() => row.classList.remove("flash"), 1200);
}

export function initIntermission() {
  document.addEventListener("dimworld:chat-loaded", () => {
    if (isIntermissionOpen()) render();
  });
  $("#interTabs")?.addEventListener("click", (event) => {
    const button = event.target.closest("[data-inter]");
    if (!button) return;
    currentTab = button.dataset.inter;
    render();
  });
  $("#interCloseBtn")?.addEventListener("click", closeIntermission);
  $("#interBody")?.addEventListener("click", (event) => {
    const branch = event.target.closest("[data-branch-index]");
    if (branch) {
      event.stopPropagation();
      branchAt(Number(branch.dataset.branchIndex)).catch((err) => console.warn("切换分支失败", err));
      return;
    }
    const shot = event.target.closest("[data-shot-index]");
    if (shot) jumpToShot(Number(shot.dataset.shotIndex));
  });
}

