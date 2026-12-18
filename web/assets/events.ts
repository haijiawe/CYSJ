// 统一声明所有 window/document 级 dimworld:* 自定义事件，避免散落字符串导致的拼写漂移。
// 事件名仍保持原有字符串值，外部脚本或旧监听器不受影响。
export const EVENTS = {
  agentContext: "dimworld:agent-context",
  agentDraftsChanged: "dimworld:agent-drafts-changed",
  agentRoleChanged: "dimworld:agent-role-changed",
  characterAvatarChanged: "dimworld:character-avatar-changed",
  characterAssetsChanged: "dimworld:character-assets-changed",
  chatLoaded: "dimworld:chat-loaded",
  closeCreator: "dimworld:close-creator",
  composerModeChanged: "dimworld:composer-mode-changed",
  creatorClosed: "dimworld:creator-closed",
  creatorOpened: "dimworld:creator-opened",
  expressionStyleChanged: "dimworld:expression-style-changed",
  groupSession: "dimworld:group-session",
  openAgent: "dimworld:open-agent",
  openCreator: "dimworld:open-creator",
  sceneChanged: "dimworld:scene-changed",
  sceneChatsChanged: "dimworld:scene-chats-changed",
  switchScene: "dimworld:switch-scene",
  themechange: "dimworld:themechange",
  toggleBrowser: "dimworld:toggle-browser",
  usageRefresh: "dimworld:usage-refresh",
  worldInfoActivated: "dimworld:world-info-activated",
} as const;

export type DimworldEventName = (typeof EVENTS)[keyof typeof EVENTS];
