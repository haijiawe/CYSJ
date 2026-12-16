// 工作台 · 文字表情：情绪推断、两套展示风格与 Emoji / 颜文字映射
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
  "confused",
  "nervous",
  "scared",
  "embarrassed",
  "excited",
  "affectionate",
  "pout",
  "cold",
  "worried",
  "relieved",
  "bored",
  "playful",
  "touched",
  "determined",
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
  confused: "困惑",
  nervous: "紧张",
  scared: "害怕",
  embarrassed: "尴尬",
  excited: "兴奋",
  affectionate: "温柔",
  pout: "赌气",
  cold: "冷淡",
  worried: "担心",
  relieved: "安心",
  bored: "无聊",
  playful: "调皮",
  touched: "感动",
  determined: "坚定",
};

export const EXPRESSION_STYLE_KEY = "dimworld.expressionStyle";
export const EXPRESSION_STYLE_CHOSEN_KEY = "dimworld.expressionStyleChosen";
export const DEFAULT_EXPRESSION_STYLE = "kaomoji";

export const EXPRESSION_STYLES = [
  { id: "kaomoji", label: "颜文字", note: "默认 · 二次元与轻小说感更强", sample: "(＾▽＾) (T_T) (≧▽≦)" },
  { id: "emoji", label: "小黄脸 Emoji", note: "直观、跨字体更稳", sample: "😊 😢 😂" },
] as const;

export type ExpressionStyle = (typeof EXPRESSION_STYLES)[number]["id"];

export interface TextExpression {
  emotion: string;
  label: string;
  emoji: string;
  kaomoji: string;
  style: ExpressionStyle;
  styleLabel: string;
  text: string;
}

/** 每种情绪都有一组小黄脸 Emoji 与颜文字，前端按用户选择的风格只展示一套。 */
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
  confused: { emoji: "🤨", kaomoji: "(?_?)" },
  nervous: { emoji: "😅", kaomoji: "(；・∀・)" },
  scared: { emoji: "😨", kaomoji: "(ﾟдﾟ；)" },
  embarrassed: { emoji: "😬", kaomoji: "(・_・;)" },
  excited: { emoji: "🤩", kaomoji: "(≧∇≦)/" },
  affectionate: { emoji: "🥰", kaomoji: "(´▽｀)" },
  pout: { emoji: "😤", kaomoji: "(￣^￣)" },
  cold: { emoji: "😑", kaomoji: "(￣ー￣)" },
  worried: { emoji: "😟", kaomoji: "(＞﹏＜)" },
  relieved: { emoji: "😌", kaomoji: "(´∀｀)" },
  bored: { emoji: "🙄", kaomoji: "(－_－)…" },
  playful: { emoji: "😜", kaomoji: "(>ω<)" },
  touched: { emoji: "🥹", kaomoji: "(｡•́︿•̀｡)" },
  determined: { emoji: "💪", kaomoji: "(•̀ᴗ•́)و" },
};

function safeGet(key: string) {
  try {
    return typeof localStorage === "undefined" ? null : localStorage.getItem(key);
  } catch {
    return null;
  }
}

function safeSet(key: string, value: string) {
  try {
    if (typeof localStorage !== "undefined") localStorage.setItem(key, value);
  } catch {
    // 隐私模式/存储被禁用时仍可使用默认风格，只是不跨刷新记忆。
  }
}

export function isExpressionStyle(value: unknown): value is ExpressionStyle {
  return value === "kaomoji" || value === "emoji";
}

export function getExpressionStyle(): ExpressionStyle {
  const saved = safeGet(EXPRESSION_STYLE_KEY);
  return isExpressionStyle(saved) ? saved : DEFAULT_EXPRESSION_STYLE;
}

export function expressionStyleLabel(style: ExpressionStyle): string {
  return EXPRESSION_STYLES.find((item) => item.id === style)?.label || style;
}

export function setExpressionStyle(style: ExpressionStyle) {
  if (!isExpressionStyle(style)) return;
  safeSet(EXPRESSION_STYLE_KEY, style);
  safeSet(EXPRESSION_STYLE_CHOSEN_KEY, "1");
  if (typeof document !== "undefined") {
    document.dispatchEvent(new CustomEvent("dimworld:expression-style-changed", { detail: { style } }));
  }
}

export function hasChosenExpressionStyle() {
  return safeGet(EXPRESSION_STYLE_CHOSEN_KEY) === "1" || isExpressionStyle(safeGet(EXPRESSION_STYLE_KEY));
}

