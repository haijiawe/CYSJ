// 后台「设定」：把世界书里带分类的条目当作世界设定库来管理和浏览。
// 数据仍落在 `data/worlds/<世界>.json` 的 entries 里，因此和世界书提示词激活共用一套数据，
// 不新增第二份存储；这里只提供分类、表单和关系网视图。

import { escapeHtml, getJSON, html, putJSON, toast, trustedHtml } from "./core.ts";
import { empty, field, shell } from "./kit.ts";
import { currentWorld } from "./scope.ts";
import { askConfirm } from "../dialog-overlay.ts";
import { LORE_KINDS, loreKindLabel } from "../lore-kinds.ts";
import type { CustomField, WorldEntry, WorldRecord, WorldRelation } from "../app/types.ts";

const esc = escapeHtml;

/// 每类设定对象的基础字段表。字段值统一存进 `custom_fields` 的 key/value/note，
/// 前端的标签与文案由这里决定；未来配置编辑器沿用同一套 key 即可继续扩展题材专属字段。
interface EntryBaseField {
  key: string;
  label: string;
  placeholder?: string;
  long?: boolean;
  /// 核心字段是所有题材都适用的基础；可选字段是常见题材的扩展项，按需填写。
  optional?: boolean;
  /// 固定字段是对象的核心设定，通常不随剧情改写；可变字段是当前状态，可随剧情推进更新。
  mutable?: boolean;
}

