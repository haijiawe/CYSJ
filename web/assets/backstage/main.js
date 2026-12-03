// 后台：四组（人 / 世界 / 腔调 / 装置）承载七个独立组件。
// 这里只负责“挂到给定 root 上”的壳逻辑；后台已并回舞台，仍保留 root 参数便于复用与测试。
import { getJSON, toast } from "./core.js";
import * as characters from "./characters.js";
import * as worlds from "./worlds.js";
import * as memory from "./memory.js";
import * as presets from "./presets.js";
import * as groups from "./groups.js";
import * as actions from "./actions.js";
import * as extensions from "./extensions.js";

function byId(root, id) {
  return root.querySelector(`#${id}`);
}

/**
 * 把后台挂到 root 上。root 通常是 #adminView；也接受 document，
 * 便于脱离舞台单独测试。路由、标题和全屏开合由调用方（admin.js）负责。
 */
export function mountBackstage(root, { tab = "characters", onTabChange } = {}) {
  if (!root) throw new Error("mountBackstage: root is required");

  const panels = {
    characters: byId(root, "panel-characters"),
    worlds: byId(root, "panel-worlds"),
    memory: byId(root, "panel-memory"),
    presets: byId(root, "panel-presets"),
    groups: byId(root, "panel-groups"),
    actions: byId(root, "panel-actions"),
    extensions: byId(root, "panel-extensions"),
  };
  for (const [name, panel] of Object.entries(panels)) {
    if (!panel) throw new Error(`mountBackstage: missing panel-${name}`);
  }

  const initial = panels[tab] ? tab : "characters";
  const state = {
    tab: panels[initial] ? initial : "characters",
    characters: [],
    actors: [],
    selected: "",
    draft: null,
    worlds: [],
    selectedWorld: "",
    book: null,
    worldMemory: [],
    memoryScopes: [],
    memorySelected: "",
    memoryRecords: [],
    memoryQuery: "",
    memoryEditing: null,
    presets: [],
    selectedPreset: "",
    preset: null,
    groups: [],
    selectedGroup: "",
    groupDraft: null,
    groupChats: [],
    selectedGroupChat: "",
    groupChat: null,
    groupMemory: { shared: [], members: {} },
    quickReplies: [],
    selectedQuickId: "",
    quickDraft: null,
    regexRules: [],
    extensionPayload: null,
  };

  const loaders = {
    characters: () => characters.reload(panels.characters, state),
    worlds: () => worlds.reload(panels.worlds, state),
    memory: () => memory.reload(panels.memory, state),
    presets: () => presets.reload(panels.presets, state),
    groups: () => groups.reload(panels.groups, state),
    actions: () => actions.reload(panels.actions, state),
    extensions: () => extensions.reload(panels.extensions, state),
  };

  characters.mount(panels.characters, state);
  worlds.mount(panels.worlds, state);
  memory.mount(panels.memory, state);
  presets.mount(panels.presets, state);
  groups.mount(panels.groups, state);
  actions.mount(panels.actions, state);
  extensions.mount(panels.extensions, state);

  function setTab(next) {
    const tab = panels[next] ? next : "characters";
    state.tab = tab;
    root.querySelectorAll("[data-tab]").forEach((button) => {
      button.classList.toggle("active", button.dataset.tab === tab);
    });
    Object.entries(panels).forEach(([name, panel]) => {
      panel.hidden = name !== tab;
    });
    const label = root.querySelector(`[data-tab="${tab}"] span`)?.textContent?.trim()
      || root.querySelector(`[data-tab="${tab}"]`)?.textContent?.trim()
      || "";
    byId(root, "crumb")?.replaceChildren(document.createTextNode(label));
    onTabChange?.(tab);
    loaders[tab]().catch((err) => toast(err.message, true));
    return tab;
  }

  root.querySelectorAll("[data-tab]").forEach((button) => {
    button.addEventListener("click", () => setTab(button.dataset.tab));
  });

  const serverModel = byId(root, "serverModel");
  const serverData = byId(root, "serverData");
  const providerName = byId(root, "providerName");
  const tokenizerName = byId(root, "tokenizerName");

  getJSON("api/server")
    .then((info) => {
      if (serverModel) serverModel.textContent = info.model || "—";
      if (serverData) serverData.textContent = info.data_dir || "—";
    })
    .catch((err) => console.warn("后台操作失败", err));

  getJSON("api/settings")
    .then((settings) => {
      if (providerName) providerName.textContent = settings.provider || "openai";
      if (tokenizerName) tokenizerName.textContent = settings.services?.embedding_model || "hash";
    })
    .catch((err) => console.warn("后台操作失败", err));

  setTab(state.tab);

  return {
    setTab,
    getTab: () => state.tab,
    reload: () => loaders[state.tab](),
  };
}
