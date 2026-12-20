// 工作台 · 设置表单、logit_bias 与 Persona
import { errorMessage, firstChar, putJSON, putJSONWithMeta, toast } from "./api.ts";
import { state } from "./state.ts";
import type { ActorRecord } from "./types.ts";
import { $ } from "./dom.ts";
import { effective, settingsPath, userDisplayName } from "./format.ts";
import { collectCustomPromptsFromDom, currentPromptOrder, renderPreset } from "./generation-config.ts";
import { renderChatHeader } from "./chat-header.ts";
import { renderMemory } from "./memory.ts";
import { refreshContext, renderRailContext } from "./context.ts";
import { formatLogitBias, numberOrNull, parseLogitBias, templateFromInput, templateToInput } from "./setting-codec.ts";

export { formatLogitBias, numberOrNull, parseLogitBias, templateFromInput, templateToInput };

export function buildSettingsFromForm() {
  const order = currentPromptOrder();
  const samplingOverride = !$("#setSamplingFollowPreset")?.checked;
  const personaId = $("#setPersonaSelect")?.value || null;
  // Persona 绑定期间手填字段只是“取消绑定后的备用手填”；不要把 Persona
  // 的生效值反写进会话，否则以后切换到“使用会话手填”会残留上一个 Persona。
  return {
    user_name: personaId ? state.chatSettings?.user_name || null : $("#setUserName").value.trim() || null,
    persona_description: personaId
      ? state.chatSettings?.persona_description || null
      : $("#setPersona").value.trim() || null,
    persona_id: personaId,
    hidden: !!state.chatSettings?.hidden,
    auto_summarize_after: Math.max(0, Number($("#setAutoSummary")?.value || 0) || 0),
    auto_vector_index: $("#setAutoVector") ? $("#setAutoVector").checked : true,
    relationship_log_in_prompt: !!$("#setRelationshipLog")?.checked,
    vector_memory_enabled: !!state.chatSettings?.vector_memory_enabled,
    memory_summary: $("#setMemorySummary").value.trim() || null,
    author_note: $("#setAuthorNote").value.trim() || null,
    author_note_depth: numberOrNull($("#setAuthorDepth").value),
    author_note_interval: numberOrNull($("#setAuthorNoteInterval")?.value),
    author_note_position: Number($("#setAuthorNotePosition")?.value || 0),
    author_note_role: Number($("#setAuthorNoteRole")?.value || 0),
    scenario_override: $("#setScenarioOverride")?.value.trim() || null,
    system_prompt_override: $("#setSystemPromptOverride")?.value.trim() || null,
    world_id: $("#setChatWorldId")?.value.trim() || null,
    temperature: samplingOverride ? numberOrNull($("#setTemperature").value) : null,
    top_p: samplingOverride ? numberOrNull($("#setTopP").value) : null,
    top_k: samplingOverride ? numberOrNull($("#setTopK").value) : null,
    min_p: samplingOverride ? numberOrNull($("#setMinP").value) : null,
    repetition_penalty: samplingOverride ? numberOrNull($("#setRepPenalty").value) : null,
    dynatemp_range: samplingOverride ? numberOrNull($("#setDynatemp").value) : null,
    dynatemp_exponent: samplingOverride ? numberOrNull($("#setDynatempExp").value) : null,
    logit_bias: samplingOverride ? parseLogitBias($("#setLogitBias")?.value) : null,
    reasoning_effort: samplingOverride ? $("#setReasoningEffort")?.value || null : null,
    max_tokens: samplingOverride ? numberOrNull($("#setMaxTokens").value) : null,
    frequency_penalty: samplingOverride ? numberOrNull($("#setFrequency").value) : null,
    presence_penalty: samplingOverride ? numberOrNull($("#setPresence").value) : null,
    disabled_world_info: state.chatSettings?.disabled_world_info || [],
    prompt_order: state.promptOrderDraft || state.chatSettings?.prompt_order?.length
      ? order
      : null,
    custom_prompts: collectCustomPromptsFromDom(),
    instruct: {
      ...(state.chatSettings?.instruct || {}),
      enabled: !!$("#setInstructEnabled").checked,
      system_prefix: templateFromInput($("#setInstructSystemPrefix").value),
      system_suffix: templateFromInput($("#setInstructSystemSuffix").value),
      user_prefix: templateFromInput($("#setInstructUserPrefix").value),
      user_suffix: templateFromInput($("#setInstructUserSuffix").value),
      assistant_prefix: templateFromInput($("#setInstructAssistantPrefix").value),
      assistant_suffix: templateFromInput($("#setInstructAssistantSuffix").value),
    },
  };
}

