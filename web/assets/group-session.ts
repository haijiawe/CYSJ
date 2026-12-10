// 跨层共享的群聊会话快照。
//
// 后台群聊写，舞台顶栏的 Token 明细读；两边都不应该为了这件事互相 import
// 对方的模块。这里只放状态和事件，不碰 DOM，也不依赖 app/ 或 backstage/。
import type { GroupSession } from "./app/types.ts";

let current: GroupSession | null = null;

export function getGroupSession(): GroupSession | null {
  return current;
}

export function setGroupSession(session: GroupSession | null) {
  current = session || null;
  notify("dimworld:group-session");
}

export function clearGroupSession() {
  current = null;
  notify("dimworld:group-session");
}

/** 后台生成结束后通知舞台刷新用量；具体怎么拉数据由 app 层决定。 */
export function requestUsageRefresh() {
  notify("dimworld:usage-refresh");
}

function notify(name: string) {
  if (typeof document !== "undefined") {
    document.dispatchEvent(new Event(name));
  }
}
