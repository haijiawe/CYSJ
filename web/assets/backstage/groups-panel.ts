import { EVENTS } from "../events.ts";
// 后台：八块资源管理。恢复版只保留这条可运行的实现，旧的分模块面板
// 仍留在目录里作为历史参考，但不再被加载，避免缺失依赖把整个入口拖成 404。
import {
  apiUrl,
  escapeHtml,
  html,
  trustedHtml,
  getJSON,
  postJSON,
  putJSON,
  providerDisplayName,
  withToken,
  toast,
} from "./core.ts";
import { SCOPE_EVENT, currentWorld, inWorld, loadOwnerWorlds, loadWorldNames, ownerWorld, renderWorldScope, rowsByWorld } from "./scope.ts";
import { mountMemoryBoard } from "./memory-board.ts";
import { mountWorldSettings } from "./world-settings.ts";
import { mountCharacterAssets } from "./character-assets.ts";
import { assetUrl, downloadFile, errorMessage } from "../shared.ts";
import { askConfirm, askText } from "../dialog-overlay.ts";
import {
  ensureStyles,
  send,
  ShellView,
  shell,
  FieldOptions,
  field,
  formatStamp,
  pickJsonFile,
  readJsonFile,
  safeFilename,
  textValue,
  empty,
  errorBox,
  firstChar,
  characterAvatarUrl,
  linesOf,
  jsonOf,
  TTS_VOICES,
  voiceOptions,
  imageFileToPng,
} from "./kit.ts";
import {
  SceneChatRow,
  SceneSelection,
  SceneValue,
  SceneBelief,
  SceneCausalBeat,
  SceneOffscreenBeat,
  ScenePlan,
  SceneState,
  scene,
  sceneKey,
  sceneSelection,
  scenePath,
  sceneRows,
  BeliefFieldOptions,
  beliefField,
  beliefCard,
  sceneLedgerCard,
  sceneDetail,
  renderScene,
  loadScene,
  loadSceneState,
  sceneFormValue,
  splitList,
  splitLines,
  saveScene,
  bindScene,
} from "./scene-panel.ts";
import type {
  ActorRecord,
  CharacterCard,
  DepthPrompt,
  GroupRecord,
  ModelCatalogEntry,
  QuickReply,
  WorldRecord,
} from "../app/types.ts";

const esc = escapeHtml;

// ── 群像 ────────────────────────────────────────────────────────────
const groups: { list: GroupRecord[]; id: string; group: GroupRecord | null; view: "detail" | "memory" } = { list: [], id: "", group: null, view: "detail" };

interface GroupCustomFieldRow {
  key: string;
  value: string;
  note: string;
}

function groupCustomRowHtml(row: GroupCustomFieldRow = { key: "", value: "", note: "" }) {
  return `<div class="bsx-custom-row" data-group-cf-row>
    <input type="text" data-group-cf-key value="${esc(row.key)}" placeholder="字段名，例如 天气规则 / 暗线" aria-label="场景自定义字段名" autocomplete="off" />
    <input type="text" data-group-cf-value value="${esc(row.value)}" placeholder="内容" aria-label="场景自定义字段内容" autocomplete="off" />
    <input type="text" data-group-cf-note value="${esc(row.note)}" placeholder="备注（可选）" aria-label="场景自定义字段备注" autocomplete="off" />
    <button class="bsx-btn danger" type="button" data-act="group-cf-remove">删除</button>
  </div>`;
}

function groupCustomFieldsFromPanel(panel: HTMLElement): GroupCustomFieldRow[] {
  return Array.from(panel.querySelectorAll<HTMLElement>("[data-group-cf-row]"))
    .map((row) => ({
      key: (row.querySelector<HTMLInputElement>("[data-group-cf-key]")?.value ?? "").trim(),
      value: (row.querySelector<HTMLInputElement>("[data-group-cf-value]")?.value ?? "").trim(),
      note: (row.querySelector<HTMLInputElement>("[data-group-cf-note]")?.value ?? "").trim(),
    }))
    .filter((row) => row.key || row.value || row.note);
}

