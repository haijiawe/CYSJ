// 工作台 · 群聊会话加载、翻页、新建、发言人选择与心智延迟刷新。
import { errorMessage, getJSON, postJSON, toast } from "./api.ts";
import { CHAT_WINDOW, newChat } from "./chats.ts";
import { state } from "./state.ts";
import type { ChatPage, ChatRecord } from "./types.ts";
import { EVENTS } from "../events.ts";
import { renderGroupMessages, scrollMessagesToBottom } from "./messages.ts";
import { renderMindPanel } from "./mind.ts";
import { timestampChatId } from "./scene-create.ts";
import { SCENE_KEY } from "./scene-render.ts";

export interface SceneChatLifecycleDeps {
  renderAll: () => void;
  renderSceneChats: () => void;
  renderSceneNav: () => void;
  renderSceneCast: () => void;
  renderSpeakerSelect: () => void;
}

export function createSceneChatLifecycle(deps: SceneChatLifecycleDeps) {
  const { renderAll, renderSceneChats, renderSceneNav, renderSceneCast, renderSpeakerSelect } = deps;
  let groupChatLoadSeq = 0;
async function loadGroupChat(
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
async function loadEarlierGroupMessages(): Promise<boolean> {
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

async function newSceneChat() {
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

function selectSceneSpeaker(id: string) {
  if (state.sceneMode !== "group" || !state.scene) return;
  if (!(state.scene.castIds || []).includes(id)) return;
  state.sceneSpeakerId = id;
  renderSceneCast();
  renderSpeakerSelect();
}


  return { loadGroupChat, loadEarlierGroupMessages, newSceneChat, selectSceneSpeaker, scheduleMindRefresh };
}