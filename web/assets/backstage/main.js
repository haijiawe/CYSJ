// 后台：八块资源管理。恢复版只保留这条可运行的实现，旧的分模块面板
// 仍留在目录里作为历史参考，但不再被加载，避免缺失依赖把整个入口拖成 404。
import {
  apiUrl,
  escapeHtml,
  getJSON,
  postJSON,
  putJSON,
  withToken,
  toast,
} from "./core.js";
import { downloadFile } from "../shared.js";

const esc = escapeHtml;

const CSS = `
#adminView .manage-top{
  display:flex;align-items:center;justify-content:space-between;gap:16px;
  padding:12px 22px;border-bottom:1px solid var(--line);
  background:rgba(20,17,14,.92);backdrop-filter:blur(14px);
}
#adminView .manage-brand{display:flex;align-items:center;gap:12px;min-width:0}
#adminView .manage-back{
  width:32px;height:32px;border:1px solid var(--line);border-radius:6px;
  background:rgba(0,0,0,.18);color:var(--muted);font:inherit;font-size:16px;cursor:pointer;
}
#adminView .manage-back:hover{color:var(--ink);border-color:rgba(211,165,102,.5)}
#adminView .manage-kicker{font-size:9px;letter-spacing:.22em;text-transform:uppercase;color:var(--faint)}
#adminView .manage-brand h1{margin:2px 0 0;font-family:var(--serif);font-size:22px;font-weight:500;color:var(--ink)}
#adminView .manage-brand h1 span{color:var(--brass);font-size:13px;margin-left:8px;letter-spacing:.08em}
#adminView .manage-runtime{display:flex;flex-wrap:wrap;gap:6px;justify-content:flex-end}
#adminView .manage-pill{
  padding:4px 8px;border:1px solid var(--line);border-radius:999px;
  font-size:9px;color:var(--faint);white-space:nowrap;
}
#adminView .manage-pill b{color:var(--muted);font-weight:500;margin-left:4px}
#adminView .backstage-shell{display:grid;grid-template-columns:190px minmax(0,1fr);min-height:calc(100vh - 64px)}
#adminView .backstage-nav{
  display:flex;flex-direction:column;gap:14px;padding:18px 12px 16px;
  border-right:1px solid var(--line);background:rgba(13,12,10,.42);
}
#adminView .bs-group{display:flex;flex-direction:column;gap:3px}
#adminView .bs-label{
  display:flex;align-items:baseline;justify-content:space-between;gap:6px;
  padding:0 7px 5px;border-bottom:1px solid rgba(236,227,212,.07);
  font-size:9px;letter-spacing:.18em;text-transform:uppercase;color:var(--faint);
}
#adminView .bs-label span{color:var(--brass);letter-spacing:.14em}
#adminView .bs-label small{font-size:8px;color:var(--faint);letter-spacing:.12em}
#adminView .bs-item{
  display:flex;align-items:center;justify-content:space-between;gap:8px;
  width:100%;padding:8px 9px;border:1px solid transparent;border-radius:6px;
  background:transparent;color:var(--muted);font:inherit;font-size:11.5px;text-align:left;cursor:pointer;
}
#adminView .bs-item:hover{color:var(--ink);background:rgba(211,165,102,.06)}
#adminView .bs-item.active{
  color:var(--ink);border-color:rgba(211,165,102,.32);
  background:linear-gradient(90deg,rgba(211,165,102,.16),rgba(211,165,102,.03));
  box-shadow:inset 2px 0 0 var(--brass);
}
#adminView .bs-item i{font-style:normal;color:var(--faint);font-size:11px}
#adminView .bs-item.active i{color:var(--brass)}
#adminView .bs-foot{margin-top:auto;padding-top:12px;border-top:1px dashed rgba(236,227,212,.12)}
#adminView .bs-back{
  display:block;width:100%;padding:6px 8px;border:0;background:transparent;
  color:var(--brass);font:inherit;font-size:10.5px;text-align:left;cursor:pointer;
}
#adminView .bs-back:hover{color:var(--ink)}
#adminView .bs-foot span{display:block;padding:5px 8px 0;font-size:9px;color:var(--faint)}
#adminView .manage-main{min-width:0;padding:16px}
#adminView .manage-panel[hidden]{display:none!important}

#adminView .bsx{display:grid;grid-template-columns:270px minmax(0,1fr);gap:14px;align-items:start}
#adminView .bsx-list,#adminView .bsx-detail{
  border:1px solid var(--line);border-radius:10px;background:rgba(0,0,0,.14);
}
#adminView .bsx-list{position:sticky;top:80px;overflow:hidden}
#adminView .bsx-head{
  display:flex;align-items:center;justify-content:space-between;gap:10px;
  padding:12px 13px;border-bottom:1px solid var(--line);
}
#adminView .bsx-head .eyebrow{font-size:8px;letter-spacing:.2em;text-transform:uppercase;color:var(--faint)}
#adminView .bsx-head h2{margin:3px 0 0;font-family:var(--serif);font-size:16px;font-weight:500;color:var(--ink)}
#adminView .bsx-count{
  padding:2px 7px;border:1px solid var(--line);border-radius:999px;
  font-size:9px;color:var(--brass);white-space:nowrap;
}
#adminView .bsx-rows{display:flex;flex-direction:column;gap:2px;max-height:calc(100vh - 180px);overflow:auto;padding:6px}
#adminView .bsx-row{
  display:flex;align-items:center;gap:9px;width:100%;padding:8px;
  border:1px solid transparent;border-radius:6px;background:transparent;
  color:var(--muted);font:inherit;text-align:left;cursor:pointer;
}
#adminView .bsx-row:hover{background:rgba(236,227,212,.05);color:var(--ink)}
#adminView .bsx-row.active{border-color:rgba(211,165,102,.3);background:rgba(211,165,102,.09);color:var(--ink)}
#adminView .bsx-avatar{
  display:grid;place-items:center;width:30px;height:30px;flex:0 0 30px;
  border:1px solid rgba(211,165,102,.3);border-radius:7px;
  background:rgba(211,165,102,.08);color:var(--brass);
  font-family:var(--serif);font-size:14px;
}
#adminView .bsx-row-text{min-width:0;display:flex;flex-direction:column;gap:2px}
#adminView .bsx-row-text b{overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-family:var(--serif);font-size:12.5px;font-weight:500;color:inherit}
#adminView .bsx-row-text small{overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-size:9px;color:var(--faint)}
#adminView .bsx-detail{padding:14px;min-height:320px}
#adminView .bsx-detail-head{display:flex;align-items:center;justify-content:space-between;gap:10px;margin-bottom:12px}
#adminView .bsx-detail-head h3{margin:0;font-family:var(--serif);font-size:18px;font-weight:500;color:var(--ink)}
#adminView .bsx-detail-head .sub{display:block;margin-top:3px;font-size:9px;color:var(--faint)}
#adminView .bsx-actions{display:flex;flex-wrap:wrap;gap:6px;justify-content:flex-end}
#adminView .bsx-btn{
  padding:6px 11px;border:1px solid var(--line);border-radius:6px;
  background:rgba(0,0,0,.16);color:var(--muted);font:inherit;font-size:10.5px;cursor:pointer;
}
#adminView .bsx-btn:hover{color:var(--ink);border-color:rgba(211,165,102,.48)}
#adminView .bsx-btn.primary{border-color:rgba(211,165,102,.55);background:rgba(211,165,102,.14);color:#e2c692}
#adminView .bsx-btn.primary:hover{background:rgba(211,165,102,.22);color:#f0d8ac}
#adminView .bsx-btn.danger{border-color:rgba(194,100,69,.35);color:#d5a08e}
#adminView .bsx-btn.danger:hover{background:rgba(194,100,69,.12);color:#efc0b1}
#adminView .bsx-btn:disabled{opacity:.45;cursor:default}
#adminView .bsx-form{display:flex;flex-direction:column;gap:10px}
#adminView .bsx-grid{display:grid;grid-template-columns:1fr 1fr;gap:10px}
#adminView .bsx-field{display:flex;flex-direction:column;gap:4px;min-width:0}
#adminView .bsx-field label{font-size:9px;letter-spacing:.14em;text-transform:uppercase;color:var(--faint)}
#adminView .bsx-field input,#adminView .bsx-field textarea,#adminView .bsx-field select{
  width:100%;box-sizing:border-box;padding:7px 9px;border:1px solid var(--line);border-radius:6px;
  background:rgba(0,0,0,.2);color:var(--ink);font:inherit;font-size:11.5px;line-height:1.55;outline:none;
}
#adminView .bsx-field textarea{resize:vertical;min-height:64px}
#adminView .bsx-field input:focus,#adminView .bsx-field textarea:focus,#adminView .bsx-field select:focus{
  border-color:rgba(211,165,102,.55);background:rgba(211,165,102,.04);
}
#adminView textarea.bsx-json{
  display:block;width:100%;box-sizing:border-box;min-height:320px;padding:9px 10px;
  border:1px solid var(--line);border-radius:7px;background:rgba(0,0,0,.2);color:var(--ink);
  font-family:ui-monospace,SFMono-Regular,Consolas,monospace;font-size:11px;line-height:1.6;
  white-space:pre;resize:vertical;outline:none;
}
#adminView textarea.bsx-json:focus{border-color:rgba(211,165,102,.55);background:rgba(211,165,102,.04)}
#adminView .bsx-note{margin:0 0 10px;padding:8px 10px;border:1px dashed rgba(211,165,102,.24);border-radius:7px;font-size:10px;line-height:1.6;color:var(--faint)}
#adminView .bsx-empty{padding:30px 16px;text-align:center;font-size:11px;color:var(--faint)}
#adminView .bsx-loading{padding:30px 16px;text-align:center;font-size:11px;color:var(--faint)}
#adminView .bsx-error{padding:20px;border:1px solid rgba(194,100,69,.35);border-radius:8px;background:rgba(194,100,69,.07);font-size:11px;line-height:1.7;color:#d5a08e}
#adminView .bsx-cards{display:flex;flex-direction:column;gap:7px}
#adminView .bsx-card{padding:9px 10px;border:1px solid var(--line);border-radius:7px;background:rgba(0,0,0,.12)}
#adminView .bsx-card header{display:flex;align-items:center;justify-content:space-between;gap:8px;margin-bottom:5px}
#adminView .bsx-card header b{font-family:var(--serif);font-size:13px;font-weight:500;color:var(--ink)}
#adminView .bsx-card header span{font-size:9px;color:var(--faint)}
#adminView .bsx-card p{margin:0;font-size:10.5px;line-height:1.6;color:var(--muted);white-space:pre-wrap}
#adminView .bsx-card .meta{display:flex;flex-wrap:wrap;gap:5px;margin-top:6px}
#adminView .bsx-tag{padding:1px 5px;border:1px solid var(--line);border-radius:4px;font-size:8.5px;color:var(--faint)}
#adminView .bsx-ext-grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(280px,1fr));gap:9px}
#adminView .bsx-ext{padding:10px 11px;border:1px solid var(--line);border-radius:8px;background:rgba(0,0,0,.12)}
#adminView .bsx-ext.off{opacity:.6}
#adminView .bsx-ext header{display:flex;align-items:center;justify-content:space-between;gap:8px}
#adminView .bsx-ext header b{font-family:var(--serif);font-size:14px;font-weight:500;color:var(--ink)}
#adminView .bsx-ext p{margin:7px 0 0;font-size:10px;line-height:1.6;color:var(--muted)}
#adminView .bsx-ext code{font-size:9px;color:var(--faint)}
#adminView .bsx-two{display:grid;grid-template-columns:1fr 1fr;gap:12px;align-items:start}
#adminView .bsx-two .bsx-detail{min-height:0}
@media (max-width:1100px){
  #adminView .bsx{grid-template-columns:240px minmax(0,1fr)}
  #adminView .manage-runtime{display:none}
}
@media (max-width:820px){
  #adminView .manage-top{padding:9px 12px}
  #adminView .manage-brand h1{font-size:18px}
  #adminView .backstage-shell{grid-template-columns:1fr}
  #adminView .backstage-nav{
    flex-direction:row;align-items:flex-start;gap:8px;overflow-x:auto;
    padding:7px 10px;border-right:0;border-bottom:1px solid var(--line);
  }
  #adminView .bs-group{flex:0 0 auto;flex-direction:row;align-items:center;gap:3px}
  #adminView .bs-label{display:none}
  #adminView .bs-item{width:auto;white-space:nowrap;padding:6px 9px}
  #adminView .bs-foot{display:none}
  #adminView .manage-main{padding:10px}
  #adminView .bsx{grid-template-columns:1fr}
  #adminView .bsx-list{position:static}
  #adminView .bsx-rows{max-height:210px}
  #adminView .bsx-grid,#adminView .bsx-two{grid-template-columns:1fr}
  #adminView .bsx-detail{padding:11px}
}
`;