export function renderGroups(panel: HTMLElement) {
  const all = groups.list || [];
  const list = all.filter((item) => inWorld(item.world_id || ""));
  const rows = list.length
    ? rowsByWorld(list, (item) => item.world_id || "", (item) => `
      <button class="bsx-row ${item.id === groups.id ? "active" : ""}" type="button" data-group="${esc(item.id)}">
        <span class="bsx-avatar">${esc(firstChar(item.name))}</span>
        <span class="bsx-row-text"><b>${esc(item.name || item.id)}</b><small>${esc(String((item.members || []).length))} 位成员</small></span>
      </button>`)
    : currentWorld()
      ? empty(`${currentWorld()} 还没有群像`, "群像要在这场世界里成团；切换「全部世界」可以看其它世界，或回舞台用设定师生成。")
      : empty("还没有群像", "群像会结合多个角色生成；请先确认角色库里已有角色。");
  const canMemory = !!groups.id;
  const view: "detail" | "memory" = canMemory && groups.view === "memory" ? "memory" : "detail";
  const subTabs = canMemory
    ? `<div class="bsx-tabs" role="tablist" aria-label="群像详情">
        <button class="bsx-tab ${view === "detail" ? "active" : ""}" type="button" role="tab" aria-selected="${view === "detail" ? "true" : "false"}" data-group-view="detail">群像配置</button>
        <button class="bsx-tab ${view === "memory" ? "active" : ""}" type="button" role="tab" aria-selected="${view === "memory" ? "true" : "false"}" data-group-view="memory">群记忆</button>
      </div>`
    : "";
  const cfg: Partial<GroupRecord> = groups.group || {};
  const sceneProfile = cfg.scene_profile || {};
  const sceneCustomRows = (sceneProfile.custom_fields || [])
    .map((row: { key?: unknown; value?: unknown; note?: unknown }) => ({ key: String(row.key ?? ""), value: String(row.value ?? ""), note: String(row.note ?? "") }))
    .filter((row) => row.key || row.value || row.note);
  const groupField = (label: string, key: string, value: unknown, opts: { textarea?: boolean; rows?: number; placeholder?: string } = {}) => {
    const options: FieldOptions = { ...opts };
    return field(label, `group-${key}`, String(value ?? ""), options).replace(`name="group-${key}"`, `name="group-${key}" data-group-field="${key}"`);
  };
  const sceneField = (label: string, key: string, value: unknown, opts: { textarea?: boolean; rows?: number; placeholder?: string } = {}) => {
    const options: FieldOptions = { ...opts };
    return field(label, `scene-${key}`, String(value ?? ""), options).replace(`name="scene-${key}"`, `name="scene-${key}" data-scene-field="${key}"`);
  };
  const groupConfig = `
      <div class="bsx-detail-head">
        <div><h3>${esc(cfg.name || groups.id)}</h3><span class="sub">群像 / 场景 · ${esc(groups.id)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="group-import">导入群像</button>
          <button class="bsx-btn" type="button" data-act="group-export">导出群像</button>
          <button class="bsx-btn danger" type="button" data-act="group-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="group-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">上方是常用基础资料，保存时写回群像配置；下方 JSON 仍可编辑成员、发言策略等进阶字段。至少保留一位成员；成员是角色卡 id。</p>
      <section class="bsx-world-profile" data-role="group-profile" aria-label="群像基础资料">
        <div><h4>基础资料</h4></div>
        <div class="bsx-grid">
          ${groupField("名称", "name", cfg.name)}
          ${groupField("所属世界", "world_id", cfg.world_id || "", { placeholder: "留空表示独立群像" })}
          ${groupField("场景名", "scene_name", cfg.scene_name || "", { placeholder: "例如：东廊灯影台" })}
        </div>
        ${groupField("场景提示文本（会进入提示词）", "scenario", cfg.scenario || "", { textarea: true, rows: 3 })}
        <div><h4>场景资料</h4><p class="sub">结构化记录地点、时间、氛围、目标与出入条件，方便筛选和后续配置编辑；不替代上方场景提示文本。</p></div>
        <div class="bsx-grid">
          ${sceneField("地点", "place", sceneProfile.place || "", { placeholder: "例如：云海山门·东廊灯影台" })}
          ${sceneField("时间", "time", sceneProfile.time || "", { placeholder: "例如：夜巡时分" })}
          ${sceneField("氛围", "mood", sceneProfile.mood || "", { placeholder: "例如：潮湿、压抑" })}
        </div>
        ${sceneField("本场目标", "goal", sceneProfile.goal || "", { textarea: true, rows: 2 })}
        ${sceneField("场景概要", "summary", sceneProfile.summary || "", { textarea: true, rows: 3 })}
        <div class="bsx-grid">
          ${sceneField("入场条件 / 入口", "entry", sceneProfile.entry || "", { textarea: true, rows: 2 })}
          ${sceneField("退场条件 / 出口", "exit", sceneProfile.exit || "", { textarea: true, rows: 2 })}
        </div>
        <div class="bsx-grid">
          ${sceneField("道具 / 环境细节", "props", sceneProfile.props || "", { textarea: true, rows: 2 })}
          ${sceneField("危险 / 禁忌", "danger", sceneProfile.danger || "", { textarea: true, rows: 2 })}
        </div>
        <div class="bsx-field">
          <label>场景自定义字段</label>
          <div class="bsx-custom-rows" data-role="group-custom-rows">${sceneCustomRows.length ? sceneCustomRows.map(groupCustomRowHtml).join("") : `<p class="bsx-custom-empty">还没有自定义字段。可按场景添加“暗线”“规则”等专属信息。</p>`}</div>
          <div><button class="bsx-btn" type="button" data-act="group-cf-add">+ 添加自定义字段</button></div>
        </div>
      </section>
      <p class="bsx-note">进阶 JSON（成员 / 发言策略 / 元数据）：</p>
      <textarea class="bsx-json" id="bsx-group-json" name="group-json" aria-label="群像 JSON" data-role="group-json" spellcheck="false">${esc(JSON.stringify(groups.group || {}, null, 2))}</textarea>`;
  const detail = groups.group
    ? view === "memory"
      ? `${subTabs}<div class="bsx-mem-host" data-role="group-memory"></div>`
      : `${subTabs}${groupConfig}`
    : `<div class="bsx-detail-head"><div><h3>群像</h3><span class="sub">选择左侧群像查看配置</span></div></div>`;
  panel.innerHTML = trustedHtml(shell({
    kicker: "Under World",
    title: "群像",
    count: currentWorld() ? `${list.length} 组 · ${currentWorld()}` : `${list.length} 组`,
    rows,
    detail,
  }));
  if (view === "memory" && groups.id) {
    const host = panel.querySelector<HTMLElement>('[data-role="group-memory"]');
    if (host) void mountMemoryBoard(host, { groupId: groups.id, title: groups.group?.name || groups.id });
  }
}

