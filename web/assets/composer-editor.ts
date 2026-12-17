/**
 * 输入框编辑器：单个 contenteditable 滚动区，附件是文字流里的原子 chip。
 *
 * 行为对齐参考实现的 composer：
 * - Enter 发送，Shift + Enter 换行，输入法组合期间不提交；
 * - 空态用 data-placeholder 画占位，不塞占位文本进 DOM；
 * - 粘贴图片/文件交给附件 intake，粘贴纯文本走浏览器原生插入；
 * - Backspace/Delete 贴着 chip 时整体删掉它，而不是切半个节点；
 * - 高度交给 CSS 上限（宽屏 14 行、窄屏 10 行），超出在框内滚动。
 */

export interface ComposerChipView {
  key: string;
  status: "uploading" | "ready" | "error";
  /** chip 内部 HTML（缩略图、文件名、状态、按钮），由调用方拼好。 */
  html: string;
  /** 悬停提示，例如 "124 B · 文本" 或错误原因。 */
  title?: string;
}

export interface ComposerEditorOptions {
  element: HTMLElement;
  maxLength?: number;
  /** 每次文本变化立即同步（轻量，只更新隐藏镜像等）；重渲染放在 onChange。 */
  onText?: (text: string) => void;
  /** 按帧合并后的文本变化回调，供菜单、提示、按钮等重渲染使用。 */
  onChange?: (text: string) => void;
  onSubmit?: () => void;
  /** Ctrl/⌘ + Enter：运行中插话，把这条塞进正在跑的那一轮。 */
  onSteer?: () => void;
  onFiles?: (files: File[]) => void;
  onChipAction?: (key: string, action: "remove" | "retry") => void;
  onLimit?: (limit: number) => void;
}

export interface ComposerEditor {
  readonly element: HTMLElement;
  getText(): string;
  getChipKeys(): string[];
  setText(text: string): void;
  clear(): void;
  focus(): void;
  isEmpty(): boolean;
  setPlaceholder(text: string): void;
  setDisabled(disabled: boolean): void;
  insertText(text: string): void;
  syncChips(views: ComposerChipView[]): void;
  insertChip(view: ComposerChipView): void;
  removeChip(key: string): void;
  destroy(): void;
}

const CHIP_FLAG = "composerChip";
const CHIP_SELECTOR = '[data-composer-chip="1"]';

