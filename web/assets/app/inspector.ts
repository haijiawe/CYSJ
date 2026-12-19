// 工作台 · 右侧角色与世界书面板
import { clampText, errorMessage, escapeAttr, escapeHtml, firstChar, getJSON, toast } from "./api.ts";
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import { portraitUrl, worldInfoPath } from "./format.ts";
import { defaultReasoningEffort, modelDetail, modelHint, reasoningLevelsFor } from "./models.ts";
import { persistSettings } from "./settings.ts";
import { greetingList } from "./greetings.ts";
import { renderChatHeader } from "./chat-header.ts";
import { refreshContext, renderRailContext } from "./context.ts";
import { openWorldbookEditor } from "./worldbook.ts";
import { pageItems } from "./list-paging.ts";
import type { WorldEntry, WorldRecord } from "./types.ts";

const EFFORT_LABELS: Record<string, string> = {
  none: "none · 不思考",
  low: "low",
  medium: "medium",
  high: "high",
  max: "max",
  xhigh: "xhigh",
};

function formatCatalogContext(value: unknown): string {
  const number = Number(value || 0);
  if (!Number.isFinite(number) || number <= 0) return "";
  if (number >= 1_000_000) return `${(number / 1_000_000).toFixed(number % 1_000_000 ? 1 : 0)}M 上下文`;
  if (number >= 1_000) return `${Math.round(number / 1_000)}K 上下文`;
  return `${number} 上下文`;
}

const ACTOR_TEXT_FIELDS = [
  "actorDisplayName",
  "actorFaction",
  "actorGoal",
  "actorModel",
  "actorWorldId",
] as const;
const ACTOR_CHECK_FIELDS = [
  "actorAutoExtract",
  "actorAutoScene",
  "actorAutoSpeak",
  "actorAllowCharacter",
  "actorAllowGroupPrivate",
] as const;
let inspectorScope = "";

function actorExpectedValues(character: NonNullable<typeof state.character>) {
  const actor = state.actor;
  const policy = actor?.memory_policy;
  return {
    actorDisplayName: actor?.display_name || character.name || "",
    actorFaction: actor?.faction || "",
    actorGoal: actor?.goal || "",
    actorModel: actor?.model || "",
    actorWorldId: actor?.world_id || "",
    actorReasoningEffort: actor?.reasoning_effort || "",
    actorAutoExtract: !!policy?.auto_extract,
    actorAutoScene: !!policy?.auto_scene,
    actorAutoSpeak: actor?.auto_speak !== false,
    actorAllowCharacter: policy?.allow_character !== false,
    actorAllowGroupPrivate: policy?.allow_group_private !== false,
  };
}

function captureActorDraft(root: HTMLElement) {
  const draft: Record<string, string | boolean> = {};
  let dirty = false;
  const expected = state.character ? actorExpectedValues(state.character) : null;
  if (!expected) return null;
  for (const id of ACTOR_TEXT_FIELDS) {
    const input = root.querySelector<HTMLInputElement>(`#${id}`);
    if (!input) return null;
    draft[id] = input.value;
    if (input.value !== String(expected[id as keyof typeof expected])) dirty = true;
  }
  const reasoning = root.querySelector<HTMLSelectElement>("#actorReasoningEffort");
  if (!reasoning) return null;
  draft.actorReasoningEffort = reasoning.value;
  if (reasoning.value !== String(expected.actorReasoningEffort)) dirty = true;
  for (const id of ACTOR_CHECK_FIELDS) {
    const input = root.querySelector<HTMLInputElement>(`#${id}`);
    if (!input) return null;
    draft[id] = input.checked;
    if (input.checked !== Boolean(expected[id as keyof typeof expected])) dirty = true;
  }
  return dirty ? draft : null;
}

function restoreActorDraft(root: HTMLElement, draft: Record<string, string | boolean>) {
  for (const id of ACTOR_TEXT_FIELDS) {
    const input = root.querySelector<HTMLInputElement>(`#${id}`);
    if (input) input.value = String(draft[id] ?? "");
  }
  const reasoning = root.querySelector<HTMLSelectElement>("#actorReasoningEffort");
  if (reasoning) reasoning.value = String(draft.actorReasoningEffort ?? "");
  for (const id of ACTOR_CHECK_FIELDS) {
    const input = root.querySelector<HTMLInputElement>(`#${id}`);
    if (input) input.checked = Boolean(draft[id]);
  }
  refreshActorModelMeta();
}