export async function loadGroups(panel: HTMLElement) {
  panel.innerHTML = html`<div class="bsx-loading">读取群像…</div>`;
  groups.list = await getJSON<GroupRecord[]>("api/groups");
  if (groups.id && !groups.list.some((item) => item.id === groups.id)) groups.group = null;
  if (!groups.group && groups.list.length) {
    groups.id = groups.list[0].id;
    groups.group = await getJSON<GroupRecord>(`api/groups/${encodeURIComponent(groups.id)}`);
  }
  renderGroups(panel);
}

export function bindGroups(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const viewButton = target.closest<HTMLElement>("[data-group-view]");
    if (viewButton && panel.contains(viewButton)) {
      groups.view = viewButton.dataset.groupView === "memory" ? "memory" : "detail";
      renderGroups(panel);
      return;
    }
    const row = target.closest<HTMLElement>("[data-group]");
    if (row && panel.contains(row)) {
      try {
        groups.id = row.dataset.group || "";
        groups.group = await getJSON<GroupRecord>(`api/groups/${encodeURIComponent(groups.id)}`);
        renderGroups(panel);
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "group-import") {
      try {
        const file = await pickJsonFile();
        if (!file) return;
        const raw = await readJsonFile(file);
        const saved = await postJSON<GroupRecord>("api/groups/import", raw);
        groups.id = saved.id || "";
        groups.group = saved;
        await loadGroups(panel);
        toast(`群像「${saved.name || saved.id}」已导入`);
      } catch (err) {
        toast(`导入群像失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "group-export" && groups.id) {
      try {
        await downloadFile(
          `api/groups/${encodeURIComponent(groups.id)}/export`,
          safeFilename(groups.group?.name || groups.id, "group"),
        );
      } catch (err) {
        toast(`导出群像失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "group-cf-add") {
      const host = panel.querySelector<HTMLElement>('[data-role="group-custom-rows"]');
      if (host) {
        host.querySelector(".bsx-custom-empty")?.remove();
        host.insertAdjacentHTML("beforeend", groupCustomRowHtml());
        host.querySelector<HTMLElement>("[data-group-cf-row]:last-child [data-group-cf-key]")?.focus();
      }
      return;
    }
    const cfRow = target.closest<HTMLElement>("[data-group-cf-row]");
    if (cfRow && act === "group-cf-remove") {
      cfRow.remove();
      return;
    }
    if (act === "group-save" && groups.id) {
      try {
        const raw = textValue(panel, '[data-role="group-json"]') || "{}";
        const group: unknown = JSON.parse(raw);
        if (!group || typeof group !== "object" || Array.isArray(group)) throw new Error("群像必须是对象");
        const parsed = group as GroupRecord;
        if (!Array.isArray(parsed.members) || !parsed.members?.length) throw new Error("群像至少需要一个成员");
        const value = (selector: string) => panel.querySelector<HTMLInputElement | HTMLTextAreaElement>(selector)?.value.trim() ?? "";
        parsed.name = value('[data-group-field="name"]') || parsed.name || "未命名群像";
        parsed.world_id = value('[data-group-field="world_id"]') || null;
        parsed.scene_name = value('[data-group-field="scene_name"]') || undefined;
        parsed.scenario = value('[data-group-field="scenario"]') || undefined;
        parsed.scene_profile = {
          ...(parsed.scene_profile || {}),
          place: value('[data-scene-field="place"]'),
          time: value('[data-scene-field="time"]'),
          mood: value('[data-scene-field="mood"]'),
          goal: value('[data-scene-field="goal"]'),
          summary: value('[data-scene-field="summary"]'),
          entry: value('[data-scene-field="entry"]'),
          exit: value('[data-scene-field="exit"]'),
          props: value('[data-scene-field="props"]'),
          danger: value('[data-scene-field="danger"]'),
          custom_fields: groupCustomFieldsFromPanel(panel),
        };
        groups.group = await putJSON<GroupRecord>(`api/groups/${encodeURIComponent(groups.id)}`, parsed);
        await loadGroups(panel);
        toast("群像已保存");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
    if (act === "group-delete" && groups.id) {
      if (!(await askConfirm(`删除群像「${groups.group?.name || groups.id}」？群会话会一起删除。`, { title: "删除群像", confirmLabel: "删除" }))) return;
      try {
        await send("DELETE", `api/groups/${encodeURIComponent(groups.id)}`);
        groups.id = "";
        groups.group = null;
        await loadGroups(panel);
        toast("群像已删除");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
  });
}


