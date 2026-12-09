// 后台共享工具。通用的 fetch / 令牌 / 转义都在 ../dist/shared.js?v=20261210ts1，
// 这里只保留后台独有的布局与 SSE 读取。
import { assetUrl, escapeHtml } from "../dist/shared.js?v=20261210ts1";
export { readSSE } from "../dist/sse.js?v=20261210ts1";

export {
  apiUrl,
  getJSON,
  getJSONWithMeta,
  postJSON,
  putJSON,
  putJSONWithMeta,
  deleteJSON,
  escapeHtml,
  firstChar,
  providerDisplayName,
  readToken,
  withToken,
  setStatus,
  toast,
} from "../dist/shared.js?v=20261210ts1";

export function avatarUrl(id) {
  return assetUrl(`api/characters/${encodeURIComponent(id)}/avatar`);
}

/// 通用“左列表 + 右编辑”布局；组件只渲染列表与详情。
export function splitShell(title, subtitle, listHtml, detailHtml) {
  return `
    <div class="manage-split">
      <aside class="manage-list">
        <div class="manage-list-head">
          <div><div class="eyebrow">${escapeHtml(subtitle)}</div><h2>${escapeHtml(title)}</h2></div>
          <div class="manage-count" data-role="count">—</div>
        </div>
        <div class="manage-list-body">${listHtml}</div>
      </aside>
      <section class="manage-detail">${detailHtml}</section>
    </div>`;
}