const KIND_BASE_FIELDS: Record<string, EntryBaseField[]> = {
  item: [
    { key: "类别", label: "类型", placeholder: "法宝 / 丹药 / 兵器 / 消耗品" },
    { key: "外观", label: "外观与特征", long: true },
    { key: "效果", label: "用途 / 效果", long: true },
    { key: "来源", label: "来源 / 产地" },
    { key: "持有者", label: "持有者 / 归属", mutable: true },
    { key: "品阶", label: "品阶 / 稀有度", placeholder: "凡品 / 灵品 / 传说", optional: true, mutable: true },
    { key: "代价", label: "代价 / 副作用", long: true, optional: true },
    { key: "规则限制", label: "使用限制", optional: true },
  ],
  faction: [
    { key: "类型", label: "势力类型", placeholder: "宗门 / 公司 / 帮派 / 组织" },
    { key: "领袖", label: "领袖 / 负责人", mutable: true },
    { key: "驻地", label: "驻地 / 总部", mutable: true },
    { key: "立场", label: "立场 / 阵营", mutable: true },
    { key: "目标", label: "核心目标", long: true, mutable: true },
    { key: "成员构成", label: "成员构成", long: true, mutable: true },
    { key: "资源实力", label: "资源 / 实力", long: true, optional: true, mutable: true },
    { key: "敌友关系", label: "盟友 / 敌对", optional: true, mutable: true },
    { key: "加入条件", label: "加入条件 / 规矩", optional: true },
  ],
  nation: [
    { key: "政体", label: "政体 / 统治方式", mutable: true },
    { key: "首都", label: "首都 / 权力中心", mutable: true },
    { key: "领土范围", label: "领土 / 疆域", mutable: true },
    { key: "人口", label: "人口规模", mutable: true },
    { key: "种族构成", label: "种族 / 民族构成", optional: true },
    { key: "信仰", label: "信仰 / 宗教", optional: true },
    { key: "经济资源", label: "经济 / 资源", long: true, optional: true, mutable: true },
    { key: "军力", label: "军事力量", long: true, optional: true, mutable: true },
    { key: "法律禁忌", label: "法律 / 禁忌", long: true, optional: true, mutable: true },
    { key: "外交关系", label: "外交关系", optional: true, mutable: true },
  ],
  location: [
    { key: "类型", label: "地点类型", placeholder: "城市 / 遗迹 / 宗门 / 自然地貌" },
    { key: "上级区域", label: "上级区域 / 归属" },
    { key: "位置交通", label: "位置 / 交通" },
    { key: "地形环境", label: "地形 / 环境", long: true },
    { key: "控制势力", label: "控制势力 / 居民", mutable: true },
    { key: "气候", label: "气候 / 天气", optional: true },
    { key: "危险", label: "危险 / 禁忌", long: true, optional: true, mutable: true },
    { key: "入口规则", label: "入口 / 进入规则", long: true, optional: true },
    { key: "资源", label: "资源 / 常见物产", optional: true, mutable: true },
    { key: "氛围", label: "氛围 / 印象", optional: true, mutable: true },
  ],
  event: [
    { key: "时间", label: "发生时间" },
    { key: "地点", label: "发生地点" },
    { key: "参与者", label: "参与者 / 双方" },
    { key: "起因", label: "起因", long: true },
    { key: "经过", label: "经过", long: true },
    { key: "结果", label: "结果 / 影响", long: true },
    { key: "遗留", label: "遗留问题 / 现状", long: true, optional: true, mutable: true },
    { key: "相关势力", label: "相关势力 / 人物", optional: true },
  ],
  rule: [
    { key: "类别", label: "规则类别", placeholder: "力量体系 / 世界铁律 / 禁忌" },
    { key: "适用范围", label: "适用范围", long: true },
    { key: "触发条件", label: "触发条件", long: true },
    { key: "效果", label: "效果 / 作用", long: true },
    { key: "代价", label: "代价 / 消耗", long: true },
    { key: "例外", label: "例外 / 漏洞", long: true, optional: true },
    { key: "违反后果", label: "违反后果", long: true, optional: true },
    { key: "来源", label: "来源 / 制定者", optional: true },
  ],
  race: [
    { key: "类型", label: "种族 / 生物类型" },
    { key: "外形特征", label: "外形特征", long: true },
    { key: "栖息地", label: "栖息地 / 分布" },
    { key: "优势", label: "能力 / 优势", long: true },
    { key: "弱点", label: "弱点 / 限制", long: true },
    { key: "寿命", label: "寿命 / 生命周期", optional: true },
    { key: "社会结构", label: "社会结构 / 习性", long: true, optional: true },
    { key: "繁衍数量", label: "繁衍 / 数量", optional: true, mutable: true },
    { key: "文化信仰", label: "文化 / 信仰", optional: true },
  ],
  profession: [
    { key: "类型", label: "职业 / 流派类型" },
    { key: "核心能力", label: "核心能力", long: true },
    { key: "入门门槛", label: "入门门槛 / 要求", long: true },
    { key: "成长体系", label: "成长 / 进阶体系", long: true },
    { key: "流派分支", label: "流派 / 分支", optional: true },
    { key: "装备工具", label: "装备 / 工具", optional: true },
    { key: "社会地位", label: "社会地位 / 收入", optional: true },
    { key: "代表人物", label: "代表人物 / 组织", optional: true },
  ],
  relation: [
    { key: "双方", label: "关系双方" },
    { key: "关系类型", label: "关系类型", placeholder: "同盟 / 敌对 / 从属 / 亲缘" },
    { key: "状态", label: "当前状态 / 强度", mutable: true },
    { key: "起因", label: "关系起因", long: true },
    { key: "现状", label: "当前局势", long: true, mutable: true },
    { key: "共同利益", label: "共同利益", long: true, optional: true, mutable: true },
    { key: "矛盾风险", label: "矛盾 / 风险", long: true, optional: true, mutable: true },
    { key: "持续时间", label: "持续时间 / 期限", optional: true, mutable: true },
  ],
  other: [
    { key: "类别", label: "补充类别" },
    { key: "关键信息", label: "关键信息", long: true },
    { key: "备注", label: "补充说明", long: true },
  ],
};

function kindLabel(kind: string | undefined): string {
  return loreKindLabel(kind);
}

interface LoreSelection {
  world: string;
  key: string;
}

interface LoreState {
  worlds: string[];
  books: Map<string, Record<string, WorldEntry>>;
  /// 世界文件的顶层资料字段（genre/summary/era/tone/tags/custom_fields 等），
  /// 保存条目时必须原样带回，不能被 { entries } 覆盖清空。
  profiles: Map<string, Record<string, unknown>>;
  kind: string;
  search: string;
  selection: LoreSelection | null;
  draft: WorldEntry | null;
  draftIsNew: boolean;
  view: "entries" | "graph";
  loading: boolean;
}

const lore: LoreState = {
  worlds: [],
  books: new Map(),
  profiles: new Map(),
  kind: "",
  search: "",
  selection: null,
  draft: null,
  draftIsNew: false,
  view: "entries",
  loading: false,
};