function ensureStyles() {
  if (document.getElementById("backstageRuntimeStyle")) return;
  const style = document.createElement("style");
  style.id = "backstageRuntimeStyle";
  style.textContent = CSS;
  document.head.append(style);
}

async function send(method, path, body) {
  const options = { method, headers: {} };
  if (body !== undefined) {
    options.headers["content-type"] = "application/json";
    options.body = JSON.stringify(body);
  }
  const res = await fetch(apiUrl(path), withToken(options));
  if (!res.ok) {
    let message = `${res.status} ${res.statusText}`;
    try {
      const data = await res.json();
      message = data.error || message;
    } catch (_) {}
    throw new Error(message);
  }
  if (res.status === 204) return null;
  return res.json();
}

function shell({ kicker, title, count, rows, detail }) {
  return `
    <div class="bsx">
      <aside class="bsx-list">
        <div class="bsx-head">
          <div><div class="eyebrow">${esc(kicker)}</div><h2>${esc(title)}</h2></div>
          <div class="bsx-count">${esc(count)}</div>
        </div>
        <div class="bsx-rows">${rows}</div>
      </aside>
      <section class="bsx-detail">${detail}</section>
    </div>`;
}

function field(label, name, value, { textarea = false, rows = 3, type = "text", placeholder = "" } = {}) {
  const v = esc(value ?? "");
  const id = `bsx-${name}`;
  if (textarea) {
    return `<div class="bsx-field"><label for="${id}">${esc(label)}</label><textarea id="${id}" name="${esc(name)}" rows="${rows}">${v}</textarea></div>`;
  }
  return `<div class="bsx-field"><label for="${id}">${esc(label)}</label><input id="${id}" name="${esc(name)}" type="${esc(type)}" value="${v}" placeholder="${esc(placeholder)}" autocomplete="off" /></div>`;
}

function formatStamp(value) {
  const ms = Number(value);
  if (!Number.isFinite(ms) || ms <= 0) return "—";
  return new Date(ms).toLocaleString("zh-CN", { hour12: false });
}

/// 用户点按钮时选择一个 JSON 文件；取消返回 null。调用必须发生在
/// 点击手势里，否则浏览器会拦掉 file picker。
function pickJsonFile() {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = "application/json,.json";
    input.hidden = true;
    input.addEventListener("change", () => {
      const file = input.files?.[0] || null;
      input.remove();
      resolve(file);
    });
    input.addEventListener("cancel", () => {
      input.remove();
      resolve(null);
    });
    document.body.appendChild(input);
    input.click();
  });
}

async function readJsonFile(file) {
  const text = await file.text();
  try {
    return JSON.parse(text);
  } catch (err) {
    throw new Error(`JSON 解析失败：${err.message}`);
  }
}

