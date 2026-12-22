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

// ── 角色 ────────────────────────────────────────────────────────────
export type CharacterDraft = {
  [K in keyof CharacterCard as K extends "id" ? never : K]: CharacterCard[K];
} & { id?: string };

/// view：详情页的二级页签。记忆是角色自己的，挂在「记忆」页里，不再单独占后台分区。
const chars: { list: CharacterCard[]; card: CharacterDraft | null; selected: string; view: "detail" | "memory" | "assets" } = { list: [], card: null, selected: "", view: "detail" };

/** 演员记录里带 world_id，用它把「角色」挂回所属世界（角色卡本身跨世界复用）。 */
const actorWorlds: Record<string, string> = {};
const actorRecords: Record<string, ActorRecord> = {};
const characterModelCatalog: { models: ModelCatalogEntry[]; current: string } = { models: [], current: "" };

async function loadActorWorlds() {
  if (Object.keys(actorWorlds).length) return;
  try {
    const list = await getJSON<ActorRecord[]>("api/actors");
    for (const actor of list) {
      actorRecords[actor.id] = actor;
      if (actor.world_id) actorWorlds[actor.id] = actor.world_id;
    }
  } catch (err) {
    console.warn("可选数据读取失败，角色暂不显示所属世界", err);
  }
}

async function loadCharacterModelCatalog() {
  if (characterModelCatalog.models.length) return;
  try {
    const data = await getJSON<{ models?: ModelCatalogEntry[]; current?: string }>("api/models");
    characterModelCatalog.models = Array.isArray(data.models) ? data.models : [];
    characterModelCatalog.current = String(data.current || "");
  } catch (err) {
    console.warn("模型目录读取失败，角色模型暂只显示跟随全局", err);
  }
}

function characterModelLabel(selected: string) {
  if (!selected) {
    return `跟随全局${characterModelCatalog.current ? ` · ${characterModelCatalog.current}` : ""}`;
  }
  const entry = characterModelCatalog.models.find((item) => item.id === selected);
  return entry?.display_name && entry.display_name !== selected ? `${entry.display_name}（${selected}）` : selected;
}

function characterModelPickerHtml(selected: string) {
  const models = characterModelCatalog.models;
  const current = characterModelCatalog.current;
  const rows: string[] = [];
  const option = (value: string, title: string, sub: string) => {
    const active = value === selected;
    const search = `${title} ${sub} ${value}`.toLowerCase();
    return `<button type="button" class="bsx-model-option${active ? " active" : ""}" role="option" aria-selected="${active ? "true" : "false"}" data-char-model-option="${esc(value)}" data-model-search="${esc(search)}">
      <span class="bsx-model-option-text"><b>${esc(title)}</b>${sub ? `<small>${esc(sub)}</small>` : ""}</span>
      <span class="bsx-model-check" aria-hidden="true">✓</span>
    </button>`;
  };
  rows.push(option("", "跟随全局", current ? `使用全局演员模型 · ${current}` : "使用全局演员模型"));
  const seen = new Set<string>(["", selected]);
  for (const entry of models) {
    const id = String(entry?.id || "").trim();
    if (!id || seen.has(id)) continue;
    seen.add(id);
    const name = entry.display_name && entry.display_name !== id ? String(entry.display_name) : id;
    const ctxValue = Number(entry.context_length || entry.context_window || entry.max_input_tokens || 0);
    const ctx = !Number.isFinite(ctxValue) || ctxValue <= 0
      ? ""
      : ctxValue >= 1_000_000
        ? `${(ctxValue / 1_000_000).toFixed(ctxValue % 1_000_000 === 0 ? 0 : 1)}M`
        : `${Math.round(ctxValue / 1_000)}K`;
    rows.push(option(id, name, `${id}${ctx ? ` · ${ctx}` : ""}`));
  }
  if (selected && !models.some((entry) => entry.id === selected)) {
    rows.push(option(selected, selected, "当前配置"));
  }
  return `<div class="bsx-model-picker" data-role="char-model-picker">
    <input type="hidden" name="actor_model" value="${esc(selected)}" data-role="char-model-value">
    <button type="button" class="bsx-model-trigger" data-act="char-model-toggle" aria-haspopup="listbox" aria-expanded="false">
      <span data-role="char-model-label">${esc(characterModelLabel(selected))}</span>
      <span class="bsx-model-caret" aria-hidden="true">⌄</span>
    </button>
    <div class="bsx-model-pop" hidden data-role="char-model-pop">
      <input type="search" class="bsx-model-search" placeholder="搜索模型…" aria-label="搜索模型" autocomplete="off" data-role="char-model-search">
      <div class="bsx-model-list" role="listbox" aria-label="角色模型">${rows.join("")}</div>
    </div>
  </div>`;
}

