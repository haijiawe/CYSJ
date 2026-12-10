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

/** 创作侧栏里由模型生成、结构随类型变化的对象，只声明界面真正读取的字段。 */
interface CreatorBeat {
  text?: string;
  summary?: string;
  action?: string;
  kind?: string;
  branch?: string;
  [key: string]: unknown;
}

interface CreatorEntry {
  keys?: string[];
  key?: string | string[];
  content?: string;
  comment?: string;
  kind?: string;
  secondary_keys?: string[];
  constant?: boolean;
  priority?: number | string;
  evidence?: string;
  [key: string]: unknown;
}

interface CreatorCharacter {
  name?: string;
  tagline?: string;
  description?: string;
  personality?: string;
  scenario?: string;
  first_mes?: string;
  mes_example?: string;
  tags?: string | string[];
  avatar_prompt?: string;
  role?: string;
  voice?: string;
  knows?: string[];
  unknown?: string[];
  playable?: boolean;
  tier?: string;
  identity?: string;
  aliases?: string[];
  evidence?: string;
  [key: string]: unknown;
}

interface CreatorScene {
  name?: string;
  mode?: string;
  starter?: boolean;
  cast?: string[];
  place?: string;
  time?: string;
  scene?: string;
  goal?: string;
  entry?: string;
  exit?: string;
  opening?: string;
  speaker?: string;
  [key: string]: unknown;
}

interface CreatorAct {
  act?: string;
  title?: string;
  summary?: string;
  beats?: CreatorBeat[];
  [key: string]: unknown;
}

interface CreatorReviewIssue {
  severity?: string;
  kind?: string;
  target_type?: string;
  target_id?: string;
  field?: string;
  detail?: string;
  evidence?: string;
  fix?: string;
  [key: string]: unknown;
}

interface CreatorStart {
  scene?: string;
  opening?: string;
  player_roles?: Array<{ id?: string; label?: string; description?: string; [key: string]: unknown }>;
  default_role?: string;
  suggested_actions?: string[];
  player_knows?: string[];
  [key: string]: unknown;
}

interface CreatorMeta {
  source_chars?: number;
  coverage?: string;
  max_chapter_chars?: number;
  worldbook_warnings?: string[];
  unit_count?: number;
  world_entry_count?: number;
  character_count?: number;
  scene_count?: number;
  review_count?: number;
  [key: string]: unknown;
}

interface CreatorDraft {
  book_name?: string;
  name?: string;
  tagline?: string;
  description?: string;
  personality?: string;
  scenario?: string;
  first_mes?: string;
  mes_example?: string;
  tags?: string | string[];
  avatar_prompt?: string;
  role?: string;
  voice?: string;
  knows?: string[];
  unknown?: string[];
  playable?: boolean;
  characters?: CreatorCharacter[];
  entries?: CreatorEntry[];
  world?: { book_name?: string; entries?: CreatorEntry[] };
  opening?: { speaker?: string; summary?: string; scene?: string; text?: string; beats?: CreatorBeat[] };
  beats?: CreatorBeat[];
  scene?: string | CreatorScene;
  title?: string;
  logline?: string;
  genre?: string[];
  outline?: CreatorAct[];
  scenes?: CreatorScene[];
  meta?: CreatorMeta;
  start?: CreatorStart;
  review?: CreatorReviewIssue[];
  issues?: unknown[];
  character_graph?: { characters?: CreatorCharacter[]; unresolved?: unknown[] };
}

interface ResearchResult {
  url?: string;
  title?: string;
  snippet?: string;
  [key: string]: unknown;
}

interface ResearchPage {
  text?: string;
  truncated?: boolean;
  [key: string]: unknown;
}

interface CreatorCardData {
  kind: string;
  draft: CreatorDraft;
  raw?: string;
  brief?: string;
  projectId?: string;
  issues?: unknown[];
  ignoredReviewKeys?: string[];
  persistPromise?: Promise<unknown>;
  [key: string]: unknown;
}

interface CreatorResponse {
  kind?: string;
  draft?: CreatorDraft;
  raw?: string;
  issues?: unknown[];
  notes?: string;
  [key: string]: unknown;
}

interface AppendOptions {
  projectId?: string;
  ignoredReviewKeys?: unknown[];
  persist?: boolean;
  [key: string]: unknown;
}

interface CreatorLastDraft {
  brief: string;
  kind: string;
  draft: CreatorDraft;
}

interface NovelChapter {
  index?: number;
  title?: string;
  undo?: unknown;
  append?: boolean;
  [key: string]: unknown;
}

interface NovelVersion {
  draft?: CreatorDraft;
  note?: string;
  saved_at_ms?: number;
  [key: string]: unknown;
}

interface NovelProject {
  id?: string;
  title?: string;
  adopted_world?: string;
  chapter_count?: number;
  updated_at_ms?: number;
  draft?: CreatorDraft;
  review_state?: Record<string, string>;
  versions?: NovelVersion[];
  chapters?: NovelChapter[];
  [key: string]: unknown;
}

interface NovelSearchHit {
  project_id?: string;
  title?: string;
  matched_in?: string;
  chapter_index?: number;
  chapter_title?: string;
  updated_at_ms?: number;
  snippet?: string;
  [key: string]: unknown;
}

interface AgentDraftEntry {
  path?: string;
  name?: string;
  is_dir?: boolean;
  is_symlink?: boolean;
  bytes?: number;
  [key: string]: unknown;
}

interface AgentWorkspaceResponse {
  path?: string;
  entries?: AgentDraftEntry[];
  [key: string]: unknown;
}

interface AgentFileResponse {
  path?: string;
  bytes?: number;
  truncated?: boolean;
  content?: string;
  [key: string]: unknown;
}

interface CreatorSceneResult {
  id?: string;
  name?: string;
  starter?: boolean;
  [key: string]: unknown;
}

interface CreatorCharacterResult {
  id: string;
  name?: string;
  [key: string]: unknown;
}

interface CreatorAdoptResult {
  world?: string;
  scenes?: CreatorSceneResult[];
  characters?: CreatorCharacterResult[];
  starter?: string;
  append?: boolean;
  chapter_index?: number;
  project_id?: string;
  [key: string]: unknown;
}

