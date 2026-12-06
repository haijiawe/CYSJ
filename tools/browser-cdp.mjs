// 极简 Chrome DevTools Protocol 驱动：不依赖 Playwright/Puppeteer。
// Rust Agent 工具通过 stdin 参数调用：node browser-cdp.mjs '<json>'
// 支持 open / snapshot / click / type / screenshot / eval / close。
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";

const input = JSON.parse(process.argv[2] || "{}");
const port = Number(input.port || 9333);
const base = `http://127.0.0.1:${port}`;
const timeoutMs = Math.max(1000, Number(input.timeout_ms || 15000));
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function chromeCandidates() {
  const candidates = [];
  if (process.env.CHROME_PATH) candidates.push(process.env.CHROME_PATH);
  if (process.platform === "win32") {
    candidates.push(
      "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
      "C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe",
      path.join(process.env.LOCALAPPDATA || "", "Google", "Chrome", "Application", "chrome.exe"),
      "C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe",
    );
  } else if (process.platform === "darwin") {
    candidates.push(
      "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
      "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    );
  } else {
    candidates.push("/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser");
  }
  return candidates.filter((candidate) => candidate && existsSync(candidate));
}

async function fetchJson(url, init) {
  const response = await fetch(url, init);
  if (!response.ok) throw new Error(`${url} -> HTTP ${response.status}`);
  return response.json();
}

async function versionInfo() {
  return fetchJson(`${base}/json/version`);
}

async function ensureBrowser() {
  try {
    return await versionInfo();
  } catch {
    const chrome = chromeCandidates()[0];
    if (!chrome) throw new Error("找不到 Chrome/Edge，可设置 CHROME_PATH");
    const profile = input.profile || path.join(os.tmpdir(), "dimworld-browser-profile");
    await mkdir(profile, { recursive: true });
    const child = spawn(
      chrome,
      [
        "--headless=new",
        `--remote-debugging-port=${port}`,
        `--user-data-dir=${profile}`,
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-background-networking",
        "--disable-popup-blocking",
        "about:blank",
      ],
      { detached: true, stdio: "ignore", windowsHide: true },
    );
    child.unref();
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
      await sleep(200);
      try {
        return await versionInfo();
      } catch {
        // Chrome 还在启动。
      }
    }
    throw new Error("Chrome 启动超时，未开放 CDP 端口");
  }
}

async function pageTarget() {
  const targets = await fetchJson(`${base}/json/list`);
  return targets.find((target) => target.type === "page" && target.webSocketDebuggerUrl) || null;
}

async function openTarget(url) {
  const endpoint = `${base}/json/new?${encodeURIComponent(url || "about:blank")}`;
  try {
    return await fetchJson(endpoint, { method: "PUT" });
  } catch {
    return fetchJson(endpoint);
  }
}

class Cdp {
  constructor(ws) {
    this.ws = ws;
    this.seq = 0;
    this.pending = new Map();
    this.events = [];
  }

  static async connect(wsUrl) {
    const socket = new WebSocket(wsUrl);
    await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error("CDP WebSocket 连接超时")), timeoutMs);
      socket.addEventListener("open", () => {
        clearTimeout(timer);
        resolve();
      }, { once: true });
      socket.addEventListener("error", () => {
        clearTimeout(timer);
        reject(new Error("CDP WebSocket 连接失败"));
      }, { once: true });
    });
    const cdp = new Cdp(socket);
    socket.addEventListener("message", (event) => {
      const message = JSON.parse(event.data);
      if (message.id && cdp.pending.has(message.id)) {
        const { resolve, reject, timer } = cdp.pending.get(message.id);
        cdp.pending.delete(message.id);
        clearTimeout(timer);
        if (message.error) reject(new Error(message.error.message || "CDP 调用失败"));
        else resolve(message.result || {});
      } else if (message.method) {
        cdp.events.push(message);
      }
    });
    return cdp;
  }

  send(method, params = {}) {
    const id = ++this.seq;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`CDP ${method} 超时`));
      }, timeoutMs);
      this.pending.set(id, { resolve, reject, timer });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }

  close() {
    try {
      this.ws.close();
    } catch {
      // 已关闭。
    }
  }
}

async function evaluate(cdp, expression) {
  const result = await cdp.send("Runtime.evaluate", {
    expression,
    returnByValue: true,
    awaitPromise: true,
    userGesture: true,
  });
  if (result.exceptionDetails) {
    throw new Error(result.exceptionDetails.text || "页面脚本执行失败");
  }
  return result.result?.value;
}

async function waitReady(cdp) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const state = await evaluate(cdp, "document.readyState");
      if (state === "complete") return;
    } catch {
      // 导航中。
    }
    await sleep(100);
  }
}

