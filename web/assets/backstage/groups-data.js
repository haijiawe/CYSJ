// 群聊分组/会话加载与刷新。
import { getJSON, getJSONWithMeta, toast } from './core.js';
import { render } from './groups-view.js';
import { loadGroupContextSnapshot, publishGroupSession } from './groups-context.js';
import { loadGroupMemory } from './groups-memory.js';
export async function reload(root, state) {
  const [groups, characters, actors] = await Promise.all([
    getJSON("api/groups"),
    getJSON("api/characters"),
    getJSON("api/actors").catch(() => []),
  ]);
  state.groups = groups;
  state.characters = characters;
  state.actors = actors;
  if (!state.selectedGroup && groups.length) {
    state.selectedGroup = groups[0].id;
    state.groupDraft = structuredClone(groups[0]);
  }
  render(root, state);
  if (state.selectedGroup) await loadChats(root, state, true);
  if (state.selectedGroup) await loadGroupMemory(root, state);
}

export async function loadChats(root, state, rerender = true) {
  if (!state.selectedGroup) return;
  try {
    state.groupChats = await getJSON(`api/groups/${encodeURIComponent(state.selectedGroup)}/chats`);
    if (!state.selectedGroupChat && state.groupChats.length) state.selectedGroupChat = state.groupChats[0];
    if (rerender) render(root, state);
    if (state.selectedGroupChat) await loadChat(root, state, true);
  } catch (err) { toast(err.message, true); }
}

export async function loadChat(root, state, rerender = true) {
  if (!state.selectedGroup || !state.selectedGroupChat) return;
  try {
    state.presets = await getJSON("api/presets").catch(() => state.presets || []);
    state.groupChat = await getJSON(`api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(state.selectedGroupChat)}`);
    publishGroupSession(state);
    const settingsResult = await getJSONWithMeta(`api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(state.selectedGroupChat)}/settings`).catch(() => ({
      data: state.groupChat?.header?.chat_metadata?.dimworld_rust_settings || {},
      response: null,
    }));
    state.groupChatSettings = settingsResult.data;
    state.groupChatSettingsRevision = settingsResult.response?.headers.get("etag") || null;
    state.groupVectorStatus = await getJSON(`api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(state.selectedGroupChat)}/vectors/status`).catch(() => null);
    if (rerender) render(root, state);
    void loadGroupContextSnapshot(state, state.selectedGroup, state.selectedGroupChat);
  } catch (err) { toast(err.message, true); }
}

