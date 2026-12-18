import { EVENTS } from "../events.ts";
// 后台：八块资源管理。恢复版只保留这条可运行的实现，旧的分模块面板
// 仍留在目录里作为历史参考，但不再被加载，避免缺失依赖把整个入口拖成 404。
import {
  apiUrl,
  escapeHtml,
  getJSON,
  postJSON,
  putJSON,
  providerDisplayName,
  withToken,
  toast,
} from "./core.ts";
import { SCOPE_EVENT, currentWorld, inWorld, loadOwnerWorlds, loadWorldNames, ownerWorld, ownerExists, renderWorldScope, rowsByWorld } from "./scope.ts";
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
  CharacterCard,
  DepthPrompt,
  GroupRecord,
  PresetRecord,
  QuickReply,
  WorldRecord,
} from "../app/types.ts";

const esc = escapeHtml;

/// 记忆库面板的数据形状。
interface MemoryScope {
  type: string;
  character_id?: string;
  chat_id?: string;
  group_id?: string;
  world_id?: string;
  [key: string]: unknown;
}

interface MemoryScopeSummary {
  label?: string;
  owner?: string;
  count?: number;
  scope: MemoryScope;
  [key: string]: unknown;
}

interface MemoryAuditEntry {
  action?: string;
  actor?: string;
  at_ms?: number;
  note?: string;
  [key: string]: unknown;
}

interface MemoryRecord {
  id: string;
  scope?: MemoryScope;
  kind?: string;
  status?: string;
  subject?: string | null;
  text?: string;
  importance?: number;
  confidence?: number;
  visibility?: string;
  visible_to?: string[];
  tags?: string[];
  supersedes?: string[];
  in_world_time?: string | null;
  valid_from_ms?: number | null;
  valid_to_ms?: number | null;
  source?: Record<string, unknown>;
  created_at_ms?: number;
  updated_at_ms?: number;
  audit?: MemoryAuditEntry[];
  [key: string]: unknown;
}

interface MemoryGraphNode {
  id: string;
  label: string;
  kind: string;
  detail?: string;
  importance?: number;
  record_id?: string;
}

interface MemoryGraphEdge {
  source: string;
  target: string;
  label: string;
  kind: string;
}

interface MemoryGraphData {
  nodes: MemoryGraphNode[];
  edges: MemoryGraphEdge[];
  counts: Record<string, number>;
}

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




// ── 角色 ────────────────────────────────────────────────────────────
type CharacterDraft = {
  [K in keyof CharacterCard as K extends "id" ? never : K]: CharacterCard[K];
} & { id?: string };

const chars: { list: CharacterCard[]; card: CharacterDraft | null; selected: string } = { list: [], card: null, selected: "" };

/** 演员记录里带 world_id，用它把「角色」挂回所属世界（角色卡本身跨世界复用）。 */
const actorWorlds: Record<string, string> = {};

async function loadActorWorlds() {
  if (Object.keys(actorWorlds).length) return;
  try {
    const list = await getJSON<Array<{ id: string; world_id?: string }>>("api/actors");
    for (const actor of list) if (actor.world_id) actorWorlds[actor.id] = actor.world_id;
  } catch (err) {
    console.warn("可选数据读取失败，角色暂不显示所属世界", err);
  }
}

function characterForm(card: CharacterDraft) {
  const isNew = !card.id;
  const avatar = card.has_avatar && card.id
    ? `<img src="${esc(characterAvatarUrl(card.id))}" alt="">`
    : esc(firstChar(card.name));
  return `
    <form class="bsx-form" data-form="character" autocomplete="off">
      <div class="bsx-detail-head">
        <div><h3>${esc(isNew ? "新角色" : card.name || "未命名")}</h3><span class="sub">${esc(isNew ? "保存后写入角色库" : `ID · ${card.id}`)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="char-new">新建</button>
          ${isNew ? "" : `<button class="bsx-btn danger" type="button" data-act="char-delete">删除</button>`}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-avatar-editor">
        <span class="bsx-avatar" data-role="char-avatar-preview">${avatar}</span>
        <div class="bsx-avatar-copy">
          <b>角色主头像</b>
          <small>${isNew ? "先保存角色，再上传头像。" : "支持 PNG/JPEG/WebP，浏览器会转成 1024 以内的 PNG；上传后聊天使用主头像，清空后回到默认头像。"}</small>
          <div class="bsx-avatar-actions">
            <button class="bsx-btn" type="button" data-act="char-avatar-pick" ${isNew ? "disabled" : ""}>选择图片</button>
            <button class="bsx-btn danger" type="button" data-act="char-avatar-clear" ${card.has_custom_avatar && !isNew ? "" : "hidden"}>恢复默认</button>
          </div>
        </div>
        <input type="file" data-role="char-avatar-input" accept="image/png,image/jpeg,image/webp" hidden>
      </div>
      <div class="bsx-grid">
        ${field("名称", "name", card.name)}
        ${field("标签（逗号分隔）", "tags", (card.tags || []).join(", "))}
      </div>
      <div class="bsx-field"><label for="bsx-character-voice">朗读音色</label><select id="bsx-character-voice" name="voice">${voiceOptions(card.voice || "")}</select></div>
      ${field("描述", "description", card.description, { textarea: true, rows: 4 })}
      ${field("人格", "personality", card.personality, { textarea: true, rows: 3 })}
      ${field("场景", "scenario", card.scenario, { textarea: true, rows: 3 })}
      ${field("开场白", "first_mes", card.first_mes, { textarea: true, rows: 3 })}
      <details class="bsx-more">
        <summary>进阶设定：提示词与开场变体</summary>
        <div class="bsx-more-body">
          ${field("系统提示", "system_prompt", card.system_prompt, { textarea: true, rows: 3 })}
          ${field("后置指令", "post_history_instructions", card.post_history_instructions, { textarea: true, rows: 3 })}
          ${field("备选开场（每行一条）", "alternate_greetings_text", (card.alternate_greetings || []).join("\n"), { textarea: true, rows: 3 })}
          ${field("群专用开场（每行一条）", "group_only_greetings_text", (card.group_only_greetings || []).join("\n"), { textarea: true, rows: 3 })}
          ${field("对话示例", "mes_example", card.mes_example, { textarea: true, rows: 4 })}
          ${field("补充说明", "creator_notes", card.creator_notes, { textarea: true, rows: 3 })}
        </div>
      </details>
      <details class="bsx-more">
        <summary>开发者配置：世界书条目 / 正则脚本 / 深度提示（谨慎修改）</summary>
        <div class="bsx-more-body">
          <p class="bsx-note">这些是角色卡里的结构化配置，不是聊天记录等运行数据：内嵌世界书会并入该角色可用世界书，正则脚本在生成与编辑时改写文本，深度提示按深度插入提示词。普通创作不用填；修改前建议先备份角色卡。</p>
          <div class="bsx-grid">
            ${field("创作者", "creator", card.creator)}
            ${field("版本", "character_version", card.character_version)}
          </div>
          ${field("内嵌世界书 JSON（对象，entries 条目数组）", "character_book_json", card.character_book ? JSON.stringify(card.character_book, null, 2) : "", { textarea: true, rows: 4 })}
          ${field("正则脚本 JSON 数组（find / replace / placement / enabled / promptOnly / minDepth / maxDepth / runOnEdit）", "regex_scripts_json", JSON.stringify(card.regex_scripts || [], null, 2), { textarea: true, rows: 4 })}
          ${field("深度提示 JSON（depth / role / prompt）", "depth_prompt_json", card.depth_prompt ? JSON.stringify(card.depth_prompt, null, 2) : "", { textarea: true, rows: 3 })}
        </div>
      </details>
    </form>`;
}

