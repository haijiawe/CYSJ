import { EVENTS } from "../events.ts";
// 工作台 · 驻团设定师侧栏。
//
// 一句 brief → 结构化草稿 → 采用。小说草稿会同步到 novel_projects，
// 采用后还能把下一章追加到同一个世界。
import { errorMessage, escapeAttr, escapeHtml, getJSON, postJSON, putJSON, deleteJSON, toast } from "./api.ts";
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import { messageText } from "./format.ts";
import { renderAll } from "./render.ts";
import { loadCharacters, selectCharacter } from "./characters.ts";
import { loadChat } from "./chats.ts";
import { loadSceneCatalog, openScene } from "./scenes.ts";
import { openStarterLibrary } from "./starter-library.ts";

import { renderResearchHome, fetchResearchSource, runResearch, saveResearchNote } from "./creator-research.ts";
import { bindCreatorKind, setBusy } from "./creator-busy.ts";
import { askConfirm, askText } from "./dialogs.ts";
import { characterFields, entryKeys, worldFields, plotFields, worldEntries, ensembleCharacters, ensembleOpening, ensembleFields, novelScenes, novelReview, novelReviewStatePayload, novelFields, checkNovel, checkEnsemble } from "./creator-fields.ts";
import type { CreatorBeat, CreatorEntry, CreatorCharacter, CreatorScene, CreatorAct, CreatorReviewIssue, CreatorStart, CreatorMeta, CreatorDraft, CreatorWorld, ResearchResult, ResearchPage, CreatorCardData, CreatorResponse, AppendOptions, CreatorLastDraft, NovelChapter, NovelVersion, NovelProject, NovelSearchHit, AgentDraftEntry, AgentWorkspaceResponse, AgentFileResponse, CreatorSceneResult, CreatorCharacterResult, CreatorAdoptResult } from "./creator-types.ts";

let kind = "ensemble";
bindCreatorKind(() => kind);
let last: CreatorLastDraft | null = null;
let pendingPrevious: CreatorDraft | null = null;
let draftSeq = 0;
let adoptedCount = 0;
let openedFromAgent = false;
let novelText = "";
let novelName = "";
let novelProjectId = "";
let agentDraftPath = ".";
let agentDraftRequestSeq = 0;
let agentPreviewRequestSeq = 0;
let threadBeforeProjects: string | null = null;
let threadBeforeProjectsScroll = 0;
let novelProjectsRequestSeq = 0;
const drafts = new Map<number, CreatorCardData>();
const contextOn = { scene: true, cast: true, recent: true };

const KIND_LABEL: Record<string, string> = { ensemble: "成团", character: "角色", world: "世界", plot: "场景", novel: "小说", research: "考证" };

const ENSEMBLE_TEMPLATES: Record<string, string> = {
  snow: "雪原旅店，暴风雪封路，三个各怀秘密的人被困在同一间旅店；第一幕从一封无人认领的信开始，悬疑群像。",
  rain: "雨夜书店，旧城区一家只在雨夜营业的书店，三个互不相识的客人因一本会改写结局的日记相遇；第一幕从午夜后有人推门进来开始，都市奇谈。",
  train: "午夜列车，一列穿行在北境雪原的夜车上，列车长、占卜师、逃婚的贵族小姐被困在同一节车厢；第一幕从广播突然报出一个不存在的站名开始，奇幻冒险。",
  academy: "雾港学院，一座被海雾包围的寄宿学院，三个新生发现校史里抹去了整整一届学生；第一幕从他们在旧钟楼里找到一封写给自己的信开始，校园奇幻悬疑。",
};

function isMobileLayout() {
  return window.matchMedia("(max-width: 960px)").matches;
}

function setPanelInert(open: boolean) {
  const panel = $("#creatorPanel");
  if (!panel) return;
  if (open) {
    panel.removeAttribute("inert");
    panel.setAttribute("aria-hidden", "false");
  } else {
    panel.setAttribute("inert", "");
    panel.setAttribute("aria-hidden", "true");
  }
}

export function isCreatorOpen() {
  return !!$(".app")?.classList.contains("creator-open");
}

function positionCreatorFromAgent() {
  const stage = $("#agentStage");
  const creator = $("#creatorPanel");
  const sidebar = stage?.querySelector(".agent-sidebar");
  if (!stage || !creator || !sidebar) return;
  const stageRect = stage.getBoundingClientRect();
  const sidebarRect = sidebar.getBoundingClientRect();
  const drawer = getComputedStyle(sidebar).position === "absolute";
  const left = drawer ? stageRect.left : sidebarRect.right;
  creator.style.setProperty("--creator-agent-left", `${Math.round(left)}px`);
  creator.style.setProperty("--creator-agent-width", `${Math.round(stageRect.right - left)}px`);
}

export function openCreator(options: { fromAgent?: boolean; kind?: string } = {}) {
  const app = $(".app");
  if (!app) return;
  openedFromAgent = !!options.fromAgent;
  app.classList.add("creator-open");
  if (openedFromAgent) app.classList.add("creator-from-agent");
  if (openedFromAgent) positionCreatorFromAgent();
  setPanelInert(true);
  if (options.kind) switchKind(options.kind);
  if (openedFromAgent) {
    const agentButton = $("#agentBtn");
    agentButton?.classList.add("on");
    agentButton?.setAttribute("aria-current", "page");
    const main = $("#agentStage .agent-main");
    if (main) main.inert = true;
  }
  // 手机上是贴着顶栏的小浮窗：不自动聚焦输入框，否则一打开就弹键盘，
  // 浮窗会被顶得只剩一条；让用户先看清草稿区。
  if (isMobileLayout()) $("#creatorCloseBtn")?.focus({ preventScroll: true });
  else $("#creatorBrief")?.focus();
  document.dispatchEvent(new CustomEvent(EVENTS.creatorOpened));
}

export function closeCreator() {
  const app = $(".app");
  if (!app) return;
  const wasOpen = app.classList.contains("creator-open");
  app.classList.remove("creator-open");
  app.classList.remove("creator-from-agent");
  setPanelInert(false);
  if (openedFromAgent) {
    const main = $("#agentStage .agent-main");
    if (main) main.inert = false;
    const agentButton = $("#agentBtn");
    if (!document.body.classList.contains("agent-stage-open")) {
      agentButton?.classList.remove("on");
      agentButton?.removeAttribute("aria-current");
    } else {
      const roleBtn = $("#agentRoleBtn");
      if (roleBtn?.getClientRects().length) roleBtn.focus({ preventScroll: true });
      else $("#historyToggle")?.focus({ preventScroll: true });
    }
  }
  openedFromAgent = false;
  if (!isMobileLayout()) $("#creatorBrief")?.blur();
  if (wasOpen) document.dispatchEvent(new CustomEvent(EVENTS.creatorClosed));
}

function activeKind() {
  return kind;
}

function renderChips() {
  const box = $("#creatorChips");
  if (!box) return;
  const chips = [];
  if (state.character?.scenario) {
    chips.push(`<button type="button" class="creator-chip${contextOn.scene ? " on" : ""}" data-context="scene">本场</button>`);
  }
  if (state.character?.name) {
    chips.push(`<button type="button" class="creator-chip${contextOn.cast ? " on" : ""}" data-context="cast">在场 · ${escapeHtml(state.character.name)}</button>`);
  }
  if (state.chatId) {
    chips.push(`<button type="button" class="creator-chip${contextOn.recent ? " on" : ""}" data-context="recent">最近 3 条</button>`);
  }
  box.innerHTML = chips.join("");
}

