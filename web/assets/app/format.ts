// 工作台 · 路径、时间、消息文本与世界书激活的格式化
import { assetUrl, escapeAttr, escapeHtml } from "./api.ts";
import { state } from "./state.ts";
import type { CharacterCard, ChatMessage, WorldEntry } from "./types.ts";

export function avatarUrl(card: CharacterCard | null) {
  if (!card || card.has_avatar === false) return "";
  // 走 assetUrl：开了令牌时头像也得带凭据，否则全是裂图。
  if (card.avatar_url) return assetUrl(card.avatar_url);
  if (card.id) return assetUrl(`api/characters/${encodeURIComponent(card.id)}/avatar`);
  return "";
}

/// 右栏角色卡的主视觉：有主立绘用主立绘，否则退回头像。
export function portraitUrl(card: CharacterCard | null) {
  if (card?.portrait_url) return assetUrl(card.portrait_url);
  return avatarUrl(card);
}

export function chatPath(characterId: string | null | undefined = state.character?.id, chatId: string | null = state.chatId) {
  return `api/chats/${encodeURIComponent(characterId || "")}/${encodeURIComponent(chatId || "")}`;
}

export function settingsPath(characterId: string | null | undefined = state.character?.id, chatId: string | null = state.chatId) {
  return `${chatPath(characterId, chatId)}/settings`;
}

export function worldInfoPath(characterId: string | null | undefined = state.character?.id) {
  return `api/characters/${encodeURIComponent(characterId || "")}/world-info`;
}

export function timeLabel(value: string | number | Date | null | undefined) {
  if (!value) return "";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" });
}

export function dateLabel(ms: string | number | Date | null | undefined) {
  if (!ms) return "";
  const date = new Date(ms);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleDateString("zh-CN", { month: "numeric", day: "numeric" });
}

const FORMAT_CACHE = new Map<string, string>();
const FORMAT_CACHE_LIMIT = 600;

export function formatMessage(text: unknown) {
  const raw = String(text ?? "");
  const cached = FORMAT_CACHE.get(raw);
  if (cached !== undefined) return cached;
  const blocks: string[] = [];
  // 先把代码块抽出来，避免里面的星号、反引号被行内规则改写。
  let source = raw.replace(/```([A-Za-z0-9_+-]*)\n?([\s\S]*?)```/g, (_match: string, lang: string, code: string) => {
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
  html = html.replace(/(?:^|\n)((?:[-*]\s+[^\n]+\n?)+)/g, (_match: string, block: string) => {
    const items = block.trim().split(/\n/).map((line: string) => `<li>${line.replace(/^[-*]\s+/, "")}</li>`).join("");
    return `\n<ul>${items}</ul>`;
  });
  html = html.replace(/(?:^|\n)((?:\d+\.\s+[^\n]+\n?)+)/g, (_match: string, block: string) => {
    const items = block.trim().split(/\n/).map((line: string) => `<li>${line.replace(/^\d+\.\s+/, "")}</li>`).join("");
    return `\n<ol>${items}</ol>`;
  });
  html = html.split(/\n{2,}/).map((part: string) => {
    const trimmed = part.trim();
    if (!trimmed) return "";
    if (/^<(ul|ol|h4|pre)/.test(trimmed)) return trimmed;
    if (/^\u0000BLOCK\d+\u0000$/.test(trimmed)) return trimmed;
    return `<p>${trimmed.replace(/\n/g, "<br>")}</p>`;
  }).join("");
  html = html.replace(/\u0000BLOCK(\d+)\u0000/g, (_match: string, index: string) => blocks[Number(index)] || "");
  html = html.replace(/“([^”\n]+)”/g, '<span class="quote">“$1”</span>');
  if (FORMAT_CACHE.size >= FORMAT_CACHE_LIMIT) {
    const oldest = FORMAT_CACHE.keys().next().value;
    if (oldest !== undefined) FORMAT_CACHE.delete(oldest);
  }
  FORMAT_CACHE.set(raw, html);
  return html;
}

function chatTimeLabel(id: string) {
  const match = /^chat-(\d{4})(\d{2})(\d{2})-(\d{2})(\d{2})/.exec(id);
  if (!match) return "";
  return `会话 ${Number(match[2])}/${Number(match[3])} ${match[4]}:${match[5]}`;
}

export function chatLabel(id: string | null | undefined) {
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

export function messageText(msg: ChatMessage | null | undefined) {
  if (!msg) return "";
  const swipes = Array.isArray(msg.swipes) ? msg.swipes : [];
  const idx = Number.isInteger(msg.swipe_id) ? Number(msg.swipe_id) : 0;
  if (swipes.length && typeof swipes[idx] === "string") return swipes[idx];
  return msg.mes || "";
}

export function effective(key: string): string | number | boolean | undefined {
  const local = state.chatSettings?.[key];
  if (local !== null && local !== undefined && local !== "" && typeof local !== "object") {
    return local as string | number | boolean;
  }
  const fallback = state.globalSettings?.defaults?.[key];
  if (fallback !== null && fallback !== undefined && typeof fallback !== "object") {
    return fallback as string | number | boolean;
  }
  return undefined;
}

/** 旧会话会把玩家显示名存成 User / unused；这些占位符不该出现在界面上。 */
const USER_NAME_PLACEHOLDERS = new Set(["user", "unused"]);

/**
 * 玩家显示名的统一出口：优先当前会话的 persona / 手填名字，
 * 其次消息里存的名字，最后回退为中文「你」。
 */
export function userDisplayName(preferred?: unknown): string {
  for (const raw of [effective("user_name"), preferred]) {
    const name = String(raw ?? "").trim();
    if (!name) continue;
    if (USER_NAME_PLACEHOLDERS.has(name.toLowerCase())) continue;
    return name;
  }
  return "你";
}

export function activeWorldEntries(): WorldEntry[] {
  const disabled = new Set((state.chatSettings?.disabled_world_info || []).map(Number));
  return state.worldEntries.filter((entry) => entry.uid !== undefined && !entry.disable && !disabled.has(entry.uid));
}

export function contextWorldActivation() {
  return state.context?.activated_world_info
    ? state.context.activated_world_info.length
    : null;
}
