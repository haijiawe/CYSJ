// 工作台 · 发送、SSE 读取与停止生成
import { errorMessage, isAbortError, apiUrl,
  askToken,
  clearToken,
  escapeHtml,
  firstChar,
  postJSON,
  setStatus,
  toast,
  withToken, } from "./api.ts";
import { readSSE } from "../sse.ts";
import { state } from "./state.ts";
import { $, $$ } from "./dom.ts";
import { chatPath, effective, formatMessage } from "./format.ts";
import { applyDisplayRules } from "./display-regex.ts";
import { refreshUsage } from "./presets.ts";

interface GenerationEvent {
  type?: string;
  text?: string;
  message?: string;
  activated_world_info?: Array<string | number>;
}
import { persistSettings } from "./settings.ts";
import { loadChat } from "./chats.ts";
import type { MessageWriteResponse } from "./types.ts";
import { composerInstruction } from "./composer-controls.ts";
import {
  appendDelta,
  appendStreamingBubble,
  findAssistantContent,
  findLastAssistantContent,
  lastAssistantIndex,
  renderMessages,
  renderReasoning,
} from "./messages.ts";
import { refreshContext } from "./context.ts";

export function setStreaming(value: boolean) {
  state.streaming = value;
  const send = $("#sendBtn");
  const stop = $("#stopBtn");
  const cont = $("#continueBtn");
  const narrate = $("#narrateBtn");
  const impersonate = $("#impersonateBtn");
  if (send) send.hidden = value;
  if (stop) stop.hidden = !value;
  if (cont) cont.disabled = value;
  if (narrate) narrate.disabled = value;
  if (impersonate) impersonate.disabled = value;
  $("#composerInput").disabled = value;
  $("#chatSelect").disabled = value || !state.character;
  $("#newChatBtn").disabled = value;
  $$<HTMLButtonElement>(".msg-action").forEach((button) => { button.disabled = value; });
  const generate = $("#summarizeMemoryBtn");
  if (generate) generate.disabled = value || state.memoryGenerating || !state.character || !state.chatId;
  const extract = $("#extractMemoryBtn");
  if (extract) extract.disabled = value || state.memoryExtracting || !state.character || !state.chatId;
  setStatus(value ? (state.sceneMode === "group" ? "演出中" : "思考中") : state.server ? `${state.server.model} · 已连接` : "已连接", false);
}

export function stopGeneration() {
  if (!state.streaming) return;
  state.controller?.abort();
  setStatus("已停止", false);
  toast("已停止生成");
}

export async function insertNarration() {
  if (state.streaming || !state.character || !state.chatId || !state.chatReady) return;
  const input = $("#composerInput");
  const text = input.value.trim();
  if (!text) {
    toast("先在输入框写下旁白内容。", true);
    return;
  }
  if (!(await persistSettings(false))) return;
  try {
    const written = await postJSON<MessageWriteResponse>(`${chatPath()}/messages/system`, { text });
    // 旁白只往列表尾部追加一条，不回整份会话：会话上万条时整份回传会明显卡一下。
    if (written?.message && state.chat) {
      state.chat.messages = [...(state.chat.messages || []), written.message];
      state.chatTotal = written.total;
    }
    input.value = "";
    renderMessages();
    refreshContext(true);
    toast("旁白已插入");
  } catch (err: unknown) {
    toast(`插入旁白失败：${errorMessage(err)}`, true);
  }
}