function reasoningOptionsHtml(selected: string, levels: string[]): string {
  const value = String(selected || "").trim();
  const supported = levels.slice();
  if (value && !supported.includes(value)) supported.push(value);
  const fallback = defaultReasoningEffort();
  const followLabel = fallback
    ? `跟随会话/默认（默认 ${escapeHtml(fallback)}）`
    : "跟随会话/默认（不指定）";
  const options = [
    `<option value=""${value ? "" : " selected"}>${followLabel}</option>`,
    ...supported.map((level) => {
      const label = EFFORT_LABELS[level] || level;
      const suffix = levels.includes(level) ? "" : " · 该模型未声明";
      return `<option value="${escapeAttr(level)}"${level === value ? " selected" : ""}>${escapeHtml(label + suffix)}</option>`;
    }),
  ];
  return options.join("");
}

export function refreshActorModelMeta() {
  const input = $("#actorModel") as HTMLInputElement | null;
  const select = $("#actorReasoningEffort") as HTMLSelectElement | null;
  if (!input || !select) return;
  const modelId = input.value.trim() || state.server?.model || state.modelCatalogCurrent || "";
  const current = select.value || state.actor?.reasoning_effort || "";
  select.innerHTML = reasoningOptionsHtml(current, reasoningLevelsFor(modelId));
  const hint = $("#actorModelMeta");
  if (hint) hint.textContent = modelHint(modelId);
  const detail = $("#actorModelDetail");
  if (detail) detail.textContent = modelDetail(modelId);
}


export function fieldBlock(label: string, text: unknown, extra = "") {
  const empty = !String(text || "").trim();
  return `
      <div class="field">
        <div class="field-head"><span class="field-label">${escapeHtml(label)}</span><span class="spacer"></span>${extra}</div>
        <div class="field-text${empty ? " dim" : " clamp"}">${empty ? "未填写" : escapeHtml(text)}</div>
      </div>`;
}

