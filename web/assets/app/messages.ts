// 工作台 · 消息列表、流式气泡与 reasoning 渲染
import { escapeAttr, escapeHtml, firstChar } from "./api.ts";
import { state } from "./state.ts";
import { $, $$ } from "./dom.ts";
import { avatarUrl, formatMessage, messageText, timeLabel, userDisplayName } from "./format.ts";
import { displayText } from "./display-regex.ts";
import { textExpressionForMessage } from "./expressions.ts";
import { firstRunHtml } from "./firstrun.ts";
import { renderNovelMessages } from "./novel.ts";
import type { CharacterCard, ChatMessage, SceneCamera } from "./types.ts";

const SHOT_LABELS: Record<string, string> = {
  close: "特写",
  medium: "中景",
  wide: "全景",
  detail: "细节",
};

/** 旁白镜头条：只在有镜头卡时出现，不抢正文。 */
export function cameraHtml(camera?: SceneCamera | null): string {
  if (!camera) return "";
  const fields: string[] = [];
  const shot = String(camera.shot || "").trim();
  if (shot) fields.push(`<span class="nc-shot">${escapeHtml(SHOT_LABELS[shot] || shot)}</span>`);
  const focus = String(camera.focus || "").trim();
  if (focus) fields.push(`<span class="nc-focus">${escapeHtml(focus)}</span>`);
  const sound = String(camera.sound || "").trim();
  if (sound) fields.push(`<span class="nc-sound">声 · ${escapeHtml(sound)}</span>`);
  const light = String(camera.light || "").trim();
  if (light) fields.push(`<span class="nc-light">光 · ${escapeHtml(light)}</span>`);
  const movement = String(camera.movement || "").trim();
  if (movement) fields.push(`<span class="nc-move">镜 · ${escapeHtml(movement)}</span>`);
  if (!fields.length) return "";
  return `<div class="narrator-camera">${fields.join('<span class="nc-sep">/</span>')}</div>`;
}

function assistantAvatar(character: CharacterCard | null) {
  const url = avatarUrl(character);
  const initial = escapeHtml(firstChar(character?.name || "角"));
  if (!url) return `<span class="msg-avatar avatar-fallback">${initial}</span>`;
  return `<img class="msg-avatar" src="${escapeAttr(url)}" alt=""><span class="msg-avatar avatar-fallback" hidden>${initial}</span>`;
}

/** 文字表情标记：角色名后面按用户选择的风格显示颜文字或小黄脸 Emoji；平静时不打扰正文。 */
function expressionBadge(msg: ChatMessage) {
  const info = textExpressionForMessage(msg);
  if (!info || info.emotion === "neutral") return "";
  return `<span class="msg-expression" title="情绪：${escapeAttr(info.label)} · ${escapeAttr(info.styleLabel)}"><span class="msg-expression-text msg-expression-${info.style}" aria-hidden="true">${escapeHtml(info.text)}</span></span>`;
}

function tokenCount(value: unknown) {
  return Number(value || 0).toLocaleString("zh-CN");
}

function usageHtml(msg: ChatMessage) {
  const usage = msg.extra?.dimworld_usage;
  if (!usage) return "";
  const prompt = Number(usage.prompt_tokens) || 0;
  const completion = Number(usage.completion_tokens) || 0;
  if (!prompt && !completion) return "";
  const total = prompt + completion;
  const cached = Number(usage.cached_tokens) || 0;
  const cacheText = ` / 缓存命中 ${tokenCount(cached)}`;
  const cacheBadge = cached > 0 ? ` · 缓 ${tokenCount(cached)}` : "";
  return `<span class="msg-token" title="输入 ${tokenCount(prompt)} / 输出 ${tokenCount(completion)} / 合计 ${tokenCount(total)}${cacheText} tokens">↑${tokenCount(prompt)} ↓${tokenCount(completion)} = ${tokenCount(total)}${cacheBadge}</span>`;
}

export function lastAssistantIndex() {
  if (!state.chat?.messages) return -1;
  for (let i = state.chat.messages.length - 1; i >= 0; i -= 1) {
    const msg = state.chat.messages[i];
    // 返回的是整份会话里的下标：列表只装最近一段，regenerate 要发给服务端。
    if (!msg.is_user && !msg.is_system) return state.chatBase + i;
  }
  return -1;
}

export function canRegenerateMessage(index: number) {
  const messages = state.chat?.messages || [];
  const offset = index - state.chatBase;
  if (!Number.isInteger(index) || offset < 0 || !messages[offset] || messages[offset].is_user || messages[offset].is_system) {
    return false;
  }
  for (let i = offset - 1; i >= 0; i -= 1) {
    if (messages[i].is_system) continue;
    if (messages[i].is_user) return true;
    if (!messages[i].is_user) return false;
  }
  return false;
}

