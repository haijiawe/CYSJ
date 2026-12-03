// 群聊生成、场景连发、旁白和上下文预览。
import { apiUrl, escapeHtml, postJSON, readSSE, toast, withToken } from './core.js';
import { render } from './groups-view.js';
import { requestUsageRefresh } from '../group-session.js';
import { loadChat } from './groups-data.js';
import { loadGroupMemory } from './groups-memory.js';
export async function previewGroupContext(root, state) {
  if (!state.selectedGroup || !state.selectedGroupChat) {
    toast("先选一个群会话", true);
    return;
  }
  const box = root.querySelector("[data-group-context]");
  const speaker = root.querySelector("[data-group-speaker]")?.value || "";
  const privateTo = root.querySelector("[data-group-private]")?.value || "";
  const input = root.querySelector("[data-group-input]")?.value || "";
  if (box) { box.hidden = false; box.textContent = "构建中…"; }
  try {
    const result = await postJSON(
      `api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(state.selectedGroupChat)}/context`,
      {
        speaker_id: speaker || null,
        user_input: input,
        private_to: privateTo || null,
        continue_group: false,
      },
    );
    if (!box) return;
    const stats = result.stats || {};
    const world = (result.activated_world_info || []).map((item) => item.label).join("、") || "无";
    const memories = result.memory || [];
    box.innerHTML = `<div class="group-context-head"><b>本轮发言者：${escapeHtml(result.speaker_name || result.speaker_id)}</b>
      <span>${escapeHtml(result.private_to ? `悄悄话给 ${result.private_to}` : "公开发言")}</span></div>
      <div class="group-context-row"><span>Token</span><b>${stats.total_tokens ?? "—"} / ${result.budget_tokens ?? "—"}</b></div>
      <div class="group-context-row"><span>激活世界书</span><b>${escapeHtml(world)}</b></div>
      <div class="group-context-row"><span>注入记忆</span><b>${memories.length} 条</b></div>
      ${memories.length ? `<div class="group-context-memory">${memories.slice(0, 8).map((item) => `<div><span>${escapeHtml(item.kind || "记忆")}</span>${escapeHtml(item.text || item.summary || "")}</div>`).join("")}</div>` : ""}`;
  } catch (err) {
    if (box) {
      box.hidden = false;
      box.innerHTML = `<div class="group-context-error">${escapeHtml(err.message)}</div>`;
    }
    toast(err.message, true);
  }
}

export async function insertGroupNarration(root, state) {
  if (!state.selectedGroup || !state.selectedGroupChat) {
    toast("先选一个群会话", true);
    return;
  }
  const input = root.querySelector("[data-group-input]");
  const text = input?.value?.trim();
  if (!text) {
    toast("先在输入框写下旁白内容", true);
    return;
  }
  try {
    state.groupChat = await postJSON(
      `api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(state.selectedGroupChat)}/messages/system`,
      { text },
    );
    input.value = "";
    render(root, state);
    toast("旁白已插入");
  } catch (err) {
    toast(`插入旁白失败：${err.message}`, true);
  }
}

export async function sendGroup(root, state) {
  const speaker = root.querySelector("[data-group-speaker]")?.value || "";
  const privateTo = root.querySelector("[data-group-private]")?.value || "";
  const strategy = state.groupDraft?.speaker_strategy || "manual";
  const input = root.querySelector("[data-group-input]")?.value?.trim();
  if (!speaker && !privateTo && strategy === "manual") { toast("先选本轮发言者", true); return; }
  if (!input) { toast("先写一句话", true); return; }
  const url = apiUrl(`api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(state.selectedGroupChat)}/generate`);
  const button = root.querySelector("[data-action=send-group]");
  if (button) button.disabled = true;
  const bubble = root.querySelector("[data-group-stream]");
  if (bubble) { bubble.hidden = false; bubble.textContent = "…"; }
  try {
    const response = await fetch(url, withToken({
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        speaker_id: privateTo || speaker || null,
        user_input: input,
        private_to: privateTo || null,
      }),
    }));
    if (!response.ok) {
      const body = await response.json().catch(() => ({}));
      throw new Error(body.error || `${response.status} ${response.statusText}`);
    }
    let text = "";
    let reasoning = "";
    await readSSE(response, (event) => {
      if (event.type === "delta") { text += event.text; if (bubble) bubble.textContent = text; }
      if (event.type === "reasoning") {
        reasoning += event.text;
        if (bubble) bubble.textContent = `[思考]\n${reasoning}\n\n${text}`;
      }
      if (event.type === "error") throw new Error(event.message);
    });
    state.groupChat = null;
    state.selectedGroupChat = state.selectedGroupChat;
    await loadChat(root, state);
    await loadGroupMemory(root, state);
    toast("群聊已生成");
  } catch (err) {
    toast(err.message, true);
  } finally {
    if (button) button.disabled = false;
    if (bubble) bubble.hidden = true;
    requestUsageRefresh();
  }
}