let kind = "ensemble";
let last: CreatorLastDraft | null = null;
let pendingPrevious: CreatorDraft | null = null;
let draftSeq = 0;
let adoptedCount = 0;
let openedFromAgent = false;
let novelText = "";
let novelName = "";
let novelProjectId = "";
let researchQuery = "";
let researchResults: ResearchResult[] = [];
const researchFetched = new Map<string, ResearchPage>();
const researchSaved = new Set<string>();
let researchRequestSeq = 0;
let agentDraftPath = ".";
let agentDraftRequestSeq = 0;
let agentPreviewRequestSeq = 0;
let threadBeforeProjects: string | null = null;
let threadBeforeProjectsScroll = 0;
let novelProjectsRequestSeq = 0;
const drafts = new Map<number, CreatorCardData>();
const contextOn = { scene: true, cast: true, recent: true };

const KIND_LABEL: Record<string, string> = { ensemble: "成团", character: "角色", world: "世界", plot: "场景", novel: "小说", research: "考证" };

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
  document.dispatchEvent(new CustomEvent("dimworld:creator-opened"));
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
  if (wasOpen) document.dispatchEvent(new CustomEvent("dimworld:creator-closed"));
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

function row(label: string, value: unknown, clamp = "") {
  if (!value) return "";
  const text = Array.isArray(value) ? value.join(" · ") : String(value);
  return `<div class="draft-row"><span class="draft-key">${escapeHtml(label)}</span><span class="draft-val ${clamp}">${escapeHtml(text)}</span></div>`;
}

function characterFields(draft: CreatorDraft) {
  return [
    row("名字", draft.name),
    row("一句话", draft.tagline),
    row("描述", draft.description, "clamp"),
    row("性格", draft.personality, "clamp"),
    row("场景", draft.scenario, "clamp"),
    row("开场白", draft.first_mes, "clamp"),
    row("示例", draft.mes_example, "clamp"),
    row("标签", draft.tags),
    row("头像", draft.avatar_prompt, "clamp"),
  ].join("");
}

function entryKeys(entry: CreatorEntry) {
  const raw = entry?.keys ?? entry?.key ?? [];
  if (Array.isArray(raw)) return raw.map((key) => String(key).trim()).filter(Boolean);
  return String(raw)
    .split(/[,，、]/)
    .map((key) => key.trim())
    .filter(Boolean);
}

function beatText(beat: CreatorBeat | string | null | undefined) {
  if (typeof beat === "string") return beat;
  if (beat && typeof beat === "object") return beat.text || beat.summary || beat.action || "";
  return String(beat ?? "");
}

function worldFields(draft: CreatorDraft) {
  const entries = Array.isArray(draft.entries) ? draft.entries : [];
  if (!entries.length) return `<div class="draft-raw">这版没有条目，换一版或手动补。</div>`;
  return entries
    .map(
      (entry, index) => `<div class="draft-row"><span class="draft-key">条目 ${index + 1}</span><span class="draft-val">
        <b>${escapeHtml(entryKeys(entry).join(" / ") || "无触发词")}</b><br>
        ${escapeHtml(entry.content || "")}
      </span></div>`,
    )
    .join("");
}

function plotFields(draft: CreatorDraft) {
  const beats = Array.isArray(draft.beats) ? draft.beats : [];
  const scene = String(draft.scene || "").trim();
  const sceneRow = scene
    ? `<div class="draft-row"><span class="draft-key">场景</span><span class="draft-val">${escapeHtml(scene)}</span></div>`
    : "";
  if (!beats.length) return `${sceneRow}<div class="draft-raw">这版没有节拍，换一版或手动补。</div>`;
  return (
    sceneRow +
    beats
      .map(
        (beat, index) =>
          `<div class="draft-row"><span class="draft-key">${index + 1} · ${escapeHtml(beat.kind || "beat")}</span><span class="draft-val">${escapeHtml(beat.text || "")}${beat.branch ? `<br><span class="ghost-link">分支：${escapeHtml(beat.branch)}</span>` : ""}</span></div>`,
      )
      .join("")
  );
}

function worldEntries(draft: CreatorDraft): CreatorEntry[] {
  const raw = draft?.world?.entries ?? draft?.entries;
  if (Array.isArray(raw)) return raw.filter(Boolean);
  if (raw && typeof raw === "object") return Object.values(raw).filter(Boolean) as CreatorEntry[];
  return [];
}

function ensembleCharacters(draft: CreatorDraft): CreatorCharacter[] {
  return Array.isArray(draft?.characters) ? draft.characters.filter((item) => item && typeof item === "object") : [];
}

function ensembleOpening(draft: CreatorDraft) {
  const opening = draft?.opening;
  return opening && typeof opening === "object" ? opening : {};
}

function ensembleCharacter(draft: CreatorCharacter, index: number) {
  const tags = Array.isArray(draft.tags) ? draft.tags : draft.tags ? [draft.tags] : [];
  const description = String(draft.description || "").trim();
  const personality = String(draft.personality || "").trim();
  const scenario = String(draft.scenario || "").trim();
  const firstMes = String(draft.first_mes || "").trim();
  const role = String(draft.role || "").trim();
  const voice = String(draft.voice || "").trim();
  const knows = Array.isArray(draft.knows) ? draft.knows.filter(Boolean).slice(0, 3) : [];
  const unknown = Array.isArray(draft.unknown) ? draft.unknown.filter(Boolean).slice(0, 3) : [];
  const roleLabel = { protagonist: "主角", antagonist: "反派", support: "配角", npc: "NPC" }[role] || role;
  return `<article class="ensemble-char">
    <div class="ensemble-char-head"><span class="ensemble-num">${String(index + 1).padStart(2, "0")}</span><b>${escapeHtml(draft.name || "未命名")}</b><span>${escapeHtml(draft.tagline || "")}</span></div>
    ${roleLabel || draft.playable ? `<div class="ensemble-char-line"><span class="ensemble-label">定位</span><span>${escapeHtml([roleLabel, draft.playable ? "可扮演" : ""].filter(Boolean).join(" · "))}</span></div>` : ""}
    <p><span class="ensemble-label">身份</span>${escapeHtml(description || "身份与处境未写")}</p>
    <div class="ensemble-char-line"><span class="ensemble-label">性格</span><span>${escapeHtml(personality || "性格未写")}</span></div>
    ${voice ? `<div class="ensemble-char-line"><span class="ensemble-label">语感</span><span>${escapeHtml(voice)}</span></div>` : ""}
    ${scenario ? `<div class="ensemble-char-line"><span class="ensemble-label">入场</span><span>${escapeHtml(scenario)}</span></div>` : ""}
    ${firstMes ? `<div class="ensemble-char-line ensemble-char-voice"><span class="ensemble-label">开口</span><span>${escapeHtml(firstMes)}</span></div>` : ""}
    ${knows.length ? `<div class="ensemble-char-line"><span class="ensemble-label">知道</span><span>${escapeHtml(knows.join("；"))}</span></div>` : ""}
    ${unknown.length ? `<div class="ensemble-char-line"><span class="ensemble-label">不知道</span><span>${escapeHtml(unknown.join("；"))}</span></div>` : ""}
    <div class="ensemble-char-foot"><span>标签</span><span>${escapeHtml(tags.slice(0, 2).join(" / ") || "无标签")}</span></div>
  </article>`;
}

