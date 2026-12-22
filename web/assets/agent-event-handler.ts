// Agent 工作台 · 运行流事件处理：启动、推理步骤、token、工具进度、审批与结束。
import { trustedHtml, toast } from "./shared.ts";
import { statusLabel } from "./agent-text.ts";
import { el } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import { appendStep, renderAnswerBody, renderApprovals, renderRun, traceMetaHtml } from "./agent-render.ts";
import { rememberProtocol, rememberRun } from "./agent-conversation.ts";
import { setComposerText } from "./agent-composer-input.ts";
import { appendSteerNote, clearStreamPreview, pushStreamText, setStreamingUi } from "./agent-thread-view.ts";
import { setBrowserDock, setPageStatus } from "./agent-browser-dock.ts";
import { clearComposerAttachments, syncComposerState } from "./agent-composer.ts";
import type { AgentStreamEvent } from "./agent-types.ts";

export interface AgentEventDeps {
  emitAgentVoiceEvent: (name: string, detail?: Record<string, unknown>) => void;
  loadHistory: () => void | Promise<void>;
  flushQueue: () => void;
}

export function createAgentEventHandler(deps: AgentEventDeps) {
  const { emitAgentVoiceEvent, loadHistory, flushQueue } = deps;
function handleEvent(event: AgentStreamEvent) {
  if (!event || typeof event !== "object") return;
  // 只接受当前运行的迟到事件；epoch 负责跨运行隔离，run_id 负责同一流内的归属。
  if (event.type !== "started" && event.run_id && state.runId && event.run_id !== state.runId) {
    return;
  }
  switch (event.type) {
    case "started": {
      state.runId = event.run_id;
      state.selectedRunId = event.run_id;
      state.streamText = "";
      rememberProtocol(event.run_id, el.protocol.value);
      if (state.run) {
        state.run.id = event.run_id;
        state.run.goal = event.goal || state.run.goal;
        state.run.started_at_ms = event.started_at_ms || state.run.started_at_ms;
      }
      el.traceTitle.textContent = event.goal || el.traceTitle.textContent;
      el.traceSub.textContent = event.resumed
        ? "正在恢复上次执行，从已有轨迹继续。"
        : "正在执行：步骤会实时追加，写操作会暂停等待你的确认。";
      el.traceSub.hidden = false;
      el.traceMeta.hidden = false;
      el.traceMeta.innerHTML = trustedHtml(traceMetaHtml(state.run || { id: "", goal: event.goal || "", status: "running", steps: [], usage: {} }));
      state.browserToolActive = false;
      if (!event.resumed && state.attachments.length) clearComposerAttachments(true);
      if (!event.resumed) {
        // 草稿已经变成一条运行，输入框回到空；目标原文留在轨迹标题里。
        setComposerText("");
      }
      setStreamingUi(true);
      setPageStatus("运行中", "busy");
      emitAgentVoiceEvent("cysj:agent-started", { run_id: event.run_id, goal: event.goal || "" });
      break;
    }
    case "steered": {
      appendSteerNote(String(event.text || ""));
      break;
    }
    case "step":
      clearStreamPreview();
      if (event.step) appendStep(event.step);
      if (event.step?.action?.type === "finish") {
        el.answerPanel.hidden = false;
        el.answerStatus.textContent = "已完成";
        el.answerStatus.className = "status-chip completed";
        renderAnswerBody(event.step.action.answer || "");
      }
      break;
    case "token":
      pushStreamText(event.text || "");
      break;
    case "token_reset":
      clearStreamPreview();
      break;
    case "progress": {
      const rawStep = Number(event.step);
      const stepNo = Number.isFinite(rawStep) ? rawStep + 1 : "?";
      const tool = String(event.tool || "").trim();
      const browserTool = tool.startsWith("browser.");
      if (event.phase === "tool" && browserTool) {
        state.browserToolActive = true;
        setBrowserDock(true);
      } else if (state.browserToolActive) {
        state.browserToolActive = false;
      }
      el.traceSub.hidden = false;
      if (event.phase === "tool" && tool) {
        el.traceSub.textContent = `第 ${stepNo} 步 · 正在执行 ${tool}`;
        setPageStatus("执行工具", "busy");
      } else {
        el.traceSub.textContent = `第 ${stepNo} 步 · 模型思考中`;
        setPageStatus("思考中", "busy");
      }
      break;
    }
    case "approval_required": {
      if (!event.approval_id) break;
      state.pendingApprovals.set(event.approval_id, event);
      renderApprovals();
      const card = [...el.approvalList.querySelectorAll("[data-approval-card]")].find(
        (node) => (node as HTMLElement).dataset.approvalCard === event.approval_id,
      );
      card?.scrollIntoView({ block: "nearest" });
      setPageStatus("等待审批", "busy");
      emitAgentVoiceEvent("cysj:agent-approval", { ...event });
      break;
    }
    case "finished": {
      const run = event.run;
      const submitted = state.pendingSubmit;
      state.streaming = false;
      state.pendingSubmit = null;
      state.cancelRequested = false;
      state.browserToolActive = false;
      state.pendingApprovals.clear();
      state.approvalErrors.clear();
      // 只有真的失败/耗尽才给"继续"，主动取消不该被当成可重试。
      const retryable = run ? run.status === "failed" || run.status === "max_steps" || run.status === "max_tool_calls" || run.status === "timeout" : false;
      if (retryable && submitted) state.lastFailure = { body: submitted.body, label: submitted.label };
      else if (!run || run.status === "completed") state.lastFailure = null;
      if (run) {
        rememberRun(run);
        renderRun(run);
      } else {
        setStreamingUi(false);
      }
      setPageStatus(statusLabel(run?.status), run?.status === "completed" ? "ok" : "error");
      renderApprovals();
      void loadHistory();
      syncComposerState();
      flushQueue();
      emitAgentVoiceEvent("cysj:agent-finished", { run });
      break;
    }
    case "error": {
      const submitted = state.pendingSubmit;
      state.streaming = false;
      state.pendingSubmit = null;
      state.browserToolActive = false;
      setStreamingUi(false);
      if (submitted) state.lastFailure = { body: submitted.body, label: submitted.label };
      const message = event.message || "运行异常";
      if (state.run) {
        state.run.status = "failed";
        state.run.error = message;
        renderRun(state.run);
      }
      setPageStatus("运行异常", "error");
      toast(message, true);
      syncComposerState();
      flushQueue();
      emitAgentVoiceEvent("cysj:agent-error", { message });
      break;
    }
    default:
      break;
  }
}


  return { handleEvent };
}