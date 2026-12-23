// 工作台输入区 · 场景、语言与文字表情菜单渲染。
import { html, trustedHtml } from "./api.ts";
import { state } from "./state.ts";
import { menuOption } from "./composer-controls-format.ts";
import { LANGUAGES, languageOf } from "./composer-controls-options.ts";
import {
  EXPRESSION_STYLES,
  TEXT_EXPRESSION_LIST,
  expressionStyleLabel,
  getExpressionStyle,
} from "./expressions.ts";

function worldSceneList() {
  const world = state.activeWorld || "__unbound";
  return (state.scenes || []).filter((scene) => (scene.worldId || "__unbound") === world);
}

export function renderSceneMenu() {
  const scenes = worldSceneList();
  const currentId = state.scene?.id || "";
  const items = scenes.length
    ? html`${scenes.map((scene) => {
      const multi = scene.mode === "group" || (scene.castIds || []).length > 1;
      const agentCount = (scene.castIds || []).length;
      const hint = `${multi ? "多人" : "单人"} · ${agentCount} 位角色${scene.subtitle ? ` · ${scene.subtitle}` : ""}`;
      return menuOption(
        trustedHtml(html`data-scene-id="${scene.id}"`),
        scene.title || scene.name || "未命名场景",
        hint,
        scene.id === currentId,
      );
    })}`
    : html`<p class="composer-menu-note">这个世界里还没有场景。先新建一个，或到左侧切换世界。</p>`;
  return html`
    <div class="composer-menu-head">切换场景</div>
    <p class="composer-menu-note">${scenes.length ? `当前世界共 ${scenes.length} 个场景；多人场景由每个角色独立接话，不是同一个模型扮演多人。` : "当前世界没有可选场景。"}</p>
    ${items}
    <div class="composer-menu-sep"></div>
    <button type="button" class="composer-menu-link" data-composer-action="new-scene">＋ 新建场景</button>`;
}

export function renderLanguageMenu() {
  const current = languageOf(state.composerLanguage);
  return html`
    <div class="composer-menu-head">回复语言</div>
    <p class="composer-menu-note">只影响后续生成的回复，不会翻译聊天记录。</p>
    ${LANGUAGES.map((language) =>
      menuOption(trustedHtml(html`data-composer-lang="${language.id}"`), language.label, language.hint, language.id === current.id),
    )}`;
}

export function renderExpressionMenu() {
  const style = getExpressionStyle();
  const styleLabel = expressionStyleLabel(style);
  return html`
    <div class="composer-menu-head">文字表情</div>
    <div class="composer-expression-styles" role="group" aria-label="表情风格">
      ${EXPRESSION_STYLES.map((item) => html`
        <button type="button" class="${item.id === style ? "on" : ""}" data-expression-style="${item.id}" aria-pressed="${item.id === style}" title="${item.note}">${item.label}</button>`)}
    </div>
    <p class="composer-menu-note">当前风格：${styleLabel}。点击插入输入框；角色回复也会在名字旁按情绪显示${styleLabel}。</p>
    <div class="composer-expression-grid">
      ${TEXT_EXPRESSION_LIST.map((item) => {
        const text = style === "emoji" ? item.emoji : item.kaomoji;
        return html`
        <div class="composer-expression-row">
          <span class="composer-expression-label">${item.label}</span>
          <button type="button" data-composer-insert="${text}" title="插入${styleLabel}">${text}</button>
        </div>`;
      })}
    </div>`;
}