function ensembleFields(draft: CreatorDraft) {
  const entries = worldEntries(draft);
  const characters = ensembleCharacters(draft);
  const opening = ensembleOpening(draft);
  const book = draft?.world?.book_name || "未命名世界";
  const beats = Array.isArray(opening.beats) ? opening.beats : [];
  const worldNotes = entries.length
    ? entries
        .slice(0, 3)
        .map(
          (entry) => `<div class="ensemble-world-note">
            <span class="ensemble-world-keys">${entryKeys(entry).map((key) => `<i>${escapeHtml(key)}</i>`).join("") || "<i>无关键词</i>"}</span>
            <p>${escapeHtml(String(entry.content || "").trim() || "条目正文未写")}</p>
          </div>`,
        )
        .join("")
    : '<div class="draft-raw">这版还没有世界书条目，换一版。</div>';
  return `<div class="ensemble-preview">
    <div class="ensemble-world">
      <div class="ensemble-kicker">世界观 · 一页纸</div>
      <b>${escapeHtml(book)}</b>
      <span>${entries.length} 条世界规则 · ${characters.length} 位角色</span>
      <div class="ensemble-world-notes">${worldNotes}</div>
      ${entries.length > 3 ? `<span class="ensemble-more">还有 ${entries.length - 3} 条，采用后全部写入世界书</span>` : ""}
    </div>
    <div class="ensemble-section-head">角色 · 三张卡</div>
    <div class="ensemble-cast">${characters.map((item, index) => ensembleCharacter(item, index)).join("") || '<div class="draft-raw">这版没有角色，换一版。</div>'}</div>
    <div class="ensemble-opening">
      <div class="ensemble-kicker">第一幕 · ${escapeHtml(opening.speaker || "待定")}</div>
      <b>${escapeHtml(opening.summary || "还没有开场")}</b>
      <p><span class="ensemble-label">时间地点</span>${escapeHtml(opening.scene || "未写")}</p>
      <div class="ensemble-opening-text">${escapeHtml(opening.text || "")}</div>
      ${beats.length ? `<div class="ensemble-section-sub">可演方向</div><ol>${beats.map((beat) => `<li>${escapeHtml(beatText(beat))}</li>`).join("")}</ol>` : ""}
    </div>
  </div>`;
}

function novelEntries(draft: CreatorDraft): CreatorEntry[] {
  return Array.isArray(draft?.world?.entries) ? draft.world.entries.filter(Boolean) : [];
}

function novelOutline(draft: CreatorDraft): CreatorAct[] {
  return Array.isArray(draft?.outline) ? draft.outline.filter(Boolean) : [];
}

function novelScenes(draft: CreatorDraft): CreatorScene[] {
  return Array.isArray(draft?.scenes) ? draft.scenes.filter(Boolean) : [];
}

function novelGraphCharacters(draft: CreatorDraft): CreatorCharacter[] {
  const characters = draft?.character_graph?.characters;
  return Array.isArray(characters) ? characters.filter((item) => item && typeof item === "object") : [];
}

function novelReview(draft: CreatorDraft): CreatorReviewIssue[] {
  return Array.isArray(draft?.review) ? draft.review.filter((item) => item && typeof item === "object") : [];
}

function novelIssueKey(issue: CreatorReviewIssue) {
  return [issue.target_type, issue.target_id, issue.field, String(issue.detail || "").trim()]
    .map((value) => String(value || "").trim())
    .join("|");
}

function novelReviewStatePayload(keys: string[] = []) {
  return Object.fromEntries((Array.isArray(keys) ? keys : []).map((key) => [key, "ignored"]));
}

function novelGraphFields(draft: CreatorDraft) {
  const characters = novelGraphCharacters(draft);
  const unresolved = Array.isArray(draft?.character_graph?.unresolved)
    ? draft.character_graph.unresolved.filter(Boolean)
    : [];
  if (!characters.length && !unresolved.length) return "";
  const tierLabel: Record<string, string> = { core: "核心", support: "配角", minor: "功能" };
  const rows = characters
    .map((item) => {
      const name = String(item.name || "未命名").trim();
      const tier = tierLabel[String(item.tier || "")] || "角色";
      const identity = String(item.identity || "").trim();
      const aliases = Array.isArray(item.aliases) ? item.aliases.filter(Boolean) : [];
      const evidence = String(item.evidence || "").trim();
      return `<div class="novel-graph-row">
        <div class="novel-graph-name"><b>${escapeHtml(name)}</b><span>${escapeHtml(tier)}${identity ? ` · ${escapeHtml(identity)}` : ""}</span></div>
        ${aliases.length ? `<p>别名：${escapeHtml(aliases.join("、"))}</p>` : ""}
        ${evidence ? `<i>依据：${escapeHtml(evidence)}</i>` : ""}
      </div>`;
    })
    .join("");
  return `<div class="novel-section-head">角色图谱<span>${characters.length} 人 · 已归并别名</span></div>
    <div class="novel-graph">${rows || '<div class="draft-raw">这版没有角色图谱。</div>'}
      ${unresolved.length ? `<div class="creator-note">未确认：${escapeHtml(unresolved.join("、"))}</div>` : ""}
    </div>`;
}

