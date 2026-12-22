// 世界书编辑器 · 书栏、条目列表、条目表单与编辑器骨架渲染。
import { escapeAttr, escapeHtml, html, trustedHtml } from "./api.ts";
import { pageItems } from "./list-paging.ts";
import { $ } from "./dom.ts";
import { LORE_KINDS } from "../lore-kinds.ts";
import type { WorldEntry, WorldRecord } from "./types.ts";

export interface WorldBookFile {
  entries?: Record<string, WorldEntry> | WorldEntry[];
  [key: string]: unknown;
}

export interface DraftEntry {
  mapKey: string;
  entry: WorldEntry;
}

export interface EditorState {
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

export function numberValue(value: unknown, fallback: number): number {
  const n = Number(value);
  return Number.isFinite(n) ? n : fallback;
}

export function textValue(value: unknown): string {
  return typeof value === "string" ? value : value == null ? "" : String(value);
}

export function keyList(value: unknown): string[] {
  if (Array.isArray(value)) return value.map((item) => String(item)).filter(Boolean);
  if (typeof value === "string") return splitKeys(value);
  return [];
}

export function splitKeys(value: string): string[] {
  return value
    .split(/[,，、\n]/)
    .map((item) => item.trim())
    .filter(Boolean);
}


export function entryTitle(entry: WorldEntry): string {
  const title = textValue(entry.comment).trim();
  if (title) return title;
  const key = keyList(entry.key)[0];
  return key ? key : `条目 ${entry.uid ?? "—"}`;
}

export function entryKeys(entry: WorldEntry): string {
  return keyList(entry.key).join(" / ") || "无关键词";
}


export function positionLabel(value: unknown): string {
  const position = numberValue(value, 0);
  return {
    0: "角色定义前",
    1: "角色定义后",
    2: "作者注释前",
    3: "作者注释后",
    4: "指定深度",
  }[position] || `位置 ${position}`;
}


export function createWorldbookView(deps: {
  getEditor: () => EditorState | null;
  currentDraft: () => DraftEntry | null;
  updateStatus: () => void;
}) {
  const { getEditor, currentDraft, updateStatus } = deps;
function renderBookBar(): void {
  const editor = getEditor();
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
  const editor = getEditor();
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
  const editor = getEditor();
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
  const editor = getEditor();
  if (!editor) return;
  const pane = $("#wbPane");
  if (!pane) return;
  const draft = currentDraft();
  if (!draft) {
    pane.innerHTML = html`<div class="wb-empty wb-pane-empty"><b>选择左侧条目编辑</b><span>关键词、正文、注入位置和递归规则都在这里；保存后写回世界书文件。</span></div>`;
    return;
  }
  const entry = draft.entry;
  const uid = numberValue(entry.uid, 0);
  const position = numberValue(entry.position, 0);
  const useProbability = entry.useProbability !== false;
  const delayLevel = numberValue(entry.delayUntilRecursion, 0);
  const content = textValue(entry.content);
const checkbox = (field: string, label: string, checked: boolean, hint = "") =>
    html`<label class="wb-check"><input type="checkbox" data-field="${field}"${checked ? " checked" : ""}> <span>${label}</span>${hint ? html`<small>${hint}</small>` : ""}</label>`;
  pane.innerHTML = html`
      <div class="wb-entry-head">
        <div>
          <div class="wb-kicker">条目 ${String(uid)}</div>
          <h4>${entryTitle(entry)}</h4>
        </div>
        <button class="wb-delete" type="button" data-wb-delete="${draft.mapKey}">删除条目</button>
      </div>
      <div class="wb-form-grid">
        <div class="wb-main">
          <label class="wb-field">
            <span>标题 / 备注</span>
            <input class="field-input" type="text" data-field="comment" value="${textValue(entry.comment)}" placeholder="给自己看的标题，例如：断桥的旧约">
          </label>
          <div class="wb-inline">
            <label class="wb-field">
              <span>设定分类 <small>后台「设定」按它归类</small></span>
              <select class="field-input" data-field="kind">
                ${LORE_KINDS.map((item) => html`<option value="${item.key}"${(entry.kind || "") === item.key ? " selected" : ""}>${item.label === "全部" ? "未分类" : item.label}</option>`)}
              </select>
            </label>
            <label class="wb-field">
              <span>标签 <small>逗号分隔，仅后台筛选</small></span>
              <input class="field-input" type="text" data-field="tags" value="${(entry.tags || []).join(", ")}" placeholder="例如：主线, 已销毁">
            </label>
          </div>
          <label class="wb-field">
            <span>关键词 <small>逗号分隔；命中任一即激活</small></span>
            <input class="field-input" type="text" data-field="key" value="${keyList(entry.key).join(", ")}" placeholder="断桥, 旧约, 北境">
          </label>
          <label class="wb-field">
            <span>次级关键词 <small>与关键词同时命中的过滤条件</small></span>
            <input class="field-input" type="text" data-field="keysecondary" value="${keyList(entry.keysecondary).join(", ")}" placeholder="可选，例如：沈照微">
          </label>
          <label class="wb-field">
            <span>正文 <small id="wbContentCount">${content.length} 字符</small></span>
            <textarea class="field-input" data-field="content" rows="12" placeholder="这一段会原样注入上下文。可以写设定、人物关系、地点规则、历史事件。">${content}</textarea>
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
                ].map(([value, label]) => html`<option value="${value}"${position === value ? " selected" : ""}>${label}</option>`)}
              </select>
            </label>
            <div class="wb-inline">
              <label class="wb-field wb-field-tight"><span>深度</span><input class="field-input" type="number" min="0" max="999" data-field="depth" value="${numberValue(entry.depth, 4)}"${position === 4 ? "" : " disabled"}></label>
              <label class="wb-field wb-field-tight"><span>角色</span><select class="field-input" data-field="role"${position === 4 ? "" : " disabled"}>
                ${[[0, "system"], [1, "user"], [2, "assistant"]].map(([value, label]) => html`<option value="${value}"${numberValue(entry.role, 0) === value ? " selected" : ""}>${label}</option>`)}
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
              <label class="wb-field wb-field-tight"><span>自动化 ID</span><input class="field-input" type="text" data-field="automationId" value="${textValue(entry.automationId)}" placeholder="可选"></label>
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


  return { renderBookBar, renderList, updateRow, renderPane, renderEditor, setEditorBody };
}