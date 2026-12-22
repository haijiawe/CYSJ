// Agent 输入框 · 上下文占用估算、历史 token 缓存、占用条和明细弹层。
import { html } from "./shared.ts";
import { el } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import { globalModelName, roleProfile } from "./agent-models.ts";
import type { AgentModelInfo } from "./agent-shell.ts";
export const ATTACH_TOKEN_ESTIMATE = 240;
export function estimateTokens(text: string): number {
  if (!text) return 0;
  let cjk = 0;
  let other = 0;
  for (const ch of text) {
    if (/[\u3400-\u9fff\u3040-\u30ff\uac00-\ud7af]/.test(ch)) cjk += 1;
    else other += 1;
  }
  return cjk + Math.ceil(other / 4);
}

export function activeContextModel(): AgentModelInfo | null {
  const profile = roleProfile(state.role);
  const id = String(profile?.effective_model || profile?.model || globalModelName() || "");
  if (!id) return null;
  const exact = state.models.find((model) => model.id === id);
  if (exact) return exact;
  const tail = id.split("/").pop();
  return state.models.find((model) => model.id.split("/").pop() === tail) || null;
}

/** 对话历史的 token 估算按数组引用缓存；输入框每次击键不再重扫整段历史。 */
let historyTokenCache: { source: unknown; length: number; tokens: number } | null = null;
function conversationTokens(): number {
  const history = state.conversation;
  if (
    historyTokenCache
    && historyTokenCache.source === history
    && historyTokenCache.length === history.length
  ) {
    return historyTokenCache.tokens;
  }
  const tokens = estimateTokens(history.map((turn) => turn.content).join("\n"));
  historyTokenCache = { source: history, length: history.length, tokens };
  return tokens;
}

export function contextBudget(): { limit: number; used: number; roleLimit: number | null; info: AgentModelInfo | null; known: boolean } {
  const info = activeContextModel();
  const roleLimit = roleProfile(state.role)?.max_context ?? null;
  const native = Number(info?.context_length || info?.context_window || info?.max_input_tokens || 0);
  // 后端默认预算来自 config.max_context；模型窗口只是能力上限。
  const fallback = Number(state.serverMaxContext || 0);
  const known = Boolean((roleLimit && roleLimit > 0) || fallback > 0 || native > 0);
  const limit = roleLimit && roleLimit > 0 ? roleLimit : fallback > 0 ? fallback : native > 0 ? native : 128_000;
  const historyTokens = conversationTokens();
  const goalTokens = estimateTokens(el.goal.value);
  const readyCount = state.attachments.filter((item) => item.status === "ready").length;
  const used = historyTokens + goalTokens + readyCount * ATTACH_TOKEN_ESTIMATE;
  return { limit, used, roleLimit, info, known };
}

export function formatTokenCount(value: number): string {
  if (value >= 1000) return `${(value / 1000).toFixed(value >= 10_000 ? 0 : 1)}K`;
  return String(value);
}

export function renderContextMeter() {
  const fill = el.contextMeterFill;
  const label = el.contextMeterLabel;
  if (!fill || !label) return;
  const { limit, used, known } = contextBudget();
  const ratio = limit > 0 ? Math.min(1, used / limit) : 0;
  fill.style.width = `${Math.max(used > 0 ? 2 : 0, ratio * 100)}%`;
  el.contextMeterBtn.classList.toggle("is-warm", ratio >= 0.8);
  if (!known) {
    label.textContent = used > 0 ? `上下文 ${formatTokenCount(used)}` : "上下文 --";
    el.contextMeterBtn.setAttribute("title", "还在读模型和角色设置");
    return;
  }
  label.textContent = used > 0
    ? `上下文 ${formatTokenCount(used)} / ${formatTokenCount(limit)}`
    : `上下文窗口 ${formatTokenCount(limit)}`;
  el.contextMeterBtn.setAttribute(
    "title",
    `本轮大约占 ${Math.round(ratio * 100)}% 的上下文窗口；点开看明细`,
  );
}

export function renderContextPop() {
  const pop = el.contextPop;
  if (!pop) return;
  if (!state.contextPopOpen) {
    pop.hidden = true;
    return;
  }
  const budget = contextBudget();
  const historyTokens = conversationTokens();
  const goalTokens = estimateTokens(el.goal.value);
  const ready = state.attachments.filter((item) => item.status === "ready");
  const attachTokens = ready.length * ATTACH_TOKEN_ESTIMATE;
  const ratio = budget.limit > 0 ? Math.min(1, budget.used / budget.limit) : 0;
  pop.innerHTML = html`
    <div class="context-pop-head"><span>上下文估算</span><small>按字数折算，不是账单</small></div>
    <div class="context-pop-meter"><i style="width:${Math.max(ratio * 100, budget.used > 0 ? 2 : 0)}%"></i></div>
    <dl class="context-pop-rows">
      <div><dt>当前模型</dt><dd>${budget.info?.display_name || budget.info?.id || globalModelName() || "全局模型"}</dd></div>
      <div><dt>窗口上限</dt><dd>${formatTokenCount(budget.limit)}${budget.roleLimit ? " · 角色设置" : ""}</dd></div>
      <div><dt>历史 ${state.conversation.length} 条</dt><dd>约 ${formatTokenCount(historyTokens)}</dd></div>
      <div><dt>本轮目标</dt><dd>约 ${formatTokenCount(goalTokens)}</dd></div>
      <div><dt>附件 ${ready.length} 个</dt><dd>约 ${formatTokenCount(attachTokens)}</dd></div>
    </dl>
    <p class="context-pop-note">只算输入框和对话；系统提示、工具结果与记忆由后端按预算裁剪。</p>`;
  pop.hidden = false;
}

export function toggleContextPop(open?: boolean) {
  state.contextPopOpen = open ?? !state.contextPopOpen;
  el.contextMeterBtn.setAttribute("aria-expanded", state.contextPopOpen ? "true" : "false");
  renderContextPop();
}