function novelReviewFields(draft: CreatorDraft, id = 0, ignoredKeys: string[] = []) {
  const review = novelReview(draft);
  if (!review.length) return "";
  const ignoredSet = new Set(Array.isArray(ignoredKeys) ? ignoredKeys : []);
  const kindLabel: Record<string, string> = {
    missing_character: "漏角色",
    wrong_identity: "认错人",
    unsupported_detail: "无依据细节",
    missing_scene: "漏场景",
    contradiction: "前后矛盾",
    worldbook_gap: "世界书缺口",
  };
  return `<div class="novel-section-head">审稿<span>${review.length} 处待确认${ignoredSet.size ? ` · 已忽略 ${ignoredSet.size} 处` : ""} · 默认接受，可勾选或忽略</span></div>
    <div class="novel-review">${review
      .map((issue, index) => {
        const severity = ["high", "medium", "low"].includes(String(issue.severity || "")) ? String(issue.severity) : "low";
        const kind = kindLabel[String(issue.kind || "")] || "待确认";
        const evidence = String(issue.evidence || "").trim();
        const fix = String(issue.fix || "").trim();
        const target = [issue.target_type, issue.target_id, issue.field]
          .filter(Boolean)
          .join(" / ");
        const key = novelIssueKey(issue);
        const ignored = ignoredSet.has(key);
        return `<div class="novel-review-item is-${severity}${ignored ? " is-ignored" : ""}">
          <div class="novel-review-tools">
            <label class="novel-review-pick"><input type="checkbox" data-review-pick="${id}" data-review-index="${index}" ${ignored ? "disabled" : "checked"}><span>修这条</span></label>
            <button class="novel-review-ignore" type="button" data-review-ignore="${id}" data-review-key="${escapeHtml(key)}">${ignored ? "恢复" : "忽略"}</button>
          </div>
          <div><b>${escapeHtml(kind)}</b><span>${escapeHtml(String(issue.detail || ""))}</span></div>
          ${target ? `<p>定位：${escapeHtml(target)}</p>` : ""}
          ${evidence ? `<p>依据：${escapeHtml(evidence)}</p>` : ""}
          ${fix ? `<p>建议：${escapeHtml(fix)}</p>` : ""}
        </div>`;
      })
      .join("")}</div>`;
}

function novelMeta(draft: CreatorDraft) {
  return draft?.meta && typeof draft.meta === "object" ? draft.meta : {};
}

function novelStart(draft: CreatorDraft) {
  return draft?.start && typeof draft.start === "object" ? draft.start : {};
}

function novelKindLabel(kind: unknown) {
  return {
    era: "时代",
    place: "地点",
    faction: "势力",
    society: "社会",
    rule: "规则",
    item: "物品",
    history: "历史",
    conflict: "冲突",
    hook: "钩子",
    term: "术语",
  }[String(kind || "")] || "设定";
}

function novelHealthFields(draft: CreatorDraft) {
  const meta = novelMeta(draft);
  const entries = novelEntries(draft);
  const outline = novelOutline(draft);
  const characters = ensembleCharacters(draft);
  const scenes = novelScenes(draft);
  const review = novelReview(draft);
  const count = (key: string, fallback: number) => {
    const value = Number(meta[key]);
    return Number.isFinite(value) && value >= 0 ? value : fallback;
  };
  const sourceChars = count("source_chars", 0);
  const coverage = meta.coverage === "single_chapter" ? "单章精读" : String(meta.coverage || "单章精读");
  const warnings = Array.isArray(meta.worldbook_warnings) ? meta.worldbook_warnings.filter(Boolean) : [];
  const rows = [
    ["故事单元", count("unit_count", outline.length)],
    ["世界书", count("world_entry_count", entries.length)],
    ["角色", count("character_count", characters.length)],
    ["场景", count("scene_count", scenes.length)],
    ["待确认", count("review_count", review.length)],
    ["导入问题", count("issue_count", Array.isArray(draft?.issues) ? draft.issues.length : 0)],
  ];
  return `<div class="novel-health">
    <div class="novel-health-head"><b>导入体检</b><span>${escapeHtml(coverage)}${sourceChars ? ` · 原文 ${sourceChars} 字` : ""}${meta.max_chapter_chars ? ` · 上限 ${meta.max_chapter_chars} 字` : ""}</span></div>
    <div class="novel-health-grid">${rows.map(([label, value]) => `<div><b>${escapeHtml(String(value))}</b><span>${escapeHtml(label)}</span></div>`).join("")}</div>
    ${warnings.length ? `<div class="novel-health-warn">世界书建议：${warnings.map((item) => escapeHtml(item)).join("；")}</div>` : ""}
  </div>`;
}

function novelEntryCard(entry: CreatorEntry) {
  const keys = entryKeys(entry);
  const secondary = Array.isArray(entry.secondary_keys) ? entry.secondary_keys.filter(Boolean) : [];
  const kind = novelKindLabel(entry.kind);
  const constant = entry.constant === true;
  const priority = Number(entry.priority);
  const evidence = String(entry.evidence || "").trim();
  return `<div class="novel-entry${constant ? " is-constant" : ""}">
    <div class="novel-entry-head"><b>${escapeHtml(String(entry.comment || kind || "未命名设定"))}</b><span class="novel-badge">${escapeHtml(kind)}</span>${constant ? '<span class="novel-badge is-constant">常驻</span>' : ""}${Number.isFinite(priority) ? `<span class="novel-badge is-priority">优先级 ${escapeHtml(String(priority))}</span>` : ""}</div>
    <div class="novel-entry-keys">${keys.map((key) => `<i>${escapeHtml(key)}</i>`).join("") || "<i>无触发词</i>"}${secondary.length ? `<span>限定：${secondary.map((key) => escapeHtml(key)).join(" / ")}</span>` : ""}</div>
    <p>${escapeHtml(String(entry.content || "").trim() || "条目正文未写")}</p>
    ${evidence ? `<div class="novel-entry-evidence">依据：${escapeHtml(evidence)}</div>` : ""}
  </div>`;
}

