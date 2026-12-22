// 工作台 · 世界书条目表单编辑器
//
// 右栏的“世界”页负责本场开关；这里编辑的是某一本世界书的完整条目。
// 表单只覆盖常用字段，条目上未知的扩展字段会在保存时原样带回。
import { errorMessage, escapeAttr, escapeHtml, html, getJSON, postJSON, putJSON, toast, trustedHtml } from "./api.ts";
import { closeModal, openModal } from "./modal.ts";
import { askConfirm, askText } from "./dialogs.ts";
import { expandPage, pageItems } from "./list-paging.ts";
import { $ } from "./dom.ts";
import { state } from "./state.ts";
import { LORE_KINDS } from "../lore-kinds.ts";
import type { WorldEntry, WorldRecord } from "./types.ts";

const NUMERIC_FIELDS = new Set([
  "order",
  "position",
  "depth",
  "role",
  "probability",
  "sticky",
  "cooldown",
  "delay",
  "delayUntilRecursion",
]);

let editor: EditorState | null = null;
let loadToken = 0;

function blankEntry(uid: number): WorldEntry {
  return {
    uid,
    key: [],
    keysecondary: [],
    comment: "新条目",
    content: "",
    constant: false,
    vectorized: false,
    selective: true,
    selectiveLogic: 0,
    addMemo: true,
    order: 100,
    position: 0,
    disable: false,
    excludeRecursion: false,
    preventRecursion: false,
    delayUntilRecursion: 0,
    matchPersonaDescription: false,
    matchCharacterDescription: false,
    matchCharacterPersonality: false,
    matchCharacterDepthPrompt: false,
    matchScenario: false,
    matchCreatorNotes: false,
    probability: 100,
    useProbability: true,
    depth: 4,
    group: "",
    groupOverride: false,
    groupWeight: 100,
    scanDepth: null,
    ignoreBudget: false,
    caseSensitive: null,
    matchWholeWords: null,
    useGroupScoring: null,
    automationId: "",
    role: 0,
    sticky: 0,
    cooldown: 0,
    delay: 0,
    outletName: "",
    triggers: [],
    kind: "",
    tags: [],
    relations: [],
  };
}

function normalizeEntry(raw: WorldEntry, fallbackUid: number): WorldEntry {
  return {
    ...blankEntry(numberValue(raw.uid, fallbackUid)),
    ...raw,
    uid: numberValue(raw.uid, fallbackUid),
  };
}

function entriesFromBook(book: WorldBookFile): DraftEntry[] {
  const raw = book.entries;
  if (Array.isArray(raw)) {
    return raw.map((entry, index) => {
      const uid = numberValue(entry.uid, index);
      return { mapKey: String(uid), entry: normalizeEntry(entry, uid) };
    });
  }
  if (!raw || typeof raw !== "object") return [];
  return Object.entries(raw).map(([mapKey, entry]) => {
    const fallback = numberValue(mapKey, 0);
    return { mapKey, entry: normalizeEntry(entry || {}, fallback) };
  });
}

function nextUidFor(drafts: DraftEntry[]): number {
  let max = 0;
  for (const draft of drafts) {
    max = Math.max(max, numberValue(draft.entry.uid, 0));
    if (/^\d+$/.test(draft.mapKey)) max = Math.max(max, Number(draft.mapKey));
  }
  return max + 1;
}

function currentDraft(): DraftEntry | null {
  if (!editor) return null;
  return editor.drafts.find((draft) => draft.mapKey === editor!.selectedKey) || null;
}

function snapshot(): string {
  if (!editor) return "";
  return JSON.stringify(
    [...editor.drafts]
      .sort((a, b) => a.mapKey.localeCompare(b.mapKey))
      .map((draft) => ({ mapKey: draft.mapKey, entry: draft.entry })),
  );
}

function markDirty(): void {
  if (!editor) return;
  editor.dirty = snapshot() !== editor.baseline;
  updateStatus();
}

function updateStatus(): void {
  const node = $("#wbState");
  if (!node || !editor) return;
  node.textContent = editor.dirty ? "未保存" : "已保存";
  node.classList.toggle("dirty", editor.dirty);
}

function setEditorLoading(loading: boolean): void {
  if (!editor) return;
  editor.loading = loading;
  const button = $("#modalConfirm");
  if (button instanceof HTMLButtonElement) button.disabled = loading || !editor.ready;
}

