// 真浏览器冒烟：headless Chrome + CDP，验证前端在真浏览器里能起、能发一轮、
// 刷新后回复还在。零依赖（Node 26 自带 fetch / WebSocket）。
//
//   node tools/browser-smoke.mjs --base http://127.0.0.1:8000
//
// 前提：dimworld-cli 已经在跑，data 里至少有一个角色和一个会话，模型能出字。
// 不负责 seed 数据，也不负责启动服务；只负责「打开页面、点发送、看结果」。
// Chrome 路径可用 --chrome 指定，默认走 Windows 上常见的安装位置。

import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { agentControls, layoutFailures, measureLayout, stageControls } from "./layout-probe.mjs";

const args = process.argv.slice(2);
const argOf = (name, fallback) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 && args[i + 1] ? args[i + 1] : fallback;
};

const BASE = argOf(
  "base",
  process.env.DIMWORLD_UI_BASE || process.env.TROUPE_UI_BASE || "http://127.0.0.1:8000",
).replace(/\/$/, "");
const CHROME =
  argOf("chrome", process.env.DIMWORLD_CHROME || process.env.TROUPE_CHROME) ||
  [
    "C:/Program Files/Google/Chrome/Application/chrome.exe",
    "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
    "/usr/bin/google-chrome",
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  ].find((candidate) => existsSync(candidate));
const CDP_PORT = Number(argOf("port", "0")) || 9400 + Math.floor(Math.random() * 400);
const SHOTS = argOf("shots", "");
const DIGEST = argOf("digest", "");

// 样式契约：只取「由 CSS 决定、与字体渲染无关」的属性，跨机器也能对齐。
// 不比较宽高和滚动尺寸，那些会随系统字体变化。
// 也不比较 line-height：声明成 normal 的元素，它被解析成的 px 取决于本机字体度量，
// Windows 与 CI 的 ubuntu 之间必然不同，会让基线永远差一条；行高由 CSS 侧的声明负责。
const DIGEST_TARGETS = [
  ".app", ".topbar", "#charList", ".char", ".chat", "#messages", ".msg.user", ".msg:not(.user)", ".msg-body",
  "#composerInput", "#sendBtn", "#statusPill", ".right", ".empty-state",
];
const DIGEST_PROPS = [
  // grid-template-columns 会随系统滚动条占位宽度变化（Windows 经典滚动条 vs Linux 覆盖式），
  // 不能作为跨平台视觉基线；布局溢出由 measureLayout 单独校验。
  "background-color", "color", "font-family", "font-size", "font-weight",
  "border-radius", "display", "padding", "gap", "flex-direction",
];

if (!CHROME) {
  console.error("找不到 Chrome/Edge，用 --chrome 指定可执行文件路径");
  process.exit(2);
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const profile = mkdtempSync(join(tmpdir(), "dimworld-smoke-"));
let chrome;

function connect(url) {
  const ws = new WebSocket(url);
  let nextId = 1;
  const pending = new Map();
  const events = [];
  ws.addEventListener("message", (event) => {
    const msg = JSON.parse(event.data);
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      msg.error ? reject(new Error(msg.error.message)) : resolve(msg.result);
    } else if (msg.method) events.push(msg);
  });
  const ready = new Promise((resolve, reject) => {
    ws.addEventListener("open", resolve, { once: true });
    ws.addEventListener("error", () => reject(new Error("WebSocket 连接失败")), { once: true });
  });
  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const id = nextId++;
      pending.set(id, { resolve, reject });
      ws.send(JSON.stringify({ id, method, params }));
    });
  return { ready, send, events };
}

function collectErrors(events) {
  const out = [];
  for (const e of events) {
    if (e.method === "Runtime.exceptionThrown") {
      out.push(`异常: ${e.params.exceptionDetails.exception?.description || e.params.exceptionDetails.text}`);
    }
    if (e.method === "Runtime.consoleAPICalled" && e.params.type === "error") {
      out.push(`console.error: ${e.params.args.map((a) => a.value || a.description || "").join(" ")}`);
    }
    if (e.method === "Log.entryAdded" && e.params.entry.level === "error") {
      const url = String(e.params.entry.url || "");
      if (!url.includes("favicon.ico")) out.push(`log: ${e.params.entry.text}${url ? " @ " + url : ""}`);
    }
  }
  return out;
}

