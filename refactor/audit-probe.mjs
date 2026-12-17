// 全前端只读审计探针：布局溢出、触控目标、可访问名称与窄屏状态。
// 用法: node refactor/audit-probe.mjs http://127.0.0.1:8099
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const BASE = process.argv[2] || "http://127.0.0.1:8099";
const CHROME = process.env.DIMWORLD_CHROME || "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe";
const PORT = 9400 + Math.floor(Math.random() * 400);
const profile = fs.mkdtempSync(path.join(os.tmpdir(), "dimworld-audit-"));
const shotsDir = path.resolve("target/refactor-shots");
fs.mkdirSync(shotsDir, { recursive: true });

const chrome = spawn(CHROME, [
  "--headless=new", "--disable-gpu", "--no-first-run", "--no-default-browser-check",
  "--hide-scrollbars", `--remote-debugging-port=${PORT}`, `--user-data-dir=${profile}`, "about:blank",
], { stdio: "ignore" });

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function getJson(url, method = "GET") {
  for (let i = 0; i < 40; i++) {
    try { return await (await fetch(url, { method })).json(); } catch { await sleep(250); }
  }
  throw new Error("CDP not ready");
}

class CDP {
  constructor(ws) { this.ws = ws; this.id = 0; this.pending = new Map(); this.events = []; this.listeners = new Map();
    ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.id) { const p = this.pending.get(m.id); if (p) { this.pending.delete(m.id); m.error ? p.reject(new Error(m.error.message)) : p.resolve(m.result); } } else { this.events.push(m); for (const fn of this.listeners.get(m.method) || []) fn(m.params); } }; }
  send(method, params = {}) { return new Promise((resolve, reject) => { const id = ++this.id; this.pending.set(id, { resolve, reject }); this.ws.send(JSON.stringify({ id, method, params })); }); }
  once(method, ms = 15000) { return new Promise((resolve, reject) => { const t = setTimeout(() => reject(new Error("timeout " + method)), ms); const fn = (p) => { clearTimeout(t); this.listeners.set(method, (this.listeners.get(method) || []).filter((x) => x !== fn)); resolve(p); }; this.listeners.set(method, [...(this.listeners.get(method) || []), fn]); }); }
  close() { try { this.ws.close(); } catch {} }
}
async function connect(wsUrl) { const ws = new WebSocket(wsUrl); await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; }); return new CDP(ws); }

const AUDIT = `(() => {
  const vw = innerWidth, vh = innerHeight;
  const vis = (el) => { const cs = getComputedStyle(el); const r = el.getBoundingClientRect(); return cs.display !== 'none' && cs.visibility !== 'hidden' && Number(cs.opacity) > 0.01 && r.width > 0 && r.height > 0; };
  const inView = (el) => { const r = el.getBoundingClientRect(); return r.bottom > 0 && r.top < vh && r.right > 0 && r.left < vw; };
  const desc = (el) => { const id = el.id ? '#' + el.id : ''; const cls = typeof el.className === 'string' && el.className.trim() ? '.' + el.className.trim().split(/\\s+/).slice(0, 2).join('.') : ''; return el.tagName.toLowerCase() + id + cls; };
  const controls = [...document.querySelectorAll('button,a[href],input:not([type=hidden]),select,textarea,[role=button],[tabindex]:not([tabindex="-1"])')].filter((el) => vis(el) && inView(el) && !el.closest('[hidden]'));
  const small = controls.map((el) => ({ el, r: el.getBoundingClientRect() })).filter(({ el, r }) => {
    if (r.width < 23.5 || r.height < 23.5) {
      if (el.matches('input[type=checkbox],input[type=radio]') && el.closest('label')) {
        const lr = el.closest('label').getBoundingClientRect();
        if (lr.width >= 23.5 && lr.height >= 23.5) return false;
      }
      return true;
    }
    return false;
  }).map(({ el, r }) => ({ sel: desc(el), w: Math.round(r.width), h: Math.round(r.height) }));
  const nameOf = (el) => (el.getAttribute('aria-label') || el.getAttribute('title') || el.innerText || el.getAttribute('placeholder') || '').trim() || (el.querySelector('img[alt]')?.alt || '').trim() || (el.labels && [...el.labels].map((l) => l.innerText.trim()).join(' '));
  const unlabeled = controls.filter((el) => ['BUTTON','A','INPUT','SELECT','TEXTAREA'].includes(el.tagName) && !nameOf(el)).map(desc);
  const imgsNoAlt = [...document.querySelectorAll('img')].filter((el) => vis(el) && !el.hasAttribute('alt')).map(desc);
  const tinyText = [...document.querySelectorAll('body *')].filter((el) => vis(el) && inView(el) && el.children.length === 0 && (el.textContent || '').trim()).filter((el) => parseFloat(getComputedStyle(el).fontSize) < 9 && !el.closest('.brand-mark')).map((el) => desc(el) + ':' + getComputedStyle(el).fontSize + ':' + el.textContent.trim().slice(0, 10) + '@' + (typeof el.parentElement.className === 'string' ? el.parentElement.className.split(/\\s+/).slice(0,2).join('.') : ''));
  const hiddenOff = [...document.querySelectorAll('body *')].filter((el) => vis(el) && el.scrollWidth > el.clientWidth + 2 && getComputedStyle(el).overflowX === 'visible').slice(0, 5).map((el) => desc(el) + ':' + el.scrollWidth + '>' + el.clientWidth);
  const overflowNodes = [...document.querySelectorAll('body *')].filter((el) => { if (!vis(el)) return false; const r = el.getBoundingClientRect(); return r.right > vw + 1.5 && r.left < vw; }).slice(0, 6).map((el) => { const r = el.getBoundingClientRect(); return desc(el) + '@' + Math.round(r.left) + '-' + Math.round(r.right); });
  return { vw, vh, scrollW: document.documentElement.scrollWidth, scrollH: document.documentElement.scrollHeight, bodyTheme: document.body.dataset.theme || '', bodyClass: document.body.className, controls: controls.length, small, unlabeled, imgsNoAlt, tinyText, hiddenOff, overflowNodes, main: [...document.querySelectorAll('main,.app,.browser-main,.agent-shell,.right')].filter(vis).slice(0,4).map((el) => desc(el) + ':' + Math.round(el.getBoundingClientRect().width) + 'x' + Math.round(el.getBoundingClientRect().height)) };
})()`;

