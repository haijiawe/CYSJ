// 扩展组件：展示内置扩展清单，前端/后端 scopes 一眼分清；开关持久化到 data/extensions.json。
import { escapeHtml, getJSON, postJSON, splitShell, toast } from "./core.js";

const SCOPE_LABEL = { backend: "后端 Rust", frontend: "前端组件", both: "前后端" };

export function mount(root, state) {
  root.addEventListener("click", async (event) => {
    const button = event.target.closest("[data-extension-toggle]");
    if (!button) return;
    const id = button.dataset.extensionToggle;
    const enabled = button.dataset.enabled !== "true";
    try {
      await postJSON(`api/extensions/${encodeURIComponent(id)}`, { enabled });
      toast(`${enabled ? "已启用" : "已关闭"} ${id}`);
      await reload(root, state);
    } catch (err) { toast(err.message, true); }
  });
  reload(root, state);
}

export async function reload(root, state) {
  state.extensionPayload = await getJSON("api/extensions");
  render(root, state);
}

function render(root, state) {
  const payload = state.extensionPayload || { extensions: [], summary: {} };
  const list = payload.extensions || [];
  const cards = list.map((ext) => `
    <article class="extension-card ${ext.enabled ? "" : "off"}">
      <header>
        <div><b>${escapeHtml(ext.label)}</b><code>${escapeHtml(ext.id)}</code><span class="ext-state ${ext.enabled ? "on" : "off"}">${ext.enabled ? "已启用" : "已停用"}</span></div>
        <button class="manage-btn ${ext.enabled ? "ghost" : "primary"}" data-extension-toggle="${escapeHtml(ext.id)}" data-enabled="${ext.enabled}">${ext.enabled ? "停用" : "启用"}</button>
      </header>
      <p>${escapeHtml(ext.description)}</p>
      <footer>
        <span class="scope-tag ${ext.scope}">${SCOPE_LABEL[ext.scope] || ext.scope}</span>
        ${ext.endpoints.map((endpoint) => `<code>${escapeHtml(endpoint)}</code>`).join("")}
      </footer>
    </article>`).join("");
  root.innerHTML = splitShell(
    "扩展",
    "Extensions",
    `<div class="extension-summary">
      <div><b>${payload.summary?.enabled ?? 0}</b><span>已启用</span></div>
      <div><b>${payload.summary?.backend ?? 0}</b><span>后端能力</span></div>
      <div><b>${payload.summary?.frontend ?? 0}</b><span>前端入口</span></div>
    </div>
    <div class="manage-hint">关闭 TTS / 图像 / 向量后，对应接口返回 503，但聊天主链路不受影响。</div>`,
    `<div class="manage-editor-head"><div><div class="eyebrow">内置清单</div><h3>能力与入口</h3></div></div>
     <div class="extension-grid">${cards || '<div class="empty-state small"><span>没有扩展。</span></div>'}</div>`,
  );
  root.querySelector("[data-role=count]").textContent = `${list.length} 项`;
}
