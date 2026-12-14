// 工作台 · 整体重绘与会话头部
import { clampText, creatorLabel, escapeAttr, escapeHtml, firstChar } from "./api.ts";
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import {
  activeWorldEntries,
  avatarUrl,
  chatLabel,
  contextWorldActivation,
  effective,
} from "./format.ts";
import { renderPreset } from "./presets.ts";
import { renderPersona } from "./settings.ts";
import { renderMessages, sameScenePlace } from "./messages.ts";
import { renderCharacterInspector, renderWorld } from "./inspector.ts";
import { renderMemory } from "./memory.ts";
import { renderRailContext } from "./context.ts";
import { renderServiceBadges } from "./services.ts";
import type { GroupRecord } from "./types.ts";

type SceneMeta = {
  location?: string;
  weather?: string;
  clock_minutes?: number;
  time_of_day?: string;
  [key: string]: unknown;
} | undefined;

/** 场景条上的「第 N 天 上午 09:12 · 细雨」；关掉故事时间就只写天气。 */
function formatSceneWhen(meta: SceneMeta, withTime: boolean): string {
  if (!meta) return "";
  const clock = Number(meta.clock_minutes || 0);
  const period = String(meta.time_of_day || "").trim();
  const weather = String(meta.weather || "").trim();
  let when = "";
  if (withTime) {
    if (clock > 0) {
      const day = Math.floor(clock / 1440) + 1;
      const minuteOfDay = clock % 1440;
      const hh = String(Math.floor(minuteOfDay / 60)).padStart(2, "0");
      const mm = String(minuteOfDay % 60).padStart(2, "0");
      when = `第 ${day} 天${period ? ` ${period}` : ""} ${hh}:${mm}`;
    } else {
      when = period;
    }
  }
  return [when, weather].filter(Boolean).join(" · ");
}

function renderSceneWhen(meta: SceneMeta) {
  const text = formatSceneWhen(meta, state.chatSettings?.story_time_enabled === true);
  const label = $("#sceneWhen");
  const rule = $("#sceneWhenRule");
  if (label) {
    label.textContent = text;
    label.hidden = !text;
  }
  if (rule) rule.hidden = !text;
}

export function renderAll() {
  renderChatHeader();
  renderMessages();
  renderCharacterInspector();
  renderWorld();
  renderMemory();
  renderPreset();
  renderPersona();
  updateChatSelect();
  renderQuickStrip();
  renderRailContext();
  renderServiceBadges();
}

export function renderChatHeader() {
  if (state.sceneMode === "group" && state.scene?.group) {
    renderGroupChatHeader(state.scene.group);
    return;
  }
  const character = state.character;
  if (!character) {
    $("#chatTitle").textContent = "未选择场景";
    $("#chatSub").innerHTML = "<span>先从左侧选择世界和场景</span>";
    $("#chatAvatar").hidden = true;
    const avatarFallback = $("#chatAvatarFallback");
    if (avatarFallback) avatarFallback.hidden = true;
    $("#chatSelect").innerHTML = "";
    $("#scenePlace").textContent = "未设置场景";
    renderSceneWhen(undefined);
    $("#sceneChat").textContent = "—";
    $("#sceneWorld").textContent = "世界 —";
    $("#sceneModel").textContent = "—";
    $("#crumbCharacter").textContent = "未选择场景";
    $("#crumbChat").textContent = "未选择对话";
    const sceneTitle = $("#sceneTitle");
    if (sceneTitle) sceneTitle.textContent = "未选择场景";
    return;
  }

  $("#chatTitle").textContent = character.name;
  const sceneTitle = $("#sceneTitle");
  if (sceneTitle) {
    sceneTitle.textContent = state.scene?.title || (character.scenario ? clampText(character.scenario, 24) : character.name);
  }
  $("#crumbCharacter").textContent = state.scene?.worldId || character.name;
  $("#crumbChat").textContent = state.chatId ? chatLabel(state.chatId) : "未选择对话";
  const bits = [
    character.scenario ? clampText(character.scenario, 34) : "",
    character.creator ? `by ${creatorLabel(character.creator)}` : "",
    state.chatId ? chatLabel(state.chatId) : "",
  ].filter(Boolean);
  $("#chatSub").innerHTML = bits.map((b) => `<span>${escapeHtml(b)}</span>`).join('<i class="sep"></i>');

  const avatar = $("#chatAvatar");
  const avatarFallback = $("#chatAvatarFallback");
  const url = avatarUrl(character);
  if (url) {
    avatar.src = url;
    avatar.alt = character.name;
    avatar.hidden = false;
    if (avatarFallback) avatarFallback.hidden = true;
    avatar.onerror = () => {
      avatar.hidden = true;
      if (avatarFallback) {
        avatarFallback.textContent = firstChar(character.name);
        avatarFallback.hidden = false;
      }
    };
  } else {
    avatar.hidden = true;
    avatar.removeAttribute("src");
    if (avatarFallback) {
      avatarFallback.textContent = firstChar(character.name);
      avatarFallback.hidden = false;
    }
  }

  const sceneMeta = state.chat?.header?.chat_metadata?.dimworld_scene_state;
  const livePlace = String(sceneMeta?.location || "").trim();
  const place = livePlace || state.scene?.title || character.scenario;
  $("#scenePlace").textContent = place ? clampText(place, 40) : "未设置场景";
  renderSceneWhen(sceneMeta);
  $("#sceneChat").textContent = state.chatId ? chatLabel(state.chatId) : "—";
  const activated = contextWorldActivation();
  $("#sceneWorld").textContent =
    activated == null
      ? `世界 ${state.scene?.worldId || "未绑定"} · ${activeWorldEntries().length} 条可用`
      : `世界 ${state.scene?.worldId || "未绑定"} · ${activated} 条激活`;
  $("#sceneModel").textContent = `${state.globalSettings?.model || "—"} · T ${effective("temperature") ?? "—"}`;
}

