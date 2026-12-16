// 工作台 · 会话列表、搜索、加载与增删改
import { errorMessage, escapeAttr, escapeHtml,
  getJSON,
  getJSONWithMeta,
  postJSON,
  postJSONWithMeta,
  putJSONWithMeta,
  toast, } from "./api.ts";
import { state } from "./state.ts";
import type { ChatMessage, ChatPage, ChatRecord, ChatSettings, CharacterCard, ChatSearchHit, RecentChatHit } from "./types.ts";
import { $ } from "./dom.ts";
import { chatPath, dateLabel, settingsPath } from "./format.ts";
import { buildSettingsFromForm } from "./settings.ts";
import { renderCharacters, selectCharacter } from "./characters.ts";
import { renderAll } from "./render.ts";
import { renderChatHeader } from "./chat-header.ts";
import { renderMessages, scrollMessagesToBottom } from "./messages.ts";
import { refreshContext } from "./context.ts";
import { openModal } from "./modal.ts";

interface Greeting {
  label: string;
  text: string;
}

export function hitLabel(hit: RecentChatHit) {
  if (hit.kind === "group") return "群聊";
  return hit.owner_name || "角色";
}

export function renderRecentChats() {
  const box = $("#recentChatList");
  if (!box) return;
  const hits = state.recentChats || [];
  const count = $("#recentCount");
  if (count) count.textContent = hits.length ? `${hits.length} 条` : "—";
  box.innerHTML = hits.length
    ? hits.slice(0, 5).map((hit, index) => `<button type="button" class="recent-chat" data-recent-index="${index}">
          <span class="recent-owner">${escapeHtml(hitLabel(hit))}</span>
          <span class="recent-title">${escapeHtml(hit.title || hit.chat_id)}</span>
          <span class="recent-time">${escapeHtml(dateLabel(hit.updated_at_ms))}</span>
        </button>`).join("")
    : '<div class="recent-empty">还没有可显示的会话。</div>';
}

export function renderChatSearch(query: string) {
  const box = $("#chatSearchResults");
  if (!box) return;
  const q = String(query || "").trim();
  box.hidden = !q;
  if (!q) {
    box.innerHTML = "";
    return;
  }
  const hits = state.chatSearchHits || [];
  box.innerHTML = `<div class="search-result-title">聊天记录 <span>${hits.length} 条</span></div>` + (hits.length
    ? hits.map((hit, index) => `<button type="button" class="search-result" data-search-index="${index}">
          <span class="search-result-top"><b>${escapeHtml(hitLabel(hit))}</b><small>${escapeHtml(hit.title || hit.chat_id)}</small></span>
          <span class="search-result-snippet">${escapeHtml(hit.snippet || "（空）")}</span>
        </button>`).join("")
    : '<div class="search-empty">没有匹配的聊天。按消息正文搜索，不是角色名。</div>');
}

export async function performChatSearch(query: string) {
  const q = String(query || "").trim();
  if (!q) {
    state.chatSearchHits = [];
    renderChatSearch("");
    return;
  }
  try {
    state.chatSearchHits = await getJSON<ChatSearchHit[]>(`api/chats/search?q=${encodeURIComponent(q)}&limit=20`);
  } catch (err: unknown) {
    state.chatSearchHits = [];
    toast(`搜索失败：${err instanceof Error ? errorMessage(err) : String(err)}`, true);
  }
  renderChatSearch(q);
}

export async function loadRecentChats() {
  try {
    state.recentChats = await getJSON<RecentChatHit[]>("api/chats/recent?limit=8");
  } catch (err: unknown) {
    console.warn("读取最近会话失败，使用空列表", err);
    state.recentChats = [];
  }
  renderRecentChats();
}

export async function openSearchHit(hit: RecentChatHit) {
  if (!hit) return;
  if (hit.kind === "group") {
    toast("群聊会话请在管理页的群聊标签中打开。");
    return;
  }
  if (!hit.character_id) return;
  $("#charSearch").value = "";
  renderCharacters();
  renderChatSearch("");
  if (state.character?.id !== hit.character_id) await selectCharacter(hit.character_id);
  await loadChat(hit.character_id, hit.chat_id || null);
}

export function currentAgentContext() {
  if (!state.character || !state.chatId || state.scene?.type === "group") return null;
  return {
    kind: "single",
    actor_id: state.character.id,
    chat_id: state.chatId,
    character_name: state.character.name || state.character.id,
  };
}

/**
 * 首屏只拉最后这么多条。
 *
 * 会话上万条时整份读会把「打开会话」和「生成完刷新」都拖成几百毫秒甚至几十秒，
 * 所以这里只要窗口；更早的消息点列表顶上的「加载更早」再往前翻。
 */
