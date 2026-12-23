// 工作台 · 生成配置：今日用量徽标、明细弹层、上下文与消息 token 统计。
import { EVENTS } from "../events.ts";
import { escapeAttr, escapeHtml, html, getJSON, trustedHtml } from "./api.ts";
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import type { ChatMessage, ContextInfo, UsageSummary } from "./types.ts";
export async function loadUsage() {
  state.usage = await getJSON("api/usage").catch((err: unknown) => { console.warn("读取用量失败，保留现有数据", err); return state.usage; });
}

export function usageLabel() {
  const usage = state.usage;
  if (!usage?.summary) return "—";
  const total = Number(usage.summary.total_tokens || 0).toLocaleString();
  const requests = Number(usage.summary.requests || 0);
  if (!usage.daily_token_limit) return `${total} · ${requests} 次（未限额）`;
  return `${total} / ${Number(usage.daily_token_limit).toLocaleString()} · ${requests} 次`;
}

export function renderUsageChip() {
  const chip = $("#usageChip");
  if (!chip) return;
  const usage = state.usage;
  if (!usage?.summary) {
    chip.textContent = "Token —";
    chip.title = "今日 token 用量";
    return;
  }
  const summary = usage.summary;
  const total = Number(summary.total_tokens || 0).toLocaleString();
  const prompt = Number(summary.prompt_tokens || 0).toLocaleString();
  const completion = Number(summary.completion_tokens || 0).toLocaleString();
  const requests = Number(summary.requests || 0);
  const cached = Number(summary.cached_tokens || 0);
  chip.textContent = `Token ${total}`;
  chip.title = `本统计日 ${total} tokens · ${requests} 次（输入 ${prompt} / 输出 ${completion} / 缓存命中 ${cached.toLocaleString()}）；点击看明细`;
  if (!$("#usagePopover")?.hidden) renderUsageBody();
}

function usageNumber(value: unknown) {
  return Number(value || 0).toLocaleString("zh-CN");
}

function usageCacheLabel(cachedValue: unknown, promptValue: unknown) {
  const cached = Number(cachedValue || 0);
  const prompt = Number(promptValue || 0);
  if (cached <= 0) return "0";
  if (prompt <= 0) return usageNumber(cached);
  const percent = Math.min(100, Math.round((cached / prompt) * 100));
  const rate = percent > 0 ? `${percent}% 输入` : "低于 1% 输入";
  return `${usageNumber(cached)} · ${rate}`;
}

function usageDate(value: unknown) {
  const day = Number(value);
  if (!Number.isFinite(day) || day <= 0) return "—";
  const date = new Date(day * 86_400_000);
  return `${date.getUTCFullYear()}-${String(date.getUTCMonth() + 1).padStart(2, "0")}-${String(date.getUTCDate()).padStart(2, "0")}`;
}

function usageModelRows(summary: UsageSummary) {
  const models = (Object.entries(summary.by_model || {}) as Array<[string, UsageSummary]>).sort(
    (a, b) => Number(b[1].total_tokens || 0) - Number(a[1].total_tokens || 0),
  );
  if (!models.length) return '<div class="usage-row"><span>暂无模型记录</span><b>—</b></div>';
  return models.map(([name, item]) => `<div class="usage-model-row">
    <span title="${escapeAttr(name)}">${escapeHtml(name)}</span><b>${usageNumber(item.total_tokens)}</b>
    <small>${usageNumber(item.requests)} 次 · 输入 ${usageNumber(item.prompt_tokens)} · 输出 ${usageNumber(item.completion_tokens)} · 缓存 ${usageCacheLabel(item.cached_tokens, item.prompt_tokens)}</small>
  </div>`).join("");
}

