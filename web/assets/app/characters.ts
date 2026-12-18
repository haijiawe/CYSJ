import { EVENTS } from "../events.ts";
// 工作台 · 角色列表与选中
import { errorMessage, clampText, creatorLabel, escapeAttr, escapeHtml, firstChar, getJSON, toast } from "./api.ts";
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import { avatarUrl, worldInfoPath } from "./format.ts";
import { renderAll } from "./render.ts";
import { showEmptyChat } from "./messages.ts";
import { pageItems } from "./list-paging.ts";
import type { CharacterCard } from "./types.ts";

const CHARACTER_PAGE_SIZE = 24;

export function renderCharacters() {
  const list = $("#charList");
  if (!list) return;
  const query = ($("#charSearch")?.value || "").trim().toLowerCase();
  const inWorld = state.scene && (
    state.activeWorld === "__unbound"
      ? !state.scene.worldId
      : state.scene.worldId === state.activeWorld
  );
  const scene = inWorld ? state.scene : null;
  const actorWorld = new Map((state.actors || []).map((actor) => [actor.id, actor.world_id || null]));
  const sceneWorld = scene?.worldId || null;
  const castIds = new Set(
    (scene?.castIds || []).filter((id) => {
      const world = actorWorld.get(id) || null;
      // 未绑定世界的群成员跟随群世界；castIds 已经做过跨世界过滤，
      // 这里再按 world_id 严格过滤会把柯拉、福斯这类暗场来客漏掉。
      return !world || world === sceneWorld;
    }),
  );
  const castOrder = new Map<string, number>((scene?.castIds || []).map((id, index) => [id, index]));
  const source = scene
    ? state.characters
        .filter((card) => castIds.has(card.id))
        .sort((a, b) => (castOrder.get(a.id) ?? 999) - (castOrder.get(b.id) ?? 999))
    : [];
  const filtered = source.filter((card) => {
    if (!query) return true;
    const haystack = [card.name, card.creator, ...(card.tags || [])].join(" ").toLowerCase();
    return haystack.includes(query);
  });

  const count = $("#charCount");
  if (count) count.textContent = `${source.length} 位`;
  if (!filtered.length) {
    list.innerHTML = `<div class="empty-state small"><span>${
      source.length
        ? "没有匹配的在场角色。"
        : scene
          ? "这个场景还没有角色。"
          : "先选择一个场景。"
    }</span></div>`;
    return;
  }

  const activeId = state.sceneMode === "group"
    ? state.sceneSpeakerId
    : state.character?.id;
  const activeIndex = filtered.findIndex((card) => card.id === activeId);
  const page = pageItems(
    "characters",
    `${scene?.id || ""}\u0000${query}`,
    filtered,
    CHARACTER_PAGE_SIZE,
    activeIndex,
  );
  const more = page.more
    ? `<button class="ghost-btn list-more-btn" type="button" data-more-list="characters">显示更多（还有 ${page.more} 位）</button>`
    : "";
  list.innerHTML = page.visible.map((card) => {
    const active = activeId === card.id ? " active" : "";
    const url = avatarUrl(card);
    const avatar = url
      ? `<img class="avatar" src="${escapeAttr(url)}" alt=""><span class="avatar avatar-fallback" hidden>${escapeHtml(firstChar(card.name))}</span>`
      : `<span class="avatar avatar-fallback">${escapeHtml(firstChar(card.name))}</span>`;
    return `
        <button class="char${active}" data-character-id="${escapeAttr(card.id)}" type="button" title="${escapeAttr(state.sceneMode === "group" ? `让 ${card.name} 接下一句` : card.name)}">
          ${avatar}
          <span class="char-copy">
            <span class="char-name">${escapeHtml(card.name)}</span>
            <span class="char-line">${escapeHtml(clampText(creatorLabel(card.creator) || (card.tags || []).join(" · ") || "角色卡", 22))}</span>
          </span>
          <span class="char-meta">${escapeHtml((card.tags || [])[0] || "")}</span>
        </button>`;
  }).join("") + more;
}

export { CHARACTER_PAGE_SIZE };

export async function loadCharacters(autoSelect = true) {
  const cards = await getJSON<CharacterCard[]>("api/characters");
  state.characters = cards;
  renderCharacters();
  if (!cards.length) {
    state.character = null;
    state.chat = null;
    state.scene = null;
    state.sceneChats = [];
    renderAll();
    showEmptyChat("还没有角色卡", "先导入一张角色卡 PNG，或者把角色卡放进 data/characters。");
    return;
  }

  if (!autoSelect) return;
  const saved = localStorage.getItem("Dimworld.character");
  const target = cards.find((card) => card.id === saved) || cards[0];
  await selectCharacter(target.id);
}

export async function selectCharacter(id: string) {
  if (state.streaming) {
    // 动态载入生成模块，避免 characters ↔ chats/generate 的静态循环依赖。
    const { stopGeneration } = await import("./generate.ts");
    stopGeneration();
  }
  const card = await getJSON<CharacterCard>(`api/characters/${encodeURIComponent(id)}`);
  const summary = state.characters.find((item) => item.id === id);
  state.character = summary ? { ...card, has_avatar: !!summary.has_avatar, has_custom_avatar: !!summary.has_custom_avatar, portrait_url: summary.portrait_url ?? null, turnaround_url: summary.turnaround_url ?? null } : card;
  state.actor = await getJSON(`api/actors/${encodeURIComponent(id)}`).catch((err: unknown) => { console.warn("可选数据读取失败，使用空值", err); return null; });
  const world = state.actor?.world_id || "__unbound";
  state.activeWorld = world;
  localStorage.setItem("Dimworld.world", world);
  state.greetingIndex = 0;
  localStorage.setItem("Dimworld.character", id);

  state.chats = await getJSON<string[]>(`api/characters/${encodeURIComponent(id)}/chats`);
  const savedChat = localStorage.getItem(`Dimworld.chat.${id}`);
  const targetChat = savedChat && state.chats.includes(savedChat)
    ? savedChat
    : state.chats.includes("default")
      ? "default"
      : state.chats[0] || "default";

  state.worldEntries = await getJSON(worldInfoPath(id)).catch((err: unknown) => {
    toast(`世界书加载失败：${errorMessage(err)}`, true);
    return [];
  });

  const sceneId = `character:${id}`;
  state.scene = {
    id: sceneId,
    type: "character",
    characterId: id,
    title: card.scenario ? clampText(card.scenario, 30) : card.name,
    subtitle: card.name,
    worldId: state.actor?.world_id || null,
    castIds: [id],
  };
  state.sceneMode = "single";
  state.sceneChats = state.chats;
  state.sceneSpeakerId = "";
  state.groupChat = null;
  state.groupChatId = "";
  renderCharacters();
  const { loadChat } = await import("./chats.ts");
  await loadChat(id, targetChat, { skipChatList: true });
  document.dispatchEvent(new CustomEvent(EVENTS.sceneChanged, {
    detail: { sceneId, reason: "character" },
  }));
}
