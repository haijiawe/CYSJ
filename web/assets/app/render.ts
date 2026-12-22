// 工作台 · 整体重绘与顶栏下拉/快捷条
import { html } from "./api.ts";
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import { chatLabel } from "./format.ts";
import { renderPreset } from "./generation-config.ts";
import { renderPersona } from "./settings.ts";
import { renderMessages } from "./messages.ts";
import { renderChatHeader } from "./chat-header.ts";
import { renderCharacterInspector, renderWorld } from "./inspector.ts";
import { renderMemory } from "./memory.ts";
import { renderRailContext } from "./context.ts";
import { renderServiceBadges } from "./services.ts";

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

function groupChatLabel(id: string) {
  if (!id) return "未选择对话";
  const raw = chatLabel(id);
  if (raw && raw !== id) return raw;
  const index = (state.sceneChats || []).indexOf(id);
  return index <= 0 ? "开场" : `对话 ${index + 1}`;
}

export function updateChatSelect() {
  const select = $("#chatSelect");
  if (!select) return;
  if (state.sceneMode === "group") {
    const group = state.scene?.group;
    const ids = [...new Set([...(state.sceneChats || []), state.groupChatId].filter(Boolean))];
    select.disabled = !group || !ids.length;
    select.innerHTML = html`${ids.map((id) => html`<option value="${id}"${id === state.groupChatId ? " selected" : ""}>${groupChatLabel(id)}</option>`)}`;
    return;
  }
  if (!state.character) {
    select.innerHTML = "";
    select.disabled = true;
    return;
  }
  select.disabled = false;
  const ids = [...new Set([...(state.chats || []), state.chatId].filter(Boolean))];
  select.innerHTML = ids.length
    ? html`${ids.map((id) => html`<option value="${id}"${id === state.chatId ? " selected" : ""}>${chatLabel(id)}</option>`)}`
    : "";
}

export function renderQuickStrip() {
  const strip = $("#quickStrip");
  if (!strip) return;
  const items = state.quickReplies || [];
  strip.hidden = !items.length;
  strip.innerHTML = items.length
    ? html`${items.map((item, index) =>
        html`<button type="button" class="quick-chip" data-quick-index="${index}" title="${item.message}">${item.label}</button>`,
      )}`
    : "";
}