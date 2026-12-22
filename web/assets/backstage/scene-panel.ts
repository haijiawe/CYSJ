// 场景状态面板：选择会话、读写场景台账与因果节拍。
import { assetUrl, errorMessage } from "../shared.ts";
import { escapeHtml } from "./core.ts";
import { empty, field, firstChar, jsonOf, linesOf, send, shell, textValue } from "./kit.ts";
import { getJSON, html, toast, trustedHtml } from "./core.ts";
import { currentWorld, inWorld, loadOwnerWorlds, ownerWorld, rowsByWorld } from "./scope.ts";
const esc = escapeHtml;

/// 场景状态面板。
export interface SceneChatRow {
  kind?: string;
  group_id?: string;
  character_id?: string;
  owner?: string;
  chat_id?: string;
  chat?: string;
  title?: string;
  owner_name?: string;
  [key: string]: unknown;
}

export interface SceneSelection {
  kind: string;
  owner: string;
  chat: string;
  title: string;
  [key: string]: unknown;
}

export interface SceneValue {
  location?: string;
  present?: string[];
  recent_events?: string[];
  notes?: string;
  image_url?: string | null;
  [key: string]: unknown;
}

export interface SceneBelief {
  actor_id?: string;
  target_id?: string;
  attitude?: string;
  trust?: number;
  knows?: string[];
  notes?: string;
  [key: string]: unknown;
}

export interface SceneCausalBeat {
  turn?: number;
  kind?: string;
  source?: string;
  from?: string;
  to?: string;
  cause?: string;
  effect?: string;
  status?: string;
  [key: string]: unknown;
}

export interface SceneOffscreenBeat {
  name?: string;
  action?: string;
  intent?: string;
  [key: string]: unknown;
}

export interface ScenePlan {
  name?: string;
  goal?: string;
  current_step?: string;
  blocker?: string;
  status?: string;
  updated_turn?: number;
  [key: string]: unknown;
}

export interface SceneRelationshipChange {
  at_ms?: number;
  source?: string;
  kind?: string;
  actor_id?: string;
  target_id?: string;
  before_trust?: number;
  after_trust?: number;
  trust_delta?: number;
  before_attitude?: string;
  after_attitude?: string;
  summary?: string;
  [key: string]: unknown;
}

export interface SceneState {
  scene?: SceneValue;
  beliefs?: SceneBelief[];
  causal?: SceneCausalBeat[];
  offscreen?: SceneOffscreenBeat[];
  plans?: ScenePlan[];
  relationship_log?: SceneRelationshipChange[];
  [key: string]: unknown;
}

// ── 场景状态 ────────────────────────────────────────────────────────
export const scene: {
  chats: SceneChatRow[];
  selected: SceneSelection | null;
  data: SceneState | null;
  error: string;
} = { chats: [], selected: null, data: null, error: "" };

export function sceneKey(item: SceneChatRow) {
  return `${item.kind}:${item.group_id || item.character_id || item.owner || ""}:${item.chat_id || item.chat}`;
}

export function sceneSelection(item: SceneChatRow | undefined | null): SceneSelection | null {
  if (!item) return null;
  return {
    kind: item.kind || "",
    owner: item.group_id || item.character_id || item.owner || "",
    chat: item.chat_id || item.chat || "",
    title: item.title || item.chat_id || item.chat || "",
  };
}

export function scenePath(selected: SceneSelection | null, suffix = "") {
  if (!selected) return "";
  if (selected.kind === "group") {
    return `api/groups/${encodeURIComponent(selected.owner)}/chats/${encodeURIComponent(selected.chat)}/state${suffix}`;
  }
  return `api/chats/${encodeURIComponent(selected.owner)}/${encodeURIComponent(selected.chat)}/state${suffix}`;
}

/// 场景属于哪个世界：群聊看群像的 world_id，单聊看演员的 world_id。
export function sceneWorld(item: SceneChatRow): string {
  const kind = String(item.kind || "character");
  const owner = String(item.group_id || item.character_id || item.owner || "");
  return ownerWorld(kind, owner);
}

