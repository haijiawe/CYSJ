// 工作台 · 驻团设定师侧栏。
//
// 一句 brief → 结构化草稿 → 采用。草稿只在内存里，采用才走现有 CRUD。
import { escapeHtml, getJSON, postJSON, putJSON, deleteJSON, toast } from "./api.js";
import { state } from "./state.js";
import { $ } from "./dom.js";
import { messageText } from "./format.js";
import { renderAll } from "./render.js";
import { loadCharacters, selectCharacter } from "./characters.js";
import { loadChat } from "./chats.js";

let kind = "ensemble";
let last = null;
let pendingPrevious = null;
let draftSeq = 0;
let adoptedCount = 0;
let openedFromAgent = false;
const drafts = new Map();
const contextOn = { scene: true, cast: true, recent: true };

const KIND_LABEL = { ensemble: "成团", character: "角色", world: "世界", plot: "场景" };

function isMobileLayout() {
  return window.matchMedia("(max-width: 960px)").matches;
}

function setPanelInert(open) {
  const panel = $("#creatorPanel");
  if (!panel) return;
  if (open) {
    panel.removeAttribute("inert");
    panel.setAttribute("aria-hidden", "false");
  } else {
    panel.setAttribute("inert", "");
    panel.setAttribute("aria-hidden", "true");
  }
}

export function isCreatorOpen() {
  return !!$(".app")?.classList.contains("creator-open");
}

function positionCreatorFromAgent() {
  const stage = $("#agentStage");
  const creator = $("#creatorPanel");
  const sidebar = stage?.querySelector(".agent-sidebar");
  if (!stage || !creator || !sidebar) return;
  const stageRect = stage.getBoundingClientRect();
  const sidebarRect = sidebar.getBoundingClientRect();
  const drawer = getComputedStyle(sidebar).position === "absolute";
  const left = drawer ? stageRect.left : sidebarRect.right;
  creator.style.setProperty("--creator-agent-left", `${Math.round(left)}px`);
  creator.style.setProperty("--creator-agent-width", `${Math.round(stageRect.right - left)}px`);
}

export function openCreator(options = {}) {
  const app = $(".app");
  if (!app) return;
  openedFromAgent = !!options.fromAgent;
  app.classList.add("creator-open");
  if (openedFromAgent) app.classList.add("creator-from-agent");
  if (openedFromAgent) positionCreatorFromAgent();
  setPanelInert(true);
  if (openedFromAgent) {
    const agentButton = $("#agentBtn");
    agentButton?.classList.add("on");
    agentButton?.setAttribute("aria-current", "page");
    const main = $("#agentStage .agent-main");
    if (main) main.inert = true;
  }
  // 手机上是贴着顶栏的小浮窗：不自动聚焦输入框，否则一打开就弹键盘，
  // 浮窗会被顶得只剩一条；让用户先看清草稿区。
  if (isMobileLayout()) $("#creatorCloseBtn")?.focus({ preventScroll: true });
  else $("#creatorBrief")?.focus();
  document.dispatchEvent(new CustomEvent("dimworld:creator-opened"));
}

export function closeCreator() {
  const app = $(".app");
  if (!app) return;
  const wasOpen = app.classList.contains("creator-open");
  app.classList.remove("creator-open");
  app.classList.remove("creator-from-agent");
  setPanelInert(false);
  if (openedFromAgent) {
    const main = $("#agentStage .agent-main");
    if (main) main.inert = false;
    const agentButton = $("#agentBtn");
    if (!document.body.classList.contains("agent-stage-open")) {
      agentButton?.classList.remove("on");
      agentButton?.removeAttribute("aria-current");
    } else {
      const roleBtn = $("#agentRoleBtn");
      if (roleBtn?.getClientRects().length) roleBtn.focus({ preventScroll: true });
      else $("#historyToggle")?.focus({ preventScroll: true });
    }
  }
  openedFromAgent = false;
  if (!isMobileLayout()) $("#creatorBrief")?.blur();
  if (wasOpen) document.dispatchEvent(new CustomEvent("dimworld:creator-closed"));
}

function activeKind() {
  return kind;
}

