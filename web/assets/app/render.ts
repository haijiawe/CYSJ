// 工作台 · 整体重绘与顶栏下拉/快捷条
import { escapeAttr, escapeHtml } from "./api.ts";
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