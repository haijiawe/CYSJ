// Agent 值守 · 创建任务、求助、取消、自动批准与审批决策。
import { errorMessage, postJSON, toast } from "./shared.ts";
import { $ } from "./agent-shell.ts";
import { askConfirm } from "./dialog-overlay.ts";
import type { WatchCreateResponse, WatchMode, WatchTab } from "./agent-watch-types.ts";

export interface WatchActionsDeps {
  state: Record<string, any>;
  el: Record<string, any>;
  setError: (message?: string) => void;
  setStatus: (message: string, error?: boolean) => void;
  setStuckError: (message?: string) => void;
  setTab: (tab: WatchTab) => void;
  startPolling: () => void;
  loadList: (options?: { quiet?: boolean }) => Promise<void>;
  loadDetail: (id: string, options?: { quiet?: boolean }) => Promise<void>;
  renderDetail: () => void;
  refreshContext: () => void;
  serializeContext: () => string;
}

export function createWatchActions(deps: WatchActionsDeps) {
  const { state, el, setError, setStatus, setStuckError, setTab, startPolling, loadList, loadDetail, renderDetail, refreshContext, serializeContext } = deps;
  const AUTO_APPROVE_KEY = "dimworld.watch.autoApprove";
async function submitTask(
  goal: string,
  mode: WatchMode,
  context: string | undefined,
  options: { clearGoal?: boolean; clearStuck?: boolean } = {},
) {
  if (state.creating) return;
  if (!goal.trim()) return;
  state.creating = true;
  if (el.create) el.create.disabled = true;
  if (el.stuckBtn) el.stuckBtn.disabled = true;
  setError();
  setStuckError();
  setStatus(mode === "write" ? "正在创建可写任务…" : "正在交给值守…");
  try {
    const payload: Record<string, unknown> = { goal: goal.trim(), mode };
    if (context?.trim()) payload.context = context.trim();
    const data = await postJSON<WatchCreateResponse>("/api/agent/watch/tasks", payload);
    if (options.clearGoal && el.goal) el.goal.value = "";
    if (options.clearStuck && el.stuckInput) el.stuckInput.value = "";
    state.selectedId = data.task.id;
    state.detail = null;
    state.detailSig = "";
    state.lastApprovalKey = "";
    el.tasksPane?.classList.add("has-detail");
    if (el.back) el.back.hidden = false;
    setTab("tasks");
    toast(mode === "write" ? "可写任务已进入队列，遇到写操作会请求批准" : "任务已进入项目值守队列");
    await loadList();
    await loadDetail(data.task.id);
    startPolling();
  } catch (err) {
    const message = errorMessage(err);
    if (options.clearStuck) {
      setStuckError(message);
      setStatus("求助任务创建失败", true);
    } else {
      setError(message);
      setStatus("创建任务失败", true);
    }
  } finally {
    state.creating = false;
    if (el.create) el.create.disabled = false;
    if (el.stuckBtn) el.stuckBtn.disabled = false;
  }
}

async function createTask() {
  if (!el.goal) return;
  const goal = el.goal.value.trim();
  if (!goal) {
    setError("先写一个任务目标。");
    el.goal.focus();
    return;
  }
  const mode = state.mode;
  if (
    mode === "write" &&
    !(await askConfirm(
      "这是可写任务：值守可以修改工作区文件、运行命令和测试。每个写/执行动作都会停下来等你批准。继续创建？",
      { title: "创建可写值守任务", confirmLabel: "继续创建" },
    ))
  ) {
    return;
  }
  await submitTask(goal, mode, undefined, { clearGoal: true });
}

async function askForHelp() {
  if (!el.stuckInput || state.askingHelp || state.creating) return;
  const description = el.stuckInput.value.trim();
  if (!description) {
    setStuckError("先用一句话说你卡在哪，例如“保存按钮点了没反应”。");
    el.stuckInput.focus();
    return;
  }
  state.askingHelp = true;
  if (el.stuckBtn) el.stuckBtn.disabled = true;
  setStuckError();
  refreshContext();
  const context = serializeContext();
  const goal = `用户在当前界面卡住了，请先判断卡点，再给出下一步。\n\n用户描述：${description}`;
  try {
    await submitTask(goal, "read", context, { clearStuck: true });
  } finally {
    state.askingHelp = false;
    if (el.stuckBtn) el.stuckBtn.disabled = false;
  }
}

async function cancelTask(id: string) {
  if (!id) return;
  if (!(await askConfirm("取消这个项目值守任务？当前运行会被停止。", { title: "取消值守任务", confirmLabel: "取消任务" }))) return;
  setStatus("正在取消…");
  try {
    await postJSON(`/api/agent/watch/tasks/${encodeURIComponent(id)}/cancel`, {});
    toast("任务已取消");
    await loadList();
    if (state.selectedId === id) await loadDetail(id);
  } catch (err) {
    setError(errorMessage(err));
    setStatus("取消失败", true);
  }
}

function updateAutoApproveButton() {
  if (!el.autoApprove) return;
  el.autoApprove.textContent = state.autoApprove ? "自动批准：开" : "自动批准：关";
  el.autoApprove.classList.toggle("is-on", state.autoApprove);
  el.autoApprove.setAttribute("aria-pressed", String(state.autoApprove));
  el.autoApprove.title = state.autoApprove
    ? "已信任项目值守：写文件和命令会直接执行；点此恢复逐次批准"
    : "开启后，项目值守的写文件和命令会直接执行，不再逐次询问；只在本页打开时生效";
}

function setAutoApprove(on: boolean) {
  state.autoApprove = on;
  if (on) state.autoTried.clear();
  try {
    localStorage.setItem(AUTO_APPROVE_KEY, on ? "1" : "0");
  } catch {
    // 忽略隐私模式下的存储失败。
  }
  updateAutoApproveButton();
  if (on) {
    toast("已信任项目值守：写文件和命令会直接执行。");
    void autoApprovePending();
  } else {
    toast("已关闭自动批准，写操作会再次逐次确认。");
  }
  if (state.selectedId) renderDetail();
}

function autoApprovePending() {
  if (!state.autoApprove || !state.detail || state.decidingApproval) return;
  const approval = (state.detail.approvals || []).find(
    (item: any) => !state.autoTried.has(item.approval_id),
  );
  if (!approval) return;
  state.autoTried.add(approval.approval_id);
  void decideApproval(approval.run_id, approval.approval_id, true, true);
}

async function decideApproval(
  runId: string,
  approvalId: string,
  approve: boolean,
  quiet = false,
) {
  if (!runId || !approvalId || state.decidingApproval) return;
  state.decidingApproval = true;
  setError();
  setStatus(approve ? "正在批准…" : "正在拒绝…");
  try {
    await postJSON(
      `/api/agent/runs/${encodeURIComponent(runId)}/approvals/${encodeURIComponent(approvalId)}`,
      { approve },
    );
    if (!quiet) toast(approve ? "已批准，值守继续" : "已拒绝，任务已停止");
    await loadList();
    if (state.selectedId) await loadDetail(state.selectedId);
  } catch (err) {
    setError(errorMessage(err));
    setStatus(approve ? "批准失败" : "拒绝失败", true);
    if (quiet) {
      state.autoApprove = false;
      try {
        localStorage.setItem(AUTO_APPROVE_KEY, "0");
      } catch {
        // 忽略隐私模式下的存储失败。
      }
      updateAutoApproveButton();
      if (state.selectedId) renderDetail();
      toast("自动批准失败，已切回逐次确认。", true);
    }
  } finally {
    state.decidingApproval = false;
    if (state.autoApprove) autoApprovePending();
  }
}


  return { submitTask, createTask, askForHelp, cancelTask, updateAutoApproveButton, setAutoApprove, autoApprovePending, decideApproval };
}