function safeFilename(name, fallback) {
  const base = String(name || "")
    .trim()
    .replace(/[\\/:*?"<>|]+/g, "-")
    .slice(0, 80);
  return `${base || fallback}.json`;
}

function empty(text) {
  return `<div class="bsx-empty">${esc(text)}</div>`;
}

function errorBox(err) {
  return `<div class="bsx-error">读取失败：${esc(err.message || err)}</div>`;
}

function firstChar(name) {
  return Array.from(String(name || "?").trim())[0] || "?";
}

// ── 角色 ────────────────────────────────────────────────────────────
const chars = { list: null, card: null, selected: "" };

function characterForm(card) {
  const isNew = !card.id;
  return `
    <form class="bsx-form" data-form="character" autocomplete="off">
      <div class="bsx-detail-head">
        <div><h3>${esc(isNew ? "新角色" : card.name || "未命名")}</h3><span class="sub">${esc(isNew ? "保存后写入角色库" : `ID · ${card.id}`)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="char-new">新建</button>
          ${isNew ? "" : `<button class="bsx-btn danger" type="button" data-act="char-delete">删除</button>`}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-grid">
        ${field("名称", "name", card.name)}
        ${field("创作者", "creator", card.creator)}
        ${field("标签（逗号分隔）", "tags", (card.tags || []).join(", "))}
        ${field("版本", "character_version", card.character_version)}
      </div>
      ${field("描述", "description", card.description, { textarea: true, rows: 4 })}
      ${field("人格", "personality", card.personality, { textarea: true, rows: 3 })}
      ${field("场景", "scenario", card.scenario, { textarea: true, rows: 3 })}
      ${field("开场白", "first_mes", card.first_mes, { textarea: true, rows: 3 })}
      ${field("对话示例", "mes_example", card.mes_example, { textarea: true, rows: 4 })}
      ${field("作者注", "creator_notes", card.creator_notes, { textarea: true, rows: 3 })}
      ${field("系统提示", "system_prompt", card.system_prompt, { textarea: true, rows: 3 })}
      ${field("后置指令", "post_history_instructions", card.post_history_instructions, { textarea: true, rows: 3 })}
    </form>`;
}

function renderCharacters(panel) {
  const list = chars.list || [];
  const rows = list.length
    ? list.map((item) => `
      <button class="bsx-row ${item.id === chars.selected ? "active" : ""}" type="button" data-char="${esc(item.id)}">
        <span class="bsx-avatar">${esc(firstChar(item.name))}</span>
        <span class="bsx-row-text"><b>${esc(item.name || item.id)}</b><small>${esc((item.tags || []).slice(0, 3).join(" · ") || item.id)}</small></span>
      </button>`).join("")
    : empty("还没有角色");
  const detail = chars.card
    ? characterForm(chars.card)
    : `<div class="bsx-detail-head"><div><h3>角色库</h3><span class="sub">选择左侧角色，或新建一张卡</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="char-new">新建角色</button></div></div>`;
  panel.innerHTML = shell({
    kicker: "Cast",
    title: "角色库",
    count: `${list.length} 张`,
    rows,
    detail,
  });
}

async function loadCharacters(panel) {
  panel.innerHTML = `<div class="bsx-loading">读取角色库…</div>`;
  chars.list = await getJSON("api/characters");
  if (chars.card && !chars.list.some((item) => item.id === chars.card.id)) chars.card = null;
  if (!chars.card && chars.list.length) {
    chars.selected = chars.list[0].id;
    chars.card = await getJSON(`api/characters/${encodeURIComponent(chars.selected)}`);
  }
  renderCharacters(panel);
}

function bindCharacters(panel) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event) => {
    const row = event.target.closest("[data-char]");
    if (row && panel.contains(row)) {
      try {
        chars.selected = row.dataset.char;
        chars.card = await getJSON(`api/characters/${encodeURIComponent(chars.selected)}`);
        renderCharacters(panel);
      } catch (err) {
        toast(err.message, true);
      }
      return;
    }
    const act = event.target.closest("[data-act]")?.dataset.act;
    if (act === "char-new") {
      chars.selected = "";
      chars.card = { name: "新角色", tags: [] };
      renderCharacters(panel);
      panel.querySelector('input[name="name"]')?.focus();
    }
    if (act === "char-delete" && chars.card?.id) {
      if (!confirm(`删除角色「${chars.card.name || chars.card.id}」？聊天记录会保留。`)) return;
      try {
        await send("DELETE", `api/characters/${encodeURIComponent(chars.card.id)}`);
        chars.card = null;
        chars.selected = "";
        await loadCharacters(panel);
        toast("角色已删除");
      } catch (err) {
        toast(err.message, true);
      }
    }
  });
  panel.addEventListener("submit", async (event) => {
    if (event.target.dataset.form !== "character") return;
    event.preventDefault();
    const form = event.target;
    const data = new FormData(form);
    const card = { ...chars.card };
    for (const key of ["name", "creator", "character_version", "description", "personality", "scenario", "first_mes", "mes_example", "creator_notes", "system_prompt", "post_history_instructions"]) {
      card[key] = String(data.get(key) ?? "");
    }
    card.tags = String(data.get("tags") || "").split(",").map((v) => v.trim()).filter(Boolean);
    try {
      const saved = card.id
        ? await putJSON(`api/characters/${encodeURIComponent(card.id)}`, card)
        : await postJSON("api/characters", card);
      chars.card = saved;
      chars.selected = saved.id;
      await loadCharacters(panel);
      toast("角色已保存");
    } catch (err) {
      toast(err.message, true);
    }
  });
}

// ── 世界书 ──────────────────────────────────────────────────────────
const worlds = { list: null, name: "", book: null };

function renderWorlds(panel) {
  const list = worlds.list || [];
  const rows = list.length
    ? list.map((item) => `
      <button class="bsx-row ${item.name === worlds.name ? "active" : ""}" type="button" data-world="${esc(item.name)}">
        <span class="bsx-avatar">${esc(firstChar(item.name))}</span>
        <span class="bsx-row-text"><b>${esc(item.name)}</b><small>${esc(String(item.entries ?? 0))} 条设定</small></span>
      </button>`).join("")
    : empty("还没有世界书");
  const detail = worlds.book
    ? `
      <div class="bsx-detail-head">
        <div><h3>${esc(worlds.name)}</h3><span class="sub">JSON · 保存时按 entries 对象写入</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="world-new">新建</button>
          <button class="bsx-btn" type="button" data-act="world-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="world-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="world-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="world-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">键名是条目 UID，值是世界书条目。可以直接改 JSON；保存前会校验对象结构。</p>
      <textarea class="bsx-json" id="bsx-world-json" name="world-json" aria-label="世界书 entries JSON" data-role="world-json" spellcheck="false">${esc(JSON.stringify(worlds.book.entries || {}, null, 2))}</textarea>`
    : `<div class="bsx-detail-head"><div><h3>世界书</h3><span class="sub">选择左侧世界书，或新建一本</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button></div></div>`;
  panel.innerHTML = shell({ kicker: "World", title: "世界书", count: `${list.length} 本`, rows, detail });
}

async function loadWorlds(panel) {
  panel.innerHTML = `<div class="bsx-loading">读取世界书…</div>`;
  worlds.list = await getJSON("api/worlds");
  if (worlds.name && !worlds.list.some((item) => item.name === worlds.name)) worlds.book = null;
  if (!worlds.book && worlds.list.length) {
    worlds.name = worlds.list[0].name;
    worlds.book = await getJSON(`api/worlds/${encodeURIComponent(worlds.name)}`);
  }
  renderWorlds(panel);
}

