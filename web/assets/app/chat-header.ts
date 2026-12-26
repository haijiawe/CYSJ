// 工作台 · 会话头部（单聊 / 群聊）渲染
import { clampText, creatorLabel, firstChar, html } from "./api.ts";
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import {
  activeWorldEntries,
  avatarUrl,
  chatLabel,
  contextWorldActivation,
  effective,
} from "./format.ts";
import { sameScenePlace } from "./messages.ts";
import type { GroupRecord } from "./types.ts";

export function renderChatHeader() {
  if (state.sceneMode === "group" && state.scene?.group) {
    renderGroupChatHeader(state.scene.group);
    return;
  }
  const character = state.character;
  if (!character) {
    $("#chatTitle").textContent = "未选择场景";
    $("#chatSub").innerHTML = html`<span>从「目录」选择世界和场景</span>`;
    $("#chatAvatar").hidden = true;
    const avatarFallback = $("#chatAvatarFallback");
    if (avatarFallback) avatarFallback.hidden = true;
    $("#chatSelect").innerHTML = "";
    $("#scenePlace").textContent = "未设置场景";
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
    character.creator ? `创作者 ${creatorLabel(character.creator)}` : "",
    state.chatId ? chatLabel(state.chatId) : "",
  ].filter(Boolean);
  $("#chatSub").innerHTML = html`${bits.map((b, i) => html`${i ? html`<i class="sep"></i>` : ""}<span>${b}</span>`)}`;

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
    ? (({ manual: "手动点名", round_robin: "轮转", mention: "点名/轮转", random: "随机", smart: "语义", natural: "自然接话" } as Record<string, string>)[group.speaker_strategy || "manual"] || "手动点名")
    : "单人场景";
  $("#chatSub").innerHTML = html`${[
    currentLocation ? `当前位置 · ${currentLocation}` : "",
    presentLabel,
    strategy,
    group.scenario ? clampText(group.scenario, 36) : "",
  ].filter(Boolean).map((b, i) => html`${i ? html`<i class="sep"></i>` : ""}<span>${b}</span>`)}`;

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
  $("#sceneChat").textContent = state.groupChatId ? groupChatLabel(state.groupChatId) : "—";
  $("#sceneWorld").textContent = `世界 ${group.world_id || "未绑定"} · ${presentLabel}`;
  $("#sceneModel").textContent = `${state.globalSettings?.model || "—"} · T ${effective("temperature") ?? "—"}`;
}