async function evaluate(send, expression) {
  const res = await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true, userGesture: true });
  if (res.exceptionDetails) throw new Error(res.exceptionDetails.exception?.description || res.exceptionDetails.text);
  return res.result.value;
}

async function digestOf(send) {
  return evaluate(
    send,
    `(() => {
      const targets = ${JSON.stringify(DIGEST_TARGETS)};
      const props = ${JSON.stringify(DIGEST_PROPS)};
      const out = {};
      for (const sel of targets) {
        const el = document.querySelector(sel);
        if (!el) { out[sel] = "missing"; continue; }
        const cs = getComputedStyle(el);
        const row = {};
        for (const p of props) row[p] = cs.getPropertyValue(p);
        out[sel] = row;
      }
      return out;
    })()`,
  );
}

function diffDigest(expected, actual) {
  const problems = [];
  for (const sel of Object.keys(expected)) {
    const want = expected[sel];
    const got = actual[sel];
    if (JSON.stringify(want) === JSON.stringify(got)) continue;
    if (typeof want === "string" || typeof got === "string") {
      problems.push(`${sel}: ${JSON.stringify(want)} -> ${JSON.stringify(got)}`);
      continue;
    }
    for (const prop of Object.keys(want)) {
      if (want[prop] !== got?.[prop]) problems.push(`${sel} ${prop}: ${want[prop]} -> ${got?.[prop]}`);
    }
  }
  return problems;
}

async function checkDigest(send, report) {
  if (!DIGEST) return;
  const digest = await digestOf(send);
  if (!existsSync(DIGEST)) {
    mkdirSync(dirname(DIGEST), { recursive: true });
    writeFileSync(DIGEST, `${JSON.stringify(digest, null, 2)}\n`, "utf8");
    report.digest = { file: DIGEST, status: "baseline-created" };
    return;
  }
  const expected = JSON.parse(readFileSync(DIGEST, "utf8"));
  const problems = diffDigest(expected, digest);
  report.digest = { file: DIGEST, status: problems.length ? "diff" : "match", problems: problems.slice(0, 12) };
}

