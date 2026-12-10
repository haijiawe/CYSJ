/* 舞台（assets/app/*）与后台（assets/backstage/*）共用的前端小工具。
 *
 * 两边现在都是原生 ES module，直接 import 同一份实现：以前每个函数在两边
 * 各抄一份，改一处忘一处，令牌逻辑就只修了半边。
 */

const API_ROOT = (() => {
  const path = location.pathname.replace(/\/[^/]*$/, "");
  return path === "/" ? "" : path.replace(/\/$/, "");
})();

/** 网络边界上的 JSON 形状由调用方按接口声明；这里只负责搬运。 */
export type JsonRecord = Record<string, unknown>;

export function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === "string") return error;
  try {
    return JSON.stringify(error);
  } catch {
    return String(error);
  }
}

export function isAbortError(error: unknown): boolean {
  return error instanceof Error && error.name === "AbortError";
}

export function apiUrl(path: string) {
  return `${API_ROOT}/${path}`.replace(/\/{2,}/g, "/");
}

// ── 访问令牌 ──────────────────────────────────────────────
// 服务端只有配了 --token / DIMWORLD_TOKEN 才校验；没配时这里全程不发头。
const TOKEN_KEY = "dimworld_token";

// 手机首次打开可以用 ?token=... 免手输；存进 localStorage 后立刻从地址栏抹掉。
// 令牌只在同源页面读取，不写入日志或后续外链。
(() => {
  try {
    const url = new URL(location.href);
    const token = url.searchParams.get("token");
    if (!token || !token.trim()) return;
    localStorage.setItem(TOKEN_KEY, token.trim());
    url.searchParams.delete("token");
    history.replaceState(null, "", `${url.pathname}${url.search}${url.hash}`);
  } catch {}
})();

export function readToken(): string {
  try {
    return localStorage.getItem(TOKEN_KEY) || "";
  } catch {
    return "";
  }
}

export function withToken(options: RequestInit = {}): RequestInit {
  const token = readToken();
  if (!token) return options;
  const headers = new Headers(options.headers || {});
  headers.set("x-dimworld-token", token);
  return { ...options, headers };
}

/// 令牌填错时清掉，让下一次请求重新问。
export function clearToken() {
  try {
    localStorage.removeItem(TOKEN_KEY);
  } catch {}
}

/// 令牌没填时问一次；工作台发消息前的 401 分支直接用它。
export function askToken() {
  const input = window.prompt(
    "这个服务开启了访问令牌校验。请输入访问令牌（启动参数 --token 或环境变量 DIMWORLD_TOKEN）：",
  );
  if (!input || !input.trim()) return false;
  try {
    localStorage.setItem(TOKEN_KEY, input.trim());
  } catch {}
  return true;
}

/// <img src> 带不了自定义头，令牌只能走查询串。
export function assetUrl(path: string) {
  const url = apiUrl(path);
  const token = readToken();
  if (!token) return url;
  const separator = url.includes("?") ? "&" : "?";
  return `${url}${separator}token=${encodeURIComponent(token)}`;
}

/// 下载也走带 `x-dimworld-token` 的 fetch，不把令牌拼进 URL。
/// `pathOrUrl` 可以是 API 相对路径，也可以是同源绝对地址。
export async function downloadFile(pathOrUrl: string, filename = "") {
  const url = /^https?:\/\//i.test(pathOrUrl)
    ? pathOrUrl
    : apiUrl(pathOrUrl);
  // 令牌只发给同源：这个函数是公开工具，不能被外部链接顺手带上本地令牌。
  const sameOrigin = new URL(url, location.href).origin === location.origin;
  const auth = sameOrigin ? withToken() : {};
  let res = await fetch(url, auth);
  if (res.status === 401 && sameOrigin) {
    if (!readToken() && !askToken()) throw new Error("需要访问令牌");
    res = await fetch(url, withToken());
  }
  if (!res.ok) {
    let message = `${res.status} ${res.statusText}`;
    try {
      const body = (await res.json()) as JsonRecord;
      if (typeof body.error === "string" && body.error) message = body.error;
    } catch {}
    throw new Error(message);
  }
  const blob = await res.blob();
  const objectUrl = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = objectUrl;
  link.download = filename || "";
  link.rel = "noopener";
  document.body.append(link);
  link.click();
  link.remove();
  // 给浏览器留出读取 blob 的时间，再释放。
  setTimeout(() => URL.revokeObjectURL(objectUrl), 60_000);
}

