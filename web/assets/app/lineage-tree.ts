// 工作台 · 分支谱系树的纯渲染
//
// 单独成文件是为了能脱离页面验证：这里不碰 DOM、不发请求，输入
// `GET /api/characters/{id}/chat-lineage` 的节点数组，输出一段 HTML。
import { escapeHtml } from "./api.ts";
import { chatLabel } from "./format.ts";

export interface LineageNode {
  chat_id: string;
  branch_name?: string;
  parent?: string | null;
  branch_at?: number | null;
  messages?: number;
  children?: number;
}

/** 把扁平节点排成树并输出 HTML。 */
export function renderLineageHtml(
  nodes: LineageNode[],
  currentChatId: string | null,
  labelOf: (id: string) => string = chatLabel,
): string {
  const items = Array.isArray(nodes) ? nodes : [];
  if (!items.length) return '<div class="lineage-empty">这张卡还没有会话。</div>';
  const byId = new Map<string, LineageNode>();
  for (const node of items) byId.set(node.chat_id, node);
  const kids = new Map<string, LineageNode[]>();
  const roots: LineageNode[] = [];
  for (const node of items) {
    const parent = node.parent && byId.has(node.parent) ? node.parent : "";
    if (!parent) {
      roots.push(node);
      continue;
    }
    const list = kids.get(parent) || [];
    list.push(node);
    kids.set(parent, list);
  }
  // 同一条线分出来的子会话按分叉点先后排，分叉点相同的按 id 稳定排序。
  const sortNodes = (list: LineageNode[]) =>
    list.sort((a, b) => (a.branch_at ?? -1) - (b.branch_at ?? -1) || a.chat_id.localeCompare(b.chat_id));
  sortNodes(roots);
  const level = (list: LineageNode[]): string =>
    list
      .map((node) => {
        const children = sortNodes(kids.get(node.chat_id) || []);
        const name = (node.branch_name || "").trim() || labelOf(node.chat_id);
        const bits: string[] = [];
        if (node.branch_at != null) bits.push(`从第 ${node.branch_at + 1} 条分出`);
        bits.push(`${node.messages ?? 0} 条消息`);
        if (children.length) bits.push(`再分出 ${children.length} 支`);
        const current = node.chat_id === currentChatId;
        const badge = current ? '<span class="lineage-now">当前</span>' : "";
        return `<li class="lineage-node"><button type="button" class="lineage-open" data-lineage-chat="${escapeHtml(node.chat_id)}"${
          current ? ' aria-current="true"' : ""
        }><span class="lineage-name">${escapeHtml(name)}${badge}</span><span class="lineage-meta">${escapeHtml(bits.join(" · "))}</span></button>${
          children.length ? `<ul class="lineage-kids">${level(children)}</ul>` : ""
        }</li>`;
      })
      .join("");
  return `<ul class="lineage-tree">${level(roots)}</ul>`;
}