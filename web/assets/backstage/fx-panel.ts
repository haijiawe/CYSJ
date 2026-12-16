// 表情差分面板：配色/发型、逐条生成、清空与上传。
import { assetUrl, errorMessage } from "../shared.ts";
import { apiUrl, getJSON, postJSON, putJSON, toast, withToken } from "./core.ts";
import { escapeHtml } from "./core.ts";
import { characterAvatarUrl, errorBox, field, formatStamp, imageFileToPng, send, shell, textValue } from "./kit.ts";
import type { CharacterCard, ExpressionItem } from "../app/types.ts";

const esc = escapeHtml;

export interface ExpressionSetRecord {
  character_id?: string;
  palette?: Record<string, string>;
  hair_style?: string;
  items?: ExpressionItem[];
  [key: string]: unknown;
}

export interface ExpressionCard {
  id: string;
  name?: string;
  [key: string]: unknown;
}

export interface ExpressionStyle {
  palette: Record<string, string>;
  hair_style: string;
}

export interface ExpressionGeneratePayload {
  engine: "svg" | "image" | "image_edit";
  overwrite: boolean;
  emotions?: Array<string | undefined>;
  reference_emotion?: string;
}

export interface ExpressionDisplayItem extends Omit<ExpressionItem, "url"> {
  emotion: string;
  label?: string;
  source?: string;
  url?: string | null;
}

export const expression: {
  sets: ExpressionSetRecord[];
  cards: ExpressionCard[];
  selectedId: string;
  imageReady: boolean;
  imageModel: string;
  busy: boolean;
  error: string;
  notice: string;
} = {
  sets: [],
  cards: [],
  selectedId: "",
  imageReady: false,
  imageModel: "",
  busy: false,
  error: "",
  notice: "",
};

export function expressionPath(id: string, suffix = "") {
  return `api/characters/${encodeURIComponent(id)}/expressions${suffix}`;
}

export function expressionCurrentSet() {
  return expression.sets.find((item) => item.character_id === expression.selectedId) || null;
}

export function expressionCurrentCard() {
  return expression.cards.find((item) => item.id === expression.selectedId) || null;
}

export function expressionGeneratedCount(set: ExpressionSetRecord | null | undefined) {
  return (set?.items || []).filter((item) => item.url).length;
}

export function safeColor(value: unknown, fallback: string) {
  return /^#[0-9a-fA-F]{6}$/.test(String(value || "")) ? String(value) : fallback;
}

export function expressionRows() {
  if (!expression.cards.length) return `<div class="bsx-empty">还没有角色，先去角色库建一个。</div>`;
  return expression.cards.map((card) => {
    const set = expression.sets.find((item) => item.character_id === card.id);
    const count = expressionGeneratedCount(set);
    return `
      <button class="bsx-row ${card.id === expression.selectedId ? "active" : ""}" type="button" data-expression-id="${esc(card.id)}">
        <span class="bsx-avatar">${esc((card.name || "角").slice(0, 1))}</span>
        <span class="bsx-row-text"><b>${esc(card.name || card.id)}</b><small>${count}/10 张表情</small></span>
      </button>`;
  }).join("");
}

export function expressionPalette(set: ExpressionSetRecord | null) {
  const palette: Record<string, string> = { ...EXPRESSION_DEFAULT_PALETTE, ...(set?.palette || {}) };
  const color = (key: string, label: string) => `
    <label class="expr-color">
      <span>${label}</span>
      <input type="color" data-palette="${key}" value="${safeColor(palette[key], EXPRESSION_DEFAULT_PALETTE[key])}">
      <code>${esc(safeColor(palette[key], EXPRESSION_DEFAULT_PALETTE[key]))}</code>
    </label>`;
  return `
    <div class="expr-palette">
      ${color("hair", "发色")}
      ${color("eye", "瞳色")}
      ${color("skin", "肤色")}
      ${color("outfit", "衣服")}
      ${color("accent", "点缀")}
      <label class="expr-color">
        <span>发型</span>
        <select data-hair-style>
          ${["bob", "long", "twin"].map((style) => `<option value="${style}" ${set?.hair_style === style ? "selected" : ""}>${style === "bob" ? "短发" : style === "long" ? "长发" : "双马尾"}</option>`).join("")}
        </select>
        <code>SVG 同款</code>
      </label>
    </div>`;
}

