// 工作台 · 舞台壳：舞台面板菜单、设定师抽屉、幕间入口、窄屏演员表。
import { $ } from "./dom.ts";
import { clearGroupSession } from "./state.ts";
import { closeIntermission, isIntermissionOpen, openIntermission } from "./intermission.ts";
import { closeCreator, isCreatorOpen, openCreator } from "./creator.ts";

function menuOpen() {
  const menu = $("#backstageMenu");
  return !!menu && !menu.hidden;
}

function menuItems(): HTMLElement[] {
  const menu = $("#backstageMenu");
  if (!menu) return [];
  return [...menu.querySelectorAll<HTMLElement>(".menu-actions button, .menu-actions a")]
    .filter((el) => el.getClientRects().length > 0);
}

function setMenu(open: boolean) {
  const menu = $("#backstageMenu");
  const button = $("#panelMenuBtn");
  if (!menu) return;
  const wasOpen = !menu.hidden;
  menu.hidden = !open;
  button?.setAttribute("aria-expanded", String(open));
  if (!open && wasOpen && menu.contains(document.activeElement)) {
    button?.focus({ preventScroll: true });
  }
}

function setInert(el: HTMLElement | null, inert: boolean) {
  if (!el) return;
  el.inert = inert;
  el.setAttribute("aria-hidden", inert ? "true" : "false");
}

/** 关着的抽屉不应该还能被 Tab 进去；窄屏收起的舞台导航也一样。 */
function syncStageDrawers() {
  const narrow = window.matchMedia("(max-width: 960px)").matches;
  const backstage = $("#backstagePanel");
  const cast = $(".stage-nav");
  setInert(backstage, !!backstage && !backstage.classList.contains("open"));
  setInert(cast, !!cast && narrow && !$(".app")?.classList.contains("cast-open"));
}

function setBackstage(open: boolean) {
  const panel = $("#backstagePanel");
  if (!panel) return;
  const wasOpen = panel.classList.contains("open");
  if (!open && wasOpen && panel.contains(document.activeElement)) {
    (document.querySelector<HTMLElement>('#deckRail [data-deck-rail="settings"]') || $("#panelMenuBtn"))?.focus({ preventScroll: true });
  }
  panel.classList.toggle("open", open);
  if (!open) clearGroupSession();
  $("#backstageScrim").hidden = !open;
  syncStageDrawers();
  if (open) panel.querySelector(".tab.active")?.focus();
}

export function setCast(open: boolean) {
  const cast = $(".stage-nav");
  const wasOpen = !!$(".app")?.classList.contains("cast-open");
  if (!open && wasOpen && cast?.contains(document.activeElement)) {
    const railScene = document.querySelector<HTMLElement>('#deckRail [data-deck-rail="scene"]');
    if (railScene?.getClientRects().length) railScene.focus({ preventScroll: true });
    else $("#castToggle")?.focus({ preventScroll: true });
  }
  $(".app")?.classList.toggle("cast-open", open);
  document.body.classList.toggle("cast-nav-open", open);
  const scrim = $("#castScrim");
  if (scrim) scrim.hidden = !open;
  syncStageDrawers();
  if (open) $("#castCloseBtn")?.focus({ preventScroll: true });
}

function closeCastOnNarrowScreen() {
  if (window.matchMedia("(max-width: 960px)").matches && $(".app")?.classList.contains("cast-open")) {
    setCast(false);
  }
}

/** 进入后台前收起舞台上的浮层，避免关掉后台后又落回幕间/设定师抽屉。 */
export function closeStageOverlays() {
  if (menuOpen()) setMenu(false);
  if (isIntermissionOpen()) closeIntermission();
  if (isCreatorOpen()) closeCreator();
  if ($("#backstagePanel")?.classList.contains("open")) setBackstage(false);
  if ($(".app")?.classList.contains("cast-open")) setCast(false);
}

