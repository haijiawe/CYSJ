// 输入框与附件：草稿自适应、附件上传三态、上下文占用米。
import { apiUrl, escapeHtml, errorMessage, postJSON, readToken, toast, withToken } from "./shared.ts";
import type { AgentRun } from "./agent-types.ts";
import { $, el, isRoleplayRole } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import type { PendingSubmit } from "./agent-types.ts";
import type { ComposerChipView, ComposerEditor } from "./composer-editor.ts";
import type { AgentModelInfo, ComposerAttachment } from "./agent-shell.ts";
import { globalModelName, roleProfile } from "./agent-models.ts";

export interface PermissionPreset {
  write: boolean;
  network: boolean;
  process: boolean;
  filesystem: boolean;
  label: string;
  detail: string;
}

export const PERMISSION_PRESETS: Record<string, PermissionPreset> = {
  read: {
    write: false,
    network: false,
    process: false,
    filesystem: false,
    label: "只读",
    detail: "查询与规划，不改动任何东西",
  },
  standard: {
    write: true,
    network: true,
    process: false,
    filesystem: true,
    label: "标准",
    detail: "联网搜索、网页与工作区文件；写入逐次确认；内置浏览器需“全部能力”",
  },
  full: {
    write: true,
    network: true,
    process: true,
    filesystem: true,
    label: "全部能力",
    detail: "联网、进程、文件工具；写操作仍逐次审批",
  },
};

export const PERMISSION_KEY = "dimworld.agent.permissionMode";

export function loadPermissionMode(): string {
  try {
    const saved = localStorage.getItem(PERMISSION_KEY) || "";
    if (PERMISSION_PRESETS[saved]) return saved;
  } catch {
    /* 隐私模式下读取失败时回退到标准 */
  }
  return "standard";
}

export function rememberPermissionMode(mode: string) {
  try {
    localStorage.setItem(PERMISSION_KEY, mode);
  } catch {
    /* 隐私模式下 localStorage 可能不可写 */
  }
}

export function autosizeGoal() {
  const editor = state.composer;
  if (!editor) return;
  const width = editor.element.getBoundingClientRect().width;
  if (width < 80) return;
  const roleplay = isRoleplayRole(state.role);
  editor.setPlaceholder(
    state.attachments.length > 0
      ? (width < 500 ? "补一句要怎么处理…" : "可以直接发送，或补一句想让我怎么处理这些文件")
      : roleplay
        ? (width < 500 ? "和角色说点什么…" : "和角色聊点什么，或让它查记忆、世界书和场景")
        : width < 500
          ? "给 Agent 一个目标…"
          : "给 Agent 一个目标，例如：先查最近的聊天，再总结北境相关设定",
  );
}
/* ── 输入框附件 ─────────────────────────────────────────
 *
 * 附件先落到 Agent 工作区 `_attachments/<id>/`，再把 id 交给运行请求；
 * 服务端按 id 反查真实路径写进 system，所以 Agent 能用文件工具真的读到。
 * 上传中/失败/就绪三态都摆在 chip 上，失败可重试，也能单独移除。
 */

export const ATTACH_LIMIT_BYTES = 32 * 1024 * 1024;
export const ATTACH_LIMIT_COUNT = 12;
export const ATTACH_TOKEN_ESTIMATE = 240;

