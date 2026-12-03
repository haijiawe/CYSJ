/* Dimworld 工作台：无构建的原生 ES module 前端，直接接 axum API。
 *
 * 模块按职责分在 app/ 下：state 存 UI 状态，api 包后端请求，其余按
 * 角色 / 会话 / 消息 / 面板 / 生成切分；boot.js 负责事件绑定与首屏启动。
 */
import { boot } from "./app/boot.js";
import { initAgentStage } from "./app/agent-stage.js";

boot();
initAgentStage();
