// 工作台外壳 · 命令面板（渲染、选择与开关）。
import { $, $$ } from "./dom.ts";
import { html } from "./api.ts";

export interface PaletteCommand {
  label: string;
  hint: string;
  group: string;
  run: () => void;
}

export function createDeckPalette(commands: PaletteCommand[]) {
  let open = false;
  let active = 0;
  let returnFocus: HTMLElement | null = null;

  function buttons(): HTMLElement[] {
    return $$<HTMLElement>("#deckPaletteList .deck-palette-item");
  }

  function setActive(index: number, scroll = true) {
    const list = buttons();
    const input = document.getElementById("deckPaletteInput");
    if (!list.length) {
      active = 0;
      input?.removeAttribute("aria-activedescendant");
      return;
    }
    active = ((index % list.length) + list.length) % list.length;
    list.forEach((btn, i) => {
      const on = i === active;
      btn.classList.toggle("is-active", on);
      btn.setAttribute("aria-selected", String(on));
    });
    const current = list[active];
    if (current) {
      if (input) input.setAttribute("aria-activedescendant", current.id);
      if (scroll) current.scrollIntoView({ block: "nearest" });
    }
  }

  function render(filter = "") {
    const list = $("#deckPaletteList");
    if (!list) return;
    const q = filter.trim().toLowerCase();
    const items = commands.filter((c) => !q || `${c.label} ${c.hint} ${c.group}`.toLowerCase().includes(q));
    const count = $("#deckPaletteCount");
    if (count) count.textContent = `${items.length} 项`;
    list.innerHTML = html`${items.length
      ? items.map((c, i) => html`<button type="button" class="deck-palette-item" id="deck-cmd-${i}" role="option" aria-selected="false" data-deck-cmd="${commands.indexOf(c)}"><span class="dpi-ic" aria-hidden="true">⌘</span><span class="dpi-text"><b>${c.label}</b><span>${c.hint}</span></span><span class="dpi-group">${c.group}</span></button>`)
      : html`<div class="deck-palette-empty">没有匹配的命令</div>`}`;
    $$<HTMLElement>(".deck-palette-item", list).forEach((btn, i) => {
      btn.addEventListener("click", () => {
        const command = commands[Number(btn.dataset.deckCmd)];
        close();
        command?.run();
      });
      btn.addEventListener("mouseenter", () => setActive(i, false));
    });
    setActive(0, false);
  }

  function show() {
    const box = $("#deckPalette");
    const input = $<HTMLInputElement>("#deckPaletteInput");
    if (!box || !input) return;
    returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    open = true;
    box.hidden = false;
    input.value = "";
    render();
    input.focus();
  }

  function close() {
    const box = $("#deckPalette");
    if (!box) return;
    const wasOpen = open || !box.hidden;
    open = false;
    box.hidden = true;
    document.getElementById("deckPaletteInput")?.removeAttribute("aria-activedescendant");
    if (!wasOpen) return;
    const restore = returnFocus;
    returnFocus = null;
    if (restore && restore.isConnected) restore.focus({ preventScroll: true });
  }

  return {
    buttons,
    setActive,
    render,
    show,
    close,
    toggle: () => (open ? close() : show()),
    isOpen: () => open,
    activeIndex: () => active,
    activeButton: () => buttons()[active],
  };
}