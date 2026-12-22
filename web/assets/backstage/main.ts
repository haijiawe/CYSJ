import { EVENTS } from "../events.ts";
// 后台：八块资源管理。恢复版只保留这条可运行的实现，旧的分模块面板
// 仍留在目录里作为历史参考，但不再被加载，避免缺失依赖把整个入口拖成 404。
import {
  apiUrl,
  escapeHtml,
  html,
  trustedHtml,
  getJSON,
  postJSON,
  putJSON,
  providerDisplayName,
  withToken,
  toast,
} from "./core.ts";
import { SCOPE_EVENT, currentWorld, inWorld, loadOwnerWorlds, loadWorldNames, ownerWorld, renderWorldScope, rowsByWorld } from "./scope.ts";
import { mountMemoryBoard } from "./memory-board.ts";
import { mountWorldSettings } from "./world-settings.ts";
import { mountCharacterAssets } from "./character-assets.ts";
import { assetUrl, downloadFile, errorMessage } from "../shared.ts";
import { askConfirm, askText } from "../dialog-overlay.ts";
import {
  ensureStyles,
  send,
  ShellView,
  shell,
  FieldOptions,
  field,
  formatStamp,
  pickJsonFile,
  readJsonFile,
  safeFilename,
  textValue,
  empty,
  errorBox,
  firstChar,
  characterAvatarUrl,
  linesOf,
  jsonOf,
  TTS_VOICES,
  voiceOptions,
  imageFileToPng,
} from "./kit.ts";
import {
  SceneChatRow,
  SceneSelection,
  SceneValue,
  SceneBelief,
  SceneCausalBeat,
  SceneOffscreenBeat,
  ScenePlan,
  SceneState,
  scene,
  sceneKey,
  sceneSelection,
  scenePath,
  sceneRows,
  BeliefFieldOptions,
  beliefField,
  beliefCard,
  sceneLedgerCard,
  sceneDetail,
  renderScene,
  loadScene,
  loadSceneState,
  sceneFormValue,
  splitList,
  splitLines,
  saveScene,
  bindScene,
} from "./scene-panel.ts";
import type {
  ActorRecord,
  CharacterCard,
  DepthPrompt,
  GroupRecord,
  ModelCatalogEntry,
  QuickReply,
  WorldRecord,
} from "../app/types.ts";

const esc = escapeHtml;

/// 扩展清单。
interface ExtensionItem {
  id: string;
  label?: string;
  enabled?: boolean;
  builtin?: boolean;
  description?: string;
  endpoints?: string[];
  [key: string]: unknown;
}

interface ExtensionsData {
  extensions?: ExtensionItem[];
  summary?: { enabled?: number; total?: number };
  [key: string]: unknown;
}

/// 快捷回复与正则规则。
interface RegexRule {
  id: string;
  name?: string;
  pattern?: string;
  replacement?: string;
  enabled?: boolean;
  target?: string;
  /// 历史深度范围：1 = 最近一条历史消息；max_depth = 0 表示只作用于当前消息。
  min_depth?: number;
  max_depth?: number;
  /// 只影响显示：后端既不套进 prompt，也不改写落盘正文，由前端渲染时执行。
  display_only?: boolean;
  /// 只在拼提示词（世界书/历史/当前输入副本）时生效，不改落盘正文与显示。
  prompt_only?: boolean;
  /// 用户编辑已保存消息并保存时重新套用（默认 false）。
  run_on_edit?: boolean;
  [key: string]: unknown;
}




import { bindCharacters, loadCharacters, type CharacterCustomFieldRow, type CharacterDraft, type ConsistencyIssue, type ConsistencyReport, type NovelProjectSummary, type WorldBookDetail } from "./characters-panel.ts";

const worlds: {
  list: WorldRecord[];
  name: string;
  book: WorldBookDetail | null;
  view: "book" | "memory";
  consistency: ConsistencyReport | null;
  consistencyLoading: boolean;
  consistencyError: string;
  consistencyScope: "world" | "project";
  consistencyProjectId: string;
  consistencyText: string;
  projects: NovelProjectSummary[];
} = {
  list: [],
  name: "",
  book: null,
  view: "book",
  consistency: null,
  consistencyLoading: false,
  consistencyError: "",
  consistencyScope: "world",
  consistencyProjectId: "",
  consistencyText: "",
  projects: [],
};

function consistencyEvidenceText(item: ConsistencyIssue): string {
  const evidence = item.evidence || {};
  if (typeof evidence.snippet === "string" && evidence.snippet.trim()) return `原文：${evidence.snippet}`;
  if (Array.isArray(evidence.entries)) return `涉及条目：${evidence.entries.map((entry) => String(entry)).join("、")}`;
  if (Array.isArray(evidence.ids)) return `涉及记忆：${evidence.ids.map((id) => String(id)).join("、")}`;
  return item.code;
}

function consistencyCard(): string {
  if (worlds.consistencyLoading) {
    return `<section class="bsx-note" data-role="world-consistency" aria-live="polite">正在核对触发词、条目正文、角色与记忆…</section>`;
  }
  if (worlds.consistencyError) {
    return `<section class="bsx-note" data-role="world-consistency">检查失败：${esc(worlds.consistencyError)}</section>`;
  }
  const report = worlds.consistency;
  if (!report) return "";
  const checked = report.checked || {};
  const summary: string[] = [];
  if (checked.world_entries != null) summary.push(`${String(checked.world_entries)} 条世界书设定`);
  if (checked.project_entries != null) summary.push(`${String(checked.project_entries)} 条草稿设定`);
  if (checked.characters != null) summary.push(`${String(checked.characters)} 位角色`);
  if (checked.project_characters != null) summary.push(`${String(checked.project_characters)} 位草稿角色`);
  if (checked.memories != null) summary.push(`${String(checked.memories)} 条记忆`);
  if (checked.text_chars != null) summary.push(`待检正文 ${String(checked.text_chars)} 字`);
  const severityLabel = (severity: string) => (severity === "error" ? "错误" : severity === "warning" ? "提醒" : "提示");
  const severityGlyph = (severity: string) => (severity === "error" ? "错" : severity === "warning" ? "醒" : "提");
  const rows = report.issues.length
    ? report.issues
        .map((item) => `<div class="bsx-row" data-consistency-severity="${esc(item.severity)}">
        <span class="bsx-avatar">${severityGlyph(item.severity)}</span>
        <span class="bsx-row-text"><b>${severityLabel(item.severity)} · ${esc(item.message)}</b><small>${esc(consistencyEvidenceText(item))}</small></span>
      </div>`)
        .join("")
    : `<p class="sub">没有发现规则层面的冲突、重复或缺口。</p>`;
  return `<section class="bsx-note" data-role="world-consistency" aria-label="一致性检查结果">
    <div><h4>一致性检查 · ${report.ok ? "没有硬伤" : "有错误项"}</h4><p class="sub">严重 ${report.counts.error} · 提醒 ${report.counts.warning} · 提示 ${report.counts.info}${summary.length ? ` · 已检查 ${summary.join("、")}` : ""}</p></div>
    ${rows}
  </section>`;
}