function cloneEntry(entry: WorldEntry): WorldEntry {
  return JSON.parse(JSON.stringify(entry || {})) as WorldEntry;
}

function entryKey(world: string, key: string): string {
  return `${world}\u0000${key}`;
}

function blankEntry(uid: number, kind: string): WorldEntry {
  return {
    uid,
    key: [],
    keysecondary: [],
    comment: "新设定",
    content: "",
    constant: false,
    disable: false,
    selective: true,
    selectiveLogic: 0,
    addMemo: false,
    order: 100,
    position: 0,
    depth: 4,
    role: 0,
    probability: 100,
    useProbability: true,
    excludeRecursion: false,
    preventRecursion: false,
    delayUntilRecursion: 0,
    matchPersonaDescription: false,
    matchCharacterDescription: false,
    matchCharacterPersonality: false,
    matchCharacterDepthPrompt: false,
    matchScenario: false,
    matchCreatorNotes: false,
    ignoreBudget: false,
    sticky: 0,
    cooldown: 0,
    delay: 0,
    outletName: "",
    extensions: {},
    kind: kind || "item",
    summary: "",
    tags: [],
    custom_fields: [],
    relations: [],
  };
}

function splitList(value: unknown): string[] {
  if (Array.isArray(value)) return value.map(String).map((item) => item.trim()).filter(Boolean);
  return String(value ?? "")
    .split(/[,，、\n]/)
    .map((item) => item.trim())
    .filter(Boolean);
}

function entriesOf(world: string): Array<{ key: string; entry: WorldEntry }> {
  const book = lore.books.get(world) || {};
  return Object.entries(book).map(([key, entry]) => ({ key, entry }));
}

function allEntries(): Array<{ world: string; key: string; entry: WorldEntry }> {
  const out: Array<{ world: string; key: string; entry: WorldEntry }> = [];
  for (const world of lore.worlds) {
    for (const item of entriesOf(world)) out.push({ world, ...item });
  }
  return out;
}

function visibleEntries(): Array<{ world: string; key: string; entry: WorldEntry }> {
  const scopeWorld = currentWorld();
  const query = lore.search.trim().toLowerCase();
  return allEntries().filter((item) => {
    if (scopeWorld && item.world !== scopeWorld) return false;
    if (lore.kind && (item.entry.kind || "") !== lore.kind) return false;
    if (!query) return true;
    const haystack = [
      item.entry.comment,
      item.entry.summary,
      item.entry.content,
      ...(item.entry.tags || []),
      ...(item.entry.custom_fields || []).flatMap((field) => [field.key, field.value, field.note || ""]),
      ...(item.entry.key || []),
      kindLabel(item.entry.kind),
    ]
      .join(" ")
      .toLowerCase();
    return haystack.includes(query);
  });
}

function nextUid(world: string): number {
  let max = -1;
  for (const { key, entry } of entriesOf(world)) {
    const uid = Number(entry.uid ?? key);
    if (Number.isFinite(uid) && uid > max) max = uid;
  }
  return max + 1;
}

async function loadLore(panel: HTMLElement) {
  lore.loading = true;
  panel.innerHTML = html`<div class="bsx-loading">读取世界设定…</div>`;
  try {
    const list = await getJSON<WorldRecord[]>("api/worlds");
    lore.worlds = (Array.isArray(list) ? list : []).map((item) => item.name).filter(Boolean);
    const scopeWorld = currentWorld();
    const targets = scopeWorld
      ? lore.worlds.filter((name) => name === scopeWorld)
      : lore.worlds;
    const books = await Promise.all(
      targets.map(async (name) => {
        const book = await getJSON<{ entries?: Record<string, WorldEntry>; [key: string]: unknown }>(
          `api/worlds/${encodeURIComponent(name)}`,
        );
        const { entries, ...profile } = book || {};
        return [name, entries || {}, profile] as const;
      }),
    );
    lore.books = new Map(books.map(([name, entries]) => [name, entries]));
    lore.profiles = new Map(books.map(([name, , profile]) => [name, profile]));
    if (lore.selection) {
      const book = lore.books.get(lore.selection.world);
      if (!book || !(lore.selection.key in book)) {
        lore.selection = null;
        lore.draft = null;
        lore.draftIsNew = false;
      } else {
        lore.draft = cloneEntry(book[lore.selection.key]);
      }
    }
    lore.loading = false;
    renderLore(panel);
  } catch (err) {
    lore.loading = false;
    panel.innerHTML = html`<div class="bsx-detail">${String(err instanceof Error ? err.message : err)}</div>`;
    toast("世界设定读取失败", true);
  }
}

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

