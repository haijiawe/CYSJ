// Agent 图片展示的纯函数。放在独立模块里，便于 Node 单测，
// 也避免把 URL 识别逻辑散落在消息渲染和工具轨迹两处。

const LOCAL_IMAGE_RE =
  /(?:^|[^\w/])((?:\.{0,2}\/)?(?:media\/(?:images|scenes)\/[A-Za-z0-9._-]+\.(?:png|jpe?g|webp)))/gi;
const MARKDOWN_IMAGE_RE = /!\[[^\]]*\]\(([^)\s]+)(?:\s+"[^"]*")?\)/g;
const REMOTE_IMAGE_RE = /https?:\/\/[^\s)"'<>]+\.(?:png|jpe?g|webp)(?:\?[^\s)"'<>]*)?/gi;

function pushUnique(target: string[], value: unknown) {
  const ref = String(value || "").trim();
  if (!ref) return;
  if (!target.includes(ref)) target.push(ref);
}

function isImageRef(value: unknown) {
  const ref = String(value || "").trim();
  if (!ref) return false;
  if (/^https?:\/\//i.test(ref)) return /\.(?:png|jpe?g|webp)(?:\?|$)/i.test(ref);
  return /^(?:\.{0,2}\/)?media\/(?:images|scenes)\/[A-Za-z0-9._-]+\.(?:png|jpe?g|webp)$/i.test(
    ref,
  );
}

/** 从一段回答/JSON 文本里提取图片引用，保持出现顺序并去重。 */
export function imageRefsFromText(text: unknown): string[] {
  const raw = String(text || "");
  const refs: string[] = [];
  for (const match of raw.matchAll(MARKDOWN_IMAGE_RE)) pushUnique(refs, match[1]);
  for (const match of raw.matchAll(LOCAL_IMAGE_RE)) pushUnique(refs, match[1]);
  for (const match of raw.matchAll(REMOTE_IMAGE_RE)) pushUnique(refs, match[0]);
  return refs;
}

/** 工具观察结果可能是对象、JSON 字符串或纯文本；统一递归找图片 URL。 */
export function imageRefsFromObservation(observation: unknown): string[] {
  if (observation === null || observation === undefined) return [];
  if (typeof observation === "string") {
    if (isImageRef(observation)) return [observation.trim()];
    try {
      return imageRefsFromObservation(JSON.parse(observation));
    } catch (_: unknown) {
      return imageRefsFromText(observation);
    }
  }
  if (Array.isArray(observation)) {
    return observation.flatMap((item: unknown) => imageRefsFromObservation(item));
  }
  if (typeof observation === "object") {
    const refs: string[] = [];
    for (const [key, value] of Object.entries(observation)) {
      if (typeof value === "string" && isImageRef(value)) {
        pushUnique(refs, value);
      } else if (value && typeof value === "object") {
        for (const ref of imageRefsFromObservation(value)) pushUnique(refs, ref);
      } else if (typeof value === "string" && /url|image|path/i.test(key)) {
        for (const ref of imageRefsFromText(value)) pushUnique(refs, ref);
      }
    }
    return refs;
  }
  return [];
}

/** 去掉图片标记，只留下文字；避免答案区同时出现裸 URL 和缩略图。 */
export function stripImageTokens(text: unknown) {
  return String(text || "")
    .replace(MARKDOWN_IMAGE_RE, "")
    .replace(LOCAL_IMAGE_RE, " ")
    .replace(REMOTE_IMAGE_RE, " ")
    .replace(/[ \t]+\n/g, "\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

/** 本地媒体走同源 assetUrl（会带访问令牌）；远程 URL 原样使用。 */
export function resolveImageSrc(ref: unknown, assetUrl: (path: string) => string) {
  const value = String(ref || "").trim();
  if (!value) return "";
  if (/^https?:\/\//i.test(value)) return value;
  const path = value.replace(/^\.?\//, "");
  return typeof assetUrl === "function" ? assetUrl(path) : `/${path}`;
}