export const CHAT_WINDOW = 300;

export async function loadChat(
  characterId: string | null,
  chatId: string | null,
  { skipChatList = false }: { skipChatList?: boolean } = {},
) {
  if (!state.character || !characterId) return;
  state.chatReady = false;
  state.chatId = chatId || "default";
  const nextChatId = state.chatId;
  if (!nextChatId) return;
  localStorage.setItem(`Dimworld.chat.${state.character.id}`, nextChatId);

  const { data: page, response } = await getJSONWithMeta<ChatPage>(
    `${chatPath(characterId, state.chatId)}?tail=${CHAT_WINDOW}`,
  );
  state.chatRevision = response.headers.get("etag");
  const settingsResult = await getJSONWithMeta<ChatSettings>(settingsPath(characterId, state.chatId)).catch((err: unknown) => {
    console.warn("读取聊天设置失败，使用默认设置", err);
    return { data: {} as ChatSettings, response: null };
  });
  const chatSettings = settingsResult.data;
  state.chatSettingsRevision = settingsResult.response?.headers.get("etag") || null;
  const loaded: ChatRecord = { header: page.header, messages: page.messages };
  state.chat = await ensureGreeting(loaded);
  state.chatBase = page.offset;
  state.chatTotal = Math.max(page.total, state.chat?.messages?.length ?? 0);
  state.chatSettings = chatSettings || {};
  state.promptOrderDraft = null;
  state.customPromptDraft = null;
  state.context = null;
  if (!skipChatList) {
    state.chats = await getJSON<string[]>(`api/characters/${encodeURIComponent(characterId)}/chats`).catch((err: unknown) => {
      console.warn("读取会话列表失败，保留现有列表", err);
      return state.chats;
    });
  }
  if (state.scene?.type === "character" && state.scene.characterId === characterId) {
    state.sceneChats = state.chats;
  }
  state.chatReady = true;
  const agentContext = currentAgentContext();
  window.__dimworldAgentContext = agentContext;
  document.dispatchEvent(
    new CustomEvent("dimworld:agent-context", { detail: agentContext }),
  );
  renderAll();
  scrollMessagesToBottom();
  document.dispatchEvent(new CustomEvent("dimworld:chat-loaded"));
  document.dispatchEvent(new CustomEvent("dimworld:scene-chats-changed"));
  refreshContext(true);
  loadRecentChats().catch((err: unknown) => console.warn("刷新最近会话失败", err));
}

/**
 * 往上翻一屏：把更早的一页插到当前窗口最前面。
 * 返回还有没有更早的（`chatBase` 到 0 就是到顶了）。
 */
export async function loadEarlierMessages(): Promise<boolean> {
  const characterId = state.character?.id;
  if (!characterId || !state.chat || state.chatBase <= 0) return false;
  const limit = Math.min(CHAT_WINDOW, state.chatBase);
  const offset = state.chatBase - limit;
  const page = await getJSON<ChatPage>(`${chatPath(characterId, state.chatId)}?offset=${offset}&limit=${limit}`);
  state.chat.messages = [...page.messages, ...(state.chat.messages || [])];
  state.chatBase = offset;
  state.chatTotal = page.total;
  renderMessages({ keepScroll: true });
  return state.chatBase > 0;
}

export async function renameCurrentChat() {
  if (!state.character || !state.chatId) return;
  const currentId = state.chatId;
  const characterId = state.character.id;
  openModal({
    title: "重命名会话",
    body: `<label class="field"><span>新的会话名</span><input id="renameChatInput" type="text" value="${escapeAttr(currentId)}" maxlength="80" autocomplete="off"></label>`,
    confirmText: "重命名",
    onOpen: () => {
      const input = $("#renameChatInput") as HTMLInputElement | null;
      input?.focus();
      input?.select();
    },
    onConfirm: async () => {
      const input = $("#renameChatInput") as HTMLInputElement | null;
      const name = input?.value.trim() || "";
      if (!name) throw new Error("会话名不能为空");
      if (name === currentId) return;
      try {
        const result = await postJSON<{ chat_id: string }>(
          `api/chats/${encodeURIComponent(characterId)}/${encodeURIComponent(currentId)}/rename`,
          { name },
        );
        await loadChat(characterId, result.chat_id);
        toast("会话已重命名");
      } catch (err: unknown) {
        throw new Error(`重命名失败：${errorMessage(err)}`);
      }
    },
  });
}