export function createComposerEditor(options: ComposerEditorOptions): ComposerEditor {
  const element = options.element;
  const maxLength = options.maxLength ?? 8000;
  const listeners = new AbortController();
  const listenerOptions = { signal: listeners.signal };
  let lastRange: Range | null = null;
  let disabled = false;

  const chipNodes = (): HTMLElement[] =>
    Array.from(element.querySelectorAll<HTMLElement>(CHIP_SELECTOR));

  function readText(): string {
    let out = "";
    const walk = (node: Node): void => {
      if (node.nodeType === Node.TEXT_NODE) {
        out += node.nodeValue ?? "";
        return;
      }
      if (!(node instanceof HTMLElement)) return;
      if (node.dataset[CHIP_FLAG] === "1") return;
      if (node.tagName === "BR") {
        out += "\n";
        return;
      }
      const block = node.tagName === "DIV" || node.tagName === "P" || node.tagName === "LI";
      const before = out;
      node.childNodes.forEach(walk);
      if (block && out !== before && !out.endsWith("\n")) out += "\n";
    };
    element.childNodes.forEach(walk);
    return out
      .replace(/\u200b/g, "")
      .replace(/\u00a0/g, " ")
      .replace(/\r\n?/g, "\n")
      .replace(/\n{3,}/g, "\n\n")
      .replace(/\n+$/, "");
  }

  function refresh(text?: string): void {
    const empty = chipNodes().length === 0 && (text ?? readText()).trim() === "";
    element.dataset.empty = empty ? "true" : "false";
  }

  function isEmpty(): boolean {
    return chipNodes().length === 0 && readText().trim() === "";
  }

  function placeCaretAtEnd(): void {
    const range = document.createRange();
    range.selectNodeContents(element);
    range.collapse(false);
    const selection = window.getSelection();
    if (!selection) return;
    selection.removeAllRanges();
    selection.addRange(range);
    lastRange = range.cloneRange();
  }

  function setText(text: string): void {
    element.replaceChildren();
    const value = text.length > maxLength ? text.slice(0, maxLength) : text;
    if (value) {
      const lines = value.split("\n");
      lines.forEach((line) => {
        const block = document.createElement("div");
        if (line) block.textContent = line;
        else block.appendChild(document.createElement("br"));
        element.appendChild(block);
      });
    }
    refresh(value);
    placeCaretAtEnd();
    element.scrollTop = element.scrollHeight;
  }

  // 文本立即交给轻量回调；较重的一批渲染统一压到下一帧，连续输入只跑一次。
  let pendingChangeText: string | null = null;
  let changeFrame = 0;
  function emitText(text: string): void {
    options.onText?.(text);
    pendingChangeText = text;
    if (changeFrame) return;
    changeFrame = window.requestAnimationFrame(() => {
      changeFrame = 0;
      const next = pendingChangeText ?? "";
      pendingChangeText = null;
      options.onChange?.(next);
    });
  }

  function focus(): void {
    element.focus({ preventScroll: false });
    const selection = window.getSelection();
    const inside = selection && selection.rangeCount > 0
      && element.contains(selection.getRangeAt(0).startContainer);
    if (!inside) placeCaretAtEnd();
  }

  function chipNode(view: ComposerChipView): HTMLElement {
    const chip = document.createElement("span");
    chip.className = "composer-chip";
    chip.dataset[CHIP_FLAG] = "1";
    chip.dataset.key = view.key;
    chip.dataset.status = view.status;
    chip.contentEditable = "false";
    chip.spellcheck = false;
    chip.innerHTML = view.html;
    if (view.title) chip.title = view.title;
    return chip;
  }

  function validRange(): Range | null {
    if (!lastRange) return null;
    if (!element.contains(lastRange.startContainer)) return null;
    if (!element.contains(lastRange.endContainer)) return null;
    return lastRange.cloneRange();
  }

  function insertNodeAtCaret(node: HTMLElement): void {
    const range = validRange();
    if (range) {
      range.deleteContents();
      range.insertNode(node);
      const space = document.createTextNode(" ");
      node.after(space);
      const after = document.createRange();
      after.setStartAfter(space);
      after.collapse(true);
      const selection = window.getSelection();
      if (selection) {
        selection.removeAllRanges();
        selection.addRange(after);
      }
      lastRange = after.cloneRange();
      refresh();
      return;
    }
    element.appendChild(node);
    element.appendChild(document.createTextNode(" "));
    placeCaretAtEnd();
    refresh();
  }

  function insertChip(view: ComposerChipView): void {
    if (chipNodes().some((chip) => chip.dataset.key === view.key)) {
      updateChip(view);
      return;
    }
    insertNodeAtCaret(chipNode(view));
    element.scrollTop = element.scrollHeight;
  }

  function updateChip(view: ComposerChipView): void {
    const chip = chipNodes().find((node) => node.dataset.key === view.key);
    if (!chip) return;
    chip.dataset.status = view.status;
    chip.innerHTML = view.html;
    if (view.title) chip.title = view.title;
  }

  function removeChip(key: string): void {
    for (const chip of chipNodes()) {
      if (chip.dataset.key === key) chip.remove();
    }
    refresh();
  }

  function syncChips(views: ComposerChipView[]): void {
    const wanted = new Map(views.map((view) => [view.key, view]));
    for (const chip of chipNodes()) {
      const key = chip.dataset.key || "";
      if (!wanted.has(key)) chip.remove();
    }
    for (const view of views) {
      if (!chipNodes().some((chip) => chip.dataset.key === view.key)) insertChip(view);
      else updateChip(view);
    }
    refresh();
  }

  function insertLineBreak(): void {
    const selection = window.getSelection();
    if (!selection || selection.rangeCount === 0) return;
    const range = selection.getRangeAt(0);
    if (!element.contains(range.startContainer)) return;
    range.deleteContents();
    const br = document.createElement("br");
    range.insertNode(br);
    // br 后面留一个零宽字符当落点，否则 Chrome 会把光标规整回 br 前面。
    const pad = document.createTextNode("\u200b");
    br.after(pad);
    const after = document.createRange();
    after.setStart(pad, 1);
    after.collapse(true);
    selection.removeAllRanges();
    selection.addRange(after);
    lastRange = after.cloneRange();
    refresh();
    element.scrollTop = element.scrollHeight;
    emitText(readText());
  }

  function insertPlainText(text: string): void {
    const normalized = text.replace(/\r\n?/g, "\n");
    const slice = normalized.length > maxLength ? normalized.slice(0, maxLength) : normalized;
    if (!slice) return;
    const selection = window.getSelection();
    const range =
      selection && selection.rangeCount > 0 ? selection.getRangeAt(0).cloneRange() : null;
    if (!range || !element.contains(range.startContainer)) {
      const block = document.createElement("div");
      slice.split("\n").forEach((line, index) => {
        if (index) block.appendChild(document.createElement("br"));
        if (line) block.appendChild(document.createTextNode(line));
      });
      element.appendChild(block);
      placeCaretAtEnd();
      refresh();
      element.scrollTop = element.scrollHeight;
      emitText(readText());
      return;
    }
    range.deleteContents();
    const frag = document.createDocumentFragment();
    slice.split("\n").forEach((line, index) => {
      if (index) frag.appendChild(document.createElement("br"));
      if (line) frag.appendChild(document.createTextNode(line));
    });
    // 末尾留一个零宽字符当落点，保证光标停在粘贴内容之后。
    const tail = document.createTextNode("\u200b");
    frag.appendChild(tail);
    range.insertNode(frag);
    const after = document.createRange();
    after.setStart(tail, 1);
    after.collapse(true);
    if (selection) {
      selection.removeAllRanges();
      selection.addRange(after);
    }
    lastRange = after.cloneRange();
    refresh();
    element.scrollTop = element.scrollHeight;
    emitText(readText());
  }

  function nodeBefore(range: Range): Node | null {
    if (range.startContainer.nodeType === Node.TEXT_NODE) {
      if (range.startOffset > 0) return null;
      return previousNode(range.startContainer);
    }
    const container = range.startContainer as Element;
    if (range.startOffset > 0) return container.childNodes[range.startOffset - 1] ?? null;
    return previousNode(container);
  }

  function nodeAfter(range: Range): Node | null {
    if (range.startContainer.nodeType === Node.TEXT_NODE) {
      const text = range.startContainer as Text;
      if (range.startOffset < (text.nodeValue ?? "").length) return null;
      return nextNode(range.startContainer);
    }
    const container = range.startContainer as Element;
    if (range.startOffset < container.childNodes.length) return container.childNodes[range.startOffset] ?? null;
    return nextNode(container);
  }

  function deepestLast(node: Node): Node {
    let current = node;
    while (current.lastChild) current = current.lastChild;
    return current;
  }

  function deepestFirst(node: Node): Node {
    let current = node;
    while (current.firstChild) current = current.firstChild;
    return current;
  }

  function previousNode(node: Node): Node | null {
    let current: Node | null = node;
    while (current && current !== element) {
      if (current.previousSibling) return deepestLast(current.previousSibling);
      current = current.parentNode;
    }
    return null;
  }

  function nextNode(node: Node): Node | null {
    let current: Node | null = node;
    while (current && current !== element) {
      if (current.nextSibling) return deepestFirst(current.nextSibling);
      current = current.parentNode;
    }
    return null;
  }

  function chipOf(node: Node | null): HTMLElement | null {
    if (!node) return null;
    let elementNode: Node | null = node;
    while (elementNode && elementNode !== element) {
      if (elementNode instanceof HTMLElement && elementNode.dataset[CHIP_FLAG] === "1") {
        return elementNode;
      }
      elementNode = elementNode.parentNode;
    }
    return null;
  }

  function setDisabled(value: boolean): void {
    disabled = value;
    element.contentEditable = value ? "false" : "true";
    element.classList.toggle("is-disabled", value);
    element.setAttribute("aria-disabled", value ? "true" : "false");
  }

  element.addEventListener("input", () => {
    if (disabled) return;
    const text = readText();
    const clipped = text.length > maxLength;
    if (clipped) {
      options.onLimit?.(maxLength);
      setText(text.slice(0, maxLength));
    } else {
      refresh(text);
    }
    element.scrollTop = element.scrollHeight;
    emitText(clipped ? text.slice(0, maxLength) : text);
  }, listenerOptions);

  element.addEventListener("keydown", (event: KeyboardEvent) => {
    if (disabled) return;
    if (event.isComposing || event.keyCode === 229) return;
    if (event.key === "Enter") {
      event.preventDefault();
      if (event.shiftKey) insertLineBreak();
      else if (event.ctrlKey || event.metaKey) options.onSteer?.();
      else options.onSubmit?.();
      return;
    }
    if (event.key === "Backspace" || event.key === "Delete") {
      const selection = window.getSelection();
      if (!selection || !selection.isCollapsed || selection.rangeCount === 0) return;
      const range = selection.getRangeAt(0);
      const neighbor = event.key === "Backspace" ? nodeBefore(range) : nodeAfter(range);
      const chip = chipOf(neighbor);
      if (!chip) return;
      event.preventDefault();
      const key = chip.dataset.key || "";
      if (key) options.onChipAction?.(key, "remove");
    }
  }, listenerOptions);

  element.addEventListener("paste", (event: ClipboardEvent) => {
    if (disabled) return;
    const data = event.clipboardData;
    if (!data) return;
    const files = [...data.files];
    if (files.length) {
      event.preventDefault();
      options.onFiles?.(files);
      return;
    }
    const text = data.getData("text/plain");
    if (text) {
      event.preventDefault();
      insertPlainText(text);
    }
  }, listenerOptions);

  element.addEventListener("click", (event: MouseEvent) => {
    if (disabled) return;
    const target = event.target as HTMLElement;
    const action = target.closest<HTMLElement>("[data-attach-action]");
    if (!action) return;
    const chip = target.closest<HTMLElement>(CHIP_SELECTOR);
    const key = chip?.dataset.key || "";
    if (!key) return;
    event.preventDefault();
    event.stopPropagation();
    options.onChipAction?.(key, action.dataset.attachAction === "retry" ? "retry" : "remove");
  }, listenerOptions);

  document.addEventListener("selectionchange", () => {
    if (disabled) return;
    const selection = window.getSelection();
    if (!selection || selection.rangeCount === 0) return;
    const range = selection.getRangeAt(0);
    if (element.contains(range.startContainer) && element.contains(range.endContainer)) {
      lastRange = range.cloneRange();
    }
  }, listenerOptions);

  function setPlaceholder(text: string): void {
    element.dataset.placeholder = text;
  }

  refresh();

  return {
    element,
    getText: readText,
    getChipKeys: () => chipNodes().map((chip) => chip.dataset.key || "").filter(Boolean),
    setText,
    clear: () => setText(""),
    focus,
    isEmpty,
    setPlaceholder,
    setDisabled,
    insertText: insertPlainText,
    syncChips,
    insertChip,
    removeChip,
    destroy: () => listeners.abort(),
  };
}
