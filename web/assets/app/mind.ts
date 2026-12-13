// 工作台 · 心智页：角色心智卡、这一拍的内在调度、离场后的世界自走
import { $ } from "./dom.ts";
import {
  apiUrl,
  clampText,
  deleteJSON,
  errorMessage,
  escapeAttr,
  escapeHtml,
  putJSON,
  toast,
} from "./api.ts";
import { state } from "./state.ts";
import type { BeatCard, BeatMemory, ChatRecord, MindCard, OffscreenBeat } from "./types.ts";

const MIND_ROWS: Array<[keyof MindCard, string]> = [
  ["desire", "想要"],
  ["fear", "怕什么"],
  ["stance", "对谁什么态度"],
  ["unresolved", "还欠着"],
  ["knowledge_gap", "不知道"],
];

const MIND_EDIT_ROWS: Array<[keyof MindCard, string, number]> = [
  ["desire", "想要", 2],
  ["fear", "怕什么", 2],
  ["secret", "暗牌 · 不会说出口", 3],
  ["stance", "对谁什么态度", 2],
  ["mood", "情绪（一个词）", 1],
  ["unresolved", "还欠着", 2],
  ["knowledge_gap", "不知道 / 可能误以为", 3],
];

const BEAT_ROWS: Array<[keyof BeatCard, string]> = [
  ["driver", "驱动"],
  ["want", "这一拍想要"],
  ["obstacle", "阻碍"],
  ["tactic", "手段"],
  ["change", "改变了什么"],
  ["exit_pressure", "离场压力"],
];

function activeChat(): ChatRecord | null {
  return state.sceneMode === "group" ? state.groupChat : state.chat;
}

function displayName(id: string): string {
  const card = state.characters.find((item) => item.id === id);
  return card?.name || id;
}

function actorIds(mindActors: Record<string, MindCard>): string[] {
  const known = new Set<string>(Object.keys(mindActors));
  const ordered: string[] = [];
  const sceneCast = state.scene?.castIds || [];
  for (const id of sceneCast) {
    if (known.has(id) && !ordered.includes(id)) ordered.push(id);
  }
  const characterId = state.character?.id;
  if (characterId && known.has(characterId) && !ordered.includes(characterId)) ordered.push(characterId);
  for (const id of Object.keys(mindActors)) {
    if (!ordered.includes(id)) ordered.push(id);
  }
  return ordered;
}

function row(label: string, value: unknown, className = ""): string {
  const text = String(value || "").trim();
  if (!text) return "";
  return `<div class="mind-row${className ? ` ${className}` : ""}"><span class="mind-key">${escapeHtml(label)}</span><span class="mind-value">${escapeHtml(text)}</span></div>`;
}

function beatDetails(beat: BeatMemory | undefined): string {
  const latest = beat?.latest;
  if (!latest) return "";
  const rows = BEAT_ROWS.map(([key, label]) => row(label, latest[key])).join("");
  const turn = Number(beat?.turn || 0);
  if (!rows && !latest.subtext) return "";
  return `<details class="mind-beat">
    <summary>这一拍的内在调度${turn > 0 ? ` · 第 ${turn} 拍` : ""}</summary>
    <div class="mind-beat-body">
      ${rows || '<div class="mind-row"><span class="mind-value dim">没有留下可用调度。</span></div>'}
      ${latest.subtext ? `<div class="mind-row mind-subtext"><span class="mind-key">不会说出口</span><span class="mind-value">${escapeHtml(latest.subtext)}</span></div>` : ""}
    </div>
  </details>`;
}

function editDetails(id: string, card: MindCard | undefined): string {
  const fields = MIND_EDIT_ROWS.map(([key, label, rows]) => {
    const value = String(card?.[key] ?? "");
    return `<label class="mind-edit-field">
      <span>${escapeHtml(label)}</span>
      <textarea data-mind-field="${escapeAttr(String(key))}" rows="${rows}" placeholder="留空 = 不写这一项">${escapeHtml(value)}</textarea>
    </label>`;
  }).join("");
  return `<details class="mind-edit">
    <summary>${card?.manual ? "手动卡 · 编辑" : "编辑这张卡"}</summary>
    <div class="mind-edit-body">
      ${fields}
      <div class="mind-edit-actions">
        <button type="button" class="mind-edit-save" data-mind-save="${escapeAttr(id)}">保存并接管</button>
        ${card?.manual ? `<button type="button" class="mind-edit-reset" data-mind-reset="${escapeAttr(id)}">恢复自动</button>` : ""}
      </div>
      <div class="mind-edit-hint">保存后这张卡进入手动模式，不再被自动归纳覆盖；恢复自动会按账本重新生成。</div>
    </div>
  </details>`;
}