/// 后台很多导出入口直接渲染成 `<a href>`。在捕获阶段统一换成带认证头的
/// blob 下载，避免配置令牌后 401，也避免把令牌拼进查询串写进访问日志。
if (typeof document !== "undefined") {
  document.addEventListener(
    "click",
    (event: MouseEvent) => {
      const target = event.target;
      if (!(target instanceof Element)) return;
      const link = target.closest<HTMLAnchorElement>("a[href]");
      if (!link || link.target === "_blank" || link.hasAttribute("data-no-fetch")) {
        return;
      }
      let url: URL;
      try {
        url = new URL(link.href, location.href);
      } catch {
        return;
      }
      if (url.origin !== location.origin) return;
      if (!/\/(export|download)(\/|$)/.test(url.pathname)) return;
      event.preventDefault();
      downloadFile(url.href, link.getAttribute("download") || "").catch((err: unknown) =>
        toast(`下载失败：${errorMessage(err)}`, true),
      );
    },
    true,
  );
}

/// 发一次请求；401 时问令牌并重试，最多问两次（一次补全、一次改错）。
async function request(path: string, options: RequestInit = {}): Promise<Response> {
  let res = await fetch(apiUrl(path), withToken(options));
  if (res.status !== 401) return res;
  // 首屏会并发打好几个接口，一起撞 401。只要令牌已被别的请求问到手，
  // 这里直接用新值重试，不再弹第二次。
  if (!readToken() && !askToken()) return res;
  res = await fetch(apiUrl(path), withToken(options));
  if (res.status !== 401) return res;
  // 手里这个值是错的，清掉再问一次；否则用户永远卡在 401。
  clearToken();
  if (!askToken()) return res;
  return fetch(apiUrl(path), withToken(options));
}

/**
 * 接口返回体在边界处仍是动态 JSON；具体字段由调用方用泛型声明。
 * 不给泛型时保留 any，避免把整个工作台的调用点一次性重写成断言。
 */
export async function getJSONWithMeta<T = any>(
  path: string,
  options: RequestInit = {},
): Promise<{ data: T; response: Response }> {
  const res = await request(path, options);
  if (!res.ok) {
    let message = `${res.status} ${res.statusText}`;
    try {
      const body = (await res.json()) as JsonRecord;
      if (typeof body.error === "string" && body.error) message = body.error;
    } catch {}
    throw new Error(message);
  }
  return { data: (await res.json()) as T, response: res };
}

export async function getJSON<T = any>(path: string, options: RequestInit = {}): Promise<T> {
  return (await getJSONWithMeta<T>(path, options)).data;
}

function jsonRequest(method: string, body: unknown, options: RequestInit): RequestInit {
  const headers = new Headers(options.headers || {});
  if (!headers.has("content-type")) headers.set("content-type", "application/json");
  return { ...options, method, headers, body: JSON.stringify(body ?? {}) };
}

export function postJSONWithMeta<T = any>(path: string, body: unknown = undefined, options: RequestInit = {}) {
  return getJSONWithMeta<T>(path, jsonRequest("POST", body, options));
}

export function postJSON<T = any>(path: string, body: unknown = undefined, options: RequestInit = {}) {
  return getJSON<T>(path, jsonRequest("POST", body, options));
}

export function putJSON<T = any>(path: string, body: unknown = undefined, options: RequestInit = {}) {
  return getJSON<T>(path, jsonRequest("PUT", body, options));
}

