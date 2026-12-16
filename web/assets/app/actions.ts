// 工作台 · 消息操作：复制、编辑、删除、分支、滑动与书签
import { clampText, errorMessage, escapeHtml, getJSON, postJSON, toast } from "./api.ts";
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import { chatPath, messageText } from "./format.ts";
import { loadChat, loadEarlierMessages } from "./chats.ts";
import { loadEarlierGroupMessages } from "./scenes.ts";
import { renderMessages, patchMessageRow, removeMessageRow } from "./messages.ts";
import { send } from "./generate.ts";
import type { ChatMessage, MessageWriteResponse } from "./types.ts";

/**
 * 按下标取消息。列表里只有最近的一段，下标减掉 `chatBase` 才是数组下标；
 * 越界（比窗口还早）返回 undefined，调用方直接当没有这条。
 */
function messageAt(index: number): ChatMessage | undefined {
  const offset = index - state.chatBase;
  if (offset < 0) return undefined;
  return state.chat?.messages?.[offset];
}

export async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    toast("已复制");
  } catch {
    toast("复制失败，浏览器不允许访问剪贴板", true);
  }
}

const MODAL_BACKGROUND_SELECTORS = [
  "#appRoot",
  "#agentStage",
  "#adminView",
  "#intermission",
  "#deckPalette",
  "#gridOverlay",
];
const MODAL_FOCUSABLE = [
  "a[href]",
  "button:not([disabled])",
  "input:not([disabled]):not([type='hidden'])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  "[contenteditable='true']",
  "[tabindex]:not([tabindex='-1'])",
].join(",");
let modalReturnFocus: HTMLElement | null = null;
let modalInerted: Array<{ el: HTMLElement; hadInert: boolean }> = [];

function modalFocusableItems(root: HTMLElement): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(MODAL_FOCUSABLE)].filter(
    (el) => !el.closest("[hidden]") && el.getClientRects().length > 0,
  );
}

function setModalBackgroundInert(on: boolean) {
  if (on) {
    if (modalInerted.length) return;
    for (const selector of MODAL_BACKGROUND_SELECTORS) {
      const el = document.querySelector<HTMLElement>(selector);
      if (!el) continue;
      modalInerted.push({ el, hadInert: el.hasAttribute("inert") });
      el.inert = true;
    }
    return;
  }
  for (const { el, hadInert } of modalInerted) {
    if (!hadInert) {
      el.inert = false;
      el.removeAttribute("inert");
    }
  }
  modalInerted = [];
}

function onModalKeydown(event: KeyboardEvent) {
  const modalEl = $("#modal");
  if (!modalEl || modalEl.hidden) return;
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    closeModal();
    return;
  }
  if (event.key !== "Tab") return;
  const dialog = modalEl.querySelector<HTMLElement>(".modal");
  if (!dialog) return;
  const items = modalFocusableItems(dialog);
  if (!items.length) {
    event.preventDefault();
    dialog.focus();
    return;
  }
  const active = document.activeElement;
  const inside = active instanceof Node && dialog.contains(active);
  if (event.shiftKey && (!inside || active === items[0])) {
    event.preventDefault();
    items[items.length - 1].focus();
  } else if (!event.shiftKey && (!inside || active === items[items.length - 1])) {
    event.preventDefault();
    items[0].focus();
  }
}

export function openModal({
  title,
  body,
  confirmText = "确认",
  onOpen = null,
  onConfirm = null,
  onClose = null,
  danger = false,
  wide = false,
}: {
  title: string;
  body: string;
  confirmText?: string;
  onOpen?: (() => void) | null;
  onConfirm?: (() => void | Promise<void>) | null;
  onClose?: (() => boolean) | null;
  danger?: boolean;
  wide?: boolean;
}) {
  const modalEl = $("#modal");
  const dialog = $("#modal .modal");
  const wasHidden = modalEl.hidden;
  if (wasHidden) {
    modalReturnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    modalEl.hidden = false;
    setModalBackgroundInert(true);
    document.addEventListener("keydown", onModalKeydown, true);
  }
  $("#modalTitle").textContent = title;
  $("#modalBody").innerHTML = body;
  $("#modalConfirm").textContent = confirmText;
  $("#modalConfirm").classList.toggle("danger", danger);
  $("#modalConfirm").disabled = false;
  dialog.classList.toggle("modal-wide", wide);
  state.modalConfirm = onConfirm;
  state.modalOnClose = onClose;
  onOpen?.();
  setTimeout(() => {
    const field = $("#modalBody textarea, #modalBody input, #modalBody select");
    (field || dialog).focus();
  }, 80);
}

export function closeModal(force = false) {
  if (!force && state.modalOnClose && state.modalOnClose() === false) return;
  const modalEl = $("#modal");
  const wasOpen = !modalEl.hidden;
  modalEl.hidden = true;
  $("#modal .modal").classList.remove("modal-wide");
  $("#modalConfirm").disabled = false;
  state.modalConfirm = null;
  state.modalOnClose = null;
  if (!wasOpen) return;
  document.removeEventListener("keydown", onModalKeydown, true);
  setModalBackgroundInert(false);
  const restore = modalReturnFocus;
  modalReturnFocus = null;
  if (restore && restore.isConnected && !restore.closest("[inert]")) {
    restore.focus({ preventScroll: true });
  }
}

