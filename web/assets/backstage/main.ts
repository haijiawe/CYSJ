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

import { bindCharacters, loadCharacters } from "./characters-panel.ts";
import { bindWorlds, loadWorlds } from "./worlds-panel.ts";
import { bindGroups, loadGroups } from "./groups-panel.ts";
import { bindActions, bindExtensions, loadActions, loadExtensions } from "./actions-panel.ts";
// ── 外壳 ────────────────────────────────────────────────────────────
const panelsOf = (root: HTMLElement): Record<string, HTMLElement | null> => ({
  characters: root.querySelector("#panel-characters"),
  worlds: root.querySelector("#panel-worlds"),
  scene: root.querySelector("#panel-scene"),
  lore: root.querySelector("#panel-lore"),
  groups: root.querySelector("#panel-groups"),
  actions: root.querySelector("#panel-actions"),
  extensions: root.querySelector("#panel-extensions"),
});

const loaders: Record<string, (panel: HTMLElement) => Promise<void> | void> = {
  characters: loadCharacters,
  worlds: loadWorlds,
  scene: loadScene,
  lore: mountWorldSettings,
  groups: loadGroups,
  actions: loadActions,
  extensions: loadExtensions,
};

const binders: Record<string, (panel: HTMLElement) => void> = {
  characters: bindCharacters,
  worlds: bindWorlds,
  scene: bindScene,
  lore: () => {},
  groups: bindGroups,
  actions: bindActions,
  extensions: bindExtensions,
};

export function mountBackstage(
  root: HTMLElement,
  { tab = "worlds", onTabChange }: { tab?: string; onTabChange?: (tab: string) => void } = {},
) {
  if (!root) throw new Error("mountBackstage: root is required");
  ensureStyles();
  const panels = panelsOf(root);
  for (const [name, panel] of Object.entries(panels)) {
    if (!panel) throw new Error(`mountBackstage: missing panel-${name}`);
    binders[name](panel);
  }
  const state: { tab: string } = { tab: panels[tab] ? tab : "worlds" };

  function setTab(next: string) {
    const active = panels[next] ? next : "worlds";
    state.tab = active;
    const panel = panels[active];
    if (!panel) return active;
    root.querySelectorAll<HTMLElement>("[data-tab]").forEach((button) => {
      button.classList.toggle("active", button.dataset.tab === active);
    });
    Object.entries(panels).forEach(([name, item]) => {
      if (item) item.hidden = name !== active;
    });
    const label = root.querySelector(`[data-tab="${active}"] span`)?.textContent?.trim()
      || root.querySelector(`[data-tab="${active}"]`)?.textContent?.trim()
      || "";
    const crumb = root.querySelector("#crumb");
    if (crumb) crumb.textContent = label;
    onTabChange?.(active);
    Promise.resolve(loaders[active](panel)).catch((err) => {
      panel.innerHTML = trustedHtml(errorBox(err));
      toast(errorMessage(err), true);
    });
    return active;
  }

  root.querySelectorAll<HTMLElement>("[data-tab]").forEach((button) => {
    button.addEventListener("click", () => setTab(button.dataset.tab || ""));
  });

  // 世界作用域：选一个世界，角色 / 群像 / 场景都只出这个世界的东西。
  const scopeHost = root.querySelector<HTMLElement>("#bsWorldScope");
  loadWorldNames()
    .then((names) => { if (scopeHost) renderWorldScope(scopeHost, names); })
    .catch((err) => console.warn("世界列表读取失败，作用域选择器未渲染", err));
  window.addEventListener(SCOPE_EVENT, () => {
    const panel = panels[state.tab];
    if (!panel) return;
    Promise.resolve(loaders[state.tab](panel)).catch((err) => {
      panel.innerHTML = trustedHtml(errorBox(err));
      toast(errorMessage(err), true);
    });
  });

  getJSON<{ model?: string; data_dir?: string }>("api/server").then((info) => {
    const model = root.querySelector("#serverModel");
    const data = root.querySelector("#serverData");
    if (model) model.textContent = info.model || "—";
    if (data) data.textContent = info.data_dir || "—";
  }).catch((err) => console.warn("后台 server 信息读取失败", err));

  getJSON<{ provider?: string; api_base?: string; services?: { embedding_model?: string } }>("api/settings").then((settings) => {
    const provider = root.querySelector("#adminProviderName");
    const tokenizer = root.querySelector("#tokenizerName");
    if (provider) provider.textContent = providerDisplayName(settings.provider, settings.api_base);
    if (tokenizer) tokenizer.textContent = settings.services?.embedding_model || "hash";
  }).catch((err) => console.warn("后台 settings 信息读取失败", err));

  setTab(state.tab);
  return {
    setTab,
    getTab: () => state.tab,
    reload: () => {
      const panel = panels[state.tab];
      return panel ? loaders[state.tab](panel) : Promise.resolve();
    },
  };
}
