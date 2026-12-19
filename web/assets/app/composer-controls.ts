import { EVENTS } from "../events.ts";
// 工作台 · 输入区快捷控制
//
// 「叙事模式 / 单人场景 / 中文」三个入口以前只是装饰标签。这里把它们接成
// 真实菜单：模式与语言会写进生成请求的 author_note，场景菜单复用左侧场景
// 导航的 openScene，不另造一套状态。
import { $ } from "./dom.ts";
import { errorMessage, escapeAttr, escapeHtml, putJSON, toast } from "./api.ts";
import { state } from "./state.ts";
import { insertComposerText } from "./composer-input.ts";
import { loadModelCatalog } from "./models.ts";
import {
  EXPRESSION_STYLES,
  TEXT_EXPRESSION_LIST,
  expressionStyleLabel,
  getExpressionStyle,
  setExpressionStyle,
} from "./expressions.ts";

const STORE_PREFIX = "Dimworld.composer.";
interface ComposerOption {
  id: string;
  label: string;
  hint: string;
  disabled?: boolean;
}
interface LanguageOption extends ComposerOption {
  reply: string;
}

const MODES: ComposerOption[] = [
  { id: "narrative", label: "叙事模式", hint: "环境、动作、对白都写" },
  { id: "dialogue", label: "对话模式", hint: "只写台词和必要动作" },
  { id: "novel", label: "小说模式", hint: "场景页排版，结尾给可选行动" },
];
const PERSPECTIVES: ComposerOption[] = [
  { id: "first_person", label: "第一人称", hint: "玩家在场，只知道自己的感官" },
  { id: "third_limited", label: "第三人称有限", hint: "镜头跟随主角，不能穿墙、不全知" },
  {
    id: "third_omniscient",
    label: "第三人称全知",
    hint: "回放/小说化专用，实时场景不可用",
    disabled: true,
  },
];
const LANGUAGES: LanguageOption[] = [
  { id: "中文", label: "中文", hint: "默认", reply: "简体中文" },
  { id: "English", label: "English", hint: "英文回复", reply: "英文（English）" },
  { id: "日本語", label: "日本語", hint: "日文回复", reply: "日文（日本語）" },
  { id: "한국어", label: "한국어", hint: "韩文回复", reply: "韩文（한국어）" },
];

let bound = false;
let activeKind = "";
let activeButton: HTMLElement | null = null;
let modelScope: "all" | "single" = "all";
let modelSingleId = "";

function safeGet(key: string) {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function safeSet(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // 隐私模式/存储被禁用时，菜单仍可用，只是不跨刷新记忆。
  }
}

function scopeKey() {
  if (state.sceneMode === "group") {
    return `${STORE_PREFIX}group:${state.scene?.id || "default"}:${state.groupChatId || ""}`;
  }
  if (state.chatId) return `${STORE_PREFIX}chat:${state.chatId}`;
  if (state.scene?.id) return `${STORE_PREFIX}scene:${state.scene.id}`;
  return `${STORE_PREFIX}default`;
}

function modeOf(id: string) {
  return MODES.find((mode) => mode.id === id) || MODES[0];
}

function perspectiveOf(id: string) {
  return PERSPECTIVES.find((perspective) => perspective.id === id) || PERSPECTIVES[0];
}

function languageOf(id: string) {
  return LANGUAGES.find((language) => language.id === id) || LANGUAGES[0];
}

function syncLabels() {
  const mode = modeOf(state.composerMode);
  const perspective = perspectiveOf(state.composerPerspective);
  const language = languageOf(state.composerLanguage);
  const modeLabel = $("#composerModeLabel");
  const languageLabel = $("#composerLanguageLabel");
  const modeButton = $("#composerModeBtn");
  const languageButton = $("#composerLanguageBtn");
  if (modeLabel) modeLabel.textContent = mode.label;
  if (languageLabel) languageLabel.textContent = language.label;
  if (modeButton) modeButton.title = `当前：${mode.label} · ${perspective.label}。点击切换`;
  if (languageButton) languageButton.title = `当前回复语言：${language.label}。点击切换`;
}

