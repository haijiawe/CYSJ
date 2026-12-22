// 工作台 · 消息流式渲染：滚动跟随、思考过程增量缓冲、空气泡和正文增量。
import { $, $$ } from "./dom.ts";
import { html } from "./api.ts";
import { state } from "./state.ts";

const REASONING_PREVIEW_CHARS = 260;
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
    box.innerHTML = html`<summary><span class="reasoning-label">思考过程</span><span class="reasoning-meta">生成中</span></summary><div class="reasoning-content"></div><button class="reasoning-toggle" type="button" data-action="reasoning-toggle" aria-expanded="false" hidden>展开全部</button>`;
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
    row.innerHTML = html`<div class="novel-turn-head"><span>${name}</span><time>刚刚</time></div><div class="novel-flow"><div class="bubble" style="display:none"><span class="bubble-content"></span></div></div>`;
    host.appendChild(row);
    followStreamingScroll();
    return row;
  }
  row.className = "msg streaming";
  row.style.display = "none";
  row.innerHTML = html`<div class="msg-body"><div class="msg-top"><span class="msg-name">${name}</span><span class="msg-time">刚刚</span></div><div class="bubble" style="display:none"><span class="bubble-content"></span></div></div>`;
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

