// Agent 工作台 · 设置弹窗、MCP 状态懒加载与延迟初始化按钮。
import { toast } from "./shared.ts";
import { $ } from "./agent-shell.ts";
import { el } from "./agent-shell.ts";
import { loadMcpStatus } from "./agent-mcp.ts";
let mcpStatusPromise: Promise<void> | null = null;
export function ensureMcpStatusLoaded(): Promise<void> {
  if (!mcpStatusPromise) mcpStatusPromise = loadMcpStatus();
  return mcpStatusPromise;
}

/** 首次悬浮/聚焦时预取、首次点击时初始化；初始化完成后重放这次点击。 */
export function lazyClickInit(id: string, init: () => Promise<void>) {
  const button = document.getElementById(id);
  if (!button) return;
  let ready = false;
  let initPromise: Promise<void> | null = null;
  let replaying = false;
  const ensure = () => {
    if (!initPromise) {
      initPromise = init().catch((err: unknown) => {
        initPromise = null;
        throw err;
      });
    }
    return initPromise;
  };
  const preload = () => {
    if (!ready) void ensure().then(() => { ready = true; }).catch((err: unknown) => { console.warn("后台操作失败，已忽略", err); });
  };
  button.addEventListener("pointerenter", preload, { once: true });
  button.addEventListener("focus", preload, { once: true });
  button.addEventListener("click", (event) => {
    if (ready) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    if (replaying) return;
    replaying = true;
    void ensure()
      .then(() => {
        ready = true;
        replaying = false;
        button.click();
      })
      .catch((err: unknown) => {
        replaying = false;
        toast(`模块加载失败：${err instanceof Error ? err.message : String(err)}`, true);
      });
  });
}

export function syncSettingsAdvancedVisibility() {
  const row = el.settingsDialog?.querySelector<HTMLElement>(".auto-repair-row");
  if (!row) return;
  row.hidden = (el.profile?.value || "all") !== "engineering";
}

export function openSettings(section: string) {
  if (!el.settingsDialog) return;
  syncSettingsAdvancedVisibility();
  if (!el.settingsDialog.open) el.settingsDialog.showModal();
  if (section) void ensureMcpStatusLoaded();
  if (!section) return;
  const target = section === "tools"
    ? $("toolsSection")
    : section === "permissions"
      ? $("permissionsSection")
      : el.settingsDialog.querySelector(".settings-section");
  if (!target) return;
  requestAnimationFrame(() => {
    const body = el.settingsDialog.querySelector(".dialog-body");
    if (!body) return;
    const top = target.getBoundingClientRect().top
      - body.getBoundingClientRect().top
      + body.scrollTop
      - 8;
    body.scrollTo({ top: Math.max(0, top), behavior: "smooth" });
  });
}

export function closeSettings() {
  if (el.settingsDialog?.open) el.settingsDialog.close();
}