function collectContext() {
  const context: { scene: string; cast: string[]; recent: string[] } = { scene: "", cast: [], recent: [] };
  if (contextOn.scene && state.character?.scenario) context.scene = state.character.scenario;
  if (contextOn.cast && state.character?.name) context.cast = [state.character.name];
  if (contextOn.recent) {
    context.recent = (state.chat?.messages || [])
      .slice(-3)
      .map((msg) => `${msg.is_user ? "你" : msg.name || "角色"}：${messageText(msg).slice(0, 120)}`);
  }
  return context;
}

function cardHtml(id: number, data: CreatorCardData) {
  const draft = data.draft || {};
  const body =
    data.kind === "ensemble"
      ? ensembleFields(draft)
      : data.kind === "novel"
        ? novelFields(draft, id, data.ignoredReviewKeys || [], data.acceptedReviewKeys || [])
        : data.kind === "world"
          ? worldFields(draft)
          : data.kind === "plot"
            ? plotFields(draft)
            : characterFields(draft);
  const raw = data.raw ? `<div class="draft-raw">${escapeHtml(data.raw)}</div>` : "";
  const issues = data.issues || [];
  const issuesHtml = issues.length
    ? `<div class="ensemble-issues"><span>检查 · ${issues.length}</span><ul>${issues.slice(0, 6).map((issue) => `<li>${escapeHtml(issue)}</li>`).join("")}</ul></div>`
    : data.kind === "ensemble"
      ? '<div class="ensemble-ok">检查通过：世界、角色和第一幕都能直接落盘。</div>'
      : data.kind === "novel"
        ? '<div class="ensemble-ok">检查通过：世界观、大纲、角色和场景都能直接写入项目。</div>'
        : "";
  const adoptLabel =
    data.kind === "world"
      ? "建世界书"
      : data.kind === "plot"
        ? "插入本场"
        : data.kind === "ensemble"
          ? "全部采用"
          : data.kind === "novel"
            ? "写入项目"
            : "采用并建卡";
  const adoptable =
    Boolean(data.draft) &&
    (data.kind === "ensemble"
      ? ensembleCharacters(data.draft).length > 0 && !issues.length
      : data.kind === "novel"
        ? novelScenes(data.draft).length > 0 && ensembleCharacters(data.draft).length > 0 && !issues.length
        : true);
  return `<article class="draft-card${data.kind === "ensemble" ? " draft-card-ensemble" : ""}${data.kind === "novel" ? " draft-card-novel" : ""}" data-draft-id="${id}">
    <div class="draft-head">
      <span class="draft-kind">${KIND_LABEL[data.kind] || "草稿"}</span>
      <span class="draft-badge">草稿 ${String(id).padStart(2, "0")}</span>
    </div>
    <div class="draft-fields">${body}${raw}${issuesHtml}</div>
    <div class="draft-actions">
      <button class="send-btn" type="button" data-adopt="${id}"${adoptable ? "" : " disabled"}>${adoptLabel}</button>
      ${data.kind === "novel" && state.activeWorld ? `<button class="continue-btn" type="button" data-adopt-append="${id}" data-append-world="${escapeHtml(state.activeWorld)}">追加到「${escapeHtml(state.activeWorld)}」</button>` : ""}
      ${data.kind === "novel" ? `<button class="continue-btn" type="button" data-remix="${id}">按我的要求改</button>` : ""}
      ${data.kind === "novel" && novelReview(data.draft).length ? `<button class="continue-btn" type="button" data-fix-selected="${id}">修复选中审稿</button>` : ""}
      <button class="continue-btn" type="button" data-revise="${id}">改一版</button>
      <button class="continue-btn" type="button" data-again="${id}">再来一组</button>
      <span class="ghost-link" data-state="${id}">未采用</span>
    </div>
  </article>`;
}

function appendCard(response: CreatorResponse, brief = "", note = "", options: AppendOptions = {}) {
  const thread = $("#creatorThread");
  if (!thread) return 0;
  thread.querySelector(".creator-empty")?.remove();
  draftSeq += 1;
  const data: CreatorCardData = {
    kind: response.kind || activeKind(),
    draft: response.draft || {},
    raw: response.raw || "",
    brief,
    projectId: options.projectId || "",
  };
  if (data.kind === "novel") {
    data.ignoredReviewKeys = Array.isArray(options.ignoredReviewKeys)
      ? options.ignoredReviewKeys.map(String)
      : [];
    data.acceptedReviewKeys = Array.isArray(options.acceptedReviewKeys)
      ? options.acceptedReviewKeys.map(String)
      : [];
  }
  if (data.kind === "ensemble" && data.draft) {
    data.issues = [...new Set([...(response.issues || []), ...checkEnsemble(data.draft)])];
  }
  if (data.kind === "novel" && data.draft) {
    data.issues = [...new Set([...(response.issues || []), ...checkNovel(data.draft)])];
  }
  drafts.set(draftSeq, data);
  if (data.kind === "novel" && data.draft && options.persist !== false) {
    data.persistPromise = persistNovelProject(data, note || "导入");
  }
  thread.insertAdjacentHTML("beforeend", cardHtml(draftSeq, data));
  if (response.notes) {
    thread.insertAdjacentHTML("beforeend", `<div class="creator-note">${escapeHtml(response.notes)}</div>`);
  }
  while (thread.querySelectorAll(".draft-card").length > 6) {
    thread.querySelector(".draft-card")?.remove();
  }
  const card = thread.querySelector(`[data-draft-id="${draftSeq}"]`);
  if (card && (data.kind === "ensemble" || data.kind === "novel")) {
    const top = card.getBoundingClientRect().top - thread.getBoundingClientRect().top + thread.scrollTop;
    thread.scrollTop = Math.max(0, top - 6);
  } else {
    thread.scrollTop = thread.scrollHeight;
  }
  return draftSeq;
}

async function generate(brief: string, previous: CreatorDraft | null = null) {
  if (activeKind() === "research") {
    await runResearch(brief);
    return;
  }
  let text = String(brief || "").trim();
  if (activeKind() === "novel") {
    if (novelText.trim().length < 200) {
      $("#creatorBrief")?.focus();
      toast("先选择一个 TXT/MD 章节文件，正文至少 200 字", true);
      return;
    }
    if (novelText.trim().length > 30000) {
      $("#creatorBrief")?.focus();
      toast("单次拆解只读一章：正文超过 3 万字，请先点「整本索引」，再从章节列表选一章", true);
      return;
    }
    if (!text) text = novelName || "小说导入";
  } else if (!text) {
    $("#creatorBrief")?.focus();
    return;
  }
  setBusy(true);
  try {
    const payload: { kind: string; brief: string; role: string; context: { scene: string; cast: string[]; recent: string[] }; constraints: { language: string; max_words: number }; novel?: string; title?: string; previous?: CreatorDraft } = {
      kind: activeKind(),
      brief: text,
      role: "creator",
      context: collectContext(),
      constraints: { language: "zh", max_words: activeKind() === "ensemble" ? 1200 : activeKind() === "novel" ? 4000 : 220 },
    };
    if (activeKind() === "novel") {
      payload.novel = novelText;
      payload.title = text;
    }
    if (previous) payload.previous = previous;
    const response = await postJSON("api/creator/draft", payload);
    last = { brief: text, kind: response.kind || activeKind(), draft: response.draft || {} };
    appendCard(response, text);
  } catch (err: unknown) {
    toast(`设定师没写成：${errorMessage(err)}`, true);
  } finally {
    setBusy(false);
  }
}

function novelProjectRow(project: NovelProject) {
  const world = project.adopted_world ? ` · 已采用「${escapeHtml(project.adopted_world)}」` : "";
  const chapters = Number(project.chapter_count || 0);
  const time = project.updated_at_ms ? new Date(project.updated_at_ms).toLocaleString() : "";
  return `<button class="novel-project-row" type="button" data-open-project="${escapeHtml(project.id || "")}">
    <b>${escapeHtml(project.title || "未命名小说")}</b>
    <span>${chapters} 章${world}${time ? ` · ${escapeHtml(time)}` : ""}</span>
  </button>`;
}