import { createWorldbookView, type DraftEntry, type EditorState, type WorldBookFile, numberValue, textValue, keyList, splitKeys, entryTitle, entryKeys, positionLabel } from "./worldbook-view.ts";

const worldbookView = createWorldbookView({ getEditor: () => editor, currentDraft, updateStatus });
const { renderBookBar, renderList, updateRow, renderPane, renderEditor, setEditorBody } = worldbookView;
async function refreshWorlds(): Promise<void> {
  if (!editor) return;
  const fallback = editor.worlds;
  const worlds = await getJSON<WorldRecord[]>("api/worlds").catch((err: unknown) => { console.warn("读取世界书失败，使用备用数据", err); return fallback; });
  if (!editor) return;
  editor.worlds = Array.isArray(worlds) ? worlds : fallback;
}

async function loadBook(name: string, skipGuard = false): Promise<void> {
  if (!editor) return;
  const target = name.trim();
  if (!target) return;
  if (!skipGuard && editor.dirty && !(await askConfirm("切换世界书会丢弃当前未保存的修改。继续？", { title: "切换世界书", confirmLabel: "继续切换" }))) {
    renderBookBar();
    return;
  }
  const previous = {
    bookName: editor.bookName,
    book: editor.book,
    drafts: editor.drafts,
    selectedKey: editor.selectedKey,
    search: editor.search,
    baseline: editor.baseline,
    dirty: editor.dirty,
    ready: editor.ready,
    nextUid: editor.nextUid,
  };
  const token = ++loadToken;
  editor.bookName = target;
  editor.dirty = false;
  editor.ready = false;
  setEditorLoading(true);
  const bar = $("#wbBookBar");
  if (bar) bar.innerHTML = html`<span class="wb-loading">读取《${target}》…</span>`;
  try {
    const book = await getJSON<WorldBookFile>(`api/worlds/${encodeURIComponent(target)}`);
    if (!editor || token !== loadToken) return;
    editor.book = book && typeof book === "object" ? book : {};
    editor.drafts = entriesFromBook(editor.book);
    editor.selectedKey = editor.drafts[0]?.mapKey || "";
    editor.search = "";
    const search = $("#wbSearch");
    if (search instanceof HTMLInputElement) search.value = "";
    editor.nextUid = nextUidFor(editor.drafts);
    editor.baseline = snapshot();
    editor.dirty = false;
    editor.ready = true;
    setEditorLoading(false);
    renderEditor();
  } catch (err: unknown) {
    if (!editor || token !== loadToken) return;
    editor.bookName = previous.bookName;
    editor.book = previous.book;
    editor.drafts = previous.drafts;
    editor.selectedKey = previous.selectedKey;
    editor.search = previous.search;
    editor.baseline = previous.baseline;
    editor.dirty = previous.dirty;
    editor.ready = previous.ready;
    editor.nextUid = previous.nextUid;
    setEditorLoading(false);
    toast(`世界书读取失败：${errorMessage(err)}`, true);
    renderEditor();
  }
}

function addEntry(): void {
  if (!editor || editor.loading) return;
  const blank = editor.drafts.find((draft) =>
    !textValue(draft.entry.content).trim()
    && !keyList(draft.entry.key).length
    && !draft.entry.constant
    && !draft.entry.vectorized
    && textValue(draft.entry.comment) === "新条目",
  );
  if (blank) {
    editor.selectedKey = blank.mapKey;
    renderList();
    renderPane();
    return;
  }
  const uid = editor.nextUid++;
  const draft: DraftEntry = { mapKey: String(uid), entry: blankEntry(uid) };
  editor.drafts.push(draft);
  editor.selectedKey = draft.mapKey;
  markDirty();
  renderList();
  renderPane();
}

async function deleteEntry(mapKey: string): Promise<void> {
  if (!editor || editor.loading) return;
  const draft = editor.drafts.find((item) => item.mapKey === mapKey);
  if (!draft) return;
  if (!(await askConfirm(`删除「${entryTitle(draft.entry)}」？保存世界书后才会真正删除。`, { title: "删除条目", confirmLabel: "删除" }))) return;
  if (!editor) return;
  const index = editor.drafts.indexOf(draft);
  editor.drafts.splice(index, 1);
  // 其他条目指向被删条目的关系一起清掉，保持关系网没有悬空目标。
  for (const item of editor.drafts) {
    if (!item.entry.relations?.length) continue;
    const kept = item.entry.relations.filter((rel) => rel.target !== mapKey);
    if (kept.length !== item.entry.relations.length) item.entry.relations = kept;
  }
  if (!editor.drafts.length) editor.selectedKey = "";
  else editor.selectedKey = editor.drafts[Math.min(index, editor.drafts.length - 1)].mapKey;
  markDirty();
  renderList();
  renderPane();
}

