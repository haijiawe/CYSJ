// 工作台 · 世界包：把一个世界的世界书、绑定角色卡与群像设定打成可迁移的 JSON 包。
// 只打包设定与角色卡，不含聊天记录；导入时自动换新名，不覆盖已有世界或角色。
import { errorMessage, getJSON, postJSON, putJSON, toast } from "./api.ts";
import { state } from "./state.ts";
import { loadCharacters } from "./characters.ts";
import { loadSceneCatalog, renderSceneNav } from "./scenes.ts";

export const WORLD_PACKAGE_FORMAT = "cysj-world-package";
export const WORLD_PACKAGE_VERSION = 1;

interface WorldCharacterEntry {
  originalId: string;
  name: string;
  card: Record<string, unknown>;
}

export interface WorldPackage {
  format: string;
  version: number;
  exportedAt: string;
  worldName: string;
  summary: {
    entries: number;
    characters: number;
    groups: number;
  };
  world: Record<string, unknown>;
  characters: WorldCharacterEntry[];
  groups: Array<Record<string, unknown>>;
}

export interface WorldPackageImportSummary {
  worldName: string;
  entries: number;
  characters: number;
  reusedCharacters: number;
  groups: number;
  skippedGroups: number;
}

function safeFileName(value: string): string {
  return String(value || "世界包").replace(/[\\/:*?"<>|]+/g, "-").replace(/\s+/g, " ").trim() || "世界包";
}

function uniqueName(base: string, existing: string[]): string {
  const clean = base.trim() || "导入世界";
  if (!existing.includes(clean)) return clean;
  let index = 2;
  while (existing.includes(`${clean}-${index}`)) index += 1;
  return `${clean}-${index}`;
}

function downloadJson(filename: string, payload: unknown): void {
  const blob = new Blob([JSON.stringify(payload, null, 2)], { type: "application/json;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  document.body.appendChild(link);
  link.click();
  link.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function worldNames(): string[] {
  return (state.worlds || [])
    .map((item: { name?: string }) => String(item.name || "").trim())
    .filter(Boolean);
}

/** 收集一个世界包导出的成员：先收世界绑定的角色，再补群像里出现但尚未绑定的角色。 */
function collectMemberIds(worldName: string, groups: Array<Record<string, unknown>>): string[] {
  const ids = new Set<string>();
  for (const actor of state.actors || []) {
    if (actor?.world_id === worldName && actor.id) ids.add(String(actor.id));
  }
  for (const group of groups) {
    for (const raw of (group.members as string[] | undefined) || []) {
      const id = String(raw || "").trim();
      if (id) ids.add(id);
    }
  }
  return [...ids];
}

export async function exportWorldPackage(worldName: string): Promise<WorldPackage> {
  const name = String(worldName || "").trim();
  if (!name) throw new Error("先选一个要打包的世界");
  if (!worldNames().includes(name)) throw new Error(`找不到世界书「${name}」`);

  const world = await getJSON<Record<string, unknown>>(`api/worlds/${encodeURIComponent(name)}`);
  const groupCards = (state.groups || []).filter((group) => group?.world_id === name);
  const groups: Array<Record<string, unknown>> = [];
  for (const group of groupCards) {
    if (!group.id) continue;
    try {
      const raw = await getJSON<Record<string, unknown>>(`api/groups/${encodeURIComponent(group.id)}/export`);
      if (raw && typeof raw === "object") groups.push(raw);
    } catch (err: unknown) {
      console.warn("导出群像失败，已跳过", group.id, err);
    }
  }

  const cardsById = new Map<string, { id?: string; name?: string }>();
  for (const card of state.characters || []) cardsById.set(String(card.id || ""), card);
  const characters: WorldCharacterEntry[] = [];
  for (const id of collectMemberIds(name, groups)) {
    const summary = cardsById.get(id);
    if (!summary?.id) continue;
    try {
      const card = await getJSON<Record<string, unknown>>(`api/characters/${encodeURIComponent(id)}/export?format=json`);
      characters.push({ originalId: id, name: String(summary.name || id), card });
    } catch (err: unknown) {
      console.warn("导出角色卡失败，已跳过", id, err);
    }
  }

  const entries = Number((world as { entries?: Record<string, unknown> }).entries ? Object.keys((world as { entries: Record<string, unknown> }).entries).length : 0);
  const payload: WorldPackage = {
    format: WORLD_PACKAGE_FORMAT,
    version: WORLD_PACKAGE_VERSION,
    exportedAt: new Date().toISOString(),
    worldName: name,
    summary: { entries, characters: characters.length, groups: groups.length },
    world,
    characters,
    groups,
  };
  const now = new Date();
  const date = [now.getFullYear(), String(now.getMonth() + 1).padStart(2, "0"), String(now.getDate()).padStart(2, "0")].join("");
  downloadJson(`${safeFileName(name)}-世界包-${date}.json`, payload);
  toast(`世界包已导出：${entries} 条世界书 · ${characters.length} 位角色 · ${groups.length} 个群像`);
  return payload;
}

function parsePackage(text: string): WorldPackage {
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    throw new Error("这不是有效的 JSON 文件");
  }
  if (!raw || typeof raw !== "object") throw new Error("世界包内容为空");
  const data = raw as Partial<WorldPackage>;
  if (data.format !== WORLD_PACKAGE_FORMAT) throw new Error("这不是次元世界包；整库恢复请用「查看本地备份」");
  if (Number(data.version) !== WORLD_PACKAGE_VERSION) throw new Error(`世界包版本不受支持（${String(data.version ?? "未知")}）`);
  if (!data.world || typeof data.world !== "object") throw new Error("世界包里没有世界书");
  const worldEntries = (data.world as { entries?: unknown }).entries;
  if (!worldEntries || typeof worldEntries !== "object") throw new Error("世界包里的世界书没有条目");
  return {
    format: WORLD_PACKAGE_FORMAT,
    version: WORLD_PACKAGE_VERSION,
    exportedAt: String(data.exportedAt || ""),
    worldName: String(data.worldName || "导入世界"),
    summary: {
      entries: Object.keys(worldEntries as Record<string, unknown>).length,
      characters: Array.isArray(data.characters) ? data.characters.length : 0,
      groups: Array.isArray(data.groups) ? data.groups.length : 0,
    },
    world: data.world as Record<string, unknown>,
    characters: Array.isArray(data.characters) ? data.characters : [],
    groups: Array.isArray(data.groups) ? data.groups : [],
  };
}

export async function bindActorToWorld(
  characterId: string,
  name: string,
  worldName: string,
  faction = "",
): Promise<void> {
  let existing: Record<string, unknown> = {};
  try {
    existing = await getJSON<Record<string, unknown>>(`api/actors/${encodeURIComponent(characterId)}`);
  } catch {
    existing = {};
  }
  const body = {
    ...existing,
    id: characterId,
    kind: "character",
    display_name: String(existing.display_name || name || characterId),
    world_id: worldName,
    faction: String(existing.faction || faction || ""),
    auto_speak: existing.auto_speak ?? true,
    memory_policy: existing.memory_policy || {
      allow_global: false,
      allow_character: true,
      allow_group_shared: false,
      allow_group_private: true,
      auto_extract: false,
    },
  };
  await putJSON(`api/actors/${encodeURIComponent(characterId)}`, body);
}

export async function importWorldPackage(text: string): Promise<WorldPackageImportSummary> {
  const pack = parsePackage(text);
  const targetName = uniqueName(pack.worldName || "导入世界", worldNames());
  const createdWorld = await postJSON<{ ok?: boolean; name?: string; entries?: number }>(
    `api/worlds/${encodeURIComponent(targetName)}`,
    pack.world,
  );
  const savedWorld = String(createdWorld?.name || targetName);

  const existingCards = state.characters || [];
  const idMap = new Map<string, string>();
  let createdCharacters = 0;
  let reusedCharacters = 0;
  for (const entry of pack.characters) {
    const originalId = String(entry?.originalId || "").trim();
    const name = String(entry?.name || "").trim();
    if (!entry?.card || typeof entry.card !== "object") continue;
    const existing = existingCards.find((card) => card.id === originalId || (name && card.name === name));
    if (existing?.id) {
      if (originalId) idMap.set(originalId, existing.id);
      if (name) idMap.set(name, existing.id);
      reusedCharacters += 1;
      continue;
    }
    const result = await postJSON<{ count?: number; imported?: Array<{ id?: string; name?: string }> }>(
      "api/characters/import-json",
      entry.card,
    );
    const imported = result?.imported?.[0];
    if (!imported?.id) throw new Error(`角色「${name || originalId}」导入失败`);
    if (originalId) idMap.set(originalId, imported.id);
    if (name) idMap.set(name, imported.id);
    if (imported.name) idMap.set(imported.name, imported.id);
    await bindActorToWorld(imported.id, imported.name || name, savedWorld);
    createdCharacters += 1;
  }

  const usedGroupNames = new Set((state.groups || []).map((group) => String(group?.name || "").trim()).filter(Boolean));
  let groups = 0;
  let skippedGroups = 0;
  for (const rawGroup of pack.groups) {
    if (!rawGroup || typeof rawGroup !== "object") {
      skippedGroups += 1;
      continue;
    }
    const baseGroupName = String(rawGroup.name || "").trim() || `${savedWorld}·导入群像`;
    let groupName = baseGroupName;
    let groupIndex = 2;
    while (usedGroupNames.has(groupName)) {
      groupName = `${baseGroupName}-${groupIndex}`;
      groupIndex += 1;
    }
    const rawMembers = Array.isArray(rawGroup.members) ? rawGroup.members : [];
    const members = rawMembers
      .map((member) => {
        const key = String(member || "").trim();
        const stem = key.replace(/\.(png|json)$/i, "").split("/").pop() || key;
        return idMap.get(key) || idMap.get(stem) || key;
      })
      .filter((member, index, list) => Boolean(member) && list.indexOf(member) === index);
    const body = {
      ...rawGroup,
      id: "",
      name: groupName,
      world_id: savedWorld,
      members,
      chat_id: null,
      chats: [],
    };
    try {
      await postJSON("api/groups/import", body);
      usedGroupNames.add(groupName);
      groups += 1;
    } catch (err: unknown) {
      console.warn("导入群像失败，已跳过", rawGroup.name, err);
      skippedGroups += 1;
    }
  }

  await loadCharacters(false);
  await loadSceneCatalog();
  renderSceneNav();

  return {
    worldName: savedWorld,
    entries: Number(createdWorld?.entries || pack.summary.entries),
    characters: createdCharacters,
    reusedCharacters,
    groups,
    skippedGroups,
  };
}

export async function importWorldPackageFile(file: File): Promise<WorldPackageImportSummary> {
  if (!file) throw new Error("没有选择文件");
  if (file.size > 64 * 1024 * 1024) throw new Error("世界包超过 64MB，先确认文件是否正确");
  let text = "";
  try {
    text = await file.text();
  } catch (err: unknown) {
    throw new Error(`读取文件失败：${errorMessage(err)}`);
  }
  return importWorldPackage(text);
}