function renderChips() {
  const box = $("#creatorChips");
  if (!box) return;
  const chips = [];
  if (state.character?.scenario) {
    chips.push(`<button type="button" class="creator-chip${contextOn.scene ? " on" : ""}" data-context="scene">本场</button>`);
  }
  if (state.character?.name) {
    chips.push(`<button type="button" class="creator-chip${contextOn.cast ? " on" : ""}" data-context="cast">在场 · ${escapeHtml(state.character.name)}</button>`);
  }
  if (state.chatId) {
    chips.push(`<button type="button" class="creator-chip${contextOn.recent ? " on" : ""}" data-context="recent">最近 3 条</button>`);
  }
  box.innerHTML = chips.join("");
}

function collectContext() {
  const context = { scene: "", cast: [], recent: [] };
  if (contextOn.scene && state.character?.scenario) context.scene = state.character.scenario;
  if (contextOn.cast && state.character?.name) context.cast = [state.character.name];
  if (contextOn.recent) {
    context.recent = (state.chat?.messages || [])
      .slice(-3)
      .map((msg) => `${msg.is_user ? "你" : msg.name || "角色"}：${messageText(msg).slice(0, 120)}`);
  }
  return context;
}

function row(label, value, clamp = "") {
  if (!value) return "";
  const text = Array.isArray(value) ? value.join(" · ") : String(value);
  return `<div class="draft-row"><span class="draft-key">${escapeHtml(label)}</span><span class="draft-val ${clamp}">${escapeHtml(text)}</span></div>`;
}

function characterFields(draft) {
  return [
    row("名字", draft.name),
    row("一句话", draft.tagline),
    row("描述", draft.description, "clamp"),
    row("性格", draft.personality, "clamp"),
    row("场景", draft.scenario, "clamp"),
    row("开场白", draft.first_mes, "clamp"),
    row("示例", draft.mes_example, "clamp"),
    row("标签", draft.tags),
    row("头像", draft.avatar_prompt, "clamp"),
  ].join("");
}

function entryKeys(entry) {
  const raw = entry?.keys ?? entry?.key ?? [];
  if (Array.isArray(raw)) return raw.map((key) => String(key).trim()).filter(Boolean);
  return String(raw)
    .split(/[,，、]/)
    .map((key) => key.trim())
    .filter(Boolean);
}

function beatText(beat) {
  if (typeof beat === "string") return beat;
  if (beat && typeof beat === "object") return beat.text || beat.summary || beat.action || "";
  return String(beat ?? "");
}

function worldFields(draft) {
  const entries = Array.isArray(draft.entries) ? draft.entries : [];
  if (!entries.length) return `<div class="draft-raw">这版没有条目，换一版或手动补。</div>`;
  return entries
    .map(
      (entry, index) => `<div class="draft-row"><span class="draft-key">条目 ${index + 1}</span><span class="draft-val">
        <b>${escapeHtml(entryKeys(entry).join(" / ") || "无触发词")}</b><br>
        ${escapeHtml(entry.content || "")}
      </span></div>`,
    )
    .join("");
}

function plotFields(draft) {
  const beats = Array.isArray(draft.beats) ? draft.beats : [];
  const scene = String(draft.scene || "").trim();
  const sceneRow = scene
    ? `<div class="draft-row"><span class="draft-key">场景</span><span class="draft-val">${escapeHtml(scene)}</span></div>`
    : "";
  if (!beats.length) return `${sceneRow}<div class="draft-raw">这版没有节拍，换一版或手动补。</div>`;
  return (
    sceneRow +
    beats
      .map(
        (beat, index) =>
          `<div class="draft-row"><span class="draft-key">${index + 1} · ${escapeHtml(beat.kind || "beat")}</span><span class="draft-val">${escapeHtml(beat.text || "")}${beat.branch ? `<br><span class="ghost-link">分支：${escapeHtml(beat.branch)}</span>` : ""}</span></div>`,
      )
      .join("")
  );
}

