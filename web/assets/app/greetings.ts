// 工作台 · 角色开场白列表（纯函数，供会话和角色编辑器共用）。
import type { CharacterCard } from "./types.ts";

export interface Greeting {
  label: string;
  text: string;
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