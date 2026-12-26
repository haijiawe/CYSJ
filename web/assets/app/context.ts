// 工作台 · 上下文预算与右栏注入卡片
import { html, postJSON } from "./api.ts";
import { state } from "./state.ts";
import type { ContextInfo } from "./types.ts";
import { $ } from "./dom.ts";
import { chatPath, contextWorldActivation } from "./format.ts";
import { renderChatHeader } from "./chat-header.ts";
import { renderMemoryInjected } from "./memory.ts";
import { getComposerText } from "./composer-input.ts";

/** 上下文预览只读最后这么多条：长会话整份读要一秒多，而预览只是估算。 */
const CONTEXT_PREVIEW_TAIL = 600;

export function renderRailContext() {
  const entries = state.worldEntries || [];
  const disabled = new Set((state.chatSettings?.disabled_world_info || []).map(Number));
  const active = entries.filter((entry) => !entry.disable && !disabled.has(Number(entry.uid)));
  const activated = contextWorldActivation();
  const countEl = $("#worldCountLabel");
  if (countEl) countEl.textContent = activated == null ? "本场可用" : "已扫描";
  const activeEl = $("#worldActiveLabel");
  if (activeEl) activeEl.textContent =
    activated == null ? `${active.length} 条可用` : `${activated} 条激活`;
  const chips = (state.context
    ? (state.context.activated_world_info || []).map((item) => item.label)
    : active.slice(0, 3).map((entry) => entry.comment || (entry.key || [])[0] || `条目 ${entry.uid}`)
  ).slice(0, 3);
  const chipsEl = $("#worldChips");
  if (chipsEl) chipsEl.innerHTML = html`${chips.length
    ? chips.map((chip) => html`<span class="chip" title="${chip}">${chip}</span>`)
    : html`<span class="chip">暂无激活条目</span>`}`;
  const memoryLabel = $("#memoryActiveLabel");
  if (memoryLabel) memoryLabel.textContent = state.chatSettings?.memory_summary?.trim() ? "已启用" : "未启用";
}

export function renderContext() {
  const data = state.context;
  const usedEl = $("#contextUsed");
  const maxEl = $("#contextMax");
  const remainingEl = $("#contextRemaining");
  const percentEl = $("#contextPercent");
  const hint = $("#contextHint");
  const tokenText = $("#tokenText");
  const meterFill = $("#meterFill");
  const dump = $("#contextDump") as HTMLElement | null;

  if (!data) {
    [usedEl, maxEl, remainingEl, percentEl, tokenText].forEach((el) => { if (el) el.textContent = "—"; });
    ["#ctxSystem", "#ctxMemory", "#ctxWorld", "#ctxHistory"].forEach((selector) => {
      const el = $(selector);
      if (el) el.style.width = "0%";
    });
    ["#ctxSystemText", "#ctxMemoryText", "#ctxWorldText", "#ctxHistoryText"].forEach((selector) => {
      const el = $(selector);
      if (el) el.textContent = "—";
    });
    if (hint) hint.textContent = "输入消息后计算";
    if (meterFill) meterFill.style.width = "0%";
    if (dump) dump.hidden = true;
    return;
  }
  const stats = data.stats || {};
  const budget = data.budget_tokens || state.globalSettings?.max_context || 0;
  const used = stats.total_tokens || 0;
  const percent = budget > 0 ? Math.min(100, Math.round((used / budget) * 100)) : 0;
  if (usedEl) usedEl.textContent = used.toLocaleString();
  if (maxEl) maxEl.textContent = budget.toLocaleString();
  if (remainingEl) remainingEl.textContent = `${Math.max(0, budget - used).toLocaleString()} 剩余`;
  if (percentEl) percentEl.textContent = `${percent}%`;
  if (tokenText) tokenText.textContent = `上下文 ${used.toLocaleString()} / ${budget.toLocaleString()}`;
  if (meterFill) {
    meterFill.style.width = `${percent}%`;
    meterFill.style.background = percent >= 90 ? "linear-gradient(90deg,#8fa98f,#c26445)" : "linear-gradient(90deg,#8fa98f,#d3a566)";
  }
  if (hint) {
    const notes = [];
    if (data.preview_window?.truncated) {
      notes.push(`预览只看最后 ${data.preview_window.shown} 条（共 ${data.preview_window.total} 条）`);
    }
    if (stats.dropped_history) notes.push(`已裁剪 ${stats.dropped_history} 条最旧历史`);
    if (stats.examples_trimmed) notes.push(`示例超预算，已丢 ${stats.examples_trimmed} 段`);
    hint.textContent = notes.length ? notes.join("；") : "按当前聊天历史估算";
    hint.classList.toggle("warn", notes.length > 0 || percent >= 90);
  }

  const segments: Array<[string, number, number]> = [
    ["#ctxSystem", stats.system_tokens || 0, budget],
    ["#ctxMemory", stats.memory_tokens || 0, budget],
    ["#ctxWorld", stats.world_info_tokens || 0, budget],
    ["#ctxHistory", stats.history_tokens || 0, budget],
  ];
  for (const [selector, value, max] of segments) {
    const el = $(selector);
    if (el) el.style.width = max > 0 ? `${Math.min(100, (value / max) * 100)}%` : "0%";
  }
  $("#ctxSystemText").textContent = (stats.system_tokens || 0).toLocaleString();
  $("#ctxMemoryText").textContent = (stats.memory_tokens || 0).toLocaleString();
  $("#ctxWorldText").textContent = (stats.world_info_tokens || 0).toLocaleString();
  $("#ctxHistoryText").textContent = (stats.history_tokens || 0).toLocaleString();

  const messages = data.messages || [];
  if (dump) dump.hidden = messages.length === 0;
  const dumpMeta = $("#contextDumpMeta");
  if (dumpMeta) dumpMeta.textContent = messages.length ? `${messages.length} 条` : "";
  const dumpText = $("#contextDumpText");
  if (dumpText) {
    dumpText.textContent = messages
      .map((message) => `【${message.role || "?"}】\n${(message.content || "").trim()}`)
      .join("\n\n");
  }
}

export async function refreshContext(immediate = false) {
  clearTimeout(state.contextTimer);
  if (state.sceneMode === "group") {
    state.context = null;
    renderContext();
    return;
  }
  const run = async () => {
    if (!state.character || !state.chatId) {
      state.context = null;
      renderContext();
      return;
    }
    try {
      // 长会话整份读要一秒多，而预览只是“这一轮大概会送什么”。
      // 只读最后 600 条，窗口外的部分在提示里标出来。
      const context = await postJSON<ContextInfo>(`${chatPath()}/context?tail=${CONTEXT_PREVIEW_TAIL}`, {
        user_input: getComposerText(),
        author_note: $("#setAuthorNote")?.value?.trim() || null,
      });
      state.context = context;
      state.memoryInjected = context.memory || [];
      renderContext();
      renderMemoryInjected();
      renderRailContext();
      renderChatHeader();
    } catch (err: unknown) {
      state.context = null;
      renderContext();
      renderChatHeader();
    }
  };
  if (immediate) return run();
  state.contextTimer = setTimeout(run, 550);
}