function worldEntries(draft) {
  const raw = draft?.world?.entries ?? draft?.entries;
  if (Array.isArray(raw)) return raw.filter(Boolean);
  if (raw && typeof raw === "object") return Object.values(raw).filter(Boolean);
  return [];
}

function ensembleCharacters(draft) {
  return Array.isArray(draft?.characters) ? draft.characters.filter((item) => item && typeof item === "object") : [];
}

function ensembleOpening(draft) {
  const opening = draft?.opening;
  return opening && typeof opening === "object" ? opening : {};
}

function ensembleCharacter(draft, index) {
  const tags = Array.isArray(draft.tags) ? draft.tags : draft.tags ? [draft.tags] : [];
  const description = String(draft.description || "").trim();
  const personality = String(draft.personality || "").trim();
  const scenario = String(draft.scenario || "").trim();
  const firstMes = String(draft.first_mes || "").trim();
  return `<article class="ensemble-char">
    <div class="ensemble-char-head"><span class="ensemble-num">${String(index + 1).padStart(2, "0")}</span><b>${escapeHtml(draft.name || "未命名")}</b><span>${escapeHtml(draft.tagline || "")}</span></div>
    <p><span class="ensemble-label">身份</span>${escapeHtml(description || "身份与处境未写")}</p>
    <div class="ensemble-char-line"><span class="ensemble-label">性格</span><span>${escapeHtml(personality || "性格未写")}</span></div>
    ${scenario ? `<div class="ensemble-char-line"><span class="ensemble-label">入场</span><span>${escapeHtml(scenario)}</span></div>` : ""}
    ${firstMes ? `<div class="ensemble-char-line ensemble-char-voice"><span class="ensemble-label">开口</span><span>${escapeHtml(firstMes)}</span></div>` : ""}
    <div class="ensemble-char-foot"><span>标签</span><span>${escapeHtml(tags.slice(0, 2).join(" / ") || "无标签")}</span></div>
  </article>`;
}

function ensembleFields(draft) {
  const entries = worldEntries(draft);
  const characters = ensembleCharacters(draft);
  const opening = ensembleOpening(draft);
  const book = draft?.world?.book_name || "未命名世界";
  const beats = Array.isArray(opening.beats) ? opening.beats : [];
  const worldNotes = entries.length
    ? entries
        .slice(0, 3)
        .map(
          (entry) => `<div class="ensemble-world-note">
            <span class="ensemble-world-keys">${entryKeys(entry).map((key) => `<i>${escapeHtml(key)}</i>`).join("") || "<i>无关键词</i>"}</span>
            <p>${escapeHtml(String(entry.content || "").trim() || "条目正文未写")}</p>
          </div>`,
        )
        .join("")
    : '<div class="draft-raw">这版还没有世界书条目，换一版。</div>';
  return `<div class="ensemble-preview">
    <div class="ensemble-world">
      <div class="ensemble-kicker">世界观 · 一页纸</div>
      <b>${escapeHtml(book)}</b>
      <span>${entries.length} 条世界规则 · ${characters.length} 位角色</span>
      <div class="ensemble-world-notes">${worldNotes}</div>
      ${entries.length > 3 ? `<span class="ensemble-more">还有 ${entries.length - 3} 条，采用后全部写入世界书</span>` : ""}
    </div>
    <div class="ensemble-section-head">角色 · 三张卡</div>
    <div class="ensemble-cast">${characters.map((item, index) => ensembleCharacter(item, index)).join("") || '<div class="draft-raw">这版没有角色，换一版。</div>'}</div>
    <div class="ensemble-opening">
      <div class="ensemble-kicker">第一幕 · ${escapeHtml(opening.speaker || "待定")}</div>
      <b>${escapeHtml(opening.summary || "还没有开场")}</b>
      <p><span class="ensemble-label">时间地点</span>${escapeHtml(opening.scene || "未写")}</p>
      <div class="ensemble-opening-text">${escapeHtml(opening.text || "")}</div>
      ${beats.length ? `<div class="ensemble-section-sub">可演方向</div><ol>${beats.map((beat) => `<li>${escapeHtml(beatText(beat))}</li>`).join("")}</ol>` : ""}
    </div>
  </div>`;
}

