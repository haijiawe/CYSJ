// 通过 CDP 打开生产页，写入会话 localStorage，截一张场景条截图。
const fs = require('fs');
const out = process.argv[2] || 'E:/GitHub/CYSJ-source/docs/evidence/20261215-no-time-weather.png';
const base = 'http://127.0.0.1:8014/?v=20261215shot';

async function main() {
  const list = await (await fetch('http://127.0.0.1:9223/json/list')).json();
  const page = list.find((p) => p.type === 'page');
  if (!page) throw new Error('no page target');
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  let id = 0;
  const pending = new Map();
  const events = [];
  ws.onmessage = (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(JSON.stringify(msg.error)));
      else resolve(msg.result);
    } else if (msg.method) {
      events.push(msg.method);
    }
  };
  await new Promise((resolve, reject) => {
    ws.onopen = resolve;
    ws.onerror = reject;
  });
  const call = (method, params = {}) => new Promise((resolve, reject) => {
    const mid = ++id;
    pending.set(mid, { resolve, reject });
    ws.send(JSON.stringify({ id: mid, method, params }));
  });
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

  await call('Page.enable');
  await call('Runtime.enable');
  await call('Emulation.setDeviceMetricsOverride', {
    width: 1440, height: 960, deviceScaleFactor: 1, mobile: false,
  });
  await call('Page.navigate', { url: 'http://127.0.0.1:8014/?v=20261215shot' });
  await sleep(2500);
  const set = await call('Runtime.evaluate', {
    expression: `localStorage.setItem('Dimworld.world','荒古时代'); localStorage.setItem('Dimworld.character','huanggu_lan'); localStorage.setItem('Dimworld.chat.huanggu_lan','notimeweather-20261215005046'); 'seeded'`,
    returnByValue: true,
  });
  console.log('seed:', set.result.value);
  await call('Page.reload', { ignoreCache: true });
  await sleep(6000);
  const text = await call('Runtime.evaluate', {
    expression: `(document.querySelector('.scene-strip')?.innerText || 'NO_STRIP') + '\\n---TITLE---\\n' + (document.querySelector('#chatTitle')?.innerText || '')`,
    returnByValue: true,
  });
  console.log('strip:', JSON.stringify(text.result.value));
  const shot = await call('Page.captureScreenshot', { format: 'png', fromSurface: true });
  fs.writeFileSync(out, Buffer.from(shot.data, 'base64'));
  console.log('saved', out, fs.statSync(out).size);
  ws.close();
}
main().catch((err) => { console.error(err); process.exit(1); });