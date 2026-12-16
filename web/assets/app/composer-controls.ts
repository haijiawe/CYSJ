// 工作台 · 输入区快捷控制
//
// 「叙事模式 / 单人场景 / 中文」三个入口以前只是装饰标签。这里把它们接成
// 真实菜单：模式与语言会写进生成请求的 author_note，场景菜单复用左侧场景
// 导航的 openScene，不另造一套状态。
import { $ } from "./dom.ts";
import { escapeAttr, escapeHtml, toast } from "./api.ts";
import { state } from "./state.ts";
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
    <button type="button" class="composer-menu-link" data-composer-action="preset">打开「预设与采样」调整文风</button>`;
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
  else menu.innerHTML = renderModeMenu();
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
  document.dispatchEvent(new CustomEvent("dimworld:composer-mode-changed", { detail: { mode: mode.id } }));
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
    const input = $("#composerInput");
    if (input instanceof HTMLTextAreaElement) {
      const start = input.selectionStart ?? input.value.length;
      const end = input.selectionEnd ?? start;
      input.value = input.value.slice(0, start) + insert + input.value.slice(end);
      const caret = start + insert.length;
      input.selectionStart = caret;
      input.selectionEnd = caret;
      input.focus();
      input.dispatchEvent(new Event("input", { bubbles: true }));
    }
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
    document.dispatchEvent(new CustomEvent("dimworld:switch-scene", {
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
    document.querySelector<HTMLElement>('.right-tabs .tab[data-tab="preset"]')?.click();
  }
}

export function initComposerControls() {
  if (bound) return;
  bound = true;
  const modeButton = $("#composerModeBtn");
  const sceneButton = $("#sceneModeChip");
  const languageButton = $("#composerLanguageBtn");
  const expressionButton = $("#textExpressionBtn");
  const menu = $("#composerMenu");
  if (!modeButton || !languageButton || !menu) return;
  loadComposerState();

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
  menu.addEventListener("click", handleMenuClick);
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
  for (const name of ["dimworld:chat-loaded", "dimworld:scene-changed", "dimworld:scene-chats-changed"]) {
    document.addEventListener(name, loadComposerState);
  }
}
