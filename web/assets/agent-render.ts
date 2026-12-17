import { assetUrl, deleteJSON, errorMessage, escapeHtml, getJSON, postJSON, toast } from "./shared.ts";
import { historyGoalLabel } from "./agent-history-label.ts";
import { el } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import { formatTime, pretty, shortId, statusClass, statusLabel } from "./agent-text.ts";
import { imageRefsFromObservation, imageRefsFromText, resolveImageSrc, stripImageTokens } from "./agent-media.ts";
import type { AgentAction, AgentApproval, AgentRun, AgentStep, AgentTool } from "./agent-types.ts";
import type { PermissionSnapshot } from "./agent-composer.ts";
import { askConfirm } from "./dialog-overlay.ts";

// 这几个动作由 agent.ts 在 init() 里注入：渲染模块不该反向依赖主模块。
export const renderHooks = {
  clearStreamPreview: () => {},
  setThreadForRun: (_goal: string) => {},
  setComposerText: (_text: string) => {},
  setStreamingUi: (_streaming: boolean) => {},
  setBrowserDock: (_open: boolean) => {},
  toolAllowedByPermissions: (_tool: AgentTool, _permissions?: PermissionSnapshot) => true,
  updatePermissionSummary: () => {},
  setPageStatus: (_text: string, _mode?: string) => {},
  applyRunLimits: (_run: AgentRun) => {},
  seedConversationFromRun: (_run: AgentRun) => {},
  recallProtocol: (_runId: string) => "",
  toggleSidebar: (_open: boolean) => {},
};
// Agent 轨迹渲染：思考过程、步骤、审批卡、历史列表与工具目录。

const TRACE_FOLD_THRESHOLD = 40;
const TRACE_RECENT_STEPS = 30;
const TRACE_LAZY_FOLD_THRESHOLD = 120;
let traceMetaSig = "";
let traceScrollFrame = 0;

function syncTraceMeta(run: AgentRun) {
  const html = traceMetaHtml(run);
  if (html === traceMetaSig) return;
  traceMetaSig = html;
  el.traceMeta.innerHTML = html;
}

function scheduleTraceScroll() {
  if (traceScrollFrame) return;
  traceScrollFrame = requestAnimationFrame(() => {
    traceScrollFrame = 0;
    if (!el.agentThread) return;
    // 用即时滚动替代每一步都起 smooth 动画，连续追加步骤时不再排队卡顿。
    el.agentThread.scrollTop = el.agentThread.scrollHeight;
  });
}

function traceListHtml(steps: AgentStep[]) {
  if (steps.length <= TRACE_FOLD_THRESHOLD) return steps.map(stepHtml).join("");
  const foldCount = steps.length - TRACE_RECENT_STEPS;
  const lazy = foldCount > TRACE_LAZY_FOLD_THRESHOLD;
  const folded = lazy ? "" : steps.slice(0, foldCount).map(stepHtml).join("");
  const recent = steps.slice(foldCount).map(stepHtml).join("");
  return (
    `<li class="trace-step trace-fold"><details class="trace-fold-box"${lazy ? ` data-fold-count="${foldCount}"` : ""}>`
    + `<summary>更早的 ${foldCount} 步（已折叠，点开查看）</summary>`
    + `<ol class="trace-fold-list">${folded}</ol>`
    + `</details></li>${recent}`
  );
}

/// 超长轨迹的折叠区只保留壳，用户展开时才生成旧步骤 DOM，避免一次性堆几百个节点。
function hydrateFoldedSteps(event: Event) {
  const details = event.target;
  if (!(details instanceof HTMLDetailsElement) || !details.open) return;
  const count = Number(details.dataset.foldCount || 0);
  if (!count) return;
  const list = details.querySelector<HTMLOListElement>(".trace-fold-list");
  if (!list || list.childElementCount) return;
  const steps = state.run?.steps || [];
  list.innerHTML = steps.slice(0, count).map(stepHtml).join("");
  delete details.dataset.foldCount;
}

function bindTraceFoldHydration() {
  if (!el.traceList || el.traceList.dataset.foldBound) return;
  el.traceList.dataset.foldBound = "1";
  el.traceList.addEventListener("toggle", hydrateFoldedSteps, true);
}

