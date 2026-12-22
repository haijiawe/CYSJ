import { EVENTS } from "../events.ts";
// 工作台 · 心智页：角色心智卡、这一拍的内在调度、离场后的世界自走
import { $ } from "./dom.ts";
import { clampText, escapeHtml, html, trustedHtml } from "./api.ts";
import { state } from "./state.ts";
import { sameScenePlace } from "./messages.ts";
import type { BeatCard, BeatMemory, ChatRecord, MindCard, OffscreenBeat } from "./types.ts";

const MIND_ROWS: Array<[keyof MindCard, string]> = [
  ["desire", "想要"],
  ["fear", "怕什么"],
  ["stance", "对谁什么态度"],
  ["unresolved", "还欠着"],
  ["knowledge_gap", "不知道"],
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

function actorLabel(value: string): string {
  const key = String(value || "").trim();
  if (!key) return "";
  const actor = (state.actors || []).find((item) => item.id === key || item.display_name === key);
  if (actor?.display_name) return actor.display_name;
  const card = (state.characters || []).find((item) => item.id === key || item.name === key);
  return card?.name || key;
}

function displayName(id: string): string {
  return actorLabel(id) || id;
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
      ${card?.self_authored ? '<span class="mind-self">自写</span>' : ""}
      ${mood ? `<span class="mind-mood">${escapeHtml(mood)}</span>` : ""}
      <span class="mind-turn">${turn > 0 ? `拍 ${turn}` : "尚未成卡"}</span>
    </div>
    <div class="mind-rows">
      ${rows || '<div class="mind-row"><span class="mind-value dim">这个角色还没有可用的心智卡。</span></div>'}
    </div>
    ${secret ? `<details class="mind-secret"><summary>暗牌 · 不会说出口</summary><div class="mind-secret-text">${escapeHtml(secret)}</div></details>` : ""}
    ${beatDetails(beat)}
  </article>`;
}

function offscreenCard(beat: OffscreenBeat, present: Set<string>): string {
  const name = actorLabel(String(beat.name || "")) || "未命名角色";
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

export function renderMindPanel(): void {
  const root = $("#mindPanel");
  if (!root) return;
  const chat = activeChat();
  if (!chat) {
    root.innerHTML = html`<div class="empty-state small"><span>选择一场对话后显示角色心智。</span></div>`;
    return;
  }
  const meta = chat.header?.chat_metadata || {};
  const mindActors = meta.dimworld_mind?.actors || {};
  const groupBeats = meta.dimworld_group_beat?.actors || {};
  const singleBeat = meta.dimworld_beat;
  const ids = actorIds(mindActors);
  const director = meta.dimworld_director || {};
  const sceneState = meta.dimworld_scene_state || {};
  const currentLocation = String(sceneState.location || "").trim();
  const actorLocations = sceneState.actor_locations || {};
  const castIds = state.scene?.castIds || [];
  // 分场后 director.present 可能是上一地点的旧名单；有 actor_locations
  // 时只认“钉在当前地点的人”，否则会把已经回到身边的艾达继续列为离场。
  const fromLocations = new Set<string>();
  if (currentLocation) {
    for (const id of castIds) {
      const at = String(actorLocations[id] || "").trim();
      if (!at || sameScenePlace(at, currentLocation)) fromLocations.add(actorLabel(id));
    }
  }
  const present = Object.keys(actorLocations).length
    ? fromLocations
    : new Set((director.present || []).map((name) => String(name || "").trim()).filter(Boolean));
  const offscreen = (director.offscreen || []).filter((beat) => {
    if (!beat || !(beat.action || beat.intent || beat.history?.length)) return false;
    const name = actorLabel(String(beat.name || ""));
    return !name || !present.has(name);
  });
  const cards = ids.map((id) => mindCard(id, mindActors[id], state.sceneMode === "group" ? groupBeats[id] : singleBeat)).join("");
  const groupHint = state.sceneMode === "group"
    ? "每个角色自己写自己那份，不串卡；暗牌只给本人看，不进正文。"
    : "这一拍结束后，角色自己复盘并改写；暗牌只给本人看，不进正文。";
  root.innerHTML = html`
    <div class="field">
      <div class="field-head"><span class="field-label">角色心智</span><span class="spacer"></span><span class="badge">${ids.length} 人</span></div>
      <div class="field-text dim">${groupHint}</div>
      <div class="mind-list">${cards ? trustedHtml(cards) : html`<div class="empty-state small"><span>还没有心智卡。先进行一拍对话。</span></div>`}</div>
    </div>
    <div class="field">
      <div class="field-head"><span class="field-label">离场自走</span><span class="spacer"></span><span class="badge">${offscreen.length} 人</span></div>
      <div class="field-text dim">没开口的角色也有自己的暗线；真正离场时，上一拍的计划会在下一拍变成已发生的动作，历史只在离场期间累积。</div>
      <div class="offscreen-list">${offscreen.length
        ? trustedHtml(offscreen.map((beat) => offscreenCard(beat, present)).join(""))
        : html`<div class="empty-state small"><span>当前没有暗场角色。</span></div>`}</div>
    </div>
    <div class="field">
      <div class="field-head"><span class="field-label">导演在场</span><span class="spacer"></span><span class="badge">镜</span></div>
      <div class="field-text dim">${clampText([...present].join(" · ") || "尚未记录在场名单", 180)}</div>
    </div>`;
}

export function initMindPanel(): void {
  for (const name of [EVENTS.chatLoaded, EVENTS.sceneChanged, EVENTS.sceneChatsChanged]) {
    document.addEventListener(name, () => renderMindPanel());
  }
  document.addEventListener("click", (event) => {
    const target = event.target as HTMLElement | null;
    if (target?.closest('.tab[data-tab="mind"]')) renderMindPanel();
  });
  renderMindPanel();
}
