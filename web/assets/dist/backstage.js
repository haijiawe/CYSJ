var Ee={agentContext:"dimworld:agent-context",agentDraftsChanged:"dimworld:agent-drafts-changed",agentRoleChanged:"dimworld:agent-role-changed",characterAvatarChanged:"dimworld:character-avatar-changed",chatLoaded:"dimworld:chat-loaded",closeCreator:"dimworld:close-creator",composerModeChanged:"dimworld:composer-mode-changed",creatorClosed:"dimworld:creator-closed",creatorOpened:"dimworld:creator-opened",expressionStyleChanged:"dimworld:expression-style-changed",groupSession:"dimworld:group-session",openAgent:"dimworld:open-agent",openCreator:"dimworld:open-creator",sceneChanged:"dimworld:scene-changed",sceneChatsChanged:"dimworld:scene-chats-changed",switchScene:"dimworld:switch-scene",themechange:"dimworld:themechange",toggleBrowser:"dimworld:toggle-browser",usageRefresh:"dimworld:usage-refresh",worldInfoActivated:"dimworld:world-info-activated"};function T(e){return String(e??"").replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;").replace(/'/g,"&#39;")}function Y(e){return T(e).replace(/`/g,"&#96;")}var W=null,R=null,Te=null;function $t(){if(W)return W;let e=document.createElement("div");return e.className="modal-backdrop",e.id="dialogOverlay",e.hidden=!0,e.innerHTML=`
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="dialogTitle" tabindex="-1">
      <div class="modal-head"><h3 id="dialogTitle"></h3></div>
      <div class="modal-body" id="dialogBody"></div>
      <div class="modal-foot">
        <button class="ghost-btn" id="dialogCancel" type="button">取消</button>
        <button class="send-btn" id="dialogConfirm" type="button">确认</button>
      </div>
    </div>`,document.body.append(e),e.addEventListener("click",a=>{a.target===e&&R?.finish(!1)}),e.querySelector("#dialogCancel")?.addEventListener("click",()=>R?.finish(!1)),e.querySelector("#dialogConfirm")?.addEventListener("click",()=>R?.finish(!0)),window.addEventListener("keydown",a=>{if(!(!R||!W||W.hidden)){if(a.key==="Escape"){a.preventDefault(),a.stopPropagation(),R.finish(!1);return}if(a.key==="Tab"){let t=W.querySelector(".modal");if(!t)return;let r=[...t.querySelectorAll("input, textarea, button:not([disabled])")].filter(i=>i.getClientRects().length>0);if(!r.length)return;a.preventDefault();let o=r.indexOf(document.activeElement),n=a.shiftKey?o<=0?r.length-1:o-1:o<0||o===r.length-1?0:o+1;r[n].focus();return}if(a.key==="Enter"&&R.kind==="text"&&R.input){if(R.input instanceof HTMLTextAreaElement&&!a.ctrlKey&&!a.metaKey)return;a.preventDefault(),a.stopPropagation(),R.finish(!0)}}},!0),W=e,e}function Je(e,a,t,r,o,n,i){let d=$t(),s=d.querySelector("#dialogTitle"),u=d.querySelector("#dialogBody"),x=d.querySelector("#dialogCancel"),k=d.querySelector("#dialogConfirm");if(!s||!u||!x||!k){i(!1);return}Te=document.activeElement instanceof HTMLElement?document.activeElement:null,s.textContent=a,u.innerHTML=t,x.textContent="取消",k.textContent=r,k.classList.toggle("danger",o),d.hidden=!1;let E={kind:e,input:u.querySelector("#dialogText")||void 0,finish:p=>{if(R!==E)return;R=null,p&&n(d),d.hidden=!0;let M=Te;Te=null,M&&M.isConnected&&!M.closest("[inert]")&&M.focus({preventScroll:!0}),i(p)}};R=E;let S=E.input||k;setTimeout(()=>{R===E&&(S.focus(),E.input instanceof HTMLInputElement&&E.input.select())},30)}function N(e,a={}){return new Promise(t=>{Je("confirm",a.title||"请确认",`<p class="dialog-message">${T(e)}</p>`,a.confirmLabel||"确认",a.danger!==!1,()=>{},r=>t(r))})}function X(e){return new Promise(a=>{let t=null,r=e.multiline?`<textarea id="dialogText" rows="4" placeholder="${Y(e.placeholder||"")}">${T(e.defaultValue||"")}</textarea>`:`<input id="dialogText" type="text" value="${Y(e.defaultValue||"")}" placeholder="${Y(e.placeholder||"")}">`,o=`${e.message?`<p class="dialog-message">${T(e.message)}</p>`:""}<div class="field"><div class="field-head"><span class="field-label">${T(e.title)}</span></div>${r}</div>`;Je("text",e.title,o,e.confirmLabel||"确认",!1,n=>{t=(n.querySelector("#dialogText")?.value||"").trim()},n=>a(n?t:null))})}var kt=(()=>{let e=location.pathname.replace(/\/[^/]*$/,"");return e==="/"?"":e.replace(/\/$/,"")})();function b(e){if(e instanceof Error)return e.message;if(typeof e=="string")return e;try{return JSON.stringify(e)}catch{return String(e)}}function I(e){return`${kt}/${e}`.replace(/\/{2,}/g,"/")}var pe="dimworld_token";(()=>{try{let e=new URL(location.href),a=e.searchParams.get("token");if(!a||!a.trim())return;localStorage.setItem(pe,a.trim()),e.searchParams.delete("token"),history.replaceState(null,"",`${e.pathname}${e.search}${e.hash}`)}catch{}})();function Z(){try{return localStorage.getItem(pe)||""}catch{return""}}function A(e={}){let a=Z();if(!a)return e;let t=new Headers(e.headers||{});return t.set("x-dimworld-token",a),{...e,headers:t}}function St(){try{localStorage.removeItem(pe)}catch{}}async function Ve(){let e=await X({title:"访问令牌",message:"这个服务开启了访问令牌校验。请输入访问令牌（启动参数 --token 或环境变量 DIMWORLD_TOKEN）：",placeholder:"访问令牌",confirmLabel:"保存"});if(!e)return!1;try{localStorage.setItem(pe,e)}catch{}return!0}function ee(e){let a=I(e),t=Z();if(!t)return a;let r=a.includes("?")?"&":"?";return`${a}${r}token=${encodeURIComponent(t)}`}async function te(e,a=""){let t=/^https?:\/\//i.test(e)?e:I(e),r=new URL(t,location.href).origin===location.origin,o=r?A():{},n=await fetch(t,o);if(n.status===401&&r){if(!Z()&&!await Ve())throw new Error("需要访问令牌");n=await fetch(t,A())}if(!n.ok){let u=`${n.status} ${n.statusText}`;try{let x=await n.json();typeof x.error=="string"&&x.error&&(u=x.error)}catch{}throw new Error(u)}let i=await n.blob(),d=URL.createObjectURL(i),s=document.createElement("a");s.href=d,s.download=a||"",s.rel="noopener",document.body.append(s),s.click(),s.remove(),setTimeout(()=>URL.revokeObjectURL(d),6e4)}typeof document<"u"&&document.addEventListener("click",e=>{let a=e.target;if(!(a instanceof Element))return;let t=a.closest("a[href]");if(!t||t.target==="_blank"||t.hasAttribute("data-no-fetch"))return;let r;try{r=new URL(t.href,location.href)}catch{return}r.origin===location.origin&&/\/(export|download)(\/|$)/.test(r.pathname)&&(e.preventDefault(),te(r.href,t.getAttribute("download")||"").catch(o=>c(`下载失败：${b(o)}`,!0)))},!0);async function _t(e,a={}){let t=await fetch(I(e),A(a));return t.status!==401||!Z()&&!await Ve()||(t=await fetch(I(e),A(a)),t.status!==401)||(St(),!await Ve())?t:fetch(I(e),A(a))}async function De(e,a={}){let t=await _t(e,a);if(!t.ok){let r=`${t.status} ${t.statusText}`;try{let o=await t.json();typeof o.error=="string"&&o.error&&(r=o.error)}catch{}throw new Error(r)}return{data:await t.json(),response:t}}async function y(e,a={}){return(await De(e,a)).data}function Ue(e,a,t){let r=new Headers(t.headers||{});return r.has("content-type")||r.set("content-type","application/json"),{...t,method:e,headers:r,body:JSON.stringify(a??{})}}function L(e,a=void 0,t={}){return y(e,Ue("POST",a,t))}function B(e,a=void 0,t={}){return y(e,Ue("PUT",a,t))}document.addEventListener("error",e=>{let a=e.target;if(!(a instanceof HTMLImageElement)||!a.classList.contains("avatar")&&!a.classList.contains("msg-avatar"))return;a.hidden=!0;let t=a.nextElementSibling;t instanceof HTMLElement&&t.classList.contains("avatar-fallback")&&(t.hidden=!1)},!0);function j(e){return Array.from(String(e||"?").trim())[0]||"?"}var le={openai:"OpenAI",deepseek:"DeepSeek",moonshot:"Moonshot",openrouter:"OpenRouter",mistralai:"Mistral",groq:"Groq",xai:"xAI",fireworks:"Fireworks",siliconflow:"SiliconFlow",custom:"自定义 / 本地",claude:"Anthropic Claude",makersuite:"Google Gemini","text-generation-webui":"Text Generation WebUI",koboldai:"KoboldAI"};function Me(e,a=""){let t=String(e||"").trim().toLowerCase(),r=String(a||"").trim();return t==="custom"||t==="openai"&&r&&!/^https:\/\/api\.openai\.com(?:\/|$)/i.test(r)?le.custom:le[t]||String(e||"")||le.custom}var qe=0;function c(e,a=!1){let t=document.getElementById("toast");t&&(t.textContent=e,t.classList.toggle("error",a),t.hidden=!1,clearTimeout(qe),qe=setTimeout(()=>{t.hidden=!0},a?4200:2400))}var Le=T,Ge="cysj.admin.world",He="admin-scope-change",P={world:Et()};function Et(){try{return localStorage.getItem(Ge)||""}catch{return""}}function H(){return P.world}function Fe(e){P.world=e||"";try{localStorage.setItem(Ge,P.world)}catch{}window.dispatchEvent(new CustomEvent(He))}function q(e){return!P.world||(e||"")===P.world}var ue=[];async function Ke(){if(ue.length)return ue;let e=await y("api/worlds");return ue=(Array.isArray(e)?e:[]).map(a=>String(a.name||"")).filter(Boolean),ue}var Re={},We=!1;async function Qe(){if(We)return;We=!0;let[e,a]=await Promise.all([y("api/actors").catch(()=>[]),y("api/groups").catch(()=>[])]);for(let t of Array.isArray(e)?e:[])t?.id&&(Re[`character:${t.id}`]=t.world_id||"");for(let t of Array.isArray(a)?a:[])t?.id&&(Re[`group:${t.id}`]=t.world_id||"")}function Ye(e,a){return Re[`${e}:${a}`]||""}function Tt(e,a){return`<div class="bsx-world-head"><span>${Le(e||"未归属世界")}</span><em>${a}</em></div>`}function ae(e,a,t){let r=e.filter(n=>q(a(n)));if(!r.length)return"";if(P.world)return r.map(t).join("");let o=new Map;for(let n of r){let i=a(n)||"未归属世界",d=o.get(i);d?d.push(n):o.set(i,[n])}return[...o.entries()].sort((n,i)=>i[1].length-n[1].length||n[0].localeCompare(i[0],"zh")).map(([n,i])=>Tt(n,i.length)+i.map(t).join("")).join("")}function Xe(e,a){let t=['<option value="">全部世界</option>'].concat(a.map(o=>`<option value="${Le(o)}">${Le(o)}</option>`)).join("");e.innerHTML=`
    <label class="bs-scope-field">
      <span>当前世界</span>
      <select id="bsWorldScopeSelect" aria-label="选择后台作用域世界">${t}</select>
    </label>`;let r=e.querySelector("#bsWorldScopeSelect");r&&(a.includes(P.world)?r.value=P.world:P.world&&Fe(""),r.addEventListener("change",()=>Fe(r.value)))}var C=T,Vt=`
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
  font-family:var(--serif);font-size:14px;overflow:hidden;
}
#adminView .bsx-avatar img{width:100%;height:100%;object-fit:cover;border-radius:6px}
#adminView .bsx-avatar-editor{display:flex;align-items:center;gap:12px;margin:0 0 12px;padding:10px;border:1px solid rgba(211,165,102,.18);border-radius:8px;background:rgba(211,165,102,.04)}
#adminView .bsx-avatar-editor .bsx-avatar{width:64px;height:64px;flex:0 0 64px;border-radius:10px;font-size:24px}
#adminView .bsx-avatar-editor .bsx-avatar img{border-radius:9px}
#adminView .bsx-avatar-copy{display:flex;flex-direction:column;gap:4px;min-width:0}
#adminView .bsx-avatar-copy b{font-family:var(--serif);font-size:13px;font-weight:500;color:var(--ink)}
#adminView .bsx-avatar-copy small{font-size:9px;line-height:1.45;color:var(--faint)}
#adminView .bsx-avatar-actions{display:flex;flex-wrap:wrap;gap:6px;margin-top:2px}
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
#adminView .bsx-actions select{
  padding:6px 9px;border:1px solid var(--line);border-radius:6px;
  background:rgba(0,0,0,.2);color:var(--ink);font:inherit;font-size:11px;outline:none;
}
#adminView .bsx-field input:focus,#adminView .bsx-field textarea:focus,#adminView .bsx-field select:focus{
  border-color:rgba(211,165,102,.55);background:rgba(211,165,102,.04);
}
#adminView .bs-scope{padding:4px 8px 8px}
#adminView .bs-scope-field{display:flex;flex-direction:column;gap:4px}
#adminView .bs-scope-field span{font-size:9px;letter-spacing:.14em;text-transform:uppercase;color:var(--faint)}
#adminView .bs-scope-field select{
  width:100%;box-sizing:border-box;padding:6px 8px;border:1px solid var(--line);border-radius:6px;
  background:rgba(0,0,0,.2);color:var(--ink);font:inherit;font-size:11.5px;outline:none;
}
#adminView .bsx-world-head{
  display:flex;align-items:center;gap:6px;margin:8px 2px 2px;padding:3px 2px 5px;
  border-bottom:1px dashed var(--line);color:var(--faint);
  font-size:9px;letter-spacing:.14em;text-transform:uppercase;
}
#adminView .bsx-world-head em{font-style:normal;color:var(--muted);letter-spacing:0}
#adminView .bsx-world-head:first-child{margin-top:0}
#adminView textarea.bsx-json{
  display:block;width:100%;box-sizing:border-box;min-height:320px;padding:9px 10px;
  border:1px solid var(--line);border-radius:7px;background:rgba(0,0,0,.2);color:var(--ink);
  font-family:ui-monospace,SFMono-Regular,Consolas,monospace;font-size:11px;line-height:1.6;
  white-space:pre;resize:vertical;outline:none;
}
#adminView textarea.bsx-json:focus{border-color:rgba(211,165,102,.55);background:rgba(211,165,102,.04)}
#adminView .bsx-note{margin:0 0 10px;padding:8px 10px;border:1px dashed rgba(211,165,102,.24);border-radius:7px;font-size:10px;line-height:1.6;color:var(--faint)}
#adminView .bsx-empty{display:flex;flex-direction:column;align-items:center;gap:6px;padding:30px 18px;border:1px dashed rgba(151,199,201,.18);border-radius:10px;background:rgba(8,13,18,.22);text-align:center;font-size:11px;color:var(--faint)}
#adminView .bsx-empty b{font-family:var(--serif);font-size:14px;font-weight:500;color:var(--ink-soft)}
#adminView .bsx-empty span{max-width:360px;font-size:10.5px;line-height:1.7;color:var(--faint)}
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
#adminView .bsx-tabs{display:flex;gap:4px;margin:0 0 12px;padding-bottom:8px;border-bottom:1px dashed var(--line)}
#adminView .bsx-tab{
  padding:5px 12px;border:1px solid transparent;border-radius:6px;background:transparent;
  color:var(--faint);font:inherit;font-size:11.5px;cursor:pointer;transition:color .15s,background .15s,border-color .15s;
}
#adminView .bsx-tab:hover{color:var(--ink);background:rgba(236,227,212,.05)}
#adminView .bsx-tab.active{border-color:rgba(211,165,102,.4);background:rgba(211,165,102,.12);color:var(--ink)}
#adminView .bsx-tab:focus-visible{outline:2px solid rgba(211,165,102,.55);outline-offset:1px}
#adminView .bsx-chips{display:flex;flex-wrap:wrap;gap:6px;margin:0 0 12px}
#adminView .bsx-chip{
  padding:4px 9px;border:1px solid var(--line);border-radius:999px;background:rgba(0,0,0,.12);
  color:var(--faint);font:inherit;font-size:10.5px;cursor:pointer;transition:color .15s,border-color .15s,background .15s;
}
#adminView .bsx-chip:hover{color:var(--ink);border-color:rgba(211,165,102,.4)}
#adminView .bsx-chip.active{border-color:rgba(211,165,102,.5);background:rgba(211,165,102,.14);color:var(--ink)}
#adminView .bsx-chip:focus-visible{outline:2px solid rgba(211,165,102,.55);outline-offset:1px}
#adminView .bsx-card.active{border-color:rgba(211,165,102,.4);background:rgba(211,165,102,.07)}
#adminView .bsx-mem-host{min-height:120px}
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
  #adminView .bsx{grid-template-columns:minmax(0,1fr)}
  #adminView .bsx-list{position:static;min-width:0}
  #adminView .bsx-detail{min-width:0;width:100%;padding:11px}
  #adminView .bsx-detail-head{flex-wrap:wrap;align-items:flex-start}
  #adminView .bsx-actions{width:100%;justify-content:flex-start}
  #adminView .bsx-rows{max-height:210px}
  #adminView .bsx-grid,#adminView .bsx-two{grid-template-columns:1fr}
  #adminView .bsx-detail{padding:11px}
}