const KIND_FIELD_HINTS: Record<string, string> = {
  item: "核心：类型、外观、用途效果、来源、归属；可选：品阶、代价、使用限制",
  faction: "核心：类型、领袖、驻地、立场、目标、成员构成；可选：资源、敌友、加入条件",
  nation: "核心：政体、首都、领土、人口；可选：种族、信仰、经济、军力、法律、外交",
  location: "核心：类型、上级区域、位置、地形环境、控制势力；可选：气候、危险、入口、资源、氛围",
  event: "核心：时间、地点、参与者、起因、经过、结果；可选：遗留、相关势力",
  rule: "核心：类别、适用范围、触发条件、效果、代价；可选：例外、违反后果、来源",
  race: "核心：类型、外形、栖息地、优势、弱点；可选：寿命、社会结构、繁衍、文化",
  profession: "核心：类型、核心能力、入门门槛、成长体系；可选：流派、装备、地位、代表人物",
  relation: "核心：双方、关系类型、状态、起因、现状；可选：共同利益、矛盾风险、期限",
  other: "核心：类别、关键信息、备注；其他题材信息请用下面的自定义字段",
};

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

function renderLore(panel: HTMLElement) {
  const rows = rowsHtml();
  const chips = LORE_KINDS.map((item) => `
    <button class="lore-kind-chip${lore.kind === item.key ? " active" : ""}" type="button" data-lore-kind="${esc(item.key)}">${esc(item.label)}</button>`).join("");
  const count = visibleEntries().length;
  panel.innerHTML = trustedHtml(shell({
    kicker: "Under World · Lore",
    title: "设定",
    count: `${count} 条`,
    rows: `<div class="lore-list-tools">
        <input type="search" data-role="lore-search" value="${esc(lore.search)}" placeholder="搜索名称、正文、标签" aria-label="搜索设定">
        <div class="lore-kinds" role="group" aria-label="设定分类">${chips}</div>
      </div>
      <div data-role="lore-rows">${rows}</div>`,
    detail: detailHtml(),
  }));
}

function updateRows(panel: HTMLElement) {
  const host = panel.querySelector<HTMLElement>('[data-role="lore-rows"]');
  if (host) host.innerHTML = trustedHtml(rowsHtml());
  const count = panel.querySelector<HTMLElement>(".bsx-count");
  if (count) count.textContent = `${visibleEntries().length} 条`;
}

function selectEntry(panel: HTMLElement, world: string, key: string) {
  const book = lore.books.get(world);
  const entry = book?.[key];
  if (!entry) return;
  lore.selection = { world, key };
  lore.draft = cloneEntry(entry);
  lore.draftIsNew = false;
  lore.view = "entries";
  renderLore(panel);
}

function newEntry(panel: HTMLElement) {
  const world = currentWorld() || lore.selection?.world || lore.worlds[0];
  if (!world || !lore.worlds.includes(world)) {
    toast("请先在顶部选择世界", true);
    return;
  }
  if (!lore.books.has(world)) {
    lore.books.set(world, {});
  }
  const uid = nextUid(world);
  const key = String(uid);
  const kind = lore.kind || "item";
  lore.selection = { world, key };
  lore.draft = blankEntry(uid, kind);
  lore.draftIsNew = true;
  lore.view = "entries";
  renderLore(panel);
  panel.querySelector<HTMLInputElement>('input[name="lore-comment"]')?.focus();
}

