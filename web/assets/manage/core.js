// 管理页共享工具。通用的 fetch / 令牌 / 转义都在 ../shared.js，
// 这里只保留管理页独有的布局与 SSE 读取。
import { assetUrl, escapeHtml } from "../shared.js";

export {
  apiUrl,
  getJSON,
  postJSON,
  putJSON,
  deleteJSON,
  escapeHtml,
  firstChar,
  readToken,
  withToken,
  setStatus,
  toast,
} from "../shared.js";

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

export function readSSE(response, onEvent) {
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  return (async () => {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      const blocks = buffer.split("\n\n");
      buffer = blocks.pop() || "";
      for (const block of blocks) {
        const line = block.split("\n").find((row) => row.startsWith("data:"));
        if (!line) continue;
        try {
          onEvent(JSON.parse(line.slice(5).trim()));
        } catch (_) {}
      }
    }
  })();
}
