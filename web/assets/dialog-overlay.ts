// 舞台 / 后台 / Agent / 浏览器共用的确认与输入对话框。
// 使用独立遮罩层叠在页面（含已打开的模态框）之上，不替换 #modal 内容；
// 取消后原界面与草稿保持不变。样式复用 base 里的 .modal-backdrop / .modal。
import { escapeAttr, escapeHtml, html, trustedHtml } from "./html.ts";

type DialogKind = "confirm" | "text";

interface ActiveDialog {
  kind: DialogKind;
  input?: HTMLInputElement | HTMLTextAreaElement;
  finish: (ok: boolean) => void;
}

let overlay: HTMLElement | null = null;
let active: ActiveDialog | null = null;
let returnFocus: HTMLElement | null = null;

function ensureOverlay(): HTMLElement {
  if (overlay) return overlay;
  const el = document.createElement("div");
  el.className = "modal-backdrop";
  el.id = "dialogOverlay";
  el.hidden = true;
  el.innerHTML = html`
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="dialogTitle" tabindex="-1">
      <div class="modal-head"><h3 id="dialogTitle"></h3></div>
      <div class="modal-body" id="dialogBody"></div>
      <div class="modal-foot">
        <button class="ghost-btn" id="dialogCancel" type="button">取消</button>
        <button class="send-btn" id="dialogConfirm" type="button">确认</button>
      </div>
    </div>`;
  document.body.append(el);

  el.addEventListener("click", (event) => {
    if (event.target === el) active?.finish(false);
  });
  el.querySelector("#dialogCancel")?.addEventListener("click", () => active?.finish(false));
  el.querySelector("#dialogConfirm")?.addEventListener("click", () => active?.finish(true));

  window.addEventListener("keydown", (event) => {
    if (!active || !overlay || overlay.hidden) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      active.finish(false);
      return;
    }
    if (event.key === "Tab") {
      const modal = overlay.querySelector<HTMLElement>(".modal");
      if (!modal) return;
      const items = [...modal.querySelectorAll<HTMLElement>("input, textarea, button:not([disabled])")]
        .filter((node) => node.getClientRects().length > 0);
      if (!items.length) return;
      event.preventDefault();
      const index = items.indexOf(document.activeElement as HTMLElement);
      const next = event.shiftKey ? (index <= 0 ? items.length - 1 : index - 1) : (index < 0 || index === items.length - 1 ? 0 : index + 1);
      items[next].focus();
      return;
    }
    if (event.key === "Enter" && active.kind === "text" && active.input) {
      if (active.input instanceof HTMLTextAreaElement && !event.ctrlKey && !event.metaKey) return;
      event.preventDefault();
      event.stopPropagation();
      active.finish(true);
    }
  }, true);

  overlay = el;
  return el;
}

function openDialog(kind: DialogKind, title: string, body: string, confirmLabel: string, danger: boolean, onAccept: (overlay: HTMLElement) => void, onSettle: (ok: boolean) => void): void {
  const el = ensureOverlay();
  const titleEl = el.querySelector<HTMLElement>("#dialogTitle");
  const bodyEl = el.querySelector<HTMLElement>("#dialogBody");
  const cancel = el.querySelector<HTMLButtonElement>("#dialogCancel");
  const confirm = el.querySelector<HTMLButtonElement>("#dialogConfirm");
  if (!titleEl || !bodyEl || !cancel || !confirm) {
    onSettle(false);
    return;
  }
  returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  titleEl.textContent = title;
  bodyEl.innerHTML = trustedHtml(body);
  cancel.textContent = "取消";
  confirm.textContent = confirmLabel;
  confirm.classList.toggle("danger", danger);
  el.hidden = false;
  const record: ActiveDialog = {
    kind,
    input: bodyEl.querySelector<HTMLInputElement | HTMLTextAreaElement>("#dialogText") || undefined,
    finish: (ok: boolean) => {
      if (active !== record) return;
      active = null;
      if (ok) onAccept(el);
      el.hidden = true;
      const back = returnFocus;
      returnFocus = null;
      if (back && back.isConnected && !back.closest("[inert]")) back.focus({ preventScroll: true });
      onSettle(ok);
    },
  };
  active = record;
  const focusTarget = record.input || confirm;
  setTimeout(() => {
    if (active !== record) return;
    focusTarget.focus();
    if (record.input instanceof HTMLInputElement) record.input.select();
  }, 30);
}

export function askConfirm(message: string, options: { title?: string; confirmLabel?: string; danger?: boolean } = {}): Promise<boolean> {
  return new Promise((resolve) => {
    openDialog(
      "confirm",
      options.title || "请确认",
      `<p class="dialog-message">${escapeHtml(message)}</p>`,
      options.confirmLabel || "确认",
      options.danger !== false,
      () => {},
      (ok) => resolve(ok),
    );
  });
}

export interface TextDialogOptions {
  title: string;
  message?: string;
  defaultValue?: string;
  placeholder?: string;
  confirmLabel?: string;
  multiline?: boolean;
}

export function askText(options: TextDialogOptions): Promise<string | null> {
  return new Promise((resolve) => {
    let result: string | null = null;
    const field = options.multiline
      ? `<textarea id="dialogText" rows="4" placeholder="${escapeAttr(options.placeholder || "")}">${escapeHtml(options.defaultValue || "")}</textarea>`
      : `<input id="dialogText" type="text" value="${escapeAttr(options.defaultValue || "")}" placeholder="${escapeAttr(options.placeholder || "")}">`;
    const body = `${options.message ? `<p class="dialog-message">${escapeHtml(options.message)}</p>` : ""}<div class="field"><div class="field-head"><span class="field-label">${escapeHtml(options.title)}</span></div>${field}</div>`;
    openDialog(
      "text",
      options.title,
      body,
      options.confirmLabel || "确认",
      false,
      (el) => {
        const input = el.querySelector<HTMLInputElement | HTMLTextAreaElement>("#dialogText");
        result = (input?.value || "").trim();
      },
      (ok) => resolve(ok ? result : null),
    );
  });
}