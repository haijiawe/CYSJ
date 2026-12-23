// 工作台外壳 · 右侧概览检查器的打开、切换与关闭控制。
import { $, $$ } from "./dom.ts";

export const INSPECTOR_TABS = ["scene", "memory", "world", "runtime"] as const;

export function createDeckInspector(deps: {
  click: (selector: string) => boolean;
  toggleCast: (force?: boolean) => void;
  focusWhenReady: (selector: string) => void;
}) {
  function setTab(tab: string) {
    const target = INSPECTOR_TABS.includes(tab as (typeof INSPECTOR_TABS)[number]) ? tab : "scene";
    $$<HTMLElement>("#cleanInspTabs [data-clean-tab]").forEach((btn) => {
      const active = btn.dataset.cleanTab === target;
      btn.classList.toggle("on", active);
      btn.setAttribute("aria-selected", String(active));
    });
    $$<HTMLElement>(".clean-inspector .dk-card").forEach((card) => card.classList.toggle("is-active", card.dataset.deckCard === target));
  }

  function open(tab = "scene") {
    const app = $("#appRoot");
    if (!app) return;
    if ($("#backstagePanel")?.classList.contains("open")) deps.click("#rightCloseBtn");
    setTab(tab);
    app.classList.add("inspector-open");
    $("#cleanInspector")?.setAttribute("aria-hidden", "false");
    const scrim = $("#cleanInspScrim");
    if (scrim) scrim.hidden = false;
    $("#cleanInspectorBtn")?.classList.add("on");
    $("#cleanInspectorBtn")?.setAttribute("aria-expanded", "true");
    deps.toggleCast(false);
    deps.focusWhenReady($("#cleanInspector")?.classList.contains("is-empty")
      ? "#cleanInspector .clean-insp-empty-actions button"
      : "#cleanInspTabs [data-clean-tab].on");
  }

  function close() {
    const app = $("#appRoot");
    if (!app) return;
    app.classList.remove("inspector-open");
    $("#cleanInspector")?.setAttribute("aria-hidden", "true");
    const scrim = $("#cleanInspScrim");
    if (scrim) scrim.hidden = true;
    $("#cleanInspectorBtn")?.classList.remove("on");
    $("#cleanInspectorBtn")?.setAttribute("aria-expanded", "false");
  }

  function toggle(tab?: string) {
    const app = $("#appRoot");
    if (!app) return;
    if (app.classList.contains("inspector-open") && (!tab || $("#cleanInspTabs [data-clean-tab].on")?.getAttribute("data-clean-tab") === tab)) {
      close();
    } else {
      open(tab || $("#cleanInspTabs [data-clean-tab].on")?.getAttribute("data-clean-tab") || "scene");
    }
  }

  return { setTab, open, close, toggle };
}