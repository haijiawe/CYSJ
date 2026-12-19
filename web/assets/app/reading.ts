// 工作台 · 阅读设置：字号、行距与版心宽度，只保存在本机浏览器。
import { $ } from "./dom.ts";

export type ReadingFont = "small" | "medium" | "large";
export type ReadingLine = "tight" | "normal" | "loose";
export type ReadingWidth = "narrow" | "standard" | "wide";

export interface ReadingSettings {
  font: ReadingFont;
  line: ReadingLine;
  width: ReadingWidth;
}

const STORAGE_KEY = "dimworld.reading.v1";
const DEFAULTS: ReadingSettings = { font: "medium", line: "normal", width: "standard" };
const FONT_VALUES: ReadingFont[] = ["small", "medium", "large"];
const LINE_VALUES: ReadingLine[] = ["tight", "normal", "loose"];
const WIDTH_VALUES: ReadingWidth[] = ["narrow", "standard", "wide"];

let current: ReadingSettings = { ...DEFAULTS };
let bound = false;

function readStored(): ReadingSettings {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { ...DEFAULTS };
    const data = JSON.parse(raw) as Partial<ReadingSettings>;
    return {
      font: FONT_VALUES.includes(data.font as ReadingFont) ? (data.font as ReadingFont) : DEFAULTS.font,
      line: LINE_VALUES.includes(data.line as ReadingLine) ? (data.line as ReadingLine) : DEFAULTS.line,
      width: WIDTH_VALUES.includes(data.width as ReadingWidth) ? (data.width as ReadingWidth) : DEFAULTS.width,
    };
  } catch {
    return { ...DEFAULTS };
  }
}

function save(settings: ReadingSettings): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
  } catch {
    // 无痕模式或存储禁用时仍然允许当前页面临时生效。
  }
}

function applyReading(): void {
  const root = document.documentElement;
  root.dataset.readingFont = current.font;
  root.dataset.readingLine = current.line;
  root.dataset.readingWidth = current.width;
  document.querySelectorAll<HTMLElement>("[data-reading-key]").forEach((button) => {
    const key = button.dataset.readingKey as keyof ReadingSettings;
    const on = key in current && current[key] === button.dataset.readingValue;
    button.classList.toggle("on", on);
    button.setAttribute("aria-pressed", String(on));
  });
}

function closePopover(restoreFocus = false): void {
  const popover = $("#readingPopover");
  const button = $("#readingBtn");
  if (!popover || popover.hidden) return;
  popover.hidden = true;
  button?.setAttribute("aria-expanded", "false");
  if (restoreFocus) button?.focus();
}

function togglePopover(): void {
  const popover = $("#readingPopover");
  const button = $("#readingBtn");
  if (!popover || !button) return;
  const willOpen = popover.hidden;
  popover.hidden = !willOpen;
  button.setAttribute("aria-expanded", String(willOpen));
  if (willOpen) applyReading();
}

function handlePopoverClick(event: MouseEvent): void {
  const target = event.target instanceof Element ? event.target : null;
  if (!target) return;
  const choice = target.closest<HTMLElement>("[data-reading-key]");
  if (choice) {
    const key = choice.dataset.readingKey as keyof ReadingSettings | undefined;
    const value = choice.dataset.readingValue || "";
    if (key === "font" && FONT_VALUES.includes(value as ReadingFont)) current = { ...current, font: value as ReadingFont };
    else if (key === "line" && LINE_VALUES.includes(value as ReadingLine)) current = { ...current, line: value as ReadingLine };
    else if (key === "width" && WIDTH_VALUES.includes(value as ReadingWidth)) current = { ...current, width: value as ReadingWidth };
    else return;
    save(current);
    applyReading();
    return;
  }
  if (target.closest("[data-reading-reset]")) {
    current = { ...DEFAULTS };
    save(current);
    applyReading();
  }
}

export function initReading(): void {
  current = readStored();
  applyReading();
  if (bound) return;
  bound = true;
  const button = $("#readingBtn");
  const popover = $("#readingPopover");
  if (!button || !popover) return;
  button.addEventListener("click", (event) => {
    event.stopPropagation();
    togglePopover();
  });
  popover.addEventListener("click", handlePopoverClick);
  document.addEventListener("click", (event) => {
    if (popover.hidden) return;
    const target = event.target instanceof Node ? event.target : null;
    if (target && (popover.contains(target) || button.contains(target))) return;
    closePopover();
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && !popover.hidden) {
      closePopover(true);
    }
  });
}

export function openReadingSettings(): void {
  const popover = $("#readingPopover");
  if (!popover) return;
  if (popover.hidden) $("#readingBtn")?.click();
}