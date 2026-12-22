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

/// 扩展清单。
interface ExtensionItem {
  id: string;
  label?: string;
  enabled?: boolean;
  builtin?: boolean;
  description?: string;
  endpoints?: string[];
  [key: string]: unknown;
}

interface ExtensionsData {
  extensions?: ExtensionItem[];
  summary?: { enabled?: number; total?: number };
  [key: string]: unknown;
}

/// 快捷回复与正则规则。
interface RegexRule {
  id: string;
  name?: string;
  pattern?: string;
  replacement?: string;
  enabled?: boolean;
  target?: string;
  min_depth?: number;
  max_depth?: number;
  display_only?: boolean;
  prompt_only?: boolean;
  run_on_edit?: boolean;
  [key: string]: unknown;
}

// ── 快捷回复与正则 ──────────────────────────────────────────────────
const actions: { quickReplies: QuickReply[]; regexRules: RegexRule[] } = { quickReplies: [], regexRules: [] };

export function renderActions(panel: HTMLElement) {
  panel.innerHTML = html`
    <div class="bsx-two">
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>快捷回复</h3><span class="sub">${actions.quickReplies.length} 条 · 填字或执行命令</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="quick-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / label / message / command / automation_id。command 为空时把 message 填进输入框；非空时按行执行：send / insert / regenerate / continue / swipe / toast / delay。automation_id 匹配世界书条目的 automationId 时，条目激活后自动执行。</p>
        <textarea class="bsx-json" id="bsx-quick-json" name="quick-json" aria-label="快捷回复 JSON" style="min-height:260px" data-role="quick-json" spellcheck="false">${JSON.stringify(actions.quickReplies, null, 2)}</textarea>
      </section>
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>正则规则</h3><span class="sub">${actions.regexRules.length} 条 · 生成前后替换</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="regex-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / name / pattern / replacement / enabled / target / min_depth / max_depth / display_only / prompt_only / run_on_edit。target 可选 user_input / assistant / slash_command（旁白与斜杠命令消息）/ world_info / reasoning / both。depth 省略或为 0 时只改当前这条消息；填 3 表示连同最近三条历史一起改（只改送进 prompt 的副本，不动聊天文件）。display_only 设为 true 时后端完全不碰它，只在工作台渲染消息时执行——适合"把星号换成动作描写""把 OOC 隐藏起来"这类只想换个看法、不想改存档的规则。prompt_only 设为 true 时只在拼提示词时生效（世界书正文、送进 prompt 的历史/当前输入副本；target=world_info 时 atDepth 条目还会按 min_depth/max_depth 过滤条目深度），不改落盘正文与显示。run_on_edit 设为 true 时，用户编辑已保存消息并保存后会重新套用这条规则；默认 false（编辑保存不改写用户输入的内容）。</p>
        <textarea class="bsx-json" id="bsx-regex-json" name="regex-json" aria-label="正则规则 JSON" style="min-height:260px" data-role="regex-json" spellcheck="false">${JSON.stringify(actions.regexRules, null, 2)}</textarea>
      </section>
    </div>`;
}

export async function loadActions(panel: HTMLElement) {
  panel.innerHTML = html`<div class="bsx-loading">读取快捷回复与正则…</div>`;
  const [quickReplies, regexRules] = await Promise.all([
    getJSON<QuickReply[]>("api/quick-replies"),
    getJSON<RegexRule[]>("api/regex-rules"),
  ]);
  actions.quickReplies = quickReplies || [];
  actions.regexRules = regexRules || [];
  renderActions(panel);
}

export function bindActions(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const act = (event.target as HTMLElement).closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act !== "quick-save" && act !== "regex-save") return;
    const isQuick = act === "quick-save";
    try {
      const raw = textValue(panel, `[data-role="${isQuick ? "quick" : "regex"}-json"]`) || "[]";
      const list: unknown = JSON.parse(raw);
      if (!Array.isArray(list)) throw new Error("必须是数组");
      await putJSON(isQuick ? "api/quick-replies" : "api/regex-rules", list);
      if (isQuick) actions.quickReplies = list as QuickReply[];
      else actions.regexRules = list as RegexRule[];
      renderActions(panel);
      toast("已保存");
    } catch (err) {
      toast(errorMessage(err), true);
    }
  });
}

// ── 扩展 ────────────────────────────────────────────────────────────
const extensions: { data: ExtensionsData | null } = { data: null };

export function renderExtensions(panel: HTMLElement) {
  const items = extensions.data?.extensions || [];
  const summary = extensions.data?.summary || {};
  const cards = items.length
    ? html`${items.map((item) => html`
      <article class="bsx-ext ${item.enabled ? "" : "off"}">
        <header>
          <div><b>${item.label || item.id}</b><br><code>${item.id}</code> <span class="bsx-tag">${item.builtin ? "内置" : "外部"}</span></div>
          <button class="bsx-btn ${item.enabled ? "" : "primary"}" type="button" data-ext="${item.id}" data-enabled="${item.enabled ? "1" : "0"}">${item.enabled ? "停用" : "启用"}</button>
        </header>
        <p>${item.description || ""}</p>
        <div class="meta">${(item.endpoints || []).map((endpoint) => html`<span class="bsx-tag">${endpoint}</span>`)}</div>
      </article>`)}`
    : trustedHtml(empty("没有已注册扩展", "扩展通过插件接入，当前环境还没有已注册的扩展。"));
  panel.innerHTML = html`
    <div class="bsx-detail-head">
      <div><h3>扩展</h3><span class="sub">${String(summary.enabled ?? "")} 启用 / ${String(summary.total ?? items.length)} 总计 · 改动即时生效</span></div>
      <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="ext-reload">重新扫描 data/extensions</button></div>
    </div>
    <div class="bsx-ext-grid">${cards}</div>`;
}

export async function loadExtensions(panel: HTMLElement) {
  panel.innerHTML = html`<div class="bsx-loading">读取扩展…</div>`;
  extensions.data = await getJSON<ExtensionsData>("api/extensions");
  renderExtensions(panel);
}

export function bindExtensions(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "ext-reload") {
      try {
        await postJSON("api/extensions/reload", {});
        await loadExtensions(panel);
        toast("扩展清单已重新扫描");
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    const button = target.closest<HTMLButtonElement>("[data-ext]");
    if (!button || !panel.contains(button)) return;
    const enabled = button.dataset.enabled === "1";
    try {
      await postJSON(`api/extensions/${encodeURIComponent(button.dataset.ext || "")}`, { enabled: !enabled });
      await loadExtensions(panel);
      toast(enabled ? "扩展已停用" : "扩展已启用");
    } catch (err) {
      toast(errorMessage(err), true);
    }
  });
}




