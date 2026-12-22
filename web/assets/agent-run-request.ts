// Agent 工作台 · 运行请求体校验与 SSE 请求封装。
import { apiUrl, askToken, clearToken, readToken, withToken } from "./shared.ts";
import type { AgentRunRequestBody } from "./agent-types.ts";
import { el, isRoleplayRole } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import { composerUploadsPending } from "./agent-composer.ts";
export function validationBody({ requireGoal }: { requireGoal: boolean }) {
  const goal = el.goal.value.trim();
  const readyAttachments = requireGoal
    ? state.attachments.filter((item) => item.status === "ready" && item.id)
    : [];
  if (requireGoal && composerUploadsPending()) {
    throw new Error("还有文件在上传或没传上去，传完再发。");
  }
  if (requireGoal && !goal && !readyAttachments.length) {
    throw new Error("写一句目标，或先添加附件");
  }
  const maxSteps = Number(el.maxSteps.value);
  const maxToolCalls = Number(el.maxToolCalls.value);
  if (!Number.isInteger(maxSteps) || maxSteps < 1 || maxSteps > 24) {
    throw new Error("最大步数必须是 1–24 的整数");
  }
  if (!Number.isInteger(maxToolCalls) || maxToolCalls < 0 || maxToolCalls > 24) {
    throw new Error("最大工具调用必须是 0–24 的整数");
  }
  const roleplay = isRoleplayRole(state.role);
  const body: AgentRunRequestBody = {
    protocol: el.protocol.value,
    max_steps: maxSteps,
    max_tool_calls: maxToolCalls,
    allow_write: roleplay ? true : el.allowWrite.checked,
    allow_network: roleplay ? false : el.allowNetwork.checked,
    allow_process: roleplay ? false : el.allowProcess.checked,
    allow_filesystem: roleplay ? false : el.allowFilesystem.checked,
    auto_repair: roleplay ? false : Boolean(el.autoRepair?.checked),
    max_repair_attempts: 3,
    profile: roleplay ? "roleplay" : (el.profile?.value || "all"),
    role: state.role,
  };
  if (requireGoal) body.goal = goal;
  if (readyAttachments.length) {
    body.attachments = readyAttachments.map((item) => ({ id: String(item.id) }));
  }
  const system = el.system.value.trim();
  if (system) body.system = system;
  const denied = state.tools
    .filter((tool) => state.disabledTools.has(tool.name))
    .map((tool) => tool.name);
  if (denied.length) body.denied_tools = denied;
  const context =
    (typeof window.__dimworldGetAgentContext === "function"
      ? window.__dimworldGetAgentContext()
      : null) ||
    state.context ||
    window.__dimworldAgentContext;
  if (context?.kind === "single" && context.actor_id) {
    body.actor_id = String(context.actor_id);
    if (context.chat_id) body.chat_id = String(context.chat_id);
  }
  if (state.conversation.length) {
    body.history = state.conversation.slice(-12);
  }
  return body;
}

export function formBody() {
  return validationBody({ requireGoal: true });
}

export function resumeBody() {
  return validationBody({ requireGoal: false });
}

export async function requestStream(path: string, body: unknown, signal?: AbortSignal) {
  const options: RequestInit = {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
    signal,
  };
  let res = await fetch(apiUrl(path), withToken(options));
  if (res.status === 401) {
    if (!readToken() && !(await askToken())) throw new Error("需要访问令牌");
    res = await fetch(apiUrl(path), withToken(options));
    if (res.status === 401) {
      clearToken();
      if (!(await askToken())) throw new Error("需要访问令牌");
      res = await fetch(apiUrl(path), withToken(options));
    }
  }
  if (!res.ok) {
    let message = `${res.status} ${res.statusText}`;
    try {
      const payload = await res.json();
      message = payload.error || message;
    } catch {}
    throw new Error(message);
  }
  if (!res.body) throw new Error("服务端没有返回事件流");
  return res;
}


