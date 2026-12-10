// 工作台 · 路径、时间、消息文本与世界书激活的格式化
import { assetUrl, escapeAttr, escapeHtml } from "./api.ts";
import { state } from "./state.ts";

export function avatarUrl(card: any) {
  if (!card || card.has_avatar === false) return "";
  // 走 assetUrl：开了令牌时头像也得带凭据，否则全是裂图。
  if (card.avatar_url) return assetUrl(card.avatar_url);
  if (card.id) return assetUrl(`api/characters/${encodeURIComponent(card.id)}/avatar`);
  return "";
}

export function chatPath(characterId: any = state.character?.id, chatId: any = state.chatId) {
  return `api/chats/${encodeURIComponent(characterId)}/${encodeURIComponent(chatId)}`;
}

export function settingsPath(characterId: any = state.character?.id, chatId: any = state.chatId) {
  return `${chatPath(characterId, chatId)}/settings`;
}

export function worldInfoPath(characterId: any = state.character?.id) {
  return `api/characters/${encodeURIComponent(characterId)}/world-info`;
}

export function timeLabel(value: any) {
  if (!value) return "";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" });
}

export function dateLabel(ms: any) {
  if (!ms) return "";
  const date = new Date(ms);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleDateString("zh-CN", { month: "numeric", day: "numeric" });
}

export function formatMessage(text: any) {
  const raw = String(text ?? "");
  const blocks: string[] = [];
  // 先把代码块抽出来，避免里面的星号、反引号被行内规则改写。
  let source = raw.replace(/```([A-Za-z0-9_+-]*)\n?([\s\S]*?)```/g, (_: any, lang: any, code: any) => {
    const cls = lang ? ` class="language-${escapeAttr(lang)}"` : "";
    blocks.push(`<pre class="code-block"><code${cls}>${escapeHtml(code.replace(/\n$/, ""))}</code></pre>`);
    return `\u0000BLOCK${blocks.length - 1}\u0000`;
  });
  let html = escapeHtml(source);
  html = html.replace(/`([^`\n]+)`/g, "<code>$1</code>");
  html = html.replace(/\*\*([^*\n]+)\*\*/g, "<strong>$1</strong>");
  html = html.replace(/\*([^*\n]+)\*/g, "<em>$1</em>");
  html = html.replace(/\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g, '<a href="$2" target="_blank" rel="noopener noreferrer">$1</a>');
  html = html.replace(/^#{3,6}\s+(.+)$/gm, "<h4>$1</h4>");
  html = html.replace(/(?:^|\n)((?:[-*]\s+[^\n]+\n?)+)/g, (match: any, block: any) => {
    const items = block.trim().split(/\n/).map((line: any) => `<li>${line.replace(/^[-*]\s+/, "")}</li>`).join("");
    return `\n<ul>${items}</ul>`;
  });
  html = html.replace(/(?:^|\n)((?:\d+\.\s+[^\n]+\n?)+)/g, (match: any, block: any) => {
    const items = block.trim().split(/\n/).map((line: any) => `<li>${line.replace(/^\d+\.\s+/, "")}</li>`).join("");
    return `\n<ol>${items}</ol>`;
  });
  html = html.split(/\n{2,}/).map((part: any) => {
    const trimmed = part.trim();
    if (!trimmed) return "";
    if (/^<(ul|ol|h4|pre)/.test(trimmed)) return trimmed;
    if (/^\u0000BLOCK\d+\u0000$/.test(trimmed)) return trimmed;
    return `<p>${trimmed.replace(/\n/g, "<br>")}</p>`;
  }).join("");
  html = html.replace(/\u0000BLOCK(\d+)\u0000/g, (_: any, index: any) => blocks[Number(index)] || "");
  html = html.replace(/“([^”\n]+)”/g, '<span class="quote">“$1”</span>');
  return html;
}

function chatTimeLabel(id: any) {
  const match = /^chat-(\d{4})(\d{2})(\d{2})-(\d{2})(\d{2})/.exec(id);
  if (!match) return "";
  return `会话 ${Number(match[2])}/${Number(match[3])} ${match[4]}:${match[5]}`;
}

export function chatLabel(id: any) {
  if (!id) return "未选择会话";
  if (id === "default") return "默认会话";
  if (id === "default_branch") return "默认分支";
  const chats = Array.isArray(state.chats) ? state.chats : [];
  const chatIndex = chats.indexOf(id);
  if (chatIndex >= 0) return chatIndex === 0 ? "开场" : `对话 ${chatIndex + 1}`;
  const sceneChats = Array.isArray(state.sceneChats) ? state.sceneChats : [];
  const sceneIndex = sceneChats.indexOf(id);
  if (sceneIndex >= 0) return sceneIndex === 0 ? "开场" : `对话 ${sceneIndex + 1}`;
  // 列表还没加载时，至少别把内部 ID 直接摆给用户。
  const stampLabel = chatTimeLabel(id);
  if (stampLabel) return stampLabel;
  return "历史会话";
}

export function messageText(msg: any) {
  if (!msg) return "";
  const swipes = Array.isArray(msg.swipes) ? msg.swipes : [];
  const idx = Number.isInteger(msg.swipe_id) ? msg.swipe_id : 0;
  if (swipes.length && typeof swipes[idx] === "string") return swipes[idx];
  return msg.mes || "";
}

export function effective(key: any) {
  const local = state.chatSettings?.[key];
  if (local !== null && local !== undefined && local !== "") return local;
  const fallback = state.globalSettings?.defaults?.[key];
  if (fallback !== null && fallback !== undefined) return fallback;
  return undefined;
}

export function activeWorldEntries() {
  const disabled = new Set(state.chatSettings?.disabled_world_info || []);
  return state.worldEntries.filter((entry: any) => !entry.disable && !disabled.has(entry.uid));
}

export function contextWorldActivation() {
  return state.context?.activated_world_info
    ? state.context.activated_world_info.length
    : null;
}