function consistencyControls(): string {
  const projectMode = worlds.consistencyScope === "project";
  const selectedProject = worlds.consistencyProjectId || (projectMode ? worlds.projects[0]?.id || "" : "");
  const projectOptions = worlds.projects.length
    ? worlds.projects
        .map((project) => {
          const meta = [
            project.adopted_world ? `世界：${project.adopted_world}` : "",
            typeof project.chapter_count === "number" ? `${project.chapter_count} 章` : "",
          ].filter(Boolean);
          return `<option value="${esc(project.id)}" ${project.id === selectedProject ? "selected" : ""}>${esc(project.title || project.id)}${meta.length ? `（${esc(meta.join(" · "))}）` : ""}</option>`;
        })
        .join("")
    : `<option value="">暂无小说草稿</option>`;
  return `<section class="bsx-world-profile" data-role="world-consistency-controls" aria-label="一致性检查范围">
    <div><h4>一致性检查范围</h4><p class="sub">世界书范围检查已保存设定；小说草稿范围读取项目绑定的世界书、角色与场景文本。待检正文可选，小说草稿范围留空时检查草稿全文。</p></div>
    <div class="bsx-grid">
      <div class="bsx-field">
        <label for="consistencyScope">检查范围</label>
        <select id="consistencyScope" data-role="consistency-scope">
          <option value="world" ${projectMode ? "" : "selected"}>当前世界书</option>
          <option value="project" ${projectMode ? "selected" : ""}>小说草稿 + 待检正文</option>
        </select>
      </div>
      <div class="bsx-field" data-role="consistency-project-field" ${projectMode ? "" : "hidden"}>
        <label for="consistencyProject">小说项目</label>
        <select id="consistencyProject" data-role="consistency-project" ${worlds.projects.length ? "" : "disabled"}>${projectOptions}</select>
      </div>
    </div>
    <div class="bsx-field">
      <label for="consistencyText">待检正文（可选）</label>
      <textarea id="consistencyText" data-role="consistency-text" rows="3" placeholder="粘贴要检查的正文片段；小说草稿范围留空时使用草稿正文">${esc(worlds.consistencyText)}</textarea>
    </div>
  </section>`;
}

function syncConsistencyUi(panel: HTMLElement): void {
  const host = panel.querySelector<HTMLElement>('[data-role="world-consistency-host"]');
  if (host) host.innerHTML = trustedHtml(consistencyCard());
  const projectField = panel.querySelector<HTMLElement>('[data-role="consistency-project-field"]');
  if (projectField) projectField.hidden = worlds.consistencyScope !== "project";
  const button = panel.querySelector<HTMLButtonElement>('[data-act="world-consistency"]');
  if (button) {
    button.disabled = worlds.consistencyLoading;
    button.textContent = worlds.consistencyLoading ? "检查中…" : "一致性检查";
  }
}

interface WorldCustomFieldRow {
  key: string;
  value: string;
  note: string;
}

function worldCustomRowHtml(row: WorldCustomFieldRow) {
  return `<div class="bsx-custom-row" data-world-custom-row>
    <input type="text" data-custom-key value="${esc(row.key)}" placeholder="字段名，例如 灵气等级" aria-label="自定义字段名" autocomplete="off" />
    <input type="text" data-custom-value value="${esc(row.value)}" placeholder="内容，例如 炼气→筑基→金丹" aria-label="自定义字段内容" autocomplete="off" />
    <input type="text" data-custom-note value="${esc(row.note)}" placeholder="备注（可选）" aria-label="自定义字段备注" autocomplete="off" />
    <button class="bsx-btn danger" type="button" data-act="world-custom-remove">删除</button>
  </div>`;
}

function worldCustomRowsHtml(rows: WorldCustomFieldRow[]) {
  if (!rows.length) return `<p class="bsx-custom-empty">还没有自定义字段。可添加“灵气等级”“科技水平”等本世界专属字段。</p>`;
  return rows.map(worldCustomRowHtml).join("");
}

function worldCustomFields(book: WorldBookDetail): WorldCustomFieldRow[] {
  const raw = book.custom_fields;
  if (!Array.isArray(raw)) return [];
  return raw
    .filter((item): item is Record<string, unknown> => !!item && typeof item === "object" && !Array.isArray(item))
    .map((item) => ({
      key: String(item.key ?? "").trim(),
      value: String(item.value ?? "").trim(),
      note: String(item.note ?? "").trim(),
    }))
    .filter((row) => row.key || row.value || row.note);
}

function worldProfileFromPanel(panel: HTMLElement, base: WorldBookDetail): WorldBookDetail {
  const value = (name: string) => panel.querySelector<HTMLInputElement | HTMLTextAreaElement>(`[name="${name}"]`)?.value ?? "";
  const customRows = Array.from(panel.querySelectorAll<HTMLElement>("[data-world-custom-row]"))
    .map((row) => ({
      key: (row.querySelector<HTMLInputElement>("[data-custom-key]")?.value ?? "").trim(),
      value: (row.querySelector<HTMLInputElement>("[data-custom-value]")?.value ?? "").trim(),
      note: (row.querySelector<HTMLInputElement>("[data-custom-note]")?.value ?? "").trim(),
    }))
    .filter((row) => row.key || row.value || row.note);
  return {
    ...base,
    genre: value("world-genre").trim(),
    summary: value("world-summary").trim(),
    era: value("world-era").trim(),
    tone: value("world-tone").trim(),
    tags: value("world-tags").split(/[,，、\n]/).map((item) => item.trim()).filter(Boolean),
    custom_fields: customRows,
  };
}

