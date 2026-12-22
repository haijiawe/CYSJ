// 工作台 · 场景导航与舞台控件渲染。
import { clampText, html } from "./api.ts";
import { state } from "./state.ts";
import type { SceneRecord } from "./types.ts";
import { $ } from "./dom.ts";
import { chatLabel } from "./format.ts";
import { renderCharacters } from "./characters.ts";
import { setComposerDisabled } from "./composer-input.ts";
import { pageItems } from "./list-paging.ts";
export const SCENE_KEY = "Dimworld.scene";
export const WORLD_KEY = "Dimworld.world";
export const UNBOUND = "__unbound";

// 同名成员：同一个名字在群里有两张卡时，先提示，用户点“整理”才落盘。

export function visibleScenes() {
  const world = state.activeWorld || UNBOUND;
  if (world === UNBOUND) return (state.scenes || []).filter((scene) => !scene.worldId);
  return (state.scenes || []).filter((scene) => scene.worldId === world);
}

export function sceneMatchesWorld(scene: SceneRecord, world: string = state.activeWorld) {
  if (!world) return false;
  return (scene?.worldId || UNBOUND) === world;
}

export function rebuildScenes() {
  const actorWorld = new Map((state.actors || []).map((actor) => [actor.id, actor.world_id || null]));
  const characterScenes: SceneRecord[] = (state.characters || [])
    // 暗场来客是当前场景的 cast，不是一张新的单人场景；仍保留在角色库里。
    .filter((card) => !(card.tags || []).includes("暗场来客"))
    .map((card) => {
      return {
        id: `character:${card.id}`,
        type: "character",
        characterId: card.id,
        title: card.scenario ? clampText(card.scenario, 30) : card.name,
        subtitle: actorWorld.get(card.id) || "未绑定世界",
        worldId: actorWorld.get(card.id) || null,
        castIds: [card.id],
        mode: "single",
      };
    });
  const groupScenes: SceneRecord[] = (state.groups || []).map((group) => {
    const worldId = group.world_id || null;
    // 群成员是显式加入的；未绑定世界的演员跟随群世界，不能因为 world_id 为空
    // 就从 cast 里消失，否则侧栏人数和“位在此”会少算实际在场的人。
    const castIds = [...(group.members || [])].filter((id) => {
      const memberWorld = actorWorld.get(id) || null;
      return memberWorld === worldId || (!memberWorld && Boolean(worldId));
    });
    return {
      id: `group:${group.id}`,
      type: "group",
      group,
      title: group.scene_name || group.name,
      subtitle: group.name,
      worldId,
      castIds,
      mode: castIds.length > 1 ? "group" : "single",
      completed: Boolean(group.metadata?.novel?.completed_at_ms),
    };
  });
  state.scenes = [...characterScenes, ...groupScenes].sort((a, b) => {
    const world = String(a.worldId || "").localeCompare(String(b.worldId || ""), "zh-CN");
    return world || a.title.localeCompare(b.title, "zh-CN");
  });
}

export function worldValues(): Array<[string, number]> {
  const map = new Map<string, number>();
  for (const world of state.worlds || []) {
    map.set(world.name, Number(world.entries) || 0);
  }
  for (const scene of state.scenes || []) {
    if (scene.worldId && !map.has(scene.worldId)) map.set(scene.worldId, 0);
  }
  return [...map.entries()].sort((a, b) => a[0].localeCompare(b[0], "zh-CN"));
}

export function resolveWorld(preferred: string) {
  const values = worldValues();
  const names = new Set(values.map(([name]) => name));
  if (preferred === UNBOUND) return UNBOUND;
  if (preferred && names.has(preferred)) return preferred;
  const savedScene = (state.scenes || []).find((scene) => scene.id === localStorage.getItem(SCENE_KEY));
  if (savedScene) return savedScene.worldId || UNBOUND;
  const withScenes = values.find(([name]) => (state.scenes || []).some((scene) => scene.worldId === name));
  if (withScenes) return withScenes[0];
  if (values.length) return values[0][0];
  return UNBOUND;
}

