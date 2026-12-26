import { EVENTS } from "../events.ts";
// 工作台 · 驻团设定师侧栏。
//
// 一句 brief → 结构化草稿 → 采用。小说草稿会同步到 novel_projects，
// 采用后还能把下一章追加到同一个世界。
import { errorMessage, escapeAttr, escapeHtml, getJSON, html, postJSON, putJSON, deleteJSON, toast, trustedHtml } from "./api.ts";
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
const drafts = new Map<number, CreatorCardData>();
const contextOn = { scene: true, cast: true, recent: true };

import { formatBytes, novelBookIndexHtml, novelProjectRows, novelSearchRows, renderNovelUndo, renderNovelVersions, workspaceParent, workspacePathLabel } from "./creator-novel-view.ts";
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
  // 助手被收起到竖栏时，设定师需要先把右侧栏展开，否则浮层没有可依附的位置。
  if (openedFromAgent && $("#agentStage")?.hidden) {
    document.dispatchEvent(new CustomEvent(EVENTS.openAgent));
  }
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

import { createCreatorAdopt } from "./creator-adopt.ts";

const creatorAdopt = createCreatorAdopt({ state, renderAll, loadCharacters, selectCharacter, loadChat, closeCreator });
const { adoptCharacter, saveWorldBook, adoptWorld, adoptEnsemble, adoptPlot } = creatorAdopt;
function activeKind() {
  return kind;
}

function renderChips() {
  const box = $("#creatorChips");
  if (!box) return;
  const chips = [];
  if (state.character?.scenario) {
    chips.push(html`<button type="button" class="creator-chip${contextOn.scene ? " on" : ""}" data-context="scene">本场</button>`);
  }
  if (state.character?.name) {
    chips.push(html`<button type="button" class="creator-chip${contextOn.cast ? " on" : ""}" data-context="cast">在场 · ${state.character.name}</button>`);
  }
  if (state.chatId) {
    chips.push(html`<button type="button" class="creator-chip${contextOn.recent ? " on" : ""}" data-context="recent">最近 3 条</button>`);
  }
  box.innerHTML = html`${chips}`;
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
    if (getNovelText().trim().length < 200) {
      $("#creatorBrief")?.focus();
      toast("先选择一个 TXT/MD 章节文件，正文至少 200 字", true);
      return;
    }
    if (getNovelText().trim().length > 30000) {
      $("#creatorBrief")?.focus();
      toast("单次拆解只读一章：正文超过 3 万字，请先点「整本索引」，再从章节列表选一章", true);
      return;
    }
    if (!text) text = getNovelName() || "小说导入";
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
      payload.novel = getNovelText();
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

import { createCreatorWorkspace } from "./creator-workspace.ts";
const creatorWorkspace = createCreatorWorkspace();
const loadAgentDrafts = creatorWorkspace.loadAgentDrafts;
const openAgentDraftFile = creatorWorkspace.openAgentDraftFile;
import { createCreatorNovelSource } from "./creator-novel-source.ts";
import { createCreatorNovelProjects } from "./creator-novel-projects.ts";
const creatorNovelSource = createCreatorNovelSource();
const { indexNovelBook, openNovelSource, setNovelFile, clearNovelFile, getNovelText, getNovelName } = creatorNovelSource;
const creatorNovelProjects = createCreatorNovelProjects({
  getKind: () => kind,
  appendCard,
  switchKind,
  loadAgentDrafts,
  closeCreator,
  loadCharacters,
  loadSceneCatalog,
  openScene,
});
const { showNovelProjects, searchNovelProjects, openNovelProject, persistNovelProject, remixNovel, adoptNovel } = creatorNovelProjects;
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

function switchKind(next: string) {
  kind = next;
  if (next !== "novel") creatorNovelProjects.restoreThreadIfLeaving();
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
        : next === "ensemble"
          ? "Ctrl+Enter 生成一组"
          : "Ctrl+Enter 写一版";
  }
  const emptyCopy = $("#creatorEmptyCopy");
  if (emptyCopy) {
    const EMPTY_COPY: Record<string, string> = {
      ensemble: "<b>先定世界，再定人，最后开第一幕。</b>让设定师生成世界观、角色和场景，确认草稿后再写入项目。",
      character: "<b>先写一个让人记得住的角色。</b>说清名字、身份、欲望和秘密；设定师会先出草稿，你确认后再录入角色库。",
      world: "<b>先立一条世界规则。</b>说一个地点、规则或氛围；设定师会整理成世界书草稿，确认后再建世界。",
      plot: "<b>先给这一场一个钩子。</b>写清时间、地点、谁进来、留下什么悬念；设定师会生成场景节拍草稿，确认后插入本场。",
      novel: "<b>选一章 TXT / MD，拆成可开演的设定。</b>先导入单章正文点「拆这一章」，或先「整本索引」按章选择；拆解结果先出草稿，采用后才写入项目。",
      research: "<b>查人物、地点、年代和术语。</b>输入关键词或公开网址，设定师会整理带来源的考证笔记；笔记不会自动写入世界书。",
    };
    emptyCopy.innerHTML = EMPTY_COPY[next] || EMPTY_COPY.ensemble;
  }
}

import { createCreatorThreadActions } from "./creator-thread-actions.ts";
const creatorThreadActions = createCreatorThreadActions({
  ensembleTemplates: ENSEMBLE_TEMPLATES,
  closeCreator,
  openStarterLibrary,
  loadAgentDrafts,
  getWorkspacePath: () => creatorWorkspace.path,
  openAgentDraftFile,
  searchNovelProjects,
  drafts,
  cardHtml,
  persistNovelProject,
  remixNovel: (data, instruction) => remixNovel(data, instruction),
  getProjectId: () => creatorNovelProjects.getProjectId(),
  openNovelProject,
  openNovelSource,
  adopt,
  generate: (brief) => generate(brief),
  setPendingPrevious: (draft) => { pendingPrevious = draft; },
  getLastBrief: () => last?.brief || "",
});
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
    if ($("#agentDraftList")) loadAgentDrafts(creatorWorkspace.path);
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
  $("#creatorThread")?.addEventListener("click", creatorThreadActions.handleCreatorThreadClick);
  document.addEventListener(EVENTS.chatLoaded, renderChips);
  renderChips();
}

