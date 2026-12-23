// 工作台 · 驻团设定师：把各类草稿摊平成界面字段，并做落库前自检。
//
// 都是纯函数：入参草稿，出参字符串或结构，不读写模块状态。

import { escapeHtml } from "./api.ts";
import type {
  CreatorAct,
  CreatorBeat,
  CreatorCardData,
  CreatorCharacter,
  CreatorDraft,
  CreatorEntry,
  CreatorReviewIssue,
  CreatorScene,
} from "./creator-types.ts";

export function row(label: string, value: unknown, clamp = "") {
  if (!value) return "";
  const text = Array.isArray(value) ? value.join(" · ") : String(value);
  return `<div class="draft-row"><span class="draft-key">${escapeHtml(label)}</span><span class="draft-val ${clamp}">${escapeHtml(text)}</span></div>`;
}

export function characterFields(draft: CreatorDraft) {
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

export function entryKeys(entry: CreatorEntry) {
  const raw = entry?.keys ?? entry?.key ?? [];
  if (Array.isArray(raw)) return raw.map((key) => String(key).trim()).filter(Boolean);
  return String(raw)
    .split(/[,，、]/)
    .map((key) => key.trim())
    .filter(Boolean);
}

export function beatText(beat: CreatorBeat | string | null | undefined) {
  if (typeof beat === "string") return beat;
  if (beat && typeof beat === "object") return beat.text || beat.summary || beat.action || "";
  return String(beat ?? "");
}

export function worldFields(draft: CreatorDraft) {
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

export function plotFields(draft: CreatorDraft) {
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

export function worldEntries(draft: CreatorDraft): CreatorEntry[] {
  const raw = draft?.world?.entries ?? draft?.entries;
  if (Array.isArray(raw)) return raw.filter(Boolean);
  if (raw && typeof raw === "object") return Object.values(raw).filter(Boolean) as CreatorEntry[];
  return [];
}

export function ensembleCharacters(draft: CreatorDraft): CreatorCharacter[] {
  return Array.isArray(draft?.characters) ? draft.characters.filter((item) => item && typeof item === "object") : [];
}

export function ensembleOpening(draft: CreatorDraft) {
  const opening = draft?.opening;
  return opening && typeof opening === "object" ? opening : {};
}

export function ensembleCharacter(draft: CreatorCharacter, index: number) {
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

export function ensembleFields(draft: CreatorDraft) {
  const entries = worldEntries(draft);
  const characters = ensembleCharacters(draft);
  const opening = ensembleOpening(draft);
  const book = draft?.world?.book_name || "未命名世界";
  const world = draft?.world || {};
  const genreText = Array.isArray(world.genre)
    ? world.genre.map((item) => String(item ?? "").trim()).filter(Boolean).join(" / ")
    : String(world.genre || "").trim();
  const worldMeta = [genreText, String(world.era || "").trim(), String(world.tone || "").trim()].filter(Boolean).join(" · ");
  const worldSummary = String(world.summary || "").trim();
  const worldCustom = (Array.isArray(world.custom_fields) ? world.custom_fields : [])
    .map((item) => ({
      key: String(item?.key ?? "").trim(),
      value: String(item?.value ?? "").trim(),
    }))
    .filter((item) => item.key || item.value)
    .map((item) => (item.key && item.value ? `${item.key}：${item.value}` : item.key || item.value));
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
      ${worldMeta ? `<span>${escapeHtml(worldMeta)}</span>` : ""}
      ${worldSummary ? `<span>${escapeHtml(worldSummary)}</span>` : ""}
      ${worldCustom.length ? `<span>本世界设定：${escapeHtml(worldCustom.join("；"))}</span>` : ""}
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
