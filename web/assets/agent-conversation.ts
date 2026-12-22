// Agent 工作台 · 协议来源与会话上下文持久化。
import type { AgentConversationTurn, AgentRun } from "./agent-types.ts";
import { state } from "./agent-state.ts";
const PROTOCOL_KEY = "dimworld.agent.protocol.";


export function rememberProtocol(runId: string, protocol: string) {
  if (!runId || !protocol) return;
  try {
    localStorage.setItem(`${PROTOCOL_KEY}${runId}`, protocol);
  } catch {
    /* 隐私模式下 localStorage 可能不可写 */
  }
}

export function recallProtocol(runId: string) {
  try {
    return localStorage.getItem(`${PROTOCOL_KEY}${runId}`) || "";
  } catch {
    return "";
  }
}

const CONVERSATION_KEY = "dimworld.agent.conversation";

export function loadConversation(): AgentConversationTurn[] {
  try {
    const raw: unknown = JSON.parse(sessionStorage.getItem(CONVERSATION_KEY) || "[]");
    if (!Array.isArray(raw)) return [];
    return raw
      .filter((item): item is { role: "user" | "assistant"; content: unknown } => (
        Boolean(item)
        && typeof item === "object"
        && ((item as { role?: unknown }).role === "user" || (item as { role?: unknown }).role === "assistant")
      ))
      .map((item) => ({ role: item.role, content: String(item.content || "").trim() }))
      .filter((item) => item.content)
      .slice(-12);
  } catch {
    return [];
  }
}

export function saveConversation() {
  try {
    if (state.conversation.length) {
      sessionStorage.setItem(CONVERSATION_KEY, JSON.stringify(state.conversation.slice(-12)));
    } else {
      sessionStorage.removeItem(CONVERSATION_KEY);
    }
  } catch {
    /* 会话存储不可用时不影响运行 */
  }
}

export function resetConversation() {
  state.conversation = [];
  saveConversation();
}

export function rememberRun(run: AgentRun) {
  if (!run || !run.goal) return;
  const answer = String(run.answer || "").trim();
  if (!answer) return;
  const last = state.conversation[state.conversation.length - 1];
  if (last?.role === "assistant" && last.content === answer) return;
  state.conversation.push({ role: "user", content: String(run.goal).trim() });
  state.conversation.push({ role: "assistant", content: answer });
  state.conversation = state.conversation.slice(-12);
  saveConversation();
}

export function seedConversationFromRun(run: AgentRun) {
  if (!run || !run.goal) {
    resetConversation();
    return;
  }
  const answer = String(run.answer || "").trim();
  state.conversation = answer
    ? [
        { role: "user", content: String(run.goal).trim() },
        { role: "assistant", content: answer },
      ]
    : [{ role: "user", content: String(run.goal).trim() }];
  saveConversation();
}