function novelStartFields(draft: CreatorDraft) {
  const start = novelStart(draft);
  if (!start.scene && !start.opening) return "";
  const roles = Array.isArray(start.player_roles) ? start.player_roles.filter(Boolean) : [];
  const defaultRole = roles.find((role) => role.id === start.default_role);
  const roleText = defaultRole ? `${defaultRole.label || defaultRole.id} · ${defaultRole.description || ""}` : String(start.default_role || "原主角");
  const actions = Array.isArray(start.suggested_actions) ? start.suggested_actions.filter(Boolean) : [];
  const knows = Array.isArray(start.player_knows) ? start.player_knows.filter(Boolean) : [];
  return `<div class="novel-section-head">开局包<span>直接可开演</span></div>
    <div class="novel-start">
      <div class="novel-start-row"><span>你演谁</span><b>${escapeHtml(roleText)}</b></div>
      <div class="novel-start-row"><span>从哪开始</span><b>${escapeHtml(String(start.scene || "未指定场景"))}</b></div>
      ${start.opening ? `<div class="novel-scene-opening">${escapeHtml(String(start.opening))}</div>` : ""}
      ${knows.length ? `<div class="novel-start-list"><span>开局已知</span><ul>${knows.map((item) => `<li>${escapeHtml(String(item))}</li>`).join("")}</ul></div>` : ""}
      ${actions.length ? `<div class="novel-start-list"><span>建议行动</span><ol>${actions.map((item) => `<li>${escapeHtml(String(item))}</li>`).join("")}</ol></div>` : ""}
    </div>`;
}

function novelFields(draft: CreatorDraft, id = 0, ignoredKeys: string[] = []) {
  const title = String(draft?.title || "未命名小说");
  const logline = String(draft?.logline || "");
  const genre = Array.isArray(draft?.genre) ? draft.genre.filter(Boolean) : [];
  const entries = novelEntries(draft);
  const outline = novelOutline(draft);
  const characters = ensembleCharacters(draft);
  const scenes = novelScenes(draft);
  const entryHtml = entries.map((entry) => novelEntryCard(entry)).join("");
  const outlineHtml = outline
    .map((act, index) => {
      const beats = Array.isArray(act.beats) ? act.beats : [];
      const name = [act.act, act.title].filter(Boolean).join(" · ") || `第 ${index + 1} 幕`;
      return `<div class="novel-act"><b>${escapeHtml(name)}</b>
        <p>${escapeHtml(String(act.summary || ""))}</p>
        ${beats.length ? `<ol>${beats.map((beat) => `<li>${escapeHtml(beatText(beat))}</li>`).join("")}</ol>` : ""}
      </div>`;
    })
    .join("");
  const sceneHtml = scenes
    .map((scene) => {
      const cast = Array.isArray(scene.cast) ? scene.cast.filter(Boolean) : [];
      return `<div class="novel-scene${scene.starter ? " is-starter" : ""}">
        <div class="novel-scene-head"><b>${escapeHtml(scene.name || "未命名场景")}</b><span>${scene.mode === "group" ? "多人" : "单人"} · ${escapeHtml(cast.join("、") || "无 cast")}</span>${scene.starter ? '<span class="novel-badge is-starter">起始</span>' : ""}</div>
        <p>${escapeHtml([scene.place, scene.time, scene.scene].filter(Boolean).join(" · ") || "时间地点未写")}</p>
        ${scene.goal ? `<p>目标：${escapeHtml(String(scene.goal))}</p>` : ""}
        ${scene.entry || scene.exit ? `<p class="novel-scene-flow">${escapeHtml([scene.entry ? `入场：${scene.entry}` : "", scene.exit ? `退场：${scene.exit}` : ""].filter(Boolean).join("　"))}</p>` : ""}
        ${scene.opening ? `<div class="novel-scene-opening">${escapeHtml(String(scene.opening))}</div>` : ""}
      </div>`;
    })
    .join("");
  const graphHtml = novelGraphFields(draft);
  const reviewHtml = novelReviewFields(draft, id, ignoredKeys);
  return `<div class="novel-preview">
    <div class="novel-hero">
      <div class="novel-kicker">小说改编 · 文本世界入口</div>
      <b>${escapeHtml(title)}</b>
      ${logline ? `<p>${escapeHtml(logline)}</p>` : ""}
      ${genre.length ? `<div class="novel-tags">${genre.map((tag) => `<i>${escapeHtml(tag)}</i>`).join("")}</div>` : ""}
      <p class="creator-note">导入只读这一章；世界书、角色、场景和开局包都能直接进项目。要换大纲或剧情，点下面的「按我的要求改」，只改副本，不覆盖原稿。</p>
    </div>
    ${novelHealthFields(draft)}
    <div class="novel-section-head">世界书<span>${entries.length} 条 · 分类型 / 可触发 / 有优先级</span></div>
    <div class="novel-entries">${entryHtml || '<div class="draft-raw">这版没有世界书条目。</div>'}</div>
    <div class="novel-section-head">大纲<span>${outline.length} 幕</span></div>
    <div class="novel-outline">${outlineHtml || '<div class="draft-raw">这版没有大纲。</div>'}</div>
    ${graphHtml}
    <div class="novel-section-head">角色<span>${characters.length} 张卡</span></div>
    <div class="novel-cast">${characters.map((item, index) => ensembleCharacter(item, index)).join("") || '<div class="draft-raw">这版没有角色。</div>'}</div>
    <div class="novel-section-head">场景<span>${scenes.length} 个入口</span></div>
    <div class="novel-scenes">${sceneHtml || '<div class="draft-raw">这版没有场景。</div>'}</div>
    ${novelStartFields(draft)}
    ${reviewHtml}
  </div>`;
}

