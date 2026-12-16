// MCP 面板：状态、编辑器、检查器、备份与配置路径。
import {
  deleteJSON,
  downloadFile,
  errorMessage,
  escapeHtml,
  getJSON,
  patchJSON,
  postJSON,
  putJSON,
  toast,
} from "./shared.ts";
import type { McpBackup, McpInspectData, McpPrompt, McpResource, McpServer, McpStatus } from "./agent-types.ts";
import { $, el } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import { askConfirm, askText } from "./dialog-overlay.ts";

/** 工具目录刷新由页面注入，避免这里反向依赖 agent.ts 形成循环。 */
let onToolsLoaded: () => void = () => {};
export function setToolsLoadedHandler(handler: () => void) {
  onToolsLoaded = handler;
}

function notifyToolsLoaded() {
  try {
    onToolsLoaded();
  } catch {}
}

export async function loadTools() {
  try {
    const profile = el.profile?.value || "all";
    const data = await getJSON(`/api/agent/tools?profile=${encodeURIComponent(profile)}`);
    state.tools = Array.isArray(data.tools) ? data.tools : [];
    if (el.toolWorkspace) {
      const workspace = String(data.workspace || "").trim();
      const drafts = String(data.draft_workspace || "").trim();
      el.toolWorkspace.textContent = workspace
        ? `文件工作区：${workspace}${drafts && drafts !== workspace ? `；草稿箱：${drafts}` : ""}`
        : "文件工作区：未配置";
    }
    notifyToolsLoaded();
  } catch (err) {
    el.toolPicker.innerHTML = `<p class="muted">工具目录读取失败：${escapeHtml(errorMessage(err))}</p>`;
    el.toolList.innerHTML = `<p class="muted">暂时无法读取工具目录。</p>`;
    toast(`工具目录读取失败：${errorMessage(err)}`, true);
  }
}

export function formatMcpTime(ms: unknown) {
  if (!ms) return "";
  const time = new Date(Number(ms));
  return Number.isNaN(time.getTime()) ? "" : time.toLocaleTimeString("zh-CN", { hour12: false });
}