export interface CharacterCustomFieldRow {
  key: string;
  value: string;
  note: string;
}

function characterCustomRowHtml(row: CharacterCustomFieldRow = { key: "", value: "", note: "" }) {
  return `<div class="bsx-custom-row" data-char-cf-row>
    <input type="text" data-char-cf-key value="${esc(row.key)}" placeholder="字段名，例如 惯用武器 / 口头禅" aria-label="角色自定义字段名" autocomplete="off" />
    <input type="text" data-char-cf-value value="${esc(row.value)}" placeholder="内容" aria-label="角色自定义字段内容" autocomplete="off" />
    <input type="text" data-char-cf-note value="${esc(row.note)}" placeholder="备注（可选）" aria-label="角色自定义字段备注" autocomplete="off" />
    <button class="bsx-btn danger" type="button" data-act="char-cf-remove">删除</button>
  </div>`;
}

function characterCustomFields(card: CharacterDraft): CharacterCustomFieldRow[] {
  const raw = card.profile?.custom_fields;
  if (!Array.isArray(raw)) return [];
  return raw
    .map((item) => ({ key: String(item.key ?? "").trim(), value: String(item.value ?? "").trim(), note: String(item.note ?? "").trim() }))
    .filter((row) => row.key || row.value || row.note);
}

function characterCustomFieldsFromPanel(panel: HTMLElement): CharacterCustomFieldRow[] {
  return Array.from(panel.querySelectorAll<HTMLElement>("[data-char-cf-row]"))
    .map((row) => ({
      key: (row.querySelector<HTMLInputElement>("[data-char-cf-key]")?.value ?? "").trim(),
      value: (row.querySelector<HTMLInputElement>("[data-char-cf-value]")?.value ?? "").trim(),
      note: (row.querySelector<HTMLInputElement>("[data-char-cf-note]")?.value ?? "").trim(),
    }))
    .filter((row) => row.key || row.value || row.note);
}