function checkNovel(draft: CreatorDraft) {
  const issues = [];
  const entries = novelEntries(draft);
  const outline = novelOutline(draft);
  const characters = ensembleCharacters(draft);
  const scenes = novelScenes(draft);
  const names = characters.map((item) => String(item.name || "").trim()).filter(Boolean);
  const genericKeys = new Set(["世界", "故事", "剧情", "人物", "设定", "这里", "他们", "主角", "场景", "东西"]);
  if (!String(draft?.title || "").trim()) issues.push("缺书名");
  if (!String(draft?.world?.book_name || "").trim()) issues.push("世界观缺书名");
  if (entries.length < 5) issues.push("世界书少于 5 条，文本世界容易只剩大纲");
  if (entries.length > 24) issues.push("世界书超过 24 条，先合并重复设定");
  let constantCount = 0;
  entries.forEach((entry, index) => {
    const content = String(entry?.content || "").trim();
    const keys = entryKeys(entry);
    const constant = entry?.constant === true;
    if (constant) constantCount += 1;
    if (content.length < 50) issues.push(`世界书第 ${index + 1} 条正文太短`);
    if (content.length > 320) issues.push(`世界书第 ${index + 1} 条超过 320 字，建议拆条`);
    if (!keys.length && !constant) issues.push(`世界书第 ${index + 1} 条没有触发词，也不是常驻`);
    if (keys.length && keys.every((key) => genericKeys.has(String(key).trim()))) issues.push(`世界书第 ${index + 1} 条只用了泛化触发词`);
  });
  if (constantCount > 3) issues.push(`世界书常驻条目 ${constantCount} 条，超过 3 条会挤占上下文`);
  if (outline.length < 2) issues.push("大纲少于 2 幕，主线立不住");
  outline.forEach((act, index) => {
    if (!String(act?.summary || "").trim()) issues.push(`大纲第 ${index + 1} 幕缺摘要`);
    if (!Array.isArray(act?.beats) || !act.beats.length) issues.push(`大纲第 ${index + 1} 幕缺节拍`);
  });
  if (characters.length < 1) issues.push("没有角色");
  if (new Set(names).size !== names.length) issues.push("角色名有重复");
  characters.forEach((item) => {
    if (!item.name) issues.push("有角色缺名字");
    for (const [field, label] of [
      ["tagline", "一句话身份"],
      ["description", "身份/处境"],
      ["personality", "性格"],
      ["scenario", "入场场景"],
      ["first_mes", "开场白"],
    ]) {
      if (!String(item[field] || "").trim()) issues.push(`${item.name || "某个角色"}缺${label}`);
    }
    issues.push(...characterFieldIssues(item));
  });
  if (scenes.length < 1) issues.push("没有可玩场景");
  const starters = scenes.filter((scene) => scene?.starter === true);
  if (scenes.length && starters.length !== 1) issues.push("起始场景必须且只能有 1 个");
  scenes.forEach((scene, index) => {
    const label = String(scene?.name || `场景 ${index + 1}`);
    if (!String(scene?.scene || "").trim()) issues.push(`${label}缺时间地点`);
    if (!String(scene?.opening || "").trim()) issues.push(`${label}缺开场`);
    const cast = Array.isArray(scene?.cast) ? scene.cast.filter(Boolean) : [];
    if (!cast.length) issues.push(`${label}没有 cast`);
    cast.forEach((name) => {
      if (!names.includes(String(name))) issues.push(`${label}的 cast「${name}」不在角色表里`);
    });
    const speaker = String(scene?.speaker || "").trim();
    if (speaker && !cast.includes(speaker)) issues.push(`${label}的 speaker 不在 cast 里`);
  });
  return issues;
}

function characterFieldIssues(item: CreatorCharacter) {
  const issues = [];
  const name = String(item?.name || "某个角色");
  const description = String(item?.description || "").trim();
  const personality = String(item?.personality || "").trim();
  if (personality.length > 600) {
    issues.push(`${name}的性格 ${personality.length} 字，超过 600 字；把经历挪到描述或场景`);
  }
  if (description.length >= 40 && personality.includes(description)) {
    issues.push(`${name}的性格直接复述了描述，改成短行为倾向`);
  }
  if (String(item?.scenario || "").trim().length > 500) {
    issues.push(`${name}的场景超过 500 字，只写当下情境`);
  }
  return issues;
}

function checkEnsemble(draft: CreatorDraft) {
  const issues = [];
  const entries = worldEntries(draft);
  const characters = ensembleCharacters(draft);
  const names = characters.map((item) => String(item.name || "").trim()).filter(Boolean);
  const opening = ensembleOpening(draft);
  if (!draft?.world?.book_name) issues.push("世界书缺书名");
  if (entries.length < 3) issues.push("世界书少于 3 条，场景容易发空");
  if (entries.length > 6) issues.push("世界书超过 6 条，先把场景收窄");
  entries.forEach((entry, index) => {
    if (!String(entry?.content || "").trim()) issues.push(`世界书第 ${index + 1} 条没有正文`);
    if (!entryKeys(entry).length) issues.push(`世界书第 ${index + 1} 条没有触发词`);
  });
  if (characters.length !== 3) issues.push("角色需要恰好 3 个");
  if (new Set(names).size !== names.length) issues.push("角色名有重复");
  characters.forEach((item) => {
    if (!item.name) issues.push("有角色缺名字");
    if (!String(item.description || "").trim()) issues.push(`${item.name || "某个角色"}缺身份/处境`);
    if (!String(item.personality || "").trim()) issues.push(`${item.name || "某个角色"}缺性格`);
    if (!String(item.scenario || "").trim()) issues.push(`${item.name || "某个角色"}缺入场场景`);
    if (!String(item.first_mes || "").trim()) issues.push(`${item.name || "某个角色"}缺开场白`);
    issues.push(...characterFieldIssues(item));
  });
  if (!String(opening.scene || "").trim()) issues.push("第一幕缺时间地点");
  if (!String(opening.text || "").trim()) issues.push("第一幕没有可开演的正文");
  if (!String(opening.speaker || "").trim()) issues.push("第一幕缺说话人");
  else if (!names.includes(String(opening.speaker))) issues.push("第一幕的说话人不在角色表里");
  return issues;
}