function groupChatLabel(id: string) {
  if (!id) return "未选择对话";
  const raw = chatLabel(id);
  if (raw && raw !== id) return raw;
  const index = (state.sceneChats || []).indexOf(id);
  return index <= 0 ? "开场" : `对话 ${index + 1}`;
}

function renderGroupChatHeader(group: GroupRecord) {
  const scene = state.scene;
  const cast = (state.characters || []).filter((card) => (scene?.castIds || []).includes(card.id));
  const title = scene?.title || group.scene_name || group.name || "多人场景";
  const place = group.scene_name || group.name || "未命名场景";
  const sceneMeta = state.groupChat?.header?.chat_metadata?.dimworld_scene_state;
  const currentLocation = String(sceneMeta?.location || "").trim();
  const actorLocations = sceneMeta?.actor_locations || {};
  // 玩家换地点后，头部只报当前位置和“就在这儿”的人数，别让人误以为整组人还跟着。
  const hereCast = currentLocation
    ? cast.filter((card) => {
        const at = String(actorLocations[card.id] || "").trim();
        return !at || sameScenePlace(at, currentLocation);
      })
    : cast;
  const presentLabel = currentLocation
    ? `${hereCast.length} 位在此`
    : `${cast.length} 位在场`;
  $("#chatTitle").textContent = title;
  const sceneTitle = $("#sceneTitle");
  if (sceneTitle) sceneTitle.textContent = title;
  $("#crumbCharacter").textContent = group.world_id || "未绑定世界";
  $("#crumbChat").textContent = state.groupChatId ? groupChatLabel(state.groupChatId) : "未选择对话";
  const strategy = cast.length > 1
    ? (({ manual: "手动点名", round_robin: "轮转", mention: "点名/轮转", random: "随机", smart: "语义" } as Record<string, string>)[group.speaker_strategy || "manual"] || "手动点名")
    : "单人场景";
  $("#chatSub").innerHTML = [
    currentLocation ? `当前位置 · ${currentLocation}` : "",
    presentLabel,
    strategy,
    group.scenario ? clampText(group.scenario, 36) : "",
  ].filter(Boolean).map((b) => `<span>${escapeHtml(b)}</span>`).join('<i class="sep"></i>');

  const avatar = $("#chatAvatar");
  const avatarFallback = $("#chatAvatarFallback");
  const first = hereCast[0] || cast[0];
  const url = first ? avatarUrl(first) : "";
  if (url) {
    avatar.src = url;
    avatar.alt = title;
    avatar.hidden = false;
    if (avatarFallback) avatarFallback.hidden = true;
  } else {
    avatar.hidden = true;
    avatar.removeAttribute("src");
    if (avatarFallback) {
      avatarFallback.textContent = firstChar(title);
      avatarFallback.hidden = false;
    }
  }

  $("#scenePlace").textContent = currentLocation || place;
  renderSceneWhen(sceneMeta);
  $("#sceneChat").textContent = state.groupChatId ? groupChatLabel(state.groupChatId) : "—";
  $("#sceneWorld").textContent = `世界 ${group.world_id || "未绑定"} · ${presentLabel}`;
  $("#sceneModel").textContent = `${state.globalSettings?.model || "—"} · T ${effective("temperature") ?? "—"}`;
}

export function updateChatSelect() {
  const select = $("#chatSelect");
  if (!select) return;
  if (state.sceneMode === "group") {
    const group = state.scene?.group;
    const ids = [...new Set([...(state.sceneChats || []), state.groupChatId].filter(Boolean))];
    select.disabled = !group || !ids.length;
    select.innerHTML = ids.map((id) => `<option value="${escapeAttr(id)}"${id === state.groupChatId ? " selected" : ""}>${escapeHtml(groupChatLabel(id))}</option>`).join("");
    return;
  }
  if (!state.character) {
    select.innerHTML = "";
    select.disabled = true;
    return;
  }
  select.disabled = false;
  const ids = [...new Set([...(state.chats || []), state.chatId].filter(Boolean))];
  select.innerHTML = ids.map((id) => `<option value="${escapeAttr(id)}"${id === state.chatId ? " selected" : ""}>${escapeHtml(chatLabel(id))}</option>`).join("");
}

export function renderQuickStrip() {
  const strip = $("#quickStrip");
  if (!strip) return;
  const items = state.quickReplies || [];
  strip.hidden = !items.length;
  strip.innerHTML = items.map((item, index) =>
    `<button type="button" class="quick-chip" data-quick-index="${index}" title="${escapeAttr(item.message)}">${escapeHtml(item.label)}</button>`,
  ).join("");
}