function checkEnsemble(draft) {
  const issues = [];
  const entries = worldEntries(draft);
  const characters = ensembleCharacters(draft);
  const names = characters.map((item) => String(item.name || "").trim()).filter(Boolean);
  const opening = ensembleOpening(draft);
  if (!draft?.world?.book_name) issues.push("世界书缺书名");
  if (entries.length < 3) issues.push("世界书少于 3 条，场景容易发空");
  if (entries.length > 6) issues.push("世界书超过 6 条，先把场景收窄");
  entries.forEach((entry, index) => {
    if (!String(entry?.content || "").trim()) issues.push(`世界书第 ${index + 1} 条没有正文`);
    if (!entryKeys(entry).length) issues.push(`世界书第 ${index + 1} 条没有触发词`);
  });
  if (characters.length !== 3) issues.push("角色需要恰好 3 个");
  if (new Set(names).size !== names.length) issues.push("角色名有重复");
  characters.forEach((item) => {
    if (!item.name) issues.push("有角色缺名字");
    if (!String(item.description || "").trim()) issues.push(`${item.name || "某个角色"}缺身份/处境`);
    if (!String(item.personality || "").trim()) issues.push(`${item.name || "某个角色"}缺性格`);
    if (!String(item.scenario || "").trim()) issues.push(`${item.name || "某个角色"}缺入场场景`);
    if (!String(item.first_mes || "").trim()) issues.push(`${item.name || "某个角色"}缺开场白`);
  });
  if (!String(opening.scene || "").trim()) issues.push("第一幕缺时间地点");
  if (!String(opening.text || "").trim()) issues.push("第一幕没有可开演的正文");
  if (!String(opening.speaker || "").trim()) issues.push("第一幕缺说话人");
  else if (!names.includes(String(opening.speaker))) issues.push("第一幕的说话人不在角色表里");
  return issues;
}

function cardHtml(id, data) {
  const draft = data.draft || {};
  const body =
    data.kind === "ensemble"
      ? ensembleFields(draft)
      : data.kind === "world"
        ? worldFields(draft)
        : data.kind === "plot"
          ? plotFields(draft)
          : characterFields(draft);
  const raw = data.raw ? `<div class="draft-raw">${escapeHtml(data.raw)}</div>` : "";
  const issues = data.issues || [];
  const issuesHtml = issues.length
    ? `<div class="ensemble-issues"><span>检查 · ${issues.length}</span><ul>${issues.slice(0, 6).map((issue) => `<li>${escapeHtml(issue)}</li>`).join("")}</ul></div>`
    : data.kind === "ensemble"
      ? '<div class="ensemble-ok">检查通过：世界、角色和第一幕都能直接落盘。</div>'
      : "";
  const adoptLabel = data.kind === "world" ? "建世界书" : data.kind === "plot" ? "插入本场" : data.kind === "ensemble" ? "全部采用" : "采用并建卡";
  const adoptable = Boolean(data.draft) && (data.kind !== "ensemble" || (ensembleCharacters(data.draft).length > 0 && !issues.length));
  return `<article class="draft-card${data.kind === "ensemble" ? " draft-card-ensemble" : ""}" data-draft-id="${id}">
    <div class="draft-head">
      <span class="draft-kind">${KIND_LABEL[data.kind] || "草稿"}</span>
      <span class="draft-badge">草稿 ${String(id).padStart(2, "0")}</span>
    </div>
    <div class="draft-fields">${body}${raw}${issuesHtml}</div>
    <div class="draft-actions">
      <button class="send-btn" type="button" data-adopt="${id}"${adoptable ? "" : " disabled"}>${adoptLabel}</button>
      <button class="continue-btn" type="button" data-revise="${id}">改一版</button>
      <button class="continue-btn" type="button" data-again="${id}">再来一组</button>
      <span class="ghost-link" data-state="${id}">未采用</span>
    </div>
  </article>`;
}