export function renderCharacterInspector() {
  const root = $("#characterInspector");
  if (!root) return;
  const character = state.character;
  if (!character) {
    inspectorScope = "";
    root.innerHTML = `<div class="empty-state small"><span>选择角色后显示角色卡内容。</span></div>`;
    return;
  }
  const tags = (character.tags || []).slice(0, 4);
  const avatar = portraitUrl(character);
  const depth = character.depth_prompt;
  const greetings = greetingList(character);
  const greetingIndex = Math.max(0, Math.min(state.greetingIndex, Math.max(0, greetings.length - 1)));
  const greeting = greetings[greetingIndex];
  const actorModelId = String(state.actor?.model || "").trim() || state.server?.model || state.modelCatalogCurrent || "";
  const actorLevels = reasoningLevelsFor(actorModelId);
  const actorEffort = String(state.actor?.reasoning_effort || "");
  const sameScope = inspectorScope === character.id;
  const draft = sameScope ? captureActorDraft(root) : null;
  const active = document.activeElement;
  const activeId = active instanceof HTMLElement && root.contains(active) ? active.id : "";
  const selectionStart = active instanceof HTMLInputElement || active instanceof HTMLTextAreaElement ? active.selectionStart : null;
  const selectionEnd = active instanceof HTMLInputElement || active instanceof HTMLTextAreaElement ? active.selectionEnd : null;
  if (!sameScope) inspectorScope = character.id;
  const actorModelSelected = String(state.actor?.model || "").trim();
  const actorModelKnown = (state.modelCatalog || []).some((entry) => String(entry?.id || "").trim() === actorModelSelected);
  const modelOptions = [
    `<option value=""${actorModelSelected ? "" : " selected"}>跟随全局${state.server?.model ? ` · ${escapeAttr(state.server.model)}` : ""}</option>`,
    ...(actorModelSelected && !actorModelKnown
      ? [`<option value="${escapeAttr(actorModelSelected)}" selected>${escapeHtml(actorModelSelected)}（当前手填）</option>`]
      : []),
    ...(state.modelCatalog || [])
      .map((entry) => {
        const id = String(entry?.id || "").trim();
        if (!id) return "";
        const context = formatCatalogContext(entry?.context_length || entry?.context_window || entry?.max_input_tokens);
        const name = entry?.display_name && entry.display_name !== id ? ` · ${entry.display_name}` : "";
        const label = `${id}${name}${context ? ` · ${context}` : ""}`;
        return `<option value="${escapeAttr(id)}"${id === actorModelSelected ? " selected" : ""}>${escapeHtml(label)}</option>`;
      }),
  ].join("");
  root.innerHTML = `
      <div class="portrait-card${avatar ? "" : " portrait-card-fallback"}">
        ${avatar
          ? `<img src="${escapeAttr(avatar)}" alt="">`
          : `<div class="portrait-fallback" aria-hidden="true"><span>${escapeHtml(firstChar(character.name))}</span><small>NO KEY VISUAL</small></div>`}
        <div class="portrait-copy">
          <div class="portrait-name">${escapeHtml(character.name)}</div>
          <div class="portrait-tags">
            <span class="pill brass">${escapeHtml(tags[0] || "角色卡")}</span>
            ${tags.slice(1).map((tag) => `<span class="pill">${escapeHtml(tag)}</span>`).join("")}
          </div>
        </div>
      </div>
      ${character.turnaround_url ? `
      <details class="portrait-turnaround">
        <summary>三视图设定</summary>
        <img src="${escapeAttr(character.turnaround_url)}" alt="${escapeAttr(character.name)} 三视图">
      </details>` : ""}
      <div class="tool-row" style="margin:2px 0 8px">
        <button class="ghost-btn" type="button" data-action="edit-character-card">编辑角色卡</button>
        <span class="field-text dim">描述 / 性格 / 场景 / 示例 / 深度提示</span>
      </div>
      ${greetings.length ? `
      <div class="field">
        <div class="field-head"><span class="field-label">开场白</span><span class="spacer"></span><span class="badge">${greetings.length} 条</span></div>
        <div class="greeting-picker">
          <select id="greetingSelect" class="chat-select greeting-select" aria-label="选择开场白">
            ${greetings.map((item, index) => `<option value="${index}"${index === greetingIndex ? " selected" : ""}>${escapeHtml(item.label)}</option>`).join("")}
          </select>
          <button class="ghost-btn" type="button" data-action="new-chat-greeting">用此开场新建</button>
        </div>
        <div class="field-text dim">${escapeHtml(clampText(greeting?.text || "", 140))}</div>
      </div>` : ""}
      ${fieldBlock("角色描述", character.description, `<span class="badge">${(character.description || "").length} 字符</span>`)}
      ${fieldBlock("人格", character.personality)}
      ${fieldBlock("场景", character.scenario)}
      ${depth ? fieldBlock("深度提示", depth.prompt, `<span class="badge">深度 ${depth.depth} · ${escapeHtml(depth.role || "system")}</span>`) : '<div class="field"><div class="field-head"><span class="field-label">深度提示</span><span class="spacer"></span></div><div class="field-text dim">角色卡没有 depth_prompt。</div></div>'}
      ${fieldBlock("后置指令", character.post_history_instructions, `<span class="badge">末尾注入</span>`)}
      <div class="field">
        <div class="field-head"><span class="field-label">Actor 设置</span><span class="spacer"></span><span class="badge">${state.actor?.kind || "character"}</span></div>
        <label class="field-input-label" style="margin-top:8px">显示名<input class="field-input" id="actorDisplayName" type="text" value="${escapeAttr(state.actor?.display_name || character.name || "")}" placeholder="群里显示的名字"></label>
        <label class="field-input-label" style="margin-top:8px">阵营<input class="field-input" id="actorFaction" type="text" value="${escapeAttr(state.actor?.faction || "")}" placeholder="例如：北境商会"></label>
        <label class="field-input-label" style="margin-top:8px">长期目标<textarea class="field-input" id="actorGoal" rows="2" placeholder="例如：查清师父的死因，但不暴露身份">${escapeAttr(state.actor?.goal || "")}</textarea></label>
        <div class="field-text dim">导演会按这个目标给没开口的角色写暗线；留空时由导演从角色描述里推断短期意图。</div>
        <label class="field-input-label" style="margin-top:8px">角色模型<select class="field-input" id="actorModel">${modelOptions}</select></label>
        <div class="field-text dim" id="actorModelMeta">${escapeHtml(modelHint(actorModelId))}</div>
        <div class="field-text dim" id="actorModelDetail">${escapeHtml(modelDetail(actorModelId))}</div>
        <label class="field-input-label" style="margin-top:8px">思路强度<select class="field-input" id="actorReasoningEffort">
          ${reasoningOptionsHtml(actorEffort, actorLevels)}
        </select></label>
        <div class="field-text dim">留空时不发送 reasoning_effort，跟随会话设置或模型/网关默认；该网关未声明每模型默认档位，可能需要显式选一档才会推理。角色单独设置会覆盖本角色。</div>
        <label class="check-inline"><input type="checkbox" id="actorAutoExtract" ${state.actor?.memory_policy?.auto_extract ? "checked" : ""}> 生成后自动抽取记忆</label>
        <label class="check-inline"><input type="checkbox" id="actorAutoScene" ${state.actor?.memory_policy?.auto_scene ? "checked" : ""}> 生成后自动更新场景/认知</label>
        <label class="check-inline"><input type="checkbox" id="actorAutoSpeak" ${state.actor?.auto_speak === false ? "" : "checked"}> 允许群聊自动选中</label>
        <label class="field-input-label" style="margin-top:8px">世界 ID<input class="field-input" id="actorWorldId" type="text" value="${escapeAttr(state.actor?.world_id || "")}" placeholder="frost"></label>
        <div class="field-text dim" style="margin-top:8px">记忆可见性 · 全局与群共享由导演持有</div>
        <label class="check-inline"><input type="checkbox" id="actorAllowCharacter" ${state.actor?.memory_policy?.allow_character === false ? "" : "checked"}> 角色记忆</label>
        <label class="check-inline"><input type="checkbox" id="actorAllowGroupPrivate" ${state.actor?.memory_policy?.allow_group_private === false ? "" : "checked"}> 群私有记忆</label>
        <div class="tool-row" style="margin-top:8px">
          <button class="ghost-btn" type="button" data-action="save-actor">保存 Actor</button>
        </div>
        <div class="field-text dim">自动抽取和场景更新默认关闭；开启后每轮生成会在后台调用模型，产生 token 费用。</div>
      </div>
      <div class="field">
        <div class="field-head"><span class="field-label">世界书</span><span class="spacer"></span><span class="badge">${state.worldEntries.length} 条</span></div>
        <div class="field-text dim">${state.worldEntries.length ? `当前可用 ${state.worldEntries.length} 条（含默认书与角色书），见“世界”页。` : "当前没有可用世界书条目。"}</div>
      </div>`;
  if (draft) {
    restoreActorDraft(root, draft);
    if (activeId) {
      const restored = root.querySelector<HTMLElement>(`#${activeId}`);
      restored?.focus({ preventScroll: true });
      if (selectionStart != null && selectionEnd != null && (restored instanceof HTMLInputElement || restored instanceof HTMLTextAreaElement)) {
        restored.setSelectionRange(selectionStart, selectionEnd);
      }
    }
  }
}