function renderWorldSelect() {
  const select = $("#worldSelect");
  if (!select) return;
  const values = worldValues();
  const legal = new Set<string>([UNBOUND, ...values.map(([name]) => name)]);
  if (!legal.has(state.activeWorld)) {
    state.activeWorld = resolveWorld(state.activeWorld);
    localStorage.setItem(WORLD_KEY, state.activeWorld);
  }
  const options: Array<[string, string]> = [
    ...values.map(([name, count]): [string, string] => [name, count ? `${name} · ${count} 条` : name]),
    [UNBOUND, "未绑定世界"],
  ];
  select.innerHTML = html`${options.map(([value, label]) =>
    html`<option value="${value}"${value === state.activeWorld ? " selected" : ""}>${label}</option>`,
  )}`;
  const meta = $("#worldMeta");
  if (meta) {
    const count = visibleScenes().length;
    const roleCount = (state.actors || []).filter((actor) => {
      if (state.activeWorld === UNBOUND) return !actor.world_id;
      return actor.world_id === state.activeWorld;
    }).length;
    if (state.activeWorld === UNBOUND) {
      meta.textContent = `未绑定 · ${count} 个场景 · ${roleCount} 位角色`;
    } else {
      const entries = values.find(([name]) => name === state.activeWorld)?.[1] || 0;
      meta.textContent = `${entries} 条设定 · ${count} 个场景 · ${roleCount} 位角色`;
    }
  }
}

export function renderSceneList() {
  const list = $("#sceneList");
  if (!list) return;
  const scenes = visibleScenes();
  const count = $("#sceneCount");
  if (count) count.textContent = `${scenes.length} 个场景`;
  const label = $("#sceneCountLabel");
  if (label) label.textContent = `${scenes.length}`;
  if (!scenes.length) {
    list.innerHTML = html`<div class="empty-state small"><span>${
      state.activeWorld === UNBOUND
        ? "未绑定世界还没有场景。点上方「新建场景」开始。"
        : "这个世界里还没有场景。点上方「新建场景」开始。"
    }</span></div>`;
    return;
  }
  const activeIndex = scenes.findIndex((scene) => scene.id === state.scene?.id);
  const page = pageItems(
    "scenes",
    state.activeWorld || UNBOUND,
    scenes,
    20,
    activeIndex,
  );
  const more = page.more
    ? html`<button class="ghost-btn list-more-btn" type="button" data-more-list="scenes">显示更多（还有 ${page.more} 个）</button>`
    : "";
  list.innerHTML = html`${page.visible.map((scene) => {
    const active = state.scene?.id === scene.id ? " active" : "";
    const kind = scene.mode === "group" ? "多人" : "单人";
    return html`<button class="scene-item${active}" data-scene-id="${scene.id}" type="button">
      <span class="scene-kind ${scene.mode}">${kind}</span>
      <span class="scene-copy">
        <span class="scene-name">${scene.title}</span>
        <span class="scene-sub">${scene.subtitle || ""}${(scene.castIds || []).length ? ` · ${(scene.castIds || []).length} 位角色` : ""}</span>
      </span>
      <span class="scene-arrow" aria-hidden="true">${scene.completed ? html`<span class="scene-done" title="已走完">✓</span>` : ""}›</span>
    </button>`;
  })}${more}`;
  requestAnimationFrame(() => {
    list.querySelector(".scene-item.active")?.scrollIntoView({ block: "nearest" });
  });
}

export function renderSceneCast() {
  if (!state.scene || !sceneMatchesWorld(state.scene, state.activeWorld)) {
    const list = $("#charList");
    if (list) list.innerHTML = html`<div class="empty-state small"><span>先选择一个场景。</span></div>`;
    const count = $("#charCount");
    if (count) count.textContent = "—";
    return;
  }
  // renderCharacters 自己按 state.scene.castIds 过滤，并区分群聊里的当前发言者。
  renderCharacters();
}

function sceneChatLabel(id: string, index = 0) {
  const raw = chatLabel(id);
  if (raw && raw !== id) return raw;
  return index === 0 ? "开场" : `对话 ${index + 1}`;
}

export function renderSceneChats() {
  const list = $("#sceneChatList");
  if (!list) return;
  const scene = state.scene && sceneMatchesWorld(state.scene, state.activeWorld) ? state.scene : null;
  const chats = state.sceneMode === "group" ? (state.sceneChats || []) : (state.chats || []);
  const active = state.sceneMode === "group" ? state.groupChatId : state.chatId;
  const count = $("#sceneChatCount");
  if (count) count.textContent = scene && chats.length ? `${chats.length} 条` : "—";
  if (!scene) {
    list.innerHTML = html`<div class="empty-state small"><span>选择场景后显示对话。</span></div>`;
    return;
  }
  if (!chats.length) {
    list.innerHTML = html`<div class="empty-state small"><span>还没有对话。</span></div>`;
    return;
  }
  list.innerHTML = html`${chats.map((id, index) => {
    const isActive = id === active ? " active" : "";
    return html`<button class="scene-chat${isActive}" data-scene-chat="${id}" type="button">
      <span class="scene-chat-pin" aria-hidden="true"></span>
      <span class="scene-chat-name">${sceneChatLabel(id, index)}</span>
    </button>`;
  })}`;
}