export function resetTrace(goal: string) {
  // 新的一轮才清掉上一轮的插话气泡：运行结束重绘时它们要留在对话里。
  el.agentThread?.querySelectorAll(".thread-steer").forEach((node) => node.remove());
  state.run = {
    id: "",
    goal,
    status: "running",
    answer: null,
    steps: [],
    usage: { prompt_tokens: 0, completion_tokens: 0, cached_tokens: 0 },
    tool_calls: 0,
    error: null,
    started_at_ms: Date.now(),
    finished_at_ms: 0,
  };
  state.browserToolActive = false;
  state.pendingApprovals.clear();
  state.approvalErrors.clear();
  state.runId = null;
  traceMetaSig = "";
  if (traceScrollFrame) {
    cancelAnimationFrame(traceScrollFrame);
    traceScrollFrame = 0;
  }
  el.traceList.innerHTML = "";
  renderHooks.clearStreamPreview();
  el.traceEmpty.hidden = true;
  el.traceTitle.textContent = goal;
  el.traceSub.textContent = "正在连接运行层…";
  el.traceSub.hidden = false;
  el.traceMeta.hidden = true;
  renderHooks.setThreadForRun(goal);
  renderHooks.setComposerText("");
  renderApprovals();
}

export function traceMetaHtml(run: AgentRun) {
  const usage = run.usage || {};
  const total = Number(usage.prompt_tokens || 0) + Number(usage.completion_tokens || 0);
  return [
    `<span><strong>状态</strong>${escapeHtml(statusLabel(run.status))}</span>`,
    `<span><strong>步数</strong>${Number(run.steps?.length || 0)}</span>`,
    `<span><strong>工具</strong>${Number(run.tool_calls || 0)}</span>`,
    `<span><strong>Token</strong>${total}</span>`,
    `<span><strong>Run</strong>${escapeHtml(shortId(run.id))}</span>`,
    `<span><strong>开始</strong>${escapeHtml(formatTime(run.started_at_ms))}</span>`,
  ].join("");
}

export function imageFigure(ref: unknown, label = "生成图片") {
  const src = resolveImageSrc(ref, assetUrl);
  const figure = document.createElement("figure");
  figure.className = "agent-image";
  const link = document.createElement("a");
  link.href = src;
  link.target = "_blank";
  link.rel = "noopener noreferrer";
  const image = document.createElement("img");
  image.src = src;
  image.alt = label;
  image.loading = "eager";
  image.decoding = "async";
  image.addEventListener("error", () => figure.classList.add("is-broken"), { once: true });
  link.append(image);
  const caption = document.createElement("figcaption");
  caption.textContent = label;
  figure.append(link, caption);
  return figure;
}

export function imageGallery(refs: unknown[]) {
  const gallery = document.createElement("div");
  gallery.className = "agent-image-gallery";
  refs.slice(0, 6).forEach((ref, index) => {
    gallery.append(imageFigure(ref, index === 0 ? "生成图片" : `生成图片 ${index + 1}`));
  });
  if (refs.length > 6) {
    const more = document.createElement("p");
    more.className = "agent-image-more";
    more.textContent = `还有 ${refs.length - 6} 张图片未展开`;
    gallery.append(more);
  }
  return gallery;
}

/// 答案区保留纯文本换行，同时把图片引用转成可点击的缩略图。
/// 只接受受控的本地 media/ 路径和 http(s) 图片，不把任意 HTML 塞进 innerHTML。
export function appendTextWithLineBreaks(container: HTMLElement, text: string) {
  String(text || "")
    .split("\n")
    .forEach((line, index) => {
      if (index) container.append(document.createElement("br"));
      if (line) container.append(document.createTextNode(line));
    });
}

