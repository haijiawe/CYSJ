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
  loadingSkeleton,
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


import { type WorldBookDetail, type ConsistencyIssue, type ConsistencyReport, type CharacterCustomFieldRow, type CharacterDraft, type NovelProjectSummary } from "./characters-panel.ts";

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

export function renderWorlds(panel: HTMLElement) {
  const list = worlds.list || [];
  if (!list.length) {
    panel.innerHTML = trustedHtml(`<div class="bsx bsx-solo">
      <section class="bsx-detail bsx-solo-empty">
        <div class="bsx-detail-head">
          <div><h3>世界书</h3><span class="sub">全局设定库：角色、群像和本场对话都会从这里取设定</span></div>
          <div class="bsx-actions">
            <button class="bsx-btn" type="button" data-act="world-import">导入 JSON</button>
            <button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button>
          </div>
        </div>
        <div class="bsx-empty"><b>还没有世界书</b><span>可去设定师「世界」生成草稿，采用后会自动建一本世界书；也可以直接新建后添加条目。</span></div>
      </section>
    </div>`);
    return;
  }
  const rows = list.map((item) => {
    const genre = typeof item.genre === "string" ? item.genre.trim() : "";
    return `
      <button class="bsx-row ${item.name === worlds.name ? "active" : ""}" type="button" data-world="${esc(item.name)}">
        <span class="bsx-avatar">${esc(firstChar(item.name))}</span>
        <span class="bsx-row-text"><b>${esc(item.name)}</b><small>${esc(String(item.entries ?? 0))} 条设定${genre ? ` · ${esc(genre)}` : ""}</small></span>
      </button>`;
  }).join("");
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

export async function loadWorlds(panel: HTMLElement) {
  panel.innerHTML = trustedHtml(loadingSkeleton("读取世界书…"));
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

export function bindWorlds(panel: HTMLElement) {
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