async function checkAgentUi(send, events) {
  const out = { page: null, browserDock: null, browserPage: null, mobile: null, errors: [] };

  await send("Page.navigate", { url: `${BASE}/agent` });
  for (let i = 0; i < 60; i += 1) {
    await sleep(250);
    out.page = await evaluate(
      send,
      `(() => ({
        body: !!document.querySelector("#agentBody"),
        toggle: !!document.querySelector("#agentBrowserToggle"),
        voice: !!document.querySelector("#agentVoiceBtn"),
        voiceLabel: document.querySelector("#agentVoiceLabel")?.textContent || "",
        imageStatus: (document.querySelector("#imageBackendStatus")?.textContent || "").trim(),
        voiceStatus: (document.querySelector("#voiceEngineStatus")?.textContent || "").trim(),
        toolCount: (document.querySelector("#toolCount")?.textContent || "").trim(),
        overflow: document.documentElement.scrollWidth > window.innerWidth + 1,
      }))()`,
    );
    const mediaReady = Boolean(
      out.page.imageStatus && !out.page.imageStatus.startsWith("正在读取")
      && out.page.voiceStatus && !out.page.voiceStatus.startsWith("正在读取"),
    );
    if (out.page.body && out.page.toolCount && out.page.toolCount !== "0" && mediaReady) break;
  }
  out.errors.push(...collectErrors(events));
  events.length = 0;

  await evaluate(send, `document.querySelector("#agentBrowserToggle")?.click()`);
  for (let i = 0; i < 40; i += 1) {
    await sleep(250);
    out.browserDock = await evaluate(
      send,
      `(() => {
        const dock = document.querySelector("#agentBrowserDock");
        const frame = document.querySelector("#agentBrowserFrame");
        const doc = frame?.contentDocument;
        return {
          opened: !!dock && !dock.hidden,
          frameSrc: frame?.getAttribute("src") || "",
          frameLoaded: !!doc?.querySelector("#browserAddress"),
          closed: !!dock?.hidden,
        };
      })()`,
    );
    if (out.browserDock.opened && out.browserDock.frameLoaded) break;
  }
  await evaluate(send, `document.querySelector("#agentBrowserClose")?.click()`);
  for (let i = 0; i < 20; i += 1) {
    await sleep(150);
    const closed = await evaluate(send, `!!document.querySelector("#agentBrowserDock")?.hidden`);
    if (closed) {
      out.browserDock = { ...(out.browserDock || {}), closed: true };
      break;
    }
  }
  out.errors.push(...collectErrors(events));
  events.length = 0;

  // 有 TTS/ASR 的实例才点语音；Linux CI 没有宿主媒体服务时明确标记跳过。
  let settings = null;
  try {
    settings = await (await fetch(`${BASE}/api/settings`)).json();
  } catch (_) {}
  const voiceAvailable = Boolean(settings?.services?.tts && settings?.services?.asr);
  out.voice = { available: voiceAvailable, opened: false, closed: false, label: "", error: "" };
  if (voiceAvailable) {
    await evaluate(send, `document.querySelector("#agentVoiceBtn")?.click()`);
    for (let i = 0; i < 40; i += 1) {
      await sleep(250);
      out.voice = await evaluate(
        send,
        `(() => {
          const button = document.querySelector("#agentVoiceBtn");
          return {
            available: true,
            opened: button?.getAttribute("aria-pressed") === "true",
            closed: false,
            label: document.querySelector("#agentVoiceLabel")?.textContent || "",
            error: button?.disabled ? "语音按钮仍在初始化" : "",
          };
        })()`,
      );
      if (out.voice.opened) break;
    }
    if (out.voice.opened) {
      await evaluate(send, `document.querySelector("#agentVoiceBtn")?.click()`);
      for (let i = 0; i < 20; i += 1) {
        await sleep(150);
        const pressed = await evaluate(send, `document.querySelector("#agentVoiceBtn")?.getAttribute("aria-pressed")`);
        if (pressed !== "true") {
          out.voice.closed = true;
          break;
        }
      }
    }
    out.errors.push(...collectErrors(events));
    events.length = 0;
  }

  await send("Page.navigate", { url: `${BASE}/browser` });
  for (let i = 0; i < 40; i += 1) {
    await sleep(250);
    out.browserPage = await evaluate(
      send,
      `(() => ({
        address: !!document.querySelector("#browserAddress"),
        elements: !!document.querySelector("#browserElements"),
        status: !!document.querySelector("#browserStatus"),
        shot: !!document.querySelector("#browserShot"),
      }))()`,
    );
    if (out.browserPage.address && out.browserPage.elements && out.browserPage.status) break;
  }
  out.errors.push(...collectErrors(events));
  events.length = 0;

  await send("Emulation.setDeviceMetricsOverride", {
    width: 390,
    height: 844,
    deviceScaleFactor: 1,
    mobile: true,
  });
  await send("Page.navigate", { url: `${BASE}/agent` });
  for (let i = 0; i < 40; i += 1) {
    await sleep(250);
    out.mobile = await evaluate(
      send,
      `(() => ({
        body: !!document.querySelector("#agentBody"),
        scrollWidth: document.documentElement.scrollWidth,
        innerWidth: window.innerWidth,
        noOverflow: document.documentElement.scrollWidth <= window.innerWidth + 1,
      }))()`,
    );
    if (out.mobile.body) break;
  }
  await send("Emulation.clearDeviceMetricsOverride");
  out.errors.push(...collectErrors(events));
  events.length = 0;

  out.layout = await measureLayout(send, evaluate, "agent");
  out.layoutInvalidWidths = layoutFailures(out.layout);
  out.behavior = await evaluate(send, `(${agentControls})()`);
  return out;
}