export async function sendGroupScene(root, state) {
  const input = root.querySelector("[data-group-input]")?.value?.trim();
  if (!input) { toast("先写一句话", true); return; }
  const url = apiUrl(`api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(state.selectedGroupChat)}/scene`);
  const button = root.querySelector("[data-action=send-group-scene]");
  const bubble = root.querySelector("[data-group-stream]");
  if (button) button.disabled = true;
  if (bubble) {
    bubble.hidden = false;
    bubble.innerHTML = sceneRow("在场", "正在叫在场演员…");
  }
  const lines = [];
  const errors = [];
  const typing = new Set();
  const renderLines = () => {
    if (!bubble) return;
    const rows = lines.map((line) => sceneRow(line.name, line.text));
    if (typing.size) rows.push(sceneRow("正在输入", [...typing].join("、")));
    bubble.innerHTML = rows.join("") || sceneRow("结果", "这轮没人接话。");
  };
  try {
    const response = await fetch(url, withToken({
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ user_input: input, max_messages: 4 }),
    }));
    if (!response.ok) {
      const body = await response.json().catch(() => ({}));
      throw new Error(body.error || `${response.status} ${response.statusText}`);
    }
    await readSSE(response, (event) => {
      if (event.type === "scene_start") {
        const names = (event.cast || []).map((member) => member.name).filter(Boolean);
        if (bubble && names.length) {
          bubble.innerHTML = sceneRow("在场", `${names.join("、")}。有人正在输入…`);
        }
      }
      if (event.type === "actor_start") {
        typing.add(event.speaker_name);
        renderLines();
      }
      if (event.type === "actor_done") {
        typing.delete(event.speaker_name);
        lines.push({ name: event.speaker_name, text: event.text });
        renderLines();
      }
      if (event.type === "actor_pass") {
        typing.delete(event.speaker_name);
        renderLines();
      }
      if (event.type === "scene_done") {
        typing.clear();
        if (bubble) {
          if (lines.length) {
            bubble.innerHTML = lines.map((line) => sceneRow(line.name, line.text)).join("");
          } else {
            bubble.innerHTML = sceneRow("结果", "这轮没人接话。");
          }
        }
        if (Number(event.failed) > 0) toast(`${event.failed} 位演员调用失败，其余照常`, true);
      }
      if (event.type === "error") errors.push(event.message || "生成失败");
    });
    if (errors.length) throw new Error(errors.join("；"));
    state.groupChat = null;
    await loadChat(root, state);
    await loadGroupMemory(root, state);
    toast(lines.length ? `本轮 ${lines.length} 位接话` : "这轮没人接话");
  } catch (err) {
    toast(err.message, true);
  } finally {
    if (button) button.disabled = false;
    if (bubble) bubble.hidden = true;
    requestUsageRefresh();
  }
}

export function sceneRow(label, text) {
  return `<b>${escapeHtml(label)}</b><span>${escapeHtml(text)}</span>`;
}

export async function autoContinue(root, state) {
  if (!state.selectedGroup || !state.selectedGroupChat) {
    toast("先选一个群会话", true);
    return;
  }
  const strategy = state.groupDraft?.speaker_strategy || "manual";
  const speaker = root.querySelector("[data-group-speaker]")?.value || "";
  if (strategy === "manual" && !speaker) {
    toast("手动策略需要先选发言者；也可以把发言策略改成轮转/随机/语义", true);
    return;
  }
  const count = Number(prompt("让 NPC/bot 自动连发几条？", "3"));
  if (!Number.isInteger(count) || count < 1 || count > 10) {
    toast("连发条数需在 1 到 10 之间", true);
    return;
  }
  const button = root.querySelector("[data-action=auto-continue]");
  if (button) button.disabled = true;
  const bubble = root.querySelector("[data-group-stream]");
  const url = apiUrl(`api/groups/${encodeURIComponent(state.selectedGroup)}/chats/${encodeURIComponent(state.selectedGroupChat)}/generate`);
  const delay = Math.max(0, Number(state.groupDraft?.auto_mode_delay_ms) || 0);
  try {
    for (let i = 0; i < count; i += 1) {
      if (i > 0 && delay) await new Promise((resolve) => setTimeout(resolve, delay));
      if (bubble) { bubble.hidden = false; bubble.textContent = `自动连发 ${i + 1}/${count}…`; }
      const response = await fetch(url, withToken({
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          speaker_id: speaker || null,
          user_input: "",
          continue_group: true,
        }),
      }));
      if (!response.ok) {
        const body = await response.json().catch(() => ({}));
        throw new Error(body.error || `${response.status} ${response.statusText}`);
      }
      let roundText = "";
      let roundReasoning = "";
      await readSSE(response, (event) => {
        if (event.type === "delta") {
          roundText += event.text;
          if (bubble) bubble.textContent = `自动连发 ${i + 1}/${count}… ${roundText}`;
        }
        if (event.type === "reasoning") {
          roundReasoning += event.text;
          if (bubble) bubble.textContent = `自动连发 ${i + 1}/${count}… [思考] ${roundReasoning}\n\n${roundText}`;
        }
        if (event.type === "error") throw new Error(event.message);
      });
      await loadChat(root, state, false);
    }
    await loadChat(root, state);
    await loadGroupMemory(root, state);
    toast(`已自动连发 ${count} 条`);
  } catch (err) {
    toast(err.message, true);
  } finally {
    if (button) button.disabled = false;
    if (bubble) bubble.hidden = true;
    requestUsageRefresh();
  }
}