export async function deleteCurrentChat() {
  if (!state.character || !state.chatId) return;
  const currentId = state.chatId;
  const characterId = state.character.id;
  openModal({
    title: "删除会话",
    body: `<p>删除会话「${escapeHtml(currentId)}」？消息和向量索引都会移除，且不可恢复。</p>`,
    confirmText: "删除",
    danger: true,
    onConfirm: async () => {
      try {
        await getJSON(
          `api/chats/${encodeURIComponent(characterId)}/${encodeURIComponent(currentId)}`,
          { method: "DELETE" },
        );
        const remaining = (state.chats || []).filter((id) => id !== currentId);
        await loadChat(characterId, remaining[0] || "default");
        toast("会话已删除");
      } catch (err: unknown) {
        throw new Error(`删除失败：${errorMessage(err)}`);
      }
    },
  });
}

export async function toggleHiddenChat() {
  if (!state.character || !state.chatId) return;
  const next = !state.chatSettings?.hidden;
  try {
    const settings = { ...buildSettingsFromForm(), hidden: next };
    const headers: Record<string, string> = state.chatSettingsRevision
      ? { "if-match": state.chatSettingsRevision }
      : {};
    const { data: saved, response } = await putJSONWithMeta<ChatSettings>(settingsPath(), settings, { headers });
    state.chatSettings = saved;
    state.chatSettingsRevision = response.headers.get("etag") || state.chatSettingsRevision;
    const hideBtn = $("#dataHideChatBtn");
    if (hideBtn) hideBtn.textContent = next ? "取消隐藏当前会话" : "隐藏当前会话";
    toast(next ? "会话已从最近列表隐藏" : "会话已取消隐藏");
    await loadRecentChats();
    renderChatHeader();
  } catch (err: unknown) { toast(err instanceof Error ? errorMessage(err) : String(err), true); }
}

export async function saveChat(chat: ChatRecord) {
  const headers: Record<string, string> = state.chatRevision
    ? { "if-match": state.chatRevision }
    : { "if-none-match": "*" };
  const { data, response } = await postJSONWithMeta<ChatRecord>(chatPath(), chat, { headers });
  state.chatRevision = response.headers.get("etag");
  return data;
}

export async function newChat(greetingIndex: number = state.greetingIndex) {
  if (!state.character || state.streaming) return;
  const list = greetingList(state.character);
  const index = Number.isInteger(greetingIndex)
    ? Math.max(0, Math.min(greetingIndex, Math.max(0, list.length - 1)))
    : 0;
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
  const id = `chat-${date}-${time}`;
  const chat: ChatRecord = {
    header: {
      chat_metadata: { greeting_index: index },
      user_name: "unused",
      character_name: "unused",
    },
    messages: [],
  };
  const text = greetingText(state.character, index);
  if (text) {
    chat.messages!.push({
      name: state.character.name,
      is_user: false,
      is_system: false,
      send_date: new Date().toISOString(),
      mes: text,
      extra: {},
      swipes: [],
      swipe_id: 0,
      swipe_info: [],
    });
  }
  state.greetingIndex = index;
  state.chatId = id;
  state.chat = chat;
  state.chatRevision = null;
  await saveChat(chat);
  state.chats = await getJSON<string[]>(`api/characters/${encodeURIComponent(state.character.id)}/chats`);
  state.sceneChats = state.chats;
  await loadChat(state.character.id, id);
  toast(index > 0 ? `已用${list[index].label}新建对话` : "已新建对话");
  document.dispatchEvent(new CustomEvent("dimworld:scene-chats-changed"));
}

export function greetingList(character: CharacterCard | null): Greeting[] {
  if (!character) return [];
  const list: Greeting[] = [];
  if (character.first_mes) list.push({ label: "默认开场", text: character.first_mes });
  (character.alternate_greetings || []).forEach((text, index) => {
    if (text) list.push({ label: `备选 ${index + 1}`, text });
  });
  return list;
}

export function greetingText(character: CharacterCard | null, index: number) {
  const list = greetingList(character);
  if (!list.length) return "";
  const safe = Number.isInteger(index) ? Math.max(0, Math.min(index, list.length - 1)) : 0;
  return list[safe].text;
}

export async function ensureGreeting(chat: ChatRecord): Promise<ChatRecord> {
  if (!state.character || !chat || chat.messages?.length) return chat;
  const header = chat.header && typeof chat.header === "object"
    ? chat.header
    : { chat_metadata: {}, user_name: "unused", character_name: "unused" };
  const stored = Number(header.chat_metadata?.greeting_index);
  const index = Number.isInteger(stored) ? stored : state.greetingIndex;
  const text = greetingText(state.character, index);
  if (!text) return chat;
  const greeting: ChatMessage = {
    name: state.character.name,
    is_user: false,
    is_system: false,
    send_date: new Date().toISOString(),
    mes: text,
    extra: {},
    swipes: [],
    swipe_id: 0,
    swipe_info: [],
  };
  chat.header = header;
  chat.messages = [greeting];
  await saveChat(chat);
  return chat;
}