function loadComposerState() {
  const mode = safeGet(`${scopeKey()}:mode`);
  // 群场景的视角以聊天 header 为准；换设备打开同一场时不会被本地默认值覆盖。
  const headerPerspective =
    state.sceneMode === "group"
      ? state.groupChat?.header?.chat_metadata?.dimworld_perspective
      : null;
  const perspective = headerPerspective || safeGet(`${scopeKey()}:perspective`) || "";
  // 全知只用于回放/小说化；旧 header 或本地缓存里的全知，实时场景按
  // 第三人称有限打开，避免用户选中一个后端会拒绝的值。
  const livePerspective = perspective === "third_omniscient" ? "third_limited" : perspective;
  const language = safeGet(`${scopeKey()}:language`);
  state.composerMode = mode === "dialogue" ? "dialogue" : mode === "novel" ? "novel" : "narrative";
  state.composerPerspective = PERSPECTIVES.some((item) => item.id === livePerspective && !item.disabled)
    ? livePerspective
    : "first_person";
  state.composerLanguage = language && LANGUAGES.some((item) => item.id === language) ? language : "中文";
  if (headerPerspective && headerPerspective !== state.composerPerspective) {
    saveComposerState("perspective", state.composerPerspective);
  }
  syncLabels();
}

function saveComposerState(kind: string, value: string) {
  safeSet(`${scopeKey()}:${kind}`, value);
}

/**
 * 生成请求附带的输出约束。只有偏离默认「叙事 + 中文」时才追加，避免每轮
 * 都重复一段默认提示词。
 */
export function composerInstruction() {
  const parts = [];
  if (state.composerMode === "novel") {
    parts.push([
      "【输出模式·互动小说】",
      "这一回合要像小说正文，不像聊天回复。只写当前角色能看见、听见、做到的事；不要替玩家行动，不要写玩家的内心，不要解释你在写作。",
      "每段只做一件事，段首用标记，正文自然：",
      "【场景】环境、光线、声音、气味",
      "【动作】具体动作或身体反应，至少一个能被看见的细节",
      "【对白】角色名：「台词」",
      "【内心】只写当前角色自己知道、且不会直接被玩家听见的念头，少量使用",
      "角色可以沉默、转身、拒绝回答、谈条件；不要每段都笑，不要用“微微一笑”“眼中闪过”这类通用动作。",
      "正文结束后另起一行，严格给三个可执行行动，每行一个：",
      "【选项】具体动作或对白",
      "【选项】具体动作或对白",
      "【选项】具体动作或对白",
    ].join("\n"));
  } else if (state.composerMode === "dialogue") {
    parts.push("【输出模式】对话模式：只写角色台词和必要动作，不写环境描写、旁白和内心独白。");
  }
  const language = languageOf(state.composerLanguage);
  if (language.id !== "中文") {
    parts.push(`【输出语言】请用${language.reply}回复。`);
  }
  return parts.join("\n");
}

/** 当前场景镜头层；/scene 与 /narrate 都按这个值走。 */
export function composerPerspective() {
  return perspectiveOf(state.composerPerspective).id;
}

function menuOption(attributes: string, label: string, hint: string, checked: boolean, disabled = false) {
  return `<button type="button" class="composer-menu-item" role="menuitemradio" aria-checked="${checked ? "true" : "false"}" aria-disabled="${disabled ? "true" : "false"}" ${disabled ? "disabled" : ""} ${attributes}>
    <span><b>${escapeHtml(label)}</b>${hint ? `<small>${escapeHtml(hint)}</small>` : ""}</span>
    <span class="check" aria-hidden="true">✓</span>
  </button>`;
}

function sceneCastIds(): string[] {
  const cast = (state.scene?.castIds || []).filter(Boolean);
  if (cast.length) return cast;
  return state.character?.id ? [state.character.id] : [];
}

function actorForCast(id: string) {
  return (state.actors || []).find((actor) => actor.id === id) || (state.actor?.id === id ? state.actor : null);
}

function shortModelLabel(id: string) {
  const text = String(id || "").trim();
  if (!text) return "";
  const parts = text.split("/");
  return parts[parts.length - 1] || text;
}

