import { EVENTS } from "../events.ts";
import { clearComposer, getComposerText, setComposerDisabled } from "./composer-input.ts";
// 工作台 · 世界 → 场景 → 在场角色 → 对话
//
// 单人场景沿用角色卡的 chat；多人场景沿用现有 group（world_id / scene_name /
// members / chats），因此不新增后端实体，也不会把用户已有会话搬走。
import {
  apiUrl,
  askToken,
  clearToken,
  clampText,
  errorMessage,
  isAbortError,
  escapeAttr,
  escapeHtml,
  firstChar,
  getJSON,
  postJSON,
  toast,
  withToken,
} from "./api.ts";
import { chainTurns } from "./chain.ts";
import { readSSE } from "../sse.ts";
import { state } from "./state.ts";
import type {
  CharacterCard,
  ChatMessage,
  ChatPage,
  ChatRecord,
  GroupRecord,
  MessageWriteResponse,
  SceneCamera,
  SceneRecord,
  WorldEntry,
} from "./types.ts";
import { $, $$ } from "./dom.ts";
import {
  avatarUrl,
  chatLabel,
  formatMessage,
  messageText,
  userDisplayName,
  worldInfoPath,
} from "./format.ts";
import { renderAll } from "./render.ts";
import { renderChatHeader } from "./chat-header.ts";
import { loadCharacters, renderCharacters, selectCharacter } from "./characters.ts";
import { loadDuplicateHint, mergeDuplicates } from "./scene-duplicates.ts";
import { CHAT_WINDOW, loadChat, newChat } from "./chats.ts";
import { setStreaming } from "./generate.ts";
import { composerInstruction, composerPerspective } from "./composer-controls.ts";
import { closeModal, openModal } from "./modal.ts";
import { expandPage, pageItems } from "./list-paging.ts";
import { patchMessageRow, renderGroupMessages, renderReasoning, revealStreaming, scrollMessagesToBottom, followStreamingScroll, cameraHtml } from "./messages.ts";
import { renderMindPanel } from "./mind.ts";

const SCENE_KEY = "Dimworld.scene";
const WORLD_KEY = "Dimworld.world";
const UNBOUND = "__unbound";
let groupChatLoadSeq = 0;
let navigationBound = false;

// 同名成员：同一个名字在群里有两张卡时，先提示，用户点“整理”才落盘。

function visibleScenes() {
  const world = state.activeWorld || UNBOUND;
  if (world === UNBOUND) return (state.scenes || []).filter((scene) => !scene.worldId);
  return (state.scenes || []).filter((scene) => scene.worldId === world);
}

function sceneMatchesWorld(scene: SceneRecord, world: string = state.activeWorld) {
  if (!world) return false;
  return (scene?.worldId || UNBOUND) === world;
}

