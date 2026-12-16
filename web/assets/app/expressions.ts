// 工作台 · 文字表情：情绪推断与 Emoji / 颜文字映射
import type { ChatMessage } from "./types.ts";

export const EXPRESSION_EMOTIONS = [
  "neutral",
  "smile",
  "laugh",
  "shy",
  "sad",
  "angry",
  "surprised",
  "thinking",
  "sleepy",
  "smug",
];

export const EXPRESSION_LABELS: Record<string, string> = {
  neutral: "平静",
  smile: "微笑",
  laugh: "大笑",
  shy: "害羞",
  sad: "难过",
  angry: "生气",
  surprised: "惊讶",
  thinking: "思考",
  sleepy: "困倦",
  smug: "得意",
};

export interface TextExpression {
  emotion: string;
  label: string;
  emoji: string;
  kaomoji: string;
}

/** 十种情绪对应的文字表情：小黄脸 Emoji + 颜文字。 */
export const TEXT_EXPRESSIONS: Record<string, { emoji: string; kaomoji: string }> = {
  neutral: { emoji: "😐", kaomoji: "(￣_￣)" },
  smile: { emoji: "😊", kaomoji: "(＾▽＾)" },
  laugh: { emoji: "😂", kaomoji: "(≧▽≦)" },
  shy: { emoji: "😳", kaomoji: "(*/ω＼*)" },
  sad: { emoji: "😢", kaomoji: "(T_T)" },
  angry: { emoji: "😠", kaomoji: "(｀Д´)" },
  surprised: { emoji: "😲", kaomoji: "(°o°)" },
  thinking: { emoji: "🤔", kaomoji: "(・_・?)" },
  sleepy: { emoji: "😴", kaomoji: "(－_－) zzZ" },
  smug: { emoji: "😏", kaomoji: "(￣▽￣)" },
};

export const TEXT_EXPRESSION_LIST: TextExpression[] = EXPRESSION_EMOTIONS.map((emotion) => ({
  emotion,
  label: EXPRESSION_LABELS[emotion],
  emoji: TEXT_EXPRESSIONS[emotion].emoji,
  kaomoji: TEXT_EXPRESSIONS[emotion].kaomoji,
}));

// 先匹配强特征，再看弱特征；同一句里得分最高的情绪胜出。
// 这不是“懂语义”，但稳定、离线、零成本，弱模型也不会把标签漏给用户。
const EMOTION_RULES = [
  { emotion: "laugh", weight: 5, re: /(哈哈+|笑死|捧腹|大笑|笑出声|前仰后合|lol|lmao|www)/i },
  { emotion: "smile", weight: 3, re: /(微笑|笑意|轻笑|嘴角.*(扬|弯)|笑了笑|莞尔|smile|grin)/i },
  { emotion: "shy", weight: 4, re: /(脸红|害羞|羞红|别过脸|耳根.*红|不好意思|blush|shy)/i },
  { emotion: "sad", weight: 4, re: /(哭|泪|难过|悲伤|失落|叹.*气|垂下眼|哽咽|抽泣|sad|tear|cry)/i },
  { emotion: "angry", weight: 4, re: /(怒|生气|咬牙|皱眉|混蛋|滚开|恼火|气愤|angry|mad|furious)/i },
  { emotion: "surprised", weight: 4, re: /(惊|愣|瞪大|竟然|居然|诧异|震惊|意想不到|surprise|shock|what)/i },
  { emotion: "sleepy", weight: 4, re: /(困|睡意|打哈欠|哈欠|慵懒|迷迷糊糊|sleepy|yawn|drowsy)/i },
  { emotion: "smug", weight: 4, re: /(哼|得意|挑眉|玩味|勾唇|坏笑|嗤笑|smirk|smug)/i },
  { emotion: "thinking", weight: 3, re: /(沉吟|沉思|思索|思考|疑惑|歪头|托腮|想了想|大概|也许|hmm|think)/i },
  { emotion: "angry", weight: 2, re: /(闭嘴|少来|别碰|可恶)/i },
  { emotion: "sad", weight: 2, re: /(对不起|抱歉|遗憾)/i },
  { emotion: "smile", weight: 1, re: /(谢谢|欢迎|很高兴|喜欢)/i },
];

export function inferEmotion(text: unknown) {
  const value = String(text || "");
  if (!value.trim()) return "neutral";
  let best = "neutral";
  let bestScore = 0;
  for (const rule of EMOTION_RULES) {
    const matches = value.match(new RegExp(rule.re.source, `${rule.re.flags.includes("g") ? rule.re.flags : `${rule.re.flags}g`}`));
    if (!matches) continue;
    const score = rule.weight + Math.min(2, matches.length - 1) * 0.5;
    if (score > bestScore) {
      best = rule.emotion;
      bestScore = score;
    }
  }
  return best;
}

export function isEmotion(value: unknown): value is string {
  return typeof value === "string" && EXPRESSION_EMOTIONS.includes(value);
}

export function textExpression(emotion: unknown): TextExpression | null {
  if (!isEmotion(emotion)) return null;
  const display = TEXT_EXPRESSIONS[emotion];
  if (!display) return null;
  return {
    emotion,
    label: EXPRESSION_LABELS[emotion] || emotion,
    emoji: display.emoji,
    kaomoji: display.kaomoji,
  };
}

export function emotionForMessage(msg: ChatMessage) {
  const explicit = msg?.extra?.dimworld_emotion;
  if (isEmotion(explicit)) return explicit;
  const index = Number(msg?.swipe_id || 0);
  const text = msg?.swipes?.[index] || msg?.mes || "";
  return inferEmotion(text);
}

export function textExpressionForMessage(msg: ChatMessage) {
  return textExpression(emotionForMessage(msg));
}