export function initShell() {
  $("#panelMenuBtn")?.addEventListener("click", (event: MouseEvent) => {
    event.stopPropagation();
    setMenu(!menuOpen());
  });
  $("#panelMenuBtn")?.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    if (!menuOpen()) setMenu(true);
    const items = menuItems();
    const target = event.key === "ArrowDown" ? items[0] : items[items.length - 1];
    target?.focus();
  });
  $("#backstageMenu")?.addEventListener("keydown", (event: KeyboardEvent) => {
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
    const items = menuItems();
    if (!items.length) return;
    const index = items.indexOf(document.activeElement as HTMLElement);
    let next = 0;
    if (event.key === "ArrowDown") next = (index + 1 + items.length) % items.length;
    else if (event.key === "ArrowUp") next = (index - 1 + items.length) % items.length;
    else if (event.key === "End") next = items.length - 1;
    event.preventDefault();
    items[next]?.focus();
  });
  $("#backstageBtn")?.addEventListener("click", () => {
    // 后台链接直接切换；先把舞台面板菜单收起，避免加载期间菜单还挂在舞台上。
    setMenu(false);
  });
  $("#backstageMenu")?.addEventListener("click", (event: MouseEvent) => {
    event.stopPropagation();
  });
  document.addEventListener("click", () => {
    if (menuOpen()) setMenu(false);
  });
  document.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    if (menuOpen()) {
      setMenu(false);
      $("#panelMenuBtn")?.focus();
    } else if (isIntermissionOpen()) {
      closeIntermission();
    } else if (isCreatorOpen()) {
      closeCreator();
    } else if ($("#backstagePanel")?.classList.contains("open")) {
      $("#rightCloseBtn")?.click();
    } else if ($(".app")?.classList.contains("cast-open")) {
      $("#castCloseBtn")?.click();
    }
  });

  $("#backstageMenu")?.addEventListener("click", (event: MouseEvent) => {
    if (!(event.target instanceof Element)) return;
    if (event.target.closest("#topMoreBtn, #interBtn, #compactCreatorBtn, [data-open-capabilities]")) setMenu(false);
  });

  // setTab() 会直接给 .right 加 open；用观察器同步遮罩，避免两处各关各的。
  const panel = $("#backstagePanel");
  if (panel) {
    let panelOpen = panel.classList.contains("open");
    new MutationObserver(() => {
      const open = panel.classList.contains("open");
      if (!open && panelOpen && panel.contains(document.activeElement)) {
        (document.querySelector<HTMLElement>('#deckRail [data-deck-rail="settings"]') || $("#panelMenuBtn"))?.focus({ preventScroll: true });
      }
      const scrim = $("#backstageScrim");
      if (scrim) scrim.hidden = !open;
      syncStageDrawers();
      if (open && !panelOpen) panel.querySelector<HTMLElement>(".tab.active")?.focus({ preventScroll: true });
      panelOpen = open;
    }).observe(panel, { attributes: true, attributeFilter: ["class"] });
  }
  $("#backstageScrim")?.addEventListener("click", () => setBackstage(false));

  $("#creatorCloseBtn")?.addEventListener("click", closeCreator);

  $("#interBtn")?.addEventListener("click", () => {
    setMenu(false);
    if (isIntermissionOpen()) closeIntermission();
    else openIntermission("reel", $("#panelMenuBtn") as HTMLElement | null);
  });

  $("#castToggle")?.addEventListener("click", () => setCast(true));
  $("#castCloseBtn")?.addEventListener("click", () => setCast(false));
  $("#castScrim")?.addEventListener("click", () => setCast(false));
  // 手机抽屉里点完场景/对话/角色就该回到舞台，不要留一层导航挡着聊天。
  $("#sceneList")?.addEventListener("click", (event: MouseEvent) => {
    if ((event.target as Element).closest("[data-scene-id]")) closeCastOnNarrowScreen();
  });
  $("#sceneChatList")?.addEventListener("click", (event: MouseEvent) => {
    if ((event.target as Element).closest("[data-scene-chat]")) closeCastOnNarrowScreen();
  });
  $("#charList")?.addEventListener("click", (event: MouseEvent) => {
    if ((event.target as Element).closest("[data-character-id]")) closeCastOnNarrowScreen();
  });
  $("#worldSelect")?.addEventListener("change", closeCastOnNarrowScreen);
  $("#newSceneBtn")?.addEventListener("click", closeCastOnNarrowScreen);
  $("#worldBookBtn")?.addEventListener("click", closeCastOnNarrowScreen);
  window.addEventListener("resize", () => {
    if (window.innerWidth > 960) setCast(false);
    syncStageDrawers();
  });

  // 评审用演示参数：正式入口不暴露。
  const params = new URLSearchParams(location.search);
  if (params.get("panel") === "1") openCreator();
  if (params.get("inter") === "1") openIntermission(params.get("interTab") || "reel");
  syncStageDrawers();
}
