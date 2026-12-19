// 工作台 · 首次开演引导：三步入口与模型接入检查。
// 只负责首屏空态的结构与展示；动作由 actions.ts 接管，不在这里直接跳转业务。
import { clampText, escapeAttr, escapeHtml } from "./api.ts";
import { state } from "./state.ts";
import { openModal } from "./modal.ts";

type ModelTone = "loading" | "ready" | "error";

interface ModelStatusView {
  tone: ModelTone;
  title: string;
  detail: string;
  actions: string;
}

function currentModelLabel(): string {
  const current = state.modelCatalogCurrent || state.server?.model || state.globalSettings?.model || "";
  const entry = (state.modelCatalog || []).find((item) => item.id === current);
  return entry?.display_name || current || "已配置模型";
}

function humanizeModelError(raw: string): string {
  if (/\b401\b|unauthori[sz]ed|invalid api key/i.test(raw)) return "API Key 无效或未配置";
  if (/\b403\b|forbidden/i.test(raw)) return "没有访问模型的权限";
  if (/\b404\b|not found/i.test(raw)) return "网关地址或模型目录不可用";
  if (/timeout|timed out|abort/i.test(raw)) return "连接模型网关超时";
  if (/\b50[234]\b|network|failed to fetch/i.test(raw)) return "模型网关不可达";
  return clampText(raw.replace(/\s+/g, " "), 48);
}

function modelStatusView(): ModelStatusView {
  if (state.modelCatalogState === "ready") {
    const count = state.modelCatalog.length;
    return {
      tone: "ready",
      title: `模型已接入 · ${currentModelLabel()}`,
      detail: `网关返回 ${count} 个可用模型，可以开始生成与开聊。`,
      actions: '<button class="firstrun-link" type="button" data-action="empty-model-help">查看接入信息</button>',
    };
  }
  if (state.modelCatalogState === "error") {
    const reason = state.modelCatalogError ? `：${humanizeModelError(state.modelCatalogError)}` : "";
    return {
      tone: "error",
      title: "模型接入待检查",
      detail: `没有读到模型目录${reason}。生成前请先确认 API 配置。`,
      actions:
        '<button class="firstrun-btn" type="button" data-action="empty-model-recheck">重新检测</button>' +
        '<button class="firstrun-link" type="button" data-action="empty-model-help">接入方法</button>',
    };
  }
  return {
    tone: "loading",
    title: "正在检查模型接入…",
    detail: "读取模型目录中。",
    actions: "",
  };
}

function pathOneHtml(): string {
  if (state.character) {
    const name = state.character.name || "角色";
    const shortName = clampText(name, 8);
    return `<article class="firstrun-path firstrun-path-chat">
      <div class="firstrun-path-head"><span class="firstrun-step">01</span><h3>和角色开聊</h3></div>
      <p class="firstrun-desc">直接写一句动作或对白，或者让 ${escapeHtml(name)} 先开口。</p>
      <div class="firstrun-actions">
        <button class="firstrun-btn is-primary" type="button" data-action="empty-focus">写下第一句</button>
        <button class="firstrun-btn" type="button" data-action="empty-continue" title="${escapeAttr(`让 ${name} 先开口`)}">让 ${escapeHtml(shortName)} 先开口</button>
      </div>
    </article>`;
  }
  if (state.characters.length) {
    return `<article class="firstrun-path firstrun-path-chat">
      <div class="firstrun-path-head"><span class="firstrun-step">01</span><h3>和角色开聊</h3></div>
      <p class="firstrun-desc">从左侧角色表选一位，马上开始这段戏。也可以导入一张现成的角色卡。</p>
      <div class="firstrun-actions">
        <button class="firstrun-btn is-primary" type="button" data-action="empty-pick-character">选择角色</button>
        <button class="firstrun-btn" type="button" data-action="import-empty">导入角色卡</button>
      </div>
    </article>`;
  }
  return `<article class="firstrun-path firstrun-path-chat">
    <div class="firstrun-path-head"><span class="firstrun-step">01</span><h3>和角色开聊</h3></div>
    <p class="firstrun-desc">先导入一张角色卡，或让助手里的设定师现捏一个角色。</p>
    <div class="firstrun-actions">
      <button class="firstrun-btn is-primary" type="button" data-action="import-empty">导入角色卡</button>
      <button class="firstrun-btn" type="button" data-action="empty-creator-character">让助手创作角色</button>
    </div>
  </article>`;
}

