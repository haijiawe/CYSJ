// Agent 工作台 · 权限预设、编程模式与权限摘要。
import { html, toast } from "./shared.ts";
import type { AgentRun, AgentTool } from "./agent-types.ts";
import { el, isRoleplayRole } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import { loadTools } from "./agent-mcp.ts";
import { renderSuggestionAvailability, renderToolPicker } from "./agent-render.ts";
import {
  PERMISSION_PRESETS,
  currentPermissionMode,
  permissionModeInfo,
  permissionSnapshot,
  rememberPermissionMode,
  type PermissionSnapshot,
} from "./agent-composer.ts";
const CODING_MODE_INFO = {
  label: "编程",
  detail: "文件、索引、Git、诊断、测试与自动修复；写操作和命令逐次审批",
};

const PROFILE_LABELS: Record<string, string> = {
  all: "全部工具",
  roleplay: "角色扮演",
  creator: "设定创作",
  engineering: "工程",
  general: "通用助理",
  watch: "项目值守",
  watch_write: "项目值守（可写）",
};

export function applyRunLimits(run: AgentRun) {
  const limits = run?.limits;
  if (!limits) return;
  if (Number.isInteger(limits.max_steps)) el.maxSteps.value = String(limits.max_steps);
  if (Number.isInteger(limits.max_tool_calls)) {
    el.maxToolCalls.value = String(limits.max_tool_calls);
  }
  el.allowWrite.checked = Boolean(limits.allow_write);
  el.allowNetwork.checked = Boolean(limits.allow_network);
  el.allowProcess.checked = Boolean(limits.allow_process);
  el.allowFilesystem.checked = Boolean(limits.allow_filesystem);
  if (el.autoRepair) el.autoRepair.checked = Boolean(limits.auto_repair);
  if (el.profile) {
    const profile = isRoleplayRole(state.role)
      ? "roleplay"
      : String(limits.tool_profile || "all");
    if (el.profile.value !== profile) {
      el.profile.value = profile;
      void loadTools();
    }
  }
  updatePermissionSummary();
}


export function toolAllowedByPermissions(tool: AgentTool, permissions: PermissionSnapshot = permissionSnapshot()) {
  if (tool.permission === "write" && !permissions.write) return false;
  return (tool.capabilities || []).every((capability) => (
    !(capability in permissions) || permissions[capability]
  ));
}

export function setPermissionMode(mode: string, remember = true) {
  const preset = PERMISSION_PRESETS[mode];
  if (!preset) return;
  if (remember) rememberPermissionMode(mode);
  state.codingMode = false;
  el.allowWrite.checked = preset.write;
  el.allowNetwork.checked = preset.network;
  el.allowProcess.checked = preset.process;
  el.allowFilesystem.checked = preset.filesystem;
  updatePermissionSummary();
  renderToolPicker();
}

export function applyCodingMode() {
  if (isRoleplayRole(state.role)) {
    toast("角色扮演只做聊天相关的事，不开启编程模式。");
    return;
  }
  setPermissionMode("full");
  state.codingMode = true;
  if (el.profile) {
    el.profile.value = "engineering";
    state.builtinToolProfile = "engineering";
  }
  if (el.maxSteps) el.maxSteps.value = "24";
  if (el.maxToolCalls) el.maxToolCalls.value = "24";
  if (el.autoRepair) el.autoRepair.checked = true;
  void loadTools();
  updatePermissionSummary();
  toast("已切到编程模式：文件、索引、Git、诊断、测试；测试失败会自动继续修复，写操作和命令仍逐次审批。");
  el.goal?.focus();
}

export function closePermissionMenu(restoreFocus = false) {
  if (!el.permissionMenu) return;
  const wasOpen = !el.permissionMenu.hidden;
  el.permissionMenu.hidden = true;
  el.permissionSummary?.setAttribute("aria-expanded", "false");
  if (wasOpen && restoreFocus) el.permissionSummary?.focus({ preventScroll: true });
}

export function openPermissionMenu() {
  if (!el.permissionMenu || !el.permissionSummary) return;
  el.permissionMenu.hidden = false;
  el.permissionSummary.setAttribute("aria-expanded", "true");
  requestAnimationFrame(() => {
    if (el.permissionMenu.hidden) return;
    const active = el.permissionMenu.querySelector(".permission-option.is-on");
    (active || el.permissionMenu.querySelector("[data-permission-mode]"))?.focus();
  });
}

export function updatePermissionSummary() {
  if (!el.permissionSummary) return;
  const mode = currentPermissionMode();
  const info = state.codingMode && mode === "full"
    ? CODING_MODE_INFO
    : permissionModeInfo(mode);
  const total = state.tools.length;
  const selected = state.tools.filter((tool) => (
    toolAllowedByPermissions(tool) && !state.disabledTools.has(tool.name)
  )).length;
  const roleplay = isRoleplayRole(state.role);
  const profileLabel = roleplay
    ? "角色扮演 · 聊天工具"
    : (PROFILE_LABELS[el.profile?.value] || PROFILE_LABELS.all);
  if (roleplay || total <= 0) {
    el.permissionSummary.textContent = roleplay
      ? (total > 0 ? `角色扮演 · ${total} 个聊天工具` : "正在读取聊天工具…")
      : "正在读取工具…";
  } else {
    el.permissionSummary.innerHTML = html`<span class="perm-label">${info.label}</span><span class="perm-detail"> · ${selected}/${total} 工具 · ${profileLabel}</span>`;
  }
  el.permissionSummary.dataset.mode = mode;
  el.permissionSummary.title = `${info.label}：${info.detail}`;
  el.permissionSummary.setAttribute("aria-label", `权限：${info.label}；${info.detail}`);
  el.permissionModes.forEach((button) => {
    const on = button.dataset.permissionMode === mode;
    button.classList.toggle("is-on", on);
    button.setAttribute("aria-checked", String(on));
  });
  renderSuggestionAvailability();
}


