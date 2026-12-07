// 工作台 · 发送、SSE 读取与停止生成
import {
  apiUrl,
  askToken,
  clearToken,
  escapeHtml,
  firstChar,
  postJSON,
  setStatus,
  toast,
  withToken,
} from "./api.js";
import { readSSE } from "../sse.js";
import { state } from "./state.js";
import { $, $$ } from "./dom.js";
import { chatPath, effective, formatMessage } from "./format.js";
import { refreshUsage } from "./presets.js";
import { persistSettings } from "./settings.js";
import { loadChat } from "./chats.js";
import { composerInstruction } from "./composer-controls.js";
import {
  appendDelta,
  appendStreamingBubble,
  findAssistantContent,
  findLastAssistantContent,
  lastAssistantIndex,
  renderMessages,
  renderReasoning,
} from "./messages.js";
import { refreshContext } from "./context.js";

export function setStreaming(value) {
  state.streaming = value;
  if (!value) {
    $$("#messages .chat-pending").forEach((node) => node.remove());
    $$("#messages .msg.pending").forEach((node) => node.remove());
  }
  const send = $("#sendBtn");
  const stop = $("#stopBtn");
  const cont = $("#continueBtn");
  const narrate = $("#narrateBtn");
  if (send) send.hidden = value;
  if (stop) stop.hidden = !value;
  if (cont) cont.disabled = value;
  if (narrate) narrate.disabled = value;
  $("#composerInput").disabled = value;
  $("#chatSelect").disabled = value || !state.character;
  $("#newChatBtn").disabled = value;
  $$(".msg-action").forEach((button) => { button.disabled = value; });
  const generate = $("#summarizeMemoryBtn");
  if (generate) generate.disabled = value || state.memoryGenerating || !state.character || !state.chatId;
  const extract = $("#extractMemoryBtn");
  if (extract) extract.disabled = value || state.memoryExtracting || !state.character || !state.chatId;
  setStatus(value ? "正在输入…" : state.server ? `${state.server.model} · 已连接` : "已连接", false);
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
    state.chat = await postJSON(`${chatPath()}/messages/system`, { text });
    input.value = "";
    renderMessages();
    refreshContext(true);
    toast("旁白已插入");
  } catch (err) {
    toast(`插入旁白失败：${err.message}`, true);
  }
}

export async function send(mode = "normal", regenerateIndex = null) {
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

  let target = null;
  let normalRow = null;
  if (mode === "normal") {
    renderMessages();
    const userRow = document.createElement("div");
    userRow.className = "msg user";
    userRow.innerHTML = `
        <span class="msg-avatar avatar-fallback">${escapeHtml(firstChar(effective("user_name") || "旅"))}</span>
        <div class="msg-body">
          <div class="msg-top"><span class="msg-time">刚刚</span><span class="msg-name">${escapeHtml(effective("user_name") || "User")}</span></div>
          <div class="bubble"><span class="bubble-content">${formatMessage(text)}</span></div>
        </div>`;
    $("#messages").appendChild(userRow);
    normalRow = appendStreamingBubble();
    target = normalRow.querySelector(".bubble-content");
    input.value = "";
    refreshContext(true);
  } else {
    target = mode === "regenerate"
      ? findAssistantContent(regenerateIndex)
      : findLastAssistantContent();
    if (!target) {
      setStreaming(false);
      toast("没有可继续或重新生成的回复。", true);
      return;
    }
    if (mode === "regenerate") {
      target.innerHTML = "";
      const typing = document.createElement("span");
      typing.className = "typing";
      typing.innerHTML = "<i></i><i></i><i></i>";
      target.parentElement.appendChild(typing);
    }
  }

  const body = {
    character_id: state.character.id,
    chat_id: state.chatId,
    user_input: mode === "normal" ? text : "",
    mode,
    regenerate_index: mode === "regenerate" ? regenerateIndex : null,
    author_note: [
      $("#setAuthorNote")?.value?.trim() || "",
      composerInstruction(),
    ].filter(Boolean).join("\n\n") || null,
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
      if (askToken()) throw new Error("令牌已填好，请再点一次发送");
      throw new Error("需要访问令牌");
    }
    if (!res.ok) {
      let message = `${res.status} ${res.statusText}`;
      try { message = (await res.json()).error || message; } catch (_) {}
      throw new Error(message);
    }
    await readSSE(res, (event) => {
      if (event.type === "delta") {
        appendDelta(target, event.text);
      } else if (event.type === "reasoning") {
        renderReasoning(target, event.text);
      } else if (event.type === "done") {
        const box = target?.closest(".msg-body")?.querySelector(".reasoning-box");
        if (box) {
          if (box.querySelector(".reasoning-content")?.textContent.trim()) box.open = false;
          else box.remove();
        }
        toast("生成完成");
        if (normalRow) normalRow.querySelector(".typing")?.remove();
      } else if (event.type === "error") {
        throw new Error(event.message || "生成失败");
      }
    });
    setStreaming(false);
    await loadChat(state.character.id, state.chatId);
  } catch (err) {
    if (err.name === "AbortError") {
      setStreaming(false);
      await loadChat(state.character.id, state.chatId).catch((err) => console.warn("后台操作失败", err));
      return;
    }
    setStreaming(false);
    if (target && !target.textContent.trim()) target.textContent = "（生成失败）";
    toast(`生成失败：${err.message}`, true);
    await loadChat(state.character.id, state.chatId).catch((err) => console.warn("后台操作失败", err));
  } finally {
    state.controller = null;
    if (!$("#stopBtn").hidden) setStreaming(false);
    refreshUsage().catch((err) => console.warn("后台操作失败", err));
  }
}