export function messageActions(index: number, msg: ChatMessage) {
  const toggle = `<button class="msg-tools-toggle" type="button" data-action="toggle-actions" aria-label="消息操作" aria-haspopup="true" aria-expanded="false">⋯</button>`;
  if (msg.is_system) return "";
  const swipeCount = msg.swipes?.length || 1;
  const swipeId = Math.min(msg.swipe_id || 0, Math.max(0, swipeCount - 1));
  const locked = !!state.streaming;
  const lockedAttr = locked ? " disabled" : "";
  const lockTitle = (label: string) => (locked ? `${label}（正在生成，完成后再操作）` : label);
  return `
      <div class="msg-tools">
        ${toggle}
        <div class="msg-actions">
        ${canRegenerateMessage(index) && !state.streaming ? `<button type="button" class="msg-action" data-action="regenerate" title="重新生成这条回复"><svg class="ic" viewBox="0 0 256 256" fill="currentColor"><path d="M240,56v48a8,8,0,0,1-8,8H184a8,8,0,0,1,0-16H211.4L184.81,71.64l-.25-.24a80,80,0,1,0-1.67,114.78,8,8,0,0,1,11,11.63A95.44,95.44,0,0,1,128,224h-1.32A96,96,0,1,1,195.75,60L224,85.8V56a8,8,0,1,1,16,0Z"/></svg></button>` : ""}
        ${msg.is_user ? `<button type="button" class="msg-action" data-action="edit" title="${lockTitle("编辑")}"${lockedAttr}><svg class="ic" viewBox="0 0 256 256" fill="currentColor"><path d="M227.31,73.37L182.63,28.68a16,16,0,0,0-22.63,0L36.69,152A15.86,15.86,0,0,0,32,163.31V208a16,16,0,0,0,16,16H92.69A15.86,15.86,0,0,0,104,219.31L227.31,96a16,16,0,0,0,0-22.63ZM92.69,208H48V163.31l88-88L180.69,120ZM192,108.68L147.31,64l24-24L216,84.68Z"/></svg></button>` : ""}
        <button type="button" class="msg-action" data-action="copy" title="复制"><svg class="ic" viewBox="0 0 256 256" fill="currentColor"><path d="M216,32H88a8,8,0,0,0-8,8V80H40a8,8,0,0,0-8,8V216a8,8,0,0,0,8,8H176a8,8,0,0,0,8-8V176h48a8,8,0,0,0,8-8V40A8,8,0,0,0,216,32Zm-64,176H48V96H152Zm64-64H176V48H96V80h80a8,8,0,0,0,8,8Z"/></svg></button>
        <button type="button" class="msg-action" data-action="bookmark" title="${lockTitle("加书签")}"${lockedAttr}>★</button>
        <button type="button" class="msg-action" data-action="hide" title="${lockTitle(msg.extra?.dimworld_hidden ? "取消隐藏" : "隐藏这条消息")}"${lockedAttr}>${msg.extra?.dimworld_hidden ? "◉" : "◌"}</button>
        <button type="button" class="msg-action" data-action="branch" title="从这条消息创建分支"><svg class="ic" viewBox="0 0 256 256" fill="currentColor"><path d="M232,64a40,40,0,1,0-48,39.2V112a8,8,0,0,1-8,8H80a24,24,0,0,0-24,24v8.8a40,40,0,1,0,16,0V144a8,8,0,0,1,8-8H176a24,24,0,0,0,24-24V103.2A40,40,0,0,0,232,64ZM56,192a24,24,0,1,1,24-24A24,24,0,0,1,56,192Zm144-104a24,24,0,1,1,24-24A24,24,0,0,1,200,88Z"/></svg></button>
        <button type="button" class="msg-action" data-action="rollback" title="${lockTitle("回到这条消息（截掉后面的）")}"${lockedAttr}><svg class="ic" viewBox="0 0 256 256" fill="currentColor"><path d="M224,128a96,96,0,0,1-96,96H96a8,8,0,0,1,0-16h32a80,80,0,0,0,0-160H61.66l27.17,27.17a8,8,0,0,1-11.32,11.32l-40-40a8,8,0,0,1,0-11.32l40-40A8,8,0,0,1,88.83,36.83L61.66,64H128A96,96,0,0,1,224,128Z"/></svg></button>
        <button type="button" class="msg-action" data-action="delete" title="${lockTitle("删除")}"${lockedAttr}><svg class="ic" viewBox="0 0 256 256" fill="currentColor"><path d="M205.66,194.34a8,8,0,0,1-11.32,11.32L128,139.31,61.66,205.66a8,8,0,0,1-11.32-11.32L116.69,128,50.34,61.66A8,8,0,0,1,61.66,50.34L128,116.69l66.34-66.35a8,8,0,0,1,11.32,11.32L139.31,128Z"/></svg></button>
        ${!msg.is_user ? `
          <span class="swipe">
            <button type="button" data-action="swipe" data-dir="-1" aria-label="上一条" ${swipeId <= 0 || locked ? "disabled" : ""}><svg class="ic" viewBox="0 0 256 256" fill="currentColor"><path d="M165.66,202.34a8,8,0,0,1-11.32,11.32l-80-80a8,8,0,0,1,0-11.32l80-80a8,8,0,0,1,11.32,11.32L91.31,128Z"/></svg></button>
            ${swipeId + 1} / ${swipeCount}
            <button type="button" data-action="swipe" data-dir="1" aria-label="下一条" ${swipeId + 1 >= swipeCount || locked ? "disabled" : ""}><svg class="ic" viewBox="0 0 256 256" fill="currentColor"><path d="M181.66,133.66l-80,80a8,8,0,0,1-11.32-11.32L164.69,128,90.34,53.66a8,8,0,0,1,11.32-11.32l80,80A8,8,0,0,1,181.66,133.66Z"/></svg></button>
            <button type="button" data-action="add-swipe" title="新增候选"${lockedAttr}>+</button>
            ${swipeCount > 1 ? `<button type="button" data-action="delete-swipe" title="删除当前候选"${lockedAttr}>×</button>` : ""}
          </span>` : ""}
        </div>
      </div>`;
}