function appendCard(response, brief = "") {
  const thread = $("#creatorThread");
  if (!thread) return;
  thread.querySelector(".creator-empty")?.remove();
  draftSeq += 1;
  const data = {
    kind: response.kind || activeKind(),
    draft: response.draft,
    raw: response.raw || "",
    brief,
  };
  if (data.kind === "ensemble" && data.draft) {
    data.issues = [...new Set([...(response.issues || []), ...checkEnsemble(data.draft)])];
  }
  drafts.set(draftSeq, data);
  thread.insertAdjacentHTML("beforeend", cardHtml(draftSeq, data));
  if (response.notes) {
    thread.insertAdjacentHTML("beforeend", `<div class="creator-note">${escapeHtml(response.notes)}</div>`);
  }
  while (thread.querySelectorAll(".draft-card").length > 6) {
    thread.querySelector(".draft-card")?.remove();
  }
  const card = thread.querySelector(`[data-draft-id="${draftSeq}"]`);
  if (card && data.kind === "ensemble") {
    const top = card.getBoundingClientRect().top - thread.getBoundingClientRect().top + thread.scrollTop;
    thread.scrollTop = Math.max(0, top - 6);
  } else {
    thread.scrollTop = thread.scrollHeight;
  }
}

function setBusy(busy) {
  const button = $("#creatorGo");
  if (!button) return;
  button.disabled = busy;
  button.textContent = busy ? (activeKind() === "ensemble" ? "搭班底…" : "写一版…") : activeKind() === "ensemble" ? "生成一组" : "写一版";
}

async function generate(brief, previous = null) {
  const text = String(brief || "").trim();
  if (!text) {
    $("#creatorBrief")?.focus();
    return;
  }
  setBusy(true);
  try {
    const payload = {
      kind: activeKind(),
      brief: text,
      context: collectContext(),
      constraints: { language: "zh", max_words: activeKind() === "ensemble" ? 1200 : 220 },
    };
    if (previous) payload.previous = previous;
    const response = await postJSON("api/creator/draft", payload);
    last = { brief: text, kind: response.kind || activeKind(), draft: response.draft };
    appendCard(response, text);
  } catch (err) {
    toast(`设定师没写成：${err.message}`, true);
  } finally {
    setBusy(false);
  }
}

async function adopt(id, button) {
  const data = drafts.get(Number(id));
  if (!data?.draft) return;
  const stateLabel = document.querySelector(`[data-state="${id}"]`);
  button.disabled = true;
  try {
    if (data.kind === "ensemble") await adoptEnsemble(data.draft);
    else if (data.kind === "character") await adoptCharacter(data.draft);
    else if (data.kind === "world") await adoptWorld(data.draft);
    else await adoptPlot(data.draft);
    adoptedCount += 1;
    button.textContent = "已采用";
    if (stateLabel) stateLabel.textContent = `已采用 · 草稿箱 ${adoptedCount}`;
    if (stateLabel) stateLabel.classList.add("adopted");
  } catch (err) {
    button.disabled = false;
    toast(`采用失败：${err.message}`, true);
  }
}

function characterPayload(draft) {
  return {
    name: draft.name,
    description: draft.description || "",
    personality: draft.personality || "",
    scenario: draft.scenario || "",
    first_mes: draft.first_mes || "",
    mes_example: draft.mes_example || "",
    creator_notes: draft.tagline || "",
    tags: Array.isArray(draft.tags) ? draft.tags : [],
  };
}

async function adoptCharacter(draft) {
  if (!draft.name) throw new Error("草稿缺名字");
  const saved = await postJSON("api/characters", characterPayload(draft));
  toast(`已建卡：${saved.name}`);
  await loadCharacters();
  await selectCharacter(saved.id);
}

function uniqueWorldName(base, existing) {
  const clean = String(base || "").trim() || `设定世界-${Date.now()}`;
  if (!existing.includes(clean)) return clean;
  let index = 2;
  while (existing.includes(`${clean}-${index}`)) index += 1;
  return `${clean}-${index}`;
}