export function renderWorld() {
  const list = $("#worldList");
  const count = $("#worldPanelCount");
  if (!list) return;
  if (!state.character) {
    list.innerHTML = `<div class="empty-state small"><span>选择角色后显示世界书。</span></div>`;
    if (count) count.textContent = "—";
    renderWorldParams();
    return;
  }
  const entries = state.worldEntries || [];
  const disabled = new Set((state.chatSettings?.disabled_world_info || []).map(Number));
  const active = entries.filter((entry) => !entry.disable && !disabled.has(Number(entry.uid)));
  if (count) count.textContent = `${active.length} / ${entries.length}`;
  if (!entries.length) {
    list.innerHTML = `<div class="empty-state small"><span>没有可用的世界书条目。角色卡内嵌书或 data/worlds 里放 JSON。</span></div>`;
    renderWorldParams();
    return;
  }
  const page = pageItems("world-entries", state.character.id, entries, 30);
  const more = page.more
    ? `<button class="ghost-btn list-more-btn" type="button" data-more-list="world-entries">显示更多（还有 ${page.more} 条）</button>`
    : "";
  list.innerHTML = page.visible.map((entry) => {
    const on = !entry.disable && !disabled.has(Number(entry.uid));
    const keys = (entry.key || []).join(" / ");
    const title = entry.comment || (entry.key || [])[0] || `条目 ${entry.uid}`;
    return `
        <div class="world-item${on ? "" : " off"}" data-world-uid="${entry.uid}">
          <span class="world-dot"></span>
          <div class="world-copy">
            <div class="world-title">${escapeHtml(title)}</div>
            <div class="world-keys">${escapeHtml(keys || "无关键词")}${entry.constant ? " · 常驻" : ""}</div>
          </div>
          ${entry.disable ? '<span class="world-badge">角色卡禁用</span>' : `<span class="switch${on ? " on" : ""}" role="switch" aria-checked="${on}" data-world-toggle="${entry.uid}"></span>`}
        </div>`;
  }).join("") + more;
  renderWorldParams();
}