const results = [];
async function evalIn(cdp, expr) { const r = await cdp.send("Runtime.evaluate", { expression: expr, returnByValue: true, awaitPromise: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.text); return r.result.value; }
async function openPage(url, viewport, label, action, shotName) {
  const target = await getJson(`http://127.0.0.1:${PORT}/json/new?${encodeURIComponent(url)}`, "PUT");
  const cdp = await connect(target.webSocketDebuggerUrl);
  await cdp.send("Page.enable"); await cdp.send("Runtime.enable");
  await cdp.send("Emulation.setDeviceMetricsOverride", { width: viewport[0], height: viewport[1], deviceScaleFactor: 1, mobile: viewport[0] <= 520 });
  await cdp.send("Emulation.setTouchEmulationEnabled", { enabled: viewport[0] <= 520, maxTouchPoints: viewport[0] <= 520 ? 5 : 1 });
  const loaded = cdp.once("Page.loadEventFired");
  await cdp.send("Page.navigate", { url });
  await loaded; await sleep(1100);
  if (action) { await evalIn(cdp, `(async()=>{${action}})()`); await sleep(700); }
  const audit = await evalIn(cdp, AUDIT);
  results.push({ label, viewport: viewport.join("x"), ...audit });
  if (shotName) {
    const shot = await cdp.send("Page.captureScreenshot", { format: "png" });
    fs.writeFileSync(path.join(shotsDir, shotName + ".png"), Buffer.from(shot.data, "base64"));
  }
  await fetch(`http://127.0.0.1:${PORT}/json/close/${target.id}`).catch(() => {});
  cdp.close();
}

const views = [
  { name: "stage", url: BASE + "/", action: "" },
  { name: "agent", url: BASE + "/", action: `const b=document.getElementById('agentBtn'); if(b) b.click(); else document.querySelector('[data-agent-open]')?.click();` },
  { name: "admin", url: BASE + "/", action: `document.querySelector('[data-deck-rail="admin"]')?.click();` },
  { name: "browser", url: BASE + "/browser.html", action: "" },
];
const viewports = [[1440, 900], [1024, 768], [768, 1024], [390, 844], [320, 700]];
try {
  for (const v of views) {
    for (const vp of viewports) {
      const shot = [390, 320].includes(vp[0]) ? `${v.name}-${vp[0]}` : null;
      await openPage(v.url, vp, v.name, v.action, shot);
    }
  }
  fs.writeFileSync(path.resolve("refactor/audit-probe.json"), JSON.stringify(results, null, 2));
  for (const r of results) {
    const issues = [];
    if (r.scrollW > r.vw + 1) issues.push(`hscroll ${r.scrollW}>${r.vw}`);
    if (r.small.length) issues.push(`smallTap=${r.small.length} [${r.small.slice(0, 4).map((x) => x.sel + ' ' + x.w + 'x' + x.h).join(', ')}]`);
    if (r.unlabeled.length) issues.push(`unlabeled=${r.unlabeled.length} [${r.unlabeled.slice(0, 4).join(', ')}]`);
    if (r.imgsNoAlt.length) issues.push(`imgNoAlt=${r.imgsNoAlt.length}`);
    if (r.overflowNodes.length) issues.push(`overflow=[${r.overflowNodes.join(', ')}]`);
    console.log(`${r.label}@${r.viewport}: ${issues.length ? issues.join(' | ') : 'OK'} | ctrl=${r.controls} tiny=${r.tinyText}`);
  }
} catch (e) { console.error(e); process.exitCode = 1; }
finally { chrome.kill(); await sleep(400); try { fs.rmSync(profile, { recursive: true, force: true }); } catch {} }