export function putJSONWithMeta<T = any>(path: string, body: unknown = undefined, options: RequestInit = {}) {
  return getJSONWithMeta<T>(path, jsonRequest("PUT", body, options));
}

export function patchJSON<T = any>(path: string, body: unknown = undefined, options: RequestInit = {}) {
  return getJSON<T>(path, jsonRequest("PATCH", body, options));
}

export function deleteJSON<T = any>(path: string, body: unknown = undefined) {
  return getJSON<T>(path, {
    method: "DELETE",
    headers: { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
}

export function escapeHtml(value: unknown) {
  return String(value ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

/// 属性值里还要挡反引号，否则拼进模板字符串能被提前闭合。
export function escapeAttr(value: unknown) {
  return escapeHtml(value).replace(/`/g, "&#96;");
}

// CSP 的 script-src 不允许内联 onerror；在捕获阶段统一收头像加载失败，
// 隐藏破图并显示相邻的字母头像兜底。
document.addEventListener("error", (event: Event) => {
  const image = event.target;
  if (!(image instanceof HTMLImageElement)) return;
  if (!image.classList.contains("avatar") && !image.classList.contains("msg-avatar")) return;
  image.hidden = true;
  const fallback = image.nextElementSibling;
  if (fallback instanceof HTMLElement && fallback.classList.contains("avatar-fallback")) fallback.hidden = false;
}, true);

export function firstChar(name: unknown) {
  return [...String(name || "?")][0] || "?";
}

/// 旧样例角色卡和开局包的 creator 仍是 Troupe；只统一显示，不改用户数据。
export function creatorLabel(value: unknown) {
  const text = String(value || "").trim();
  return text.toLowerCase() === "troupe" ? "次元世界" : text;
}

const PROVIDER_LABELS: Record<string, string> = {
  openai: "OpenAI",
  deepseek: "DeepSeek",
  moonshot: "Moonshot",
  openrouter: "OpenRouter",
  mistralai: "Mistral",
  groq: "Groq",
  xai: "xAI",
  fireworks: "Fireworks",
  siliconflow: "SiliconFlow",
  custom: "自定义 / 本地",
  claude: "Anthropic Claude",
  makersuite: "Google Gemini",
  "text-generation-webui": "Text Generation WebUI",
  koboldai: "KoboldAI",
};

/// 显示“模型商”而不是协议名：本地/自建网关不应被误标成 OpenAI。
export function providerDisplayName(provider: unknown, apiBase: unknown = "") {
  const id = String(provider || "").trim().toLowerCase();
  const base = String(apiBase || "").trim();
  if (id === "custom") return PROVIDER_LABELS.custom;
  if (id === "openai" && base && !/^https:\/\/api\.openai\.com(?:\/|$)/i.test(base)) {
    return PROVIDER_LABELS.custom;
  }
  return PROVIDER_LABELS[id] || String(provider || "") || PROVIDER_LABELS.custom;
}

export function clampText(value: unknown, max = 120) {
  const text = String(value || "")
    .replace(/\s+/g, " ")
    .trim();
  if (text.length <= max) return text;
  return `${text.slice(0, max)}…`;
}

export function setStatus(text: unknown, isError = false) {
  const message = String(text ?? "");
  // 顶栏空间有限：模型名已在场景条里，状态胶囊只保留“已连接”，完整信息放进 title。
  const labelText = message.includes("· 已连接") ? "已连接" : message;
  const label = document.getElementById("statusText");
  if (label) {
    label.textContent = labelText;
    label.title = message;
  }
  const pill = document.getElementById("statusPill");
  if (pill) {
    pill.classList.toggle("error", isError);
    pill.title = message;
    pill.setAttribute("aria-label", message);
  }
}

let toastTimer = 0;
export function toast(message: string, isError = false) {
  const el = document.getElementById("toast");
  if (!el) return;
  el.textContent = message;
  el.classList.toggle("error", isError);
  el.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    el.hidden = true;
  }, isError ? 4200 : 2400);
}