export function expressionCard(item: ExpressionDisplayItem, card: ExpressionCard) {
  const emotion = item.emotion;
  const label = item.label || EXPRESSION_ITEMS.find(([key]) => key === emotion)?.[1] || emotion;
  const url = item.url ? assetUrl(item.url) : "";
  return `
    <article class="expr-card ${expression.busy ? "busy" : ""}" data-emotion="${emotion}">
      <div class="expr-thumb">
        ${url ? `<img src="${esc(url)}" alt="${esc(label)}">` : `<span>未生成</span>`}
        <em>${esc(label)}</em>
      </div>
      <div class="expr-meta"><b>${esc(label)}</b><small>${esc(emotion)}${item.source ? ` · ${esc(item.source)}` : ""}</small></div>
      <div class="expr-actions">
        <button type="button" data-act="expr-one-svg" ${expression.busy ? "disabled" : ""}>SVG</button>
        <button type="button" data-act="expr-one-image" ${expression.busy || !expression.imageReady ? "disabled" : ""}>模型</button>
        <button type="button" data-act="expr-one-portrait" ${expression.busy || !expression.imageReady ? "disabled" : ""} title="基于角色参考图保持同一角色，只换表情">立绘</button>
        <button type="button" data-act="expr-upload" ${expression.busy ? "disabled" : ""}>上传</button>
        ${url ? `<button type="button" data-act="expr-clear" ${expression.busy ? "disabled" : ""}>清空</button>` : ""}
      </div>
      <input type="file" data-expr-file accept="image/png,image/jpeg,image/webp" hidden>
    </article>`;
}

export function expressionDetail() {
  const card = expressionCurrentCard();
  const set = expressionCurrentSet();
  if (!card) return `<div class="bsx-empty">左侧选一个角色，开始做表情差分。</div>`;
  const byEmotion = new Map((set?.items || []).map((item) => [item.emotion || "", item]));
  const items: ExpressionDisplayItem[] = EXPRESSION_ITEMS.map(([emotion, label]) => {
    const existing = byEmotion.get(emotion);
    return existing ? { ...existing, emotion, label: String(existing.label || label) } : { emotion, label, url: null };
  });
  const generated = expressionGeneratedCount(set);
  return `
    <div class="bsx-detail-head">
      <div>
        <h3>${esc(card.name || card.id)}</h3>
        <span class="sub">${generated}/10 张 · ${expression.imageReady ? `生图服务 ${esc(expression.imageModel || "已配置")}` : "未配置图像服务，当前只用代码 SVG"}</span>
      </div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="expr-save" ${expression.busy ? "disabled" : ""}>保存配色</button>
        <button class="bsx-btn primary" type="button" data-act="expr-missing" ${expression.busy ? "disabled" : ""}>补齐 SVG</button>
        <button class="bsx-btn" type="button" data-act="expr-redraw" ${expression.busy ? "disabled" : ""}>重绘 SVG</button>
        <button class="bsx-btn" type="button" data-act="expr-image" ${expression.busy || !expression.imageReady ? "disabled" : ""}>模型补缺</button>
        <button class="bsx-btn" type="button" data-act="expr-portrait-all" ${expression.busy || !expression.imageReady ? "disabled" : ""}>立绘全套</button>
      </div>
    </div>
    ${expression.error ? `<div class="bsx-error" style="margin-bottom:10px">${esc(expression.error)}</div>` : ""}
    ${expression.busy ? `<div class="expr-busy">正在生成，十张图会逐张落盘，不要关页面。</div>` : ""}
    <div class="bsx-note">
      默认走自建 SVG 工作流：不依赖模型、十张图同一套发型与配色，适合先把角色立住。
      配了支持图片编辑的图像端点后，可用“立绘”基于角色主头像或已有 PNG 表情做一致性立绘重绘；
      重绘结果会替换该情绪，失败不会清掉旧图。
      ${(set?.items || []).some((item) => item.url && !String(item.url).endsWith(".svg"))
        ? `<label class="expr-color" style="margin-top:6px"><span>立绘参考</span><select data-expr-reference><option value="">角色主头像</option>${(set?.items || []).filter((item) => item.url && !String(item.url).endsWith(".svg")).map((item) => `<option value="${esc(item.emotion || "")}">已有表情 · ${esc(item.label || item.emotion || "")}</option>`).join("")}</select><code>image_edit</code></label>`
        : ""}
    </div>
    <form data-expr-palette autocomplete="off">${expressionPalette(set)}</form>
    <div class="expr-grid">${items.map((item) => expressionCard(item, card)).join("")}</div>`;
}

export function renderExpressions(panel: HTMLElement) {
  panel.innerHTML = shell({
    kicker: "People · Expressions",
    title: "表情差分",
    count: `${expression.cards.length} 个角色`,
    rows: expressionRows(),
    detail: expressionDetail(),
  });
}

