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