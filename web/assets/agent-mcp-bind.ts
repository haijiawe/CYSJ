// Agent 工作台 · 工具与 MCP 面板事件绑定。
import { el } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import {
  addMcpServer,
  clearMcpConfigPath,
  editMcpServer,
  exportMcpConfig,
  getMcpPrompt,
  importMcpConfig,
  loadMcpBackups,
  loadMcpInspect,
  loadMcpStatus,
  loadTools,
  openMcpInspect,
  readMcpResource,
  reloadMcpConfig,
  removeMcpServer,
  resetMcpEditor,
  restoreMcpBackup,
  setMcpConfigPath,
  startMcpOAuth,
  testMcpServer,
  toggleMcpServer,
} from "./agent-mcp.ts";

export function bindMcpEvents(): void {
  el.refreshTools.addEventListener("click", () => {
    void loadTools();
    void loadMcpStatus();
  });
  el.reloadMcp?.addEventListener("click", () => void reloadMcpConfig());
  el.refreshMcpStatus?.addEventListener("click", () => {
    void loadMcpStatus();
    void loadMcpBackups();
  });
  el.setMcpConfigPath?.addEventListener("click", () => void setMcpConfigPath());
  el.clearMcpConfigPath?.addEventListener("click", () => void clearMcpConfigPath());
  el.exportMcp?.addEventListener("click", () => void exportMcpConfig());
  el.importMcp?.addEventListener("change", () => {
    const file = el.importMcp.files?.[0];
    el.importMcp.value = "";
    if (file) void importMcpConfig(file);
  });
  el.refreshMcpBackups?.addEventListener("click", () => void loadMcpBackups());
  el.addMcpServer?.addEventListener("click", () => void addMcpServer());
  el.cancelMcpEdit?.addEventListener("click", resetMcpEditor);
  el.mcpServerList?.addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button");
    if (!button || button.disabled) return;
    if (button.dataset.mcpDelete !== undefined) {
      void removeMcpServer(button.dataset.mcpDelete || "");
      return;
    }
    if (button.dataset.mcpEdit !== undefined) {
      editMcpServer(button.dataset.mcpEdit || "");
      return;
    }
    if (button.dataset.mcpTest !== undefined) {
      void testMcpServer(button.dataset.mcpTest || "");
      return;
    }
    if (button.dataset.mcpToggle !== undefined) {
      void toggleMcpServer(button.dataset.mcpToggle || "", button.dataset.enabled === "true");
      return;
    }
    if (button.dataset.mcpOauth !== undefined) {
      void startMcpOAuth(button.dataset.mcpOauth || "");
      return;
    }
    if (button.dataset.mcpInspect !== undefined) {
      openMcpInspect(button.dataset.mcpInspect || "", button.dataset.mcpTab || "resources");
    }
  });
  el.mcpBackupList?.addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-mcp-restore]");
    if (!button || button.disabled) return;
    void restoreMcpBackup(button.dataset.mcpRestore || "");
  });
  el.closeMcpInspect?.addEventListener("click", () => el.mcpInspectDialog?.close());
  el.mcpTabResources?.addEventListener("click", () => {
    state.mcpInspectTab = "resources";
    openMcpInspect(state.mcpInspectServer, "resources");
  });
  el.mcpTabPrompts?.addEventListener("click", () => {
    state.mcpInspectTab = "prompts";
    openMcpInspect(state.mcpInspectServer, "prompts");
  });
  el.mcpInspectBody?.addEventListener("click", (event: MouseEvent) => {
    const back = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-mcp-inspect-back]");
    if (back) {
      void loadMcpInspect();
      return;
    }
    const read = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-mcp-read-resource]");
    if (read) {
      void readMcpResource(read.dataset.mcpReadResource || "");
      return;
    }
    const prompt = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-mcp-get-prompt]");
    if (prompt) {
      void getMcpPrompt(prompt.dataset.mcpGetPrompt || "");
    }
  });

}