export function sceneRows() {
  const visible = scene.chats.filter((item) => inWorld(sceneWorld(item)));
  if (!visible.length) {
    return currentWorld()
      ? empty(`${currentWorld()} 还没有会话场景`, "场景跟着会话走；切换「全部世界」能看到其它世界，或回舞台开一场。")
      : empty("还没有可编辑的会话，先在舞台里聊一句");
  }
  return rowsByWorld(visible, sceneWorld, (item) => {
    const owner = item.group_id || item.character_id || "";
    const active = scene.selected && sceneKey(item) === sceneKey(scene.selected);
    return `
      <button class="bsx-row ${active ? "active" : ""}" type="button"
        data-scene-kind="${esc(item.kind)}" data-scene-owner="${esc(owner)}" data-scene-chat="${esc(item.chat_id)}"
        data-scene-title="${esc(item.title || item.chat_id)}">
        <span class="bsx-avatar">${esc(firstChar(item.owner_name || owner))}</span>
        <span class="bsx-row-text"><b>${esc(item.title || item.chat_id)}</b><small>${esc(item.owner_name || owner)}</small></span>
      </button>`;
  });
}

export interface BeliefFieldOptions {
  type?: string;
  textarea?: boolean;
}

export function beliefField(card: SceneBelief, key: string, label: string, value: unknown, { type = "text", textarea = false }: BeliefFieldOptions = {}) {
  const id = `belief-${key}-${Math.random().toString(36).slice(2, 8)}`;
  const input = textarea
    ? `<textarea id="${id}" data-belief-key="${esc(key)}" rows="2">${esc(value || "")}</textarea>`
    : `<input id="${id}" data-belief-key="${esc(key)}" type="${esc(type)}" value="${esc(value ?? "")}" autocomplete="off" />`;
  return `<div class="bsx-field"><label for="${id}">${esc(label)}</label>${input}</div>`;
}

export function beliefCard(belief: SceneBelief = {}) {
  return `
    <article class="bsx-card" data-belief>
      <header><b>角色认知</b><button class="bsx-btn danger" type="button" data-act="belief-del">移除</button></header>
      <div class="bsx-grid">
        ${beliefField(belief, "actor_id", "持有者 id", belief.actor_id)}
        ${beliefField(belief, "target_id", "认知对象 id", belief.target_id)}
        ${beliefField(belief, "attitude", "态度", belief.attitude, { textarea: true })}
        ${beliefField(belief, "trust", "信任 -100…100", belief.trust ?? 0, { type: "number" })}
      </div>
      ${beliefField(belief, "knows", "认为对方知道（逗号分隔）", (belief.knows || []).join("，"))}
      ${beliefField(belief, "notes", "备注", belief.notes, { textarea: true })}
    </article>`;
}

export function sceneLedgerCard(data: SceneState) {
  const causal = Array.isArray(data.causal) ? data.causal : [];
  const offscreen = Array.isArray(data.offscreen) ? data.offscreen : [];
  const plans = Array.isArray(data.plans) ? data.plans : [];
  const kindLabel = (beat: SceneCausalBeat) => {
    if (beat.kind === "reaction") return `${beat.from || "?"} → ${beat.to || "?"}`;
    if (beat.source === "director" || beat.kind === "director") return "导演调度";
    return "玩家 → 在场";
  };
  const causalRows = causal.length
    ? causal.slice().reverse().map((beat) => `<li><b>第 ${esc(beat.turn)} 拍</b> <span class="sub">${esc(kindLabel(beat))}</span> · 因：${esc(beat.cause || "—")} → 果：${esc(beat.effect || "未落地")} <span class="sub">${beat.status === "open" ? "待续" : "已闭合"}</span></li>`).join("")
    : `<li class="bsx-note">还没有因果记录；下一拍生成后自动积累。</li>`;
  const offRows = offscreen.length
    ? offscreen.slice().reverse().map((beat) => `<li><b>${esc(beat.name || "?")}</b> · ${esc(beat.action || "—")}${beat.intent ? ` → 打算：${esc(beat.intent)}` : ""}</li>`).join("")
    : `<li class="bsx-note">导演还没有写角色暗线；打开导演后，没开口的角色也会推进自己的事。</li>`;
  const planRows = plans.length
    ? plans.map((plan) => `<li><b>${esc(plan.name || "?")}</b> · 目标：${esc(plan.goal || "—")} · 这一步：${esc(plan.current_step || "—")}${plan.blocker ? ` · 卡点：${esc(plan.blocker)}` : ""} <span class="sub">${esc(plan.status || "active")} · 第 ${esc(plan.updated_turn)} 拍</span></li>`).join("")
    : `<li class="bsx-note">还没有角色计划；导演写出暗线后会自动沉淀。</li>`;
  return `<div class="bsx-card" style="margin-bottom:10px">
    <header><b>因果链 · 暗线 · 计划</b><span class="sub">只读 · 存在聊天 header</span></header>
    <div class="bsx-grid">
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">最近因果</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${causalRows}</ul></div>
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">角色暗线</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${offRows}</ul></div>
      <div style="grid-column:1/-1"><div class="bsx-detail-head"><h3 style="font-size:14px">角色当前计划</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${planRows}</ul></div>
    </div>
  </div>`;
}