function renderWorlds(panel: HTMLElement) {
  const list = worlds.list || [];
  const rows = list.length
    ? list.map((item) => {
        const genre = typeof item.genre === "string" ? item.genre.trim() : "";
        return `
      <button class="bsx-row ${item.name === worlds.name ? "active" : ""}" type="button" data-world="${esc(item.name)}">
        <span class="bsx-avatar">${esc(firstChar(item.name))}</span>
        <span class="bsx-row-text"><b>${esc(item.name)}</b><small>${esc(String(item.entries ?? 0))} 条设定${genre ? ` · ${esc(genre)}` : ""}</small></span>
      </button>`;
      }).join("")
    : empty("还没有世界书", "可去设定师「世界」生成，或新建一本世界书后添加条目。");
  const view: "book" | "memory" = worlds.view === "memory" ? "memory" : "book";
  const subTabs = worlds.book
    ? `<div class="bsx-tabs" role="tablist" aria-label="世界书详情">
        <button class="bsx-tab ${view === "book" ? "active" : ""}" type="button" role="tab" aria-selected="${view === "book" ? "true" : "false"}" data-world-view="book">世界书</button>
        <button class="bsx-tab ${view === "memory" ? "active" : ""}" type="button" role="tab" aria-selected="${view === "memory" ? "true" : "false"}" data-world-view="memory">世界记忆</button>
      </div>`
    : "";
  const detail = worlds.book
    ? view === "memory"
      ? `${subTabs}<div class="bsx-mem-host" data-role="world-memory"></div>`
      : `${subTabs}
      <div class="bsx-detail-head">
        <div><h3>${esc(worlds.name)}</h3><span class="sub">世界资料 + 设定条目 · JSON 按 entries 对象写入</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="world-new">新建</button>
          <button class="bsx-btn" type="button" data-act="world-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="world-export">导出</button>
          <button class="bsx-btn" type="button" data-act="world-consistency" title="检查当前世界书、小说草稿或一段待检正文；有未保存改动请先保存">一致性检查</button>
          <button class="bsx-btn danger" type="button" data-act="world-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="world-save">保存</button>
        </div>
      </div>
      ${consistencyControls()}
      <div data-role="world-consistency-host">${consistencyCard()}</div>
      <section class="bsx-world-profile" data-role="world-profile" aria-label="世界资料">
        <div><h4>世界资料</h4><p class="sub">通用字段所有世界共用；题材不设限，特殊规则写进自定义字段，方便 Agent 按题材创造。</p></div>
        <div class="bsx-grid">
          ${field("题材 / 类型", "world-genre", typeof worlds.book.genre === "string" ? worlds.book.genre : "", { placeholder: "修仙、现代、末世或自创题材" })}
          ${field("时代与舞台", "world-era", typeof worlds.book.era === "string" ? worlds.book.era : "", { placeholder: "例如：灵气复苏三百年后" })}
          ${field("基调与氛围", "world-tone", typeof worlds.book.tone === "string" ? worlds.book.tone : "", { placeholder: "例如：克制、悬疑、冷幽默" })}
          ${field("标签（逗号分隔）", "world-tags", Array.isArray(worlds.book.tags) ? worlds.book.tags.join("、") : "", { placeholder: "东方玄幻, 宗门" })}
        </div>
        ${field("一句话简介", "world-summary", typeof worlds.book.summary === "string" ? worlds.book.summary : "", { textarea: true, rows: 2 })}
        <div class="bsx-field">
          <label>自定义字段</label>
          <div class="bsx-custom-rows" data-role="world-custom-rows">${worldCustomRowsHtml(worldCustomFields(worlds.book))}</div>
          <div><button class="bsx-btn" type="button" data-act="world-custom-add">+ 添加自定义字段</button></div>
        </div>
      </section>
      <p class="bsx-note">键名是条目 UID，值是世界书条目。可以直接改 JSON；保存前会校验对象结构。</p>
      <textarea class="bsx-json" id="bsx-world-json" name="world-json" aria-label="世界书 entries JSON" data-role="world-json" spellcheck="false">${esc(JSON.stringify(worlds.book.entries || {}, null, 2))}</textarea>`
    : `<div class="bsx-detail-head"><div><h3>世界书</h3><span class="sub">选择左侧世界书，或新建一本</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button></div></div>`;
  panel.innerHTML = trustedHtml(shell({ kicker: "World", title: "世界书", count: `${list.length} 本`, rows, detail }));
  if (view === "memory" && worlds.book && worlds.name) {
    const host = panel.querySelector<HTMLElement>('[data-role="world-memory"]');
    if (host) void mountMemoryBoard(host, { worldId: worlds.name, title: worlds.name });
  }
}

async function loadWorlds(panel: HTMLElement) {
  panel.innerHTML = html`<div class="bsx-loading">读取世界书…</div>`;
  worlds.consistency = null;
  worlds.consistencyError = "";
  worlds.consistencyLoading = false;
  worlds.consistencyScope = "world";
  worlds.consistencyProjectId = "";
  worlds.consistencyText = "";
  worlds.list = await getJSON<WorldRecord[]>("api/worlds");
  try {
    const response = await getJSON<{ projects?: NovelProjectSummary[] }>("api/creator/novel/projects");
    worlds.projects = Array.isArray(response?.projects) ? response.projects : [];
  } catch {
    worlds.projects = [];
  }
  const scopeWorld = currentWorld();
  const hasScopeBook = !!scopeWorld && worlds.list.some((item) => item.name === scopeWorld);
  if (hasScopeBook && worlds.name !== scopeWorld) {
    worlds.name = scopeWorld;
    worlds.book = null;
  }
  if (worlds.name && !worlds.list.some((item) => item.name === worlds.name)) worlds.book = null;
  if (!worlds.book && worlds.list.length) {
    const fallback = hasScopeBook ? scopeWorld : worlds.list[0].name;
    worlds.name = fallback;
    worlds.book = await getJSON<WorldBookDetail>(`api/worlds/${encodeURIComponent(worlds.name)}`);
  }
  renderWorlds(panel);
}

