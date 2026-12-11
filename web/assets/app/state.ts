// 工作台 · 全局 UI 状态
import { getGroupSession } from "../group-session.ts";
import type {
  ActorRecord,
  CharacterCard,
  ChatRecord,
  ChatSearchHit,
  ChatSettings,
  ContextInfo,
  CustomPromptEntry,
  ExpressionSet,
  GlobalSettings,
  GroupRecord,
  GroupSession,
  MemoryHit,
  ModelCatalogEntry,
  Persona,
  PresetRecord,
  QuickReply,
  RecentChatHit,
  SceneRecord,
  ServerInfo,
  Usage,
  WorldEntry,
  WorldRecord,
} from "./types.ts";

export { clearGroupSession, setGroupSession } from "../group-session.ts";

export type SceneMode = "single" | "group";
export type ComposerMode = "narrative" | "dialogue" | "novel";

export type ModalConfirmState = () => void | Promise<void>;
export type ModalCloseGuard = () => boolean;

/**
 * 工作台的前端状态。字段类型以工作台实际读取的 JSON 为准；
 * 后端新增字段不会被这里拒绝，但前端访问时必须先声明。
 */
export interface AppState {
  characters: CharacterCard[];
  character: CharacterCard | null;
  actor: ActorRecord | null;
  actors: ActorRecord[];
  worlds: WorldRecord[];
  groups: GroupRecord[];
  scenes: SceneRecord[];
  scene: SceneRecord | null;
  sceneMode: SceneMode;
  sceneChats: string[];
  sceneSpeakerId: string;
  activeWorld: string;
  groupChat: ChatRecord | null;
  groupChatId: string;
  chats: string[];
  chatId: string | null;
  chatReady: boolean;
  chatRevision: string | null;
  chatSettingsRevision: string | null;
  chat: ChatRecord | null;
  server: ServerInfo | null;
  globalSettings: GlobalSettings | null;
  presets: PresetRecord[];
  /** 网关 /v1/models 的型号、上下文、输出上限与思考档位。 */
  modelCatalog: ModelCatalogEntry[];
  modelCatalogDefault: string;
  modelCatalogCurrent: string;
  usage: Usage | null;
  expressions: ExpressionSet[];
  readonly groupSession: GroupSession | null;
  chatSettings: ChatSettings;
  customPromptDraft: CustomPromptEntry[] | null;
  worldEntries: WorldEntry[];
  context: ContextInfo | null;
  streaming: boolean;
  memoryGenerating: boolean;
  memoryExtracting: boolean;
  narrating: boolean;
  memoryInjected: MemoryHit[];
  controller: AbortController | null;
  activeTab: string;
  composerMode: ComposerMode;
  composerPerspective: string;
  composerLanguage: string;
  greetingIndex: number;
  promptOrderDraft: string[] | null;
  quickReplies: QuickReply[];
  personas: Persona[];
  recentChats: RecentChatHit[];
  chatSearchHits: ChatSearchHit[];
  searchTimer: number;
  contextTimer: number;
  modalConfirm: ModalConfirmState | null;
  modalOnClose: ModalCloseGuard | null;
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
  memoryExtracting: false,
  narrating: false,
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
  modalOnClose: null,
};