function bindWorlds(panel) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event) => {
    const row = event.target.closest("[data-world]");
    if (row && panel.contains(row)) {
      try {
        worlds.name = row.dataset.world;
        worlds.book = await getJSON(`api/worlds/${encodeURIComponent(worlds.name)}`);
        renderWorlds(panel);
      } catch (err) {
        toast(err.message, true);
      }
      return;
    }
    const act = event.target.closest("[data-act]")?.dataset.act;
    if (act === "world-import") {
      try {
        const file = await pickJsonFile();
        if (!file) return;
        const raw = await readJsonFile(file);
        const entries = raw && typeof raw === "object" && !Array.isArray(raw) ? (raw.entries ?? raw) : null;
        if (!entries || typeof entries !== "object" || Array.isArray(entries)) {
          throw new Error("世界书 JSON 必须是 { entries: {...} } 或条目对象");
        }
        const fallbackName = file.name.replace(/\.json$/i, "");
        const name = String(raw.name || fallbackName || "导入世界书").trim();
        if (worlds.list?.some((item) => item.name === name) && !confirm(`世界书「${name}」已存在，覆盖？`)) {
          return;
        }
        await postJSON(`api/worlds/${encodeURIComponent(name)}`, { entries });
        worlds.name = name;
        worlds.book = { entries };
        await loadWorlds(panel);
        toast(`世界书「${name}」已导入 ${Object.keys(entries).length} 条`);
      } catch (err) {
        toast(`导入世界书失败：${err.message}`, true);
      }
    }
    if (act === "world-export" && worlds.name) {
      try {
        await downloadFile(
          `api/worlds/${encodeURIComponent(worlds.name)}/export`,
          safeFilename(worlds.name, "world"),
        );
      } catch (err) {
        toast(`导出世界书失败：${err.message}`, true);
      }
    }
    if (act === "world-new") {
      const name = prompt("世界书名称");
      if (!name || !name.trim()) return;
      try {
        const saved = await postJSON(`api/worlds/${encodeURIComponent(name.trim())}`, { entries: {} });
        worlds.name = saved.name || name.trim();
        worlds.book = { entries: {} };
        await loadWorlds(panel);
        toast("世界书已创建");
      } catch (err) {
        toast(err.message, true);
      }
    }
    if (act === "world-save" && worlds.name) {
      try {
        const raw = panel.querySelector('[data-role="world-json"]')?.value || "{}";
        const entries = JSON.parse(raw);
        if (!entries || typeof entries !== "object" || Array.isArray(entries)) throw new Error("entries 必须是对象");
        await putJSON(`api/worlds/${encodeURIComponent(worlds.name)}`, { entries });
        worlds.book = { entries };
        await loadWorlds(panel);
        toast("世界书已保存");
      } catch (err) {
        toast(err.message, true);
      }
    }
    if (act === "world-delete" && worlds.name) {
      if (!confirm(`删除世界书「${worlds.name}」？`)) return;
      try {
        await send("DELETE", `api/worlds/${encodeURIComponent(worlds.name)}`);
        worlds.name = "";
        worlds.book = null;
        await loadWorlds(panel);
        toast("世界书已删除");
      } catch (err) {
        toast(err.message, true);
      }
    }
  });
}

// ── 记忆 ────────────────────────────────────────────────────────────
const memory = { scopes: [], scope: null, records: [], record: null, isNew: false };

function memoryQuery(scope) {
  const params = new URLSearchParams();
  params.set("scope_type", scope.type);
  for (const key of ["character_id", "chat_id", "group_id", "world_id"]) {
    if (scope[key]) params.set(key, scope[key]);
  }
  return params.toString();
}

function memoryScopeLabel(item) {
  return item.label || item.scope?.type || "记忆";
}

function renderMemory(panel) {
  const scopes = memory.scopes || [];
  const scopeRows = scopes.length
    ? scopes.map((item) => `
      <button class="bsx-row ${memory.scope && JSON.stringify(item.scope) === JSON.stringify(memory.scope) ? "active" : ""}" type="button" data-mem-scope="${esc(JSON.stringify(item.scope))}">
        <span class="bsx-avatar">${esc(firstChar(memoryScopeLabel(item)))}</span>
        <span class="bsx-row-text"><b>${esc(memoryScopeLabel(item))}</b><small>${esc(item.owner || "")} · ${esc(String(item.count ?? 0))} 条</small></span>
      </button>`).join("")
    : empty("暂无记忆作用域");
  const records = memory.records || [];
  const recordCards = records.length
    ? records.map((item) => `
      <button class="bsx-card" type="button" data-mem-record="${esc(item.id)}" style="text-align:left;width:100%;cursor:pointer">
        <header><b>${esc(item.kind || "fact")}</b><span>${esc(String(item.importance ?? 0))} 重要度</span></header>
        <p>${esc(item.text || "")}</p>
        <div class="meta">${(item.tags || []).map((tag) => `<span class="bsx-tag">${esc(tag)}</span>`).join("")}</div>
      </button>`).join("")
    : empty("这个作用域还没有记忆");
  const form = memory.record
    ? memoryForm(memory.record, memory.isNew)
    : `<p class="bsx-note">选择一条记忆进行编辑，或新增一条。</p>`;
  const detail = `
    <div class="bsx-detail-head">
      <div><h3>${esc(memory.scope ? memoryScopeLabel(scopes.find((s) => JSON.stringify(s.scope) === JSON.stringify(memory.scope)) || { scope: memory.scope }) : "记忆")}</h3><span class="sub">按作用域隔离 · 保存后立即入库</span></div>
      <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="mem-new">新增记忆</button></div>
    </div>
    <div class="bsx-cards">${recordCards}</div>
    ${form}`;
  panel.innerHTML = shell({ kicker: "Memory", title: "记忆", count: `${records.length} 条`, rows: scopeRows, detail });
}

function memoryForm(record, isNew) {
  const kinds = ["fact", "event", "relationship", "promise", "preference", "secret", "world_state", "summary"];
  return `
    <form class="bsx-form" data-form="memory" autocomplete="off" style="margin-top:12px;padding-top:12px;border-top:1px dashed var(--line)">
      <div class="bsx-detail-head">
        <div><h3>${esc(isNew ? "新增记忆" : "编辑记忆")}</h3><span class="sub">${esc(record.id || "尚未保存")}</span></div>
        <div class="bsx-actions">
          ${isNew ? "" : `<button class="bsx-btn danger" type="button" data-act="mem-delete">删除</button>`}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-grid">
        <div class="bsx-field"><label for="bsx-memory-kind">类型</label><select id="bsx-memory-kind" name="kind">${kinds.map((kind) => `<option value="${kind}" ${record.kind === kind ? "selected" : ""}>${kind}</option>`).join("")}</select></div>
        ${field("主体", "subject", record.subject || "")}
        ${field("重要度 0-100", "importance", record.importance ?? 50, { type: "number" })}
        ${field("可信度 0-1", "confidence", record.confidence ?? 0.8, { type: "number" })}
        ${field("故事内时间", "in_world_time", record.in_world_time || "", { placeholder: "第 3 天傍晚" })}
        <div class="bsx-field"><label for="bsx-memory-visibility">可见性</label><select id="bsx-memory-visibility" name="visibility"><option value="shared" ${record.visibility !== "private" ? "selected" : ""}>shared</option><option value="private" ${record.visibility === "private" ? "selected" : ""}>private</option></select></div>
      </div>
      ${field("正文", "text", record.text || "", { textarea: true, rows: 5 })}
      ${field("标签（逗号分隔）", "tags", (record.tags || []).join(", "))}
      ${field("覆盖的旧记忆 id（逗号分隔）", "supersedes", (record.supersedes || []).join(", "))}
      ${field("来源 source（JSON，可修正）", "source", JSON.stringify(record.source || {}, null, 2), { textarea: true, rows: 4 })}
      <p class="bsx-note">现实时钟 created_at ${esc(formatStamp(record.created_at_ms))} · updated_at ${esc(formatStamp(record.updated_at_ms))}。source 记录抽取来源，supersedes 用于人工合并。</p>
    </form>`;
}

