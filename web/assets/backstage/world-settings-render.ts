// 后台世界设定 · 列表、表单、关系行、关系网与详情渲染。
import { empty, field } from "./kit.ts";
import { html, trustedHtml } from "./core.ts";
import { LORE_KINDS } from "../lore-kinds.ts";
import type { CustomField, WorldEntry } from "../app/types.ts";
import { KIND_BASE_FIELDS, KIND_FIELD_HINTS, type EntryBaseField } from "./world-settings-schema.ts";

export interface LoreSelection {
  world: string;
  key: string;
}

export interface LoreState {
  worlds: string[];
  books: Map<string, Record<string, WorldEntry>>;
  profiles: Map<string, Record<string, unknown>>;
  kind: string;
  search: string;
  selection: LoreSelection | null;
  draft: WorldEntry | null;
  draftIsNew: boolean;
  view: "entries" | "graph";
  loading: boolean;
}

export interface WorldSettingsRenderDeps {
  lore: LoreState;
  currentWorld: () => string;
  entriesOf: (world: string) => Array<{ key: string; entry: WorldEntry }>;
  allEntries: () => Array<{ world: string; key: string; entry: WorldEntry }>;
  visibleEntries: () => Array<{ world: string; key: string; entry: WorldEntry }>;
  entryKey: (world: string, key: string) => string;
  kindLabel: (kind: string | undefined) => string;
  esc: (value: unknown) => string;
}