const REASONING_PREVIEW_CHARS = 260;

export function reasoningHtml(text: string | undefined, open = false) {
  if (!text) return "";
  const chars = text.replace(/\s+/g, "").length;
  const long = chars > REASONING_PREVIEW_CHARS;
  return `<details class="reasoning-box"${open ? " open" : ""} data-chars="${chars}"><summary><span class="reasoning-label">思考过程</span><span class="reasoning-meta">${chars} 字${long ? " · 精简显示" : ""}</span></summary><div class="reasoning-content">${escapeHtml(text).replace(/\n/g, "<br>")}</div>${long ? `<button class="reasoning-toggle" type="button" data-action="reasoning-toggle" aria-expanded="false">展开全部 ${chars} 字</button>` : ""}</details>`;
}

/** 有些开场白或旧回复本身没有留下思考记录；用可点击占位说明，避免看起来像点了没反应。 */
export function emptyReasoningHtml() {
  return `<button class="reasoning-box reasoning-empty" type="button" data-action="reasoning-missing" title="本条回复没有保存思考过程"><span class="reasoning-label">思考过程</span><span class="reasoning-meta">本条回复未记录</span></button>`;
}

function groupMessageActions(index: number, msg: ChatMessage) {
  const hidden = !!msg.extra?.dimworld_hidden;
  const locked = !!state.streaming;
  const lockedAttr = locked ? " disabled" : "";
  return `
    <div class="msg-tools">
      <button class="msg-tools-toggle" type="button" data-action="toggle-actions" aria-label="消息操作" aria-haspopup="true" aria-expanded="false">⋯</button>
      <div class="msg-actions">
        ${!msg.is_user && !state.streaming ? `<button type="button" class="msg-action" data-action="group-regenerate" title="重新生成这条发言">↻</button>` : ""}
        ${msg.is_user ? `<button type="button" class="msg-action" data-action="group-edit" title="编辑"${lockedAttr}>✎</button>` : ""}
        <button type="button" class="msg-action" data-action="group-copy" title="复制">⧉</button>
        <button type="button" class="msg-action" data-action="group-hide" title="${hidden ? "取消隐藏" : "隐藏这条消息"}"${lockedAttr}>${hidden ? "◉" : "◌"}</button>
        <button type="button" class="msg-action" data-action="group-delete" title="删除"${lockedAttr}>✕</button>
      </div>
    </div>`;
}

function htmlIntoElement(html: string): HTMLElement | null {
  const template = document.createElement("template");
  template.innerHTML = html.trim();
  return template.content.firstElementChild instanceof HTMLElement ? template.content.firstElementChild : null;
}