function selectEntry(mapKey: string): void {
  if (!editor || editor.loading) return;
  editor.selectedKey = mapKey;
  renderList();
  renderPane();
}

async function createBook(): Promise<void> {
  if (!editor || editor.loading) return;
  if (editor.dirty && !(await askConfirm("新建世界书会丢弃当前未保存的修改。继续？", { title: "新建世界书", confirmLabel: "继续新建" }))) return;
  const name = await askText({
    title: "新建世界书",
    message: "世界书名称（会作为文件名）",
    placeholder: "例如：主线世界",
    confirmLabel: "创建",
  });
  if (!name) return;
  const target = name;
  if (editor.worlds.some((world) => world.name === target)) {
    if (!(await askConfirm(`世界书「${target}」已存在，打开它？`, { title: "世界书已存在", confirmLabel: "打开" }))) return;
    await loadBook(target, true);
    return;
  }
  const previousReady = editor.ready;
  setEditorLoading(true);
  try {
    const saved = await postJSON<{ name?: string }>(`api/worlds/${encodeURIComponent(target)}`, { entries: {} });
    if (!editor) return;
    const actual = String(saved?.name || target);
    loadToken += 1;
    editor.worlds = [{ name: actual, entries: 0 }, ...editor.worlds];
    editor.bookName = actual;
    editor.book = { entries: {} };
    editor.drafts = [];
    editor.selectedKey = "";
    editor.search = "";
    editor.nextUid = 1;
    editor.baseline = snapshot();
    editor.dirty = false;
    editor.ready = true;
    setEditorLoading(false);
    renderEditor();
    toast(`世界书「${actual}」已创建`);
  } catch (err: unknown) {
    if (!editor) return;
    editor.ready = previousReady;
    setEditorLoading(false);
    toast(`创建世界书失败：${errorMessage(err)}`, true);
  }
}

async function saveCurrentBook(): Promise<void> {
  if (!editor?.bookName) throw new Error("没有选择世界书");
  if (editor.loading) throw new Error("世界书还在读取，请稍等");
  if (!editor.ready) throw new Error("世界书还没读取完成，请重新打开编辑器");
  const uids = new Set<number>();
  for (const draft of editor.drafts) {
    const entry = draft.entry;
    const uid = numberValue(entry.uid, 0);
    if (!Number.isInteger(uid) || uid < 0) throw new Error(`「${entryTitle(entry)}」的 UID 不合法`);
    if (uids.has(uid)) throw new Error(`UID ${uid} 重复，请先调整条目`);
    uids.add(uid);
    const hasContent = textValue(entry.content).trim().length > 0;
    const hasKey = keyList(entry.key).length > 0;
    if (!hasContent && !hasKey && !entry.constant && !entry.vectorized) {
      throw new Error(`「${entryTitle(entry)}」没有正文、关键词、常驻或语义召回`);
    }
  }
  const entries: Record<string, WorldEntry> = {};
  for (const draft of editor.drafts) {
    entries[draft.mapKey] = { ...draft.entry, uid: numberValue(draft.entry.uid, 0) };
  }
  await putJSON(`api/worlds/${encodeURIComponent(editor.bookName)}`, { ...editor.book, entries });
  editor.book = { ...editor.book, entries };
  editor.baseline = snapshot();
  editor.dirty = false;
  updateStatus();
  try {
    await editor.onSaved(editor.bookName);
  } catch (err: unknown) {
    toast(`世界书已保存，但界面刷新失败：${errorMessage(err)}`, true);
  }
  toast(`世界书「${editor.bookName}」已保存`);
}

