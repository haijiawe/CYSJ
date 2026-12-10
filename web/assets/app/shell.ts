// 工作台 · 舞台壳：舞台面板菜单、设定师抽屉、幕间入口、窄屏演员表。
import { $ } from "./dom.ts";
import { clearGroupSession } from "./state.ts";
import { closeIntermission, isIntermissionOpen, openIntermission } from "./intermission.ts";
import { closeCreator, isCreatorOpen, openCreator } from "./creator.ts";

function menuOpen() {
  const menu = $("#backstageMenu");
  return !!menu && !menu.hidden;
}

function setMenu(open: boolean) {
  const menu = $("#backstageMenu");
  const button = $("#panelMenuBtn");
  if (!menu) return;
  menu.hidden = !open;
  button?.setAttribute("aria-expanded", String(open));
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
    $("#panelMenuBtn")?.focus({ preventScroll: true });
  }
  panel.classList.toggle("open", open);
  if (!open) clearGroupSession();
  $("#backstageScrim").hidden = !open;
  $("#panelMenuBtn")?.classList.toggle("on", open);
  syncStageDrawers();
  if (open) panel.querySelector(".tab.active")?.focus();
}

function setCast(open: boolean) {
  const cast = $(".stage-nav");
  const wasOpen = !!$(".app")?.classList.contains("cast-open");
  if (!open && wasOpen && cast?.contains(document.activeElement)) {
    $("#castToggle")?.focus({ preventScroll: true });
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
    } else if (isCreatorOpen() && !document.body.classList.contains("agent-stage-open")) {
      closeCreator();
    } else if ($("#backstagePanel")?.classList.contains("open")) {
      setBackstage(false);
    } else if ($(".app")?.classList.contains("cast-open")) {
      setCast(false);
    }
  });

  $("#backstageMenu")?.addEventListener("click", (event: MouseEvent) => {
    if (!(event.target instanceof Element)) return;
    const tabButton = event.target.closest<HTMLElement>("[data-backstage-tab]");
    if (tabButton) {
      const tab = document.querySelector(`.tab[data-tab="${tabButton.dataset.backstageTab}"]`);
      tab?.click();
      setMenu(false);
      return;
    }
    if (event.target.closest("#topSettingsBtn, #topMoreBtn, #novelImportBtn, #researchBtn")) {
      setMenu(false);
    }
  });

  // setTab() 会直接给 .right 加 open；用观察器同步遮罩，避免两处各关各的。
  const panel = $("#backstagePanel");
  if (panel) {
    new MutationObserver(() => {
      const open = panel.classList.contains("open");
      if (!open && panel.contains(document.activeElement)) {
        $("#panelMenuBtn")?.focus({ preventScroll: true });
      }
      const scrim = $("#backstageScrim");
      if (scrim) scrim.hidden = !open;
      $("#panelMenuBtn")?.classList.toggle("on", open);
      syncStageDrawers();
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