function bindWorlds(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const viewButton = target.closest<HTMLElement>("[data-world-view]");
    if (viewButton && panel.contains(viewButton)) {
      worlds.view = viewButton.dataset.worldView === "memory" ? "memory" : "book";
      renderWorlds(panel);
      return;
    }
    const row = target.closest<HTMLElement>("[data-world]");
    if (row && panel.contains(row)) {
      try {
        worlds.name = row.dataset.world || "";
        worlds.consistency = null;
        worlds.consistencyError = "";
        worlds.consistencyScope = "world";
        worlds.consistencyProjectId = "";
        worlds.consistencyText = "";
        worlds.book = await getJSON<WorldBookDetail>(`api/worlds/${encodeURIComponent(worlds.name)}`);
        renderWorlds(panel);
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "world-custom-add" && worlds.book) {
      const host = panel.querySelector<HTMLElement>('[data-role="world-custom-rows"]');
      if (!host) return;
      host.querySelector(".bsx-custom-empty")?.remove();
      host.insertAdjacentHTML("beforeend", worldCustomRowHtml({ key: "", value: "", note: "" }));
      return;
    }
    if (act === "world-custom-remove" && worlds.book) {
      const row = target.closest<HTMLElement>("[data-world-custom-row]");
      const host = row?.parentElement;
      row?.remove();
      if (host && !host.querySelector("[data-world-custom-row]")) {
        host.innerHTML = trustedHtml(worldCustomRowsHtml([]));
      }
      return;
    }
    if (act === "world-consistency" && worlds.name) {
      const scopeSelect = panel.querySelector<HTMLSelectElement>('[data-role="consistency-scope"]');
      const projectSelect = panel.querySelector<HTMLSelectElement>('[data-role="consistency-project"]');
      const textarea = panel.querySelector<HTMLTextAreaElement>('[data-role="consistency-text"]');
      const scope = scopeSelect?.value === "project" ? "project" : "world";
      const projectId = scope === "project" ? (projectSelect?.value || worlds.consistencyProjectId).trim() : "";
      if (scope === "project" && !projectId) {
        worlds.consistency = null;
        worlds.consistencyError = "请选择小说草稿";
        syncConsistencyUi(panel);
        return;
      }
      worlds.consistencyScope = scope;
      worlds.consistencyProjectId = projectId;
      worlds.consistencyText = textarea?.value ?? worlds.consistencyText;
      worlds.consistencyLoading = true;
      worlds.consistencyError = "";
      syncConsistencyUi(panel);
      const body: Record<string, unknown> = scope === "project" ? { project_id: projectId } : { world: worlds.name };
      const text = worlds.consistencyText.trim();
      if (text) body.text = text;
      try {
        worlds.consistency = await postJSON<ConsistencyReport>("api/creator/consistency/check", body);
      } catch (err) {
        worlds.consistency = null;
        worlds.consistencyError = errorMessage(err);
      } finally {
        worlds.consistencyLoading = false;
        syncConsistencyUi(panel);
      }
      return;
    }
    if (act === "world-import") {
      try {
        const file = await pickJsonFile();
        if (!file) return;
        const rawValue = await readJsonFile(file);
        const raw = rawValue && typeof rawValue === "object" && !Array.isArray(rawValue)
          ? rawValue as Record<string, unknown>
          : null;
        const hasEnvelope = !!raw && !!raw.entries && typeof raw.entries === "object" && !Array.isArray(raw.entries);
        const entries = raw ? (hasEnvelope ? raw.entries : raw) : null;
        if (!entries || typeof entries !== "object" || Array.isArray(entries)) {
          throw new Error("世界书 JSON 必须是 { entries: {...} } 或条目对象");
        }
        const profile: Record<string, unknown> = {};
        if (raw && hasEnvelope) {
          for (const key of ["genre", "summary", "era", "tone", "tags", "custom_fields"]) {
            if (raw[key] !== undefined) profile[key] = raw[key];
          }
        }
        const fallbackName = file.name.replace(/\.json$/i, "");
        const name = String(raw?.name || fallbackName || "导入世界书").trim();
        if (worlds.list?.some((item) => item.name === name) && !(await askConfirm(`世界书「${name}」已存在，覆盖？`, { title: "覆盖世界书", confirmLabel: "覆盖" }))) {
          return;
        }
        await postJSON(`api/worlds/${encodeURIComponent(name)}`, { ...profile, entries });
        worlds.name = name;
        worlds.book = { ...profile, entries: entries as Record<string, unknown> };
        await loadWorlds(panel);
        toast(`世界书「${name}」已导入 ${Object.keys(entries).length} 条`);
      } catch (err) {
        toast(`导入世界书失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "world-export" && worlds.name) {
      try {
        await downloadFile(
          `api/worlds/${encodeURIComponent(worlds.name)}/export`,
          safeFilename(worlds.name, "world"),
        );
      } catch (err) {
        toast(`导出世界书失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "world-new") {
      const name = await askText({ title: "新建世界书", message: "世界书名称（会作为文件名）", placeholder: "例如：主线世界", confirmLabel: "创建" });
      if (!name) return;
      try {
        const saved = await postJSON<{ name?: string }>(`api/worlds/${encodeURIComponent(name.trim())}`, { entries: {} });
        worlds.name = saved.name || name.trim();
        worlds.book = { entries: {} };
        await loadWorlds(panel);
        toast("世界书已创建");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
    if (act === "world-save" && worlds.name) {
      try {
        const raw = textValue(panel, '[data-role="world-json"]') || "{}";
        const entries: unknown = JSON.parse(raw);
        if (!entries || typeof entries !== "object" || Array.isArray(entries)) throw new Error("entries 必须是对象");
        const profile = worldProfileFromPanel(panel, worlds.book || {});
        const savedBook = { ...profile, entries: entries as Record<string, unknown> };
        await putJSON(`api/worlds/${encodeURIComponent(worlds.name)}`, savedBook);
        worlds.book = savedBook;
        await loadWorlds(panel);
        toast("世界书已保存");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
    if (act === "world-delete" && worlds.name) {
      if (!(await askConfirm(`删除世界书「${worlds.name}」？`, { title: "删除世界书", confirmLabel: "删除" }))) return;
      try {
        await send("DELETE", `api/worlds/${encodeURIComponent(worlds.name)}`);
        worlds.name = "";
        worlds.book = null;
        await loadWorlds(panel);
        toast("世界书已删除");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
  });
  panel.addEventListener("change", (event) => {
    const target = event.target as HTMLElement;
    if (target.matches('[data-role="consistency-scope"]')) {
      const select = target as HTMLSelectElement;
      worlds.consistencyScope = select.value === "project" ? "project" : "world";
      if (worlds.consistencyScope === "project" && !worlds.consistencyProjectId && worlds.projects.length) {
        worlds.consistencyProjectId = worlds.projects[0].id;
      }
      const projectSelect = panel.querySelector<HTMLSelectElement>('[data-role="consistency-project"]');
      if (projectSelect && worlds.consistencyScope === "project" && !projectSelect.value && worlds.consistencyProjectId) {
        projectSelect.value = worlds.consistencyProjectId;
      }
      syncConsistencyUi(panel);
      return;
    }
    if (target.matches('[data-role="consistency-project"]')) {
      worlds.consistencyProjectId = (target as HTMLSelectElement).value;
    }
  });
  panel.addEventListener("input", (event) => {
    const target = event.target as HTMLElement;
    if (target.matches('[data-role="consistency-text"]')) {
      worlds.consistencyText = (target as HTMLTextAreaElement).value;
    }
  });
}

// ── 群像 ────────────────────────────────────────────────────────────
const groups: { list: GroupRecord[]; id: string; group: GroupRecord | null; view: "detail" | "memory" } = { list: [], id: "", group: null, view: "detail" };

interface GroupCustomFieldRow {
  key: string;
  value: string;
  note: string;
}

function groupCustomRowHtml(row: GroupCustomFieldRow = { key: "", value: "", note: "" }) {
  return `<div class="bsx-custom-row" data-group-cf-row>
    <input type="text" data-group-cf-key value="${esc(row.key)}" placeholder="字段名，例如 天气规则 / 暗线" aria-label="场景自定义字段名" autocomplete="off" />
    <input type="text" data-group-cf-value value="${esc(row.value)}" placeholder="内容" aria-label="场景自定义字段内容" autocomplete="off" />
    <input type="text" data-group-cf-note value="${esc(row.note)}" placeholder="备注（可选）" aria-label="场景自定义字段备注" autocomplete="off" />
    <button class="bsx-btn danger" type="button" data-act="group-cf-remove">删除</button>
  </div>`;
}

function groupCustomFieldsFromPanel(panel: HTMLElement): GroupCustomFieldRow[] {
  return Array.from(panel.querySelectorAll<HTMLElement>("[data-group-cf-row]"))
    .map((row) => ({
      key: (row.querySelector<HTMLInputElement>("[data-group-cf-key]")?.value ?? "").trim(),
      value: (row.querySelector<HTMLInputElement>("[data-group-cf-value]")?.value ?? "").trim(),
      note: (row.querySelector<HTMLInputElement>("[data-group-cf-note]")?.value ?? "").trim(),
    }))
    .filter((row) => row.key || row.value || row.note);
}

function renderGroups(panel: HTMLElement) {
  const all = groups.list || [];
  const list = all.filter((item) => inWorld(item.world_id || ""));
  const rows = list.length
    ? rowsByWorld(list, (item) => item.world_id || "", (item) => `
      <button class="bsx-row ${item.id === groups.id ? "active" : ""}" type="button" data-group="${esc(item.id)}">
        <span class="bsx-avatar">${esc(firstChar(item.name))}</span>
        <span class="bsx-row-text"><b>${esc(item.name || item.id)}</b><small>${esc(String((item.members || []).length))} 位成员</small></span>
      </button>`)
    : currentWorld()
      ? empty(`${currentWorld()} 还没有群像`, "群像要在这场世界里成团；切换「全部世界」可以看其它世界，或回舞台用设定师生成。")
      : empty("还没有群像", "群像会结合多个角色生成；请先确认角色库里已有角色。");
  const canMemory = !!groups.id;
  const view: "detail" | "memory" = canMemory && groups.view === "memory" ? "memory" : "detail";
  const subTabs = canMemory
    ? `<div class="bsx-tabs" role="tablist" aria-label="群像详情">
        <button class="bsx-tab ${view === "detail" ? "active" : ""}" type="button" role="tab" aria-selected="${view === "detail" ? "true" : "false"}" data-group-view="detail">群像配置</button>
        <button class="bsx-tab ${view === "memory" ? "active" : ""}" type="button" role="tab" aria-selected="${view === "memory" ? "true" : "false"}" data-group-view="memory">群记忆</button>
      </div>`
    : "";
  const cfg: Partial<GroupRecord> = groups.group || {};
  const sceneProfile = cfg.scene_profile || {};
  const sceneCustomRows = (sceneProfile.custom_fields || [])
    .map((row: { key?: unknown; value?: unknown; note?: unknown }) => ({ key: String(row.key ?? ""), value: String(row.value ?? ""), note: String(row.note ?? "") }))
    .filter((row) => row.key || row.value || row.note);
  const groupField = (label: string, key: string, value: unknown, opts: { textarea?: boolean; rows?: number; placeholder?: string } = {}) => {
    const options: FieldOptions = { ...opts };
    return field(label, `group-${key}`, String(value ?? ""), options).replace(`name="group-${key}"`, `name="group-${key}" data-group-field="${key}"`);
  };
  const sceneField = (label: string, key: string, value: unknown, opts: { textarea?: boolean; rows?: number; placeholder?: string } = {}) => {
    const options: FieldOptions = { ...opts };
    return field(label, `scene-${key}`, String(value ?? ""), options).replace(`name="scene-${key}"`, `name="scene-${key}" data-scene-field="${key}"`);
  };
  const groupConfig = `
      <div class="bsx-detail-head">
        <div><h3>${esc(cfg.name || groups.id)}</h3><span class="sub">群像 / 场景 · ${esc(groups.id)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="group-import">导入群像</button>
          <button class="bsx-btn" type="button" data-act="group-export">导出群像</button>
          <button class="bsx-btn danger" type="button" data-act="group-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="group-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">上方是常用基础资料，保存时写回群像配置；下方 JSON 仍可编辑成员、发言策略等进阶字段。至少保留一位成员；成员是角色卡 id。</p>
      <section class="bsx-world-profile" data-role="group-profile" aria-label="群像基础资料">
        <div><h4>基础资料</h4></div>
        <div class="bsx-grid">
          ${groupField("名称", "name", cfg.name)}
          ${groupField("所属世界", "world_id", cfg.world_id || "", { placeholder: "留空表示独立群像" })}
          ${groupField("场景名", "scene_name", cfg.scene_name || "", { placeholder: "例如：东廊灯影台" })}
        </div>
        ${groupField("场景提示文本（会进入提示词）", "scenario", cfg.scenario || "", { textarea: true, rows: 3 })}
        <div><h4>场景资料</h4><p class="sub">结构化记录地点、时间、氛围、目标与出入条件，方便筛选和后续配置编辑；不替代上方场景提示文本。</p></div>
        <div class="bsx-grid">
          ${sceneField("地点", "place", sceneProfile.place || "", { placeholder: "例如：云海山门·东廊灯影台" })}
          ${sceneField("时间", "time", sceneProfile.time || "", { placeholder: "例如：夜巡时分" })}
          ${sceneField("氛围", "mood", sceneProfile.mood || "", { placeholder: "例如：潮湿、压抑" })}
        </div>
        ${sceneField("本场目标", "goal", sceneProfile.goal || "", { textarea: true, rows: 2 })}
        ${sceneField("场景概要", "summary", sceneProfile.summary || "", { textarea: true, rows: 3 })}
        <div class="bsx-grid">
          ${sceneField("入场条件 / 入口", "entry", sceneProfile.entry || "", { textarea: true, rows: 2 })}
          ${sceneField("退场条件 / 出口", "exit", sceneProfile.exit || "", { textarea: true, rows: 2 })}
        </div>
        <div class="bsx-grid">
          ${sceneField("道具 / 环境细节", "props", sceneProfile.props || "", { textarea: true, rows: 2 })}
          ${sceneField("危险 / 禁忌", "danger", sceneProfile.danger || "", { textarea: true, rows: 2 })}
        </div>
        <div class="bsx-field">
          <label>场景自定义字段</label>
          <div class="bsx-custom-rows" data-role="group-custom-rows">${sceneCustomRows.length ? sceneCustomRows.map(groupCustomRowHtml).join("") : `<p class="bsx-custom-empty">还没有自定义字段。可按场景添加“暗线”“规则”等专属信息。</p>`}</div>
          <div><button class="bsx-btn" type="button" data-act="group-cf-add">+ 添加自定义字段</button></div>
        </div>
      </section>
      <p class="bsx-note">进阶 JSON（成员 / 发言策略 / 元数据）：</p>
      <textarea class="bsx-json" id="bsx-group-json" name="group-json" aria-label="群像 JSON" data-role="group-json" spellcheck="false">${esc(JSON.stringify(groups.group || {}, null, 2))}</textarea>`;
  const detail = groups.group
    ? view === "memory"
      ? `${subTabs}<div class="bsx-mem-host" data-role="group-memory"></div>`
      : `${subTabs}${groupConfig}`
    : `<div class="bsx-detail-head"><div><h3>群像</h3><span class="sub">选择左侧群像查看配置</span></div></div>`;
  panel.innerHTML = trustedHtml(shell({
    kicker: "Under World",
    title: "群像",
    count: currentWorld() ? `${list.length} 组 · ${currentWorld()}` : `${list.length} 组`,
    rows,
    detail,
  }));
  if (view === "memory" && groups.id) {
    const host = panel.querySelector<HTMLElement>('[data-role="group-memory"]');
    if (host) void mountMemoryBoard(host, { groupId: groups.id, title: groups.group?.name || groups.id });
  }
}

async function loadGroups(panel: HTMLElement) {
  panel.innerHTML = html`<div class="bsx-loading">读取群像…</div>`;
  groups.list = await getJSON<GroupRecord[]>("api/groups");
  if (groups.id && !groups.list.some((item) => item.id === groups.id)) groups.group = null;
  if (!groups.group && groups.list.length) {
    groups.id = groups.list[0].id;
    groups.group = await getJSON<GroupRecord>(`api/groups/${encodeURIComponent(groups.id)}`);
  }
  renderGroups(panel);
}

function bindGroups(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const viewButton = target.closest<HTMLElement>("[data-group-view]");
    if (viewButton && panel.contains(viewButton)) {
      groups.view = viewButton.dataset.groupView === "memory" ? "memory" : "detail";
      renderGroups(panel);
      return;
    }
    const row = target.closest<HTMLElement>("[data-group]");
    if (row && panel.contains(row)) {
      try {
        groups.id = row.dataset.group || "";
        groups.group = await getJSON<GroupRecord>(`api/groups/${encodeURIComponent(groups.id)}`);
        renderGroups(panel);
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "group-import") {
      try {
        const file = await pickJsonFile();
        if (!file) return;
        const raw = await readJsonFile(file);
        const saved = await postJSON<GroupRecord>("api/groups/import", raw);
        groups.id = saved.id || "";
        groups.group = saved;
        await loadGroups(panel);
        toast(`群像「${saved.name || saved.id}」已导入`);
      } catch (err) {
        toast(`导入群像失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "group-export" && groups.id) {
      try {
        await downloadFile(
          `api/groups/${encodeURIComponent(groups.id)}/export`,
          safeFilename(groups.group?.name || groups.id, "group"),
        );
      } catch (err) {
        toast(`导出群像失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "group-cf-add") {
      const host = panel.querySelector<HTMLElement>('[data-role="group-custom-rows"]');
      if (host) {
        host.querySelector(".bsx-custom-empty")?.remove();
        host.insertAdjacentHTML("beforeend", groupCustomRowHtml());
        host.querySelector<HTMLElement>("[data-group-cf-row]:last-child [data-group-cf-key]")?.focus();
      }
      return;
    }
    const cfRow = target.closest<HTMLElement>("[data-group-cf-row]");
    if (cfRow && act === "group-cf-remove") {
      cfRow.remove();
      return;
    }
    if (act === "group-save" && groups.id) {
      try {
        const raw = textValue(panel, '[data-role="group-json"]') || "{}";
        const group: unknown = JSON.parse(raw);
        if (!group || typeof group !== "object" || Array.isArray(group)) throw new Error("群像必须是对象");
        const parsed = group as GroupRecord;
        if (!Array.isArray(parsed.members) || !parsed.members?.length) throw new Error("群像至少需要一个成员");
        const value = (selector: string) => panel.querySelector<HTMLInputElement | HTMLTextAreaElement>(selector)?.value.trim() ?? "";
        parsed.name = value('[data-group-field="name"]') || parsed.name || "未命名群像";
        parsed.world_id = value('[data-group-field="world_id"]') || null;
        parsed.scene_name = value('[data-group-field="scene_name"]') || undefined;
        parsed.scenario = value('[data-group-field="scenario"]') || undefined;
        parsed.scene_profile = {
          ...(parsed.scene_profile || {}),
          place: value('[data-scene-field="place"]'),
          time: value('[data-scene-field="time"]'),
          mood: value('[data-scene-field="mood"]'),
          goal: value('[data-scene-field="goal"]'),
          summary: value('[data-scene-field="summary"]'),
          entry: value('[data-scene-field="entry"]'),
          exit: value('[data-scene-field="exit"]'),
          props: value('[data-scene-field="props"]'),
          danger: value('[data-scene-field="danger"]'),
          custom_fields: groupCustomFieldsFromPanel(panel),
        };
        groups.group = await putJSON<GroupRecord>(`api/groups/${encodeURIComponent(groups.id)}`, parsed);
        await loadGroups(panel);
        toast("群像已保存");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
    if (act === "group-delete" && groups.id) {
      if (!(await askConfirm(`删除群像「${groups.group?.name || groups.id}」？群会话会一起删除。`, { title: "删除群像", confirmLabel: "删除" }))) return;
      try {
        await send("DELETE", `api/groups/${encodeURIComponent(groups.id)}`);
        groups.id = "";
        groups.group = null;
        await loadGroups(panel);
        toast("群像已删除");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
  });
}

// ── 快捷回复与正则 ──────────────────────────────────────────────────
const actions: { quickReplies: QuickReply[]; regexRules: RegexRule[] } = { quickReplies: [], regexRules: [] };

function renderActions(panel: HTMLElement) {
  panel.innerHTML = html`
    <div class="bsx-two">
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>快捷回复</h3><span class="sub">${actions.quickReplies.length} 条 · 填字或执行命令</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="quick-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / label / message / command / automation_id。command 为空时把 message 填进输入框；非空时按行执行：send / insert / regenerate / continue / swipe / toast / delay。automation_id 匹配世界书条目的 automationId 时，条目激活后自动执行。</p>
        <textarea class="bsx-json" id="bsx-quick-json" name="quick-json" aria-label="快捷回复 JSON" style="min-height:260px" data-role="quick-json" spellcheck="false">${JSON.stringify(actions.quickReplies, null, 2)}</textarea>
      </section>
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>正则规则</h3><span class="sub">${actions.regexRules.length} 条 · 生成前后替换</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="regex-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / name / pattern / replacement / enabled / target / min_depth / max_depth / display_only / prompt_only / run_on_edit。target 可选 user_input / assistant / slash_command（旁白与斜杠命令消息）/ world_info / reasoning / both。depth 省略或为 0 时只改当前这条消息；填 3 表示连同最近三条历史一起改（只改送进 prompt 的副本，不动聊天文件）。display_only 设为 true 时后端完全不碰它，只在工作台渲染消息时执行——适合"把星号换成动作描写""把 OOC 隐藏起来"这类只想换个看法、不想改存档的规则。prompt_only 设为 true 时只在拼提示词时生效（世界书正文、送进 prompt 的历史/当前输入副本；target=world_info 时 atDepth 条目还会按 min_depth/max_depth 过滤条目深度），不改落盘正文与显示。run_on_edit 设为 true 时，用户编辑已保存消息并保存后会重新套用这条规则；默认 false（编辑保存不改写用户输入的内容）。</p>
        <textarea class="bsx-json" id="bsx-regex-json" name="regex-json" aria-label="正则规则 JSON" style="min-height:260px" data-role="regex-json" spellcheck="false">${JSON.stringify(actions.regexRules, null, 2)}</textarea>
      </section>
    </div>`;
}

async function loadActions(panel: HTMLElement) {
  panel.innerHTML = html`<div class="bsx-loading">读取快捷回复与正则…</div>`;
  const [quickReplies, regexRules] = await Promise.all([
    getJSON<QuickReply[]>("api/quick-replies"),
    getJSON<RegexRule[]>("api/regex-rules"),
  ]);
  actions.quickReplies = quickReplies || [];
  actions.regexRules = regexRules || [];
  renderActions(panel);
}

function bindActions(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const act = (event.target as HTMLElement).closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act !== "quick-save" && act !== "regex-save") return;
    const isQuick = act === "quick-save";
    try {
      const raw = textValue(panel, `[data-role="${isQuick ? "quick" : "regex"}-json"]`) || "[]";
      const list: unknown = JSON.parse(raw);
      if (!Array.isArray(list)) throw new Error("必须是数组");
      await putJSON(isQuick ? "api/quick-replies" : "api/regex-rules", list);
      if (isQuick) actions.quickReplies = list as QuickReply[];
      else actions.regexRules = list as RegexRule[];
      renderActions(panel);
      toast("已保存");
    } catch (err) {
      toast(errorMessage(err), true);
    }
  });
}

// ── 扩展 ────────────────────────────────────────────────────────────
const extensions: { data: ExtensionsData | null } = { data: null };

function renderExtensions(panel: HTMLElement) {
  const items = extensions.data?.extensions || [];
  const summary = extensions.data?.summary || {};
  const cards = items.length
    ? html`${items.map((item) => html`
      <article class="bsx-ext ${item.enabled ? "" : "off"}">
        <header>
          <div><b>${item.label || item.id}</b><br><code>${item.id}</code> <span class="bsx-tag">${item.builtin ? "内置" : "外部"}</span></div>
          <button class="bsx-btn ${item.enabled ? "" : "primary"}" type="button" data-ext="${item.id}" data-enabled="${item.enabled ? "1" : "0"}">${item.enabled ? "停用" : "启用"}</button>
        </header>
        <p>${item.description || ""}</p>
        <div class="meta">${(item.endpoints || []).map((endpoint) => html`<span class="bsx-tag">${endpoint}</span>`)}</div>
      </article>`)}`
    : trustedHtml(empty("没有已注册扩展", "扩展通过插件接入，当前环境还没有已注册的扩展。"));
  panel.innerHTML = html`
    <div class="bsx-detail-head">
      <div><h3>扩展</h3><span class="sub">${String(summary.enabled ?? "")} 启用 / ${String(summary.total ?? items.length)} 总计 · 改动即时生效</span></div>
      <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="ext-reload">重新扫描 data/extensions</button></div>
    </div>
    <div class="bsx-ext-grid">${cards}</div>`;
}

async function loadExtensions(panel: HTMLElement) {
  panel.innerHTML = html`<div class="bsx-loading">读取扩展…</div>`;
  extensions.data = await getJSON<ExtensionsData>("api/extensions");
  renderExtensions(panel);
}

function bindExtensions(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "ext-reload") {
      try {
        await postJSON("api/extensions/reload", {});
        await loadExtensions(panel);
        toast("扩展清单已重新扫描");
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    const button = target.closest<HTMLButtonElement>("[data-ext]");
    if (!button || !panel.contains(button)) return;
    const enabled = button.dataset.enabled === "1";
    try {
      await postJSON(`api/extensions/${encodeURIComponent(button.dataset.ext || "")}`, { enabled: !enabled });
      await loadExtensions(panel);
      toast(enabled ? "扩展已停用" : "扩展已启用");
    } catch (err) {
      toast(errorMessage(err), true);
    }
  });
}



// ── 外壳 ────────────────────────────────────────────────────────────
const panelsOf = (root: HTMLElement): Record<string, HTMLElement | null> => ({
  characters: root.querySelector("#panel-characters"),
  worlds: root.querySelector("#panel-worlds"),
  scene: root.querySelector("#panel-scene"),
  lore: root.querySelector("#panel-lore"),
  groups: root.querySelector("#panel-groups"),
  actions: root.querySelector("#panel-actions"),
  extensions: root.querySelector("#panel-extensions"),
});

const loaders: Record<string, (panel: HTMLElement) => Promise<void> | void> = {
  characters: loadCharacters,
  worlds: loadWorlds,
  scene: loadScene,
  lore: mountWorldSettings,
  groups: loadGroups,
  actions: loadActions,
  extensions: loadExtensions,
};

const binders: Record<string, (panel: HTMLElement) => void> = {
  characters: bindCharacters,
  worlds: bindWorlds,
  scene: bindScene,
  lore: () => {},
  groups: bindGroups,
  actions: bindActions,
  extensions: bindExtensions,
};

export function mountBackstage(
  root: HTMLElement,
  { tab = "worlds", onTabChange }: { tab?: string; onTabChange?: (tab: string) => void } = {},
) {
  if (!root) throw new Error("mountBackstage: root is required");
  ensureStyles();
  const panels = panelsOf(root);
  for (const [name, panel] of Object.entries(panels)) {
    if (!panel) throw new Error(`mountBackstage: missing panel-${name}`);
    binders[name](panel);
  }
  const state: { tab: string } = { tab: panels[tab] ? tab : "worlds" };

  function setTab(next: string) {
    const active = panels[next] ? next : "worlds";
    state.tab = active;
    const panel = panels[active];
    if (!panel) return active;
    root.querySelectorAll<HTMLElement>("[data-tab]").forEach((button) => {
      button.classList.toggle("active", button.dataset.tab === active);
    });
    Object.entries(panels).forEach(([name, item]) => {
      if (item) item.hidden = name !== active;
    });
    const label = root.querySelector(`[data-tab="${active}"] span`)?.textContent?.trim()
      || root.querySelector(`[data-tab="${active}"]`)?.textContent?.trim()
      || "";
    const crumb = root.querySelector("#crumb");
    if (crumb) crumb.textContent = label;
    onTabChange?.(active);
    Promise.resolve(loaders[active](panel)).catch((err) => {
      panel.innerHTML = trustedHtml(errorBox(err));
      toast(errorMessage(err), true);
    });
    return active;
  }

  root.querySelectorAll<HTMLElement>("[data-tab]").forEach((button) => {
    button.addEventListener("click", () => setTab(button.dataset.tab || ""));
  });

  // 世界作用域：选一个世界，角色 / 群像 / 场景都只出这个世界的东西。
  const scopeHost = root.querySelector<HTMLElement>("#bsWorldScope");
  loadWorldNames()
    .then((names) => { if (scopeHost) renderWorldScope(scopeHost, names); })
    .catch((err) => console.warn("世界列表读取失败，作用域选择器未渲染", err));
  window.addEventListener(SCOPE_EVENT, () => {
    const panel = panels[state.tab];
    if (!panel) return;
    Promise.resolve(loaders[state.tab](panel)).catch((err) => {
      panel.innerHTML = trustedHtml(errorBox(err));
      toast(errorMessage(err), true);
    });
  });

  getJSON<{ model?: string; data_dir?: string }>("api/server").then((info) => {
    const model = root.querySelector("#serverModel");
    const data = root.querySelector("#serverData");
    if (model) model.textContent = info.model || "—";
    if (data) data.textContent = info.data_dir || "—";
  }).catch((err) => console.warn("后台 server 信息读取失败", err));

  getJSON<{ provider?: string; api_base?: string; services?: { embedding_model?: string } }>("api/settings").then((settings) => {
    const provider = root.querySelector("#adminProviderName");
    const tokenizer = root.querySelector("#tokenizerName");
    if (provider) provider.textContent = providerDisplayName(settings.provider, settings.api_base);
    if (tokenizer) tokenizer.textContent = settings.services?.embedding_model || "hash";
  }).catch((err) => console.warn("后台 settings 信息读取失败", err));

  setTab(state.tab);
  return {
    setTab,
    getTab: () => state.tab,
    reload: () => {
      const panel = panels[state.tab];
      return panel ? loaders[state.tab](panel) : Promise.resolve();
    },
  };
}
