// 工作台 · 会话快照（"反悔"入口）
//
// 删除消息、原位回滚、导入覆盖、从快照恢复之前，store 都会先给会话留一份快照
// （`chat-snapshots/characters/<角色>/<会话>-<时间戳>-<进程>-<uuid>.jsonl`，每会话最多 10 份）。
// 这里把它们列出来，点一份就用它覆盖回会话——恢复本身也会先留快照，所以点错了还能回来。
import { errorMessage, escapeHtml, getJSON, postJSON, toast } from "./api.ts";
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import { loadChat } from "./chats.ts";
import { closeModal, openModal } from "./modal.ts";

export interface ChatSnapshot {
  id: string;
  created_at_ms?: number;
  bytes?: number;
}

/** 快照时间显示成"x 分钟前"比一长串毫秒好认；超过一天就退回日期。 */
export function snapshotAge(createdAtMs: number | undefined, now = Date.now()): string {
  const created = Number(createdAtMs) || 0;
  if (!created) return "时间未知";
  const diff = Math.max(0, now - created);
  const minute = 60_000;
  if (diff < minute) return "刚刚";
  if (diff < 60 * minute) return `${Math.floor(diff / minute)} 分钟前`;
  if (diff < 24 * 60 * minute) return `${Math.floor(diff / (60 * minute))} 小时前`;
  return new Date(created).toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

export function snapshotBytes(bytes: number | undefined): string {
  const size = Number(bytes) || 0;
  if (size < 1024) return `${size} B`;
  return `${(size / 1024).toFixed(1)} KB`;
}

/** 纯函数：快照列表 HTML，按时间从新到旧。 */
export function renderSnapshotsHtml(items: ChatSnapshot[], now = Date.now()): string {
  const list = (Array.isArray(items) ? items : []).slice().sort((a, b) => (b.created_at_ms ?? 0) - (a.created_at_ms ?? 0));
  if (!list.length) {
    return '<div class="modal-empty"><span class="modal-empty-mark" aria-hidden="true">◌</span><b>这条会话还没有快照</b><span>删消息、回滚、导入覆盖时会自动留一份。</span></div>';
  }
  return `<ul class="snapshot-list">${list
    .map(
      (item) =>
        `<li class="snapshot-row"><button type="button" class="snapshot-open" data-snapshot-id="${escapeHtml(item.id)}"><span class="snapshot-when">${escapeHtml(snapshotAge(item.created_at_ms, now))}</span><span class="snapshot-side"><span class="snapshot-size">${escapeHtml(snapshotBytes(item.bytes))}</span><span class="snapshot-restore" aria-hidden="true">恢复 →</span></span></button></li>`,
    )
    .join("")}</ul>`;
}

export async function openSnapshotsPanel() {
  const character = state.character;
  const chatId = state.chatId;
  if (!character || !chatId) {
    toast("先打开一条会话", true);
    return;
  }
  let items: ChatSnapshot[] = [];
  try {
    items = await getJSON<ChatSnapshot[]>(`/api/chats/${encodeURIComponent(character.id)}/${encodeURIComponent(chatId)}/snapshots`);
  } catch (err) {
    toast(errorMessage(err), true);
    return;
  }
  openModal({
    title: `存档点 · ${chatId}`,
    wide: true,
    body: `<div class="modal-scroll-panel"><div class="lineage-hint">选一份存档，可把会话恢复到当时的状态；恢复前会自动留一份当前存档，点错还能回来。每会话最多保留 10 份。</div>${renderSnapshotsHtml(items)}</div>`,
    confirmText: "关闭",
    onConfirm: () => {},
    onOpen: () => {
      $("#modalBody").onclick = (event: MouseEvent) => {
        const target = (event.target as HTMLElement | null)?.closest("[data-snapshot-id]");
        if (!target) return;
        const snapshotId = (target as HTMLElement).dataset.snapshotId || "";
        if (!snapshotId) return;
        closeModal(true);
        postJSON(`/api/chats/${encodeURIComponent(character.id)}/${encodeURIComponent(chatId)}/snapshots/${encodeURIComponent(snapshotId)}/restore`, {})
          .then(() => loadChat(character.id, chatId))
          .then(() => toast("已恢复这份存档"))
          .catch((err: unknown) => toast(errorMessage(err), true));
      };
    },
  });
}