export async function loadExpressionAdmin(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取表情集…</div>`;
  expression.error = "";
  expression.notice = "";
  try {
    const [sets, cards, settings] = await Promise.all([
      getJSON<ExpressionSetRecord[]>("api/expressions"),
      getJSON<CharacterCard[]>("api/characters"),
      getJSON<{ services?: { image?: boolean; image_model?: string } }>("api/settings").catch(() => null),
    ]);
    expression.sets = Array.isArray(sets) ? sets : [];
    expression.cards = Array.isArray(cards) ? cards : [];
    expression.imageReady = Boolean(settings?.services?.image);
    expression.imageModel = settings?.services?.image_model || "";
    if (!expression.cards.some((card) => card.id === expression.selectedId)) {
      expression.selectedId = expression.cards[0]?.id || "";
    }
  } catch (err) {
    expression.error = errorMessage(err);
    panel.innerHTML = errorBox(err);
    return;
  }
  renderExpressions(panel);
}

export function collectExpressionStyle(panel: HTMLElement) {
  const set = expressionCurrentSet();
  const palette: Record<string, string> = {};
  panel.querySelectorAll<HTMLInputElement>("[data-palette]").forEach((input) => {
    const key = input.dataset.palette;
    if (key) palette[key] = input.value;
  });
  return {
    palette: { ...EXPRESSION_DEFAULT_PALETTE, ...(set?.palette || {}), ...palette },
    hair_style: textValue(panel, "[data-hair-style]") || set?.hair_style || "bob",
  };
}

export function cacheExpressionSet(set: ExpressionSetRecord | null) {
  if (!set?.character_id) return;
  const index = expression.sets.findIndex((item) => item.character_id === set.character_id);
  if (index >= 0) expression.sets[index] = set;
  else expression.sets.push(set);
}

export function broadcastExpressions() {
  window.dispatchEvent(new CustomEvent("dimworld:expressions-changed"));
}

export async function saveExpressionPalette(panel: HTMLElement) {
  const set = expressionCurrentSet();
  if (!set || expression.busy) return;
  const characterId = set.character_id;
  if (!characterId) return;
  const style = collectExpressionStyle(panel);
  expression.busy = true;
  renderExpressions(panel);
  try {
    // 只改配色时先取当前表情集，避免用页面上的旧 URL 覆盖刚生成的新图。
    const fresh = await getJSON<ExpressionSetRecord>(expressionPath(characterId));
    const saved = await send("PUT", expressionPath(characterId), {
      palette: style.palette,
      hair_style: style.hair_style,
      items: fresh.items || [],
    }) as ExpressionSetRecord;
    cacheExpressionSet(saved);
    expression.notice = "配色已保存";
    expression.error = "";
    broadcastExpressions();
    toast("配色已保存");
  } catch (err) {
    expression.error = errorMessage(err);
    toast(expression.error, true);
  } finally {
    expression.busy = false;
    if (panel.isConnected) renderExpressions(panel);
  }
}

export async function generateExpressions(panel: HTMLElement, payload: ExpressionGeneratePayload, successText: string) {
  const set = expressionCurrentSet();
  if (!set || expression.busy) return;
  const characterId = set.character_id;
  if (!characterId) return;
  const style = collectExpressionStyle(panel);
  const referenceEmotion = panel.querySelector<HTMLSelectElement>("[data-expr-reference]")?.value || undefined;
  const payloadWithReference = referenceEmotion ? { ...payload, reference_emotion: referenceEmotion } : payload;
  expression.busy = true;
  expression.error = "";
  renderExpressions(panel);
  try {
    const result = await send("POST", expressionPath(characterId, "/generate"), {
      ...payloadWithReference,
      ...style,
    }) as ExpressionSetRecord;
    cacheExpressionSet(result);
    expression.notice = successText;
    broadcastExpressions();
    toast(successText);
  } catch (err) {
    expression.error = errorMessage(err);
    toast(expression.error, true);
  } finally {
    expression.busy = false;
    if (panel.isConnected) renderExpressions(panel);
  }
}

export async function clearExpression(panel: HTMLElement, emotion: string | undefined) {
  const set = expressionCurrentSet();
  if (!set || expression.busy || !emotion) return;
  const characterId = set.character_id;
  if (!characterId) return;
  expression.busy = true;
  expression.error = "";
  renderExpressions(panel);
  try {
    const saved = await send("DELETE", expressionPath(characterId, `/${encodeURIComponent(emotion)}`)) as ExpressionSetRecord;
    cacheExpressionSet(saved);
    expression.notice = "已清空";
    broadcastExpressions();
    toast("已清空该表情");
  } catch (err) {
    expression.error = errorMessage(err);
    toast(expression.error, true);
  } finally {
    expression.busy = false;
    if (panel.isConnected) renderExpressions(panel);
  }
}

export async function uploadExpression(panel: HTMLElement, emotion: string | undefined, file: File) {
  const set = expressionCurrentSet();
  if (!set || !emotion || expression.busy) return;
  const characterId = set.character_id;
  if (!characterId) return;
  if (file.size > 8 * 1024 * 1024) {
    toast("图片不能超过 8 MB", true);
    return;
  }
  if (!["image/png", "image/jpeg", "image/webp"].includes(file.type)) {
    toast("只支持 PNG / JPEG / WebP，SVG 请用代码生成", true);
    return;
  }
  expression.busy = true;
  expression.error = "";
  renderExpressions(panel);
  try {
    const res = await fetch(apiUrl(expressionPath(characterId, `/${encodeURIComponent(emotion)}/upload`)), withToken({
      method: "POST",
      headers: { "content-type": file.type },
      body: file,
    }));
    if (!res.ok) {
      let message = `${res.status} ${res.statusText}`;
      try {
        const data = (await res.json()) as { error?: string };
        message = data.error || message;
      } catch {}
      throw new Error(message);
    }
    cacheExpressionSet(await res.json() as ExpressionSetRecord);
    expression.notice = "上传完成";
    broadcastExpressions();
    toast("上传完成");
  } catch (err) {
    expression.error = errorMessage(err);
    toast(expression.error, true);
  } finally {
    expression.busy = false;
    if (panel.isConnected) renderExpressions(panel);
  }
}

export function bindExpressions(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("submit", (event: SubmitEvent) => event.preventDefault());
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const row = target.closest<HTMLElement>("[data-expression-id]");
    if (row) {
      if (expression.busy) {
        toast("正在生成，稍等再切角色", true);
        return;
      }
      expression.selectedId = row.dataset.expressionId || "";
      expression.error = "";
      expression.notice = "";
      renderExpressions(panel);
      return;
    }
    const button = target.closest<HTMLElement>("[data-act]");
    const act = button?.dataset.act;
    if (!act) return;
    if (act === "expr-save") {
      await saveExpressionPalette(panel);
      return;
    }
    if (act === "expr-missing") {
      await generateExpressions(panel, { engine: "svg", overwrite: false }, "已补齐缺失的 SVG 表情");
      return;
    }
    if (act === "expr-redraw") {
      await generateExpressions(panel, { engine: "svg", overwrite: true }, "十张 SVG 已重绘");
      return;
    }
    if (act === "expr-image") {
      await generateExpressions(panel, { engine: "image", overwrite: false }, "模型已补齐缺失表情");
      return;
    }
    if (act === "expr-portrait-all") {
      if (!window.confirm("用参考立绘重绘全部 10 张表情？会替换现有图片，失败不会清掉旧图。")) return;
      await generateExpressions(panel, { engine: "image_edit", overwrite: true }, "十张立绘表情已重绘");
      return;
    }
    const card = target.closest<HTMLElement>("[data-emotion]");
    const emotion = card?.dataset.emotion;
    if (act === "expr-one-svg") {
      await generateExpressions(panel, { engine: "svg", overwrite: true, emotions: [emotion] }, "该表情已用 SVG 重绘");
      return;
    }
    if (act === "expr-one-image") {
      await generateExpressions(panel, { engine: "image", overwrite: true, emotions: [emotion] }, "该表情已用模型重绘");
      return;
    }
    if (act === "expr-one-portrait") {
      await generateExpressions(panel, { engine: "image_edit", overwrite: true, emotions: [emotion] }, "该表情已用立绘编辑重绘");
      return;
    }
    if (act === "expr-upload") {
      card?.querySelector<HTMLElement>("[data-expr-file]")?.click();
      return;
    }
    if (act === "expr-clear") {
      await clearExpression(panel, emotion);
    }
  });
  panel.addEventListener("change", async (event: Event) => {
    const input = (event.target as HTMLElement).closest<HTMLInputElement>("[data-expr-file]");
    if (!input) return;
    const card = input.closest<HTMLElement>("[data-emotion]");
    const file = input.files?.[0];
    input.value = "";
    if (file && card) await uploadExpression(panel, card.dataset.emotion, file);
  });
}

// ── 表情差分 ────────────────────────────────────────────────────────
export const EXPRESSION_ITEMS = [
  ["neutral", "平静"],
  ["smile", "微笑"],
  ["laugh", "大笑"],
  ["shy", "害羞"],
  ["sad", "难过"],
  ["angry", "生气"],
  ["surprised", "惊讶"],
  ["thinking", "思考"],
  ["sleepy", "困倦"],
  ["smug", "得意"],
];

export const EXPRESSION_DEFAULT_PALETTE: Record<string, string> = {
  hair: "#f2a7c3",
  eye: "#6ec8ff",
  skin: "#ffe6d8",
  outfit: "#3a3f5c",
  accent: "#ff7aa2",
};