function novelProjectRows(projects: NovelProject[]) {
  return projects.map(novelProjectRow).join("") || '<div class="draft-raw">还没有草稿；先导入一章。</div>';
}

function novelSearchRows(results: NovelSearchHit[]) {
  if (!results.length) return '<div class="draft-raw">没有搜到；换个书名、角色或设定词试试。</div>';
  return results.map((result: NovelSearchHit) => {
    const chapter = result.chapter_title
      ? `第 ${result.chapter_index || "?"} 章 · ${result.chapter_title}`
      : result.chapter_index
        ? `第 ${result.chapter_index} 章`
        : "";
    const meta = [result.matched_in, chapter].filter(Boolean).join(" · ");
    const time = result.updated_at_ms ? new Date(result.updated_at_ms).toLocaleString() : "";
    const openAttr = result.project_id
      ? `data-open-project="${escapeHtml(result.project_id || "")}"`
      : `data-open-source="${escapeHtml(result.source_hash || "")}"`;
    return `<button class="novel-project-row" type="button" ${openAttr}>
      <b>${escapeHtml(result.title || "未命名小说")}</b>
      <span>命中 ${escapeHtml(meta || "草稿")}${time ? ` · ${escapeHtml(time)}` : ""}</span>
      <span class="novel-search-snippet">${escapeHtml(result.snippet || "")}</span>
    </button>`;
  }).join("");
}

function novelBookIndexHtml(result: {
  title?: string;
  total_chars?: number;
  chapter_count?: number;
  stats?: { longest_chars?: number; shortest_chars?: number; dialogue_ratio?: number };
  chapters?: Array<{ index?: number; title?: string; chars?: number; source_hash?: string; preview?: string }>;
}) {
  const chapters = Array.isArray(result.chapters) ? result.chapters : [];
  const rows = chapters
    .map((chapter) => `<button class="novel-project-row" type="button" data-open-source="${escapeHtml(chapter.source_hash || "")}">
      <b>第 ${escapeHtml(chapter.index ?? "?")} 章 · ${escapeHtml(chapter.title || "未命名章节")}</b>
      <span>${escapeHtml(chapter.chars ?? 0)} 字 · 点这一章载入后拆解</span>
      <span class="novel-search-snippet">${escapeHtml(chapter.preview || "")}</span>
    </button>`)
    .join("");
  const stats = result.stats || {};
  return `<div class="novel-preview"><div class="novel-section-head">整本索引<span>${escapeHtml(result.chapter_count ?? chapters.length)} 章 · ${escapeHtml(result.total_chars ?? 0)} 字</span></div>
    <p class="creator-note">${escapeHtml(result.title || "未命名小说")} · 最长 ${escapeHtml(stats.longest_chars ?? 0)} 字 · 最短 ${escapeHtml(stats.shortest_chars ?? 0)} 字 · 对话占比 ${escapeHtml(Math.round(Number(stats.dialogue_ratio || 0) * 100))}%。原文已按章落盘并进入全文检索；点下面任意一章可载入为单章拆解，也可以到「草稿箱」搜正文。</p>
    <div class="novel-projects">${rows || '<div class="draft-raw">没有拆出章节。</div>'}</div></div>`;
}

async function indexNovelBook() {
  const text = novelText.trim();
  if (text.length < 200) {
    toast("先选择或粘贴小说正文，至少 200 字", true);
    return;
  }
  const title = novelName || String($("#creatorBrief")?.value || "").trim() || "未命名小说";
  const thread = $("#creatorThread");
  const button = $("#creatorNovelIndex") as HTMLButtonElement | null;
  if (button) button.disabled = true;
  if (thread) thread.innerHTML = '<div class="draft-raw">正在拆章并建立原文索引…</div>';
  try {
    const result = await postJSON("api/creator/novel/books/index", { title, novel: novelText });
    if (thread) thread.innerHTML = novelBookIndexHtml(result);
    const meta = $("#creatorNovelMeta");
    if (meta) meta.textContent = `${title} · ${novelText.length} 字 · 已索引 ${result.chapter_count || 0} 章`;
    toast(`已索引 ${result.chapter_count || 0} 章，可点章节载入拆解或全文搜索`);
  } catch (err: unknown) {
    if (thread) thread.innerHTML = `<div class="draft-raw">整本索引失败：${escapeHtml(errorMessage(err))}</div>`;
    toast(`整本索引失败：${errorMessage(err)}`, true);
  } finally {
    if (button) button.disabled = false;
  }
}

async function openNovelSource(hash: string) {
  if (!hash) return;
  try {
    const source = await getJSON(`api/creator/novel/sources/${encodeURIComponent(hash)}`);
    const content = String(source.content || "").replace(/\r\n/g, "\n");
    if (!content.trim()) throw new Error("章节正文为空");
    if (content.length > 30000) throw new Error("这一章超过 3 万字，请重新建立整本索引后再选章");
    novelText = content;
    novelName = String(source.chapter_title || source.title || "小说章节");
    const meta = $("#creatorNovelMeta");
    if (meta) {
      meta.textContent = `${novelName} · ${novelText.length} 字${source.chapter_index ? ` · 第 ${source.chapter_index} 章` : ""}`;
      meta.classList.add("ready");
    }
    const brief = $("#creatorBrief");
    if (brief && !brief.value.trim()) brief.value = novelName;
    toast(`已载入「${novelName}」，点「拆这一章」开始拆解`);
  } catch (err: unknown) {
    toast(`载入章节失败：${errorMessage(err)}`, true);
  }
}

async function searchNovelProjects(rawQuery: unknown) {
  const query = String(rawQuery || "").trim();
  if (!query) {
    await showNovelProjects();
    return;
  }
  const rows = $("#novelProjectRows");
  if (!rows) return;
  rows.innerHTML = '<div class="draft-raw">搜索中…</div>';
  try {
    const response = await getJSON(`api/creator/novel/search?q=${encodeURIComponent(query)}`);
    const results = Array.isArray(response?.results) ? response.results : [];
    rows.innerHTML = novelSearchRows(results);
    const count = $("#novelProjectCount");
    if (count) count.textContent = `搜索「${query}」· ${results.length} 条`;
  } catch (err: unknown) {
    rows.innerHTML = `<div class="draft-raw">搜索失败：${escapeHtml(errorMessage(err))}</div>`;
  }
}