export function sceneRelationshipCard(data: SceneState) {
  const log = Array.isArray(data.relationship_log) ? data.relationship_log : [];
  const sourceLabel = (source?: string) => {
    if (source === "manual") return "手动保存";
    if (source === "auto_scene") return "场景推断";
    if (source === "memory_extract") return "记忆抽取";
    return source || "未知来源";
  };
  const kindLabel = (kind?: string) => {
    if (kind === "formed") return "新形成";
    if (kind === "shift") return "变化";
    if (kind === "removed") return "移除";
    return kind || "变化";
  };
  const timeLabel = (ms?: number) => {
    if (!ms) return "";
    const date = new Date(ms);
    if (Number.isNaN(date.getTime())) return "";
    return date.toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
  };
  const rows = log.length
    ? log.slice().reverse().slice(0, 12).map((item) => {
        const delta = Number(item.trust_delta || 0);
        const deltaText = delta > 0 ? `+${delta}` : `${delta}`;
        const trustChanged = Number(item.before_trust ?? 0) !== Number(item.after_trust ?? 0);
        return `<li><b>${esc(item.actor_id || "?")} → ${esc(item.target_id || "?")}</b>
          <span class="sub">${esc(kindLabel(item.kind))} · ${esc(sourceLabel(item.source))}${item.at_ms ? ` · ${esc(timeLabel(item.at_ms))}` : ""}</span><br />
          ${esc(item.summary || "关系发生变化")}${trustChanged ? ` <span class="sub">信任 ${esc(item.before_trust ?? 0)} → ${esc(item.after_trust ?? 0)}（${esc(deltaText)}）</span>` : ""}</li>`;
      }).join("")
    : `<li class="bsx-note">还没有关系变化。保存角色认知、自动推断场景或从记忆抽取关系后，会在这里按时间留下记录。</li>`;
  return `<div class="bsx-card" style="margin-bottom:10px">
    <header><b>最近关系变化</b><span class="sub">只读 · 最多保留最近 80 条</span></header>
    <ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px" data-role="scene-relationship-log">${rows}</ul>
  </div>`;
}

