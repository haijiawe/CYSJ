// 工作台 · 后端请求与转义工具（从 shared.js 原样再导出）
import * as shared from "../shared.js";

export const {
  apiUrl,
  assetUrl,
  downloadFile,
  getJSON,
  getJSONWithMeta,
  postJSON,
  postJSONWithMeta,
  putJSON,
  putJSONWithMeta,
  deleteJSON,
  clearToken,
  escapeHtml,
  escapeAttr,
  firstChar,
  clampText,
  creatorLabel,
  providerDisplayName,
  setStatus,
  toast,
  withToken,
  askToken,
  readToken,
} = shared;
