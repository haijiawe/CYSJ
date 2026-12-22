// 工作台 · 驻团设定师的小说草稿箱渲染与工作区展示辅助。
import { escapeHtml } from "./api.ts";
import { $ } from "./dom.ts";
import type { NovelChapter, NovelProject, NovelSearchHit, NovelVersion } from "./creator-types.ts";
export function novelProjectRow(project: NovelProject) {
  const world = project.adopted_world ? ` · 已采用「${escapeHtml(project.adopted_world)}」` : "";
  const chapters = Number(project.chapter_count || 0);
  const time = project.updated_at_ms ? new Date(project.updated_at_ms).toLocaleString() : "";
  return `<button class="novel-project-row" type="button" data-open-project="${escapeHtml(project.id || "")}">
    <b>${escapeHtml(project.title || "未命名小说")}</b>
    <span>${chapters} 章${world}${time ? ` · ${escapeHtml(time)}` : ""}</span>
  </button>`;
}

export function novelProjectRows(projects: NovelProject[]) {
  return projects.map(novelProjectRow).join("") || '<div class="draft-raw">还没有草稿；先导入一章。</div>';
}

export function novelSearchRows(results: NovelSearchHit[]) {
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

export function novelBookIndexHtml(result: {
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


export function formatBytes(value: unknown) {
  const bytes = Number(value);
  if (!Number.isFinite(bytes) || bytes < 0) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export function workspacePathLabel(path: string) {
  return !path || path === "." ? "工作区根目录" : path;
}

export function workspaceParent(path: string) {
  const parts = String(path || "")
    .split("/")
    .filter(Boolean);
  parts.pop();
  return parts.join("/") || ".";
}


export function renderNovelVersions(project: NovelProject) {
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

export function renderNovelUndo(project: NovelProject) {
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