export async function persistSettings(showToast = true) {
  if (!state.chatReady || !state.character || !state.chatId) return false;
  let settings;
  try {
    settings = buildSettingsFromForm();
  } catch (err: unknown) {
    toast(`设置未保存：${errorMessage(err)}`, true);
    return false;
  }
  try {
    const headers: Record<string, string> = state.chatSettingsRevision
      ? { "if-match": state.chatSettingsRevision }
      : {};
    const { data: saved, response } = await putJSONWithMeta(settingsPath(), settings, { headers });
    state.chatSettings = saved;
    state.chatSettingsRevision = response.headers.get("etag") || state.chatSettingsRevision;
    state.promptOrderDraft = null;
    state.customPromptDraft = null;
    if (showToast) toast("设置已保存");
    renderPersona();
    renderPreset();
    renderMemory();
    const { renderWorld } = await import("./inspector.ts");
    renderWorld();
    renderRailContext();
    renderChatHeader();
    refreshContext(true);
    return true;
  } catch (err: unknown) {
    toast(`保存失败：${errorMessage(err)}`, true);
    return false;
  }
}

export async function saveActorSettings() {
  if (!state.character?.id) return;
  const current: Partial<ActorRecord> = state.actor || {};
  const currentPolicy = current.memory_policy || {};
  const boolOr = (selector: string, fallback: boolean) => {
    const node = $(selector);
    return node ? !!node.checked : fallback;
  };
  const policy = {
    ...currentPolicy,
    // 演员只能看角色记忆和群私有记忆；全局/群共享只属于导演。
    allow_global: false,
    allow_character: boolOr("#actorAllowCharacter", currentPolicy.allow_character !== false),
    allow_group_shared: false,
    allow_group_private: boolOr("#actorAllowGroupPrivate", currentPolicy.allow_group_private !== false),
    auto_extract: boolOr("#actorAutoExtract", !!currentPolicy.auto_extract),
    auto_scene: boolOr("#actorAutoScene", !!currentPolicy.auto_scene),
  };
  try {
    state.actor = await putJSON(`api/actors/${encodeURIComponent(state.character!.id)}`, {
      ...current,
      id: state.character!.id,
      kind: current.kind || "character",
      display_name: $("#actorDisplayName")?.value.trim() || state.character.name,
      faction: $("#actorFaction")?.value.trim() || null,
      goal: $("#actorGoal")?.value.trim() || "",
      model: $("#actorModel")?.value.trim() || null,
      reasoning_effort: $("#actorReasoningEffort")?.value || null,
      world_id: $("#actorWorldId")?.value.trim() || null,
      auto_speak: !!$("#actorAutoSpeak")?.checked,
      memory_policy: policy,
    });
    toast("Actor 设置已保存");
    const { renderCharacterInspector } = await import("./inspector.ts");
    renderCharacterInspector();
    refreshContext(true);
  } catch (err: unknown) {
    toast(`保存 Actor 失败：${errorMessage(err)}`, true);
  }
}

export function renderPersona() {
  const name = userDisplayName();
  $("#personaName").textContent = name === "你" ? "你" : `${name} · 你`;
  const desc = effective("persona_description");
  $("#personaSub").textContent = desc ? "persona 已启用 · 中文" : "persona 未设置";
  $("#userAvatar").textContent = firstChar(name);
}