/** 首屏空态：三步入口 + 模型接入状态。标题沿用调用方给出的当前上下文。 */
export function firstRunHtml(title: string): string {
  const model = modelStatusView();
  return `<div class="empty-state studio-empty-start studio-firstrun">
    <span class="firstrun-kicker">开演三步</span>
    <strong class="firstrun-title">${escapeHtml(title)}</strong>
    <p class="firstrun-lead">选一条你现在最想走的路。草稿会先给你确认，采用后才保存。</p>
    <section class="firstrun-model is-${model.tone}" role="status" aria-live="polite" aria-label="模型接入检查">
      <span class="firstrun-model-dot" aria-hidden="true"></span>
      <div class="firstrun-model-copy">
        <b>${escapeHtml(model.title)}</b>
        <span>${escapeHtml(model.detail)}</span>
      </div>
      ${model.actions ? `<div class="firstrun-model-actions">${model.actions}</div>` : ""}
    </section>
    <div class="firstrun-paths">
      ${pathOneHtml()}
      <article class="firstrun-path">
        <div class="firstrun-path-head"><span class="firstrun-step">02</span><h3>挑一个世界开演</h3></div>
        <p class="firstrun-desc">直接载入 8 个现成示例世界，或写一句题材，让助手里的设定师生成世界、角色与第一幕草稿。</p>
        <div class="firstrun-actions">
          <button class="firstrun-btn is-primary" type="button" data-action="empty-open-library">逛示例世界</button>
          <button class="firstrun-btn" type="button" data-action="empty-creator-ensemble">写一句题材</button>
        </div>
      </article>
      <article class="firstrun-path">
        <div class="firstrun-path-head"><span class="firstrun-step">03</span><h3>导入小说</h3></div>
        <p class="firstrun-desc">把 TXT / MD 小说拆成可开演的世界、角色与场景，先看草稿再采用。</p>
        <div class="firstrun-actions">
          <button class="firstrun-btn is-primary" type="button" data-action="empty-creator-novel">打开小说导入</button>
        </div>
      </article>
    </div>
    <p class="firstrun-foot">本地优先：角色、对话和记忆只保存在这台机器上。</p>
  </div>`;
}

/** 只读的模型接入说明，不伪装成“保存即可生效”的配置表单。 */
export function openModelHelp(): void {
  const model = state.server?.model || state.globalSettings?.model || "未设置";
  const base = state.server?.api_base || state.globalSettings?.api_base || "未设置";
  const provider = state.globalSettings?.provider || "未设置";
  const baseExample = base === "未设置" ? "http://127.0.0.1:3425/v1" : base;
  const modelExample = model === "未设置" ? "auto/hy4flash-free" : model;
  const providerExample = provider === "未设置" ? "custom" : provider;
  const body = `<div class="model-help">
    <p>当前配置：提供商 <code>${escapeHtml(provider)}</code> · 模型 <code>${escapeHtml(model)}</code> · 网关 <code>${escapeHtml(base)}</code>。</p>
    <ol>
      <li>在启动 <code>dimworld-cli</code> 前配置 <code>DIMWORLD_PROVIDER</code>、<code>DIMWORLD_API_BASE</code>、<code>DIMWORLD_API_KEY</code> 和 <code>DIMWORLD_MODEL</code>（也可以改用同名启动参数）。如果走本地或代理网关，把 <code>DIMWORLD_PROVIDER</code> 设为 <code>custom</code> 并填网关的 <code>/v1</code> 地址。</li>
      <li>设置后重启 <code>dimworld-cli</code>，回到首屏点「重新检测」。</li>
    </ol>
    <p>Windows PowerShell 示例（密钥换成你自己的）：</p>
    <pre class="model-help-code">$env:DIMWORLD_PROVIDER="${escapeHtml(providerExample)}"
$env:DIMWORLD_API_BASE="${escapeHtml(baseExample)}"
$env:DIMWORLD_API_KEY="&lt;你的密钥&gt;"
$env:DIMWORLD_MODEL="${escapeHtml(modelExample)}"</pre>
    <p class="model-help-note">如果使用自建或代理网关：确认它兼容 OpenAI 对话接口。部分网关不提供 <code>/v1/models</code>，目录检查会显示未通过，但只要模型名正确仍可继续聊天。</p>
    <p class="model-help-note">右侧 Agent 的「设置 → 模型服务商」只配置 Agent 与角色工作区模型，不会改动这里的全局聊天接入。</p>
  </div>`;
  openModal({ title: "模型接入检查", body, confirmText: "关闭" });
}