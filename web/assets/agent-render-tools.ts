// Agent 工作台 · 工具选择/目录与运行历史列表。
import { deleteJSON, errorMessage, getJSON, html, toast } from "./shared.ts";
import { historyGoalLabel } from "./agent-history-label.ts";
import { el } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import { formatTime, shortId, statusClass, statusLabel } from "./agent-text.ts";
import { askConfirm } from "./dialog-overlay.ts";
import type { AgentRun } from "./agent-types.ts";

export function createAgentRenderTools(renderHooks: Record<string, any>) {
function renderToolCount() {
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

function renderToolPicker() {
  if (!el.toolPicker) return;
  if (!state.tools.length) {
    el.toolPicker.innerHTML = html`<p class="muted">没有可用工具。</p>`;
    renderToolCount();
    return;
  }
  renderToolCount();
  el.toolPicker.innerHTML = html`${state.tools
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
      return html`
        <label class="tool-check${allowed ? "" : " is-unavailable"}">
          <input type="checkbox" data-tool-name="${tool.name}" ${checked ? "checked" : ""} ${allowed ? "" : "disabled"}>
          <span>
            <span class="tool-name">${tool.name}</span>
            <span class="tool-note">${tool.description || ""}${badges ? ` · ${badges}` : ""}</span>
          </span>
        </label>`;
    })}`;
}

function renderToolCatalog() {
  if (!state.tools.length) {
    el.toolList.innerHTML = html`<p class="muted">没有可用工具。</p>`;
    if (el.roleplayToolList) el.roleplayToolList.innerHTML = html`<p class="muted">没有可用的聊天工具。</p>`;
    return;
  }
  const markup = html`${state.tools
    .map((tool) => {
      const badges = [
        html`<span class="tool-badge ${tool.permission === "write" ? "write" : ""}">${tool.permission === "write" ? "写工具" : "读工具"}</span>`,
        ...(tool.capabilities || []).map(
          (capability) => html`<span class="tool-badge">${capability}</span>`,
        ),
        tool.source === "host" ? html`<span class="tool-badge host">宿主注入</span>` : "",
      ];
      return html`
        <div class="tool-item">
          <div class="tool-item-head"><span class="tool-item-name">${tool.name}</span></div>
          <p class="tool-item-desc">${tool.description || ""}</p>
          <div class="tool-badges">${badges}</div>
        </div>`;
    })}`;
  el.toolList.innerHTML = markup;
  if (el.roleplayToolList) el.roleplayToolList.innerHTML = markup;
}

function historyItemHtml(run: AgentRun) {
  const active = run.id === state.selectedRunId;
  const goal = run.goal || "未命名运行";
  return html`
    <div class="history-row">
      <button class="history-item" type="button" data-run-id="${run.id}" aria-current="${active}" title="${goal}" ${state.streaming ? "disabled" : ""}>
        <span class="history-dot ${statusClass(run.status)}"></span>
        <span class="history-copy">
          <span class="history-goal">${historyGoalLabel(goal)}</span>
          <span class="history-meta">
            <span>${statusLabel(run.status)}</span>
            <span>${Number(run.steps?.length || 0)} 步</span>
            <span>${formatTime(run.started_at_ms)}</span>
          </span>
        </span>
      </button>
      <button class="history-del" type="button" data-history-delete="${run.id}" title="删除这条运行轨迹" aria-label="删除这条运行轨迹">×</button>
    </div>`;
}

function syncHistorySelection() {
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
  template.innerHTML = html`${runs.map(historyItemHtml)}`;
  return template.content;
}

function historyFooterHtml(): string {
  return state.history.length < state.historyTotal
    ? html`<button class="history-more" type="button" data-history-more ${state.historyLoading ? "disabled" : ""}>${state.historyLoading ? "加载中…" : `加载更多（${state.history.length}/${state.historyTotal}）`}</button>`
    : html`<p class="history-end">已显示全部 ${state.historyTotal} 条</p>`;
}

function historyFooterNode(): Element | null {
  const template = document.createElement("template");
  template.innerHTML = String(historyFooterHtml()).trim();
  return template.content.firstElementChild;
}

function renderHistory() {
  if (!state.history) state.history = [];
  if (!state.history.length) {
    el.historyList.innerHTML = html`<p class="muted">还没有任务记录。</p>`;
    return;
  }
  const template = document.createElement("template");
  template.innerHTML = html`${state.history.map(historyItemHtml)}${historyFooterHtml()}`;
  el.historyList.replaceChildren(template.content);
}

async function loadHistory({ append = false }: { append?: boolean } = {}) {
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
      el.historyList.innerHTML = html`<p class="muted">运行历史读取失败：${errorMessage(err)}</p>`;
    }
  }
}

async function deleteHistoryRun(id: string) {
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

async function loadMoreHistory() {
  if (state.historyLoading || state.history.length >= state.historyTotal) return;
  await loadHistory({ append: true });
}


  return { renderToolCount, renderToolPicker, renderToolCatalog, historyItemHtml, syncHistorySelection, renderHistory, loadHistory, deleteHistoryRun, loadMoreHistory };
}