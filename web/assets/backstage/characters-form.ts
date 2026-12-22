// 后台角色 · 模型选择器、自定义字段行与角色编辑表单渲染。
import { escapeHtml } from "./core.ts";
import { characterAvatarUrl, field, firstChar, voiceOptions } from "./kit.ts";
import type { ActorRecord, CharacterCard, ModelCatalogEntry } from "../app/types.ts";

const esc = escapeHtml;

export type CharacterDraft = {
  [K in keyof CharacterCard as K extends "id" ? never : K]: CharacterCard[K];
} & { id?: string };

export interface CharacterCustomFieldRow {
  key: string;
  value: string;
  note: string;
}

export interface CharacterFormDeps {
  getActorRecord: (id: string) => ActorRecord | undefined;
  modelCatalog: () => { models: ModelCatalogEntry[]; current: string };
}

export function createCharacterForm(deps: CharacterFormDeps) {
  const { getActorRecord, modelCatalog } = deps;
function characterModelLabel(selected: string) {
  if (!selected) {
    return `跟随全局${modelCatalog().current ? ` · ${modelCatalog().current}` : ""}`;
  }
  const entry = modelCatalog().models.find((item) => item.id === selected);
  return entry?.display_name && entry.display_name !== selected ? `${entry.display_name}（${selected}）` : selected;
}

function characterModelPickerHtml(selected: string) {
  const models = modelCatalog().models;
  const current = modelCatalog().current;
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
  const actorModel = card.id ? String(getActorRecord(card.id)?.model || "").trim() : "";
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


  return { characterModelLabel, characterModelPickerHtml, characterCustomRowHtml, characterCustomFields, characterCustomFieldsFromPanel, characterForm };
}