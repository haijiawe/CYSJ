// 后台记忆板：记忆跟着所属对象走，不单独占一个后台分区。
// - 角色详情里的「记忆」：character / group_member / chat 作用域都带 character_id，归到角色名下；
// - 群像详情里的「群记忆」：type=group 的共享作用域，带 group_id，归到群像名下。
// 作用域隔离、有效期、归档不物理删除这些规则由后端管，这里只做查看 / 编辑 / 归档 / 隐私删除。
import { escapeHtml, getJSON, html, postJSON, putJSON, toast, trustedHtml } from "./core.ts";
import { askConfirm } from "../dialog-overlay.ts";
import { errorMessage } from "../shared.ts";
import { empty, errorBox, field, firstChar, formatStamp } from "./kit.ts";

const esc = escapeHtml;

export interface MemoryScope {
  type: string;
  character_id?: string;
  chat_id?: string;
  group_id?: string;
  world_id?: string;
  [key: string]: unknown;
}

export interface MemoryScopeSummary {
  label?: string;
  owner?: string;
  count?: number;
  scope: MemoryScope;
  [key: string]: unknown;
}

interface MemoryAuditEntry {
  action?: string;
  actor?: string;
  at_ms?: number;
  note?: string;
  [key: string]: unknown;
}

interface MemoryRecord {
  id: string;
  scope?: MemoryScope;
  kind?: string;
  status?: string;
  subject?: string | null;
  text?: string;
  importance?: number;
  confidence?: number;
  visibility?: string;
  visible_to?: string[];
  tags?: string[];
  supersedes?: string[];
  in_world_time?: string | null;
  valid_from_ms?: number | null;
  valid_to_ms?: number | null;
  source?: Record<string, unknown>;
  created_at_ms?: number;
  updated_at_ms?: number;
  audit?: MemoryAuditEntry[];
  [key: string]: unknown;
}

interface MemoryGraphNode {
  id: string;
  label: string;
  kind: string;
  detail?: string;
  importance?: number;
  record_id?: string;
}

interface MemoryGraphEdge {
  source: string;
  target: string;
  label: string;
  kind: string;
}

interface MemoryGraphData {
  nodes: MemoryGraphNode[];
  edges: MemoryGraphEdge[];
  counts: Record<string, number>;
}

export interface MemoryBoardFilter {
  characterId?: string;
  groupId?: string;
  worldId?: string;
  title?: string;
}

interface BoardState {
  scopeKey: string;
  status: string;
  records: MemoryRecord[];
  record: MemoryRecord | null;
  isNew: boolean;
  graph: MemoryGraphData | null;
  showGraph: boolean;
  loadedFor: string;
}

const overview: { scopes: MemoryScopeSummary[] | null; groupIds: Set<string> | null } = {
  scopes: null,
  groupIds: null,
};
const boards = new Map<string, BoardState>();

function boardState(key: string): BoardState {
  let state = boards.get(key);
  if (!state) {
    state = { scopeKey: "", status: "", records: [], record: null, isNew: false, graph: null, showGraph: false, loadedFor: "" };
    boards.set(key, state);
  }
  return state;
}

function boardKey(filter: MemoryBoardFilter) {
  if (filter.characterId) return `character:${filter.characterId}`;
  if (filter.worldId) return `world:${filter.worldId}`;
  return `group:${filter.groupId || ""}`;
}

/// 角色记忆 = 所有带这个 character_id 的作用域（个人、群内成员、会话）；群记忆只看群共享作用域；
/// 世界记忆只看 type=world 且 world_id 等于这本世界书的作用域。
export function scopeMatchesFilter(scope: MemoryScope | null | undefined, filter: MemoryBoardFilter) {
  if (!scope) return false;
  if (filter.characterId) return String(scope.character_id || "") === filter.characterId;
  if (filter.worldId) return scope.type === "world" && String(scope.world_id || "") === filter.worldId;
  if (filter.groupId) return scope.type === "group" && String(scope.group_id || "") === filter.groupId;
  return false;
}

async function fetchOverview(force = false) {
  if (overview.scopes && !force) return;
  const [data, groups] = await Promise.all([
    getJSON<{ scopes?: MemoryScopeSummary[] }>("api/memory/overview?all=true"),
    getJSON<Array<{ id: string }>>("api/groups").catch(() => null),
  ]);
  overview.scopes = data.scopes || [];
  overview.groupIds = groups ? new Set(groups.map((item) => item.id)) : null;
}

