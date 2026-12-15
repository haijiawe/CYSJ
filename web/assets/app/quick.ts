// 快捷回复执行器：把一条按钮从“填字”升级成可执行的轻量命令。
// 只覆盖聊天页真正需要的动作，不引入完整的 STscript。
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import { errorMessage, toast } from "./api.ts";
import { send } from "./generate.ts";
import { changeSwipe } from "./actions.ts";
import type { QuickReply } from "./types.ts";

function insertAtCursor(text: string) {
  const input = $("#composerInput") as HTMLTextAreaElement;
  const start = input.selectionStart ?? input.value.length;
  const end = input.selectionEnd ?? input.value.length;
  input.value = `${input.value.slice(0, start)}${text}${input.value.slice(end)}`;
  input.selectionStart = input.selectionEnd = start + text.length;
  input.focus();
  input.dispatchEvent(new Event("input"));
}

function lastAssistantIndex() {
  const messages = state.chat?.messages || [];
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    const message = messages[index];
    // 列表只装最近一段，换候选要的是整份会话里的下标。
    if (!message?.is_user && !message?.is_system) return state.chatBase + index;
  }
  return null;
}

function parseLine(line: string) {
  const text = line.trim();
  if (!text || text.startsWith("#")) return null;
  const slash = text.match(/^\/([a-zA-Z][\w-]*)\s*(.*)$/);
  if (slash) return { name: slash[1].toLowerCase(), rest: slash[2].trim() };
  const plain = text.match(/^([a-zA-Z][\w-]*)\s*[:：]\s*(.*)$/);
  if (plain) return { name: plain[1].toLowerCase(), rest: plain[2].trim() };
  return { name: "insert", rest: text };
}

async function runLine(line: string) {
  const parsed = parseLine(line);
  if (!parsed) return;
  const { name, rest } = parsed;
  if (name === "send") {
    if (!rest) throw new Error("send 后面要写内容");
    const input = $("#composerInput") as HTMLTextAreaElement;
    input.value = rest;
    input.dispatchEvent(new Event("input"));
    await send("normal");
    return;
  }
  if (name === "insert") {
    if (rest) insertAtCursor(rest);
    return;
  }
  if (name === "regenerate") {
    await send("regenerate");
    return;
  }
  if (name === "continue") {
    await send("continue");
    return;
  }
  if (name === "swipe") {
    const index = lastAssistantIndex();
    if (index === null) throw new Error("没有可切换的回复");
    const direction = rest.toLowerCase().startsWith("left") || rest === "-1" ? -1 : 1;
    await changeSwipe(index, direction);
    return;
  }
  if (name === "toast") {
    if (rest) toast(rest);
    return;
  }
  if (name === "delay" || name === "wait") {
    const ms = Math.max(0, Math.min(30_000, Number(rest) || 0));
    if (ms) await new Promise<void>((resolve) => setTimeout(resolve, ms));
    return;
  }
  throw new Error(`不认识的快捷命令：${name}`);
}

export async function runQuickReply(item: QuickReply) {
  if (!item) return;
  const command = String(item.command || "").trim();
  if (!command) {
    insertAtCursor(String(item.message || ""));
    return;
  }
  for (const line of command.split(/\r?\n/)) {
    try {
      await runLine(line);
    } catch (err: unknown) {
      toast(`快捷回复「${item.label || item.id || ""}」失败：${errorMessage(err)}`, true);
      break;
    }
  }
}

// 世界书条目激活后，按 automationId 找到对应快捷回复并执行。
// 同一个 automationId 在 3 秒内只跑一次，避免常量条目每轮重复触发。
const lastAutomationAt = new Map<string, number>();
export async function runWorldInfoAutomation(uids: number[] | undefined) {
  if (!uids?.length) return;
  const activated = new Set(uids.map((uid) => Number(uid)));
  const automationIds = new Set(
    (state.worldEntries || [])
      .filter((entry) => activated.has(Number(entry.uid)))
      .map((entry) => String(entry.automationId || entry.automation_id || "").trim())
      .filter(Boolean),
  );
  if (!automationIds.size) return;
  const now = Date.now();
  for (const automationId of automationIds) {
    const last = lastAutomationAt.get(automationId) || 0;
    if (now - last < 3000) continue;
    lastAutomationAt.set(automationId, now);
    for (const item of state.quickReplies || []) {
      if (String(item.automation_id || item.automationId || "").trim() !== automationId) continue;
      await runQuickReply(item);
    }
  }
}

window.addEventListener("dimworld:world-info-activated", (event: Event) => {
  const uids = (event as CustomEvent).detail?.uids as number[] | undefined;
  runWorldInfoAutomation(uids).catch((err: unknown) => toast(`世界书自动化失败：${errorMessage(err)}`, true));
});