async function saveWorldBook(draft, quiet = false) {
  const entries = worldEntries(draft);
  if (!entries.length) throw new Error("世界书没有条目");
  const existing = (await getJSON("api/worlds").catch(() => [])).map((item) => item.name).filter(Boolean);
  const name = uniqueWorldName(draft?.world?.book_name || draft?.book_name, existing);
  const body = { entries: {} };
  entries.forEach((entry, index) => {
    body.entries[String(index)] = {
      uid: Date.now() + index,
      key: entryKeys(entry),
      keysecondary: [],
      comment: entry.comment || "",
      content: entry.content || "",
      position: entry.position ?? 0,
      depth: entry.depth ?? 4,
      order: 100 + index,
      disable: false,
      selective: true,
    };
  });
  await putJSON(`api/worlds/${encodeURIComponent(name)}`, body);
  if (!quiet) toast(`已写入世界书：${name}`);
  return name;
}

async function adoptWorld(draft) {
  await saveWorldBook(draft);
}

async function bindActorWorld(characterId, worldName) {
  const actor = await getJSON(`api/actors/${encodeURIComponent(characterId)}`).catch(() => ({}));
  await putJSON(`api/actors/${encodeURIComponent(characterId)}`, {
    ...actor,
    id: characterId,
    world_id: worldName,
  });
}

function openingChatId() {
  const stamp = new Date();
  const pad = (value) => String(value).padStart(2, "0");
  return `opening-${stamp.getFullYear()}${pad(stamp.getMonth() + 1)}${pad(stamp.getDate())}-${pad(stamp.getHours())}${pad(stamp.getMinutes())}${pad(stamp.getSeconds())}`;
}

async function createOpeningChat(character, opening) {
  const text = String(opening.text || "").trim();
  if (!text) return "";
  const scene = String(opening.scene || opening.summary || "").trim();
  const chatId = openingChatId();
  const sendDate = new Date().toISOString();
  const messages = [];
  if (scene) {
    messages.push({
      name: "旁白",
      is_user: false,
      is_system: true,
      send_date: sendDate,
      mes: scene,
      extra: {},
      swipes: [],
      swipe_id: 0,
      swipe_info: [],
    });
  }
  messages.push({
    name: character.name,
    is_user: false,
    is_system: false,
    send_date: sendDate,
    mes: text,
    extra: {},
    swipes: [text],
    swipe_id: 0,
    swipe_info: [],
  });
  await postJSON(`api/chats/${encodeURIComponent(character.id)}/${encodeURIComponent(chatId)}`, {
    header: {
      chat_metadata: { opening: true, greeting_index: 0 },
      user_name: "User",
      character_name: character.name,
    },
    messages,
  });
  return chatId;
}

async function adoptEnsemble(draft) {
  const issues = checkEnsemble(draft);
  if (issues.length) throw new Error(`先修好：${issues[0]}`);
  const characters = ensembleCharacters(draft);
  if (!characters.length) throw new Error("这版没有角色");
  if (characters.some((item) => !String(item.name || "").trim())) throw new Error("有角色缺名字");
  const opening = ensembleOpening(draft);
  let worldName = "";
  const created = [];
  try {
    worldName = await saveWorldBook(draft, true);
    for (const item of characters) {
      const saved = await postJSON("api/characters", characterPayload(item));
      created.push(saved);
      await bindActorWorld(saved.id, worldName);
    }
  } catch (err) {
    await Promise.all(created.map((item) => deleteJSON(`api/characters/${encodeURIComponent(item.id)}`).catch((cleanupErr) => console.warn("回滚角色失败", item.id, cleanupErr))));
    if (worldName) await deleteJSON(`api/worlds/${encodeURIComponent(worldName)}`).catch((cleanupErr) => console.warn("回滚世界失败", worldName, cleanupErr));
    throw err;
  }
  const primary = created.find((item) => item.name === opening.speaker) || created[0];
  let chatId = "";
  if (String(opening.text || "").trim()) {
    chatId = await createOpeningChat(primary, opening).catch((err) => {
      toast(`第一幕没能单独开：${err.message}`, true);
      return "";
    });
  }
  await loadCharacters();
  await selectCharacter(primary.id);
  if (chatId) await loadChat(primary.id, chatId);
  closeCreator();
  toast(`已组班：${characters.length} 位角色 · 世界「${worldName}」`);
}

