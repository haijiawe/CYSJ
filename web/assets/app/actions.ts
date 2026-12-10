// 工作台 · 消息操作：复制、编辑、删除、分支、滑动与书签
import { clampText, escapeHtml, getJSON, postJSON, toast } from "./api.ts";
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import { chatPath, messageText } from "./format.ts";
import { loadChat } from "./chats.ts";
import { send } from "./generate.ts";

export async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    toast("已复制");
  } catch {
    toast("复制失败，浏览器不允许访问剪贴板", true);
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
  const modal = $("#modal .modal");
  $("#modalTitle").textContent = title;
  $("#modalBody").innerHTML = body;
  $("#modalConfirm").textContent = confirmText;
  $("#modalConfirm").classList.toggle("danger", danger);
  $("#modalConfirm").disabled = false;
  modal.classList.toggle("modal-wide", wide);
  $("#modal").hidden = false;
  state.modalConfirm = onConfirm;
  state.modalOnClose = onClose;
  onOpen?.();
  setTimeout(() => $("#modalBody textarea, #modalBody input, #modalBody select")?.focus(), 80);
}

export function closeModal(force = false) {
  if (!force && state.modalOnClose && state.modalOnClose() === false) return;
  $("#modal").hidden = true;
  $("#modal .modal").classList.remove("modal-wide");
  $("#modalConfirm").disabled = false;
  state.modalConfirm = null;
  state.modalOnClose = null;
}

export async function editMessage(index: number) {
  const msg = state.chat?.messages?.[index];
  if (!msg) return;
  openModal({
    title: "编辑消息",
    body: '<textarea class="field-input" id="modalEditor" rows="10"></textarea><div class="modal-note">保存后会直接改写聊天文件；如果这条消息属于 swipe 候选，会同步当前候选。</div>',
    confirmText: "保存",
    onOpen: () => { $("#modalEditor").value = messageText(msg); },
    onConfirm: async () => {
      const value = $("#modalEditor").value.trim();
      if (!value) throw new Error("消息不能为空");
      await getJSON(`${chatPath()}/messages/${index}`, {
        method: "PATCH",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ mes: value }),
      });
      await loadChat(state.character!.id, state.chatId);
      toast("消息已更新");
    },
  });
}

export function editStoryDay(index: number) {
  const msg = state.chat?.messages?.[index];
  if (!msg) return;
  const current = msg.extra?.story_day;
  openModal({
    title: "故事内时间",
    body: `<input class="field-input" id="storyDayInput" type="number" step="1" placeholder="例如 3" />
        <div class="modal-note">填这条消息发生在第几天。留空表示清掉标记，下次生成时按旁白重新判定。只改这一条，后面的消息不跟着平移。</div>`,
    confirmText: "保存",
    onOpen: () => {
      const input = $("#storyDayInput");
      if (input && Number.isFinite(current)) input.value = String(current);
    },
    onConfirm: async () => {
      const raw = $("#storyDayInput").value.trim();
      const day = raw === "" ? null : Number(raw);
      if (day !== null && !Number.isFinite(day)) throw new Error("要填一个数字");
      await getJSON(`${chatPath()}/messages/${index}/story-day`, {
        method: "PUT",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ day }),
      });
      await loadChat(state.character!.id, state.chatId);
      toast(day === null ? "已清掉时间标记" : `已设为第 ${day} 天`);
    },
  });
}

export function deleteMessage(index: number) {
  const msg = state.chat?.messages?.[index];
  if (!msg) return;
  openModal({
    title: "删除消息",
    body: `<div>确定删除这条消息吗？</div><div class="modal-note">${escapeHtml(clampText(messageText(msg), 160))}</div>`,
    confirmText: "删除",
    danger: true,
    onConfirm: async () => {
      await getJSON(`${chatPath()}/messages/${index}`, { method: "DELETE" });
      await loadChat(state.character!.id, state.chatId);
      toast("消息已删除");
    },
  });
}

export async function branchMessage(index: number) {
  const msg = state.chat?.messages?.[index];
  if (!msg) return;
  const result = await postJSON<{ chat_id: string }>(`${chatPath()}/branch`, { message_index: index });
  await loadChat(state.character!.id, result.chat_id);
  toast(`已从第 ${index + 1} 条消息创建分支：${result.chat_id}`);
}

export async function changeSwipe(index: number, dir: number) {
  const msg = state.chat?.messages?.[index];
  if (!msg || !msg.swipes?.length) return;
  const next = (msg.swipe_id || 0) + dir;
  if (next < 0 || next >= msg.swipes.length) return;
  await postJSON(`${chatPath()}/messages/${index}/swipe`, { swipe_id: next });
  await loadChat(state.character!.id, state.chatId);
}

export async function toggleHidden(index: number) {
  const msg = state.chat?.messages?.[index];
  if (!msg) return;
  await getJSON(`${chatPath()}/messages/${index}`, {
    method: "PATCH",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      mes: messageText(msg),
      hidden: !msg.extra?.dimworld_hidden,
    }),
  });
  await loadChat(state.character!.id, state.chatId);
  toast(msg.extra?.dimworld_hidden ? "消息已恢复" : "消息已隐藏，不再进入上下文");
}

export async function addBookmark(index: number) {
  await postJSON(`${chatPath()}/bookmarks`, { message_index: index, label: "" });
  toast("已加书签");
}

export function addSwipe(index: number) {
  const msg = state.chat?.messages?.[index];
  if (!msg) return;
  openModal({
    title: "新增 swipe 候选",
    body: '<textarea class="field-input" id="modalEditor" rows="10" placeholder="写一段这条回复的另一种版本"></textarea><div class="modal-note">保存后会追加候选并切到这一条，旧的候选仍可左右切换。</div>',
    confirmText: "新增",
    onConfirm: async () => {
      const value = $("#modalEditor").value.trim();
      if (!value) throw new Error("候选不能为空");
      await postJSON(`${chatPath()}/messages/${index}/swipes`, { text: value });
      await loadChat(state.character!.id, state.chatId);
      toast("已新增候选");
    },
  });
}

export function deleteSwipe(index: number) {
  const msg = state.chat?.messages?.[index];
  if (!msg || !msg.swipes?.length || msg.swipes.length <= 1) return;
  const current = Math.min(msg.swipe_id || 0, msg.swipes.length - 1);
  openModal({
    title: "删除当前候选",
    body: `<div>删除第 ${current + 1} 条候选？</div><div class="modal-note">${escapeHtml(clampText(msg.swipes[current], 160))}</div>`,
    confirmText: "删除",
    danger: true,
    onConfirm: async () => {
      await getJSON(`${chatPath()}/messages/${index}/swipes/${current}`, { method: "DELETE" });
      await loadChat(state.character!.id, state.chatId);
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
    const msg = state.chat?.messages?.[index];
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
  } else if (action === "story-day") {
    editStoryDay(index);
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