const snapshotExpression = `(() => {
  const text = (document.body?.innerText || "").replace(/\\n{3,}/g, "\\n\\n").slice(0, 6000);
  const selectorFor = (el) => {
    if (el.id) return "#" + CSS.escape(el.id);
    const parts = [];
    let node = el;
    while (node && node.nodeType === 1 && parts.length < 5) {
      let part = node.tagName.toLowerCase();
      if (node.getAttribute("name")) {
        part += "[name=" + JSON.stringify(node.getAttribute("name")) + "]";
      } else if (node.parentElement) {
        const siblings = [...node.parentElement.children].filter((child) => child.tagName === node.tagName);
        if (siblings.length > 1) part += ":nth-of-type(" + (siblings.indexOf(node) + 1) + ")";
      }
      parts.unshift(part);
      if (node.id) { parts[0] = "#" + CSS.escape(node.id); break; }
      node = node.parentElement;
    }
    return parts.join(" > ");
  };
  const elements = [...document.querySelectorAll("a,button,input,textarea,select,[role=button],[contenteditable=true]")]
    .filter((el) => {
      const rect = el.getBoundingClientRect();
      return rect.width > 0 && rect.height > 0 && getComputedStyle(el).visibility !== "hidden";
    })
    .slice(0, 120)
    .map((el) => ({
      tag: el.tagName.toLowerCase(),
      selector: selectorFor(el),
      text: (el.innerText || el.value || el.getAttribute("aria-label") || el.placeholder || "").trim().slice(0, 160),
      type: el.getAttribute("type") || "",
      name: el.getAttribute("name") || "",
      href: el.tagName === "A" ? el.href : "",
    }));
  return JSON.stringify({ title: document.title, url: location.href, text, elements });
})()`;

async function main() {
  const action = String(input.action || "snapshot");
  if (action === "close") {
    await ensureBrowser();
    const target = await pageTarget();
    if (!target) return { ok: true, closed: false };
    const cdp = await Cdp.connect(target.webSocketDebuggerUrl);
    await cdp.send("Browser.close").catch(() => {});
    cdp.close();
    return { ok: true, closed: true };
  }

  await ensureBrowser();
  let target = await pageTarget();
  if (!target && input.url) target = await openTarget(input.url);
  if (!target) throw new Error("没有可用的浏览器页面");
  const cdp = await Cdp.connect(target.webSocketDebuggerUrl);
  try {
    await cdp.send("Page.enable");
    await cdp.send("Runtime.enable");
    if (input.url && action !== "eval") {
      await cdp.send("Page.navigate", { url: String(input.url) });
      await waitReady(cdp);
    }
    if (action === "open" || action === "snapshot") {
      await waitReady(cdp);
      const snapshot = JSON.parse(await evaluate(cdp, snapshotExpression));
      return { ok: true, ...snapshot };
    }
    if (action === "click") {
      const selector = String(input.selector || "");
      if (!selector) throw new Error("click 需要 selector");
      const result = await evaluate(cdp, `(() => {
        const el = document.querySelector(${JSON.stringify(selector)});
        if (!el) return { ok: false, error: "元素不存在" };
        el.scrollIntoView({ block: "center" });
        el.click();
        return { ok: true, text: (el.innerText || el.value || "").trim().slice(0, 200) };
      })()`);
      if (!result?.ok) throw new Error(result?.error || "点击失败");
      await sleep(250);
      return { ok: true, ...result, url: await evaluate(cdp, "location.href") };
    }
    if (action === "type") {
      const selector = String(input.selector || "");
      if (!selector) throw new Error("type 需要 selector");
      const text = String(input.text ?? "");
      const submit = Boolean(input.submit);
      const result = await evaluate(cdp, `(() => {
        const el = document.querySelector(${JSON.stringify(selector)});
        if (!el) return { ok: false, error: "元素不存在" };
        el.scrollIntoView({ block: "center" });
        el.focus();
        if (el.isContentEditable) {
          el.textContent = ${JSON.stringify(text)};
          el.dispatchEvent(new InputEvent("input", { bubbles: true, data: ${JSON.stringify(text)} }));
        } else {
          const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
          const setter = Object.getOwnPropertyDescriptor(proto, "value")?.set;
          if (setter) setter.call(el, ${JSON.stringify(text)});
          else el.value = ${JSON.stringify(text)};
          el.dispatchEvent(new Event("input", { bubbles: true }));
          el.dispatchEvent(new Event("change", { bubbles: true }));
        }
        if (${submit}) {
          if (el.form?.requestSubmit) el.form.requestSubmit();
          else el.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
        }
        return { ok: true, value: String(el.value ?? el.textContent ?? "").slice(0, 200) };
      })()`);
      if (!result?.ok) throw new Error(result?.error || "输入失败");
      await sleep(250);
      return { ok: true, ...result, url: await evaluate(cdp, "location.href") };
    }
    if (action === "screenshot") {
      const file = String(input.path || "");
      if (!file) throw new Error("screenshot 需要 path");
      const shot = await cdp.send("Page.captureScreenshot", { format: "png", captureBeyondViewport: false });
      await mkdir(path.dirname(file), { recursive: true });
      await writeFile(file, Buffer.from(shot.data, "base64"));
      return { ok: true, path: file, bytes: Buffer.from(shot.data, "base64").length, url: await evaluate(cdp, "location.href") };
    }
    if (action === "eval") {
      const expression = String(input.expression || "");
      if (!expression) throw new Error("eval 需要 expression");
      const value = await evaluate(cdp, expression);
      return { ok: true, value, url: await evaluate(cdp, "location.href") };
    }
    throw new Error(`未知 action: ${action}`);
  } finally {
    cdp.close();
  }
}

try {
  const result = await main();
  console.log(JSON.stringify(result));
} catch (error) {
  console.log(JSON.stringify({ ok: false, error: error?.message || String(error) }));
  process.exitCode = 1;
}
