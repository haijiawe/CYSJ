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

interface WorldBookFile {
  entries?: Record<string, WorldEntry> | WorldEntry[];
  [key: string]: unknown;
}

interface DraftEntry {
  /// entries 对象里的键；通常等于 uid，但不强制。
  mapKey: string;
  entry: WorldEntry;
}

interface EditorState {
  bookName: string;
  boundBook: string;
  book: WorldBookFile;
  drafts: DraftEntry[];
  worlds: WorldRecord[];
  selectedKey: string;
  search: string;
  baseline: string;
  dirty: boolean;
  ready: boolean;
  loading: boolean;
  nextUid: number;
  onSaved: (name: string) => void | Promise<void>;
}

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

function numberValue(value: unknown, fallback: number): number {
  const n = Number(value);
  return Number.isFinite(n) ? n : fallback;
}

function textValue(value: unknown): string {
  return typeof value === "string" ? value : value == null ? "" : String(value);
}

function keyList(value: unknown): string[] {
  if (Array.isArray(value)) return value.map((item) => String(item)).filter(Boolean);
  if (typeof value === "string") return splitKeys(value);
  return [];
}

function splitKeys(value: string): string[] {
  return value
    .split(/[,，、\n]/)
    .map((item) => item.trim())
    .filter(Boolean);
}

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

function entryTitle(entry: WorldEntry): string {
  const title = textValue(entry.comment).trim();
  if (title) return title;
  const key = keyList(entry.key)[0];
  return key ? key : `条目 ${entry.uid ?? "—"}`;
}

function entryKeys(entry: WorldEntry): string {
  return keyList(entry.key).join(" / ") || "无关键词";
}

function nextUidFor(drafts: DraftEntry[]): number {
  let max = 0;
  for (const draft of drafts) {
    max = Math.max(max, numberValue(draft.entry.uid, 0));
    if (/^\d+$/.test(draft.mapKey)) max = Math.max(max, Number(draft.mapKey));
  }
  return max + 1;
}

