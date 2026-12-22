// 后台「设定」：把世界书里带分类的条目当作世界设定库来管理和浏览。
// 数据仍落在 `data/worlds/<世界>.json` 的 entries 里，因此和世界书提示词激活共用一套数据，
// 不新增第二份存储；这里只提供分类、表单和关系网视图。

import { escapeHtml, getJSON, html, putJSON, toast, trustedHtml } from "./core.ts";
import { empty, field, shell } from "./kit.ts";
import { currentWorld } from "./scope.ts";
import { askConfirm } from "../dialog-overlay.ts";
import { LORE_KINDS, loreKindLabel } from "../lore-kinds.ts";
import type { CustomField, WorldEntry, WorldRecord, WorldRelation } from "../app/types.ts";
import { createWorldSettingsRender, type LoreState } from "./world-settings-render.ts";

const esc = escapeHtml;

/// 每类设定对象的基础字段表。字段值统一存进 `custom_fields` 的 key/value/note，
/// 前端的标签与文案由这里决定；未来配置编辑器沿用同一套 key 即可继续扩展题材专属字段。
function kindLabel(kind: string | undefined): string {
  return loreKindLabel(kind);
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

const settingsRender = createWorldSettingsRender({
  lore,
  currentWorld,
  entriesOf,
  allEntries,
  visibleEntries,
  entryKey,
  kindLabel,
  esc,
});
const { rowsHtml, detailHtml, relationRowsHtml, customFieldRowHtml, readCustomFields, renderKindFields } = settingsRender;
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