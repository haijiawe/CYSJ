// 主舞台输入框：与 Agent 面板共用 createComposerEditor，
// 统一处理 Enter 发送、Shift+Enter 换行、输入法组合、占位与禁用态。
import { createComposerEditor, type ComposerEditor } from "../composer-editor.ts";

interface MainComposerHandlers {
  onText?: (text: string) => void;
  onChange?: (text: string) => void;
  onSubmit?: () => void;
  onSteer?: () => void;
}

let editor: ComposerEditor | null = null;

function element(): HTMLElement {
  const node = document.getElementById("composerInput");
  if (!(node instanceof HTMLElement)) throw new Error("缺少输入框 #composerInput");
  return node;
}

export function initMainComposer(handlers: MainComposerHandlers = {}): ComposerEditor {
  editor?.destroy();
  editor = createComposerEditor({
    element: element(),
    maxLength: 100000,
    onText: handlers.onText,
    onChange: handlers.onChange,
    onSubmit: handlers.onSubmit,
    onSteer: handlers.onSteer,
  });
  return editor;
}

function ensure(): ComposerEditor {
  return editor || initMainComposer();
}

export function getComposerText(): string {
  return ensure().getText();
}

export function setComposerText(text: string): void {
  ensure().setText(text);
}

export function clearComposer(): void {
  ensure().clear();
}

export function focusComposer(): void {
  ensure().focus();
}

export function setComposerDisabled(disabled: boolean): void {
  ensure().setDisabled(disabled);
}

export function insertComposerText(text: string): void {
  ensure().insertText(text);
}