export async function send(mode = "normal", regenerateIndex: number | null = null) {
  if (state.streaming || state.memoryGenerating || !state.character || !state.chatId || !state.chatReady) return;
  const input = $("#composerInput");
  const text = input.value.trim();
  if (mode === "normal" && !text) {
    toast("先写点什么，或者点“继续”。", true);
    return;
  }
  if (mode === "regenerate" && !Number.isInteger(regenerateIndex)) {
    regenerateIndex = lastAssistantIndex();
  }

  if (!(await persistSettings(false))) return;
  state.controller = new AbortController();
  setStreaming(true);

  let target: Element | null = null;
  let normalRow: HTMLElement | null = null;
  if (mode === "normal") {
    renderMessages();
    if (state.composerMode === "novel") {
      const page = $("#messages .novel-page");
      if (page) {
        const userRow = document.createElement("div");
        userRow.className = "novel-user";
        userRow.innerHTML = `<span class="novel-user-label">你</span><div class="novel-user-text">${formatMessage(applyDisplayRules(text, true))}</div>`;
        page.insertBefore(userRow, page.querySelector(".novel-choices"));
      }
    } else {
      const userRow = document.createElement("div");
      userRow.className = "msg user";
      userRow.innerHTML = `
          <span class="msg-avatar avatar-fallback">${escapeHtml(firstChar(effective("user_name") || "旅"))}</span>
          <div class="msg-body">
            <div class="msg-top"><span class="msg-time">刚刚</span><span class="msg-name">${escapeHtml(effective("user_name") || "User")}</span></div>
            <div class="bubble"><span class="bubble-content">${formatMessage(applyDisplayRules(text, true))}</span></div>
          </div>`;
      $("#messages").appendChild(userRow);
    }
    normalRow = appendStreamingBubble();
    if (!normalRow) {
      setStreaming(false);
      return;
    }
    target = normalRow.querySelector(".bubble-content");
    input.value = "";
    refreshContext(true);
  } else {
    target = mode === "regenerate"
      ? findAssistantContent(Number(regenerateIndex))
      : findLastAssistantContent();
    if (!target) {
      setStreaming(false);
      toast("没有可继续或重新生成的回复。", true);
      return;
    }
    if (mode === "regenerate") {
      target.innerHTML = "";
    }
  }

  const body = {
    character_id: state.character!.id,
    chat_id: state.chatId,
    user_input: mode === "normal" ? text : "",
    mode,
    regenerate_index: mode === "regenerate" ? regenerateIndex : null,
    author_note: [
      $("#setAuthorNote")?.value?.trim() || "",
      composerInstruction(),
    ].filter(Boolean).join("\n\n") || null,
    novel: state.composerMode === "novel",
  };

  try {
    const res = await fetch(
      apiUrl("api/generate"),
      withToken({
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(body),
        signal: state.controller.signal,
      }),
    );
    if (res.status === 401) {
      clearToken();
      if (await askToken()) throw new Error("令牌已填好，请再点一次发送");
      throw new Error("需要访问令牌");
    }
    if (!res.ok) {
      let message = `${res.status} ${res.statusText}`;
      try { message = (await res.json()).error || message; } catch {}
      throw new Error(message);
    }
    await readSSE<GenerationEvent>(res, (event) => {
      if (!target) return;
      if (event.type === "reasoning") {
        renderReasoning(target, event.text || "");
      } else if (event.type === "delta") {
        appendDelta(target, event.text || "");
      } else if (event.type === "done") {
        toast("生成完成");
        // 世界书 automationId 由快捷回复模块监听；用事件解耦，避免
        // generate ↔ quick 互相 import 形成环。
        window.dispatchEvent(
          new CustomEvent("dimworld:world-info-activated", {
            detail: { uids: event.activated_world_info || [] },
          }),
        );
      } else if (event.type === "error") {
        throw new Error(event.message || "生成失败");
      }
    });
    setStreaming(false);
    await loadChat(state.character!.id, state.chatId);
  } catch (err: unknown) {
    if (isAbortError(err)) {
      setStreaming(false);
      await loadChat(state.character!.id, state.chatId).catch((err: unknown) => console.warn("后台操作失败", err));
      return;
    }
    setStreaming(false);
    const failedTarget = target;
    if (failedTarget && !failedTarget.textContent?.trim()) failedTarget.textContent = "（生成失败）";
    toast(`生成失败：${errorMessage(err)}`, true);
    await loadChat(state.character!.id, state.chatId).catch((err: unknown) => console.warn("后台操作失败", err));
  } finally {
    state.controller = null;
    if (!$("#stopBtn").hidden) setStreaming(false);
    refreshUsage().catch((err: unknown) => console.warn("后台操作失败", err));
  }
}

// 对齐酒馆 /impersonate：AI 以玩家口吻代写下一句。结果不写进聊天记录，
// 生成完成后塞进输入框，让玩家改完自己发。
export async function impersonate(instruction: string | null = null) {
  if (state.streaming || state.memoryGenerating) return;
  if (state.composerMode === "novel") {
    toast("互动小说模式不支持代写。", true);
    return;
  }
  const group = state.sceneMode === "group" ? state.scene?.group : null;
  if (group) {
    if (!state.groupChatId) {
      const { newSceneChat } = await import("./scenes.ts");
      await newSceneChat();
      if (!state.groupChatId) return;
    }
  } else if (!state.character || !state.chatId || !state.chatReady) {
    return;
  }
  if (!group && !(await persistSettings(false))) return;
  const input = $("#composerInput");
  state.controller = new AbortController();
  setStreaming(true);
  setStatus("代写中…", false);
  let draft = "";
  try {
    const endpoint = group
      ? apiUrl(`api/groups/${encodeURIComponent(group.id)}/chats/${encodeURIComponent(state.groupChatId)}/generate`)
      : apiUrl("api/generate");
    const payload = group
      ? {
          speaker_id: null,
          user_input: "",
          continue_group: false,
          author_note: null,
          impersonate: true,
          impersonate_instruction: instruction,
        }
      : {
          character_id: state.character!.id,
          chat_id: state.chatId,
          user_input: "",
          mode: "impersonate",
          regenerate_index: null,
          impersonate_instruction: instruction,
          // 不带输入区的临时舞台指令，只沿用会话里保存的作者注。
          author_note: null,
          novel: false,
        };
    const res = await fetch(
      endpoint,
      withToken({
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(payload),
        signal: state.controller.signal,
      }),
    );
    if (res.status === 401) {
      clearToken();
      if (await askToken()) throw new Error("令牌已填好，请再点一次代写");
      throw new Error("需要访问令牌");
    }
    if (!res.ok) {
      let message = `${res.status} ${res.statusText}`;
      try { message = (await res.json()).error || message; } catch {}
      throw new Error(message);
    }
    await readSSE<GenerationEvent>(res, (event) => {
      if (event.type === "done") {
        draft = event.text || "";
      } else if (event.type === "error") {
        throw new Error(event.message || "代写失败");
      }
    });
    setStreaming(false);
    if (draft.trim()) {
      input.value = draft;
      input.focus();
      input.setSelectionRange(input.value.length, input.value.length);
      toast("已代写，改完点发送");
    }
  } catch (err: unknown) {
    setStreaming(false);
    if (isAbortError(err)) return;
    toast(`代写失败：${errorMessage(err)}`, true);
  } finally {
    state.controller = null;
    if (!$("#stopBtn").hidden) setStreaming(false);
    refreshUsage().catch((err: unknown) => console.warn("后台操作失败", err));
  }
}
