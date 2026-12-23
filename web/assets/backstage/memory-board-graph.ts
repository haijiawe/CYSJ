// 后台记忆板 · 关系图 SVG 渲染。
import { escapeHtml } from "./core.ts";
import { graphKindColor } from "./memory-board-format.ts";

const esc = escapeHtml;

export interface MemoryGraphNode {
  id: string;
  label: string;
  kind: string;
  detail?: string;
  importance?: number;
  record_id?: string;
}

export interface MemoryGraphEdge {
  source: string;
  target: string;
  label: string;
  kind: string;
}

export interface MemoryGraphData {
  nodes: MemoryGraphNode[];
  edges: MemoryGraphEdge[];
  counts: Record<string, number>;
}
export function renderMemoryGraph(data: MemoryGraphData) {
  const nodes = data.nodes || [];
  if (nodes.length <= 1) return `<div class="bsx-note">这个作用域还没有足够的记忆画图。</div>`;
  const width = 760;
  const height = 420;
  const centerX = width / 2;
  const centerY = height / 2;
  const records = nodes.filter((node) => node.kind !== "character" && node.kind !== "entity");
  const entities = nodes.filter((node) => node.kind === "entity");
  const recordPos = new Map<string, { x: number; y: number }>();
  records.forEach((node, index) => {
    const angle = (Math.PI * 2 * index) / Math.max(1, records.length) - Math.PI / 2;
    recordPos.set(node.id, {
      x: centerX + Math.cos(angle) * 135,
      y: centerY + Math.sin(angle) * 135,
    });
  });
  const entityPos = new Map<string, { x: number; y: number }>();
  entities.forEach((node, index) => {
    const angle = (Math.PI * 2 * index) / Math.max(1, entities.length) - Math.PI / 2 + 0.18;
    entityPos.set(node.id, {
      x: centerX + Math.cos(angle) * 235,
      y: centerY + Math.sin(angle) * 235,
    });
  });
  const nodePos = (id: string) => id === "root"
    ? { x: centerX, y: centerY }
    : recordPos.get(id) || entityPos.get(id) || { x: centerX, y: centerY };
  const edges = (data.edges || []).map((edge) => {
    const from = nodePos(edge.source);
    const to = nodePos(edge.target);
    const subtle = edge.kind === "subject";
    return `<g><line x1="${from.x}" y1="${from.y}" x2="${to.x}" y2="${to.y}" stroke="${subtle ? "rgba(61,58,52,.22)" : "rgba(61,58,52,.42)"}" stroke-width="${subtle ? 1 : 1.6}"><title>${esc(edge.label)}</title></line></g>`;
  }).join("");
  const nodeSvg = nodes.map((node) => {
    const pos = nodePos(node.id);
    const isCenter = node.id === "root";
    const radius = isCenter ? 34 : node.kind === "entity" ? 20 : 23;
    const fill = graphKindColor(node.kind);
    const text = esc(node.label.length > 12 ? `${node.label.slice(0, 12)}…` : node.label);
    const recordAttr = node.record_id ? ` data-mem-graph-record="${esc(node.record_id)}"` : "";
    return `<g class="bsx-graph-node"${recordAttr} transform="translate(${pos.x} ${pos.y})" style="cursor:${node.record_id ? "pointer" : "default"}">
      <circle r="${radius}" fill="${fill}" opacity="${isCenter ? 0.95 : 0.82}" stroke="rgba(255,255,255,.7)" stroke-width="2"><title>${esc(node.detail || node.label)}</title></circle>
      <text y="${radius + 15}" text-anchor="middle" font-size="${isCenter ? 13 : 11}" fill="#3d3a34">${text}</text>
    </g>`;
  }).join("");
  const counts = ["relationship", "task", "item", "event", "state", "fact"]
    .map((kind) => `${({ relationship: "关系", task: "任务", item: "物品", event: "事件", state: "状态", fact: "事实" } as Record<string, string>)[kind]} ${data.counts[kind] || 0}`)
    .join(" · ");
  return `<div class="bsx-note" style="display:flex;justify-content:space-between;gap:10px;align-items:center"><span>${counts}</span><span class="dim">点节点跳到对应记忆</span></div>
    <div style="overflow:auto;border:1px solid var(--line);border-radius:14px;background:rgba(255,255,255,.35);margin-bottom:12px">
      <svg viewBox="0 0 ${width} ${height}" style="width:100%;min-width:560px;display:block">${edges}${nodeSvg}</svg>
    </div>`;
}