function mindCard(id: string, card: MindCard | undefined, beat: BeatMemory | undefined): string {
  const name = displayName(id);
  const mood = String(card?.mood || "").trim();
  const turn = Number(card?.turn || beat?.turn || 0);
  const rows = MIND_ROWS.map(([key, label]) => row(label, card?.[key])).join("");
  const secret = String(card?.secret || "").trim();
  return `<article class="mind-card">
    <div class="mind-card-head">
      <span class="mind-avatar" aria-hidden="true">${escapeHtml(name.slice(0, 1))}</span>
      <span class="mind-name">${escapeHtml(name)}</span>
      ${card?.manual ? '<span class="mind-manual">手动</span>' : ""}
      ${mood ? `<span class="mind-mood">${escapeHtml(mood)}</span>` : ""}
      <span class="mind-turn">${turn > 0 ? `拍 ${turn}` : "尚未成卡"}</span>
    </div>
    <div class="mind-rows">
      ${rows || '<div class="mind-row"><span class="mind-value dim">这个角色还没有可用的心智卡。</span></div>'}
    </div>
    ${secret ? `<details class="mind-secret"><summary>暗牌 · 不会说出口</summary><div class="mind-secret-text">${escapeHtml(secret)}</div></details>` : ""}
    ${beatDetails(beat)}
    ${editDetails(id, card)}
  </article>`;
}

function offscreenCard(beat: OffscreenBeat, present: Set<string>): string {
  const name = String(beat.name || "").trim() || "未命名角色";
  const ticks = Number(beat.ticks || 0);
  const action = String(beat.action || "").trim();
  const intent = String(beat.intent || "").trim();
  const history = (beat.history || []).map((item) => String(item || "").trim()).filter(Boolean);
  const here = present.has(name);
  return `<article class="offscreen-card${here ? " is-present" : ""}">
    <div class="offscreen-head">
      <span class="offscreen-name">${escapeHtml(name)}</span>
      <span class="offscreen-state">${here ? "在场 · 未开口" : "已离场"}</span>
      <span class="mind-turn">${ticks > 0 ? `已自走 ${ticks} 拍` : `第 ${Number(beat.turn || 0) || "—"} 拍`}</span>
    </div>
    ${action ? `<div class="offscreen-row"><span class="mind-key">这一拍</span><span class="mind-value">${escapeHtml(action)}</span></div>` : ""}
    ${intent ? `<div class="offscreen-row"><span class="mind-key">下一步</span><span class="mind-value">${escapeHtml(intent)}</span></div>` : ""}
    ${here && ticks > 0 ? '<div class="offscreen-echo">刚回场：下一拍先落一个可见痕迹再开口，不解释离场过程。</div>' : ""}
    ${history.length ? `<details class="offscreen-history"><summary>离场后已经做过 ${history.length} 件事</summary><ol>${history.map((item) => `<li>${escapeHtml(item)}</li>`).join("")}</ol></details>` : ""}
  </article>`;
}

function mindPath(actorId: string): string | null {
  const chatId = state.sceneMode === "group" ? state.groupChatId : state.chatId;
  if (!chatId) return null;
  if (state.sceneMode === "group") {
    const groupId = state.scene?.group?.id || state.scene?.id;
    if (!groupId) return null;
    return apiUrl(
      `api/groups/${encodeURIComponent(groupId)}/chats/${encodeURIComponent(chatId)}/mind/${encodeURIComponent(actorId)}`,
    );
  }
  const characterId = state.character?.id;
  if (!characterId) return null;
  return apiUrl(
    `api/chats/${encodeURIComponent(characterId)}/${encodeURIComponent(chatId)}/mind/${encodeURIComponent(actorId)}`,
  );
}

function applySavedCard(actorId: string, card: MindCard): void {
  const chat = activeChat();
  if (!chat) return;
  const header = (chat.header ??= {});
  const meta = (header.chat_metadata ??= {});
  const mind = (meta.dimworld_mind ??= {});
  const actors = (mind.actors ??= {});
  actors[actorId] = card;
}

