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
  /// 每个角色的表情差分集；启动时一次拉全，聊天头像按消息情绪取图。
  expressions: [],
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
  /// 输入区快捷控制：叙事/对话模式、场景视角与回复语言，按当前会话存在 localStorage。
  composerMode: "narrative",
  composerPerspective: "first_person",
  composerLanguage: "中文",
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
