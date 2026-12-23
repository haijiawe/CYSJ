// 工作台输入区 · 模式 / 视角 / 语言本地持久化与恢复。
import { state } from "./state.ts";
import { COMPOSER_STORE_PREFIX as STORE_PREFIX, LANGUAGES, PERSPECTIVES } from "./composer-controls-options.ts";

function safeGet(key: string) {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function safeSet(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // 隐私模式/存储被禁用时，菜单仍可用，只是不跨刷新记忆。
  }
}

function scopeKey() {
  if (state.sceneMode === "group") {
    return `${STORE_PREFIX}group:${state.scene?.id || "default"}:${state.groupChatId || ""}`;
  }
  if (state.chatId) return `${STORE_PREFIX}chat:${state.chatId}`;
  if (state.scene?.id) return `${STORE_PREFIX}scene:${state.scene.id}`;
  return `${STORE_PREFIX}default`;
}

export function createComposerStorage(syncLabels: () => void) {
  function load() {
    const mode = safeGet(`${scopeKey()}:mode`);
    // 群场景的视角以聊天 header 为准；换设备打开同一场时不会被本地默认值覆盖。
    const headerPerspective =
      state.sceneMode === "group"
        ? state.groupChat?.header?.chat_metadata?.dimworld_perspective
        : null;
    const perspective = headerPerspective || safeGet(`${scopeKey()}:perspective`) || "";
    // 全知只用于回放/小说化；旧 header 或本地缓存里的全知，实时场景按
    // 第三人称有限打开，避免用户选中一个后端会拒绝的值。
    const livePerspective = perspective === "third_omniscient" ? "third_limited" : perspective;
    const language = safeGet(`${scopeKey()}:language`);
    state.composerMode = mode === "dialogue" ? "dialogue" : mode === "novel" ? "novel" : "narrative";
    state.composerPerspective = PERSPECTIVES.some((item) => item.id === livePerspective && !item.disabled)
      ? livePerspective
      : "first_person";
    state.composerLanguage = language && LANGUAGES.some((item) => item.id === language) ? language : "中文";
    if (headerPerspective && headerPerspective !== state.composerPerspective) {
      save("perspective", state.composerPerspective);
    }
    syncLabels();
  }

  function save(kind: string, value: string) {
    safeSet(`${scopeKey()}:${kind}`, value);
  }

  return { load, save };
}