async function saveDraft(panel: HTMLElement, form: HTMLFormElement) {
  if (!lore.draft || !lore.selection) return;
  const data = new FormData(form);
  const draft = lore.draft;
  draft.comment = String(data.get("lore-comment") ?? "").trim() || "未命名设定";
  draft.kind = String(data.get("lore-kind") ?? draft.kind ?? "other");
  draft.summary = String(data.get("lore-summary") ?? "").trim();
  draft.tags = splitList(data.get("lore-tags"));
  draft.key = splitList(data.get("lore-keys"));
  draft.content = String(data.get("lore-content") ?? "");
  draft.custom_fields = readCustomFields(form)
    .filter((row) => row.value || row.note)
    .map((row, index) => ({ ...row, key: row.key || `补充字段${index + 1}`, note: row.note || "" }));
  const checked = (name: string) => form.querySelector<HTMLInputElement>(`[data-lore-field="${name}"]`)?.checked === true;
  draft.constant = checked("constant");
  draft.disable = checked("disable");
  // 空目标的关系没有意义，顺手清掉；标签与备注做去空白，避免存进脏数据。
  draft.relations = (draft.relations || [])
    .map((rel) => ({
      target: String(rel.target || "").trim(),
      label: String(rel.label || "").trim() || "关联",
      note: String(rel.note || "").trim(),
    }))
    .filter((rel) => rel.target);
  const world = lore.selection.world;
  const key = lore.selection.key;
  const book = { ...(lore.books.get(world) || {}) };
  const uid = Number(draft.uid ?? key);
  draft.uid = Number.isFinite(uid) ? uid : nextUid(world);
  if (!(key in book)) {
    const duplicateKey = draft.uid in book || String(draft.uid) !== key;
    if (duplicateKey) {
      // 世界书 entries 以字符串 uid 为键；新条目沿用下一个空闲数字，不覆盖同号旧条目。
      draft.uid = nextUid(world);
    }
  }
  const mapKey = key in book ? key : String(draft.uid);
  book[mapKey] = draft;
  try {
    const profile = lore.profiles.get(world) || {};
    await putJSON(`api/worlds/${encodeURIComponent(world)}`, { ...profile, entries: book });
    lore.books.set(world, book);
    lore.selection = { world, key: mapKey };
    lore.draft = cloneEntry(draft);
    lore.draftIsNew = false;
    window.dispatchEvent(new CustomEvent("admin-lore-changed", { detail: { world } }));
    renderLore(panel);
    toast("设定已保存");
  } catch (err) {
    toast(`保存设定失败：${err instanceof Error ? err.message : String(err)}`, true);
  }
}

async function deleteEntry(panel: HTMLElement) {
  if (!lore.selection || lore.draftIsNew) return;
  const { world, key } = lore.selection;
  const name = lore.draft?.comment || key;
  if (!(await askConfirm(`删除设定「${name}」？世界书里的这条内容会一起删除。`, { title: "删除设定", confirmLabel: "删除" }))) return;
  const book = { ...(lore.books.get(world) || {}) };
  delete book[key];
  // 删除条目时清掉其他条目指向它的关系，避免留下悬空连线。
  for (const itemKey of Object.keys(book)) {
    const entry = book[itemKey];
    if (!entry.relations?.length) continue;
    const kept = entry.relations.filter((rel) => rel.target !== key);
    if (kept.length !== entry.relations.length) {
      book[itemKey] = { ...entry, relations: kept };
    }
  }
  try {
    const profile = lore.profiles.get(world) || {};
    await putJSON(`api/worlds/${encodeURIComponent(world)}`, { ...profile, entries: book });
    lore.books.set(world, book);
    lore.selection = null;
    lore.draft = null;
    lore.draftIsNew = false;
    renderLore(panel);
    toast("设定已删除");
  } catch (err) {
    toast(`删除设定失败：${err instanceof Error ? err.message : String(err)}`, true);
  }
}

function syncDraftFromField(panel: HTMLElement, target: HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement) {
  if (!lore.draft) return;
  const relRow = target.closest<HTMLElement>("[data-rel-index]");
  if (relRow) {
    const index = Number(relRow.dataset.relIndex);
    const fieldName = target.dataset.relField as keyof WorldRelation | undefined;
    if (Number.isInteger(index) && fieldName && lore.draft.relations?.[index]) {
      lore.draft.relations[index][fieldName] = target.value;
    }
    return;
  }
  const fieldName = target.dataset.loreField;
  if (!fieldName) return;
  if (fieldName === "constant" || fieldName === "disable") {
    const input = target as HTMLInputElement;
    if (fieldName === "constant") lore.draft.constant = input.checked;
    if (fieldName === "disable") lore.draft.disable = input.checked;
    return;
  }
  if (fieldName === "tags") lore.draft.tags = splitList(target.value);
  else if (fieldName === "key") lore.draft.key = splitList(target.value);
  else if (fieldName === "kind") lore.draft.kind = target.value;
  else if (fieldName === "comment") lore.draft.comment = target.value;
  else if (fieldName === "summary") lore.draft.summary = target.value;
  else if (fieldName === "content") lore.draft.content = target.value;
}

