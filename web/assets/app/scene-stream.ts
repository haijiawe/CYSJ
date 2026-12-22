// 工作台 · 群场景消息行与流式追加辅助。
import { apiUrl, askToken, clearToken, firstChar, html, trustedHtml, withToken } from "./api.ts";
import { state } from "./state.ts";
import type { CharacterCard, SceneCamera } from "./types.ts";
import { $ } from "./dom.ts";
import { avatarUrl, formatMessage, userDisplayName } from "./format.ts";
import { cameraHtml, followStreamingScroll, scrollMessagesToBottom } from "./messages.ts";
export function appendUserRow(text: string) {
  const userName = userDisplayName();
  const row = document.createElement("div");
  row.className = "msg user";
  row.innerHTML = html`<span class="msg-avatar avatar-fallback">${firstChar(userName)}</span>
    <div class="msg-body">
      <div class="msg-top"><span class="msg-name">${userName}</span><span class="msg-time">刚刚</span></div>
      <div class="bubble"><span class="bubble-content">${trustedHtml(formatMessage(text))}</span></div>
    </div>`;
  $("#messages").appendChild(row);
  scrollMessagesToBottom();
  return row;
}

export function appendNarratorRow(text: string, anchor: HTMLElement | null, camera?: SceneCamera | null) {
  const row = document.createElement("div");
  row.className = "msg narrator";
  row.innerHTML = html`<div class="msg-body">
      <div class="msg-top"><span class="msg-name">旁白</span><span class="msg-time">刚刚</span></div>
      ${trustedHtml(cameraHtml(camera))}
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

export function speakerAvatar(speaker: CharacterCard | null, fallback: string) {
  const url = speaker ? avatarUrl(speaker) : "";
  const initial = firstChar(speaker?.name || fallback || "角");
  if (!url) return html`<span class="msg-avatar avatar-fallback">${initial}</span>`;
  return html`<img class="msg-avatar" src="${url}" alt=""><span class="msg-avatar avatar-fallback" hidden>${initial}</span>`;
}

export function appendSideSceneHeader(location: string) {
  const row = document.createElement("div");
  row.className = "scene-side-divider";
  row.innerHTML = html`<span>另一条线 · ${location || "别处"} · 回去才看得到</span>`;
  $("#messages").appendChild(row);
  followStreamingScroll();
  return row;
}

export function appendSpeakerStreaming(speaker: CharacterCard) {
  const row = document.createElement("div");
  row.className = "msg streaming";
  row.style.display = "none";
  row.innerHTML = html`${speakerAvatar(speaker, "角色")}
    <div class="msg-body">
      <div class="msg-top"><span class="msg-name">${speaker?.name || "角色"}</span><span class="msg-reply" hidden></span><span class="msg-time">刚刚</span></div>
      <div class="bubble" style="display:none"><span class="bubble-content"></span></div>
    </div>`;
  const container = $("#messages");
  container.appendChild(row);
  followStreamingScroll();
  return row;
}

export function setTurnVisual(row: HTMLElement, turnType: string, threadId: string) {
  if (!row) return;
  const turn = (turnType || "").trim();
  const thread = (threadId || "").trim();
  row.dataset.turnType = turn;
  row.dataset.thread = thread;
  row.classList.toggle("turn-reaction", turn === "reaction");
  row.classList.toggle("turn-nonverbal", turn === "nonverbal");
  row.classList.toggle("aside-thread", thread.startsWith("aside-"));
}

export function setReplyTarget(row: HTMLElement, target: string, asideTo: string) {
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

export function currentSpeaker() {
  const cast = (state.characters || []).filter((card) => (state.scene?.castIds || []).includes(card.id));
  return cast.find((card) => card.id === state.sceneSpeakerId) || cast[0] || null;
}

export async function groupRequest(groupId: string, chatId: string, path: string, body: unknown, signal: AbortSignal) {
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


