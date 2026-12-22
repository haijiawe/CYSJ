// Agent 值守 · 任务列表、详情、轨迹、审批预览与 Diff 渲染。
import { formatTime } from "./agent-text.ts";
import type { AgentRun } from "./agent-types.ts";
import { node, renderAnswer } from "./agent-watch-markdown.ts";
import {
  MODE_LABELS,
  shortId,
  statusLabel,
  statusTone,
  taskMode,
  taskTitle,
  type PendingWatchApproval,
  type WatchTaskDetail,
} from "./agent-watch-types.ts";

export interface WatchRenderDeps {
  state: Record<string, any>;
  el: Record<string, any>;
}

export function createWatchRender(deps: WatchRenderDeps) {
  const { state, el } = deps;
function renderList() {
  if (!el.list) return;
  el.list.replaceChildren();
  if (!state.tasks.length) {
    el.list.append(node("p", "watch-empty", "还没有任务。写一个目标，值守会按任务权限调查或执行。"));
    if (el.queue) el.queue.textContent = "0 个任务";
    if (el.tabCount) {
      el.tabCount.textContent = "0";
      el.tabCount.classList.remove("is-alert");
    }
    return;
  }
  if (el.queue) {
    const active = state.tasks.filter(
      (task: any) => task.status === "queued" || task.status === "running",
    ).length;
    el.queue.textContent = active
      ? `${active} 个进行中 · 共 ${state.tasks.length} 个`
      : `共 ${state.tasks.length} 个`;
    if (el.tabCount) {
      el.tabCount.textContent = String(active);
      el.tabCount.classList.toggle("is-alert", active > 0);
    }
  }
  for (const task of state.tasks) {
    const item = node("button", "watch-item");
    item.type = "button";
    item.dataset.watchId = task.id;
    item.classList.toggle("is-on", task.id === state.selectedId);
    item.setAttribute("aria-pressed", String(task.id === state.selectedId));

    const top = node("span", "watch-item-top");
    top.append(node("strong", "watch-item-title", taskTitle(task)));
    top.append(node("span", `watch-status ${statusTone(task.status)}`, statusLabel(task.status)));

    const goal = node("span", "watch-item-goal", task.goal.replace(/\s+/g, " ").trim());
    const meta = node("span", "watch-item-meta");
    const bits = [
      MODE_LABELS[taskMode(task)],
      formatTime(task.created_at_ms),
      `${task.steps} 步`,
      `${task.tool_calls} 工具`,
    ];
    if (task.attempts > 1) bits.push(`第 ${task.attempts} 次`);
    meta.textContent = bits.join(" · ");
    item.append(top, goal, meta);
    el.list.append(item);
  }
}

function appendMetaRow(container: HTMLElement, label: string, value: string) {
  const row = node("div", "watch-meta-row");
  row.append(node("span", "watch-meta-label", label), node("strong", "watch-meta-value", value));
  container.append(row);
}

function renderTrace(container: HTMLElement, run: AgentRun | null) {
  const steps = run?.steps || [];
  const wrap = node("section", "watch-trace");
  const head = node("div", "watch-section-head");
  head.append(node("h3", "", "运行轨迹"));
  head.append(node("span", "watch-trace-count", `${steps.length} 步`));
  wrap.append(head);
  if (!steps.length) {
    wrap.append(node("p", "watch-empty", "运行轨迹还没有落盘。"));
    container.append(wrap);
    return;
  }
  const list = node("ol", "watch-step-list");
  for (const step of steps) {
    const item = node("li", "watch-step");
    const action = step.action;
    let name = "步骤";
    if (action?.type === "tool") name = `工具 · ${action.name}`;
    else if (action?.type === "finish") name = "完成";
    else if (action?.type === "invalid") name = "解析失败";
    else if (action?.type === "denied") name = `拒绝 · ${action.name}`;
    const top = node("div", "watch-step-top");
    top.append(node("span", "watch-step-no", String(step.index + 1).padStart(2, "0")));
    top.append(node("strong", "watch-step-name", name));
    if (Number.isFinite(Number(step.duration_ms))) {
      top.append(node("span", "watch-step-time", `${Number(step.duration_ms)} ms`));
    }
    item.append(top);
    if (step.thought) item.append(node("p", "watch-step-thought", step.thought));
    if (step.error) item.append(node("p", "watch-step-error", step.error));
    list.append(item);
  }
  wrap.append(list);
  container.append(wrap);
}

function approvalArgumentText(value: unknown): string {
  let text = "";
  try {
    text = JSON.stringify(value, null, 2) || String(value ?? "");
  } catch {
    text = String(value ?? "");
  }
  return text.length > 4_000 ? `${text.slice(0, 4_000)}\n…` : text;
}

function renderDiff(container: HTMLElement, diff: string) {
  const pre = node("pre", "watch-diff");
  const lines = diff.split(/\r?\n/).slice(0, 240);
  for (const line of lines) {
    const tone = line.startsWith("+++") || line.startsWith("---") || line.startsWith("@@")
      ? "is-meta"
      : line.startsWith("+")
        ? "is-add"
        : line.startsWith("-")
          ? "is-del"
          : "is-context";
    pre.append(node("span", `watch-diff-line ${tone}`, line || " "));
  }
  container.append(pre);
}

function renderApprovalPreview(card: HTMLElement, approval: PendingWatchApproval) {
  const preview = approval.preview;
  if (!preview) {
    card.append(node("pre", "watch-approval-args", approvalArgumentText(approval.arguments)));
    return;
  }

  const brief = node("div", "watch-approval-brief");
  if (preview.headline) brief.append(node("strong", "watch-approval-headline", preview.headline));
  if (preview.path) brief.append(node("code", "watch-approval-path", preview.path));
  if (preview.detail) brief.append(node("span", "watch-approval-detail", preview.detail));
  card.append(brief);

  if (preview.diff) {
    renderDiff(card, preview.diff);
    if (preview.truncated) card.append(node("p", "watch-approval-truncated", "预览已截断，批准前可展开原始参数核对。"));
  }

  const details = node("details", "watch-approval-raw");
  details.append(node("summary", "", "原始参数"));
  details.append(node("pre", "watch-approval-args", approvalArgumentText(approval.arguments)));
  card.append(details);
}

function renderApprovals(container: HTMLElement, detail: WatchTaskDetail) {
  const approvals = Array.isArray(detail.approvals) ? detail.approvals : [];
  if (!approvals.length) {
    if (taskMode(detail.task) === "write" && detail.task.status === "running") {
      container.append(
        node("p", "watch-approval-idle", "有写/执行动作时，会在这里停下来等你批准。"),
      );
    }
    return;
  }

  const section = node("section", "watch-approvals");
  const head = node("div", "watch-section-head");
  head.append(node("h3", "", "等待你的批准"));
  head.append(node("span", "watch-approval-count", `${approvals.length} 个动作`));
  section.append(head);

  for (const approval of approvals) {
    const card = node("div", "watch-approval");
    card.dataset.approvalId = approval.approval_id;

    const top = node("div", "watch-approval-top");
    top.append(node("strong", "watch-approval-tool", `工具 · ${approval.tool}`));
    top.append(
      node("span", "watch-approval-step", `第 ${Number(approval.step) + 1} 步`),
    );
    card.append(top);

    const actions = node("div", "watch-approval-actions");
    if (state.autoApprove) {
      actions.append(
        node("p", "watch-approval-idle", "自动批准已开启，正在放行这个动作…"),
      );
    } else {
      const approve = node("button", "btn primary", "批准一次");
      approve.type = "button";
      approve.dataset.watchApprove = approval.approval_id;
      approve.dataset.runId = approval.run_id;
      const reject = node("button", "btn danger-btn", "拒绝并停止");
      reject.type = "button";
      reject.dataset.watchReject = approval.approval_id;
      reject.dataset.runId = approval.run_id;
      actions.append(approve, reject);
    }
    card.append(actions);

    renderApprovalPreview(card, approval);
    section.append(card);
  }
  container.append(section);
}

function renderDetail() {
  if (!el.detailBody || !el.detailEmpty) return;
  const detail = state.detail;
  if (!detail) {
    el.detailEmpty.hidden = false;
    el.detailBody.hidden = true;
    el.detailBody.replaceChildren();
    return;
  }
  const task = detail.task;
  el.detailEmpty.hidden = true;
  el.detailBody.hidden = false;
  el.detailBody.replaceChildren();

  const head = node("header", "watch-detail-head");
  const titleWrap = node("div", "watch-detail-title");
  titleWrap.append(node("h3", "", taskTitle(task)));
  const badgeLine = node("div", "watch-detail-badges");
  const waiting = Array.isArray(detail.approvals) && detail.approvals.length > 0;
  badgeLine.append(
    node(
      "span",
      `watch-status ${waiting ? "is-waiting" : statusTone(task.status)}`,
      waiting ? "等待批准" : statusLabel(task.status),
    ),
  );
  const mode = taskMode(task);
  badgeLine.append(
    node(
      "span",
      `watch-badge ${mode === "write" ? "is-write" : ""}`,
      mode === "write" ? (state.autoApprove ? "可写 · 自动批准" : "可写 · 逐次审批") : "只读",
    ),
  );
  if (task.run_id) badgeLine.append(node("span", "watch-badge is-mono", `Run ${shortId(task.run_id)}`));
  titleWrap.append(badgeLine);
  head.append(titleWrap);
  if (task.status === "queued" || task.status === "running") {
    const cancel = node("button", "btn danger-btn watch-cancel", "取消任务");
    cancel.type = "button";
    cancel.dataset.watchCancel = task.id;
    head.append(cancel);
  }
  el.detailBody.append(head);

  renderApprovals(el.detailBody, detail);

  const goal = node("section", "watch-goal");
  goal.append(node("span", "watch-kicker", "任务目标"));
  goal.append(node("p", "", task.goal));
  el.detailBody.append(goal);

  if (task.context) {
    const context = node("section", "watch-goal watch-task-context");
    context.append(node("span", "watch-kicker", "随任务带来的界面现场"));
    context.append(node("p", "", task.context));
    el.detailBody.append(context);
  }

  if (task.answer) {
    const answer = node("section", "watch-answer");
    const answerHead = node("div", "watch-section-head");
    answerHead.append(node("h3", "", "调查结论"));
    const copy = node("button", "watch-copy", "复制");
    copy.type = "button";
    copy.dataset.watchCopy = "1";
    answerHead.append(copy);
    const answerBody = node("div", "watch-answer-body");
    renderAnswer(answerBody, task.answer);
    answer.append(answerHead, answerBody);
    el.detailBody.append(answer);
  } else if (task.status === "completed") {
    el.detailBody.append(node("p", "watch-empty", "运行完成，但没有返回文字结论。"));
  }

  const meta = node("section", "watch-meta");
  appendMetaRow(meta, "创建", formatTime(task.created_at_ms));
  appendMetaRow(meta, "开始", formatTime(task.started_at_ms));
  appendMetaRow(meta, "结束", formatTime(task.finished_at_ms));
  appendMetaRow(meta, "步数", String(task.steps));
  appendMetaRow(meta, "工具", String(task.tool_calls));
  appendMetaRow(
    meta,
    "Token",
    String(Number(task.prompt_tokens || 0) + Number(task.completion_tokens || 0)),
  );
  el.detailBody.append(meta);

  if (task.error) {
    const error = node("p", "watch-task-error", task.error);
    el.detailBody.append(error);
  }

  if (task.status === "running") {
    el.detailBody.append(
      node(
        "p",
        "watch-running-note",
        mode === "write"
          ? "值守正在调查或执行。遇到写/执行动作会停下等待批准，结论落盘后这里会自动刷新。"
          : "值守正在只读调查。结论落盘后，这里会自动刷新。",
      ),
    );
  }

  renderTrace(el.detailBody, detail.run);

  const foot = node("p", "watch-footnote");
  foot.textContent =
    mode === "write"
      ? state.autoApprove
        ? "自动批准已开启：值守的写文件和命令会直接执行，不再逐次询问；只在当前页面打开时生效。"
        : "这是项目值守，不是角色 Agent；它不读角色记忆。写/执行工具会逐次请求你的批准，未批准不会执行。"
      : "这是项目值守，不是角色 Agent；它不读角色记忆，也不会修改文件。只读任务没有审批项。";
  el.detailBody.append(foot);

  const approvalKey = waiting
    ? detail.approvals.map((item: any) => item.approval_id).join(",")
    : "";
  const freshApproval = approvalKey !== "" && approvalKey !== state.lastApprovalKey;
  state.lastApprovalKey = approvalKey;
  if (freshApproval && window.matchMedia("(max-width: 760px)").matches) {
    window.requestAnimationFrame(() => {
      const scroller = el.detailBody?.parentElement;
      const section = el.detailBody?.querySelector(".watch-approval");
      if (!scroller || !section) return;
      const top =
        section.getBoundingClientRect().top -
        scroller.getBoundingClientRect().top +
        scroller.scrollTop -
        4;
      scroller.scrollTo({ top: Math.max(0, top), behavior: "smooth" });
    });
  }
}


  return { renderList, renderDetail };
}