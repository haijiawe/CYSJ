// MCP 面板 · 配置备份列表渲染。
import { html } from "./shared.ts";
import { el } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import { formatMcpTime } from "./agent-mcp-format.ts";

export function renderMcpBackups() {
  if (!el.mcpBackupList || !el.mcpBackupCount) return;
  const backups = Array.isArray(state.mcpBackups) ? state.mcpBackups : [];
  el.mcpBackupCount.textContent = String(backups.length);
  if (!state.mcp?.configured) {
    el.mcpBackupList.innerHTML = "";
    return;
  }
  if (!backups.length) {
    el.mcpBackupList.innerHTML = html`<p class="mcp-server-empty">还没有备份；每次写配置前会自动备份。</p>`;
    return;
  }
  el.mcpBackupList.innerHTML = html`${backups
    .map((backup) => {
      const name = String(backup.name || "");
      const time = formatMcpTime(backup.modified_ms);
      const size = Number(backup.bytes) ? `${Math.max(1, Math.round(Number(backup.bytes) / 1024))} KB` : "";
      return html`
        <div class="mcp-backup-item">
          <span title="${name}">${name}</span>
          <small>${[time, size].filter(Boolean).join(" · ")}</small>
          <button class="text-btn" type="button" data-mcp-restore="${name}">恢复</button>
        </div>`;
    })}`;
}