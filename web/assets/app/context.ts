// 工作台 · 上下文预算与右栏注入卡片
import { escapeAttr, escapeHtml, postJSON } from "./api.ts";
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import { chatPath, contextWorldActivation } from "./format.ts";
import { renderChatHeader } from "./render.ts";
import { renderMemoryInjected } from "./memory.ts";

export function renderRailContext() {
  const entries = state.worldEntries || [];
  const disabled = new Set(state.chatSettings?.disabled_world_info || []);
  const active = entries.filter((entry: any) => !entry.disable && !disabled.has(entry.uid));
  const activated = contextWorldActivation();
  $("#worldCountLabel").textContent = activated == null ? "本场可用" : "已扫描";
  $("#worldActiveLabel").textContent =
    activated == null ? `${active.length} 条可用` : `${activated} 条激活`;
  const chips = (state.context
    ? (state.context.activated_world_info || []).map((item: any) => item.label)
    : active.slice(0, 3).map((entry: any) => entry.comment || (entry.key || [])[0] || `条目 ${entry.uid}`)
  ).slice(0, 3);
  $("#worldChips").innerHTML = chips.length
    ? chips.map((chip: any) => `<span class="chip" title="${escapeAttr(chip)}">${escapeHtml(chip)}</span>`).join("")
    : '<span class="chip">暂无激活条目</span>';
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

  if (!data) {
    [usedEl, maxEl, remainingEl, percentEl, tokenText].forEach((el: any) => { if (el) el.textContent = "—"; });
    ["#ctxSystem", "#ctxMemory", "#ctxWorld", "#ctxHistory"].forEach((selector: any) => {
      const el = $(selector);
      if (el) el.style.width = "0%";
    });
    ["#ctxSystemText", "#ctxMemoryText", "#ctxWorldText", "#ctxHistoryText"].forEach((selector: any) => {
      const el = $(selector);
      if (el) el.textContent = "—";
    });
    if (hint) hint.textContent = "输入消息后计算";
    if (meterFill) meterFill.style.width = "0%";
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
    if (stats.dropped_history) notes.push(`已裁剪 ${stats.dropped_history} 条最旧历史`);
    if (stats.examples_trimmed) notes.push(`示例超预算，已丢 ${stats.examples_trimmed} 段`);
    hint.textContent = notes.length ? notes.join("；") : "按当前聊天历史估算";
    hint.classList.toggle("warn", notes.length > 0 || percent >= 90);
  }

  const segments = [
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
}

export async function refreshContext(immediate: any = false) {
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
      state.context = await postJSON(`${chatPath()}/context`, {
        user_input: $("#composerInput")?.value || "",
        author_note: $("#setAuthorNote")?.value?.trim() || null,
      });
      state.memoryInjected = state.context.memory || [];
      renderContext();
      renderMemoryInjected();
      renderRailContext();
      renderChatHeader();
    } catch (err: any) {
      state.context = null;
      renderContext();
      renderChatHeader();
    }
  };
  if (immediate) return run();
  state.contextTimer = setTimeout(run, 550);
}