function usageKindRows(summary: UsageSummary) {
  const labels: Record<string, string> = { chat: "单聊", group: "群聊", director: "导演", creator: "创作" };
  const order = ["chat", "group", "director", "creator"];
  const kinds = (Object.entries(summary.by_kind || {}) as Array<[string, UsageSummary]>).sort((a, b) => {
    const delta = Number(b[1].total_tokens || 0) - Number(a[1].total_tokens || 0);
    if (delta !== 0) return delta;
    const ai = order.indexOf(a[0]);
    const bi = order.indexOf(b[0]);
    return (ai < 0 ? order.length : ai) - (bi < 0 ? order.length : bi);
  });
  if (!kinds.length) return '<div class="usage-row"><span>暂无类型记录</span><b>—</b></div>';
  return kinds.map(([kind, item]) => `<div class="usage-model-row">
    <span>${escapeHtml(labels[kind] || kind)}</span><b>${usageNumber(item.total_tokens)}</b>
    <small>${usageNumber(item.requests)} 次 · 输入 ${usageNumber(item.prompt_tokens)} · 输出 ${usageNumber(item.completion_tokens)} · 缓存 ${usageCacheLabel(item.cached_tokens, item.prompt_tokens)}</small>
  </div>`).join("");
}

function usageContextRows(context: ContextInfo | null | undefined, emptyText = "当前单聊还没有上下文统计数据。") {
  if (!context) return `<div class="usage-note">${emptyText}</div>`;
  const stats = context.stats || {};
  const budget = Number(context.budget_tokens || state.globalSettings?.max_context || 0);
  return `
    <div class="usage-row"><span>已用 / 预算</span><b>${usageNumber(stats.total_tokens)} / ${usageNumber(budget)}</b></div>
    <div class="usage-row"><span>系统 / 记忆</span><b>${usageNumber(stats.system_tokens)} / ${usageNumber(stats.memory_tokens)}</b></div>
    <div class="usage-row"><span>世界书 / 历史</span><b>${usageNumber(stats.world_info_tokens)} / ${usageNumber(stats.history_tokens)}</b></div>`;
}

function usageSessionRows(messages: ChatMessage[] | undefined, emptyText = "当前单聊还没有带 token 记录的消息；从本版本开始统计，旧消息不补算。") {
  let prompt = 0;
  let completion = 0;
  let cached = 0;
  let counted = 0;
  for (const message of messages || []) {
    const usage = message.extra?.dimworld_usage;
    if (!usage) continue;
    prompt += Number(usage.prompt_tokens) || 0;
    completion += Number(usage.completion_tokens) || 0;
    cached += Number(usage.cached_tokens) || 0;
    counted += 1;
  }
  if (!counted) return `<div class="usage-note">${emptyText}</div>`;
  return `
    <div class="usage-row"><span>已记录消息</span><b>${usageNumber(counted)} 条</b></div>
    <div class="usage-row"><span>输入 / 输出</span><b>${usageNumber(prompt)} / ${usageNumber(completion)}</b></div>
    <div class="usage-row"><span>缓存命中</span><b>${usageCacheLabel(cached, prompt)}</b></div>
    <div class="usage-row"><span>合计</span><b>${usageNumber(prompt + completion)}</b></div>`;
}

