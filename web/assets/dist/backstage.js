var te={agentContext:"dimworld:agent-context",agentDraftsChanged:"dimworld:agent-drafts-changed",agentRoleChanged:"dimworld:agent-role-changed",characterAvatarChanged:"dimworld:character-avatar-changed",characterAssetsChanged:"dimworld:character-assets-changed",chatLoaded:"dimworld:chat-loaded",closeCreator:"dimworld:close-creator",composerModeChanged:"dimworld:composer-mode-changed",creatorClosed:"dimworld:creator-closed",creatorOpened:"dimworld:creator-opened",expressionStyleChanged:"dimworld:expression-style-changed",groupSession:"dimworld:group-session",openAgent:"dimworld:open-agent",openCreator:"dimworld:open-creator",sceneChanged:"dimworld:scene-changed",sceneChatsChanged:"dimworld:scene-chats-changed",switchScene:"dimworld:switch-scene",themechange:"dimworld:themechange",toggleBrowser:"dimworld:toggle-browser",usageRefresh:"dimworld:usage-refresh",worldInfoActivated:"dimworld:world-info-activated"};function _(e){return String(e??"").replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;").replace(/'/g,"&#39;")}function oe(e){return _(e).replace(/`/g,"&#96;")}var re=null,N=null,Ne=null;function or(){if(re)return re;let e=document.createElement("div");return e.className="modal-backdrop",e.id="dialogOverlay",e.hidden=!0,e.innerHTML=`
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="dialogTitle" tabindex="-1">
      <div class="modal-head"><h3 id="dialogTitle"></h3></div>
      <div class="modal-body" id="dialogBody"></div>
      <div class="modal-foot">
        <button class="ghost-btn" id="dialogCancel" type="button">取消</button>
        <button class="send-btn" id="dialogConfirm" type="button">确认</button>
      </div>
    </div>`,document.body.append(e),e.addEventListener("click",t=>{t.target===e&&N?.finish(!1)}),e.querySelector("#dialogCancel")?.addEventListener("click",()=>N?.finish(!1)),e.querySelector("#dialogConfirm")?.addEventListener("click",()=>N?.finish(!0)),window.addEventListener("keydown",t=>{if(!(!N||!re||re.hidden)){if(t.key==="Escape"){t.preventDefault(),t.stopPropagation(),N.finish(!1);return}if(t.key==="Tab"){let r=re.querySelector(".modal");if(!r)return;let a=[...r.querySelectorAll("input, textarea, button:not([disabled])")].filter(i=>i.getClientRects().length>0);if(!a.length)return;t.preventDefault();let n=a.indexOf(document.activeElement),o=t.shiftKey?n<=0?a.length-1:n-1:n<0||n===a.length-1?0:n+1;a[o].focus();return}if(t.key==="Enter"&&N.kind==="text"&&N.input){if(N.input instanceof HTMLTextAreaElement&&!t.ctrlKey&&!t.metaKey)return;t.preventDefault(),t.stopPropagation(),N.finish(!0)}}},!0),re=e,e}function st(e,t,r,a,n,o,i){let s=or(),l=s.querySelector("#dialogTitle"),p=s.querySelector("#dialogBody"),d=s.querySelector("#dialogCancel"),y=s.querySelector("#dialogConfirm");if(!l||!p||!d||!y){i(!1);return}Ne=document.activeElement instanceof HTMLElement?document.activeElement:null,l.textContent=t,p.innerHTML=r,d.textContent="取消",y.textContent=a,y.classList.toggle("danger",n),s.hidden=!1;let L={kind:e,input:p.querySelector("#dialogText")||void 0,finish:u=>{if(N!==L)return;N=null,u&&o(s),s.hidden=!0;let g=Ne;Ne=null,g&&g.isConnected&&!g.closest("[inert]")&&g.focus({preventScroll:!0}),i(u)}};N=L;let $=L.input||y;setTimeout(()=>{N===L&&($.focus(),L.input instanceof HTMLInputElement&&L.input.select())},30)}function F(e,t={}){return new Promise(r=>{st("confirm",t.title||"请确认",`<p class="dialog-message">${_(e)}</p>`,t.confirmLabel||"确认",t.danger!==!1,()=>{},a=>r(a))})}function be(e){return new Promise(t=>{let r=null,a=e.multiline?`<textarea id="dialogText" rows="4" placeholder="${oe(e.placeholder||"")}">${_(e.defaultValue||"")}</textarea>`:`<input id="dialogText" type="text" value="${oe(e.defaultValue||"")}" placeholder="${oe(e.placeholder||"")}">`,n=`${e.message?`<p class="dialog-message">${_(e.message)}</p>`:""}<div class="field"><div class="field-head"><span class="field-label">${_(e.title)}</span></div>${a}</div>`;st("text",e.title,n,e.confirmLabel||"确认",!1,o=>{r=(o.querySelector("#dialogText")?.value||"").trim()},o=>t(o?r:null))})}var ir=(()=>{let e=location.pathname.replace(/\/[^/]*$/,"");return e==="/"?"":e.replace(/\/$/,"")})();function k(e){if(e instanceof Error)return e.message;if(typeof e=="string")return e;try{return JSON.stringify(e)}catch{return String(e)}}function j(e){return`${ir}/${e}`.replace(/\/{2,}/g,"/")}var fe="dimworld_token";(()=>{try{let e=new URL(location.href),t=e.searchParams.get("token");if(!t||!t.trim())return;localStorage.setItem(fe,t.trim()),e.searchParams.delete("token"),history.replaceState(null,"",`${e.pathname}${e.search}${e.hash}`)}catch{}})();function ie(){try{return localStorage.getItem(fe)||""}catch{return""}}function A(e={}){let t=ie();if(!t)return e;let r=new Headers(e.headers||{});return r.set("x-dimworld-token",t),{...e,headers:r}}function sr(){try{localStorage.removeItem(fe)}catch{}}async function je(){let e=await be({title:"访问令牌",message:"这个服务开启了访问令牌校验。请输入访问令牌（启动参数 --token 或环境变量 DIMWORLD_TOKEN）：",placeholder:"访问令牌",confirmLabel:"保存"});if(!e)return!1;try{localStorage.setItem(fe,e)}catch{}return!0}function G(e){let t=j(e),r=ie();if(!r)return t;let a=t.includes("?")?"&":"?";return`${t}${a}token=${encodeURIComponent(r)}`}async function xe(e,t=""){let r=/^https?:\/\//i.test(e)?e:j(e),a=new URL(r,location.href).origin===location.origin,n=a?A():{},o=await fetch(r,n);if(o.status===401&&a){if(!ie()&&!await je())throw new Error("需要访问令牌");o=await fetch(r,A())}if(!o.ok){let p=`${o.status} ${o.statusText}`;try{let d=await o.json();typeof d.error=="string"&&d.error&&(p=d.error)}catch{}throw new Error(p)}let i=await o.blob(),s=URL.createObjectURL(i),l=document.createElement("a");l.href=s,l.download=t||"",l.rel="noopener",document.body.append(l),l.click(),l.remove(),setTimeout(()=>URL.revokeObjectURL(s),6e4)}typeof document<"u"&&document.addEventListener("click",e=>{let t=e.target;if(!(t instanceof Element))return;let r=t.closest("a[href]");if(!r||r.target==="_blank"||r.hasAttribute("data-no-fetch"))return;let a;try{a=new URL(r.href,location.href)}catch{return}a.origin===location.origin&&/\/(export|download)(\/|$)/.test(a.pathname)&&(e.preventDefault(),xe(a.href,r.getAttribute("download")||"").catch(n=>m(`下载失败：${k(n)}`,!0)))},!0);async function lr(e,t={}){let r=await fetch(j(e),A(t));return r.status!==401||!ie()&&!await je()||(r=await fetch(j(e),A(t)),r.status!==401)||(sr(),!await je())?r:fetch(j(e),A(t))}async function dt(e,t={}){let r=await lr(e,t);if(!r.ok){let a=`${r.status} ${r.statusText}`;try{let n=await r.json();typeof n.error=="string"&&n.error&&(a=n.error)}catch{}throw new Error(a)}return{data:await r.json(),response:r}}async function S(e,t={}){return(await dt(e,t)).data}function ct(e,t,r){let a=new Headers(r.headers||{});return a.has("content-type")||a.set("content-type","application/json"),{...r,method:e,headers:a,body:JSON.stringify(t??{})}}function q(e,t=void 0,r={}){return S(e,ct("POST",t,r))}function B(e,t=void 0,r={}){return S(e,ct("PUT",t,r))}document.addEventListener("error",e=>{let t=e.target;if(!(t instanceof HTMLImageElement)||!t.classList.contains("avatar")&&!t.classList.contains("msg-avatar"))return;t.hidden=!0;let r=t.nextElementSibling;r instanceof HTMLElement&&r.classList.contains("avatar-fallback")&&(r.hidden=!1)},!0);function W(e){return Array.from(String(e||"?").trim())[0]||"?"}var ge={openai:"OpenAI",deepseek:"DeepSeek",moonshot:"Moonshot",openrouter:"OpenRouter",mistralai:"Mistral",groq:"Groq",xai:"xAI",fireworks:"Fireworks",siliconflow:"SiliconFlow",custom:"自定义 / 本地",claude:"Anthropic Claude",makersuite:"Google Gemini","text-generation-webui":"Text Generation WebUI",koboldai:"KoboldAI"};function Ae(e,t=""){let r=String(e||"").trim().toLowerCase(),a=String(t||"").trim();return r==="custom"||r==="openai"&&a&&!/^https:\/\/api\.openai\.com(?:\/|$)/i.test(a)?ge.custom:ge[r]||String(e||"")||ge.custom}var lt=0;function m(e,t=!1){let r=document.getElementById("toast");r&&(r.textContent=e,r.classList.toggle("error",t),r.hidden=!1,clearTimeout(lt),lt=setTimeout(()=>{r.hidden=!0},t?4200:2400))}var Oe=_,mt="cysj.admin.world",qe="admin-scope-change",P={world:dr()};function dr(){try{return localStorage.getItem(mt)||""}catch{return""}}function R(){return P.world}function ut(e){P.world=e||"";try{localStorage.setItem(mt,P.world)}catch{}window.dispatchEvent(new CustomEvent(qe))}function Q(e){return!P.world||(e||"")===P.world}var he=[];async function bt(){if(he.length)return he;let e=await S("api/worlds");return he=(Array.isArray(e)?e:[]).map(t=>String(t.name||"")).filter(Boolean),he}var Fe={},pt=!1;async function gt(){if(pt)return;pt=!0;let[e,t]=await Promise.all([S("api/actors").catch(()=>[]),S("api/groups").catch(()=>[])]);for(let r of Array.isArray(e)?e:[])r?.id&&(Fe[`character:${r.id}`]=r.world_id||"");for(let r of Array.isArray(t)?t:[])r?.id&&(Fe[`group:${r.id}`]=r.world_id||"")}function ft(e,t){return Fe[`${e}:${t}`]||""}function cr(e,t){return`<div class="bsx-world-head"><span>${Oe(e||"未归属世界")}</span><em>${t}</em></div>`}function se(e,t,r){let a=e.filter(o=>Q(t(o)));if(!a.length)return"";if(P.world)return a.map(r).join("");let n=new Map;for(let o of a){let i=t(o)||"未归属世界",s=n.get(i);s?s.push(o):n.set(i,[o])}return[...n.entries()].sort((o,i)=>i[1].length-o[1].length||o[0].localeCompare(i[0],"zh")).map(([o,i])=>cr(o,i.length)+i.map(r).join("")).join("")}function xt(e,t){let r=['<option value="">全部世界</option>'].concat(t.map(n=>`<option value="${Oe(n)}">${Oe(n)}</option>`)).join("");e.innerHTML=`
    <label class="bs-scope-field">
      <span>当前世界</span>
      <select id="bsWorldScopeSelect" aria-label="选择后台作用域世界">${r}</select>
    </label>`;let a=e.querySelector("#bsWorldScopeSelect");a&&(t.includes(P.world)?a.value=P.world:P.world&&ut(""),a.addEventListener("change",()=>ut(a.value)))}var O=_,ur=`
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
#adminView .bsx-world-profile{display:flex;flex-direction:column;gap:10px;margin-bottom:12px;padding:12px;border:1px solid rgba(211,165,102,.18);border-radius:10px;background:rgba(211,165,102,.03)}
#adminView .bsx-world-profile h4{margin:0;font-size:12px;font-weight:600;color:var(--ink)}
#adminView .bsx-world-profile .sub{margin:2px 0 0;font-size:10px;color:var(--faint)}
#adminView .bsx-custom-rows{display:flex;flex-direction:column;gap:6px}
#adminView .bsx-custom-row{display:grid;grid-template-columns:minmax(90px,1fr) minmax(130px,1.6fr) minmax(90px,1fr) auto;gap:6px;align-items:center}
#adminView .bsx-custom-row input{
  width:100%;box-sizing:border-box;padding:7px 9px;border:1px solid var(--line);border-radius:6px;
  background:rgba(0,0,0,.2);color:var(--ink);font:inherit;font-size:11.5px;line-height:1.55;outline:none;min-width:0;
}
#adminView .bsx-custom-row input:focus{border-color:rgba(211,165,102,.55);background:rgba(211,165,102,.04)}
#adminView .bsx-custom-empty{margin:0;font-size:10.5px;color:var(--faint)}
#adminView .bsx-mut-badge{display:inline-block;margin-left:4px;padding:1px 5px;border-radius:999px;font-size:9px;line-height:1.5;font-weight:500;vertical-align:1px;letter-spacing:0}
#adminView .bsx-mut-badge.fixed{color:#8fb8d8;background:rgba(120,170,220,.13);border:1px solid rgba(120,170,220,.22)}
#adminView .bsx-mut-badge.mutable{color:#e0b77a;background:rgba(211,165,102,.13);border:1px solid rgba(211,165,102,.28)}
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
  #adminView .bsx-custom-row{grid-template-columns:1fr 1fr}
  #adminView .bsx-custom-row .bsx-btn{grid-column:2;justify-self:end}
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
#adminView .bsx-asset-section{margin-bottom:16px;padding:12px;border:1px solid var(--line);border-radius:8px;background:rgba(0,0,0,.12)}
#adminView .bsx-asset-section .bsx-detail-head{margin-bottom:8px}
#adminView .bsx-asset-grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(150px,1fr));gap:10px}
#adminView .bsx-asset-card{border:1px solid var(--line);border-radius:8px;background:rgba(0,0,0,.16);overflow:hidden;display:flex;flex-direction:column}
#adminView .bsx-asset-preview{display:flex;align-items:center;justify-content:center;height:150px;padding:0;border:0;border-bottom:1px solid var(--line);background:rgba(0,0,0,.22);cursor:zoom-in}
#adminView .bsx-asset-preview img{max-width:100%;max-height:100%;object-fit:contain}
#adminView .bsx-asset-meta{display:flex;align-items:baseline;justify-content:space-between;gap:6px;padding:7px 9px 3px}
#adminView .bsx-asset-meta b{overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-family:var(--serif);font-size:11.5px;font-weight:500;color:var(--ink)}
#adminView .bsx-asset-meta small{flex:none;font-size:9px;color:var(--faint)}
#adminView .bsx-asset-actions{display:flex;justify-content:flex-end;padding:0 9px 8px}
#adminView .bsx-asset-empty{grid-column:1/-1;padding:14px;border:1px dashed var(--line);border-radius:8px;font-size:10.5px;color:var(--faint);text-align:center}
#adminView .bsx-asset-lightbox{position:fixed;inset:0;z-index:120;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:10px;padding:24px;background:rgba(0,0,0,.82);cursor:zoom-out}
#adminView .bsx-asset-lightbox img{max-width:92vw;max-height:82vh;object-fit:contain;border:1px solid var(--line);border-radius:8px;cursor:default}
#adminView .bsx-asset-lightbox span{font-size:11px;color:var(--ink)}
#adminView .bsx-asset-lightbox-close{position:absolute;top:18px;right:22px;width:34px;height:34px;border:1px solid var(--line);border-radius:50%;background:rgba(0,0,0,.35);color:var(--ink);font-size:20px;cursor:pointer}
#adminView .lore-list-tools{display:flex;flex-direction:column;gap:7px;padding:8px;border-bottom:1px solid var(--line)}
#adminView .lore-list-tools input{
  width:100%;box-sizing:border-box;padding:6px 8px;border:1px solid var(--line);border-radius:6px;
  background:rgba(0,0,0,.2);color:var(--ink);font:inherit;font-size:10.5px;outline:none;
}
#adminView .lore-kinds{display:flex;flex-wrap:wrap;gap:4px}
#adminView .lore-kind-chip{
  padding:3px 7px;border:1px solid var(--line);border-radius:999px;background:transparent;
  color:var(--muted);font:inherit;font-size:9.5px;cursor:pointer;
}
#adminView .lore-kind-chip:hover{color:var(--ink);border-color:rgba(211,165,102,.45)}
#adminView .lore-kind-chip.active{color:var(--brass);border-color:rgba(211,165,102,.5);background:rgba(211,165,102,.12)}
#adminView .bsx-inline-checks{display:flex;flex-wrap:wrap;gap:14px;padding:3px 0}
#adminView .bsx-check{display:flex;align-items:center;gap:6px;font-size:11px;color:var(--muted);cursor:pointer}
#adminView .bsx-lore-block{margin-top:6px;padding:12px;border:1px solid var(--line);border-radius:8px;background:rgba(0,0,0,.12)}
#adminView .bsx-rel-row{display:grid;grid-template-columns:1.1fr .9fr 1.1fr auto;gap:6px;align-items:center;margin-bottom:6px}
#adminView .bsx-rel-row select,#adminView .bsx-rel-row input{
  width:100%;box-sizing:border-box;padding:6px 8px;border:1px solid var(--line);border-radius:6px;
  background:rgba(0,0,0,.2);color:var(--ink);font:inherit;font-size:10.5px;outline:none;
}
#adminView .lore-graph-wrap{margin:8px 0;border:1px solid var(--line);border-radius:8px;background:rgba(0,0,0,.12);overflow:auto}
#adminView .lore-graph{display:block;width:100%;min-width:520px;height:auto}
#adminView .lore-graph line{stroke:rgba(211,165,102,.45);stroke-width:1.2}
#adminView .lore-graph circle{fill:var(--brass);stroke:var(--ink);stroke-width:1}
#adminView .lore-graph .external circle{fill:none;stroke:var(--muted)}
#adminView .lore-graph text{fill:var(--muted);font-size:11px;text-anchor:middle}
#adminView .lore-graph .lore-edge-label{fill:var(--faint);font-size:9px}
#adminView .lore-graph .lore-node{cursor:pointer}
@media (max-width:820px){
  #adminView .bsx-rel-row{grid-template-columns:1fr}
  #adminView:not([hidden]){display:block;overflow:auto}
  #adminView .backstage-shell{flex:none;height:auto;overflow:visible}
  #adminView .manage-main{height:auto;overflow:visible}
  html body #adminView .manage-panel:not([hidden]):has(> .bsx){height:auto;overflow:visible;display:block}
  html body #adminView .manage-panel > .bsx{height:auto}
  html body #adminView .manage-panel > .bsx > .bsx-list{height:auto;display:block;overflow:visible}
  html body #adminView .manage-panel > .bsx .bsx-rows{max-height:210px;overflow-y:auto}
  html body #adminView .manage-panel > .bsx > .bsx-detail{height:auto;overflow:visible}
}