function cardHtml(id: number, data: CreatorCardData) {
  const draft = data.draft || {};
  const body =
    data.kind === "ensemble"
      ? ensembleFields(draft)
      : data.kind === "novel"
        ? novelFields(draft, id, data.ignoredReviewKeys || [])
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

function isResearchUrl(value: unknown) {
  return /^https?:\/\/\S+$/i.test(String(value || "").trim());
}

function researchHost(url: string) {
  try {
    return new URL(url).hostname.replace(/^www\./i, "");
  } catch {
    return String(url || "");
  }
}

function renderResearchHome() {
  const thread = $("#researchThread");
  if (!thread) return;
  thread.innerHTML = `<div class="research-home">
    <div class="novel-section-head">设定考证<span>公开网页 · 来源可追溯</span></div>
    <p class="creator-note">查人物、地点、年代、术语和背景资料。网页只作参考，不会自动写入世界书；觉得有用再点「存为笔记」。</p>
    <div class="research-status" id="researchStatus">输入关键词，或粘贴一个公开网址。Ctrl+Enter 开始。</div>
    <div class="research-results" id="researchResults"></div>
  </div>`;
  thread.dataset.ready = "1";
}

function researchCardHtml(item: ResearchResult, index: number) {
  const url = String(item?.url || "");
  const title = String(item?.title || researchHost(url) || "未命名来源");
  const snippet = String(item?.snippet || "").trim();
  const fetched = researchFetched.get(url);
  const saved = researchSaved.has(url);
  const body = fetched
    ? `<div class="research-body">${escapeHtml(String(fetched.text || "").slice(0, 6000))}${fetched.truncated ? '<div class="research-more">正文已截断，可在来源页继续读。</div>' : ""}</div>`
    : "";
  return `<article class="research-source" data-research-index="${index}">
    <div class="research-source-head"><b>${escapeHtml(title)}</b><span>${escapeHtml(researchHost(url))}</span></div>
    <div class="research-url">${escapeHtml(url)}</div>
    ${snippet ? `<p class="research-snippet">${escapeHtml(snippet)}</p>` : ""}
    ${body}
    <div class="research-actions">
      <button class="continue-btn" type="button" data-research-fetch="${index}"${fetched ? " disabled" : ""}>${fetched ? "已读正文" : "读正文"}</button>
      <button class="continue-btn" type="button" data-research-note="${index}"${saved ? " disabled" : ""}>${saved ? "已存为笔记" : "存为笔记"}</button>
      <a class="research-open" href="${escapeAttr(url)}" target="_blank" rel="noopener noreferrer">打开来源</a>
    </div>
  </article>`;
}

function renderResearchResults(status = "", failed = false) {
  const thread = $("#researchThread");
  if (!thread) return;
  if (!thread.querySelector(".research-home")) renderResearchHome();
  const statusEl = $("#researchStatus");
  if (statusEl) {
    statusEl.textContent = status || "输入关键词，或粘贴一个公开网址。Ctrl+Enter 开始。";
    statusEl.classList.toggle("is-error", failed);
  }
  const resultsEl = $("#researchResults");
  if (!resultsEl) return;
  resultsEl.innerHTML = researchResults.length
    ? researchResults.map((item, index) => researchCardHtml(item, index)).join("")
    : `<div class="research-empty">${failed ? "这次没有拿到可用结果；换关键词，或直接粘贴一个公开网址。" : "还没有结果。"}</div>`;
}

async function fetchResearchSource(index: number, options: { silent?: boolean } = {}) {
  const item = researchResults[index];
  if (!item?.url) return;
  const requestSeq = researchRequestSeq;
  const button = $("#researchThread")?.querySelector<HTMLButtonElement>(`[data-research-fetch="${index}"]`);
  if (button) {
    button.disabled = true;
    button.textContent = "读取…";
  }
  try {
    const fetched = await postJSON("api/creator/research/fetch", {
      url: item.url,
      max_chars: 20000,
    });
    if (requestSeq !== researchRequestSeq) return;
    researchFetched.set(item.url, fetched);
    renderResearchResults(`${options.silent ? "已读取网址" : "已读取正文"} · ${researchHost(item.url)}`);
  } catch (err: unknown) {
    if (requestSeq !== researchRequestSeq) return;
    renderResearchResults(`读正文失败：${errorMessage(err)}`, true);
    if (!options.silent) toast(`读正文失败：${errorMessage(err)}`, true);
  }
}

async function runResearch(raw: unknown) {
  const query = String(raw || "").trim();
  if (!query) {
    $("#creatorBrief")?.focus();
    toast("先输入关键词或公开网址", true);
    return;
  }
  if (query.length > 300) {
    toast("关键词最多 300 字", true);
    return;
  }
  const requestSeq = ++researchRequestSeq;
  researchQuery = query;
  researchResults = [];
  researchFetched.clear();
  researchSaved.clear();
  renderResearchHome();
  setBusy(true);
  try {
    if (isResearchUrl(query)) {
      researchResults = [
        {
          title: researchHost(query),
          url: query,
          snippet: "直接读取的公开网页",
        },
      ];
      renderResearchResults("正在读取网址…");
      await fetchResearchSource(0, { silent: true });
    } else {
      renderResearchResults("正在查公开网页…");
      const response = await postJSON("api/creator/research/search", {
        query,
        limit: 8,
      });
      if (requestSeq !== researchRequestSeq) return;
      researchResults = Array.isArray(response?.results) ? response.results : [];
      renderResearchResults(`找到 ${researchResults.length} 条 · 来源可追溯，内容只作参考`);
    }
  } catch (err: unknown) {
    if (requestSeq !== researchRequestSeq) return;
    renderResearchResults(`查资料失败：${errorMessage(err)}`, true);
    toast(`查资料失败：${errorMessage(err)}`, true);
  } finally {
    if (requestSeq === researchRequestSeq) setBusy(false);
  }
}

async function saveResearchNote(index: number, button: HTMLButtonElement) {
  const item = researchResults[index];
  if (!item?.url) return;
  const requestSeq = researchRequestSeq;
  const fetched = researchFetched.get(item.url);
  const excerpt = String(fetched?.text || item.snippet || "").trim();
  if (!excerpt) {
    toast("这条来源还没有正文或摘要；先点「读正文」再存", true);
    return;
  }
  if (button) {
    button.disabled = true;
    button.textContent = "保存中…";
  }
  try {
    const saved = await postJSON("api/creator/research/note", {
      title: isResearchUrl(researchQuery) ? researchHost(item.url) : researchQuery || item.title || researchHost(item.url),
      query: researchQuery,
      source_url: item.url,
      source_title: item.title || "",
      excerpt,
    });
    document.dispatchEvent(new CustomEvent("dimworld:agent-drafts-changed"));
    toast(`已存为笔记：${saved.path || "research/"}`);
    if (requestSeq !== researchRequestSeq) return;
    researchSaved.add(item.url);
    renderResearchResults(`已存到草稿箱：${saved.path || "research/"}`);
  } catch (err: unknown) {
    if (button) {
      button.disabled = false;
      button.textContent = "存为笔记";
    }
    toast(`存笔记失败：${errorMessage(err)}`, true);
  }
}


function setBusy(busy: boolean) {
  const button = $("#creatorGo");
  if (!button) return;
  const label =
    activeKind() === "research"
      ? "查资料"
      : activeKind() === "ensemble"
        ? "生成一组"
        : activeKind() === "novel"
          ? "拆这一章"
          : "写一版";
  const working =
    activeKind() === "research"
      ? "查资料…"
      : activeKind() === "ensemble"
        ? "搭班底…"
        : activeKind() === "novel"
          ? "读这一章…"
          : "写一版…";
  button.disabled = busy;
  button.textContent = busy ? working : label;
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
      toast("一次只导入一章：正文不要超过 3 万字；整本请先拆章", true);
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
      : "";
    const meta = [result.matched_in, chapter].filter(Boolean).join(" · ");
    const time = result.updated_at_ms ? new Date(result.updated_at_ms).toLocaleString() : "";
    return `<button class="novel-project-row" type="button" data-open-project="${escapeHtml(result.project_id || "")}">
      <b>${escapeHtml(result.title || "未命名小说")}</b>
      <span>命中 ${escapeHtml(meta || "草稿")}${time ? ` · ${escapeHtml(time)}` : ""}</span>
      <span class="novel-search-snippet">${escapeHtml(result.snippet || "")}</span>
    </button>`;
  }).join("");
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
      review_state: novelReviewStatePayload(data.ignoredReviewKeys),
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