async function loadMemory(panel) {
  panel.innerHTML = `<div class="bsx-loading">读取记忆库…</div>`;
  const overview = await getJSON("api/memory/overview?all=true");
  memory.scopes = overview.scopes || [];
  if (!memory.scope && memory.scopes.length) memory.scope = memory.scopes[0].scope;
  if (!memory.scope) {
    memory.records = [];
    renderMemory(panel);
    return;
  }
  const data = await getJSON(`api/memory?${memoryQuery(memory.scope)}`);
  memory.records = data.records || [];
  renderMemory(panel);
}

function bindMemory(panel) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event) => {
    const scopeButton = event.target.closest("[data-mem-scope]");
    if (scopeButton && panel.contains(scopeButton)) {
      try {
        memory.scope = JSON.parse(scopeButton.dataset.memScope);
        memory.record = null;
        memory.isNew = false;
        await loadMemory(panel);
      } catch (err) {
        toast(err.message, true);
      }
      return;
    }
    const recordButton = event.target.closest("[data-mem-record]");
    if (recordButton && panel.contains(recordButton)) {
      memory.record = memory.records.find((item) => item.id === recordButton.dataset.memRecord) || null;
      memory.isNew = false;
      renderMemory(panel);
      return;
    }
    const act = event.target.closest("[data-act]")?.dataset.act;
    if (act === "mem-new") {
      memory.record = { id: "", scope: memory.scope, kind: "fact", text: "", importance: 50, confidence: 0.8, visibility: "shared", tags: [] };
      memory.isNew = true;
      renderMemory(panel);
    }
    if (act === "mem-delete" && memory.record?.id) {
      if (!confirm("删除这条记忆？")) return;
      try {
        await send("DELETE", "api/memory", { scope: memory.scope, id: memory.record.id });
        memory.record = null;
        await loadMemory(panel);
        toast("记忆已删除");
      } catch (err) {
        toast(err.message, true);
      }
    }
  });
  panel.addEventListener("submit", async (event) => {
    if (event.target.dataset.form !== "memory") return;
    event.preventDefault();
    const data = new FormData(event.target);
    let source;
    try {
      source = JSON.parse(String(data.get("source") || "{}"));
    } catch (err) {
      toast(`来源 source 不是合法 JSON：${err.message}`, true);
      return;
    }
    if (!source || typeof source !== "object" || Array.isArray(source)) {
      toast("来源 source 必须是 JSON 对象", true);
      return;
    }
    const confidence = Number(data.get("confidence") ?? 0.8);
    const importance = Number(data.get("importance") ?? 50);
    const record = {
      ...memory.record,
      scope: memory.scope,
      kind: String(data.get("kind") || "fact"),
      subject: String(data.get("subject") || "").trim() || null,
      text: String(data.get("text") || "").trim(),
      importance: Math.max(0, Math.min(100, Number.isFinite(importance) ? importance : 50)),
      confidence: Math.max(0, Math.min(1, Number.isFinite(confidence) ? confidence : 0.8)),
      visibility: String(data.get("visibility") || "shared"),
      tags: String(data.get("tags") || "").split(",").map((v) => v.trim()).filter(Boolean),
      supersedes: String(data.get("supersedes") || "").split(",").map((v) => v.trim()).filter(Boolean),
      in_world_time: String(data.get("in_world_time") || "").trim() || null,
      source,
    };
    try {
      const saved = record.id
        ? await putJSON(`api/memory/${encodeURIComponent(record.id)}`, record)
        : await postJSON("api/memory", record);
      memory.record = saved.record || saved;
      memory.isNew = false;
      await loadMemory(panel);
      toast("记忆已保存");
    } catch (err) {
      toast(err.message, true);
    }
  });
}

// ── 预设 ────────────────────────────────────────────────────────────
const presets = { list: null, name: "", preset: null };

function renderPresets(panel) {
  const list = presets.list || [];
  const rows = list.length
    ? list.map((item) => `
      <button class="bsx-row ${item.name === presets.name ? "active" : ""}" type="button" data-preset="${esc(item.name)}">
        <span class="bsx-avatar">${esc(firstChar(item.name))}</span>
        <span class="bsx-row-text"><b>${esc(item.name)}</b><small>${esc(String(item.max_context ?? ""))} ctx · ${esc(String(item.max_tokens ?? ""))} tokens</small></span>
      </button>`).join("")
    : empty("还没有预设");
  const detail = presets.preset
    ? `
      <div class="bsx-detail-head">
        <div><h3>${esc(presets.name)}</h3><span class="sub">JSON · 保存后覆盖同名预设</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="preset-new">新建</button>
          <button class="bsx-btn" type="button" data-act="preset-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="preset-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="preset-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="preset-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">这是完整的 GenerationPreset。采样参数、上下文预算、提示词顺序都可以直接改。</p>
      <textarea class="bsx-json" id="bsx-preset-json" name="preset-json" aria-label="预设 JSON" data-role="preset-json" spellcheck="false">${esc(JSON.stringify(presets.preset, null, 2))}</textarea>`
    : `<div class="bsx-detail-head"><div><h3>预设</h3><span class="sub">选择左侧预设，或新建一份</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="preset-new">新建预设</button></div></div>`;
  panel.innerHTML = shell({ kicker: "Tone", title: "预设", count: `${list.length} 份`, rows, detail });
}

async function loadPresets(panel) {
  panel.innerHTML = `<div class="bsx-loading">读取预设…</div>`;
  presets.list = await getJSON("api/presets");
  if (presets.name && !presets.list.some((item) => item.name === presets.name)) presets.preset = null;
  if (!presets.preset && presets.list.length) {
    presets.name = presets.list[0].name;
    presets.preset = await getJSON(`api/presets/${encodeURIComponent(presets.name)}`);
  }
  renderPresets(panel);
}

function bindPresets(panel) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event) => {
    const row = event.target.closest("[data-preset]");
    if (row && panel.contains(row)) {
      try {
        presets.name = row.dataset.preset;
        presets.preset = await getJSON(`api/presets/${encodeURIComponent(presets.name)}`);
        renderPresets(panel);
      } catch (err) {
        toast(err.message, true);
      }
      return;
    }
    const act = event.target.closest("[data-act]")?.dataset.act;
    if (act === "preset-import") {
      try {
        const file = await pickJsonFile();
        if (!file) return;
        const data = await readJsonFile(file);
        const name = String(data?.name || file.name.replace(/\.json$/i, "") || "导入预设").trim();
        if (presets.list?.some((item) => item.name === name) && !confirm(`预设「${name}」已存在，覆盖？`)) {
          return;
        }
        const saved = await postJSON("api/presets/import", { name, data });
        presets.name = saved.name || name;
        presets.preset = await getJSON(`api/presets/${encodeURIComponent(presets.name)}`);
        await loadPresets(panel);
        toast(`预设「${presets.name}」已导入`);
      } catch (err) {
        toast(`导入预设失败：${err.message}`, true);
      }
    }
    if (act === "preset-export" && presets.name) {
      try {
        await downloadFile(
          `api/presets/${encodeURIComponent(presets.name)}/export`,
          safeFilename(presets.name, "preset"),
        );
      } catch (err) {
        toast(`导出预设失败：${err.message}`, true);
      }
    }
    if (act === "preset-new") {
      const name = prompt("预设名称");
      if (!name || !name.trim()) return;
      try {
        const saved = await postJSON("api/presets", { name: name.trim(), preset: {} });
        presets.name = saved.name || name.trim();
        presets.preset = await getJSON(`api/presets/${encodeURIComponent(presets.name)}`);
        await loadPresets(panel);
        toast("预设已创建");
      } catch (err) {
        toast(err.message, true);
      }
    }
    if (act === "preset-save" && presets.name) {
      try {
        const raw = panel.querySelector('[data-role="preset-json"]')?.value || "{}";
        const preset = JSON.parse(raw);
        if (!preset || typeof preset !== "object" || Array.isArray(preset)) throw new Error("预设必须是对象");
        presets.preset = await putJSON(`api/presets/${encodeURIComponent(presets.name)}`, preset);
        await loadPresets(panel);
        toast("预设已保存");
      } catch (err) {
        toast(err.message, true);
      }
    }
    if (act === "preset-delete" && presets.name) {
      if (!confirm(`删除预设「${presets.name}」？`)) return;
      try {
        await send("DELETE", `api/presets/${encodeURIComponent(presets.name)}`);
        presets.name = "";
        presets.preset = null;
        await loadPresets(panel);
        toast("预设已删除");
      } catch (err) {
        toast(err.message, true);
      }
    }
  });
}

