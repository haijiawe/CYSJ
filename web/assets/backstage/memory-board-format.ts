// 后台记忆板 · 过滤匹配与展示格式化辅助。
import type { MemoryBoardFilter, MemoryScope, MemoryScopeSummary } from "./memory-board.ts";

/// 角色记忆 = 所有带这个 character_id 的作用域（个人、群内成员、会话）；群记忆只看群共享作用域；
/// 世界记忆只看 type=world 且 world_id 等于这本世界书的作用域。
export function scopeMatchesFilter(scope: MemoryScope | null | undefined, filter: MemoryBoardFilter) {
  if (!scope) return false;
  if (filter.characterId) return String(scope.character_id || "") === filter.characterId;
  if (filter.worldId) return scope.type === "world" && String(scope.world_id || "") === filter.worldId;
  if (filter.groupId) return scope.type === "group" && String(scope.group_id || "") === filter.groupId;
  return false;
}

export function memoryQuery(scope: MemoryScope, status: string) {
  const params = new URLSearchParams();
  params.set("scope_type", scope.type);
  for (const key of ["character_id", "chat_id", "group_id", "world_id"]) {
    const value = scope[key];
    if (typeof value === "string" && value) params.set(key, value);
  }
  if (status) params.set("status", status);
  return params.toString();
}

export function memoryStatusLabel(status: string | undefined) {
  return ({ active: "有效", superseded: "已被取代", archived: "已归档" } as Record<string, string>)[status || ""] || status || "有效";
}

export function memoryStampInput(ms: unknown) {
  if (!ms) return "";
  const date = new Date(Number(ms));
  if (Number.isNaN(date.getTime())) return "";
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

export function memoryStampValue(value: unknown) {
  const text = String(value || "").trim();
  if (!text) return null;
  const stamp = Date.parse(text);
  return Number.isFinite(stamp) ? stamp : null;
}

/// 作用域切换条上的短标签：群成员只显示「@ 群名」，不再重复角色名。
export function scopeChipLabel(item: MemoryScopeSummary, single: boolean) {
  const scope = item.scope;
  const count = ` ${item.count ?? 0}`;
  if (scope.type === "character") return `个人${count}`;
  if (scope.type === "group") return `群共享${count}`;
  if (scope.type === "world") return `世界共享${count}`;
  if (scope.type === "chat") return `会话${single && item.label ? ` · ${item.label}` : ""}${count}`;
  if (scope.type === "group_member") {
    const raw = String(item.label || "群像");
    const at = raw.indexOf("@");
    const name = at >= 0 ? raw.slice(at + 1).trim() : raw;
    return `${name}${count}`;
  }
  return `${item.label || scope.type}${count}`;
}

export function graphKindColor(kind: string) {
  return ({
    relationship: "#b85c5c",
    task: "#b08948",
    item: "#5c8b6a",
    event: "#6b6f9e",
    state: "#7b6a9e",
    entity: "#8a7a66",
    character: "#3d3a34",
  } as Record<string, string>)[kind] || "#7d776d";
}