function positionLabel(value: unknown): string {
  const position = numberValue(value, 0);
  return {
    0: "角色定义前",
    1: "角色定义后",
    2: "作者注释前",
    3: "作者注释后",
    4: "指定深度",
  }[position] || `位置 ${position}`;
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

function renderBookBar(): void {
  if (!editor) return;
  const bar = $("#wbBookBar");
  if (!bar) return;
  const names = new Set(editor.worlds.map((world) => world.name));
  if (editor.bookName && !names.has(editor.bookName)) {
    editor.worlds = [{ name: editor.bookName, entries: editor.drafts.length }, ...editor.worlds];
  }
  const options = editor.worlds
    .map((world) => `<option value="${escapeAttr(world.name)}"${world.name === editor!.bookName ? " selected" : ""}>${escapeHtml(world.name)}${typeof world.entries === "number" ? ` · ${world.entries} 条` : ""}</option>`)
    .join("");
  const bound = editor.boundBook
    ? `本场绑定「${editor.boundBook}」`
    : "本场未绑定世界书";
  const notice = editor.bookName && editor.boundBook && editor.bookName !== editor.boundBook
    ? " · 这一本不是本场绑定，保存后不会立刻进入本场上下文"
    : "";
  bar.innerHTML = html`
      <label class="wb-book-label">世界书
        <select id="wbBook" class="field-input">${options ? trustedHtml(options) : html`<option value="">没有世界书</option>`}</select>
      </label>
      <span class="wb-book-meta">${bound}${notice}</span>
      <button class="ghost-btn wb-new-book" type="button" id="wbNewBook">新建世界书</button>`;
}

function renderList(): void {
  if (!editor) return;
  const list = $("#wbEntryList");
  const count = $("#wbEntryCount");
  if (!list) return;
  const query = editor.search.trim().toLowerCase();
  const visible = editor.drafts.filter((draft) => {
    if (!query) return true;
    return [
      draft.entry.comment,
      keyList(draft.entry.key).join(" "),
      keyList(draft.entry.keysecondary).join(" "),
      draft.entry.content,
    ].some((value) => textValue(value).toLowerCase().includes(query));
  });
  if (count) count.textContent = query ? `匹配 ${visible.length} / ${editor.drafts.length} 条` : `${editor.drafts.length} 条`;
  if (!editor.drafts.length) {
    list.innerHTML = html`<div class="wb-empty"><b>这本书还没有条目</b><span>先建一条关键词或常驻设定，保存后下一轮生成就会按规则召回。</span><button class="ghost-btn" type="button" data-wb-new-entry>新建第一条</button></div>`;
    return;
  }
  if (!visible.length) {
    list.innerHTML = html`<div class="wb-empty"><b>没有匹配的条目</b><span>换个标题、关键词或正文词试试。</span></div>`;
    return;
  }
  const selectedIndex = visible.findIndex((draft) => draft.mapKey === editor!.selectedKey);
  const page = pageItems("worldbook", `${editor.bookName}\u0000${query}`, visible, 50, selectedIndex);
  const more = page.more
    ? html`<button class="ghost-btn list-more-btn" type="button" data-wb-more>显示更多（还有 ${page.more} 条）</button>`
    : "";
  const rows = page.visible.map((draft) => {
    const entry = draft.entry;
    const badges = [
      entry.constant ? '<span class="wb-badge">常驻</span>' : "",
      entry.vectorized ? '<span class="wb-badge">语义</span>' : "",
      entry.disable ? '<span class="wb-badge off">停用</span>' : "",
      (entry.excludeRecursion || entry.preventRecursion) ? '<span class="wb-badge">递归</span>' : "",
    ].filter(Boolean).join("");
    return html`<button class="wb-row${draft.mapKey === editor!.selectedKey ? " on" : ""}${entry.disable ? " disabled" : ""}" type="button" data-wb-entry="${draft.mapKey}">
        <span class="wb-row-title">${entryTitle(entry)}</span>
        <span class="wb-row-keys">${entryKeys(entry)}</span>
        <span class="wb-row-meta">${positionLabel(entry.position)}${trustedHtml(badges)}</span>
      </button>`;
  });
  list.innerHTML = html`${rows}${more}`;
}

function updateRow(mapKey: string): void {
  const draft = editor?.drafts.find((item) => item.mapKey === mapKey);
  if (!draft) return;
  const row = Array.from(document.querySelectorAll<HTMLElement>("#wbEntryList [data-wb-entry]"))
    .find((item) => item.dataset.wbEntry === mapKey);
  if (!row) return;
  const title = row.querySelector(".wb-row-title");
  const keys = row.querySelector(".wb-row-keys");
  if (title) title.textContent = entryTitle(draft.entry);
  if (keys) keys.textContent = entryKeys(draft.entry);
}

function renderPane(): void {
  if (!editor) return;
  const pane = $("#wbPane");
  if (!pane) return;
  const draft = currentDraft();
  if (!draft) {
    pane.innerHTML = `<div class="wb-empty wb-pane-empty"><b>选择左侧条目编辑</b><span>关键词、正文、注入位置和递归规则都在这里；保存后写回世界书文件。</span></div>`;
    return;
  }
  const entry = draft.entry;
  const uid = numberValue(entry.uid, 0);
  const position = numberValue(entry.position, 0);
  const useProbability = entry.useProbability !== false;
  const delayLevel = numberValue(entry.delayUntilRecursion, 0);
  const content = textValue(entry.content);
  const checkbox = (field: string, label: string, checked: boolean, hint = "") =>
    `<label class="wb-check"><input type="checkbox" data-field="${escapeAttr(field)}"${checked ? " checked" : ""}> <span>${escapeHtml(label)}</span>${hint ? `<small>${escapeHtml(hint)}</small>` : ""}</label>`;
  pane.innerHTML = `
      <div class="wb-entry-head">
        <div>
          <div class="wb-kicker">条目 ${escapeHtml(String(uid))}</div>
          <h4>${escapeHtml(entryTitle(entry))}</h4>
        </div>
        <button class="wb-delete" type="button" data-wb-delete="${escapeAttr(draft.mapKey)}">删除条目</button>
      </div>
      <div class="wb-form-grid">
        <div class="wb-main">
          <label class="wb-field">
            <span>标题 / 备注</span>
            <input class="field-input" type="text" data-field="comment" value="${escapeAttr(textValue(entry.comment))}" placeholder="给自己看的标题，例如：断桥的旧约">
          </label>
          <div class="wb-inline">
            <label class="wb-field">
              <span>设定分类 <small>后台「设定」按它归类</small></span>
              <select class="field-input" data-field="kind">
                ${LORE_KINDS.map((item) => `<option value="${escapeAttr(item.key)}"${(entry.kind || "") === item.key ? " selected" : ""}>${escapeHtml(item.label === "全部" ? "未分类" : item.label)}</option>`).join("")}
              </select>
            </label>
            <label class="wb-field">
              <span>标签 <small>逗号分隔，仅后台筛选</small></span>
              <input class="field-input" type="text" data-field="tags" value="${escapeAttr((entry.tags || []).join(", "))}" placeholder="例如：主线, 已销毁">
            </label>
          </div>
          <label class="wb-field">
            <span>关键词 <small>逗号分隔；命中任一即激活</small></span>
            <input class="field-input" type="text" data-field="key" value="${escapeAttr(keyList(entry.key).join(", "))}" placeholder="断桥, 旧约, 北境">
          </label>
          <label class="wb-field">
            <span>次级关键词 <small>与关键词同时命中的过滤条件</small></span>
            <input class="field-input" type="text" data-field="keysecondary" value="${escapeAttr(keyList(entry.keysecondary).join(", "))}" placeholder="可选，例如：沈照微">
          </label>
          <label class="wb-field">
            <span>正文 <small id="wbContentCount">${content.length} 字符</small></span>
            <textarea class="field-input" data-field="content" rows="12" placeholder="这一段会原样注入上下文。可以写设定、人物关系、地点规则、历史事件。">${escapeHtml(content)}</textarea>
          </label>
          <div class="wb-note">支持 <code>{{char}}</code> / <code>{{user}}</code> 宏；正文太长时会受世界书预算影响。未知扩展字段保存时保留。</div>
        </div>
        <aside class="wb-settings">
          <div class="wb-setting-group">
            <div class="wb-setting-title">触发与注入</div>
            ${checkbox("constant", "常驻注入", !!entry.constant, "不靠关键词，每轮都带")}
            ${checkbox("vectorized", "语义召回", !!entry.vectorized, "不靠关键词，按向量相似度")}
            ${checkbox("disable", "停用条目", !!entry.disable, "保留文本，不参与生成")}
            <label class="wb-field wb-field-tight">
              <span>注入位置</span>
              <select class="field-input" data-field="position">
                ${[
                  [0, "角色定义前"],
                  [1, "角色定义后"],
                  [2, "作者注释前"],
                  [3, "作者注释后"],
                  [4, "指定深度"],
                ].map(([value, label]) => `<option value="${value}"${position === value ? " selected" : ""}>${label}</option>`).join("")}
              </select>
            </label>
            <div class="wb-inline">
              <label class="wb-field wb-field-tight"><span>深度</span><input class="field-input" type="number" min="0" max="999" data-field="depth" value="${numberValue(entry.depth, 4)}"${position === 4 ? "" : " disabled"}></label>
              <label class="wb-field wb-field-tight"><span>角色</span><select class="field-input" data-field="role"${position === 4 ? "" : " disabled"}>
                ${[[0, "system"], [1, "user"], [2, "assistant"]].map(([value, label]) => `<option value="${value}"${numberValue(entry.role, 0) === value ? " selected" : ""}>${label}</option>`).join("")}
              </select></label>
            </div>
            <div class="wb-note">深度和角色只在「指定深度」位置生效。</div>
          </div>
          <div class="wb-setting-group">
            <div class="wb-setting-title">排序与概率</div>
            <div class="wb-inline">
              <label class="wb-field wb-field-tight"><span>顺序 <small>小者优先</small></span><input class="field-input" type="number" data-field="order" value="${numberValue(entry.order, 100)}"></label>
              <label class="wb-field wb-field-tight"><span>概率 %</span><input class="field-input" type="number" min="0" max="100" data-field="probability" value="${numberValue(entry.probability, 100)}"${useProbability ? "" : " disabled"}></label>
            </div>
            ${checkbox("useProbability", "启用触发概率", useProbability, "关闭时命中即注入")}
          </div>
          <div class="wb-setting-group">
            <div class="wb-setting-title">递归</div>
            ${checkbox("excludeRecursion", "不参与递归", !!entry.excludeRecursion, "不会被其它条目的内容带出")}
            ${checkbox("preventRecursion", "不贡献递归文本", !!entry.preventRecursion, "注入后不再触发其它条目")}
            <label class="wb-field wb-field-tight"><span>延迟到递归层级 <small>0 = 关闭</small></span><input class="field-input" type="number" min="0" max="99" data-field="delayUntilRecursion" value="${delayLevel}"></label>
          </div>
          <details class="wb-advanced">
            <summary>高级：触发来源与计时</summary>
            <div class="wb-check-grid">
              ${checkbox("matchPersonaDescription", "Persona 描述", !!entry.matchPersonaDescription)}
              ${checkbox("matchCharacterDescription", "角色描述", !!entry.matchCharacterDescription)}
              ${checkbox("matchCharacterPersonality", "角色性格", !!entry.matchCharacterPersonality)}
              ${checkbox("matchCharacterDepthPrompt", "角色深度提示", !!entry.matchCharacterDepthPrompt)}
              ${checkbox("matchScenario", "场景", !!entry.matchScenario)}
              ${checkbox("matchCreatorNotes", "作者注", !!entry.matchCreatorNotes)}
            </div>
            <div class="wb-inline">
              <label class="wb-field wb-field-tight"><span>粘滞轮数</span><input class="field-input" type="number" min="0" data-field="sticky" value="${numberValue(entry.sticky, 0)}"></label>
              <label class="wb-field wb-field-tight"><span>冷却轮数</span><input class="field-input" type="number" min="0" data-field="cooldown" value="${numberValue(entry.cooldown, 0)}"></label>
            </div>
            <div class="wb-inline">
              <label class="wb-field wb-field-tight"><span>延迟轮数</span><input class="field-input" type="number" min="0" data-field="delay" value="${numberValue(entry.delay, 0)}"></label>
              <label class="wb-field wb-field-tight"><span>自动化 ID</span><input class="field-input" type="text" data-field="automationId" value="${escapeAttr(textValue(entry.automationId))}" placeholder="可选"></label>
            </div>
            ${checkbox("ignoreBudget", "不计入世界书预算", !!entry.ignoreBudget, "仍会正常注入")}
          </details>
        </aside>
      </div>`;
}

function renderEditor(): void {
  renderBookBar();
  renderList();
  renderPane();
  updateStatus();
}

function setEditorBody(): void {
  const body = $("#modalBody");
  if (!body) return;
  body.innerHTML = html`
      <div class="wb-editor" id="wbEditor">
        <div class="wb-top" id="wbBookBar"><span class="wb-loading">读取世界书…</span></div>
        <div class="wb-grid">
          <aside class="wb-side">
            <div class="wb-search-row">
              <input class="field-input" id="wbSearch" type="search" placeholder="搜索标题 / 关键词 / 正文" aria-label="搜索世界书条目">
              <button class="ghost-btn" type="button" data-wb-new-entry>新建条目</button>
            </div>
            <div class="wb-count" id="wbEntryCount">—</div>
            <div class="wb-list" id="wbEntryList"></div>
          </aside>
          <section class="wb-pane" id="wbPane"><div class="wb-empty wb-pane-empty"><b>读取中…</b></div></section>
        </div>
        <div class="wb-foot"><span id="wbState">已保存</span><span>保存后写回世界书文件，条目顺序保持不变。</span></div>
      </div>`;
}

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