async function checkStageLayout(send, events) {
  await send("Page.navigate", { url: `${BASE}/` });
  for (let i = 0; i < 60; i += 1) {
    const ready = await evaluate(send, `!!document.querySelector("#messages .msg")`).catch(() => false);
    if (ready) break;
    await sleep(250);
  }
  const layout = await measureLayout(send, evaluate, "stage");
  const behavior = await evaluate(send, `(${stageControls})()`);
  await evaluate(send, `document.querySelector("#agentBtn").click()`);
  let opened = false;
  for (let i = 0; i < 60; i += 1) {
    opened = await evaluate(send, `!!document.querySelector("#agentStage:not([hidden]) #goal")`).catch(() => false);
    if (opened) break;
    await sleep(250);
  }
  const dock = opened ? await measureLayout(send, evaluate, "dock") : {};
  await evaluate(send, `document.querySelector("#agentStage .agent-stage-close")?.click()`);
  const closed = await evaluate(send, `document.querySelector("#agentStage").hidden`);
  return {
    layout,
    layoutInvalidWidths: layoutFailures(layout),
    behavior: { ...behavior, dockOpened: opened, dockClosed: closed },
    dock,
    dockInvalidWidths: layoutFailures(dock),
    errors: collectErrors(events),
  };
}

async function shoot(send, name) {
  if (!SHOTS) return null;
  const metrics = await send("Page.getLayoutMetrics");
  await send("Emulation.setDeviceMetricsOverride", {
    width: 1440,
    height: Math.min(Math.ceil(metrics.cssContentSize.height), 4000),
    deviceScaleFactor: 1,
    mobile: false,
  });
  await sleep(120);
  const { data } = await send("Page.captureScreenshot", { format: "png", fromSurface: true });
  const file = join(SHOTS, `${name}.png`);
  writeFileSync(file, Buffer.from(data, "base64"));
  await send("Emulation.clearDeviceMetricsOverride");
  return file;
}

