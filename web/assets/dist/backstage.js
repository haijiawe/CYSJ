var te={agentContext:"dimworld:agent-context",agentDraftsChanged:"dimworld:agent-drafts-changed",agentRoleChanged:"dimworld:agent-role-changed",characterAvatarChanged:"dimworld:character-avatar-changed",characterAssetsChanged:"dimworld:character-assets-changed",chatLoaded:"dimworld:chat-loaded",closeCreator:"dimworld:close-creator",composerModeChanged:"dimworld:composer-mode-changed",creatorClosed:"dimworld:creator-closed",creatorOpened:"dimworld:creator-opened",expressionStyleChanged:"dimworld:expression-style-changed",groupSession:"dimworld:group-session",openAgent:"dimworld:open-agent",openCreator:"dimworld:open-creator",sceneChanged:"dimworld:scene-changed",sceneChatsChanged:"dimworld:scene-chats-changed",switchScene:"dimworld:switch-scene",themechange:"dimworld:themechange",toggleBrowser:"dimworld:toggle-browser",usageRefresh:"dimworld:usage-refresh",worldInfoActivated:"dimworld:world-info-activated"};function _(e){return String(e??"").replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;").replace(/'/g,"&#39;")}function ie(e){return _(e).replace(/`/g,"&#96;")}var re=null,N=null,Ie=null;function Gt(){if(re)return re;let e=document.createElement("div");return e.className="modal-backdrop",e.id="dialogOverlay",e.hidden=!0,e.innerHTML=`
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="dialogTitle" tabindex="-1">
      <div class="modal-head"><h3 id="dialogTitle"></h3></div>
      <div class="modal-body" id="dialogBody"></div>
      <div class="modal-foot">
        <button class="ghost-btn" id="dialogCancel" type="button">取消</button>
        <button class="send-btn" id="dialogConfirm" type="button">确认</button>
      </div>
    </div>`,document.body.append(e),e.addEventListener("click",t=>{t.target===e&&N?.finish(!1)}),e.querySelector("#dialogCancel")?.addEventListener("click",()=>N?.finish(!1)),e.querySelector("#dialogConfirm")?.addEventListener("click",()=>N?.finish(!0)),window.addEventListener("keydown",t=>{if(!(!N||!re||re.hidden)){if(t.key==="Escape"){t.preventDefault(),t.stopPropagation(),N.finish(!1);return}if(t.key==="Tab"){let r=re.querySelector(".modal");if(!r)return;let n=[...r.querySelectorAll("input, textarea, button:not([disabled])")].filter(o=>o.getClientRects().length>0);if(!n.length)return;t.preventDefault();let a=n.indexOf(document.activeElement),i=t.shiftKey?a<=0?n.length-1:a-1:a<0||a===n.length-1?0:a+1;n[i].focus();return}if(t.key==="Enter"&&N.kind==="text"&&N.input){if(N.input instanceof HTMLTextAreaElement&&!t.ctrlKey&&!t.metaKey)return;t.preventDefault(),t.stopPropagation(),N.finish(!0)}}},!0),re=e,e}function it(e,t,r,n,a,i,o){let l=Gt(),s=l.querySelector("#dialogTitle"),u=l.querySelector("#dialogBody"),m=l.querySelector("#dialogCancel"),E=l.querySelector("#dialogConfirm");if(!s||!u||!m||!E){o(!1);return}Ie=document.activeElement instanceof HTMLElement?document.activeElement:null,s.textContent=t,u.innerHTML=r,m.textContent="取消",E.textContent=n,E.classList.toggle("danger",a),l.hidden=!1;let T={kind:e,input:u.querySelector("#dialogText")||void 0,finish:b=>{if(N!==T)return;N=null,b&&i(l),l.hidden=!0;let f=Ie;Ie=null,f&&f.isConnected&&!f.closest("[inert]")&&f.focus({preventScroll:!0}),o(b)}};N=T;let $=T.input||E;setTimeout(()=>{N===T&&($.focus(),T.input instanceof HTMLInputElement&&T.input.select())},30)}function z(e,t={}){return new Promise(r=>{it("confirm",t.title||"请确认",`<p class="dialog-message">${_(e)}</p>`,t.confirmLabel||"确认",t.danger!==!1,()=>{},n=>r(n))})}function be(e){return new Promise(t=>{let r=null,n=e.multiline?`<textarea id="dialogText" rows="4" placeholder="${ie(e.placeholder||"")}">${_(e.defaultValue||"")}</textarea>`:`<input id="dialogText" type="text" value="${ie(e.defaultValue||"")}" placeholder="${ie(e.placeholder||"")}">`,a=`${e.message?`<p class="dialog-message">${_(e.message)}</p>`:""}<div class="field"><div class="field-head"><span class="field-label">${_(e.title)}</span></div>${n}</div>`;it("text",e.title,a,e.confirmLabel||"确认",!1,i=>{r=(i.querySelector("#dialogText")?.value||"").trim()},i=>t(i?r:null))})}var Qt=(()=>{let e=location.pathname.replace(/\/[^/]*$/,"");return e==="/"?"":e.replace(/\/$/,"")})();function y(e){if(e instanceof Error)return e.message;if(typeof e=="string")return e;try{return JSON.stringify(e)}catch{return String(e)}}function j(e){return`${Qt}/${e}`.replace(/\/{2,}/g,"/")}var fe="dimworld_token";(()=>{try{let e=new URL(location.href),t=e.searchParams.get("token");if(!t||!t.trim())return;localStorage.setItem(fe,t.trim()),e.searchParams.delete("token"),history.replaceState(null,"",`${e.pathname}${e.search}${e.hash}`)}catch{}})();function oe(){try{return localStorage.getItem(fe)||""}catch{return""}}function A(e={}){let t=oe();if(!t)return e;let r=new Headers(e.headers||{});return r.set("x-dimworld-token",t),{...e,headers:r}}function Yt(){try{localStorage.removeItem(fe)}catch{}}async function Ne(){let e=await be({title:"访问令牌",message:"这个服务开启了访问令牌校验。请输入访问令牌（启动参数 --token 或环境变量 DIMWORLD_TOKEN）：",placeholder:"访问令牌",confirmLabel:"保存"});if(!e)return!1;try{localStorage.setItem(fe,e)}catch{}return!0}function G(e){let t=j(e),r=oe();if(!r)return t;let n=t.includes("?")?"&":"?";return`${t}${n}token=${encodeURIComponent(r)}`}async function xe(e,t=""){let r=/^https?:\/\//i.test(e)?e:j(e),n=new URL(r,location.href).origin===location.origin,a=n?A():{},i=await fetch(r,a);if(i.status===401&&n){if(!oe()&&!await Ne())throw new Error("需要访问令牌");i=await fetch(r,A())}if(!i.ok){let u=`${i.status} ${i.statusText}`;try{let m=await i.json();typeof m.error=="string"&&m.error&&(u=m.error)}catch{}throw new Error(u)}let o=await i.blob(),l=URL.createObjectURL(o),s=document.createElement("a");s.href=l,s.download=t||"",s.rel="noopener",document.body.append(s),s.click(),s.remove(),setTimeout(()=>URL.revokeObjectURL(l),6e4)}typeof document<"u"&&document.addEventListener("click",e=>{let t=e.target;if(!(t instanceof Element))return;let r=t.closest("a[href]");if(!r||r.target==="_blank"||r.hasAttribute("data-no-fetch"))return;let n;try{n=new URL(r.href,location.href)}catch{return}n.origin===location.origin&&/\/(export|download)(\/|$)/.test(n.pathname)&&(e.preventDefault(),xe(n.href,r.getAttribute("download")||"").catch(a=>c(`下载失败：${y(a)}`,!0)))},!0);async function Xt(e,t={}){let r=await fetch(j(e),A(t));return r.status!==401||!oe()&&!await Ne()||(r=await fetch(j(e),A(t)),r.status!==401)||(Yt(),!await Ne())?r:fetch(j(e),A(t))}async function st(e,t={}){let r=await Xt(e,t);if(!r.ok){let n=`${r.status} ${r.statusText}`;try{let a=await r.json();typeof a.error=="string"&&a.error&&(n=a.error)}catch{}throw new Error(n)}return{data:await r.json(),response:r}}async function v(e,t={}){return(await st(e,t)).data}function lt(e,t,r){let n=new Headers(r.headers||{});return n.has("content-type")||n.set("content-type","application/json"),{...r,method:e,headers:n,body:JSON.stringify(t??{})}}function q(e,t=void 0,r={}){return v(e,lt("POST",t,r))}function B(e,t=void 0,r={}){return v(e,lt("PUT",t,r))}document.addEventListener("error",e=>{let t=e.target;if(!(t instanceof HTMLImageElement)||!t.classList.contains("avatar")&&!t.classList.contains("msg-avatar"))return;t.hidden=!0;let r=t.nextElementSibling;r instanceof HTMLElement&&r.classList.contains("avatar-fallback")&&(r.hidden=!1)},!0);function W(e){return Array.from(String(e||"?").trim())[0]||"?"}var ge={openai:"OpenAI",deepseek:"DeepSeek",moonshot:"Moonshot",openrouter:"OpenRouter",mistralai:"Mistral",groq:"Groq",xai:"xAI",fireworks:"Fireworks",siliconflow:"SiliconFlow",custom:"自定义 / 本地",claude:"Anthropic Claude",makersuite:"Google Gemini","text-generation-webui":"Text Generation WebUI",koboldai:"KoboldAI"};function je(e,t=""){let r=String(e||"").trim().toLowerCase(),n=String(t||"").trim();return r==="custom"||r==="openai"&&n&&!/^https:\/\/api\.openai\.com(?:\/|$)/i.test(n)?ge.custom:ge[r]||String(e||"")||ge.custom}var ot=0;function c(e,t=!1){let r=document.getElementById("toast");r&&(r.textContent=e,r.classList.toggle("error",t),r.hidden=!1,clearTimeout(ot),ot=setTimeout(()=>{r.hidden=!0},t?4200:2400))}var Ae=_,pt="cysj.admin.world",ze="admin-scope-change",F={world:Zt()};function Zt(){try{return localStorage.getItem(pt)||""}catch{return""}}function R(){return F.world}function dt(e){F.world=e||"";try{localStorage.setItem(pt,F.world)}catch{}window.dispatchEvent(new CustomEvent(ze))}function Q(e){return!F.world||(e||"")===F.world}var we=[];async function ut(){if(we.length)return we;let e=await v("api/worlds");return we=(Array.isArray(e)?e:[]).map(t=>String(t.name||"")).filter(Boolean),we}var Oe={},ct=!1;async function mt(){if(ct)return;ct=!0;let[e,t]=await Promise.all([v("api/actors").catch(()=>[]),v("api/groups").catch(()=>[])]);for(let r of Array.isArray(e)?e:[])r?.id&&(Oe[`character:${r.id}`]=r.world_id||"");for(let r of Array.isArray(t)?t:[])r?.id&&(Oe[`group:${r.id}`]=r.world_id||"")}function bt(e,t){return Oe[`${e}:${t}`]||""}function er(e,t){return`<div class="bsx-world-head"><span>${Ae(e||"未归属世界")}</span><em>${t}</em></div>`}function se(e,t,r){let n=e.filter(i=>Q(t(i)));if(!n.length)return"";if(F.world)return n.map(r).join("");let a=new Map;for(let i of n){let o=t(i)||"未归属世界",l=a.get(o);l?l.push(i):a.set(o,[i])}return[...a.entries()].sort((i,o)=>o[1].length-i[1].length||i[0].localeCompare(o[0],"zh")).map(([i,o])=>er(i,o.length)+o.map(r).join("")).join("")}function gt(e,t){let r=['<option value="">全部世界</option>'].concat(t.map(a=>`<option value="${Ae(a)}">${Ae(a)}</option>`)).join("");e.innerHTML=`
    <label class="bs-scope-field">
      <span>当前世界</span>
      <select id="bsWorldScopeSelect" aria-label="选择后台作用域世界">${r}</select>
    </label>`;let n=e.querySelector("#bsWorldScopeSelect");n&&(t.includes(F.world)?n.value=F.world:F.world&&dt(""),n.addEventListener("change",()=>dt(n.value)))}var O=_,tr=`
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

`;function ft(){if(document.getElementById("backstageRuntimeStyle"))return;let e=document.createElement("style");e.id="backstageRuntimeStyle",e.textContent=tr,document.head.append(e)}async function P(e,t,r){let n={},a={method:e,headers:n};r!==void 0&&(n["content-type"]="application/json",a.body=JSON.stringify(r));let i=await fetch(j(t),A(a));if(!i.ok){let o=`${i.status} ${i.statusText}`;try{o=(await i.json()).error||o}catch{}throw new Error(o)}return i.status===204?null:i.json()}function J({kicker:e,title:t,count:r,rows:n,detail:a}){return`
    <div class="bsx">
      <aside class="bsx-list">
        <div class="bsx-head">
          <div><div class="eyebrow">${O(e)}</div><h2>${O(t)}</h2></div>
          <div class="bsx-count">${O(r)}</div>
        </div>
        <div class="bsx-rows">${n}</div>
      </aside>
      <section class="bsx-detail">${a}</section>
    </div>`}function w(e,t,r,{textarea:n=!1,rows:a=3,type:i="text",placeholder:o=""}={}){let l=O(r??""),s=`bsx-${t}`;return n?`<div class="bsx-field"><label for="${s}">${O(e)}</label><textarea id="${s}" name="${O(t)}" rows="${a}">${l}</textarea></div>`:`<div class="bsx-field"><label for="${s}">${O(e)}</label><input id="${s}" name="${O(t)}" type="${O(i)}" value="${l}" placeholder="${O(o)}" autocomplete="off" /></div>`}function he(e){let t=Number(e);return!Number.isFinite(t)||t<=0?"—":new Date(t).toLocaleString("zh-CN",{hour12:!1})}function Be(){return new Promise(e=>{let t=document.createElement("input");t.type="file",t.accept="application/json,.json",t.hidden=!0,t.addEventListener("change",()=>{let r=t.files?.[0]||null;t.remove(),e(r)}),t.addEventListener("cancel",()=>{t.remove(),e(null)}),document.body.appendChild(t),t.click()})}async function We(e){let t=await e.text();try{return JSON.parse(t)}catch(r){throw new Error(`JSON 解析失败：${y(r)}`)}}function Fe(e,t){return`${String(e||"").trim().replace(/[\\/:*?"<>|]+/g,"-").slice(0,80)||t}.json`}function ye(e,t){let r=e.querySelector(t);return r instanceof HTMLInputElement||r instanceof HTMLTextAreaElement||r instanceof HTMLSelectElement?r.value:""}function C(e,t=""){return`<div class="bsx-empty"><b>${O(e)}</b>${t?`<span>${O(t)}</span>`:""}</div>`}function le(e){return`<div class="bsx-error">读取失败：${O(y(e))}</div>`}function ve(e){let t=G(`api/characters/${encodeURIComponent(e)}/avatar`);return`${t}${t.includes("?")?"&":"?"}v=${Date.now()}`}function Pe(e){return String(e||"").split(/\r?\n/).map(t=>t.trim()).filter(Boolean)}function ke(e,t){let r=String(e||"").trim();if(!r)return t;try{return JSON.parse(r)}catch(n){throw new Error(`JSON 格式错误：${y(n)}`)}}var qe=["alloy","echo","fable","onyx","nova","shimmer"];function xt(e){let t=e&&!qe.includes(e)?[e,...qe]:qe;return['<option value="">跟随全局</option>'].concat(t.map(r=>`<option value="${r}"${r===e?" selected":""}>${r}</option>`)).join("")}async function $e(e,t=1024){if(!e||!/^image\//.test(e.type))throw new Error("请选择图片文件");let r=URL.createObjectURL(e);try{let n=await new Promise((s,u)=>{let m=new Image;m.onload=()=>s(m),m.onerror=()=>u(new Error("图片读取失败")),m.src=r}),a=Math.min(1,t/Math.max(n.naturalWidth,n.naturalHeight)),i=document.createElement("canvas");i.width=Math.max(1,Math.round(n.naturalWidth*a)),i.height=Math.max(1,Math.round(n.naturalHeight*a));let o=i.getContext("2d");if(!o)throw new Error("浏览器无法处理图片");o.drawImage(n,0,0,i.width,i.height);let l=await new Promise(s=>i.toBlob(s,"image/png"));if(!l)throw new Error("图片转 PNG 失败");return l}finally{URL.revokeObjectURL(r)}}var H=_,ne={scopes:null,groupIds:null},wt=new Map;function rr(e){let t=wt.get(e);return t||(t={scopeKey:"",status:"",records:[],record:null,isNew:!1,graph:null,showGraph:!1,loadedFor:""},wt.set(e,t)),t}function nr(e){return e.characterId?`character:${e.characterId}`:e.worldId?`world:${e.worldId}`:`group:${e.groupId||""}`}function ar(e,t){return e?t.characterId?String(e.character_id||"")===t.characterId:t.worldId?e.type==="world"&&String(e.world_id||"")===t.worldId:t.groupId?e.type==="group"&&String(e.group_id||"")===t.groupId:!1:!1}async function kt(e=!1){if(ne.scopes&&!e)return;let[t,r]=await Promise.all([v("api/memory/overview?all=true"),v("api/groups").catch(()=>null)]);ne.scopes=t.scopes||[],ne.groupIds=r?new Set(r.map(n=>n.id)):null}function Y(e){let t={character:0,chat:1,group_member:2,group:0,world:0};return(ne.scopes||[]).filter(r=>!(!ar(r.scope,e)||r.scope.type==="group_member"&&ne.groupIds&&r.scope.group_id&&!ne.groupIds.has(String(r.scope.group_id)))).sort((r,n)=>(t[r.scope.type]??9)-(t[n.scope.type]??9))}function $t(e,t){let r=new URLSearchParams;r.set("scope_type",e.type);for(let n of["character_id","chat_id","group_id","world_id"]){let a=e[n];typeof a=="string"&&a&&r.set(n,a)}return t&&r.set("status",t),r.toString()}function ir(e){return{active:"有效",superseded:"已被取代",archived:"已归档"}[e||""]||e||"有效"}function ht(e){if(!e)return"";let t=new Date(Number(e));if(Number.isNaN(t.getTime()))return"";let r=n=>String(n).padStart(2,"0");return`${t.getFullYear()}-${r(t.getMonth()+1)}-${r(t.getDate())}T${r(t.getHours())}:${r(t.getMinutes())}`}function yt(e){let t=String(e||"").trim();if(!t)return null;let r=Date.parse(t);return Number.isFinite(r)?r:null}function St(e,t){return t.find(r=>JSON.stringify(r.scope)===e.scopeKey)||null}function vt(e,t){let r=e.scope,n=` ${e.count??0}`;if(r.type==="character")return`个人${n}`;if(r.type==="group")return`群共享${n}`;if(r.type==="world")return`世界共享${n}`;if(r.type==="chat")return`会话${t&&e.label?` · ${e.label}`:""}${n}`;if(r.type==="group_member"){let a=String(e.label||"群像"),i=a.indexOf("@");return`${i>=0?a.slice(i+1).trim():a}${n}`}return`${e.label||r.type}${n}`}function or(e){return{relationship:"#b85c5c",task:"#b08948",item:"#5c8b6a",event:"#6b6f9e",state:"#7b6a9e",entity:"#8a7a66",character:"#3d3a34"}[e]||"#7d776d"}function sr(e){let t=e.nodes||[];if(t.length<=1)return'<div class="bsx-note">这个作用域还没有足够的记忆画图。</div>';let r=760,n=420,a=r/2,i=n/2,o=t.filter(b=>b.kind!=="character"&&b.kind!=="entity"),l=t.filter(b=>b.kind==="entity"),s=new Map;o.forEach((b,f)=>{let M=Math.PI*2*f/Math.max(1,o.length)-Math.PI/2;s.set(b.id,{x:a+Math.cos(M)*135,y:i+Math.sin(M)*135})});let u=new Map;l.forEach((b,f)=>{let M=Math.PI*2*f/Math.max(1,l.length)-Math.PI/2+.18;u.set(b.id,{x:a+Math.cos(M)*235,y:i+Math.sin(M)*235})});let m=b=>b==="root"?{x:a,y:i}:s.get(b)||u.get(b)||{x:a,y:i},E=(e.edges||[]).map(b=>{let f=m(b.source),M=m(b.target),V=b.kind==="subject";return`<g><line x1="${f.x}" y1="${f.y}" x2="${M.x}" y2="${M.y}" stroke="${V?"rgba(61,58,52,.22)":"rgba(61,58,52,.42)"}" stroke-width="${V?1:1.6}"><title>${H(b.label)}</title></line></g>`}).join(""),T=t.map(b=>{let f=m(b.id),M=b.id==="root",V=M?34:b.kind==="entity"?20:23,K=or(b.kind),D=H(b.label.length>12?`${b.label.slice(0,12)}…`:b.label);return`<g class="bsx-graph-node"${b.record_id?` data-mem-graph-record="${H(b.record_id)}"`:""} transform="translate(${f.x} ${f.y})" style="cursor:${b.record_id?"pointer":"default"}">
      <circle r="${V}" fill="${K}" opacity="${M?.95:.82}" stroke="rgba(255,255,255,.7)" stroke-width="2"><title>${H(b.detail||b.label)}</title></circle>
      <text y="${V+15}" text-anchor="middle" font-size="${M?13:11}" fill="#3d3a34">${D}</text>
    </g>`}).join("");return`<div class="bsx-note" style="display:flex;justify-content:space-between;gap:10px;align-items:center"><span>${["relationship","task","item","event","state","fact"].map(b=>`${{relationship:"关系",task:"任务",item:"物品",event:"事件",state:"状态",fact:"事实"}[b]} ${e.counts[b]||0}`).join(" · ")}</span><span class="dim">点节点跳到对应记忆</span></div>
    <div style="overflow:auto;border:1px solid var(--line);border-radius:14px;background:rgba(255,255,255,.35);margin-bottom:12px">
      <svg viewBox="0 0 ${r} ${n}" style="width:100%;min-width:560px;display:block">${E}${T}</svg>
    </div>`}function lr(e,t,r){let n=["fact","event","relationship","promise","preference","secret","world_state","summary"],a=[["active","有效"],["superseded","已被取代"],["archived","已归档"]],i=(e.audit||[]).slice(-6).reverse();return`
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
        <div class="bsx-field"><label for="bsx-memory-kind">类型</label><select id="bsx-memory-kind" name="kind">${n.map(o=>`<option value="${o}" ${e.kind===o?"selected":""}>${o}</option>`).join("")}</select></div>
        <div class="bsx-field"><label for="bsx-memory-status">状态</label><select id="bsx-memory-status" name="status">${a.map(([o,l])=>`<option value="${o}" ${(e.status||"active")===o?"selected":""}>${l}</option>`).join("")}</select></div>
        ${w("主体","subject",e.subject||"")}
        ${w("重要度 0-100","importance",e.importance??50,{type:"number"})}
        ${w("可信度 0-1","confidence",e.confidence??.8,{type:"number"})}
        ${w("生效开始","valid_from_ms",ht(e.valid_from_ms),{type:"datetime-local"})}
        ${w("生效结束","valid_to_ms",ht(e.valid_to_ms),{type:"datetime-local"})}
        <div class="bsx-field"><label for="bsx-memory-visibility">可见性</label><select id="bsx-memory-visibility" name="visibility">${[["shared","shared · 作用域内公开"],["private","private · 指定角色"],["faction","faction · 指定阵营/角色"],["character_only","character_only · 仅所属角色"]].map(([o,l])=>`<option value="${o}" ${(e.visibility||"shared")===o?"selected":""}>${l}</option>`).join("")}</select></div>
        ${w("可见角色/阵营（逗号分隔）","visible_to",(e.visible_to||[]).join(", "),{placeholder:"lyra, night-watch"})}
      </div>
      ${w("正文","text",e.text||"",{textarea:!0,rows:5})}
      ${w("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      ${w("覆盖的旧记忆 id（逗号分隔）","supersedes",(e.supersedes||[]).join(", "))}
      ${w("来源 source（JSON，可修正）","source",JSON.stringify(e.source||{},null,2),{textarea:!0,rows:4})}
      <p class="bsx-note">所属作用域 ${H(r?`${r.type}${r.group_id?` · 群 ${r.group_id}`:""}`:"—")}。有效期留空表示永久有效；归档记录保留审计但不再召回。</p>
      <p class="bsx-note">现实时钟 created_at ${H(he(e.created_at_ms))} · updated_at ${H(he(e.updated_at_ms))}。</p>
      ${i.length?`<div class="bsx-note"><b>最近审计</b>${i.map(o=>`<div>${H(o.action)} · ${H(o.actor||"system")} · ${H(he(o.at_ms))}${o.note?` · ${H(o.note)}`:""}</div>`).join("")}</div>`:""}
    </form>`}function Et(e,t){if(e.scopeKey&&t.some(n=>JSON.stringify(n.scope)===e.scopeKey))return;let r=t.find(n=>Number(n.count||0)>0)||t[0];e.scopeKey=r?JSON.stringify(r.scope):"",e.record=null,e.isNew=!1,e.graph=null,e.showGraph=!1}function X(e,t,r,n){if(!n.length){e.innerHTML=C(t.characterId?"这个角色还没有记忆作用域":t.worldId?"这本世界书还没有世界记忆作用域":"这个群像还没有群记忆","先在舞台里聊几句，长期记忆会按作用域沉淀在这里。");return}let a=St(r,n),i=a?.scope||null,o=n.length===1,l=o?"":`
    <div class="bsx-chips" role="tablist" aria-label="记忆作用域">
      ${n.map($=>`
        <button class="bsx-chip ${JSON.stringify($.scope)===r.scopeKey?"active":""}" type="button" role="tab" aria-selected="${JSON.stringify($.scope)===r.scopeKey?"true":"false"}" data-mem-scope="${H(JSON.stringify($.scope))}">${H(vt($,o))}</button>`).join("")}
    </div>`,s=r.records||[],u=[["","全部状态"],["active","有效"],["superseded","已被取代"],["archived","已归档"]],m=s.length?s.map($=>`
      <button class="bsx-card ${r.record?.id===$.id?"active":""}" type="button" data-mem-record="${H($.id)}" style="text-align:left;width:100%;cursor:pointer">
        <header><b>${H($.kind||"fact")}</b><span>${H(String($.importance??0))} 重要度 · ${H(ir($.status))}</span></header>
        <p>${H($.text||"")}</p>
        <div class="meta">${($.tags||[]).map(b=>`<span class="bsx-tag">${H(b)}</span>`).join("")}${$.audit?.length?`<span class="bsx-tag">审计 ${$.audit.length}</span>`:""}</div>
      </button>`).join(""):C("这个作用域还没有记忆","聊过几句后，长期记忆会沉淀在这里，可检查、编辑或删除。"),E=r.record?lr(r.record,r.isNew,i):'<p class="bsx-note">选择一条记忆进行编辑，或新增一条。</p>',T=t.characterId?`记忆${t.title?` · ${t.title}`:""}`:t.worldId?`世界记忆${t.title?` · ${t.title}`:""}`:`群记忆${t.title?` · ${t.title}`:""}`;e.innerHTML=`
    <div class="bsx-detail-head">
      <div><h3>${H(T)}</h3><span class="sub">${H(a?`${o?a.label||a.scope.type:vt(a,!1).replace(/\s\d+$/,"")}`:"记忆")} · 按作用域隔离 · 有有效期 · 归档不物理删除</span></div>
      <div class="bsx-actions">
        <select class="bsx-select" data-mem-status aria-label="按状态筛选">${u.map(([$,b])=>`<option value="${$}" ${r.status===$?"selected":""}>${b}</option>`).join("")}</select>
        <button class="bsx-btn" type="button" data-act="mem-graph">${r.showGraph?"收起图谱":"看图谱"}</button>
        <button class="bsx-btn primary" type="button" data-act="mem-new">新增记忆</button>
      </div>
    </div>
    ${l}
    ${r.showGraph&&r.graph?sr(r.graph):""}
    <div class="bsx-cards">${m}</div>
    ${E}`}async function de(e,t,r){await kt(!0);let n=Y(t);Et(r,n),await Mt(r,n),X(e,t,r,n)}async function Mt(e,t){let r=St(e,t);if(!r){e.records=[],e.loadedFor="";return}let n=await v(`api/memory?${$t(r.scope,e.status)}`);e.records=n.records||[],e.loadedFor=`${e.scopeKey}|${e.status}`}function dr(e,t,r){if(e.dataset.memBound)return;e.dataset.memBound="1";let n=()=>{try{return r.scopeKey?JSON.parse(r.scopeKey):null}catch{return null}};e.addEventListener("click",async a=>{let i=a.target,o=i.closest("[data-mem-scope]");if(o&&e.contains(o)){try{r.scopeKey=o.dataset.memScope||"",r.record=null,r.isNew=!1,r.graph=null,r.showGraph=!1,r.loadedFor="",await de(e,t,r)}catch(m){c(y(m),!0)}return}let l=i.closest("[data-mem-record]");if(l&&e.contains(l)){r.record=r.records.find(m=>m.id===l.dataset.memRecord)||null,r.isNew=!1,X(e,t,r,Y(t));return}let s=i.closest("[data-mem-graph-record]");if(s&&e.contains(s)){r.record=r.records.find(m=>m.id===s.dataset.memGraphRecord)||null,r.isNew=!1,r.record&&X(e,t,r,Y(t));return}let u=i.closest("[data-act]")?.dataset.act;if(u==="mem-graph"){if(r.showGraph){r.showGraph=!1,X(e,t,r,Y(t));return}let m=n();if(!m)return;try{r.graph=await v(`api/memory/graph?${$t(m,r.status)}`),r.showGraph=!0,X(e,t,r,Y(t))}catch(E){c(`读取记忆图谱失败：${y(E)}`,!0)}}if(u==="mem-new"){let m=n();if(!m)return;r.record={id:"",scope:m,kind:"fact",text:"",importance:50,confidence:.8,visibility:"shared",visible_to:[],tags:[]},r.isNew=!0,X(e,t,r,Y(t))}if(u==="mem-archive"&&r.record?.id){let m=r.record.status!=="archived";try{let E=await q("api/memory/archive",{scope:n(),id:r.record.id,archived:m,reason:m?"后台手动归档":"后台手动恢复"});r.record=E.record||E,await de(e,t,r),c(m?"记忆已归档，不再参与召回":"记忆已恢复")}catch(E){c(y(E),!0)}}if(u==="mem-purge"&&r.record?.id){if(!await z("隐私删除会物理移除这条记忆，并清掉同作用域覆盖链里的 id，不能撤销。继续？",{title:"隐私删除",confirmLabel:"永久删除"}))return;try{await q("api/memory/purge",{scope:n(),id:r.record.id,reason:"后台隐私删除"}),r.record=null,await de(e,t,r),c("记忆已隐私删除")}catch(m){c(y(m),!0)}}}),e.addEventListener("change",async a=>{let i=a.target;if(i.matches("[data-mem-status]")){r.status=String(i.value||""),r.record=null,r.graph=null,r.showGraph=!1,r.loadedFor="";try{await de(e,t,r)}catch(o){c(y(o),!0)}}}),e.addEventListener("submit",async a=>{let i=a.target;if(i.dataset.form!=="memory")return;a.preventDefault();let o=new FormData(i),l;try{let b=JSON.parse(String(o.get("source")||"{}"));if(!b||typeof b!="object"||Array.isArray(b)){c("来源 source 必须是 JSON 对象",!0);return}l=b}catch(b){c(`来源 source 不是合法 JSON：${y(b)}`,!0);return}let s=Number(o.get("confidence")??.8),u=Number(o.get("importance")??50),m=yt(o.get("valid_from_ms")),E=yt(o.get("valid_to_ms"));if(m!==null&&E!==null&&E<=m){c("生效结束必须晚于生效开始",!0);return}let T=n(),$={...r.record,id:r.record?.id||"",scope:T||void 0,kind:String(o.get("kind")||"fact"),status:String(o.get("status")||"active"),subject:String(o.get("subject")||"").trim()||null,text:String(o.get("text")||"").trim(),importance:Math.max(0,Math.min(100,Number.isFinite(u)?u:50)),confidence:Math.max(0,Math.min(1,Number.isFinite(s)?s:.8)),visibility:String(o.get("visibility")||"shared"),visible_to:String(o.get("visible_to")||"").split(",").map(b=>b.trim()).filter(Boolean),tags:String(o.get("tags")||"").split(",").map(b=>b.trim()).filter(Boolean),supersedes:String(o.get("supersedes")||"").split(",").map(b=>b.trim()).filter(Boolean),valid_from_ms:m,valid_to_ms:E,source:l};try{let b=$.id?await B(`api/memory/${encodeURIComponent($.id)}`,$):await q("api/memory",$);r.record=b.record||b,r.isNew=!1,await de(e,t,r),c("记忆已保存")}catch(b){c(y(b),!0)}})}async function Se(e,t){let r=rr(nr(t));e.innerHTML='<div class="bsx-loading">读取记忆…</div>';try{await kt();let n=Y(t);Et(r,n),r.scopeKey&&r.loadedFor!==`${r.scopeKey}|${r.status}`&&await Mt(r,n),X(e,t,r,n)}catch(n){e.innerHTML=le(n)}dr(e,t,r)}var Ee=[{key:"",label:"全部"},{key:"item",label:"物品"},{key:"faction",label:"势力"},{key:"nation",label:"国家"},{key:"location",label:"地点"},{key:"event",label:"历史事件"},{key:"rule",label:"规则体系"},{key:"race",label:"种族生物"},{key:"profession",label:"职业技能"},{key:"relation",label:"关系"},{key:"other",label:"其他"}];function Tt(e){return Ee.find(t=>t.key===(e||""))?.label||"未分类"}var L=_;function Ue(e){return Tt(e)}var d={worlds:[],books:new Map,profiles:new Map,kind:"",search:"",selection:null,draft:null,draftIsNew:!1,view:"entries",loading:!1};function Ke(e){return JSON.parse(JSON.stringify(e||{}))}function Me(e,t){return`${e}\0${t}`}function cr(e,t){return{uid:e,key:[],keysecondary:[],comment:"新设定",content:"",constant:!1,disable:!1,selective:!0,selectiveLogic:0,addMemo:!1,order:100,position:0,depth:4,role:0,probability:100,useProbability:!0,excludeRecursion:!1,preventRecursion:!1,delayUntilRecursion:0,matchPersonaDescription:!1,matchCharacterDescription:!1,matchCharacterPersonality:!1,matchCharacterDepthPrompt:!1,matchScenario:!1,matchCreatorNotes:!1,ignoreBudget:!1,sticky:0,cooldown:0,delay:0,outletName:"",extensions:{},kind:t||"item",tags:[],relations:[]}}function Te(e){return Array.isArray(e)?e.map(String).map(t=>t.trim()).filter(Boolean):String(e??"").split(/[,，、\n]/).map(t=>t.trim()).filter(Boolean)}function Ge(e){let t=d.books.get(e)||{};return Object.entries(t).map(([r,n])=>({key:r,entry:n}))}function Ht(){let e=[];for(let t of d.worlds)for(let r of Ge(t))e.push({world:t,...r});return e}function Qe(){let e=R(),t=d.search.trim().toLowerCase();return Ht().filter(r=>e&&r.world!==e||d.kind&&(r.entry.kind||"")!==d.kind?!1:t?[r.entry.comment,r.entry.content,...r.entry.tags||[],...r.entry.key||[],Ue(r.entry.kind)].join(" ").toLowerCase().includes(t):!0)}function De(e){let t=-1;for(let{key:r,entry:n}of Ge(e)){let a=Number(n.uid??r);Number.isFinite(a)&&a>t&&(t=a)}return t+1}async function pr(e){d.loading=!0,e.innerHTML='<div class="bsx-loading">读取世界设定…</div>';try{let t=await v("api/worlds");d.worlds=(Array.isArray(t)?t:[]).map(i=>i.name).filter(Boolean);let r=R(),n=r?d.worlds.filter(i=>i===r):d.worlds,a=await Promise.all(n.map(async i=>{let o=await v(`api/worlds/${encodeURIComponent(i)}`),{entries:l,...s}=o||{};return[i,l||{},s]}));if(d.books=new Map(a.map(([i,o])=>[i,o])),d.profiles=new Map(a.map(([i,,o])=>[i,o])),d.selection){let i=d.books.get(d.selection.world);!i||!(d.selection.key in i)?(d.selection=null,d.draft=null,d.draftIsNew=!1):d.draft=Ke(i[d.selection.key])}d.loading=!1,Z(e)}catch(t){d.loading=!1,e.innerHTML=`<div class="bsx-detail">${L(String(t instanceof Error?t.message:t))}</div>`,c("世界设定读取失败",!0)}}function Rt(){let e=Qe();if(!e.length)return C(d.search||d.kind?"没有匹配的设定":"还没有设定条目","点右侧「新建设定」创建物品、势力、国家、历史事件、规则体系、种族生物、职业技能等条目。");let t=[...new Set(e.map(n=>n.world))],r=t.length>1||!R();return t.map(n=>{let a=e.filter(o=>o.world===n);return(r?`<div class="bsx-world-head"><span>${L(n)}</span><em>${a.length}</em></div>`:"")+a.map(o=>{let l=d.selection?.world===o.world&&d.selection?.key===o.key,s=Ue(o.entry.kind),u=(o.entry.tags||[]).slice(0,2).join(" · ");return`
          <button class="bsx-row ${l?"active":""}" type="button" data-lore-world="${L(o.world)}" data-lore-key="${L(o.key)}">
            <span class="bsx-avatar">${L(s.slice(0,1))}</span>
            <span class="bsx-row-text"><b>${L(o.entry.comment||`条目 ${o.key}`)}</b><small>${L([s,u].filter(Boolean).join(" · "))}</small></span>
          </button>`}).join("")}).join("")}function ur(e,t){let r=d.selection?.world||"",n=Ge(r).filter(({key:i})=>i!==d.selection?.key),a=['<option value="">选择目标…</option>'];for(let{key:i,entry:o}of n){let l=o.comment||i;a.push(`<option value="${L(i)}"${i===t?" selected":""}>${L(l)}（${L(Ue(o.kind))}）</option>`)}return t&&!n.some(({key:i})=>i===t)&&a.push(`<option value="${L(t)}" selected>${L(t)}（外部）</option>`),a.join("")}function Je(e){let t=e.relations||[];return t.length?t.map((r,n)=>`
      <div class="bsx-rel-row" data-rel-index="${n}">
        <select data-rel-field="target" aria-label="关系目标">${ur(e,r.target||"")}</select>
        <input type="text" data-rel-field="label" value="${L(r.label||"")}" placeholder="关系，例如 属于 / 敌对 / 位于">
        <input type="text" data-rel-field="note" value="${L(r.note||"")}" placeholder="备注（可选）">
        <button class="bsx-btn danger" type="button" data-lore-rel-remove="${n}">删除</button>
      </div>`).join(""):'<p class="bsx-note">还没有关系。添加后会进入右侧关系网，并随条目一起保存在世界书 JSON 里。</p>'}function mr(e){let t=d.draftIsNew,r=d.selection?.world||"";return`
    <form class="bsx-form" data-form="lore" autocomplete="off">
      <div class="bsx-detail-head">
        <div>
          <h3>${L(e.comment||"未命名设定")}</h3>
          <span class="sub">${L(t?`新建于 ${r}`:`${r} · 条目 ${d.selection?.key||""}`)}</span>
        </div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="lore-new">新建</button>
          ${t?"":'<button class="bsx-btn danger" type="button" data-act="lore-delete">删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <p class="bsx-note">设定与普通世界书条目共用一份数据：触发词命中或常驻开启时照常进入提示词；分类、标签和关系只用于后台整理，不额外占提示词预算。</p>
      <div class="bsx-grid">
        ${w("名称","lore-comment",e.comment||"")}
        <div class="bsx-field">
          <label for="bsx-lore-kind">分类</label>
          <select id="bsx-lore-kind" data-lore-field="kind">
            ${Ee.map(n=>`<option value="${L(n.key)}"${(e.kind||"")===n.key?" selected":""}>${L(n.key?n.label:"未分类")}</option>`).join("")}
          </select>
        </div>
      </div>
      <div class="bsx-grid">
        ${w("标签（逗号分隔，仅后台筛选）","lore-tags",(e.tags||[]).join(", "))}
        ${w("触发词 / 别名（逗号分隔）","lore-keys",(e.key||[]).join(", "))}
      </div>
      ${w("设定正文","lore-content",e.content||"",{textarea:!0,rows:10})}
      <div class="bsx-inline-checks">
        <label class="bsx-check"><input type="checkbox" data-lore-field="constant"${e.constant?" checked":""}> <span>常驻注入（不靠触发词，每轮都带）</span></label>
        <label class="bsx-check"><input type="checkbox" data-lore-field="disable"${e.disable?" checked":""}> <span>停用（保留文本，不进入提示词）</span></label>
      </div>
      <div class="bsx-lore-block">
        <div class="bsx-detail-head" style="margin-bottom:8px">
          <div><h3 style="font-size:15px">关系</h3><span class="sub">把势力、国家、人物、物品之间的关联写清楚；关系网会汇总展示。</span></div>
          <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="lore-rel-add">添加关系</button></div>
        </div>
        <div data-role="lore-relations">${Je(e)}</div>
      </div>
    </form>`}function br(){let e=R(),t=Ht().filter(f=>!e||f.world===e),r=new Map,n=new Map;for(let f of t)r.set(Me(f.world,f.key),f),n.set(`${f.world}:${f.entry.comment||""}`,f);let a=[];for(let f of t)for(let M of f.entry.relations||[]){if(!M.target)continue;let V=r.get(Me(f.world,M.target))||n.get(`${f.world}:${M.target}`)||null,K=V?Me(V.world,V.key):`external:${f.world}:${M.target}`;a.push({from:Me(f.world,f.key),fromLabel:f.entry.comment||f.key,to:K,toLabel:V?.entry.comment||M.target,label:M.label||"关联"})}if(!a.length)return`${Lt()}
      <div class="bsx-detail-head"><div><h3>关系网</h3><span class="sub">还没有任何关系</span></div></div>
      <p class="bsx-note">在任意设定条目的「关系」里添加目标与关系名，这里会自动生成关系网。</p>`;let i=new Map;for(let f of a)i.has(f.from)||i.set(f.from,f.fromLabel),i.has(f.to)||i.set(f.to,f.toLabel);let o=[...i.entries()],l=820,s=460,u=l/2,m=s/2,E=Math.min(l,s)/2-70,T=new Map;o.forEach(([f],M)=>{let V=Math.PI*2*M/Math.max(o.length,1)-Math.PI/2;T.set(f,{x:u+Math.cos(V)*E,y:m+Math.sin(V)*E})});let $=a.map(f=>{let M=T.get(f.from),V=T.get(f.to);if(!M||!V)return"";let K=(M.x+V.x)/2,D=(M.y+V.y)/2;return`<line x1="${M.x.toFixed(1)}" y1="${M.y.toFixed(1)}" x2="${V.x.toFixed(1)}" y2="${V.y.toFixed(1)}"></line>
        <text class="lore-edge-label" x="${K.toFixed(1)}" y="${D.toFixed(1)}">${L(f.label)}</text>`}).join(""),b=o.map(([f,M])=>{let V=T.get(f);if(!V)return"";let K=f.startsWith("external:")?"":f.split("\0")[0],D=f.startsWith("external:")?"":f.split("\0")[1]||"",at=D?` data-graph-world="${L(K)}" data-graph-key="${L(D)}"`:"",Kt=M.length>8?`${M.slice(0,7)}…`:M;return`<g class="lore-node${D?"":" external"}"${at}>
        <circle cx="${V.x.toFixed(1)}" cy="${V.y.toFixed(1)}" r="${D?7:5}"></circle>
        <text x="${V.x.toFixed(1)}" y="${(V.y+21).toFixed(1)}">${L(Kt)}</text>
      </g>`}).join("");return`${Lt()}
    <div class="bsx-detail-head">
      <div><h3>关系网</h3><span class="sub">${o.length} 个节点 · ${a.length} 条关系${e?` · ${e}`:" · 全部世界"}</span></div>
    </div>
    <div class="lore-graph-wrap">
      <svg class="lore-graph" viewBox="0 0 ${l} ${s}" role="img" aria-label="设定关系网">
        ${$}${b}
      </svg>
    </div>
    <p class="bsx-note">点击节点可回到对应条目；外部节点表示目标不是当前分类库里的条目。</p>`}function Lt(){return`<div class="bsx-tabs" role="tablist" aria-label="设定视图">
    <button class="bsx-tab" type="button" role="tab" aria-selected="false" data-lore-view="entries">条目</button>
    <button class="bsx-tab active" type="button" role="tab" aria-selected="true" data-lore-view="graph">关系网</button>
  </div>`}function gr(){if(d.view==="graph")return br();let e=`<div class="bsx-tabs" role="tablist" aria-label="设定视图">
    <button class="bsx-tab active" type="button" role="tab" aria-selected="true" data-lore-view="entries">条目</button>
    <button class="bsx-tab" type="button" role="tab" aria-selected="false" data-lore-view="graph">关系网</button>
  </div>`;if(!d.worlds.length)return`${e}${C("还没有世界书","先在「世界书」里新建一个世界，再回来添加物品、势力、国家等设定。")}`;if(d.draft)return e+mr(d.draft);let t=R()||d.worlds[0];return`${e}
    <div class="bsx-detail-head">
      <div><h3>设定库</h3><span class="sub">当前世界：${L(t)} · 物品 / 势力 / 国家 / 地点 / 历史 / 规则 / 种族 / 职业 / 关系</span></div>
      <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="lore-new">新建设定</button></div>
    </div>
    <p class="bsx-note">选择左侧条目编辑；新建会写进当前世界的世界书，和世界书条目共用数据。</p>`}function Z(e){let t=Rt(),r=Ee.map(a=>`
    <button class="lore-kind-chip${d.kind===a.key?" active":""}" type="button" data-lore-kind="${L(a.key)}">${L(a.label)}</button>`).join(""),n=Qe().length;e.innerHTML=J({kicker:"Under World · Lore",title:"设定",count:`${n} 条`,rows:`<div class="lore-list-tools">
        <input type="search" data-role="lore-search" value="${L(d.search)}" placeholder="搜索名称、正文、标签" aria-label="搜索设定">
        <div class="lore-kinds" role="group" aria-label="设定分类">${r}</div>
      </div>
      <div data-role="lore-rows">${t}</div>`,detail:gr()})}function fr(e){let t=e.querySelector('[data-role="lore-rows"]');t&&(t.innerHTML=Rt());let r=e.querySelector(".bsx-count");r&&(r.textContent=`${Qe().length} 条`)}function Vt(e,t,r){let a=d.books.get(t)?.[r];a&&(d.selection={world:t,key:r},d.draft=Ke(a),d.draftIsNew=!1,d.view="entries",Z(e))}function xr(e){let t=R()||d.selection?.world||d.worlds[0];if(!t||!d.worlds.includes(t)){c("请先在顶部选择世界",!0);return}d.books.has(t)||d.books.set(t,{});let r=De(t),n=String(r),a=d.kind||"item";d.selection={world:t,key:n},d.draft=cr(r,a),d.draftIsNew=!0,d.view="entries",Z(e),e.querySelector('input[name="lore-comment"]')?.focus()}async function wr(e,t){if(!d.draft||!d.selection)return;let r=new FormData(t),n=d.draft;n.comment=String(r.get("lore-comment")??"").trim()||"未命名设定",n.kind=String(r.get("lore-kind")??n.kind??"other"),n.tags=Te(r.get("lore-tags")),n.key=Te(r.get("lore-keys")),n.content=String(r.get("lore-content")??"");let a=m=>t.querySelector(`[data-lore-field="${m}"]`)?.checked===!0;n.constant=a("constant"),n.disable=a("disable"),n.relations=(n.relations||[]).map(m=>({target:String(m.target||"").trim(),label:String(m.label||"").trim()||"关联",note:String(m.note||"").trim()})).filter(m=>m.target);let i=d.selection.world,o=d.selection.key,l={...d.books.get(i)||{}},s=Number(n.uid??o);n.uid=Number.isFinite(s)?s:De(i),o in l||(n.uid in l||String(n.uid)!==o)&&(n.uid=De(i));let u=o in l?o:String(n.uid);l[u]=n;try{let m=d.profiles.get(i)||{};await B(`api/worlds/${encodeURIComponent(i)}`,{...m,entries:l}),d.books.set(i,l),d.selection={world:i,key:u},d.draft=Ke(n),d.draftIsNew=!1,window.dispatchEvent(new CustomEvent("admin-lore-changed",{detail:{world:i}})),Z(e),c("设定已保存")}catch(m){c(`保存设定失败：${m instanceof Error?m.message:String(m)}`,!0)}}async function hr(e){if(!d.selection||d.draftIsNew)return;let{world:t,key:r}=d.selection,n=d.draft?.comment||r;if(!await z(`删除设定「${n}」？世界书里的这条内容会一起删除。`,{title:"删除设定",confirmLabel:"删除"}))return;let a={...d.books.get(t)||{}};delete a[r];for(let i of Object.keys(a)){let o=a[i];if(!o.relations?.length)continue;let l=o.relations.filter(s=>s.target!==r);l.length!==o.relations.length&&(a[i]={...o,relations:l})}try{let i=d.profiles.get(t)||{};await B(`api/worlds/${encodeURIComponent(t)}`,{...i,entries:a}),d.books.set(t,a),d.selection=null,d.draft=null,d.draftIsNew=!1,Z(e),c("设定已删除")}catch(i){c(`删除设定失败：${i instanceof Error?i.message:String(i)}`,!0)}}function _t(e,t){if(!d.draft)return;let r=t.closest("[data-rel-index]");if(r){let a=Number(r.dataset.relIndex),i=t.dataset.relField;Number.isInteger(a)&&i&&d.draft.relations?.[a]&&(d.draft.relations[a][i]=t.value);return}let n=t.dataset.loreField;if(n){if(n==="constant"||n==="disable"){let a=t;n==="constant"&&(d.draft.constant=a.checked),n==="disable"&&(d.draft.disable=a.checked);return}n==="tags"?d.draft.tags=Te(t.value):n==="key"?d.draft.key=Te(t.value):n==="kind"?d.draft.kind=t.value:n==="comment"?d.draft.comment=t.value:n==="content"&&(d.draft.content=t.value)}}async function Ct(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",t=>{let r=t.target,n=r.closest("[data-lore-kind]");if(n&&e.contains(n)){d.kind=n.dataset.loreKind||"",Z(e);return}let a=r.closest("[data-lore-view]");if(a&&e.contains(a)){d.view=a.dataset.loreView==="graph"?"graph":"entries",Z(e);return}let i=r.closest("[data-lore-world]");if(i&&e.contains(i)){Vt(e,i.dataset.loreWorld||"",i.dataset.loreKey||"");return}let o=r.closest("[data-graph-world]");if(o&&e.contains(o)){Vt(e,o.dataset.graphWorld||"",o.dataset.graphKey||"");return}let l=r.closest("[data-act]")?.dataset.act;if(l==="lore-new"){xr(e);return}if(l==="lore-delete"){hr(e);return}if(l==="lore-rel-add"&&d.draft){d.draft.relations=[...d.draft.relations||[],{target:"",label:"关联",note:""}];let u=e.querySelector('[data-role="lore-relations"]');u&&(u.innerHTML=Je(d.draft));return}let s=r.closest("[data-lore-rel-remove]")?.dataset.loreRelRemove;if(s!==void 0&&d.draft){d.draft.relations=(d.draft.relations||[]).filter((m,E)=>E!==Number(s));let u=e.querySelector('[data-role="lore-relations"]');u&&(u.innerHTML=Je(d.draft))}}),e.addEventListener("input",t=>{let r=t.target;if(r instanceof HTMLInputElement||r instanceof HTMLTextAreaElement||r instanceof HTMLSelectElement){if(r.dataset.role==="lore-search"){d.search=r.value,fr(e);return}_t(e,r)}}),e.addEventListener("change",t=>{let r=t.target;(r instanceof HTMLInputElement||r instanceof HTMLTextAreaElement||r instanceof HTMLSelectElement)&&_t(e,r)}),e.addEventListener("submit",t=>{let r=t.target;r.dataset.form==="lore"&&(t.preventDefault(),wr(e,r))})),await pr(e)}var I=_,It=[{key:"portrait",label:"主立绘",hint:"全身立绘；新上传的一张会成为舞台右栏角色卡的当前展示图。"},{key:"turnaround",label:"三视图",hint:"正面 / 侧面 / 背面设定图；新上传的一张可在舞台右栏展开查看。"},{key:"expression",label:"表情差分",hint:"表情变化参考，可以上传多张。"},{key:"other",label:"其他参考",hint:"服装、道具、配色等补充参考图。"}],ee=null;function Nt(e){let t=G(e.url);return`${t}${t.includes("?")?"&":"?"}v=${e.updated_at_ms||Date.now()}`}function yr(e){return!Number.isFinite(e)||e<=0?"":e<1024?`${e} B`:e<1024*1024?`${(e/1024).toFixed(0)} KB`:`${(e/1024/1024).toFixed(1)} MB`}function vr(e){return`
    <div class="bsx-asset-card" data-asset-id="${I(e.id)}">
      <button class="bsx-asset-preview" type="button" data-asset-open="${I(e.id)}" title="点击放大查看">
        <img src="${I(Nt(e))}" alt="${I(e.label||e.kind)}">
      </button>
      <div class="bsx-asset-meta">
        <b>${I(e.label||e.kind)}</b>
        <small>${I(yr(e.bytes))}</small>
      </div>
      <div class="bsx-asset-actions">
        <button class="bsx-btn danger" type="button" data-asset-delete="${I(e.id)}">删除</button>
      </div>
    </div>`}function ce(e,t){if(t.loading){e.innerHTML='<div class="bsx-loading">读取立绘资产…</div>';return}let r=It.map(n=>{let a=t.assets.filter(o=>o.kind===n.key),i=t.uploading===n.key;return`
      <section class="bsx-asset-section" data-asset-kind="${I(n.key)}">
        <div class="bsx-detail-head">
          <div>
            <h3>${I(n.label)}</h3>
            <span class="sub">${I(n.hint)}${a.length?` · 已有 ${a.length} 张`:""}</span>
          </div>
          <div class="bsx-actions">
            <button class="bsx-btn primary" type="button" data-asset-upload="${I(n.key)}"${i?" disabled":""}>${i?"上传中…":"上传图片"}</button>
          </div>
        </div>
        <div class="bsx-asset-grid">
          ${a.length?a.map(vr).join(""):`<div class="bsx-asset-empty">还没有${I(n.label)}。点右上角上传 PNG/JPG/WebP，浏览器会转成 PNG 保存。</div>`}
        </div>
        <input type="file" accept="image/png,image/jpeg,image/webp" data-asset-input="${I(n.key)}" hidden>
      </section>`}).join("");e.innerHTML=`
    <p class="bsx-note" style="margin-bottom:12px">立绘资产独立于角色主头像保存，不会改角色卡文件；上传后在舞台右栏角色卡优先展示主立绘，三视图和表情差分可在后台随时查看。</p>
    ${r}`}async function jt(e,t){t.loading=!0,ce(e,t);try{let r=await v(`api/characters/${encodeURIComponent(t.characterId)}/assets`);t.assets=Array.isArray(r.assets)?r.assets:[],t.loading=!1,ce(e,t)}catch(r){t.loading=!1,e.innerHTML=`<div class="bsx-detail">${I(String(r instanceof Error?r.message:r))}</div>`,c("立绘资产读取失败",!0)}}async function kr(e,t,r,n){if(t.characterId){t.uploading=r,ce(e,t);try{c("正在处理立绘…");let a=await $e(n,2048),i=n.name.replace(/\.[^.]+$/,"").trim()||It.find(s=>s.key===r)?.label||"",o=new URLSearchParams({kind:r,label:i}),l=await fetch(j(`api/characters/${encodeURIComponent(t.characterId)}/assets?${o.toString()}`),A({method:"POST",headers:{"content-type":"image/png"},body:a}));if(!l.ok){let s=await l.json().catch(()=>({}));throw new Error(s.error||`上传失败（${l.status}）`)}t.uploading="",await jt(e,t),window.dispatchEvent(new CustomEvent(te.characterAssetsChanged,{detail:{id:t.characterId}})),c("立绘已上传")}catch(a){t.uploading="",ce(e,t),c(`立绘上传失败：${a instanceof Error?a.message:String(a)}`,!0)}}}async function $r(e,t,r){let a=t.assets.find(i=>i.id===r)?.label||"这张立绘";if(await z(`删除「${a}」？`,{title:"删除立绘",confirmLabel:"删除"}))try{let i=await fetch(j(`api/characters/${encodeURIComponent(t.characterId)}/assets/${encodeURIComponent(r)}`),A({method:"DELETE"}));if(!i.ok){let o=await i.json().catch(()=>({}));throw new Error(o.error||`删除失败（${i.status}）`)}t.assets=t.assets.filter(o=>o.id!==r),ce(e,t),window.dispatchEvent(new CustomEvent(te.characterAssetsChanged,{detail:{id:t.characterId}})),c("立绘已删除")}catch(i){c(`删除立绘失败：${i instanceof Error?i.message:String(i)}`,!0)}}function Sr(e,t){e.querySelector(".bsx-asset-lightbox")?.remove();let r=document.createElement("div");r.className="bsx-asset-lightbox",r.innerHTML=`
    <button class="bsx-asset-lightbox-close" type="button" aria-label="关闭预览">×</button>
    <img src="${I(Nt(t))}" alt="${I(t.label||t.kind)}">
    <span>${I(t.label||t.kind)}</span>`,r.addEventListener("click",n=>{let a=n.target;(a.closest(".bsx-asset-lightbox-close")||a===r)&&r.remove()}),e.append(r)}async function At(e,t){let r={characterId:t.characterId,assets:[],loading:!0,uploading:""};ee=r,e.dataset.assetsBound||(e.dataset.assetsBound="1",e.addEventListener("click",n=>{let a=n.target,i=a.closest("[data-asset-upload]");if(i&&e.contains(i)){e.querySelector(`[data-asset-input="${i.dataset.assetUpload||""}"]`)?.click();return}let o=a.closest("[data-asset-delete]");if(o&&e.contains(o)&&ee){$r(e,ee,o.dataset.assetDelete||"");return}let l=a.closest("[data-asset-open]");if(l&&e.contains(l)&&ee){let s=ee.assets.find(u=>u.id===l.dataset.assetOpen);s&&Sr(e,s)}}),e.addEventListener("change",n=>{let a=n.target;if(!(a instanceof HTMLInputElement))return;let i=a.dataset.assetInput;if(!i)return;let o=a.files?.[0];a.value="",o&&ee&&kr(e,ee,i,o)})),await jt(e,r)}var S=_,x={chats:[],selected:null,data:null,error:""};function _e(e){return`${e.kind}:${e.group_id||e.character_id||e.owner||""}:${e.chat_id||e.chat}`}function Ot(e){return e?{kind:e.kind||"",owner:e.group_id||e.character_id||e.owner||"",chat:e.chat_id||e.chat||"",title:e.title||e.chat_id||e.chat||""}:null}function He(e,t=""){return e?e.kind==="group"?`api/groups/${encodeURIComponent(e.owner)}/chats/${encodeURIComponent(e.chat)}/state${t}`:`api/chats/${encodeURIComponent(e.owner)}/${encodeURIComponent(e.chat)}/state${t}`:""}function Ye(e){let t=String(e.kind||"character"),r=String(e.group_id||e.character_id||e.owner||"");return bt(t,r)}function Er(){let e=x.chats.filter(t=>Q(Ye(t)));return e.length?se(e,Ye,t=>{let r=t.group_id||t.character_id||"";return`
      <button class="bsx-row ${x.selected&&_e(t)===_e(x.selected)?"active":""}" type="button"
        data-scene-kind="${S(t.kind)}" data-scene-owner="${S(r)}" data-scene-chat="${S(t.chat_id)}"
        data-scene-title="${S(t.title||t.chat_id)}">
        <span class="bsx-avatar">${S(W(t.owner_name||r))}</span>
        <span class="bsx-row-text"><b>${S(t.title||t.chat_id)}</b><small>${S(t.owner_name||r)}</small></span>
      </button>`}):R()?C(`${R()} 还没有会话场景`,"场景跟着会话走；切换「全部世界」能看到其它世界，或回舞台开一场。"):C("还没有可编辑的会话，先在舞台里聊一句")}function ae(e,t,r,n,{type:a="text",textarea:i=!1}={}){let o=`belief-${t}-${Math.random().toString(36).slice(2,8)}`,l=i?`<textarea id="${o}" data-belief-key="${S(t)}" rows="2">${S(n||"")}</textarea>`:`<input id="${o}" data-belief-key="${S(t)}" type="${S(a)}" value="${S(n??"")}" autocomplete="off" />`;return`<div class="bsx-field"><label for="${o}">${S(r)}</label>${l}</div>`}function Bt(e={}){return`
    <article class="bsx-card" data-belief>
      <header><b>角色认知</b><button class="bsx-btn danger" type="button" data-act="belief-del">移除</button></header>
      <div class="bsx-grid">
        ${ae(e,"actor_id","持有者 id",e.actor_id)}
        ${ae(e,"target_id","认知对象 id",e.target_id)}
        ${ae(e,"attitude","态度",e.attitude,{textarea:!0})}
        ${ae(e,"trust","信任 -100…100",e.trust??0,{type:"number"})}
      </div>
      ${ae(e,"knows","认为对方知道（逗号分隔）",(e.knows||[]).join("，"))}
      ${ae(e,"notes","备注",e.notes,{textarea:!0})}
    </article>`}function Mr(e){let t=Array.isArray(e.causal)?e.causal:[],r=Array.isArray(e.offscreen)?e.offscreen:[],n=Array.isArray(e.plans)?e.plans:[],a=s=>s.kind==="reaction"?`${s.from||"?"} → ${s.to||"?"}`:s.source==="director"||s.kind==="director"?"导演调度":"玩家 → 在场",i=t.length?t.slice().reverse().map(s=>`<li><b>第 ${S(s.turn)} 拍</b> <span class="sub">${S(a(s))}</span> · 因：${S(s.cause||"—")} → 果：${S(s.effect||"未落地")} <span class="sub">${s.status==="open"?"待续":"已闭合"}</span></li>`).join(""):'<li class="bsx-note">还没有因果记录；下一拍生成后自动积累。</li>',o=r.length?r.slice().reverse().map(s=>`<li><b>${S(s.name||"?")}</b> · ${S(s.action||"—")}${s.intent?` → 打算：${S(s.intent)}`:""}</li>`).join(""):'<li class="bsx-note">导演还没有写角色暗线；打开导演后，没开口的角色也会推进自己的事。</li>',l=n.length?n.map(s=>`<li><b>${S(s.name||"?")}</b> · 目标：${S(s.goal||"—")} · 这一步：${S(s.current_step||"—")}${s.blocker?` · 卡点：${S(s.blocker)}`:""} <span class="sub">${S(s.status||"active")} · 第 ${S(s.updated_turn)} 拍</span></li>`).join(""):'<li class="bsx-note">还没有角色计划；导演写出暗线后会自动沉淀。</li>';return`<div class="bsx-card" style="margin-bottom:10px">
    <header><b>因果链 · 暗线 · 计划</b><span class="sub">只读 · 存在聊天 header</span></header>
    <div class="bsx-grid">
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">最近因果</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${i}</ul></div>
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">角色暗线</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${o}</ul></div>
      <div style="grid-column:1/-1"><div class="bsx-detail-head"><h3 style="font-size:14px">角色当前计划</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${l}</ul></div>
    </div>
  </div>`}function Tr(){if(!x.selected)return C("从左侧选择一个会话");if(x.error)return`<div class="bsx-error">${S(x.error)}</div>`;if(!x.data)return'<div class="bsx-loading">读取本场状态…</div>';let e=x.data.scene||{},t=Number.isFinite(Number(e.day))&&e.day!==null&&e.day!==""?e.day:"",r=x.data.beliefs||[];return`
    <div class="bsx-detail-head">
      <div><h3>${S(x.selected.title||x.selected.chat)}</h3><span class="sub">${S(x.selected.kind==="group"?"群聊":"单聊")} · ${S(x.selected.owner)} / ${S(x.selected.chat)} · 只在生成本场时注入</span></div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="scene-refresh">重新读取</button>
        <button class="bsx-btn" type="button" data-act="scene-extract">从最近对话推断</button>
        <button class="bsx-btn primary" type="button" data-act="scene-save">保存本场状态</button>
      </div>
    </div>
    <div class="bsx-note">场景状态和角色认知存在聊天 header 里，会跟着分支、导出和恢复一起走。角色认知只注入对应角色自己的提示词。</div>
    ${Mr(x.data)}
    <div class="bsx-card" style="margin-bottom:10px">
      <header><b>场景图</b><button class="bsx-btn" type="button" data-act="scene-image">${e.image_url?"重新生成":"按本场状态生成"}</button></header>
      ${e.image_url?`<img src="${S(G(e.image_url))}" alt="本场场景图" style="width:100%;border-radius:8px;display:block" />`:'<p class="bsx-note" style="margin:0">还没有场景图。生成时会读取地点、在场、最近事件和补充，不需要再写提示词。</p>'}
    </div>
    <form class="bsx-form" data-scene-form autocomplete="off">
      <div class="bsx-grid">
        ${w("地点","scene-location",e.location||"",{placeholder:"北境旅店 · 二楼"})}
        ${w("在场角色 id（逗号分隔）","scene-present",(e.present||[]).join("，"))}
      </div>
      ${w("最近发生（一行一条）","scene-events",(e.recent_events||[]).join(`
`),{textarea:!0,rows:4})}
      ${w("补充","scene-notes",e.notes||"",{textarea:!0,rows:3})}
      <div class="bsx-detail-head" style="margin:4px 0 0">
        <div><h3 style="font-size:15px">角色认知</h3><span class="sub">每个角色只看得到自己的那一份</span></div>
        <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="belief-add">新增认知</button></div>
      </div>
      <div class="bsx-cards" data-beliefs>${r.length?r.map(Bt).join(""):'<div class="bsx-empty">还没有角色认知</div>'}</div>
    </form>`}function pe(e){e.innerHTML=J({kicker:"World · Scene",title:"会话场景",count:`${x.chats.length} 个会话`,rows:Er(),detail:Tr()})}async function Wt(e){e.innerHTML='<div class="bsx-loading">读取会话…</div>',await mt();let t=await v("api/chats/recent?limit=100");x.chats=(Array.isArray(t)?t:[]).filter(r=>r.kind==="character"||r.kind==="group").filter(r=>Q(Ye(r))),x.selected&&(x.selected=Ot(x.chats.find(r=>_e(r)===_e(x.selected)))),!x.selected&&x.chats.length&&(x.selected=Ot(x.chats[0])),x.data=null,x.error="",pe(e),x.selected&&await Ve(e,x.selected)}async function Ve(e,t){x.error="",x.data=null,pe(e);try{x.data=await v(He(t))}catch(r){x.error=y(r)}pe(e)}function Le(e,t){let r=e.querySelector(`[name="${t}"]`);return r instanceof HTMLInputElement||r instanceof HTMLTextAreaElement||r instanceof HTMLSelectElement?r.value.trim():""}function zt(e){return String(e||"").split(/[,，、\n]+/).map(t=>t.trim()).filter(Boolean)}function Lr(e){return String(e||"").split(/\n+/).map(t=>t.trim()).filter(Boolean)}async function qt(e){let t=e.querySelector("[data-scene-form]");if(!t||!x.selected)return!1;let r=[...t.querySelectorAll("[data-belief]")].map(a=>{let i=l=>{let s=a.querySelector(`[data-belief-key="${l}"]`);return s instanceof HTMLInputElement||s instanceof HTMLTextAreaElement?s.value:""},o=Number(i("trust"));return{actor_id:String(i("actor_id")).trim(),target_id:String(i("target_id")).trim(),attitude:String(i("attitude")).trim(),trust:Number.isFinite(o)?o:0,knows:zt(i("knows")),notes:String(i("notes")).trim()}}).filter(a=>a.actor_id&&a.target_id),n={scene:{location:Le(t,"scene-location"),present:zt(Le(t,"scene-present")),recent_events:Lr(Le(t,"scene-events")),notes:Le(t,"scene-notes"),image_url:x.data?.scene?.image_url??null},beliefs:r};try{return x.data=await P("PUT",He(x.selected),n),x.error="",pe(e),c("本场状态已保存"),!0}catch(a){return c(y(a),!0),!1}}function Ft(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target,n=r.closest("[data-scene-kind]");if(n){let i=n.dataset.sceneKind||"",o=n.dataset.sceneOwner||"",l=n.dataset.sceneChat||"",s=n.dataset.sceneTitle||l;x.selected={kind:i,owner:o,chat:l,title:s},await Ve(e,x.selected);return}let a=r.closest("[data-act]")?.dataset.act;if(a==="scene-refresh"){x.selected&&await Ve(e,x.selected);return}if(a==="belief-add"){let i=e.querySelector("[data-beliefs]");if(!i)return;i.querySelector(".bsx-empty")&&(i.innerHTML=""),i.insertAdjacentHTML("beforeend",Bt());return}if(a==="belief-del"){r.closest("[data-belief]")?.remove();return}if(a==="scene-extract"){if(!x.selected)return;let i=r.closest("[data-act]");i&&(i.disabled=!0);try{x.data=await P("POST",He(x.selected,"/extract"),{limit:20}),x.error="",pe(e),c("已推断，确认后点保存")}catch(o){c(y(o),!0)}finally{i?.isConnected&&(i.disabled=!1)}return}if(a==="scene-image"){if(!x.selected)return;let i=r.closest("[data-act]");i&&(i.disabled=!0);try{if(!await qt(e))return;c("正在按本场状态生成场景图…");let o=await P("POST",He(x.selected,"/image"),{});c(o.url?"场景图已生成并写回本场状态":"场景图已生成"),await Ve(e,x.selected)}catch(o){c(`生成场景图失败：${y(o)}`,!0)}finally{i?.isConnected&&(i.disabled=!1)}return}a==="scene-save"&&await qt(e)}))}var k=_,p={list:[],card:null,selected:"",view:"detail"},me={};async function Vr(){if(!Object.keys(me).length)try{let e=await v("api/actors");for(let t of e)t.world_id&&(me[t.id]=t.world_id)}catch(e){console.warn("可选数据读取失败，角色暂不显示所属世界",e)}}function _r(e){let t=!e.id,r=e.has_avatar&&e.id?`<img src="${k(ve(e.id))}" alt="">`:k(W(e.name));return`
    <form class="bsx-form" data-form="character" autocomplete="off">
      <div class="bsx-detail-head">
        <div><h3>${k(t?"新角色":e.name||"未命名")}</h3><span class="sub">${k(t?"保存后写入角色库":`ID · ${e.id}`)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="char-new">新建</button>
          ${t?"":'<button class="bsx-btn danger" type="button" data-act="char-delete">删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-avatar-editor">
        <span class="bsx-avatar" data-role="char-avatar-preview">${r}</span>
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
        ${w("名称","name",e.name)}
        ${w("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      </div>
      <div class="bsx-field"><label for="bsx-character-voice">朗读音色</label><select id="bsx-character-voice" name="voice">${xt(e.voice||"")}</select></div>
      ${w("描述","description",e.description,{textarea:!0,rows:4})}
      ${w("人格","personality",e.personality,{textarea:!0,rows:3})}
      ${w("场景","scenario",e.scenario,{textarea:!0,rows:3})}
      ${w("开场白","first_mes",e.first_mes,{textarea:!0,rows:3})}
      <details class="bsx-more">
        <summary>进阶设定：提示词与开场变体</summary>
        <div class="bsx-more-body">
          ${w("系统提示","system_prompt",e.system_prompt,{textarea:!0,rows:3})}
          ${w("后置指令","post_history_instructions",e.post_history_instructions,{textarea:!0,rows:3})}
          ${w("备选开场（每行一条）","alternate_greetings_text",(e.alternate_greetings||[]).join(`
`),{textarea:!0,rows:3})}
          ${w("群专用开场（每行一条）","group_only_greetings_text",(e.group_only_greetings||[]).join(`
`),{textarea:!0,rows:3})}
          ${w("对话示例","mes_example",e.mes_example,{textarea:!0,rows:4})}
          ${w("补充说明","creator_notes",e.creator_notes,{textarea:!0,rows:3})}
        </div>
      </details>
      <details class="bsx-more">
        <summary>开发者配置：世界书条目 / 正则脚本 / 深度提示（谨慎修改）</summary>
        <div class="bsx-more-body">
          <p class="bsx-note">这些是角色卡里的结构化配置，不是聊天记录等运行数据：内嵌世界书会并入该角色可用世界书，正则脚本在生成与编辑时改写文本，深度提示按深度插入提示词。普通创作不用填；修改前建议先备份角色卡。</p>
          <div class="bsx-grid">
            ${w("创作者","creator",e.creator)}
            ${w("版本","character_version",e.character_version)}
          </div>
          ${w("内嵌世界书 JSON（对象，entries 条目数组）","character_book_json",e.character_book?JSON.stringify(e.character_book,null,2):"",{textarea:!0,rows:4})}
          ${w("正则脚本 JSON 数组（find / replace / placement / enabled / promptOnly / minDepth / maxDepth / runOnEdit）","regex_scripts_json",JSON.stringify(e.regex_scripts||[],null,2),{textarea:!0,rows:4})}
          ${w("深度提示 JSON（depth / role / prompt）","depth_prompt_json",e.depth_prompt?JSON.stringify(e.depth_prompt,null,2):"",{textarea:!0,rows:3})}
        </div>
      </details>
    </form>`}function Re(e){let r=(p.list||[]).filter(s=>Q(me[s.id])),n=r.length?se(r,s=>me[s.id]||"",s=>`
      <button class="bsx-row ${s.id===p.selected?"active":""}" type="button" data-char="${k(s.id)}">
        <span class="bsx-avatar" data-role="char-row-avatar">${s.has_avatar?`<img src="${k(ve(s.id))}" alt="">`:k(W(s.name))}</span>
        <span class="bsx-row-text"><b>${k(s.name||s.id)}</b><small>${k(Array.from(new Set([...(s.tags||[]).slice(0,2)])).join(" · ")||s.id)}</small></span>
      </button>`):R()?C(`${R()} 还没有角色`,"这个世界的角色要在演员里绑定 world_id；切换「全部世界」能看到其它世界的角色，或直接新建一张卡。"):C("还没有角色","去设定师「成团」生成第一组，或从角色卡导入；新建后会在左侧出现。"),a=!!p.card?.id,i=a&&p.view==="memory"?"memory":a&&p.view==="assets"?"assets":"detail",o=a?`<div class="bsx-tabs" role="tablist" aria-label="角色详情">
        <button class="bsx-tab ${i==="detail"?"active":""}" type="button" role="tab" aria-selected="${i==="detail"?"true":"false"}" data-char-view="detail">角色设定</button>
        <button class="bsx-tab ${i==="assets"?"active":""}" type="button" role="tab" aria-selected="${i==="assets"?"true":"false"}" data-char-view="assets">立绘</button>
        <button class="bsx-tab ${i==="memory"?"active":""}" type="button" role="tab" aria-selected="${i==="memory"?"true":"false"}" data-char-view="memory">记忆</button>
      </div>`:"",l=p.card?i==="memory"?`${o}<div class="bsx-mem-host" data-role="char-memory"></div>`:i==="assets"?`${o}<div class="bsx-assets-host" data-role="char-assets"></div>`:`${o}${_r(p.card)}`:'<div class="bsx-detail-head"><div><h3>角色</h3><span class="sub">角色卡是跨世界素材，出场到哪个世界由演员的世界决定</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="char-new">新建角色</button></div></div>';if(e.innerHTML=J({kicker:"Under World",title:"角色",count:R()?`${r.length} 张 · ${R()}`:`${r.length} 张 · ${new Set(r.map(s=>me[s.id]).filter(Boolean)).size} 个世界`,rows:n,detail:l}),i==="memory"&&p.card?.id){let s=e.querySelector('[data-role="char-memory"]');s&&Se(s,{characterId:p.card.id,title:p.card.name||p.card.id})}if(i==="assets"&&p.card?.id){let s=e.querySelector('[data-role="char-assets"]');s&&At(s,{characterId:p.card.id,characterName:p.card.name||p.card.id})}}function Pt(e,t,r,n=r){let a=k(W(p.card?.name||t)),i=r?`<img src="${k(ve(t))}" alt="">`:a,o=e.querySelector('[data-role="char-avatar-preview"]');o&&(o.innerHTML=i);for(let s of e.querySelectorAll("[data-char]")){if(s.dataset.char!==t)continue;let u=s.querySelector('[data-role="char-row-avatar"]');u&&(u.innerHTML=i)}let l=e.querySelector('[data-act="char-avatar-clear"]');l&&(l.hidden=!n)}async function Ze(e){if(e.innerHTML='<div class="bsx-loading">读取角色库…</div>',await Vr(),p.list=await v("api/characters"),p.card&&!p.list.some(t=>t.id===p.card.id)&&(p.card=null),!p.card&&p.list.length&&(p.selected=p.list[0].id,p.card=await v(`api/characters/${encodeURIComponent(p.selected)}`)),p.card?.id){let t=p.list.find(r=>r.id===p.card.id);p.card.has_avatar=!!t?.has_avatar,p.card.has_custom_avatar=!!t?.has_custom_avatar}Re(e)}function Hr(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target,n=r.closest("[data-char-view]");if(n&&e.contains(n)){let o=n.dataset.charView;p.view=o==="memory"?"memory":o==="assets"?"assets":"detail",Re(e);return}let a=r.closest("[data-char]");if(a&&e.contains(a)){try{p.selected=a.dataset.char||"",p.card=await v(`api/characters/${encodeURIComponent(p.selected)}`),p.card.has_avatar=!!p.list?.find(o=>o.id===p.selected)?.has_avatar,p.card.has_custom_avatar=!!p.list?.find(o=>o.id===p.selected)?.has_custom_avatar,Re(e)}catch(o){c(y(o),!0)}return}let i=r.closest("[data-act]")?.dataset.act;if(i==="char-avatar-pick"){e.querySelector('[data-role="char-avatar-input"]')?.click();return}if(i==="char-avatar-clear"&&p.card?.id){if(!await z("恢复角色卡自带头像？当前上传的头像会被删除。",{title:"恢复默认头像",confirmLabel:"恢复"}))return;try{await P("DELETE",`api/characters/${encodeURIComponent(p.card.id)}/avatar`),p.list=await v("api/characters");let o=p.list.find(l=>l.id===p.card.id);p.card.has_avatar=!!o?.has_avatar,p.card.has_custom_avatar=!1,Pt(e,p.card.id,p.card.has_avatar,!1),c("已恢复默认头像"),window.dispatchEvent(new CustomEvent(te.characterAvatarChanged,{detail:{id:p.card.id}}))}catch(o){c(y(o),!0)}return}if(i==="char-new"&&(p.selected="",p.card={name:"新角色",tags:[],has_avatar:!1,has_custom_avatar:!1},Re(e),e.querySelector('input[name="name"]')?.focus()),i==="char-delete"&&p.card?.id){if(!await z(`删除角色「${p.card.name||p.card.id}」？聊天记录会保留。`,{title:"删除角色",confirmLabel:"删除"}))return;try{await P("DELETE",`api/characters/${encodeURIComponent(p.card.id)}`),p.card=null,p.selected="",await Ze(e),c("角色已删除")}catch(o){c(y(o),!0)}}}),e.addEventListener("change",async t=>{let r=t.target.closest('[data-role="char-avatar-input"]');if(!r)return;let n=r.files?.[0];r.value="",n&&await Rr(e,n)}),e.addEventListener("submit",async t=>{let r=t.target;if(r.dataset.form!=="character")return;t.preventDefault();let n=new FormData(r),a={...p.card};for(let i of["name","creator","character_version","description","personality","scenario","first_mes","mes_example","creator_notes","system_prompt","post_history_instructions"])n.has(i)&&(a[i]=String(n.get(i)??""));a.tags=String(n.get("tags")||"").split(",").map(i=>i.trim()).filter(Boolean),a.voice=String(n.get("voice")||"").trim()||null;try{if(n.has("alternate_greetings_text")&&(a.alternate_greetings=Pe(n.get("alternate_greetings_text"))),n.has("group_only_greetings_text")&&(a.group_only_greetings=Pe(n.get("group_only_greetings_text"))),n.has("character_book_json")&&(a.character_book=ke(n.get("character_book_json"),null),a.character_book!==null&&(typeof a.character_book!="object"||Array.isArray(a.character_book))))throw new Error("内嵌世界书必须是 JSON 对象（含 entries 数组）");if(n.has("regex_scripts_json")&&(a.regex_scripts=ke(n.get("regex_scripts_json"),[]),!Array.isArray(a.regex_scripts)))throw new Error("正则脚本必须是 JSON 数组");if(n.has("depth_prompt_json")&&(a.depth_prompt=ke(n.get("depth_prompt_json"),null),a.depth_prompt!==null&&(typeof a.depth_prompt!="object"||Array.isArray(a.depth_prompt))))throw new Error("深度提示必须是 JSON 对象");delete a.has_avatar;let i=typeof a.id=="string"?a.id:"",o=i?await B(`api/characters/${encodeURIComponent(i)}`,a):await q("api/characters",a);p.card=o,p.selected=o.id||"",await Ze(e),c("角色已保存")}catch(i){c(y(i),!0)}}))}async function Rr(e,t){if(!p.card?.id){c("先保存角色，再上传头像",!0);return}try{c("正在处理头像…");let r=await $e(t),n=await fetch(j(`api/characters/${encodeURIComponent(p.card.id)}/avatar`),A({method:"PUT",headers:{"content-type":"image/png"},body:r}));if(!n.ok){let i=await n.json().catch(()=>({}));throw new Error(i.error||`上传失败（${n.status}）`)}p.card.has_avatar=!0,p.card.has_custom_avatar=!0;let a=p.list?.find(i=>i.id===p.card.id);a&&(a.has_avatar=!0),a&&(a.has_custom_avatar=!0),Pt(e,p.card.id,!0,!0),c("头像已更新"),window.dispatchEvent(new CustomEvent(te.characterAvatarChanged,{detail:{id:p.card.id}}))}catch(r){c(`头像上传失败：${y(r)}`,!0)}}var g={list:[],name:"",book:null,view:"book"};function Dt(e){return`<div class="bsx-custom-row" data-world-custom-row>
    <input type="text" data-custom-key value="${k(e.key)}" placeholder="字段名，例如 灵气等级" aria-label="自定义字段名" autocomplete="off" />
    <input type="text" data-custom-value value="${k(e.value)}" placeholder="内容，例如 炼气→筑基→金丹" aria-label="自定义字段内容" autocomplete="off" />
    <input type="text" data-custom-note value="${k(e.note)}" placeholder="备注（可选）" aria-label="自定义字段备注" autocomplete="off" />
    <button class="bsx-btn danger" type="button" data-act="world-custom-remove">删除</button>
  </div>`}function Jt(e){return e.length?e.map(Dt).join(""):'<p class="bsx-custom-empty">还没有自定义字段。可添加“灵气等级”“科技水平”等本世界专属字段。</p>'}function Cr(e){let t=e.custom_fields;return Array.isArray(t)?t.filter(r=>!!r&&typeof r=="object"&&!Array.isArray(r)).map(r=>({key:String(r.key??"").trim(),value:String(r.value??"").trim(),note:String(r.note??"").trim()})).filter(r=>r.key||r.value||r.note):[]}function Ir(e,t){let r=a=>e.querySelector(`[name="${a}"]`)?.value??"",n=Array.from(e.querySelectorAll("[data-world-custom-row]")).map(a=>({key:(a.querySelector("[data-custom-key]")?.value??"").trim(),value:(a.querySelector("[data-custom-value]")?.value??"").trim(),note:(a.querySelector("[data-custom-note]")?.value??"").trim()})).filter(a=>a.key||a.value||a.note);return{...t,genre:r("world-genre").trim(),summary:r("world-summary").trim(),era:r("world-era").trim(),tone:r("world-tone").trim(),tags:r("world-tags").split(/[,，、\n]/).map(a=>a.trim()).filter(Boolean),custom_fields:n}}function et(e){let t=g.list||[],r=t.length?t.map(o=>{let l=typeof o.genre=="string"?o.genre.trim():"";return`
      <button class="bsx-row ${o.name===g.name?"active":""}" type="button" data-world="${k(o.name)}">
        <span class="bsx-avatar">${k(W(o.name))}</span>
        <span class="bsx-row-text"><b>${k(o.name)}</b><small>${k(String(o.entries??0))} 条设定${l?` · ${k(l)}`:""}</small></span>
      </button>`}).join(""):C("还没有世界书","可去设定师「世界」生成，或新建一本世界书后添加条目。"),n=g.view==="memory"?"memory":"book",a=g.book?`<div class="bsx-tabs" role="tablist" aria-label="世界书详情">
        <button class="bsx-tab ${n==="book"?"active":""}" type="button" role="tab" aria-selected="${n==="book"?"true":"false"}" data-world-view="book">世界书</button>
        <button class="bsx-tab ${n==="memory"?"active":""}" type="button" role="tab" aria-selected="${n==="memory"?"true":"false"}" data-world-view="memory">世界记忆</button>
      </div>`:"",i=g.book?n==="memory"?`${a}<div class="bsx-mem-host" data-role="world-memory"></div>`:`${a}
      <div class="bsx-detail-head">
        <div><h3>${k(g.name)}</h3><span class="sub">世界资料 + 设定条目 · JSON 按 entries 对象写入</span></div>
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
          ${w("题材 / 类型","world-genre",typeof g.book.genre=="string"?g.book.genre:"",{placeholder:"修仙、现代、末世或自创题材"})}
          ${w("时代与舞台","world-era",typeof g.book.era=="string"?g.book.era:"",{placeholder:"例如：灵气复苏三百年后"})}
          ${w("基调与氛围","world-tone",typeof g.book.tone=="string"?g.book.tone:"",{placeholder:"例如：克制、悬疑、冷幽默"})}
          ${w("标签（逗号分隔）","world-tags",Array.isArray(g.book.tags)?g.book.tags.join("、"):"",{placeholder:"东方玄幻, 宗门"})}
        </div>
        ${w("一句话简介","world-summary",typeof g.book.summary=="string"?g.book.summary:"",{textarea:!0,rows:2})}
        <div class="bsx-field">
          <label>自定义字段</label>
          <div class="bsx-custom-rows" data-role="world-custom-rows">${Jt(Cr(g.book))}</div>
          <div><button class="bsx-btn" type="button" data-act="world-custom-add">+ 添加自定义字段</button></div>
        </div>
      </section>
      <p class="bsx-note">键名是条目 UID，值是世界书条目。可以直接改 JSON；保存前会校验对象结构。</p>
      <textarea class="bsx-json" id="bsx-world-json" name="world-json" aria-label="世界书 entries JSON" data-role="world-json" spellcheck="false">${k(JSON.stringify(g.book.entries||{},null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>世界书</h3><span class="sub">选择左侧世界书，或新建一本</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button></div></div>';if(e.innerHTML=J({kicker:"World",title:"世界书",count:`${t.length} 本`,rows:r,detail:i}),n==="memory"&&g.book&&g.name){let o=e.querySelector('[data-role="world-memory"]');o&&Se(o,{worldId:g.name,title:g.name})}}async function ue(e){e.innerHTML='<div class="bsx-loading">读取世界书…</div>',g.list=await v("api/worlds");let t=R(),r=!!t&&g.list.some(n=>n.name===t);if(r&&g.name!==t&&(g.name=t,g.book=null),g.name&&!g.list.some(n=>n.name===g.name)&&(g.book=null),!g.book&&g.list.length){let n=r?t:g.list[0].name;g.name=n,g.book=await v(`api/worlds/${encodeURIComponent(g.name)}`)}et(e)}function Nr(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target,n=r.closest("[data-world-view]");if(n&&e.contains(n)){g.view=n.dataset.worldView==="memory"?"memory":"book",et(e);return}let a=r.closest("[data-world]");if(a&&e.contains(a)){try{g.name=a.dataset.world||"",g.book=await v(`api/worlds/${encodeURIComponent(g.name)}`),et(e)}catch(o){c(y(o),!0)}return}let i=r.closest("[data-act]")?.dataset.act;if(i==="world-custom-add"&&g.book){let o=e.querySelector('[data-role="world-custom-rows"]');if(!o)return;o.querySelector(".bsx-custom-empty")?.remove(),o.insertAdjacentHTML("beforeend",Dt({key:"",value:"",note:""}));return}if(i==="world-custom-remove"&&g.book){let o=r.closest("[data-world-custom-row]"),l=o?.parentElement;o?.remove(),l&&!l.querySelector("[data-world-custom-row]")&&(l.innerHTML=Jt([]));return}if(i==="world-import")try{let o=await Be();if(!o)return;let l=await We(o),s=l&&typeof l=="object"&&!Array.isArray(l)?l:null,u=!!s&&!!s.entries&&typeof s.entries=="object"&&!Array.isArray(s.entries),m=s?u?s.entries:s:null;if(!m||typeof m!="object"||Array.isArray(m))throw new Error("世界书 JSON 必须是 { entries: {...} } 或条目对象");let E={};if(s&&u)for(let b of["genre","summary","era","tone","tags","custom_fields"])s[b]!==void 0&&(E[b]=s[b]);let T=o.name.replace(/\.json$/i,""),$=String(s?.name||T||"导入世界书").trim();if(g.list?.some(b=>b.name===$)&&!await z(`世界书「${$}」已存在，覆盖？`,{title:"覆盖世界书",confirmLabel:"覆盖"}))return;await q(`api/worlds/${encodeURIComponent($)}`,{...E,entries:m}),g.name=$,g.book={...E,entries:m},await ue(e),c(`世界书「${$}」已导入 ${Object.keys(m).length} 条`)}catch(o){c(`导入世界书失败：${y(o)}`,!0)}if(i==="world-export"&&g.name)try{await xe(`api/worlds/${encodeURIComponent(g.name)}/export`,Fe(g.name,"world"))}catch(o){c(`导出世界书失败：${y(o)}`,!0)}if(i==="world-new"){let o=await be({title:"新建世界书",message:"世界书名称（会作为文件名）",placeholder:"例如：主线世界",confirmLabel:"创建"});if(!o)return;try{let l=await q(`api/worlds/${encodeURIComponent(o.trim())}`,{entries:{}});g.name=l.name||o.trim(),g.book={entries:{}},await ue(e),c("世界书已创建")}catch(l){c(y(l),!0)}}if(i==="world-save"&&g.name)try{let o=ye(e,'[data-role="world-json"]')||"{}",l=JSON.parse(o);if(!l||typeof l!="object"||Array.isArray(l))throw new Error("entries 必须是对象");let u={...Ir(e,g.book||{}),entries:l};await B(`api/worlds/${encodeURIComponent(g.name)}`,u),g.book=u,await ue(e),c("世界书已保存")}catch(o){c(y(o),!0)}if(i==="world-delete"&&g.name){if(!await z(`删除世界书「${g.name}」？`,{title:"删除世界书",confirmLabel:"删除"}))return;try{await P("DELETE",`api/worlds/${encodeURIComponent(g.name)}`),g.name="",g.book=null,await ue(e),c("世界书已删除")}catch(o){c(y(o),!0)}}}))}var h={list:[],id:"",group:null,view:"detail"};function tt(e){let r=(h.list||[]).filter(u=>Q(u.world_id||"")),n=r.length?se(r,u=>u.world_id||"",u=>`
      <button class="bsx-row ${u.id===h.id?"active":""}" type="button" data-group="${k(u.id)}">
        <span class="bsx-avatar">${k(W(u.name))}</span>
        <span class="bsx-row-text"><b>${k(u.name||u.id)}</b><small>${k(String((u.members||[]).length))} 位成员</small></span>
      </button>`):R()?C(`${R()} 还没有群像`,"群像要在这场世界里成团；切换「全部世界」可以看其它世界，或回舞台用设定师生成。"):C("还没有群像","群像会结合多个角色生成；请先确认角色库里已有角色。"),a=!!h.id,i=a&&h.view==="memory"?"memory":"detail",o=a?`<div class="bsx-tabs" role="tablist" aria-label="群像详情">
        <button class="bsx-tab ${i==="detail"?"active":""}" type="button" role="tab" aria-selected="${i==="detail"?"true":"false"}" data-group-view="detail">群像配置</button>
        <button class="bsx-tab ${i==="memory"?"active":""}" type="button" role="tab" aria-selected="${i==="memory"?"true":"false"}" data-group-view="memory">群记忆</button>
      </div>`:"",l=`
      <div class="bsx-detail-head">
        <div><h3>${k(h.group?.name||h.id)}</h3><span class="sub">群像 · ${k(h.id)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="group-import">导入群像</button>
          <button class="bsx-btn" type="button" data-act="group-export">导出群像</button>
          <button class="bsx-btn danger" type="button" data-act="group-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="group-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">至少保留一位成员；成员是角色卡 id。群会话和聊天记录在舞台里管理；成员各自的记忆在角色的「记忆」页里。</p>
      <textarea class="bsx-json" id="bsx-group-json" name="group-json" aria-label="群像 JSON" data-role="group-json" spellcheck="false">${k(JSON.stringify(h.group||{},null,2))}</textarea>`,s=h.group?i==="memory"?`${o}<div class="bsx-mem-host" data-role="group-memory"></div>`:`${o}${l}`:'<div class="bsx-detail-head"><div><h3>群像</h3><span class="sub">选择左侧群像查看配置</span></div></div>';if(e.innerHTML=J({kicker:"Under World",title:"群像",count:R()?`${r.length} 组 · ${R()}`:`${r.length} 组`,rows:n,detail:s}),i==="memory"&&h.id){let u=e.querySelector('[data-role="group-memory"]');u&&Se(u,{groupId:h.id,title:h.group?.name||h.id})}}async function Ce(e){e.innerHTML='<div class="bsx-loading">读取群像…</div>',h.list=await v("api/groups"),h.id&&!h.list.some(t=>t.id===h.id)&&(h.group=null),!h.group&&h.list.length&&(h.id=h.list[0].id,h.group=await v(`api/groups/${encodeURIComponent(h.id)}`)),tt(e)}function jr(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target,n=r.closest("[data-group-view]");if(n&&e.contains(n)){h.view=n.dataset.groupView==="memory"?"memory":"detail",tt(e);return}let a=r.closest("[data-group]");if(a&&e.contains(a)){try{h.id=a.dataset.group||"",h.group=await v(`api/groups/${encodeURIComponent(h.id)}`),tt(e)}catch(o){c(y(o),!0)}return}let i=r.closest("[data-act]")?.dataset.act;if(i==="group-import")try{let o=await Be();if(!o)return;let l=await We(o),s=await q("api/groups/import",l);h.id=s.id||"",h.group=s,await Ce(e),c(`群像「${s.name||s.id}」已导入`)}catch(o){c(`导入群像失败：${y(o)}`,!0)}if(i==="group-export"&&h.id)try{await xe(`api/groups/${encodeURIComponent(h.id)}/export`,Fe(h.group?.name||h.id,"group"))}catch(o){c(`导出群像失败：${y(o)}`,!0)}if(i==="group-save"&&h.id)try{let o=ye(e,'[data-role="group-json"]')||"{}",l=JSON.parse(o);if(!l||typeof l!="object"||Array.isArray(l))throw new Error("群像必须是对象");if(!Array.isArray(l.members)||!l.members?.length)throw new Error("群像至少需要一个成员");h.group=await B(`api/groups/${encodeURIComponent(h.id)}`,l),await Ce(e),c("群像已保存")}catch(o){c(y(o),!0)}if(i==="group-delete"&&h.id){if(!await z(`删除群像「${h.group?.name||h.id}」？群会话会一起删除。`,{title:"删除群像",confirmLabel:"删除"}))return;try{await P("DELETE",`api/groups/${encodeURIComponent(h.id)}`),h.id="",h.group=null,await Ce(e),c("群像已删除")}catch(o){c(y(o),!0)}}}))}var U={quickReplies:[],regexRules:[]};function Ut(e){e.innerHTML=`
    <div class="bsx-two">
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>快捷回复</h3><span class="sub">${U.quickReplies.length} 条 · 填字或执行命令</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="quick-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / label / message / command / automation_id。command 为空时把 message 填进输入框；非空时按行执行：send / insert / regenerate / continue / swipe / toast / delay。automation_id 匹配世界书条目的 automationId 时，条目激活后自动执行。</p>
        <textarea class="bsx-json" id="bsx-quick-json" name="quick-json" aria-label="快捷回复 JSON" style="min-height:260px" data-role="quick-json" spellcheck="false">${k(JSON.stringify(U.quickReplies,null,2))}</textarea>
      </section>
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>正则规则</h3><span class="sub">${U.regexRules.length} 条 · 生成前后替换</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="regex-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / name / pattern / replacement / enabled / target / min_depth / max_depth / display_only / prompt_only / run_on_edit。target 可选 user_input / assistant / slash_command（旁白与斜杠命令消息）/ world_info / reasoning / both。depth 省略或为 0 时只改当前这条消息；填 3 表示连同最近三条历史一起改（只改送进 prompt 的副本，不动聊天文件）。display_only 设为 true 时后端完全不碰它，只在工作台渲染消息时执行——适合"把星号换成动作描写""把 OOC 隐藏起来"这类只想换个看法、不想改存档的规则。prompt_only 设为 true 时只在拼提示词时生效（世界书正文、送进 prompt 的历史/当前输入副本；target=world_info 时 atDepth 条目还会按 min_depth/max_depth 过滤条目深度），不改落盘正文与显示。run_on_edit 设为 true 时，用户编辑已保存消息并保存后会重新套用这条规则；默认 false（编辑保存不改写用户输入的内容）。</p>
        <textarea class="bsx-json" id="bsx-regex-json" name="regex-json" aria-label="正则规则 JSON" style="min-height:260px" data-role="regex-json" spellcheck="false">${k(JSON.stringify(U.regexRules,null,2))}</textarea>
      </section>
    </div>`}async function Ar(e){e.innerHTML='<div class="bsx-loading">读取快捷回复与正则…</div>';let[t,r]=await Promise.all([v("api/quick-replies"),v("api/regex-rules")]);U.quickReplies=t||[],U.regexRules=r||[],Ut(e)}function Or(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target.closest("[data-act]")?.dataset.act;if(r!=="quick-save"&&r!=="regex-save")return;let n=r==="quick-save";try{let a=ye(e,`[data-role="${n?"quick":"regex"}-json"]`)||"[]",i=JSON.parse(a);if(!Array.isArray(i))throw new Error("必须是数组");await B(n?"api/quick-replies":"api/regex-rules",i),n?U.quickReplies=i:U.regexRules=i,Ut(e),c("已保存")}catch(a){c(y(a),!0)}}))}var rt={data:null};function zr(e){let t=rt.data?.extensions||[],r=rt.data?.summary||{},n=t.length?t.map(a=>`
      <article class="bsx-ext ${a.enabled?"":"off"}">
        <header>
          <div><b>${k(a.label||a.id)}</b><br><code>${k(a.id)}</code> <span class="bsx-tag">${a.builtin?"内置":"外部"}</span></div>
          <button class="bsx-btn ${a.enabled?"":"primary"}" type="button" data-ext="${k(a.id)}" data-enabled="${a.enabled?"1":"0"}">${a.enabled?"停用":"启用"}</button>
        </header>
        <p>${k(a.description||"")}</p>
        <div class="meta">${(a.endpoints||[]).map(i=>`<span class="bsx-tag">${k(i)}</span>`).join("")}</div>
      </article>`).join(""):C("没有已注册扩展","扩展通过插件接入，当前环境还没有已注册的扩展。");e.innerHTML=`
    <div class="bsx-detail-head">
      <div><h3>扩展</h3><span class="sub">${k(String(r.enabled??""))} 启用 / ${k(String(r.total??t.length))} 总计 · 改动即时生效</span></div>
      <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="ext-reload">重新扫描 data/extensions</button></div>
    </div>
    <div class="bsx-ext-grid">${n}</div>`}async function nt(e){e.innerHTML='<div class="bsx-loading">读取扩展…</div>',rt.data=await v("api/extensions"),zr(e)}function qr(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target;if(r.closest("[data-act]")?.dataset.act==="ext-reload"){try{await q("api/extensions/reload",{}),await nt(e),c("扩展清单已重新扫描")}catch(o){c(y(o),!0)}return}let a=r.closest("[data-ext]");if(!a||!e.contains(a))return;let i=a.dataset.enabled==="1";try{await q(`api/extensions/${encodeURIComponent(a.dataset.ext||"")}`,{enabled:!i}),await nt(e),c(i?"扩展已停用":"扩展已启用")}catch(o){c(y(o),!0)}}))}var Br=e=>({characters:e.querySelector("#panel-characters"),worlds:e.querySelector("#panel-worlds"),scene:e.querySelector("#panel-scene"),lore:e.querySelector("#panel-lore"),groups:e.querySelector("#panel-groups"),actions:e.querySelector("#panel-actions"),extensions:e.querySelector("#panel-extensions")}),Xe={characters:Ze,worlds:ue,scene:Wt,lore:Ct,groups:Ce,actions:Ar,extensions:nt},Wr={characters:Hr,worlds:Nr,scene:Ft,lore:()=>{},groups:jr,actions:Or,extensions:qr};function La(e,{tab:t="worlds",onTabChange:r}={}){if(!e)throw new Error("mountBackstage: root is required");ft();let n=Br(e);for(let[l,s]of Object.entries(n)){if(!s)throw new Error(`mountBackstage: missing panel-${l}`);Wr[l](s)}let a={tab:n[t]?t:"worlds"};function i(l){let s=n[l]?l:"worlds";a.tab=s;let u=n[s];if(!u)return s;e.querySelectorAll("[data-tab]").forEach(T=>{T.classList.toggle("active",T.dataset.tab===s)}),Object.entries(n).forEach(([T,$])=>{$&&($.hidden=T!==s)});let m=e.querySelector(`[data-tab="${s}"] span`)?.textContent?.trim()||e.querySelector(`[data-tab="${s}"]`)?.textContent?.trim()||"",E=e.querySelector("#crumb");return E&&(E.textContent=m),r?.(s),Promise.resolve(Xe[s](u)).catch(T=>{u.innerHTML=le(T),c(y(T),!0)}),s}e.querySelectorAll("[data-tab]").forEach(l=>{l.addEventListener("click",()=>i(l.dataset.tab||""))});let o=e.querySelector("#bsWorldScope");return ut().then(l=>{o&&gt(o,l)}).catch(l=>console.warn("世界列表读取失败，作用域选择器未渲染",l)),window.addEventListener(ze,()=>{let l=n[a.tab];l&&Promise.resolve(Xe[a.tab](l)).catch(s=>{l.innerHTML=le(s),c(y(s),!0)})}),v("api/server").then(l=>{let s=e.querySelector("#serverModel"),u=e.querySelector("#serverData");s&&(s.textContent=l.model||"—"),u&&(u.textContent=l.data_dir||"—")}).catch(l=>console.warn("后台 server 信息读取失败",l)),v("api/settings").then(l=>{let s=e.querySelector("#adminProviderName"),u=e.querySelector("#tokenizerName");s&&(s.textContent=je(l.provider,l.api_base)),u&&(u.textContent=l.services?.embedding_model||"hash")}).catch(l=>console.warn("后台 settings 信息读取失败",l)),i(a.tab),{setTab:i,getTab:()=>a.tab,reload:()=>{let l=n[a.tab];return l?Xe[a.tab](l):Promise.resolve()}}}export{La as mountBackstage};
