// 工作台外壳 · 右侧概览检查器的打开、切换与关闭控制。
import { $, $$ } from "./dom.ts";

export const INSPECTOR_TABS = ["scene", "memory", "world", "runtime"] as const;

const EMPTY_COPY: Record<(typeof INSPECTOR_TABS)[number], { title: string; desc: string; action: string }> = {
  scene: {
    title: "还没有场景可以查看",
    desc: "先在左侧选择一个角色并开场，这里会汇总地点、记忆、世界书和上下文占用。",
    action: "让助手生成第一幕",
  },
  memory: {
    title: "还没有记忆可以查看",
    desc: "开场后，这里会显示当前生效的剧情摘要、长期记忆和注入条数。",
    action: "让助手整理记忆",
  },
  world: {
    title: "还没有世界书可以查看",
    desc: "开场后，这里会显示当前世界书、激活条目和世界书预算占用。",
    action: "让助手补全世界书",
  },
  runtime: {
    title: "还没有运行数据",
    desc: "开场后，这里会显示当前模型、上下文占用和每轮调用预算。",
    action: "请助手检查运行",
  },
};

export function createDeckInspector(deps: {
  click: (selector: string) => boolean;
  toggleCast: (force?: boolean) => void;
  focusWhenReady: (selector: string) => void;
}) {
  function setTab(tab: string) {
    const target = INSPECTOR_TABS.includes(tab as (typeof INSPECTOR_TABS)[number])
      ? (tab as (typeof INSPECTOR_TABS)[number])
      : "scene";
    $$<HTMLElement>("#cleanInspTabs [data-clean-tab]").forEach((btn) => {
      const active = btn.dataset.cleanTab === target;
      btn.classList.toggle("on", active);
      btn.setAttribute("aria-selected", String(active));
    });
    $$<HTMLElement>(".clean-inspector .dk-card").forEach((card) => card.classList.toggle("is-active", card.dataset.deckCard === target));
    const copy = EMPTY_COPY[target];
    const title = document.getElementById("cleanInspEmptyTitle");
    const desc = document.getElementById("cleanInspEmptyDesc");
    const action = document.getElementById("cleanInspEmptyPrimary");
    if (title) title.textContent = copy.title;
    if (desc) desc.textContent = copy.desc;
    if (action) action.textContent = copy.action;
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