function bindEditorEvents(): void {
  const root = $("#wbEditor");
  if (!root) return;
  root.addEventListener("click", (event: MouseEvent) => {
    const target = event.target;
    if (!(target instanceof Element)) return;
    if (target.closest("[data-wb-more]")) {
      expandPage("worldbook", 50);
      renderList();
      return;
    }
    const entryButton = target.closest<HTMLElement>("[data-wb-entry]");
    if (entryButton) {
      selectEntry(entryButton.dataset.wbEntry || "");
      return;
    }
    if (target.closest("[data-wb-new-entry]")) {
      addEntry();
      return;
    }
    const deleteButton = target.closest<HTMLElement>("[data-wb-delete]");
    if (deleteButton) {
      void deleteEntry(deleteButton.dataset.wbDelete || "");
      return;
    }
    if (target.closest("#wbNewBook")) {
      void createBook();
    }
  });
  root.addEventListener("change", (event: Event) => {
    const target = event.target;
    if (!(target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement)) return;
    if (target.id === "wbBook") {
      void loadBook(target.value);
      return;
    }
    if (target.id === "wbSearch") {
      if (editor) editor.search = target.value;
      renderList();
      return;
    }
    const field = target.dataset.field;
    if (!field || !editor) return;
    const draft = currentDraft();
    if (!draft) return;
    if (target instanceof HTMLInputElement && target.type === "checkbox") {
      draft.entry[field] = target.checked;
    } else if (NUMERIC_FIELDS.has(field)) {
      draft.entry[field] = numberValue(target.value, 0);
    } else {
      draft.entry[field] = target.value;
    }
    markDirty();
    renderList();
    if (field === "position" || field === "useProbability" || field === "kind") renderPane();
  });
  root.addEventListener("input", (event: Event) => {
    const target = event.target;
    if (!(target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement)) return;
    if (target.id === "wbSearch") {
      if (editor) editor.search = target.value;
      renderList();
      return;
    }
    const field = target.dataset.field;
    if (!field || !editor) return;
    const draft = currentDraft();
    if (!draft) return;
    if (field === "key" || field === "keysecondary" || field === "tags") {
      draft.entry[field] = splitKeys(target.value);
      if (editor?.search.trim()) renderList();
      else updateRow(draft.mapKey);
    } else if (field === "comment" || field === "content" || field === "automationId") {
      draft.entry[field] = target.value;
      if (field === "comment") {
        const heading = $("#wbPane .wb-entry-head h4");
        if (heading) heading.textContent = entryTitle(draft.entry);
        if (editor?.search.trim()) renderList();
        else updateRow(draft.mapKey);
      }
      if (field === "content") {
        const count = $("#wbContentCount");
        if (count) count.textContent = `${target.value.length} 字符`;
      }
    } else if (NUMERIC_FIELDS.has(field)) {
      draft.entry[field] = numberValue(target.value, 0);
    }
    markDirty();
  });
}

function showDiscardBar(): void {
  const host = $("#modalBody");
  if (!host) return;
  const bar = host.querySelector("#wbDiscardBar") as HTMLElement | null;
  if (bar) {
    bar.scrollIntoView({ block: "nearest" });
    return;
  }
  const notice = document.createElement("div");
  notice.id = "wbDiscardBar";
  notice.className = "wb-discard-bar";
  notice.innerHTML = html`<span>世界书还有未保存的修改，关闭会丢失。</span><div class="chat-action-row"><button class="ghost-btn" type="button" data-wb-stay>继续编辑</button><button class="ghost-btn danger" type="button" data-wb-discard>放弃修改并关闭</button></div>`;
  notice.querySelector("[data-wb-stay]")?.addEventListener("click", () => notice.remove());
  notice.querySelector("[data-wb-discard]")?.addEventListener("click", () => {
    editor = null;
    loadToken += 1;
    closeModal(true);
  });
  host.prepend(notice);
}

export function openWorldbookEditor(
  initialBook: string,
  boundBook: string,
  onSaved: (name: string) => void | Promise<void>,
): void {
  loadToken += 1;
  editor = {
    bookName: initialBook.trim(),
    boundBook: boundBook.trim(),
    book: {},
    drafts: [],
    worlds: [...(state.worlds || [])],
    selectedKey: "",
    search: "",
    baseline: "",
    dirty: false,
    ready: false,
    loading: true,
    nextUid: 1,
    onSaved,
  };
  openModal({
    title: "世界书",
    body: "",
    confirmText: "保存世界书",
    wide: true,
    onOpen: () => {
      setEditorBody();
      bindEditorEvents();
      setEditorLoading(true);
      void (async () => {
        await refreshWorlds();
        if (!editor) return;
        if (!editor.bookName) editor.bookName = editor.worlds[0]?.name || "";
        if (editor.bookName) await loadBook(editor.bookName, true);
        else {
          setEditorLoading(false);
          renderBookBar();
          renderList();
          renderPane();
        }
      })();
    },
    onConfirm: saveCurrentBook,
    onClose: () => {
      if (editor?.dirty) {
        showDiscardBar();
        return false;
      }
      editor = null;
      loadToken += 1;
      return true;
    },
  });
}