function visibleScopes(filter: MemoryBoardFilter) {
  const typeRank: Record<string, number> = { character: 0, chat: 1, group_member: 2, group: 0, world: 0 };
  return (overview.scopes || [])
    .filter((item) => {
      if (!scopeMatchesFilter(item.scope, filter)) return false;
      // 群像被删掉后，成员作用域不再出现
      if (item.scope.type === "group_member" && overview.groupIds && item.scope.group_id && !overview.groupIds.has(String(item.scope.group_id))) return false;
      return true;
    })
    .sort((a, b) => (typeRank[a.scope.type] ?? 9) - (typeRank[b.scope.type] ?? 9));
}

function memoryQuery(scope: MemoryScope, status: string) {
  const params = new URLSearchParams();
  params.set("scope_type", scope.type);
  for (const key of ["character_id", "chat_id", "group_id", "world_id"]) {
    const value = scope[key];
    if (typeof value === "string" && value) params.set(key, value);
  }
  if (status) params.set("status", status);
  return params.toString();
}

function memoryStatusLabel(status: string | undefined) {
  return ({ active: "有效", superseded: "已被取代", archived: "已归档" } as Record<string, string>)[status || ""] || status || "有效";
}

function memoryStampInput(ms: unknown) {
  if (!ms) return "";
  const date = new Date(Number(ms));
  if (Number.isNaN(date.getTime())) return "";
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function memoryStampValue(value: unknown) {
  const text = String(value || "").trim();
  if (!text) return null;
  const stamp = Date.parse(text);
  return Number.isFinite(stamp) ? stamp : null;
}

function currentScopeItem(state: BoardState, visible: MemoryScopeSummary[]) {
  return visible.find((item) => JSON.stringify(item.scope) === state.scopeKey) || null;
}

/// 作用域切换条上的短标签：群成员只显示「@ 群名」，不再重复角色名。
function scopeChipLabel(item: MemoryScopeSummary, single: boolean) {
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

function graphKindColor(kind: string) {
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

function renderMemoryGraph(data: MemoryGraphData) {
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

function memoryForm(record: MemoryRecord, isNew: boolean, scope: MemoryScope | null) {
  const kinds = ["fact", "event", "relationship", "promise", "preference", "secret", "world_state", "summary"];
  const statuses: Array<[string, string]> = [["active", "有效"], ["superseded", "已被取代"], ["archived", "已归档"]];
  const audit = (record.audit || []).slice(-6).reverse();
  return `
    <form class="bsx-form" data-form="memory" autocomplete="off" style="margin-top:12px;padding-top:12px;border-top:1px dashed var(--line)">
      <div class="bsx-detail-head">
        <div><h3>${esc(isNew ? "新增记忆" : "编辑记忆")}</h3><span class="sub">${esc(record.id || "尚未保存")}</span></div>
        <div class="bsx-actions">
          ${isNew ? "" : `<button class="bsx-btn" type="button" data-act="mem-archive">${record.status === "archived" ? "恢复" : "归档"}</button>`}
          ${isNew ? "" : `<button class="bsx-btn danger" type="button" data-act="mem-purge">隐私删除</button>`}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-grid">
        <div class="bsx-field"><label for="bsx-memory-kind">类型</label><select id="bsx-memory-kind" name="kind">${kinds.map((kind) => `<option value="${kind}" ${record.kind === kind ? "selected" : ""}>${kind}</option>`).join("")}</select></div>
        <div class="bsx-field"><label for="bsx-memory-status">状态</label><select id="bsx-memory-status" name="status">${statuses.map(([value, label]) => `<option value="${value}" ${(record.status || "active") === value ? "selected" : ""}>${label}</option>`).join("")}</select></div>
        ${field("主体", "subject", record.subject || "")}
        ${field("重要度 0-100", "importance", record.importance ?? 50, { type: "number" })}
        ${field("可信度 0-1", "confidence", record.confidence ?? 0.8, { type: "number" })}
        ${field("生效开始", "valid_from_ms", memoryStampInput(record.valid_from_ms), { type: "datetime-local" })}
        ${field("生效结束", "valid_to_ms", memoryStampInput(record.valid_to_ms), { type: "datetime-local" })}
        <div class="bsx-field"><label for="bsx-memory-visibility">可见性</label><select id="bsx-memory-visibility" name="visibility">${[
          ["shared", "shared · 作用域内公开"],
          ["private", "private · 指定角色"],
          ["faction", "faction · 指定阵营/角色"],
          ["character_only", "character_only · 仅所属角色"],
        ].map(([value, label]) => `<option value="${value}" ${(record.visibility || "shared") === value ? "selected" : ""}>${label}</option>`).join("")}</select></div>
        ${field("可见角色/阵营（逗号分隔）", "visible_to", (record.visible_to || []).join(", "), { placeholder: "lyra, night-watch" })}
      </div>
      ${field("正文", "text", record.text || "", { textarea: true, rows: 5 })}
      ${field("标签（逗号分隔）", "tags", (record.tags || []).join(", "))}
      ${field("覆盖的旧记忆 id（逗号分隔）", "supersedes", (record.supersedes || []).join(", "))}
      ${field("来源 source（JSON，可修正）", "source", JSON.stringify(record.source || {}, null, 2), { textarea: true, rows: 4 })}
      <p class="bsx-note">所属作用域 ${esc(scope ? `${scope.type}${scope.group_id ? ` · 群 ${scope.group_id}` : ""}` : "—")}。有效期留空表示永久有效；归档记录保留审计但不再召回。</p>
      <p class="bsx-note">现实时钟 created_at ${esc(formatStamp(record.created_at_ms))} · updated_at ${esc(formatStamp(record.updated_at_ms))}。</p>
      ${audit.length ? `<div class="bsx-note"><b>最近审计</b>${audit.map((entry) => `<div>${esc(entry.action)} · ${esc(entry.actor || "system")} · ${esc(formatStamp(entry.at_ms))}${entry.note ? ` · ${esc(entry.note)}` : ""}</div>`).join("")}</div>` : ""}
    </form>`;
}

function pickDefaultScope(state: BoardState, visible: MemoryScopeSummary[]) {
  if (state.scopeKey && visible.some((item) => JSON.stringify(item.scope) === state.scopeKey)) return;
  const preferred = visible.find((item) => Number(item.count || 0) > 0) || visible[0];
  state.scopeKey = preferred ? JSON.stringify(preferred.scope) : "";
  state.record = null;
  state.isNew = false;
  state.graph = null;
  state.showGraph = false;
}

function render(host: HTMLElement, filter: MemoryBoardFilter, state: BoardState, visible: MemoryScopeSummary[]) {
  if (!visible.length) {
    host.innerHTML = trustedHtml(empty(
      filter.characterId ? "这个角色还没有记忆作用域" : filter.worldId ? "这本世界书还没有世界记忆作用域" : "这个群像还没有群记忆",
      "先在舞台里聊几句，长期记忆会按作用域沉淀在这里。",
    ));
    return;
  }
  const scopeItem = currentScopeItem(state, visible);
  const scope = scopeItem?.scope || null;
  const single = visible.length === 1;
  const chips = single ? html`` : html`
    <div class="bsx-chips" role="tablist" aria-label="记忆作用域">
      ${visible.map((item) => html`
        <button class="bsx-chip ${JSON.stringify(item.scope) === state.scopeKey ? "active" : ""}" type="button" role="tab" aria-selected="${JSON.stringify(item.scope) === state.scopeKey ? "true" : "false"}" data-mem-scope="${JSON.stringify(item.scope)}">${scopeChipLabel(item, single)}</button>`)}
    </div>`;
  const records = state.records || [];
  const statusOptions: Array<[string, string]> = [["", "全部状态"], ["active", "有效"], ["superseded", "已被取代"], ["archived", "已归档"]];
  const recordCards = records.length
    ? html`${records.map((item) => html`
      <button class="bsx-card ${state.record?.id === item.id ? "active" : ""}" type="button" data-mem-record="${item.id}" style="text-align:left;width:100%;cursor:pointer">
        <header><b>${item.kind || "fact"}</b><span>${String(item.importance ?? 0)} 重要度 · ${memoryStatusLabel(item.status)}</span></header>
        <p>${item.text || ""}</p>
        <div class="meta">${(item.tags || []).map((tag) => html`<span class="bsx-tag">${tag}</span>`)}${item.audit?.length ? html`<span class="bsx-tag">审计 ${item.audit.length}</span>` : ""}</div>
      </button>`)}`
    : trustedHtml(empty("这个作用域还没有记忆", "聊过几句后，长期记忆会沉淀在这里，可检查、编辑或删除。"));
  const form = state.record
    ? trustedHtml(memoryForm(state.record, state.isNew, scope))
    : html`<p class="bsx-note">选择一条记忆进行编辑，或新增一条。</p>`;
  const heading = filter.characterId
    ? `记忆${filter.title ? ` · ${filter.title}` : ""}`
    : filter.worldId
      ? `世界记忆${filter.title ? ` · ${filter.title}` : ""}`
      : `群记忆${filter.title ? ` · ${filter.title}` : ""}`;
  host.innerHTML = html`
    <div class="bsx-detail-head">
      <div><h3>${heading}</h3><span class="sub">${scopeItem ? `${single ? scopeItem.label || scopeItem.scope.type : scopeChipLabel(scopeItem, false).replace(/\s\d+$/, "")}` : "记忆"} · 按作用域隔离 · 有有效期 · 归档不物理删除</span></div>
      <div class="bsx-actions">
        <select class="bsx-select" data-mem-status aria-label="按状态筛选">${statusOptions.map(([value, label]) => html`<option value="${value}" ${state.status === value ? "selected" : ""}>${label}</option>`)}</select>
        <button class="bsx-btn" type="button" data-act="mem-graph">${state.showGraph ? "收起图谱" : "看图谱"}</button>
        <button class="bsx-btn primary" type="button" data-act="mem-new">新增记忆</button>
      </div>
    </div>
    ${chips}
    ${state.showGraph && state.graph ? trustedHtml(renderMemoryGraph(state.graph)) : ""}
    <div class="bsx-cards">${recordCards}</div>
    ${form}`;
}
async function reload(host: HTMLElement, filter: MemoryBoardFilter, state: BoardState) {
  await fetchOverview(true);
  const visible = visibleScopes(filter);
  pickDefaultScope(state, visible);
  await loadRecords(state, visible);
  render(host, filter, state, visible);
}

async function loadRecords(state: BoardState, visible: MemoryScopeSummary[]) {
  const item = currentScopeItem(state, visible);
  if (!item) {
    state.records = [];
    state.loadedFor = "";
    return;
  }
  const data = await getJSON<{ records?: MemoryRecord[] }>(`api/memory?${memoryQuery(item.scope, state.status)}`);
  state.records = data.records || [];
  state.loadedFor = `${state.scopeKey}|${state.status}`;
}

function bind(host: HTMLElement, filter: MemoryBoardFilter, state: BoardState) {
  if (host.dataset.memBound) return;
  host.dataset.memBound = "1";
  const currentScope = () => {
    try {
      return state.scopeKey ? JSON.parse(state.scopeKey) as MemoryScope : null;
    } catch {
      return null;
    }
  };
  host.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const scopeButton = target.closest<HTMLElement>("[data-mem-scope]");
    if (scopeButton && host.contains(scopeButton)) {
      try {
        state.scopeKey = scopeButton.dataset.memScope || "";
        state.record = null;
        state.isNew = false;
        state.graph = null;
        state.showGraph = false;
        state.loadedFor = "";
        await reload(host, filter, state);
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    const recordButton = target.closest<HTMLElement>("[data-mem-record]");
    if (recordButton && host.contains(recordButton)) {
      state.record = state.records.find((item) => item.id === recordButton.dataset.memRecord) || null;
      state.isNew = false;
      render(host, filter, state, visibleScopes(filter));
      return;
    }
    const graphNode = target.closest<HTMLElement>("[data-mem-graph-record]");
    if (graphNode && host.contains(graphNode)) {
      state.record = state.records.find((item) => item.id === graphNode.dataset.memGraphRecord) || null;
      state.isNew = false;
      if (state.record) render(host, filter, state, visibleScopes(filter));
      return;
    }
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "mem-graph") {
      if (state.showGraph) {
        state.showGraph = false;
        render(host, filter, state, visibleScopes(filter));
        return;
      }
      const scope = currentScope();
      if (!scope) return;
      try {
        state.graph = await getJSON<MemoryGraphData>(`api/memory/graph?${memoryQuery(scope, state.status)}`);
        state.showGraph = true;
        render(host, filter, state, visibleScopes(filter));
      } catch (err) {
        toast(`读取记忆图谱失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "mem-new") {
      const scope = currentScope();
      if (!scope) return;
      state.record = { id: "", scope, kind: "fact", text: "", importance: 50, confidence: 0.8, visibility: "shared", visible_to: [], tags: [] };
      state.isNew = true;
      render(host, filter, state, visibleScopes(filter));
    }
    if (act === "mem-archive" && state.record?.id) {
      const archived = state.record.status !== "archived";
      try {
        const saved = await postJSON<MemoryRecord & { record?: MemoryRecord }>("api/memory/archive", {
          scope: currentScope(),
          id: state.record.id,
          archived,
          reason: archived ? "后台手动归档" : "后台手动恢复",
        });
        state.record = saved.record || saved;
        await reload(host, filter, state);
        toast(archived ? "记忆已归档，不再参与召回" : "记忆已恢复");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
    if (act === "mem-purge" && state.record?.id) {
      if (!(await askConfirm("隐私删除会物理移除这条记忆，并清掉同作用域覆盖链里的 id，不能撤销。继续？", { title: "隐私删除", confirmLabel: "永久删除" }))) return;
      try {
        await postJSON("api/memory/purge", {
          scope: currentScope(),
          id: state.record.id,
          reason: "后台隐私删除",
        });
        state.record = null;
        await reload(host, filter, state);
        toast("记忆已隐私删除");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
  });
  host.addEventListener("change", async (event: Event) => {
    const target = event.target as HTMLInputElement;
    if (!target.matches("[data-mem-status]")) return;
    state.status = String(target.value || "");
    state.record = null;
    state.graph = null;
    state.showGraph = false;
    state.loadedFor = "";
    try {
      await reload(host, filter, state);
    } catch (err) {
      toast(errorMessage(err), true);
    }
  });
  host.addEventListener("submit", async (event: SubmitEvent) => {
    const form = event.target as HTMLFormElement;
    if (form.dataset.form !== "memory") return;
    event.preventDefault();
    const data = new FormData(form);
    let source: Record<string, unknown>;
    try {
      const parsed: unknown = JSON.parse(String(data.get("source") || "{}"));
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
        toast("来源 source 必须是 JSON 对象", true);
        return;
      }
      source = parsed as Record<string, unknown>;
    } catch (err) {
      toast(`来源 source 不是合法 JSON：${errorMessage(err)}`, true);
      return;
    }
    const confidence = Number(data.get("confidence") ?? 0.8);
    const importance = Number(data.get("importance") ?? 50);
    const validFrom = memoryStampValue(data.get("valid_from_ms"));
    const validTo = memoryStampValue(data.get("valid_to_ms"));
    if (validFrom !== null && validTo !== null && validTo <= validFrom) {
      toast("生效结束必须晚于生效开始", true);
      return;
    }
    const scope = currentScope();
    const record: MemoryRecord = {
      ...state.record,
      id: state.record?.id || "",
      scope: scope || undefined,
      kind: String(data.get("kind") || "fact"),
      status: String(data.get("status") || "active"),
      subject: String(data.get("subject") || "").trim() || null,
      text: String(data.get("text") || "").trim(),
      importance: Math.max(0, Math.min(100, Number.isFinite(importance) ? importance : 50)),
      confidence: Math.max(0, Math.min(1, Number.isFinite(confidence) ? confidence : 0.8)),
      visibility: String(data.get("visibility") || "shared"),
      visible_to: String(data.get("visible_to") || "").split(",").map((v) => v.trim()).filter(Boolean),
      tags: String(data.get("tags") || "").split(",").map((v) => v.trim()).filter(Boolean),
      supersedes: String(data.get("supersedes") || "").split(",").map((v) => v.trim()).filter(Boolean),
      valid_from_ms: validFrom,
      valid_to_ms: validTo,
      source,
    };
    try {
      const saved = record.id
        ? await putJSON<MemoryRecord & { record?: MemoryRecord }>(`api/memory/${encodeURIComponent(record.id)}`, record)
        : await postJSON<MemoryRecord & { record?: MemoryRecord }>("api/memory", record);
      state.record = saved.record || saved;
      state.isNew = false;
      await reload(host, filter, state);
      toast("记忆已保存");
    } catch (err) {
      toast(errorMessage(err), true);
    }
  });
}

/// 把一个记忆板挂到 host 里（角色详情的「记忆」页 / 群像详情的「群记忆」页调用）。
export async function mountMemoryBoard(host: HTMLElement, filter: MemoryBoardFilter) {
  const state = boardState(boardKey(filter));
  host.innerHTML = html`<div class="bsx-loading">读取记忆…</div>`;
  try {
    await fetchOverview();
    const visible = visibleScopes(filter);
    pickDefaultScope(state, visible);
    if (state.scopeKey && state.loadedFor !== `${state.scopeKey}|${state.status}`) {
      await loadRecords(state, visible);
    }
    render(host, filter, state, visible);
  } catch (err) {
    host.innerHTML = trustedHtml(errorBox(err));
  }
  bind(host, filter, state);
}