`;function ht(){if(document.getElementById("backstageRuntimeStyle"))return;let e=document.createElement("style");e.id="backstageRuntimeStyle",e.textContent=ur,document.head.append(e)}async function D(e,t,r){let a={},n={method:e,headers:a};r!==void 0&&(a["content-type"]="application/json",n.body=JSON.stringify(r));let o=await fetch(j(t),A(n));if(!o.ok){let i=`${o.status} ${o.statusText}`;try{i=(await o.json()).error||i}catch{}throw new Error(i)}return o.status===204?null:o.json()}function U({kicker:e,title:t,count:r,rows:a,detail:n}){return`
    <div class="bsx">
      <aside class="bsx-list">
        <div class="bsx-head">
          <div><div class="eyebrow">${O(e)}</div><h2>${O(t)}</h2></div>
          <div class="bsx-count">${O(r)}</div>
        </div>
        <div class="bsx-rows">${a}</div>
      </aside>
      <section class="bsx-detail">${n}</section>
    </div>`}function x(e,t,r,{textarea:a=!1,rows:n=3,type:o="text",placeholder:i=""}={}){let s=O(r??""),l=`bsx-${t}`;return a?`<div class="bsx-field"><label for="${l}">${O(e)}</label><textarea id="${l}" name="${O(t)}" rows="${n}">${s}</textarea></div>`:`<div class="bsx-field"><label for="${l}">${O(e)}</label><input id="${l}" name="${O(t)}" type="${O(o)}" value="${s}" placeholder="${O(i)}" autocomplete="off" /></div>`}function ye(e){let t=Number(e);return!Number.isFinite(t)||t<=0?"—":new Date(t).toLocaleString("zh-CN",{hour12:!1})}function Be(){return new Promise(e=>{let t=document.createElement("input");t.type="file",t.accept="application/json,.json",t.hidden=!0,t.addEventListener("change",()=>{let r=t.files?.[0]||null;t.remove(),e(r)}),t.addEventListener("cancel",()=>{t.remove(),e(null)}),document.body.appendChild(t),t.click()})}async function We(e){let t=await e.text();try{return JSON.parse(t)}catch(r){throw new Error(`JSON 解析失败：${k(r)}`)}}function Pe(e,t){return`${String(e||"").trim().replace(/[\\/:*?"<>|]+/g,"-").slice(0,80)||t}.json`}function we(e,t){let r=e.querySelector(t);return r instanceof HTMLInputElement||r instanceof HTMLTextAreaElement||r instanceof HTMLSelectElement?r.value:""}function C(e,t=""){return`<div class="bsx-empty"><b>${O(e)}</b>${t?`<span>${O(t)}</span>`:""}</div>`}function le(e){return`<div class="bsx-error">读取失败：${O(k(e))}</div>`}function ve(e){let t=G(`api/characters/${encodeURIComponent(e)}/avatar`);return`${t}${t.includes("?")?"&":"?"}v=${Date.now()}`}function De(e){return String(e||"").split(/\r?\n/).map(t=>t.trim()).filter(Boolean)}function ke(e,t){let r=String(e||"").trim();if(!r)return t;try{return JSON.parse(r)}catch(a){throw new Error(`JSON 格式错误：${k(a)}`)}}var ze=["alloy","echo","fable","onyx","nova","shimmer"];function yt(e){let t=e&&!ze.includes(e)?[e,...ze]:ze;return['<option value="">跟随全局</option>'].concat(t.map(r=>`<option value="${r}"${r===e?" selected":""}>${r}</option>`)).join("")}async function $e(e,t=1024){if(!e||!/^image\//.test(e.type))throw new Error("请选择图片文件");let r=URL.createObjectURL(e);try{let a=await new Promise((l,p)=>{let d=new Image;d.onload=()=>l(d),d.onerror=()=>p(new Error("图片读取失败")),d.src=r}),n=Math.min(1,t/Math.max(a.naturalWidth,a.naturalHeight)),o=document.createElement("canvas");o.width=Math.max(1,Math.round(a.naturalWidth*n)),o.height=Math.max(1,Math.round(a.naturalHeight*n));let i=o.getContext("2d");if(!i)throw new Error("浏览器无法处理图片");i.drawImage(a,0,0,o.width,o.height);let s=await new Promise(l=>o.toBlob(l,"image/png"));if(!s)throw new Error("图片转 PNG 失败");return s}finally{URL.revokeObjectURL(r)}}var H=_,ae={scopes:null,groupIds:null},wt=new Map;function pr(e){let t=wt.get(e);return t||(t={scopeKey:"",status:"",records:[],record:null,isNew:!1,graph:null,showGraph:!1,loadedFor:""},wt.set(e,t)),t}function mr(e){return e.characterId?`character:${e.characterId}`:e.worldId?`world:${e.worldId}`:`group:${e.groupId||""}`}function br(e,t){return e?t.characterId?String(e.character_id||"")===t.characterId:t.worldId?e.type==="world"&&String(e.world_id||"")===t.worldId:t.groupId?e.type==="group"&&String(e.group_id||"")===t.groupId:!1:!1}async function St(e=!1){if(ae.scopes&&!e)return;let[t,r]=await Promise.all([S("api/memory/overview?all=true"),S("api/groups").catch(()=>null)]);ae.scopes=t.scopes||[],ae.groupIds=r?new Set(r.map(a=>a.id)):null}function Y(e){let t={character:0,chat:1,group_member:2,group:0,world:0};return(ae.scopes||[]).filter(r=>!(!br(r.scope,e)||r.scope.type==="group_member"&&ae.groupIds&&r.scope.group_id&&!ae.groupIds.has(String(r.scope.group_id)))).sort((r,a)=>(t[r.scope.type]??9)-(t[a.scope.type]??9))}function Et(e,t){let r=new URLSearchParams;r.set("scope_type",e.type);for(let a of["character_id","chat_id","group_id","world_id"]){let n=e[a];typeof n=="string"&&n&&r.set(a,n)}return t&&r.set("status",t),r.toString()}function gr(e){return{active:"有效",superseded:"已被取代",archived:"已归档"}[e||""]||e||"有效"}function vt(e){if(!e)return"";let t=new Date(Number(e));if(Number.isNaN(t.getTime()))return"";let r=a=>String(a).padStart(2,"0");return`${t.getFullYear()}-${r(t.getMonth()+1)}-${r(t.getDate())}T${r(t.getHours())}:${r(t.getMinutes())}`}function kt(e){let t=String(e||"").trim();if(!t)return null;let r=Date.parse(t);return Number.isFinite(r)?r:null}function Mt(e,t){return t.find(r=>JSON.stringify(r.scope)===e.scopeKey)||null}function $t(e,t){let r=e.scope,a=` ${e.count??0}`;if(r.type==="character")return`个人${a}`;if(r.type==="group")return`群共享${a}`;if(r.type==="world")return`世界共享${a}`;if(r.type==="chat")return`会话${t&&e.label?` · ${e.label}`:""}${a}`;if(r.type==="group_member"){let n=String(e.label||"群像"),o=n.indexOf("@");return`${o>=0?n.slice(o+1).trim():n}${a}`}return`${e.label||r.type}${a}`}function fr(e){return{relationship:"#b85c5c",task:"#b08948",item:"#5c8b6a",event:"#6b6f9e",state:"#7b6a9e",entity:"#8a7a66",character:"#3d3a34"}[e]||"#7d776d"}function xr(e){let t=e.nodes||[];if(t.length<=1)return'<div class="bsx-note">这个作用域还没有足够的记忆画图。</div>';let r=760,a=420,n=r/2,o=a/2,i=t.filter(u=>u.kind!=="character"&&u.kind!=="entity"),s=t.filter(u=>u.kind==="entity"),l=new Map;i.forEach((u,g)=>{let M=Math.PI*2*g/Math.max(1,i.length)-Math.PI/2;l.set(u.id,{x:n+Math.cos(M)*135,y:o+Math.sin(M)*135})});let p=new Map;s.forEach((u,g)=>{let M=Math.PI*2*g/Math.max(1,s.length)-Math.PI/2+.18;p.set(u.id,{x:n+Math.cos(M)*235,y:o+Math.sin(M)*235})});let d=u=>u==="root"?{x:n,y:o}:l.get(u)||p.get(u)||{x:n,y:o},y=(e.edges||[]).map(u=>{let g=d(u.source),M=d(u.target),V=u.kind==="subject";return`<g><line x1="${g.x}" y1="${g.y}" x2="${M.x}" y2="${M.y}" stroke="${V?"rgba(61,58,52,.22)":"rgba(61,58,52,.42)"}" stroke-width="${V?1:1.6}"><title>${H(u.label)}</title></line></g>`}).join(""),L=t.map(u=>{let g=d(u.id),M=u.id==="root",V=M?34:u.kind==="entity"?20:23,z=fr(u.kind),J=H(u.label.length>12?`${u.label.slice(0,12)}…`:u.label);return`<g class="bsx-graph-node"${u.record_id?` data-mem-graph-record="${H(u.record_id)}"`:""} transform="translate(${g.x} ${g.y})" style="cursor:${u.record_id?"pointer":"default"}">
      <circle r="${V}" fill="${z}" opacity="${M?.95:.82}" stroke="rgba(255,255,255,.7)" stroke-width="2"><title>${H(u.detail||u.label)}</title></circle>
      <text y="${V+15}" text-anchor="middle" font-size="${M?13:11}" fill="#3d3a34">${J}</text>
    </g>`}).join("");return`<div class="bsx-note" style="display:flex;justify-content:space-between;gap:10px;align-items:center"><span>${["relationship","task","item","event","state","fact"].map(u=>`${{relationship:"关系",task:"任务",item:"物品",event:"事件",state:"状态",fact:"事实"}[u]} ${e.counts[u]||0}`).join(" · ")}</span><span class="dim">点节点跳到对应记忆</span></div>
    <div style="overflow:auto;border:1px solid var(--line);border-radius:14px;background:rgba(255,255,255,.35);margin-bottom:12px">
      <svg viewBox="0 0 ${r} ${a}" style="width:100%;min-width:560px;display:block">${y}${L}</svg>
    </div>`}function hr(e,t,r){let a=["fact","event","relationship","promise","preference","secret","world_state","summary"],n=[["active","有效"],["superseded","已被取代"],["archived","已归档"]],o=(e.audit||[]).slice(-6).reverse();return`
    <form class="bsx-form" data-form="memory" autocomplete="off" style="margin-top:12px;padding-top:12px;border-top:1px dashed var(--line)">
      <div class="bsx-detail-head">
        <div><h3>${H(t?"新增记忆":"编辑记忆")}</h3><span class="sub">${H(e.id||"尚未保存")}</span></div>
        <div class="bsx-actions">
          ${t?"":`<button class="bsx-btn" type="button" data-act="mem-archive">${e.status==="archived"?"恢复":"归档"}</button>`}
          ${t?"":'<button class="bsx-btn danger" type="button" data-act="mem-purge">隐私删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-grid">
        <div class="bsx-field"><label for="bsx-memory-kind">类型</label><select id="bsx-memory-kind" name="kind">${a.map(i=>`<option value="${i}" ${e.kind===i?"selected":""}>${i}</option>`).join("")}</select></div>
        <div class="bsx-field"><label for="bsx-memory-status">状态</label><select id="bsx-memory-status" name="status">${n.map(([i,s])=>`<option value="${i}" ${(e.status||"active")===i?"selected":""}>${s}</option>`).join("")}</select></div>
        ${x("主体","subject",e.subject||"")}
        ${x("重要度 0-100","importance",e.importance??50,{type:"number"})}
        ${x("可信度 0-1","confidence",e.confidence??.8,{type:"number"})}
        ${x("生效开始","valid_from_ms",vt(e.valid_from_ms),{type:"datetime-local"})}
        ${x("生效结束","valid_to_ms",vt(e.valid_to_ms),{type:"datetime-local"})}
        <div class="bsx-field"><label for="bsx-memory-visibility">可见性</label><select id="bsx-memory-visibility" name="visibility">${[["shared","shared · 作用域内公开"],["private","private · 指定角色"],["faction","faction · 指定阵营/角色"],["character_only","character_only · 仅所属角色"]].map(([i,s])=>`<option value="${i}" ${(e.visibility||"shared")===i?"selected":""}>${s}</option>`).join("")}</select></div>
        ${x("可见角色/阵营（逗号分隔）","visible_to",(e.visible_to||[]).join(", "),{placeholder:"lyra, night-watch"})}
      </div>
      ${x("正文","text",e.text||"",{textarea:!0,rows:5})}
      ${x("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      ${x("覆盖的旧记忆 id（逗号分隔）","supersedes",(e.supersedes||[]).join(", "))}
      ${x("来源 source（JSON，可修正）","source",JSON.stringify(e.source||{},null,2),{textarea:!0,rows:4})}
      <p class="bsx-note">所属作用域 ${H(r?`${r.type}${r.group_id?` · 群 ${r.group_id}`:""}`:"—")}。有效期留空表示永久有效；归档记录保留审计但不再召回。</p>
      <p class="bsx-note">现实时钟 created_at ${H(ye(e.created_at_ms))} · updated_at ${H(ye(e.updated_at_ms))}。</p>
      ${o.length?`<div class="bsx-note"><b>最近审计</b>${o.map(i=>`<div>${H(i.action)} · ${H(i.actor||"system")} · ${H(ye(i.at_ms))}${i.note?` · ${H(i.note)}`:""}</div>`).join("")}</div>`:""}
    </form>`}function Tt(e,t){if(e.scopeKey&&t.some(a=>JSON.stringify(a.scope)===e.scopeKey))return;let r=t.find(a=>Number(a.count||0)>0)||t[0];e.scopeKey=r?JSON.stringify(r.scope):"",e.record=null,e.isNew=!1,e.graph=null,e.showGraph=!1}function X(e,t,r,a){if(!a.length){e.innerHTML=C(t.characterId?"这个角色还没有记忆作用域":t.worldId?"这本世界书还没有世界记忆作用域":"这个群像还没有群记忆","先在舞台里聊几句，长期记忆会按作用域沉淀在这里。");return}let n=Mt(r,a),o=n?.scope||null,i=a.length===1,s=i?"":`
    <div class="bsx-chips" role="tablist" aria-label="记忆作用域">
      ${a.map($=>`
        <button class="bsx-chip ${JSON.stringify($.scope)===r.scopeKey?"active":""}" type="button" role="tab" aria-selected="${JSON.stringify($.scope)===r.scopeKey?"true":"false"}" data-mem-scope="${H(JSON.stringify($.scope))}">${H($t($,i))}</button>`).join("")}
    </div>`,l=r.records||[],p=[["","全部状态"],["active","有效"],["superseded","已被取代"],["archived","已归档"]],d=l.length?l.map($=>`
      <button class="bsx-card ${r.record?.id===$.id?"active":""}" type="button" data-mem-record="${H($.id)}" style="text-align:left;width:100%;cursor:pointer">
        <header><b>${H($.kind||"fact")}</b><span>${H(String($.importance??0))} 重要度 · ${H(gr($.status))}</span></header>
        <p>${H($.text||"")}</p>
        <div class="meta">${($.tags||[]).map(u=>`<span class="bsx-tag">${H(u)}</span>`).join("")}${$.audit?.length?`<span class="bsx-tag">审计 ${$.audit.length}</span>`:""}</div>
      </button>`).join(""):C("这个作用域还没有记忆","聊过几句后，长期记忆会沉淀在这里，可检查、编辑或删除。"),y=r.record?hr(r.record,r.isNew,o):'<p class="bsx-note">选择一条记忆进行编辑，或新增一条。</p>',L=t.characterId?`记忆${t.title?` · ${t.title}`:""}`:t.worldId?`世界记忆${t.title?` · ${t.title}`:""}`:`群记忆${t.title?` · ${t.title}`:""}`;e.innerHTML=`
    <div class="bsx-detail-head">
      <div><h3>${H(L)}</h3><span class="sub">${H(n?`${i?n.label||n.scope.type:$t(n,!1).replace(/\s\d+$/,"")}`:"记忆")} · 按作用域隔离 · 有有效期 · 归档不物理删除</span></div>
      <div class="bsx-actions">
        <select class="bsx-select" data-mem-status aria-label="按状态筛选">${p.map(([$,u])=>`<option value="${$}" ${r.status===$?"selected":""}>${u}</option>`).join("")}</select>
        <button class="bsx-btn" type="button" data-act="mem-graph">${r.showGraph?"收起图谱":"看图谱"}</button>
        <button class="bsx-btn primary" type="button" data-act="mem-new">新增记忆</button>
      </div>
    </div>
    ${s}
    ${r.showGraph&&r.graph?xr(r.graph):""}
    <div class="bsx-cards">${d}</div>
    ${y}`}async function de(e,t,r){await St(!0);let a=Y(t);Tt(r,a),await Lt(r,a),X(e,t,r,a)}async function Lt(e,t){let r=Mt(e,t);if(!r){e.records=[],e.loadedFor="";return}let a=await S(`api/memory?${Et(r.scope,e.status)}`);e.records=a.records||[],e.loadedFor=`${e.scopeKey}|${e.status}`}function yr(e,t,r){if(e.dataset.memBound)return;e.dataset.memBound="1";let a=()=>{try{return r.scopeKey?JSON.parse(r.scopeKey):null}catch{return null}};e.addEventListener("click",async n=>{let o=n.target,i=o.closest("[data-mem-scope]");if(i&&e.contains(i)){try{r.scopeKey=i.dataset.memScope||"",r.record=null,r.isNew=!1,r.graph=null,r.showGraph=!1,r.loadedFor="",await de(e,t,r)}catch(d){m(k(d),!0)}return}let s=o.closest("[data-mem-record]");if(s&&e.contains(s)){r.record=r.records.find(d=>d.id===s.dataset.memRecord)||null,r.isNew=!1,X(e,t,r,Y(t));return}let l=o.closest("[data-mem-graph-record]");if(l&&e.contains(l)){r.record=r.records.find(d=>d.id===l.dataset.memGraphRecord)||null,r.isNew=!1,r.record&&X(e,t,r,Y(t));return}let p=o.closest("[data-act]")?.dataset.act;if(p==="mem-graph"){if(r.showGraph){r.showGraph=!1,X(e,t,r,Y(t));return}let d=a();if(!d)return;try{r.graph=await S(`api/memory/graph?${Et(d,r.status)}`),r.showGraph=!0,X(e,t,r,Y(t))}catch(y){m(`读取记忆图谱失败：${k(y)}`,!0)}}if(p==="mem-new"){let d=a();if(!d)return;r.record={id:"",scope:d,kind:"fact",text:"",importance:50,confidence:.8,visibility:"shared",visible_to:[],tags:[]},r.isNew=!0,X(e,t,r,Y(t))}if(p==="mem-archive"&&r.record?.id){let d=r.record.status!=="archived";try{let y=await q("api/memory/archive",{scope:a(),id:r.record.id,archived:d,reason:d?"后台手动归档":"后台手动恢复"});r.record=y.record||y,await de(e,t,r),m(d?"记忆已归档，不再参与召回":"记忆已恢复")}catch(y){m(k(y),!0)}}if(p==="mem-purge"&&r.record?.id){if(!await F("隐私删除会物理移除这条记忆，并清掉同作用域覆盖链里的 id，不能撤销。继续？",{title:"隐私删除",confirmLabel:"永久删除"}))return;try{await q("api/memory/purge",{scope:a(),id:r.record.id,reason:"后台隐私删除"}),r.record=null,await de(e,t,r),m("记忆已隐私删除")}catch(d){m(k(d),!0)}}}),e.addEventListener("change",async n=>{let o=n.target;if(o.matches("[data-mem-status]")){r.status=String(o.value||""),r.record=null,r.graph=null,r.showGraph=!1,r.loadedFor="";try{await de(e,t,r)}catch(i){m(k(i),!0)}}}),e.addEventListener("submit",async n=>{let o=n.target;if(o.dataset.form!=="memory")return;n.preventDefault();let i=new FormData(o),s;try{let u=JSON.parse(String(i.get("source")||"{}"));if(!u||typeof u!="object"||Array.isArray(u)){m("来源 source 必须是 JSON 对象",!0);return}s=u}catch(u){m(`来源 source 不是合法 JSON：${k(u)}`,!0);return}let l=Number(i.get("confidence")??.8),p=Number(i.get("importance")??50),d=kt(i.get("valid_from_ms")),y=kt(i.get("valid_to_ms"));if(d!==null&&y!==null&&y<=d){m("生效结束必须晚于生效开始",!0);return}let L=a(),$={...r.record,id:r.record?.id||"",scope:L||void 0,kind:String(i.get("kind")||"fact"),status:String(i.get("status")||"active"),subject:String(i.get("subject")||"").trim()||null,text:String(i.get("text")||"").trim(),importance:Math.max(0,Math.min(100,Number.isFinite(p)?p:50)),confidence:Math.max(0,Math.min(1,Number.isFinite(l)?l:.8)),visibility:String(i.get("visibility")||"shared"),visible_to:String(i.get("visible_to")||"").split(",").map(u=>u.trim()).filter(Boolean),tags:String(i.get("tags")||"").split(",").map(u=>u.trim()).filter(Boolean),supersedes:String(i.get("supersedes")||"").split(",").map(u=>u.trim()).filter(Boolean),valid_from_ms:d,valid_to_ms:y,source:s};try{let u=$.id?await B(`api/memory/${encodeURIComponent($.id)}`,$):await q("api/memory",$);r.record=u.record||u,r.isNew=!1,await de(e,t,r),m("记忆已保存")}catch(u){m(k(u),!0)}})}async function Se(e,t){let r=pr(mr(t));e.innerHTML='<div class="bsx-loading">读取记忆…</div>';try{await St();let a=Y(t);Tt(r,a),r.scopeKey&&r.loadedFor!==`${r.scopeKey}|${r.status}`&&await Lt(r,a),X(e,t,r,a)}catch(a){e.innerHTML=le(a)}yr(e,t,r)}var Ee=[{key:"",label:"全部"},{key:"item",label:"物品"},{key:"faction",label:"势力"},{key:"nation",label:"国家"},{key:"location",label:"地点"},{key:"event",label:"历史事件"},{key:"rule",label:"规则体系"},{key:"race",label:"种族生物"},{key:"profession",label:"职业技能"},{key:"relation",label:"关系"},{key:"other",label:"其他"}];function Vt(e){return Ee.find(t=>t.key===(e||""))?.label||"未分类"}var E=_,_t={item:[{key:"类别",label:"类型",placeholder:"法宝 / 丹药 / 兵器 / 消耗品"},{key:"外观",label:"外观与特征",long:!0},{key:"效果",label:"用途 / 效果",long:!0},{key:"来源",label:"来源 / 产地"},{key:"持有者",label:"持有者 / 归属",mutable:!0},{key:"品阶",label:"品阶 / 稀有度",placeholder:"凡品 / 灵品 / 传说",optional:!0,mutable:!0},{key:"代价",label:"代价 / 副作用",long:!0,optional:!0},{key:"规则限制",label:"使用限制",optional:!0}],faction:[{key:"类型",label:"势力类型",placeholder:"宗门 / 公司 / 帮派 / 组织"},{key:"领袖",label:"领袖 / 负责人",mutable:!0},{key:"驻地",label:"驻地 / 总部",mutable:!0},{key:"立场",label:"立场 / 阵营",mutable:!0},{key:"目标",label:"核心目标",long:!0,mutable:!0},{key:"成员构成",label:"成员构成",long:!0,mutable:!0},{key:"资源实力",label:"资源 / 实力",long:!0,optional:!0,mutable:!0},{key:"敌友关系",label:"盟友 / 敌对",optional:!0,mutable:!0},{key:"加入条件",label:"加入条件 / 规矩",optional:!0}],nation:[{key:"政体",label:"政体 / 统治方式",mutable:!0},{key:"首都",label:"首都 / 权力中心",mutable:!0},{key:"领土范围",label:"领土 / 疆域",mutable:!0},{key:"人口",label:"人口规模",mutable:!0},{key:"种族构成",label:"种族 / 民族构成",optional:!0},{key:"信仰",label:"信仰 / 宗教",optional:!0},{key:"经济资源",label:"经济 / 资源",long:!0,optional:!0,mutable:!0},{key:"军力",label:"军事力量",long:!0,optional:!0,mutable:!0},{key:"法律禁忌",label:"法律 / 禁忌",long:!0,optional:!0,mutable:!0},{key:"外交关系",label:"外交关系",optional:!0,mutable:!0}],location:[{key:"类型",label:"地点类型",placeholder:"城市 / 遗迹 / 宗门 / 自然地貌"},{key:"上级区域",label:"上级区域 / 归属"},{key:"位置交通",label:"位置 / 交通"},{key:"地形环境",label:"地形 / 环境",long:!0},{key:"控制势力",label:"控制势力 / 居民",mutable:!0},{key:"气候",label:"气候 / 天气",optional:!0},{key:"危险",label:"危险 / 禁忌",long:!0,optional:!0,mutable:!0},{key:"入口规则",label:"入口 / 进入规则",long:!0,optional:!0},{key:"资源",label:"资源 / 常见物产",optional:!0,mutable:!0},{key:"氛围",label:"氛围 / 印象",optional:!0,mutable:!0}],event:[{key:"时间",label:"发生时间"},{key:"地点",label:"发生地点"},{key:"参与者",label:"参与者 / 双方"},{key:"起因",label:"起因",long:!0},{key:"经过",label:"经过",long:!0},{key:"结果",label:"结果 / 影响",long:!0},{key:"遗留",label:"遗留问题 / 现状",long:!0,optional:!0,mutable:!0},{key:"相关势力",label:"相关势力 / 人物",optional:!0}],rule:[{key:"类别",label:"规则类别",placeholder:"力量体系 / 世界铁律 / 禁忌"},{key:"适用范围",label:"适用范围",long:!0},{key:"触发条件",label:"触发条件",long:!0},{key:"效果",label:"效果 / 作用",long:!0},{key:"代价",label:"代价 / 消耗",long:!0},{key:"例外",label:"例外 / 漏洞",long:!0,optional:!0},{key:"违反后果",label:"违反后果",long:!0,optional:!0},{key:"来源",label:"来源 / 制定者",optional:!0}],race:[{key:"类型",label:"种族 / 生物类型"},{key:"外形特征",label:"外形特征",long:!0},{key:"栖息地",label:"栖息地 / 分布"},{key:"优势",label:"能力 / 优势",long:!0},{key:"弱点",label:"弱点 / 限制",long:!0},{key:"寿命",label:"寿命 / 生命周期",optional:!0},{key:"社会结构",label:"社会结构 / 习性",long:!0,optional:!0},{key:"繁衍数量",label:"繁衍 / 数量",optional:!0,mutable:!0},{key:"文化信仰",label:"文化 / 信仰",optional:!0}],profession:[{key:"类型",label:"职业 / 流派类型"},{key:"核心能力",label:"核心能力",long:!0},{key:"入门门槛",label:"入门门槛 / 要求",long:!0},{key:"成长体系",label:"成长 / 进阶体系",long:!0},{key:"流派分支",label:"流派 / 分支",optional:!0},{key:"装备工具",label:"装备 / 工具",optional:!0},{key:"社会地位",label:"社会地位 / 收入",optional:!0},{key:"代表人物",label:"代表人物 / 组织",optional:!0}],relation:[{key:"双方",label:"关系双方"},{key:"关系类型",label:"关系类型",placeholder:"同盟 / 敌对 / 从属 / 亲缘"},{key:"状态",label:"当前状态 / 强度",mutable:!0},{key:"起因",label:"关系起因",long:!0},{key:"现状",label:"当前局势",long:!0,mutable:!0},{key:"共同利益",label:"共同利益",long:!0,optional:!0,mutable:!0},{key:"矛盾风险",label:"矛盾 / 风险",long:!0,optional:!0,mutable:!0},{key:"持续时间",label:"持续时间 / 期限",optional:!0,mutable:!0}],other:[{key:"类别",label:"补充类别"},{key:"关键信息",label:"关键信息",long:!0},{key:"备注",label:"补充说明",long:!0}]};function Ke(e){return Vt(e)}var c={worlds:[],books:new Map,profiles:new Map,kind:"",search:"",selection:null,draft:null,draftIsNew:!1,view:"entries",loading:!1};function Ge(e){return JSON.parse(JSON.stringify(e||{}))}function Me(e,t){return`${e}\0${t}`}function wr(e,t){return{uid:e,key:[],keysecondary:[],comment:"新设定",content:"",constant:!1,disable:!1,selective:!0,selectiveLogic:0,addMemo:!1,order:100,position:0,depth:4,role:0,probability:100,useProbability:!0,excludeRecursion:!1,preventRecursion:!1,delayUntilRecursion:0,matchPersonaDescription:!1,matchCharacterDescription:!1,matchCharacterPersonality:!1,matchCharacterDepthPrompt:!1,matchScenario:!1,matchCreatorNotes:!1,ignoreBudget:!1,sticky:0,cooldown:0,delay:0,outletName:"",extensions:{},kind:t||"item",summary:"",tags:[],custom_fields:[],relations:[]}}function Te(e){return Array.isArray(e)?e.map(String).map(t=>t.trim()).filter(Boolean):String(e??"").split(/[,，、\n]/).map(t=>t.trim()).filter(Boolean)}function Qe(e){let t=c.books.get(e)||{};return Object.entries(t).map(([r,a])=>({key:r,entry:a}))}function Nt(){let e=[];for(let t of c.worlds)for(let r of Qe(t))e.push({world:t,...r});return e}function Ye(){let e=R(),t=c.search.trim().toLowerCase();return Nt().filter(r=>e&&r.world!==e||c.kind&&(r.entry.kind||"")!==c.kind?!1:t?[r.entry.comment,r.entry.summary,r.entry.content,...r.entry.tags||[],...(r.entry.custom_fields||[]).flatMap(n=>[n.key,n.value,n.note||""]),...r.entry.key||[],Ke(r.entry.kind)].join(" ").toLowerCase().includes(t):!0)}function Je(e){let t=-1;for(let{key:r,entry:a}of Qe(e)){let n=Number(a.uid??r);Number.isFinite(n)&&n>t&&(t=n)}return t+1}async function vr(e){c.loading=!0,e.innerHTML='<div class="bsx-loading">读取世界设定…</div>';try{let t=await S("api/worlds");c.worlds=(Array.isArray(t)?t:[]).map(o=>o.name).filter(Boolean);let r=R(),a=r?c.worlds.filter(o=>o===r):c.worlds,n=await Promise.all(a.map(async o=>{let i=await S(`api/worlds/${encodeURIComponent(o)}`),{entries:s,...l}=i||{};return[o,s||{},l]}));if(c.books=new Map(n.map(([o,i])=>[o,i])),c.profiles=new Map(n.map(([o,,i])=>[o,i])),c.selection){let o=c.books.get(c.selection.world);!o||!(c.selection.key in o)?(c.selection=null,c.draft=null,c.draftIsNew=!1):c.draft=Ge(o[c.selection.key])}c.loading=!1,Z(e)}catch(t){c.loading=!1,e.innerHTML=`<div class="bsx-detail">${E(String(t instanceof Error?t.message:t))}</div>`,m("世界设定读取失败",!0)}}function jt(){let e=Ye();if(!e.length)return C(c.search||c.kind?"没有匹配的设定":"还没有设定条目","点右侧「新建设定」创建物品、势力、国家、历史事件、规则体系、种族生物、职业技能等条目。");let t=[...new Set(e.map(a=>a.world))],r=t.length>1||!R();return t.map(a=>{let n=e.filter(i=>i.world===a);return(r?`<div class="bsx-world-head"><span>${E(a)}</span><em>${n.length}</em></div>`:"")+n.map(i=>{let s=c.selection?.world===i.world&&c.selection?.key===i.key,l=Ke(i.entry.kind),p=(i.entry.tags||[]).slice(0,2).join(" · ");return`
          <button class="bsx-row ${s?"active":""}" type="button" data-lore-world="${E(i.world)}" data-lore-key="${E(i.key)}">
            <span class="bsx-avatar">${E(l.slice(0,1))}</span>
            <span class="bsx-row-text"><b>${E(i.entry.comment||`条目 ${i.key}`)}</b><small>${E([l,p].filter(Boolean).join(" · "))}</small></span>
          </button>`}).join("")}).join("")}function kr(e,t){let r=c.selection?.world||"",a=Qe(r).filter(({key:o})=>o!==c.selection?.key),n=['<option value="">选择目标…</option>'];for(let{key:o,entry:i}of a){let s=i.comment||o;n.push(`<option value="${E(o)}"${o===t?" selected":""}>${E(s)}（${E(Ke(i.kind))}）</option>`)}return t&&!a.some(({key:o})=>o===t)&&n.push(`<option value="${E(t)}" selected>${E(t)}（外部）</option>`),n.join("")}var Le={item:"核心：类型、外观、用途效果、来源、归属；可选：品阶、代价、使用限制",faction:"核心：类型、领袖、驻地、立场、目标、成员构成；可选：资源、敌友、加入条件",nation:"核心：政体、首都、领土、人口；可选：种族、信仰、经济、军力、法律、外交",location:"核心：类型、上级区域、位置、地形环境、控制势力；可选：气候、危险、入口、资源、氛围",event:"核心：时间、地点、参与者、起因、经过、结果；可选：遗留、相关势力",rule:"核心：类别、适用范围、触发条件、效果、代价；可选：例外、违反后果、来源",race:"核心：类型、外形、栖息地、优势、弱点；可选：寿命、社会结构、繁衍、文化",profession:"核心：类型、核心能力、入门门槛、成长体系；可选：流派、装备、地位、代表人物",relation:"核心：双方、关系类型、状态、起因、现状；可选：共同利益、矛盾风险、期限",other:"核心：类别、关键信息、备注；其他题材信息请用下面的自定义字段"};function At(e={key:"",value:"",note:""}){return`
    <div class="bsx-custom-row" data-cf-row>
      <input type="text" data-cf-key value="${E(e.key||"")}" placeholder="字段名，如 领袖 / 代价" aria-label="自定义字段名" autocomplete="off" />
      <input type="text" data-cf-value value="${E(e.value||"")}" placeholder="内容" aria-label="自定义字段内容" autocomplete="off" />
      <input type="text" data-cf-note value="${E(e.note||"")}" placeholder="备注（可选）" aria-label="自定义字段备注" autocomplete="off" />
      <button class="bsx-btn danger" type="button" data-act="lore-cf-remove">删除</button>
    </div>`}function Xe(e){return _t[e||"other"]||_t.other}function Ht(e,t){let r=e.long?`<textarea rows="2" data-cf-value placeholder="${E(e.placeholder||"")}">${E(t?.value||"")}</textarea>`:`<input type="text" data-cf-value value="${E(t?.value||"")}" placeholder="${E(e.placeholder||"")}" autocomplete="off" />`,a=`<span class="bsx-mut-badge ${e.mutable?"mutable":"fixed"}" title="${e.mutable?"可随剧情推进更新":"核心设定，通常不随剧情改写"}">${e.mutable?"可变":"固定"}</span>`;return`<div class="bsx-field" data-cf-row data-base-field="1">
    <label>${E(e.label)} ${a}</label>
    <input type="hidden" data-cf-key value="${E(e.key)}" />
    <input type="hidden" data-cf-note value="${E(t?.note||"")}" />
    ${r}
  </div>`}function Ot(e,t){let r=new Map(t.filter(p=>p.key).map(p=>[p.key,p])),a=Xe(e),n=a.filter(p=>!p.optional),o=a.filter(p=>p.optional),i=`<div class="bsx-grid bsx-core-fields">${n.map(p=>Ht(p,r.get(p.key))).join("")}</div>`;if(!o.length)return i;let l=`<details class="bsx-more"${o.some(p=>{let d=r.get(p.key);return!!(d&&(d.value||d.note))})?" open":""}>
    <summary>题材常用字段（可选，按需填写）</summary>
    <div class="bsx-grid bsx-optional-fields">${o.map(p=>Ht(p,r.get(p.key))).join("")}</div>
  </details>`;return`${i}${l}`}function $r(e){let t=new Set(Xe(e.kind).map(r=>r.key));return(e.custom_fields||[]).filter(r=>!r.key||!t.has(r.key))}function Ft(e){return e.length?e.map(t=>At(t)).join(""):'<p class="bsx-custom-empty">没有额外自定义字段。需要题材专属信息时可继续添加，不影响上面的分类基础字段。</p>'}function qt(e){return Array.from(e.querySelectorAll("[data-cf-row]")).map(t=>({key:(t.querySelector("[data-cf-key]")?.value??"").trim(),value:(t.querySelector("[data-cf-value]")?.value??"").trim(),note:(t.querySelector("[data-cf-note]")?.value??"").trim()})).filter(t=>t.key||t.value||t.note)}function Sr(e,t){let r=e.querySelector('form[data-form="lore"]');if(!r)return;let a=qt(r).filter(l=>l.key&&(l.value||l.note)||!l.key&&l.value),n=r.querySelector('[data-role="lore-base-fields"]'),o=r.querySelector('[data-role="lore-extra-fields"]'),i=new Set(Xe(t).map(l=>l.key));n&&(n.innerHTML=Ot(t,a)),o&&(o.innerHTML=Ft(a.filter(l=>!l.key||!i.has(l.key))));let s=e.querySelector('[data-role="lore-kind-hint"]');s&&(s.textContent=Le[t]||Le.other)}function Ue(e){let t=e.relations||[];return t.length?t.map((r,a)=>`
      <div class="bsx-rel-row" data-rel-index="${a}">
        <select data-rel-field="target" aria-label="关系目标">${kr(e,r.target||"")}</select>
        <input type="text" data-rel-field="label" value="${E(r.label||"")}" placeholder="关系，例如 属于 / 敌对 / 位于">
        <input type="text" data-rel-field="note" value="${E(r.note||"")}" placeholder="备注（可选）">
        <button class="bsx-btn danger" type="button" data-lore-rel-remove="${a}">删除</button>
      </div>`).join(""):'<p class="bsx-note">还没有关系。添加后会进入右侧关系网，并随条目一起保存在世界书 JSON 里。</p>'}function Er(e){let t=c.draftIsNew,r=c.selection?.world||"";return`
    <form class="bsx-form" data-form="lore" autocomplete="off">
      <div class="bsx-detail-head">
        <div>
          <h3>${E(e.comment||"未命名设定")}</h3>
          <span class="sub">${E(t?`新建于 ${r}`:`${r} · 条目 ${c.selection?.key||""}`)}</span>
        </div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="lore-new">新建</button>
          ${t?"":'<button class="bsx-btn danger" type="button" data-act="lore-delete">删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <p class="bsx-note">设定与普通世界书条目共用一份数据：触发词命中或常驻开启时照常进入提示词；分类、标签和关系只用于后台整理，不额外占提示词预算。</p>
      <div class="bsx-grid">
        ${x("名称","lore-comment",e.comment||"")}
        <div class="bsx-field">
          <label for="bsx-lore-kind">分类</label>
          <select id="bsx-lore-kind" data-lore-field="kind">
            ${Ee.map(a=>`<option value="${E(a.key)}"${(e.kind||"")===a.key?" selected":""}>${E(a.key?a.label:"未分类")}</option>`).join("")}
          </select>
        </div>
      </div>
      <div class="bsx-grid">
        ${x("标签（逗号分隔，仅后台筛选）","lore-tags",(e.tags||[]).join(", "))}
        ${x("触发词 / 别名（逗号分隔）","lore-keys",(e.key||[]).join(", "))}
      </div>
      ${x("短摘要（目录与配置用，可为空）","lore-summary",e.summary||"",{textarea:!0,rows:2,placeholder:"一两句话说明这是什么、为什么重要"})}
      ${x("设定正文","lore-content",e.content||"",{textarea:!0,rows:10})}
      <div class="bsx-lore-block">
        <div class="bsx-detail-head" style="margin-bottom:8px">
          <div><h3 style="font-size:15px">通用基础字段</h3><span class="sub" data-role="lore-kind-hint">${E(Le[e.kind||"other"]||Le.other)}</span></div>
          <div class="bsx-actions">
            <button class="bsx-btn" type="button" data-act="lore-cf-add">添加自定义字段</button>
          </div>
        </div>
        <p class="bsx-note">字段分为「固定」和「可变」：固定是对象的核心身份设定，通常不随剧情改写；可变是当前状态，可随剧情推进更新，更新时优先改变可字段，避免覆盖核心事实。</p>
        <div data-role="lore-base-fields">${Ot(e.kind,e.custom_fields||[])}</div>
      </div>
      <div class="bsx-lore-block">
        <div class="bsx-detail-head" style="margin-bottom:8px">
          <div><h3 style="font-size:15px">自定义字段</h3><span class="sub">先填完上面的通用基础字段，再用这里放题材专属信息；保存后统一进 custom_fields。</span></div>
        </div>
        <div class="bsx-custom-rows" data-role="lore-extra-fields">${Ft($r(e))}</div>
      </div>
      <div class="bsx-inline-checks">
        <label class="bsx-check"><input type="checkbox" data-lore-field="constant"${e.constant?" checked":""}> <span>常驻注入（不靠触发词，每轮都带）</span></label>
        <label class="bsx-check"><input type="checkbox" data-lore-field="disable"${e.disable?" checked":""}> <span>停用（保留文本，不进入提示词）</span></label>
      </div>
      <div class="bsx-lore-block">
        <div class="bsx-detail-head" style="margin-bottom:8px">
          <div><h3 style="font-size:15px">关系</h3><span class="sub">把势力、国家、人物、物品之间的关联写清楚；关系网会汇总展示。</span></div>
          <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="lore-rel-add">添加关系</button></div>
        </div>
        <div data-role="lore-relations">${Ue(e)}</div>
      </div>
    </form>`}function Mr(){let e=R(),t=Nt().filter(g=>!e||g.world===e),r=new Map,a=new Map;for(let g of t)r.set(Me(g.world,g.key),g),a.set(`${g.world}:${g.entry.comment||""}`,g);let n=[];for(let g of t)for(let M of g.entry.relations||[]){if(!M.target)continue;let V=r.get(Me(g.world,M.target))||a.get(`${g.world}:${M.target}`)||null,z=V?Me(V.world,V.key):`external:${g.world}:${M.target}`;n.push({from:Me(g.world,g.key),fromLabel:g.entry.comment||g.key,to:z,toLabel:V?.entry.comment||M.target,label:M.label||"关联"})}if(!n.length)return`${Rt()}
      <div class="bsx-detail-head"><div><h3>关系网</h3><span class="sub">还没有任何关系</span></div></div>
      <p class="bsx-note">在任意设定条目的「关系」里添加目标与关系名，这里会自动生成关系网。</p>`;let o=new Map;for(let g of n)o.has(g.from)||o.set(g.from,g.fromLabel),o.has(g.to)||o.set(g.to,g.toLabel);let i=[...o.entries()],s=820,l=460,p=s/2,d=l/2,y=Math.min(s,l)/2-70,L=new Map;i.forEach(([g],M)=>{let V=Math.PI*2*M/Math.max(i.length,1)-Math.PI/2;L.set(g,{x:p+Math.cos(V)*y,y:d+Math.sin(V)*y})});let $=n.map(g=>{let M=L.get(g.from),V=L.get(g.to);if(!M||!V)return"";let z=(M.x+V.x)/2,J=(M.y+V.y)/2;return`<line x1="${M.x.toFixed(1)}" y1="${M.y.toFixed(1)}" x2="${V.x.toFixed(1)}" y2="${V.y.toFixed(1)}"></line>
        <text class="lore-edge-label" x="${z.toFixed(1)}" y="${J.toFixed(1)}">${E(g.label)}</text>`}).join(""),u=i.map(([g,M])=>{let V=L.get(g);if(!V)return"";let z=g.startsWith("external:")?"":g.split("\0")[0],J=g.startsWith("external:")?"":g.split("\0")[1]||"",it=J?` data-graph-world="${E(z)}" data-graph-key="${E(J)}"`:"",nr=M.length>8?`${M.slice(0,7)}…`:M;return`<g class="lore-node${J?"":" external"}"${it}>
        <circle cx="${V.x.toFixed(1)}" cy="${V.y.toFixed(1)}" r="${J?7:5}"></circle>
        <text x="${V.x.toFixed(1)}" y="${(V.y+21).toFixed(1)}">${E(nr)}</text>
      </g>`}).join("");return`${Rt()}
    <div class="bsx-detail-head">
      <div><h3>关系网</h3><span class="sub">${i.length} 个节点 · ${n.length} 条关系${e?` · ${e}`:" · 全部世界"}</span></div>
    </div>
    <div class="lore-graph-wrap">
      <svg class="lore-graph" viewBox="0 0 ${s} ${l}" role="img" aria-label="设定关系网">
        ${$}${u}
      </svg>
    </div>
    <p class="bsx-note">点击节点可回到对应条目；外部节点表示目标不是当前分类库里的条目。</p>`}function Rt(){return`<div class="bsx-tabs" role="tablist" aria-label="设定视图">
    <button class="bsx-tab" type="button" role="tab" aria-selected="false" data-lore-view="entries">条目</button>
    <button class="bsx-tab active" type="button" role="tab" aria-selected="true" data-lore-view="graph">关系网</button>
  </div>`}function Tr(){if(c.view==="graph")return Mr();let e=`<div class="bsx-tabs" role="tablist" aria-label="设定视图">
    <button class="bsx-tab active" type="button" role="tab" aria-selected="true" data-lore-view="entries">条目</button>
    <button class="bsx-tab" type="button" role="tab" aria-selected="false" data-lore-view="graph">关系网</button>
  </div>`;if(!c.worlds.length)return`${e}${C("还没有世界书","先在「世界书」里新建一个世界，再回来添加物品、势力、国家等设定。")}`;if(c.draft)return e+Er(c.draft);let t=R()||c.worlds[0];return`${e}
    <div class="bsx-detail-head">
      <div><h3>设定库</h3><span class="sub">当前世界：${E(t)} · 物品 / 势力 / 国家 / 地点 / 历史 / 规则 / 种族 / 职业 / 关系</span></div>
      <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="lore-new">新建设定</button></div>
    </div>
    <p class="bsx-note">选择左侧条目编辑；新建会写进当前世界的世界书，和世界书条目共用数据。</p>`}function Z(e){let t=jt(),r=Ee.map(n=>`
    <button class="lore-kind-chip${c.kind===n.key?" active":""}" type="button" data-lore-kind="${E(n.key)}">${E(n.label)}</button>`).join(""),a=Ye().length;e.innerHTML=U({kicker:"Under World · Lore",title:"设定",count:`${a} 条`,rows:`<div class="lore-list-tools">
        <input type="search" data-role="lore-search" value="${E(c.search)}" placeholder="搜索名称、正文、标签" aria-label="搜索设定">
        <div class="lore-kinds" role="group" aria-label="设定分类">${r}</div>
      </div>
      <div data-role="lore-rows">${t}</div>`,detail:Tr()})}function Lr(e){let t=e.querySelector('[data-role="lore-rows"]');t&&(t.innerHTML=jt());let r=e.querySelector(".bsx-count");r&&(r.textContent=`${Ye().length} 条`)}function Ct(e,t,r){let n=c.books.get(t)?.[r];n&&(c.selection={world:t,key:r},c.draft=Ge(n),c.draftIsNew=!1,c.view="entries",Z(e))}function Vr(e){let t=R()||c.selection?.world||c.worlds[0];if(!t||!c.worlds.includes(t)){m("请先在顶部选择世界",!0);return}c.books.has(t)||c.books.set(t,{});let r=Je(t),a=String(r),n=c.kind||"item";c.selection={world:t,key:a},c.draft=wr(r,n),c.draftIsNew=!0,c.view="entries",Z(e),e.querySelector('input[name="lore-comment"]')?.focus()}async function _r(e,t){if(!c.draft||!c.selection)return;let r=new FormData(t),a=c.draft;a.comment=String(r.get("lore-comment")??"").trim()||"未命名设定",a.kind=String(r.get("lore-kind")??a.kind??"other"),a.summary=String(r.get("lore-summary")??"").trim(),a.tags=Te(r.get("lore-tags")),a.key=Te(r.get("lore-keys")),a.content=String(r.get("lore-content")??""),a.custom_fields=qt(t).filter(d=>d.value||d.note).map((d,y)=>({...d,key:d.key||`补充字段${y+1}`,note:d.note||""}));let n=d=>t.querySelector(`[data-lore-field="${d}"]`)?.checked===!0;a.constant=n("constant"),a.disable=n("disable"),a.relations=(a.relations||[]).map(d=>({target:String(d.target||"").trim(),label:String(d.label||"").trim()||"关联",note:String(d.note||"").trim()})).filter(d=>d.target);let o=c.selection.world,i=c.selection.key,s={...c.books.get(o)||{}},l=Number(a.uid??i);a.uid=Number.isFinite(l)?l:Je(o),i in s||(a.uid in s||String(a.uid)!==i)&&(a.uid=Je(o));let p=i in s?i:String(a.uid);s[p]=a;try{let d=c.profiles.get(o)||{};await B(`api/worlds/${encodeURIComponent(o)}`,{...d,entries:s}),c.books.set(o,s),c.selection={world:o,key:p},c.draft=Ge(a),c.draftIsNew=!1,window.dispatchEvent(new CustomEvent("admin-lore-changed",{detail:{world:o}})),Z(e),m("设定已保存")}catch(d){m(`保存设定失败：${d instanceof Error?d.message:String(d)}`,!0)}}async function Hr(e){if(!c.selection||c.draftIsNew)return;let{world:t,key:r}=c.selection,a=c.draft?.comment||r;if(!await F(`删除设定「${a}」？世界书里的这条内容会一起删除。`,{title:"删除设定",confirmLabel:"删除"}))return;let n={...c.books.get(t)||{}};delete n[r];for(let o of Object.keys(n)){let i=n[o];if(!i.relations?.length)continue;let s=i.relations.filter(l=>l.target!==r);s.length!==i.relations.length&&(n[o]={...i,relations:s})}try{let o=c.profiles.get(t)||{};await B(`api/worlds/${encodeURIComponent(t)}`,{...o,entries:n}),c.books.set(t,n),c.selection=null,c.draft=null,c.draftIsNew=!1,Z(e),m("设定已删除")}catch(o){m(`删除设定失败：${o instanceof Error?o.message:String(o)}`,!0)}}function It(e,t){if(!c.draft)return;let r=t.closest("[data-rel-index]");if(r){let n=Number(r.dataset.relIndex),o=t.dataset.relField;Number.isInteger(n)&&o&&c.draft.relations?.[n]&&(c.draft.relations[n][o]=t.value);return}let a=t.dataset.loreField;if(a){if(a==="constant"||a==="disable"){let n=t;a==="constant"&&(c.draft.constant=n.checked),a==="disable"&&(c.draft.disable=n.checked);return}a==="tags"?c.draft.tags=Te(t.value):a==="key"?c.draft.key=Te(t.value):a==="kind"?c.draft.kind=t.value:a==="comment"?c.draft.comment=t.value:a==="summary"?c.draft.summary=t.value:a==="content"&&(c.draft.content=t.value)}}async function zt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",t=>{let r=t.target,a=r.closest("[data-lore-kind]");if(a&&e.contains(a)){c.kind=a.dataset.loreKind||"",Z(e);return}let n=r.closest("[data-lore-view]");if(n&&e.contains(n)){c.view=n.dataset.loreView==="graph"?"graph":"entries",Z(e);return}let o=r.closest("[data-lore-world]");if(o&&e.contains(o)){Ct(e,o.dataset.loreWorld||"",o.dataset.loreKey||"");return}let i=r.closest("[data-graph-world]");if(i&&e.contains(i)){Ct(e,i.dataset.graphWorld||"",i.dataset.graphKey||"");return}let s=r.closest("[data-act]")?.dataset.act;if(s==="lore-new"){Vr(e);return}if(s==="lore-delete"){Hr(e);return}if(s==="lore-rel-add"&&c.draft){c.draft.relations=[...c.draft.relations||[],{target:"",label:"关联",note:""}];let d=e.querySelector('[data-role="lore-relations"]');d&&(d.innerHTML=Ue(c.draft));return}if(s==="lore-cf-add"&&c.draft){let d=e.querySelector('[data-role="lore-extra-fields"]');d&&(d.querySelector(".bsx-custom-empty")?.remove(),d.insertAdjacentHTML("beforeend",At()),d.querySelector("[data-cf-row]:last-child [data-cf-key]")?.focus());return}let l=r.closest("[data-cf-row]");if(l&&!l.hasAttribute("data-base-field")&&r.closest("[data-act]")?.getAttribute("data-act")==="lore-cf-remove"){l.remove();return}let p=r.closest("[data-lore-rel-remove]")?.dataset.loreRelRemove;if(p!==void 0&&c.draft){c.draft.relations=(c.draft.relations||[]).filter((y,L)=>L!==Number(p));let d=e.querySelector('[data-role="lore-relations"]');d&&(d.innerHTML=Ue(c.draft))}}),e.addEventListener("input",t=>{let r=t.target;if(r instanceof HTMLInputElement||r instanceof HTMLTextAreaElement||r instanceof HTMLSelectElement){if(r.dataset.role==="lore-search"){c.search=r.value,Lr(e);return}It(e,r)}}),e.addEventListener("change",t=>{let r=t.target;(r instanceof HTMLInputElement||r instanceof HTMLTextAreaElement||r instanceof HTMLSelectElement)&&(It(e,r),r.matches('[data-lore-field="kind"]')&&(c.draft&&(c.draft.kind=r.value),Sr(e,r.value)))}),e.addEventListener("submit",t=>{let r=t.target;r.dataset.form==="lore"&&(t.preventDefault(),_r(e,r))})),await vr(e)}var I=_,Bt=[{key:"portrait",label:"主立绘",hint:"全身立绘；新上传的一张会成为舞台右栏角色卡的当前展示图。"},{key:"turnaround",label:"三视图",hint:"正面 / 侧面 / 背面设定图；新上传的一张可在舞台右栏展开查看。"},{key:"expression",label:"表情差分",hint:"表情变化参考，可以上传多张。"},{key:"other",label:"其他参考",hint:"服装、道具、配色等补充参考图。"}],ee=null;function Wt(e){let t=G(e.url);return`${t}${t.includes("?")?"&":"?"}v=${e.updated_at_ms||Date.now()}`}function Rr(e){return!Number.isFinite(e)||e<=0?"":e<1024?`${e} B`:e<1024*1024?`${(e/1024).toFixed(0)} KB`:`${(e/1024/1024).toFixed(1)} MB`}function Cr(e){return`
    <div class="bsx-asset-card" data-asset-id="${I(e.id)}">
      <button class="bsx-asset-preview" type="button" data-asset-open="${I(e.id)}" title="点击放大查看">
        <img src="${I(Wt(e))}" alt="${I(e.label||e.kind)}">
      </button>
      <div class="bsx-asset-meta">
        <b>${I(e.label||e.kind)}</b>
        <small>${I(Rr(e.bytes))}</small>
      </div>
      <div class="bsx-asset-actions">
        <button class="bsx-btn danger" type="button" data-asset-delete="${I(e.id)}">删除</button>
      </div>
    </div>`}function ce(e,t){if(t.loading){e.innerHTML='<div class="bsx-loading">读取立绘资产…</div>';return}let r=Bt.map(a=>{let n=t.assets.filter(i=>i.kind===a.key),o=t.uploading===a.key;return`
      <section class="bsx-asset-section" data-asset-kind="${I(a.key)}">
        <div class="bsx-detail-head">
          <div>
            <h3>${I(a.label)}</h3>
            <span class="sub">${I(a.hint)}${n.length?` · 已有 ${n.length} 张`:""}</span>
          </div>
          <div class="bsx-actions">
            <button class="bsx-btn primary" type="button" data-asset-upload="${I(a.key)}"${o?" disabled":""}>${o?"上传中…":"上传图片"}</button>
          </div>
        </div>
        <div class="bsx-asset-grid">
          ${n.length?n.map(Cr).join(""):`<div class="bsx-asset-empty">还没有${I(a.label)}。点右上角上传 PNG/JPG/WebP，浏览器会转成 PNG 保存。</div>`}
        </div>
        <input type="file" accept="image/png,image/jpeg,image/webp" data-asset-input="${I(a.key)}" hidden>
      </section>`}).join("");e.innerHTML=`
    <p class="bsx-note" style="margin-bottom:12px">立绘资产独立于角色主头像保存，不会改角色卡文件；上传后在舞台右栏角色卡优先展示主立绘，三视图和表情差分可在后台随时查看。</p>
    ${r}`}async function Pt(e,t){t.loading=!0,ce(e,t);try{let r=await S(`api/characters/${encodeURIComponent(t.characterId)}/assets`);t.assets=Array.isArray(r.assets)?r.assets:[],t.loading=!1,ce(e,t)}catch(r){t.loading=!1,e.innerHTML=`<div class="bsx-detail">${I(String(r instanceof Error?r.message:r))}</div>`,m("立绘资产读取失败",!0)}}async function Ir(e,t,r,a){if(t.characterId){t.uploading=r,ce(e,t);try{m("正在处理立绘…");let n=await $e(a,2048),o=a.name.replace(/\.[^.]+$/,"").trim()||Bt.find(l=>l.key===r)?.label||"",i=new URLSearchParams({kind:r,label:o}),s=await fetch(j(`api/characters/${encodeURIComponent(t.characterId)}/assets?${i.toString()}`),A({method:"POST",headers:{"content-type":"image/png"},body:n}));if(!s.ok){let l=await s.json().catch(()=>({}));throw new Error(l.error||`上传失败（${s.status}）`)}t.uploading="",await Pt(e,t),window.dispatchEvent(new CustomEvent(te.characterAssetsChanged,{detail:{id:t.characterId}})),m("立绘已上传")}catch(n){t.uploading="",ce(e,t),m(`立绘上传失败：${n instanceof Error?n.message:String(n)}`,!0)}}}async function Nr(e,t,r){let n=t.assets.find(o=>o.id===r)?.label||"这张立绘";if(await F(`删除「${n}」？`,{title:"删除立绘",confirmLabel:"删除"}))try{let o=await fetch(j(`api/characters/${encodeURIComponent(t.characterId)}/assets/${encodeURIComponent(r)}`),A({method:"DELETE"}));if(!o.ok){let i=await o.json().catch(()=>({}));throw new Error(i.error||`删除失败（${o.status}）`)}t.assets=t.assets.filter(i=>i.id!==r),ce(e,t),window.dispatchEvent(new CustomEvent(te.characterAssetsChanged,{detail:{id:t.characterId}})),m("立绘已删除")}catch(o){m(`删除立绘失败：${o instanceof Error?o.message:String(o)}`,!0)}}function jr(e,t){e.querySelector(".bsx-asset-lightbox")?.remove();let r=document.createElement("div");r.className="bsx-asset-lightbox",r.innerHTML=`
    <button class="bsx-asset-lightbox-close" type="button" aria-label="关闭预览">×</button>
    <img src="${I(Wt(t))}" alt="${I(t.label||t.kind)}">
    <span>${I(t.label||t.kind)}</span>`,r.addEventListener("click",a=>{let n=a.target;(n.closest(".bsx-asset-lightbox-close")||n===r)&&r.remove()}),e.append(r)}async function Dt(e,t){let r={characterId:t.characterId,assets:[],loading:!0,uploading:""};ee=r,e.dataset.assetsBound||(e.dataset.assetsBound="1",e.addEventListener("click",a=>{let n=a.target,o=n.closest("[data-asset-upload]");if(o&&e.contains(o)){e.querySelector(`[data-asset-input="${o.dataset.assetUpload||""}"]`)?.click();return}let i=n.closest("[data-asset-delete]");if(i&&e.contains(i)&&ee){Nr(e,ee,i.dataset.assetDelete||"");return}let s=n.closest("[data-asset-open]");if(s&&e.contains(s)&&ee){let l=ee.assets.find(p=>p.id===s.dataset.assetOpen);l&&jr(e,l)}}),e.addEventListener("change",a=>{let n=a.target;if(!(n instanceof HTMLInputElement))return;let o=n.dataset.assetInput;if(!o)return;let i=n.files?.[0];n.value="",i&&ee&&Ir(e,ee,o,i)})),await Pt(e,r)}var T=_,h={chats:[],selected:null,data:null,error:""};function He(e){return`${e.kind}:${e.group_id||e.character_id||e.owner||""}:${e.chat_id||e.chat}`}function Jt(e){return e?{kind:e.kind||"",owner:e.group_id||e.character_id||e.owner||"",chat:e.chat_id||e.chat||"",title:e.title||e.chat_id||e.chat||""}:null}function Re(e,t=""){return e?e.kind==="group"?`api/groups/${encodeURIComponent(e.owner)}/chats/${encodeURIComponent(e.chat)}/state${t}`:`api/chats/${encodeURIComponent(e.owner)}/${encodeURIComponent(e.chat)}/state${t}`:""}function Ze(e){let t=String(e.kind||"character"),r=String(e.group_id||e.character_id||e.owner||"");return ft(t,r)}function Ar(){let e=h.chats.filter(t=>Q(Ze(t)));return e.length?se(e,Ze,t=>{let r=t.group_id||t.character_id||"";return`
      <button class="bsx-row ${h.selected&&He(t)===He(h.selected)?"active":""}" type="button"
        data-scene-kind="${T(t.kind)}" data-scene-owner="${T(r)}" data-scene-chat="${T(t.chat_id)}"
        data-scene-title="${T(t.title||t.chat_id)}">
        <span class="bsx-avatar">${T(W(t.owner_name||r))}</span>
        <span class="bsx-row-text"><b>${T(t.title||t.chat_id)}</b><small>${T(t.owner_name||r)}</small></span>
      </button>`}):R()?C(`${R()} 还没有会话场景`,"场景跟着会话走；切换「全部世界」能看到其它世界，或回舞台开一场。"):C("还没有可编辑的会话，先在舞台里聊一句")}function ne(e,t,r,a,{type:n="text",textarea:o=!1}={}){let i=`belief-${t}-${Math.random().toString(36).slice(2,8)}`,s=o?`<textarea id="${i}" data-belief-key="${T(t)}" rows="2">${T(a||"")}</textarea>`:`<input id="${i}" data-belief-key="${T(t)}" type="${T(n)}" value="${T(a??"")}" autocomplete="off" />`;return`<div class="bsx-field"><label for="${i}">${T(r)}</label>${s}</div>`}function Gt(e={}){return`
    <article class="bsx-card" data-belief>
      <header><b>角色认知</b><button class="bsx-btn danger" type="button" data-act="belief-del">移除</button></header>
      <div class="bsx-grid">
        ${ne(e,"actor_id","持有者 id",e.actor_id)}
        ${ne(e,"target_id","认知对象 id",e.target_id)}
        ${ne(e,"attitude","态度",e.attitude,{textarea:!0})}
        ${ne(e,"trust","信任 -100…100",e.trust??0,{type:"number"})}
      </div>
      ${ne(e,"knows","认为对方知道（逗号分隔）",(e.knows||[]).join("，"))}
      ${ne(e,"notes","备注",e.notes,{textarea:!0})}
    </article>`}function Or(e){let t=Array.isArray(e.causal)?e.causal:[],r=Array.isArray(e.offscreen)?e.offscreen:[],a=Array.isArray(e.plans)?e.plans:[],n=l=>l.kind==="reaction"?`${l.from||"?"} → ${l.to||"?"}`:l.source==="director"||l.kind==="director"?"导演调度":"玩家 → 在场",o=t.length?t.slice().reverse().map(l=>`<li><b>第 ${T(l.turn)} 拍</b> <span class="sub">${T(n(l))}</span> · 因：${T(l.cause||"—")} → 果：${T(l.effect||"未落地")} <span class="sub">${l.status==="open"?"待续":"已闭合"}</span></li>`).join(""):'<li class="bsx-note">还没有因果记录；下一拍生成后自动积累。</li>',i=r.length?r.slice().reverse().map(l=>`<li><b>${T(l.name||"?")}</b> · ${T(l.action||"—")}${l.intent?` → 打算：${T(l.intent)}`:""}</li>`).join(""):'<li class="bsx-note">导演还没有写角色暗线；打开导演后，没开口的角色也会推进自己的事。</li>',s=a.length?a.map(l=>`<li><b>${T(l.name||"?")}</b> · 目标：${T(l.goal||"—")} · 这一步：${T(l.current_step||"—")}${l.blocker?` · 卡点：${T(l.blocker)}`:""} <span class="sub">${T(l.status||"active")} · 第 ${T(l.updated_turn)} 拍</span></li>`).join(""):'<li class="bsx-note">还没有角色计划；导演写出暗线后会自动沉淀。</li>';return`<div class="bsx-card" style="margin-bottom:10px">
    <header><b>因果链 · 暗线 · 计划</b><span class="sub">只读 · 存在聊天 header</span></header>
    <div class="bsx-grid">
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">最近因果</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${o}</ul></div>
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">角色暗线</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${i}</ul></div>
      <div style="grid-column:1/-1"><div class="bsx-detail-head"><h3 style="font-size:14px">角色当前计划</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${s}</ul></div>
    </div>
  </div>`}function Fr(){if(!h.selected)return C("从左侧选择一个会话");if(h.error)return`<div class="bsx-error">${T(h.error)}</div>`;if(!h.data)return'<div class="bsx-loading">读取本场状态…</div>';let e=h.data.scene||{},t=Number.isFinite(Number(e.day))&&e.day!==null&&e.day!==""?e.day:"",r=h.data.beliefs||[];return`
    <div class="bsx-detail-head">
      <div><h3>${T(h.selected.title||h.selected.chat)}</h3><span class="sub">${T(h.selected.kind==="group"?"群聊":"单聊")} · ${T(h.selected.owner)} / ${T(h.selected.chat)} · 只在生成本场时注入</span></div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="scene-refresh">重新读取</button>
        <button class="bsx-btn" type="button" data-act="scene-extract">从最近对话推断</button>
        <button class="bsx-btn primary" type="button" data-act="scene-save">保存本场状态</button>
      </div>
    </div>
    <div class="bsx-note">场景状态和角色认知存在聊天 header 里，会跟着分支、导出和恢复一起走。角色认知只注入对应角色自己的提示词。</div>
    ${Or(h.data)}
    <div class="bsx-card" style="margin-bottom:10px">
      <header><b>场景图</b><button class="bsx-btn" type="button" data-act="scene-image">${e.image_url?"重新生成":"按本场状态生成"}</button></header>
      ${e.image_url?`<img src="${T(G(e.image_url))}" alt="本场场景图" style="width:100%;border-radius:8px;display:block" />`:'<p class="bsx-note" style="margin:0">还没有场景图。生成时会读取地点、在场、最近事件和补充，不需要再写提示词。</p>'}
    </div>
    <form class="bsx-form" data-scene-form autocomplete="off">
      <div class="bsx-grid">
        ${x("地点","scene-location",e.location||"",{placeholder:"北境旅店 · 二楼"})}
        ${x("在场角色 id（逗号分隔）","scene-present",(e.present||[]).join("，"))}
      </div>
      ${x("最近发生（一行一条）","scene-events",(e.recent_events||[]).join(`
`),{textarea:!0,rows:4})}
      ${x("补充","scene-notes",e.notes||"",{textarea:!0,rows:3})}
      <div class="bsx-detail-head" style="margin:4px 0 0">
        <div><h3 style="font-size:15px">角色认知</h3><span class="sub">每个角色只看得到自己的那一份</span></div>
        <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="belief-add">新增认知</button></div>
      </div>
      <div class="bsx-cards" data-beliefs>${r.length?r.map(Gt).join(""):'<div class="bsx-empty">还没有角色认知</div>'}</div>
    </form>`}function ue(e){e.innerHTML=U({kicker:"World · Scene",title:"会话场景",count:`${h.chats.length} 个会话`,rows:Ar(),detail:Fr()})}async function Qt(e){e.innerHTML='<div class="bsx-loading">读取会话…</div>',await gt();let t=await S("api/chats/recent?limit=100");h.chats=(Array.isArray(t)?t:[]).filter(r=>r.kind==="character"||r.kind==="group").filter(r=>Q(Ze(r))),h.selected&&(h.selected=Jt(h.chats.find(r=>He(r)===He(h.selected)))),!h.selected&&h.chats.length&&(h.selected=Jt(h.chats[0])),h.data=null,h.error="",ue(e),h.selected&&await _e(e,h.selected)}async function _e(e,t){h.error="",h.data=null,ue(e);try{h.data=await S(Re(t))}catch(r){h.error=k(r)}ue(e)}function Ve(e,t){let r=e.querySelector(`[name="${t}"]`);return r instanceof HTMLInputElement||r instanceof HTMLTextAreaElement||r instanceof HTMLSelectElement?r.value.trim():""}function Ut(e){return String(e||"").split(/[,，、\n]+/).map(t=>t.trim()).filter(Boolean)}function qr(e){return String(e||"").split(/\n+/).map(t=>t.trim()).filter(Boolean)}async function Kt(e){let t=e.querySelector("[data-scene-form]");if(!t||!h.selected)return!1;let r=[...t.querySelectorAll("[data-belief]")].map(n=>{let o=s=>{let l=n.querySelector(`[data-belief-key="${s}"]`);return l instanceof HTMLInputElement||l instanceof HTMLTextAreaElement?l.value:""},i=Number(o("trust"));return{actor_id:String(o("actor_id")).trim(),target_id:String(o("target_id")).trim(),attitude:String(o("attitude")).trim(),trust:Number.isFinite(i)?i:0,knows:Ut(o("knows")),notes:String(o("notes")).trim()}}).filter(n=>n.actor_id&&n.target_id),a={scene:{location:Ve(t,"scene-location"),present:Ut(Ve(t,"scene-present")),recent_events:qr(Ve(t,"scene-events")),notes:Ve(t,"scene-notes"),image_url:h.data?.scene?.image_url??null},beliefs:r};try{return h.data=await D("PUT",Re(h.selected),a),h.error="",ue(e),m("本场状态已保存"),!0}catch(n){return m(k(n),!0),!1}}function Yt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target,a=r.closest("[data-scene-kind]");if(a){let o=a.dataset.sceneKind||"",i=a.dataset.sceneOwner||"",s=a.dataset.sceneChat||"",l=a.dataset.sceneTitle||s;h.selected={kind:o,owner:i,chat:s,title:l},await _e(e,h.selected);return}let n=r.closest("[data-act]")?.dataset.act;if(n==="scene-refresh"){h.selected&&await _e(e,h.selected);return}if(n==="belief-add"){let o=e.querySelector("[data-beliefs]");if(!o)return;o.querySelector(".bsx-empty")&&(o.innerHTML=""),o.insertAdjacentHTML("beforeend",Gt());return}if(n==="belief-del"){r.closest("[data-belief]")?.remove();return}if(n==="scene-extract"){if(!h.selected)return;let o=r.closest("[data-act]");o&&(o.disabled=!0);try{h.data=await D("POST",Re(h.selected,"/extract"),{limit:20}),h.error="",ue(e),m("已推断，确认后点保存")}catch(i){m(k(i),!0)}finally{o?.isConnected&&(o.disabled=!1)}return}if(n==="scene-image"){if(!h.selected)return;let o=r.closest("[data-act]");o&&(o.disabled=!0);try{if(!await Kt(e))return;m("正在按本场状态生成场景图…");let i=await D("POST",Re(h.selected,"/image"),{});m(i.url?"场景图已生成并写回本场状态":"场景图已生成"),await _e(e,h.selected)}catch(i){m(`生成场景图失败：${k(i)}`,!0)}finally{o?.isConnected&&(o.disabled=!1)}return}n==="scene-save"&&await Kt(e)}))}var v=_,b={list:[],card:null,selected:"",view:"detail"},me={};async function zr(){if(!Object.keys(me).length)try{let e=await S("api/actors");for(let t of e)t.world_id&&(me[t.id]=t.world_id)}catch(e){console.warn("可选数据读取失败，角色暂不显示所属世界",e)}}function Xt(e={key:"",value:"",note:""}){return`<div class="bsx-custom-row" data-char-cf-row>
    <input type="text" data-char-cf-key value="${v(e.key)}" placeholder="字段名，例如 惯用武器 / 口头禅" aria-label="角色自定义字段名" autocomplete="off" />
    <input type="text" data-char-cf-value value="${v(e.value)}" placeholder="内容" aria-label="角色自定义字段内容" autocomplete="off" />
    <input type="text" data-char-cf-note value="${v(e.note)}" placeholder="备注（可选）" aria-label="角色自定义字段备注" autocomplete="off" />
    <button class="bsx-btn danger" type="button" data-act="char-cf-remove">删除</button>
  </div>`}function Br(e){let t=e.profile?.custom_fields;return Array.isArray(t)?t.map(r=>({key:String(r.key??"").trim(),value:String(r.value??"").trim(),note:String(r.note??"").trim()})).filter(r=>r.key||r.value||r.note):[]}function Wr(e){return Array.from(e.querySelectorAll("[data-char-cf-row]")).map(t=>({key:(t.querySelector("[data-char-cf-key]")?.value??"").trim(),value:(t.querySelector("[data-char-cf-value]")?.value??"").trim(),note:(t.querySelector("[data-char-cf-note]")?.value??"").trim()})).filter(t=>t.key||t.value||t.note)}function Pr(e){let t=!e.id,r=e.profile||{},a=Br(e),n=e.has_avatar&&e.id?`<img src="${v(ve(e.id))}" alt="">`:v(W(e.name));return`
    <form class="bsx-form" data-form="character" autocomplete="off">
      <div class="bsx-detail-head">
        <div><h3>${v(t?"新角色":e.name||"未命名")}</h3><span class="sub">${v(t?"保存后写入角色库":`ID · ${e.id}`)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="char-new">新建</button>
          ${t?"":'<button class="bsx-btn danger" type="button" data-act="char-delete">删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-avatar-editor">
        <span class="bsx-avatar" data-role="char-avatar-preview">${n}</span>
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
        ${x("名称","name",e.name)}
        ${x("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      </div>
      <div class="bsx-field"><label for="bsx-character-voice">朗读音色</label><select id="bsx-character-voice" name="voice">${yt(e.voice||"")}</select></div>
      ${x("描述","description",e.description,{textarea:!0,rows:4})}
      ${x("人格","personality",e.personality,{textarea:!0,rows:3})}
      ${x("场景","scenario",e.scenario,{textarea:!0,rows:3})}
      ${x("开场白","first_mes",e.first_mes,{textarea:!0,rows:3})}
      <section class="bsx-world-profile" data-role="character-profile" aria-label="角色基础资料">
        <div><h4>角色基础资料</h4><p class="sub">结构化记录身份、外貌、价值观、目标、恐惧和秘密，方便筛选、设定互检与后续配置编辑；留空不写。</p></div>
        <div class="bsx-grid">
          ${x("性别 / 称谓","profile-gender",r.gender||"",{placeholder:"例如：女 / 无"})}
          ${x("年龄","profile-age",r.age||"",{placeholder:"例如：27 / 三百余岁"})}
          ${x("种族","profile-species",r.species||"",{placeholder:"例如：人类 / 灵体"})}
          ${x("职业 / 身份","profile-occupation",r.occupation||"",{placeholder:"例如：丹房执事"})}
        </div>
        ${x("外貌特征","profile-appearance",r.appearance||"",{textarea:!0,rows:2})}
        <div class="bsx-grid">
          ${x("价值观 / 底线","profile-values",r.values||"",{textarea:!0,rows:2})}
          ${x("目标 / 动机","profile-goals",r.goals||"",{textarea:!0,rows:2})}
        </div>
        <div class="bsx-grid">
          ${x("恐惧 / 软肋","profile-fears",r.fears||"",{textarea:!0,rows:2})}
          ${x("秘密（仅配置用）","profile-secrets",r.secrets||"",{textarea:!0,rows:2})}
        </div>
        <div class="bsx-field">
          <label>自定义字段</label>
          <div class="bsx-custom-rows" data-role="character-custom-rows">${a.length?a.map(Xt).join(""):'<p class="bsx-custom-empty">还没有自定义字段。可按题材添加“惯用武器”“口头禅”等专属信息。</p>'}</div>
          <div><button class="bsx-btn" type="button" data-act="char-cf-add">+ 添加自定义字段</button></div>
        </div>
      </section>
      <details class="bsx-more">
        <summary>进阶设定：提示词与开场变体</summary>
        <div class="bsx-more-body">
          ${x("系统提示","system_prompt",e.system_prompt,{textarea:!0,rows:3})}
          ${x("后置指令","post_history_instructions",e.post_history_instructions,{textarea:!0,rows:3})}
          ${x("备选开场（每行一条）","alternate_greetings_text",(e.alternate_greetings||[]).join(`
`),{textarea:!0,rows:3})}
          ${x("群专用开场（每行一条）","group_only_greetings_text",(e.group_only_greetings||[]).join(`
`),{textarea:!0,rows:3})}
          ${x("对话示例","mes_example",e.mes_example,{textarea:!0,rows:4})}
          ${x("补充说明","creator_notes",e.creator_notes,{textarea:!0,rows:3})}
        </div>
      </details>
      <details class="bsx-more">
        <summary>开发者配置：世界书条目 / 正则脚本 / 深度提示（谨慎修改）</summary>
        <div class="bsx-more-body">
          <p class="bsx-note">这些是角色卡里的结构化配置，不是聊天记录等运行数据：内嵌世界书会并入该角色可用世界书，正则脚本在生成与编辑时改写文本，深度提示按深度插入提示词。普通创作不用填；修改前建议先备份角色卡。</p>
          <div class="bsx-grid">
            ${x("创作者","creator",e.creator)}
            ${x("版本","character_version",e.character_version)}
          </div>
          ${x("内嵌世界书 JSON（对象，entries 条目数组）","character_book_json",e.character_book?JSON.stringify(e.character_book,null,2):"",{textarea:!0,rows:4})}
          ${x("正则脚本 JSON 数组（find / replace / placement / enabled / promptOnly / minDepth / maxDepth / runOnEdit）","regex_scripts_json",JSON.stringify(e.regex_scripts||[],null,2),{textarea:!0,rows:4})}
          ${x("深度提示 JSON（depth / role / prompt）","depth_prompt_json",e.depth_prompt?JSON.stringify(e.depth_prompt,null,2):"",{textarea:!0,rows:3})}
        </div>
      </details>
    </form>`}function Ce(e){let r=(b.list||[]).filter(l=>Q(me[l.id])),a=r.length?se(r,l=>me[l.id]||"",l=>`
      <button class="bsx-row ${l.id===b.selected?"active":""}" type="button" data-char="${v(l.id)}">
        <span class="bsx-avatar" data-role="char-row-avatar">${l.has_avatar?`<img src="${v(ve(l.id))}" alt="">`:v(W(l.name))}</span>
        <span class="bsx-row-text"><b>${v(l.name||l.id)}</b><small>${v(Array.from(new Set([...(l.tags||[]).slice(0,2)])).join(" · ")||l.id)}</small></span>
      </button>`):R()?C(`${R()} 还没有角色`,"这个世界的角色要在演员里绑定 world_id；切换「全部世界」能看到其它世界的角色，或直接新建一张卡。"):C("还没有角色","去设定师「成团」生成第一组，或从角色卡导入；新建后会在左侧出现。"),n=!!b.card?.id,o=n&&b.view==="memory"?"memory":n&&b.view==="assets"?"assets":"detail",i=n?`<div class="bsx-tabs" role="tablist" aria-label="角色详情">
        <button class="bsx-tab ${o==="detail"?"active":""}" type="button" role="tab" aria-selected="${o==="detail"?"true":"false"}" data-char-view="detail">角色设定</button>
        <button class="bsx-tab ${o==="assets"?"active":""}" type="button" role="tab" aria-selected="${o==="assets"?"true":"false"}" data-char-view="assets">立绘</button>
        <button class="bsx-tab ${o==="memory"?"active":""}" type="button" role="tab" aria-selected="${o==="memory"?"true":"false"}" data-char-view="memory">记忆</button>
      </div>`:"",s=b.card?o==="memory"?`${i}<div class="bsx-mem-host" data-role="char-memory"></div>`:o==="assets"?`${i}<div class="bsx-assets-host" data-role="char-assets"></div>`:`${i}${Pr(b.card)}`:'<div class="bsx-detail-head"><div><h3>角色</h3><span class="sub">角色卡是跨世界素材，出场到哪个世界由演员的世界决定</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="char-new">新建角色</button></div></div>';if(e.innerHTML=U({kicker:"Under World",title:"角色",count:R()?`${r.length} 张 · ${R()}`:`${r.length} 张 · ${new Set(r.map(l=>me[l.id]).filter(Boolean)).size} 个世界`,rows:a,detail:s}),o==="memory"&&b.card?.id){let l=e.querySelector('[data-role="char-memory"]');l&&Se(l,{characterId:b.card.id,title:b.card.name||b.card.id})}if(o==="assets"&&b.card?.id){let l=e.querySelector('[data-role="char-assets"]');l&&Dt(l,{characterId:b.card.id,characterName:b.card.name||b.card.id})}}function Zt(e,t,r,a=r){let n=v(W(b.card?.name||t)),o=r?`<img src="${v(ve(t))}" alt="">`:n,i=e.querySelector('[data-role="char-avatar-preview"]');i&&(i.innerHTML=o);for(let l of e.querySelectorAll("[data-char]")){if(l.dataset.char!==t)continue;let p=l.querySelector('[data-role="char-row-avatar"]');p&&(p.innerHTML=o)}let s=e.querySelector('[data-act="char-avatar-clear"]');s&&(s.hidden=!a)}async function tt(e){if(e.innerHTML='<div class="bsx-loading">读取角色库…</div>',await zr(),b.list=await S("api/characters"),b.card&&!b.list.some(t=>t.id===b.card.id)&&(b.card=null),!b.card&&b.list.length&&(b.selected=b.list[0].id,b.card=await S(`api/characters/${encodeURIComponent(b.selected)}`)),b.card?.id){let t=b.list.find(r=>r.id===b.card.id);b.card.has_avatar=!!t?.has_avatar,b.card.has_custom_avatar=!!t?.has_custom_avatar}Ce(e)}function Dr(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target,a=r.closest("[data-char-view]");if(a&&e.contains(a)){let s=a.dataset.charView;b.view=s==="memory"?"memory":s==="assets"?"assets":"detail",Ce(e);return}let n=r.closest("[data-char]");if(n&&e.contains(n)){try{b.selected=n.dataset.char||"",b.card=await S(`api/characters/${encodeURIComponent(b.selected)}`),b.card.has_avatar=!!b.list?.find(s=>s.id===b.selected)?.has_avatar,b.card.has_custom_avatar=!!b.list?.find(s=>s.id===b.selected)?.has_custom_avatar,Ce(e)}catch(s){m(k(s),!0)}return}let o=r.closest("[data-act]")?.dataset.act;if(o==="char-avatar-pick"){e.querySelector('[data-role="char-avatar-input"]')?.click();return}if(o==="char-avatar-clear"&&b.card?.id){if(!await F("恢复角色卡自带头像？当前上传的头像会被删除。",{title:"恢复默认头像",confirmLabel:"恢复"}))return;try{await D("DELETE",`api/characters/${encodeURIComponent(b.card.id)}/avatar`),b.list=await S("api/characters");let s=b.list.find(l=>l.id===b.card.id);b.card.has_avatar=!!s?.has_avatar,b.card.has_custom_avatar=!1,Zt(e,b.card.id,b.card.has_avatar,!1),m("已恢复默认头像"),window.dispatchEvent(new CustomEvent(te.characterAvatarChanged,{detail:{id:b.card.id}}))}catch(s){m(k(s),!0)}return}if(o==="char-cf-add"&&b.card){let s=e.querySelector('[data-role="character-custom-rows"]');s&&(s.querySelector(".bsx-custom-empty")?.remove(),s.insertAdjacentHTML("beforeend",Xt()),s.querySelector("[data-char-cf-row]:last-child [data-char-cf-key]")?.focus());return}let i=r.closest("[data-char-cf-row]");if(i&&o==="char-cf-remove"){i.remove();return}if(o==="char-new"&&(b.selected="",b.card={name:"新角色",tags:[],has_avatar:!1,has_custom_avatar:!1},Ce(e),e.querySelector('input[name="name"]')?.focus()),o==="char-delete"&&b.card?.id){if(!await F(`删除角色「${b.card.name||b.card.id}」？聊天记录会保留。`,{title:"删除角色",confirmLabel:"删除"}))return;try{await D("DELETE",`api/characters/${encodeURIComponent(b.card.id)}`),b.card=null,b.selected="",await tt(e),m("角色已删除")}catch(s){m(k(s),!0)}}}),e.addEventListener("change",async t=>{let r=t.target.closest('[data-role="char-avatar-input"]');if(!r)return;let a=r.files?.[0];r.value="",a&&await Jr(e,a)}),e.addEventListener("submit",async t=>{let r=t.target;if(r.dataset.form!=="character")return;t.preventDefault();let a=new FormData(r),n={...b.card};for(let i of["name","creator","character_version","description","personality","scenario","first_mes","mes_example","creator_notes","system_prompt","post_history_instructions"])a.has(i)&&(n[i]=String(a.get(i)??""));n.tags=String(a.get("tags")||"").split(",").map(i=>i.trim()).filter(Boolean),n.voice=String(a.get("voice")||"").trim()||null;let o={...n.profile};for(let i of["gender","age","species","occupation","appearance","values","goals","fears","secrets"])a.has(`profile-${i}`)&&(o[i]=String(a.get(`profile-${i}`)??"").trim());o.custom_fields=Wr(r),n.profile=o;try{if(a.has("alternate_greetings_text")&&(n.alternate_greetings=De(a.get("alternate_greetings_text"))),a.has("group_only_greetings_text")&&(n.group_only_greetings=De(a.get("group_only_greetings_text"))),a.has("character_book_json")&&(n.character_book=ke(a.get("character_book_json"),null),n.character_book!==null&&(typeof n.character_book!="object"||Array.isArray(n.character_book))))throw new Error("内嵌世界书必须是 JSON 对象（含 entries 数组）");if(a.has("regex_scripts_json")&&(n.regex_scripts=ke(a.get("regex_scripts_json"),[]),!Array.isArray(n.regex_scripts)))throw new Error("正则脚本必须是 JSON 数组");if(a.has("depth_prompt_json")&&(n.depth_prompt=ke(a.get("depth_prompt_json"),null),n.depth_prompt!==null&&(typeof n.depth_prompt!="object"||Array.isArray(n.depth_prompt))))throw new Error("深度提示必须是 JSON 对象");delete n.has_avatar;let i=typeof n.id=="string"?n.id:"",s=i?await B(`api/characters/${encodeURIComponent(i)}`,n):await q("api/characters",n);b.card=s,b.selected=s.id||"",await tt(e),m("角色已保存")}catch(i){m(k(i),!0)}}))}async function Jr(e,t){if(!b.card?.id){m("先保存角色，再上传头像",!0);return}try{m("正在处理头像…");let r=await $e(t),a=await fetch(j(`api/characters/${encodeURIComponent(b.card.id)}/avatar`),A({method:"PUT",headers:{"content-type":"image/png"},body:r}));if(!a.ok){let o=await a.json().catch(()=>({}));throw new Error(o.error||`上传失败（${a.status}）`)}b.card.has_avatar=!0,b.card.has_custom_avatar=!0;let n=b.list?.find(o=>o.id===b.card.id);n&&(n.has_avatar=!0),n&&(n.has_custom_avatar=!0),Zt(e,b.card.id,!0,!0),m("头像已更新"),window.dispatchEvent(new CustomEvent(te.characterAvatarChanged,{detail:{id:b.card.id}}))}catch(r){m(`头像上传失败：${k(r)}`,!0)}}var f={list:[],name:"",book:null,view:"book"};function er(e){return`<div class="bsx-custom-row" data-world-custom-row>
    <input type="text" data-custom-key value="${v(e.key)}" placeholder="字段名，例如 灵气等级" aria-label="自定义字段名" autocomplete="off" />
    <input type="text" data-custom-value value="${v(e.value)}" placeholder="内容，例如 炼气→筑基→金丹" aria-label="自定义字段内容" autocomplete="off" />
    <input type="text" data-custom-note value="${v(e.note)}" placeholder="备注（可选）" aria-label="自定义字段备注" autocomplete="off" />
    <button class="bsx-btn danger" type="button" data-act="world-custom-remove">删除</button>
  </div>`}function tr(e){return e.length?e.map(er).join(""):'<p class="bsx-custom-empty">还没有自定义字段。可添加“灵气等级”“科技水平”等本世界专属字段。</p>'}function Ur(e){let t=e.custom_fields;return Array.isArray(t)?t.filter(r=>!!r&&typeof r=="object"&&!Array.isArray(r)).map(r=>({key:String(r.key??"").trim(),value:String(r.value??"").trim(),note:String(r.note??"").trim()})).filter(r=>r.key||r.value||r.note):[]}function Kr(e,t){let r=n=>e.querySelector(`[name="${n}"]`)?.value??"",a=Array.from(e.querySelectorAll("[data-world-custom-row]")).map(n=>({key:(n.querySelector("[data-custom-key]")?.value??"").trim(),value:(n.querySelector("[data-custom-value]")?.value??"").trim(),note:(n.querySelector("[data-custom-note]")?.value??"").trim()})).filter(n=>n.key||n.value||n.note);return{...t,genre:r("world-genre").trim(),summary:r("world-summary").trim(),era:r("world-era").trim(),tone:r("world-tone").trim(),tags:r("world-tags").split(/[,，、\n]/).map(n=>n.trim()).filter(Boolean),custom_fields:a}}function rt(e){let t=f.list||[],r=t.length?t.map(i=>{let s=typeof i.genre=="string"?i.genre.trim():"";return`
      <button class="bsx-row ${i.name===f.name?"active":""}" type="button" data-world="${v(i.name)}">
        <span class="bsx-avatar">${v(W(i.name))}</span>
        <span class="bsx-row-text"><b>${v(i.name)}</b><small>${v(String(i.entries??0))} 条设定${s?` · ${v(s)}`:""}</small></span>
      </button>`}).join(""):C("还没有世界书","可去设定师「世界」生成，或新建一本世界书后添加条目。"),a=f.view==="memory"?"memory":"book",n=f.book?`<div class="bsx-tabs" role="tablist" aria-label="世界书详情">
        <button class="bsx-tab ${a==="book"?"active":""}" type="button" role="tab" aria-selected="${a==="book"?"true":"false"}" data-world-view="book">世界书</button>
        <button class="bsx-tab ${a==="memory"?"active":""}" type="button" role="tab" aria-selected="${a==="memory"?"true":"false"}" data-world-view="memory">世界记忆</button>
      </div>`:"",o=f.book?a==="memory"?`${n}<div class="bsx-mem-host" data-role="world-memory"></div>`:`${n}
      <div class="bsx-detail-head">
        <div><h3>${v(f.name)}</h3><span class="sub">世界资料 + 设定条目 · JSON 按 entries 对象写入</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="world-new">新建</button>
          <button class="bsx-btn" type="button" data-act="world-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="world-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="world-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="world-save">保存</button>
        </div>
      </div>
      <section class="bsx-world-profile" data-role="world-profile" aria-label="世界资料">
        <div><h4>世界资料</h4><p class="sub">通用字段所有世界共用；题材不设限，特殊规则写进自定义字段，方便 Agent 按题材创造。</p></div>
        <div class="bsx-grid">
          ${x("题材 / 类型","world-genre",typeof f.book.genre=="string"?f.book.genre:"",{placeholder:"修仙、现代、末世或自创题材"})}
          ${x("时代与舞台","world-era",typeof f.book.era=="string"?f.book.era:"",{placeholder:"例如：灵气复苏三百年后"})}
          ${x("基调与氛围","world-tone",typeof f.book.tone=="string"?f.book.tone:"",{placeholder:"例如：克制、悬疑、冷幽默"})}
          ${x("标签（逗号分隔）","world-tags",Array.isArray(f.book.tags)?f.book.tags.join("、"):"",{placeholder:"东方玄幻, 宗门"})}
        </div>
        ${x("一句话简介","world-summary",typeof f.book.summary=="string"?f.book.summary:"",{textarea:!0,rows:2})}
        <div class="bsx-field">
          <label>自定义字段</label>
          <div class="bsx-custom-rows" data-role="world-custom-rows">${tr(Ur(f.book))}</div>
          <div><button class="bsx-btn" type="button" data-act="world-custom-add">+ 添加自定义字段</button></div>
        </div>
      </section>
      <p class="bsx-note">键名是条目 UID，值是世界书条目。可以直接改 JSON；保存前会校验对象结构。</p>
      <textarea class="bsx-json" id="bsx-world-json" name="world-json" aria-label="世界书 entries JSON" data-role="world-json" spellcheck="false">${v(JSON.stringify(f.book.entries||{},null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>世界书</h3><span class="sub">选择左侧世界书，或新建一本</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button></div></div>';if(e.innerHTML=U({kicker:"World",title:"世界书",count:`${t.length} 本`,rows:r,detail:o}),a==="memory"&&f.book&&f.name){let i=e.querySelector('[data-role="world-memory"]');i&&Se(i,{worldId:f.name,title:f.name})}}async function pe(e){e.innerHTML='<div class="bsx-loading">读取世界书…</div>',f.list=await S("api/worlds");let t=R(),r=!!t&&f.list.some(a=>a.name===t);if(r&&f.name!==t&&(f.name=t,f.book=null),f.name&&!f.list.some(a=>a.name===f.name)&&(f.book=null),!f.book&&f.list.length){let a=r?t:f.list[0].name;f.name=a,f.book=await S(`api/worlds/${encodeURIComponent(f.name)}`)}rt(e)}function Gr(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target,a=r.closest("[data-world-view]");if(a&&e.contains(a)){f.view=a.dataset.worldView==="memory"?"memory":"book",rt(e);return}let n=r.closest("[data-world]");if(n&&e.contains(n)){try{f.name=n.dataset.world||"",f.book=await S(`api/worlds/${encodeURIComponent(f.name)}`),rt(e)}catch(i){m(k(i),!0)}return}let o=r.closest("[data-act]")?.dataset.act;if(o==="world-custom-add"&&f.book){let i=e.querySelector('[data-role="world-custom-rows"]');if(!i)return;i.querySelector(".bsx-custom-empty")?.remove(),i.insertAdjacentHTML("beforeend",er({key:"",value:"",note:""}));return}if(o==="world-custom-remove"&&f.book){let i=r.closest("[data-world-custom-row]"),s=i?.parentElement;i?.remove(),s&&!s.querySelector("[data-world-custom-row]")&&(s.innerHTML=tr([]));return}if(o==="world-import")try{let i=await Be();if(!i)return;let s=await We(i),l=s&&typeof s=="object"&&!Array.isArray(s)?s:null,p=!!l&&!!l.entries&&typeof l.entries=="object"&&!Array.isArray(l.entries),d=l?p?l.entries:l:null;if(!d||typeof d!="object"||Array.isArray(d))throw new Error("世界书 JSON 必须是 { entries: {...} } 或条目对象");let y={};if(l&&p)for(let u of["genre","summary","era","tone","tags","custom_fields"])l[u]!==void 0&&(y[u]=l[u]);let L=i.name.replace(/\.json$/i,""),$=String(l?.name||L||"导入世界书").trim();if(f.list?.some(u=>u.name===$)&&!await F(`世界书「${$}」已存在，覆盖？`,{title:"覆盖世界书",confirmLabel:"覆盖"}))return;await q(`api/worlds/${encodeURIComponent($)}`,{...y,entries:d}),f.name=$,f.book={...y,entries:d},await pe(e),m(`世界书「${$}」已导入 ${Object.keys(d).length} 条`)}catch(i){m(`导入世界书失败：${k(i)}`,!0)}if(o==="world-export"&&f.name)try{await xe(`api/worlds/${encodeURIComponent(f.name)}/export`,Pe(f.name,"world"))}catch(i){m(`导出世界书失败：${k(i)}`,!0)}if(o==="world-new"){let i=await be({title:"新建世界书",message:"世界书名称（会作为文件名）",placeholder:"例如：主线世界",confirmLabel:"创建"});if(!i)return;try{let s=await q(`api/worlds/${encodeURIComponent(i.trim())}`,{entries:{}});f.name=s.name||i.trim(),f.book={entries:{}},await pe(e),m("世界书已创建")}catch(s){m(k(s),!0)}}if(o==="world-save"&&f.name)try{let i=we(e,'[data-role="world-json"]')||"{}",s=JSON.parse(i);if(!s||typeof s!="object"||Array.isArray(s))throw new Error("entries 必须是对象");let p={...Kr(e,f.book||{}),entries:s};await B(`api/worlds/${encodeURIComponent(f.name)}`,p),f.book=p,await pe(e),m("世界书已保存")}catch(i){m(k(i),!0)}if(o==="world-delete"&&f.name){if(!await F(`删除世界书「${f.name}」？`,{title:"删除世界书",confirmLabel:"删除"}))return;try{await D("DELETE",`api/worlds/${encodeURIComponent(f.name)}`),f.name="",f.book=null,await pe(e),m("世界书已删除")}catch(i){m(k(i),!0)}}}))}var w={list:[],id:"",group:null,view:"detail"};function rr(e={key:"",value:"",note:""}){return`<div class="bsx-custom-row" data-group-cf-row>
    <input type="text" data-group-cf-key value="${v(e.key)}" placeholder="字段名，例如 天气规则 / 暗线" aria-label="场景自定义字段名" autocomplete="off" />
    <input type="text" data-group-cf-value value="${v(e.value)}" placeholder="内容" aria-label="场景自定义字段内容" autocomplete="off" />
    <input type="text" data-group-cf-note value="${v(e.note)}" placeholder="备注（可选）" aria-label="场景自定义字段备注" autocomplete="off" />
    <button class="bsx-btn danger" type="button" data-act="group-cf-remove">删除</button>
  </div>`}function Qr(e){return Array.from(e.querySelectorAll("[data-group-cf-row]")).map(t=>({key:(t.querySelector("[data-group-cf-key]")?.value??"").trim(),value:(t.querySelector("[data-group-cf-value]")?.value??"").trim(),note:(t.querySelector("[data-group-cf-note]")?.value??"").trim()})).filter(t=>t.key||t.value||t.note)}function at(e){let r=(w.list||[]).filter(u=>Q(u.world_id||"")),a=r.length?se(r,u=>u.world_id||"",u=>`
      <button class="bsx-row ${u.id===w.id?"active":""}" type="button" data-group="${v(u.id)}">
        <span class="bsx-avatar">${v(W(u.name))}</span>
        <span class="bsx-row-text"><b>${v(u.name||u.id)}</b><small>${v(String((u.members||[]).length))} 位成员</small></span>
      </button>`):R()?C(`${R()} 还没有群像`,"群像要在这场世界里成团；切换「全部世界」可以看其它世界，或回舞台用设定师生成。"):C("还没有群像","群像会结合多个角色生成；请先确认角色库里已有角色。"),n=!!w.id,o=n&&w.view==="memory"?"memory":"detail",i=n?`<div class="bsx-tabs" role="tablist" aria-label="群像详情">
        <button class="bsx-tab ${o==="detail"?"active":""}" type="button" role="tab" aria-selected="${o==="detail"?"true":"false"}" data-group-view="detail">群像配置</button>
        <button class="bsx-tab ${o==="memory"?"active":""}" type="button" role="tab" aria-selected="${o==="memory"?"true":"false"}" data-group-view="memory">群记忆</button>
      </div>`:"",s=w.group||{},l=s.scene_profile||{},p=(l.custom_fields||[]).map(u=>({key:String(u.key??""),value:String(u.value??""),note:String(u.note??"")})).filter(u=>u.key||u.value||u.note),d=(u,g,M,V={})=>{let z={...V};return x(u,`group-${g}`,String(M??""),z).replace(`name="group-${g}"`,`name="group-${g}" data-group-field="${g}"`)},y=(u,g,M,V={})=>{let z={...V};return x(u,`scene-${g}`,String(M??""),z).replace(`name="scene-${g}"`,`name="scene-${g}" data-scene-field="${g}"`)},L=`
      <div class="bsx-detail-head">
        <div><h3>${v(s.name||w.id)}</h3><span class="sub">群像 / 场景 · ${v(w.id)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="group-import">导入群像</button>
          <button class="bsx-btn" type="button" data-act="group-export">导出群像</button>
          <button class="bsx-btn danger" type="button" data-act="group-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="group-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">上方是常用基础资料，保存时写回群像配置；下方 JSON 仍可编辑成员、发言策略等进阶字段。至少保留一位成员；成员是角色卡 id。</p>
      <section class="bsx-world-profile" data-role="group-profile" aria-label="群像基础资料">
        <div><h4>基础资料</h4></div>
        <div class="bsx-grid">
          ${d("名称","name",s.name)}
          ${d("所属世界","world_id",s.world_id||"",{placeholder:"留空表示独立群像"})}
          ${d("场景名","scene_name",s.scene_name||"",{placeholder:"例如：东廊灯影台"})}
        </div>
        ${d("场景提示文本（会进入提示词）","scenario",s.scenario||"",{textarea:!0,rows:3})}
        <div><h4>场景资料</h4><p class="sub">结构化记录地点、时间、氛围、目标与出入条件，方便筛选和后续配置编辑；不替代上方场景提示文本。</p></div>
        <div class="bsx-grid">
          ${y("地点","place",l.place||"",{placeholder:"例如：云海山门·东廊灯影台"})}
          ${y("时间","time",l.time||"",{placeholder:"例如：夜巡时分"})}
          ${y("氛围","mood",l.mood||"",{placeholder:"例如：潮湿、压抑"})}
        </div>
        ${y("本场目标","goal",l.goal||"",{textarea:!0,rows:2})}
        ${y("场景概要","summary",l.summary||"",{textarea:!0,rows:3})}
        <div class="bsx-grid">
          ${y("入场条件 / 入口","entry",l.entry||"",{textarea:!0,rows:2})}
          ${y("退场条件 / 出口","exit",l.exit||"",{textarea:!0,rows:2})}
        </div>
        <div class="bsx-grid">
          ${y("道具 / 环境细节","props",l.props||"",{textarea:!0,rows:2})}
          ${y("危险 / 禁忌","danger",l.danger||"",{textarea:!0,rows:2})}
        </div>
        <div class="bsx-field">
          <label>场景自定义字段</label>
          <div class="bsx-custom-rows" data-role="group-custom-rows">${p.length?p.map(rr).join(""):'<p class="bsx-custom-empty">还没有自定义字段。可按场景添加“暗线”“规则”等专属信息。</p>'}</div>
          <div><button class="bsx-btn" type="button" data-act="group-cf-add">+ 添加自定义字段</button></div>
        </div>
      </section>
      <p class="bsx-note">进阶 JSON（成员 / 发言策略 / 元数据）：</p>
      <textarea class="bsx-json" id="bsx-group-json" name="group-json" aria-label="群像 JSON" data-role="group-json" spellcheck="false">${v(JSON.stringify(w.group||{},null,2))}</textarea>`,$=w.group?o==="memory"?`${i}<div class="bsx-mem-host" data-role="group-memory"></div>`:`${i}${L}`:'<div class="bsx-detail-head"><div><h3>群像</h3><span class="sub">选择左侧群像查看配置</span></div></div>';if(e.innerHTML=U({kicker:"Under World",title:"群像",count:R()?`${r.length} 组 · ${R()}`:`${r.length} 组`,rows:a,detail:$}),o==="memory"&&w.id){let u=e.querySelector('[data-role="group-memory"]');u&&Se(u,{groupId:w.id,title:w.group?.name||w.id})}}async function Ie(e){e.innerHTML='<div class="bsx-loading">读取群像…</div>',w.list=await S("api/groups"),w.id&&!w.list.some(t=>t.id===w.id)&&(w.group=null),!w.group&&w.list.length&&(w.id=w.list[0].id,w.group=await S(`api/groups/${encodeURIComponent(w.id)}`)),at(e)}function Yr(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target,a=r.closest("[data-group-view]");if(a&&e.contains(a)){w.view=a.dataset.groupView==="memory"?"memory":"detail",at(e);return}let n=r.closest("[data-group]");if(n&&e.contains(n)){try{w.id=n.dataset.group||"",w.group=await S(`api/groups/${encodeURIComponent(w.id)}`),at(e)}catch(s){m(k(s),!0)}return}let o=r.closest("[data-act]")?.dataset.act;if(o==="group-import")try{let s=await Be();if(!s)return;let l=await We(s),p=await q("api/groups/import",l);w.id=p.id||"",w.group=p,await Ie(e),m(`群像「${p.name||p.id}」已导入`)}catch(s){m(`导入群像失败：${k(s)}`,!0)}if(o==="group-export"&&w.id)try{await xe(`api/groups/${encodeURIComponent(w.id)}/export`,Pe(w.group?.name||w.id,"group"))}catch(s){m(`导出群像失败：${k(s)}`,!0)}if(o==="group-cf-add"){let s=e.querySelector('[data-role="group-custom-rows"]');s&&(s.querySelector(".bsx-custom-empty")?.remove(),s.insertAdjacentHTML("beforeend",rr()),s.querySelector("[data-group-cf-row]:last-child [data-group-cf-key]")?.focus());return}let i=r.closest("[data-group-cf-row]");if(i&&o==="group-cf-remove"){i.remove();return}if(o==="group-save"&&w.id)try{let s=we(e,'[data-role="group-json"]')||"{}",l=JSON.parse(s);if(!l||typeof l!="object"||Array.isArray(l))throw new Error("群像必须是对象");let p=l;if(!Array.isArray(p.members)||!p.members?.length)throw new Error("群像至少需要一个成员");let d=y=>e.querySelector(y)?.value.trim()??"";p.name=d('[data-group-field="name"]')||p.name||"未命名群像",p.world_id=d('[data-group-field="world_id"]')||null,p.scene_name=d('[data-group-field="scene_name"]')||void 0,p.scenario=d('[data-group-field="scenario"]')||void 0,p.scene_profile={...p.scene_profile||{},place:d('[data-scene-field="place"]'),time:d('[data-scene-field="time"]'),mood:d('[data-scene-field="mood"]'),goal:d('[data-scene-field="goal"]'),summary:d('[data-scene-field="summary"]'),entry:d('[data-scene-field="entry"]'),exit:d('[data-scene-field="exit"]'),props:d('[data-scene-field="props"]'),danger:d('[data-scene-field="danger"]'),custom_fields:Qr(e)},w.group=await B(`api/groups/${encodeURIComponent(w.id)}`,p),await Ie(e),m("群像已保存")}catch(s){m(k(s),!0)}if(o==="group-delete"&&w.id){if(!await F(`删除群像「${w.group?.name||w.id}」？群会话会一起删除。`,{title:"删除群像",confirmLabel:"删除"}))return;try{await D("DELETE",`api/groups/${encodeURIComponent(w.id)}`),w.id="",w.group=null,await Ie(e),m("群像已删除")}catch(s){m(k(s),!0)}}}))}var K={quickReplies:[],regexRules:[]};function ar(e){e.innerHTML=`
    <div class="bsx-two">
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>快捷回复</h3><span class="sub">${K.quickReplies.length} 条 · 填字或执行命令</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="quick-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / label / message / command / automation_id。command 为空时把 message 填进输入框；非空时按行执行：send / insert / regenerate / continue / swipe / toast / delay。automation_id 匹配世界书条目的 automationId 时，条目激活后自动执行。</p>
        <textarea class="bsx-json" id="bsx-quick-json" name="quick-json" aria-label="快捷回复 JSON" style="min-height:260px" data-role="quick-json" spellcheck="false">${v(JSON.stringify(K.quickReplies,null,2))}</textarea>
      </section>
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>正则规则</h3><span class="sub">${K.regexRules.length} 条 · 生成前后替换</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="regex-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / name / pattern / replacement / enabled / target / min_depth / max_depth / display_only / prompt_only / run_on_edit。target 可选 user_input / assistant / slash_command（旁白与斜杠命令消息）/ world_info / reasoning / both。depth 省略或为 0 时只改当前这条消息；填 3 表示连同最近三条历史一起改（只改送进 prompt 的副本，不动聊天文件）。display_only 设为 true 时后端完全不碰它，只在工作台渲染消息时执行——适合"把星号换成动作描写""把 OOC 隐藏起来"这类只想换个看法、不想改存档的规则。prompt_only 设为 true 时只在拼提示词时生效（世界书正文、送进 prompt 的历史/当前输入副本；target=world_info 时 atDepth 条目还会按 min_depth/max_depth 过滤条目深度），不改落盘正文与显示。run_on_edit 设为 true 时，用户编辑已保存消息并保存后会重新套用这条规则；默认 false（编辑保存不改写用户输入的内容）。</p>
        <textarea class="bsx-json" id="bsx-regex-json" name="regex-json" aria-label="正则规则 JSON" style="min-height:260px" data-role="regex-json" spellcheck="false">${v(JSON.stringify(K.regexRules,null,2))}</textarea>
      </section>
    </div>`}async function Xr(e){e.innerHTML='<div class="bsx-loading">读取快捷回复与正则…</div>';let[t,r]=await Promise.all([S("api/quick-replies"),S("api/regex-rules")]);K.quickReplies=t||[],K.regexRules=r||[],ar(e)}function Zr(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target.closest("[data-act]")?.dataset.act;if(r!=="quick-save"&&r!=="regex-save")return;let a=r==="quick-save";try{let n=we(e,`[data-role="${a?"quick":"regex"}-json"]`)||"[]",o=JSON.parse(n);if(!Array.isArray(o))throw new Error("必须是数组");await B(a?"api/quick-replies":"api/regex-rules",o),a?K.quickReplies=o:K.regexRules=o,ar(e),m("已保存")}catch(n){m(k(n),!0)}}))}var nt={data:null};function ea(e){let t=nt.data?.extensions||[],r=nt.data?.summary||{},a=t.length?t.map(n=>`
      <article class="bsx-ext ${n.enabled?"":"off"}">
        <header>
          <div><b>${v(n.label||n.id)}</b><br><code>${v(n.id)}</code> <span class="bsx-tag">${n.builtin?"内置":"外部"}</span></div>
          <button class="bsx-btn ${n.enabled?"":"primary"}" type="button" data-ext="${v(n.id)}" data-enabled="${n.enabled?"1":"0"}">${n.enabled?"停用":"启用"}</button>
        </header>
        <p>${v(n.description||"")}</p>
        <div class="meta">${(n.endpoints||[]).map(o=>`<span class="bsx-tag">${v(o)}</span>`).join("")}</div>
      </article>`).join(""):C("没有已注册扩展","扩展通过插件接入，当前环境还没有已注册的扩展。");e.innerHTML=`
    <div class="bsx-detail-head">
      <div><h3>扩展</h3><span class="sub">${v(String(r.enabled??""))} 启用 / ${v(String(r.total??t.length))} 总计 · 改动即时生效</span></div>
      <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="ext-reload">重新扫描 data/extensions</button></div>
    </div>
    <div class="bsx-ext-grid">${a}</div>`}async function ot(e){e.innerHTML='<div class="bsx-loading">读取扩展…</div>',nt.data=await S("api/extensions"),ea(e)}function ta(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target;if(r.closest("[data-act]")?.dataset.act==="ext-reload"){try{await q("api/extensions/reload",{}),await ot(e),m("扩展清单已重新扫描")}catch(i){m(k(i),!0)}return}let n=r.closest("[data-ext]");if(!n||!e.contains(n))return;let o=n.dataset.enabled==="1";try{await q(`api/extensions/${encodeURIComponent(n.dataset.ext||"")}`,{enabled:!o}),await ot(e),m(o?"扩展已停用":"扩展已启用")}catch(i){m(k(i),!0)}}))}var ra=e=>({characters:e.querySelector("#panel-characters"),worlds:e.querySelector("#panel-worlds"),scene:e.querySelector("#panel-scene"),lore:e.querySelector("#panel-lore"),groups:e.querySelector("#panel-groups"),actions:e.querySelector("#panel-actions"),extensions:e.querySelector("#panel-extensions")}),et={characters:tt,worlds:pe,scene:Qt,lore:zt,groups:Ie,actions:Xr,extensions:ot},aa={characters:Dr,worlds:Gr,scene:Yt,lore:()=>{},groups:Yr,actions:Zr,extensions:ta};function Wn(e,{tab:t="worlds",onTabChange:r}={}){if(!e)throw new Error("mountBackstage: root is required");ht();let a=ra(e);for(let[s,l]of Object.entries(a)){if(!l)throw new Error(`mountBackstage: missing panel-${s}`);aa[s](l)}let n={tab:a[t]?t:"worlds"};function o(s){let l=a[s]?s:"worlds";n.tab=l;let p=a[l];if(!p)return l;e.querySelectorAll("[data-tab]").forEach(L=>{L.classList.toggle("active",L.dataset.tab===l)}),Object.entries(a).forEach(([L,$])=>{$&&($.hidden=L!==l)});let d=e.querySelector(`[data-tab="${l}"] span`)?.textContent?.trim()||e.querySelector(`[data-tab="${l}"]`)?.textContent?.trim()||"",y=e.querySelector("#crumb");return y&&(y.textContent=d),r?.(l),Promise.resolve(et[l](p)).catch(L=>{p.innerHTML=le(L),m(k(L),!0)}),l}e.querySelectorAll("[data-tab]").forEach(s=>{s.addEventListener("click",()=>o(s.dataset.tab||""))});let i=e.querySelector("#bsWorldScope");return bt().then(s=>{i&&xt(i,s)}).catch(s=>console.warn("世界列表读取失败，作用域选择器未渲染",s)),window.addEventListener(qe,()=>{let s=a[n.tab];s&&Promise.resolve(et[n.tab](s)).catch(l=>{s.innerHTML=le(l),m(k(l),!0)})}),S("api/server").then(s=>{let l=e.querySelector("#serverModel"),p=e.querySelector("#serverData");l&&(l.textContent=s.model||"—"),p&&(p.textContent=s.data_dir||"—")}).catch(s=>console.warn("后台 server 信息读取失败",s)),S("api/settings").then(s=>{let l=e.querySelector("#adminProviderName"),p=e.querySelector("#tokenizerName");l&&(l.textContent=Ae(s.provider,s.api_base)),p&&(p.textContent=s.services?.embedding_model||"hash")}).catch(s=>console.warn("后台 settings 信息读取失败",s)),o(n.tab),{setTab:o,getTab:()=>n.tab,reload:()=>{let s=a[n.tab];return s?et[n.tab](s):Promise.resolve()}}}export{Wn as mountBackstage};