/** 定位一条消息：有 id 就用 id，改删之后仍指向同一条；老数据没有 id 才退回下标。 */
function messageRef(index: number): string {
  const id = messageAt(index)?.id;
  return id && id.trim() ? id : String(index);
}

/** 后端把改完的那条整条回给我们，直接替换本地这一条，不重拉整个会话。 */
function applyWritten(index: number, written: MessageWriteResponse | undefined) {
  const offset = index - state.chatBase;
  if (written?.message && offset >= 0 && state.chat?.messages) {
    state.chat.messages[offset] = written.message;
  }
  if (typeof written?.total === "number") state.chatTotal = written.total;
  // 改一条只重画这一行：300 条窗口整表重建会冲掉滚动位置和展开的思考过程。
  // 行不在当前窗口里才退化成整表重绘。
  if (!written?.message || !patchMessageRow(index, written.message)) renderMessages();
}

export async function editMessage(index: number) {
  const msg = messageAt(index);
  if (!msg) return;
  openModal({
    title: "编辑消息",
    body: '<textarea class="field-input" id="modalEditor" rows="10"></textarea><div class="modal-note">保存后会直接改写聊天文件；如果这条消息属于 swipe 候选，会同步当前候选。</div>',
    confirmText: "保存",
    onOpen: () => { $("#modalEditor").value = messageText(msg); },
    onConfirm: async () => {
      const value = $("#modalEditor").value.trim();
      if (!value) throw new Error("消息不能为空");
      const written = await getJSON<MessageWriteResponse>(`${chatPath()}/messages/${messageRef(index)}`, {
        method: "PATCH",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ mes: value }),
      });
      applyWritten(index, written);
      toast("消息已更新");
    },
  });
}

export function deleteMessage(index: number) {
  const msg = messageAt(index);
  if (!msg) return;
  openModal({
    title: "删除消息",
    body: `<div>确定删除这条消息吗？</div><div class="modal-note">${escapeHtml(clampText(messageText(msg), 160))}</div>`,
    confirmText: "删除",
    danger: true,
    onConfirm: async () => {
      const written = await getJSON<MessageWriteResponse>(`${chatPath()}/messages/${messageRef(index)}`, { method: "DELETE" });
      const offset = index - state.chatBase;
      if (offset >= 0) state.chat?.messages?.splice(offset, 1);
      if (typeof written?.total === "number") state.chatTotal = written.total;
      // 删一条只摘掉这一行，顺手把后面几行的下标前移；摘不到才整表重绘。
      if (!removeMessageRow(index)) renderMessages();
      toast("消息已删除");
    },
  });
}

export async function branchMessage(index: number) {
  const msg = messageAt(index);
  if (!msg) return;
  const result = await postJSON<{ chat_id: string }>(`${chatPath()}/branch`, { message_id: messageRef(index) });
  await loadChat(state.character!.id, result.chat_id);
  toast(`已从第 ${index + 1} 条消息创建分支：${result.chat_id}`);
}

/** 原位回滚：截掉这条之后的全部消息，不新建会话。回滚前后端会留快照。 */
export function rollbackMessage(index: number) {
  const msg = messageAt(index);
  if (!msg) return;
  const total = state.chatTotal || state.chat?.messages?.length || 0;
  const rest = total - index - 1;
  if (rest <= 0) {
    toast("已经在会话末尾，没有可回滚的消息");
    return;
  }
  openModal({
    title: "回到这条消息",
    body: `<div>把会话回滚到第 ${index + 1} 条，后面的 ${rest} 条会从当前会话里删掉。</div><div class="modal-note">与"分叉"不同：不新建会话，当前会话就地变短；回滚前会自动在 chat-snapshots/ 留一份快照。</div>`,
    confirmText: "回滚",
    danger: true,
    onConfirm: async () => {
      const written = await postJSON<MessageWriteResponse>(`${chatPath()}/rollback`, { message_id: messageRef(index) });
      const total = written?.total ?? index + 1;
      if (total <= state.chatBase) {
        // 回滚点比当前窗口还早：窗口里一条都留不下，只能重新按窗口加载。
        await loadChat(state.character!.id, state.chatId);
      } else {
        state.chat!.messages = (state.chat?.messages || []).slice(0, total - state.chatBase);
        state.chatTotal = total;
        renderMessages();
      }
      toast(`已回到第 ${index + 1} 条，删掉 ${rest} 条`);
    },
  });
}

export async function changeSwipe(index: number, dir: number) {
  const msg = messageAt(index);
  if (!msg || !msg.swipes?.length) return;
  const next = (msg.swipe_id || 0) + dir;
  if (next < 0 || next >= msg.swipes.length) return;
  const written = await postJSON<MessageWriteResponse>(`${chatPath()}/messages/${messageRef(index)}/swipe`, { swipe_id: next });
  applyWritten(index, written);
}

