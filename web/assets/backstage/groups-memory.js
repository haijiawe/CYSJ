// 群共享/成员私有记忆的读取与维护。
import { getJSON, postJSON, toast } from './core.js';
import { render } from './groups-view.js';
export async function loadGroupMemory(root, state) {
  const group = state.groupDraft;
  if (!group?.id) {
    state.groupMemory = { shared: [], members: {} };
    return;
  }
  try {
    const shared = await getJSON(`api/memory?scope_type=group&group_id=${encodeURIComponent(group.id)}&limit=100`);
    const memberEntries = await Promise.all((group.members || []).map(async (id) => {
      const data = await getJSON(`api/memory?scope_type=group_member&group_id=${encodeURIComponent(group.id)}&character_id=${encodeURIComponent(id)}&limit=100`);
      return [id, data.records || []];
    }));
    state.groupMemory = {
      shared: shared.records || [],
      members: Object.fromEntries(memberEntries),
    };
    render(root, state);
  } catch (err) {
    toast(`群记忆加载失败：${err.message}`, true);
  }
}

export async function addGroupMemory(root, state, memberId = "") {
  if (!state.selectedGroup) return;
  const scope = memberId
    ? { type: "group_member", group_id: state.selectedGroup, character_id: memberId }
    : { type: "group", group_id: state.selectedGroup };
  const text = prompt(memberId ? "给这位成员的私有记忆（只有本人发言时注入）" : "群共享记忆（所有成员都能看到）");
  if (!text?.trim()) return;
  try {
    await postJSON("api/memory", {
      scope,
      subject: null,
      kind: "fact",
      text: text.trim(),
      importance: 75,
      confidence: 0.9,
      visibility: "shared",
      tags: [],
      source: { chat_kind: "group", group_id: state.selectedGroup, chat_id: state.selectedGroupChat || "" },
    });
    await loadGroupMemory(root, state);
    toast(memberId ? "成员私有记忆已添加" : "群共享记忆已添加");
  } catch (err) { toast(err.message, true); }
}

export async function summarizeGroupMemory(root, state, memberId = "") {
  if (!state.selectedGroup || !state.selectedGroupChat) {
    toast("先选一个群会话", true);
    return;
  }
  if (!confirm(memberId
    ? "会把该成员能看到的公开消息与悄悄话压缩成私有摘要，并写入成员记忆。继续？"
    : "会把公开消息压缩成群共享摘要，并写入群记忆。悄悄话不会进入群共享摘要。继续？")) return;
  try {
    const result = await postJSON(
      `api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(state.selectedGroupChat)}/memory/summarize`,
      { keep_recent: 6, member_id: memberId || null },
    );
    toast(`摘要已写入（覆盖 ${result.covered_messages}/${result.total_messages} 条消息）`);
    await loadGroupMemory(root, state);
  } catch (err) {
    toast(err.message, true);
  }
}

export async function extractGroupMemory(root, state, memberId = "") {
  if (!state.selectedGroup || !state.selectedGroupChat) {
    toast("先选一个群会话", true);
    return;
  }
  if (!confirm(memberId
    ? "会从该成员能看到的公开消息与悄悄话里抽取事实，写进该成员的私有记忆。继续？"
    : "只会从公开消息里抽取事实，写进群共享记忆；悄悄话不会进入。继续？")) return;
  try {
    const result = await postJSON(
      `api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(state.selectedGroupChat)}/memory/extract`,
      { limit: 40, member_id: memberId || null },
    );
    toast(`抽取完成：${result.count || 0} 条记忆（已自动去重）`);
    await loadGroupMemory(root, state);
  } catch (err) {
    toast(err.message, true);
  }
}