async function saveWorldBook(draft: CreatorDraft, quiet = false) {
  const entries = worldEntries(draft);
  if (!entries.length) throw new Error("世界书没有条目");
  const existing = (await getJSON<Array<{ name?: string }>>("api/worlds").catch(() => [])).map((item) => item.name).filter((name): name is string => Boolean(name));
  const name = uniqueWorldName(draft?.world?.book_name || draft?.book_name, existing);
  const body: { entries: Record<string, CreatorEntry> } = { entries: {} };
  entries.forEach((entry, index) => {
    body.entries[String(index)] = {
      uid: Date.now() + index,
      key: entryKeys(entry),
      keysecondary: [],
      comment: entry.comment || "",
      content: entry.content || "",
      position: entry.position ?? 0,
      depth: entry.depth ?? 4,
      order: 100 + index,
      disable: false,
      selective: true,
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
  const actor = await getJSON(`api/actors/${encodeURIComponent(characterId)}`).catch(() => ({}));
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
  if (file.size > 4 * 1024 * 1024) {
    toast("文件太大：单次导入请控制在 4 MB 以内", true);
    return;
  }
  const reader = new FileReader();
  reader.onload = () => {
    novelText = String(reader.result || "").replace(/\r\n/g, "\n");
    if (novelText.length > 30000) {
      novelText = "";
      const meta = $("#creatorNovelMeta");
      if (meta) meta.textContent = "这一章超过 3 万字，请先拆章再导入";
      toast("一次只导入一章：这一章超过 3 万字，请先拆章", true);
      return;
    }
    novelName = file.name.replace(/\.(txt|md|markdown)$/i, "") || "小说章节";
    const meta = $("#creatorNovelMeta");
    if (meta) {
      meta.textContent = `${file.name} · ${novelText.length} 字`;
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
    meta.textContent = "TXT / MD · 一次一章 · 建议 3 万字以内";
    meta.classList.remove("ready");
  }
}

export function initCreator() {
  document.addEventListener("dimworld:open-creator", (event) => {
    const detail = event.detail || {};
    openCreator({
      fromAgent: detail.fromAgent !== false,
      kind: detail.kind,
    });
  });
  document.addEventListener("dimworld:close-creator", closeCreator);
  $("#novelImportBtn")?.addEventListener("click", () => openCreator({ kind: "novel" }));
  $("#researchBtn")?.addEventListener("click", () => openCreator({ kind: "research" }));
  $("#creatorNovelPick")?.addEventListener("click", () => $("#creatorNovelFile")?.click());
  $("#creatorNovelFile")?.addEventListener("change", (event: Event) => setNovelFile((event.target as HTMLInputElement).files?.[0] as File));
  $("#creatorNovelClear")?.addEventListener("click", clearNovelFile);
  $("#creatorNovelProjects")?.addEventListener("click", showNovelProjects);
  $("#creatorResearchDrafts")?.addEventListener("click", () => {
    switchKind("novel");
    showNovelProjects();
  });
  document.addEventListener("dimworld:agent-drafts-changed", () => {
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
      if (!window.confirm(`撤销到「${label}」之前？将回退 ${count} 章，删除这些章节采用时新增的场景和角色，不能撤销。`)) return;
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
      if (!window.confirm("回滚到这个版本？当前草稿会先自动保存成一版。")) return;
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
    const openProjectButton = (event.target as HTMLElement).closest("[data-open-project]");
    if (openProjectButton) {
      const projectId = openProjectButton.dataset.openProject;
      return;
    }
    const remixButton = (event.target as HTMLElement).closest("[data-remix]");
    if (remixButton) {
      const data = drafts.get(Number(remixButton.dataset.remix));
      if (!data?.draft) return;
      const instruction = window.prompt(
        "你想怎么改？例如：把大纲改成我穿越到三国，自带皇帝系统；其他角色和世界保留。",
        "",
      );
      if (instruction && instruction.trim()) await remixNovel(data, instruction.trim());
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
  document.addEventListener("dimworld:chat-loaded", renderChips);
  renderChips();
}
