// MCP 面板 · 配置备份列表渲染。
import { html } from "./shared.ts";
import { el } from "./agent-shell.ts";
import { state } from "./agent-state.ts";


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
import { formatMcpTime } from "./agent-mcp-format.ts";

export function renderMcpStatusView(deps: { resetEditor: () => void; renderServers: () => void }) {
  if (!el.mcpStatusText || !el.mcpStatusHint || !el.mcpDot || !el.reloadMcp) return;
  const data = state.mcp;
  const configured = Boolean(data?.configured);
  if (el.mcpConfigPath && data?.path && document.activeElement !== el.mcpConfigPath) {
    el.mcpConfigPath.value = data.path;
  }
  if (el.mcpConfigError) {
    el.mcpConfigError.hidden = !data?.config_error;
    el.mcpConfigError.textContent = data?.config_error ? `配置读取失败：${data.config_error}` : "";
  }
  if (el.mcpAdd) el.mcpAdd.hidden = !configured;
  if (!configured && state.mcpEditingName) deps.resetEditor();
  el.reloadMcp.textContent = state.mcpBusy ? "重载中…" : "重载";
  el.reloadMcp.disabled = !configured || state.mcpBusy;
  if (el.setMcpConfigPath) el.setMcpConfigPath.disabled = state.mcpBusy;
  if (el.clearMcpConfigPath) el.clearMcpConfigPath.disabled = !configured || state.mcpBusy;
  if (el.exportMcp) el.exportMcp.disabled = !configured;
  if (el.importMcp) el.importMcp.disabled = state.mcpBusy;
  if (el.refreshMcpBackups) el.refreshMcpBackups.disabled = !configured;
  deps.renderServers();
  renderMcpBackups();
  if (state.mcpError) {
    el.mcpDot.className = "mcp-dot warn";
    el.mcpStatusText.textContent = "MCP 状态读取失败";
    el.mcpStatusHint.textContent = state.mcpError;
    return;
  }
  if (!data) {
    el.mcpDot.className = "mcp-dot";
    el.mcpStatusText.textContent = "MCP 状态读取中…";
    el.mcpStatusHint.textContent = "正在读取运行时 MCP 配置。";
    return;
  }
  if (!configured) {
    el.mcpDot.className = "mcp-dot";
    el.mcpStatusText.textContent = "MCP 未配置";
    el.mcpStatusHint.textContent = "在下方填写配置文件绝对路径，点“切换 / 创建”即可启用 MCP。";
    return;
  }
  const connected = Array.isArray(data.connected) ? data.connected.length : 0;
  const failures = Array.isArray(data.failures) ? data.failures : [];
  const total = connected + failures.length;
  if (state.mcpReloadFailures.length) {
    el.mcpDot.className = "mcp-dot warn";
    el.mcpStatusText.textContent = `MCP ${data.tools || 0} 个工具 · 重载失败，已保留旧工具`;
    el.mcpStatusHint.textContent = `失败：${state.mcpReloadFailures.slice(0, 2).join("；")}`;
    return;
  }
  el.mcpDot.className = failures.length ? "mcp-dot warn" : "mcp-dot ok";
  el.mcpStatusText.textContent = `MCP ${data.tools || 0} 个工具 · ${connected}/${total} 个 server`;
  const loaded = formatMcpTime(data.last_loaded_ms);
  el.mcpStatusHint.textContent = failures.length
    ? `失败：${failures.slice(0, 2).join("；")}`
    : loaded
      ? `最近加载 ${loaded}；可编辑、测试或启停单个 server。`
      : "可编辑、测试或启停单个 server。";
}