async function adoptPlot(draft) {
  if (!state.character || !state.chatId) throw new Error("先选一个会话");
  const beats = Array.isArray(draft.beats) ? draft.beats : [];
  const scene = String(draft.scene || "").trim();
  const text = [scene ? `场景：${scene}` : "", ...beats.map((beat, index) => `${index + 1}. ${beat.text || ""}`)]
    .filter(Boolean)
    .join("\n");
  if (!text.trim()) throw new Error("草稿没有可插入的节拍");
  const chat = await postJSON(
    `api/chats/${encodeURIComponent(state.character.id)}/${encodeURIComponent(state.chatId)}/messages/system`,
    { text, name: "设定师" },
  );
  state.chat = chat;
  renderAll();
  toast("已把这段旁白插到本场末尾");
}

function switchKind(next) {
  kind = next;
  document.querySelectorAll("#creatorTabs [data-kind]").forEach((button) => {
    const on = button.dataset.kind === next;
    button.classList.toggle("on", on);
    button.setAttribute("aria-selected", String(on));
  });
  const brief = $("#creatorBrief");
  if (brief) {
    brief.placeholder =
      next === "ensemble"
        ? "雪原旅店，三个各怀秘密的人…"
        : next === "world"
          ? "一个地点、一条规则、一种氛围…"
          : next === "plot"
            ? "本场的时间地点、谁进来、留下什么钩子…"
            : "你想要谁、在哪、发生什么…";
  }
  const go = $("#creatorGo");
  if (go && !go.disabled) go.textContent = next === "ensemble" ? "生成一组" : "写一版";
}

export function initCreator() {
  document.addEventListener("dimworld:open-creator", () => openCreator({ fromAgent: true }));
  document.addEventListener("dimworld:close-creator", closeCreator);
  window.addEventListener("resize", () => {
    if (openedFromAgent && isCreatorOpen()) positionCreatorFromAgent();
  });
  // 手机浮窗没有遮罩，点到舞台就收起。
  document.addEventListener("pointerdown", (event) => {
    if (!isMobileLayout() || !isCreatorOpen()) return;
    if (event.target.closest("#creatorPanel")) return;
    closeCreator();
  });
  $("#creatorTabs")?.addEventListener("click", (event) => {
    const button = event.target.closest("[data-kind]");
    if (button) switchKind(button.dataset.kind);
  });
  $("#creatorChips")?.addEventListener("click", (event) => {
    const chip = event.target.closest("[data-context]");
    if (!chip) return;
    const key = chip.dataset.context;
    contextOn[key] = !contextOn[key];
    renderChips();
  });
  $("#creatorGo")?.addEventListener("click", () => {
    generate($("#creatorBrief")?.value, pendingPrevious);
    pendingPrevious = null;
  });
  $("#creatorBrief")?.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      generate($("#creatorBrief")?.value, pendingPrevious);
      pendingPrevious = null;
    }
  });
  $("#creatorThread")?.addEventListener("click", (event) => {
    const adoptButton = event.target.closest("[data-adopt]");
    if (adoptButton) {
      adopt(adoptButton.dataset.adopt, adoptButton);
      return;
    }
    const revise = event.target.closest("[data-revise]");
    if (revise) {
      const data = drafts.get(Number(revise.dataset.revise));
      if (!data) return;
      pendingPrevious = data.draft;
      const brief = $("#creatorBrief");
      if (brief) {
        const issues = data.issues || [];
        brief.value = issues.length
          ? `在上一版基础上修复：${issues.join("；")}。保持未提到的字段不变。`
          : "在上一版基础上改：";
        brief.focus();
        brief.setSelectionRange(brief.value.length, brief.value.length);
      }
      return;
    }
    const again = event.target.closest("[data-again]");
    if (again) {
      const data = drafts.get(Number(again.dataset.again));
      const base = data?.brief || last?.brief || "";
      pendingPrevious = null;
      generate(base ? `${base}\n换一个方向，不要重复上一版。` : "换一个方向，不要重复上一版。");
    }
  });
  document.addEventListener("dimworld:chat-loaded", renderChips);
  renderChips();
}
