/* HTML 转义的唯一实现。
 *
 * 单独成模块的理由很实际：这里全是纯函数，不碰 DOM，所以 Node 里可以直接
 * 跑到 `tools/test-web.mjs` 的用例里；留在 shared.ts 会和 import 期的
 * `document.addEventListener` 绑在一起，任何测试都得先造一个假 DOM。
 */

/** 把任意值转成可安全插进 HTML 文本节点的字符串。 */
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

/** 已转义的 HTML 片段，用来让 `html` 模板知道哪些插值是可信的子模板。 */
class SafeHtml {
  readonly value: string;

  constructor(value: string) {
    this.value = value;
  }
  toString() {
    return this.value;
  }
}

/** `html` 模板产出的类型：对 TypeScript 表现为 string，可直接赋给 innerHTML。 */
export type HtmlString = string & { readonly __safeHtml?: true };

function renderHtmlValue(value: unknown): string {
  if (value instanceof SafeHtml) return value.value;
  if (Array.isArray(value)) return value.map(renderHtmlValue).join("");
  if (value === null || value === undefined || value === false || value === true) return "";
  return escapeHtml(value);
}

/**
 * 自动转义插值的 HTML 模板：
 *
 *   el.innerHTML = html`<span title="${name}">${name}</span>`;
 *
 * 所有插值默认转义；嵌套 `html\`...\`` 的结果、或已经是可信字符串的
 * `trustedHtml(...)` 原样插入；数组逐项拼接（同上规则）。返回值运行时是
 * 带 toString 的对象，赋给 innerHTML 或拼进模板字符串都会被浏览器转回文本。
 */
export function html(strings: TemplateStringsArray, ...values: unknown[]): HtmlString {
  let out = strings[0] ?? "";
  for (let index = 0; index < values.length; index += 1) {
    out += renderHtmlValue(values[index]);
    out += strings[index + 1] ?? "";
  }
  return new SafeHtml(out) as unknown as HtmlString;
}

/** 把已自行转义/可信的字符串显式标成可插入 `html` 模板的片段。 */
export function trustedHtml(value: string): HtmlString {
  return new SafeHtml(String(value ?? "")) as unknown as HtmlString;
}