export async function toggleHidden(index: number) {
  const msg = messageAt(index);
  if (!msg) return;
  const written = await getJSON<MessageWriteResponse>(`${chatPath()}/messages/${messageRef(index)}`, {
    method: "PATCH",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      mes: messageText(msg),
      hidden: !msg.extra?.dimworld_hidden,
    }),
  });
  applyWritten(index, written);
  toast(msg.extra?.dimworld_hidden ? "消息已恢复" : "消息已隐藏，不再进入上下文");
}

export async function addBookmark(index: number) {
  await postJSON(`${chatPath()}/bookmarks`, { message_index: index, message_id: messageRef(index), label: "" });
  toast("已加书签");
}

export function addSwipe(index: number) {
  const msg = messageAt(index);
  if (!msg) return;
  openModal({
    title: "新增 swipe 候选",
    body: '<textarea class="field-input" id="modalEditor" rows="10" placeholder="写一段这条回复的另一种版本"></textarea><div class="modal-note">保存后会追加候选并切到这一条，旧的候选仍可左右切换。</div>',
    confirmText: "新增",
    onConfirm: async () => {
      const value = $("#modalEditor").value.trim();
      if (!value) throw new Error("候选不能为空");
      const written = await postJSON<MessageWriteResponse>(`${chatPath()}/messages/${messageRef(index)}/swipes`, { text: value });
      applyWritten(index, written);
      toast("已新增候选");
    },
  });
}

export function deleteSwipe(index: number) {
  const msg = messageAt(index);
  if (!msg || !msg.swipes?.length || msg.swipes.length <= 1) return;
  const current = Math.min(msg.swipe_id || 0, msg.swipes.length - 1);
  openModal({
    title: "删除当前候选",
    body: `<div>删除第 ${current + 1} 条候选？</div><div class="modal-note">${escapeHtml(clampText(msg.swipes[current], 160))}</div>`,
    confirmText: "删除",
    danger: true,
    onConfirm: async () => {
      const written = await getJSON<MessageWriteResponse>(`${chatPath()}/messages/${messageRef(index)}/swipes/${current}`, { method: "DELETE" });
      applyWritten(index, written);
      toast("候选已删除");
    },
  });
}

function closeMessageTools(except: Element | null = null) {
  document.querySelectorAll(".msg.actions-open, .memory.actions-open").forEach((row) => {
    if (row === except) return;
    row.classList.remove("actions-open");
    row.querySelector(".msg-tools-toggle")?.setAttribute("aria-expanded", "false");
  });
}

export async function handleMessageAction(event: MouseEvent) {
  if (!(event.target instanceof Element)) return;
  const button = event.target.closest<HTMLElement>("[data-action]");
  if (!button) return;
  // 旁白渲染成 .memory 而不是 .msg，所以按 data-index 找行，不能写死 .msg。
  const row = button.closest<HTMLElement>("[data-index]");
  if (!row) return;
  const index = Number(row.dataset.index);
  if (!Number.isInteger(index)) return;
  const action = button.dataset.action || "";
  if (action === "toggle-actions") {
    const open = !row.classList.contains("actions-open");
    closeMessageTools(row);
    row.classList.toggle("actions-open", open);
    button.setAttribute("aria-expanded", String(open));
    return;
  }
  if (action === "copy") {
    const msg = messageAt(index);
    if (msg) await copyText(messageText(msg));
  } else if (action === "group-copy") {
    const msg = state.groupChat?.messages?.[index];
    if (msg) await copyText(messageText(msg));
  } else if (action.startsWith("group-")) {
    const { groupMessageAction } = await import("./scenes.ts");
    await groupMessageAction(action.slice(6), index);
  } else if (action === "edit") {
    await editMessage(index);
  } else if (action === "delete") {
    deleteMessage(index);
  } else if (action === "regenerate") {
    await send("regenerate", index);
  } else if (action === "swipe") {
    await changeSwipe(index, Number(button.dataset.dir));
  } else if (action === "add-swipe") {
    addSwipe(index);
  } else if (action === "delete-swipe") {
    deleteSwipe(index);
  } else if (action === "hide") {
    await toggleHidden(index);
  } else if (action === "bookmark") {
    await addBookmark(index);
  } else if (action === "branch") {
    await branchMessage(index);
  } else if (action === "rollback") {
    rollbackMessage(index);
  } else if (action === "import-empty") {
    $("#cardFile").click();
  }
  closeMessageTools();
}

document.addEventListener("click", (event: MouseEvent) => {
  if (!(event.target instanceof Element)) return;
  if (event.target.closest(".msg-tools")) return;
  closeMessageTools();
});

// 列表顶上的「加载更早」：老会话首屏只拉了最近几百条，往前翻在本页完成。
// 群聊和单聊都有这个按钮，按当前场景分派。
document.addEventListener("click", (event: MouseEvent) => {
  if (!(event.target instanceof Element)) return;
  if (!event.target.closest('[data-action="load-earlier"]')) return;
  const load = state.sceneMode === "group" ? loadEarlierGroupMessages() : loadEarlierMessages();
  load.catch((err: unknown) => toast(`加载更早的消息失败：${errorMessage(err)}`, true));
});