/// 把回答里的 http(s) URL 变成可点击链接；只创建文本节点和 a 元素，不注入 HTML。
export function appendTextWithLinks(container: HTMLElement, text: string) {
  const raw = String(text || "");
  const urlPattern = /https?:\/\/[^\s<>"']+/g;
  let cursor = 0;
  for (const match of raw.matchAll(urlPattern)) {
    appendTextWithLineBreaks(container, raw.slice(cursor, match.index));
    const token = match[0];
    const url = token.replace(/[，。！？；：、）】》"'”’]+$/u, "");
    if (url) {
      const link = document.createElement("a");
      link.href = url;
      link.textContent = url;
      link.target = "_blank";
      link.rel = "noopener noreferrer";
      container.append(link);
    }
    if (url.length < token.length) {
      appendTextWithLineBreaks(container, token.slice(url.length));
    }
    cursor = match.index + token.length;
  }
  appendTextWithLineBreaks(container, raw.slice(cursor));
}

export function renderAnswerBody(text: string) {
  const raw = String(text || "");
  const refs = imageRefsFromText(raw);
  const clean = stripImageTokens(raw);
  el.answerBody.replaceChildren();
  if (clean) {
    const body = document.createElement("div");
    body.className = "answer-text";
    appendTextWithLinks(body, clean);
    el.answerBody.append(body);
  }
  if (refs.length) el.answerBody.append(imageGallery(refs));
}

export function stepImagesHtml(step: AgentStep) {
  const refs = imageRefsFromObservation(step?.observation);
  if (!refs.length) return "";
  return `<div class="step-images">${refs
    .slice(0, 4)
    .map((ref) => {
      const src = escapeHtml(resolveImageSrc(ref, assetUrl));
      return `<a href="${src}" target="_blank" rel="noopener noreferrer"><img src="${src}" alt="工具生成图片" loading="eager" decoding="async"></a>`;
    })
    .join("")}</div>`;
}

export function renderRun(run: AgentRun) {
  state.run = run;
  state.streamText = "";
  state.runId = run.id || state.runId;
  state.selectedRunId = run.id || state.selectedRunId;
  el.traceTitle.textContent = run.goal || "未命名任务";
  el.traceSub.textContent =
    run.status === "running"
      ? "正在执行：步骤会实时追加，写操作会暂停等待你的确认。"
      : `任务${statusLabel(run.status)}，共 ${run.steps?.length || 0} 步。`;
  el.traceSub.hidden = false;
  renderHooks.setThreadForRun(run.goal || "未命名任务");
  el.traceMeta.hidden = false;
  syncTraceMeta(run);
  el.traceEmpty.hidden = true;
  bindTraceFoldHydration();
  el.traceList.innerHTML = traceListHtml(run.steps || []);
  el.answerPanel.hidden = !run.answer && !run.error;
  el.answerStatus.textContent = statusLabel(run.status);
  el.answerStatus.className = `status-chip ${statusClass(run.status)}`;
  renderAnswerBody(run.answer || run.error || "");
  renderHooks.setStreamingUi(state.streaming);
  syncHistorySelection();
  renderApprovals();
  if (
    (run.steps || []).some(
      (step) => step?.action?.type === "tool" && String(step.action.name || "").startsWith("browser."),
    )
  ) {
    renderHooks.setBrowserDock(true);
  }
}

export function actionChip(action: AgentAction | undefined) {
  const type = action?.type || "unknown";
  const label =
    type === "tool" ? "Tool" : type === "finish" ? "Finish" : type === "denied" ? "Denied" : "Invalid";
  return `<span class="action-chip ${escapeHtml(type)}">${label}</span>`;
}

export function actionBody(action: AgentAction | undefined) {
  if (!action) return "";
  if (action.type === "tool") {
    return `
      <div class="step-top">
        ${actionChip(action)}
        <span class="step-tool">${escapeHtml(action.name || "未知工具")}</span>
      </div>
      <details class="step-detail">
        <summary>参数</summary>
        <pre class="step-pre">${escapeHtml(pretty(action.arguments))}</pre>
      </details>`;
  }
  if (action.type === "finish") {
    return `
      <div class="step-top">${actionChip(action)}<span class="step-tool">最终回答</span></div>`;
  }
  if (action.type === "denied") {
    return `
      <div class="step-top">${actionChip(action)}<span class="step-tool">${escapeHtml(action.name || "")}</span></div>
      <div class="step-block"><span class="step-error">${escapeHtml(action.reason || "工具调用被拒绝")}</span></div>`;
  }
  return `
    <div class="step-top">${actionChip(action)}<span class="step-tool">模型动作无效</span></div>
    <div class="step-block"><span class="step-error">${escapeHtml(action.message || "无法解析模型动作")}</span></div>`;
}

export function stepHtml(step: AgentStep) {
  const observation =
    step.observation === undefined || step.observation === null
      ? ""
      : `<details class="observation"><summary>查看观察结果</summary><pre>${escapeHtml(
          pretty(step.observation),
        )}</pre></details>${stepImagesHtml(step)}`;
  const error = step.error
    ? `<div class="step-block"><span class="step-error">${escapeHtml(step.error)}</span></div>`
    : "";
  const thought = step.thought
    ? `<p class="step-thought">${escapeHtml(step.thought)}</p>`
    : "";
  return `
    <li class="trace-step">
      <div class="step-rail"><span class="step-index">${Number(step.index ?? 0) + 1}</span></div>
      <div class="step-body">
        ${actionBody(step.action)}
        ${thought}
        ${observation}
        ${error}
        <div class="step-duration">${Number(step.duration_ms || 0)} ms</div>
      </div>
    </li>`;
}

export function appendStep(step: AgentStep) {
  el.traceEmpty.hidden = true;
  const template = document.createElement("template");
  template.innerHTML = stepHtml(step).trim();
  const node = template.content.firstElementChild;
  if (!node) return;
  el.traceList.append(node);
  if (state.run) {
    const steps = state.run.steps || (state.run.steps = []);
    steps.push(step);
    state.run.tool_calls = Number(state.run.tool_calls || 0) + (step.action?.type === "tool" ? 1 : 0);
    state.run.usage = state.run.usage || {};
    syncTraceMeta(state.run);
  }
  if (step.action?.type === "tool" && String(step.action.name || "").startsWith("browser.")) {
    renderHooks.setBrowserDock(true);
  }
  scheduleTraceScroll();
}

export function renderApprovals() {
  const approvals = [...state.pendingApprovals.values()].sort(
    (a, b) => Number(a.requested_at_ms || 0) - Number(b.requested_at_ms || 0),
  );
  const count = approvals.length;
  if (el.approvalDockCount) el.approvalDockCount.textContent = String(count);
  if (el.approvalDock) el.approvalDock.hidden = count === 0;
  if (!count) {
    el.approvalList.innerHTML = "";
    return;
  }
  el.approvalList.innerHTML = approvals
    .map((approval) => {
      const busy = state.approvalBusy.has(approval.approval_id);
      const error = state.approvalErrors.get(approval.approval_id);
      return `
        <article class="approval-card" data-approval-card="${escapeHtml(approval.approval_id)}">
          <div class="approval-card-head">
            <h3>${escapeHtml(approval.tool)}</h3>
            <span class="approval-step">第 ${Number(approval.step ?? 0) + 1} 步</span>
          </div>
          <pre class="approval-args">${escapeHtml(pretty(approval.arguments))}</pre>
          <div class="approval-actions">
            <button class="primary-btn" type="button" data-approval-id="${escapeHtml(approval.approval_id)}" data-decision="approve" ${busy ? "disabled" : ""}>批准</button>
            <button class="danger-btn" type="button" data-approval-id="${escapeHtml(approval.approval_id)}" data-decision="deny" ${busy ? "disabled" : ""}>拒绝</button>
          </div>
          <p class="approval-note">只放行这一次工具调用；不会把整轮运行变为可写。</p>
          ${error ? `<p class="approval-error">${escapeHtml(error)}</p>` : ""}
        </article>`;
    })
    .join("");
}

export async function decideApproval(approvalId: string, approve: boolean) {
  if (state.approvalBusy.has(approvalId)) return;
  const approval = state.pendingApprovals.get(approvalId);
  if (!approval) return;
  state.approvalBusy.add(approvalId);
  state.approvalErrors.delete(approvalId);
  renderApprovals();
  try {
    await postJSON(
      `/api/agent/runs/${encodeURIComponent(approval.run_id)}/approvals/${encodeURIComponent(approvalId)}`,
      { approve },
    );
    state.pendingApprovals.delete(approvalId);
    toast(approve ? "已批准，运行继续。" : "已拒绝，运行会记录一次拒绝观察。");
  } catch (err) {
    state.approvalErrors.set(approvalId, errorMessage(err));
    toast(`审批失败：${errorMessage(err)}`, true);
  } finally {
    state.approvalBusy.delete(approvalId);
    renderApprovals();
  }
}

export function renderSuggestionAvailability() {
  const names = new Set(
    state.tools
      .filter((tool) => renderHooks.toolAllowedByPermissions(tool))
      .map((tool) => tool.name),
  );
  document.querySelectorAll<HTMLElement>("[data-requires-tool]").forEach((button) => {
    button.hidden = !names.has(button.dataset.requiresTool || "");
  });
}

export function renderToolCount() {
  if (!state.tools.length) {
    el.toolCount.textContent = "0";
    if (el.roleplayToolCount) el.roleplayToolCount.textContent = "0";
    renderHooks.updatePermissionSummary();
    return;
  }
  const selected = state.tools.filter((tool) => (
    renderHooks.toolAllowedByPermissions(tool) && !state.disabledTools.has(tool.name)
  )).length;
  el.toolCount.textContent = `${selected}/${state.tools.length}`;
  if (el.roleplayToolCount) el.roleplayToolCount.textContent = String(state.tools.length);
  renderHooks.updatePermissionSummary();
}

export function renderToolPicker() {
  if (!el.toolPicker) return;
  if (!state.tools.length) {
    el.toolPicker.innerHTML = '<p class="muted">没有可用工具。</p>';
    renderToolCount();
    return;
  }
  renderToolCount();
  el.toolPicker.innerHTML = state.tools
    .map((tool) => {
      const allowed = renderHooks.toolAllowedByPermissions(tool);
      const checked = allowed && !state.disabledTools.has(tool.name);
      const badges = [
        tool.permission === "write" ? "写" : "读",
        ...(tool.capabilities || []),
        tool.source === "host" ? "宿主" : "",
        allowed ? "" : "当前权限不可用",
      ]
        .filter(Boolean)
        .join(" · ");
      return `
        <label class="tool-check${allowed ? "" : " is-unavailable"}">
          <input type="checkbox" data-tool-name="${escapeHtml(tool.name)}" ${checked ? "checked" : ""} ${allowed ? "" : "disabled"}>
          <span>
            <span class="tool-name">${escapeHtml(tool.name)}</span>
            <span class="tool-note">${escapeHtml(tool.description || "")}${badges ? ` · ${escapeHtml(badges)}` : ""}</span>
          </span>
        </label>`;
    })
    .join("");
}

export function renderToolCatalog() {
  if (!state.tools.length) {
    el.toolList.innerHTML = '<p class="muted">没有可用工具。</p>';
    if (el.roleplayToolList) el.roleplayToolList.innerHTML = '<p class="muted">没有可用的聊天工具。</p>';
    return;
  }
  const html = state.tools
    .map((tool) => {
      const badges = [
        `<span class="tool-badge ${tool.permission === "write" ? "write" : ""}">${tool.permission === "write" ? "写工具" : "读工具"}</span>`,
        ...(tool.capabilities || []).map(
          (capability) => `<span class="tool-badge">${escapeHtml(capability)}</span>`,
        ),
        tool.source === "host" ? '<span class="tool-badge host">宿主注入</span>' : "",
      ]
        .filter(Boolean)
        .join("");
      return `
        <div class="tool-item">
          <div class="tool-item-head"><span class="tool-item-name">${escapeHtml(tool.name)}</span></div>
          <p class="tool-item-desc">${escapeHtml(tool.description || "")}</p>
          <div class="tool-badges">${badges}</div>
        </div>`;
    })
    .join("");
  el.toolList.innerHTML = html;
  if (el.roleplayToolList) el.roleplayToolList.innerHTML = html;
}

export function historyItemHtml(run: AgentRun) {
  const active = run.id === state.selectedRunId;
  const goal = run.goal || "未命名运行";
  return `
    <div class="history-row">
      <button class="history-item" type="button" data-run-id="${escapeHtml(run.id)}" aria-current="${active}" title="${escapeHtml(goal)}" ${state.streaming ? "disabled" : ""}>
        <span class="history-dot ${escapeHtml(statusClass(run.status))}"></span>
        <span class="history-copy">
          <span class="history-goal">${escapeHtml(historyGoalLabel(goal))}</span>
          <span class="history-meta">
            <span>${escapeHtml(statusLabel(run.status))}</span>
            <span>${Number(run.steps?.length || 0)} 步</span>
            <span>${escapeHtml(formatTime(run.started_at_ms))}</span>
          </span>
        </span>
      </button>
      <button class="history-del" type="button" data-history-delete="${escapeHtml(run.id)}" title="删除这条运行轨迹" aria-label="删除这条运行轨迹">×</button>
    </div>`;
}

export function syncHistorySelection() {
  el.historyList.querySelectorAll<HTMLButtonElement>("button[data-run-id]").forEach((button) => {
    const active = button.dataset.runId === state.selectedRunId;
    button.setAttribute("aria-current", String(active));
    button.disabled = state.streaming;
  });
  el.historyList.querySelectorAll<HTMLButtonElement>("button[data-history-delete]").forEach((button) => {
    button.disabled = state.streaming;
  });
}

function historyRowFragment(runs: AgentRun[]): DocumentFragment {
  const template = document.createElement("template");
  template.innerHTML = runs.map(historyItemHtml).join("");
  return template.content;
}

function historyFooterHtml(): string {
  return state.history.length < state.historyTotal
    ? `<button class="history-more" type="button" data-history-more ${state.historyLoading ? "disabled" : ""}>${state.historyLoading ? "加载中…" : `加载更多（${state.history.length}/${state.historyTotal}）`}</button>`
    : `<p class="history-end">已显示全部 ${state.historyTotal} 条</p>`;
}

function historyFooterNode(): Element | null {
  const template = document.createElement("template");
  template.innerHTML = historyFooterHtml().trim();
  return template.content.firstElementChild;
}

export function renderHistory() {
  if (!state.history) state.history = [];
  if (!state.history.length) {
    el.historyList.innerHTML = '<p class="muted">还没有任务记录。</p>';
    return;
  }
  const template = document.createElement("template");
  template.innerHTML = state.history.map(historyItemHtml).join("") + historyFooterHtml();
  el.historyList.replaceChildren(template.content);
}

export async function loadHistory({ append = false }: { append?: boolean } = {}) {
  if (state.historyLoading) return;
  state.historyLoading = true;
  if (append) {
    // 加载更多只动尾部按钮，不重画已经加载的历史行。
    const more = el.historyList.querySelector<HTMLButtonElement>("[data-history-more]");
    if (more) {
      more.disabled = true;
      more.textContent = "加载中…";
    }
  }
  try {
    const offset = append ? state.history.length : 0;
    const data = await getJSON(`/api/agent/runs?limit=30&offset=${offset}`);
    const runs = Array.isArray(data.runs) ? data.runs : [];
    state.history = append ? [...(state.history || []), ...runs] : runs;
    state.historyOffset = state.history.length;
    state.historyTotal = Number(data.total) || state.history.length;
    state.historyLoading = false;
    if (append) {
      el.historyList.querySelector(".history-more, .history-end")?.remove();
      el.historyList.append(historyRowFragment(runs));
      const footer = historyFooterNode();
      if (footer) el.historyList.append(footer);
    } else {
      renderHistory();
    }
  } catch (err) {
    state.historyLoading = false;
    if (append) {
      el.historyList.querySelector(".history-more, .history-end")?.replaceWith(historyFooterNode() || "");
      toast(`加载更多失败：${errorMessage(err)}`, true);
    } else {
      el.historyList.innerHTML = `<p class="muted">运行历史读取失败：${escapeHtml(errorMessage(err))}</p>`;
    }
  }
}

export async function deleteHistoryRun(id: string) {
  if (!id || state.streaming) {
    toast("当前运行还在继续；先取消或等它结束，再删除历史。", true);
    return;
  }
  if (!(await askConfirm(`删除运行「${shortId(id)}」？轨迹文件会从磁盘移除，不可恢复。`, { title: "删除运行记录", confirmLabel: "删除" }))) return;
  try {
    await deleteJSON(`/api/agent/runs/${encodeURIComponent(id)}`);
    if (state.selectedRunId === id) {
      state.selectedRunId = null;
      state.run = null;
    }
    await loadHistory();
    renderHooks.setPageStatus(`已删除 ${shortId(id)}`, "ok");
    toast("运行轨迹已删除");
  } catch (err) {
    toast(`删除运行失败：${errorMessage(err)}`, true);
  }
}

export async function loadMoreHistory() {
  if (state.historyLoading || state.history.length >= state.historyTotal) return;
  await loadHistory({ append: true });
}

export async function loadRun(id: string) {
  if (state.streaming) {
    toast("当前运行还在继续；先取消或等它结束，再切换历史。", true);
    return;
  }
  try {
    const run = await getJSON(`/api/agent/runs/${encodeURIComponent(id)}`);
    state.epoch += 1;
    state.pendingApprovals.clear();
    state.approvalErrors.clear();
    state.isResume = false;
    state.cancelRequested = false;
    renderHooks.applyRunLimits(run);
    renderHooks.seedConversationFromRun(run);
    const protocol = renderHooks.recallProtocol(run.id);
    if (protocol) el.protocol.value = protocol;
    renderRun(run);
    renderHooks.setPageStatus(`已载入 ${shortId(run.id)}`, "ok");
    renderHooks.toggleSidebar(false);
    await loadApprovals(id);
  } catch (err) {
    toast(`载入运行失败：${errorMessage(err)}`, true);
  }
}

export async function loadApprovals(runId: string) {
  try {
    const data = await getJSON(`/api/agent/runs/${encodeURIComponent(runId)}/approvals`);
    for (const approval of data.approvals || []) {
      state.pendingApprovals.set(approval.approval_id, approval);
    }
    renderApprovals();
  } catch {
    // 历史详情不因审批列表不可读而失败；页面仍可看轨迹。
  }
}