export function renderMcpStatus() {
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
  if (!configured && state.mcpEditingName) resetMcpEditor();
  el.reloadMcp.textContent = state.mcpBusy ? "重载中…" : "重载";
  el.reloadMcp.disabled = !configured || state.mcpBusy;
  if (el.setMcpConfigPath) el.setMcpConfigPath.disabled = state.mcpBusy;
  if (el.clearMcpConfigPath) el.clearMcpConfigPath.disabled = !configured || state.mcpBusy;
  if (el.exportMcp) el.exportMcp.disabled = !configured;
  if (el.importMcp) el.importMcp.disabled = state.mcpBusy;
  if (el.refreshMcpBackups) el.refreshMcpBackups.disabled = !configured;

  renderMcpServers();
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

export async function loadMcpStatus() {
  state.mcpReloadFailures = [];
  try {
    state.mcp = await getJSON("/api/agent/mcp");
    state.mcpError = "";
  } catch (err) {
    state.mcp = null;
    state.mcpError = errorMessage(err);
  }
  renderMcpStatus();
  if (state.mcp?.configured) void loadMcpBackups();
}

export function mcpServerMeta(server: McpServer) {
  return [
    server.transport || "stdio",
    server.enabled === false ? "停用" : "启用",
    server.permission === "write" ? "写" : "读",
    server.tool_prefix ? String(server.tool_prefix) : "",
    Number(server.tool_count) ? `${server.tool_count} 工具` : "",
    server.oauth ? (server.oauth_authorized ? "已授权" : "待授权") : "",
  ]
    .filter(Boolean)
    .join(" · ");
}

export function renderMcpServers() {
  if (!el.mcpServerList) return;
  const data = state.mcp;
  const configured = Boolean(data?.configured);
  if (!configured) {
    el.mcpServerList.innerHTML = "";
    return;
  }
  const servers = Array.isArray(data?.servers) ? data.servers : [];
  if (!servers.length) {
    el.mcpServerList.innerHTML = '<p class="mcp-server-empty">还没有 MCP server，展开下方“新增 server”添加。</p>';
    return;
  }
  el.mcpServerList.innerHTML = servers
    .map((server) => {
      const name = String(server.name || "").trim();
      const enabled = server.enabled !== false;
      const stateClass = !enabled ? "" : server.connected ? "ok" : server.last_error ? "warn" : "";
      const title = name || "未命名";
      const buttons = [
        `<button class="text-btn" type="button" data-mcp-edit="${escapeHtml(name)}">编辑</button>`,
        `<button class="text-btn" type="button" data-mcp-test="${escapeHtml(name)}">测试</button>`,
        `<button class="text-btn" type="button" data-mcp-toggle="${escapeHtml(name)}" data-enabled="${enabled ? "false" : "true"}">${enabled ? "停用" : "启用"}</button>`,
        server.oauth
          ? `<button class="text-btn" type="button" data-mcp-oauth="${escapeHtml(name)}">${server.oauth_authorized ? "重新授权" : "授权"}</button>`
          : "",
        `<button class="text-btn" type="button" data-mcp-inspect="${escapeHtml(name)}" data-mcp-tab="resources">资源</button>`,
        `<button class="text-btn" type="button" data-mcp-inspect="${escapeHtml(name)}" data-mcp-tab="prompts">提示词</button>`,
        `<button class="text-btn" type="button" data-mcp-delete="${escapeHtml(name)}">删除</button>`,
      ]
        .filter(Boolean)
        .join("");
      return `
        <div class="mcp-server-item">
          <div class="mcp-server-main">
            <span class="mcp-server-state ${stateClass}" title="${server.connected ? "已连接" : server.last_error ? "连接失败" : enabled ? "未连接" : "已停用"}"></span>
            <span class="mcp-server-name" title="${escapeHtml(title)}">${escapeHtml(title)}</span>
            <span class="mcp-server-meta">${escapeHtml(mcpServerMeta(server))}</span>
          </div>
          <div class="mcp-server-actions">${buttons}</div>
          ${server.last_error ? `<p class="mcp-server-error">${escapeHtml(server.last_error)}</p>` : ""}
        </div>`;
    })
    .join("");
}

export function renderMcpBackups() {
  if (!el.mcpBackupList || !el.mcpBackupCount) return;
  const backups = Array.isArray(state.mcpBackups) ? state.mcpBackups : [];
  el.mcpBackupCount.textContent = String(backups.length);
  if (!state.mcp?.configured) {
    el.mcpBackupList.innerHTML = "";
    return;
  }
  if (!backups.length) {
    el.mcpBackupList.innerHTML = '<p class="mcp-server-empty">还没有备份；每次写配置前会自动备份。</p>';
    return;
  }
  el.mcpBackupList.innerHTML = backups
    .map((backup) => {
      const name = String(backup.name || "");
      const time = formatMcpTime(backup.modified_ms);
      const size = Number(backup.bytes) ? `${Math.max(1, Math.round(Number(backup.bytes) / 1024))} KB` : "";
      return `
        <div class="mcp-backup-item">
          <span title="${escapeHtml(name)}">${escapeHtml(name)}</span>
          <small>${escapeHtml([time, size].filter(Boolean).join(" · "))}</small>
          <button class="text-btn" type="button" data-mcp-restore="${escapeHtml(name)}">恢复</button>
        </div>`;
    })
    .join("");
}

export async function loadMcpBackups() {
  if (!state.mcp?.configured) {
    state.mcpBackups = [];
    renderMcpBackups();
    return;
  }
  try {
    const data = await getJSON("/api/agent/mcp/backups");
    state.mcpBackups = Array.isArray(data.backups) ? data.backups : [];
  } catch {
    state.mcpBackups = [];
  }
  renderMcpBackups();
}

export function resetMcpEditor() {
  state.mcpEditingName = "";
  if (el.mcpServerJson) el.mcpServerJson.value = "";
  if (el.mcpEditorSummary) el.mcpEditorSummary.textContent = "新增 server";
  if (el.addMcpServer) el.addMcpServer.textContent = "校验并保存";
  if (el.cancelMcpEdit) el.cancelMcpEdit.hidden = true;
}

export function editMcpServer(name: string) {
  if (!name) return;
  void (async () => {
    try {
      const data = await getJSON(`/api/agent/mcp/servers/${encodeURIComponent(name)}`);
      state.mcpEditingName = name;
      if (el.mcpServerJson) el.mcpServerJson.value = JSON.stringify(data.server, null, 2);
      if (el.mcpEditorSummary) el.mcpEditorSummary.textContent = `编辑 ${name}`;
      if (el.addMcpServer) el.addMcpServer.textContent = "保存修改";
      if (el.cancelMcpEdit) el.cancelMcpEdit.hidden = false;
      if (el.mcpAdd) el.mcpAdd.open = true;
      el.mcpServerJson?.focus();
    } catch (err) {
      toast(`读取 MCP server 失败：${errorMessage(err)}`, true);
    }
  })();
}

export async function addMcpServer() {
  const text = el.mcpServerJson?.value.trim() || "";
  if (!text) {
    toast("先粘贴 MCP server JSON。", true);
    return;
  }
  let body;
  try {
    body = JSON.parse(text);
  } catch (err) {
    toast(`JSON 无效：${errorMessage(err)}`, true);
    return;
  }
  if (!body || typeof body !== "object" || Array.isArray(body) || !String(body.name || "").trim()) {
    toast("server JSON 必须是对象，并带非空 name。", true);
    return;
  }
  const button = el.addMcpServer;
  if (button?.disabled) return;
  const editing = state.mcpEditingName;
  if (button) {
    button.disabled = true;
    button.textContent = editing ? "保存中…" : "连接中…";
  }
  try {
    const data = editing
      ? await putJSON(`/api/agent/mcp/servers/${encodeURIComponent(editing)}`, body)
      : await postJSON("/api/agent/mcp/servers", body);
    toast(editing ? `MCP server ${data.server || body.name} 已更新。` : `MCP server ${data.server || body.name} 已保存。`);
    resetMcpEditor();
    await Promise.all([loadTools(), loadMcpStatus()]);
  } catch (err) {
    toast(`${editing ? "更新" : "保存"} MCP server 失败：${errorMessage(err)}`, true);
  } finally {
    if (button) {
      button.disabled = false;
      button.textContent = editing ? "保存修改" : "校验并保存";
    }
  }
}

export async function removeMcpServer(name: string) {
  if (!name) return;
  if (!(await askConfirm(`删除 MCP server「${name}」？`, { title: "删除 MCP server", confirmLabel: "删除" }))) return;
  try {
    await deleteJSON(`/api/agent/mcp/servers/${encodeURIComponent(name)}`);
    if (state.mcpEditingName === name) resetMcpEditor();
    toast(`MCP server ${name} 已删除。`);
    await Promise.all([loadTools(), loadMcpStatus()]);
  } catch (err) {
    toast(`删除 MCP server 失败：${errorMessage(err)}`, true);
  }
}

export async function toggleMcpServer(name: string, enabled: boolean) {
  if (!name) return;
  try {
    await patchJSON(`/api/agent/mcp/servers/${encodeURIComponent(name)}`, { enabled });
    toast(`MCP server ${name} 已${enabled ? "启用" : "停用"}。`);
    await Promise.all([loadTools(), loadMcpStatus()]);
  } catch (err) {
    toast(`切换 MCP server 失败：${errorMessage(err)}`, true);
  }
}

export async function testMcpServer(name: string) {
  if (!name) return;
  toast(`正在测试 ${name}…`);
  try {
    const data = await postJSON(`/api/agent/mcp/servers/${encodeURIComponent(name)}/test`, {});
    if (data.ok) {
      toast(`${name} 连接成功：${data.tools || 0} 个工具。`);
    } else {
      const failures = Array.isArray(data.failures) ? data.failures : [];
      toast(`${name} 连接失败：${failures[0] || "未知错误"}`, true);
    }
  } catch (err) {
    toast(`测试 MCP server 失败：${errorMessage(err)}`, true);
  }
}

export async function startMcpOAuth(name: string) {
  if (!name) return;
  const popup = window.open("about:blank", "dimworld-mcp-oauth");
  try {
    const data = await postJSON(`/api/agent/mcp/servers/${encodeURIComponent(name)}/oauth/start`, {});
    if (!data.authorization_url) throw new Error("后端没有返回授权地址");
    if (popup) popup.location.href = data.authorization_url;
    else window.location.href = data.authorization_url;
    toast(`已打开 ${name} 的授权页面，完成后回到这里刷新。`);
  } catch (err) {
    if (popup) popup.close();
    toast(`发起 MCP 授权失败：${errorMessage(err)}`, true);
  }
}

export async function setMcpConfigPath() {
  const path = el.mcpConfigPath?.value.trim() || "";
  if (!path) {
    toast("先填写 MCP 配置文件绝对路径。", true);
    return;
  }
  if (el.setMcpConfigPath?.disabled) return;
  if (el.setMcpConfigPath) {
    el.setMcpConfigPath.disabled = true;
    el.setMcpConfigPath.textContent = "切换中…";
  }
  try {
    const data = await putJSON("/api/agent/mcp/config", { path, create: true });
    toast(`MCP 配置已切换到 ${data.path || path}。`);
    state.mcpEditingName = "";
    await Promise.all([loadTools(), loadMcpStatus()]);
  } catch (err) {
    toast(`切换 MCP 配置失败：${errorMessage(err)}`, true);
  } finally {
    if (el.setMcpConfigPath) {
      el.setMcpConfigPath.disabled = false;
      el.setMcpConfigPath.textContent = "切换 / 创建";
    }
  }
}

export async function clearMcpConfigPath() {
  if (!state.mcp?.configured) return;
  if (!(await askConfirm("清除当前 MCP 配置路径？已加载的 MCP 工具会一并移除。", { title: "清除 MCP 配置路径", confirmLabel: "清除" }))) return;
  try {
    await putJSON("/api/agent/mcp/config", { path: null });
    toast("MCP 配置路径已清除。");
    state.mcpBackups = [];
    if (el.mcpConfigPath) el.mcpConfigPath.value = "";
    resetMcpEditor();
    await Promise.all([loadTools(), loadMcpStatus()]);
  } catch (err) {
    toast(`清除 MCP 配置失败：${errorMessage(err)}`, true);
  }
}

export async function exportMcpConfig() {
  if (!state.mcp?.configured) return;
  try {
    await downloadFile("/api/agent/mcp/export", "mcp-config.json");
    toast("MCP 配置已导出。");
  } catch (err) {
    toast(`导出 MCP 配置失败：${errorMessage(err)}`, true);
  }
}

export async function importMcpConfig(file: File) {
  if (!file) return;
  let root;
  try {
    root = JSON.parse(await file.text());
  } catch (err) {
    toast(`导入文件不是有效 JSON：${errorMessage(err)}`, true);
    return;
  }
  const configRoot =
    root && typeof root === "object" && root.config && typeof root.config === "object"
      ? root.config
      : root;
  const count = Array.isArray(configRoot?.servers)
    ? configRoot.servers.length
    : configRoot?.mcpServers && typeof configRoot.mcpServers === "object"
      ? Object.keys(configRoot.mcpServers).length
      : 0;
  if (!count && !(await askConfirm("这份配置没有 server，仍要导入并清空当前配置吗？", { title: "导入 MCP 配置", confirmLabel: "继续导入" }))) return;
  if (!(await askConfirm(`导入 ${count} 个 MCP server？导入前会先全部试连，失败不会改配置。`, { title: "导入 MCP 配置", confirmLabel: "导入" }))) return;
  try {
    const data = await postJSON("/api/agent/mcp/import", root);
    toast(`MCP 配置已导入：${data.tools || 0} 个工具。`);
    resetMcpEditor();
    await Promise.all([loadTools(), loadMcpStatus()]);
  } catch (err) {
    toast(`导入 MCP 配置失败：${errorMessage(err)}`, true);
  }
}

export async function restoreMcpBackup(name: string) {
  if (!name) return;
  if (!(await askConfirm(`恢复备份「${name}」？当前配置会先自动备份。`, { title: "恢复 MCP 备份", confirmLabel: "恢复" }))) return;
  try {
    await postJSON(`/api/agent/mcp/backups/${encodeURIComponent(name)}/restore`, {});
    toast("MCP 配置已从备份恢复。");
    await Promise.all([loadTools(), loadMcpStatus()]);
  } catch (err) {
    toast(`恢复 MCP 备份失败：${errorMessage(err)}`, true);
  }
}

export function openMcpInspect(name: string, tab = "resources") {
  state.mcpInspectServer = name;
  state.mcpInspectTab = tab === "prompts" ? "prompts" : "resources";
  if (!el.mcpInspectDialog) return;
  if (!el.mcpInspectDialog.open) el.mcpInspectDialog.showModal();
  if (el.mcpInspectTitle) el.mcpInspectTitle.textContent = `${name} · ${state.mcpInspectTab === "prompts" ? "提示词" : "资源"}`;
  if (el.mcpInspectSub) el.mcpInspectSub.textContent = "每次打开都按需连接 server，结果只读。";
  el.mcpTabResources?.classList.toggle("is-active", state.mcpInspectTab === "resources");
  el.mcpTabPrompts?.classList.toggle("is-active", state.mcpInspectTab === "prompts");
  void loadMcpInspect();
}

export async function loadMcpInspect() {
  if (!el.mcpInspectBody) return;
  const name = state.mcpInspectServer;
  if (!name) return;
  const tab = state.mcpInspectTab;
  if (el.mcpInspectTitle) el.mcpInspectTitle.textContent = `${name} · ${tab === "prompts" ? "提示词" : "资源"}`;
  el.mcpInspectBody.innerHTML = '<p class="muted">正在连接 server…</p>';
  try {
    const data = await getJSON(
      `/api/agent/mcp/servers/${encodeURIComponent(name)}/${tab === "prompts" ? "prompts" : "resources"}`,
    );
    const items = tab === "prompts" ? data.result?.prompts : data.result?.resources;
    if (!Array.isArray(items) || !items.length) {
      el.mcpInspectBody.innerHTML = `<p class="muted">这个 server 没有暴露${tab === "prompts" ? "提示词" : "资源"}。</p>`;
      return;
    }
    el.mcpInspectBody.innerHTML = items
      .map((item) => {
        const title = item.name || item.uri || "未命名";
        const description = item.description || item.mimeType || "";
        const argumentNote = tab === "prompts" && Array.isArray(item.arguments)
          ? item.arguments.map((arg: { name?: string }) => arg.name).filter(Boolean).join(", ")
          : "";
        const action = tab === "prompts"
          ? `<button class="text-btn" type="button" data-mcp-get-prompt="${escapeHtml(item.name || "")}">取提示词</button>`
          : `<button class="text-btn" type="button" data-mcp-read-resource="${escapeHtml(item.uri || "")}">读取</button>`;
        return `
          <div class="mcp-inspect-item">
            <h4>${escapeHtml(title)}</h4>
            ${description ? `<p>${escapeHtml(description)}</p>` : ""}
            ${argumentNote ? `<p>参数：${escapeHtml(argumentNote)}</p>` : ""}
            ${item.uri ? `<p>${escapeHtml(item.uri)}</p>` : ""}
            ${action}
          </div>`;
      })
      .join("");
  } catch (err) {
    el.mcpInspectBody.innerHTML = `<p class="mcp-error">${escapeHtml(errorMessage(err))}</p>`;
  }
}

export async function readMcpResource(uri: string) {
  if (!uri || !state.mcpInspectServer) return;
  if (el.mcpInspectBody) el.mcpInspectBody.innerHTML = '<p class="muted">正在读取资源…</p>';
  try {
    const data = await postJSON(
      `/api/agent/mcp/servers/${encodeURIComponent(state.mcpInspectServer)}/resources/read`,
      { uri },
    );
    if (el.mcpInspectBody) {
      el.mcpInspectBody.innerHTML = `
        <button class="text-btn" type="button" data-mcp-inspect-back="1">← 返回列表</button>
        <h4 class="mcp-inspect-title">${escapeHtml(uri)}</h4>
        <pre class="mcp-inspect-pre">${escapeHtml(JSON.stringify(data.result, null, 2))}</pre>`;
    }
  } catch (err) {
    toast(`读取资源失败：${errorMessage(err)}`, true);
    if (el.mcpInspectBody) el.mcpInspectBody.innerHTML = `<p class="mcp-error">${escapeHtml(errorMessage(err))}</p>`;
  }
}

export async function getMcpPrompt(name: string) {
  if (!name || !state.mcpInspectServer) return;
  const raw = await askText({
    title: `提示词「${name}」`,
    message: "参数 JSON",
    defaultValue: "{}",
    placeholder: "{}",
    confirmLabel: "获取",
  });
  if (raw === null) return;
  let args;
  try {
    args = JSON.parse(raw || "{}");
  } catch (err) {
    toast(`参数 JSON 无效：${errorMessage(err)}`, true);
    return;
  }
  try {
    const data = await postJSON(
      `/api/agent/mcp/servers/${encodeURIComponent(state.mcpInspectServer)}/prompts/get`,
      { name, arguments: args },
    );
    if (el.mcpInspectBody) {
      el.mcpInspectBody.innerHTML = `
        <button class="text-btn" type="button" data-mcp-inspect-back="1">← 返回列表</button>
        <h4 class="mcp-inspect-title">${escapeHtml(name)}</h4>
        <pre class="mcp-inspect-pre">${escapeHtml(JSON.stringify(data.result, null, 2))}</pre>`;
    }
  } catch (err) {
    toast(`取提示词失败：${errorMessage(err)}`, true);
  }
}

export async function reloadMcpConfig() {
  if (state.mcpBusy) return;
  state.mcpBusy = true;
  let failed = false;
  renderMcpStatus();
  try {
    const data = await postJSON("/api/agent/mcp/reload", {});
    if (data.ok) {
      state.mcpReloadFailures = [];
      toast("MCP 已重载。");
      await loadTools();
    } else {
      failed = true;
      state.mcpReloadFailures = Array.isArray(data.failures) && data.failures.length
        ? data.failures
        : ["重载未生效"];
      toast("MCP 重载失败，已保留旧工具。", true);
    }
  } catch (err) {
    toast(`MCP 重载失败：${errorMessage(err)}`, true);
  } finally {
    state.mcpBusy = false;
    if (failed) renderMcpStatus();
    else await loadMcpStatus();
  }
}
