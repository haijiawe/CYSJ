// 群聊会话发布与上下文快照。
import { postJSON } from './core.js';
import { clearGroupSession, setGroupSession } from '../group-session.js';
export function publishGroupSession(state, context = null) {
  if (!state.groupChat) {
    clearGroupSession();
  } else {
    setGroupSession({
      groupId: state.selectedGroup,
      chatId: state.selectedGroupChat,
      chat: state.groupChat,
      context,
    });
  }
}

export function clearPublishedGroupSession() {
  clearGroupSession();
}

export function groupSpeaker(state) {
  const messages = state.groupChat?.messages || [];
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    const message = messages[index];
    if (message?.speaker_id && !message.is_system) return message.speaker_id;
  }
  return state.groupDraft?.members?.[0] || state.groups?.find((group) => group.id === state.selectedGroup)?.members?.[0] || "";
}

export async function loadGroupContextSnapshot(state, groupId, chatId) {
  const speaker = groupSpeaker(state);
  if (!speaker) return;
  try {
    const result = await postJSON(
      `api/groups/${encodeURIComponent(groupId)}/chats/${encodeURIComponent(chatId)}/context`,
      { speaker_id: speaker, user_input: "", private_to: null, continue_group: false },
    );
    if (state.selectedGroup !== groupId || state.selectedGroupChat !== chatId || !state.groupChat) return;
    publishGroupSession(state, result);
  } catch (err) {
    // 上下文预览失败不影响会话列表和 Token 会话合计；保留“未读取”提示。
    console.warn("群聊上下文预览失败", err);
  }
}
