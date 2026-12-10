// 工作台 · 全局 UI 状态
import { getGroupSession } from "../group-session.ts";

export { clearGroupSession, setGroupSession } from "../group-session.ts";

export type SceneMode = "single" | "group";
export type ComposerMode = "narrative" | "dialogue";

/**
 * 工作台的前端状态。这里先覆盖会被多个模块读写的字段；
 * 其余逐步收窄，避免一次性重写把运行时行为带偏。
 */
export interface AppState {
  characters: any[];
  character: any;
  actor: any;
  actors: any[];
  worlds: any[];
  groups: any[];
  scenes: any[];
  scene: any;
  sceneMode: SceneMode;
  sceneChats: any[];
  sceneSpeakerId: string;
  activeWorld: string;
  groupChat: any;
  groupChatId: string;
  chats: any[];
  chatId: string | null;
  chatReady: boolean;
  chatRevision: string | number | null;
  chatSettingsRevision: string | number | null;
  chat: any;
  server: any;
  globalSettings: any;
  presets: any[];
  /** 网关 /v1/models 的型号、上下文、输出上限与思考档位。 */
  modelCatalog: any[];
  modelCatalogDefault: string;
  modelCatalogCurrent: string;
  usage: any;
  expressions: any[];
  readonly groupSession: any;
  chatSettings: Record<string, any>;
  customPromptDraft: any;
  worldEntries: any[];
  context: any;
  streaming: boolean;
  memoryGenerating: boolean;
  memoryInjected: any[];
  controller: AbortController | null;
  activeTab: string;
  composerMode: ComposerMode;
  composerPerspective: string;
  composerLanguage: string;
  greetingIndex: number;
  promptOrderDraft: any;
  quickReplies: any[];
  personas: any[];
  recentChats: any[];
  chatSearchHits: any[];
  searchTimer: number;
  contextTimer: number;
  modalConfirm: any;
  [key: string]: any;
}

export const state: AppState = {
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
  modelCatalog: [],
  modelCatalogDefault: "",
  modelCatalogCurrent: "",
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
