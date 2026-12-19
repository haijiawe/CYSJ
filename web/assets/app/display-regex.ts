// 工作台 · 只影响显示的正则
//
// 后端只跑 `display_only = false` 的规则：那些会改 prompt、改落盘正文。带
// `display_only` 的规则留给这里，在渲染每条消息前套一遍，屏幕上看到的是改写后的字，
// 存档、上下文、复制出来的原文都不变。
//
// 与后端的差异只在正则引擎：后端是 Rust 正则，这里是 JS RegExp。写法相近但不等价
// （例如 Rust 支持 `(?s)` 内联开关，JS 要靠 flags，或直接不支持 `\p{..}` 的某些写法），
// 所以这里逐条 try/catch，坏规则跳过，不让一条规则把整页消息弄没。
import { state } from "./state.ts";
import { messageText } from "./format.ts";
import type { ChatMessage, RegexRuleRecord } from "./types.ts";

/** 把 `(?i)` / `(?s)` / `(?m)` 这类开头内联开关转成 JS flags，再把剩下的交给 RegExp。 */
function compile(pattern: string, replacement: string) {
  let source = pattern;
  let flags = "g";
  const inline = /^\(\?([ims]+)\)/.exec(source);
  if (inline) {
    for (const flag of inline[1]) if (!flags.includes(flag)) flags += flag;
    source = source.slice(inline[0].length);
  }
  try {
    return { re: new RegExp(source, flags), replacement };
  } catch {
    return null;
  }
}

function rulesFor(isUser: boolean, isNarrator: boolean): RegexRuleRecord[] {
  const rules = Array.isArray(state.regexRules) ? state.regexRules : [];
  const wanted = isNarrator ? "slash_command" : isUser ? "user_input" : "assistant";
  return rules.filter((rule) => {
    if (!rule || rule.enabled === false || !rule.display_only) return false;
    const target = rule.target || "both";
    // both 只覆盖用户输入 + AI 输出，不包含旁白/斜杠命令。
    if (target === "both") return !isNarrator;
    return target === wanted;
  });
}

/** 对一段文本跑全部"只影响显示"的规则。 */
export function applyDisplayRules(text: string, isUser: boolean, isNarrator = false): string {
  if (!text) return text;
  let out = text;
  for (const rule of rulesFor(isUser, isNarrator)) {
    const compiled = compile(rule.pattern || "", rule.replacement || "");
    if (!compiled) continue;
    try {
      out = out.replace(compiled.re, compiled.replacement);
    } catch (err) {
      console.warn("显示正则失败，已跳过", rule.name, err);
    }
  }
  return out;
}

/** 清理模型误写进正文的表情工具伪标签，例如 `<expression_pick>neutral</expression_pick>`。 */
function stripPseudoExpressionTags(text: string): string {
  if (!/<expression/i.test(text)) return text;
  return text
    .replace(/<expression(?:[_.-]?(?:pick|emotion))?(?:\s[^>]*)?>[\s\S]*?<\/expression(?:[_.-]?(?:pick|emotion))?\s*>/gi, "")
    .replace(/<\/?expression(?:[_.-]?(?:pick|emotion))?(?:\s[^>]*)?\/?>/gi, "")
    .trim();
}

/** 渲染用文本：原文再过一遍显示正则。编辑框、复制、保存仍走 `messageText`。 */
export function displayText(msg: ChatMessage | null | undefined): string {
  const raw = messageText(msg);
  const text = msg?.is_user ? raw : stripPseudoExpressionTags(raw);
  return applyDisplayRules(text, !!msg?.is_user, msg?.extra?.narrator === true);
}