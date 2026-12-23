// 工作台输入区 · 菜单选项与模型展示格式化。
import { html, trustedHtml } from "./api.ts";

export function menuOption(attributes: string, label: string, hint: string, checked: boolean, disabled = false) {
  return html`<button type="button" class="composer-menu-item" role="menuitemradio" aria-checked="${checked ? "true" : "false"}" aria-disabled="${disabled ? "true" : "false"}" ${disabled ? "disabled" : ""} ${trustedHtml(attributes)}>
    <span><b>${label}</b>${hint ? html`<small>${hint}</small>` : ""}</span>
    <span class="check" aria-hidden="true">✓</span>
  </button>`;
}

export function shortModelLabel(id: string) {
  const text = String(id || "").trim();
  if (!text) return "";
  const parts = text.split("/");
  return parts[parts.length - 1] || text;
}

export function formatModelContext(entry: { context_length?: number | null; context_window?: number | null; max_input_tokens?: number | null }) {
  const value = Number(entry.context_length || entry.context_window || entry.max_input_tokens || 0);
  if (!Number.isFinite(value) || value <= 0) return "";
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(value % 1_000_000 === 0 ? 0 : 1)}M`;
  return `${Math.round(value / 1_000)}K`;
}