/* 后台视觉打磨：提高长表单可读性，弱化边框噪声，让列表与编辑区层级更明确。 */
#adminView .manage-top{
  padding:10px 24px;
  border-bottom:1px solid rgba(236,227,212,.12);
  background:linear-gradient(90deg,rgba(211,165,102,.06),rgba(13,11,9,.94) 34%);
}
#adminView .manage-brand{gap:14px}
#adminView .manage-brand h1{font-size:22px;font-weight:600;letter-spacing:.02em}
#adminView .manage-kicker{font-size:9.5px;color:#9b8a72}
#adminView .manage-pill{
  padding:4px 9px;border-color:rgba(236,227,212,.12);
  background:rgba(0,0,0,.18);color:#8f806c;font-size:9.5px;
}
#adminView .manage-pill b{color:#c5b59d}
#adminView .backstage-nav{
  gap:16px;padding:20px 12px 18px;
  background:linear-gradient(180deg,rgba(20,17,14,.72),rgba(10,9,7,.64));
}
#adminView .bs-label{padding-bottom:6px;font-size:9.5px;color:#8f806c}
#adminView .bs-item{padding:9px 10px;border-radius:7px;font-size:12px}
#adminView .bs-item.active{
  border-color:rgba(211,165,102,.3);
  background:linear-gradient(90deg,rgba(211,165,102,.18),rgba(211,165,102,.02));
}
#adminView .manage-main{padding:20px 22px}
#adminView .bsx{grid-template-columns:300px minmax(0,1fr);gap:18px}
#adminView .bsx-list,#adminView .bsx-detail{
  border-color:rgba(236,227,212,.13);border-radius:12px;
  background:rgba(0,0,0,.16);box-shadow:0 20px 54px -46px #000;
}
#adminView .bsx-head{padding:14px 16px}
#adminView .bsx-head h2{font-size:18px;font-weight:600}
#adminView .bsx-count{font-size:9.5px;padding:3px 8px}
#adminView .bsx-rows{padding:7px;gap:3px}
#adminView .bsx-row{gap:10px;padding:9px 10px;border-radius:8px}
#adminView .bsx-avatar{
  width:34px;height:34px;flex-basis:34px;border-radius:8px;
  border-color:rgba(211,165,102,.28);font-size:15px;
}
#adminView .bsx-row-text b{font-size:13.5px;font-weight:600}
#adminView .bsx-row-text small{font-size:10px;color:#8f806c}
#adminView .bsx-detail{padding:18px 20px}
#adminView .bsx-detail-head{margin-bottom:14px}
#adminView .bsx-detail-head h3{font-size:22px;font-weight:600;letter-spacing:.01em}
#adminView .bsx-detail-head .sub{margin-top:4px;font-size:10.5px;color:#8f806c}
#adminView .bsx-btn{min-height:32px;padding:6px 12px;border-radius:7px;font-size:11.5px}
#adminView .bsx-btn.primary{border-color:rgba(211,165,102,.5);background:rgba(211,165,102,.15);color:#e8cf9f}
#adminView .bsx-form{gap:14px}
#adminView .bsx-grid{gap:14px}
#adminView .bsx-field{gap:5px}
#adminView .bsx-field label{font-size:10px;font-weight:600;letter-spacing:.12em;color:#9b8a72}
#adminView .bsx-field input,#adminView .bsx-field textarea,#adminView .bsx-field select{
  min-height:36px;padding:9px 11px;border-color:rgba(236,227,212,.14);
  border-radius:7px;background:rgba(0,0,0,.22);font-size:12.5px;
}
#adminView .bsx-field textarea{min-height:84px;line-height:1.7}
#adminView .bsx-avatar-editor{
  gap:14px;margin-bottom:14px;padding:12px 14px;border-radius:10px;
  border-color:rgba(211,165,102,.2);background:rgba(211,165,102,.045);
}
#adminView .bsx-avatar-editor .bsx-avatar{width:72px;height:72px;flex-basis:72px;border-radius:11px;font-size:26px}
#adminView .bsx-avatar-copy b{font-size:14.5px;font-weight:600}
#adminView .bsx-avatar-copy small{font-size:10px;line-height:1.55}
#adminView .bsx-note{padding:10px 12px;font-size:11px;line-height:1.65;color:#9b8a72}
#adminView .bsx-card{padding:11px 12px;border-radius:8px}
#adminView .bsx-card header b{font-size:14px;font-weight:600}
#adminView .bsx-card p{font-size:11.5px;line-height:1.7}
@media (max-width:1100px){
  #adminView .bsx{grid-template-columns:255px minmax(0,1fr);gap:14px}
  #adminView .manage-main{padding:16px}
}
@media (max-width:820px){
  #adminView .manage-top{padding:9px 12px}
  #adminView .manage-brand h1{font-size:19px}
  #adminView .backstage-nav{padding:8px 10px;gap:8px}
  #adminView .bs-item{padding:7px 10px;font-size:11.5px}
  #adminView .manage-main{padding:12px}
  #adminView .bsx{gap:12px}
  #adminView .bsx-detail{padding:14px}
  #adminView .bsx-detail-head h3{font-size:19px}
  #adminView .bsx-form{gap:12px}
  #adminView .bsx-grid{gap:12px}
  #adminView .bsx-field input,#adminView .bsx-field textarea,#adminView .bsx-field select{font-size:16px}
}
/* 后台固定工作区：左侧列表不随右侧编辑区滚动，只让各自容器内部滚动 */
#adminView:not([hidden]){display:flex;flex-direction:column;overflow:hidden}
#adminView .backstage-shell{flex:1 1 auto;height:auto;min-height:0;overflow:hidden}
#adminView .backstage-nav{overflow-y:auto;min-height:0}
#adminView .manage-main{height:100%;min-height:0;overflow-y:auto;box-sizing:border-box}
html body #adminView .manage-panel:not([hidden]):has(> .bsx){height:100%;min-height:0;overflow:hidden;display:flex;flex-direction:column}
html body #adminView .manage-panel > .bsx{height:100%;min-height:0;align-items:stretch}
html body #adminView .manage-panel > .bsx > .bsx-list{position:static;top:auto;height:100%;min-height:0;display:flex;flex-direction:column;overflow:hidden}
html body #adminView .manage-panel > .bsx .bsx-rows{flex:1;min-height:0;max-height:none;overflow-y:auto;overscroll-behavior:contain}
html body #adminView .manage-panel > .bsx > .bsx-detail{height:100%;min-height:0;overflow-y:auto;overscroll-behavior:contain}
#adminView .bsx-more{margin-top:14px;border:1px solid rgba(236,227,212,.12);border-radius:10px;background:rgba(0,0,0,.12)}
#adminView .bsx-more>summary{
  display:flex;align-items:center;justify-content:space-between;gap:12px;
  padding:11px 14px;cursor:pointer;list-style:none;font-size:12.5px;color:#b4a48c;
}
#adminView .bsx-more>summary::-webkit-details-marker{display:none}
#adminView .bsx-more>summary::after{content:"展开";font-size:11px;color:#8f806c}
#adminView .bsx-more[open]>summary::after{content:"收起"}
#adminView .bsx-more[open]>summary{border-bottom:1px solid rgba(236,227,212,.1)}
#adminView .bsx-more-body{display:grid;gap:14px;padding:14px}
@media (max-width:820px){
  #adminView:not([hidden]){display:block;overflow:auto}
  #adminView .backstage-shell{flex:none;height:auto;overflow:visible}
  #adminView .manage-main{height:auto;overflow:visible}
  html body #adminView .manage-panel:not([hidden]):has(> .bsx){height:auto;overflow:visible;display:block}
  html body #adminView .manage-panel > .bsx{height:auto}
  html body #adminView .manage-panel > .bsx > .bsx-list{height:auto;display:block;overflow:visible}
  html body #adminView .manage-panel > .bsx .bsx-rows{max-height:210px;overflow-y:auto}
  html body #adminView .manage-panel > .bsx > .bsx-detail{height:auto;overflow:visible}
}