function htmlSignature(html: string): string {
  let hash = 2166136261;
  for (let i = 0; i < html.length; i += 1) {
    hash ^= html.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return `${html.length.toString(36)}-${(hash >>> 0).toString(36)}`;
}

/** 按行内容签名复用旧 DOM：整表重绘时未变化的行只移动节点，不重新解析。 */
function mountMessageRows(container: HTMLElement, earlierHtml: string, rows: string[]) {
  const oldRows = [...container.children].filter(
    (child): child is HTMLElement => child instanceof HTMLElement && !child.classList.contains("load-earlier"),
  );
  const fragment = document.createDocumentFragment();
  if (earlierHtml) {
    const earlier = htmlIntoElement(earlierHtml);
    if (earlier) fragment.appendChild(earlier);
  }
  rows.forEach((html, index) => {
    const signature = htmlSignature(html);
    const previous = oldRows[index];
    if (previous && previous.dataset.renderSig === signature) {
      fragment.appendChild(previous);
      return;
    }
    const row = htmlIntoElement(html);
    if (!row) return;
    row.dataset.renderSig = signature;
    fragment.appendChild(row);
  });
  container.replaceChildren(fragment);
}

export function sameScenePlace(left: string, right: string) {
  const a = left.trim();
  const b = right.trim();
  if (!a || !b) return false;
  if (a === b) return true;
  const [shorter, longer] = a.length <= b.length ? [a, b] : [b, a];
  return shorter.length >= 2 && longer.includes(shorter);
}

/** 分场后的消息只属于它发生的地点；玩家没回来之前不剧透另一条线。 */
function messageVisibleHere(msg: ChatMessage, currentLocation: string) {
  if (!currentLocation) return true;
  const at = String(msg.extra?.dimworld_scene_location || "").trim();
  if (!at) return true;
  if (sameScenePlace(at, currentLocation)) return true;
  const also = msg.extra?.dimworld_scene_location_also;
  return Array.isArray(also)
    && also.some((value) => sameScenePlace(String(value || ""), currentLocation));
}

export function renderGroupMessages(options: { keepScroll?: boolean } = {}) {
  const container = $("#messages");
  if (!container) return;
  container.classList.remove("novel-mode");
  container.classList.add("group-chat");
  const messages = state.groupChat?.messages || [];
  if (!messages.length) {
    container.innerHTML = `<div class="empty-state"><strong>这个场景还没有对话</strong>${escapeHtml(state.scene?.subtitle || "点左下角「新对话」，或者直接在下方写第一句。")}</div>`;
    return;
  }
  // 窗口化之后列表里只有最近的一段，`data-index` 必须是整份群聊里的下标。
  const base = state.groupChatBase;
  const earlier = base > 0
    ? `<button class="load-earlier" type="button" data-action="load-earlier">↑ 加载更早的消息（还有 <b>${base}</b> 条）</button>`
    : "";
  const prevHeight = container.scrollHeight;
  const prevTop = container.scrollTop;
  const cast = (state.characters || []).filter((card) => (state.scene?.castIds || []).includes(card.id));
  const findSpeaker = (msg: ChatMessage) => {
    const id = msg.extra?.speaker_id;
    return cast.find((card) => card.id === id)
      || cast.find((card) => card.name === msg.name)
      || null;
  };
  const relationLabel = (prefix: string, target: unknown) => {
    const name = String(target || "");
    const gap = name === "你" ? "" : " ";
    return `<span class="msg-reply">${prefix}${gap}${escapeHtml(name)}</span>`;
  };
  const lastByName = new Map<string, ChatMessage>();
  const currentLocation = String(
    state.groupChat?.header?.chat_metadata?.dimworld_scene_state?.location || "",
  ).trim();
  const rows: string[] = [];
  messages.forEach((msg, offset) => {
    const index = base + offset;
    if (!messageVisibleHere(msg, currentLocation)) return;
    if (msg.is_system) {
      // [场景] 是导演落盘的舞台元数据，不是角色台词；它既不该由角色说，
      // 也不该在群聊里以 system 字体插在旁白前面。开场由旁白负责。
      if (String(msg.mes || "").startsWith("[场景]")) return;
      rows.push(`<div class="memory"><svg class="ic" viewBox="0 0 256 256" fill="currentColor"><path d="M208,24H72A32,32,0,0,0,40,56V224a8,8,0,0,0,8,8H192a8,8,0,0,0,0-16H56a16,16,0,0,1,16-16H208a8,8,0,0,0,8-8V32A8,8,0,0,0,208,24Zm-8,160H72a31.82,31.82,0,0,0-16,4.29V56A16,16,0,0,1,72,40H200Z"></path></svg><div style="flex:1;min-width:0">${formatMessage(msg.mes)}</div></div>`);
      return;
    }
    const isUser = !!msg.is_user;
    const isNarrator = !isUser && msg.extra?.narrator === true;
    const hidden = !!msg.extra?.dimworld_hidden;
    const speaker = isUser ? null : findSpeaker(msg);
    const name = String(isNarrator ? "旁白" : (isUser ? userDisplayName(msg.name) : (msg.name || speaker?.name || "角色")));
    const turnType = msg.extra?.dimworld_turn_type || "";
    const threadId = msg.extra?.dimworld_thread || "";
    const turnClass = turnType === "reaction" ? " turn-reaction" : (turnType === "nonverbal" ? " turn-nonverbal" : "");
    const threadClass = threadId.startsWith("aside-") ? " aside-thread" : "";
    const reasoningBlock = hidden
      ? ""
      : (msg.extra?.dimworld_reasoning
        ? reasoningHtml(msg.extra.dimworld_reasoning)
        : (isUser || isNarrator ? "" : emptyReasoningHtml()));
    const sideTag = msg.extra?.dimworld_offscreen
      ? `<span class="msg-side-tag">分线 · ${escapeHtml(String(msg.extra.dimworld_scene_location || "别处"))}</span>`
      : "";
    const avatar = isUser
      ? `<span class="msg-avatar avatar-fallback">${escapeHtml(firstChar(userDisplayName(msg.name)))}</span>`
      : assistantGroupAvatar(speaker, name);
    // 群聊里的“回 X”不能只有一个名字。把被回的那条消息带一小段出来，
    // 才看得出这是两条并行的对话，而不是所有人都在回答最后一句。
    const replyTarget = msg.extra?.dimworld_aside_to || msg.extra?.dimworld_reply_to || "";
    let quoteHtml = "";
    if (replyTarget && !isUser && !isNarrator && !hidden) {
      const target = replyTarget === "你"
        ? lastByName.get("__user")
        : lastByName.get(replyTarget);
      if (target) {
        const quoted = String(messageText(target) || "").replace(/\s+/g, " ").trim();
        if (quoted) {
          quoteHtml = `<div class="msg-quote">${escapeHtml(quoted.slice(0, 72))}${quoted.length > 72 ? "…" : ""}</div>`;
        }
      }
    }
    if (isUser) lastByName.set("__user", msg);
    lastByName.set(name, msg);
    rows.push(`
        <div class="msg${isUser ? " user" : ""}${isNarrator ? " narrator" : ""}${hidden ? " hidden-msg" : ""}${turnClass}${threadClass}" data-index="${index}" data-turn-type="${escapeAttr(turnType)}" data-thread="${escapeAttr(threadId)}">
          ${avatar}
          <div class="msg-body">
            <div class="msg-top"><span class="msg-name">${escapeHtml(name)}</span>${isUser || isNarrator ? "" : expressionBadge(msg)}${sideTag}${msg.extra?.dimworld_aside_to ? relationLabel("低声给", msg.extra.dimworld_aside_to) : (msg.extra?.dimworld_reply_to ? relationLabel("回", msg.extra.dimworld_reply_to) : "")}<span class="msg-time">${escapeHtml(timeLabel(msg.send_date))}</span>${usageHtml(msg)}</div>
            ${quoteHtml}
            ${isNarrator ? cameraHtml(msg.extra?.dimworld_camera) : ""}
            ${reasoningBlock}
            <div class="bubble"><span class="bubble-content">${hidden ? '<span class="hidden-note">已隐藏，不进入上下文</span>' : formatMessage(displayText(msg))}</span></div>
            ${groupMessageActions(index, msg)}
          </div>
        </div>`);
  });
  mountMessageRows(container, earlier, rows);
  if (options.keepScroll) {
    container.scrollTop = prevTop + (container.scrollHeight - prevHeight);
  } else {
    scrollMessagesToBottom();
  }
}

function assistantGroupAvatar(character: CharacterCard | null, fallbackName: string) {
  if (!character) {
    return `<span class="msg-avatar avatar-fallback">${escapeHtml(firstChar(fallbackName || "角"))}</span>`;
  }
  const initial = escapeHtml(firstChar(character.name || fallbackName || "角"));
  const url = avatarUrl(character);
  if (!url) return `<span class="msg-avatar avatar-fallback">${initial}</span>`;
  return `<img class="msg-avatar" src="${escapeAttr(url)}" alt=""><span class="msg-avatar avatar-fallback" hidden>${initial}</span>`;
}

export function renderMessages(options: { keepScroll?: boolean } = {}) {
  if (state.composerMode === "novel") {
    emptyChatSnapshot = null;
    renderNovelMessages();
    return;
  }
  if (state.sceneMode === "group") {
    emptyChatSnapshot = null;
    renderGroupMessages();
    return;
  }
  const container = $("#messages");
  if (!container) return;
  container.classList.remove("novel-mode");
  container.classList.remove("group-chat");
  if (!state.character) {
    const title = state.characters.length ? "先选一个场景" : "第一幕，从这里开始";
    showEmptyChat(title, "从左侧世界与场景里选一个场景，或者新建一个。");
    return;
  }
  const messages = state.chat?.messages || [];
  if (!messages.length) {
    showEmptyChat("这个会话还没有消息", "在下方写下动作或对白，或者点“继续”让角色先开口。");
    return;
  }
  emptyChatSnapshot = null;
  // 窗口化之后列表里只有最近的一段，`data-index` 必须是整份会话里的下标，
  // 否则编辑/删除会打到错的消息上。
  const base = state.chatBase;
  const earlier = base > 0
    ? `<button class="load-earlier" type="button" data-action="load-earlier">↑ 加载更早的消息（还有 <b>${base}</b> 条）</button>`
    : "";
  const prevHeight = container.scrollHeight;
  const prevTop = container.scrollTop;

  const rows: string[] = [];
  messages.forEach((msg, offset) => {
    const index = base + offset;
    if (msg.is_system) {
      rows.push(`<div class="memory" data-index="${index}"><svg class="ic" viewBox="0 0 256 256" fill="currentColor"><path d="M208,24H72A32,32,0,0,0,40,56V224a8,8,0,0,0,8,8H192a8,8,0,0,0,0-16H56a16,16,0,0,1,16-16H208a8,8,0,0,0,8-8V32A8,8,0,0,0,208,24Zm-8,160H72a31.82,31.82,0,0,0-16,4.29V56A16,16,0,0,1,72,40H200Z"/></svg><div style="flex:1;min-width:0">${formatMessage(msg.mes)}</div>${messageActions(index, msg)}</div>`);
      return;
    }
    const isUser = !!msg.is_user;
    const hidden = !!msg.extra?.dimworld_hidden;
    const displayName = isUser ? userDisplayName(msg.name) : (state.character?.name || "");
    const avatar = isUser
      ? `<span class="msg-avatar avatar-fallback">${escapeHtml(firstChar(displayName))}</span>`
      : assistantAvatar(state.character);
    const reasoningBlock = hidden
      ? ""
      : (msg.extra?.dimworld_reasoning
        ? reasoningHtml(msg.extra.dimworld_reasoning)
        : (isUser ? "" : emptyReasoningHtml()));
    rows.push(`
        <div class="msg${isUser ? " user" : ""}${hidden ? " hidden-msg" : ""}" data-index="${index}">
          ${avatar}
          <div class="msg-body">
            <div class="msg-top"><span class="msg-name">${escapeHtml(displayName)}</span>${isUser ? "" : expressionBadge(msg)}<span class="msg-time">${escapeHtml(timeLabel(msg.send_date))}</span>${usageHtml(msg)}</div>
            ${reasoningBlock}
            <div class="bubble"><span class="bubble-content">${hidden ? '<span class="hidden-note">已隐藏，不进入上下文</span>' : formatMessage(displayText(msg))}</span></div>
            ${messageActions(index, msg)}
          </div>
        </div>`);
  });
  mountMessageRows(container, earlier, rows);
  if (options.keepScroll) {
    // 往上翻时用户正看着中间某条：把新增的高度补进 scrollTop，视线不跳。
    container.scrollTop = prevTop + (container.scrollHeight - prevHeight);
  } else {
    scrollMessagesToBottom();
  }
}

/**
 * 就地更新一行：改正文、切隐藏只碰这一行的气泡，不重建整个列表。
 * 300 条窗口整表重建一次要几十毫秒，还会把滚动位置和展开的思考过程一起冲掉。
 * 行不在当前窗口（用户已经往上翻走了）时返回 false，调用方回退到整表重绘。
 */
export function patchMessageRow(index: number, msg: ChatMessage): boolean {
  const container = $("#messages");
  if (!container) return false;
  const row = container.querySelector<HTMLElement>(`[data-index="${index}"]`);
  if (!row) return false;
  const hidden = !!msg.extra?.dimworld_hidden;
  row.classList.toggle("hidden-msg", hidden);
  const bubble = row.querySelector<HTMLElement>(".bubble-content");
  if (!bubble) return false;
  bubble.innerHTML = hidden
    ? '<span class="hidden-note">已隐藏，不进入上下文</span>'
    : formatMessage(displayText(msg));
  const name = row.querySelector<HTMLElement>(".msg-top .msg-name");
  if (name) {
    row.querySelector(".msg-expression")?.remove();
    if (!row.classList.contains("user") && !row.classList.contains("narrator")) {
      name.insertAdjacentHTML("afterend", hidden ? "" : expressionBadge(msg));
    }
  }
  return true;
}

/** 删掉一行，并把后面几行的 `data-index` 往前挪一位，保证还能对上真实下标。 */
export function removeMessageRow(index: number): boolean {
  const container = $("#messages");
  if (!container) return false;
  const row = container.querySelector<HTMLElement>(`[data-index="${index}"]`);
  if (!row) return false;
  row.remove();
  container.querySelectorAll<HTMLElement>("[data-index]").forEach((item) => {
    const value = Number(item.dataset.index);
    if (Number.isFinite(value) && value > index) {
      item.dataset.index = String(value - 1);
    }
  });
  return true;
}

let emptyChatSnapshot: { title: string; body: string } | null = null;

/** 模型检查重跑后刷新当前空态，保留调用方给出的上下文标题。 */
export function refreshEmptyChat() {
  if (!emptyChatSnapshot) return;
  showEmptyChat(emptyChatSnapshot.title, emptyChatSnapshot.body);
}

export function showEmptyChat(title: string, body: string) {
  const container = $("#messages");
  if (!container) return;
  emptyChatSnapshot = { title, body };
  if (!state.server) {
    container.innerHTML = `<div class="empty-state">
      <strong>${escapeHtml(title)}</strong>
      <p class="empty-lead">${escapeHtml(body)}</p>
    </div>`;
    return;
  }
  container.innerHTML = firstRunHtml(title);
}

let streamingScrollFrame = 0;
let followStreamingBottom = true;
const scrollTracked = new WeakSet<HTMLElement>();

function bindScrollTracking(container: HTMLElement) {
  if (scrollTracked.has(container)) return;
  scrollTracked.add(container);
  container.addEventListener("scroll", () => {
    const distance = container.scrollHeight - container.scrollTop - container.clientHeight;
    if (distance <= 80) followStreamingBottom = true;
    else if (distance > 140) followStreamingBottom = false;
  }, { passive: true });
}

export function scrollMessagesToBottom() {
  const container = $("#messages");
  if (!container) return;
  followStreamingBottom = true;
  container.scrollTop = container.scrollHeight;
}

/** 流式输出专用：合并到单帧滚动；用户上翻后不再强行拉回底部。 */
export function followStreamingScroll() {
  const container = $("#messages");
  if (!container) return;
  bindScrollTracking(container);
  if (!followStreamingBottom || streamingScrollFrame) return;
  streamingScrollFrame = window.requestAnimationFrame(() => {
    streamingScrollFrame = 0;
    const target = $("#messages");
    if (!target || !followStreamingBottom) return;
    target.scrollTop = target.scrollHeight;
  });
}

/** 流式生成时按需建立“思考过程”；已有则复用。 */
export function ensureReasoning(target: Element | null) {
  const body = target?.classList?.contains("msg")
    ? target.querySelector(".msg-body")
    : target?.closest(".msg-body");
  if (!body) return null;
  let box = body.querySelector<HTMLDetailsElement>(".reasoning-box");
  if (!box) {
    box = document.createElement("details");
    box.className = "reasoning-box";
    box.open = true;
    box.innerHTML = `<summary><span class="reasoning-label">思考过程</span><span class="reasoning-meta">生成中</span></summary><div class="reasoning-content"></div><button class="reasoning-toggle" type="button" data-action="reasoning-toggle" aria-expanded="false" hidden>展开全部</button>`;
    body.insertBefore(box, body.querySelector(".bubble"));
  }
  return box.querySelector(".reasoning-content");
}

type ReasoningBuffer = { pending: string; frame: number; chars: number };
const reasoningBuffers = new WeakMap<Element, ReasoningBuffer>();

export function renderReasoning(target: Element | null, text: string) {
  if (!text) return;
  const row = target?.classList?.contains("msg") ? target : target?.closest(".msg");
  if (row) revealStreaming(row as HTMLElement, false);
  const content = ensureReasoning(target);
  if (!content) return;
  // 上游逐 token 推送 reasoning 时，每个 delta 都写一次 textContent + 整段正则
  // 统计是 O(n²)。这里按 delta 累积字符数和待写文本，每帧（rAF）最多刷新一次 DOM。
  let buf = reasoningBuffers.get(content);
  if (!buf) {
    buf = { pending: "", frame: 0, chars: 0 };
    reasoningBuffers.set(content, buf);
  }
  buf.pending += text;
  buf.chars += text.replace(/\s+/g, "").length;
  if (buf.frame) return;
  buf.frame = window.requestAnimationFrame(() => {
    const current = reasoningBuffers.get(content);
    if (!current) return;
    current.frame = 0;
    if (current.pending) {
      content.appendChild(document.createTextNode(current.pending));
      current.pending = "";
    }
    const box = content.closest<HTMLDetailsElement>(".reasoning-box");
    if (!box) return;
    const chars = current.chars;
    box.dataset.chars = String(chars);
    const meta = box.querySelector(".reasoning-meta");
    if (meta) meta.textContent = `${chars} 字 · 生成中`;
    const toggle = box.querySelector<HTMLButtonElement>(".reasoning-toggle");
    if (toggle) {
      toggle.hidden = chars <= REASONING_PREVIEW_CHARS;
      if (!box.classList.contains("expanded")) toggle.textContent = `展开全部 ${chars} 字`;
    }
  });
  // 思考阶段不跟随滚动：思考块增高时保持视口稳定，等正文开始输出再跟随到底部。
}

export function appendStreamingBubble() {
  const container = $("#messages");
  if (!container) return null;
  const oldEmpty = container.querySelector(".empty-state");
  if (oldEmpty) oldEmpty.remove();
  const name = state.character?.name || "角色";
  // 不先塞空气泡，也不做“呼吸点”动画：消息行先露头，正文气泡等第一段
  // 正文到达才出现；如果上游先给 reasoning，就在这一行里直接显示思考过程。
  const row = document.createElement("div");
  if (state.composerMode === "novel") {
    const host = container.querySelector(".novel-page") || container;
    row.className = "novel-live";
    row.style.display = "none";
    row.innerHTML = `
        <div class="novel-turn-head"><span>${escapeHtml(name)}</span><time>刚刚</time></div>
        <div class="novel-flow">
          <div class="bubble" style="display:none"><span class="bubble-content"></span></div>
        </div>`;
    host.appendChild(row);
    followStreamingScroll();
    return row;
  }
  row.className = "msg streaming";
  row.style.display = "none";
  row.innerHTML = `
      <div class="msg-body">
        <div class="msg-top"><span class="msg-name">${escapeHtml(name)}</span><span class="msg-time">刚刚</span></div>
        <div class="bubble" style="display:none"><span class="bubble-content"></span></div>
      </div>`;
  container.appendChild(row);
  followStreamingScroll();
  return row;
}

/** 推理结束、正文开始输出时收起思考块，让阅读焦点回到答复本身。 */
function collapseReasoningForAnswer(row: HTMLElement) {
  const box = row.querySelector<HTMLDetailsElement>(".reasoning-box");
  if (!box) return;
  box.open = false;
  box.classList.remove("expanded");
  const chars = box.dataset.chars || "";
  const meta = box.querySelector(".reasoning-meta");
  if (meta && chars) {
    const long = Number(chars) > REASONING_PREVIEW_CHARS;
    meta.textContent = `${chars} 字${long ? " · 精简显示" : ""}`;
  }
  const toggle = box.querySelector<HTMLButtonElement>(".reasoning-toggle");
  if (toggle) {
    toggle.setAttribute("aria-expanded", "false");
    toggle.textContent = `展开全部 ${chars} 字`;
  }
}

/** 第一段正文到达：显示真正消息行和正文气泡，并自动收起已结束的思考过程。 */
export function revealStreaming(row: HTMLElement | null, withText = true) {
  if (!row) return;
  row.classList.remove("pending");
  row.style.display = "";
  if (!withText) return;
  collapseReasoningForAnswer(row);
  const bubble = row.querySelector<HTMLElement>(".bubble");
  if (bubble) bubble.style.display = "";
}

export function findAssistantContent(index: number) {
  if (!Number.isInteger(index)) return null;
  const messages = $("#messages");
  if (!messages) return null;
  const row = $(`.msg[data-index="${index}"]`, messages);
  if (!row || row.classList.contains("user") || row.classList.contains("streaming")) return null;
  return row.querySelector(".bubble-content");
}

export function findLastAssistantContent() {
  const messages = $("#messages");
  if (!messages) return null;
  const rows = $$(".msg:not(.user):not(.streaming)", messages);
  for (let i = rows.length - 1; i >= 0; i -= 1) {
    const content = rows[i].querySelector(".bubble-content");
    if (content) return content;
  }
  return null;
}

export function appendDelta(target: Element, text: string) {
  if (!target) return;
  const row = target.closest(".msg");
  if (row) revealStreaming(row as HTMLElement);
  target.appendChild(document.createTextNode(text));
  followStreamingScroll();
}

