import { spawn } from "node:child_process";
import fs from "node:fs"; import os from "node:os"; import path from "node:path";
const CHROME = process.env.DIMWORLD_CHROME || "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe";
const PORT = 9400 + Math.floor(Math.random() * 400);
const profile = fs.mkdtempSync(path.join(os.tmpdir(), "dimworld-shot-"));
const chrome = spawn(CHROME, ["--headless=new", "--disable-gpu", "--no-first-run", "--hide-scrollbars", `--remote-debugging-port=${PORT}`, `--user-data-dir=${profile}`, "about:blank"], { stdio: "ignore" });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function getJson(url, method = "GET") { for (let i = 0; i < 40; i++) { try { return await (await fetch(url, { method })).json(); } catch { await sleep(250); } } throw new Error("CDP not ready"); }
async function shot(url, vp, action, file) {
  const target = await getJson(`http://127.0.0.1:${PORT}/json/new?${encodeURIComponent(url)}`, "PUT");
  const ws = new WebSocket(target.webSocketDebuggerUrl); await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
  let id = 0; const pending = new Map(); const listeners = new Map();
  ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.id) { const p = pending.get(m.id); pending.delete(m.id); m.error ? p.reject(new Error(m.error.message)) : p.resolve(m.result); } else { for (const fn of listeners.get(m.method) || []) fn(m.params); } };
  const send = (method, params = {}) => new Promise((resolve, reject) => { const i = ++id; pending.set(i, { resolve, reject }); ws.send(JSON.stringify({ id: i, method, params })); });
  const once = (method) => new Promise((resolve) => { const t = setTimeout(resolve, 15000); const fn = (p) => { clearTimeout(t); listeners.set(method, (listeners.get(method) || []).filter((x) => x !== fn)); resolve(p); }; listeners.set(method, [...(listeners.get(method) || []), fn]); });
  await send("Page.enable"); await send("Runtime.enable"); await send("Emulation.setDeviceMetricsOverride", { width: vp[0], height: vp[1], deviceScaleFactor: 1, mobile: false });
  const loaded = once("Page.loadEventFired"); await send("Page.navigate", { url }); await loaded; await sleep(1100);
  if (action) { await send("Runtime.evaluate", { expression: `(async()=>{${action}})()`, awaitPromise: true }); await sleep(800); }
  const res = await send("Page.captureScreenshot", { format: "png" });
  fs.writeFileSync(path.resolve("target/refactor-shots", file), Buffer.from(res.data, "base64"));
  await fetch(`http://127.0.0.1:${PORT}/json/close/${target.id}`).catch(() => {});
  await sleep(200);
}
try {
  await shot("http://127.0.0.1:8099/", [1440, 900], "", "after-stage-1440.png");
  await shot("http://127.0.0.1:8099/", [1440, 900], "document.getElementById('agentBtn')?.click(); await new Promise(r=>setTimeout(r,1000));", "after-agent-1440.png");
  await shot("http://127.0.0.1:8099/", [1440, 900], "document.querySelector('[data-deck-rail=\"admin\"]')?.click(); await new Promise(r=>setTimeout(r,900));", "after-admin-1440.png");
  await shot("http://127.0.0.1:8099/browser.html", [1200, 800], "", "after-browser-1200.png");
  console.log("shots saved");
} catch (e) { console.error(e); process.exitCode = 1; }
finally { chrome.kill(); await sleep(300); try { fs.rmSync(profile, { recursive: true, force: true }); } catch {} }