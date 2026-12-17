// 关键状态基线探针：禁用态、触控尺寸、可访问名称、标题语义。
// 用法: node refactor/state-probe.mjs http://127.0.0.1:8099 [before|after]
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const BASE = process.argv[2] || "http://127.0.0.1:8099";
const LABEL = process.argv[3] || "before";
const CHROME = process.env.DIMWORLD_CHROME || "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe";
const PORT = 9400 + Math.floor(Math.random() * 400);
const profile = fs.mkdtempSync(path.join(os.tmpdir(), "dimworld-state-"));
const chrome = spawn(CHROME, ["--headless=new", "--disable-gpu", "--no-first-run", `--remote-debugging-port=${PORT}`, `--user-data-dir=${profile}`, "about:blank"], { stdio: "ignore" });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function getJson(url, method = "GET") { for (let i = 0; i < 40; i++) { try { return await (await fetch(url, { method })).json(); } catch { await sleep(250); } } throw new Error("CDP not ready"); }
class CDP {
  constructor(ws) { this.ws = ws; this.id = 0; this.pending = new Map(); this.listeners = new Map(); ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.id) { const p = this.pending.get(m.id); if (p) { this.pending.delete(m.id); m.error ? p.reject(new Error(m.error.message)) : p.resolve(m.result); } } else { for (const fn of this.listeners.get(m.method) || []) fn(m.params); } }; }
  send(method, params = {}) { return new Promise((resolve, reject) => { const id = ++this.id; this.pending.set(id, { resolve, reject }); this.ws.send(JSON.stringify({ id, method, params })); }); }
  once(method, ms = 15000) { return new Promise((resolve, reject) => { const t = setTimeout(() => reject(new Error("timeout " + method)), ms); const fn = (p) => { clearTimeout(t); this.listeners.set(method, (this.listeners.get(method) || []).filter((x) => x !== fn)); resolve(p); }; this.listeners.set(method, [...(this.listeners.get(method) || []), fn]); }); }
}
async function open(url, vp) {
  const target = await getJson(`http://127.0.0.1:${PORT}/json/new?${encodeURIComponent(url)}`, "PUT");
  const ws = new WebSocket(target.webSocketDebuggerUrl); await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
  const cdp = new CDP(ws); await cdp.send("Page.enable"); await cdp.send("Runtime.enable");
  await cdp.send("Emulation.setDeviceMetricsOverride", { width: vp[0], height: vp[1], deviceScaleFactor: 1, mobile: vp[0] <= 520 });
  const loaded = cdp.once("Page.loadEventFired"); await cdp.send("Page.navigate", { url }); await loaded; await sleep(1000);
  const ev = async (expr) => { const r = await cdp.send("Runtime.evaluate", { expression: expr, returnByValue: true, awaitPromise: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text); return r.result.value; };
  return { cdp, ev, close: () => fetch(`http://127.0.0.1:${PORT}/json/close/${target.id}`).catch(() => {}) };
}
const out = {};
try {
  {
    const p = await open(BASE + "/", [1440, 900]);
    out.stage = await p.ev(`(async()=>{
      const send=document.getElementById('sendBtn'); send.disabled=true;
      const r=send.getBoundingClientRect();
      await new Promise((res)=>setTimeout(res,260));
      const cs=getComputedStyle(send);
      return { titleTag: document.getElementById('chatTitle').tagName, titleMargin: getComputedStyle(document.getElementById('chatTitle')).margin,
        sendDisabled:{opacity:cs.opacity,cursor:cs.cursor,transform:cs.transform,boxShadow:cs.boxShadow,rect:[Math.round(r.width),Math.round(r.height)]},
        ghDisabled: (()=>{const el=document.querySelector('.ghost-btn'); el.disabled=true; const c=getComputedStyle(el); return {opacity:c.opacity,cursor:c.cursor};})()
      };
    })()`);
    p.close();
  }
  {
    const p = await open(BASE + "/", [768, 1024]);
    out.tablet = await p.ev(`(()=>{ const el=document.querySelector('.chat-head .deck-max'); const r=el?.getBoundingClientRect(); return r ? {w:Math.round(r.width),h:Math.round(r.height),cls:el.className} : null; })()`);
    p.close();
  }
  {
    const p = await open(BASE + "/", [390, 844]);
    await p.ev(`(async()=>{ document.getElementById('agentBtn')?.click(); await new Promise(r=>setTimeout(r,600)); })()`);
    out.agentMobile = await p.ev(`(()=>{ const b=document.getElementById('settingsBtn'); const cs=getComputedStyle(b); const r=b.getBoundingClientRect(); return {name:(b.getAttribute('aria-label')||b.getAttribute('title')||b.innerText||'').trim(), rect:[Math.round(r.width),Math.round(r.height)], pseudo:getComputedStyle(b,'::before').content}; })()`);
    p.close();
  }
  {
    const p = await open(BASE + "/browser.html", [1440, 900]);
    out.browser = await p.ev(`(async()=>{ const r=(s)=>{const e=document.querySelector(s);const b=e.getBoundingClientRect();return [Math.round(b.width),Math.round(b.height)];}; const b=document.getElementById('browserNewTab'); b.disabled=true; await new Promise(r=>setTimeout(r,220)); const cs=getComputedStyle(b); const st=document.getElementById('browserStatus'); st.classList.add('is-error'); const dot=getComputedStyle(st.querySelector('.dot')).backgroundColor; const addr=document.getElementById('browserAddress'); addr.focus(); await new Promise(r=>setTimeout(r,60)); const acs=getComputedStyle(addr); return { address:r('#browserAddress'), checkbox:r('#browserTypeSubmit'), checkLabel:r('.browser-check'), close:r('#browserCloseChrome'), iconDisabled:{opacity:cs.opacity,cursor:cs.cursor,boxShadow:cs.boxShadow}, errorDot:dot, addressFocus:{outlineWidth:acs.outlineWidth,outlineColor:acs.outlineColor} }; })()`);
    p.close();
  }
  console.log(JSON.stringify({ label: LABEL, ...out }, null, 2));
  fs.writeFileSync(path.resolve(`refactor/state-${LABEL}.json`), JSON.stringify(out, null, 2));
} catch (e) { console.error(e); process.exitCode = 1; }
finally { chrome.kill(); await sleep(300); try { fs.rmSync(profile, { recursive: true, force: true }); } catch {} }