export const TEXT_EXPRESSION_LIST: TextExpression[] = EXPRESSION_EMOTIONS.map((emotion) => {
  const display = TEXT_EXPRESSIONS[emotion];
  return {
    emotion,
    label: EXPRESSION_LABELS[emotion],
    emoji: display.emoji,
    kaomoji: display.kaomoji,
    style: DEFAULT_EXPRESSION_STYLE,
    styleLabel: expressionStyleLabel(DEFAULT_EXPRESSION_STYLE),
    text: display.kaomoji,
  };
});

// 先匹配强特征，再看弱特征；同一句里得分最高的情绪胜出。
// 这不是“懂语义”，但稳定、离线、零成本；当模型没有调用表情工具时兜底。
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
  { emotion: "confused", weight: 4, re: /(困惑|不解|迷惑|什么意思|搞不懂|confused|puzzled)/i },
  { emotion: "nervous", weight: 4, re: /(紧张|心跳|手心出汗|不安|局促|nervous|anxious)/i },
  { emotion: "scared", weight: 4, re: /(害怕|恐惧|发抖|毛骨悚然|不敢|吓|scared|afraid|fearful)/i },
  { emotion: "embarrassed", weight: 4, re: /(尴尬|窘迫|难为情|社死|embarrass)/i },
  { emotion: "excited", weight: 4, re: /(兴奋|激动|迫不及待|眼睛发亮|excited|thrilled)/i },
  { emotion: "affectionate", weight: 3, re: /(温柔|宠溺|轻声|柔声|亲昵|蹭了蹭|affection|tender)/i },
  { emotion: "pout", weight: 4, re: /(赌气|嘟嘴|撇嘴|不理你|pout|sulk)/i },
  { emotion: "cold", weight: 4, re: /(冷淡|冷漠|面无表情|漠然|冷冰冰|cold|indifferent)/i },
  { emotion: "worried", weight: 4, re: /(担心|忧虑|发愁|放心不下|worried|concern)/i },
  { emotion: "relieved", weight: 4, re: /(松了口气|松一口气|安心|放心了|如释重负|relieved)/i },
  { emotion: "bored", weight: 4, re: /(无聊|打不起精神|兴致缺缺|乏味|bored)/i },
  { emotion: "playful", weight: 4, re: /(调皮|恶作剧|眨眨眼|吐舌|坏心眼|playful|tease)/i },
  { emotion: "touched", weight: 4, re: /(感动|鼻子一酸|眼眶发热|心头一暖|touched|moved)/i },
  { emotion: "determined", weight: 4, re: /(坚定|下定决心|咬紧牙|绝不退缩|determined|resolved)/i },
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

export function textExpression(emotion: unknown, style: ExpressionStyle = getExpressionStyle()): TextExpression | null {
  if (!isEmotion(emotion)) return null;
  const display = TEXT_EXPRESSIONS[emotion];
  if (!display) return null;
  return {
    emotion,
    label: EXPRESSION_LABELS[emotion] || emotion,
    emoji: display.emoji,
    kaomoji: display.kaomoji,
    style,
    styleLabel: expressionStyleLabel(style),
    text: style === "emoji" ? display.emoji : display.kaomoji,
  };
}

export function emotionForMessage(msg: ChatMessage) {
  const explicit = msg?.extra?.dimworld_emotion;
  if (isEmotion(explicit)) return explicit;
  const index = Number(msg?.swipe_id || 0);
  const text = msg?.swipes?.[index] || msg?.mes || "";
  return inferEmotion(text);
}

export function textExpressionForMessage(msg: ChatMessage, style: ExpressionStyle = getExpressionStyle()) {
  return textExpression(emotionForMessage(msg), style);
}

