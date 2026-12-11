// 工作台 · 互动小说阅读层
//
// 小说模式不是“把气泡拉长”：它把同一份聊天记录排成场景页。每条 assistant
// 消息优先使用后端落盘的 `dimworld_story` 节拍；旧消息和多人场景则用同一套
// 确定性解析器回退。正文、选项、角色名都留在原消息里，切回对话模式不丢内容。
import { escapeAttr, escapeHtml, toast } from "./api.ts";
import { $ } from "./dom.ts";
import { formatMessage, messageText, timeLabel } from "./format.ts";
import { setComposerMode } from "./composer-controls.ts";
import { state } from "./state.ts";
import type { ChatMessage, NovelStory, StoryBlock } from "./types.ts";

const CHOICE_HEADING = /^(?:【(?:可选行动|下一步|行动选项)】|\[(?:可选行动|下一步|行动选项)\]|(?:可选行动|下一步|行动选项|你的行动)[:：]?)$/;
const CHOICE_PREFIX = /^(?:【选项】|\[选项\]|选项[:：]|选择[:：])\s*/;
const NUMBERED = /^(?:\d+[.、)]|[-*])\s*(.+)$/;
const LETTERED = /^[A-Fa-f][.、)]\s*(.+)$/;
const MARKER = /^【(场景|动作|对白|内心|旁白)】\s*/;
const SPEAKER = /^([^：:「」“”\n]{1,10})[：:]\s*(.+)$/;
const NON_NAMES = new Set(["时间", "地点", "天气", "旁白", "场景", "选项"]);

function clip(text: string, max: number) {
  return text.length > max ? `${text.slice(0, max)}…` : text;
}

function isStoryBlock(value: unknown): value is StoryBlock {
  if (!value || typeof value !== "object") return false;
  const block = value as Partial<StoryBlock>;
  return typeof block.text === "string"
    && (block.kind === "scene" || block.kind === "action" || block.kind === "dialogue" || block.kind === "thought");
}

function isNovelStory(value: unknown): value is NovelStory {
  if (!value || typeof value !== "object") return false;
  const story = value as Partial<NovelStory>;
  return Array.isArray(story.blocks)
    && story.blocks.every(isStoryBlock)
    && Array.isArray(story.choices)
    && story.choices.every((choice) => typeof choice === "string");
}

function splitChoices(raw: string) {
  const lines = raw.replace(/\r\n/g, "\n").replace(/\r/g, "\n").split("\n");
  const body: string[] = [];
  const choices: string[] = [];
  let inChoices = false;
  const push = (value: string) => {
    const choice = clip(value.trim(), 80);
    if (choice && !choices.includes(choice)) choices.push(choice);
  };

  for (const line of lines) {
    const trimmed = line.trim();
    if (!trimmed) {
      if (!inChoices) body.push("");
      continue;
    }
    if (CHOICE_HEADING.test(trimmed)) {
      inChoices = true;
      continue;
    }
    if (CHOICE_PREFIX.test(trimmed)) {
      inChoices = true;
      push(trimmed.replace(CHOICE_PREFIX, ""));
      continue;
    }
    if (inChoices) {
      const listed = trimmed.match(NUMBERED) || trimmed.match(LETTERED);
      if (listed) {
        push(listed[1]);
        continue;
      }
      inChoices = false;
    }
    body.push(line);
  }

  // 兼容模型不写标题、直接在末尾列 1./2./3. 的情况；只从尾部连续编号里取。
  if (!choices.length) {
    for (let index = body.length - 1; index >= 0 && choices.length < 3; index -= 1) {
      const trimmed = body[index].trim();
      if (!trimmed) continue;
      const listed = trimmed.match(NUMBERED);
      if (!listed) break;
      choices.unshift(clip(listed[1], 80));
    }
    if (choices.length) {
      let keep = body.length;
      while (keep > 0 && !body[keep - 1].trim()) keep -= 1;
      body.splice(Math.max(0, keep - choices.length), choices.length);
    }
  }
  return { body: body.join("\n").trim(), choices: choices.slice(0, 3) };
}

