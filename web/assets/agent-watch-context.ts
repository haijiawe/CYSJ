// Agent 值守 · 读取当前界面现场并生成可附带的问题上下文。
// 密码、密钥和隐藏字段会被替换为占位文本。
import { node } from "./agent-watch-markdown.ts";

export interface WatchContextDeps {
  state: { lastAction: string; context: string[] };
  el: {
    dialog?: HTMLElement | null;
    contextChips?: HTMLElement | null;
    contextHint?: HTMLElement | null;
  };
}

export function createWatchContext(deps: WatchContextDeps) {
  const { state, el } = deps;
function isVisible(element: HTMLElement): boolean {
  const rect = element.getBoundingClientRect();
  return rect.width > 0 && rect.height > 0 && getComputedStyle(element).visibility !== "hidden";
}

function textOf(element: Element | null): string {
  return (element?.textContent || "").replace(/\s+/g, " ").trim();
}

function focusLabel(element: Element | null): string {
  if (!(element instanceof HTMLElement)) return "";
  const aria = element.getAttribute("aria-label") || "";
  const placeholder = element.getAttribute("placeholder") || "";
  const name = element.getAttribute("name") || "";
  let label = "";
  if (element.id) {
    const explicit = document.querySelector<HTMLLabelElement>(`label[for="${CSS.escape(element.id)}"]`);
    label = textOf(explicit);
  }
  return aria || label || placeholder || name || element.id || element.tagName.toLowerCase();
}

function isSensitiveField(element: Element | null): boolean {
  if (!(element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement || element instanceof HTMLSelectElement)) {
    return false;
  }
  const input = element as HTMLInputElement;
  if (input.type === "password") return true;
  return /(password|passwd|secret|token|api[-_]?key|credential|授权码|密钥|密码)/i.test(
    `${element.id} ${element.getAttribute("name") || ""} ${element.getAttribute("placeholder") || ""}`,
  );
}

function fieldValue(element: Element | null): string {
  if (!(element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement || element instanceof HTMLSelectElement)) {
    return "";
  }
  if (isSensitiveField(element)) return "（已隐藏）";
  const raw = element instanceof HTMLSelectElement
    ? element.selectedOptions[0]?.textContent || element.value
    : element.value;
  const value = String(raw || "").replace(/\s+/g, " ").trim();
  if (!value) return "";
  return value.length > 120 ? `${value.slice(0, 120)}…` : value;
}

function dialogueTitle(dialog: HTMLDialogElement): string {
  const labelledBy = dialog.getAttribute("aria-labelledby");
  if (labelledBy) {
    const label = textOf(document.getElementById(labelledBy));
    if (label) return label;
  }
  return textOf(dialog.querySelector("h2, h1, .dialog-head strong")) || "未命名弹窗";
}

function captureContextRows(): string[] {
  const rows: string[] = [];
  const page = textOf(document.querySelector("#traceTitle")) || document.title || "Agent 工作台";
  rows.push(`页面：${page}`);
  rows.push(`地址：${location.pathname}${location.search}${location.hash}`);

  const dialogs = Array.from(document.querySelectorAll<HTMLDialogElement>("dialog[open]"))
    .filter((dialog) => dialog.id !== "watchDialog" && isVisible(dialog))
    .map(dialogueTitle)
    .filter(Boolean);
  if (dialogs.length) rows.push(`弹窗：${dialogs.join(" / ")}`);

  const panel = textOf(document.querySelector("main .panel.is-active, main [data-panel].is-active"));
  if (panel) rows.push(`面板：${panel}`);

  const active = document.activeElement;
  if (active && active !== document.body && !el.dialog?.contains(active)) {
    const label = focusLabel(active);
    const value = fieldValue(active);
    if (label) rows.push(`焦点：${label}${value ? `（当前值：${value}）` : ""}`);
  }

  const errors = Array.from(
    document.querySelectorAll<HTMLElement>(
      '[role="alert"], .error, .field-error, .form-error, .mcp-error, .role-settings-error, .watch-error',
    ),
  )
    .filter((element) => !el.dialog?.contains(element) && isVisible(element))
    .map((element) => textOf(element))
    .filter(Boolean)
    .slice(0, 3);
  if (errors.length) rows.push(`错误：${errors.join(" / ")}`);

  if (state.lastAction) rows.push(`上一步：${state.lastAction}`);
  return rows;
}

function renderContextRows() {
  if (!el.contextChips) return;
  el.contextChips.replaceChildren();
  if (!state.context.length) {
    el.contextChips.append(node("span", "watch-context-empty", "还没有读取到界面现场。点“刷新”或直接说你卡在哪。"));
    return;
  }
  for (const row of state.context) {
    const [label, ...rest] = row.split("：");
    const chip = node("div", "watch-context-chip");
    chip.append(node("b", "", label || "现场"), node("span", "", rest.join("：")));
    el.contextChips.append(chip);
  }
}

function refreshContext() {
  state.context = captureContextRows();
  renderContextRows();
  if (el.contextHint) {
    el.contextHint.textContent = state.context.length
      ? "这是它现在能看到的现场。密码、密钥和隐藏字段不会带上。"
      : "还没有读取到界面现场；先打开你卡住的面板，再点刷新。";
  }
}

function serializeContext(): string {
  return state.context.length
    ? state.context.join("\n")
    : "当前界面没有提供可读上下文。";
}


  return {
    isVisible,
    textOf,
    focusLabel,
    isSensitiveField,
    fieldValue,
    dialogueTitle,
    captureContextRows,
    renderContextRows,
    refreshContext,
    serializeContext,
  };
}