function rebuildScenes() {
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

function worldValues(): Array<[string, number]> {
  const map = new Map<string, number>();
  for (const world of state.worlds || []) {
    map.set(world.name, Number(world.entries) || 0);
  }
  for (const scene of state.scenes || []) {
    if (scene.worldId && !map.has(scene.worldId)) map.set(scene.worldId, 0);
  }
  return [...map.entries()].sort((a, b) => a[0].localeCompare(b[0], "zh-CN"));
}

function resolveWorld(preferred: string) {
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
  select.innerHTML = options.map(([value, label]) =>
    `<option value="${escapeAttr(value)}"${value === state.activeWorld ? " selected" : ""}>${escapeHtml(label)}</option>`,
  ).join("");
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

function renderSceneList() {
  const list = $("#sceneList");
  if (!list) return;
  const scenes = visibleScenes();
  const count = $("#sceneCount");
  if (count) count.textContent = `${scenes.length} 个场景`;
  const label = $("#sceneCountLabel");
  if (label) label.textContent = `${scenes.length}`;
  if (!scenes.length) {
    list.innerHTML = `<div class="empty-state small"><span>${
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
    ? `<button class="ghost-btn list-more-btn" type="button" data-more-list="scenes">显示更多（还有 ${page.more} 个）</button>`
    : "";
  list.innerHTML = page.visible.map((scene) => {
    const active = state.scene?.id === scene.id ? " active" : "";
    const kind = scene.mode === "group" ? "多人" : "单人";
    return `<button class="scene-item${active}" data-scene-id="${escapeAttr(scene.id)}" type="button">
      <span class="scene-kind ${scene.mode}">${kind}</span>
      <span class="scene-copy">
        <span class="scene-name">${escapeHtml(scene.title)}</span>
        <span class="scene-sub">${escapeHtml(scene.subtitle || "")}${(scene.castIds || []).length ? ` · ${(scene.castIds || []).length} 个 Agent` : ""}</span>
      </span>
      <span class="scene-arrow" aria-hidden="true">${scene.completed ? '<span class="scene-done" title="已走完">✓</span>' : ""}›</span>
    </button>`;
  }).join("") + more;
  requestAnimationFrame(() => {
    list.querySelector(".scene-item.active")?.scrollIntoView({ block: "nearest" });
  });
}

function renderSceneCast() {
  if (!state.scene || !sceneMatchesWorld(state.scene, state.activeWorld)) {
    const list = $("#charList");
    if (list) list.innerHTML = '<div class="empty-state small"><span>先选择一个场景。</span></div>';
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

function renderSceneChats() {
  const list = $("#sceneChatList");
  if (!list) return;
  const scene = state.scene && sceneMatchesWorld(state.scene, state.activeWorld) ? state.scene : null;
  const chats = state.sceneMode === "group" ? (state.sceneChats || []) : (state.chats || []);
  const active = state.sceneMode === "group" ? state.groupChatId : state.chatId;
  const count = $("#sceneChatCount");
  if (count) count.textContent = scene && chats.length ? `${chats.length} 条` : "—";
  if (!scene) {
    list.innerHTML = '<div class="empty-state small"><span>选择场景后显示对话。</span></div>';
    return;
  }
  if (!chats.length) {
    list.innerHTML = '<div class="empty-state small"><span>还没有对话。</span></div>';
    return;
  }
  list.innerHTML = chats.map((id, index) => {
    const isActive = id === active ? " active" : "";
    return `<button class="scene-chat${isActive}" data-scene-chat="${escapeAttr(id)}" type="button">
      <span class="scene-chat-pin" aria-hidden="true"></span>
      <span class="scene-chat-name">${escapeHtml(sceneChatLabel(id, index))}</span>
    </button>`;
  }).join("");
}

function renderSpeakerSelect() {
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
        ? `${multi ? "多人" : "单人"}场景 · ${castCount} 个 Agent`
        : "单人场景 · 1 个 Agent";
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
    : '<option value="">自动选人</option>';
  select.innerHTML = auto + members.map((id) =>
    `<option value="${escapeAttr(id)}">${escapeHtml(names.get(id) || id)}</option>`,
  ).join("");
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

function syncComposerControls() {
  const hasScene = Boolean(state.scene && sceneMatchesWorld(state.scene, state.activeWorld));
  const disabled = !hasScene || Boolean(state.streaming);
  setComposerDisabled(disabled);
  for (const id of ["#sendBtn", "#narrateBtn", "#impersonateBtn", "#continueBtn", "#chainBtn", "#nextSceneBtn", "#distillSceneBtn", "#newChatBtn"]) {
    const node = $(id);
    if (node) node.disabled = disabled;
  }
}

export async function loadSceneCatalog() {
  const [worlds, groups, actors] = await Promise.all([
    getJSON("api/worlds").catch((err: unknown) => { console.warn("可选数据读取失败，使用空列表", err); return []; }),
    getJSON("api/groups").catch((err: unknown) => { console.warn("可选数据读取失败，使用空列表", err); return []; }),
    getJSON("api/actors").catch((err: unknown) => { console.warn("可选数据读取失败，使用空列表", err); return []; }),
  ]);
  state.worlds = worlds || [];
  state.groups = groups || [];
  state.actors = actors || [];
  rebuildScenes();
}

export async function initScenes() {
  await loadSceneCatalog();
  state.activeWorld = resolveWorld(localStorage.getItem(WORLD_KEY) || "");
  localStorage.setItem(WORLD_KEY, state.activeWorld);
  if (!navigationBound) bindSceneNav();
  loadDuplicateHint().catch((err: unknown) => { console.warn("后台操作失败，已忽略", err); });
  const saved = localStorage.getItem(SCENE_KEY);
  let scene = saved ? state.scenes.find((item) => item.id === saved) : null;
  if (scene && !sceneMatchesWorld(scene, state.activeWorld)) scene = null;
  if (!scene) scene = visibleScenes()[0] || null;
  if (scene) {
    await openScene(scene.id);
  } else {
    clearSceneStage();
  }
}

/**
 * 导演在生成过程中可能把来客落成新角色卡和 group member。
 * 这里只刷新角色/场景目录和当前场景的 cast，不重置当前会话、消息或输入框。
 */
export async function refreshSceneCast() {
  const sceneId = state.scene?.id;
  if (!sceneId) return;
  await loadCharacters(false);
  await loadSceneCatalog();
  const scene = state.scenes.find((item) => item.id === sceneId);
  if (!scene) {
    renderSceneNav();
    return;
  }
  const previousCast = state.scene?.castIds?.length || 0;
  state.scene = scene;
  if (scene.type === "group") state.sceneMode = "group";
  renderSceneNav();
  if ((scene.castIds?.length || 0) > previousCast) {
    // 新来客追加在 cast 末尾，可能落在分页线以后；先展开再滚动过去。
    expandPage("characters", 9999);
    renderCharacters();
    // 左栏可视区只放得下三四人，主动滚到新条目。
    requestAnimationFrame(() => {
      $("#charList .char:last-child")?.scrollIntoView({ block: "nearest" });
    });
  }
  // 左栏 cast 已经换了，头部“在场人数/发言策略”也要跟着重画。
  renderChatHeader();
}

export async function openScene(sceneId: string, { render = true }: { render?: boolean } = {}) {
  const scene = (state.scenes || []).find((item) => item.id === sceneId);
  if (!scene) return;
  state.scene = scene;
  localStorage.setItem(SCENE_KEY, scene.id);
  if (!sceneMatchesWorld(scene, state.activeWorld)) {
    state.activeWorld = scene.worldId || UNBOUND;
    localStorage.setItem(WORLD_KEY, state.activeWorld);
  }
  if (scene.type === "character") {
    // 从群场景切回来时 state.chats 已被清空，必须重新载入角色会话。
    await selectCharacter(scene.characterId || "");
    state.scene = scene;
    if (render) {
      renderSceneNav();
      renderAll();
    }
    document.dispatchEvent(new CustomEvent(EVENTS.sceneChanged, { detail: { sceneId: scene.id } }));
    return;
  }
  await openGroupScene(scene, { render });
}

async function openGroupScene(scene: SceneRecord, { render = true }: { render?: boolean } = {}) {
  const group = scene.group;
  if (!group) return;
  state.scene = scene;
  state.sceneMode = "group";
  state.sceneSpeakerId = "";
  state.groupChat = null;
  state.groupChatId = "";
  state.chat = null;
  state.chatId = null;
  state.chatReady = false;
  state.chatSettings = {};
  state.context = null;
  state.sceneChats = [];
  state.chats = [];
  const firstId = (scene.castIds || [])[0];
  const worldId = group.world_id || scene.worldId || "";
  if (firstId) {
    state.character = await getJSON(`api/characters/${encodeURIComponent(firstId)}`).catch((err: unknown) => { console.warn("可选数据读取失败，使用空值", err); return null; });
    state.actor = (state.actors || []).find((actor) => actor.id === firstId) || null;
    state.worldEntries = worldId
      ? await getJSON(worldInfoPath(firstId)).catch((err: unknown) => { console.warn("可选数据读取失败，使用空列表", err); return []; })
      : [];
  } else {
    state.character = null;
    state.actor = null;
    state.worldEntries = [];
  }
  try {
    state.sceneChats = await getJSON(`api/groups/${encodeURIComponent(group.id)}/chats`);
  } catch (err: unknown) {
    state.sceneChats = [];
    toast(`群会话加载失败：${errorMessage(err)}`, true);
  }
  const saved = localStorage.getItem(`Dimworld.groupchat.${group.id}`);
  const target = saved && state.sceneChats.includes(saved)
    ? saved
    : state.sceneChats[0] || "";
  if (target) await loadGroupChat(group.id, target, { render: false, skipChatList: true });
  if (render) {
    renderSceneNav();
    renderAll();
  }
  document.dispatchEvent(new CustomEvent(EVENTS.sceneChanged, { detail: { sceneId: scene.id } }));
}

export async function loadGroupChat(
  groupId: string,
  chatId: string,
  { render = true, skipChatList = false }: { render?: boolean; skipChatList?: boolean } = {},
) {
  const scene = state.scene;
  if (!scene?.group || scene.group.id !== groupId) return;
  const loadSeq = ++groupChatLoadSeq;
  state.groupChatId = chatId;
  state.chatId = chatId;
  state.chatReady = false;
  try {
    // 群聊和单聊一样只拉最后几百条：一万条的群聊整份拉下来要好几秒，
    // 而屏幕上永远只看得到最后几条。更早的点顶部按钮再往前翻。
    const data = await getJSON<ChatPage>(
      `api/groups/${encodeURIComponent(groupId)}/chats/${encodeURIComponent(chatId)}?tail=${CHAT_WINDOW}`,
    );
    const chats = skipChatList
      ? state.sceneChats
      : await getJSON<string[]>(`api/groups/${encodeURIComponent(groupId)}/chats`).catch((err: unknown) => { console.warn("读取群聊列表失败，保留现有列表", err); return state.sceneChats; });
    // 切换会话时旧请求可能后返回；只让最后一次点击的响应落到 state。
    if (loadSeq !== groupChatLoadSeq) return;
    state.groupChat = { header: data.header, messages: data.messages };
    state.groupChatBase = data.offset;
    state.groupChatTotal = Math.max(data.total, data.messages.length);
    state.sceneChats = chats;
    state.chatReady = true;
    window.__dimworldAgentContext = null;
    document.dispatchEvent(new CustomEvent(EVENTS.agentContext, { detail: null }));
    localStorage.setItem(`Dimworld.groupchat.${groupId}`, chatId);
    localStorage.setItem(SCENE_KEY, scene.id);
    if (render) renderAll();
    renderSceneChats();
    scrollMessagesToBottom();
    document.dispatchEvent(new CustomEvent(EVENTS.chatLoaded));
    document.dispatchEvent(new CustomEvent(EVENTS.sceneChatsChanged));
  } catch (err: unknown) {
    if (loadSeq !== groupChatLoadSeq) return;
    toast(`对话加载失败：${errorMessage(err)}`, true);
    state.groupChat = null;
    if (render) renderAll();
  }
}

/**
 * 群聊往上翻一屏：把更早的一页插到窗口最前面。
 * 返回还有没有更早的（`groupChatBase` 到 0 就是到顶了）。
 */
export async function loadEarlierGroupMessages(): Promise<boolean> {
  const group = state.scene?.group;
  if (!group || !state.groupChat || state.groupChatBase <= 0) return false;
  const limit = Math.min(CHAT_WINDOW, state.groupChatBase);
  const offset = state.groupChatBase - limit;
  const page = await getJSON<ChatPage>(
    `api/groups/${encodeURIComponent(group.id)}/chats/${encodeURIComponent(state.groupChatId)}?offset=${offset}&limit=${limit}`,
  );
  state.groupChat.messages = [...page.messages, ...(state.groupChat.messages || [])];
  state.groupChatBase = page.offset;
  state.groupChatTotal = Math.max(page.total, state.groupChat.messages.length);
  renderGroupMessages({ keepScroll: true });
  return state.groupChatBase > 0;
}

let mindRefreshSeq = 0;

/**
 * 自写心智卡在回复结束后才由后台并发写回。前端如果只等正文请求结束，
 * 会先看到账本骨架里的“平静”，直到手动刷新才变成角色真正写下的那句。
 * 这里轻量轮询 header，只重画心智页，不重载消息，也不打断正在输入的用户。
 */
function scheduleMindRefresh(groupId: string, chatId: string) {
  const seq = ++mindRefreshSeq;
  for (const delay of [2200, 6000, 12000]) {
    window.setTimeout(() => {
      void refreshMindSnapshot(groupId, chatId, seq);
    }, delay);
  }
}

async function refreshMindSnapshot(groupId: string, chatId: string, seq: number) {
  if (seq !== mindRefreshSeq || state.sceneMode !== "group" || state.streaming) return;
  const scene = state.scene;
  if (!scene?.group || scene.group.id !== groupId || state.groupChatId !== chatId || !state.groupChat) {
    return;
  }
  try {
    const data = await getJSON<ChatRecord>(
      `api/groups/${encodeURIComponent(groupId)}/chats/${encodeURIComponent(chatId)}`,
    );
    if (seq !== mindRefreshSeq || state.streaming || state.groupChatId !== chatId) return;
    state.groupChat.header = data.header;
    renderMindPanel();
  } catch {
    // 后置卡可能还在写；下一次定时会再试，不打扰用户。
  }
}

export async function newSceneChat() {
  if (!state.scene) {
    toast("先选择一个场景", true);
    return;
  }
  if (state.sceneMode === "group") {
    const group = state.scene.group;
    if (!group) return;
    const chatId = timestampChatId();
    try {
      await postJSON(`api/groups/${encodeURIComponent(group.id)}/chats`, { chat_id: chatId });
      await loadGroupChat(group.id, chatId);
      renderSceneNav();
      toast("已新建对话");
    } catch (err: unknown) {
      toast(`新建对话失败：${errorMessage(err)}`, true);
    }
    return;
  }
  await newChat();
  state.sceneChats = state.chats || [];
  renderSceneNav();
}

export function selectSceneSpeaker(id: string) {
  if (state.sceneMode !== "group" || !state.scene) return;
  if (!(state.scene.castIds || []).includes(id)) return;
  state.sceneSpeakerId = id;
  renderSceneCast();
  renderSpeakerSelect();
}

function timestampChatId() {
  const stamp = new Date();
  const date = [
    stamp.getFullYear(),
    String(stamp.getMonth() + 1).padStart(2, "0"),
    String(stamp.getDate()).padStart(2, "0"),
  ].join("");
  const time = [
    String(stamp.getHours()).padStart(2, "0"),
    String(stamp.getMinutes()).padStart(2, "0"),
    String(stamp.getSeconds()).padStart(2, "0"),
  ].join("");
  return `chat-${date}-${time}`;
}

function sceneWorldOptions(selected: string) {
  const values = worldValues();
  const options = values.map(([name, count]) =>
    `<option value="${escapeAttr(name)}"${name === selected ? " selected" : ""}>${escapeHtml(count ? `${name} · ${count} 条` : name)}</option>`,
  ).join("");
  return `<option value=""${selected ? "" : " selected"}>未绑定世界</option>${options}`;
}

function openNewSceneModal() {
  if (!state.characters.length) {
    toast("角色库还是空的，先让设定师生成一组，或导入角色卡", true);
    document.dispatchEvent(new CustomEvent(EVENTS.openCreator, {
      detail: { fromAgent: true, kind: "ensemble" },
    }));
    return;
  }
  const defaultWorld = state.activeWorld && state.activeWorld !== UNBOUND
    ? state.activeWorld
    : state.scene?.worldId || "";
  const actorWorld = new Map((state.actors || []).map((actor) => [actor.id, actor.world_id || null]));
  const renderCastPicker = () => {
    const picker = $("#newSceneCast");
    if (!picker) return;
    const world = $("#newSceneWorld")?.value || "";
    const previous = new Set($$("#newSceneCast input:checked").map((box) => box.value));
    // 未绑定世界的场景也只显示未绑定角色，不把别的世界角色带进来。
    const cards = state.characters.filter((card) => (actorWorld.get(card.id) || null) === (world || null));
    picker.innerHTML = cards.length
      ? cards.map((card) => `<label class="scene-cast-option">
          <input type="checkbox" data-new-scene-cast value="${escapeAttr(card.id)}"${previous.has(card.id) ? " checked" : ""}>
          <span>${escapeHtml(card.name)}</span>
        </label>`).join("")
      : '<div class="empty-state small"><span>这个世界还没有角色卡。换一个世界，或先把角色绑定到该世界。</span></div>';
  };
  openModal({
    title: "新建场景",
    confirmText: "创建场景",
    body: `<div class="scene-form">
      <div class="scene-form-row">
        <label class="field-input-label">模式
          <select class="field-input" id="newSceneMode">
            <option value="single">单人 · 1 位角色</option>
            <option value="group">多人 · 2 位以上角色</option>
          </select>
        </label>
        <label class="field-input-label">世界
          <select class="field-input" id="newSceneWorld">${sceneWorldOptions(defaultWorld)}</select>
        </label>
      </div>
      <label class="field-input-label">场景名
        <input class="field-input" id="newSceneName" maxlength="80" placeholder="例如：北境旅店 · 第二夜">
      </label>
      <label class="field-input-label">场景设定（可选）
        <textarea class="field-input" id="newSceneScenario" rows="3" placeholder="这一场的时间、地点、气氛和所有人已知的局势。"></textarea>
      </label>
      <div class="field-head"><span class="field-label">在场角色</span><span class="spacer"></span><span class="badge" id="newSceneCastHint">选 1 位</span></div>
      <div class="scene-cast-picker" id="newSceneCast"></div>
      <div class="modal-note">世界决定可选角色；未绑定世界只显示未绑定角色。单人场景只有 1 位在场，多人场景进入后可在输入区选择本轮发言者。</div>
    </div>`,
    onOpen: () => {
      renderCastPicker();
      const sync = () => {
        const mode = $("#newSceneMode").value;
        const hint = $("#newSceneCastHint");
        if (hint) hint.textContent = mode === "single" ? "选 1 位" : "选 2 位以上";
        if (mode !== "single") return;
        const checked = $$("#newSceneCast input:checked");
        if (checked.length > 1) checked[0].checked = false;
      };
      $("#newSceneMode").addEventListener("change", sync);
      $("#newSceneWorld").addEventListener("change", () => {
        renderCastPicker();
        sync();
      });
      $("#newSceneCast").addEventListener("change", () => {
        if ($("#newSceneMode").value !== "single") return;
        const checked = $$("#newSceneCast input:checked");
        if (checked.length > 1) checked[0].checked = false;
      });
      sync();
    },
    onConfirm: async () => {
      const mode = $("#newSceneMode").value;
      const name = $("#newSceneName").value.trim();
      const world = $("#newSceneWorld").value || null;
      const scenario = $("#newSceneScenario").value.trim() || null;
      const members = $$("#newSceneCast input:checked").map((box) => box.value);
      if (!name) throw new Error("先写一个场景名");
      if (mode === "single" && members.length !== 1) throw new Error("单人场景只能选 1 位角色");
      if (mode === "group" && members.length < 2) throw new Error("多人场景至少选 2 位角色");
      const saved = await postJSON("api/groups", {
        name,
        members,
        scene_name: name,
        world_id: world,
        scenario,
        speaker_strategy: "manual",
        generation_mode: "swap",
      });
      await postJSON(`api/groups/${encodeURIComponent(saved.id)}/chats`, { chat_id: timestampChatId() });
      await loadSceneCatalog();
      const scene = state.scenes.find((item) => item.type === "group" && item.group?.id === saved.id);
      if (scene) {
        state.activeWorld = scene.worldId || UNBOUND;
        localStorage.setItem(WORLD_KEY, state.activeWorld);
        await openScene(scene.id);
      }
      toast(`已创建${mode === "single" ? "单人" : "多人"}场景：${name}`);
    },
  });
}

interface DistillOptions {
  auto?: boolean;
  nextTitle?: string;
  title?: string;
  confirmText?: string;
  onSkip?: () => void;
  onError?: () => void;
  onDone?: () => void;
  [key: string]: unknown;
}

async function distillScene(
  groupArg: GroupRecord | undefined = state.scene?.group,
  chatIdArg = state.groupChatId || "",
  options: DistillOptions = {},
) {
  const group = groupArg;
  if (!group) {
    toast("当前不是小说场景，不能做本场沉淀", true);
    options.onError?.();
    return;
  }
  const button = $("#distillSceneBtn");
  if (button) button.disabled = true;
  try {
    const messageCount = Array.isArray(state.groupChat?.messages) ? state.groupChat.messages.length : 0;
    const result = await postJSON<{ entries?: WorldEntry[]; dropped?: number }>(`api/groups/${encodeURIComponent(group.id)}/novel/distill`, {
      chat_id: chatIdArg || "",
    });
    const entries: WorldEntry[] = Array.isArray(result.entries) ? result.entries : [];
    if (!entries.length) {
      toast("本场没有提取到有证据的新事实");
      options.onDone?.();
      return;
    }
    const nextLabel = options.nextTitle ? `跳过，进入「${escapeHtml(options.nextTitle)}」` : "";
    const skip = options.onSkip && nextLabel
      ? `<button class="continue-btn" type="button" data-skip-distill>${nextLabel}</button>`
      : "";
    const body = `<div class="novel-facts">
      <p class="creator-note">${options.auto ? "这一场已经结束，先自动提取了候选；" : ""}只写对话里能指回原句的事实；取消勾选就不写入。${result.dropped ? ` 另有 ${result.dropped} 条缺证据已丢弃。` : ""}</p>
      ${entries.map((entry, index) => `<label class="novel-fact-row">
        <input type="checkbox" data-fact-pick="${index}" checked>
        <span>
          <b>${escapeHtml(entry.comment || "未命名事实")}</b>
          <i>${escapeHtml(entry.kind || "event")}${Array.isArray(entry.keys) && entry.keys.length ? ` · ${escapeHtml(entry.keys.join(" / "))}` : ""}</i>
          <em>${escapeHtml(entry.content || "")}</em>
          <small>依据：${escapeHtml(entry.evidence || "")}</small>
        </span>
      </label>`).join("")}
      ${skip ? `<div class="novel-fact-skip">${skip}</div>` : ""}
    </div>`;
    openModal({
      title: options.title || "本场沉淀 · 预览",
      body,
      confirmText: options.confirmText || "写入世界书",
      onOpen: () => {
        $("#modalBody [data-skip-distill]")?.addEventListener("click", () => {
          closeModal();
          options.onSkip?.();
        });
      },
      onConfirm: async () => {
        const picked = [...document.querySelectorAll("#modalBody [data-fact-pick]:checked")]
          .map((box) => Number(box.dataset.factPick))
          .filter((index) => Number.isInteger(index) && entries[index]);
        if (!picked.length) throw new Error("至少勾选一条要写入的事实");
        const applied = await postJSON<{ added?: number; updated?: number; message_count?: number | null }>(`api/groups/${encodeURIComponent(group.id)}/novel/distill/apply`, {
          entries: picked.map((index) => entries[index]),
          message_count: messageCount,
        });
        group.metadata = group.metadata || {};
        group.metadata.novel = group.metadata.novel || {};
        group.metadata.novel.facts_synced_at_ms = Date.now();
        group.metadata.novel.facts_synced_message_count = Number(applied.message_count ?? messageCount);
        toast(`已写入世界书：新增 ${applied.added || 0} 条，补充 ${applied.updated || 0} 条`);
        options.onDone?.();
      },
    });
  } catch (err: unknown) {
    toast(errorMessage(err), true);
    options.onError?.();
  } finally {
    if (button) button.disabled = false;
  }
}

async function goNextScene() {
  const group = state.scene?.group;
  if (!group) {
    toast("当前不是小说场景，没有章节顺序可推进", true);
    return;
  }
  const button = $("#nextSceneBtn");
  if (button) button.disabled = true;
  try {
    const result = await postJSON(`api/groups/${encodeURIComponent(group.id)}/next-scene`, {});
    const saved = (state.groups || []).find((item) => item.id === group.id);
    if (saved) {
      saved.metadata = saved.metadata || {};
      saved.metadata.novel = saved.metadata.novel || {};
      saved.metadata.novel.completed_at_ms = result.current?.completed_at_ms || Date.now();
    }
    rebuildScenes();
    const finish = async () => {
      if (!result.next) {
        renderSceneNav();
        toast("这一场已走完，本世界暂时没有下一场");
        return;
      }
      const next = result.next;
      const enterNext = async () => {
        toast(`进入下一场：${next.title || next.name}`);
        await openScene(`group:${next.id}`);
      };
      const suggestion = String(next.suggestion || "").trim();
      if (suggestion) {
        openModal({
          title: `下一场：${next.title || next.name}`,
          body: `<div class="novel-facts"><p class="creator-note">下一场剧情建议</p><p>${escapeHtml(suggestion)}</p></div>`,
          confirmText: "进入下一场",
          onConfirm: enterNext,
        });
        return;
      }
      await enterNext();
    };
    const novel = saved?.metadata?.novel || group.metadata?.novel || {};
    const messages = Array.isArray(state.groupChat?.messages) ? state.groupChat.messages : [];
    const syncedCount = Number(novel.facts_synced_message_count || 0);
    const needsDistill = messages.length > 1 && (!novel.facts_synced_at_ms || messages.length > syncedCount);
    if (needsDistill) {
      await distillScene(group, state.groupChatId || "", {
        auto: true,
        title: "本场结束 · 沉淀预览",
        confirmText: result.next ? "写入并进入下一场" : "写入世界书",
        nextTitle: result.next?.title || result.next?.name || "",
        onDone: finish,
        onSkip: finish,
        onError: finish,
      });
      return;
    }
    await finish();
  } catch (err: unknown) {
    toast(errorMessage(err), true);
  } finally {
    if (button) button.disabled = false;
  }
}

function bindSceneNav() {
  navigationBound = true;
  $("#worldSelect")?.addEventListener("change", async (event: Event) => {
    state.activeWorld = (event.target as HTMLSelectElement).value;
    localStorage.setItem(WORLD_KEY, state.activeWorld);
    const scenes = visibleScenes();
    const currentScene = state.scene;
    if (currentScene && !scenes.some((scene) => scene.id === currentScene.id)) {
      if (scenes.length) await openScene(scenes[0].id);
      else clearSceneStage();
    }
    renderSceneNav();
  });
  $("#sceneList")?.addEventListener("click", (event: Event) => {
    const target = event.target;
    if (!(target instanceof Element)) return;
    if (target.closest("[data-more-list='scenes']")) {
      expandPage("scenes", 20);
      renderSceneList();
      return;
    }
    const button = target.closest<HTMLElement>("[data-scene-id]");
    if (!button) return;
    openScene(button.dataset.sceneId || "").catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#newSceneBtn")?.addEventListener("click", openNewSceneModal);
  $("#sceneDupesBtn")?.addEventListener("click", () => {
    mergeDuplicates().catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#nextSceneBtn")?.addEventListener("click", () => {
    goNextScene().catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#distillSceneBtn")?.addEventListener("click", () => {
    distillScene().catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#newSceneChatBtn")?.addEventListener("click", () => {
    newSceneChat().catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#sceneChatList")?.addEventListener("click", (event: Event) => {
    const target = event.target;
    if (!(target instanceof Element)) return;
    const button = target.closest<HTMLElement>("[data-scene-chat]");
    const scene = state.scene;
    if (!button || !scene) return;
    const chatId = button.dataset.sceneChat || "";
    if (state.sceneMode === "group") {
      if (!scene.group) return;
      loadGroupChat(scene.group.id, chatId).catch((err: unknown) => toast(errorMessage(err), true));
    } else {
      loadChat(state.character!.id, chatId).catch((err: unknown) => toast(errorMessage(err), true));
    }
  });
  $("#sceneSpeaker")?.addEventListener("change", (event: Event) => {
    state.sceneSpeakerId = (event.target as HTMLSelectElement).value || "";
    renderSceneCast();
  });
  $("#worldBookBtn")?.addEventListener("click", () => {
    document.querySelector('[data-tab-jump="world"]')?.click();
  });
  document.addEventListener(EVENTS.chatLoaded, () => {
    renderSceneChats();
    renderSpeakerSelect();
  });
  document.addEventListener(EVENTS.sceneChatsChanged, () => {
    renderSceneChats();
  });
  document.addEventListener(EVENTS.sceneChanged, () => {
    renderSceneNav();
  });
  document.addEventListener(EVENTS.switchScene, (event: Event) => {
    const sceneId = (event as CustomEvent<{ id?: string }>).detail?.id;
    if (!sceneId) return;
    openScene(sceneId).catch((err: unknown) => toast(errorMessage(err), true));
  });
}

function clearSceneStage() {
  state.scene = null;
  state.sceneMode = "single";
  state.sceneChats = [];
  state.sceneSpeakerId = "";
  state.character = null;
  state.actor = null;
  state.worldEntries = [];
  state.chats = [];
  state.chat = null;
  state.chatId = null;
  state.groupChat = null;
  state.groupChatId = "";
  state.chatReady = false;
  state.chatSettings = {};
  state.context = null;
  localStorage.removeItem(SCENE_KEY);
  renderSceneNav();
  renderAll();
}

function appendUserRow(text: string) {
  const userName = userDisplayName();
  const row = document.createElement("div");
  row.className = "msg user";
  row.innerHTML = `<span class="msg-avatar avatar-fallback">${escapeHtml(firstChar(userName))}</span>
    <div class="msg-body">
      <div class="msg-top"><span class="msg-name">${escapeHtml(userName)}</span><span class="msg-time">刚刚</span></div>
      <div class="bubble"><span class="bubble-content">${formatMessage(text)}</span></div>
    </div>`;
  $("#messages").appendChild(row);
  scrollMessagesToBottom();
  return row;
}

function appendNarratorRow(text: string, anchor: HTMLElement | null, camera?: SceneCamera | null) {
  const row = document.createElement("div");
  row.className = "msg narrator";
  row.innerHTML = `<div class="msg-body">
      <div class="msg-top"><span class="msg-name">旁白</span><span class="msg-time">刚刚</span></div>
      ${cameraHtml(camera)}
      <div class="bubble"><span class="bubble-content"></span></div>
    </div>`;
  const content = row.querySelector(".bubble-content");
  if (content) content.textContent = text || "";
  const container = $("#messages");
  if (anchor && anchor.parentNode === container) anchor.before(row);
  else container.appendChild(row);
  followStreamingScroll();
  return row;
}

function speakerAvatar(speaker: CharacterCard | null, fallback: string) {
  const url = speaker ? avatarUrl(speaker) : "";
  const initial = escapeHtml(firstChar(speaker?.name || fallback || "角"));
  if (!url) return `<span class="msg-avatar avatar-fallback">${initial}</span>`;
  return `<img class="msg-avatar" src="${escapeAttr(url)}" alt=""><span class="msg-avatar avatar-fallback" hidden>${initial}</span>`;
}

function appendSideSceneHeader(location: string) {
  const row = document.createElement("div");
  row.className = "scene-side-divider";
  row.innerHTML = `<span>另一条线 · ${escapeHtml(location || "别处")} · 回去才看得到</span>`;
  $("#messages").appendChild(row);
  followStreamingScroll();
  return row;
}

function appendSpeakerStreaming(speaker: CharacterCard) {
  const row = document.createElement("div");
  row.className = "msg streaming";
  row.style.display = "none";
  row.innerHTML = `${speakerAvatar(speaker, "角色")}
    <div class="msg-body">
      <div class="msg-top"><span class="msg-name">${escapeHtml(speaker?.name || "角色")}</span><span class="msg-reply" hidden></span><span class="msg-time">刚刚</span></div>
      <div class="bubble" style="display:none"><span class="bubble-content"></span></div>
    </div>`;
  const container = $("#messages");
  container.appendChild(row);
  followStreamingScroll();
  return row;
}

function setTurnVisual(row: HTMLElement, turnType: string, threadId: string) {
  if (!row) return;
  const turn = (turnType || "").trim();
  const thread = (threadId || "").trim();
  row.dataset.turnType = turn;
  row.dataset.thread = thread;
  row.classList.toggle("turn-reaction", turn === "reaction");
  row.classList.toggle("turn-nonverbal", turn === "nonverbal");
  row.classList.toggle("aside-thread", thread.startsWith("aside-"));
}

function setReplyTarget(row: HTMLElement, target: string, asideTo: string) {
  const label = row?.querySelector(".msg-reply");
  if (!label) return;
  const name = (target || "").trim();
  const aside = (asideTo || "").trim();
  if (aside) {
    label.textContent = `低声给${aside === "你" ? "" : " "}${aside}`;
    label.hidden = false;
    return;
  }
  label.textContent = name ? `回${name === "你" ? "" : " "}${name}` : "";
  label.hidden = !name;
}

function currentSpeaker() {
  const cast = (state.characters || []).filter((card) => (state.scene?.castIds || []).includes(card.id));
  return cast.find((card) => card.id === state.sceneSpeakerId) || cast[0] || null;
}

async function groupRequest(groupId: string, chatId: string, path: string, body: unknown, signal: AbortSignal) {
  const response = await fetch(
    apiUrl(`api/groups/${encodeURIComponent(groupId)}/chats/${encodeURIComponent(chatId)}/${path}`),
    withToken({
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
      signal,
    }),
  );
  if (response.status === 401) {
    clearToken();
    if (await askToken()) throw new Error("令牌已填好，请再点一次发送");
    throw new Error("需要访问令牌");
  }
  if (!response.ok) {
    let message = `${response.status} ${response.statusText}`;
    try { message = (await response.json()).error || message; } catch (_: unknown) {}
    throw new Error(message);
  }
  return response;
}

export async function sendSceneMessage(mode: string = "normal", speakerId: string = "") {
  const scene = state.scene;
  const group = scene?.group;
  if (!scene || !group) return;
  if (!state.groupChatId) {
    await newSceneChat();
    if (!state.groupChatId) return;
  }
  const text = getComposerText().trim();
  if (mode === "normal" && !text) {
    toast("先写一句，或者点「继续」让角色接话", true);
    return;
  }
  const cast = (state.characters || []).filter((card) => (scene.castIds || []).includes(card.id));
  const speaker = speakerId
    ? cast.find((card) => card.id === speakerId) || null
    : currentSpeaker();
  if (!speaker) {
    toast("这个场景还没有角色", true);
    return;
  }
  if (speakerId) state.sceneSpeakerId = speakerId;
  state.controller = new AbortController();
  setStreaming(true);
  const speakerSelect = $("#sceneSpeaker");
  if (speakerSelect) speakerSelect.disabled = true;
  let row: HTMLElement | null = null;
  let target: Element | null = null;
  if (mode === "normal") {
    renderGroupMessagesForSend();
    appendUserRow(text);
    row = appendSpeakerStreaming(speaker);
    target = row.querySelector(".bubble-content");
    clearComposer();
  } else {
    row = appendSpeakerStreaming(speaker);
    target = row.querySelector(".bubble-content");
  }
  try {
    const response = await groupRequest(
      group.id,
      state.groupChatId,
      "generate",
      {
        speaker_id: speaker.id,
        user_input: mode === "normal" ? text : "",
        continue_group: mode === "continue",
        author_note: composerInstruction() || null,
      },
      state.controller.signal,
    );
    await readSSE(response, (event) => {
      if (event.type === "reasoning") {
        renderReasoning(row, event.text || "");
      } else if (event.type === "delta") {
        revealStreaming(row, true);
        if (target) target.appendChild(document.createTextNode(event.text));
        followStreamingScroll();
      } else if (event.type === "error") {
        throw new Error(event.message || "生成失败");
      }
    });
    setStreaming(false);
    await loadGroupChat(group.id, state.groupChatId);
    scheduleMindRefresh(group.id, state.groupChatId);
  } catch (err: unknown) {
    if (isAbortError(err)) {
      setStreaming(false);
      await loadGroupChat(group.id, state.groupChatId).catch((err: unknown) => { console.warn("后台操作失败，已忽略", err); });
      return;
    }
    setStreaming(false);
    toast(`生成失败：${errorMessage(err)}`, true);
  } finally {
    if (speakerSelect) speakerSelect.disabled = false;
    // 导演可能刚加人；只刷新目录和 cast，不打断当前消息和输入。
    await refreshSceneCast().catch((err: unknown) => { console.warn("后台操作失败，已忽略", err); });
  }
}

/**
 * 群聊"连说"：同一轮里让 N 位角色各回一条。
 *
 * 不复用 `sendSceneMessage("continue")`，因为它会带上当前下拉选中的 speaker_id，
 * 连点几次都是同一个人在说。这里刻意不传 speaker_id，交给服务端按群策略选人
 * （策略本身会跳过刚说过的人），每一条都要等上一句落盘再发下一条。
 */
export async function sendSceneChain(count: number) {
  const scene = state.scene;
  const group = scene?.group;
  if (!scene || !group) return;
  if (!state.groupChatId) {
    await newSceneChat();
    if (!state.groupChatId) return;
  }
  const result = await chainTurns(count, async (index) => {
    if (!state.groupChatId) return;
    state.controller = new AbortController();
    setStreaming(true);
    const placeholder: CharacterCard = { id: "", name: `第 ${index + 1} 位接话` } as CharacterCard;
    const row = appendSpeakerStreaming(placeholder);
    const target = row?.querySelector(".bubble-content");
    try {
      const response = await groupRequest(
        group.id,
        state.groupChatId,
        "generate",
        {
          speaker_id: null,
          user_input: "",
          continue_group: true,
          author_note: composerInstruction() || null,
        },
        state.controller.signal,
      );
      await readSSE(response, (event) => {
        if (event.type === "reasoning") {
          renderReasoning(row, event.text || "");
        } else if (event.type === "delta") {
          revealStreaming(row, true);
          if (target) target.appendChild(document.createTextNode(event.text));
          followStreamingScroll();
        } else if (event.type === "error") {
          throw new Error(event.message || "生成失败");
        }
      });
    } finally {
      setStreaming(false);
    }
    // 说话人只有落盘后才知道，整表重载一次既拿到正文也拿到头像和身份。
    await loadGroupChat(group.id, state.groupChatId);
    scheduleMindRefresh(group.id, state.groupChatId);
  });
  if (result.stop === "aborted") {
    await loadGroupChat(group.id, state.groupChatId).catch((err: unknown) => { console.warn("后台操作失败，已忽略", err); });
    toast(`已停止，连说完成 ${result.done} 句`);
    return;
  }
  if (result.stop === "error") {
    await loadGroupChat(group.id, state.groupChatId).catch((err: unknown) => { console.warn("后台操作失败，已忽略", err); });
    toast(`第 ${result.done + 1} 句失败：${errorMessage(result.error)}（已停，前面 ${result.done} 句保留）`, true);
    return;
  }
  toast(`已连说 ${result.done} 句`);
}

export async function runFreeScene() {
  const scene = state.scene;
  const group = scene?.group;
  if (!scene || !group) return;
  if (!state.groupChatId) {
    await newSceneChat();
    if (!state.groupChatId) return;
  }
  const text = getComposerText().trim();
  if (!text) {
    toast("先写一句，让在场角色自己接", true);
    return;
  }
  // 开场/转场旁白和演员并发生成：/scene 先发 scene_start，旁白写好
  // 再用 scene_narration 补到用户消息上方，不再让演员等旁白。
  const narrateBefore = shouldAutoNarrate();
  state.controller = new AbortController();
  setStreaming(true);
  renderGroupMessagesForSend();
  const userRow = appendUserRow(text);
  clearComposer();
  const drafts = new Map();
  let actorDone = 0;
  // 主镜头只画玩家当前地点。`scene_side_start` 之后的事件属于另一条线，
  // 不能直接灌进主画面；玩家回到那里时由服务端历史补上。
  let sideMode = false;
  const actorErrors: Array<{ name: string; message: string }> = [];
  try {
    const response = await groupRequest(
      group.id,
      state.groupChatId,
      "scene",
      {
        user_input: text,
        max_messages: Math.min(Math.max(state.scene?.castIds?.length || 2, 2), 4),
        // 多人接话由后端按“点名/你们/大家”判断；这里不再每轮强开多人。
        force_multi: false,
        narrate_before: narrateBefore,
        perspective: composerPerspective(),
        author_note: composerInstruction() || null,
      },
      state.controller.signal,
    );
    await readSSE(response, (event) => {
      if (event.type === "scene_start") {
        // 旧版服务端仍可能把旁白放在 scene_start；新版会在演员生成期间
        // 单独发 scene_narration，插到刚回显的用户行前面。
        if (event.narrator) appendNarratorRow(event.narrator, userRow);
        // 不再插入“正在输入…”面板；每位演员的第一段思考或正文直接落成消息行。
      } else if (event.type === "scene_narration") {
        if (event.text) appendNarratorRow(event.text, userRow, event.camera as SceneCamera | undefined);
      } else if (event.type === "scene_side_start") {
        sideMode = true;
        appendSideSceneHeader(event.location || "");
      } else if (event.type === "actor_start") {
        if (sideMode) return;
        const row = appendSpeakerStreaming({
          id: event.speaker_id,
          name: event.speaker_name,
        });
        drafts.set(event.speaker_id || event.speaker_name, row);
      } else if (event.type === "actor_reasoning") {
        if (sideMode) return;
        const key = event.speaker_id || event.speaker_name;
        const row = drafts.get(key);
        if (row) renderReasoning(row, event.text || "");
      } else if (event.type === "actor_delta") {
        if (sideMode) return;
        const key = event.speaker_id || event.speaker_name;
        const row = drafts.get(key);
        if (row) {
          revealStreaming(row, true);
          const target = row.querySelector(".bubble-content");
          if (target) target.appendChild(document.createTextNode(event.text || ""));
          followStreamingScroll();
        }
      } else if (event.type === "actor_replace") {
        if (sideMode) return;
        // 同拍改口：用新文本替换这一行草稿，避免把旧半句和新半句拼在一起。
        const key = event.speaker_id || event.speaker_name;
        const row = drafts.get(key);
        if (row) {
          revealStreaming(row, true);
          const target = row.querySelector(".bubble-content");
          if (target) target.textContent = event.text || "";
          followStreamingScroll();
        }
      } else if (event.type === "actor_done") {
        if (sideMode) return;
        const key = event.speaker_id || event.speaker_name;
        const row = drafts.get(key);
        if (row) {
          revealStreaming(row, true);
          setTurnVisual(row, event.turn_type, event.thread_id);
          setReplyTarget(row, event.reply_to, event.aside_to);
          const target = row.querySelector(".bubble-content");
          if (target) target.textContent = event.text || "";
          drafts.delete(key);
          actorDone += 1;
          followStreamingScroll();
        }
      } else if (event.type === "actor_pass") {
        if (sideMode) return;
        const key = event.speaker_id || event.speaker_name;
        const row = drafts.get(key);
        if (row) {
          row.remove();
          drafts.delete(key);
        }
      } else if (event.type === "actor_error") {
        if (sideMode) return;
        // 上游失败不是“角色不想说话”：撤掉草稿，并把原因留给本轮结束统一提示。
        const key = event.speaker_id || event.speaker_name;
        const row = drafts.get(key);
        if (row) {
          row.remove();
          drafts.delete(key);
        }
        actorErrors.push({
          name: event.speaker_name || "角色",
          message: event.message || "模型调用失败",
        });
      } else if (event.type === "error") {
        throw new Error(event.message || "生成失败");
      }
    });
    await loadGroupChat(group.id, state.groupChatId);
    // 多人在场时，每一轮角色接完都要有一次第三人称旁白，不能只让开场有旁白。
    // 开场轮已经由 scene 请求里的 narrate_before 生成，避免同一轮插两条。
    // 旁白结束前保持流式锁，防止玩家抢在旁白落盘前又发一轮。
    if (!narrateBefore && actorDone > 0) {
      const messages = state.groupChat?.messages || [];
      let lastUser = -1;
      for (let i = messages.length - 1; i >= 0; i -= 1) {
        if (messages[i].is_user) { lastUser = i; break; }
      }
      const hasAfter = lastUser >= 0
        && messages.slice(lastUser + 1).some((msg) => msg.extra?.narrator === true);
      if (!hasAfter) await requestSceneNarration(text);
    }
    if (actorErrors.length) {
      const who = [...new Set(actorErrors.map((item) => item.name))].join("、");
      toast(
        actorDone === 0
          ? `本轮没有角色开口：${actorErrors[0].message}`
          : `${who} 生成失败：${actorErrors[0].message}`,
        true,
      );
    }
    setStreaming(false);
    // 流式期间为了不让分线内容闪进主画面，演员行是边收边追加的；
    // 结束后必须按最新地点重渲染一次，否则“玩家已经换到塔顶、齿轮室和
    // 锅炉房的分线还留在屏幕上”，要刷新页面才消失。
    renderGroupMessages();
    scheduleMindRefresh(group.id, state.groupChatId);
  } catch (err: unknown) {
    if (isAbortError(err)) {
      setStreaming(false);
      await loadGroupChat(group.id, state.groupChatId).catch((err: unknown) => { console.warn("后台操作失败，已忽略", err); });
      return;
    }
    setStreaming(false);
    toast(`生成失败：${errorMessage(err)}`, true);
    await loadGroupChat(group.id, state.groupChatId).catch((err: unknown) => { console.warn("后台操作失败，已忽略", err); });
  } finally {
    // 自由接话的导演在 burst 结束后才跑；结束后再刷新一次 cast。
    await refreshSceneCast().catch((err: unknown) => { console.warn("后台操作失败，已忽略", err); });
  }
}

function renderGroupMessagesForSend() {
  renderGroupMessages();
}

export async function insertSceneNarration() {
  const scene = state.scene;
  const group = scene?.group;
  if (!scene || !group) return;
  if (!state.groupChatId) {
    await newSceneChat();
    if (!state.groupChatId) return;
  }
  const text = getComposerText().trim();
  // 输入框为空时，点「旁白」交给独立旁白 Agent 写当前画面；
  // 输入框有内容时仍然保持原来的手动 system 旁白。
  if (!text) {
    await generateSceneNarration();
    return;
  }
  try {
    await postJSON(
      `api/groups/${encodeURIComponent(group.id)}/chats/${encodeURIComponent(state.groupChatId)}/messages/system`,
      { text },
    );
    clearComposer();
    await loadGroupChat(group.id, state.groupChatId);
    toast("旁白已插入");
  } catch (err: unknown) {
    toast(`插入旁白失败：${errorMessage(err)}`, true);
  }
}

function currentNarratorSceneKey() {
  return state.scene?.group?.scene_name
    || state.scene?.group?.name
    || state.scene?.name
    || "";
}

function hasSceneNarrator() {
  const key = currentNarratorSceneKey();
  // 窗口前面还有消息：说明这个场景早就开演了，不能因为窗口里看不到开场旁白
  // 就再补一条。
  if (state.groupChatBase > 0) return true;
  return (state.groupChat?.messages || []).some((msg) => {
    if (msg.extra?.narrator !== true) return false;
    const tagged = msg.extra?.scene || "";
    return !tagged || tagged === key;
  });
}

async function requestSceneNarration(focus: string) {
  const group = state.scene?.group;
  if (!group || !state.groupChatId) return false;
  try {
    await postJSON(`${groupChatPath()}/narrate`, {
      focus: focus || null,
      perspective: composerPerspective(),
    });
    await loadGroupChat(group.id, state.groupChatId);
    return true;
  } catch (err: unknown) {
    console.warn("旁白生成失败", err);
    return false;
  }
}

export async function generateSceneNarration() {
  if (!state.scene?.group || state.narrating) return;
  if (!state.groupChatId) {
    await newSceneChat();
    if (!state.groupChatId) return;
  }
  const focus = getComposerText().trim();
  state.narrating = true;
  let ok = false;
  try {
    ok = await requestSceneNarration(focus);
  } finally {
    state.narrating = false;
  }
  toast(ok ? "旁白已生成" : "旁白没有生成，角色仍可继续", !ok);
}

function shouldAutoNarrate() {
  const castCount = state.scene?.castIds?.length || 0;
  if (state.sceneMode !== "group" || castCount < 2 || !state.groupChat) return false;
  if (hasSceneNarrator()) return false;
  // 只在场景第一拍自动铺旁白；老会话已经演到一半时不补旁白，避免突然插入。
  const turnsInScene = Number(
    state.groupChat?.header?.chat_metadata?.dimworld_director?.turns_in_scene || 0,
  );
  const userTurns = (state.groupChat?.messages || []).filter((msg) => msg.is_user).length;
  return turnsInScene === 0 && userTurns <= 1;
}

function groupChatPath() {
  const group = state.scene?.group;
  if (!group || !state.groupChatId) throw new Error("当前没有打开群聊会话");
  return `api/groups/${encodeURIComponent(group.id)}/chats/${encodeURIComponent(state.groupChatId)}`;
}

/** 群聊一条改动的回执：只替换这一条，不重拉整个窗口。 */
function applyGroupWritten(index: number, written: MessageWriteResponse) {
  const at = index - state.groupChatBase;
  if (written.message && at >= 0 && state.groupChat?.messages?.[at]) {
    state.groupChat.messages[at] = written.message;
  }
  if (typeof written.total === "number") state.groupChatTotal = written.total;
  // 只重画这一行；行不在窗口里（用户已经往上翻走了）才退化成整表重绘。
  if (!written.message || !patchMessageRow(index, written.message)) {
    renderGroupMessages({ keepScroll: true });
  }
}

export async function groupMessageAction(action: string, index: number) {
  const group = state.scene?.group;
  const at = index - state.groupChatBase;
  const current = at >= 0 ? state.groupChat?.messages?.[at] : undefined;
  if (!current) return;
  if (action === "edit") {
    if (!current.is_user) return;
    openModal({
      title: "编辑群聊消息",
      body: '<textarea class="field-input" id="modalEditor" rows="10"></textarea><div class="modal-note">只改这一条消息；会直接保存到群聊文件，并同步当前候选。</div>',
      confirmText: "保存",
      onOpen: () => { $("#modalEditor").value = messageText(current); },
      onConfirm: async () => {
        const value = $("#modalEditor").value.trim();
        if (!value) throw new Error("消息不能为空");
        const written = await getJSON<MessageWriteResponse>(`${groupChatPath()}/messages/${index}`, {
          method: "PATCH",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ mes: value }),
        });
        applyGroupWritten(index, written);
        toast("群聊消息已更新");
      },
    });
    return;
  }
  if (action === "delete") {
    openModal({
      title: "删除群聊消息",
      body: `<div>确定删除这条消息吗？</div><div class="modal-note">${escapeHtml(clampText(messageText(current), 160))}</div>`,
      confirmText: "删除",
      danger: true,
      onConfirm: async () => {
        await getJSON(`${groupChatPath()}/messages/${index}`, { method: "DELETE" });
        if (at >= 0) state.groupChat?.messages?.splice(at, 1);
        // 删掉窗格里的一条后尾巴会空一格，重新拉一页把最后几条补齐。
        if (group) await loadGroupChat(group.id, state.groupChatId, { render: false });
        renderGroupMessages();
        toast("群聊消息已删除");
      },
    });
    return;
  }
  if (action === "hide") {
    const written = await getJSON<MessageWriteResponse>(`${groupChatPath()}/messages/${index}`, {
      method: "PATCH",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        mes: String(current.mes || ""),
        hidden: !current.extra?.dimworld_hidden,
      }),
    });
    applyGroupWritten(index, written);
    toast(current.extra?.dimworld_hidden ? "已取消隐藏" : "已隐藏，不进入上下文");
    return;
  }
  if (action === "regenerate") {
    openModal({
      title: "重新生成群聊发言",
      body: "<div>会删除这条发言以及它后面的群聊消息，然后让同一位角色重新接话。</div><div class=\"modal-note\">删除后无法撤销；想让角色换一种说法，请确认后重新生成。</div>",
      confirmText: "重新生成",
      danger: true,
      onConfirm: async () => {
        const speakerId = current?.extra?.speaker_id || state.sceneSpeakerId;
        await postJSON(`${groupChatPath()}/rollback`, { message_index: index });
        // 回滚会把窗口尾部整段截掉，重新拉一页再继续生成。
        if (group) await loadGroupChat(group.id, state.groupChatId, { render: false });
        renderGroupMessages();
        await sendSceneMessage("continue", speakerId);
      },
    });
  }
}

