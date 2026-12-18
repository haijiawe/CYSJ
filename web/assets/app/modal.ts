// 工作台 · 通用模态框：显隐、背景 inert、键盘焦点陷阱与归还。
import { state } from "./state.ts";
import { $ } from "./dom.ts";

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
  // 只读信息弹窗（确认按钮就是「关闭」）只留一个出口，不再重复摆取消键。
  const cancelBtn = $("#modalCancel");
  if (cancelBtn) cancelBtn.hidden = confirmText === "关闭";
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