function renderCharacters(panel: HTMLElement) {
  const all = chars.list || [];
  const list = all.filter((item) => inWorld(actorWorlds[item.id]));
  const rows = list.length
    ? rowsByWorld(list, (item) => actorWorlds[item.id] || "", (item) => `
      <button class="bsx-row ${item.id === chars.selected ? "active" : ""}" type="button" data-char="${esc(item.id)}">
        <span class="bsx-avatar" data-role="char-row-avatar">${item.has_avatar ? `<img src="${esc(characterAvatarUrl(item.id))}" alt="">` : esc(firstChar(item.name))}</span>
        <span class="bsx-row-text"><b>${esc(item.name || item.id)}</b><small>${esc(Array.from(new Set([...(item.tags || []).slice(0, 2)])).join(" · ") || item.id)}</small></span>
      </button>`)
    : currentWorld()
      ? empty(`${currentWorld()} 还没有角色`, "这个世界的角色要在演员里绑定 world_id；切换「全部世界」能看到其它世界的角色，或直接新建一张卡。")
      : empty("还没有角色", "去设定师「成团」生成第一组，或从角色卡导入；新建后会在左侧出现。");
  const detail = chars.card
    ? characterForm(chars.card)
    : `<div class="bsx-detail-head"><div><h3>角色</h3><span class="sub">角色卡是跨世界素材，出场到哪个世界由演员的世界决定</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="char-new">新建角色</button></div></div>`;
  panel.innerHTML = shell({
    kicker: "Under World",
    title: "角色",
    count: currentWorld()
      ? `${list.length} 张 · ${currentWorld()}`
      : `${list.length} 张 · ${new Set(list.map((item) => actorWorlds[item.id]).filter(Boolean)).size} 个世界`,
    rows,
    detail,
  });
}

function updateCharacterAvatarVisuals(panel: HTMLElement, id: string, hasAvatar: boolean, hasCustom = hasAvatar) {
  const initial = esc(firstChar(chars.card?.name || id));
  const html = hasAvatar ? `<img src="${esc(characterAvatarUrl(id))}" alt="">` : initial;
  const preview = panel.querySelector('[data-role="char-avatar-preview"]');
  if (preview) preview.innerHTML = html;
  for (const row of panel.querySelectorAll("[data-char]")) {
    if (row.dataset.char !== id) continue;
    const slot = row.querySelector('[data-role="char-row-avatar"]');
    if (slot) slot.innerHTML = html;
  }
  const clear = panel.querySelector('[data-act="char-avatar-clear"]');
  if (clear) clear.hidden = !hasCustom;
}