export function createWorldSettingsRender(deps: WorldSettingsRenderDeps) {
  const { lore, currentWorld, entriesOf, allEntries, visibleEntries, entryKey, kindLabel, esc } = deps;
function rowsHtml(): string {
  const rows = visibleEntries();
  if (!rows.length) {
    return empty(
      lore.search || lore.kind ? "没有匹配的设定" : "还没有设定条目",
      "点右侧「新建设定」创建物品、势力、国家、历史事件、规则体系、种族生物、职业技能等条目。",
    );
  }
  const worlds = [...new Set(rows.map((item) => item.world))];
  const grouped = worlds.length > 1 || !currentWorld();
  return worlds
    .map((world) => {
      const items = rows.filter((item) => item.world === world);
      const head = grouped
        ? `<div class="bsx-world-head"><span>${esc(world)}</span><em>${items.length}</em></div>`
        : "";
      return head + items.map((item) => {
        const active =
          lore.selection?.world === item.world && lore.selection?.key === item.key;
        const kind = kindLabel(item.entry.kind);
        const tags = (item.entry.tags || []).slice(0, 2).join(" · ");
        return `
          <button class="bsx-row ${active ? "active" : ""}" type="button" data-lore-world="${esc(item.world)}" data-lore-key="${esc(item.key)}">
            <span class="bsx-avatar">${esc(kind.slice(0, 1))}</span>
            <span class="bsx-row-text"><b>${esc(item.entry.comment || `条目 ${item.key}`)}</b><small>${esc([kind, tags].filter(Boolean).join(" · "))}</small></span>
          </button>`;
      }).join("");
    })
    .join("");
}

function relationTargetOptions(current: WorldEntry, selected: string): string {
  const world = lore.selection?.world || "";
  const entries = entriesOf(world).filter(({ key }) => key !== lore.selection?.key);
  const options = [`<option value="">选择目标…</option>`];
  for (const { key, entry } of entries) {
    const title = entry.comment || key;
    options.push(
      `<option value="${esc(key)}"${key === selected ? " selected" : ""}>${esc(title)}（${esc(kindLabel(entry.kind))}）</option>`,
    );
  }
  if (selected && !entries.some(({ key }) => key === selected)) {
    options.push(`<option value="${esc(selected)}" selected>${esc(selected)}（外部）</option>`);
  }
  return options.join("");
}

function customFieldRowHtml(row: CustomField = { key: "", value: "", note: "" }): string {
  return `
    <div class="bsx-custom-row" data-cf-row>
      <input type="text" data-cf-key value="${esc(row.key || "")}" placeholder="字段名，如 领袖 / 代价" aria-label="自定义字段名" autocomplete="off" />
      <input type="text" data-cf-value value="${esc(row.value || "")}" placeholder="内容" aria-label="自定义字段内容" autocomplete="off" />
      <input type="text" data-cf-note value="${esc(row.note || "")}" placeholder="备注（可选）" aria-label="自定义字段备注" autocomplete="off" />
      <button class="bsx-btn danger" type="button" data-act="lore-cf-remove">删除</button>
    </div>`;
}

function baseFieldsFor(kind: string | undefined): EntryBaseField[] {
  return KIND_BASE_FIELDS[kind || "other"] || KIND_BASE_FIELDS.other;
}

function baseFieldInputHtml(def: EntryBaseField, row: CustomField | undefined): string {
  const control = def.long
    ? `<textarea rows="2" data-cf-value placeholder="${esc(def.placeholder || "")}">${esc(row?.value || "")}</textarea>`
    : `<input type="text" data-cf-value value="${esc(row?.value || "")}" placeholder="${esc(def.placeholder || "")}" autocomplete="off" />`;
  const badge = `<span class="bsx-mut-badge ${def.mutable ? "mutable" : "fixed"}" title="${def.mutable ? "可随剧情推进更新" : "核心设定，通常不随剧情改写"}">${def.mutable ? "可变" : "固定"}</span>`;
  return `<div class="bsx-field" data-cf-row data-base-field="1">
    <label>${esc(def.label)} ${badge}</label>
    <input type="hidden" data-cf-key value="${esc(def.key)}" />
    <input type="hidden" data-cf-note value="${esc(row?.note || "")}" />
    ${control}
  </div>`;
}

function baseFieldsHtml(kind: string | undefined, rows: CustomField[]): string {
  const byKey = new Map(rows.filter((row) => row.key).map((row) => [row.key, row]));
  const defs = baseFieldsFor(kind);
  const core = defs.filter((def) => !def.optional);
  const optional = defs.filter((def) => def.optional);
  const coreHtml = `<div class="bsx-grid bsx-core-fields">${core.map((def) => baseFieldInputHtml(def, byKey.get(def.key))).join("")}</div>`;
  if (!optional.length) return coreHtml;
  const filled = optional.some((def) => {
    const row = byKey.get(def.key);
    return Boolean(row && (row.value || row.note));
  });
  const optionalHtml = `<details class="bsx-more"${filled ? " open" : ""}>
    <summary>题材常用字段（可选，按需填写）</summary>
    <div class="bsx-grid bsx-optional-fields">${optional.map((def) => baseFieldInputHtml(def, byKey.get(def.key))).join("")}</div>
  </details>`;
  return `${coreHtml}${optionalHtml}`;
}

function extrasFor(entry: WorldEntry): CustomField[] {
  const fixed = new Set(baseFieldsFor(entry.kind).map((item) => item.key));
  return (entry.custom_fields || []).filter((row) => !row.key || !fixed.has(row.key));
}

function extraRowsHtml(rows: CustomField[]): string {
  return rows.length
    ? rows.map((row) => customFieldRowHtml(row)).join("")
    : `<p class="bsx-custom-empty">没有额外自定义字段。需要题材专属信息时可继续添加，不影响上面的分类基础字段。</p>`;
}

function readCustomFields(root: ParentNode): CustomField[] {
  return Array.from(root.querySelectorAll<HTMLElement>("[data-cf-row]"))
    .map((row) => ({
      key: (row.querySelector<HTMLInputElement>("[data-cf-key]")?.value ?? "").trim(),
      value: (row.querySelector<HTMLInputElement | HTMLTextAreaElement>("[data-cf-value]")?.value ?? "").trim(),
      note: (row.querySelector<HTMLInputElement>("[data-cf-note]")?.value ?? "").trim(),
    }))
    .filter((row) => row.key || row.value || row.note);
}

function renderKindFields(panel: HTMLElement, kind: string) {
  const form = panel.querySelector<HTMLFormElement>('form[data-form="lore"]');
  if (!form) return;
  const rows = readCustomFields(form).filter((row) => (row.key && (row.value || row.note)) || (!row.key && row.value));
  const baseHost = form.querySelector<HTMLElement>('[data-role="lore-base-fields"]');
  const extraHost = form.querySelector<HTMLElement>('[data-role="lore-extra-fields"]');
  const baseKeys = new Set(baseFieldsFor(kind).map((item) => item.key));
  if (baseHost) baseHost.innerHTML = trustedHtml(baseFieldsHtml(kind, rows));
  if (extraHost) extraHost.innerHTML = trustedHtml(extraRowsHtml(rows.filter((row) => !row.key || !baseKeys.has(row.key))));
  const hint = panel.querySelector<HTMLElement>('[data-role="lore-kind-hint"]');
  if (hint) hint.textContent = KIND_FIELD_HINTS[kind] || KIND_FIELD_HINTS.other;
}

function relationRowsHtml(entry: WorldEntry): string {
  const relations = entry.relations || [];
  if (!relations.length) {
    return `<p class="bsx-note">还没有关系。添加后会进入右侧关系网，并随条目一起保存在世界书 JSON 里。</p>`;
  }
  return relations
    .map((rel, index) => `
      <div class="bsx-rel-row" data-rel-index="${index}">
        <select data-rel-field="target" aria-label="关系目标">${relationTargetOptions(entry, rel.target || "")}</select>
        <input type="text" data-rel-field="label" value="${esc(rel.label || "")}" placeholder="关系，例如 属于 / 敌对 / 位于">
        <input type="text" data-rel-field="note" value="${esc(rel.note || "")}" placeholder="备注（可选）">
        <button class="bsx-btn danger" type="button" data-lore-rel-remove="${index}">删除</button>
      </div>`)
    .join("");
}

function entryFormHtml(entry: WorldEntry): string {
  const isNew = lore.draftIsNew;
  const selectedWorld = lore.selection?.world || "";
  return `
    <form class="bsx-form" data-form="lore" autocomplete="off">
      <div class="bsx-detail-head">
        <div>
          <h3>${esc(entry.comment || "未命名设定")}</h3>
          <span class="sub">${esc(isNew ? `新建于 ${selectedWorld}` : `${selectedWorld} · 条目 ${lore.selection?.key || ""}`)}</span>
        </div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="lore-new">新建</button>
          ${isNew ? "" : '<button class="bsx-btn danger" type="button" data-act="lore-delete">删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <p class="bsx-note">设定与普通世界书条目共用一份数据：触发词命中或常驻开启时照常进入提示词；分类、标签和关系只用于后台整理，不额外占提示词预算。</p>
      <div class="bsx-grid">
        ${field("名称", "lore-comment", entry.comment || "")}
        <div class="bsx-field">
          <label for="bsx-lore-kind">分类</label>
          <select id="bsx-lore-kind" data-lore-field="kind">
            ${LORE_KINDS.map((item) => `<option value="${esc(item.key)}"${(entry.kind || "") === item.key ? " selected" : ""}>${esc(item.key ? item.label : "未分类")}</option>`).join("")}
          </select>
        </div>
      </div>
      <div class="bsx-grid">
        ${field("标签（逗号分隔，仅后台筛选）", "lore-tags", (entry.tags || []).join(", "))}
        ${field("触发词 / 别名（逗号分隔）", "lore-keys", (entry.key || []).join(", "))}
      </div>
      ${field("短摘要（目录与配置用，可为空）", "lore-summary", entry.summary || "", { textarea: true, rows: 2, placeholder: "一两句话说明这是什么、为什么重要" })}
      ${field("设定正文", "lore-content", entry.content || "", { textarea: true, rows: 10 })}
      <div class="bsx-lore-block">
        <div class="bsx-detail-head" style="margin-bottom:8px">
          <div><h3 style="font-size:15px">通用基础字段</h3><span class="sub" data-role="lore-kind-hint">${esc(KIND_FIELD_HINTS[entry.kind || "other"] || KIND_FIELD_HINTS.other)}</span></div>
          <div class="bsx-actions">
            <button class="bsx-btn" type="button" data-act="lore-cf-add">添加自定义字段</button>
          </div>
        </div>
        <p class="bsx-note">字段分为「固定」和「可变」：固定是对象的核心身份设定，通常不随剧情改写；可变是当前状态，可随剧情推进更新，更新时优先改变可字段，避免覆盖核心事实。</p>
        <div data-role="lore-base-fields">${baseFieldsHtml(entry.kind, entry.custom_fields || [])}</div>
      </div>
      <div class="bsx-lore-block">
        <div class="bsx-detail-head" style="margin-bottom:8px">
          <div><h3 style="font-size:15px">自定义字段</h3><span class="sub">先填完上面的通用基础字段，再用这里放题材专属信息；保存后统一进 custom_fields。</span></div>
        </div>
        <div class="bsx-custom-rows" data-role="lore-extra-fields">${extraRowsHtml(extrasFor(entry))}</div>
      </div>
      <div class="bsx-inline-checks">
        <label class="bsx-check"><input type="checkbox" data-lore-field="constant"${entry.constant ? " checked" : ""}> <span>常驻注入（不靠触发词，每轮都带）</span></label>
        <label class="bsx-check"><input type="checkbox" data-lore-field="disable"${entry.disable ? " checked" : ""}> <span>停用（保留文本，不进入提示词）</span></label>
      </div>
      <div class="bsx-lore-block">
        <div class="bsx-detail-head" style="margin-bottom:8px">
          <div><h3 style="font-size:15px">关系</h3><span class="sub">把势力、国家、人物、物品之间的关联写清楚；关系网会汇总展示。</span></div>
          <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="lore-rel-add">添加关系</button></div>
        </div>
        <div data-role="lore-relations">${relationRowsHtml(entry)}</div>
      </div>
    </form>`;
}

function graphHtml(): string {
  const scopeWorld = currentWorld();
  const entries = allEntries().filter((item) => !scopeWorld || item.world === scopeWorld);
  const byKey = new Map<string, { world: string; key: string; entry: WorldEntry }>();
  const byName = new Map<string, { world: string; key: string; entry: WorldEntry }>();
  for (const item of entries) {
    byKey.set(entryKey(item.world, item.key), item);
    byName.set(`${item.world}:${item.entry.comment || ""}`, item);
  }
  const edges: Array<{ from: string; fromLabel: string; to: string; toLabel: string; label: string }> = [];
  for (const item of entries) {
    for (const rel of item.entry.relations || []) {
      if (!rel.target) continue;
      const target =
        byKey.get(entryKey(item.world, rel.target)) ||
        byName.get(`${item.world}:${rel.target}`) ||
        null;
      const toId = target ? entryKey(target.world, target.key) : `external:${item.world}:${rel.target}`;
      edges.push({
        from: entryKey(item.world, item.key),
        fromLabel: item.entry.comment || item.key,
        to: toId,
        toLabel: target?.entry.comment || rel.target,
        label: rel.label || "关联",
      });
    }
  }
  if (!edges.length) {
    return `${graphHeader()}
      <div class="bsx-detail-head"><div><h3>关系网</h3><span class="sub">还没有任何关系</span></div></div>
      <p class="bsx-note">在任意设定条目的「关系」里添加目标与关系名，这里会自动生成关系网。</p>`;
  }
  const nodes = new Map<string, string>();
  for (const edge of edges) {
    if (!nodes.has(edge.from)) nodes.set(edge.from, edge.fromLabel);
    if (!nodes.has(edge.to)) nodes.set(edge.to, edge.toLabel);
  }
  const nodeList = [...nodes.entries()];
  const width = 820;
  const height = 460;
  const cx = width / 2;
  const cy = height / 2;
  const radius = Math.min(width, height) / 2 - 70;
  const positions = new Map<string, { x: number; y: number }>();
  nodeList.forEach(([id], index) => {
    const angle = (Math.PI * 2 * index) / Math.max(nodeList.length, 1) - Math.PI / 2;
    positions.set(id, {
      x: cx + Math.cos(angle) * radius,
      y: cy + Math.sin(angle) * radius,
    });
  });
  const lines = edges
    .map((edge) => {
      const a = positions.get(edge.from);
      const b = positions.get(edge.to);
      if (!a || !b) return "";
      const mx = (a.x + b.x) / 2;
      const my = (a.y + b.y) / 2;
      return `<line x1="${a.x.toFixed(1)}" y1="${a.y.toFixed(1)}" x2="${b.x.toFixed(1)}" y2="${b.y.toFixed(1)}"></line>
        <text class="lore-edge-label" x="${mx.toFixed(1)}" y="${my.toFixed(1)}">${esc(edge.label)}</text>`;
    })
    .join("");
  const circles = nodeList
    .map(([id, label]) => {
      const pos = positions.get(id);
      if (!pos) return "";
      const world = id.startsWith("external:") ? "" : id.split("\u0000")[0];
      const key = id.startsWith("external:") ? "" : id.split("\u0000")[1] || "";
      const clickable = key ? ` data-graph-world="${esc(world)}" data-graph-key="${esc(key)}"` : "";
      const short = label.length > 8 ? `${label.slice(0, 7)}…` : label;
      return `<g class="lore-node${key ? "" : " external"}"${clickable}>
        <circle cx="${pos.x.toFixed(1)}" cy="${pos.y.toFixed(1)}" r="${key ? 7 : 5}"></circle>
        <text x="${pos.x.toFixed(1)}" y="${(pos.y + 21).toFixed(1)}">${esc(short)}</text>
      </g>`;
    })
    .join("");
  return `${graphHeader()}
    <div class="bsx-detail-head">
      <div><h3>关系网</h3><span class="sub">${nodeList.length} 个节点 · ${edges.length} 条关系${scopeWorld ? ` · ${scopeWorld}` : " · 全部世界"}</span></div>
    </div>
    <div class="lore-graph-wrap">
      <svg class="lore-graph" viewBox="0 0 ${width} ${height}" role="img" aria-label="设定关系网">
        ${lines}${circles}
      </svg>
    </div>
    <p class="bsx-note">点击节点可回到对应条目；外部节点表示目标不是当前分类库里的条目。</p>`;
}

function graphHeader(): string {
  return `<div class="bsx-tabs" role="tablist" aria-label="设定视图">
    <button class="bsx-tab" type="button" role="tab" aria-selected="false" data-lore-view="entries">条目</button>
    <button class="bsx-tab active" type="button" role="tab" aria-selected="true" data-lore-view="graph">关系网</button>
  </div>`;
}

function detailHtml(): string {
  if (lore.view === "graph") return graphHtml();
  const viewTabs = `<div class="bsx-tabs" role="tablist" aria-label="设定视图">
    <button class="bsx-tab active" type="button" role="tab" aria-selected="true" data-lore-view="entries">条目</button>
    <button class="bsx-tab" type="button" role="tab" aria-selected="false" data-lore-view="graph">关系网</button>
  </div>`;
  if (!lore.worlds.length) {
    return `${viewTabs}${empty("还没有世界书", "先在「世界书」里新建一个世界，再回来添加物品、势力、国家等设定。")}`;
  }
  if (lore.draft) return viewTabs + entryFormHtml(lore.draft);
  const scopeWorld = currentWorld() || lore.worlds[0];
  return `${viewTabs}
    <div class="bsx-detail-head">
      <div><h3>设定库</h3><span class="sub">当前世界：${esc(scopeWorld)} · 物品 / 势力 / 国家 / 地点 / 历史 / 规则 / 种族 / 职业 / 关系</span></div>
      <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="lore-new">新建设定</button></div>
    </div>
    <p class="bsx-note">选择左侧条目编辑；新建会写进当前世界的世界书，和世界书条目共用数据。</p>`;
}



  return { rowsHtml, detailHtml, relationRowsHtml, customFieldRowHtml, readCustomFields, renderKindFields };
}