function formatBytes(value: unknown) {
  const bytes = Number(value);
  if (!Number.isFinite(bytes) || bytes < 0) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

function workspacePathLabel(path: string) {
  return !path || path === "." ? "工作区根目录" : path;
}

function workspaceParent(path: string) {
  const parts = String(path || "")
    .split("/")
    .filter(Boolean);
  parts.pop();
  return parts.join("/") || ".";
}

function renderAgentDraftList(response: AgentWorkspaceResponse) {
  const list = $("#agentDraftList");
  if (!list) return;
  agentDraftPath = String(response?.path || ".");
  const entries = Array.isArray(response?.entries) ? response.entries : [];
  const count = $("#agentDraftCount");
  if (count) count.textContent = `${entries.length} 项`;
  const up =
    agentDraftPath !== "."
      ? '<button class="agent-draft-up" type="button" data-agent-up>↑ 上一级</button>'
      : "";
  const rows = entries.length
    ? entries
        .map((entry: AgentDraftEntry) => {
          const path = String(entry.path || "");
          const name = String(entry.name || path || "未命名");
          if (entry.is_dir) {
            return `<button class="agent-draft-row is-dir" type="button" data-agent-dir="${escapeAttr(path)}">
              <b>${escapeHtml(name)}</b><span>目录</span>
            </button>`;
          }
          const meta = [formatBytes(entry.bytes), entry.is_symlink ? "符号链接" : ""].filter(Boolean).join(" · ");
          return `<button class="agent-draft-row" type="button" data-agent-file="${escapeAttr(path)}">
            <b>${escapeHtml(name)}</b><span>${escapeHtml(meta || "文件")}</span>
          </button>`;
        })
        .join("")
    : '<div class="draft-raw">还没有文件。到「考证」里存一条笔记，或让 Agent 写一个草稿。</div>';
  list.innerHTML = `<div class="agent-draft-head"><span>${escapeHtml(workspacePathLabel(agentDraftPath))}</span>${up}</div>${rows}`;
}

async function loadAgentDrafts(path = ".") {
  const list = $("#agentDraftList");
  if (!list) return;
  const requestSeq = ++agentDraftRequestSeq;
  list.innerHTML = '<div class="draft-raw">读取工作区…</div>';
  try {
    const response = await getJSON(`api/agent/workspace/files?path=${encodeURIComponent(path || ".")}`);
    if (requestSeq !== agentDraftRequestSeq || !$("#agentDraftList")) return;
    renderAgentDraftList(response);
  } catch (err: unknown) {
    if (requestSeq !== agentDraftRequestSeq) return;
    list.innerHTML = `<div class="draft-raw">草稿箱读取失败：${escapeHtml(errorMessage(err))}</div>`;
  }
}

async function openAgentDraftFile(path: string) {
  const preview = $("#agentDraftPreview");
  if (!preview) return;
  const requestSeq = ++agentPreviewRequestSeq;
  preview.hidden = false;
  preview.innerHTML = '<div class="draft-raw">读取文件…</div>';
  try {
    const response = await getJSON(
      `api/agent/workspace/file?path=${encodeURIComponent(path)}&max_chars=40000`,
    );
    if (requestSeq !== agentPreviewRequestSeq) return;
    preview.innerHTML = `<div class="agent-draft-preview-head">
      <b>${escapeHtml(response.path || path)}</b>
      <span>${formatBytes(response.bytes)}${response.truncated ? " · 已截断" : ""}</span>
      <button class="agent-draft-close" type="button" data-agent-preview-close>关闭</button>
    </div>
    <pre class="agent-draft-body">${escapeHtml(response.content || "")}</pre>`;
  } catch (err: unknown) {
    if (requestSeq !== agentPreviewRequestSeq) return;
    preview.innerHTML = `<div class="agent-draft-preview-head"><b>${escapeHtml(path)}</b><button class="agent-draft-close" type="button" data-agent-preview-close>关闭</button></div>
      <div class="draft-raw">读取失败：${escapeHtml(errorMessage(err))}</div>`;
  }
}

async function showNovelProjects() {
  const thread = $("#creatorThread");
  if (!thread) return;
  const requestSeq = ++novelProjectsRequestSeq;
  let projects = [];
  try {
    const response = await getJSON("api/creator/novel/projects");
    projects = Array.isArray(response?.projects) ? response.projects : [];
  } catch (err: unknown) {
    toast(`草稿箱读不出来：${errorMessage(err)}`, true);
    return;
  }
  if (requestSeq !== novelProjectsRequestSeq || kind !== "novel") return;
  if (!thread.querySelector(".novel-preview")) {
    threadBeforeProjects = thread.innerHTML;
    threadBeforeProjectsScroll = thread.scrollTop;
  }
  thread.innerHTML = `<div class="novel-preview"><div class="novel-section-head">小说草稿箱<span id="novelProjectCount">${projects.length} 本</span></div>
    <p class="creator-note">这里保存的是导入草稿和章节记录；点一本继续改，或从第一章开始追加下一章。</p>
    <div class="novel-search">
      <input id="novelProjectSearch" type="search" placeholder="搜书名、角色、场景、世界书…" autocomplete="off">
      <button type="button" data-novel-search>搜</button>
    </div>
    <div class="novel-projects" id="novelProjectRows">${novelProjectRows(projects)}</div>
    <div class="novel-section-head">Agent 草稿<span id="agentDraftCount">读取中…</span></div>
    <p class="creator-note">Agent 和「考证」写下的文件都在工作区；点目录进入，点文件预览。这里只读，不会改项目资产。</p>
    <div class="agent-drafts" id="agentDraftList"><div class="draft-raw">读取工作区…</div></div>
    <div class="agent-draft-preview" id="agentDraftPreview" hidden></div></div>`;
  await loadAgentDrafts(".");
}

async function openNovelProject(id: string) {
  if (!id) return;
  try {
    const project = await getJSON(`api/creator/novel/projects/${encodeURIComponent(id)}`);
    if (!project?.draft) throw new Error("项目没有草稿");
    switchKind("novel");
    const thread = $("#creatorThread");
    if (thread) thread.innerHTML = "";
    appendCard({ kind: "novel", draft: project.draft }, project.title || "", "", {
      projectId: project.id || id,
      persist: false,
      ignoredReviewKeys: Object.entries(project.review_state || {})
        .filter(([, status]) => status === "ignored")
        .map(([key]) => key),
      acceptedReviewKeys: Object.entries(project.review_state || {})
        .filter(([, status]) => status === "accepted")
        .map(([key]) => key),
    });
    novelProjectId = project.id || id;
    renderNovelVersions(project);
    renderNovelUndo(project);
    toast(`已打开「${project.title || "小说草稿"}」`);
  } catch (err: unknown) {
    toast(`打开小说草稿失败：${errorMessage(err)}`, true);
  }
}

function renderNovelVersions(project: NovelProject) {
  const thread = $("#creatorThread");
  const versions = Array.isArray(project?.versions) ? project.versions : [];
  if (!thread || !versions.length) return;
  const id = project.id || "";
  const rows = versions.map((version: NovelVersion, index: number) => {
    if (!version?.draft) return "";
    const time = version.saved_at_ms
      ? new Date(version.saved_at_ms).toLocaleString()
      : `第 ${index + 1} 版`;
    return `<button class="novel-version-row" type="button" data-restore-version="${index}" data-restore-project="${escapeHtml(id)}">
      <span>${escapeHtml(time)}</span>
      <span>${escapeHtml(version.note || "更新")}</span>
    </button>`;
  }).join("");
  if (!rows) return;
  thread.insertAdjacentHTML("beforeend", `<div class="novel-version-bar">
    <div class="novel-section-head">历史版本<span>${versions.length} 版</span></div>
    <p class="creator-note">回滚会先把当前草稿自动存成一版，再恢复选中的历史版本。</p>
    <div class="novel-version-list">${rows}</div>
  </div>`);
}

function renderNovelUndo(project: NovelProject) {
  const thread = $("#creatorThread");
  const chapters = Array.isArray(project?.chapters) ? project.chapters : [];
  if (!thread || !chapters.length) return;
  const id = project.id || "";
  const undoable = chapters
    .filter((chapter: NovelChapter) => chapter?.undo)
    .sort((a: NovelChapter, b: NovelChapter) => Number(b.index || 0) - Number(a.index || 0));
  if (!undoable.length) return;
  const rows = undoable.map((chapter: NovelChapter) => {
    const label = chapter.title || `第 ${chapter.index || "?"} 章`;
    const count = chapters.filter((item: NovelChapter) => Number(item.index || 0) >= Number(chapter.index || 0)).length;
    return `<button class="novel-version-row" type="button" data-undo-project="${escapeHtml(id)}" data-undo-index="${escapeHtml(chapter.index ?? "")}" data-undo-label="${escapeHtml(label)}" data-undo-count="${count}">
      <span>撤销到「${escapeHtml(label)}」之前</span>
      <span>${count > 1 ? `回退 ${count} 章` : chapter.append ? "恢复到上一章" : "删除这个世界"}</span>
    </button>`;
  }).join("");
  thread.insertAdjacentHTML("beforeend", `<div class="novel-version-bar">
    <div class="novel-section-head">章节撤销<span>${chapters.length} 章</span></div>
    <p class="creator-note">按快照链回退：撤销较早章节会连同它之后的章节一起回退。追加章节恢复采用前的世界书并删除新增场景；新建世界会连同该世界、角色和场景一起删除。采用后新增的聊天记录不会被这条撤销回滚。</p>
    <div class="novel-version-list">${rows}</div>
  </div>`);
}

async function persistNovelProject(data: CreatorCardData, note = "导入", adoptedWorld = "") {
  if (!data?.draft) return null;
  try {
    const payload: { draft: CreatorDraft; note: string; review_state: Record<string, string>; id?: string; adopted_world?: string } = {
      draft: data.draft,
      note,
      review_state: novelReviewStatePayload(data.ignoredReviewKeys, data.acceptedReviewKeys),
    };
    if (data.projectId) payload.id = data.projectId;
    if (adoptedWorld) payload.adopted_world = adoptedWorld;
    const saved = await postJSON("api/creator/novel/projects", payload);
    if (saved?.id) {
      data.projectId = saved.id;
      novelProjectId = saved.id;
    }
    return saved;
  } catch (err: unknown) {
    console.warn("小说草稿持久化失败", err);
    return null;
  }
}

async function remixNovel(data: CreatorCardData, instruction: string) {
  if (!data?.draft) return;
  setBusy(true);
  try {
    toast("按你的要求改一版，原稿不会覆盖…");
    const response = await postJSON("api/creator/novel/remix", {
      draft: data.draft,
      instruction,
    });
    appendCard(response, instruction, `改编：${instruction}`, {
      projectId: data.projectId || "",
      ignoredReviewKeys: data.ignoredReviewKeys || [],
      acceptedReviewKeys: data.acceptedReviewKeys || [],
    });
  } catch (err: unknown) {
    toast(`改编没写成：${errorMessage(err)}`, true);
  } finally {
    setBusy(false);
  }
}

async function adopt(id: string, button: HTMLButtonElement) {
  const data = drafts.get(Number(id));
  if (!data?.draft) return;
  const stateLabel = document.querySelector(`[data-state="${id}"]`);
  button.disabled = true;
  try {
    if (data.kind === "ensemble") await adoptEnsemble(data.draft);
    else if (data.kind === "novel") {
      await adoptNovel(data, { targetWorld: button.dataset.appendWorld || "" });
    } else if (data.kind === "character") await adoptCharacter(data.draft);
    else if (data.kind === "world") await adoptWorld(data.draft);
    else await adoptPlot(data.draft);
    adoptedCount += 1;
    button.textContent = "已采用";
    if (stateLabel) stateLabel.textContent = `已采用 · 草稿箱 ${adoptedCount}`;
    if (stateLabel) stateLabel.classList.add("adopted");
  } catch (err: unknown) {
    button.disabled = false;
    toast(`采用失败：${errorMessage(err)}`, true);
  }
}

async function adoptNovel(data: CreatorCardData, { targetWorld = "" }: { targetWorld?: string } = {}) {
  const draft = data?.draft;
  const issues = checkNovel(draft);
  if (issues.length) throw new Error(`先修好：${issues[0]}`);
  if (data && !data.projectId && data.persistPromise) await data.persistPromise;
  if (data && !data.projectId) await persistNovelProject(data, "导入");
  const payload: { draft: CreatorDraft; target_world?: string; project_id?: string } = { draft };
  if (targetWorld) payload.target_world = targetWorld;
  if (data?.projectId) payload.project_id = data.projectId;
  const result = await postJSON<CreatorAdoptResult>("api/creator/novel/adopt", payload);
  const world = result.world || draft?.world?.book_name || "";
  const scenes: CreatorSceneResult[] = Array.isArray(result.scenes) ? result.scenes : [];
  const characters: CreatorCharacterResult[] = Array.isArray(result.characters) ? result.characters : [];
  const starterId = result.starter || scenes.find((scene: CreatorSceneResult) => scene?.starter)?.id || "";
  closeCreator();
  const starter = starterId ? scenes.find((scene: CreatorSceneResult) => scene.id === starterId) : null;
  const action = result.append ? `已追加第 ${result.chapter_index || ""} 章到` : "已写入";
  toast(`${action}「${world}」：${characters.length} 位角色 · ${scenes.length} 个场景${starter ? ` · 从「${starter.name}」开始` : ""}`);
  if (world) {
    state.activeWorld = world;
    localStorage.setItem("Dimworld.world", world);
  }
  if (data) {
    data.projectId = data.projectId || result.project_id || "";
    await persistNovelProject(data, result.append ? `采用第 ${result.chapter_index || ""} 章` : "采用", world);
  }
  await loadCharacters().catch((err: unknown) => console.warn("刷新角色失败", err));
  await loadSceneCatalog().catch((err: unknown) => console.warn("刷新场景失败", err));
  const first = (starterId && (state.scenes || []).find((scene) => scene.group?.id === starterId))
    || (state.scenes || []).find((scene) => scene.worldId === world)
    || (state.scenes || []).find((scene) => scene.type === "group" && scenes.some((item: CreatorSceneResult) => item.id === scene.group?.id));
  if (first) await openScene(first.id);
}

function characterPayload(draft: CreatorCharacter | CreatorDraft) {
  return {
    name: draft.name,
    description: draft.description || "",
    personality: draft.personality || "",
    scenario: draft.scenario || "",
    first_mes: draft.first_mes || "",
    mes_example: draft.mes_example || "",
    creator_notes: draft.tagline || "",
    tags: Array.isArray(draft.tags) ? draft.tags : [],
  };
}

async function adoptCharacter(draft: CreatorDraft) {
  if (!draft.name) throw new Error("草稿缺名字");
  const saved = await postJSON("api/characters", characterPayload(draft));
  toast(`已建卡：${saved.name}`);
  await loadCharacters();
  await selectCharacter(saved.id);
}

function uniqueWorldName(base: unknown, existing: string[]) {
  const clean = String(base || "").trim() || `设定世界-${Date.now()}`;
  if (!existing.includes(clean)) return clean;
  let index = 2;
  while (existing.includes(`${clean}-${index}`)) index += 1;
  return `${clean}-${index}`;
}

function draftTextList(value: unknown) {
  if (Array.isArray(value)) return value.map((item) => String(item ?? "").trim()).filter(Boolean);
  if (typeof value === "string") return value.split(/[,，、\n]/).map((item) => item.trim()).filter(Boolean);
  return [];
}

function draftWorldProfile(draft: CreatorDraft) {
  const world = (draft?.world || {}) as CreatorWorld;
  const genre = Array.isArray(world.genre)
    ? world.genre.map((item) => String(item ?? "").trim()).filter(Boolean).join(" / ")
    : String(world.genre || "").trim();
  const tags = draftTextList(world.tags);
  const customFields = (Array.isArray(world.custom_fields) ? world.custom_fields : [])
    .map((item) => ({
      key: String(item?.key ?? "").trim(),
      value: String(item?.value ?? "").trim(),
      note: String(item?.note ?? "").trim(),
    }))
    .filter((item) => item.key || item.value || item.note);
  return {
    genre,
    summary: String(world.summary || draft.logline || draft.description || "").trim(),
    era: String(world.era || "").trim(),
    tone: String(world.tone || "").trim(),
    tags: tags.length ? tags : draftTextList(draft.genre),
    custom_fields: customFields,
  };
}

async function saveWorldBook(draft: CreatorDraft, quiet = false) {
  const entries = worldEntries(draft);
  if (!entries.length) throw new Error("世界书没有条目");
  const existing = (await getJSON<Array<{ name?: string }>>("api/worlds").catch((err: unknown) => { console.warn("可选数据读取失败，使用空列表", err); return []; })).map((item) => item.name).filter((name): name is string => Boolean(name));
  const name = uniqueWorldName(draft?.world?.book_name || draft?.book_name, existing);
  const body: ReturnType<typeof draftWorldProfile> & { entries: Record<string, CreatorEntry> } = {
    ...draftWorldProfile(draft),
    entries: {},
  };
  entries.forEach((entry, index) => {
    const kind = String(entry.kind ?? "").trim();
    const tags = draftTextList(entry.tags);
    const relations = (Array.isArray(entry.relations) ? entry.relations : [])
      .map((item) => ({
        target: String(item?.target ?? "").trim(),
        label: String(item?.label ?? "").trim(),
        note: String(item?.note ?? "").trim(),
      }))
      .filter((item) => item.target && item.label);
    body.entries[String(index)] = {
      uid: Date.now() + index,
      key: entryKeys(entry),
      keysecondary: draftTextList(entry.secondary_keys),
      comment: entry.comment || "",
      content: entry.content || "",
      position: entry.position ?? 0,
      depth: entry.depth ?? 4,
      order: 100 + index,
      disable: false,
      constant: entry.constant === true,
      selective: true,
      ...(kind ? { kind } : {}),
      ...(tags.length ? { tags } : {}),
      ...(relations.length ? { relations } : {}),
    };
  });
  await putJSON(`api/worlds/${encodeURIComponent(name)}`, body);
  if (!quiet) toast(`已写入世界书：${name}`);
  return name;
}

async function adoptWorld(draft: CreatorDraft) {
  await saveWorldBook(draft);
}

async function bindActorWorld(characterId: string, worldName: string) {
  const actor = await getJSON(`api/actors/${encodeURIComponent(characterId)}`).catch((err: unknown) => { console.warn("可选数据读取失败，使用默认对象", err); return {}; });
  await putJSON(`api/actors/${encodeURIComponent(characterId)}`, {
    ...actor,
    id: characterId,
    world_id: worldName,
  });
}

function openingChatId() {
  const stamp = new Date();
  const pad = (value: number) => String(value).padStart(2, "0");
  return `opening-${stamp.getFullYear()}${pad(stamp.getMonth() + 1)}${pad(stamp.getDate())}-${pad(stamp.getHours())}${pad(stamp.getMinutes())}${pad(stamp.getSeconds())}`;
}

async function createOpeningChat(character: CreatorCharacterResult, opening: { text?: string; scene?: string; summary?: string }) {
  const text = String(opening.text || "").trim();
  if (!text) return "";
  const scene = String(opening.scene || opening.summary || "").trim();
  const chatId = openingChatId();
  const sendDate = new Date().toISOString();
  const messages = [];
  if (scene) {
    messages.push({
      name: "旁白",
      is_user: false,
      is_system: true,
      send_date: sendDate,
      mes: scene,
      extra: {},
      swipes: [],
      swipe_id: 0,
      swipe_info: [],
    });
  }
  messages.push({
    name: character.name,
    is_user: false,
    is_system: false,
    send_date: sendDate,
    mes: text,
    extra: {},
    swipes: [text],
    swipe_id: 0,
    swipe_info: [],
  });
  await postJSON(`api/chats/${encodeURIComponent(character.id)}/${encodeURIComponent(chatId)}`, {
    header: {
      chat_metadata: { opening: true, greeting_index: 0 },
      user_name: "User",
      character_name: character.name,
    },
    messages,
  });
  return chatId;
}

async function adoptEnsemble(draft: CreatorDraft) {
  const issues = checkEnsemble(draft);
  if (issues.length) throw new Error(`先修好：${issues[0]}`);
  const characters = ensembleCharacters(draft);
  if (!characters.length) throw new Error("这版没有角色");
  if (characters.some((item) => !String(item.name || "").trim())) throw new Error("有角色缺名字");
  const opening = ensembleOpening(draft);
  let worldName = "";
  const created: CreatorCharacterResult[] = [];
  try {
    worldName = await saveWorldBook(draft, true);
    for (const item of characters) {
      const saved = await postJSON<CreatorCharacterResult>("api/characters", characterPayload(item));
      created.push(saved);
      await bindActorWorld(saved.id, worldName);
    }
  } catch (err: unknown) {
    await Promise.all(created.map((item) => deleteJSON(`api/characters/${encodeURIComponent(item.id)}`).catch((cleanupErr) => console.warn("回滚角色失败", item.id, cleanupErr))));
    if (worldName) await deleteJSON(`api/worlds/${encodeURIComponent(worldName)}`).catch((cleanupErr) => console.warn("回滚世界失败", worldName, cleanupErr));
    throw err;
  }
  const primary = created.find((item: CreatorCharacterResult) => item.name === opening.speaker) || created[0];
  let chatId = "";
  if (String(opening.text || "").trim()) {
    chatId = await createOpeningChat(primary, opening).catch((err: unknown) => {
      toast(`第一幕没能单独开：${errorMessage(err)}`, true);
      return "";
    });
  }
  await loadCharacters();
  await selectCharacter(primary.id);
  if (chatId) await loadChat(primary.id, chatId);
  closeCreator();
  toast(`已组班：${characters.length} 位角色 · 世界「${worldName}」`);
}

async function adoptPlot(draft: CreatorDraft) {
  if (!state.character || !state.chatId) throw new Error("先选一个会话");
  const beats = Array.isArray(draft.beats) ? draft.beats : [];
  const scene = String(draft.scene || "").trim();
  const text = [scene ? `场景：${scene}` : "", ...beats.map((beat: CreatorBeat, index: number) => `${index + 1}. ${beat.text || ""}`)]
    .filter(Boolean)
    .join("\n");
  if (!text.trim()) throw new Error("草稿没有可插入的节拍");
  const chat = await postJSON(
    `api/chats/${encodeURIComponent(state.character!.id)}/${encodeURIComponent(state.chatId)}/messages/system`,
    { text, name: "设定师" },
  );
  state.chat = chat;
  renderAll();
  toast("已把这段旁白插到本场末尾");
}

function switchKind(next: string) {
  kind = next;
  const thread = $("#creatorThread");
  if (thread && next !== "novel" && thread.querySelector(".novel-preview")) {
    thread.innerHTML = threadBeforeProjects || "";
    thread.scrollTop = threadBeforeProjectsScroll;
    threadBeforeProjects = null;
    threadBeforeProjectsScroll = 0;
    novelProjectsRequestSeq += 1;
  }
  const researchMode = next === "research";
  document.querySelectorAll("#creatorTabs [data-kind]").forEach((button) => {
    const on = button.dataset.kind === next;
    button.classList.toggle("on", on);
    button.setAttribute("aria-selected", String(on));
  });
  const bar = $("#creatorNovelBar");
  if (bar) bar.hidden = next !== "novel";
  const researchBar = $("#creatorResearchBar");
  if (researchBar) researchBar.hidden = !researchMode;
  const chips = $("#creatorChips");
  if (chips) chips.hidden = researchMode;
  document.querySelectorAll<HTMLElement>("[data-ensemble-templates]").forEach((box) => {
    box.hidden = researchMode || next !== "ensemble";
  });
  const draftThread = $("#creatorThread");
  if (draftThread) draftThread.hidden = researchMode;
  const researchThread = $("#researchThread");
  if (researchThread) researchThread.hidden = !researchMode;
  if (researchMode && researchThread && !researchThread.dataset.ready) {
    renderResearchHome();
    researchThread.dataset.ready = "1";
  }
  const brief = $("#creatorBrief");
  if (brief) {
    brief.placeholder = researchMode
      ? "人物、地点、年代、术语，或一个公开网址…"
      : next === "novel"
        ? "书名或改编要求（可选）…"
        : next === "ensemble"
          ? "雪原旅店，三个各怀秘密的人…"
          : next === "world"
            ? "一个地点、一条规则、一种氛围…"
            : next === "plot"
              ? "本场的时间地点、谁进来、留下什么钩子…"
              : "你想要谁、在哪、发生什么…";
  }
  const go = $("#creatorGo");
  if (go && !go.disabled) {
    go.textContent = researchMode
      ? "查资料"
      : next === "ensemble"
        ? "生成一组"
        : next === "novel"
          ? "拆这一章"
          : "写一版";
  }
  const hint = $("#creatorHint");
  if (hint) {
    hint.textContent = researchMode
      ? "只查公开网页 · Ctrl+Enter 查资料"
      : next === "novel"
        ? "选一章 TXT / MD，Ctrl+Enter 拆解"
        : "Ctrl+Enter 生成一组";
  }
}

function setNovelFile(file: File) {
  if (!file) return;
  if (file.size > 8 * 1024 * 1024) {
    toast("文件太大：单次导入请控制在 8 MB 以内", true);
    return;
  }
  const reader = new FileReader();
  reader.onload = () => {
    novelText = String(reader.result || "").replace(/\r\n/g, "\n");
    if (novelText.length > 2000000) {
      novelText = "";
      const meta = $("#creatorNovelMeta");
      if (meta) meta.textContent = "整本超过 200 万字，请按卷拆成多个文件";
      toast("整本超过 200 万字，请按卷拆成多个文件", true);
      return;
    }
    novelName = file.name.replace(/\.(txt|md|markdown)$/i, "") || "小说章节";
    const meta = $("#creatorNovelMeta");
    if (meta) {
      meta.textContent = novelText.length > 30000
        ? `${file.name} · ${novelText.length} 字 · 点「整本索引」拆章`
        : `${file.name} · ${novelText.length} 字`;
      meta.classList.add("ready");
    }
    const brief = $("#creatorBrief");
    if (brief && !brief.value.trim()) brief.value = novelName;
    toast(`已载入：${file.name}`);
  };
  reader.onerror = () => toast("文件读取失败，换一个 UTF-8 的 TXT/MD 再试", true);
  reader.readAsText(file, "utf-8");
}

function clearNovelFile() {
  novelText = "";
  novelName = "";
  const input = $("#creatorNovelFile");
  if (input) input.value = "";
  const meta = $("#creatorNovelMeta");
  if (meta) {
    meta.textContent = "TXT / MD · 单章 3 万字以内 · 整本可索引";
    meta.classList.remove("ready");
  }
}

export function initCreator() {
  document.addEventListener(EVENTS.openCreator, (event) => {
    const detail = event.detail || {};
    openCreator({
      fromAgent: detail.fromAgent !== false,
      kind: detail.kind,
    });
  });
  document.addEventListener(EVENTS.closeCreator, closeCreator);
  $("#novelImportBtn")?.addEventListener("click", () => openCreator({ kind: "novel" }));
  $("#researchBtn")?.addEventListener("click", () => openCreator({ kind: "research" }));
  $("#creatorNovelPick")?.addEventListener("click", () => $("#creatorNovelFile")?.click());
  $("#creatorNovelIndex")?.addEventListener("click", () => {
    indexNovelBook().catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#creatorNovelFile")?.addEventListener("change", (event: Event) => setNovelFile((event.target as HTMLInputElement).files?.[0] as File));
  $("#creatorNovelClear")?.addEventListener("click", clearNovelFile);
  $("#creatorNovelProjects")?.addEventListener("click", showNovelProjects);
  $("#creatorResearchDrafts")?.addEventListener("click", () => {
    switchKind("novel");
    showNovelProjects();
  });
  document.addEventListener(EVENTS.agentDraftsChanged, () => {
    if ($("#agentDraftList")) loadAgentDrafts(agentDraftPath);
  });
  window.addEventListener("resize", () => {
    if (openedFromAgent && isCreatorOpen()) positionCreatorFromAgent();
  });
  // 手机浮窗没有遮罩，点到舞台就收起。
  document.addEventListener("pointerdown", (event: PointerEvent) => {
    if (!isMobileLayout() || !isCreatorOpen()) return;
    if (!(event.target instanceof Element)) return;
    closeCreator();
  });
  $("#creatorTabs")?.addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest("[data-kind]");
    if (button) switchKind(String((button as HTMLElement).dataset.kind || ""));
  });
  $("#creatorChips")?.addEventListener("click", (event: MouseEvent) => {
    const chip = (event.target as HTMLElement).closest("[data-context]");
    if (!chip) return;
    const key = chip.dataset.context as keyof typeof contextOn;
    if (!key) return;
    contextOn[key] = !contextOn[key];
    renderChips();
  });
  $("#researchThread")?.addEventListener("click", (event: MouseEvent) => {
    const fetchButton = (event.target as HTMLElement).closest("[data-research-fetch]");
    if (fetchButton) {
      fetchResearchSource(Number(fetchButton.dataset.researchFetch));
      return;
    }
    const noteButton = (event.target as HTMLElement).closest("[data-research-note]");
    if (noteButton) {
      saveResearchNote(Number(noteButton.dataset.researchNote), noteButton as HTMLButtonElement);
    }
  });
  $("#creatorGo")?.addEventListener("click", () => {
    generate($("#creatorBrief")?.value, pendingPrevious);
    pendingPrevious = null;
  });
  $("#creatorBrief")?.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      generate($("#creatorBrief")?.value, pendingPrevious);
      pendingPrevious = null;
    }
  });
  $("#creatorThread")?.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key !== "Enter" || (event.target as HTMLElement).id !== "novelProjectSearch") return;
    event.preventDefault();
    searchNovelProjects((event.target as HTMLInputElement).value).catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#creatorThread")?.addEventListener("click", async (event: MouseEvent) => {
    const libraryButton = (event.target as HTMLElement).closest<HTMLElement>("[data-open-library]");
    if (libraryButton) {
      closeCreator();
      openStarterLibrary(libraryButton.dataset.openLibrary === "templates" ? "templates" : "worlds");
      return;
    }
    const template = (event.target as HTMLElement).closest<HTMLElement>("[data-ensemble-template]");
    if (template) {
      const prompt = ENSEMBLE_TEMPLATES[template.dataset.ensembleTemplate || ""];
      if (prompt) {
        const brief = $("#creatorBrief") as HTMLTextAreaElement | null;
        if (brief) {
          brief.value = prompt;
          brief.focus();
        }
        document.querySelectorAll<HTMLElement>("[data-ensemble-template]").forEach((button) => {
          button.classList.toggle("on", button === template);
        });
        const hint = $("#creatorHint");
        if (hint) hint.textContent = "模板已填入 · 可直接生成，也可先修改";
      }
      return;
    }
    const upButton = (event.target as HTMLElement).closest("[data-agent-up]");
    if (upButton) {
      await loadAgentDrafts(workspaceParent(agentDraftPath));
      return;
    }
    const dirButton = (event.target as HTMLElement).closest("[data-agent-dir]");
    if (dirButton) {
      await loadAgentDrafts(dirButton.dataset.agentDir || ".");
      return;
    }
    const fileButton = (event.target as HTMLElement).closest("[data-agent-file]");
    if (fileButton) {
      await openAgentDraftFile(fileButton.dataset.agentFile || "");
      return;
    }
    if ((event.target as HTMLElement).closest("[data-agent-preview-close]")) {
      const preview = $("#agentDraftPreview");
      if (preview) {
        preview.hidden = true;
        preview.innerHTML = "";
      }
      return;
    }
    const searchButton = (event.target as HTMLElement).closest("[data-novel-search]");
    if (searchButton) {
      await searchNovelProjects($("#novelProjectSearch")?.value || "");
      return;
    }
    const appendButton = (event.target as HTMLElement).closest("[data-adopt-append]");
    if (appendButton) {
      const appendId = appendButton.dataset.adoptAppend;
      return;
    }
    const adoptButton = (event.target as HTMLElement).closest("[data-adopt]");
    if (adoptButton) {
      const adoptId = adoptButton.dataset.adopt;
      return;
    }
    const acceptReviewButton = (event.target as HTMLElement).closest("[data-review-accept]");
    if (acceptReviewButton) {
      const id = Number(acceptReviewButton.dataset.reviewAccept);
      const data = drafts.get(id);
      const key = acceptReviewButton.dataset.reviewKey || "";
      if (!data?.draft || !key) return;
      const accepted = new Set(Array.isArray(data.acceptedReviewKeys) ? data.acceptedReviewKeys : []);
      if (accepted.has(key)) accepted.delete(key);
      else accepted.add(key);
      data.acceptedReviewKeys = [...accepted];
      data.ignoredReviewKeys = (Array.isArray(data.ignoredReviewKeys) ? data.ignoredReviewKeys : []).filter((item) => item !== key);
      const card = acceptReviewButton.closest(".draft-card");
      if (card) card.outerHTML = cardHtml(id, data);
      await persistNovelProject(data, "审稿状态");
      return;
    }
    const ignoreReviewButton = (event.target as HTMLElement).closest("[data-review-ignore]");
    if (ignoreReviewButton) {
      const id = Number(ignoreReviewButton.dataset.reviewIgnore);
      const data = drafts.get(id);
      const key = ignoreReviewButton.dataset.reviewKey || "";
      if (!data?.draft || !key) return;
      const ignored = new Set(Array.isArray(data.ignoredReviewKeys) ? data.ignoredReviewKeys : []);
      if (ignored.has(key)) ignored.delete(key);
      else ignored.add(key);
      data.ignoredReviewKeys = [...ignored];
      if (ignored.has(key)) {
        data.acceptedReviewKeys = (Array.isArray(data.acceptedReviewKeys) ? data.acceptedReviewKeys : []).filter((item) => item !== key);
      }
      const card = ignoreReviewButton.closest(".draft-card");
      if (card) card.outerHTML = cardHtml(id, data);
      await persistNovelProject(data, "审稿状态");
      return;
    }
    const fixReviewButton = (event.target as HTMLElement).closest("[data-fix-selected]");
    if (fixReviewButton) {
      const id = Number(fixReviewButton.dataset.fixSelected);
      const data = drafts.get(id);
      if (!data?.draft) return;
      const card = fixReviewButton.closest(".draft-card");
      const picked = [...(card?.querySelectorAll("[data-review-pick]:checked") || [])]
        .map((box) => Number(box.dataset.reviewIndex))
        .filter((index) => Number.isInteger(index) && index >= 0);
      if (!picked.length) {
        toast("先勾选要修的审稿问题", true);
        return;
      }
      const review = novelReview(data.draft);
      const lines = picked
        .filter((index) => review[index])
        .map((index) => {
          const issue = review[index];
          const target = [issue.target_type, issue.target_id, issue.field]
            .filter(Boolean)
            .join(" / ");
          return `${index + 1}. ${target ? `[${target}] ` : ""}${issue.detail}${issue.evidence ? `（依据：${issue.evidence}）` : ""}${issue.fix ? `（建议：${issue.fix}）` : ""}`;
        });
      const instruction = `只修下面这些审稿问题，其他世界书、角色、场景、大纲和开局包保持不变；不要新增原文没有的事实，也不要重写没有问题的部分。\n${lines.join("\n")}\n输出完整 JSON。`;
      await remixNovel(data, instruction);
      return;
    }
    const undoButton = (event.target as HTMLElement).closest("[data-undo-project]");
    if (undoButton) {
      const projectId = undoButton.dataset.undoProject || novelProjectId;
      const label = undoButton.dataset.undoLabel || "最后一章";
      const index = undoButton.dataset.undoIndex;
      const count = Number(undoButton.dataset.undoCount || 1);
      if (!projectId) return;
      if (!(await askConfirm(`撤销到「${label}」之前？将回退 ${count} 章，删除这些章节采用时新增的场景和角色，不能撤销。`, { title: "撤销章节", confirmLabel: "撤销" }))) return;
      try {
        (undoButton as HTMLButtonElement).disabled = true;
        const body = index ? { chapter_index: Number(index) } : {};
        const result = await postJSON(
          `api/creator/novel/projects/${encodeURIComponent(projectId)}/undo`,
          body,
        );
        toast(`已回退 ${result.undone_chapters?.length ?? 1} 章，还剩 ${result.remaining_chapters ?? 0} 章`);
        await openNovelProject(projectId);
      } catch (err: unknown) {
        (undoButton as HTMLButtonElement).disabled = false;
        toast(`撤销失败：${errorMessage(err)}`, true);
      }
      return;
    }
    const restoreButton = (event.target as HTMLElement).closest("[data-restore-version]");
    if (restoreButton) {
      const projectId = restoreButton.dataset.restoreProject || novelProjectId;
      if (!projectId) return;
      if (!(await askConfirm("回滚到这个版本？当前草稿会先自动保存成一版。", { title: "回滚版本", confirmLabel: "回滚" }))) return;
      try {
        await postJSON(`api/creator/novel/projects/${encodeURIComponent(projectId)}/restore`, {
          version: Number(restoreButton.dataset.restoreVersion),
        });
        toast("已回滚到选中版本");
        await openNovelProject(projectId);
      } catch (err: unknown) {
        toast(`回滚失败：${errorMessage(err)}`, true);
      }
      return;
    }
    const openSourceButton = (event.target as HTMLElement).closest("[data-open-source]");
    if (openSourceButton) {
      await openNovelSource(openSourceButton.dataset.openSource || "");
      return;
    }
    const openProjectButton = (event.target as HTMLElement).closest("[data-open-project]");
    if (openProjectButton) {
      await openNovelProject(openProjectButton.dataset.openProject || "");
      return;
    }
    const remixButton = (event.target as HTMLElement).closest("[data-remix]");
    if (remixButton) {
      const data = drafts.get(Number(remixButton.dataset.remix));
      if (!data?.draft) return;
      const instruction = await askText({
        title: "按我的要求改",
        message: "你想怎么改？例如：把大纲改成我穿越到三国，自带皇帝系统；其他角色和世界保留。",
        placeholder: "描述修改方向",
        multiline: true,
        confirmLabel: "开始改",
      });
      if (instruction?.trim()) await remixNovel(data, instruction.trim());
      return;
    }
    const revise = (event.target as HTMLElement).closest("[data-revise]");
    if (revise) {
      const data = drafts.get(Number(revise.dataset.revise));
      if (!data) return;
      pendingPrevious = data.draft;
      const brief = $("#creatorBrief");
      if (brief) {
        const issues = data.issues || [];
        brief.value = issues.length
          ? `在上一版基础上修复：${issues.join("；")}。保持未提到的字段不变。`
          : "在上一版基础上改：";
        brief.focus();
        brief.setSelectionRange(brief.value.length, brief.value.length);
      }
      return;
    }
    const again = (event.target as HTMLElement).closest("[data-again]");
    if (again) {
      const data = drafts.get(Number(again.dataset.again));
      const base = data?.brief || last?.brief || "";
      pendingPrevious = null;
      generate(base ? `${base}\n换一个方向，不要重复上一版。` : "换一个方向，不要重复上一版。");
    }
  });
  document.addEventListener(EVENTS.chatLoaded, renderChips);
  renderChips();
}