export function renderSpeakerSelect() {
  const wrap = $("#sceneSpeakerWrap");
  const select = $("#sceneSpeaker");
  const chip = $("#sceneModeChip");
  const scene = state.scene && sceneMatchesWorld(state.scene, state.activeWorld) ? state.scene : null;
  const group = scene?.group;
  const castCount = scene?.castIds?.length || 0;
  const multi = castCount > 1;
  if (chip) {
    chip.textContent = !scene
      ? "未选择场景"
      : state.sceneMode === "group"
        ? `${multi ? "多人" : "单人"}场景 · ${castCount} 位角色`
        : "单人场景 · 1 位角色";
    chip.title = scene
      ? `当前场景：${scene.title || scene.name || "未命名"}。点击切换`
      : "当前未选择场景；点击选择或新建";
  }
  const continueLabel = $("#continueLabel");
  const continueBtn = $("#continueBtn");
  const sendBtn = $("#sendBtn");
  if (sendBtn) sendBtn.title = multi ? "发送给在场角色，由多个角色分别接话" : "发送";
  if (continueLabel) continueLabel.textContent = multi ? "多人接话" : "继续";
  if (continueBtn) continueBtn.title = multi ? "把这一句交给在场角色，由他们分别接话" : "让角色接着上一句继续";
  if (!wrap || !select) return;
  const groupMode = scene && state.sceneMode === "group" && group;
  // 多人场景的发送键默认走多 agent 接话，不再让用户误以为要手动指定一个发言人。
  wrap.hidden = !groupMode || multi;
  if (!groupMode) {
    state.sceneSpeakerId = "";
    select.innerHTML = "";
    return;
  }
  const members = (scene.castIds || []).filter(Boolean);
  if (!members.includes(state.sceneSpeakerId)) state.sceneSpeakerId = members[0] || "";
  if (!multi) {
    select.innerHTML = "";
    return;
  }
  const names = new Map((state.characters || []).map((card) => [card.id, card.name]));
  const auto = group.speaker_strategy === "manual"
    ? ""
    : html`<option value="">自动选人</option>`;
  select.innerHTML = html`${auto}${members.map((id) =>
    html`<option value="${id}">${names.get(id) || id}</option>`,
  )}`;
  select.value = state.sceneSpeakerId;
}

export function renderSceneNav() {
  if (!$("#worldSelect")) return;
  renderWorldSelect();
  renderSceneList();
  renderSceneCast();
  renderSceneChats();
  renderSpeakerSelect();
  const novelScene = Boolean(state.scene?.type === "group" && state.scene.group?.metadata?.novel);
  for (const id of ["#nextSceneBtn", "#distillSceneBtn"]) {
    const button = $(id);
    if (button) button.hidden = !novelScene;
  }
  const newChat = $("#newSceneChatBtn");
  if (newChat) newChat.disabled = !state.scene;
  // "连说"只在多人群聊里有意义：单聊没有第二个人可换。
  const chainBtn = $("#chainBtn");
  if (chainBtn) {
    const chainable = Boolean(state.sceneMode === "group" && state.scene?.group && (state.scene.castIds?.length || 0) > 1);
    chainBtn.hidden = !chainable;
  }
  // 单聊与群聊都支持代写（群聊由后端随机选一个群成员当当前角色）。
  const impersonateBtn = $("#impersonateBtn");
  if (impersonateBtn) impersonateBtn.hidden = false;
  syncComposerControls();
}

export function syncComposerControls() {
  const hasScene = Boolean(state.scene && sceneMatchesWorld(state.scene, state.activeWorld));
  const disabled = !hasScene || Boolean(state.streaming);
  setComposerDisabled(disabled);
  for (const id of ["#sendBtn", "#narrateBtn", "#impersonateBtn", "#continueBtn", "#chainBtn", "#nextSceneBtn", "#distillSceneBtn", "#newChatBtn"]) {
    const node = $(id);
    if (node) node.disabled = disabled;
  }
}

