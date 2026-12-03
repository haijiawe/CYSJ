// 群定义、成员配置、群会话 CRUD 与导入导出。
import { apiUrl, deleteJSON, getJSON, postJSON, putJSON, putJSONWithMeta, toast } from './core.js';
import { render } from './groups-view.js';
import { loadChats, reload } from './groups-data.js';
export function collectMembers(root) {
  return [...root.querySelectorAll("[data-member]:checked")].map((box) => box.dataset.member);
}

export function collectMemberConfig(root, members) {
  const config = {};
  for (const id of members) {
    const weight = Number(root.querySelector(`[data-member-weight="${CSS.escape(id)}"]`)?.value || 1);
    const cooldown = Number(root.querySelector(`[data-member-cooldown="${CSS.escape(id)}"]`)?.value || 0);
    config[id] = {
      weight: Math.min(100, Math.max(1, Number.isFinite(weight) ? Math.round(weight) : 1)),
      cooldown: Math.max(0, Number.isFinite(cooldown) ? Math.round(cooldown) : 0),
    };
  }
  return config;
}

export async function saveActorSettings(root, state, members) {
  await Promise.all(members.map(async (id) => {
    const existing = (state.actors || []).find((actor) => actor.id === id) || {};
    const kind = root.querySelector(`[data-member-kind="${CSS.escape(id)}"]`)?.value || existing.kind || "character";
    const autoSpeak = root.querySelector(`[data-member-auto="${CSS.escape(id)}"]`)?.checked ?? existing.auto_speak ?? true;
    const autoExtract = root.querySelector(`[data-member-extract="${CSS.escape(id)}"]`)?.checked ?? existing.memory_policy?.auto_extract ?? false;
    const name = state.characters.find((c) => c.id === id)?.name || existing.display_name || id;
    return putJSON(`api/actors/${encodeURIComponent(id)}`, {
      ...existing,
      id,
      kind,
      display_name: name,
      auto_speak: autoSpeak,
      world_id: existing.world_id ?? null,
      memory_policy: { ...(existing.memory_policy || {}), auto_extract: autoExtract },
    });
  }));
}

export async function saveGroup(root, state) {
  const draft = structuredClone(state.groupDraft || {});
  draft.name = root.querySelector("[data-group-field=name]")?.value?.trim() || "";
  draft.members = collectMembers(root);
  draft.speaker_strategy = root.querySelector("[data-group-field=strategy]")?.value || "manual";
  draft.member_config = collectMemberConfig(root, draft.members);
  draft.disabled_members = [...root.querySelectorAll("[data-member-disabled]:checked")]
    .map((box) => box.dataset.memberDisabled)
    .filter((id) => draft.members.includes(id));
  draft.allow_self_responses = root.querySelector("[data-group-field=allow_self]")?.checked ?? true;
  draft.auto_mode_delay_ms = Math.max(0, Number(root.querySelector("[data-group-field=auto_delay]")?.value) || 0);
  draft.generation_mode = root.querySelector("[data-group-field=generation_mode]")?.value || "swap";
  draft.generation_mode_join_prefix = root.querySelector("[data-group-field=join_prefix]")?.value || "";
  draft.generation_mode_join_suffix = root.querySelector("[data-group-field=join_suffix]")?.value || "";
  draft.avatar = root.querySelector("[data-group-field=avatar]")?.value?.trim() || null;
  draft.fav = !!root.querySelector("[data-group-field=fav]")?.checked;
  draft.hide_muted_sprites = !!root.querySelector("[data-group-field=hide_muted]")?.checked;
  draft.world_id = root.querySelector("[data-group-field=world_id]")?.value?.trim() || null;
  draft.scene_name = root.querySelector("[data-group-field=scene_name]")?.value?.trim() || null;
  draft.scenario = root.querySelector("[data-group-field=scenario]")?.value?.trim() || null;
  if (!draft.name) { toast("群名不能为空", true); return; }
  if (!draft.members.length) { toast("至少选一个成员", true); return; }
  try {
    const saved = draft.id
      ? await putJSON(`api/groups/${encodeURIComponent(draft.id)}`, draft)
      : await postJSON("api/groups", draft);
    await saveActorSettings(root, state, draft.members);
    state.selectedGroup = saved.id;
    state.groupDraft = saved;
    toast("群聊已保存");
    await reload(root, state);
  } catch (err) { toast(err.message, true); }
}

export async function deleteGroup(root, state) {
  if (!state.selectedGroup || !confirm(`删除群「${state.groupDraft?.name || state.selectedGroup}」？群会话文件会保留。`)) return;
  try {
    await deleteJSON(`api/groups/${encodeURIComponent(state.selectedGroup)}`);
    state.selectedGroup = "";
    state.groupDraft = null;
    state.groupChat = null;
    toast("群聊已删除");
    await reload(root, state);
  } catch (err) { toast(err.message, true); }
}

export async function newChat(root, state) {
  const name = prompt("新群会话文件名（如 night-1）");
  if (!name?.trim()) return;
  const chatId = name.trim().replace(/[^\w.-]+/g, "-");
  try {
    const data = await getJSON(`api/groups/${encodeURIComponent(state.selectedGroup)}/greetings`);
    state.groupGreetings = data.items || [];
    state.newChatDraft = { chat_id: chatId, greeting_index: "" };
    render(root, state);
  } catch (err) { toast(err.message, true); }
}

