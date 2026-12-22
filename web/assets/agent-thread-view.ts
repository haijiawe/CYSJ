// Agent 工作台 · 线程视图、侧栏、新会话与流式预览。
import { EVENTS } from "./events.ts";
import { toast } from "./shared.ts";
import { el } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import { renderApprovals, renderHistory } from "./agent-render.ts";
import { renderComposerHint, renderComposerPrimary, renderComposerQueue } from "./agent-composer.ts";
import { clearComposerAttachments } from "./agent-composer.ts";
import { focusComposer, setComposerText } from "./agent-composer-input.ts";
import { resetConversation } from "./agent-conversation.ts";
import { setPageStatus } from "./agent-browser-dock.ts";
export function toggleSidebar(open: boolean) {
  if (!el.agentBody) return;
  el.agentBody.classList.toggle("sidebar-open", open);
  if (el.sidebarScrim) el.sidebarScrim.hidden = !open;
  if (el.historyToggle) el.historyToggle.setAttribute("aria-expanded", String(open));
}

export function setThreadForRun(goal: string) {
  if (el.threadEmpty) el.threadEmpty.hidden = true;
  if (el.goalMessage) el.goalMessage.hidden = false;
  if (el.goalMessageText) el.goalMessageText.textContent = goal || "";
  if (el.agentTurn) el.agentTurn.hidden = false;
}

/** 运行中被采纳的插话：在对话区补一条用户气泡，标出它是中途插的。 */
export function appendSteerNote(text: string): void {
  const host = el.goalMessage?.parentElement;
  const body = String(text || "").trim();
  if (!host || !body) return;
  const node = document.createElement("div");
  node.className = "message user-message thread-steer";
  const avatar = document.createElement("div");
  avatar.className = "message-avatar";
  avatar.setAttribute("aria-hidden", "true");
  avatar.textContent = "插";
  const content = document.createElement("div");
  content.className = "message-content";
  const paragraph = document.createElement("p");
  paragraph.textContent = body;
  const tag = document.createElement("small");
  tag.className = "thread-steer-tag";
  tag.textContent = "运行中插话";
  content.append(paragraph, tag);
  node.append(avatar, content);
  const turn = el.agentTurn;
  host.insertBefore(node, turn && host.contains(turn) ? turn : null);
  el.agentThread?.scrollTo({ top: el.agentThread.scrollHeight, behavior: "smooth" });
}

export function startNewChat() {
  if (state.streaming) {
    toast("当前任务还在执行，先停止或等它结束。", true);
    return;
  }
  if (document.querySelector(".app.creator-from-agent")) {
    document.dispatchEvent(new CustomEvent(EVENTS.openAgent));
  }
  state.epoch += 1;
  state.run = null;
  state.runId = null;
  state.selectedRunId = null;
  state.queued = [];
  state.lastFailure = null;
  state.pendingSubmit = null;
  renderComposerQueue();
  state.pendingApprovals.clear();
  state.approvalErrors.clear();
  state.cancelRequested = false;
  resetConversation();
  el.traceList.innerHTML = "";
  el.answerPanel.hidden = true;
  el.traceMeta.hidden = true;
  el.traceEmpty.hidden = true;
  el.threadEmpty.hidden = false;
  el.goalMessage.hidden = true;
  el.agentTurn.hidden = true;
  el.traceTitle.textContent = "新任务";
  el.traceSub.textContent = "给助手一个目标，它会拆解步骤、调用工具，写操作会先请你批准。";
  el.traceSub.hidden = true;
  setComposerText("");
  if (state.attachments.length) clearComposerAttachments(false);
  setPageStatus("准备就绪", "ok");
  setStreamingUi(false);
  renderApprovals();
  toggleSidebar(false);
  focusComposer();
}

export async function copyAnswer() {
  const text = (el.answerBody.textContent || "").trim();
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    toast("回答已复制。");
  } catch {
    toast("复制失败，请手动选择文本。", true);
  }
}

export function setStreamingUi(streaming: boolean) {
  // 运行中在发送键旁边单独立一颗停止键（参考实现的 stop + primary 并存），
  // 主键留给「排队发送 / 继续」，不再一个人兼两种意思。
  el.cancelBtn.hidden = !(streaming || state.pendingSubmit);
  el.cancelBtn.disabled = state.cancelRequested;
  el.cancelTraceBtn.hidden = !state.runId || !(state.run?.status === "running" || streaming);
  el.cancelTraceBtn.disabled = state.cancelRequested;
  el.resumeBtn.hidden = streaming || !state.runId || state.run?.status !== "running";
  el.cancelBtn.textContent = state.cancelRequested ? "正在停止…" : "停止";
  el.cancelTraceBtn.textContent = state.cancelRequested ? "正在停止…" : "停止";
  renderComposerPrimary();
  renderComposerHint();
  renderHistory();
}

export function clearStreamPreview() {
  state.streamText = "";
  el.answerBody.replaceChildren();
  el.answerPanel.hidden = true;
}

let streamScrollFrame = 0;

export function scheduleStreamScroll() {
  if (streamScrollFrame) return;
  streamScrollFrame = requestAnimationFrame(() => {
    streamScrollFrame = 0;
    el.agentThread?.scrollTo({ top: el.agentThread.scrollHeight, behavior: "auto" });
  });
}

export function pushStreamText(text: string) {
  const piece = String(text || "");
  if (!piece) return;
  if (!state.streamText) {
    el.answerPanel.hidden = false;
    el.answerStatus.textContent = "生成中";
    el.answerStatus.className = "status-chip running";
    setPageStatus("生成中", "busy");
    // 首个 token 才清空旧答复；后续只追加文本节点，避免每来一个 token
    // 都把整段字符串重新写回 DOM。
    el.answerBody.replaceChildren();
  }
  state.streamText += piece;
  el.answerBody.append(document.createTextNode(piece));
  scheduleStreamScroll();
}


