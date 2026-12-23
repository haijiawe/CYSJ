import { EVENTS } from "./events.ts";
import { html } from "./html.ts";
import type { HtmlString } from "./html.ts";
// 主题切换：只换 body 上的 theme-* 类，版式和交互仍由 human.css 负责。
// 选择结果存 localStorage；theme-boot.js 会在首屏绘制前先恢复它。

export const THEME_KEY = "dimworld.theme";

export const THEMES = [
  {
    id: "sakura",
    name: "樱花日和",
    note: "少女漫 · 花瓣 · 日轮",
    code: "01",
  },
  {
    id: "sky",
    name: "青空教室",
    note: "放课后 · 云 · 窗格",
    code: "02",
  },
  {
    id: "night",
    name: "星夜放映",
    note: "星海 · 月 · 放映光",
    code: "03",
  },
  {
    id: "paper",
    name: "暖纸剧场",
    note: "舞台 · 幕布 · 脚灯",
    code: "04",
  },
  {
    id: "cyber",
    name: "赛博终端",
    note: "霓虹 · HUD · 扫描线",
    code: "05",
  },
  {
    id: "manga",
    name: "黑白漫画",
    note: "网点 · 分镜 · 对白",
    code: "06",
  },
  {
    id: "ukiyo",
    name: "浮世绘",
    note: "海浪 · 金箔 · 蓝墨",
    code: "07",
  },
] as const;

export type ThemeId = (typeof THEMES)[number]["id"];

const THEME_IDS = THEMES.map((theme) => theme.id);

function isThemeId(value: string | null | undefined): value is ThemeId {
  return Boolean(value) && THEME_IDS.includes(value as ThemeId);
}

function readSavedTheme(): ThemeId | null {
  try {
    const value = localStorage.getItem(THEME_KEY);
    return isThemeId(value) ? value : null;
  } catch {
    return null;
  }
}

function currentTheme(): ThemeId {
  for (const id of THEME_IDS) {
    if (document.body.classList.contains(`theme-${id}`)) return id;
  }
  return "sakura";
}

function menuMarkup(): HtmlString {
  return html`
    <div class="theme-menu" role="menu" aria-label="界面主题" hidden>
      <div class="theme-menu-head"><span>选择场景</span><small>SELECT SCENE</small></div>
      ${THEMES.map(
        (theme) => html`
        <button class="theme-option" type="button" role="menuitemradio"
          aria-checked="false" data-theme-choice="${theme.id}">
          <span class="theme-swatch theme-swatch-${theme.id}" data-code="${theme.code}" aria-hidden="true"></span>
          <span class="theme-copy"><b>${theme.name}</b><small>${theme.note}</small></span>
          <span class="theme-check" aria-hidden="true">✓</span>
        </button>`,
      )}
    </div>`;
}

function applyTheme(id: ThemeId, persist = true): void {
  for (const theme of THEME_IDS) {
    document.body.classList.toggle(`theme-${theme}`, theme === id);
  }
  document.body.dataset.theme = id;
  if (persist) {
    try {
      localStorage.setItem(THEME_KEY, id);
    } catch {
      // 隐私模式禁用存储时，当前页面仍然切换，只是不记忆。
    }
  }
  document.dispatchEvent(new CustomEvent(EVENTS.themechange, { detail: { theme: id } }));
}

function syncPicker(picker: HTMLElement, id: ThemeId): void {
  picker.dataset.current = id;
  const meta = THEMES.find((theme) => theme.id === id);
  const trigger = picker.querySelector<HTMLButtonElement>(".theme-trigger");
  if (trigger) {
    trigger.title = `主题：${meta?.name || "樱花日和"}`;
    trigger.setAttribute("aria-label", `切换界面主题，当前：${meta?.name || "樱花日和"}`);
  }
  picker.querySelectorAll<HTMLElement>("[data-theme-choice]").forEach((option) => {
    const on = option.dataset.themeChoice === id;
    option.classList.toggle("is-on", on);
    option.setAttribute("aria-checked", String(on));
  });
}

export function currentThemeId(): ThemeId {
  return currentTheme();
}

/** 换主题给输入框的 /theme 用：改 body 类、存 localStorage，并把顶栏选择器同步过去。 */
export function setTheme(id: ThemeId): void {
  applyTheme(id);
  const picker = document.querySelector<HTMLElement>(".theme-picker");
  if (picker) syncPicker(picker, id);
}

export function cycleTheme(): ThemeId {
  const index = THEME_IDS.indexOf(currentTheme());
  const next = THEME_IDS[(index + 1) % THEME_IDS.length] ?? "sakura";
  setTheme(next);
  return next;
}

export function initThemePicker(): void {
  if (document.documentElement.classList.contains("browser-embed")) return;
  const actions = document.querySelector<HTMLElement>(".topbar-actions");
  if (!actions || actions.querySelector(".theme-picker")) return;

  const picker = document.createElement("div");
  picker.className = "theme-picker";
  picker.innerHTML = html`
    <button class="tb-btn theme-trigger" type="button"
      aria-haspopup="menu" aria-expanded="false" title="切换界面主题">
      <span class="theme-trigger-mark" aria-hidden="true"></span>
      <span class="theme-trigger-label">主题</span>
    </button>
    ${menuMarkup()}`;
  actions.prepend(picker);

  const trigger = picker.querySelector<HTMLButtonElement>(".theme-trigger");
  const menu = picker.querySelector<HTMLElement>(".theme-menu");
  if (!trigger || !menu) return;

  const setOpen = (open: boolean, focus = false): void => {
    menu.hidden = !open;
    trigger.setAttribute("aria-expanded", String(open));
    if (open && focus) {
      const selected =
        picker.querySelector<HTMLButtonElement>(".theme-option.is-on") ||
        picker.querySelector<HTMLButtonElement>(".theme-option");
      selected?.focus();
    }
  };

  // 首屏以 HTML 的默认主题为准；有保存值时恢复，没有时落到默认樱花。
  applyTheme(readSavedTheme() || currentTheme(), false);
  syncPicker(picker, currentTheme());

  trigger.addEventListener("click", () => setOpen(Boolean(menu.hidden)));
  trigger.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "ArrowDown" || event.key === "Enter" || event.key === " ") {
      if (menu.hidden) {
        event.preventDefault();
        setOpen(true, true);
      }
    }
  });

  menu.addEventListener("click", (event: MouseEvent) => {
    const option = (event.target as HTMLElement).closest<HTMLElement>("[data-theme-choice]");
    const id = option?.dataset.themeChoice;
    if (!isThemeId(id)) return;
    applyTheme(id);
    syncPicker(picker, id);
    setOpen(false);
    trigger.focus();
  });

  menu.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      setOpen(false);
      trigger.focus();
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const options = [...picker.querySelectorAll<HTMLButtonElement>(".theme-option")];
    const index = options.indexOf(document.activeElement as HTMLButtonElement);
    const delta = event.key === "ArrowDown" ? 1 : -1;
    options[(index + delta + options.length) % options.length]?.focus();
  });

  document.addEventListener("click", (event: MouseEvent) => {
    if (!picker.contains(event.target as Node)) setOpen(false);
  });
  document.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Escape" && !menu.hidden) {
      setOpen(false);
      trigger.focus();
    }
  });

  window.addEventListener("storage", (event: StorageEvent) => {
    if (event.key !== THEME_KEY || !isThemeId(event.newValue)) return;
    applyTheme(event.newValue, false);
    syncPicker(picker, event.newValue);
  });
}