function markerKind(marker: string): StoryBlock["kind"] {
  if (marker === "场景" || marker === "旁白") return "scene";
  if (marker === "内心") return "thought";
  if (marker === "对白") return "dialogue";
  return "action";
}

function parseBlocks(body: string): StoryBlock[] {
  const blocks: StoryBlock[] = [];
  let buffer: string[] = [];
  const flush = () => {
    const text = buffer.join("\n").trim();
    buffer = [];
    if (text) blocks.push({ kind: "action", text: clip(text, 4000) });
  };

  for (const line of body.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed) {
      flush();
      continue;
    }
    const marker = trimmed.match(MARKER);
    if (marker) {
      flush();
      const text = trimmed.replace(MARKER, "").trim();
      if (text) blocks.push({ kind: markerKind(marker[1]), text: clip(text, 4000) });
      continue;
    }
    const speaker = trimmed.match(SPEAKER);
    if (speaker && !NON_NAMES.has(speaker[1].trim()) && speaker[2].trim()) {
      flush();
      blocks.push({ kind: "dialogue", speaker: speaker[1].trim(), text: clip(speaker[2].trim(), 4000) });
      continue;
    }
    if (trimmed.startsWith("「") || trimmed.startsWith("“") || trimmed.startsWith('"')) {
      flush();
      blocks.push({ kind: "dialogue", text: clip(trimmed, 4000) });
      continue;
    }
    buffer.push(trimmed);
  }
  flush();
  return blocks.slice(0, 32);
}

export function parseNovelText(raw: string): NovelStory {
  const { body, choices } = splitChoices(raw);
  let blocks = parseBlocks(body);
  if (!blocks.length && body.trim()) {
    blocks = [{ kind: "action", text: clip(body.trim(), 4000) }];
  }
  return { blocks, choices };
}

function storyFor(msg: ChatMessage): NovelStory {
  const stored = msg.extra?.dimworld_story;
  if (isNovelStory(stored)) return stored;
  return parseNovelText(messageText(msg));
}

function castNames() {
  const explicit = state.scene?.cast || [];
  if (explicit.length) return explicit;
  const ids = state.scene?.castIds || [];
  return (state.characters || [])
    .filter((card) => ids.includes(card.id))
    .map((card) => card.name);
}

function dayLabel(messages: ChatMessage[]) {
  const day = messages
    .slice()
    .reverse()
    .find((msg) => Number.isFinite(Number(msg.extra?.story_day)))?.extra?.story_day;
  return Number.isFinite(Number(day)) ? `第 ${day} 日` : "";
}

function mastheadHtml(messages: ChatMessage[]) {
  const scene = state.scene;
  const character = state.character;
  const group = scene?.group;
  const title = scene?.title || character?.name || group?.name || "未命名场景";
  const place = scene?.place || scene?.title || group?.scene_name || "未设置地点";
  const time = scene?.time || "";
  const day = dayLabel(messages);
  const cast = castNames();
  const premise = scene?.goal || scene?.subtitle || character?.scenario || group?.scenario || "";
  const kicker = [day, time, place].filter(Boolean).join(" · ");
  return `
    <header class="novel-masthead">
      <div class="novel-kicker">${escapeHtml(kicker || "本场")}</div>
      <div class="novel-title-row">
        <h2 class="novel-title">${escapeHtml(title)}</h2>
        <button class="novel-view-switch" type="button" data-novel-action="dialogue">切回对话</button>
      </div>
      <div class="novel-meta">
        ${cast.length ? `<span>在场 ${cast.map(escapeHtml).join("、")}</span>` : ""}
        ${scene?.worldId ? `<span>${escapeHtml(scene.worldId)}</span>` : ""}
        ${messages.length ? `<span>${messages.filter((msg) => !msg.is_system).length} 段记录</span>` : ""}
      </div>
      ${premise ? `<p class="novel-premise">${escapeHtml(premise)}</p>` : ""}
    </header>`;
}