export function renderUsageBody() {
  const body = $("#usagePopBody");
  if (!body) return;
  const usage = state.usage;
  if (!usage?.summary) {
    body.innerHTML = html`<div class="usage-note">还没有用量数据。</div>`;
    return;
  }
  const scrollTop = body.scrollTop;
  const summary = usage.summary;
  const total = Number(summary.total_tokens || 0);
  const requests = Number(summary.requests || 0);
  const limit = Number(usage.daily_token_limit || 0);
  const remaining = usage.remaining_tokens == null ? null : Number(usage.remaining_tokens);
  const dayIndex = usage.utc_day_index ?? summary.day_index;
  const limitRows = limit
    ? `<div class="usage-row"><span>每日限额</span><b>${usageNumber(limit)}</b></div>
       <div class="usage-row"><span>剩余额度</span><b>${remaining == null ? "—" : usageNumber(remaining)}</b></div>`
    : '<div class="usage-row"><span>每日限额</span><b>未设置（不限制）</b></div>';
  const group = state.groupSession;
  const groupSections = group
    ? `<div class="usage-section">
      <div class="usage-section-title"><span>当前群聊（后台）上下文</span><span>prompt 预算</span></div>
      ${usageContextRows(group.context, "当前群聊还没有上下文统计数据；打开群聊后会自动读取。")}
    </div>
    <div class="usage-section">
      <div class="usage-section-title"><span>当前群聊（后台）</span><span>${group.chatId ? `会话 ${escapeHtml(group.chatId)}` : "已记录"}</span></div>
      ${usageSessionRows(group.chat?.messages, "当前群聊还没有带 token 记录的消息；旧消息不补算。")}
    </div>`
    : "";
  body.innerHTML = html`
    <div class="usage-hero"><b>${usageNumber(total)}</b><small title="每日额度按 UTC 切日；本地重置时间按 UTC 换算">tokens · 统计日 ${usageDate(dayIndex)}（UTC）</small></div>
    <div class="usage-grid">
      <div><span>输入</span><b>${usageNumber(summary.prompt_tokens)}</b></div>
      <div><span>输出</span><b>${usageNumber(summary.completion_tokens)}</b></div>
      <div><span>请求</span><b>${usageNumber(requests)}</b></div>
    </div>
    ${trustedHtml(limitRows)}
    <div class="usage-row"><span>缓存命中</span><b>${usageCacheLabel(summary.cached_tokens, summary.prompt_tokens)}</b></div>
    <div class="usage-note">缓存命中是输入 token 中被上游缓存复用的部分，不额外计入总量；历史记录没有该字段时按 0 显示。</div>
    <div class="usage-section">
      <div class="usage-section-title"><span>按模型</span><span>按总量排序</span></div>
      ${trustedHtml(usageModelRows(summary))}
    </div>
    <div class="usage-section">
      <div class="usage-section-title"><span>按类型</span><span>按总量排序</span></div>
      ${trustedHtml(usageKindRows(summary))}
    </div>
    <div class="usage-section">
      <div class="usage-section-title"><span>当前单聊上下文</span><span>prompt 预算</span></div>
      ${trustedHtml(usageContextRows(state.context))}
    </div>
    <div class="usage-section">
      <div class="usage-section-title"><span>当前单聊</span><span>已记录</span></div>
      ${trustedHtml(usageSessionRows(state.chat?.messages))}
    </div>
    ${trustedHtml(groupSections)}`;
  body.scrollTop = scrollTop;
}

export function setUsagePopover(open: boolean) {
  const popover = $("#usagePopover");
  if (!popover) return;
  popover.hidden = !open;
  const chip = $("#usageChip");
  chip?.classList.toggle("open", !!open);
  chip?.setAttribute("aria-expanded", String(!!open));
  if (open) {
    const body = $("#usagePopBody");
    if (body) body.scrollTop = 0;
    renderUsageBody();
  }
}

let usageBound = false;

export function bindUsagePopover(onRefresh: () => void) {
  if (usageBound) return;
  usageBound = true;
  const chip = $("#usageChip");
  chip?.addEventListener("click", (event: MouseEvent) => {
    event.stopPropagation();
    setUsagePopover(Boolean($("#usagePopover")?.hidden ?? true));
  });
  chip?.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key !== "Enter" && event.key !== " ") return;
    event.preventDefault();
    event.stopPropagation();
    setUsagePopover(Boolean($("#usagePopover")?.hidden ?? true));
  });
  $("#usageClose")?.addEventListener("click", () => setUsagePopover(false));
  document.addEventListener("click", (event) => {
    const popover = $("#usagePopover");
    if (!popover || popover.hidden) return;
    if (!(event.target instanceof Element)) return;
    if (event.target.closest("#usagePopover") || event.target.closest("#usageChip")) return;
    setUsagePopover(false);
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape") setUsagePopover(false);
  });
  document.addEventListener(EVENTS.groupSession, () => {
    if (!$("#usagePopover")?.hidden) renderUsageBody();
  });
  document.addEventListener(EVENTS.usageRefresh, () => {
    onRefresh();
  });
}