export async function mountWorldSettings(panel: HTMLElement): Promise<void> {
  if (!panel.dataset.bound) {
    panel.dataset.bound = "1";
    panel.addEventListener("click", (event: MouseEvent) => {
      const target = event.target as HTMLElement;
      const chip = target.closest<HTMLElement>("[data-lore-kind]");
      if (chip && panel.contains(chip)) {
        lore.kind = chip.dataset.loreKind || "";
        renderLore(panel);
        return;
      }
      const viewBtn = target.closest<HTMLElement>("[data-lore-view]");
      if (viewBtn && panel.contains(viewBtn)) {
        lore.view = viewBtn.dataset.loreView === "graph" ? "graph" : "entries";
        renderLore(panel);
        return;
      }
      const row = target.closest<HTMLElement>("[data-lore-world]");
      if (row && panel.contains(row)) {
        selectEntry(panel, row.dataset.loreWorld || "", row.dataset.loreKey || "");
        return;
      }
      const graphNode = target.closest<HTMLElement>("[data-graph-world]");
      if (graphNode && panel.contains(graphNode)) {
        selectEntry(panel, graphNode.dataset.graphWorld || "", graphNode.dataset.graphKey || "");
        return;
      }
      const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
      if (act === "lore-new") {
        newEntry(panel);
        return;
      }
      if (act === "lore-delete") {
        void deleteEntry(panel);
        return;
      }
      if (act === "lore-rel-add" && lore.draft) {
        lore.draft.relations = [...(lore.draft.relations || []), { target: "", label: "关联", note: "" }];
        const host = panel.querySelector<HTMLElement>('[data-role="lore-relations"]');
        if (host) host.innerHTML = trustedHtml(relationRowsHtml(lore.draft));
        return;
      }
      if (act === "lore-cf-add" && lore.draft) {
        const host = panel.querySelector<HTMLElement>('[data-role="lore-extra-fields"]');
        if (host) {
          host.querySelector(".bsx-custom-empty")?.remove();
          host.insertAdjacentHTML("beforeend", customFieldRowHtml());
          host.querySelector<HTMLElement>("[data-cf-row]:last-child [data-cf-key]")?.focus();
        }
        return;
      }
      const cfRow = target.closest<HTMLElement>("[data-cf-row]");
      if (cfRow && !cfRow.hasAttribute("data-base-field") && target.closest("[data-act]")?.getAttribute("data-act") === "lore-cf-remove") {
        cfRow.remove();
        return;
      }
      const removeIndex = target.closest<HTMLElement>("[data-lore-rel-remove]")?.dataset.loreRelRemove;
      if (removeIndex !== undefined && lore.draft) {
        lore.draft.relations = (lore.draft.relations || []).filter((_, index) => index !== Number(removeIndex));
        const host = panel.querySelector<HTMLElement>('[data-role="lore-relations"]');
        if (host) host.innerHTML = trustedHtml(relationRowsHtml(lore.draft));
      }
    });
    panel.addEventListener("input", (event: Event) => {
      const target = event.target;
      if (!(target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement)) return;
      if (target.dataset.role === "lore-search") {
        lore.search = target.value;
        updateRows(panel);
        return;
      }
      syncDraftFromField(panel, target);
    });
    panel.addEventListener("change", (event: Event) => {
      const target = event.target;
      if (!(target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement)) return;
      syncDraftFromField(panel, target);
      if (target.matches('[data-lore-field="kind"]')) {
        if (lore.draft) lore.draft.kind = target.value;
        renderKindFields(panel, target.value);
      }
    });
    panel.addEventListener("submit", (event: SubmitEvent) => {
      const form = event.target as HTMLFormElement;
      if (form.dataset.form !== "lore") return;
      event.preventDefault();
      void saveDraft(panel, form);
    });
  }
  await loadLore(panel);
}