export function humanFileSize(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

export function attachmentKindLabel(kind: string): string {
  const labels: Record<string, string> = {
    image: "图片",
    text: "文本",
    pdf: "PDF",
    audio: "音频",
    video: "视频",
  };
  return labels[kind] || "文件";
}

export function attachmentIcon(kind: string): string {
  switch (kind) {
    case "image": return "图";
    case "text": return "文";
    case "pdf": return "PDF";
    case "audio": return "声";
    case "video": return "影";
    default: return "件";
  }
}

export function guessAttachmentKind(file: File): string {
  const type = (file.type || "").toLowerCase();
  if (type.startsWith("image/")) return "image";
  if (type === "application/pdf") return "pdf";
  if (type.startsWith("audio/")) return "audio";
  if (type.startsWith("video/")) return "video";
  if (type.startsWith("text/") || /(json|xml|javascript|typescript)/.test(type)) return "text";
  const ext = (file.name.split(".").pop() || "").toLowerCase();
  if (["md", "markdown", "txt", "log", "csv", "json", "yaml", "yml", "toml", "rs", "py", "ts", "tsx", "js", "html", "css", "sh"].includes(ext)) {
    return "text";
  }
  if (["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"].includes(ext)) return "image";
  return "file";
}

let composerNoticeTimer = 0;
let composerNoticeSeq = 0;
let lastUploadNotice = "";

export function showComposerNotice(text: string, level: "info" | "error" = "info", autoClearMs = 0) {
  const node = el.composerNotice;
  if (!node) return;
  window.clearTimeout(composerNoticeTimer);
  composerNoticeSeq += 1;
  const seq = composerNoticeSeq;
  if (!text) {
    node.hidden = true;
    node.textContent = "";
    node.dataset.level = "";
    return;
  }
  node.hidden = false;
  node.textContent = text;
  node.dataset.level = level;
  if (autoClearMs > 0) {
    composerNoticeTimer = window.setTimeout(() => {
      if (seq !== composerNoticeSeq) return;
      showComposerNotice("");
    }, autoClearMs);
  }
}

export function composerChipHtml(item: ComposerAttachment): { html: string; title: string } {
  const thumb = item.kind === "image" && item.previewUrl
    ? `<span class="composer-chip-thumb has-image" style="background-image:url('${escapeHtml(item.previewUrl)}')"></span>`
    : `<span class="composer-chip-thumb" data-kind="${escapeHtml(item.kind)}">${escapeHtml(attachmentIcon(item.kind))}</span>`;
  const status = item.status === "uploading"
    ? `<span class="composer-chip-pulse" aria-hidden="true"></span>`
    : item.status === "error"
      ? `<span class="composer-chip-error" aria-hidden="true"></span>`
      : "";
  const retry = item.status === "error"
    ? `<button type="button" class="composer-chip-retry" data-attach-action="retry">重试</button>`
    : "";
  const progress = item.status === "uploading"
    ? `<span class="composer-chip-progress"><i style="width:${Math.max(2, Math.round(item.progress))}%"></i></span>`
    : "";
  const html = [
    thumb,
    `<span class="composer-chip-name">${escapeHtml(item.name)}</span>`,
    status,
    retry,
    `<button type="button" class="composer-chip-remove" data-attach-action="remove" aria-label="移除 ${escapeHtml(item.name)}">×</button>`,
    progress,
  ].join("");
  const title = item.status === "error"
    ? (item.error || "上传失败")
    : item.status === "uploading"
      ? `上传中 ${Math.round(item.progress)}%`
      : `${humanFileSize(item.size)} · ${attachmentKindLabel(item.kind)}`;
  return { html, title };
}

export function renderComposerAttachments() {
  if (!state.composer) return;
  const views: ComposerChipView[] = state.attachments.map((item) => {
    const chip = composerChipHtml(item);
    return { key: item.key, status: item.status, html: chip.html, title: chip.title };
  });
  state.composer.syncChips(views);
}

export function updateComposerUploadNotice() {
  const uploading = state.attachments.filter((item) => item.status === "uploading").length;
  const failed = state.attachments.filter((item) => item.status === "error").length;
  const key = `${uploading}:${failed}`;
  if (key === lastUploadNotice) return;
  lastUploadNotice = key;
  if (uploading) {
    showComposerNotice(`${uploading} 个文件正在上传，传完才能发。`, "info");
  } else if (failed) {
    showComposerNotice(`${failed} 个文件没传上去，点“重试”或先移除。`, "error", 6000);
  } else {
    showComposerNotice("");
  }
}

export function composerHasReadyAttachment(): boolean {
  return state.attachments.some((item) => item.status === "ready");
}

export function composerUploadsPending(): boolean {
  return state.attachments.some((item) => item.status !== "ready");
}

export function composerDraftEmpty(): boolean {
  return !el.goal.value.trim() && !composerHasReadyAttachment();
}

/** 主按钮此刻代表什么动作：停止 / 排队 / 继续 / 发送 / 什么都不做。 */
export function composerPrimaryMode(): "wait" | "queue" | "continue" | "send" | "idle" {
  if (state.streaming || state.pendingSubmit) {
    // 运行中主键只负责“排队发送”，空草稿就退回等待态；停止交给左边那颗独立键。
    if (state.cancelRequested || composerDraftEmpty()) return "wait";
    return "queue";
  }
  if (composerDraftEmpty()) return state.lastFailure ? "continue" : "idle";
  return "send";
}

export function renderComposerPrimary() {
  const btn = el.startBtn;
  if (!btn) return;
  const submitting = state.pendingSubmit !== null;
  const running = state.streaming || submitting;
  const canceling = running && state.cancelRequested;
  const draftEmpty = composerDraftEmpty();
  const waitMode = running && (canceling || draftEmpty);
  const queueMode = running && !canceling && !draftEmpty;
  const continueMode = !running && draftEmpty && state.lastFailure !== null;
  const sendMode = !running && !draftEmpty;
  const blockedByUploads = composerUploadsPending();

  let disabled = false;
  if (waitMode) disabled = true;
  else if (!queueMode && !continueMode && !sendMode) disabled = true;
  else if (blockedByUploads) disabled = true;

  btn.classList.toggle("is-wait", waitMode);
  btn.classList.toggle("is-busy", canceling);
  btn.classList.toggle("is-queue", queueMode);
  btn.classList.toggle("is-continue", continueMode);
  btn.classList.toggle("is-idle", !waitMode && !queueMode && !continueMode && !sendMode);
  btn.disabled = disabled;
  btn.setAttribute("aria-disabled", disabled ? "true" : "false");

  const label = waitMode ? "运行中" : queueMode ? "排队发送" : continueMode ? "继续" : "发送";
  btn.setAttribute("aria-label", label);
  btn.setAttribute(
    "title",
    waitMode
      ? canceling
        ? "正在停止…"
        : "这一轮在跑，停止按左边那颗"
      : queueMode
        ? "这一轮跑完后接着发"
        : continueMode
          ? "重跑上一次失败的目标"
          : "发送",
  );
  const glyph = btn.querySelector<HTMLElement>(".composer-primary-glyph");
  if (glyph) glyph.textContent = waitMode ? (canceling ? "◌" : "·") : queueMode ? "⇥" : continueMode ? "▶" : "↑";
}

export function renderComposerHint() {
  const hint = el.composerHint;
  if (!hint) return;
  if (state.pendingSubmit) {
    // 拿到 run id 之后就已经能插话了，不必等第一条事件；空草稿仍然只是防重复提交。
    hint.textContent = state.pendingSubmit.runId && !composerDraftEmpty()
      ? "运行中 · Enter 排队 · Ctrl+Enter 插话"
      : "正在提交…Enter 会排队，不会重复提交";
    return;
  }
  if (state.streaming) {
    if (state.cancelRequested) hint.textContent = "正在停止…";
    else if (!composerDraftEmpty()) hint.textContent = "运行中 · Enter 排队 · Ctrl+Enter 插话";
    else hint.textContent = "运行中 · Enter 不会重复提交";
    return;
  }
  if (composerUploadsPending()) {
    hint.textContent = "文件传完再发";
    return;
  }
  if (state.lastFailure && composerDraftEmpty()) {
    hint.textContent = "上一次没跑成 · Enter 重试";
    return;
  }
  hint.textContent = "Enter 发送 · Shift + Enter 换行";
}

/** 排队条：常驻在胶囊上方，不用弹窗；每条能单独撤掉。 */
export function renderComposerQueue() {
  const box = el.composerQueue;
  if (!box) return;
  if (!state.queued.length) {
    box.hidden = true;
    box.replaceChildren();
    return;
  }
  const head = document.createElement("span");
  head.className = "composer-queue-head";
  head.textContent = `排队 ${state.queued.length}`;
  const nodes: HTMLElement[] = [head];
  for (const item of state.queued.slice(0, 4)) {
    const chip = document.createElement("span");
    chip.className = "composer-queue-item";
    chip.title = item.label;
    const text = document.createElement("span");
    text.className = "composer-queue-text";
    text.textContent = item.label;
    const drop = document.createElement("button");
    drop.type = "button";
    drop.className = "composer-queue-drop";
    drop.dataset.queueDrop = String(item.id);
    drop.setAttribute("aria-label", "移出队列");
    drop.textContent = "×";
    chip.append(text, drop);
    nodes.push(chip);
  }
  if (state.queued.length > 4) {
    const more = document.createElement("span");
    more.className = "composer-queue-item";
    more.textContent = `还有 ${state.queued.length - 4} 条`;
    nodes.push(more);
  }
  box.replaceChildren(...nodes);
  box.hidden = false;
}

export function syncComposerState() {
  renderComposerPrimary();
  renderComposerHint();
  updateComposerUploadNotice();
  renderContextMeter();
  renderContextPop();
  autosizeGoal();
}

export function intakeComposerFiles(files: File[]) {
  if (!files.length) return;
  if (state.streaming) {
    showComposerNotice("这一轮还在跑，先停下再加附件。", "error", 5000);
    return;
  }
  const room = ATTACH_LIMIT_COUNT - state.attachments.length;
  if (room <= 0) {
    showComposerNotice(`一次最多带 ${ATTACH_LIMIT_COUNT} 个附件。`, "error", 5000);
    return;
  }
  if (files.length > room) {
    showComposerNotice(`一次最多带 ${ATTACH_LIMIT_COUNT} 个附件，多出的没加。`, "error", 5000);
  }
  for (const file of files.slice(0, room)) {
    if (!file.size) {
      showComposerNotice(`「${file.name}」是空文件，没有加上。`, "error", 5000);
      continue;
    }
    if (file.size > ATTACH_LIMIT_BYTES) {
      showComposerNotice(`「${file.name}」超过 ${humanFileSize(ATTACH_LIMIT_BYTES)}，没有加上。`, "error", 6000);
      continue;
    }
    const item: ComposerAttachment = {
      key: `a${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`,
      name: file.name || "attachment.bin",
      size: file.size,
      mediaType: file.type || "application/octet-stream",
      kind: guessAttachmentKind(file),
      status: "uploading",
      progress: 0,
      file,
    };
    if (item.kind === "image") item.previewUrl = URL.createObjectURL(file);
    state.attachments.push(item);
    const chip = composerChipHtml(item);
    state.composer?.insertChip({ key: item.key, status: item.status, html: chip.html, title: chip.title });
    void uploadComposerAttachment(item);
  }
  renderComposerAttachments();
  syncComposerState();
}

export function uploadComposerAttachment(item: ComposerAttachment): Promise<void> {
  return new Promise((resolve) => {
    item.status = "uploading";
    item.progress = 0;
    item.error = undefined;
    const xhr = new XMLHttpRequest();
    item.xhr = xhr;
    const settle = (status: "ready" | "error", error?: string) => {
      item.status = status;
      item.error = error;
      if (item.xhr === xhr) item.xhr = undefined;
      renderComposerAttachments();
      syncComposerState();
      resolve();
    };
    xhr.open("POST", apiUrl(`api/agent/attachments?name=${encodeURIComponent(item.name)}`));
    const token = readToken();
    if (token) xhr.setRequestHeader("x-dimworld-token", token);
    xhr.setRequestHeader(
      "Content-Type",
      item.mediaType && item.mediaType !== "application/octet-stream" ? item.mediaType : "application/octet-stream",
    );
    xhr.timeout = 120_000;
    xhr.upload.onprogress = (event) => {
      if (!event.lengthComputable || !event.total) return;
      item.progress = Math.min(99, (event.loaded / event.total) * 100);
      renderComposerAttachments();
    };
    xhr.onload = () => {
      if (xhr.status >= 200 && xhr.status < 300) {
        try {
          const payload = JSON.parse(xhr.responseText || "{}") as {
            id?: string;
            path?: string;
            kind?: string;
            media_type?: string;
          };
          if (!payload.id) throw new Error("服务端没有返回附件 id");
          item.id = payload.id;
          item.path = payload.path;
          if (payload.kind) item.kind = payload.kind;
          if (payload.media_type) item.mediaType = payload.media_type;
          item.progress = 100;
          settle("ready");
        } catch (err) {
          settle("error", errorMessage(err));
        }
        return;
      }
      let message = `上传失败（${xhr.status}）`;
      try {
        const payload = JSON.parse(xhr.responseText || "{}") as { error?: string };
        if (payload.error) message = payload.error;
      } catch {}
      if (xhr.status === 401) message = "需要访问令牌";
      if (xhr.status === 413) message = `文件超过 ${humanFileSize(ATTACH_LIMIT_BYTES)}`;
      settle("error", message);
    };
    xhr.onerror = () => settle("error", "网络中断，没能传上去");
    xhr.ontimeout = () => settle("error", "上传超时");
    xhr.onabort = () => {
      if (item.status === "uploading") settle("error", "已取消");
    };
    xhr.send(item.file);
  });
}

export function retryComposerAttachment(key: string) {
  const item = state.attachments.find((entry) => entry.key === key);
  if (!item || item.status === "uploading") return;
  if (item.id) {
    item.id = undefined;
    item.path = undefined;
  }
  item.status = "uploading";
  item.error = undefined;
  item.progress = 0;
  renderComposerAttachments();
  syncComposerState();
  void uploadComposerAttachment(item).then(() => {});
}

export function removeComposerAttachment(key: string, keepServer = false) {
  const index = state.attachments.findIndex((item) => item.key === key);
  if (index < 0) return;
  const [item] = state.attachments.splice(index, 1);
  item.xhr?.abort();
  if (item.previewUrl) URL.revokeObjectURL(item.previewUrl);
  if (item.id && !keepServer) {
    void fetch(apiUrl(`api/agent/attachments/${encodeURIComponent(item.id)}`), withToken({ method: "DELETE" }))
      .catch((err: unknown) => { console.warn("后台操作失败，已忽略", err); });
  }
  renderComposerAttachments();
  syncComposerState();
  if (el.goal) autosizeGoal();
}

/// 运行真正开始后清空草稿附件；服务端文件保留，Agent 还要按路径读。
export function clearComposerAttachments(keepServer = true) {
  for (const item of state.attachments) {
    item.xhr?.abort();
    if (item.previewUrl) URL.revokeObjectURL(item.previewUrl);
    if (item.id && !keepServer) {
      void fetch(apiUrl(`api/agent/attachments/${encodeURIComponent(item.id)}`), withToken({ method: "DELETE" }))
        .catch((err: unknown) => { console.warn("后台操作失败，已忽略", err); });
    }
  }
  state.attachments = [];
  lastUploadNotice = "";
  renderComposerAttachments();
  syncComposerState();
}

/* ── 上下文用量 ─────────────────────────────────────────
 *
 * 后端会按角色 max_context 与模型窗口裁剪提示词；这里只是把“这轮大概
 * 会占多少”摆在输入框下面，让人知道什么时候该清历史或换模型。
 */

export function estimateTokens(text: string): number {
  if (!text) return 0;
  let cjk = 0;
  let other = 0;
  for (const ch of text) {
    if (/[\u3400-\u9fff\u3040-\u30ff\uac00-\ud7af]/.test(ch)) cjk += 1;
    else other += 1;
  }
  return cjk + Math.ceil(other / 4);
}

export function activeContextModel(): AgentModelInfo | null {
  const profile = roleProfile(state.role);
  const id = String(profile?.effective_model || profile?.model || globalModelName() || "");
  if (!id) return null;
  const exact = state.models.find((model) => model.id === id);
  if (exact) return exact;
  const tail = id.split("/").pop();
  return state.models.find((model) => model.id.split("/").pop() === tail) || null;
}

/** 对话历史的 token 估算按数组引用缓存；输入框每次击键不再重扫整段历史。 */
let historyTokenCache: { source: unknown; length: number; tokens: number } | null = null;
function conversationTokens(): number {
  const history = state.conversation;
  if (
    historyTokenCache
    && historyTokenCache.source === history
    && historyTokenCache.length === history.length
  ) {
    return historyTokenCache.tokens;
  }
  const tokens = estimateTokens(history.map((turn) => turn.content).join("\n"));
  historyTokenCache = { source: history, length: history.length, tokens };
  return tokens;
}

export function contextBudget(): { limit: number; used: number; roleLimit: number | null; info: AgentModelInfo | null; known: boolean } {
  const info = activeContextModel();
  const roleLimit = roleProfile(state.role)?.max_context ?? null;
  const native = Number(info?.context_length || info?.context_window || info?.max_input_tokens || 0);
  // 后端默认预算来自 config.max_context；模型窗口只是能力上限。
  const fallback = Number(state.serverMaxContext || 0);
  const known = Boolean((roleLimit && roleLimit > 0) || fallback > 0 || native > 0);
  const limit = roleLimit && roleLimit > 0 ? roleLimit : fallback > 0 ? fallback : native > 0 ? native : 128_000;
  const historyTokens = conversationTokens();
  const goalTokens = estimateTokens(el.goal.value);
  const readyCount = state.attachments.filter((item) => item.status === "ready").length;
  const used = historyTokens + goalTokens + readyCount * ATTACH_TOKEN_ESTIMATE;
  return { limit, used, roleLimit, info, known };
}

export function formatTokenCount(value: number): string {
  if (value >= 1000) return `${(value / 1000).toFixed(value >= 10_000 ? 0 : 1)}K`;
  return String(value);
}

export function renderContextMeter() {
  const fill = el.contextMeterFill;
  const label = el.contextMeterLabel;
  if (!fill || !label) return;
  const { limit, used, known } = contextBudget();
  const ratio = limit > 0 ? Math.min(1, used / limit) : 0;
  fill.style.width = `${Math.max(used > 0 ? 2 : 0, ratio * 100)}%`;
  el.contextMeterBtn.classList.toggle("is-warm", ratio >= 0.8);
  if (!known) {
    label.textContent = used > 0 ? `上下文 ${formatTokenCount(used)}` : "上下文 --";
    el.contextMeterBtn.setAttribute("title", "还在读模型和角色设置");
    return;
  }
  label.textContent = used > 0
    ? `上下文 ${formatTokenCount(used)} / ${formatTokenCount(limit)}`
    : `上下文窗口 ${formatTokenCount(limit)}`;
  el.contextMeterBtn.setAttribute(
    "title",
    `本轮大约占 ${Math.round(ratio * 100)}% 的上下文窗口；点开看明细`,
  );
}

export function renderContextPop() {
  const pop = el.contextPop;
  if (!pop) return;
  if (!state.contextPopOpen) {
    pop.hidden = true;
    return;
  }
  const budget = contextBudget();
  const historyTokens = conversationTokens();
  const goalTokens = estimateTokens(el.goal.value);
  const ready = state.attachments.filter((item) => item.status === "ready");
  const attachTokens = ready.length * ATTACH_TOKEN_ESTIMATE;
  const ratio = budget.limit > 0 ? Math.min(1, budget.used / budget.limit) : 0;
  pop.innerHTML = `
    <div class="context-pop-head"><span>上下文估算</span><small>按字数折算，不是账单</small></div>
    <div class="context-pop-meter"><i style="width:${Math.max(ratio * 100, budget.used > 0 ? 2 : 0)}%"></i></div>
    <dl class="context-pop-rows">
      <div><dt>当前模型</dt><dd>${escapeHtml(budget.info?.display_name || budget.info?.id || globalModelName() || "全局模型")}</dd></div>
      <div><dt>窗口上限</dt><dd>${formatTokenCount(budget.limit)}${budget.roleLimit ? " · 角色设置" : ""}</dd></div>
      <div><dt>历史 ${state.conversation.length} 条</dt><dd>约 ${formatTokenCount(historyTokens)}</dd></div>
      <div><dt>本轮目标</dt><dd>约 ${formatTokenCount(goalTokens)}</dd></div>
      <div><dt>附件 ${ready.length} 个</dt><dd>约 ${formatTokenCount(attachTokens)}</dd></div>
    </dl>
    <p class="context-pop-note">只算输入框和对话；系统提示、工具结果与记忆由后端按预算裁剪。</p>`;
  pop.hidden = false;
}

export function toggleContextPop(open?: boolean) {
  state.contextPopOpen = open ?? !state.contextPopOpen;
  el.contextMeterBtn.setAttribute("aria-expanded", state.contextPopOpen ? "true" : "false");
  renderContextPop();
}

export interface PermissionSnapshot {
  write: boolean;
  network: boolean;
  process: boolean;
  filesystem: boolean;
  [key: string]: boolean;
}

export function permissionSnapshot(): PermissionSnapshot {
  return {
    write: Boolean(el.allowWrite?.checked),
    network: Boolean(el.allowNetwork?.checked),
    process: Boolean(el.allowProcess?.checked),
    filesystem: Boolean(el.allowFilesystem?.checked),
  };
}

export function currentPermissionMode() {
  const snapshot = permissionSnapshot();
  return Object.entries(PERMISSION_PRESETS).find(([, preset]) => (
    preset.write === snapshot.write
    && preset.network === snapshot.network
    && preset.process === snapshot.process
    && preset.filesystem === snapshot.filesystem
  ))?.[0] || "custom";
}

export function permissionModeInfo(mode: string): { label: string; detail: string } {
  return PERMISSION_PRESETS[mode] || {
    label: "自定义",
    detail: "细项已在运行设置中调整；写操作始终逐次审批",
  };
}