async function loadCharacters(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取角色库…</div>`;
  await loadActorWorlds();
  chars.list = await getJSON<CharacterCard[]>("api/characters");
  if (chars.card && !chars.list.some((item) => item.id === chars.card!.id)) chars.card = null;
  if (!chars.card && chars.list.length) {
    chars.selected = chars.list[0].id;
    chars.card = await getJSON<CharacterDraft>(`api/characters/${encodeURIComponent(chars.selected)}`);
  }
  if (chars.card?.id) {
    const summary = chars.list.find((item) => item.id === chars.card!.id);
    chars.card!.has_avatar = !!summary?.has_avatar;
    chars.card!.has_custom_avatar = !!summary?.has_custom_avatar;
  }
  renderCharacters(panel);
}

function bindCharacters(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const row = target.closest<HTMLElement>("[data-char]");
    if (row && panel.contains(row)) {
      try {
        chars.selected = row.dataset.char || "";
        chars.card = await getJSON<CharacterDraft>(`api/characters/${encodeURIComponent(chars.selected)}`);
        chars.card!.has_avatar = !!chars.list?.find((item) => item.id === chars.selected)?.has_avatar;
        chars.card!.has_custom_avatar = !!chars.list?.find((item) => item.id === chars.selected)?.has_custom_avatar;
        renderCharacters(panel);
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "char-avatar-pick") {
      panel.querySelector<HTMLElement>('[data-role="char-avatar-input"]')?.click();
      return;
    }
    if (act === "char-avatar-clear" && chars.card?.id) {
      if (!(await askConfirm("恢复角色卡自带头像？当前上传的头像会被删除。", { title: "恢复默认头像", confirmLabel: "恢复" }))) return;
      try {
        await send("DELETE", `api/characters/${encodeURIComponent(chars.card!.id)}/avatar`);
        chars.list = await getJSON<CharacterCard[]>("api/characters");
        const summary = chars.list.find((item) => item.id === chars.card!.id);
        chars.card!.has_avatar = !!summary?.has_avatar;
        chars.card!.has_custom_avatar = false;
        updateCharacterAvatarVisuals(panel, chars.card!.id, chars.card!.has_avatar, false);
        toast("已恢复默认头像");
        window.dispatchEvent(new CustomEvent(EVENTS.characterAvatarChanged, { detail: { id: chars.card!.id } }));
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    if (act === "char-new") {
      chars.selected = "";
      chars.card = { name: "新角色", tags: [], has_avatar: false, has_custom_avatar: false };
      renderCharacters(panel);
      panel.querySelector<HTMLInputElement>('input[name="name"]')?.focus();
    }
    if (act === "char-delete" && chars.card?.id) {
      if (!(await askConfirm(`删除角色「${chars.card!.name || chars.card!.id}」？聊天记录会保留。`, { title: "删除角色", confirmLabel: "删除" }))) return;
      try {
        await send("DELETE", `api/characters/${encodeURIComponent(chars.card!.id)}`);
        chars.card = null;
        chars.selected = "";
        await loadCharacters(panel);
        toast("角色已删除");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
  });
  panel.addEventListener("change", async (event: Event) => {
    const input = (event.target as HTMLElement).closest<HTMLInputElement>('[data-role="char-avatar-input"]');
    if (!input) return;
    const file = input.files?.[0];
    input.value = "";
    if (file) await uploadCharacterAvatar(panel, file);
  });
  panel.addEventListener("submit", async (event: SubmitEvent) => {
    const form = event.target as HTMLFormElement;
    if (form.dataset.form !== "character") return;
    event.preventDefault();
    const data = new FormData(form);
    const card: Record<string, unknown> = { ...chars.card };
    for (const key of ["name", "creator", "character_version", "description", "personality", "scenario", "first_mes", "mes_example", "creator_notes", "system_prompt", "post_history_instructions"]) {
      if (data.has(key)) card[key] = String(data.get(key) ?? "");
    }
    card.tags = String(data.get("tags") || "").split(",").map((v) => v.trim()).filter(Boolean);
    card.voice = String(data.get("voice") || "").trim() || null;
    try {
      if (data.has("alternate_greetings_text")) card.alternate_greetings = linesOf(data.get("alternate_greetings_text"));
      if (data.has("group_only_greetings_text")) card.group_only_greetings = linesOf(data.get("group_only_greetings_text"));
      if (data.has("character_book_json")) {
        card.character_book = jsonOf(data.get("character_book_json"), null) as Record<string, unknown> | null;
        if (card.character_book !== null && (typeof card.character_book !== "object" || Array.isArray(card.character_book))) {
          throw new Error("内嵌世界书必须是 JSON 对象（含 entries 数组）");
        }
      }
      if (data.has("regex_scripts_json")) {
        card.regex_scripts = jsonOf(data.get("regex_scripts_json"), []) as unknown[];
        if (!Array.isArray(card.regex_scripts)) throw new Error("正则脚本必须是 JSON 数组");
      }
      if (data.has("depth_prompt_json")) {
        card.depth_prompt = jsonOf(data.get("depth_prompt_json"), null) as DepthPrompt | null;
        if (card.depth_prompt !== null && (typeof card.depth_prompt !== "object" || Array.isArray(card.depth_prompt))) {
          throw new Error("深度提示必须是 JSON 对象");
        }
      }
      delete card.has_avatar;
      const id = typeof card.id === "string" ? card.id : "";
      const saved = id
        ? await putJSON<CharacterDraft>(`api/characters/${encodeURIComponent(id)}`, card)
        : await postJSON<CharacterDraft>("api/characters", card);
      chars.card = saved;
      chars.selected = saved.id || "";
      await loadCharacters(panel);
      toast("角色已保存");
    } catch (err) {
      toast(errorMessage(err), true);
    }
  });
}

async function uploadCharacterAvatar(panel: HTMLElement, file: File) {
  if (!chars.card?.id) {
    toast("先保存角色，再上传头像", true);
    return;
  }
  try {
    toast("正在处理头像…");
    const blob = await imageFileToPng(file);
    const response = await fetch(
      apiUrl(`api/characters/${encodeURIComponent(chars.card!.id)}/avatar`),
      withToken({
        method: "PUT",
        headers: { "content-type": "image/png" },
        body: blob,
      }),
    );
    if (!response.ok) {
      const body = (await response.json().catch(() => ({}))) as { error?: string };
      throw new Error(body.error || `上传失败（${response.status}）`);
    }
    chars.card!.has_avatar = true;
    chars.card!.has_custom_avatar = true;
    const summary = chars.list?.find((item) => item.id === chars.card!.id);
    if (summary) summary.has_avatar = true;
    if (summary) summary.has_custom_avatar = true;
    updateCharacterAvatarVisuals(panel, chars.card!.id, true, true);
    toast("头像已更新");
    window.dispatchEvent(new CustomEvent(EVENTS.characterAvatarChanged, { detail: { id: chars.card!.id } }));
  } catch (err) {
    toast(`头像上传失败：${errorMessage(err)}`, true);
  }
}

// ── 世界书 ──────────────────────────────────────────────────────────
interface WorldBookDetail {
  name?: string;
  entries?: Record<string, unknown>;
  [key: string]: unknown;
}

const worlds: { list: WorldRecord[]; name: string; book: WorldBookDetail | null } = { list: [], name: "", book: null };

function renderWorlds(panel: HTMLElement) {
  const list = worlds.list || [];
  const rows = list.length
    ? list.map((item) => `
      <button class="bsx-row ${item.name === worlds.name ? "active" : ""}" type="button" data-world="${esc(item.name)}">
        <span class="bsx-avatar">${esc(firstChar(item.name))}</span>
        <span class="bsx-row-text"><b>${esc(item.name)}</b><small>${esc(String(item.entries ?? 0))} 条设定</small></span>
      </button>`).join("")
    : empty("还没有世界书", "可去设定师「世界」生成，或新建一本世界书后添加条目。");
  const detail = worlds.book
    ? `
      <div class="bsx-detail-head">
        <div><h3>${esc(worlds.name)}</h3><span class="sub">JSON · 保存时按 entries 对象写入</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="world-new">新建</button>
          <button class="bsx-btn" type="button" data-act="world-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="world-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="world-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="world-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">键名是条目 UID，值是世界书条目。可以直接改 JSON；保存前会校验对象结构。</p>
      <textarea class="bsx-json" id="bsx-world-json" name="world-json" aria-label="世界书 entries JSON" data-role="world-json" spellcheck="false">${esc(JSON.stringify(worlds.book.entries || {}, null, 2))}</textarea>`
    : `<div class="bsx-detail-head"><div><h3>世界书</h3><span class="sub">选择左侧世界书，或新建一本</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button></div></div>`;
  panel.innerHTML = shell({ kicker: "World", title: "世界书", count: `${list.length} 本`, rows, detail });
}

async function loadWorlds(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取世界书…</div>`;
  worlds.list = await getJSON<WorldRecord[]>("api/worlds");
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
    const row = target.closest<HTMLElement>("[data-world]");
    if (row && panel.contains(row)) {
      try {
        worlds.name = row.dataset.world || "";
        worlds.book = await getJSON<WorldBookDetail>(`api/worlds/${encodeURIComponent(worlds.name)}`);
        renderWorlds(panel);
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "world-import") {
      try {
        const file = await pickJsonFile();
        if (!file) return;
        const rawValue = await readJsonFile(file);
        const raw = rawValue && typeof rawValue === "object" && !Array.isArray(rawValue)
          ? rawValue as Record<string, unknown>
          : null;
        const entries = raw ? (raw.entries ?? raw) : null;
        if (!entries || typeof entries !== "object" || Array.isArray(entries)) {
          throw new Error("世界书 JSON 必须是 { entries: {...} } 或条目对象");
        }
        const fallbackName = file.name.replace(/\.json$/i, "");
        const name = String(raw?.name || fallbackName || "导入世界书").trim();
        if (worlds.list?.some((item) => item.name === name) && !(await askConfirm(`世界书「${name}」已存在，覆盖？`, { title: "覆盖世界书", confirmLabel: "覆盖" }))) {
          return;
        }
        await postJSON(`api/worlds/${encodeURIComponent(name)}`, { entries });
        worlds.name = name;
        worlds.book = { entries: entries as Record<string, unknown> };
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
        await putJSON(`api/worlds/${encodeURIComponent(worlds.name)}`, { entries });
        worlds.book = { entries: entries as Record<string, unknown> };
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
}

// ── 记忆 ────────────────────────────────────────────────────────────
const memory: {
  scopes: MemoryScopeSummary[];
  scope: MemoryScope | null;
  records: MemoryRecord[];
  record: MemoryRecord | null;
  isNew: boolean;
  status: string;
  graph: MemoryGraphData | null;
  showGraph: boolean;
} = { scopes: [], scope: null, records: [], record: null, isNew: false, status: "", graph: null, showGraph: false };

/// 记忆作用域归到哪个世界：优先看 scope.world_id，其次跟随群像 / 角色的世界。
function memoryScopeWorld(scope: MemoryScope | null | undefined): string {
  if (!scope) return "";
  const direct = String(scope.world_id || "");
  if (direct) return direct;
  if (scope.group_id) return ownerWorld("group", String(scope.group_id));
  if (scope.character_id) return ownerWorld("character", String(scope.character_id));
  return "";
}

function memoryQuery(scope: MemoryScope) {
  const params = new URLSearchParams();
  params.set("scope_type", scope.type);
  for (const key of ["character_id", "chat_id", "group_id", "world_id"]) {
    const value = scope[key];
    if (typeof value === "string" && value) params.set(key, value);
  }
  if (memory.status) params.set("status", memory.status);
  return params.toString();
}

function memoryStatusLabel(status: string | undefined) {
  return ({ active: "有效", superseded: "已被取代", archived: "已归档" } as Record<string, string>)[status || ""] || status || "有效";
}

function memoryStatusTag(status: string | undefined) {
  return `<span class="bsx-tag">${esc(memoryStatusLabel(status))}</span>`;
}

function memoryStampInput(ms: unknown) {
  if (!ms) return "";
  const date = new Date(Number(ms));
  if (Number.isNaN(date.getTime())) return "";
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function memoryStampValue(value: unknown) {
  const text = String(value || "").trim();
  if (!text) return null;
  const stamp = Date.parse(text);
  return Number.isFinite(stamp) ? stamp : null;
}

function memoryScopeLabel(item: MemoryScopeSummary | { scope: MemoryScope }) {
  const label = "label" in item ? item.label : undefined;
  return label || item.scope?.type || "记忆";
}

function graphKindColor(kind: string) {
  return ({
    relationship: "#b85c5c",
    task: "#b08948",
    item: "#5c8b6a",
    event: "#6b6f9e",
    state: "#7b6a9e",
    entity: "#8a7a66",
    character: "#3d3a34",
  } as Record<string, string>)[kind] || "#7d776d";
}

function renderMemoryGraph(data: MemoryGraphData) {
  const nodes = data.nodes || [];
  if (nodes.length <= 1) return `<div class="bsx-note">这个作用域还没有足够的记忆画图。</div>`;
  const width = 760;
  const height = 420;
  const centerX = width / 2;
  const centerY = height / 2;
  const records = nodes.filter((node) => node.kind !== "character" && node.kind !== "entity");
  const entities = nodes.filter((node) => node.kind === "entity");
  const recordPos = new Map<string, { x: number; y: number }>();
  records.forEach((node, index) => {
    const angle = (Math.PI * 2 * index) / Math.max(1, records.length) - Math.PI / 2;
    recordPos.set(node.id, {
      x: centerX + Math.cos(angle) * 135,
      y: centerY + Math.sin(angle) * 135,
    });
  });
  const entityPos = new Map<string, { x: number; y: number }>();
  entities.forEach((node, index) => {
    const angle = (Math.PI * 2 * index) / Math.max(1, entities.length) - Math.PI / 2 + 0.18;
    entityPos.set(node.id, {
      x: centerX + Math.cos(angle) * 235,
      y: centerY + Math.sin(angle) * 235,
    });
  });
  const nodePos = (id: string) => id === "root"
    ? { x: centerX, y: centerY }
    : recordPos.get(id) || entityPos.get(id) || { x: centerX, y: centerY };
  const edges = (data.edges || []).map((edge) => {
    const from = nodePos(edge.source);
    const to = nodePos(edge.target);
    const subtle = edge.kind === "subject";
    return `<g><line x1="${from.x}" y1="${from.y}" x2="${to.x}" y2="${to.y}" stroke="${subtle ? "rgba(61,58,52,.22)" : "rgba(61,58,52,.42)"}" stroke-width="${subtle ? 1 : 1.6}"><title>${esc(edge.label)}</title></line></g>`;
  }).join("");
  const nodeSvg = nodes.map((node) => {
    const pos = nodePos(node.id);
    const isCenter = node.id === "root";
    const radius = isCenter ? 34 : node.kind === "entity" ? 20 : 23;
    const fill = graphKindColor(node.kind);
    const text = esc(node.label.length > 12 ? `${node.label.slice(0, 12)}…` : node.label);
    const recordAttr = node.record_id ? ` data-mem-graph-record="${esc(node.record_id)}"` : "";
    return `<g class="bsx-graph-node"${recordAttr} transform="translate(${pos.x} ${pos.y})" style="cursor:${node.record_id ? "pointer" : "default"}">
      <circle r="${radius}" fill="${fill}" opacity="${isCenter ? 0.95 : 0.82}" stroke="rgba(255,255,255,.7)" stroke-width="2"><title>${esc(node.detail || node.label)}</title></circle>
      <text y="${radius + 15}" text-anchor="middle" font-size="${isCenter ? 13 : 11}" fill="#3d3a34">${text}</text>
    </g>`;
  }).join("");
  const counts = ["relationship", "task", "item", "event", "state", "fact"]
    .map((kind) => `${({ relationship: "关系", task: "任务", item: "物品", event: "事件", state: "状态", fact: "事实" } as Record<string, string>)[kind]} ${data.counts[kind] || 0}`)
    .join(" · ");
  return `<div class="bsx-note" style="display:flex;justify-content:space-between;gap:10px;align-items:center"><span>${counts}</span><span class="dim">点节点跳到对应记忆</span></div>
    <div style="overflow:auto;border:1px solid var(--line);border-radius:14px;background:rgba(255,255,255,.35);margin-bottom:12px">
      <svg viewBox="0 0 ${width} ${height}" style="width:100%;min-width:560px;display:block">${edges}${nodeSvg}</svg>
    </div>`;
}

function renderMemory(panel: HTMLElement) {
  const scopes = (memory.scopes || [])
    .filter((item) => {
      const scope = item.scope;
      if (scope.group_id && !ownerExists("group", String(scope.group_id))) return false;
      if (scope.type === "group_member" && scope.character_id && !ownerExists("character", String(scope.character_id))) return false;
      return true;
    })
    .filter((item) => inWorld(memoryScopeWorld(item.scope)));
  const scopeRows = scopes.length
    ? rowsByWorld(scopes, (item) => memoryScopeWorld(item.scope), (item) => `
      <button class="bsx-row ${memory.scope && JSON.stringify(item.scope) === JSON.stringify(memory.scope) ? "active" : ""}" type="button" data-mem-scope="${esc(JSON.stringify(item.scope))}">
        <span class="bsx-avatar">${esc(firstChar(memoryScopeLabel(item)))}</span>
        <span class="bsx-row-text"><b>${esc(memoryScopeLabel(item))}</b><small>${esc(item.owner || "")} · ${esc(String(item.count ?? 0))} 条</small></span>
      </button>`)
    : currentWorld()
      ? empty(`${currentWorld()} 还没有记忆作用域`, "记忆跟着会话走；切换「全部世界」能看到其它世界，或回舞台聊几句再回来。")
      : empty("暂无记忆作用域", "先在会话里聊几句，记忆会按作用域出现在这里。");
  const records = memory.records || [];
  const recordCards = records.length
    ? records.map((item) => `
      <button class="bsx-card" type="button" data-mem-record="${esc(item.id)}" style="text-align:left;width:100%;cursor:pointer">
        <header><b>${esc(item.kind || "fact")}</b><span>${esc(String(item.importance ?? 0))} 重要度 · ${esc(memoryStatusLabel(item.status))}</span></header>
        <p>${esc(item.text || "")}</p>
        <div class="meta">${(item.tags || []).map((tag) => `<span class="bsx-tag">${esc(tag)}</span>`).join("")}${item.audit?.length ? `<span class="bsx-tag">审计 ${item.audit.length}</span>` : ""}</div>
      </button>`).join("")
    : empty("这个作用域还没有记忆", "聊过几句后，长期记忆会沉淀在这里，可检查、编辑或删除。");
  const form = memory.record
    ? memoryForm(memory.record, memory.isNew)
    : `<p class="bsx-note">选择一条记忆进行编辑，或新增一条。</p>`;
  const statusOptions: Array<[string, string]> = [["", "全部状态"], ["active", "有效"], ["superseded", "已被取代"], ["archived", "已归档"]];
  const detail = `
    <div class="bsx-detail-head">
      <div><h3>${esc(memory.scope ? memoryScopeLabel(scopes.find((s) => JSON.stringify(s.scope) === JSON.stringify(memory.scope)) || { scope: memory.scope }) : "记忆")}</h3><span class="sub">按作用域隔离 · 有有效期 · 归档不物理删除</span></div>
      <div class="bsx-actions">
        <select class="bsx-select" data-mem-status aria-label="按状态筛选">${statusOptions.map(([value, label]) => `<option value="${value}" ${memory.status === value ? "selected" : ""}>${label}</option>`).join("")}</select>
        <button class="bsx-btn" type="button" data-act="mem-graph">${memory.showGraph ? "收起图谱" : "看图谱"}</button>
        <button class="bsx-btn primary" type="button" data-act="mem-new">新增记忆</button>
      </div>
    </div>
    ${memory.showGraph && memory.graph ? renderMemoryGraph(memory.graph) : ""}
    <div class="bsx-cards">${recordCards}</div>
    ${form}`;
  panel.innerHTML = shell({
    kicker: "Under World",
    title: "记忆",
    count: currentWorld() ? `${scopes.length} 个作用域 · ${currentWorld()}` : `${scopes.length} 个作用域 · ${records.length} 条`,
    rows: scopeRows,
    detail,
  });
}

function memoryForm(record: MemoryRecord, isNew: boolean) {
  const kinds = ["fact", "event", "relationship", "promise", "preference", "secret", "world_state", "summary"];
  const statuses: Array<[string, string]> = [["active", "有效"], ["superseded", "已被取代"], ["archived", "已归档"]];
  const audit = (record.audit || []).slice(-6).reverse();
  return `
    <form class="bsx-form" data-form="memory" autocomplete="off" style="margin-top:12px;padding-top:12px;border-top:1px dashed var(--line)">
      <div class="bsx-detail-head">
        <div><h3>${esc(isNew ? "新增记忆" : "编辑记忆")}</h3><span class="sub">${esc(record.id || "尚未保存")}</span></div>
        <div class="bsx-actions">
          ${isNew ? "" : `<button class="bsx-btn" type="button" data-act="mem-archive">${record.status === "archived" ? "恢复" : "归档"}</button>`}
          ${isNew ? "" : `<button class="bsx-btn danger" type="button" data-act="mem-purge">隐私删除</button>`}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-grid">
        <div class="bsx-field"><label for="bsx-memory-kind">类型</label><select id="bsx-memory-kind" name="kind">${kinds.map((kind) => `<option value="${kind}" ${record.kind === kind ? "selected" : ""}>${kind}</option>`).join("")}</select></div>
        <div class="bsx-field"><label for="bsx-memory-status">状态</label><select id="bsx-memory-status" name="status">${statuses.map(([value, label]) => `<option value="${value}" ${(record.status || "active") === value ? "selected" : ""}>${label}</option>`).join("")}</select></div>
        ${field("主体", "subject", record.subject || "")}
        ${field("重要度 0-100", "importance", record.importance ?? 50, { type: "number" })}
        ${field("可信度 0-1", "confidence", record.confidence ?? 0.8, { type: "number" })}
        ${field("生效开始", "valid_from_ms", memoryStampInput(record.valid_from_ms), { type: "datetime-local" })}
        ${field("生效结束", "valid_to_ms", memoryStampInput(record.valid_to_ms), { type: "datetime-local" })}
        <div class="bsx-field"><label for="bsx-memory-visibility">可见性</label><select id="bsx-memory-visibility" name="visibility">${[
          ["shared", "shared · 作用域内公开"],
          ["private", "private · 指定角色"],
          ["faction", "faction · 指定阵营/角色"],
          ["character_only", "character_only · 仅所属角色"],
        ].map(([value, label]) => `<option value="${value}" ${(record.visibility || "shared") === value ? "selected" : ""}>${label}</option>`).join("")}</select></div>
        ${field("可见角色/阵营（逗号分隔）", "visible_to", (record.visible_to || []).join(", "), { placeholder: "lyra, night-watch" })}
      </div>
      ${field("正文", "text", record.text || "", { textarea: true, rows: 5 })}
      ${field("标签（逗号分隔）", "tags", (record.tags || []).join(", "))}
      ${field("覆盖的旧记忆 id（逗号分隔）", "supersedes", (record.supersedes || []).join(", "))}
      ${field("来源 source（JSON，可修正）", "source", JSON.stringify(record.source || {}, null, 2), { textarea: true, rows: 4 })}
      <p class="bsx-note">现实时钟 created_at ${esc(formatStamp(record.created_at_ms))} · updated_at ${esc(formatStamp(record.updated_at_ms))}。有效期留空表示永久有效；归档记录保留审计但不再召回。</p>
      ${audit.length ? `<div class="bsx-note"><b>最近审计</b>${audit.map((entry) => `<div>${esc(entry.action)} · ${esc(entry.actor || "system")} · ${esc(formatStamp(entry.at_ms))}${entry.note ? ` · ${esc(entry.note)}` : ""}</div>`).join("")}</div>` : ""}
    </form>`;
}

async function loadMemory(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取记忆库…</div>`;
  await loadOwnerWorlds();
  const overview = await getJSON<{ scopes?: MemoryScopeSummary[] }>("api/memory/overview?all=true");
  memory.scopes = overview.scopes || [];
  const visible = memory.scopes
    .filter((item) => !item.scope.group_id || ownerExists("group", String(item.scope.group_id)))
    .filter((item) => inWorld(memoryScopeWorld(item.scope)));
  const currentVisible = memory.scope
    ? visible.some((item) => JSON.stringify(item.scope) === JSON.stringify(memory.scope))
    : false;
  if (!currentVisible) memory.scope = visible.length ? visible[0].scope : null;
  if (!memory.scope) {
    memory.records = [];
    renderMemory(panel);
    return;
  }
  const data = await getJSON<{ records?: MemoryRecord[] }>(`api/memory?${memoryQuery(memory.scope)}`);
  memory.records = data.records || [];
  renderMemory(panel);
}

function bindMemory(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const scopeButton = target.closest<HTMLElement>("[data-mem-scope]");
    if (scopeButton && panel.contains(scopeButton)) {
      try {
        memory.scope = JSON.parse(scopeButton.dataset.memScope || "{}") as MemoryScope;
        memory.record = null;
        memory.isNew = false;
        memory.graph = null;
        memory.showGraph = false;
        await loadMemory(panel);
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    const recordButton = target.closest<HTMLElement>("[data-mem-record]");
    if (recordButton && panel.contains(recordButton)) {
      memory.record = memory.records.find((item) => item.id === recordButton.dataset.memRecord) || null;
      memory.isNew = false;
      renderMemory(panel);
      return;
    }
    const graphNode = target.closest<HTMLElement>("[data-mem-graph-record]");
    if (graphNode && panel.contains(graphNode)) {
      memory.record = memory.records.find((item) => item.id === graphNode.dataset.memGraphRecord) || null;
      memory.isNew = false;
      if (memory.record) renderMemory(panel);
      return;
    }
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "mem-graph") {
      if (memory.showGraph) {
        memory.showGraph = false;
        renderMemory(panel);
        return;
      }
      if (!memory.scope) return;
      try {
        memory.graph = await getJSON<MemoryGraphData>(`api/memory/graph?${memoryQuery(memory.scope)}`);
        memory.showGraph = true;
        renderMemory(panel);
      } catch (err) {
        toast(`读取记忆图谱失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "mem-new") {
      memory.record = { id: "", scope: memory.scope || undefined, kind: "fact", text: "", importance: 50, confidence: 0.8, visibility: "shared", visible_to: [], tags: [] };
      memory.isNew = true;
      renderMemory(panel);
    }
    if (act === "mem-archive" && memory.record?.id) {
      const archived = memory.record.status !== "archived";
      try {
        const saved = await postJSON<MemoryRecord & { record?: MemoryRecord }>("api/memory/archive", {
          scope: memory.scope,
          id: memory.record.id,
          archived,
          reason: archived ? "后台手动归档" : "后台手动恢复",
        });
        memory.record = saved.record || saved;
        await loadMemory(panel);
        toast(archived ? "记忆已归档，不再参与召回" : "记忆已恢复");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
    if (act === "mem-purge" && memory.record?.id) {
      if (!(await askConfirm("隐私删除会物理移除这条记忆，并清掉同作用域覆盖链里的 id，不能撤销。继续？", { title: "隐私删除", confirmLabel: "永久删除" }))) return;
      try {
        await postJSON("api/memory/purge", {
          scope: memory.scope,
          id: memory.record.id,
          reason: "后台隐私删除",
        });
        memory.record = null;
        await loadMemory(panel);
        toast("记忆已隐私删除");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
  });
  panel.addEventListener("change", async (event: Event) => {
    const target = event.target as HTMLInputElement;
    if (!target.matches("[data-mem-status]")) return;
    memory.status = String(target.value || "");
    memory.record = null;
    memory.graph = null;
    memory.showGraph = false;
    await loadMemory(panel);
  });
  panel.addEventListener("submit", async (event: SubmitEvent) => {
    const form = event.target as HTMLFormElement;
    if (form.dataset.form !== "memory") return;
    event.preventDefault();
    const data = new FormData(form);
    let source: Record<string, unknown>;
    try {
      const parsed: unknown = JSON.parse(String(data.get("source") || "{}"));
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
        toast("来源 source 必须是 JSON 对象", true);
        return;
      }
      source = parsed as Record<string, unknown>;
    } catch (err) {
      toast(`来源 source 不是合法 JSON：${errorMessage(err)}`, true);
      return;
    }
    const confidence = Number(data.get("confidence") ?? 0.8);
    const importance = Number(data.get("importance") ?? 50);
    const validFrom = memoryStampValue(data.get("valid_from_ms"));
    const validTo = memoryStampValue(data.get("valid_to_ms"));
    if (validFrom !== null && validTo !== null && validTo <= validFrom) {
      toast("生效结束必须晚于生效开始", true);
      return;
    }
    const record: MemoryRecord = {
      ...memory.record,
      id: memory.record?.id || "",
      scope: memory.scope || undefined,
      kind: String(data.get("kind") || "fact"),
      status: String(data.get("status") || "active"),
      subject: String(data.get("subject") || "").trim() || null,
      text: String(data.get("text") || "").trim(),
      importance: Math.max(0, Math.min(100, Number.isFinite(importance) ? importance : 50)),
      confidence: Math.max(0, Math.min(1, Number.isFinite(confidence) ? confidence : 0.8)),
      visibility: String(data.get("visibility") || "shared"),
      visible_to: String(data.get("visible_to") || "").split(",").map((v) => v.trim()).filter(Boolean),
      tags: String(data.get("tags") || "").split(",").map((v) => v.trim()).filter(Boolean),
      supersedes: String(data.get("supersedes") || "").split(",").map((v) => v.trim()).filter(Boolean),
      valid_from_ms: validFrom,
      valid_to_ms: validTo,
      source,
    };
    try {
      const saved = record.id
        ? await putJSON<MemoryRecord & { record?: MemoryRecord }>(`api/memory/${encodeURIComponent(record.id)}`, record)
        : await postJSON<MemoryRecord & { record?: MemoryRecord }>("api/memory", record);
      memory.record = saved.record || saved;
      memory.isNew = false;
      await loadMemory(panel);
      toast("记忆已保存");
    } catch (err) {
      toast(errorMessage(err), true);
    }
  });
}

// ── 预设 ────────────────────────────────────────────────────────────
type PresetDetail = PresetRecord & { max_context?: number; max_tokens?: number };

const presets: { list: PresetDetail[]; name: string; preset: PresetDetail | null } = { list: [], name: "", preset: null };

function renderPresets(panel: HTMLElement) {
  const list = presets.list || [];
  const rows = list.length
    ? list.map((item) => `
      <button class="bsx-row ${item.name === presets.name ? "active" : ""}" type="button" data-preset="${esc(item.name)}">
        <span class="bsx-avatar">${esc(firstChar(item.name))}</span>
        <span class="bsx-row-text"><b>${esc(item.name)}</b><small>${esc(String(item.max_context ?? ""))} ctx · ${esc(String(item.max_tokens ?? ""))} tokens</small></span>
      </button>`).join("")
    : empty("还没有预设", "可新建一份预设，或基于当前配置另存一份方便切换。");
  const detail = presets.preset
    ? `
      <div class="bsx-detail-head">
        <div><h3>${esc(presets.name)}</h3><span class="sub">JSON · 保存后覆盖同名预设</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="preset-new">新建</button>
          <button class="bsx-btn" type="button" data-act="preset-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="preset-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="preset-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="preset-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">这是完整的 GenerationPreset。采样参数、上下文预算、提示词顺序都可以直接改。</p>
      <textarea class="bsx-json" id="bsx-preset-json" name="preset-json" aria-label="预设 JSON" data-role="preset-json" spellcheck="false">${esc(JSON.stringify(presets.preset, null, 2))}</textarea>`
    : `<div class="bsx-detail-head"><div><h3>预设</h3><span class="sub">选择左侧预设，或新建一份</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="preset-new">新建预设</button></div></div>`;
  panel.innerHTML = shell({ kicker: "Tone", title: "预设", count: `${list.length} 份`, rows, detail });
}

async function loadPresets(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取预设…</div>`;
  presets.list = await getJSON<PresetDetail[]>("api/presets");
  if (presets.name && !presets.list.some((item) => item.name === presets.name)) presets.preset = null;
  if (!presets.preset && presets.list.length) {
    presets.name = presets.list[0].name;
    presets.preset = await getJSON<PresetDetail>(`api/presets/${encodeURIComponent(presets.name)}`);
  }
  renderPresets(panel);
}

function bindPresets(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const row = target.closest<HTMLElement>("[data-preset]");
    if (row && panel.contains(row)) {
      try {
        presets.name = row.dataset.preset || "";
        presets.preset = await getJSON<PresetDetail>(`api/presets/${encodeURIComponent(presets.name)}`);
        renderPresets(panel);
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "preset-import") {
      try {
        const file = await pickJsonFile();
        if (!file) return;
        const data = await readJsonFile(file) as { name?: string; [key: string]: unknown };
        const name = String(data?.name || file.name.replace(/\.json$/i, "") || "导入预设").trim();
        if (presets.list?.some((item) => item.name === name) && !(await askConfirm(`预设「${name}」已存在，覆盖？`, { title: "覆盖预设", confirmLabel: "覆盖" }))) {
          return;
        }
        const saved = await postJSON<{ name?: string }>("api/presets/import", { name, data });
        presets.name = saved.name || name;
        presets.preset = await getJSON<PresetDetail>(`api/presets/${encodeURIComponent(presets.name)}`);
        await loadPresets(panel);
        toast(`预设「${presets.name}」已导入`);
      } catch (err) {
        toast(`导入预设失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "preset-export" && presets.name) {
      try {
        await downloadFile(
          `api/presets/${encodeURIComponent(presets.name)}/export`,
          safeFilename(presets.name, "preset"),
        );
      } catch (err) {
        toast(`导出预设失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "preset-new") {
      const name = await askText({ title: "新建预设", message: "预设名称", placeholder: "例如：我的常用预设", confirmLabel: "创建" });
      if (!name) return;
      try {
        const saved = await postJSON<{ name?: string }>("api/presets", { name: name.trim(), preset: {} });
        presets.name = saved.name || name.trim();
        presets.preset = await getJSON<PresetDetail>(`api/presets/${encodeURIComponent(presets.name)}`);
        await loadPresets(panel);
        toast("预设已创建");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
    if (act === "preset-save" && presets.name) {
      try {
        const raw = textValue(panel, '[data-role="preset-json"]') || "{}";
        const preset: unknown = JSON.parse(raw);
        if (!preset || typeof preset !== "object" || Array.isArray(preset)) throw new Error("预设必须是对象");
        presets.preset = await putJSON<PresetDetail>(`api/presets/${encodeURIComponent(presets.name)}`, preset);
        await loadPresets(panel);
        toast("预设已保存");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
    if (act === "preset-delete" && presets.name) {
      if (!(await askConfirm(`删除预设「${presets.name}」？`, { title: "删除预设", confirmLabel: "删除" }))) return;
      try {
        await send("DELETE", `api/presets/${encodeURIComponent(presets.name)}`);
        presets.name = "";
        presets.preset = null;
        await loadPresets(panel);
        toast("预设已删除");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
  });
}

// ── 群像 ────────────────────────────────────────────────────────────
const groups: { list: GroupRecord[]; id: string; group: GroupRecord | null } = { list: [], id: "", group: null };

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
  const detail = groups.group
    ? `
      <div class="bsx-detail-head">
        <div><h3>${esc(groups.group.name || groups.id)}</h3><span class="sub">群像 · ${esc(groups.id)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="group-import">导入群像</button>
          <button class="bsx-btn" type="button" data-act="group-export">导出群像</button>
          <button class="bsx-btn danger" type="button" data-act="group-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="group-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">至少保留一位成员；成员是角色卡 id。群会话和聊天记录在舞台里管理。</p>
      <textarea class="bsx-json" id="bsx-group-json" name="group-json" aria-label="群像 JSON" data-role="group-json" spellcheck="false">${esc(JSON.stringify(groups.group, null, 2))}</textarea>`
    : `<div class="bsx-detail-head"><div><h3>群像</h3><span class="sub">选择左侧群像查看配置</span></div></div>`;
  panel.innerHTML = shell({
    kicker: "Under World",
    title: "群像",
    count: currentWorld() ? `${list.length} 组 · ${currentWorld()}` : `${list.length} 组`,
    rows,
    detail,
  });
}

async function loadGroups(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取群像…</div>`;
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
    if (act === "group-save" && groups.id) {
      try {
        const raw = textValue(panel, '[data-role="group-json"]') || "{}";
        const group: unknown = JSON.parse(raw);
        if (!group || typeof group !== "object" || Array.isArray(group)) throw new Error("群像必须是对象");
        if (!Array.isArray((group as GroupRecord).members) || !(group as GroupRecord).members?.length) throw new Error("群像至少需要一个成员");
        groups.group = await putJSON<GroupRecord>(`api/groups/${encodeURIComponent(groups.id)}`, group);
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
  panel.innerHTML = `
    <div class="bsx-two">
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>快捷回复</h3><span class="sub">${actions.quickReplies.length} 条 · 填字或执行命令</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="quick-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / label / message / command / automation_id。command 为空时把 message 填进输入框；非空时按行执行：send / insert / regenerate / continue / swipe / toast / delay。automation_id 匹配世界书条目的 automationId 时，条目激活后自动执行。</p>
        <textarea class="bsx-json" id="bsx-quick-json" name="quick-json" aria-label="快捷回复 JSON" style="min-height:260px" data-role="quick-json" spellcheck="false">${esc(JSON.stringify(actions.quickReplies, null, 2))}</textarea>
      </section>
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>正则规则</h3><span class="sub">${actions.regexRules.length} 条 · 生成前后替换</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="regex-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / name / pattern / replacement / enabled / target / min_depth / max_depth / display_only / prompt_only / run_on_edit。target 可选 user_input / assistant / slash_command（旁白与斜杠命令消息）/ world_info / reasoning / both。depth 省略或为 0 时只改当前这条消息；填 3 表示连同最近三条历史一起改（只改送进 prompt 的副本，不动聊天文件）。display_only 设为 true 时后端完全不碰它，只在工作台渲染消息时执行——适合"把星号换成动作描写""把 OOC 隐藏起来"这类只想换个看法、不想改存档的规则。prompt_only 设为 true 时只在拼提示词时生效（世界书正文、送进 prompt 的历史/当前输入副本；target=world_info 时 atDepth 条目还会按 min_depth/max_depth 过滤条目深度），不改落盘正文与显示。run_on_edit 设为 true 时，用户编辑已保存消息并保存后会重新套用这条规则；默认 false（编辑保存不改写用户输入的内容）。</p>
        <textarea class="bsx-json" id="bsx-regex-json" name="regex-json" aria-label="正则规则 JSON" style="min-height:260px" data-role="regex-json" spellcheck="false">${esc(JSON.stringify(actions.regexRules, null, 2))}</textarea>
      </section>
    </div>`;
}

async function loadActions(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取快捷回复与正则…</div>`;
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
    ? items.map((item) => `
      <article class="bsx-ext ${item.enabled ? "" : "off"}">
        <header>
          <div><b>${esc(item.label || item.id)}</b><br><code>${esc(item.id)}</code> <span class="bsx-tag">${item.builtin ? "内置" : "外部"}</span></div>
          <button class="bsx-btn ${item.enabled ? "" : "primary"}" type="button" data-ext="${esc(item.id)}" data-enabled="${item.enabled ? "1" : "0"}">${item.enabled ? "停用" : "启用"}</button>
        </header>
        <p>${esc(item.description || "")}</p>
        <div class="meta">${(item.endpoints || []).map((endpoint) => `<span class="bsx-tag">${esc(endpoint)}</span>`).join("")}</div>
      </article>`).join("")
    : empty("没有已注册扩展", "扩展通过插件接入，当前环境还没有已注册的扩展。");
  panel.innerHTML = `
    <div class="bsx-detail-head">
      <div><h3>扩展</h3><span class="sub">${esc(String(summary.enabled ?? ""))} 启用 / ${esc(String(summary.total ?? items.length))} 总计 · 改动即时生效</span></div>
      <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="ext-reload">重新扫描 data/extensions</button></div>
    </div>
    <div class="bsx-ext-grid">${cards}</div>`;
}

async function loadExtensions(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取扩展…</div>`;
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
  memory: root.querySelector("#panel-memory"),
  scene: root.querySelector("#panel-scene"),
  presets: root.querySelector("#panel-presets"),
  groups: root.querySelector("#panel-groups"),
  actions: root.querySelector("#panel-actions"),
  extensions: root.querySelector("#panel-extensions"),
});

const loaders: Record<string, (panel: HTMLElement) => Promise<void> | void> = {
  characters: loadCharacters,
  worlds: loadWorlds,
  memory: loadMemory,
  scene: loadScene,
  presets: loadPresets,
  groups: loadGroups,
  actions: loadActions,
  extensions: loadExtensions,
};

const binders: Record<string, (panel: HTMLElement) => void> = {
  characters: bindCharacters,
  worlds: bindWorlds,
  memory: bindMemory,
  scene: bindScene,
  presets: bindPresets,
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
      panel.innerHTML = errorBox(err);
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
      panel.innerHTML = errorBox(err);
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