async function main() {
  if (SHOTS) mkdirSync(SHOTS, { recursive: true });
  chrome = spawn(
    CHROME,
    [
      "--headless=new",
      "--disable-gpu",
      "--no-first-run",
      "--no-default-browser-check",
      "--hide-scrollbars",
      "--use-fake-ui-for-media-stream",
      "--use-fake-device-for-media-stream",
      "--window-size=1440,960",
      `--remote-debugging-port=${CDP_PORT}`,
      `--user-data-dir=${profile}`,
      "about:blank",
    ],
    { stdio: "ignore" },
  );

  let target = null;
  for (let i = 0; i < 60 && !target; i += 1) {
    await sleep(250);
    try {
      const list = await (await fetch(`http://127.0.0.1:${CDP_PORT}/json/list`)).json();
      target = list.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
    } catch (_) {}
  }
  if (!target) throw new Error("Chrome 没起来，或者调试端口被占用");

  const { ready, send, events } = connect(target.webSocketDebuggerUrl);
  await ready;
  for (const domain of ["Runtime", "Page", "Log", "Network"]) await send(`${domain}.enable`);

  const report = { base: BASE, boot: null, bootErrors: [], send: null, sendErrors: [], persisted: null, manage: null, manageErrors: [], shots: [] };

  await send("Page.navigate", { url: `${BASE}/` });
  for (let i = 0; i < 60; i += 1) {
    await sleep(250);
    report.boot = await evaluate(
      send,
      `(() => ({
        characters: document.querySelectorAll(".char").length,
        messages: document.querySelectorAll("#messages .msg").length,
        background: document.body ? getComputedStyle(document.body).backgroundColor : "",
        status: document.querySelector("#statusText")?.textContent || "",
      }))()`,
    );
    if (report.boot.characters > 0 && report.boot.messages > 0) break;
  }
  report.bootErrors = collectErrors(events);
  events.length = 0;
  await checkDigest(send, report);
  const bootShot = await shoot(send, "workbench");
  if (bootShot) report.shots.push(bootShot);

  const startMessages = report.boot.messages;
  await evaluate(
    send,
    `(() => {
      const input = document.querySelector("#composerInput");
      if (!input) return false;
      if (input instanceof HTMLTextAreaElement) {
        input.value = "再说一句，就一句。";
      } else {
        input.textContent = "再说一句，就一句。";
      }
      input.dispatchEvent(new Event("input", { bubbles: true }));
      document.querySelector("#sendBtn").click();
      return true;
    })()`,
  );

  let state = { messages: startMessages, status: "", toast: "", last: "" };
  let streamed = false;
  const deadline = Date.now() + 120000;
  while (Date.now() < deadline) {
    await sleep(500);
    state = await evaluate(
      send,
      `(() => {
        const msgs = [...document.querySelectorAll("#messages .msg")];
        return {
          messages: msgs.length,
          status: document.querySelector("#statusText")?.textContent || "",
          toast: document.querySelector("#toast")?.hidden === false ? document.querySelector("#toast").textContent : "",
          last: (msgs[msgs.length - 1]?.textContent || "").replace(/\\s+/g, " ").trim().slice(0, 120),
        };
      })()`,
    );
    if (/生成中/.test(state.status) || /生成中/.test(state.last)) streamed = true;
    if (/失败/.test(state.toast)) break;
    if (!/生成中/.test(state.status) && !/生成中/.test(state.last) && state.messages > startMessages) break;
  }
  report.send = { ...state, streamed };
  report.sendErrors = collectErrors(events);
  events.length = 0;
  const sendShot = await shoot(send, "workbench-after-send");
  if (sendShot) report.shots.push(sendShot);

  await send("Page.navigate", { url: `${BASE}/` });
  report.persisted = { messages: 0, last: "" };
  for (let i = 0; i < 40; i += 1) {
    await sleep(250);
    report.persisted = await evaluate(
      send,
      `(() => {
        const msgs = [...document.querySelectorAll("#messages .msg")];
        return { messages: msgs.length, last: (msgs[msgs.length - 1]?.textContent || "").replace(/\\s+/g, " ").trim().slice(0, 120) };
      })()`,
    );
    if (report.persisted.messages === report.send.messages) break;
  }

  await send("Page.navigate", { url: `${BASE}/backstage` });
  for (let i = 0; i < 40; i += 1) {
    await sleep(250);
    report.manage = await evaluate(
      send,
      `(() => ({
        groups: 0,
        tabs: document.querySelectorAll("#adminView [data-tab]").length,
        background: document.body ? getComputedStyle(document.body).backgroundColor : "",
      }))()`,
    );
    if (report.manage.tabs > 0) break;
  }
  let expectedGroups = 0;
  try {
    const groupList = await (await fetch(`${BASE}/api/groups`)).json();
    expectedGroups = Array.isArray(groupList) ? groupList.length : 0;
  } catch {}
  report.expectedGroups = expectedGroups;

  // 后台群像交互：列表、选中、JSON 编辑、导入导出与保存。
  const groupsUi = {
    groupRows: 0,
    selected: false,
    exportButton: false,
    importButton: false,
    saveButton: false,
    jsonEditor: false,
    saveToast: "",
    errors: [],
  };
  // 后台脚本挂载前，静态 DOM 里就已经有 tab 按钮；直接点可能落在监听器绑定之前。
  // 反复点到 groups 按钮真正变成 active，再等列表加载，避免冷启动时的竞态。
  for (let i = 0; i < 40; i += 1) {
    const activated = await evaluate(
      send,
      `(() => {
        const tab = document.querySelector('#adminView [data-tab="groups"]');
        if (!tab) return false;
        if (!tab.classList.contains("active")) tab.click();
        return tab.classList.contains("active");
      })()`,
    );
    if (activated) break;
    await sleep(100);
  }
  for (let i = 0; i < 40; i += 1) {
    await sleep(250);
    groupsUi.groupRows = await evaluate(send, `document.querySelectorAll("#panel-groups [data-group]").length`);
    if (groupsUi.groupRows > 0) break;
  }
  report.manage.groups = groupsUi.groupRows;
  if (groupsUi.groupRows > 0) {
    await evaluate(send, `document.querySelector("#panel-groups [data-group]").click()`);
    for (let i = 0; i < 40; i += 1) {
      await sleep(250);
      groupsUi.selected = await evaluate(send, `!!document.querySelector('#panel-groups [data-role="group-json"]')`);
      if (groupsUi.selected) break;
    }
  }
  if (groupsUi.selected) {
    groupsUi.exportButton = await evaluate(send, `!!document.querySelector('#panel-groups [data-act="group-export"]')`);
    groupsUi.importButton = await evaluate(send, `!!document.querySelector('#panel-groups [data-act="group-import"]')`);
    groupsUi.saveButton = await evaluate(send, `!!document.querySelector('#panel-groups [data-act="group-save"]')`);
    groupsUi.jsonEditor = await evaluate(
      send,
      `(() => {
        const box = document.querySelector('#panel-groups [data-role="group-json"]');
        if (!box) return false;
        try { return !!JSON.parse(box.value); } catch { return false; }
      })()`,
    );
    // 原样保存，不修改用户数据，只验证保存链路与提示。
    await evaluate(send, `document.querySelector('#panel-groups [data-act="group-save"]').click()`);
    for (let i = 0; i < 40; i += 1) {
      await sleep(250);
      groupsUi.saveToast = await evaluate(
        send,
        `document.querySelector("#toast")?.hidden === false ? document.querySelector("#toast").textContent : ""`,
      );
      if (/群像已保存|失败|错误/.test(groupsUi.saveToast)) break;
    }
  }
  report.manageErrors = collectErrors(events);
  const manageShot = await shoot(send, "backstage");
  if (manageShot) report.shots.push(manageShot);
  groupsUi.errors = collectErrors(events);
  report.groupsUi = groupsUi;
  events.length = 0;

  // Agent 工作台与内置浏览器：页面、工具计数、右侧浏览器分栏、独立浏览器页、窄屏溢出。
  report.agentUi = await checkAgentUi(send, events);
  events.length = 0;
  report.stageUi = await checkStageLayout(send, events);
  console.log(JSON.stringify(report, null, 1));

  const failed =
    report.bootErrors.length ||
    report.sendErrors.length ||
    report.manageErrors.length ||
    !report.boot.characters ||
    !report.boot.messages ||
    report.send.messages <= startMessages ||
    /失败/.test(report.send.toast) ||
    report.persisted.messages !== report.send.messages ||
    !report.expectedGroups ||
    report.manage?.groups !== report.expectedGroups ||
    !report.groupsUi?.selected ||
    !report.groupsUi?.jsonEditor ||
    !report.groupsUi?.exportButton ||
    !report.groupsUi?.importButton ||
    !report.groupsUi?.saveButton ||
    !/群像已保存/.test(report.groupsUi?.saveToast || "") ||
    report.manage?.tabs < 6 ||
    report.digest?.status === "diff" ||
    !report.agentUi?.page?.body ||
    !report.agentUi?.page?.toggle ||
    !report.agentUi?.page?.voice ||
    !report.agentUi?.page?.imageStatus ||
    report.agentUi.page.imageStatus.startsWith("正在读取") ||
    !report.agentUi?.page?.voiceStatus ||
    report.agentUi.page.voiceStatus.startsWith("正在读取") ||
    !report.agentUi?.page?.toolCount ||
    report.agentUi.page.toolCount === "0" ||
    !report.agentUi?.browserDock?.opened ||
    !report.agentUi?.browserDock?.frameLoaded ||
    !String(report.agentUi?.browserDock?.frameSrc || "").includes("/browser") ||
    !report.agentUi?.browserDock?.closed ||
    (report.agentUi?.voice?.available && (!report.agentUi.voice.opened || !report.agentUi.voice.closed)) ||
    !report.agentUi?.browserPage?.address ||
    !report.agentUi?.browserPage?.elements ||
    !report.agentUi?.browserPage?.status ||
    !report.agentUi?.mobile?.noOverflow ||
    report.agentUi.layoutInvalidWidths.length ||
    Object.values(report.agentUi.behavior).some((ok) => !ok) ||
    report.stageUi.errors.length ||
    report.stageUi.layoutInvalidWidths.length ||
    report.stageUi.dockInvalidWidths.length ||
    Object.values(report.stageUi.behavior).some((ok) => !ok);
  if (!report.send.streamed) console.warn("提示：没观察到「生成中」中间态，可能是模型回得太快");
  process.exit(failed ? 1 : 0);
}

try {
  await main();
} catch (err) {
  console.error(`冒烟失败：${err.message}`);
  process.exitCode = 1;
} finally {
  if (chrome) chrome.kill();
  try {
    rmSync(profile, { recursive: true, force: true });
  } catch (_) {}
}
