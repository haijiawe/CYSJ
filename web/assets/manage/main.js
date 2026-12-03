// 管理页入口：六个独立组件共享同一套状态与 tab。
// 没有构建步骤，组件用原生 ES module 拆分；工作台的 app.js 不被这里引用。
import { getJSON, toast } from "./core.js";
import * as characters from "./characters.js";
import * as worlds from "./worlds.js";
import * as presets from "./presets.js";
import * as groups from "./groups.js";
import * as actions from "./actions.js";
import * as extensions from "./extensions.js";

const state = {
  tab: location.hash.replace("#", "") || "characters",
  characters: [],
  actors: [],
  selected: "",
  draft: null,
  worlds: [],
  selectedWorld: "",
  book: null,
  worldMemory: [],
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

const panels = {
  characters: document.getElementById("panel-characters"),
  worlds: document.getElementById("panel-worlds"),
  presets: document.getElementById("panel-presets"),
  groups: document.getElementById("panel-groups"),
  actions: document.getElementById("panel-actions"),
  extensions: document.getElementById("panel-extensions"),
};
const loaders = {
  characters: () => characters.reload(panels.characters, state),
  worlds: () => worlds.reload(panels.worlds, state),
  presets: () => presets.reload(panels.presets, state),
  groups: () => groups.reload(panels.groups, state),
  actions: () => actions.reload(panels.actions, state),
  extensions: () => extensions.reload(panels.extensions, state),
};

characters.mount(panels.characters, state);
worlds.mount(panels.worlds, state);
presets.mount(panels.presets, state);
groups.mount(panels.groups, state);
actions.mount(panels.actions, state);
extensions.mount(panels.extensions, state);

function setTab(tab) {
  if (!panels[tab]) tab = "characters";
  state.tab = tab;
  history.replaceState(null, "", `#${tab}`);
  document.querySelectorAll("[data-tab]").forEach((button) => {
    button.classList.toggle("active", button.dataset.tab === tab);
  });
  Object.entries(panels).forEach(([name, panel]) => { panel.hidden = name !== tab; });
  const label = document.querySelector(`[data-tab="${tab}"]`)?.textContent?.trim() || "";
  document.getElementById("crumb")?.replaceChildren(document.createTextNode(label));
  loaders[tab]().catch((err) => toast(err.message, true));
}

document.querySelectorAll("[data-tab]").forEach((button) => {
  button.addEventListener("click", () => setTab(button.dataset.tab));
});

getJSON("api/server")
  .then((info) => {
    document.getElementById("serverModel").textContent = info.model || "—";
    document.getElementById("serverData").textContent = info.data_dir || "—";
  })
  .catch(() => {});

getJSON("api/settings")
  .then((settings) => {
    document.getElementById("providerName").textContent = settings.provider || "openai";
    document.getElementById("tokenizerName").textContent = settings.services?.embedding_model || "hash";
  })
  .catch(() => {});

setTab(state.tab);