function formatModelContext(entry: { context_length?: number | null; context_window?: number | null; max_input_tokens?: number | null }) {
  const value = Number(entry.context_length || entry.context_window || entry.max_input_tokens || 0);
  if (!Number.isFinite(value) || value <= 0) return "";
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(value % 1_000_000 === 0 ? 0 : 1)}M`;
  return `${Math.round(value / 1_000)}K`;
}

const MIXED_MODEL_VALUE = "__mixed__";

function sceneChatModelListHtml(selected: string) {
  const models = Array.isArray(state.modelCatalog) ? state.modelCatalog : [];
  const globalName = shortModelLabel(state.server?.model || state.modelCatalogCurrent || "");
  const item = (value: string, title: string, sub: string, active: boolean) => {
    const search = `${title} ${sub} ${value}`.toLowerCase();
    return `<button type="button" class="composer-menu-item scene-chat-model-item" role="option" aria-selected="${active ? "true" : "false"}" data-composer-model="${escapeAttr(value)}" data-model-search="${escapeAttr(search)}">
      <span><b>${escapeHtml(title)}</b>${sub ? `<small>${escapeHtml(sub)}</small>` : ""}</span>
      <span class="check" aria-hidden="true">✓</span>
    </button>`;
  };
  const buttons: string[] = [
    item("", `跟随全局${globalName ? ` · ${globalName}` : ""}`, "使用服务器默认模型", !selected),
  ];
  const seen = new Set<string>(["", selected]);
  for (const entry of models) {
    const id = String(entry?.id || "").trim();
    if (!id || seen.has(id)) continue;
    seen.add(id);
    const name = entry.display_name && entry.display_name !== id ? String(entry.display_name) : shortModelLabel(id);
    const ctx = formatModelContext(entry);
    buttons.push(item(id, name, `${id}${ctx ? ` · ${ctx}` : ""}`, id === selected));
  }
  if (selected && !models.some((entry) => entry.id === selected)) {
    buttons.push(item(selected, shortModelLabel(selected), `${selected}（当前配置）`, true));
  }
  return buttons.join("");
}

function sceneChatModelValue() {
  const ids = sceneCastIds();
  if (!ids.length) return "";
  const models = ids.map((id) => String(actorForCast(id)?.model || "").trim());
  return models.every((model) => model === models[0]) ? models[0] : MIXED_MODEL_VALUE;
}

function sceneModelMenuHtml() {
  const ids = sceneCastIds();
  if (!ids.length) {
    return `
      <div class="composer-menu-head">对话模型</div>
      <p class="composer-menu-note">先选择一个场景或角色，再选择模型。</p>`;
  }
  if (!ids.includes(modelSingleId)) {
    modelSingleId = state.character?.id && ids.includes(state.character.id) ? state.character.id : ids[0];
  }
  const allValue = sceneChatModelValue();
  const singleActor = actorForCast(modelSingleId);
  const singleValue = String(singleActor?.model || "").trim();
  const selected = modelScope === "single" ? singleValue : (allValue === MIXED_MODEL_VALUE ? "" : allValue);
  const mixed = modelScope === "all" && allValue === MIXED_MODEL_VALUE;
  const names = new Map((state.characters || []).map((card) => [card.id, card.name || card.id]));
  const note = state.modelCatalog?.length
    ? modelScope === "single"
      ? `只修改选中的这一个角色，不影响其他角色。`
      : `应用到当前场景的 ${ids.length} 个角色；只改本场，不影响其他场景和其他角色。`
    : "上游模型目录暂时为空，正在尝试重新读取；也可以先跟随全局。";
  const scopeToggle = `<div class="scene-model-scope" role="tablist" aria-label="模型应用范围">
    <button type="button" class="scene-model-scope-btn${modelScope === "all" ? " is-on" : ""}" role="tab" aria-selected="${modelScope === "all" ? "true" : "false"}" data-composer-model-scope="all">全场角色</button>
    <button type="button" class="scene-model-scope-btn${modelScope === "single" ? " is-on" : ""}" role="tab" aria-selected="${modelScope === "single" ? "true" : "false"}" data-composer-model-scope="single">单个角色</button>
  </div>`;
  const roleSelect = modelScope === "single"
    ? `<select id="sceneModelRole" class="scene-model-role-select" aria-label="选择角色">${ids.map((id) => {
      const name = actorForCast(id)?.display_name || names.get(id) || id;
      return `<option value="${escapeAttr(id)}"${id === modelSingleId ? " selected" : ""}>${escapeHtml(name)}</option>`;
    }).join("")}</select>`
    : "";
  return `
    <div class="composer-menu-head">对话模型</div>
    ${scopeToggle}
    ${roleSelect}
    <p class="composer-menu-note">${note}</p>
    ${mixed ? '<p class="composer-menu-note scene-model-mixed">当前角色模型不一致，选择后将统一。</p>' : ""}
    <input type="search" class="scene-model-search" id="sceneModelSearch" placeholder="搜索模型…" aria-label="搜索模型" autocomplete="off">
    <div class="scene-chat-model-list" role="listbox" aria-label="对话模型">${sceneChatModelListHtml(selected)}</div>`;
}

export function syncSceneModelLabel() {
  const btn = $("#sceneModelBtn");
  const label = $("#sceneModelLabel");
  if (!btn || !label) return;
  const ids = sceneCastIds();
  const value = ids.length ? sceneChatModelValue() : "";
  let text = "模型";
  if (!ids.length) {
    text = "模型 · 未选场景";
  } else if (value === MIXED_MODEL_VALUE) {
    text = "模型 · 多模型";
  } else {
    text = `模型 · ${value ? shortModelLabel(value) : "跟随全局"}`;
  }
  label.textContent = text;
  btn.title = "为当前对话选择模型";
}

async function saveSceneChatModel(value: string) {
  const ids = sceneCastIds();
  if (!ids.length) return;
  const model = value === MIXED_MODEL_VALUE ? "" : String(value || "").trim();
  const names = new Map((state.characters || []).map((card) => [card.id, card.name || card.id]));
  try {
    const savedActors = await Promise.all(ids.map(async (actorId) => {
      const existing = actorForCast(actorId);
      const payload = {
        ...(existing || {}),
        id: actorId,
        kind: existing?.kind || "character",
        display_name: existing?.display_name || names.get(actorId) || actorId,
        model: model || null,
      };
      const saved = await putJSON(`api/actors/${encodeURIComponent(actorId)}`, payload);
      const index = (state.actors || []).findIndex((actor) => actor.id === actorId);
      if (index >= 0) state.actors[index] = saved;
      else state.actors = [...(state.actors || []), saved];
      if (state.actor?.id === actorId) state.actor = saved;
      return saved;
    }));
    syncSceneModelLabel();
    const menu = $("#composerMenu");
    if (menu && activeKind === "model") {
      menu.innerHTML = sceneModelMenuHtml();
      positionMenu();
    }
    if (state.character?.id && ids.includes(state.character.id)) {
      const { renderCharacterInspector } = await import("./inspector.ts");
      renderCharacterInspector();
    }
    toast(model ? `已为当前对话选择模型：${shortModelLabel(model)}` : "已恢复跟随全局模型");
    void savedActors;
  } catch (err: unknown) {
    toast(`保存对话模型失败：${errorMessage(err)}`, true);
    const menu = $("#composerMenu");
    if (menu && activeKind === "model") {
      menu.innerHTML = sceneModelMenuHtml();
      positionMenu();
    }
  }
}

async function saveSceneActorModel(actorId: string, value: string) {
  if (!actorId) return;
  const model = value === MIXED_MODEL_VALUE ? "" : String(value || "").trim();
  const existing = actorForCast(actorId);
  const names = new Map((state.characters || []).map((card) => [card.id, card.name || card.id]));
  try {
    const saved = await putJSON(`api/actors/${encodeURIComponent(actorId)}`, {
      ...(existing || {}),
      id: actorId,
      kind: existing?.kind || "character",
      display_name: existing?.display_name || names.get(actorId) || actorId,
      model: model || null,
    });
    const index = (state.actors || []).findIndex((actor) => actor.id === actorId);
    if (index >= 0) state.actors[index] = saved;
    else state.actors = [...(state.actors || []), saved];
    if (state.actor?.id === actorId) state.actor = saved;
    syncSceneModelLabel();
    const menu = $("#composerMenu");
    if (menu && activeKind === "model" && !menu.hidden) {
      menu.innerHTML = sceneModelMenuHtml();
      positionMenu();
    }
    if (state.character?.id === actorId) {
      const { renderCharacterInspector } = await import("./inspector.ts");
      renderCharacterInspector();
    }
    toast(`${saved.display_name || actorId}：${model ? `已选择 ${shortModelLabel(model)}` : "已恢复跟随全局"}`);
  } catch (err: unknown) {
    toast(`保存角色模型失败：${errorMessage(err)}`, true);
  }
}

function renderModelMenuInPlace() {
  const menu = $("#composerMenu");
  if (!menu || activeKind !== "model" || menu.hidden) return;
  menu.innerHTML = sceneModelMenuHtml();
  positionMenu();
}

function worldSceneList() {
  const world = state.activeWorld || "__unbound";
  return (state.scenes || []).filter((scene) => (scene.worldId || "__unbound") === world);
}

function renderModeMenu() {
  const current = modeOf(state.composerMode);
  const currentPerspective = perspectiveOf(state.composerPerspective);
  return `
    <div class="composer-menu-head">叙事模式</div>
    <p class="composer-menu-note">控制角色回复的写法，只影响后续生成，不改写已有消息。</p>
    ${MODES.map((mode) =>
      menuOption(`data-composer-mode="${escapeAttr(mode.id)}"`, mode.label, mode.hint, mode.id === current.id),
    ).join("")}
    <div class="composer-menu-sep"></div>
    <div class="composer-menu-head">场景视角</div>
    <p class="composer-menu-note">角色始终是自己的第一人称，只知道自己看见、听见和记得的事；这里控制旁白镜头能知道多少。全知只用于回放/小说化，不进入实时场景。</p>
    ${PERSPECTIVES.map((perspective) =>
      menuOption(
        `data-composer-perspective="${escapeAttr(perspective.id)}"`,
        perspective.label,
        perspective.hint,
        perspective.id === currentPerspective.id,
        Boolean(perspective.disabled),
      ),
    ).join("")}
    <div class="composer-menu-sep"></div>
    <button type="button" class="composer-menu-link" data-composer-action="preset">打开「生成配置」调整模型与文风</button>`;
}

function renderSceneMenu() {
  const scenes = worldSceneList();
  const currentId = state.scene?.id || "";
  const items = scenes.length
    ? scenes.map((scene) => {
      const multi = scene.mode === "group" || (scene.castIds || []).length > 1;
      const agentCount = (scene.castIds || []).length;
      const hint = `${multi ? "多人" : "单人"} · ${agentCount} 个 Agent${scene.subtitle ? ` · ${scene.subtitle}` : ""}`;
      return menuOption(
        `data-scene-id="${escapeAttr(scene.id)}"`,
        scene.title || scene.name || "未命名场景",
        hint,
        scene.id === currentId,
      );
    }).join("")
    : '<p class="composer-menu-note">这个世界里还没有场景。先新建一个，或到左侧切换世界。</p>';
  return `
    <div class="composer-menu-head">切换场景</div>
    <p class="composer-menu-note">${scenes.length ? `当前世界共 ${scenes.length} 个场景；多人场景由每个角色独立接话，不是同一个模型扮演多人。` : "当前世界没有可选场景。"}</p>
    ${items}
    <div class="composer-menu-sep"></div>
    <button type="button" class="composer-menu-link" data-composer-action="new-scene">＋ 新建场景</button>`;
}

function renderLanguageMenu() {
  const current = languageOf(state.composerLanguage);
  return `
    <div class="composer-menu-head">回复语言</div>
    <p class="composer-menu-note">只影响后续生成的回复，不会翻译聊天记录。</p>
    ${LANGUAGES.map((language) =>
      menuOption(`data-composer-lang="${escapeAttr(language.id)}"`, language.label, language.hint, language.id === current.id),
    ).join("")}`;
}

function renderExpressionMenu() {
  const style = getExpressionStyle();
  const styleLabel = expressionStyleLabel(style);
  return `
    <div class="composer-menu-head">文字表情</div>
    <div class="composer-expression-styles" role="group" aria-label="表情风格">
      ${EXPRESSION_STYLES.map((item) => `
        <button type="button" class="${item.id === style ? "on" : ""}" data-expression-style="${escapeAttr(item.id)}" aria-pressed="${item.id === style}" title="${escapeAttr(item.note)}">${escapeHtml(item.label)}</button>`).join("")}
    </div>
    <p class="composer-menu-note">当前风格：${escapeHtml(styleLabel)}。点击插入输入框；角色回复也会在名字旁按情绪显示${escapeHtml(styleLabel)}。</p>
    <div class="composer-expression-grid">
      ${TEXT_EXPRESSION_LIST.map((item) => {
        const text = style === "emoji" ? item.emoji : item.kaomoji;
        return `
        <div class="composer-expression-row">
          <span class="composer-expression-label">${escapeHtml(item.label)}</span>
          <button type="button" data-composer-insert="${escapeAttr(text)}" title="插入${escapeAttr(styleLabel)}">${escapeHtml(text)}</button>
        </div>`;
      }).join("")}
    </div>`;
}

function positionMenu() {
  const menu = $("#composerMenu");
  if (!menu || !activeButton) return;
  const rect = activeButton.getBoundingClientRect();
  const width = menu.offsetWidth;
  const height = menu.offsetHeight;
  const margin = 12;
  const left = Math.max(margin, Math.min(rect.left, window.innerWidth - width - margin));
  let top = rect.bottom + 8;
  if (top + height > window.innerHeight - margin) {
    top = Math.max(margin, rect.top - height - 8);
  }
  if (top + height > window.innerHeight - margin) top = margin;
  menu.style.left = `${Math.round(left)}px`;
  menu.style.top = `${Math.round(top)}px`;
}

function closeMenu() {
  const menu = $("#composerMenu");
  if (menu) {
    menu.hidden = true;
    menu.innerHTML = "";
  }
  if (activeButton) activeButton.setAttribute("aria-expanded", "false");
  activeKind = "";
  activeButton = null;
}

function openMenu(kind: string, button: HTMLElement) {
  const menu = $("#composerMenu");
  if (!menu || !button) return;
  if (!menu.hidden && activeKind === kind && activeButton === button) {
    closeMenu();
    return;
  }
  if (activeButton) activeButton.setAttribute("aria-expanded", "false");
  activeKind = kind;
  activeButton = button;
  if (kind === "scene") menu.innerHTML = renderSceneMenu();
  else if (kind === "language") menu.innerHTML = renderLanguageMenu();
  else if (kind === "expression") menu.innerHTML = renderExpressionMenu();
  else if (kind === "model") {
    syncSceneModelLabel();
    menu.innerHTML = sceneModelMenuHtml();
    if (!state.modelCatalog?.length) {
      void loadModelCatalog().then(() => {
        if (activeKind === "model" && !menu.hidden) {
          menu.innerHTML = sceneModelMenuHtml();
          positionMenu();
          syncSceneModelLabel();
        }
      });
    }
  } else menu.innerHTML = renderModeMenu();
  menu.hidden = false;
  menu.style.visibility = "hidden";
  button.setAttribute("aria-expanded", "true");
  positionMenu();
  menu.style.visibility = "";
}

export function setComposerMode(modeId: string) {
  const mode = modeOf(modeId);
  state.composerMode = mode.id === "dialogue" ? "dialogue" : mode.id === "novel" ? "novel" : "narrative";
  saveComposerState("mode", mode.id);
  syncLabels();
  closeMenu();
  document.dispatchEvent(new CustomEvent(EVENTS.composerModeChanged, { detail: { mode: mode.id } }));
  toast(`已切换到${mode.label}`);
}

function setLanguage(languageId: string) {
  const language = languageOf(languageId);
  state.composerLanguage = language.id;
  saveComposerState("language", language.id);
  syncLabels();
  closeMenu();
  toast(language.id === "中文" ? "已恢复中文回复" : `回复语言已切到${language.label}`);
}

function setPerspective(perspectiveId: string) {
  const perspective = perspectiveOf(perspectiveId);
  if (perspective.disabled) {
    toast("全知视角只用于回放/小说化，实时场景请用第一人称或第三人称有限");
    return;
  }
  state.composerPerspective = perspective.id;
  saveComposerState("perspective", perspective.id);
  syncLabels();
  closeMenu();
  toast(`场景视角已切到${perspective.label}`);
}

function handleMenuClick(event: MouseEvent) {
  if (!(event.target instanceof Element)) return;
  const target = event.target.closest("button");
  if (!target) return;
  if (target.dataset.composerModelScope) {
    const next = target.dataset.composerModelScope === "single" ? "single" : "all";
    if (modelScope !== next) {
      modelScope = next;
      renderModelMenuInPlace();
    }
    return;
  }
  if (target.dataset.composerModel !== undefined) {
    const value = target.dataset.composerModel || "";
    if (modelScope === "single") {
      const actorId = modelSingleId || sceneCastIds()[0] || "";
      void saveSceneActorModel(actorId, value);
      return;
    }
    closeMenu();
    void saveSceneChatModel(value);
    return;
  }
  if (target.dataset.expressionStyle) {
    if (target.dataset.expressionStyle === "emoji" || target.dataset.expressionStyle === "kaomoji") {
      setExpressionStyle(target.dataset.expressionStyle);
      const menu = $("#composerMenu");
      if (menu && activeKind === "expression") {
        menu.innerHTML = renderExpressionMenu();
        positionMenu();
      }
    }
    return;
  }
  const insert = target.dataset.composerInsert;
  if (insert !== undefined) {
    insertComposerText(insert);
    closeMenu();
    return;
  }
  if (target.dataset.composerMode) {
    setComposerMode(target.dataset.composerMode);
    return;
  }
  if (target.dataset.composerPerspective) {
    setPerspective(target.dataset.composerPerspective);
    return;
  }
  if (target.dataset.composerLang) {
    setLanguage(target.dataset.composerLang);
    return;
  }
  if (target.dataset.sceneId) {
    closeMenu();
    document.dispatchEvent(new CustomEvent(EVENTS.switchScene, {
      detail: { id: target.dataset.sceneId },
    }));
    return;
  }
  if (target.dataset.composerAction === "new-scene") {
    closeMenu();
    $("#newSceneBtn")?.click();
    return;
  }
  if (target.dataset.composerAction === "preset") {
    closeMenu();
    document.querySelector<HTMLElement>('.right-subnav [data-tab="preset"]')?.click();
  }
}

export function initComposerControls() {
  if (bound) return;
  bound = true;
  const modeButton = $("#composerModeBtn");
  const sceneButton = $("#sceneModeChip");
  const languageButton = $("#composerLanguageBtn");
  const expressionButton = $("#textExpressionBtn");
  const modelButton = $("#sceneModelBtn");
  const menu = $("#composerMenu");
  if (!modeButton || !languageButton || !menu) return;
  loadComposerState();
  syncSceneModelLabel();

  modeButton.addEventListener("click", (event: MouseEvent) => {
    event.stopPropagation();
    openMenu("mode", modeButton as HTMLElement);
  });
  sceneButton?.addEventListener("click", (event: MouseEvent) => {
    event.stopPropagation();
    openMenu("scene", sceneButton as HTMLElement);
  });
  languageButton.addEventListener("click", (event: MouseEvent) => {
    event.stopPropagation();
    openMenu("language", languageButton as HTMLElement);
  });
  expressionButton?.addEventListener("click", (event: MouseEvent) => {
    event.stopPropagation();
    openMenu("expression", expressionButton as HTMLElement);
  });
  modelButton?.addEventListener("click", (event: MouseEvent) => {
    event.stopPropagation();
    openMenu("model", modelButton as HTMLElement);
  });
  menu.addEventListener("click", handleMenuClick);
  menu.addEventListener("input", (event: Event) => {
    const target = event.target;
    if (!(target instanceof HTMLInputElement) || target.id !== "sceneModelSearch") return;
    const query = target.value.trim().toLowerCase();
    const items = menu.querySelectorAll<HTMLElement>(".scene-chat-model-item");
    for (const item of items) {
      const hit = !query || String(item.dataset.modelSearch || "").includes(query);
      item.hidden = !hit;
    }
  });
  menu.addEventListener("change", (event: Event) => {
    const target = event.target;
    if (!(target instanceof HTMLSelectElement) || target.id !== "sceneModelRole") return;
    modelSingleId = target.value || modelSingleId;
    renderModelMenuInPlace();
  });
  document.addEventListener("pointerdown", (event: PointerEvent) => {
    if (menu.hidden) return;
    if (!(event.target instanceof Element)) return;
    if (menu.contains(event.target) || event.target.closest(".mode-button, #textExpressionBtn")) return;
    closeMenu();
  });
  document.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Escape" && !menu.hidden) closeMenu();
  });
  window.addEventListener("resize", closeMenu);
  for (const name of [EVENTS.chatLoaded, EVENTS.sceneChanged, EVENTS.sceneChatsChanged]) {
    document.addEventListener(name, () => {
      loadComposerState();
      syncSceneModelLabel();
    });
  }
}
