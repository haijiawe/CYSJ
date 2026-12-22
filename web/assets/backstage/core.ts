// 后台共享工具。通用的 fetch / 令牌 / 转义都在 ../shared.ts，
// 这里只保留后台独有的布局与 SSE 读取。
import { assetUrl, escapeHtml } from "../shared.ts";
export { readSSE } from "../sse.ts";

export {
  apiUrl,
  getJSON,
  getJSONWithMeta,
  postJSON,
  putJSON,
  putJSONWithMeta,
  deleteJSON,
  escapeHtml,
  html,
  trustedHtml,
  firstChar,
  providerDisplayName,
  readToken,
  withToken,
  setStatus,
  toast,
} from "../shared.ts";

export function avatarUrl(id: string) {
  return assetUrl(`api/characters/${encodeURIComponent(id)}/avatar`);
}

/// 通用“左列表 + 右编辑”布局；组件只渲染列表与详情。
export function splitShell(title: string, subtitle: string, listHtml: string, detailHtml: string) {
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
