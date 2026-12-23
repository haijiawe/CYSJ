// Agent 运行队列 · 标签生成、排队与派发。
import { errorMessage, toast } from "./shared.ts";
import { state } from "./agent-state.ts";
import { formBody } from "./agent-run-request.ts";
import type { RunBody } from "./agent-types.ts";

export function createAgentRunQueue(deps: {
  setComposerText: (text: string) => void;
  clearComposerAttachments: () => void;
  renderComposerQueue: () => void;
  syncComposerState: () => void;
  startRun: (kind: string, preset?: { body: RunBody; label: string }) => Promise<void> | void;
}) {
  function runLabel(body: RunBody): string {
    const goal = String(body.goal || "").trim();
    if (goal) return goal;
    const count = body.attachments?.length ?? 0;
    return count ? `附件 ${count} 个` : "";
  }

  /** 运行中按 Enter：目标进队列，等这一轮结束接着发，不打断当前进度。 */
  function enqueueGoal(): void {
    let body: RunBody;
    try {
      body = formBody();
    } catch (err: unknown) {
      toast(errorMessage(err), true);
      return;
    }
    const label = runLabel(body);
    if (!label) return;
    state.queued.push({ id: ++state.submitSeq, label, body });
    deps.setComposerText("");
    deps.clearComposerAttachments();
    deps.renderComposerQueue();
    deps.syncComposerState();
    toast(`已排队：这一轮结束后接着发（${state.queued.length} 条等待）。`);
  }

  function flushQueue(): void {
    if (state.streaming || state.pendingSubmit) return;
    const next = state.queued.shift();
    deps.renderComposerQueue();
    if (!next) return;
    void deps.startRun("new", { body: next.body, label: next.label });
  }

  return { runLabel, enqueueGoal, flushQueue };
}