async function saveMind(actorId: string, detail: HTMLElement, button: HTMLButtonElement): Promise<void> {
  const path = mindPath(actorId);
  if (!path) {
    toast("还没有选中可编辑的会话", true);
    return;
  }
  const payload: Record<string, string> = {};
  detail.querySelectorAll<HTMLTextAreaElement>("textarea[data-mind-field]").forEach((field) => {
    const key = field.dataset.mindField;
    if (key) payload[key] = field.value.trim();
  });
  button.disabled = true;
  try {
    const result = await putJSON<{ card?: MindCard }>(path, payload);
    if (result.card) applySavedCard(actorId, result.card);
    renderMindPanel();
    toast("心智卡已保存并接管");
  } catch (error) {
    toast(errorMessage(error), true);
  } finally {
    button.disabled = false;
  }
}

async function resetMind(actorId: string, button: HTMLButtonElement): Promise<void> {
  const path = mindPath(actorId);
  if (!path) {
    toast("还没有选中可编辑的会话", true);
    return;
  }
  button.disabled = true;
  try {
    const result = await deleteJSON<{ card?: MindCard | null }>(path);
    const chat = activeChat();
    const actors = chat?.header?.chat_metadata?.dimworld_mind?.actors;
    if (actors) {
      if (result.card) actors[actorId] = result.card;
      else delete actors[actorId];
    }
    renderMindPanel();
    toast(result.card ? "已恢复自动归纳" : "已恢复自动，暂无足够信息重算");
  } catch (error) {
    toast(errorMessage(error), true);
  } finally {
    button.disabled = false;
  }
}

export function renderMindPanel(): void {
  const root = $("#mindPanel");
  if (!root) return;
  const chat = activeChat();
  if (!chat) {
    root.innerHTML = `<div class="empty-state small"><span>选择一场对话后显示角色心智。</span></div>`;
    return;
  }
  const meta = chat.header?.chat_metadata || {};
  const mindActors = meta.dimworld_mind?.actors || {};
  const groupBeats = meta.dimworld_group_beat?.actors || {};
  const singleBeat = meta.dimworld_beat;
  const ids = actorIds(mindActors);
  const director = meta.dimworld_director || {};
  const present = new Set((director.present || []).map((name) => String(name || "").trim()).filter(Boolean));
  const offscreen = (director.offscreen || []).filter((beat) => beat && (beat.action || beat.intent || beat.history?.length));
  const cards = ids.map((id) => mindCard(id, mindActors[id], state.sceneMode === "group" ? groupBeats[id] : singleBeat)).join("");
  const groupHint = state.sceneMode === "group"
    ? "每个在场角色各有一份，不串卡；暗牌只给作者看，不进正文。"
    : "单聊角色的长期心智；暗牌只给作者看，不进正文。";
  root.innerHTML = `
    <div class="field">
      <div class="field-head"><span class="field-label">角色心智</span><span class="spacer"></span><span class="badge">${ids.length} 人</span></div>
      <div class="field-text dim">${escapeHtml(groupHint)}</div>
      <div class="mind-list">${cards || '<div class="empty-state small"><span>还没有心智卡。先进行一拍对话。</span></div>'}</div>
    </div>
    <div class="field">
      <div class="field-head"><span class="field-label">离场自走</span><span class="spacer"></span><span class="badge">${offscreen.length} 人</span></div>
      <div class="field-text dim">没开口的角色也有自己的暗线；真正离场时，上一拍的计划会在下一拍变成已发生的动作，历史只在离场期间累积。</div>
      <div class="offscreen-list">${offscreen.map((beat) => offscreenCard(beat, present)).join("") || '<div class="empty-state small"><span>当前没有暗场角色。</span></div>'}</div>
    </div>
    <div class="field">
      <div class="field-head"><span class="field-label">导演在场</span><span class="spacer"></span><span class="badge">镜</span></div>
      <div class="field-text dim">${escapeHtml(clampText((director.present || []).join(" · ") || "尚未记录在场名单", 180))}</div>
    </div>`;
}

export function initMindPanel(): void {
  for (const name of ["dimworld:chat-loaded", "dimworld:scene-changed", "dimworld:scene-chats-changed"]) {
    document.addEventListener(name, () => renderMindPanel());
  }
  document.addEventListener("click", (event) => {
    const target = event.target as HTMLElement | null;
    if (target?.closest('.tab[data-tab="mind"]')) renderMindPanel();
    const save = target?.closest<HTMLButtonElement>("[data-mind-save]");
    if (save) {
      const actorId = save.dataset.mindSave || "";
      const detail = save.closest<HTMLElement>(".mind-edit");
      if (actorId && detail) void saveMind(actorId, detail, save);
      return;
    }
    const reset = target?.closest<HTMLButtonElement>("[data-mind-reset]");
    if (reset) {
      void resetMind(reset.dataset.mindReset || "", reset);
    }
  });
  renderMindPanel();
}