function characterForm(card: CharacterDraft) {
  const isNew = !card.id;
  const profile = card.profile || {};
  const customRows = characterCustomFields(card);
  const actorModel = card.id ? String(actorRecords[card.id]?.model || "").trim() : "";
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
      <div class="bsx-field"><label>角色模型</label>${characterModelPickerHtml(actorModel)}</div>
      ${field("描述", "description", card.description, { textarea: true, rows: 4 })}
      ${field("人格", "personality", card.personality, { textarea: true, rows: 3 })}
      ${field("场景", "scenario", card.scenario, { textarea: true, rows: 3 })}
      ${field("开场白", "first_mes", card.first_mes, { textarea: true, rows: 3 })}
      <section class="bsx-world-profile" data-role="character-profile" aria-label="角色基础资料">
        <div><h4>角色基础资料</h4><p class="sub">结构化记录身份、外貌、价值观、目标、恐惧和秘密，方便筛选、设定互检与后续配置编辑；留空不写。</p></div>
        <div class="bsx-grid">
          ${field("性别 / 称谓", "profile-gender", profile.gender || "", { placeholder: "例如：女 / 无" })}
          ${field("年龄", "profile-age", profile.age || "", { placeholder: "例如：27 / 三百余岁" })}
          ${field("种族", "profile-species", profile.species || "", { placeholder: "例如：人类 / 灵体" })}
          ${field("职业 / 身份", "profile-occupation", profile.occupation || "", { placeholder: "例如：丹房执事" })}
        </div>
        ${field("外貌特征", "profile-appearance", profile.appearance || "", { textarea: true, rows: 2 })}
        <div class="bsx-grid">
          ${field("价值观 / 底线", "profile-values", profile.values || "", { textarea: true, rows: 2 })}
          ${field("目标 / 动机", "profile-goals", profile.goals || "", { textarea: true, rows: 2 })}
        </div>
        <div class="bsx-grid">
          ${field("恐惧 / 软肋", "profile-fears", profile.fears || "", { textarea: true, rows: 2 })}
          ${field("秘密（仅配置用）", "profile-secrets", profile.secrets || "", { textarea: true, rows: 2 })}
        </div>
        <div class="bsx-field">
          <label>自定义字段</label>
          <div class="bsx-custom-rows" data-role="character-custom-rows">${customRows.length ? customRows.map(characterCustomRowHtml).join("") : `<p class="bsx-custom-empty">还没有自定义字段。可按题材添加“惯用武器”“口头禅”等专属信息。</p>`}</div>
          <div><button class="bsx-btn" type="button" data-act="char-cf-add">+ 添加自定义字段</button></div>
        </div>
      </section>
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

export function renderCharacters(panel: HTMLElement) {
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
  const canMemory = !!chars.card?.id;
  const view: "detail" | "memory" | "assets" = canMemory && chars.view === "memory"
    ? "memory"
    : canMemory && chars.view === "assets"
      ? "assets"
      : "detail";
  const subTabs = canMemory
    ? `<div class="bsx-tabs" role="tablist" aria-label="角色详情">
        <button class="bsx-tab ${view === "detail" ? "active" : ""}" type="button" role="tab" aria-selected="${view === "detail" ? "true" : "false"}" data-char-view="detail">角色设定</button>
        <button class="bsx-tab ${view === "assets" ? "active" : ""}" type="button" role="tab" aria-selected="${view === "assets" ? "true" : "false"}" data-char-view="assets">立绘</button>
        <button class="bsx-tab ${view === "memory" ? "active" : ""}" type="button" role="tab" aria-selected="${view === "memory" ? "true" : "false"}" data-char-view="memory">记忆</button>
      </div>`
    : "";
  const detail = chars.card
    ? view === "memory"
      ? `${subTabs}<div class="bsx-mem-host" data-role="char-memory"></div>`
      : view === "assets"
        ? `${subTabs}<div class="bsx-assets-host" data-role="char-assets"></div>`
        : `${subTabs}${characterForm(chars.card)}`
    : `<div class="bsx-detail-head"><div><h3>角色</h3><span class="sub">角色卡是跨世界素材，出场到哪个世界由演员的世界决定</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="char-new">新建角色</button></div></div>`;
  panel.innerHTML = trustedHtml(shell({
    kicker: "Under World",
    title: "角色",
    count: currentWorld()
      ? `${list.length} 张 · ${currentWorld()}`
      : `${list.length} 张 · ${new Set(list.map((item) => actorWorlds[item.id]).filter(Boolean)).size} 个世界`,
    rows,
    detail,
  }));
  if (view === "memory" && chars.card?.id) {
    const host = panel.querySelector<HTMLElement>('[data-role="char-memory"]');
    if (host) {
      void mountMemoryBoard(host, { characterId: chars.card.id, title: chars.card.name || chars.card.id });
    }
  }
  if (view === "assets" && chars.card?.id) {
    const host = panel.querySelector<HTMLElement>('[data-role="char-assets"]');
    if (host) {
      void mountCharacterAssets(host, { characterId: chars.card.id, characterName: chars.card.name || chars.card.id });
    }
  }
}

function updateCharacterAvatarVisuals(panel: HTMLElement, id: string, hasAvatar: boolean, hasCustom = hasAvatar) {
  const initial = firstChar(chars.card?.name || id);
  const markup = hasAvatar ? html`<img src="${characterAvatarUrl(id)}" alt="">` : html`${initial}`;
  const preview = panel.querySelector('[data-role="char-avatar-preview"]');
  if (preview) preview.innerHTML = markup;
  for (const row of panel.querySelectorAll("[data-char]")) {
    if (row.dataset.char !== id) continue;
    const slot = row.querySelector('[data-role="char-row-avatar"]');
    if (slot) slot.innerHTML = markup;
  }
  const clear = panel.querySelector('[data-act="char-avatar-clear"]');
  if (clear) clear.hidden = !hasCustom;
}

export async function loadCharacters(panel: HTMLElement) {
  panel.innerHTML = html`<div class="bsx-loading">读取角色库…</div>`;
  await Promise.all([loadActorWorlds(), loadCharacterModelCatalog()]);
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

export function bindCharacters(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const modelOption = target.closest<HTMLElement>("[data-char-model-option]");
    if (modelOption) {
      const picker = modelOption.closest<HTMLElement>("[data-role='char-model-picker']");
      if (picker) {
        const value = modelOption.dataset.charModelOption || "";
        const input = picker.querySelector<HTMLInputElement>("[data-role='char-model-value']");
        const label = picker.querySelector<HTMLElement>("[data-role='char-model-label']");
        const pop = picker.querySelector<HTMLElement>("[data-role='char-model-pop']");
        const trigger = picker.querySelector<HTMLElement>("[data-act='char-model-toggle']");
        if (input) input.value = value;
        if (label) label.textContent = characterModelLabel(value);
        for (const item of picker.querySelectorAll<HTMLElement>("[data-char-model-option]")) {
          const active = (item.dataset.charModelOption || "") === value;
          item.classList.toggle("active", active);
          item.setAttribute("aria-selected", active ? "true" : "false");
        }
        if (pop) pop.hidden = true;
        if (trigger) trigger.setAttribute("aria-expanded", "false");
      }
      return;
    }
    const modelToggle = target.closest<HTMLElement>("[data-act='char-model-toggle']");
    if (modelToggle) {
      const picker = modelToggle.closest<HTMLElement>("[data-role='char-model-picker']");
      const pop = picker?.querySelector<HTMLElement>("[data-role='char-model-pop']");
      if (picker && pop) {
        const open = pop.hidden;
        pop.hidden = !open;
        modelToggle.setAttribute("aria-expanded", open ? "true" : "false");
        if (open) {
          const search = pop.querySelector<HTMLInputElement>("[data-role='char-model-search']");
          if (search) {
            search.value = "";
            for (const item of pop.querySelectorAll<HTMLElement>("[data-char-model-option]")) item.hidden = false;
            search.focus();
          }
        }
      }
      return;
    }
    const viewButton = target.closest<HTMLElement>("[data-char-view]");
    if (viewButton && panel.contains(viewButton)) {
      const nextView = viewButton.dataset.charView;
      chars.view = nextView === "memory" ? "memory" : nextView === "assets" ? "assets" : "detail";
      renderCharacters(panel);
      return;
    }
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
    if (act === "char-cf-add" && chars.card) {
      const host = panel.querySelector<HTMLElement>('[data-role="character-custom-rows"]');
      if (host) {
        host.querySelector(".bsx-custom-empty")?.remove();
        host.insertAdjacentHTML("beforeend", characterCustomRowHtml());
        host.querySelector<HTMLElement>("[data-char-cf-row]:last-child [data-char-cf-key]")?.focus();
      }
      return;
    }
    const cfRow = target.closest<HTMLElement>("[data-char-cf-row]");
    if (cfRow && act === "char-cf-remove") {
      cfRow.remove();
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
  panel.addEventListener("input", (event: Event) => {
    const search = (event.target as HTMLElement).closest<HTMLInputElement>('[data-role="char-model-search"]');
    if (!search) return;
    const picker = search.closest<HTMLElement>('[data-role="char-model-picker"]');
    if (!picker) return;
    const query = search.value.trim().toLowerCase();
    for (const item of picker.querySelectorAll<HTMLElement>("[data-char-model-option]")) {
      item.hidden = !!query && !String(item.dataset.modelSearch || "").includes(query);
    }
  });
  document.addEventListener("click", (event: MouseEvent) => {
    if (!(event.target instanceof Element)) return;
    if (event.target.closest("[data-role='char-model-picker']")) return;
    for (const pop of panel.querySelectorAll<HTMLElement>('[data-role="char-model-pop"]')) pop.hidden = true;
    for (const trigger of panel.querySelectorAll<HTMLElement>("[data-act='char-model-toggle']")) trigger.setAttribute("aria-expanded", "false");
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
    const actorModel = String(data.get("actor_model") || "").trim();
    const profile: Record<string, unknown> = { ...(card.profile as Record<string, unknown> | undefined) };
    for (const key of ["gender", "age", "species", "occupation", "appearance", "values", "goals", "fears", "secrets"]) {
      if (data.has(`profile-${key}`)) profile[key] = String(data.get(`profile-${key}`) ?? "").trim();
    }
    profile.custom_fields = characterCustomFieldsFromPanel(form);
    card.profile = profile;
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
      if (saved.id) {
        const existingActor = actorRecords[saved.id] || {};
        try {
          const savedActor = await putJSON<ActorRecord>(`api/actors/${encodeURIComponent(saved.id)}`, {
            ...existingActor,
            id: saved.id,
            kind: existingActor.kind || "character",
            display_name: existingActor.display_name || saved.name || saved.id,
            model: actorModel || null,
          });
          actorRecords[saved.id] = savedActor;
        } catch (err) {
          toast(`角色已保存，但角色模型保存失败：${errorMessage(err)}`, true);
        }
      }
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
export interface WorldBookDetail {
  name?: string;
  entries?: Record<string, unknown>;
  [key: string]: unknown;
}

export interface ConsistencyIssue {
  code: string;
  severity: "error" | "warning" | "info" | string;
  message: string;
  evidence?: Record<string, unknown>;
}

export interface ConsistencyReport {
  ok: boolean;
  checked: Record<string, unknown>;
  counts: { error: number; warning: number; info: number; total: number };
  issues: ConsistencyIssue[];
}

export interface NovelProjectSummary {
  id: string;
  title?: string;
  adopted_world?: string | null;
  chapter_count?: number;
  source_chars?: number;
  updated_at_ms?: number;
}

