// Agent 运行中插话：把当前草稿送入正在执行的一轮。
import { errorMessage, postJSON, toast } from "./shared.ts";
import { state } from "./agent-state.ts";
import { el } from "./agent-shell.ts";
import { clearComposerAttachments } from "./agent-composer.ts";
import { setComposerText } from "./agent-composer-input.ts";

export function createAgentSteer(deps: { submitComposer: () => void }) {
  /** 运行中插话：把草稿塞进正在跑的这一轮，改方向，而不是排队等下一轮。 */
  async function steerComposer(): Promise<void> {
    if (!state.streaming) {
      deps.submitComposer();
      return;
    }
    const text = (el.goal?.value ?? "").trim();
    if (!text) {
      toast("运行中插话要先写一句。");
      return;
    }
    const runId = state.pendingSubmit?.runId || state.runId;
    if (!runId) {
      toast("还没拿到这一轮的 id，等第一条事件到了再插话。");
      return;
    }
    try {
      await postJSON(`/api/agent/runs/${encodeURIComponent(runId)}/steer`, { text });
      const hadAttachments = state.attachments.length > 0;
      if (hadAttachments) clearComposerAttachments(true);
      setComposerText("");
      toast(
        hadAttachments
          ? "已插话：附件没跟着走，这一步只送了文字。"
          : "已插话：Agent 下一步就会看见。",
      );
    } catch (err: unknown) {
      toast(`插话没送进去：${errorMessage(err)}`, true);
    }
  }

  return { steerComposer };
}