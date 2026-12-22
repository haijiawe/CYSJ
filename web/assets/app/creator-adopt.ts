// 驻团设定师 · 采用草稿（角色、世界书、成团、场景节拍）。
import { deleteJSON, errorMessage, getJSON, postJSON, putJSON, toast } from "./api.ts";
import { checkEnsemble, ensembleCharacters, ensembleOpening, entryKeys, worldEntries } from "./creator-fields.ts";
import type { CreatorBeat, CreatorCharacter, CreatorCharacterResult, CreatorDraft, CreatorEntry, CreatorWorld } from "./creator-types.ts";

export interface CreatorAdoptDeps {
  state: { character: { id: string; name: string } | null; chatId: string | null; chat: unknown };
  renderAll: () => void;
  loadCharacters: () => Promise<unknown>;
  selectCharacter: (id: string) => Promise<unknown>;
  loadChat: (characterId: string | null, chatId: string | null) => Promise<unknown>;
  closeCreator: () => void;
}

export function createCreatorAdopt(deps: CreatorAdoptDeps) {
  const { state, renderAll, loadCharacters, selectCharacter, loadChat, closeCreator } = deps;
function characterPayload(draft: CreatorCharacter | CreatorDraft) {
  return {
    name: draft.name,
    description: draft.description || "",
    personality: draft.personality || "",
    scenario: draft.scenario || "",
    first_mes: draft.first_mes || "",
    mes_example: draft.mes_example || "",
    creator_notes: draft.tagline || "",
    tags: Array.isArray(draft.tags) ? draft.tags : [],
  };
}

async function adoptCharacter(draft: CreatorDraft) {
  if (!draft.name) throw new Error("草稿缺名字");
  const saved = await postJSON("api/characters", characterPayload(draft));
  toast(`已建卡：${saved.name}`);
  await loadCharacters();
  await selectCharacter(saved.id);
}

function uniqueWorldName(base: unknown, existing: string[]) {
  const clean = String(base || "").trim() || `设定世界-${Date.now()}`;
  if (!existing.includes(clean)) return clean;
  let index = 2;
  while (existing.includes(`${clean}-${index}`)) index += 1;
  return `${clean}-${index}`;
}

function draftTextList(value: unknown) {
  if (Array.isArray(value)) return value.map((item) => String(item ?? "").trim()).filter(Boolean);
  if (typeof value === "string") return value.split(/[,，、\n]/).map((item) => item.trim()).filter(Boolean);
  return [];
}

function draftWorldProfile(draft: CreatorDraft) {
  const world = (draft?.world || {}) as CreatorWorld;
  const genre = Array.isArray(world.genre)
    ? world.genre.map((item) => String(item ?? "").trim()).filter(Boolean).join(" / ")
    : String(world.genre || "").trim();
  const tags = draftTextList(world.tags);
  const customFields = (Array.isArray(world.custom_fields) ? world.custom_fields : [])
    .map((item) => ({
      key: String(item?.key ?? "").trim(),
      value: String(item?.value ?? "").trim(),
      note: String(item?.note ?? "").trim(),
    }))
    .filter((item) => item.key || item.value || item.note);
  return {
    genre,
    summary: String(world.summary || draft.logline || draft.description || "").trim(),
    era: String(world.era || "").trim(),
    tone: String(world.tone || "").trim(),
    tags: tags.length ? tags : draftTextList(draft.genre),
    custom_fields: customFields,
  };
}

async function saveWorldBook(draft: CreatorDraft, quiet = false) {
  const entries = worldEntries(draft);
  if (!entries.length) throw new Error("世界书没有条目");
  const existing = (await getJSON<Array<{ name?: string }>>("api/worlds").catch((err: unknown) => { console.warn("可选数据读取失败，使用空列表", err); return []; })).map((item) => item.name).filter((name): name is string => Boolean(name));
  const name = uniqueWorldName(draft?.world?.book_name || draft?.book_name, existing);
  const body: ReturnType<typeof draftWorldProfile> & { entries: Record<string, CreatorEntry> } = {
    ...draftWorldProfile(draft),
    entries: {},
  };
  entries.forEach((entry, index) => {
    const kind = String(entry.kind ?? "").trim();
    const tags = draftTextList(entry.tags);
    const relations = (Array.isArray(entry.relations) ? entry.relations : [])
      .map((item) => ({
        target: String(item?.target ?? "").trim(),
        label: String(item?.label ?? "").trim(),
        note: String(item?.note ?? "").trim(),
      }))
      .filter((item) => item.target && item.label);
    body.entries[String(index)] = {
      uid: Date.now() + index,
      key: entryKeys(entry),
      keysecondary: draftTextList(entry.secondary_keys),
      comment: entry.comment || "",
      content: entry.content || "",
      position: entry.position ?? 0,
      depth: entry.depth ?? 4,
      order: 100 + index,
      disable: false,
      constant: entry.constant === true,
      selective: true,
      ...(kind ? { kind } : {}),
      ...(tags.length ? { tags } : {}),
      ...(relations.length ? { relations } : {}),
    };
  });
  await putJSON(`api/worlds/${encodeURIComponent(name)}`, body);
  if (!quiet) toast(`已写入世界书：${name}`);
  return name;
}

async function adoptWorld(draft: CreatorDraft) {
  await saveWorldBook(draft);
}

async function bindActorWorld(characterId: string, worldName: string) {
  const actor = await getJSON(`api/actors/${encodeURIComponent(characterId)}`).catch((err: unknown) => { console.warn("可选数据读取失败，使用默认对象", err); return {}; });
  await putJSON(`api/actors/${encodeURIComponent(characterId)}`, {
    ...actor,
    id: characterId,
    world_id: worldName,
  });
}

function openingChatId() {
  const stamp = new Date();
  const pad = (value: number) => String(value).padStart(2, "0");
  return `opening-${stamp.getFullYear()}${pad(stamp.getMonth() + 1)}${pad(stamp.getDate())}-${pad(stamp.getHours())}${pad(stamp.getMinutes())}${pad(stamp.getSeconds())}`;
}

async function createOpeningChat(character: CreatorCharacterResult, opening: { text?: string; scene?: string; summary?: string }) {
  const text = String(opening.text || "").trim();
  if (!text) return "";
  const scene = String(opening.scene || opening.summary || "").trim();
  const chatId = openingChatId();
  const sendDate = new Date().toISOString();
  const messages = [];
  if (scene) {
    messages.push({
      name: "旁白",
      is_user: false,
      is_system: true,
      send_date: sendDate,
      mes: scene,
      extra: {},
      swipes: [],
      swipe_id: 0,
      swipe_info: [],
    });
  }
  messages.push({
    name: character.name,
    is_user: false,
    is_system: false,
    send_date: sendDate,
    mes: text,
    extra: {},
    swipes: [text],
    swipe_id: 0,
    swipe_info: [],
  });
  await postJSON(`api/chats/${encodeURIComponent(character.id)}/${encodeURIComponent(chatId)}`, {
    header: {
      chat_metadata: { opening: true, greeting_index: 0 },
      user_name: "User",
      character_name: character.name,
    },
    messages,
  });
  return chatId;
}

async function adoptEnsemble(draft: CreatorDraft) {
  const issues = checkEnsemble(draft);
  if (issues.length) throw new Error(`先修好：${issues[0]}`);
  const characters = ensembleCharacters(draft);
  if (!characters.length) throw new Error("这版没有角色");
  if (characters.some((item) => !String(item.name || "").trim())) throw new Error("有角色缺名字");
  const opening = ensembleOpening(draft);
  let worldName = "";
  const created: CreatorCharacterResult[] = [];
  try {
    worldName = await saveWorldBook(draft, true);
    for (const item of characters) {
      const saved = await postJSON<CreatorCharacterResult>("api/characters", characterPayload(item));
      created.push(saved);
      await bindActorWorld(saved.id, worldName);
    }
  } catch (err: unknown) {
    await Promise.all(created.map((item) => deleteJSON(`api/characters/${encodeURIComponent(item.id)}`).catch((cleanupErr) => console.warn("回滚角色失败", item.id, cleanupErr))));
    if (worldName) await deleteJSON(`api/worlds/${encodeURIComponent(worldName)}`).catch((cleanupErr) => console.warn("回滚世界失败", worldName, cleanupErr));
    throw err;
  }
  const primary = created.find((item: CreatorCharacterResult) => item.name === opening.speaker) || created[0];
  let chatId = "";
  if (String(opening.text || "").trim()) {
    chatId = await createOpeningChat(primary, opening).catch((err: unknown) => {
      toast(`第一幕没能单独开：${errorMessage(err)}`, true);
      return "";
    });
  }
  await loadCharacters();
  await selectCharacter(primary.id);
  if (chatId) await loadChat(primary.id, chatId);
  closeCreator();
  toast(`已组班：${characters.length} 位角色 · 世界「${worldName}」`);
}

async function adoptPlot(draft: CreatorDraft) {
  if (!state.character || !state.chatId) throw new Error("先选一个会话");
  const beats = Array.isArray(draft.beats) ? draft.beats : [];
  const scene = String(draft.scene || "").trim();
  const text = [scene ? `场景：${scene}` : "", ...beats.map((beat: CreatorBeat, index: number) => `${index + 1}. ${beat.text || ""}`)]
    .filter(Boolean)
    .join("\n");
  if (!text.trim()) throw new Error("草稿没有可插入的节拍");
  const chat = await postJSON(
    `api/chats/${encodeURIComponent(state.character!.id)}/${encodeURIComponent(state.chatId)}/messages/system`,
    { text, name: "设定师" },
  );
  state.chat = chat;
  renderAll();
  toast("已把这段旁白插到本场末尾");
}


  return { adoptCharacter, saveWorldBook, adoptWorld, adoptEnsemble, adoptPlot };
}