// 工作台 · 全局 UI 状态
import { getGroupSession } from "../group-session.ts";
import { createStateStore } from "./state-store.ts";
import type {
  ActorRecord,
  CharacterCard,
  ChatRecord,
  ChatSearchHit,
  ChatSettings,
  ContextInfo,
  CustomPromptEntry,
  GlobalSettings,
  GroupRecord,
  GroupSession,
  MemoryHit,
  ModelCatalogEntry,
  Persona,
  QuickReply,
  RecentChatHit,
  RegexRuleRecord,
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
  /** `groupChat.messages[0]` 在整份群聊里的下标。群聊首屏同样只拉最后几百条。 */
  groupChatBase: number;
  /** 整份群聊一共多少条。`groupChat.messages.length` 只是当前窗口。 */
  groupChatTotal: number;
  chats: string[];
  chatId: string | null;
  chatReady: boolean;
  chatRevision: string | null;
  chatSettingsRevision: string | null;
  chat: ChatRecord | null;
  /** `chat.messages[0]` 在整份会话里的下标。首屏只拉最后几百条，往上翻时这个数会减小。 */
  chatBase: number;
  /** 整份会话一共多少条。`chat.messages.length` 只是当前窗口，别拿它当总数。 */
  chatTotal: number;
  server: ServerInfo | null;
  globalSettings: GlobalSettings | null;
    /** 网关 /v1/models 的型号、上下文、输出上限与思考档位。 */
  modelCatalog: ModelCatalogEntry[];
  modelCatalogDefault: string;
  modelCatalogCurrent: string;
  /** 首屏模型接入检查的状态；只描述目录读取结果，不等同于一次真实生成。 */
  modelCatalogState: "idle" | "loading" | "ready" | "error";
  modelCatalogError: string;
  usage: Usage | null;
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
  /** 后端正则规则；其中 display_only 的那几条只在渲染时生效。 */
  regexRules: RegexRuleRecord[];
  personas: Persona[];
  recentChats: RecentChatHit[];
  chatSearchHits: ChatSearchHit[];
  searchTimer: number;
  contextTimer: number;
  modalConfirm: ModalConfirmState | null;
  modalOnClose: ModalCloseGuard | null;
}

const initial: AppState = {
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
  groupChatBase: 0,
  groupChatTotal: 0,
  chats: [],
  chatId: null,
  chatReady: false,
  chatRevision: null,
  chatSettingsRevision: null,
  chat: null,
  chatBase: 0,
  chatTotal: 0,
  server: null,
  globalSettings: null,
  modelCatalog: [],
  modelCatalogDefault: "",
  modelCatalogCurrent: "",
  modelCatalogState: "idle",
  modelCatalogError: "",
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
  regexRules: [],
  personas: [],
  recentChats: [],
  chatSearchHits: [],
  searchTimer: 0,
  contextTimer: 0,
  modalConfirm: null,
  modalOnClose: null,
};

const store = createStateStore(initial);

export const state: AppState = store.state;
export const subscribeState = store.subscribe;
export const patchState = store.patch;

/** 立即派发已合并的顶层字段变化，主要给测试和命令式刷新用。 */
export function flushState(): void {
  store.flush();
}