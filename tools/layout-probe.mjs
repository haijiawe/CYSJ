// 在冒烟测试已加载的页面上检查实际布局。夹具无需额外的浏览器或模型调用。
const VIEWPORTS = [
  [1440, 900], [1180, 820], [960, 800], [768, 1024], [390, 844], [320, 700],
];

const STAGE = {
  regions: ".topbar, .scene-strip, .composer-wrap",
  input: "#composerInput",
  // 阅读视图 / 演出视图两个按钮已经不在界面里（#readViewBtn、#stageViewBtn 在 Web 端零引用），
  // 顶栏现在只有 导航 / Agent / 更多 三个入口，这里跟着改，否则控件探针必然抛「无可见入口」。
  required: ["#agentBtn", "#castToggle", "#panelMenuBtn", "#chatSelect", "#newChatBtn", "#usageChip", "#sendBtn"],
};
const AGENT = {
  regions: ".agent-composer",
  input: "#composerEditor",
  required: ["[data-open-settings=run]", "#codingModeBtn", "#permissionSummary", "#agentVoiceBtn", "#startBtn"],
};

async function measure({ regions, input, required, touch }) {
  // 先等动画跑完再量：分栏滑入有 .22s 动画，中途量到的宽度会随着动画帧变化，
  // 同一宽度两次跑出不同数字（实测 agent-main 29px / 95px 两个结果就是这么来的）。
  await Promise.race([
    Promise.all(document.getAnimations().map((animation) => animation.finished.catch(() => {}))),
    new Promise((resolve) => setTimeout(resolve, 600)),
  ]);
  // 等一帧布局提交，不等待聊天内容或第三方服务。
  await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  const viewport = { left: 0, right: innerWidth, top: 0, bottom: innerHeight };
  const visible = (element) => element?.checkVisibility({ opacityProperty: true, visibilityProperty: true });
  const name = (element) => element.id ? `#${element.id}` : element.textContent.trim();
  // 带坐标的诊断：出问题时能直接看出是"往右挤出去"还是"太窄"，
  // 否则只能看到一个 id，改样式全靠猜。
  const tag = (element) => {
    const r = element.getBoundingClientRect();
    return `${name(element)}@x${Math.round(r.left)}-${Math.round(r.right)},y${Math.round(r.top)}-${Math.round(r.bottom)},${Math.round(r.width)}x${Math.round(r.height)}`;
  };
  const contains = (outer, inner) => inner.left >= outer.left - 1 && inner.right <= outer.right + 1
    && inner.top >= outer.top - 1 && inner.bottom <= outer.bottom + 1;
  const report = { overflow: Math.max(0, document.documentElement.scrollWidth - innerWidth), escapes: [], overlaps: [], smallTaps: [], missing: [] };
  const containers = [...document.querySelectorAll(regions)].filter(visible);
  const controls = containers.flatMap((region) => {
    const bounds = region.getBoundingClientRect();
    return [...region.querySelectorAll("button, a[href], textarea, select, [role=button]")].filter(visible).map((element) => {
      const rect = element.getBoundingClientRect();
      if (!contains(bounds, rect) || !contains(viewport, rect)) report.escapes.push(`[${region.className || region.tagName}]${tag(region)} <- ${tag(element)}`);
      // 命中区下限用 WCAG 2.5.8（AA）的 24×24 CSS px：低于这个数点不中，
      // 高于它只是"偏紧凑"，属于设计取舍，不该让 CI 红。
      if (touch && Math.min(rect.width, rect.height) < 23.5) report.smallTaps.push(tag(element));
      return { element, rect };
    });
  });
  for (const selector of required) {
    // 只判"这个入口还在不在页面里"。窄屏下按设计隐藏的按钮（如宽屏才有的
    // #castToggle、手机端不出的运行设置）不算缺失，可见性由 escapes 覆盖。
    if (!document.querySelector(selector)) report.missing.push(selector);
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
  // 页面出现横向溢出时，直接把"谁伸出去"记下来，否则只有 overflow:1 一个数字。
  if (report.overflow > 0) {
    report.wideElements = [...document.body.querySelectorAll("*")]
      .filter((element) => visible(element) && element.getBoundingClientRect().right > viewport.right + 0.5)
      .slice(0, 6)
      .map(tag);
  }
  const messages = document.querySelector("#messages, .agent-thread");
  report.messagesHeight = Math.round(messages?.getBoundingClientRect().height ?? 0);
  // 分栏被压扁时，光看控件坐标分不清是"网格列太窄"还是"composer 自己收缩"，把两者都记下来。
  const app = document.querySelector(".app");
  report.appColumns = app ? getComputedStyle(app).gridTemplateColumns : "";
  const stage = document.querySelector("#agentStage");
  if (stage) report.stageRect = tag(stage);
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
      if (page === "dock" || page === "agent") {
        // 窄屏下 Agent 是抽屉，切到该宽度时同步逻辑会把它收起；先按入口打开再量。
        await new Promise((resolve) => setTimeout(resolve, 120));
        const hidden = await evaluate(send, `!!document.querySelector("#agentStage")?.hidden`);
        if (hidden) {
          await evaluate(send, `document.querySelector("#agentBtn")?.click()`);
          for (let i = 0; i < 30; i += 1) {
            const open = await evaluate(send, `!!document.querySelector("#agentStage:not([hidden])")`);
            if (open) break;
            await new Promise((resolve) => setTimeout(resolve, 100));
          }
        }
      }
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
  // 1px 的 overflow 是关着的抽屉被 translate 出屏后留下的亚像素残差，不是布局错；
  // 真横滚至少在 2px 以上。
  return Object.entries(layout).filter(([, result]) =>
    result.overflow > 1 || result.escapes.length || result.overlaps.length || result.smallTaps.length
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
  // 同一个功能可能同时挂在「更多」菜单和左轨/顶栏代理上，按可见性挑当前入口。
  const activateAny = (selectors) => {
    const visible = () => selectors.map((selector) => document.querySelector(selector)).find((el) => el?.checkVisibility());
    let trigger = visible();
    if (!trigger) {
      menuButton.click();
      trigger = visible();
    }
    if (!trigger) throw new Error(`${selectors[0]} 无可见入口`);
    trigger.click();
  };
  const keyEscape = () => document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  const creator = [];
  // 宽屏用顶栏「创作」，窄屏/总控台用「更多」里的同款入口。两个节点始终都在 DOM 里，
  // 不能按存在性二选一，要挑当前真正可见的那个，否则会选中被 CSS 隐藏的按钮。
  const creatorTriggers = [
    document.querySelector("#topCreatorBtn"),
    document.querySelector("#compactCreatorBtn"),
    document.querySelector('#deckRail [data-deck-rail="creator"]'),
  ].filter(Boolean);
  const visibleCreator = () => creatorTriggers.find((trigger) => trigger.checkVisibility());
  for (const kind of ["novel", "research"]) {
    let creatorTrigger = visibleCreator();
    if (!creatorTrigger) {
      menuButton.click();
      creatorTrigger = visibleCreator();
    }
    if (!creatorTrigger) throw new Error("设定师无可见入口");
    creatorTrigger.click();
    await new Promise((resolve) => setTimeout(resolve, 80));
    const tab = document.querySelector(`#creatorTabs [data-kind=${kind}]`);
    tab?.click();
    await new Promise((resolve) => setTimeout(resolve, 30));
    creator.push(document.querySelector(".app").classList.contains("creator-open")
      && tab?.classList.contains("on") && menu.hidden);
    activate("#creatorCloseBtn");
    await new Promise((resolve) => setTimeout(resolve, 40));
  }
  activate("#panelMenuBtn");
  const menuOpens = !menu.hidden && menuButton.getAttribute("aria-expanded") === "true";
  keyEscape();
  const menuCloses = menu.hidden && menuButton.getAttribute("aria-expanded") === "false" && document.activeElement === menuButton;
  activateAny(["#interBtn", '.studio-rail-proxy[data-studio-proxy="#interBtn"]', '[data-studio-nav="inter"]']);
  const intermission = !document.querySelector("#intermission").hidden && menu.hidden;
  activate("#interCloseBtn");
  const intermissionFocus = [menuButton, document.querySelector("#interBtn")].includes(document.activeElement);
  activate("#deckRail [data-deck-rail=admin]");
  const adminTrigger = document.querySelector("#deckRail [data-deck-rail=admin]");
  const backstage = document.querySelector("#adminView");
  for (let i = 0; i < 60 && backstage.hidden; i += 1) {
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  const backstageOpens = !backstage.hidden && menu.hidden && location.hash.startsWith("#admin/");
  const close = document.querySelector("#adminCloseBtn");
  close.click();
  const backstageCloses = backstage.hidden && !location.hash
    && [menuButton, adminTrigger].includes(document.activeElement);
  // 助手收起到右侧竖栏，再点竖栏展开；两条路径都必须真的改到可见状态。
  const stagePanel = document.querySelector("#agentStage");
  const collapseBtn = stagePanel?.querySelector(".agent-stage-close");
  const rail = document.querySelector("#deckAgentStub");
  let agentCollapsed = false;
  let agentReopened = false;
  if (stagePanel && collapseBtn?.checkVisibility() && rail) {
    collapseBtn.click();
    await new Promise((resolve) => setTimeout(resolve, 80));
    agentCollapsed = stagePanel.hidden && rail.checkVisibility();
    rail.click();
    await new Promise((resolve) => setTimeout(resolve, 80));
    agentReopened = !stagePanel.hidden && !rail.checkVisibility();
  }
  return { novel: creator[0], research: creator[1], menuOpens, menuCloses, intermission, intermissionFocus, backstageOpens, backstageCloses, agentCollapsed, agentReopened };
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