// ── 群像 ────────────────────────────────────────────────────────────
const groups = { list: null, id: "", group: null };

function renderGroups(panel) {
  const list = groups.list || [];
  const rows = list.length
    ? list.map((item) => `
      <button class="bsx-row ${item.id === groups.id ? "active" : ""}" type="button" data-group="${esc(item.id)}">
        <span class="bsx-avatar">${esc(firstChar(item.name))}</span>
        <span class="bsx-row-text"><b>${esc(item.name || item.id)}</b><small>${esc(String((item.members || []).length))} 位成员 · ${esc(item.world_id || "无世界")}</small></span>
      </button>`).join("")
    : empty("还没有群像");
  const detail = groups.group
    ? `
      <div class="bsx-detail-head">
        <div><h3>${esc(groups.group.name || groups.id)}</h3><span class="sub">群像 · ${esc(groups.id)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="group-import">导入群像</button>
          <button class="bsx-btn" type="button" data-act="group-export">导出群像</button>
          <button class="bsx-btn danger" type="button" data-act="group-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="group-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">至少保留一位成员；成员是角色卡 id。群会话和聊天记录在舞台里管理。</p>
      <textarea class="bsx-json" id="bsx-group-json" name="group-json" aria-label="群像 JSON" data-role="group-json" spellcheck="false">${esc(JSON.stringify(groups.group, null, 2))}</textarea>`
    : `<div class="bsx-detail-head"><div><h3>群像</h3><span class="sub">选择左侧群像查看配置</span></div></div>`;
  panel.innerHTML = shell({ kicker: "Cast", title: "群像", count: `${list.length} 组`, rows, detail });
}

async function loadGroups(panel) {
  panel.innerHTML = `<div class="bsx-loading">读取群像…</div>`;
  groups.list = await getJSON("api/groups");
  if (groups.id && !groups.list.some((item) => item.id === groups.id)) groups.group = null;
  if (!groups.group && groups.list.length) {
    groups.id = groups.list[0].id;
    groups.group = await getJSON(`api/groups/${encodeURIComponent(groups.id)}`);
  }
  renderGroups(panel);
}

function bindGroups(panel) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event) => {
    const row = event.target.closest("[data-group]");
    if (row && panel.contains(row)) {
      try {
        groups.id = row.dataset.group;
        groups.group = await getJSON(`api/groups/${encodeURIComponent(groups.id)}`);
        renderGroups(panel);
      } catch (err) {
        toast(err.message, true);
      }
      return;
    }
    const act = event.target.closest("[data-act]")?.dataset.act;
    if (act === "group-import") {
      try {
        const file = await pickJsonFile();
        if (!file) return;
        const raw = await readJsonFile(file);
        const saved = await postJSON("api/groups/import", raw);
        groups.id = saved.id || "";
        groups.group = saved;
        await loadGroups(panel);
        toast(`群像「${saved.name || saved.id}」已导入`);
      } catch (err) {
        toast(`导入群像失败：${err.message}`, true);
      }
    }
    if (act === "group-export" && groups.id) {
      try {
        await downloadFile(
          `api/groups/${encodeURIComponent(groups.id)}/export`,
          safeFilename(groups.group?.name || groups.id, "group"),
        );
      } catch (err) {
        toast(`导出群像失败：${err.message}`, true);
      }
    }
    if (act === "group-save" && groups.id) {
      try {
        const raw = panel.querySelector('[data-role="group-json"]')?.value || "{}";
        const group = JSON.parse(raw);
        if (!group || typeof group !== "object" || Array.isArray(group)) throw new Error("群像必须是对象");
        if (!Array.isArray(group.members) || !group.members.length) throw new Error("群像至少需要一个成员");
        groups.group = await putJSON(`api/groups/${encodeURIComponent(groups.id)}`, group);
        await loadGroups(panel);
        toast("群像已保存");
      } catch (err) {
        toast(err.message, true);
      }
    }
    if (act === "group-delete" && groups.id) {
      if (!confirm(`删除群像「${groups.group?.name || groups.id}」？群会话会一起删除。`)) return;
      try {
        await send("DELETE", `api/groups/${encodeURIComponent(groups.id)}`);
        groups.id = "";
        groups.group = null;
        await loadGroups(panel);
        toast("群像已删除");
      } catch (err) {
        toast(err.message, true);
      }
    }
  });
}

// ── 快捷回复与正则 ──────────────────────────────────────────────────
const actions = { quickReplies: [], regexRules: [] };

function renderActions(panel) {
  panel.innerHTML = `
    <div class="bsx-two">
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>快捷回复</h3><span class="sub">${actions.quickReplies.length} 条 · 点击后填入输入框</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="quick-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / label / message。保存会整体替换。</p>
        <textarea class="bsx-json" id="bsx-quick-json" name="quick-json" aria-label="快捷回复 JSON" style="min-height:260px" data-role="quick-json" spellcheck="false">${esc(JSON.stringify(actions.quickReplies, null, 2))}</textarea>
      </section>
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>正则规则</h3><span class="sub">${actions.regexRules.length} 条 · 生成前后替换</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="regex-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / name / pattern / replacement / enabled / target。</p>
        <textarea class="bsx-json" id="bsx-regex-json" name="regex-json" aria-label="正则规则 JSON" style="min-height:260px" data-role="regex-json" spellcheck="false">${esc(JSON.stringify(actions.regexRules, null, 2))}</textarea>
      </section>
    </div>`;
}

async function loadActions(panel) {
  panel.innerHTML = `<div class="bsx-loading">读取快捷回复与正则…</div>`;
  const [quickReplies, regexRules] = await Promise.all([
    getJSON("api/quick-replies"),
    getJSON("api/regex-rules"),
  ]);
  actions.quickReplies = quickReplies || [];
  actions.regexRules = regexRules || [];
  renderActions(panel);
}

function bindActions(panel) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event) => {
    const act = event.target.closest("[data-act]")?.dataset.act;
    if (act !== "quick-save" && act !== "regex-save") return;
    const isQuick = act === "quick-save";
    try {
      const raw = panel.querySelector(`[data-role="${isQuick ? "quick" : "regex"}-json"]`)?.value || "[]";
      const list = JSON.parse(raw);
      if (!Array.isArray(list)) throw new Error("必须是数组");
      await putJSON(isQuick ? "api/quick-replies" : "api/regex-rules", list);
      if (isQuick) actions.quickReplies = list;
      else actions.regexRules = list;
      renderActions(panel);
      toast("已保存");
    } catch (err) {
      toast(err.message, true);
    }
  });
}

// ── 扩展 ────────────────────────────────────────────────────────────
const extensions = { data: null };

