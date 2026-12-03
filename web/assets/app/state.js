// 工作台 · 全局 UI 状态
import { getGroupSession } from "../group-session.js";

export { clearGroupSession, setGroupSession } from "../group-session.js";

export const state = {
  characters: [],
  character: null,
  actor: null,
  actors: [],
  /// 舞台导航：世界 → 场景 → 在场角色 → 对话。
  worlds: [],
  groups: [],
  scenes: [],
  scene: null,
  sceneMode: "single",
  sceneChats: [],
  sceneSpeakerId: "",
  activeWorld: "",
  /// 多人场景的群会话；单聊场景继续使用 chat / chatId。
  groupChat: null,
  groupChatId: "",
  chats: [],
  chatId: null,
  chatReady: false,
  chatRevision: null,
  chatSettingsRevision: null,
  chat: null,
  server: null,
  globalSettings: null,
  presets: [],
  usage: null,
  /// 后台群聊最近载入的会话快照；由共享 group-session 模块写入。
  get groupSession() {
    return getGroupSession();
  },
  chatSettings: {},
  customPromptDraft: null,
  worldEntries: [],
  context: null,
  streaming: false,
  memoryGenerating: false,
  memoryInjected: [],
  controller: null,
  activeTab: "character",
  greetingIndex: 0,
  promptOrderDraft: null,
  quickReplies: [],
  personas: [],
  recentChats: [],
  chatSearchHits: [],
  searchTimer: 0,
  contextTimer: 0,
  modalConfirm: null,
};
