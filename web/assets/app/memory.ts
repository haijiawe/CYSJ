// 工作台 · 会话摘要与本轮记忆注入预览。
// 长期记忆的增删改已迁到后台「世界 → 记忆」，这里不再维护记忆库。
import { errorMessage, escapeAttr, escapeHtml, postJSON, toast } from "./api.ts";
import { state } from "./state.ts";
import { $, $$ } from "./dom.ts";
import { chatPath } from "./format.ts";

let memoryScope = "";
let memoryBaseline = "";

function currentMemoryScope() {
  if (state.sceneMode === "group") {
    return `group:${state.scene?.id || ""}:${state.groupChatId || ""}`;
  }
  return `char:${state.character?.id || ""}:${state.chatId || ""}`;
}

// 当前是手动摘要：不会自动删除或改写聊天记录，只把用户写下的
// 事实摘要作为一条 system 消息注入下一轮上下文。
export function renderMemory() {
  const summary = state.chatSettings?.memory_summary ?? "";
  const area = $("#setMemorySummary");
  if (area) {
    const scope = currentMemoryScope();
    const hasDraft = memoryScope === scope && area.value.trim() !== memoryBaseline.trim();
    if (memoryScope !== scope) {
      area.value = summary;
      memoryBaseline = summary;
      memoryScope = scope;
    } else if (summary !== memoryBaseline) {
      // 外部保存/切换会话后更新基线；用户手里还有未保存草稿时保留草稿。
      if (!hasDraft) area.value = summary;
      memoryBaseline = summary;
    }
  }
  const hint = $("#memoryGenerateHint");
  if (hint) hint.textContent = "合并已保存摘要，保留最近 6 条原文";
  const autoSummary = $("#setAutoSummary");
  if (autoSummary) autoSummary.value = String(state.chatSettings?.auto_summarize_after ?? "");
  const autoVector = $("#setAutoVector");
  if (autoVector) autoVector.checked = state.chatSettings?.auto_vector_index !== false;
  const relationshipLog = $("#setRelationshipLog");
  if (relationshipLog) relationshipLog.checked = state.chatSettings?.relationship_log_in_prompt === true;
  updateMemoryMeta();
}

export function memoryDraft() {
  return $("#setMemorySummary")?.value?.trim() || "";
}

export function updateMemoryMeta() {
  const area = $("#setMemorySummary");
  const draft = memoryDraft();
  const saved = (state.chatSettings?.memory_summary || "").trim();
  const count = area?.value?.length || 0;
  const countEl = $("#memoryCharCount");
  if (countEl) countEl.textContent = `${count} / 4000`;
  const badge = $("#memoryBadge");
  if (badge) {
    const dirty = draft !== saved;
    badge.textContent = dirty ? "待保存" : saved ? "已启用" : "未启用";
    badge.classList.toggle("on", !!saved && !dirty);
  }
  const label = $("#memoryActiveLabel");
  if (label) label.textContent = saved ? "已启用" : "未启用";
}

export function setDisabledState() {
  const enabled = !!state.character && !!state.chatId;
  $$("#presetForm input, #presetForm textarea, #presetForm select, #presetForm button, #saveSettingsBtn, #setMemorySummary, #clearMemoryBtn, #setAutoSummary, #setAutoVector, #setRelationshipLog").forEach((el) => {
    (el as unknown as HTMLButtonElement).disabled = !enabled;
  });
  const generate = $("#summarizeMemoryBtn");
  if (generate) generate.disabled = !enabled || state.streaming || state.memoryGenerating;
  const extract = $("#extractMemoryBtn");
  if (extract) extract.disabled = !enabled || state.streaming || state.memoryExtracting;
}

export async function generateMemorySummary() {
  if (!state.character || !state.chatId || state.memoryGenerating || state.streaming) return;
  const button = $("#summarizeMemoryBtn");
  const hint = $("#memoryGenerateHint");
  state.memoryGenerating = true;
  if (button) {
    button.disabled = true;
    button.textContent = "生成中…";
  }
  try {
    const result = await postJSON(`${chatPath()}/memory/summarize`, { keep_recent: 6 });
    const area = $("#setMemorySummary");
    if (area) area.value = result.summary || "";
    updateMemoryMeta();
    const tooLong = (result.summary || "").length > 4000;
    if (hint) {
      hint.textContent = `已覆盖 ${result.covered_messages} 条旧消息，保留最近 ${result.keep_recent} 条原文；确认后保存`;
    }
    toast(
      tooLong
        ? "摘要已生成，但超过 4000 字符；请缩短后再保存"
        : "摘要已生成，检查内容后点“保存设置”生效"
    );
  } catch (err: unknown) {
    toast(`生成摘要失败：${errorMessage(err)}`, true);
  } finally {
    state.memoryGenerating = false;
    if (button) button.textContent = "用当前模型生成摘要";
    setDisabledState();
  }
}

export async function extractChatMemory() {
  if (!state.character || !state.chatId || state.memoryExtracting || state.streaming) return;
  const button = $("#extractMemoryBtn");
  const hint = $("#memoryGenerateHint");
  state.memoryExtracting = true;
  if (button) {
    button.disabled = true;
    button.textContent = "抽取中…";
  }
  try {
    const result = await postJSON(`${chatPath()}/memory/extract`, {
      limit: 60,
      scope_type: "chat",
    });
    const count = Number(result.count) || 0;
    if (hint) {
      hint.textContent = `从最近 ${Number(result.transcript_messages) || 0} 条消息抽取，写入 ${count} 条长期记忆；可在后台“记忆”里治理`;
    }
    toast(count ? `已抽取 ${count} 条长期记忆` : "本轮没有发现可写入的新事实");
  } catch (err: unknown) {
    toast(`抽取记忆失败：${errorMessage(err)}`, true);
  } finally {
    state.memoryExtracting = false;
    if (button) button.textContent = "从最近对话抽取长期记忆";
    setDisabledState();
  }
}

export function renderMemoryInjected() {
  const box = $("#memoryInjected");
  const count = $("#memoryInjectedCount");
  if (!box) return;
  if (count) count.textContent = state.memoryInjected.length ? `${state.memoryInjected.length} 条` : "—";
  if (!state.memoryInjected.length) {
    box.innerHTML = '<div class="field-text dim">刷新上下文后显示本轮实际带进 prompt 的记忆。</div>';
    return;
  }
  box.innerHTML = state.memoryInjected.map((hit) => {
    const owner = String(hit.owner || "");
    const label = owner.startsWith("group_member:")
      ? "成员私有"
      : owner.startsWith("group:")
        ? "群共享"
        : owner.startsWith("character:")
          ? "角色"
          : owner.startsWith("chat:")
            ? "本会话"
            : owner.startsWith("world:")
              ? "世界"
              : "全局";
    return `<div class="memory-injected-row">
        <b>${escapeHtml(label)}</b>
        <span title="${escapeAttr(hit.reason)}">${escapeHtml(hit.text)}</span>
        <span>${Number(hit.tokens) || 0}t</span>
      </div>`;
  }).join("");
}