function renderExtensions(panel) {
  const items = extensions.data?.extensions || [];
  const summary = extensions.data?.summary || {};
  const cards = items.length
    ? items.map((item) => `
      <article class="bsx-ext ${item.enabled ? "" : "off"}">
        <header>
          <div><b>${esc(item.label || item.id)}</b><br><code>${esc(item.id)}</code> <span class="bsx-tag">${item.builtin ? "内置" : "外部"}</span></div>
          <button class="bsx-btn ${item.enabled ? "" : "primary"}" type="button" data-ext="${esc(item.id)}" data-enabled="${item.enabled ? "1" : "0"}">${item.enabled ? "停用" : "启用"}</button>
        </header>
        <p>${esc(item.description || "")}</p>
        <div class="meta">${(item.endpoints || []).map((endpoint) => `<span class="bsx-tag">${esc(endpoint)}</span>`).join("")}</div>
      </article>`).join("")
    : empty("没有已注册扩展");
  panel.innerHTML = `
    <div class="bsx-detail-head">
      <div><h3>扩展</h3><span class="sub">${esc(String(summary.enabled ?? ""))} 启用 / ${esc(String(summary.total ?? items.length))} 总计 · 改动即时生效</span></div>
      <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="ext-reload">重新扫描 data/extensions</button></div>
    </div>
    <div class="bsx-ext-grid">${cards}</div>`;
}

async function loadExtensions(panel) {
  panel.innerHTML = `<div class="bsx-loading">读取扩展…</div>`;
  extensions.data = await getJSON("api/extensions");
  renderExtensions(panel);
}

function bindExtensions(panel) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event) => {
    const act = event.target.closest("[data-act]")?.dataset.act;
    if (act === "ext-reload") {
      try {
        await postJSON("api/extensions/reload", {});
        await loadExtensions(panel);
        toast("扩展清单已重新扫描");
      } catch (err) {
        toast(err.message, true);
      }
      return;
    }
    const button = event.target.closest("[data-ext]");
    if (!button || !panel.contains(button)) return;
    const enabled = button.dataset.enabled === "1";
    try {
      await postJSON(`api/extensions/${encodeURIComponent(button.dataset.ext)}`, { enabled: !enabled });
      await loadExtensions(panel);
      toast(enabled ? "扩展已停用" : "扩展已启用");
    } catch (err) {
      toast(err.message, true);
    }
  });
}

// ── 场景状态 ────────────────────────────────────────────────────────
const scene = { chats: [], selected: null, data: null, error: "" };

function sceneKey(item) {
  return `${item.kind}:${item.group_id || item.character_id || item.owner || ""}:${item.chat_id || item.chat}`;
}

function sceneSelection(item) {
  if (!item) return null;
  return {
    kind: item.kind,
    owner: item.group_id || item.character_id || item.owner || "",
    chat: item.chat_id || item.chat,
    title: item.title || item.chat_id || item.chat,
  };
}

function scenePath(selected, suffix = "") {
  if (!selected) return "";
  if (selected.kind === "group") {
    return `api/groups/${encodeURIComponent(selected.owner)}/chats/${encodeURIComponent(selected.chat)}/state${suffix}`;
  }
  return `api/chats/${encodeURIComponent(selected.owner)}/${encodeURIComponent(selected.chat)}/state${suffix}`;
}

function sceneRows() {
  if (!scene.chats.length) return empty("还没有可编辑的会话，先在舞台里聊一句");
  return scene.chats.map((item) => {
    const owner = item.group_id || item.character_id || "";
    const active = scene.selected && sceneKey(item) === sceneKey(scene.selected);
    return `
      <button class="bsx-row ${active ? "active" : ""}" type="button"
        data-scene-kind="${esc(item.kind)}" data-scene-owner="${esc(owner)}" data-scene-chat="${esc(item.chat_id)}"
        data-scene-title="${esc(item.title || item.chat_id)}">
        <span class="bsx-avatar">${esc(firstChar(item.owner_name || owner))}</span>
        <span class="bsx-row-text"><b>${esc(item.title || item.chat_id)}</b><small>${esc(item.owner_name || owner)} · ${esc(item.chat_id)}</small></span>
      </button>`;
  }).join("");
}

function beliefField(card, key, label, value, { type = "text", textarea = false } = {}) {
  const id = `belief-${key}-${Math.random().toString(36).slice(2, 8)}`;
  const input = textarea
    ? `<textarea id="${id}" data-belief-key="${esc(key)}" rows="2">${esc(value || "")}</textarea>`
    : `<input id="${id}" data-belief-key="${esc(key)}" type="${esc(type)}" value="${esc(value ?? "")}" autocomplete="off" />`;
  return `<div class="bsx-field"><label for="${id}">${esc(label)}</label>${input}</div>`;
}

function beliefCard(belief = {}) {
  return `
    <article class="bsx-card" data-belief>
      <header><b>角色认知</b><button class="bsx-btn danger" type="button" data-act="belief-del">移除</button></header>
      <div class="bsx-grid">
        ${beliefField(belief, "actor_id", "持有者 id", belief.actor_id)}
        ${beliefField(belief, "target_id", "认知对象 id", belief.target_id)}
        ${beliefField(belief, "attitude", "态度", belief.attitude, { textarea: true })}
        ${beliefField(belief, "trust", "信任 -100…100", belief.trust ?? 0, { type: "number" })}
      </div>
      ${beliefField(belief, "knows", "认为对方知道（逗号分隔）", (belief.knows || []).join("，"))}
      ${beliefField(belief, "notes", "备注", belief.notes, { textarea: true })}
    </article>`;
}

function sceneDetail() {
  if (!scene.selected) return empty("从左侧选择一个会话");
  if (scene.error) return `<div class="bsx-error">${esc(scene.error)}</div>`;
  if (!scene.data) return `<div class="bsx-loading">读取本场状态…</div>`;
  const value = scene.data.scene || {};
  const day = Number.isFinite(Number(value.day)) && value.day !== null && value.day !== "" ? value.day : "";
  const beliefs = scene.data.beliefs || [];
  return `
    <div class="bsx-detail-head">
      <div><h3>${esc(scene.selected.title || scene.selected.chat)}</h3><span class="sub">${esc(scene.selected.kind === "group" ? "群聊" : "单聊")} · ${esc(scene.selected.owner)} / ${esc(scene.selected.chat)} · 只在生成本场时注入</span></div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="scene-refresh">重新读取</button>
        <button class="bsx-btn" type="button" data-act="scene-extract">从最近对话推断</button>
        <button class="bsx-btn primary" type="button" data-act="scene-save">保存本场状态</button>
      </div>
    </div>
    <div class="bsx-note">场景状态和角色认知存在聊天 header 里，会跟着分支、导出和恢复一起走。角色认知只注入对应角色自己的提示词。</div>
    <form class="bsx-form" data-scene-form autocomplete="off">
      <div class="bsx-grid">
        ${field("故事日", "scene-day", value.day ?? "", { type: "number" })}
        ${field("时段", "scene-time", value.time_of_day || "", { placeholder: "傍晚 / 深夜 / 清晨" })}
        ${field("地点", "scene-location", value.location || "", { placeholder: "北境旅店 · 二楼" })}
        ${field("在场角色 id（逗号分隔）", "scene-present", (value.present || []).join("，"))}
      </div>
      ${field("最近发生（一行一条）", "scene-events", (value.recent_events || []).join("\n"), { textarea: true, rows: 4 })}
      ${field("补充", "scene-notes", value.notes || "", { textarea: true, rows: 3 })}
      <div class="bsx-detail-head" style="margin:4px 0 0">
        <div><h3 style="font-size:15px">角色认知</h3><span class="sub">每个角色只看得到自己的那一份</span></div>
        <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="belief-add">新增认知</button></div>
      </div>
      <div class="bsx-cards" data-beliefs>${beliefs.length ? beliefs.map(beliefCard).join("") : `<div class="bsx-empty">还没有角色认知</div>`}</div>
    </form>`;
}

