// 后台世界作用域：世界 = 一个项目文件夹，角色 / 群像 / 场景都挂在它下面。
import { escapeHtml } from "./core.ts";
import { getJSON } from "./core.ts";

const esc = escapeHtml;
const KEY = "cysj.admin.world";
export const SCOPE_EVENT = "admin-scope-change";

/// 当前作用域世界，空字符串表示「全部世界」。
export const scope = { world: readStored() };

function readStored(): string {
  try {
    return localStorage.getItem(KEY) || "";
  } catch {
    return "";
  }
}

export function currentWorld(): string {
  return scope.world;
}

export function setWorld(name: string) {
  scope.world = name || "";
  try {
    localStorage.setItem(KEY, scope.world);
  } catch {
    /* 隐私模式下不持久化，只影响本次 */
  }
  window.dispatchEvent(new CustomEvent(SCOPE_EVENT));
}

/// 该记录是否落在当前世界里；没选世界时全部通过。
export function inWorld(world?: string): boolean {
  return !scope.world || (world || "") === scope.world;
}

let worldNames: string[] = [];

export async function loadWorldNames(): Promise<string[]> {
  if (worldNames.length) return worldNames;
  const list = await getJSON<Array<{ name?: string }>>("api/worlds");
  worldNames = (Array.isArray(list) ? list : []).map((item) => String(item.name || "")).filter(Boolean);
  return worldNames;
}

/// 世界下位的东西：kind:owner → world。空串表示记录存在但没绑世界；不在表里表示记录已不存在。
const ownerWorlds: Record<string, string> = {};
let ownerWorldsLoaded = false;

export async function loadOwnerWorlds(): Promise<void> {
  if (ownerWorldsLoaded) return;
  ownerWorldsLoaded = true;
  const [actors, groups] = await Promise.all([
    getJSON<Array<{ id?: string; world_id?: string }>>("api/actors").catch(() => []),
    getJSON<Array<{ id?: string; world_id?: string }>>("api/groups").catch(() => []),
  ]);
  for (const actor of Array.isArray(actors) ? actors : []) {
    if (actor?.id) ownerWorlds[`character:${actor.id}`] = actor.world_id || "";
  }
  for (const group of Array.isArray(groups) ? groups : []) {
    if (group?.id) ownerWorlds[`group:${group.id}`] = group.world_id || "";
  }
}

export function ownerWorld(kind: string, owner: string): string {
  return ownerWorlds[`${kind}:${owner}`] || "";
}

/// 这个群像 / 角色是否还存在（用于过滤已删除群像留下的孤儿记忆作用域）。
export function ownerExists(kind: string, owner: string): boolean {
  return Object.prototype.hasOwnProperty.call(ownerWorlds, `${kind}:${owner}`);
}

export function worldHead(world: string, count: number): string {
  return `<div class="bsx-world-head"><span>${esc(world || "未归属世界")}</span><em>${count}</em></div>`;
}

/// 列表按世界分组渲染；选了世界时只出这一组，不显示分组头。
export function rowsByWorld<T>(
  list: T[],
  worldOf: (item: T) => string,
  rowOf: (item: T) => string,
): string {
  const visible = list.filter((item) => inWorld(worldOf(item)));
  if (!visible.length) return "";
  if (scope.world) return visible.map(rowOf).join("");
  const buckets = new Map<string, T[]>();
  for (const item of visible) {
    const world = worldOf(item) || "未归属世界";
    const bucket = buckets.get(world);
    if (bucket) bucket.push(item);
    else buckets.set(world, [item]);
  }
  return [...buckets.entries()]
    .sort((a, b) => b[1].length - a[1].length || a[0].localeCompare(b[0], "zh"))
    .map(([world, items]) => worldHead(world, items.length) + items.map(rowOf).join(""))
    .join("");
}

/// 在导航里渲染世界选择器。
export function renderWorldScope(host: HTMLElement, names: string[]) {
  const options = [`<option value="">全部世界</option>`]
    .concat(names.map((name) => `<option value="${esc(name)}">${esc(name)}</option>`))
    .join("");
  host.innerHTML = `
    <label class="bs-scope-field">
      <span>当前世界</span>
      <select id="bsWorldScopeSelect" aria-label="选择后台作用域世界">${options}</select>
    </label>`;
  const select = host.querySelector<HTMLSelectElement>("#bsWorldScopeSelect");
  if (select) {
    if (names.includes(scope.world)) select.value = scope.world;
    else if (scope.world) setWorld("");
    select.addEventListener("change", () => setWorld(select.value));
  }
}