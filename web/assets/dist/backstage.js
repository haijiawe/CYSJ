var _e={agentContext:"dimworld:agent-context",agentDraftsChanged:"dimworld:agent-drafts-changed",agentRoleChanged:"dimworld:agent-role-changed",characterAvatarChanged:"dimworld:character-avatar-changed",chatLoaded:"dimworld:chat-loaded",closeCreator:"dimworld:close-creator",composerModeChanged:"dimworld:composer-mode-changed",creatorClosed:"dimworld:creator-closed",creatorOpened:"dimworld:creator-opened",expressionStyleChanged:"dimworld:expression-style-changed",groupSession:"dimworld:group-session",openAgent:"dimworld:open-agent",openCreator:"dimworld:open-creator",sceneChanged:"dimworld:scene-changed",sceneChatsChanged:"dimworld:scene-chats-changed",switchScene:"dimworld:switch-scene",themechange:"dimworld:themechange",toggleBrowser:"dimworld:toggle-browser",usageRefresh:"dimworld:usage-refresh",worldInfoActivated:"dimworld:world-info-activated"};function S(e){return String(e??"").replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;").replace(/'/g,"&#39;")}function Y(e){return S(e).replace(/`/g,"&#96;")}var B=null,M=null,Ee=null;function xt(){if(B)return B;let e=document.createElement("div");return e.className="modal-backdrop",e.id="dialogOverlay",e.hidden=!0,e.innerHTML=`
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="dialogTitle" tabindex="-1">
      <div class="modal-head"><h3 id="dialogTitle"></h3></div>
      <div class="modal-body" id="dialogBody"></div>
      <div class="modal-foot">
        <button class="ghost-btn" id="dialogCancel" type="button">取消</button>
        <button class="send-btn" id="dialogConfirm" type="button">确认</button>
      </div>
    </div>`,document.body.append(e),e.addEventListener("click",t=>{t.target===e&&M?.finish(!1)}),e.querySelector("#dialogCancel")?.addEventListener("click",()=>M?.finish(!1)),e.querySelector("#dialogConfirm")?.addEventListener("click",()=>M?.finish(!0)),window.addEventListener("keydown",t=>{if(!(!M||!B||B.hidden)){if(t.key==="Escape"){t.preventDefault(),t.stopPropagation(),M.finish(!1);return}if(t.key==="Tab"){let a=B.querySelector(".modal");if(!a)return;let r=[...a.querySelectorAll("input, textarea, button:not([disabled])")].filter(o=>o.getClientRects().length>0);if(!r.length)return;t.preventDefault();let i=r.indexOf(document.activeElement),n=t.shiftKey?i<=0?r.length-1:i-1:i<0||i===r.length-1?0:i+1;r[n].focus();return}if(t.key==="Enter"&&M.kind==="text"&&M.input){if(M.input instanceof HTMLTextAreaElement&&!t.ctrlKey&&!t.metaKey)return;t.preventDefault(),t.stopPropagation(),M.finish(!0)}}},!0),B=e,e}function qe(e,t,a,r,i,n,o){let c=xt(),s=c.querySelector("#dialogTitle"),b=c.querySelector("#dialogBody"),x=c.querySelector("#dialogCancel"),j=c.querySelector("#dialogConfirm");if(!s||!b||!x||!j){o(!1);return}Ee=document.activeElement instanceof HTMLElement?document.activeElement:null,s.textContent=t,b.innerHTML=a,x.textContent="取消",j.textContent=r,j.classList.toggle("danger",i),c.hidden=!1;let E={kind:e,input:b.querySelector("#dialogText")||void 0,finish:w=>{if(M!==E)return;M=null,w&&n(c),c.hidden=!0;let V=Ee;Ee=null,V&&V.isConnected&&!V.closest("[inert]")&&V.focus({preventScroll:!0}),o(w)}};M=E;let K=E.input||j;setTimeout(()=>{M===E&&(K.focus(),E.input instanceof HTMLInputElement&&E.input.select())},30)}function I(e,t={}){return new Promise(a=>{qe("confirm",t.title||"请确认",`<p class="dialog-message">${S(e)}</p>`,t.confirmLabel||"确认",t.danger!==!1,()=>{},r=>a(r))})}function X(e){return new Promise(t=>{let a=null,r=e.multiline?`<textarea id="dialogText" rows="4" placeholder="${Y(e.placeholder||"")}">${S(e.defaultValue||"")}</textarea>`:`<input id="dialogText" type="text" value="${Y(e.defaultValue||"")}" placeholder="${Y(e.placeholder||"")}">`,i=`${e.message?`<p class="dialog-message">${S(e.message)}</p>`:""}<div class="field"><div class="field-head"><span class="field-label">${S(e.title)}</span></div>${r}</div>`;qe("text",e.title,i,e.confirmLabel||"确认",!1,n=>{a=(n.querySelector("#dialogText")?.value||"").trim()},n=>t(n?a:null))})}var ft=(()=>{let e=location.pathname.replace(/\/[^/]*$/,"");return e==="/"?"":e.replace(/\/$/,"")})();function g(e){if(e instanceof Error)return e.message;if(typeof e=="string")return e;try{return JSON.stringify(e)}catch{return String(e)}}function O(e){return`${ft}/${e}`.replace(/\/{2,}/g,"/")}var de="dimworld_token";(()=>{try{let e=new URL(location.href),t=e.searchParams.get("token");if(!t||!t.trim())return;localStorage.setItem(de,t.trim()),e.searchParams.delete("token"),history.replaceState(null,"",`${e.pathname}${e.search}${e.hash}`)}catch{}})();function Z(){try{return localStorage.getItem(de)||""}catch{return""}}function N(e={}){let t=Z();if(!t)return e;let a=new Headers(e.headers||{});return a.set("x-dimworld-token",t),{...e,headers:a}}function ht(){try{localStorage.removeItem(de)}catch{}}async function Te(){let e=await X({title:"访问令牌",message:"这个服务开启了访问令牌校验。请输入访问令牌（启动参数 --token 或环境变量 DIMWORLD_TOKEN）：",placeholder:"访问令牌",confirmLabel:"保存"});if(!e)return!1;try{localStorage.setItem(de,e)}catch{}return!0}function ee(e){let t=O(e),a=Z();if(!a)return t;let r=t.includes("?")?"&":"?";return`${t}${r}token=${encodeURIComponent(a)}`}async function te(e,t=""){let a=/^https?:\/\//i.test(e)?e:O(e),r=new URL(a,location.href).origin===location.origin,i=r?N():{},n=await fetch(a,i);if(n.status===401&&r){if(!Z()&&!await Te())throw new Error("需要访问令牌");n=await fetch(a,N())}if(!n.ok){let b=`${n.status} ${n.statusText}`;try{let x=await n.json();typeof x.error=="string"&&x.error&&(b=x.error)}catch{}throw new Error(b)}let o=await n.blob(),c=URL.createObjectURL(o),s=document.createElement("a");s.href=c,s.download=t||"",s.rel="noopener",document.body.append(s),s.click(),s.remove(),setTimeout(()=>URL.revokeObjectURL(c),6e4)}typeof document<"u"&&document.addEventListener("click",e=>{let t=e.target;if(!(t instanceof Element))return;let a=t.closest("a[href]");if(!a||a.target==="_blank"||a.hasAttribute("data-no-fetch"))return;let r;try{r=new URL(a.href,location.href)}catch{return}r.origin===location.origin&&/\/(export|download)(\/|$)/.test(r.pathname)&&(e.preventDefault(),te(r.href,a.getAttribute("download")||"").catch(i=>d(`下载失败：${g(i)}`,!0)))},!0);async function wt(e,t={}){let a=await fetch(O(e),N(t));return a.status!==401||!Z()&&!await Te()||(a=await fetch(O(e),N(t)),a.status!==401)||(ht(),!await Te())?a:fetch(O(e),N(t))}async function Ue(e,t={}){let a=await wt(e,t);if(!a.ok){let r=`${a.status} ${a.statusText}`;try{let i=await a.json();typeof i.error=="string"&&i.error&&(r=i.error)}catch{}throw new Error(r)}return{data:await a.json(),response:a}}async function v(e,t={}){return(await Ue(e,t)).data}function Be(e,t,a){let r=new Headers(a.headers||{});return r.has("content-type")||r.set("content-type","application/json"),{...a,method:e,headers:r,body:JSON.stringify(t??{})}}function L(e,t=void 0,a={}){return v(e,Be("POST",t,a))}function J(e,t=void 0,a={}){return v(e,Be("PUT",t,a))}document.addEventListener("error",e=>{let t=e.target;if(!(t instanceof HTMLImageElement)||!t.classList.contains("avatar")&&!t.classList.contains("msg-avatar"))return;t.hidden=!0;let a=t.nextElementSibling;a instanceof HTMLElement&&a.classList.contains("avatar-fallback")&&(a.hidden=!1)},!0);function C(e){return Array.from(String(e||"?").trim())[0]||"?"}var ce={openai:"OpenAI",deepseek:"DeepSeek",moonshot:"Moonshot",openrouter:"OpenRouter",mistralai:"Mistral",groq:"Groq",xai:"xAI",fireworks:"Fireworks",siliconflow:"SiliconFlow",custom:"自定义 / 本地",claude:"Anthropic Claude",makersuite:"Google Gemini","text-generation-webui":"Text Generation WebUI",koboldai:"KoboldAI"};function Ve(e,t=""){let a=String(e||"").trim().toLowerCase(),r=String(t||"").trim();return a==="custom"||a==="openai"&&r&&!/^https:\/\/api\.openai\.com(?:\/|$)/i.test(r)?ce.custom:ce[a]||String(e||"")||ce.custom}var De=0;function d(e,t=!1){let a=document.getElementById("toast");a&&(a.textContent=e,a.classList.toggle("error",t),a.hidden=!1,clearTimeout(De),De=setTimeout(()=>{a.hidden=!0},t?4200:2400))}var Me=S,Ge="cysj.admin.world",Le="admin-scope-change",z={world:yt()};function yt(){try{return localStorage.getItem(Ge)||""}catch{return""}}function _(){return z.world}function We(e){z.world=e||"";try{localStorage.setItem(Ge,z.world)}catch{}window.dispatchEvent(new CustomEvent(Le))}function P(e){return!z.world||(e||"")===z.world}var le=[];async function Ke(){if(le.length)return le;let e=await v("api/worlds");return le=(Array.isArray(e)?e:[]).map(t=>String(t.name||"")).filter(Boolean),le}var pe={},Fe=!1;async function ue(){if(Fe)return;Fe=!0;let[e,t]=await Promise.all([v("api/actors").catch(()=>[]),v("api/groups").catch(()=>[])]);for(let a of Array.isArray(e)?e:[])a?.id&&(pe[`character:${a.id}`]=a.world_id||"");for(let a of Array.isArray(t)?t:[])a?.id&&(pe[`group:${a.id}`]=a.world_id||"")}function ae(e,t){return pe[`${e}:${t}`]||""}function me(e,t){return Object.prototype.hasOwnProperty.call(pe,`${e}:${t}`)}function vt(e,t){return`<div class="bsx-world-head"><span>${Me(e||"未归属世界")}</span><em>${t}</em></div>`}function W(e,t,a){let r=e.filter(n=>P(t(n)));if(!r.length)return"";if(z.world)return r.map(a).join("");let i=new Map;for(let n of r){let o=t(n)||"未归属世界",c=i.get(o);c?c.push(n):i.set(o,[n])}return[...i.entries()].sort((n,o)=>o[1].length-n[1].length||n[0].localeCompare(o[0],"zh")).map(([n,o])=>vt(n,o.length)+o.map(a).join("")).join("")}function Qe(e,t){let a=['<option value="">全部世界</option>'].concat(t.map(i=>`<option value="${Me(i)}">${Me(i)}</option>`)).join("");e.innerHTML=`
    <label class="bs-scope-field">
      <span>当前世界</span>
      <select id="bsWorldScopeSelect" aria-label="选择后台作用域世界">${a}</select>
    </label>`;let r=e.querySelector("#bsWorldScopeSelect");r&&(t.includes(z.world)?r.value=z.world:z.world&&We(""),r.addEventListener("change",()=>We(r.value)))}var R=S,$t=`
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

`;function Ye(){if(document.getElementById("backstageRuntimeStyle"))return;let e=document.createElement("style");e.id="backstageRuntimeStyle",e.textContent=$t,document.head.append(e)}async function A(e,t,a){let r={},i={method:e,headers:r};a!==void 0&&(r["content-type"]="application/json",i.body=JSON.stringify(a));let n=await fetch(O(t),N(i));if(!n.ok){let o=`${n.status} ${n.statusText}`;try{o=(await n.json()).error||o}catch{}throw new Error(o)}return n.status===204?null:n.json()}function q({kicker:e,title:t,count:a,rows:r,detail:i}){return`
    <div class="bsx">
      <aside class="bsx-list">
        <div class="bsx-head">
          <div><div class="eyebrow">${R(e)}</div><h2>${R(t)}</h2></div>
          <div class="bsx-count">${R(a)}</div>
        </div>
        <div class="bsx-rows">${r}</div>
      </aside>
      <section class="bsx-detail">${i}</section>
    </div>`}function $(e,t,a,{textarea:r=!1,rows:i=3,type:n="text",placeholder:o=""}={}){let c=R(a??""),s=`bsx-${t}`;return r?`<div class="bsx-field"><label for="${s}">${R(e)}</label><textarea id="${s}" name="${R(t)}" rows="${i}">${c}</textarea></div>`:`<div class="bsx-field"><label for="${s}">${R(e)}</label><input id="${s}" name="${R(t)}" type="${R(n)}" value="${c}" placeholder="${R(o)}" autocomplete="off" /></div>`}function ge(e){let t=Number(e);return!Number.isFinite(t)||t<=0?"—":new Date(t).toLocaleString("zh-CN",{hour12:!1})}function be(){return new Promise(e=>{let t=document.createElement("input");t.type="file",t.accept="application/json,.json",t.hidden=!0,t.addEventListener("change",()=>{let a=t.files?.[0]||null;t.remove(),e(a)}),t.addEventListener("cancel",()=>{t.remove(),e(null)}),document.body.appendChild(t),t.click()})}async function xe(e){let t=await e.text();try{return JSON.parse(t)}catch(a){throw new Error(`JSON 解析失败：${g(a)}`)}}function fe(e,t){return`${String(e||"").trim().replace(/[\\/:*?"<>|]+/g,"-").slice(0,80)||t}.json`}function ne(e,t){let a=e.querySelector(t);return a instanceof HTMLInputElement||a instanceof HTMLTextAreaElement||a instanceof HTMLSelectElement?a.value:""}function T(e,t=""){return`<div class="bsx-empty"><b>${R(e)}</b>${t?`<span>${R(t)}</span>`:""}</div>`}function He(e){return`<div class="bsx-error">读取失败：${R(g(e))}</div>`}function he(e){let t=ee(`api/characters/${encodeURIComponent(e)}/avatar`);return`${t}${t.includes("?")?"&":"?"}v=${Date.now()}`}function Ce(e){return String(e||"").split(/\r?\n/).map(t=>t.trim()).filter(Boolean)}function we(e,t){let a=String(e||"").trim();if(!a)return t;try{return JSON.parse(a)}catch(r){throw new Error(`JSON 格式错误：${g(r)}`)}}var Re=["alloy","echo","fable","onyx","nova","shimmer"];function Xe(e){let t=e&&!Re.includes(e)?[e,...Re]:Re;return['<option value="">跟随全局</option>'].concat(t.map(a=>`<option value="${a}"${a===e?" selected":""}>${a}</option>`)).join("")}async function Ze(e){if(!e||!/^image\//.test(e.type))throw new Error("请选择图片文件");let t=URL.createObjectURL(e);try{let a=await new Promise((s,b)=>{let x=new Image;x.onload=()=>s(x),x.onerror=()=>b(new Error("图片读取失败")),x.src=t}),i=Math.min(1,1024/Math.max(a.naturalWidth,a.naturalHeight)),n=document.createElement("canvas");n.width=Math.max(1,Math.round(a.naturalWidth*i)),n.height=Math.max(1,Math.round(a.naturalHeight*i));let o=n.getContext("2d");if(!o)throw new Error("浏览器无法处理图片");o.drawImage(a,0,0,n.width,n.height);let c=await new Promise(s=>n.toBlob(s,"image/png"));if(!c)throw new Error("图片转 PNG 失败");return c}finally{URL.revokeObjectURL(t)}}var k=S,m={chats:[],selected:null,data:null,error:""};function $e(e){return`${e.kind}:${e.group_id||e.character_id||e.owner||""}:${e.chat_id||e.chat}`}function et(e){return e?{kind:e.kind||"",owner:e.group_id||e.character_id||e.owner||"",chat:e.chat_id||e.chat||"",title:e.title||e.chat_id||e.chat||""}:null}function ke(e,t=""){return e?e.kind==="group"?`api/groups/${encodeURIComponent(e.owner)}/chats/${encodeURIComponent(e.chat)}/state${t}`:`api/chats/${encodeURIComponent(e.owner)}/${encodeURIComponent(e.chat)}/state${t}`:""}function je(e){let t=String(e.kind||"character"),a=String(e.group_id||e.character_id||e.owner||"");return ae(t,a)}function kt(){let e=m.chats.filter(t=>P(je(t)));return e.length?W(e,je,t=>{let a=t.group_id||t.character_id||"";return`
      <button class="bsx-row ${m.selected&&$e(t)===$e(m.selected)?"active":""}" type="button"
        data-scene-kind="${k(t.kind)}" data-scene-owner="${k(a)}" data-scene-chat="${k(t.chat_id)}"
        data-scene-title="${k(t.title||t.chat_id)}">
        <span class="bsx-avatar">${k(C(t.owner_name||a))}</span>
        <span class="bsx-row-text"><b>${k(t.title||t.chat_id)}</b><small>${k(t.owner_name||a)}</small></span>
      </button>`}):_()?T(`${_()} 还没有会话场景`,"场景跟着会话走；切换「全部世界」能看到其它世界，或回舞台开一场。"):T("还没有可编辑的会话，先在舞台里聊一句")}function F(e,t,a,r,{type:i="text",textarea:n=!1}={}){let o=`belief-${t}-${Math.random().toString(36).slice(2,8)}`,c=n?`<textarea id="${o}" data-belief-key="${k(t)}" rows="2">${k(r||"")}</textarea>`:`<input id="${o}" data-belief-key="${k(t)}" type="${k(i)}" value="${k(r??"")}" autocomplete="off" />`;return`<div class="bsx-field"><label for="${o}">${k(a)}</label>${c}</div>`}function nt(e={}){return`
    <article class="bsx-card" data-belief>
      <header><b>角色认知</b><button class="bsx-btn danger" type="button" data-act="belief-del">移除</button></header>
      <div class="bsx-grid">
        ${F(e,"actor_id","持有者 id",e.actor_id)}
        ${F(e,"target_id","认知对象 id",e.target_id)}
        ${F(e,"attitude","态度",e.attitude,{textarea:!0})}
        ${F(e,"trust","信任 -100…100",e.trust??0,{type:"number"})}
      </div>
      ${F(e,"knows","认为对方知道（逗号分隔）",(e.knows||[]).join("，"))}
      ${F(e,"notes","备注",e.notes,{textarea:!0})}
    </article>`}function St(e){let t=Array.isArray(e.causal)?e.causal:[],a=Array.isArray(e.offscreen)?e.offscreen:[],r=Array.isArray(e.plans)?e.plans:[],i=s=>s.kind==="reaction"?`${s.from||"?"} → ${s.to||"?"}`:s.source==="director"||s.kind==="director"?"导演调度":"玩家 → 在场",n=t.length?t.slice().reverse().map(s=>`<li><b>第 ${k(s.turn)} 拍</b> <span class="sub">${k(i(s))}</span> · 因：${k(s.cause||"—")} → 果：${k(s.effect||"未落地")} <span class="sub">${s.status==="open"?"待续":"已闭合"}</span></li>`).join(""):'<li class="bsx-note">还没有因果记录；下一拍生成后自动积累。</li>',o=a.length?a.slice().reverse().map(s=>`<li><b>${k(s.name||"?")}</b> · ${k(s.action||"—")}${s.intent?` → 打算：${k(s.intent)}`:""}</li>`).join(""):'<li class="bsx-note">导演还没有写角色暗线；打开导演后，没开口的角色也会推进自己的事。</li>',c=r.length?r.map(s=>`<li><b>${k(s.name||"?")}</b> · 目标：${k(s.goal||"—")} · 这一步：${k(s.current_step||"—")}${s.blocker?` · 卡点：${k(s.blocker)}`:""} <span class="sub">${k(s.status||"active")} · 第 ${k(s.updated_turn)} 拍</span></li>`).join(""):'<li class="bsx-note">还没有角色计划；导演写出暗线后会自动沉淀。</li>';return`<div class="bsx-card" style="margin-bottom:10px">
    <header><b>因果链 · 暗线 · 计划</b><span class="sub">只读 · 存在聊天 header</span></header>
    <div class="bsx-grid">
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">最近因果</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${n}</ul></div>
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">角色暗线</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${o}</ul></div>
      <div style="grid-column:1/-1"><div class="bsx-detail-head"><h3 style="font-size:14px">角色当前计划</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${c}</ul></div>
    </div>
  </div>`}function _t(){if(!m.selected)return T("从左侧选择一个会话");if(m.error)return`<div class="bsx-error">${k(m.error)}</div>`;if(!m.data)return'<div class="bsx-loading">读取本场状态…</div>';let e=m.data.scene||{},t=Number.isFinite(Number(e.day))&&e.day!==null&&e.day!==""?e.day:"",a=m.data.beliefs||[];return`
    <div class="bsx-detail-head">
      <div><h3>${k(m.selected.title||m.selected.chat)}</h3><span class="sub">${k(m.selected.kind==="group"?"群聊":"单聊")} · ${k(m.selected.owner)} / ${k(m.selected.chat)} · 只在生成本场时注入</span></div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="scene-refresh">重新读取</button>
        <button class="bsx-btn" type="button" data-act="scene-extract">从最近对话推断</button>
        <button class="bsx-btn primary" type="button" data-act="scene-save">保存本场状态</button>
      </div>
    </div>
    <div class="bsx-note">场景状态和角色认知存在聊天 header 里，会跟着分支、导出和恢复一起走。角色认知只注入对应角色自己的提示词。</div>
    ${St(m.data)}
    <div class="bsx-card" style="margin-bottom:10px">
      <header><b>场景图</b><button class="bsx-btn" type="button" data-act="scene-image">${e.image_url?"重新生成":"按本场状态生成"}</button></header>
      ${e.image_url?`<img src="${k(ee(e.image_url))}" alt="本场场景图" style="width:100%;border-radius:8px;display:block" />`:'<p class="bsx-note" style="margin:0">还没有场景图。生成时会读取地点、在场、最近事件和补充，不需要再写提示词。</p>'}
    </div>
    <form class="bsx-form" data-scene-form autocomplete="off">
      <div class="bsx-grid">
        ${$("地点","scene-location",e.location||"",{placeholder:"北境旅店 · 二楼"})}
        ${$("在场角色 id（逗号分隔）","scene-present",(e.present||[]).join("，"))}
      </div>
      ${$("最近发生（一行一条）","scene-events",(e.recent_events||[]).join(`
`),{textarea:!0,rows:4})}
      ${$("补充","scene-notes",e.notes||"",{textarea:!0,rows:3})}
      <div class="bsx-detail-head" style="margin:4px 0 0">
        <div><h3 style="font-size:15px">角色认知</h3><span class="sub">每个角色只看得到自己的那一份</span></div>
        <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="belief-add">新增认知</button></div>
      </div>
      <div class="bsx-cards" data-beliefs>${a.length?a.map(nt).join(""):'<div class="bsx-empty">还没有角色认知</div>'}</div>
    </form>`}function re(e){e.innerHTML=q({kicker:"World · Scene",title:"会话场景",count:`${m.chats.length} 个会话`,rows:kt(),detail:_t()})}async function rt(e){e.innerHTML='<div class="bsx-loading">读取会话…</div>',await ue();let t=await v("api/chats/recent?limit=100");m.chats=(Array.isArray(t)?t:[]).filter(a=>a.kind==="character"||a.kind==="group").filter(a=>P(je(a))),m.selected&&(m.selected=et(m.chats.find(a=>$e(a)===$e(m.selected)))),!m.selected&&m.chats.length&&(m.selected=et(m.chats[0])),m.data=null,m.error="",re(e),m.selected&&await ve(e,m.selected)}async function ve(e,t){m.error="",m.data=null,re(e);try{m.data=await v(ke(t))}catch(a){m.error=g(a)}re(e)}function ye(e,t){let a=e.querySelector(`[name="${t}"]`);return a instanceof HTMLInputElement||a instanceof HTMLTextAreaElement||a instanceof HTMLSelectElement?a.value.trim():""}function tt(e){return String(e||"").split(/[,，、\n]+/).map(t=>t.trim()).filter(Boolean)}function Et(e){return String(e||"").split(/\n+/).map(t=>t.trim()).filter(Boolean)}async function at(e){let t=e.querySelector("[data-scene-form]");if(!t||!m.selected)return!1;let a=[...t.querySelectorAll("[data-belief]")].map(i=>{let n=c=>{let s=i.querySelector(`[data-belief-key="${c}"]`);return s instanceof HTMLInputElement||s instanceof HTMLTextAreaElement?s.value:""},o=Number(n("trust"));return{actor_id:String(n("actor_id")).trim(),target_id:String(n("target_id")).trim(),attitude:String(n("attitude")).trim(),trust:Number.isFinite(o)?o:0,knows:tt(n("knows")),notes:String(n("notes")).trim()}}).filter(i=>i.actor_id&&i.target_id),r={scene:{location:ye(t,"scene-location"),present:tt(ye(t,"scene-present")),recent_events:Et(ye(t,"scene-events")),notes:ye(t,"scene-notes"),image_url:m.data?.scene?.image_url??null},beliefs:a};try{return m.data=await A("PUT",ke(m.selected),r),m.error="",re(e),d("本场状态已保存"),!0}catch(i){return d(g(i),!0),!1}}function it(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,r=a.closest("[data-scene-kind]");if(r){let n=r.dataset.sceneKind||"",o=r.dataset.sceneOwner||"",c=r.dataset.sceneChat||"",s=r.dataset.sceneTitle||c;m.selected={kind:n,owner:o,chat:c,title:s},await ve(e,m.selected);return}let i=a.closest("[data-act]")?.dataset.act;if(i==="scene-refresh"){m.selected&&await ve(e,m.selected);return}if(i==="belief-add"){let n=e.querySelector("[data-beliefs]");if(!n)return;n.querySelector(".bsx-empty")&&(n.innerHTML=""),n.insertAdjacentHTML("beforeend",nt());return}if(i==="belief-del"){a.closest("[data-belief]")?.remove();return}if(i==="scene-extract"){if(!m.selected)return;let n=a.closest("[data-act]");n&&(n.disabled=!0);try{m.data=await A("POST",ke(m.selected,"/extract"),{limit:20}),m.error="",re(e),d("已推断，确认后点保存")}catch(o){d(g(o),!0)}finally{n?.isConnected&&(n.disabled=!1)}return}if(i==="scene-image"){if(!m.selected)return;let n=a.closest("[data-act]");n&&(n.disabled=!0);try{if(!await at(e))return;d("正在按本场状态生成场景图…");let o=await A("POST",ke(m.selected,"/image"),{});d(o.url?"场景图已生成并写回本场状态":"场景图已生成"),await ve(e,m.selected)}catch(o){d(`生成场景图失败：${g(o)}`,!0)}finally{n?.isConnected&&(n.disabled=!1)}return}i==="scene-save"&&await at(e)}))}var p=S,u={list:[],card:null,selected:""},oe={};async function Tt(){if(!Object.keys(oe).length)try{let e=await v("api/actors");for(let t of e)t.world_id&&(oe[t.id]=t.world_id)}catch(e){console.warn("可选数据读取失败，角色暂不显示所属世界",e)}}function Vt(e){let t=!e.id,a=e.has_avatar&&e.id?`<img src="${p(he(e.id))}" alt="">`:p(C(e.name));return`
    <form class="bsx-form" data-form="character" autocomplete="off">
      <div class="bsx-detail-head">
        <div><h3>${p(t?"新角色":e.name||"未命名")}</h3><span class="sub">${p(t?"保存后写入角色库":`ID · ${e.id}`)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="char-new">新建</button>
          ${t?"":'<button class="bsx-btn danger" type="button" data-act="char-delete">删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-avatar-editor">
        <span class="bsx-avatar" data-role="char-avatar-preview">${a}</span>
        <div class="bsx-avatar-copy">
          <b>角色主头像</b>
          <small>${t?"先保存角色，再上传头像。":"支持 PNG/JPEG/WebP，浏览器会转成 1024 以内的 PNG；上传后聊天使用主头像，清空后回到默认头像。"}</small>
          <div class="bsx-avatar-actions">
            <button class="bsx-btn" type="button" data-act="char-avatar-pick" ${t?"disabled":""}>选择图片</button>
            <button class="bsx-btn danger" type="button" data-act="char-avatar-clear" ${e.has_custom_avatar&&!t?"":"hidden"}>恢复默认</button>
          </div>
        </div>
        <input type="file" data-role="char-avatar-input" accept="image/png,image/jpeg,image/webp" hidden>
      </div>
      <div class="bsx-grid">
        ${$("名称","name",e.name)}
        ${$("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      </div>
      <div class="bsx-field"><label for="bsx-character-voice">朗读音色</label><select id="bsx-character-voice" name="voice">${Xe(e.voice||"")}</select></div>
      ${$("描述","description",e.description,{textarea:!0,rows:4})}
      ${$("人格","personality",e.personality,{textarea:!0,rows:3})}
      ${$("场景","scenario",e.scenario,{textarea:!0,rows:3})}
      ${$("开场白","first_mes",e.first_mes,{textarea:!0,rows:3})}
      <details class="bsx-more">
        <summary>进阶设定：提示词与开场变体</summary>
        <div class="bsx-more-body">
          ${$("系统提示","system_prompt",e.system_prompt,{textarea:!0,rows:3})}
          ${$("后置指令","post_history_instructions",e.post_history_instructions,{textarea:!0,rows:3})}
          ${$("备选开场（每行一条）","alternate_greetings_text",(e.alternate_greetings||[]).join(`
`),{textarea:!0,rows:3})}
          ${$("群专用开场（每行一条）","group_only_greetings_text",(e.group_only_greetings||[]).join(`
`),{textarea:!0,rows:3})}
          ${$("对话示例","mes_example",e.mes_example,{textarea:!0,rows:4})}
          ${$("补充说明","creator_notes",e.creator_notes,{textarea:!0,rows:3})}
        </div>
      </details>
      <details class="bsx-more">
        <summary>开发者配置：世界书条目 / 正则脚本 / 深度提示（谨慎修改）</summary>
        <div class="bsx-more-body">
          <p class="bsx-note">这些是角色卡里的结构化配置，不是聊天记录等运行数据：内嵌世界书会并入该角色可用世界书，正则脚本在生成与编辑时改写文本，深度提示按深度插入提示词。普通创作不用填；修改前建议先备份角色卡。</p>
          <div class="bsx-grid">
            ${$("创作者","creator",e.creator)}
            ${$("版本","character_version",e.character_version)}
          </div>
          ${$("内嵌世界书 JSON（对象，entries 条目数组）","character_book_json",e.character_book?JSON.stringify(e.character_book,null,2):"",{textarea:!0,rows:4})}
          ${$("正则脚本 JSON 数组（find / replace / placement / enabled / promptOnly / minDepth / maxDepth / runOnEdit）","regex_scripts_json",JSON.stringify(e.regex_scripts||[],null,2),{textarea:!0,rows:4})}
          ${$("深度提示 JSON（depth / role / prompt）","depth_prompt_json",e.depth_prompt?JSON.stringify(e.depth_prompt,null,2):"",{textarea:!0,rows:3})}
        </div>
      </details>
    </form>`}function Ae(e){let a=(u.list||[]).filter(n=>P(oe[n.id])),r=a.length?W(a,n=>oe[n.id]||"",n=>`
      <button class="bsx-row ${n.id===u.selected?"active":""}" type="button" data-char="${p(n.id)}">
        <span class="bsx-avatar" data-role="char-row-avatar">${n.has_avatar?`<img src="${p(he(n.id))}" alt="">`:p(C(n.name))}</span>
        <span class="bsx-row-text"><b>${p(n.name||n.id)}</b><small>${p(Array.from(new Set([...(n.tags||[]).slice(0,2)])).join(" · ")||n.id)}</small></span>
      </button>`):_()?T(`${_()} 还没有角色`,"这个世界的角色要在演员里绑定 world_id；切换「全部世界」能看到其它世界的角色，或直接新建一张卡。"):T("还没有角色","去设定师「成团」生成第一组，或从角色卡导入；新建后会在左侧出现。"),i=u.card?Vt(u.card):'<div class="bsx-detail-head"><div><h3>角色</h3><span class="sub">角色卡是跨世界素材，出场到哪个世界由演员的世界决定</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="char-new">新建角色</button></div></div>';e.innerHTML=q({kicker:"Under World",title:"角色",count:_()?`${a.length} 张 · ${_()}`:`${a.length} 张 · ${new Set(a.map(n=>oe[n.id]).filter(Boolean)).size} 个世界`,rows:r,detail:i})}function ct(e,t,a,r=a){let i=p(C(u.card?.name||t)),n=a?`<img src="${p(he(t))}" alt="">`:i,o=e.querySelector('[data-role="char-avatar-preview"]');o&&(o.innerHTML=n);for(let s of e.querySelectorAll("[data-char]")){if(s.dataset.char!==t)continue;let b=s.querySelector('[data-role="char-row-avatar"]');b&&(b.innerHTML=n)}let c=e.querySelector('[data-act="char-avatar-clear"]');c&&(c.hidden=!r)}async function Ie(e){if(e.innerHTML='<div class="bsx-loading">读取角色库…</div>',await Tt(),u.list=await v("api/characters"),u.card&&!u.list.some(t=>t.id===u.card.id)&&(u.card=null),!u.card&&u.list.length&&(u.selected=u.list[0].id,u.card=await v(`api/characters/${encodeURIComponent(u.selected)}`)),u.card?.id){let t=u.list.find(a=>a.id===u.card.id);u.card.has_avatar=!!t?.has_avatar,u.card.has_custom_avatar=!!t?.has_custom_avatar}Ae(e)}function Mt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,r=a.closest("[data-char]");if(r&&e.contains(r)){try{u.selected=r.dataset.char||"",u.card=await v(`api/characters/${encodeURIComponent(u.selected)}`),u.card.has_avatar=!!u.list?.find(n=>n.id===u.selected)?.has_avatar,u.card.has_custom_avatar=!!u.list?.find(n=>n.id===u.selected)?.has_custom_avatar,Ae(e)}catch(n){d(g(n),!0)}return}let i=a.closest("[data-act]")?.dataset.act;if(i==="char-avatar-pick"){e.querySelector('[data-role="char-avatar-input"]')?.click();return}if(i==="char-avatar-clear"&&u.card?.id){if(!await I("恢复角色卡自带头像？当前上传的头像会被删除。",{title:"恢复默认头像",confirmLabel:"恢复"}))return;try{await A("DELETE",`api/characters/${encodeURIComponent(u.card.id)}/avatar`),u.list=await v("api/characters");let n=u.list.find(o=>o.id===u.card.id);u.card.has_avatar=!!n?.has_avatar,u.card.has_custom_avatar=!1,ct(e,u.card.id,u.card.has_avatar,!1),d("已恢复默认头像"),window.dispatchEvent(new CustomEvent(_e.characterAvatarChanged,{detail:{id:u.card.id}}))}catch(n){d(g(n),!0)}return}if(i==="char-new"&&(u.selected="",u.card={name:"新角色",tags:[],has_avatar:!1,has_custom_avatar:!1},Ae(e),e.querySelector('input[name="name"]')?.focus()),i==="char-delete"&&u.card?.id){if(!await I(`删除角色「${u.card.name||u.card.id}」？聊天记录会保留。`,{title:"删除角色",confirmLabel:"删除"}))return;try{await A("DELETE",`api/characters/${encodeURIComponent(u.card.id)}`),u.card=null,u.selected="",await Ie(e),d("角色已删除")}catch(n){d(g(n),!0)}}}),e.addEventListener("change",async t=>{let a=t.target.closest('[data-role="char-avatar-input"]');if(!a)return;let r=a.files?.[0];a.value="",r&&await Lt(e,r)}),e.addEventListener("submit",async t=>{let a=t.target;if(a.dataset.form!=="character")return;t.preventDefault();let r=new FormData(a),i={...u.card};for(let n of["name","creator","character_version","description","personality","scenario","first_mes","mes_example","creator_notes","system_prompt","post_history_instructions"])r.has(n)&&(i[n]=String(r.get(n)??""));i.tags=String(r.get("tags")||"").split(",").map(n=>n.trim()).filter(Boolean),i.voice=String(r.get("voice")||"").trim()||null;try{if(r.has("alternate_greetings_text")&&(i.alternate_greetings=Ce(r.get("alternate_greetings_text"))),r.has("group_only_greetings_text")&&(i.group_only_greetings=Ce(r.get("group_only_greetings_text"))),r.has("character_book_json")&&(i.character_book=we(r.get("character_book_json"),null),i.character_book!==null&&(typeof i.character_book!="object"||Array.isArray(i.character_book))))throw new Error("内嵌世界书必须是 JSON 对象（含 entries 数组）");if(r.has("regex_scripts_json")&&(i.regex_scripts=we(r.get("regex_scripts_json"),[]),!Array.isArray(i.regex_scripts)))throw new Error("正则脚本必须是 JSON 数组");if(r.has("depth_prompt_json")&&(i.depth_prompt=we(r.get("depth_prompt_json"),null),i.depth_prompt!==null&&(typeof i.depth_prompt!="object"||Array.isArray(i.depth_prompt))))throw new Error("深度提示必须是 JSON 对象");delete i.has_avatar;let n=typeof i.id=="string"?i.id:"",o=n?await J(`api/characters/${encodeURIComponent(n)}`,i):await L("api/characters",i);u.card=o,u.selected=o.id||"",await Ie(e),d("角色已保存")}catch(n){d(g(n),!0)}}))}async function Lt(e,t){if(!u.card?.id){d("先保存角色，再上传头像",!0);return}try{d("正在处理头像…");let a=await Ze(t),r=await fetch(O(`api/characters/${encodeURIComponent(u.card.id)}/avatar`),N({method:"PUT",headers:{"content-type":"image/png"},body:a}));if(!r.ok){let n=await r.json().catch(()=>({}));throw new Error(n.error||`上传失败（${r.status}）`)}u.card.has_avatar=!0,u.card.has_custom_avatar=!0;let i=u.list?.find(n=>n.id===u.card.id);i&&(i.has_avatar=!0),i&&(i.has_custom_avatar=!0),ct(e,u.card.id,!0,!0),d("头像已更新"),window.dispatchEvent(new CustomEvent(_e.characterAvatarChanged,{detail:{id:u.card.id}}))}catch(a){d(`头像上传失败：${g(a)}`,!0)}}var f={list:[],name:"",book:null};function dt(e){let t=f.list||[],a=t.length?t.map(i=>`
      <button class="bsx-row ${i.name===f.name?"active":""}" type="button" data-world="${p(i.name)}">
        <span class="bsx-avatar">${p(C(i.name))}</span>
        <span class="bsx-row-text"><b>${p(i.name)}</b><small>${p(String(i.entries??0))} 条设定</small></span>
      </button>`).join(""):T("还没有世界书","可去设定师「世界」生成，或新建一本世界书后添加条目。"),r=f.book?`
      <div class="bsx-detail-head">
        <div><h3>${p(f.name)}</h3><span class="sub">JSON · 保存时按 entries 对象写入</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="world-new">新建</button>
          <button class="bsx-btn" type="button" data-act="world-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="world-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="world-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="world-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">键名是条目 UID，值是世界书条目。可以直接改 JSON；保存前会校验对象结构。</p>
      <textarea class="bsx-json" id="bsx-world-json" name="world-json" aria-label="世界书 entries JSON" data-role="world-json" spellcheck="false">${p(JSON.stringify(f.book.entries||{},null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>世界书</h3><span class="sub">选择左侧世界书，或新建一本</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button></div></div>';e.innerHTML=q({kicker:"World",title:"世界书",count:`${t.length} 本`,rows:a,detail:r})}async function ie(e){e.innerHTML='<div class="bsx-loading">读取世界书…</div>',f.list=await v("api/worlds");let t=_(),a=!!t&&f.list.some(r=>r.name===t);if(a&&f.name!==t&&(f.name=t,f.book=null),f.name&&!f.list.some(r=>r.name===f.name)&&(f.book=null),!f.book&&f.list.length){let r=a?t:f.list[0].name;f.name=r,f.book=await v(`api/worlds/${encodeURIComponent(f.name)}`)}dt(e)}function Rt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,r=a.closest("[data-world]");if(r&&e.contains(r)){try{f.name=r.dataset.world||"",f.book=await v(`api/worlds/${encodeURIComponent(f.name)}`),dt(e)}catch(n){d(g(n),!0)}return}let i=a.closest("[data-act]")?.dataset.act;if(i==="world-import")try{let n=await be();if(!n)return;let o=await xe(n),c=o&&typeof o=="object"&&!Array.isArray(o)?o:null,s=c?c.entries??c:null;if(!s||typeof s!="object"||Array.isArray(s))throw new Error("世界书 JSON 必须是 { entries: {...} } 或条目对象");let b=n.name.replace(/\.json$/i,""),x=String(c?.name||b||"导入世界书").trim();if(f.list?.some(j=>j.name===x)&&!await I(`世界书「${x}」已存在，覆盖？`,{title:"覆盖世界书",confirmLabel:"覆盖"}))return;await L(`api/worlds/${encodeURIComponent(x)}`,{entries:s}),f.name=x,f.book={entries:s},await ie(e),d(`世界书「${x}」已导入 ${Object.keys(s).length} 条`)}catch(n){d(`导入世界书失败：${g(n)}`,!0)}if(i==="world-export"&&f.name)try{await te(`api/worlds/${encodeURIComponent(f.name)}/export`,fe(f.name,"world"))}catch(n){d(`导出世界书失败：${g(n)}`,!0)}if(i==="world-new"){let n=await X({title:"新建世界书",message:"世界书名称（会作为文件名）",placeholder:"例如：主线世界",confirmLabel:"创建"});if(!n)return;try{let o=await L(`api/worlds/${encodeURIComponent(n.trim())}`,{entries:{}});f.name=o.name||n.trim(),f.book={entries:{}},await ie(e),d("世界书已创建")}catch(o){d(g(o),!0)}}if(i==="world-save"&&f.name)try{let n=ne(e,'[data-role="world-json"]')||"{}",o=JSON.parse(n);if(!o||typeof o!="object"||Array.isArray(o))throw new Error("entries 必须是对象");await J(`api/worlds/${encodeURIComponent(f.name)}`,{entries:o}),f.book={entries:o},await ie(e),d("世界书已保存")}catch(n){d(g(n),!0)}if(i==="world-delete"&&f.name){if(!await I(`删除世界书「${f.name}」？`,{title:"删除世界书",confirmLabel:"删除"}))return;try{await A("DELETE",`api/worlds/${encodeURIComponent(f.name)}`),f.name="",f.book=null,await ie(e),d("世界书已删除")}catch(n){d(g(n),!0)}}}))}var l={scopes:[],scope:null,records:[],record:null,isNew:!1,status:"",graph:null,showGraph:!1};function ze(e){if(!e)return"";let t=String(e.world_id||"");return t||(e.group_id?ae("group",String(e.group_id)):e.character_id?ae("character",String(e.character_id)):"")}function lt(e){let t=new URLSearchParams;t.set("scope_type",e.type);for(let a of["character_id","chat_id","group_id","world_id"]){let r=e[a];typeof r=="string"&&r&&t.set(a,r)}return l.status&&t.set("status",l.status),t.toString()}function Ht(e){return{active:"有效",superseded:"已被取代",archived:"已归档"}[e||""]||e||"有效"}function st(e){if(!e)return"";let t=new Date(Number(e));if(Number.isNaN(t.getTime()))return"";let a=r=>String(r).padStart(2,"0");return`${t.getFullYear()}-${a(t.getMonth()+1)}-${a(t.getDate())}T${a(t.getHours())}:${a(t.getMinutes())}`}function ot(e){let t=String(e||"").trim();if(!t)return null;let a=Date.parse(t);return Number.isFinite(a)?a:null}function Oe(e){return("label"in e?e.label:void 0)||e.scope?.type||"记忆"}function Ct(e){return{relationship:"#b85c5c",task:"#b08948",item:"#5c8b6a",event:"#6b6f9e",state:"#7b6a9e",entity:"#8a7a66",character:"#3d3a34"}[e]||"#7d776d"}function jt(e){let t=e.nodes||[];if(t.length<=1)return'<div class="bsx-note">这个作用域还没有足够的记忆画图。</div>';let a=760,r=420,i=a/2,n=r/2,o=t.filter(w=>w.kind!=="character"&&w.kind!=="entity"),c=t.filter(w=>w.kind==="entity"),s=new Map;o.forEach((w,V)=>{let H=Math.PI*2*V/Math.max(1,o.length)-Math.PI/2;s.set(w.id,{x:i+Math.cos(H)*135,y:n+Math.sin(H)*135})});let b=new Map;c.forEach((w,V)=>{let H=Math.PI*2*V/Math.max(1,c.length)-Math.PI/2+.18;b.set(w.id,{x:i+Math.cos(H)*235,y:n+Math.sin(H)*235})});let x=w=>w==="root"?{x:i,y:n}:s.get(w)||b.get(w)||{x:i,y:n},j=(e.edges||[]).map(w=>{let V=x(w.source),H=x(w.target),Q=w.kind==="subject";return`<g><line x1="${V.x}" y1="${V.y}" x2="${H.x}" y2="${H.y}" stroke="${Q?"rgba(61,58,52,.22)":"rgba(61,58,52,.42)"}" stroke-width="${Q?1:1.6}"><title>${p(w.label)}</title></line></g>`}).join(""),E=t.map(w=>{let V=x(w.id),H=w.id==="root",Q=H?34:w.kind==="entity"?20:23,gt=Ct(w.kind),bt=p(w.label.length>12?`${w.label.slice(0,12)}…`:w.label);return`<g class="bsx-graph-node"${w.record_id?` data-mem-graph-record="${p(w.record_id)}"`:""} transform="translate(${V.x} ${V.y})" style="cursor:${w.record_id?"pointer":"default"}">
      <circle r="${Q}" fill="${gt}" opacity="${H?.95:.82}" stroke="rgba(255,255,255,.7)" stroke-width="2"><title>${p(w.detail||w.label)}</title></circle>
      <text y="${Q+15}" text-anchor="middle" font-size="${H?13:11}" fill="#3d3a34">${bt}</text>
    </g>`}).join("");return`<div class="bsx-note" style="display:flex;justify-content:space-between;gap:10px;align-items:center"><span>${["relationship","task","item","event","state","fact"].map(w=>`${{relationship:"关系",task:"任务",item:"物品",event:"事件",state:"状态",fact:"事实"}[w]} ${e.counts[w]||0}`).join(" · ")}</span><span class="dim">点节点跳到对应记忆</span></div>
    <div style="overflow:auto;border:1px solid var(--line);border-radius:14px;background:rgba(255,255,255,.35);margin-bottom:12px">
      <svg viewBox="0 0 ${a} ${r}" style="width:100%;min-width:560px;display:block">${j}${E}</svg>
    </div>`}function U(e){let t=(l.scopes||[]).filter(s=>{let b=s.scope;return!(b.group_id&&!me("group",String(b.group_id))||b.type==="group_member"&&b.character_id&&!me("character",String(b.character_id)))}).filter(s=>P(ze(s.scope))),a=t.length?W(t,s=>ze(s.scope),s=>`
      <button class="bsx-row ${l.scope&&JSON.stringify(s.scope)===JSON.stringify(l.scope)?"active":""}" type="button" data-mem-scope="${p(JSON.stringify(s.scope))}">
        <span class="bsx-avatar">${p(C(Oe(s)))}</span>
        <span class="bsx-row-text"><b>${p(Oe(s))}</b><small>${p(s.owner||"")} · ${p(String(s.count??0))} 条</small></span>
      </button>`):_()?T(`${_()} 还没有记忆作用域`,"记忆跟着会话走；切换「全部世界」能看到其它世界，或回舞台聊几句再回来。"):T("暂无记忆作用域","先在会话里聊几句，记忆会按作用域出现在这里。"),r=l.records||[],i=r.length?r.map(s=>`
      <button class="bsx-card" type="button" data-mem-record="${p(s.id)}" style="text-align:left;width:100%;cursor:pointer">
        <header><b>${p(s.kind||"fact")}</b><span>${p(String(s.importance??0))} 重要度 · ${p(Ht(s.status))}</span></header>
        <p>${p(s.text||"")}</p>
        <div class="meta">${(s.tags||[]).map(b=>`<span class="bsx-tag">${p(b)}</span>`).join("")}${s.audit?.length?`<span class="bsx-tag">审计 ${s.audit.length}</span>`:""}</div>
      </button>`).join(""):T("这个作用域还没有记忆","聊过几句后，长期记忆会沉淀在这里，可检查、编辑或删除。"),n=l.record?Ot(l.record,l.isNew):'<p class="bsx-note">选择一条记忆进行编辑，或新增一条。</p>',o=[["","全部状态"],["active","有效"],["superseded","已被取代"],["archived","已归档"]],c=`
    <div class="bsx-detail-head">
      <div><h3>${p(l.scope?Oe(t.find(s=>JSON.stringify(s.scope)===JSON.stringify(l.scope))||{scope:l.scope}):"记忆")}</h3><span class="sub">按作用域隔离 · 有有效期 · 归档不物理删除</span></div>
      <div class="bsx-actions">
        <select class="bsx-select" data-mem-status aria-label="按状态筛选">${o.map(([s,b])=>`<option value="${s}" ${l.status===s?"selected":""}>${b}</option>`).join("")}</select>
        <button class="bsx-btn" type="button" data-act="mem-graph">${l.showGraph?"收起图谱":"看图谱"}</button>
        <button class="bsx-btn primary" type="button" data-act="mem-new">新增记忆</button>
      </div>
    </div>
    ${l.showGraph&&l.graph?jt(l.graph):""}
    <div class="bsx-cards">${i}</div>
    ${n}`;e.innerHTML=q({kicker:"Under World",title:"记忆",count:_()?`${t.length} 个作用域 · ${_()}`:`${t.length} 个作用域 · ${r.length} 条`,rows:a,detail:c})}function Ot(e,t){let a=["fact","event","relationship","promise","preference","secret","world_state","summary"],r=[["active","有效"],["superseded","已被取代"],["archived","已归档"]],i=(e.audit||[]).slice(-6).reverse();return`
    <form class="bsx-form" data-form="memory" autocomplete="off" style="margin-top:12px;padding-top:12px;border-top:1px dashed var(--line)">
      <div class="bsx-detail-head">
        <div><h3>${p(t?"新增记忆":"编辑记忆")}</h3><span class="sub">${p(e.id||"尚未保存")}</span></div>
        <div class="bsx-actions">
          ${t?"":`<button class="bsx-btn" type="button" data-act="mem-archive">${e.status==="archived"?"恢复":"归档"}</button>`}
          ${t?"":'<button class="bsx-btn danger" type="button" data-act="mem-purge">隐私删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-grid">
        <div class="bsx-field"><label for="bsx-memory-kind">类型</label><select id="bsx-memory-kind" name="kind">${a.map(n=>`<option value="${n}" ${e.kind===n?"selected":""}>${n}</option>`).join("")}</select></div>
        <div class="bsx-field"><label for="bsx-memory-status">状态</label><select id="bsx-memory-status" name="status">${r.map(([n,o])=>`<option value="${n}" ${(e.status||"active")===n?"selected":""}>${o}</option>`).join("")}</select></div>
        ${$("主体","subject",e.subject||"")}
        ${$("重要度 0-100","importance",e.importance??50,{type:"number"})}
        ${$("可信度 0-1","confidence",e.confidence??.8,{type:"number"})}
        ${$("生效开始","valid_from_ms",st(e.valid_from_ms),{type:"datetime-local"})}
        ${$("生效结束","valid_to_ms",st(e.valid_to_ms),{type:"datetime-local"})}
        <div class="bsx-field"><label for="bsx-memory-visibility">可见性</label><select id="bsx-memory-visibility" name="visibility">${[["shared","shared · 作用域内公开"],["private","private · 指定角色"],["faction","faction · 指定阵营/角色"],["character_only","character_only · 仅所属角色"]].map(([n,o])=>`<option value="${n}" ${(e.visibility||"shared")===n?"selected":""}>${o}</option>`).join("")}</select></div>
        ${$("可见角色/阵营（逗号分隔）","visible_to",(e.visible_to||[]).join(", "),{placeholder:"lyra, night-watch"})}
      </div>
      ${$("正文","text",e.text||"",{textarea:!0,rows:5})}
      ${$("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      ${$("覆盖的旧记忆 id（逗号分隔）","supersedes",(e.supersedes||[]).join(", "))}
      ${$("来源 source（JSON，可修正）","source",JSON.stringify(e.source||{},null,2),{textarea:!0,rows:4})}
      <p class="bsx-note">现实时钟 created_at ${p(ge(e.created_at_ms))} · updated_at ${p(ge(e.updated_at_ms))}。有效期留空表示永久有效；归档记录保留审计但不再召回。</p>
      ${i.length?`<div class="bsx-note"><b>最近审计</b>${i.map(n=>`<div>${p(n.action)} · ${p(n.actor||"system")} · ${p(ge(n.at_ms))}${n.note?` · ${p(n.note)}`:""}</div>`).join("")}</div>`:""}
    </form>`}async function G(e){e.innerHTML='<div class="bsx-loading">读取记忆库…</div>',await ue();let t=await v("api/memory/overview?all=true");l.scopes=t.scopes||[];let a=l.scopes.filter(n=>!n.scope.group_id||me("group",String(n.scope.group_id))).filter(n=>P(ze(n.scope)));if((l.scope?a.some(n=>JSON.stringify(n.scope)===JSON.stringify(l.scope)):!1)||(l.scope=a.length?a[0].scope:null),!l.scope){l.records=[],U(e);return}let i=await v(`api/memory?${lt(l.scope)}`);l.records=i.records||[],U(e)}function Nt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,r=a.closest("[data-mem-scope]");if(r&&e.contains(r)){try{l.scope=JSON.parse(r.dataset.memScope||"{}"),l.record=null,l.isNew=!1,l.graph=null,l.showGraph=!1,await G(e)}catch(c){d(g(c),!0)}return}let i=a.closest("[data-mem-record]");if(i&&e.contains(i)){l.record=l.records.find(c=>c.id===i.dataset.memRecord)||null,l.isNew=!1,U(e);return}let n=a.closest("[data-mem-graph-record]");if(n&&e.contains(n)){l.record=l.records.find(c=>c.id===n.dataset.memGraphRecord)||null,l.isNew=!1,l.record&&U(e);return}let o=a.closest("[data-act]")?.dataset.act;if(o==="mem-graph"){if(l.showGraph){l.showGraph=!1,U(e);return}if(!l.scope)return;try{l.graph=await v(`api/memory/graph?${lt(l.scope)}`),l.showGraph=!0,U(e)}catch(c){d(`读取记忆图谱失败：${g(c)}`,!0)}}if(o==="mem-new"&&(l.record={id:"",scope:l.scope||void 0,kind:"fact",text:"",importance:50,confidence:.8,visibility:"shared",visible_to:[],tags:[]},l.isNew=!0,U(e)),o==="mem-archive"&&l.record?.id){let c=l.record.status!=="archived";try{let s=await L("api/memory/archive",{scope:l.scope,id:l.record.id,archived:c,reason:c?"后台手动归档":"后台手动恢复"});l.record=s.record||s,await G(e),d(c?"记忆已归档，不再参与召回":"记忆已恢复")}catch(s){d(g(s),!0)}}if(o==="mem-purge"&&l.record?.id){if(!await I("隐私删除会物理移除这条记忆，并清掉同作用域覆盖链里的 id，不能撤销。继续？",{title:"隐私删除",confirmLabel:"永久删除"}))return;try{await L("api/memory/purge",{scope:l.scope,id:l.record.id,reason:"后台隐私删除"}),l.record=null,await G(e),d("记忆已隐私删除")}catch(c){d(g(c),!0)}}}),e.addEventListener("change",async t=>{let a=t.target;a.matches("[data-mem-status]")&&(l.status=String(a.value||""),l.record=null,l.graph=null,l.showGraph=!1,await G(e))}),e.addEventListener("submit",async t=>{let a=t.target;if(a.dataset.form!=="memory")return;t.preventDefault();let r=new FormData(a),i;try{let x=JSON.parse(String(r.get("source")||"{}"));if(!x||typeof x!="object"||Array.isArray(x)){d("来源 source 必须是 JSON 对象",!0);return}i=x}catch(x){d(`来源 source 不是合法 JSON：${g(x)}`,!0);return}let n=Number(r.get("confidence")??.8),o=Number(r.get("importance")??50),c=ot(r.get("valid_from_ms")),s=ot(r.get("valid_to_ms"));if(c!==null&&s!==null&&s<=c){d("生效结束必须晚于生效开始",!0);return}let b={...l.record,id:l.record?.id||"",scope:l.scope||void 0,kind:String(r.get("kind")||"fact"),status:String(r.get("status")||"active"),subject:String(r.get("subject")||"").trim()||null,text:String(r.get("text")||"").trim(),importance:Math.max(0,Math.min(100,Number.isFinite(o)?o:50)),confidence:Math.max(0,Math.min(1,Number.isFinite(n)?n:.8)),visibility:String(r.get("visibility")||"shared"),visible_to:String(r.get("visible_to")||"").split(",").map(x=>x.trim()).filter(Boolean),tags:String(r.get("tags")||"").split(",").map(x=>x.trim()).filter(Boolean),supersedes:String(r.get("supersedes")||"").split(",").map(x=>x.trim()).filter(Boolean),valid_from_ms:c,valid_to_ms:s,source:i};try{let x=b.id?await J(`api/memory/${encodeURIComponent(b.id)}`,b):await L("api/memory",b);l.record=x.record||x,l.isNew=!1,await G(e),d("记忆已保存")}catch(x){d(g(x),!0)}}))}var h={list:[],name:"",preset:null};function pt(e){let t=h.list||[],a=t.length?t.map(i=>`
      <button class="bsx-row ${i.name===h.name?"active":""}" type="button" data-preset="${p(i.name)}">
        <span class="bsx-avatar">${p(C(i.name))}</span>
        <span class="bsx-row-text"><b>${p(i.name)}</b><small>${p(String(i.max_context??""))} ctx · ${p(String(i.max_tokens??""))} tokens</small></span>
      </button>`).join(""):T("还没有预设","可新建一份预设，或基于当前配置另存一份方便切换。"),r=h.preset?`
      <div class="bsx-detail-head">
        <div><h3>${p(h.name)}</h3><span class="sub">JSON · 保存后覆盖同名预设</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="preset-new">新建</button>
          <button class="bsx-btn" type="button" data-act="preset-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="preset-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="preset-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="preset-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">这是完整的 GenerationPreset。采样参数、上下文预算、提示词顺序都可以直接改。</p>
      <textarea class="bsx-json" id="bsx-preset-json" name="preset-json" aria-label="预设 JSON" data-role="preset-json" spellcheck="false">${p(JSON.stringify(h.preset,null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>预设</h3><span class="sub">选择左侧预设，或新建一份</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="preset-new">新建预设</button></div></div>';e.innerHTML=q({kicker:"Tone",title:"预设",count:`${t.length} 份`,rows:a,detail:r})}async function se(e){e.innerHTML='<div class="bsx-loading">读取预设…</div>',h.list=await v("api/presets"),h.name&&!h.list.some(t=>t.name===h.name)&&(h.preset=null),!h.preset&&h.list.length&&(h.name=h.list[0].name,h.preset=await v(`api/presets/${encodeURIComponent(h.name)}`)),pt(e)}function At(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,r=a.closest("[data-preset]");if(r&&e.contains(r)){try{h.name=r.dataset.preset||"",h.preset=await v(`api/presets/${encodeURIComponent(h.name)}`),pt(e)}catch(n){d(g(n),!0)}return}let i=a.closest("[data-act]")?.dataset.act;if(i==="preset-import")try{let n=await be();if(!n)return;let o=await xe(n),c=String(o?.name||n.name.replace(/\.json$/i,"")||"导入预设").trim();if(h.list?.some(b=>b.name===c)&&!await I(`预设「${c}」已存在，覆盖？`,{title:"覆盖预设",confirmLabel:"覆盖"}))return;let s=await L("api/presets/import",{name:c,data:o});h.name=s.name||c,h.preset=await v(`api/presets/${encodeURIComponent(h.name)}`),await se(e),d(`预设「${h.name}」已导入`)}catch(n){d(`导入预设失败：${g(n)}`,!0)}if(i==="preset-export"&&h.name)try{await te(`api/presets/${encodeURIComponent(h.name)}/export`,fe(h.name,"preset"))}catch(n){d(`导出预设失败：${g(n)}`,!0)}if(i==="preset-new"){let n=await X({title:"新建预设",message:"预设名称",placeholder:"例如：我的常用预设",confirmLabel:"创建"});if(!n)return;try{let o=await L("api/presets",{name:n.trim(),preset:{}});h.name=o.name||n.trim(),h.preset=await v(`api/presets/${encodeURIComponent(h.name)}`),await se(e),d("预设已创建")}catch(o){d(g(o),!0)}}if(i==="preset-save"&&h.name)try{let n=ne(e,'[data-role="preset-json"]')||"{}",o=JSON.parse(n);if(!o||typeof o!="object"||Array.isArray(o))throw new Error("预设必须是对象");h.preset=await J(`api/presets/${encodeURIComponent(h.name)}`,o),await se(e),d("预设已保存")}catch(n){d(g(n),!0)}if(i==="preset-delete"&&h.name){if(!await I(`删除预设「${h.name}」？`,{title:"删除预设",confirmLabel:"删除"}))return;try{await A("DELETE",`api/presets/${encodeURIComponent(h.name)}`),h.name="",h.preset=null,await se(e),d("预设已删除")}catch(n){d(g(n),!0)}}}))}var y={list:[],id:"",group:null};function ut(e){let a=(y.list||[]).filter(n=>P(n.world_id||"")),r=a.length?W(a,n=>n.world_id||"",n=>`
      <button class="bsx-row ${n.id===y.id?"active":""}" type="button" data-group="${p(n.id)}">
        <span class="bsx-avatar">${p(C(n.name))}</span>
        <span class="bsx-row-text"><b>${p(n.name||n.id)}</b><small>${p(String((n.members||[]).length))} 位成员</small></span>
      </button>`):_()?T(`${_()} 还没有群像`,"群像要在这场世界里成团；切换「全部世界」可以看其它世界，或回舞台用设定师生成。"):T("还没有群像","群像会结合多个角色生成；请先确认角色库里已有角色。"),i=y.group?`
      <div class="bsx-detail-head">
        <div><h3>${p(y.group.name||y.id)}</h3><span class="sub">群像 · ${p(y.id)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="group-import">导入群像</button>
          <button class="bsx-btn" type="button" data-act="group-export">导出群像</button>
          <button class="bsx-btn danger" type="button" data-act="group-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="group-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">至少保留一位成员；成员是角色卡 id。群会话和聊天记录在舞台里管理。</p>
      <textarea class="bsx-json" id="bsx-group-json" name="group-json" aria-label="群像 JSON" data-role="group-json" spellcheck="false">${p(JSON.stringify(y.group,null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>群像</h3><span class="sub">选择左侧群像查看配置</span></div></div>';e.innerHTML=q({kicker:"Under World",title:"群像",count:_()?`${a.length} 组 · ${_()}`:`${a.length} 组`,rows:r,detail:i})}async function Se(e){e.innerHTML='<div class="bsx-loading">读取群像…</div>',y.list=await v("api/groups"),y.id&&!y.list.some(t=>t.id===y.id)&&(y.group=null),!y.group&&y.list.length&&(y.id=y.list[0].id,y.group=await v(`api/groups/${encodeURIComponent(y.id)}`)),ut(e)}function It(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,r=a.closest("[data-group]");if(r&&e.contains(r)){try{y.id=r.dataset.group||"",y.group=await v(`api/groups/${encodeURIComponent(y.id)}`),ut(e)}catch(n){d(g(n),!0)}return}let i=a.closest("[data-act]")?.dataset.act;if(i==="group-import")try{let n=await be();if(!n)return;let o=await xe(n),c=await L("api/groups/import",o);y.id=c.id||"",y.group=c,await Se(e),d(`群像「${c.name||c.id}」已导入`)}catch(n){d(`导入群像失败：${g(n)}`,!0)}if(i==="group-export"&&y.id)try{await te(`api/groups/${encodeURIComponent(y.id)}/export`,fe(y.group?.name||y.id,"group"))}catch(n){d(`导出群像失败：${g(n)}`,!0)}if(i==="group-save"&&y.id)try{let n=ne(e,'[data-role="group-json"]')||"{}",o=JSON.parse(n);if(!o||typeof o!="object"||Array.isArray(o))throw new Error("群像必须是对象");if(!Array.isArray(o.members)||!o.members?.length)throw new Error("群像至少需要一个成员");y.group=await J(`api/groups/${encodeURIComponent(y.id)}`,o),await Se(e),d("群像已保存")}catch(n){d(g(n),!0)}if(i==="group-delete"&&y.id){if(!await I(`删除群像「${y.group?.name||y.id}」？群会话会一起删除。`,{title:"删除群像",confirmLabel:"删除"}))return;try{await A("DELETE",`api/groups/${encodeURIComponent(y.id)}`),y.id="",y.group=null,await Se(e),d("群像已删除")}catch(n){d(g(n),!0)}}}))}var D={quickReplies:[],regexRules:[]};function mt(e){e.innerHTML=`
    <div class="bsx-two">
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>快捷回复</h3><span class="sub">${D.quickReplies.length} 条 · 填字或执行命令</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="quick-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / label / message / command / automation_id。command 为空时把 message 填进输入框；非空时按行执行：send / insert / regenerate / continue / swipe / toast / delay。automation_id 匹配世界书条目的 automationId 时，条目激活后自动执行。</p>
        <textarea class="bsx-json" id="bsx-quick-json" name="quick-json" aria-label="快捷回复 JSON" style="min-height:260px" data-role="quick-json" spellcheck="false">${p(JSON.stringify(D.quickReplies,null,2))}</textarea>
      </section>
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>正则规则</h3><span class="sub">${D.regexRules.length} 条 · 生成前后替换</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="regex-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / name / pattern / replacement / enabled / target / min_depth / max_depth / display_only / prompt_only / run_on_edit。target 可选 user_input / assistant / slash_command（旁白与斜杠命令消息）/ world_info / reasoning / both。depth 省略或为 0 时只改当前这条消息；填 3 表示连同最近三条历史一起改（只改送进 prompt 的副本，不动聊天文件）。display_only 设为 true 时后端完全不碰它，只在工作台渲染消息时执行——适合"把星号换成动作描写""把 OOC 隐藏起来"这类只想换个看法、不想改存档的规则。prompt_only 设为 true 时只在拼提示词时生效（世界书正文、送进 prompt 的历史/当前输入副本；target=world_info 时 atDepth 条目还会按 min_depth/max_depth 过滤条目深度），不改落盘正文与显示。run_on_edit 设为 true 时，用户编辑已保存消息并保存后会重新套用这条规则；默认 false（编辑保存不改写用户输入的内容）。</p>
        <textarea class="bsx-json" id="bsx-regex-json" name="regex-json" aria-label="正则规则 JSON" style="min-height:260px" data-role="regex-json" spellcheck="false">${p(JSON.stringify(D.regexRules,null,2))}</textarea>
      </section>
    </div>`}async function zt(e){e.innerHTML='<div class="bsx-loading">读取快捷回复与正则…</div>';let[t,a]=await Promise.all([v("api/quick-replies"),v("api/regex-rules")]);D.quickReplies=t||[],D.regexRules=a||[],mt(e)}function Pt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target.closest("[data-act]")?.dataset.act;if(a!=="quick-save"&&a!=="regex-save")return;let r=a==="quick-save";try{let i=ne(e,`[data-role="${r?"quick":"regex"}-json"]`)||"[]",n=JSON.parse(i);if(!Array.isArray(n))throw new Error("必须是数组");await J(r?"api/quick-replies":"api/regex-rules",n),r?D.quickReplies=n:D.regexRules=n,mt(e),d("已保存")}catch(i){d(g(i),!0)}}))}var Pe={data:null};function Jt(e){let t=Pe.data?.extensions||[],a=Pe.data?.summary||{},r=t.length?t.map(i=>`
      <article class="bsx-ext ${i.enabled?"":"off"}">
        <header>
          <div><b>${p(i.label||i.id)}</b><br><code>${p(i.id)}</code> <span class="bsx-tag">${i.builtin?"内置":"外部"}</span></div>
          <button class="bsx-btn ${i.enabled?"":"primary"}" type="button" data-ext="${p(i.id)}" data-enabled="${i.enabled?"1":"0"}">${i.enabled?"停用":"启用"}</button>
        </header>
        <p>${p(i.description||"")}</p>
        <div class="meta">${(i.endpoints||[]).map(n=>`<span class="bsx-tag">${p(n)}</span>`).join("")}</div>
      </article>`).join(""):T("没有已注册扩展","扩展通过插件接入，当前环境还没有已注册的扩展。");e.innerHTML=`
    <div class="bsx-detail-head">
      <div><h3>扩展</h3><span class="sub">${p(String(a.enabled??""))} 启用 / ${p(String(a.total??t.length))} 总计 · 改动即时生效</span></div>
      <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="ext-reload">重新扫描 data/extensions</button></div>
    </div>
    <div class="bsx-ext-grid">${r}</div>`}async function Je(e){e.innerHTML='<div class="bsx-loading">读取扩展…</div>',Pe.data=await v("api/extensions"),Jt(e)}function qt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target;if(a.closest("[data-act]")?.dataset.act==="ext-reload"){try{await L("api/extensions/reload",{}),await Je(e),d("扩展清单已重新扫描")}catch(o){d(g(o),!0)}return}let i=a.closest("[data-ext]");if(!i||!e.contains(i))return;let n=i.dataset.enabled==="1";try{await L(`api/extensions/${encodeURIComponent(i.dataset.ext||"")}`,{enabled:!n}),await Je(e),d(n?"扩展已停用":"扩展已启用")}catch(o){d(g(o),!0)}}))}var Dt=e=>({characters:e.querySelector("#panel-characters"),worlds:e.querySelector("#panel-worlds"),memory:e.querySelector("#panel-memory"),scene:e.querySelector("#panel-scene"),presets:e.querySelector("#panel-presets"),groups:e.querySelector("#panel-groups"),actions:e.querySelector("#panel-actions"),extensions:e.querySelector("#panel-extensions")}),Ne={characters:Ie,worlds:ie,memory:G,scene:rt,presets:se,groups:Se,actions:zt,extensions:Je},Ut={characters:Mt,worlds:Rt,memory:Nt,scene:it,presets:At,groups:It,actions:Pt,extensions:qt};function sn(e,{tab:t="worlds",onTabChange:a}={}){if(!e)throw new Error("mountBackstage: root is required");Ye();let r=Dt(e);for(let[c,s]of Object.entries(r)){if(!s)throw new Error(`mountBackstage: missing panel-${c}`);Ut[c](s)}let i={tab:r[t]?t:"worlds"};function n(c){let s=r[c]?c:"worlds";i.tab=s;let b=r[s];if(!b)return s;e.querySelectorAll("[data-tab]").forEach(E=>{E.classList.toggle("active",E.dataset.tab===s)}),Object.entries(r).forEach(([E,K])=>{K&&(K.hidden=E!==s)});let x=e.querySelector(`[data-tab="${s}"] span`)?.textContent?.trim()||e.querySelector(`[data-tab="${s}"]`)?.textContent?.trim()||"",j=e.querySelector("#crumb");return j&&(j.textContent=x),a?.(s),Promise.resolve(Ne[s](b)).catch(E=>{b.innerHTML=He(E),d(g(E),!0)}),s}e.querySelectorAll("[data-tab]").forEach(c=>{c.addEventListener("click",()=>n(c.dataset.tab||""))});let o=e.querySelector("#bsWorldScope");return Ke().then(c=>{o&&Qe(o,c)}).catch(c=>console.warn("世界列表读取失败，作用域选择器未渲染",c)),window.addEventListener(Le,()=>{let c=r[i.tab];c&&Promise.resolve(Ne[i.tab](c)).catch(s=>{c.innerHTML=He(s),d(g(s),!0)})}),v("api/server").then(c=>{let s=e.querySelector("#serverModel"),b=e.querySelector("#serverData");s&&(s.textContent=c.model||"—"),b&&(b.textContent=c.data_dir||"—")}).catch(c=>console.warn("后台 server 信息读取失败",c)),v("api/settings").then(c=>{let s=e.querySelector("#adminProviderName"),b=e.querySelector("#tokenizerName");s&&(s.textContent=Ve(c.provider,c.api_base)),b&&(b.textContent=c.services?.embedding_model||"hash")}).catch(c=>console.warn("后台 settings 信息读取失败",c)),n(i.tab),{setTab:n,getTab:()=>i.tab,reload:()=>{let c=r[i.tab];return c?Ne[i.tab](c):Promise.resolve()}}}export{sn as mountBackstage};