export async function createChat(root, state) {
  const draft = state.newChatDraft;
  if (!draft?.chat_id) return;
  const items = state.groupGreetings || [];
  const selectedIndex = root.querySelector("[data-new-chat-greeting]")?.value ?? "";
  const selected = selectedIndex === "" ? null : items[Number(selectedIndex)];
  const body = { chat_id: draft.chat_id };
  if (selected) {
    body.greeting = selected.text;
    body.speaker_id = selected.member_id;
  }
  try {
    await postJSON(`api/groups/${encodeURIComponent(state.selectedGroup)}/chats`, body);
    state.selectedGroupChat = draft.chat_id;
    state.newChatDraft = null;
    toast("群会话已创建");
    await loadChats(root, state);
  } catch (err) { toast(err.message, true); }
}

export async function saveChatSettings(root, state) {
  if (!state.selectedGroup || !state.selectedGroupChat) return;
  const base = structuredClone(state.groupChatSettings || {});
  base.preset_name = root.querySelector("[data-group-preset]")?.value || null;
  const threshold = Number(root.querySelector("[data-group-auto-summary]")?.value || 0);
  base.auto_summarize_after = Number.isFinite(threshold) ? Math.max(0, threshold) : 0;
  base.auto_vector_index = root.querySelector("[data-group-auto-vector]")?.checked ?? true;
  try {
    const headers = state.groupChatSettingsRevision
      ? { "if-match": state.groupChatSettingsRevision }
      : {};
    const { data: saved, response } = await putJSONWithMeta(
      `api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(state.selectedGroupChat)}/settings`,
      base,
      { headers },
    );
    state.groupChatSettings = saved;
    state.groupChatSettingsRevision =
      response.headers.get("etag") || state.groupChatSettingsRevision;
    toast("群会话设置已保存");
    render(root, state);
  } catch (err) { toast(err.message, true); }
}

export async function indexGroupVectors(root, state) {
  if (!state.selectedGroup || !state.selectedGroupChat) return;
  try {
    const result = await postJSON(
      `api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(state.selectedGroupChat)}/vectors/index`,
      {},
    );
    state.groupVectorStatus = { entries: result.entries, model: result.model };
    toast(`群向量已重建：${result.entries} 条`);
    render(root, state);
  } catch (err) { toast(`群向量重建失败：${err.message}`, true); }
}

export async function renameChat(root, state) {
  if (!state.selectedGroupChat) return;
  const name = prompt("新的群会话名", state.selectedGroupChat);
  if (!name?.trim() || name.trim() === state.selectedGroupChat) return;
  try {
    const result = await postJSON(
      `api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(state.selectedGroupChat)}/rename`,
      { name: name.trim() },
    );
    state.selectedGroupChat = result.chat_id;
    toast("群会话已重命名");
    await loadChats(root, state);
  } catch (err) { toast(err.message, true); }
}

export async function deleteChat(root, state) {
  if (!state.selectedGroupChat) return;
  if (!confirm(`删除群会话「${state.selectedGroupChat}」？此操作不可恢复。`)) return;
  try {
    await deleteJSON(`api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(state.selectedGroupChat)}`);
    state.selectedGroupChat = "";
    state.groupChat = null;
    toast("群会话已删除");
    await loadChats(root, state);
  } catch (err) { toast(err.message, true); }
}

export function exportChat(state) {
  if (!state.selectedGroup || !state.selectedGroupChat) return;
  const link = document.createElement("a");
  link.href = apiUrl(`api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(state.selectedGroupChat)}/export`);
  link.download = `${state.selectedGroup}-${state.selectedGroupChat}.jsonl`;
  document.body.append(link);
  link.click();
  link.remove();
}

export function importGroup(root, state) {
  const input = document.createElement("input");
  input.type = "file";
  input.accept = ".json,application/json";
  input.onchange = async () => {
    const file = input.files?.[0];
    if (!file) return;
    try {
      const raw = JSON.parse(await file.text());
      const saved = await postJSON("api/groups/import", raw);
      state.selectedGroup = saved.id;
      state.groupDraft = structuredClone(saved);
      state.selectedGroupChat = "";
      state.groupChat = null;
      await reload(root, state);
      await loadChats(root, state);
      toast(`已导入群：${saved.name}`);
    } catch (err) {
      toast(`导入群失败：${err.message}`, true);
    }
  };
  input.click();
}

export function importChat(root, state) {
  if (!state.selectedGroup) return;
  const input = document.createElement("input");
  input.type = "file";
  input.accept = ".jsonl,.json,application/json";
  input.onchange = async () => {
    const file = input.files?.[0];
    if (!file) return;
    const target = prompt("导入为哪个群会话 ID？", `imported-${Date.now()}`);
    if (!target?.trim()) return;
    const chatId = target.trim().replace(/[^\w.-]+/g, "-");
    const body = await file.arrayBuffer();
    try {
      await getJSON(`api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(chatId)}/import?overwrite=false`, {
        method: "POST",
        headers: { "content-type": "application/octet-stream" },
        body,
      });
    } catch (err) {
      if (!confirm(`导入失败：${err.message}\n如果目标已存在，是否覆盖它？`)) return;
      await getJSON(`api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(chatId)}/import?overwrite=true`, {
        method: "POST",
        headers: { "content-type": "application/octet-stream" },
        body,
      });
    }
    state.selectedGroupChat = chatId;
    toast("群会话已导入");
    await loadChats(root, state);
  };
  input.click();
}
