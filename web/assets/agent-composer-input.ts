// Agent 工作台 · 输入框事件、草稿同步与斜杠参数的提示。
import { el } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import { syncSlashMenu } from "./agent-slash.ts";
import {
  autosizeGoal,
  renderComposerHint,
  renderComposerPrimary,
  renderContextMeter,
  renderContextPop,
} from "./agent-composer.ts";
const SLASH_GHOST_HINTS: Record<string, string> = {
  plan: "写要做的目标，回车就铺底稿",
  theme: "主题名：paper / night / sakura / sky",
};

let composerGhostFrame = 0;

export function isCoarsePointer(): boolean {
  try {
    return window.matchMedia("(pointer: coarse)").matches;
  } catch {
    return false;
  }
}

export function placeComposerGhost(hint: string): void {
  const ghost = el.composerGhost;
  const box = el.composerBox;
  const editor = el.composerEditor;
  if (!ghost || !box || !editor) return;
  ghost.textContent = hint;
  ghost.hidden = false;
  const boxRect = box.getBoundingClientRect();
  let caret: DOMRect | null = null;
  const selection = window.getSelection();
  if (selection && selection.rangeCount) {
    const range = selection.getRangeAt(0);
    if (editor.contains(range.endContainer)) {
      const rects = range.getClientRects();
      caret = rects.length ? rects[rects.length - 1] : range.getBoundingClientRect();
    }
  }
  if (!caret || (!caret.height && !caret.width)) {
    const editorRect = editor.getBoundingClientRect();
    caret = new DOMRect(editorRect.left + 2, editorRect.top + 4, 0, 18);
  }
  const ghostWidth = ghost.offsetWidth || 0;
  const left = Math.min(caret.right - boxRect.left + 3, boxRect.width - ghostWidth - 10);
  const top = caret.top - boxRect.top + (caret.height - 18) / 2;
  ghost.style.left = `${Math.max(6, left)}px`;
  ghost.style.top = `${Math.max(3, top)}px`;
}

export function syncComposerGhost(): void {
  const ghost = el.composerGhost;
  if (!ghost) return;
  const text = el.goal?.value ?? "";
  const body = text.startsWith("/") && !text.includes("\n") ? text.slice(1) : null;
  const gap = body === null ? -1 : body.search(/\s/);
  if (body === null || gap < 0) {
    ghost.hidden = true;
    return;
  }
  const name = body.slice(0, gap).toLowerCase();
  const arg = body.slice(gap + 1);
  const hint = SLASH_GHOST_HINTS[name];
  if (!hint || arg.trim()) {
    ghost.hidden = true;
    return;
  }
  placeComposerGhost(hint);
}

/// 输入框提示的下一帧重排；连续输入只跑最后一帧。
export function scheduleComposerGhost(): void {
  window.cancelAnimationFrame(composerGhostFrame);
  composerGhostFrame = window.requestAnimationFrame(() => syncComposerGhost());
}

export function onComposerInput() {
  // 文本相关：只在下一帧按最终文本重算一次；菜单与提示不再各跑一套同步路径。
  autosizeGoal();
  syncSlashMenu();
  scheduleComposerGhost();
  // 草稿是否为空会改变主按钮/提示，上下文条也随草稿长度变化。
  renderComposerPrimary();
  renderComposerHint();
  renderContextMeter();
  if (state.contextPopOpen) renderContextPop();
}

/// 写回草稿：编辑器与隐藏镜像同步，输入框状态跟着一起刷新。
export function setComposerText(text: string) {
  state.composer?.setText(text);
  if (el.goal) el.goal.value = text;
  onComposerInput();
}

export function focusComposer() {
  state.composer?.focus();
}