function renderScene(panel) {
  panel.innerHTML = shell({
    kicker: "World · Scene",
    title: "场景状态",
    count: `${scene.chats.length} 个会话`,
    rows: sceneRows(),
    detail: sceneDetail(),
  });
}

async function loadScene(panel) {
  panel.innerHTML = `<div class="bsx-loading">读取会话…</div>`;
  const hits = await getJSON("api/chats/recent?limit=100");
  scene.chats = (Array.isArray(hits) ? hits : []).filter((item) => item.kind === "character" || item.kind === "group");
  if (scene.selected) {
    scene.selected = sceneSelection(scene.chats.find((item) => sceneKey(item) === sceneKey(scene.selected)));
  }
  if (!scene.selected && scene.chats.length) scene.selected = sceneSelection(scene.chats[0]);
  scene.data = null;
  scene.error = "";
  renderScene(panel);
  if (scene.selected) await loadSceneState(panel, scene.selected);
}

async function loadSceneState(panel, selected) {
  scene.error = "";
  scene.data = null;
  renderScene(panel);
  try {
    scene.data = await getJSON(scenePath(selected));
  } catch (err) {
    scene.error = err.message || String(err);
  }
  renderScene(panel);
}

function sceneFormValue(form, name) {
  return form.querySelector(`[name="${name}"]`)?.value?.trim() || "";
}

function splitList(value) {
  return String(value || "")
    .split(/[,，、\n]+/)
    .map((item) => item.trim())
    .filter(Boolean);
}

function splitLines(value) {
  return String(value || "")
    .split(/\n+/)
    .map((item) => item.trim())
    .filter(Boolean);
}

async function saveScene(panel) {
  const form = panel.querySelector("[data-scene-form]");
  if (!form || !scene.selected) return;
  const dayText = sceneFormValue(form, "scene-day");
  const day = dayText === "" ? null : Number(dayText);
  if (day !== null && !Number.isFinite(day)) {
    toast("故事日必须是数字", true);
    return;
  }
  const beliefs = [...form.querySelectorAll("[data-belief]")].map((card) => {
    const get = (key) => card.querySelector(`[data-belief-key="${key}"]`)?.value ?? "";
    const trust = Number(get("trust"));
    return {
      actor_id: String(get("actor_id")).trim(),
      target_id: String(get("target_id")).trim(),
      attitude: String(get("attitude")).trim(),
      trust: Number.isFinite(trust) ? trust : 0,
      knows: splitList(get("knows")),
      notes: String(get("notes")).trim(),
    };
  }).filter((belief) => belief.actor_id && belief.target_id);
  const body = {
    scene: {
      day,
      time_of_day: sceneFormValue(form, "scene-time"),
      location: sceneFormValue(form, "scene-location"),
      present: splitList(sceneFormValue(form, "scene-present")),
      recent_events: splitLines(sceneFormValue(form, "scene-events")),
      notes: sceneFormValue(form, "scene-notes"),
    },
    beliefs,
  };
  try {
    scene.data = await send("PUT", scenePath(scene.selected), body);
    scene.error = "";
    renderScene(panel);
    toast("本场状态已保存");
  } catch (err) {
    toast(err.message, true);
  }
}

function bindScene(panel) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event) => {
    const row = event.target.closest("[data-scene-kind]");
    if (row) {
      const kind = row.dataset.sceneKind;
      const owner = row.dataset.sceneOwner;
      const chat = row.dataset.sceneChat;
      const title = row.dataset.sceneTitle || chat;
      scene.selected = { kind, owner, chat, title };
      await loadSceneState(panel, scene.selected);
      return;
    }
    const act = event.target.closest("[data-act]")?.dataset.act;
    if (act === "scene-refresh") {
      if (scene.selected) await loadSceneState(panel, scene.selected);
      return;
    }
    if (act === "belief-add") {
      const list = panel.querySelector("[data-beliefs]");
      if (!list) return;
      if (list.querySelector(".bsx-empty")) list.innerHTML = "";
      list.insertAdjacentHTML("beforeend", beliefCard());
      return;
    }
    if (act === "belief-del") {
      event.target.closest("[data-belief]")?.remove();
      return;
    }
    if (act === "scene-extract") {
      if (!scene.selected) return;
      const button = event.target.closest("[data-act]");
      if (button) button.disabled = true;
      try {
        scene.data = await send("POST", scenePath(scene.selected, "/extract"), { limit: 20 });
        scene.error = "";
        renderScene(panel);
        toast("已推断，确认后点保存");
      } catch (err) {
        toast(err.message, true);
      } finally {
        if (button?.isConnected) button.disabled = false;
      }
      return;
    }
    if (act === "scene-save") {
      await saveScene(panel);
    }
  });
}

// ── 外壳 ────────────────────────────────────────────────────────────
const panelsOf = (root) => ({
  characters: root.querySelector("#panel-characters"),
  worlds: root.querySelector("#panel-worlds"),
  memory: root.querySelector("#panel-memory"),
  scene: root.querySelector("#panel-scene"),
  presets: root.querySelector("#panel-presets"),
  groups: root.querySelector("#panel-groups"),
  actions: root.querySelector("#panel-actions"),
  extensions: root.querySelector("#panel-extensions"),
});

const loaders = {
  characters: loadCharacters,
  worlds: loadWorlds,
  memory: loadMemory,
  scene: loadScene,
  presets: loadPresets,
  groups: loadGroups,
  actions: loadActions,
  extensions: loadExtensions,
};

const binders = {
  characters: bindCharacters,
  worlds: bindWorlds,
  memory: bindMemory,
  scene: bindScene,
  presets: bindPresets,
  groups: bindGroups,
  actions: bindActions,
  extensions: bindExtensions,
};

export function mountBackstage(root, { tab = "characters", onTabChange } = {}) {
  if (!root) throw new Error("mountBackstage: root is required");
  ensureStyles();
  const panels = panelsOf(root);
  for (const [name, panel] of Object.entries(panels)) {
    if (!panel) throw new Error(`mountBackstage: missing panel-${name}`);
    binders[name](panel);
  }
  const state = { tab: panels[tab] ? tab : "characters" };

  function setTab(next) {
    const active = panels[next] ? next : "characters";
    state.tab = active;
    root.querySelectorAll("[data-tab]").forEach((button) => {
      button.classList.toggle("active", button.dataset.tab === active);
    });
    Object.entries(panels).forEach(([name, panel]) => {
      panel.hidden = name !== active;
    });
    const label = root.querySelector(`[data-tab="${active}"] span`)?.textContent?.trim()
      || root.querySelector(`[data-tab="${active}"]`)?.textContent?.trim()
      || "";
    const crumb = root.querySelector("#crumb");
    if (crumb) crumb.textContent = label;
    onTabChange?.(active);
    loaders[active](panels[active]).catch((err) => {
      panels[active].innerHTML = errorBox(err);
      toast(err.message, true);
    });
    return active;
  }

  root.querySelectorAll("[data-tab]").forEach((button) => {
    button.addEventListener("click", () => setTab(button.dataset.tab));
  });

  getJSON("api/server").then((info) => {
    const model = root.querySelector("#serverModel");
    const data = root.querySelector("#serverData");
    if (model) model.textContent = info.model || "—";
    if (data) data.textContent = info.data_dir || "—";
  }).catch((err) => console.warn("后台 server 信息读取失败", err));

  getJSON("api/settings").then((settings) => {
    const provider = root.querySelector("#providerName");
    const tokenizer = root.querySelector("#tokenizerName");
    if (provider) provider.textContent = settings.provider || "openai";
    if (tokenizer) tokenizer.textContent = settings.services?.embedding_model || "hash";
  }).catch((err) => console.warn("后台 settings 信息读取失败", err));

  setTab(state.tab);
  return {
    setTab,
    getTab: () => state.tab,
    reload: () => loaders[state.tab](panels[state.tab]),
  };
}
