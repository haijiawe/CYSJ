// 复用 tools/layout-probe.mjs 的现有控件交互检查，确认样式改造未破坏焦点与弹层。
import { spawn } from "node:child_process";
import fs from "node:fs"; import os from "node:os"; import path from "node:path";
import { stageControls, agentControls } from "../tools/layout-probe.mjs";

const CHROME = process.env.DIMWORLD_CHROME || "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe";
const PORT = 9400 + Math.floor(Math.random() * 400);
const profile = fs.mkdtempSync(path.join(os.tmpdir(), "dimworld-interact-"));
const chrome = spawn(CHROME, ["--headless=new", "--disable-gpu", "--no-first-run", `--remote-debugging-port=${PORT}`, `--user-data-dir=${profile}`, "about:blank"], { stdio: "ignore" });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function getJson(url, method = "GET") { for (let i = 0; i < 40; i++) { try { return await (await fetch(url, { method })).json(); } catch { await sleep(250); } } throw new Error("CDP not ready"); }
try {
  const target = await getJson(`http://127.0.0.1:${PORT}/json/new?${encodeURIComponent("http://127.0.0.1:8099/")}`, "PUT");
  const ws = new WebSocket(target.webSocketDebuggerUrl); await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
  let id = 0; const pending = new Map(); const listeners = new Map();
  ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.id) { const p = pending.get(m.id); pending.delete(m.id); m.error ? p.reject(new Error(m.error.message)) : p.resolve(m.result); } else { for (const fn of listeners.get(m.method) || []) fn(m.params); } };
  const send = (method, params = {}) => new Promise((resolve, reject) => { const i = ++id; pending.set(i, { resolve, reject }); ws.send(JSON.stringify({ id: i, method, params })); });
  const once = (method) => new Promise((resolve) => { const t = setTimeout(resolve, 15000); const fn = (p) => { clearTimeout(t); listeners.set(method, (listeners.get(method) || []).filter((x) => x !== fn)); resolve(p); }; listeners.set(method, [...(listeners.get(method) || []), fn]); });
  await send("Page.enable"); await send("Runtime.enable"); await send("Emulation.setDeviceMetricsOverride", { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
  const loaded = once("Page.loadEventFired"); await send("Page.navigate", { url: "http://127.0.0.1:8099/" }); await loaded; await sleep(1000);
  const ev = async (expression) => { const r = await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text); return r.result.value; };
  const stage = await ev(`(${stageControls.toString()})()`);
  await ev(`(async()=>{ const b=document.getElementById('agentBtn'); if (!document.getElementById('agentStage')?.hidden) return; b.click(); await new Promise(r=>setTimeout(r,1200)); })()`);
  const agent = await ev(`(${agentControls.toString()})()`);
  console.log(JSON.stringify({ stage, agent }, null, 2));
  fs.writeFileSync(path.resolve("refactor/interaction-after.json"), JSON.stringify({ stage, agent }, null, 2));
  const failed = [...Object.entries(stage), ...Object.entries(agent)].filter(([, v]) => v !== true).map(([k]) => k);
  if (failed.length) { console.error("failed:", failed.join(", ")); process.exitCode = 1; }
  await fetch(`http://127.0.0.1:${PORT}/json/close/${target.id}`).catch(() => {});
} catch (e) { console.error(e); process.exitCode = 1; }
finally { chrome.kill(); await sleep(300); try { fs.rmSync(profile, { recursive: true, force: true }); } catch {} }