`;function Ze(){if(document.getElementById("backstageRuntimeStyle"))return;let e=document.createElement("style");e.id="backstageRuntimeStyle",e.textContent=Vt,document.head.append(e)}async function z(e,a,t){let r={},o={method:e,headers:r};t!==void 0&&(r["content-type"]="application/json",o.body=JSON.stringify(t));let n=await fetch(I(a),A(o));if(!n.ok){let i=`${n.status} ${n.statusText}`;try{i=(await n.json()).error||i}catch{}throw new Error(i)}return n.status===204?null:n.json()}function D({kicker:e,title:a,count:t,rows:r,detail:o}){return`
    <div class="bsx">
      <aside class="bsx-list">
        <div class="bsx-head">
          <div><div class="eyebrow">${C(e)}</div><h2>${C(a)}</h2></div>
          <div class="bsx-count">${C(t)}</div>
        </div>
        <div class="bsx-rows">${r}</div>
      </aside>
      <section class="bsx-detail">${o}</section>
    </div>`}function v(e,a,t,{textarea:r=!1,rows:o=3,type:n="text",placeholder:i=""}={}){let d=C(t??""),s=`bsx-${a}`;return r?`<div class="bsx-field"><label for="${s}">${C(e)}</label><textarea id="${s}" name="${C(a)}" rows="${o}">${d}</textarea></div>`:`<div class="bsx-field"><label for="${s}">${C(e)}</label><input id="${s}" name="${C(a)}" type="${C(n)}" value="${d}" placeholder="${C(i)}" autocomplete="off" /></div>`}function me(e){let a=Number(e);return!Number.isFinite(a)||a<=0?"—":new Date(a).toLocaleString("zh-CN",{hour12:!1})}function be(){return new Promise(e=>{let a=document.createElement("input");a.type="file",a.accept="application/json,.json",a.hidden=!0,a.addEventListener("change",()=>{let t=a.files?.[0]||null;a.remove(),e(t)}),a.addEventListener("cancel",()=>{a.remove(),e(null)}),document.body.appendChild(a),a.click()})}async function ge(e){let a=await e.text();try{return JSON.parse(a)}catch(t){throw new Error(`JSON 解析失败：${b(t)}`)}}function xe(e,a){return`${String(e||"").trim().replace(/[\\/:*?"<>|]+/g,"-").slice(0,80)||a}.json`}function re(e,a){let t=e.querySelector(a);return t instanceof HTMLInputElement||t instanceof HTMLTextAreaElement||t instanceof HTMLSelectElement?t.value:""}function V(e,a=""){return`<div class="bsx-empty"><b>${C(e)}</b>${a?`<span>${C(a)}</span>`:""}</div>`}function ne(e){return`<div class="bsx-error">读取失败：${C(b(e))}</div>`}function fe(e){let a=ee(`api/characters/${encodeURIComponent(e)}/avatar`);return`${a}${a.includes("?")?"&":"?"}v=${Date.now()}`}function Oe(e){return String(e||"").split(/\r?\n/).map(a=>a.trim()).filter(Boolean)}function he(e,a){let t=String(e||"").trim();if(!t)return a;try{return JSON.parse(t)}catch(r){throw new Error(`JSON 格式错误：${b(r)}`)}}var Ce=["alloy","echo","fable","onyx","nova","shimmer"];function et(e){let a=e&&!Ce.includes(e)?[e,...Ce]:Ce;return['<option value="">跟随全局</option>'].concat(a.map(t=>`<option value="${t}"${t===e?" selected":""}>${t}</option>`)).join("")}async function tt(e){if(!e||!/^image\//.test(e.type))throw new Error("请选择图片文件");let a=URL.createObjectURL(e);try{let t=await new Promise((s,u)=>{let x=new Image;x.onload=()=>s(x),x.onerror=()=>u(new Error("图片读取失败")),x.src=a}),o=Math.min(1,1024/Math.max(t.naturalWidth,t.naturalHeight)),n=document.createElement("canvas");n.width=Math.max(1,Math.round(t.naturalWidth*o)),n.height=Math.max(1,Math.round(t.naturalHeight*o));let i=n.getContext("2d");if(!i)throw new Error("浏览器无法处理图片");i.drawImage(t,0,0,n.width,n.height);let d=await new Promise(s=>n.toBlob(s,"image/png"));if(!d)throw new Error("图片转 PNG 失败");return d}finally{URL.revokeObjectURL(a)}}var _=T,G={scopes:null,groupIds:null},at=new Map;function Mt(e){let a=at.get(e);return a||(a={scopeKey:"",status:"",records:[],record:null,isNew:!1,graph:null,showGraph:!1,loadedFor:""},at.set(e,a)),a}function Lt(e){return e.characterId?`character:${e.characterId}`:e.worldId?`world:${e.worldId}`:`group:${e.groupId||""}`}function Rt(e,a){return e?a.characterId?String(e.character_id||"")===a.characterId:a.worldId?e.type==="world"&&String(e.world_id||"")===a.worldId:a.groupId?e.type==="group"&&String(e.group_id||"")===a.groupId:!1:!1}async function ot(e=!1){if(G.scopes&&!e)return;let[a,t]=await Promise.all([y("api/memory/overview?all=true"),y("api/groups").catch(()=>null)]);G.scopes=a.scopes||[],G.groupIds=t?new Set(t.map(r=>r.id)):null}function U(e){let a={character:0,chat:1,group_member:2,group:0,world:0};return(G.scopes||[]).filter(t=>!(!Rt(t.scope,e)||t.scope.type==="group_member"&&G.groupIds&&t.scope.group_id&&!G.groupIds.has(String(t.scope.group_id)))).sort((t,r)=>(a[t.scope.type]??9)-(a[r.scope.type]??9))}function st(e,a){let t=new URLSearchParams;t.set("scope_type",e.type);for(let r of["character_id","chat_id","group_id","world_id"]){let o=e[r];typeof o=="string"&&o&&t.set(r,o)}return a&&t.set("status",a),t.toString()}function Ht(e){return{active:"有效",superseded:"已被取代",archived:"已归档"}[e||""]||e||"有效"}function rt(e){if(!e)return"";let a=new Date(Number(e));if(Number.isNaN(a.getTime()))return"";let t=r=>String(r).padStart(2,"0");return`${a.getFullYear()}-${t(a.getMonth()+1)}-${t(a.getDate())}T${t(a.getHours())}:${t(a.getMinutes())}`}function nt(e){let a=String(e||"").trim();if(!a)return null;let t=Date.parse(a);return Number.isFinite(t)?t:null}function dt(e,a){return a.find(t=>JSON.stringify(t.scope)===e.scopeKey)||null}function it(e,a){let t=e.scope,r=` ${e.count??0}`;if(t.type==="character")return`个人${r}`;if(t.type==="group")return`群共享${r}`;if(t.type==="world")return`世界共享${r}`;if(t.type==="chat")return`会话${a&&e.label?` · ${e.label}`:""}${r}`;if(t.type==="group_member"){let o=String(e.label||"群像"),n=o.indexOf("@");return`${n>=0?o.slice(n+1).trim():o}${r}`}return`${e.label||t.type}${r}`}function Ct(e){return{relationship:"#b85c5c",task:"#b08948",item:"#5c8b6a",event:"#6b6f9e",state:"#7b6a9e",entity:"#8a7a66",character:"#3d3a34"}[e]||"#7d776d"}function Ot(e){let a=e.nodes||[];if(a.length<=1)return'<div class="bsx-note">这个作用域还没有足够的记忆画图。</div>';let t=760,r=420,o=t/2,n=r/2,i=a.filter(p=>p.kind!=="character"&&p.kind!=="entity"),d=a.filter(p=>p.kind==="entity"),s=new Map;i.forEach((p,M)=>{let O=Math.PI*2*M/Math.max(1,i.length)-Math.PI/2;s.set(p.id,{x:o+Math.cos(O)*135,y:n+Math.sin(O)*135})});let u=new Map;d.forEach((p,M)=>{let O=Math.PI*2*M/Math.max(1,d.length)-Math.PI/2+.18;u.set(p.id,{x:o+Math.cos(O)*235,y:n+Math.sin(O)*235})});let x=p=>p==="root"?{x:o,y:n}:s.get(p)||u.get(p)||{x:o,y:n},k=(e.edges||[]).map(p=>{let M=x(p.source),O=x(p.target),Q=p.kind==="subject";return`<g><line x1="${M.x}" y1="${M.y}" x2="${O.x}" y2="${O.y}" stroke="${Q?"rgba(61,58,52,.22)":"rgba(61,58,52,.42)"}" stroke-width="${Q?1:1.6}"><title>${_(p.label)}</title></line></g>`}).join(""),E=a.map(p=>{let M=x(p.id),O=p.id==="root",Q=O?34:p.kind==="entity"?20:23,yt=Ct(p.kind),vt=_(p.label.length>12?`${p.label.slice(0,12)}…`:p.label);return`<g class="bsx-graph-node"${p.record_id?` data-mem-graph-record="${_(p.record_id)}"`:""} transform="translate(${M.x} ${M.y})" style="cursor:${p.record_id?"pointer":"default"}">
      <circle r="${Q}" fill="${yt}" opacity="${O?.95:.82}" stroke="rgba(255,255,255,.7)" stroke-width="2"><title>${_(p.detail||p.label)}</title></circle>
      <text y="${Q+15}" text-anchor="middle" font-size="${O?13:11}" fill="#3d3a34">${vt}</text>
    </g>`}).join("");return`<div class="bsx-note" style="display:flex;justify-content:space-between;gap:10px;align-items:center"><span>${["relationship","task","item","event","state","fact"].map(p=>`${{relationship:"关系",task:"任务",item:"物品",event:"事件",state:"状态",fact:"事实"}[p]} ${e.counts[p]||0}`).join(" · ")}</span><span class="dim">点节点跳到对应记忆</span></div>
    <div style="overflow:auto;border:1px solid var(--line);border-radius:14px;background:rgba(255,255,255,.35);margin-bottom:12px">
      <svg viewBox="0 0 ${t} ${r}" style="width:100%;min-width:560px;display:block">${k}${E}</svg>
    </div>`}function jt(e,a,t){let r=["fact","event","relationship","promise","preference","secret","world_state","summary"],o=[["active","有效"],["superseded","已被取代"],["archived","已归档"]],n=(e.audit||[]).slice(-6).reverse();return`
    <form class="bsx-form" data-form="memory" autocomplete="off" style="margin-top:12px;padding-top:12px;border-top:1px dashed var(--line)">
      <div class="bsx-detail-head">
        <div><h3>${_(a?"新增记忆":"编辑记忆")}</h3><span class="sub">${_(e.id||"尚未保存")}</span></div>
        <div class="bsx-actions">
          ${a?"":`<button class="bsx-btn" type="button" data-act="mem-archive">${e.status==="archived"?"恢复":"归档"}</button>`}
          ${a?"":'<button class="bsx-btn danger" type="button" data-act="mem-purge">隐私删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-grid">
        <div class="bsx-field"><label for="bsx-memory-kind">类型</label><select id="bsx-memory-kind" name="kind">${r.map(i=>`<option value="${i}" ${e.kind===i?"selected":""}>${i}</option>`).join("")}</select></div>
        <div class="bsx-field"><label for="bsx-memory-status">状态</label><select id="bsx-memory-status" name="status">${o.map(([i,d])=>`<option value="${i}" ${(e.status||"active")===i?"selected":""}>${d}</option>`).join("")}</select></div>
        ${v("主体","subject",e.subject||"")}
        ${v("重要度 0-100","importance",e.importance??50,{type:"number"})}
        ${v("可信度 0-1","confidence",e.confidence??.8,{type:"number"})}
        ${v("生效开始","valid_from_ms",rt(e.valid_from_ms),{type:"datetime-local"})}
        ${v("生效结束","valid_to_ms",rt(e.valid_to_ms),{type:"datetime-local"})}
        <div class="bsx-field"><label for="bsx-memory-visibility">可见性</label><select id="bsx-memory-visibility" name="visibility">${[["shared","shared · 作用域内公开"],["private","private · 指定角色"],["faction","faction · 指定阵营/角色"],["character_only","character_only · 仅所属角色"]].map(([i,d])=>`<option value="${i}" ${(e.visibility||"shared")===i?"selected":""}>${d}</option>`).join("")}</select></div>
        ${v("可见角色/阵营（逗号分隔）","visible_to",(e.visible_to||[]).join(", "),{placeholder:"lyra, night-watch"})}
      </div>
      ${v("正文","text",e.text||"",{textarea:!0,rows:5})}
      ${v("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      ${v("覆盖的旧记忆 id（逗号分隔）","supersedes",(e.supersedes||[]).join(", "))}
      ${v("来源 source（JSON，可修正）","source",JSON.stringify(e.source||{},null,2),{textarea:!0,rows:4})}
      <p class="bsx-note">所属作用域 ${_(t?`${t.type}${t.group_id?` · 群 ${t.group_id}`:""}`:"—")}。有效期留空表示永久有效；归档记录保留审计但不再召回。</p>
      <p class="bsx-note">现实时钟 created_at ${_(me(e.created_at_ms))} · updated_at ${_(me(e.updated_at_ms))}。</p>
      ${n.length?`<div class="bsx-note"><b>最近审计</b>${n.map(i=>`<div>${_(i.action)} · ${_(i.actor||"system")} · ${_(me(i.at_ms))}${i.note?` · ${_(i.note)}`:""}</div>`).join("")}</div>`:""}
    </form>`}function ct(e,a){if(e.scopeKey&&a.some(r=>JSON.stringify(r.scope)===e.scopeKey))return;let t=a.find(r=>Number(r.count||0)>0)||a[0];e.scopeKey=t?JSON.stringify(t.scope):"",e.record=null,e.isNew=!1,e.graph=null,e.showGraph=!1}function F(e,a,t,r){if(!r.length){e.innerHTML=V(a.characterId?"这个角色还没有记忆作用域":a.worldId?"这本世界书还没有世界记忆作用域":"这个群像还没有群记忆","先在舞台里聊几句，长期记忆会按作用域沉淀在这里。");return}let o=dt(t,r),n=o?.scope||null,i=r.length===1,d=i?"":`
    <div class="bsx-chips" role="tablist" aria-label="记忆作用域">
      ${r.map(S=>`
        <button class="bsx-chip ${JSON.stringify(S.scope)===t.scopeKey?"active":""}" type="button" role="tab" aria-selected="${JSON.stringify(S.scope)===t.scopeKey?"true":"false"}" data-mem-scope="${_(JSON.stringify(S.scope))}">${_(it(S,i))}</button>`).join("")}
    </div>`,s=t.records||[],u=[["","全部状态"],["active","有效"],["superseded","已被取代"],["archived","已归档"]],x=s.length?s.map(S=>`
      <button class="bsx-card ${t.record?.id===S.id?"active":""}" type="button" data-mem-record="${_(S.id)}" style="text-align:left;width:100%;cursor:pointer">
        <header><b>${_(S.kind||"fact")}</b><span>${_(String(S.importance??0))} 重要度 · ${_(Ht(S.status))}</span></header>
        <p>${_(S.text||"")}</p>
        <div class="meta">${(S.tags||[]).map(p=>`<span class="bsx-tag">${_(p)}</span>`).join("")}${S.audit?.length?`<span class="bsx-tag">审计 ${S.audit.length}</span>`:""}</div>
      </button>`).join(""):V("这个作用域还没有记忆","聊过几句后，长期记忆会沉淀在这里，可检查、编辑或删除。"),k=t.record?jt(t.record,t.isNew,n):'<p class="bsx-note">选择一条记忆进行编辑，或新增一条。</p>',E=a.characterId?`记忆${a.title?` · ${a.title}`:""}`:a.worldId?`世界记忆${a.title?` · ${a.title}`:""}`:`群记忆${a.title?` · ${a.title}`:""}`;e.innerHTML=`
    <div class="bsx-detail-head">
      <div><h3>${_(E)}</h3><span class="sub">${_(o?`${i?o.label||o.scope.type:it(o,!1).replace(/\s\d+$/,"")}`:"记忆")} · 按作用域隔离 · 有有效期 · 归档不物理删除</span></div>
      <div class="bsx-actions">
        <select class="bsx-select" data-mem-status aria-label="按状态筛选">${u.map(([S,p])=>`<option value="${S}" ${t.status===S?"selected":""}>${p}</option>`).join("")}</select>
        <button class="bsx-btn" type="button" data-act="mem-graph">${t.showGraph?"收起图谱":"看图谱"}</button>
        <button class="bsx-btn primary" type="button" data-act="mem-new">新增记忆</button>
      </div>
    </div>
    ${d}
    ${t.showGraph&&t.graph?Ot(t.graph):""}
    <div class="bsx-cards">${x}</div>
    ${k}`}async function ie(e,a,t){await ot(!0);let r=U(a);ct(t,r),await lt(t,r),F(e,a,t,r)}async function lt(e,a){let t=dt(e,a);if(!t){e.records=[],e.loadedFor="";return}let r=await y(`api/memory?${st(t.scope,e.status)}`);e.records=r.records||[],e.loadedFor=`${e.scopeKey}|${e.status}`}function Nt(e,a,t){if(e.dataset.memBound)return;e.dataset.memBound="1";let r=()=>{try{return t.scopeKey?JSON.parse(t.scopeKey):null}catch{return null}};e.addEventListener("click",async o=>{let n=o.target,i=n.closest("[data-mem-scope]");if(i&&e.contains(i)){try{t.scopeKey=i.dataset.memScope||"",t.record=null,t.isNew=!1,t.graph=null,t.showGraph=!1,t.loadedFor="",await ie(e,a,t)}catch(x){c(b(x),!0)}return}let d=n.closest("[data-mem-record]");if(d&&e.contains(d)){t.record=t.records.find(x=>x.id===d.dataset.memRecord)||null,t.isNew=!1,F(e,a,t,U(a));return}let s=n.closest("[data-mem-graph-record]");if(s&&e.contains(s)){t.record=t.records.find(x=>x.id===s.dataset.memGraphRecord)||null,t.isNew=!1,t.record&&F(e,a,t,U(a));return}let u=n.closest("[data-act]")?.dataset.act;if(u==="mem-graph"){if(t.showGraph){t.showGraph=!1,F(e,a,t,U(a));return}let x=r();if(!x)return;try{t.graph=await y(`api/memory/graph?${st(x,t.status)}`),t.showGraph=!0,F(e,a,t,U(a))}catch(k){c(`读取记忆图谱失败：${b(k)}`,!0)}}if(u==="mem-new"){let x=r();if(!x)return;t.record={id:"",scope:x,kind:"fact",text:"",importance:50,confidence:.8,visibility:"shared",visible_to:[],tags:[]},t.isNew=!0,F(e,a,t,U(a))}if(u==="mem-archive"&&t.record?.id){let x=t.record.status!=="archived";try{let k=await L("api/memory/archive",{scope:r(),id:t.record.id,archived:x,reason:x?"后台手动归档":"后台手动恢复"});t.record=k.record||k,await ie(e,a,t),c(x?"记忆已归档，不再参与召回":"记忆已恢复")}catch(k){c(b(k),!0)}}if(u==="mem-purge"&&t.record?.id){if(!await N("隐私删除会物理移除这条记忆，并清掉同作用域覆盖链里的 id，不能撤销。继续？",{title:"隐私删除",confirmLabel:"永久删除"}))return;try{await L("api/memory/purge",{scope:r(),id:t.record.id,reason:"后台隐私删除"}),t.record=null,await ie(e,a,t),c("记忆已隐私删除")}catch(x){c(b(x),!0)}}}),e.addEventListener("change",async o=>{let n=o.target;if(n.matches("[data-mem-status]")){t.status=String(n.value||""),t.record=null,t.graph=null,t.showGraph=!1,t.loadedFor="";try{await ie(e,a,t)}catch(i){c(b(i),!0)}}}),e.addEventListener("submit",async o=>{let n=o.target;if(n.dataset.form!=="memory")return;o.preventDefault();let i=new FormData(n),d;try{let p=JSON.parse(String(i.get("source")||"{}"));if(!p||typeof p!="object"||Array.isArray(p)){c("来源 source 必须是 JSON 对象",!0);return}d=p}catch(p){c(`来源 source 不是合法 JSON：${b(p)}`,!0);return}let s=Number(i.get("confidence")??.8),u=Number(i.get("importance")??50),x=nt(i.get("valid_from_ms")),k=nt(i.get("valid_to_ms"));if(x!==null&&k!==null&&k<=x){c("生效结束必须晚于生效开始",!0);return}let E=r(),S={...t.record,id:t.record?.id||"",scope:E||void 0,kind:String(i.get("kind")||"fact"),status:String(i.get("status")||"active"),subject:String(i.get("subject")||"").trim()||null,text:String(i.get("text")||"").trim(),importance:Math.max(0,Math.min(100,Number.isFinite(u)?u:50)),confidence:Math.max(0,Math.min(1,Number.isFinite(s)?s:.8)),visibility:String(i.get("visibility")||"shared"),visible_to:String(i.get("visible_to")||"").split(",").map(p=>p.trim()).filter(Boolean),tags:String(i.get("tags")||"").split(",").map(p=>p.trim()).filter(Boolean),supersedes:String(i.get("supersedes")||"").split(",").map(p=>p.trim()).filter(Boolean),valid_from_ms:x,valid_to_ms:k,source:d};try{let p=S.id?await B(`api/memory/${encodeURIComponent(S.id)}`,S):await L("api/memory",S);t.record=p.record||p,t.isNew=!1,await ie(e,a,t),c("记忆已保存")}catch(p){c(b(p),!0)}})}async function we(e,a){let t=Mt(Lt(a));e.innerHTML='<div class="bsx-loading">读取记忆…</div>';try{await ot();let r=U(a);ct(t,r),t.scopeKey&&t.loadedFor!==`${t.scopeKey}|${t.status}`&&await lt(t,r),F(e,a,t,r)}catch(r){e.innerHTML=ne(r)}Nt(e,a,t)}var $=T,m={chats:[],selected:null,data:null,error:""};function $e(e){return`${e.kind}:${e.group_id||e.character_id||e.owner||""}:${e.chat_id||e.chat}`}function pt(e){return e?{kind:e.kind||"",owner:e.group_id||e.character_id||e.owner||"",chat:e.chat_id||e.chat||"",title:e.title||e.chat_id||e.chat||""}:null}function ke(e,a=""){return e?e.kind==="group"?`api/groups/${encodeURIComponent(e.owner)}/chats/${encodeURIComponent(e.chat)}/state${a}`:`api/chats/${encodeURIComponent(e.owner)}/${encodeURIComponent(e.chat)}/state${a}`:""}function je(e){let a=String(e.kind||"character"),t=String(e.group_id||e.character_id||e.owner||"");return Ye(a,t)}function It(){let e=m.chats.filter(a=>q(je(a)));return e.length?ae(e,je,a=>{let t=a.group_id||a.character_id||"";return`
      <button class="bsx-row ${m.selected&&$e(a)===$e(m.selected)?"active":""}" type="button"
        data-scene-kind="${$(a.kind)}" data-scene-owner="${$(t)}" data-scene-chat="${$(a.chat_id)}"
        data-scene-title="${$(a.title||a.chat_id)}">
        <span class="bsx-avatar">${$(j(a.owner_name||t))}</span>
        <span class="bsx-row-text"><b>${$(a.title||a.chat_id)}</b><small>${$(a.owner_name||t)}</small></span>
      </button>`}):H()?V(`${H()} 还没有会话场景`,"场景跟着会话走；切换「全部世界」能看到其它世界，或回舞台开一场。"):V("还没有可编辑的会话，先在舞台里聊一句")}function K(e,a,t,r,{type:o="text",textarea:n=!1}={}){let i=`belief-${a}-${Math.random().toString(36).slice(2,8)}`,d=n?`<textarea id="${i}" data-belief-key="${$(a)}" rows="2">${$(r||"")}</textarea>`:`<input id="${i}" data-belief-key="${$(a)}" type="${$(o)}" value="${$(r??"")}" autocomplete="off" />`;return`<div class="bsx-field"><label for="${i}">${$(t)}</label>${d}</div>`}function bt(e={}){return`
    <article class="bsx-card" data-belief>
      <header><b>角色认知</b><button class="bsx-btn danger" type="button" data-act="belief-del">移除</button></header>
      <div class="bsx-grid">
        ${K(e,"actor_id","持有者 id",e.actor_id)}
        ${K(e,"target_id","认知对象 id",e.target_id)}
        ${K(e,"attitude","态度",e.attitude,{textarea:!0})}
        ${K(e,"trust","信任 -100…100",e.trust??0,{type:"number"})}
      </div>
      ${K(e,"knows","认为对方知道（逗号分隔）",(e.knows||[]).join("，"))}
      ${K(e,"notes","备注",e.notes,{textarea:!0})}
    </article>`}function At(e){let a=Array.isArray(e.causal)?e.causal:[],t=Array.isArray(e.offscreen)?e.offscreen:[],r=Array.isArray(e.plans)?e.plans:[],o=s=>s.kind==="reaction"?`${s.from||"?"} → ${s.to||"?"}`:s.source==="director"||s.kind==="director"?"导演调度":"玩家 → 在场",n=a.length?a.slice().reverse().map(s=>`<li><b>第 ${$(s.turn)} 拍</b> <span class="sub">${$(o(s))}</span> · 因：${$(s.cause||"—")} → 果：${$(s.effect||"未落地")} <span class="sub">${s.status==="open"?"待续":"已闭合"}</span></li>`).join(""):'<li class="bsx-note">还没有因果记录；下一拍生成后自动积累。</li>',i=t.length?t.slice().reverse().map(s=>`<li><b>${$(s.name||"?")}</b> · ${$(s.action||"—")}${s.intent?` → 打算：${$(s.intent)}`:""}</li>`).join(""):'<li class="bsx-note">导演还没有写角色暗线；打开导演后，没开口的角色也会推进自己的事。</li>',d=r.length?r.map(s=>`<li><b>${$(s.name||"?")}</b> · 目标：${$(s.goal||"—")} · 这一步：${$(s.current_step||"—")}${s.blocker?` · 卡点：${$(s.blocker)}`:""} <span class="sub">${$(s.status||"active")} · 第 ${$(s.updated_turn)} 拍</span></li>`).join(""):'<li class="bsx-note">还没有角色计划；导演写出暗线后会自动沉淀。</li>';return`<div class="bsx-card" style="margin-bottom:10px">
    <header><b>因果链 · 暗线 · 计划</b><span class="sub">只读 · 存在聊天 header</span></header>
    <div class="bsx-grid">
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">最近因果</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${n}</ul></div>
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">角色暗线</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${i}</ul></div>
      <div style="grid-column:1/-1"><div class="bsx-detail-head"><h3 style="font-size:14px">角色当前计划</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${d}</ul></div>
    </div>
  </div>`}function zt(){if(!m.selected)return V("从左侧选择一个会话");if(m.error)return`<div class="bsx-error">${$(m.error)}</div>`;if(!m.data)return'<div class="bsx-loading">读取本场状态…</div>';let e=m.data.scene||{},a=Number.isFinite(Number(e.day))&&e.day!==null&&e.day!==""?e.day:"",t=m.data.beliefs||[];return`
    <div class="bsx-detail-head">
      <div><h3>${$(m.selected.title||m.selected.chat)}</h3><span class="sub">${$(m.selected.kind==="group"?"群聊":"单聊")} · ${$(m.selected.owner)} / ${$(m.selected.chat)} · 只在生成本场时注入</span></div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="scene-refresh">重新读取</button>
        <button class="bsx-btn" type="button" data-act="scene-extract">从最近对话推断</button>
        <button class="bsx-btn primary" type="button" data-act="scene-save">保存本场状态</button>
      </div>
    </div>
    <div class="bsx-note">场景状态和角色认知存在聊天 header 里，会跟着分支、导出和恢复一起走。角色认知只注入对应角色自己的提示词。</div>
    ${At(m.data)}
    <div class="bsx-card" style="margin-bottom:10px">
      <header><b>场景图</b><button class="bsx-btn" type="button" data-act="scene-image">${e.image_url?"重新生成":"按本场状态生成"}</button></header>
      ${e.image_url?`<img src="${$(ee(e.image_url))}" alt="本场场景图" style="width:100%;border-radius:8px;display:block" />`:'<p class="bsx-note" style="margin:0">还没有场景图。生成时会读取地点、在场、最近事件和补充，不需要再写提示词。</p>'}
    </div>
    <form class="bsx-form" data-scene-form autocomplete="off">
      <div class="bsx-grid">
        ${v("地点","scene-location",e.location||"",{placeholder:"北境旅店 · 二楼"})}
        ${v("在场角色 id（逗号分隔）","scene-present",(e.present||[]).join("，"))}
      </div>
      ${v("最近发生（一行一条）","scene-events",(e.recent_events||[]).join(`
`),{textarea:!0,rows:4})}
      ${v("补充","scene-notes",e.notes||"",{textarea:!0,rows:3})}
      <div class="bsx-detail-head" style="margin:4px 0 0">
        <div><h3 style="font-size:15px">角色认知</h3><span class="sub">每个角色只看得到自己的那一份</span></div>
        <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="belief-add">新增认知</button></div>
      </div>
      <div class="bsx-cards" data-beliefs>${t.length?t.map(bt).join(""):'<div class="bsx-empty">还没有角色认知</div>'}</div>
    </form>`}function oe(e){e.innerHTML=D({kicker:"World · Scene",title:"会话场景",count:`${m.chats.length} 个会话`,rows:It(),detail:zt()})}async function gt(e){e.innerHTML='<div class="bsx-loading">读取会话…</div>',await Qe();let a=await y("api/chats/recent?limit=100");m.chats=(Array.isArray(a)?a:[]).filter(t=>t.kind==="character"||t.kind==="group").filter(t=>q(je(t))),m.selected&&(m.selected=pt(m.chats.find(t=>$e(t)===$e(m.selected)))),!m.selected&&m.chats.length&&(m.selected=pt(m.chats[0])),m.data=null,m.error="",oe(e),m.selected&&await ve(e,m.selected)}async function ve(e,a){m.error="",m.data=null,oe(e);try{m.data=await y(ke(a))}catch(t){m.error=b(t)}oe(e)}function ye(e,a){let t=e.querySelector(`[name="${a}"]`);return t instanceof HTMLInputElement||t instanceof HTMLTextAreaElement||t instanceof HTMLSelectElement?t.value.trim():""}function ut(e){return String(e||"").split(/[,，、\n]+/).map(a=>a.trim()).filter(Boolean)}function Bt(e){return String(e||"").split(/\n+/).map(a=>a.trim()).filter(Boolean)}async function mt(e){let a=e.querySelector("[data-scene-form]");if(!a||!m.selected)return!1;let t=[...a.querySelectorAll("[data-belief]")].map(o=>{let n=d=>{let s=o.querySelector(`[data-belief-key="${d}"]`);return s instanceof HTMLInputElement||s instanceof HTMLTextAreaElement?s.value:""},i=Number(n("trust"));return{actor_id:String(n("actor_id")).trim(),target_id:String(n("target_id")).trim(),attitude:String(n("attitude")).trim(),trust:Number.isFinite(i)?i:0,knows:ut(n("knows")),notes:String(n("notes")).trim()}}).filter(o=>o.actor_id&&o.target_id),r={scene:{location:ye(a,"scene-location"),present:ut(ye(a,"scene-present")),recent_events:Bt(ye(a,"scene-events")),notes:ye(a,"scene-notes"),image_url:m.data?.scene?.image_url??null},beliefs:t};try{return m.data=await z("PUT",ke(m.selected),r),m.error="",oe(e),c("本场状态已保存"),!0}catch(o){return c(b(o),!0),!1}}function xt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async a=>{let t=a.target,r=t.closest("[data-scene-kind]");if(r){let n=r.dataset.sceneKind||"",i=r.dataset.sceneOwner||"",d=r.dataset.sceneChat||"",s=r.dataset.sceneTitle||d;m.selected={kind:n,owner:i,chat:d,title:s},await ve(e,m.selected);return}let o=t.closest("[data-act]")?.dataset.act;if(o==="scene-refresh"){m.selected&&await ve(e,m.selected);return}if(o==="belief-add"){let n=e.querySelector("[data-beliefs]");if(!n)return;n.querySelector(".bsx-empty")&&(n.innerHTML=""),n.insertAdjacentHTML("beforeend",bt());return}if(o==="belief-del"){t.closest("[data-belief]")?.remove();return}if(o==="scene-extract"){if(!m.selected)return;let n=t.closest("[data-act]");n&&(n.disabled=!0);try{m.data=await z("POST",ke(m.selected,"/extract"),{limit:20}),m.error="",oe(e),c("已推断，确认后点保存")}catch(i){c(b(i),!0)}finally{n?.isConnected&&(n.disabled=!1)}return}if(o==="scene-image"){if(!m.selected)return;let n=t.closest("[data-act]");n&&(n.disabled=!0);try{if(!await mt(e))return;c("正在按本场状态生成场景图…");let i=await z("POST",ke(m.selected,"/image"),{});c(i.url?"场景图已生成并写回本场状态":"场景图已生成"),await ve(e,m.selected)}catch(i){c(`生成场景图失败：${b(i)}`,!0)}finally{n?.isConnected&&(n.disabled=!1)}return}o==="scene-save"&&await mt(e)}))}var h=T,l={list:[],card:null,selected:"",view:"detail"},ce={};async function Pt(){if(!Object.keys(ce).length)try{let e=await y("api/actors");for(let a of e)a.world_id&&(ce[a.id]=a.world_id)}catch(e){console.warn("可选数据读取失败，角色暂不显示所属世界",e)}}function Jt(e){let a=!e.id,t=e.has_avatar&&e.id?`<img src="${h(fe(e.id))}" alt="">`:h(j(e.name));return`
    <form class="bsx-form" data-form="character" autocomplete="off">
      <div class="bsx-detail-head">
        <div><h3>${h(a?"新角色":e.name||"未命名")}</h3><span class="sub">${h(a?"保存后写入角色库":`ID · ${e.id}`)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="char-new">新建</button>
          ${a?"":'<button class="bsx-btn danger" type="button" data-act="char-delete">删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-avatar-editor">
        <span class="bsx-avatar" data-role="char-avatar-preview">${t}</span>
        <div class="bsx-avatar-copy">
          <b>角色主头像</b>
          <small>${a?"先保存角色，再上传头像。":"支持 PNG/JPEG/WebP，浏览器会转成 1024 以内的 PNG；上传后聊天使用主头像，清空后回到默认头像。"}</small>
          <div class="bsx-avatar-actions">
            <button class="bsx-btn" type="button" data-act="char-avatar-pick" ${a?"disabled":""}>选择图片</button>
            <button class="bsx-btn danger" type="button" data-act="char-avatar-clear" ${e.has_custom_avatar&&!a?"":"hidden"}>恢复默认</button>
          </div>
        </div>
        <input type="file" data-role="char-avatar-input" accept="image/png,image/jpeg,image/webp" hidden>
      </div>
      <div class="bsx-grid">
        ${v("名称","name",e.name)}
        ${v("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      </div>
      <div class="bsx-field"><label for="bsx-character-voice">朗读音色</label><select id="bsx-character-voice" name="voice">${et(e.voice||"")}</select></div>
      ${v("描述","description",e.description,{textarea:!0,rows:4})}
      ${v("人格","personality",e.personality,{textarea:!0,rows:3})}
      ${v("场景","scenario",e.scenario,{textarea:!0,rows:3})}
      ${v("开场白","first_mes",e.first_mes,{textarea:!0,rows:3})}
      <details class="bsx-more">
        <summary>进阶设定：提示词与开场变体</summary>
        <div class="bsx-more-body">
          ${v("系统提示","system_prompt",e.system_prompt,{textarea:!0,rows:3})}
          ${v("后置指令","post_history_instructions",e.post_history_instructions,{textarea:!0,rows:3})}
          ${v("备选开场（每行一条）","alternate_greetings_text",(e.alternate_greetings||[]).join(`
`),{textarea:!0,rows:3})}
          ${v("群专用开场（每行一条）","group_only_greetings_text",(e.group_only_greetings||[]).join(`
`),{textarea:!0,rows:3})}
          ${v("对话示例","mes_example",e.mes_example,{textarea:!0,rows:4})}
          ${v("补充说明","creator_notes",e.creator_notes,{textarea:!0,rows:3})}
        </div>
      </details>
      <details class="bsx-more">
        <summary>开发者配置：世界书条目 / 正则脚本 / 深度提示（谨慎修改）</summary>
        <div class="bsx-more-body">
          <p class="bsx-note">这些是角色卡里的结构化配置，不是聊天记录等运行数据：内嵌世界书会并入该角色可用世界书，正则脚本在生成与编辑时改写文本，深度提示按深度插入提示词。普通创作不用填；修改前建议先备份角色卡。</p>
          <div class="bsx-grid">
            ${v("创作者","creator",e.creator)}
            ${v("版本","character_version",e.character_version)}
          </div>
          ${v("内嵌世界书 JSON（对象，entries 条目数组）","character_book_json",e.character_book?JSON.stringify(e.character_book,null,2):"",{textarea:!0,rows:4})}
          ${v("正则脚本 JSON 数组（find / replace / placement / enabled / promptOnly / minDepth / maxDepth / runOnEdit）","regex_scripts_json",JSON.stringify(e.regex_scripts||[],null,2),{textarea:!0,rows:4})}
          ${v("深度提示 JSON（depth / role / prompt）","depth_prompt_json",e.depth_prompt?JSON.stringify(e.depth_prompt,null,2):"",{textarea:!0,rows:3})}
        </div>
      </details>
    </form>`}function Se(e){let t=(l.list||[]).filter(s=>q(ce[s.id])),r=t.length?ae(t,s=>ce[s.id]||"",s=>`
      <button class="bsx-row ${s.id===l.selected?"active":""}" type="button" data-char="${h(s.id)}">
        <span class="bsx-avatar" data-role="char-row-avatar">${s.has_avatar?`<img src="${h(fe(s.id))}" alt="">`:h(j(s.name))}</span>
        <span class="bsx-row-text"><b>${h(s.name||s.id)}</b><small>${h(Array.from(new Set([...(s.tags||[]).slice(0,2)])).join(" · ")||s.id)}</small></span>
      </button>`):H()?V(`${H()} 还没有角色`,"这个世界的角色要在演员里绑定 world_id；切换「全部世界」能看到其它世界的角色，或直接新建一张卡。"):V("还没有角色","去设定师「成团」生成第一组，或从角色卡导入；新建后会在左侧出现。"),o=!!l.card?.id,n=o&&l.view==="memory"?"memory":"detail",i=o?`<div class="bsx-tabs" role="tablist" aria-label="角色详情">
        <button class="bsx-tab ${n==="detail"?"active":""}" type="button" role="tab" aria-selected="${n==="detail"?"true":"false"}" data-char-view="detail">角色设定</button>
        <button class="bsx-tab ${n==="memory"?"active":""}" type="button" role="tab" aria-selected="${n==="memory"?"true":"false"}" data-char-view="memory">记忆</button>
      </div>`:"",d=l.card?n==="memory"?`${i}<div class="bsx-mem-host" data-role="char-memory"></div>`:`${i}${Jt(l.card)}`:'<div class="bsx-detail-head"><div><h3>角色</h3><span class="sub">角色卡是跨世界素材，出场到哪个世界由演员的世界决定</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="char-new">新建角色</button></div></div>';if(e.innerHTML=D({kicker:"Under World",title:"角色",count:H()?`${t.length} 张 · ${H()}`:`${t.length} 张 · ${new Set(t.map(s=>ce[s.id]).filter(Boolean)).size} 个世界`,rows:r,detail:d}),n==="memory"&&l.card?.id){let s=e.querySelector('[data-role="char-memory"]');s&&we(s,{characterId:l.card.id,title:l.card.name||l.card.id})}}function ft(e,a,t,r=t){let o=h(j(l.card?.name||a)),n=t?`<img src="${h(fe(a))}" alt="">`:o,i=e.querySelector('[data-role="char-avatar-preview"]');i&&(i.innerHTML=n);for(let s of e.querySelectorAll("[data-char]")){if(s.dataset.char!==a)continue;let u=s.querySelector('[data-role="char-row-avatar"]');u&&(u.innerHTML=n)}let d=e.querySelector('[data-act="char-avatar-clear"]');d&&(d.hidden=!r)}async function Ie(e){if(e.innerHTML='<div class="bsx-loading">读取角色库…</div>',await Pt(),l.list=await y("api/characters"),l.card&&!l.list.some(a=>a.id===l.card.id)&&(l.card=null),!l.card&&l.list.length&&(l.selected=l.list[0].id,l.card=await y(`api/characters/${encodeURIComponent(l.selected)}`)),l.card?.id){let a=l.list.find(t=>t.id===l.card.id);l.card.has_avatar=!!a?.has_avatar,l.card.has_custom_avatar=!!a?.has_custom_avatar}Se(e)}function qt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async a=>{let t=a.target,r=t.closest("[data-char-view]");if(r&&e.contains(r)){l.view=r.dataset.charView==="memory"?"memory":"detail",Se(e);return}let o=t.closest("[data-char]");if(o&&e.contains(o)){try{l.selected=o.dataset.char||"",l.card=await y(`api/characters/${encodeURIComponent(l.selected)}`),l.card.has_avatar=!!l.list?.find(i=>i.id===l.selected)?.has_avatar,l.card.has_custom_avatar=!!l.list?.find(i=>i.id===l.selected)?.has_custom_avatar,Se(e)}catch(i){c(b(i),!0)}return}let n=t.closest("[data-act]")?.dataset.act;if(n==="char-avatar-pick"){e.querySelector('[data-role="char-avatar-input"]')?.click();return}if(n==="char-avatar-clear"&&l.card?.id){if(!await N("恢复角色卡自带头像？当前上传的头像会被删除。",{title:"恢复默认头像",confirmLabel:"恢复"}))return;try{await z("DELETE",`api/characters/${encodeURIComponent(l.card.id)}/avatar`),l.list=await y("api/characters");let i=l.list.find(d=>d.id===l.card.id);l.card.has_avatar=!!i?.has_avatar,l.card.has_custom_avatar=!1,ft(e,l.card.id,l.card.has_avatar,!1),c("已恢复默认头像"),window.dispatchEvent(new CustomEvent(Ee.characterAvatarChanged,{detail:{id:l.card.id}}))}catch(i){c(b(i),!0)}return}if(n==="char-new"&&(l.selected="",l.card={name:"新角色",tags:[],has_avatar:!1,has_custom_avatar:!1},Se(e),e.querySelector('input[name="name"]')?.focus()),n==="char-delete"&&l.card?.id){if(!await N(`删除角色「${l.card.name||l.card.id}」？聊天记录会保留。`,{title:"删除角色",confirmLabel:"删除"}))return;try{await z("DELETE",`api/characters/${encodeURIComponent(l.card.id)}`),l.card=null,l.selected="",await Ie(e),c("角色已删除")}catch(i){c(b(i),!0)}}}),e.addEventListener("change",async a=>{let t=a.target.closest('[data-role="char-avatar-input"]');if(!t)return;let r=t.files?.[0];t.value="",r&&await Dt(e,r)}),e.addEventListener("submit",async a=>{let t=a.target;if(t.dataset.form!=="character")return;a.preventDefault();let r=new FormData(t),o={...l.card};for(let n of["name","creator","character_version","description","personality","scenario","first_mes","mes_example","creator_notes","system_prompt","post_history_instructions"])r.has(n)&&(o[n]=String(r.get(n)??""));o.tags=String(r.get("tags")||"").split(",").map(n=>n.trim()).filter(Boolean),o.voice=String(r.get("voice")||"").trim()||null;try{if(r.has("alternate_greetings_text")&&(o.alternate_greetings=Oe(r.get("alternate_greetings_text"))),r.has("group_only_greetings_text")&&(o.group_only_greetings=Oe(r.get("group_only_greetings_text"))),r.has("character_book_json")&&(o.character_book=he(r.get("character_book_json"),null),o.character_book!==null&&(typeof o.character_book!="object"||Array.isArray(o.character_book))))throw new Error("内嵌世界书必须是 JSON 对象（含 entries 数组）");if(r.has("regex_scripts_json")&&(o.regex_scripts=he(r.get("regex_scripts_json"),[]),!Array.isArray(o.regex_scripts)))throw new Error("正则脚本必须是 JSON 数组");if(r.has("depth_prompt_json")&&(o.depth_prompt=he(r.get("depth_prompt_json"),null),o.depth_prompt!==null&&(typeof o.depth_prompt!="object"||Array.isArray(o.depth_prompt))))throw new Error("深度提示必须是 JSON 对象");delete o.has_avatar;let n=typeof o.id=="string"?o.id:"",i=n?await B(`api/characters/${encodeURIComponent(n)}`,o):await L("api/characters",o);l.card=i,l.selected=i.id||"",await Ie(e),c("角色已保存")}catch(n){c(b(n),!0)}}))}async function Dt(e,a){if(!l.card?.id){c("先保存角色，再上传头像",!0);return}try{c("正在处理头像…");let t=await tt(a),r=await fetch(I(`api/characters/${encodeURIComponent(l.card.id)}/avatar`),A({method:"PUT",headers:{"content-type":"image/png"},body:t}));if(!r.ok){let n=await r.json().catch(()=>({}));throw new Error(n.error||`上传失败（${r.status}）`)}l.card.has_avatar=!0,l.card.has_custom_avatar=!0;let o=l.list?.find(n=>n.id===l.card.id);o&&(o.has_avatar=!0),o&&(o.has_custom_avatar=!0),ft(e,l.card.id,!0,!0),c("头像已更新"),window.dispatchEvent(new CustomEvent(Ee.characterAvatarChanged,{detail:{id:l.card.id}}))}catch(t){c(`头像上传失败：${b(t)}`,!0)}}var g={list:[],name:"",book:null,view:"book"};function Ae(e){let a=g.list||[],t=a.length?a.map(i=>`
      <button class="bsx-row ${i.name===g.name?"active":""}" type="button" data-world="${h(i.name)}">
        <span class="bsx-avatar">${h(j(i.name))}</span>
        <span class="bsx-row-text"><b>${h(i.name)}</b><small>${h(String(i.entries??0))} 条设定</small></span>
      </button>`).join(""):V("还没有世界书","可去设定师「世界」生成，或新建一本世界书后添加条目。"),r=g.view==="memory"?"memory":"book",o=g.book?`<div class="bsx-tabs" role="tablist" aria-label="世界书详情">
        <button class="bsx-tab ${r==="book"?"active":""}" type="button" role="tab" aria-selected="${r==="book"?"true":"false"}" data-world-view="book">世界书</button>
        <button class="bsx-tab ${r==="memory"?"active":""}" type="button" role="tab" aria-selected="${r==="memory"?"true":"false"}" data-world-view="memory">世界记忆</button>
      </div>`:"",n=g.book?r==="memory"?`${o}<div class="bsx-mem-host" data-role="world-memory"></div>`:`${o}
      <div class="bsx-detail-head">
        <div><h3>${h(g.name)}</h3><span class="sub">JSON · 保存时按 entries 对象写入</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="world-new">新建</button>
          <button class="bsx-btn" type="button" data-act="world-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="world-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="world-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="world-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">键名是条目 UID，值是世界书条目。可以直接改 JSON；保存前会校验对象结构。</p>
      <textarea class="bsx-json" id="bsx-world-json" name="world-json" aria-label="世界书 entries JSON" data-role="world-json" spellcheck="false">${h(JSON.stringify(g.book.entries||{},null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>世界书</h3><span class="sub">选择左侧世界书，或新建一本</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button></div></div>';if(e.innerHTML=D({kicker:"World",title:"世界书",count:`${a.length} 本`,rows:t,detail:n}),r==="memory"&&g.book&&g.name){let i=e.querySelector('[data-role="world-memory"]');i&&we(i,{worldId:g.name,title:g.name})}}async function se(e){e.innerHTML='<div class="bsx-loading">读取世界书…</div>',g.list=await y("api/worlds");let a=H(),t=!!a&&g.list.some(r=>r.name===a);if(t&&g.name!==a&&(g.name=a,g.book=null),g.name&&!g.list.some(r=>r.name===g.name)&&(g.book=null),!g.book&&g.list.length){let r=t?a:g.list[0].name;g.name=r,g.book=await y(`api/worlds/${encodeURIComponent(g.name)}`)}Ae(e)}function Ut(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async a=>{let t=a.target,r=t.closest("[data-world-view]");if(r&&e.contains(r)){g.view=r.dataset.worldView==="memory"?"memory":"book",Ae(e);return}let o=t.closest("[data-world]");if(o&&e.contains(o)){try{g.name=o.dataset.world||"",g.book=await y(`api/worlds/${encodeURIComponent(g.name)}`),Ae(e)}catch(i){c(b(i),!0)}return}let n=t.closest("[data-act]")?.dataset.act;if(n==="world-import")try{let i=await be();if(!i)return;let d=await ge(i),s=d&&typeof d=="object"&&!Array.isArray(d)?d:null,u=s?s.entries??s:null;if(!u||typeof u!="object"||Array.isArray(u))throw new Error("世界书 JSON 必须是 { entries: {...} } 或条目对象");let x=i.name.replace(/\.json$/i,""),k=String(s?.name||x||"导入世界书").trim();if(g.list?.some(E=>E.name===k)&&!await N(`世界书「${k}」已存在，覆盖？`,{title:"覆盖世界书",confirmLabel:"覆盖"}))return;await L(`api/worlds/${encodeURIComponent(k)}`,{entries:u}),g.name=k,g.book={entries:u},await se(e),c(`世界书「${k}」已导入 ${Object.keys(u).length} 条`)}catch(i){c(`导入世界书失败：${b(i)}`,!0)}if(n==="world-export"&&g.name)try{await te(`api/worlds/${encodeURIComponent(g.name)}/export`,xe(g.name,"world"))}catch(i){c(`导出世界书失败：${b(i)}`,!0)}if(n==="world-new"){let i=await X({title:"新建世界书",message:"世界书名称（会作为文件名）",placeholder:"例如：主线世界",confirmLabel:"创建"});if(!i)return;try{let d=await L(`api/worlds/${encodeURIComponent(i.trim())}`,{entries:{}});g.name=d.name||i.trim(),g.book={entries:{}},await se(e),c("世界书已创建")}catch(d){c(b(d),!0)}}if(n==="world-save"&&g.name)try{let i=re(e,'[data-role="world-json"]')||"{}",d=JSON.parse(i);if(!d||typeof d!="object"||Array.isArray(d))throw new Error("entries 必须是对象");await B(`api/worlds/${encodeURIComponent(g.name)}`,{entries:d}),g.book={entries:d},await se(e),c("世界书已保存")}catch(i){c(b(i),!0)}if(n==="world-delete"&&g.name){if(!await N(`删除世界书「${g.name}」？`,{title:"删除世界书",confirmLabel:"删除"}))return;try{await z("DELETE",`api/worlds/${encodeURIComponent(g.name)}`),g.name="",g.book=null,await se(e),c("世界书已删除")}catch(i){c(b(i),!0)}}}))}var w={list:[],name:"",preset:null};function ht(e){let a=w.list||[],t=a.length?a.map(o=>`
      <button class="bsx-row ${o.name===w.name?"active":""}" type="button" data-preset="${h(o.name)}">
        <span class="bsx-avatar">${h(j(o.name))}</span>
        <span class="bsx-row-text"><b>${h(o.name)}</b><small>${h(String(o.max_context??""))} ctx · ${h(String(o.max_tokens??""))} tokens</small></span>
      </button>`).join(""):V("还没有预设","可新建一份预设，或基于当前配置另存一份方便切换。"),r=w.preset?`
      <div class="bsx-detail-head">
        <div><h3>${h(w.name)}</h3><span class="sub">JSON · 保存后覆盖同名预设</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="preset-new">新建</button>
          <button class="bsx-btn" type="button" data-act="preset-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="preset-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="preset-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="preset-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">这是完整的 GenerationPreset。采样参数、上下文预算、提示词顺序都可以直接改。</p>
      <textarea class="bsx-json" id="bsx-preset-json" name="preset-json" aria-label="预设 JSON" data-role="preset-json" spellcheck="false">${h(JSON.stringify(w.preset,null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>预设</h3><span class="sub">选择左侧预设，或新建一份</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="preset-new">新建预设</button></div></div>';e.innerHTML=D({kicker:"Tone",title:"预设",count:`${a.length} 份`,rows:t,detail:r})}async function de(e){e.innerHTML='<div class="bsx-loading">读取预设…</div>',w.list=await y("api/presets"),w.name&&!w.list.some(a=>a.name===w.name)&&(w.preset=null),!w.preset&&w.list.length&&(w.name=w.list[0].name,w.preset=await y(`api/presets/${encodeURIComponent(w.name)}`)),ht(e)}function Ft(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async a=>{let t=a.target,r=t.closest("[data-preset]");if(r&&e.contains(r)){try{w.name=r.dataset.preset||"",w.preset=await y(`api/presets/${encodeURIComponent(w.name)}`),ht(e)}catch(n){c(b(n),!0)}return}let o=t.closest("[data-act]")?.dataset.act;if(o==="preset-import")try{let n=await be();if(!n)return;let i=await ge(n),d=String(i?.name||n.name.replace(/\.json$/i,"")||"导入预设").trim();if(w.list?.some(u=>u.name===d)&&!await N(`预设「${d}」已存在，覆盖？`,{title:"覆盖预设",confirmLabel:"覆盖"}))return;let s=await L("api/presets/import",{name:d,data:i});w.name=s.name||d,w.preset=await y(`api/presets/${encodeURIComponent(w.name)}`),await de(e),c(`预设「${w.name}」已导入`)}catch(n){c(`导入预设失败：${b(n)}`,!0)}if(o==="preset-export"&&w.name)try{await te(`api/presets/${encodeURIComponent(w.name)}/export`,xe(w.name,"preset"))}catch(n){c(`导出预设失败：${b(n)}`,!0)}if(o==="preset-new"){let n=await X({title:"新建预设",message:"预设名称",placeholder:"例如：我的常用预设",confirmLabel:"创建"});if(!n)return;try{let i=await L("api/presets",{name:n.trim(),preset:{}});w.name=i.name||n.trim(),w.preset=await y(`api/presets/${encodeURIComponent(w.name)}`),await de(e),c("预设已创建")}catch(i){c(b(i),!0)}}if(o==="preset-save"&&w.name)try{let n=re(e,'[data-role="preset-json"]')||"{}",i=JSON.parse(n);if(!i||typeof i!="object"||Array.isArray(i))throw new Error("预设必须是对象");w.preset=await B(`api/presets/${encodeURIComponent(w.name)}`,i),await de(e),c("预设已保存")}catch(n){c(b(n),!0)}if(o==="preset-delete"&&w.name){if(!await N(`删除预设「${w.name}」？`,{title:"删除预设",confirmLabel:"删除"}))return;try{await z("DELETE",`api/presets/${encodeURIComponent(w.name)}`),w.name="",w.preset=null,await de(e),c("预设已删除")}catch(n){c(b(n),!0)}}}))}var f={list:[],id:"",group:null,view:"detail"};function ze(e){let t=(f.list||[]).filter(u=>q(u.world_id||"")),r=t.length?ae(t,u=>u.world_id||"",u=>`
      <button class="bsx-row ${u.id===f.id?"active":""}" type="button" data-group="${h(u.id)}">
        <span class="bsx-avatar">${h(j(u.name))}</span>
        <span class="bsx-row-text"><b>${h(u.name||u.id)}</b><small>${h(String((u.members||[]).length))} 位成员</small></span>
      </button>`):H()?V(`${H()} 还没有群像`,"群像要在这场世界里成团；切换「全部世界」可以看其它世界，或回舞台用设定师生成。"):V("还没有群像","群像会结合多个角色生成；请先确认角色库里已有角色。"),o=!!f.id,n=o&&f.view==="memory"?"memory":"detail",i=o?`<div class="bsx-tabs" role="tablist" aria-label="群像详情">
        <button class="bsx-tab ${n==="detail"?"active":""}" type="button" role="tab" aria-selected="${n==="detail"?"true":"false"}" data-group-view="detail">群像配置</button>
        <button class="bsx-tab ${n==="memory"?"active":""}" type="button" role="tab" aria-selected="${n==="memory"?"true":"false"}" data-group-view="memory">群记忆</button>
      </div>`:"",d=`
      <div class="bsx-detail-head">
        <div><h3>${h(f.group?.name||f.id)}</h3><span class="sub">群像 · ${h(f.id)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="group-import">导入群像</button>
          <button class="bsx-btn" type="button" data-act="group-export">导出群像</button>
          <button class="bsx-btn danger" type="button" data-act="group-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="group-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">至少保留一位成员；成员是角色卡 id。群会话和聊天记录在舞台里管理；成员各自的记忆在角色的「记忆」页里。</p>
      <textarea class="bsx-json" id="bsx-group-json" name="group-json" aria-label="群像 JSON" data-role="group-json" spellcheck="false">${h(JSON.stringify(f.group||{},null,2))}</textarea>`,s=f.group?n==="memory"?`${i}<div class="bsx-mem-host" data-role="group-memory"></div>`:`${i}${d}`:'<div class="bsx-detail-head"><div><h3>群像</h3><span class="sub">选择左侧群像查看配置</span></div></div>';if(e.innerHTML=D({kicker:"Under World",title:"群像",count:H()?`${t.length} 组 · ${H()}`:`${t.length} 组`,rows:r,detail:s}),n==="memory"&&f.id){let u=e.querySelector('[data-role="group-memory"]');u&&we(u,{groupId:f.id,title:f.group?.name||f.id})}}async function _e(e){e.innerHTML='<div class="bsx-loading">读取群像…</div>',f.list=await y("api/groups"),f.id&&!f.list.some(a=>a.id===f.id)&&(f.group=null),!f.group&&f.list.length&&(f.id=f.list[0].id,f.group=await y(`api/groups/${encodeURIComponent(f.id)}`)),ze(e)}function Wt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async a=>{let t=a.target,r=t.closest("[data-group-view]");if(r&&e.contains(r)){f.view=r.dataset.groupView==="memory"?"memory":"detail",ze(e);return}let o=t.closest("[data-group]");if(o&&e.contains(o)){try{f.id=o.dataset.group||"",f.group=await y(`api/groups/${encodeURIComponent(f.id)}`),ze(e)}catch(i){c(b(i),!0)}return}let n=t.closest("[data-act]")?.dataset.act;if(n==="group-import")try{let i=await be();if(!i)return;let d=await ge(i),s=await L("api/groups/import",d);f.id=s.id||"",f.group=s,await _e(e),c(`群像「${s.name||s.id}」已导入`)}catch(i){c(`导入群像失败：${b(i)}`,!0)}if(n==="group-export"&&f.id)try{await te(`api/groups/${encodeURIComponent(f.id)}/export`,xe(f.group?.name||f.id,"group"))}catch(i){c(`导出群像失败：${b(i)}`,!0)}if(n==="group-save"&&f.id)try{let i=re(e,'[data-role="group-json"]')||"{}",d=JSON.parse(i);if(!d||typeof d!="object"||Array.isArray(d))throw new Error("群像必须是对象");if(!Array.isArray(d.members)||!d.members?.length)throw new Error("群像至少需要一个成员");f.group=await B(`api/groups/${encodeURIComponent(f.id)}`,d),await _e(e),c("群像已保存")}catch(i){c(b(i),!0)}if(n==="group-delete"&&f.id){if(!await N(`删除群像「${f.group?.name||f.id}」？群会话会一起删除。`,{title:"删除群像",confirmLabel:"删除"}))return;try{await z("DELETE",`api/groups/${encodeURIComponent(f.id)}`),f.id="",f.group=null,await _e(e),c("群像已删除")}catch(i){c(b(i),!0)}}}))}var J={quickReplies:[],regexRules:[]};function wt(e){e.innerHTML=`
    <div class="bsx-two">
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>快捷回复</h3><span class="sub">${J.quickReplies.length} 条 · 填字或执行命令</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="quick-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / label / message / command / automation_id。command 为空时把 message 填进输入框；非空时按行执行：send / insert / regenerate / continue / swipe / toast / delay。automation_id 匹配世界书条目的 automationId 时，条目激活后自动执行。</p>
        <textarea class="bsx-json" id="bsx-quick-json" name="quick-json" aria-label="快捷回复 JSON" style="min-height:260px" data-role="quick-json" spellcheck="false">${h(JSON.stringify(J.quickReplies,null,2))}</textarea>
      </section>
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>正则规则</h3><span class="sub">${J.regexRules.length} 条 · 生成前后替换</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="regex-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / name / pattern / replacement / enabled / target / min_depth / max_depth / display_only / prompt_only / run_on_edit。target 可选 user_input / assistant / slash_command（旁白与斜杠命令消息）/ world_info / reasoning / both。depth 省略或为 0 时只改当前这条消息；填 3 表示连同最近三条历史一起改（只改送进 prompt 的副本，不动聊天文件）。display_only 设为 true 时后端完全不碰它，只在工作台渲染消息时执行——适合"把星号换成动作描写""把 OOC 隐藏起来"这类只想换个看法、不想改存档的规则。prompt_only 设为 true 时只在拼提示词时生效（世界书正文、送进 prompt 的历史/当前输入副本；target=world_info 时 atDepth 条目还会按 min_depth/max_depth 过滤条目深度），不改落盘正文与显示。run_on_edit 设为 true 时，用户编辑已保存消息并保存后会重新套用这条规则；默认 false（编辑保存不改写用户输入的内容）。</p>
        <textarea class="bsx-json" id="bsx-regex-json" name="regex-json" aria-label="正则规则 JSON" style="min-height:260px" data-role="regex-json" spellcheck="false">${h(JSON.stringify(J.regexRules,null,2))}</textarea>
      </section>
    </div>`}async function Gt(e){e.innerHTML='<div class="bsx-loading">读取快捷回复与正则…</div>';let[a,t]=await Promise.all([y("api/quick-replies"),y("api/regex-rules")]);J.quickReplies=a||[],J.regexRules=t||[],wt(e)}function Kt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async a=>{let t=a.target.closest("[data-act]")?.dataset.act;if(t!=="quick-save"&&t!=="regex-save")return;let r=t==="quick-save";try{let o=re(e,`[data-role="${r?"quick":"regex"}-json"]`)||"[]",n=JSON.parse(o);if(!Array.isArray(n))throw new Error("必须是数组");await B(r?"api/quick-replies":"api/regex-rules",n),r?J.quickReplies=n:J.regexRules=n,wt(e),c("已保存")}catch(o){c(b(o),!0)}}))}var Be={data:null};function Qt(e){let a=Be.data?.extensions||[],t=Be.data?.summary||{},r=a.length?a.map(o=>`
      <article class="bsx-ext ${o.enabled?"":"off"}">
        <header>
          <div><b>${h(o.label||o.id)}</b><br><code>${h(o.id)}</code> <span class="bsx-tag">${o.builtin?"内置":"外部"}</span></div>
          <button class="bsx-btn ${o.enabled?"":"primary"}" type="button" data-ext="${h(o.id)}" data-enabled="${o.enabled?"1":"0"}">${o.enabled?"停用":"启用"}</button>
        </header>
        <p>${h(o.description||"")}</p>
        <div class="meta">${(o.endpoints||[]).map(n=>`<span class="bsx-tag">${h(n)}</span>`).join("")}</div>
      </article>`).join(""):V("没有已注册扩展","扩展通过插件接入，当前环境还没有已注册的扩展。");e.innerHTML=`
    <div class="bsx-detail-head">
      <div><h3>扩展</h3><span class="sub">${h(String(t.enabled??""))} 启用 / ${h(String(t.total??a.length))} 总计 · 改动即时生效</span></div>
      <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="ext-reload">重新扫描 data/extensions</button></div>
    </div>
    <div class="bsx-ext-grid">${r}</div>`}async function Pe(e){e.innerHTML='<div class="bsx-loading">读取扩展…</div>',Be.data=await y("api/extensions"),Qt(e)}function Yt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async a=>{let t=a.target;if(t.closest("[data-act]")?.dataset.act==="ext-reload"){try{await L("api/extensions/reload",{}),await Pe(e),c("扩展清单已重新扫描")}catch(i){c(b(i),!0)}return}let o=t.closest("[data-ext]");if(!o||!e.contains(o))return;let n=o.dataset.enabled==="1";try{await L(`api/extensions/${encodeURIComponent(o.dataset.ext||"")}`,{enabled:!n}),await Pe(e),c(n?"扩展已停用":"扩展已启用")}catch(i){c(b(i),!0)}}))}var Xt=e=>({characters:e.querySelector("#panel-characters"),worlds:e.querySelector("#panel-worlds"),scene:e.querySelector("#panel-scene"),presets:e.querySelector("#panel-presets"),groups:e.querySelector("#panel-groups"),actions:e.querySelector("#panel-actions"),extensions:e.querySelector("#panel-extensions")}),Ne={characters:Ie,worlds:se,scene:gt,presets:de,groups:_e,actions:Gt,extensions:Pe},Zt={characters:qt,worlds:Ut,scene:xt,presets:Ft,groups:Wt,actions:Kt,extensions:Yt};function Sr(e,{tab:a="worlds",onTabChange:t}={}){if(!e)throw new Error("mountBackstage: root is required");Ze();let r=Xt(e);for(let[d,s]of Object.entries(r)){if(!s)throw new Error(`mountBackstage: missing panel-${d}`);Zt[d](s)}let o={tab:r[a]?a:"worlds"};function n(d){let s=r[d]?d:"worlds";o.tab=s;let u=r[s];if(!u)return s;e.querySelectorAll("[data-tab]").forEach(E=>{E.classList.toggle("active",E.dataset.tab===s)}),Object.entries(r).forEach(([E,S])=>{S&&(S.hidden=E!==s)});let x=e.querySelector(`[data-tab="${s}"] span`)?.textContent?.trim()||e.querySelector(`[data-tab="${s}"]`)?.textContent?.trim()||"",k=e.querySelector("#crumb");return k&&(k.textContent=x),t?.(s),Promise.resolve(Ne[s](u)).catch(E=>{u.innerHTML=ne(E),c(b(E),!0)}),s}e.querySelectorAll("[data-tab]").forEach(d=>{d.addEventListener("click",()=>n(d.dataset.tab||""))});let i=e.querySelector("#bsWorldScope");return Ke().then(d=>{i&&Xe(i,d)}).catch(d=>console.warn("世界列表读取失败，作用域选择器未渲染",d)),window.addEventListener(He,()=>{let d=r[o.tab];d&&Promise.resolve(Ne[o.tab](d)).catch(s=>{d.innerHTML=ne(s),c(b(s),!0)})}),y("api/server").then(d=>{let s=e.querySelector("#serverModel"),u=e.querySelector("#serverData");s&&(s.textContent=d.model||"—"),u&&(u.textContent=d.data_dir||"—")}).catch(d=>console.warn("后台 server 信息读取失败",d)),y("api/settings").then(d=>{let s=e.querySelector("#adminProviderName"),u=e.querySelector("#tokenizerName");s&&(s.textContent=Me(d.provider,d.api_base)),u&&(u.textContent=d.services?.embedding_model||"hash")}).catch(d=>console.warn("后台 settings 信息读取失败",d)),n(o.tab),{setTab:n,getTab:()=>o.tab,reload:()=>{let d=r[o.tab];return d?Ne[o.tab](d):Promise.resolve()}}}export{Sr as mountBackstage};
