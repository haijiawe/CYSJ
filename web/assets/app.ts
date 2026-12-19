/* Dimworld 工作台：无构建的原生 ES module 前端，直接接 axum API。
 *
 * 模块按职责分在 app/ 下：state 存 UI 状态，api 包后端请求，其余按
 * 角色 / 会话 / 消息 / 面板 / 生成切分；boot.js 负责事件绑定与首屏启动。
 */

import { boot } from "./app/boot.ts";
import { initAgentStage } from "./app/agent-stage.ts";
import { state } from "./app/state.ts";
import { initThemePicker } from "./theme.ts";
import { initDeck } from "./app/deck.ts";
import { initStudio } from "./app/studio.ts";
import { initReading } from "./app/reading.ts";

// Agent 的运行请求需要单聊上下文。用 getter 而不是一次性快照，避免启动时
// 单聊/群聊异步加载顺序把全局上下文冲掉。群聊暂不支持 scene.* 工具。
window.__dimworldGetAgentContext = () => {
  if (!state.character || !state.chatId || state.scene?.type === "group") return null;
  return {
    kind: "single",
    actor_id: state.character.id,
    chat_id: state.chatId,
    character_name: state.character.name || state.character.id,
  };
};

initThemePicker();
initReading();
boot();
initAgentStage();
initDeck();
initStudio();
