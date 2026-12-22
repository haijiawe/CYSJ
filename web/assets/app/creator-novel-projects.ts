// 驻团设定师 · 小说草稿箱：列表、搜索、打开、持久化、改编与采用。
import { errorMessage, getJSON, html, postJSON, toast, trustedHtml } from "./api.ts";
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import { checkNovel, novelReviewStatePayload } from "./creator-fields.ts";
import { setBusy } from "./creator-busy.ts";
import type { CreatorCardData, CreatorDraft, CreatorResponse, AppendOptions, CreatorAdoptResult, CreatorSceneResult, CreatorCharacterResult } from "./creator-types.ts";
import { novelProjectRows, novelSearchRows, renderNovelUndo, renderNovelVersions } from "./creator-novel-view.ts";

export interface CreatorNovelProjectsDeps {
  getKind: () => string;
  appendCard: (response: CreatorResponse, brief?: string, note?: string, options?: AppendOptions) => void;
  switchKind: (next: string) => void;
  loadAgentDrafts: (path: string) => void | Promise<void>;
  closeCreator: () => void;
  loadCharacters: () => Promise<unknown>;
  loadSceneCatalog: () => Promise<unknown>;
  openScene: (id: string) => Promise<unknown>;
}

export function createCreatorNovelProjects(deps: CreatorNovelProjectsDeps) {
  const { getKind, appendCard, switchKind, loadAgentDrafts, closeCreator, loadCharacters, loadSceneCatalog, openScene } = deps;
  let novelProjectId = "";
  let threadBeforeProjects: string | null = null;
  let threadBeforeProjectsScroll = 0;
  let novelProjectsRequestSeq = 0;
async function searchNovelProjects(rawQuery: unknown) {
  const query = String(rawQuery || "").trim();
  if (!query) {
    await showNovelProjects();
    return;
  }
  const rows = $("#novelProjectRows");
  if (!rows) return;
  rows.innerHTML = html`<div class="draft-raw">搜索中…</div>`;
  try {
    const response = await getJSON(`api/creator/novel/search?q=${encodeURIComponent(query)}`);
    const results = Array.isArray(response?.results) ? response.results : [];
    rows.innerHTML = trustedHtml(novelSearchRows(results));
    const count = $("#novelProjectCount");
    if (count) count.textContent = `搜索「${query}」· ${results.length} 条`;
  } catch (err: unknown) {
    rows.innerHTML = html`<div class="draft-raw">搜索失败：${errorMessage(err)}</div>`;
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
  if (requestSeq !== novelProjectsRequestSeq || getKind() !== "novel") return;
  if (!thread.querySelector(".novel-preview")) {
    threadBeforeProjects = thread.innerHTML;
    threadBeforeProjectsScroll = thread.scrollTop;
  }
  thread.innerHTML = html`<div class="novel-preview"><div class="novel-section-head">小说草稿箱<span id="novelProjectCount">${projects.length} 本</span></div>
    <p class="creator-note">这里保存的是导入草稿和章节记录；点一本继续改，或从第一章开始追加下一章。</p>
    <div class="novel-search">
      <input id="novelProjectSearch" type="search" placeholder="搜书名、角色、场景、世界书…" autocomplete="off">
      <button type="button" data-novel-search>搜</button>
    </div>
    <div class="novel-projects" id="novelProjectRows">${trustedHtml(novelProjectRows(projects))}</div>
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


  return {
    showNovelProjects,
    searchNovelProjects,
    openNovelProject,
    persistNovelProject,
    remixNovel,
    adoptNovel,
    getProjectId: () => novelProjectId,
    restoreThreadIfLeaving: () => {
      const thread = $("#creatorThread");
      if (!thread || !thread.querySelector(".novel-preview")) return;
      thread.innerHTML = trustedHtml(threadBeforeProjects || "");
      thread.scrollTop = threadBeforeProjectsScroll;
      threadBeforeProjects = null;
      threadBeforeProjectsScroll = 0;
      novelProjectsRequestSeq += 1;
    },
  };
}