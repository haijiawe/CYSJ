// Agent 运行控制 · 提交阶段中止、运行取消与当前运行刷新。
import { errorMessage, getJSON, postJSON, toast } from "./shared.ts";
import { state } from "./agent-state.ts";
import { el } from "./agent-shell.ts";
import type { RunBody } from "./agent-types.ts";

export function createAgentRunControl(deps: {
  setStreamingUi: (streaming: boolean) => void;
  setPageStatus: (text: string, tone: string) => void;
  renderComposerPrimary: () => void;
  syncComposerState: () => void;
  loadRun: (id: string) => Promise<void>;
  renderRun: (run: unknown) => void;
}) {
  async function cancelRun() {
    const pending = state.pendingSubmit;
    if (pending) {
      // 提交阶段：本地中止请求；已经拿到 run id 的再通知服务端停下。
      pending.controller.abort();
      const knownId = pending.runId;
      state.pendingSubmit = null;
      state.streaming = false;
      state.cancelRequested = true;
      // 主动停止不是失败，别让"继续"挂在那儿。
      state.lastFailure = null;
      deps.setStreamingUi(false);
      deps.setPageStatus("已停止", "warn");
      el.traceSub.textContent = "已停止：这一次没有发出去。";
      el.traceSub.hidden = false;
      deps.renderComposerPrimary();
      deps.syncComposerState();
      if (knownId) {
        void postJSON(`/api/agent/runs/${encodeURIComponent(knownId)}/cancel`, {}).catch((err: unknown) => { console.warn("后台操作失败，已忽略", err); });
      }
      return;
    }
    const id = state.runId;
    if (!id || state.cancelRequested) return;
    state.cancelRequested = true;
    deps.setStreamingUi(state.streaming);
    deps.setPageStatus("正在取消", "busy");
    try {
      await postJSON(`/api/agent/runs/${encodeURIComponent(id)}/cancel`, {});
      toast("取消请求已提交。");
      if (!state.streaming) await deps.loadRun(id);
    } catch (err: unknown) {
      state.cancelRequested = false;
      deps.setStreamingUi(state.streaming);
      deps.setPageStatus("取消失败", "error");
      toast(`取消失败：${errorMessage(err)}`, true);
    }
  }

  async function refreshSelectedRun() {
    if (!state.runId) return;
    try {
      const run = await getJSON(`/api/agent/runs/${encodeURIComponent(state.runId)}`);
      deps.renderRun(run);
    } catch {}
  }

  return { cancelRun, refreshSelectedRun };
}