export function sceneDetail() {
  if (!scene.selected) return empty("从左侧选择一个会话");
  if (scene.error) return `<div class="bsx-error">${esc(scene.error)}</div>`;
  if (!scene.data) return `<div class="bsx-loading">读取本场状态…</div>`;
  const value = scene.data.scene || {};
  const day = Number.isFinite(Number(value.day)) && value.day !== null && value.day !== "" ? value.day : "";
  const beliefs = scene.data.beliefs || [];
  return `
    <div class="bsx-detail-head">
      <div><h3>${esc(scene.selected.title || scene.selected.chat)}</h3><span class="sub">${esc(scene.selected.kind === "group" ? "群聊" : "单聊")} · ${esc(scene.selected.owner)} / ${esc(scene.selected.chat)} · 只在生成本场时注入</span></div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="scene-refresh">重新读取</button>
        <button class="bsx-btn" type="button" data-act="scene-extract">从最近对话推断</button>
        <button class="bsx-btn primary" type="button" data-act="scene-save">保存本场状态</button>
      </div>
    </div>
    <div class="bsx-note">场景状态和角色认知存在聊天 header 里，会跟着分支、导出和恢复一起走。角色认知只注入对应角色自己的提示词。</div>
    ${sceneLedgerCard(scene.data)}
    ${sceneRelationshipCard(scene.data)}
    <div class="bsx-card" style="margin-bottom:10px">
      <header><b>场景图</b><button class="bsx-btn" type="button" data-act="scene-image">${value.image_url ? "重新生成" : "按本场状态生成"}</button></header>
      ${value.image_url
        ? `<img src="${esc(assetUrl(value.image_url))}" alt="本场场景图" style="width:100%;border-radius:8px;display:block" />`
        : `<p class="bsx-note" style="margin:0">还没有场景图。生成时会读取地点、在场、最近事件和补充，不需要再写提示词。</p>`}
    </div>
    <form class="bsx-form" data-scene-form autocomplete="off">
      <div class="bsx-grid">
        ${field("地点", "scene-location", value.location || "", { placeholder: "北境旅店 · 二楼" })}
        ${field("在场角色 id（逗号分隔）", "scene-present", (value.present || []).join("，"))}
      </div>
      ${field("最近发生（一行一条）", "scene-events", (value.recent_events || []).join("\n"), { textarea: true, rows: 4 })}
      ${field("补充", "scene-notes", value.notes || "", { textarea: true, rows: 3 })}
      <div class="bsx-detail-head" style="margin:4px 0 0">
        <div><h3 style="font-size:15px">角色认知</h3><span class="sub">每个角色只看得到自己的那一份</span></div>
        <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="belief-add">新增认知</button></div>
      </div>
      <div class="bsx-cards" data-beliefs>${beliefs.length ? beliefs.map(beliefCard).join("") : `<div class="bsx-empty">还没有角色认知</div>`}</div>
    </form>`;
}

export function renderScene(panel: HTMLElement) {
  panel.innerHTML = html`${trustedHtml(shell({
    kicker: "World · Scene",
    title: "会话场景",
    count: `${scene.chats.length} 个会话`,
    rows: sceneRows(),
    detail: sceneDetail(),
  }))}`;
}

export async function loadScene(panel: HTMLElement) {
  panel.innerHTML = html`<div class="bsx-loading">读取会话…</div>`;
  await loadOwnerWorlds();
  const hits = await getJSON<SceneChatRow[]>("api/chats/recent?limit=100");
  scene.chats = (Array.isArray(hits) ? hits : [])
    .filter((item) => item.kind === "character" || item.kind === "group")
    .filter((item) => inWorld(sceneWorld(item)));
  if (scene.selected) {
    scene.selected = sceneSelection(scene.chats.find((item) => sceneKey(item) === sceneKey(scene.selected!)));
  }
  if (!scene.selected && scene.chats.length) scene.selected = sceneSelection(scene.chats[0]);
  scene.data = null;
  scene.error = "";
  renderScene(panel);
  if (scene.selected) await loadSceneState(panel, scene.selected);
}

export async function loadSceneState(panel: HTMLElement, selected: SceneSelection) {
  scene.error = "";
  scene.data = null;
  renderScene(panel);
  try {
    scene.data = await getJSON<SceneState>(scenePath(selected));
  } catch (err) {
    scene.error = errorMessage(err);
  }
  renderScene(panel);
}

export function sceneFormValue(form: HTMLElement, name: string) {
  const control = form.querySelector(`[name="${name}"]`);
  return control instanceof HTMLInputElement
    || control instanceof HTMLTextAreaElement
    || control instanceof HTMLSelectElement
    ? control.value.trim()
    : "";
}

