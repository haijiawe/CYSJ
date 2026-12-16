// 工作台 · 长列表分批显示：默认只渲染前一小段，用户点「显示更多」再追加。
// 同一个列表换了筛选上下文（场景、查询词、角色）时自动回到第一批。
interface PagingEntry {
  context: string;
  limit: number;
}

const pages = new Map<string, PagingEntry>();

export function pageItems<T>(
  key: string,
  context: string,
  items: T[],
  pageSize: number,
  revealIndex = -1,
): { visible: T[]; total: number; more: number } {
  let entry = pages.get(key);
  if (!entry || entry.context !== context) {
    entry = { context, limit: pageSize };
    pages.set(key, entry);
  }
  if (revealIndex >= entry.limit) entry.limit = revealIndex + 1;
  const visible = items.slice(0, entry.limit);
  return {
    visible,
    total: items.length,
    more: Math.max(0, items.length - visible.length),
  };
}

export function expandPage(key: string, step: number): void {
  const entry = pages.get(key);
  if (entry) entry.limit += step;
}

export function resetPage(key: string): void {
  pages.delete(key);
}