// 工作台 · 统一确认/输入对话框。基于 app/modal.ts，替代原生 confirm / prompt。
import { escapeAttr, escapeHtml } from "./api.ts";
import { openModal } from "./modal.ts";

export interface TextDialogOptions {
  title: string;
  message?: string;
  defaultValue?: string;
  placeholder?: string;
  confirmLabel?: string;
  multiline?: boolean;
}

export function askConfirm(message: string, options: { title?: string; confirmLabel?: string; danger?: boolean } = {}): Promise<boolean> {
  return new Promise((resolve) => {
    let accepted = false;
    openModal({
      title: options.title || "请确认",
      body: `<p class="dialog-message">${escapeHtml(message)}</p>`,
      confirmText: options.confirmLabel || "确认",
      danger: options.danger !== false,
      onConfirm: () => {
        accepted = true;
        resolve(true);
      },
      onClose: () => {
        if (!accepted) resolve(false);
        return true;
      },
    });
  });
}

export function askText(options: TextDialogOptions): Promise<string | null> {
  return new Promise((resolve) => {
    let result: string | null = null;
    const field = options.multiline
      ? `<textarea id="dialogText" rows="4" placeholder="${escapeAttr(options.placeholder || "")}">${escapeHtml(options.defaultValue || "")}</textarea>`
      : `<input id="dialogText" type="text" value="${escapeAttr(options.defaultValue || "")}" placeholder="${escapeAttr(options.placeholder || "")}">`;
    const body = `${options.message ? `<p class="dialog-message">${escapeHtml(options.message)}</p>` : ""}<div class="field"><div class="field-head"><span class="field-label">${escapeHtml(options.title)}</span></div>${field}</div>`;
    openModal({
      title: options.title,
      body,
      confirmText: options.confirmLabel || "确认",
      onConfirm: () => {
        const input = document.querySelector<HTMLInputElement | HTMLTextAreaElement>("#dialogText");
        result = (input?.value || "").trim();
      },
      onClose: () => {
        resolve(result);
        return true;
      },
    });
    setTimeout(() => {
      const input = document.querySelector<HTMLInputElement | HTMLTextAreaElement>("#dialogText");
      if (input instanceof HTMLInputElement) input.select();
    }, 90);
  });
}