function blockHtml(block: StoryBlock, fallbackSpeaker: string) {
  const speaker = block.speaker || (block.kind === "dialogue" ? fallbackSpeaker : "");
  const label = speaker ? `<span class="novel-speaker">${escapeHtml(speaker)}</span>` : "";
  return `<div class="novel-block is-${block.kind}">${label}<div class="novel-text">${formatMessage(block.text)}</div></div>`;
}

function assistantHtml(msg: ChatMessage, index: number) {
  const story = storyFor(msg);
  if (!story.blocks.length) return "";
  const speaker = msg.name || state.character?.name || "旁白";
  return `
    <article class="novel-turn" data-index="${index}">
      <div class="novel-turn-head">
        <span>${escapeHtml(speaker)}</span>
        <time>${escapeHtml(timeLabel(msg.send_date))}</time>
      </div>
      <div class="novel-flow">
        ${story.blocks.map((block) => blockHtml(block, speaker)).join("")}
      </div>
    </article>`;
}

function userHtml(msg: ChatMessage, index: number) {
  return `
    <div class="novel-user" data-index="${index}">
      <span class="novel-user-label">你</span>
      <div class="novel-user-text">${formatMessage(messageText(msg))}</div>
    </div>`;
}

function choicesHtml(messages: ChatMessage[]) {
  const last = messages.slice().reverse().find((msg) => !msg.is_user && !msg.is_system);
  if (!last) return "";
  const story = storyFor(last);
  if (!story.choices.length) return "";
  return `
    <section class="novel-choices" aria-label="可选行动">
      <div class="novel-choices-head"><span>下一步</span><small>选一个，填进输入框再改</small></div>
      ${story.choices.map((choice, index) => `
        <button class="novel-choice" type="button" data-novel-choice="${escapeAttr(choice)}">
          <span class="novel-choice-index">${String(index + 1).padStart(2, "0")}</span>
          <b>${escapeHtml(choice)}</b>
        </button>`).join("")}
    </section>`;
}

export function renderNovelMessages() {
  const container = $("#messages");
  if (!container) return;
  const messages = state.sceneMode === "group"
    ? (state.groupChat?.messages || [])
    : (state.chat?.messages || []);
  container.classList.add("novel-mode");
  container.classList.remove("group-chat");

  if (!state.character && state.sceneMode !== "group") {
    container.innerHTML = `<div class="novel-page">${mastheadHtml([])}<div class="novel-empty">先选一个场景，再开始读。</div></div>`;
    return;
  }
  if (!messages.length) {
    container.innerHTML = `<div class="novel-page">${mastheadHtml(messages)}<div class="novel-empty">这一页还是空的。写第一句动作或对白，故事会从那里开始。</div>${choicesHtml(messages)}</div>`;
    return;
  }

  const rows = messages.map((msg, index) => {
    if (msg.is_system) {
      if (String(msg.mes || "").startsWith("[场景]")) return "";
      return `<div class="novel-interlude" data-index="${index}">${formatMessage(messageText(msg))}</div>`;
    }
    if (msg.is_user) return userHtml(msg, index);
    if (msg.extra?.narrator) {
      return `<div class="novel-narration" data-index="${index}">${formatMessage(messageText(msg))}</div>`;
    }
    return assistantHtml(msg, index);
  }).join("");

  container.innerHTML = `<div class="novel-page">${mastheadHtml(messages)}<div class="novel-body">${rows}</div>${choicesHtml(messages)}</div>`;
  container.scrollTop = container.scrollHeight;
}

export function initNovelMode() {
  document.addEventListener("click", (event: MouseEvent) => {
    const target = event.target instanceof Element ? event.target.closest("[data-novel-choice], [data-novel-action]") : null;
    if (!target) return;
    const choice = target.getAttribute("data-novel-choice");
    if (choice) {
      const input = $("#composerInput");
      if (!input) return;
      input.value = choice;
      input.focus();
      input.setSelectionRange(choice.length, choice.length);
      toast("已填入行动，按 Enter 发送");
      return;
    }
    const action = target.getAttribute("data-novel-action");
    if (action === "dialogue") {
      setComposerMode("dialogue");
      return;
    }
    if (action === "continue") $("#continueBtn")?.click();
  });
}
