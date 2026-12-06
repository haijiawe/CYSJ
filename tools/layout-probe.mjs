// 在冒烟测试已加载的页面上检查实际布局。夹具无需额外的浏览器或模型调用。
const VIEWPORTS = [
  [1440, 900], [1180, 820], [960, 800], [768, 1024], [390, 844], [320, 700],
];

const STAGE = {
  regions: ".topbar, .scene-strip, .composer-wrap",
  input: "#composerInput",
  required: ["#agentBtn", "#stageViewBtn", "#readViewBtn", "#panelMenuBtn", "#chatSelect", "#newChatBtn", "#usageChip", "#sendBtn"],
};
const AGENT = {
  regions: ".agent-composer",
  input: "#goal",
  required: ["[data-open-settings=run]", "#codingModeBtn", "#permissionSummary", "#agentVoiceBtn", "#startBtn"],
};

async function measure({ regions, input, required, touch }) {
  // 等一帧布局提交，不等待聊天内容或第三方服务。
  await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  const viewport = { left: 0, right: innerWidth, top: 0, bottom: innerHeight };
  const visible = (element) => element?.checkVisibility({ opacityProperty: true, visibilityProperty: true });
  const name = (element) => element.id ? `#${element.id}` : element.textContent.trim();
  const contains = (outer, inner) => inner.left >= outer.left - 1 && inner.right <= outer.right + 1
    && inner.top >= outer.top - 1 && inner.bottom <= outer.bottom + 1;
  const report = { overflow: Math.max(0, document.documentElement.scrollWidth - innerWidth), escapes: [], overlaps: [], smallTaps: [], missing: [] };
  const containers = [...document.querySelectorAll(regions)].filter(visible);
  const controls = containers.flatMap((region) => {
    const bounds = region.getBoundingClientRect();
    return [...region.querySelectorAll("button, a[href], textarea, select, [role=button]")].filter(visible).map((element) => {
      const rect = element.getBoundingClientRect();
      if (!contains(bounds, rect) || !contains(viewport, rect)) report.escapes.push(name(element));
      if (touch && Math.min(rect.width, rect.height) < 39.5) report.smallTaps.push(name(element));
      return { element, rect };
    });
  });
  for (const selector of required) {
    if (!controls.some(({ element }) => element.matches(selector))) report.missing.push(selector);
  }
  for (const [i, { element, rect }] of controls.entries()) {
    for (const other of controls.slice(i + 1)) {
      const width = Math.min(rect.right, other.rect.right) - Math.max(rect.left, other.rect.left);
      const height = Math.min(rect.bottom, other.rect.bottom) - Math.max(rect.top, other.rect.top);
      if (width > 2 && height > 2) report.overlaps.push(`${name(element)} / ${name(other.element)}`);
    }
  }
  const composer = document.querySelector(input);
  report.composerIn = visible(composer) && contains(viewport, composer.getBoundingClientRect());
  const messages = document.querySelector("#messages, .agent-thread");
  report.messagesHeight = Math.round(messages?.getBoundingClientRect().height ?? 0);
  return report;
}

export async function measureLayout(send, evaluate, page) {
  const viewports = page === "dock" ? [[1440, 900], [390, 844]] : VIEWPORTS;
  const results = {};
  await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
  try {
    for (const [width, height] of viewports) {
      const mobile = width <= 390;
      await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile });
      const config = { ...(page === "stage" ? STAGE : AGENT), touch: mobile || page === "dock" };
      results[width] = await evaluate(send, `(${measure})(${JSON.stringify(config)})`);
    }
  } finally {
    await send("Emulation.clearDeviceMetricsOverride");
    await send("Emulation.setEmulatedMedia", { features: [] });
  }
  return results;
}

export function layoutFailures(layout) {
  return Object.entries(layout).filter(([, result]) =>
    result.overflow || result.escapes.length || result.overlaps.length || result.smallTaps.length
      || result.missing.length || !result.composerIn || result.messagesHeight <= 0,
  ).map(([width]) => Number(width));
}

// 只打开和关闭已有入口；发送、持久化和媒体功能由原有冒烟步骤检查。
export async function stageControls() {
  const menu = document.querySelector("#backstageMenu");
  const menuButton = document.querySelector("#panelMenuBtn");
  const activate = (selector) => {
    const trigger = document.querySelector(selector);
    if (!trigger?.checkVisibility()) menuButton.click();
    if (!trigger?.checkVisibility()) throw new Error(`${selector} 无可见入口`);
    trigger.click();
  };
  const keyEscape = () => document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  activate("#readViewBtn");
  const read = document.querySelector(".app").classList.contains("is-read");
  activate("#stageViewBtn");
  const stage = !document.querySelector(".app").classList.contains("is-read");
  const creator = [];
  for (const [button, kind] of [["#novelImportBtn", "novel"], ["#researchBtn", "research"]]) {
    activate(button);
    creator.push(document.querySelector(".app").classList.contains("creator-open")
      && document.querySelector(`#creatorTabs [data-kind=${kind}]`)?.classList.contains("on") && menu.hidden);
    activate("#creatorCloseBtn");
  }
  activate("#panelMenuBtn");
  const menuOpens = !menu.hidden && menuButton.getAttribute("aria-expanded") === "true";
  keyEscape();
  const menuCloses = menu.hidden && menuButton.getAttribute("aria-expanded") === "false" && document.activeElement === menuButton;
  activate("#interBtn");
  const intermission = !document.querySelector("#intermission").hidden && menu.hidden;
  activate("#interCloseBtn");
  const intermissionFocus = [menuButton, document.querySelector("#interBtn")].includes(document.activeElement);
  activate("#backstageBtn");
  const backstage = document.querySelector("#adminView");
  for (let i = 0; i < 60 && backstage.hidden; i += 1) {
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  const backstageOpens = !backstage.hidden && menu.hidden && location.hash.startsWith("#admin/");
  const close = document.querySelector("#adminCloseBtn");
  close.click();
  const backstageCloses = backstage.hidden && !location.hash
    && [menuButton, document.querySelector("#backstageBtn")].includes(document.activeElement);
  return { read, stage, novel: creator[0], research: creator[1], menuOpens, menuCloses, intermission, intermissionFocus, backstageOpens, backstageCloses };
}

export async function agentControls() {
  const summary = document.querySelector("#permissionSummary");
  const menu = document.querySelector("#permissionMenu");
  summary.click();
  await new Promise((resolve) => requestAnimationFrame(resolve));
  const menuOpens = !menu.hidden && summary.getAttribute("aria-expanded") === "true";
  menu.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  const menuCloses = menu.hidden && summary.getAttribute("aria-expanded") === "false" && document.activeElement === summary;
  document.querySelector(".agent-composer [data-open-settings=run]").click();
  const settings = document.querySelector("#settingsDialog").open;
  document.querySelector("#closeSettings").click();
  return { menuOpens, menuCloses, settings };
}