function syncExpressionStyleControls() {
  if (typeof document === "undefined") return;
  const style = getExpressionStyle();
  const meta = EXPRESSION_STYLES.find((item) => item.id === style) || EXPRESSION_STYLES[0];
  const trigger = document.querySelector<HTMLElement>(".expression-style-trigger");
  const chosen = hasChosenExpressionStyle();
  document.querySelector<HTMLElement>(".expression-style-picker")?.classList.toggle("is-first-run", !chosen);
  if (trigger) {
    const label = trigger.querySelector<HTMLElement>(".expression-style-trigger-label");
    if (label) label.textContent = chosen ? `表情：${meta.label}` : `表情：${meta.label} · 选一下`;
    trigger.title = chosen ? `角色表情风格：${meta.label}（点击切换）` : "首次使用：先选一个角色表情风格（默认颜文字）";
    trigger.setAttribute("aria-label", `切换角色表情风格，当前：${meta.label}`);
  }
  document.querySelectorAll<HTMLElement>("[data-expression-style-choice]").forEach((option) => {
    const on = option.dataset.expressionStyleChoice === style;
    option.classList.toggle("is-on", on);
    option.setAttribute("aria-checked", String(on));
  });
  const select = document.querySelector<HTMLSelectElement>("#setExpressionStyle");
  if (select && select.value !== style) select.value = style;
  const preview = document.querySelector<HTMLElement>("#expressionStylePreview");
  if (preview) preview.textContent = meta.sample;
}

function closeExpressionStyleMenu() {
  const picker = document.querySelector<HTMLElement>(".expression-style-picker");
  const menu = picker?.querySelector<HTMLElement>(".expression-style-menu");
  const trigger = picker?.querySelector<HTMLButtonElement>(".expression-style-trigger");
  if (menu) menu.hidden = true;
  trigger?.setAttribute("aria-expanded", "false");
}

/** 顶栏「表情」切换器 + 设置面板下拉：默认颜文字，随时可切小黄脸。 */
export function initExpressionStyleControls() {
  if (typeof document === "undefined") return;
  const actions = document.querySelector<HTMLElement>(".topbar-actions");
  if (actions && !actions.querySelector(".expression-style-picker")) {
    const picker = document.createElement("div");
    picker.className = "expression-style-picker";
    picker.innerHTML = `
      <button class="tb-btn expression-style-trigger" type="button" aria-haspopup="menu" aria-expanded="false">
        <span class="expression-style-trigger-label">表情：颜文字</span>
      </button>
      <div class="expression-style-menu" role="menu" aria-label="角色表情风格" hidden>
        <div class="expression-style-menu-head">角色表情风格 <small>默认颜文字</small></div>
        ${EXPRESSION_STYLES.map((item) => `
          <button class="expression-style-option" type="button" role="menuitemradio" aria-checked="false" data-expression-style-choice="${escapeForAttr(item.id)}">
            <span class="expression-style-sample">${escapeForHtml(item.sample)}</span>
            <span class="expression-style-copy"><b>${escapeForHtml(item.label)}</b><small>${escapeForHtml(item.note)}</small></span>
            <span class="expression-style-check" aria-hidden="true">✓</span>
          </button>`).join("")}
      </div>`;
    const status = actions.querySelector(".status");
    actions.insertBefore(picker, status || null);
    const trigger = picker.querySelector<HTMLButtonElement>(".expression-style-trigger");
    const menu = picker.querySelector<HTMLElement>(".expression-style-menu");
    trigger?.addEventListener("click", (event: MouseEvent) => {
      event.stopPropagation();
      if (!menu) return;
      const open = menu.hidden;
      closeExpressionStyleMenu();
      menu.hidden = !open;
      trigger.setAttribute("aria-expanded", String(open));
    });
    picker.addEventListener("click", (event: MouseEvent) => {
      if (!(event.target instanceof Element)) return;
      const option = event.target.closest<HTMLElement>("[data-expression-style-choice]");
      if (!option) return;
      const value = option.dataset.expressionStyleChoice;
      if (isExpressionStyle(value)) setExpressionStyle(value);
      closeExpressionStyleMenu();
    });
    document.addEventListener("pointerdown", (event: PointerEvent) => {
      if (!(event.target instanceof Element)) return;
      if (!picker.contains(event.target)) closeExpressionStyleMenu();
    });
    document.addEventListener("keydown", (event: KeyboardEvent) => {
      if (event.key === "Escape") closeExpressionStyleMenu();
    });
  }
  const select = document.querySelector<HTMLSelectElement>("#setExpressionStyle");
  if (select && !select.dataset.expressionBound) {
    select.dataset.expressionBound = "1";
    select.addEventListener("change", () => {
      if (isExpressionStyle(select.value)) setExpressionStyle(select.value);
    });
  }
  document.addEventListener("dimworld:expression-style-changed", syncExpressionStyleControls);
  syncExpressionStyleControls();
}

function escapeForHtml(value: string) {
  return value.replace(/[&<>"']/g, (ch) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[ch] || ch));
}

function escapeForAttr(value: string) {
  return escapeForHtml(value);
}