export function splitList(value: unknown) {
  return String(value || "")
    .split(/[,，、\n]+/)
    .map((item) => item.trim())
    .filter(Boolean);
}

export function splitLines(value: unknown) {
  return String(value || "")
    .split(/\n+/)
    .map((item) => item.trim())
    .filter(Boolean);
}

export async function saveScene(panel: HTMLElement) {
  const form = panel.querySelector<HTMLFormElement>("[data-scene-form]");
  if (!form || !scene.selected) return false;
  const beliefs = [...form.querySelectorAll<HTMLElement>("[data-belief]")].map((card) => {
    const get = (key: string) => {
      const control = card.querySelector(`[data-belief-key="${key}"]`);
      return control instanceof HTMLInputElement || control instanceof HTMLTextAreaElement
        ? control.value
        : "";
    };
    const trust = Number(get("trust"));
    return {
      actor_id: String(get("actor_id")).trim(),
      target_id: String(get("target_id")).trim(),
      attitude: String(get("attitude")).trim(),
      trust: Number.isFinite(trust) ? trust : 0,
      knows: splitList(get("knows")),
      notes: String(get("notes")).trim(),
    };
  }).filter((belief) => belief.actor_id && belief.target_id);
  const body = {
    scene: {
      location: sceneFormValue(form, "scene-location"),
      present: splitList(sceneFormValue(form, "scene-present")),
      recent_events: splitLines(sceneFormValue(form, "scene-events")),
      notes: sceneFormValue(form, "scene-notes"),
      image_url: scene.data?.scene?.image_url ?? null,
    },
    beliefs,
  };
  try {
    scene.data = await send("PUT", scenePath(scene.selected), body) as SceneState;
    scene.error = "";
    renderScene(panel);
    toast("本场状态已保存");
    return true;
  } catch (err) {
    toast(errorMessage(err), true);
    return false;
  }
}

export function bindScene(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const row = target.closest<HTMLElement>("[data-scene-kind]");
    if (row) {
      const kind = row.dataset.sceneKind || "";
      const owner = row.dataset.sceneOwner || "";
      const chat = row.dataset.sceneChat || "";
      const title = row.dataset.sceneTitle || chat;
      scene.selected = { kind, owner, chat, title };
      await loadSceneState(panel, scene.selected);
      return;
    }
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "scene-refresh") {
      if (scene.selected) await loadSceneState(panel, scene.selected);
      return;
    }
    if (act === "belief-add") {
      const list = panel.querySelector<HTMLElement>("[data-beliefs]");
      if (!list) return;
      if (list.querySelector(".bsx-empty")) list.innerHTML = "";
      list.insertAdjacentHTML("beforeend", beliefCard());
      return;
    }
    if (act === "belief-del") {
      target.closest("[data-belief]")?.remove();
      return;
    }
    if (act === "scene-extract") {
      if (!scene.selected) return;
      const button = target.closest<HTMLButtonElement>("[data-act]");
      if (button) button.disabled = true;
      try {
        scene.data = await send("POST", scenePath(scene.selected, "/extract"), { limit: 20 }) as SceneState;
        scene.error = "";
        renderScene(panel);
        toast("已推断，确认后点保存");
      } catch (err) {
        toast(errorMessage(err), true);
      } finally {
        if (button?.isConnected) button.disabled = false;
      }
      return;
    }
    if (act === "scene-image") {
      if (!scene.selected) return;
      const button = target.closest<HTMLButtonElement>("[data-act]");
      if (button) button.disabled = true;
      try {
        if (!(await saveScene(panel))) return;
        toast("正在按本场状态生成场景图…");
        const result = await send("POST", scenePath(scene.selected, "/image"), {}) as { url?: string };
        toast(result.url ? "场景图已生成并写回本场状态" : "场景图已生成");
        await loadSceneState(panel, scene.selected);
      } catch (err) {
        toast(`生成场景图失败：${errorMessage(err)}`, true);
      } finally {
        if (button?.isConnected) button.disabled = false;
      }
      return;
    }
    if (act === "scene-save") {
      await saveScene(panel);
    }
  });
}
