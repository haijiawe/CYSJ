// 工作台 · 设定师「Agent 草稿」工作区浏览与文件预览。
import { errorMessage, getJSON, html } from "./api.ts";
import { $ } from "./dom.ts";
import type { AgentDraftEntry, AgentWorkspaceResponse } from "./creator-types.ts";
import { formatBytes, workspacePathLabel } from "./creator-novel-view.ts";

export function createCreatorWorkspace() {
  let agentDraftPath = ".";
  let agentDraftRequestSeq = 0;
  let agentPreviewRequestSeq = 0;
function renderAgentDraftList(response: AgentWorkspaceResponse) {
  const list = $("#agentDraftList");
  if (!list) return;
  agentDraftPath = String(response?.path || ".");
  const entries = Array.isArray(response?.entries) ? response.entries : [];
  const count = $("#agentDraftCount");
  if (count) count.textContent = `${entries.length} 项`;
  const up =
    agentDraftPath !== "."
      ? html`<button class="agent-draft-up" type="button" data-agent-up>↑ 上一级</button>`
      : "";
  const rows = entries.length
    ? html`${entries
        .map((entry: AgentDraftEntry) => {
          const path = String(entry.path || "");
          const name = String(entry.name || path || "未命名");
          if (entry.is_dir) {
            return html`<button class="agent-draft-row is-dir" type="button" data-agent-dir="${path}">
              <b>${name}</b><span>目录</span>
            </button>`;
          }
          const meta = [formatBytes(entry.bytes), entry.is_symlink ? "符号链接" : ""].filter(Boolean).join(" · ");
          return html`<button class="agent-draft-row" type="button" data-agent-file="${path}">
            <b>${name}</b><span>${meta || "文件"}</span>
          </button>`;
        })}`
    : html`<div class="draft-raw">还没有文件。到「考证」里存一条笔记，或让 Agent 写一个草稿。</div>`;
  list.innerHTML = html`<div class="agent-draft-head"><span>${workspacePathLabel(agentDraftPath)}</span>${up}</div>${rows}`;
}

async function loadAgentDrafts(path = ".") {
  const list = $("#agentDraftList");
  if (!list) return;
  const requestSeq = ++agentDraftRequestSeq;
  list.innerHTML = html`<div class="draft-raw">读取工作区…</div>`;
  try {
    const response = await getJSON(`api/agent/workspace/files?path=${encodeURIComponent(path || ".")}`);
    if (requestSeq !== agentDraftRequestSeq || !$("#agentDraftList")) return;
    renderAgentDraftList(response);
  } catch (err: unknown) {
    if (requestSeq !== agentDraftRequestSeq) return;
    list.innerHTML = html`<div class="draft-raw">草稿箱读取失败：${errorMessage(err)}</div>`;
  }
}

async function openAgentDraftFile(path: string) {
  const preview = $("#agentDraftPreview");
  if (!preview) return;
  const requestSeq = ++agentPreviewRequestSeq;
  preview.hidden = false;
  preview.innerHTML = html`<div class="draft-raw">读取文件…</div>`;
  try {
    const response = await getJSON(
      `api/agent/workspace/file?path=${encodeURIComponent(path)}&max_chars=40000`,
    );
    if (requestSeq !== agentPreviewRequestSeq) return;
    preview.innerHTML = html`<div class="agent-draft-preview-head">
      <b>${response.path || path}</b>
      <span>${formatBytes(response.bytes)}${response.truncated ? " · 已截断" : ""}</span>
      <button class="agent-draft-close" type="button" data-agent-preview-close>关闭</button>
    </div>
    <pre class="agent-draft-body">${response.content || ""}</pre>`;
  } catch (err: unknown) {
    if (requestSeq !== agentPreviewRequestSeq) return;
    preview.innerHTML = html`<div class="agent-draft-preview-head"><b>${path}</b><button class="agent-draft-close" type="button" data-agent-preview-close>关闭</button></div>
      <div class="draft-raw">读取失败：${errorMessage(err)}</div>`;
  }
}


  return {
    loadAgentDrafts,
    openAgentDraftFile,
    get path() { return agentDraftPath; },
  };
}