export function renderWorldParams() {
  const root = $("#worldParams");
  if (!root) return;
  const defaults = state.globalSettings || {};
  const disabled = state.chatSettings?.disabled_world_info?.length || 0;
  root.innerHTML = `
      <div class="model-row"><span>扫描深度（最近消息）</span><span>${escapeHtml(defaults.scan_depth ?? "—")} 条</span></div>
      ${Number(defaults.world_info_min_activations) > 0 ? `<div class="model-row"><span>世界书最小激活</span><span>${escapeHtml(defaults.world_info_min_activations)} 条${Number(defaults.world_info_min_activations_depth_max) > 0 ? ` · 最深 ${escapeHtml(defaults.world_info_min_activations_depth_max)} 条` : ""}</span></div>` : ""}
      <div class="model-row"><span>世界书预算</span><span>${Math.round((defaults.world_info_budget_ratio ?? 0) * 100)}%</span></div>
      <div class="model-row"><span>注入顺序</span><span>before → after → depth</span></div>
      <div class="model-row"><span>本会话关闭</span><span>${disabled} 条</span></div>`;
}

function boundWorldBook(): string {
  const chatWorld = state.chat?.world_id;
  const settingWorld = state.chatSettings?.world_id;
  return String(chatWorld || settingWorld || state.actor?.world_id || "").trim();
}

async function reloadWorldAssets(): Promise<void> {
  state.worlds = await getJSON<WorldRecord[]>("api/worlds").catch((err: unknown) => { console.warn("读取世界书失败，保留现有列表", err); return state.worlds; });
  if (state.character?.id) {
    state.worldEntries = await getJSON<WorldEntry[]>(worldInfoPath(state.character.id)).catch((err: unknown) => {
      toast(`世界书刷新失败：${errorMessage(err)}`, true);
      return state.worldEntries;
    });
  }
  renderWorld();
  renderRailContext();
  renderChatHeader();
  refreshContext(true);
}

export function openWorldbookForCurrentSession(): void {
  const bound = boundWorldBook();
  const initial = bound || state.worlds[0]?.name || "";
  openWorldbookEditor(initial, bound, reloadWorldAssets);
}

export async function toggleWorld(uid: number) {
  if (!state.chatId) return;
  const entry = state.worldEntries.find((item) => item.uid === uid);
  if (!entry || entry.disable) return;
  const disabled = new Set((state.chatSettings?.disabled_world_info || []).map(Number));
  if (disabled.has(uid)) disabled.delete(uid); else disabled.add(uid);
  state.chatSettings = { ...state.chatSettings, disabled_world_info: [...disabled] };
  renderWorld();
  renderRailContext();
  renderChatHeader();
  await persistSettings(false);
  refreshContext(true);
}
