var re={agentContext:"dimworld:agent-context",agentDraftsChanged:"dimworld:agent-drafts-changed",agentRoleChanged:"dimworld:agent-role-changed",characterAvatarChanged:"dimworld:character-avatar-changed",characterAssetsChanged:"dimworld:character-assets-changed",chatLoaded:"dimworld:chat-loaded",closeCreator:"dimworld:close-creator",composerModeChanged:"dimworld:composer-mode-changed",creatorClosed:"dimworld:creator-closed",creatorOpened:"dimworld:creator-opened",expressionStyleChanged:"dimworld:expression-style-changed",groupSession:"dimworld:group-session",openAgent:"dimworld:open-agent",openCreator:"dimworld:open-creator",sceneChanged:"dimworld:scene-changed",sceneChatsChanged:"dimworld:scene-chats-changed",switchScene:"dimworld:switch-scene",themechange:"dimworld:themechange",toggleBrowser:"dimworld:toggle-browser",usageRefresh:"dimworld:usage-refresh",worldInfoActivated:"dimworld:world-info-activated"};function H(e){return String(e??"").replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;").replace(/'/g,"&#39;")}function se(e){return H(e).replace(/`/g,"&#96;")}var fe=class{constructor(t){this.value=t}toString(){return this.value}};function ut(e){return e instanceof fe?e.value:Array.isArray(e)?e.map(ut).join(""):e==null||e===!1||e===!0?"":H(e)}function ae(e,...t){let r=e[0]??"";for(let a=0;a<t.length;a+=1)r+=ut(t[a]),r+=e[a+1]??"";return new fe(r)}var ne=null,I=null,Fe=null;function pr(){if(ne)return ne;let e=document.createElement("div");return e.className="modal-backdrop",e.id="dialogOverlay",e.hidden=!0,e.innerHTML=`
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="dialogTitle" tabindex="-1">
      <div class="modal-head"><h3 id="dialogTitle"></h3></div>
      <div class="modal-body" id="dialogBody"></div>
      <div class="modal-foot">
        <button class="ghost-btn" id="dialogCancel" type="button">取消</button>
        <button class="send-btn" id="dialogConfirm" type="button">确认</button>
      </div>
    </div>`,document.body.append(e),e.addEventListener("click",t=>{t.target===e&&I?.finish(!1)}),e.querySelector("#dialogCancel")?.addEventListener("click",()=>I?.finish(!1)),e.querySelector("#dialogConfirm")?.addEventListener("click",()=>I?.finish(!0)),window.addEventListener("keydown",t=>{if(!(!I||!ne||ne.hidden)){if(t.key==="Escape"){t.preventDefault(),t.stopPropagation(),I.finish(!1);return}if(t.key==="Tab"){let r=ne.querySelector(".modal");if(!r)return;let a=[...r.querySelectorAll("input, textarea, button:not([disabled])")].filter(o=>o.getClientRects().length>0);if(!a.length)return;t.preventDefault();let n=a.indexOf(document.activeElement),i=t.shiftKey?n<=0?a.length-1:n-1:n<0||n===a.length-1?0:n+1;a[i].focus();return}if(t.key==="Enter"&&I.kind==="text"&&I.input){if(I.input instanceof HTMLTextAreaElement&&!t.ctrlKey&&!t.metaKey)return;t.preventDefault(),t.stopPropagation(),I.finish(!0)}}},!0),ne=e,e}function pt(e,t,r,a,n,i,o){let s=pr(),l=s.querySelector("#dialogTitle"),c=s.querySelector("#dialogBody"),d=s.querySelector("#dialogCancel"),y=s.querySelector("#dialogConfirm");if(!l||!c||!d||!y){o(!1);return}Fe=document.activeElement instanceof HTMLElement?document.activeElement:null,l.textContent=t,c.innerHTML=r,d.textContent="取消",y.textContent=a,y.classList.toggle("danger",n),s.hidden=!1;let S={kind:e,input:c.querySelector("#dialogText")||void 0,finish:m=>{if(I!==S)return;I=null,m&&i(s),s.hidden=!0;let f=Fe;Fe=null,f&&f.isConnected&&!f.closest("[inert]")&&f.focus({preventScroll:!0}),o(m)}};I=S;let v=S.input||y;setTimeout(()=>{I===S&&(v.focus(),S.input instanceof HTMLInputElement&&S.input.select())},30)}function F(e,t={}){return new Promise(r=>{pt("confirm",t.title||"请确认",`<p class="dialog-message">${H(e)}</p>`,t.confirmLabel||"确认",t.danger!==!1,()=>{},a=>r(a))})}function xe(e){return new Promise(t=>{let r=null,a=e.multiline?`<textarea id="dialogText" rows="4" placeholder="${se(e.placeholder||"")}">${H(e.defaultValue||"")}</textarea>`:`<input id="dialogText" type="text" value="${se(e.defaultValue||"")}" placeholder="${se(e.placeholder||"")}">`,n=`${e.message?`<p class="dialog-message">${H(e.message)}</p>`:""}<div class="field"><div class="field-head"><span class="field-label">${H(e.title)}</span></div>${a}</div>`;pt("text",e.title,n,e.confirmLabel||"确认",!1,i=>{r=(i.querySelector("#dialogText")?.value||"").trim()},i=>t(i?r:null))})}var br=(()=>{let e=location.pathname.replace(/\/[^/]*$/,"");return e==="/"?"":e.replace(/\/$/,"")})();function $(e){if(e instanceof Error)return e.message;if(typeof e=="string")return e;try{return JSON.stringify(e)}catch{return String(e)}}function A(e){return`${br}/${e}`.replace(/\/{2,}/g,"/")}var ye="dimworld_token";(()=>{try{let e=new URL(location.href),t=e.searchParams.get("token");if(!t||!t.trim())return;localStorage.setItem(ye,t.trim()),e.searchParams.delete("token"),history.replaceState(null,"",`${e.pathname}${e.search}${e.hash}`)}catch{}})();function le(){try{return localStorage.getItem(ye)||""}catch{return""}}function N(e={}){let t=le();if(!t)return e;let r=new Headers(e.headers||{});return r.set("x-dimworld-token",t),{...e,headers:r}}function gr(){try{localStorage.removeItem(ye)}catch{}}async function ze(){let e=await xe({title:"访问令牌",message:"这个服务开启了访问令牌校验。请输入访问令牌（启动参数 --token 或环境变量 DIMWORLD_TOKEN）：",placeholder:"访问令牌",confirmLabel:"保存"});if(!e)return!1;try{localStorage.setItem(ye,e)}catch{}return!0}function Q(e){let t=A(e),r=le();if(!r)return t;let a=t.includes("?")?"&":"?";return`${t}${a}token=${encodeURIComponent(r)}`}async function we(e,t=""){let r=/^https?:\/\//i.test(e)?e:A(e),a=new URL(r,location.href).origin===location.origin,n=a?N():{},i=await fetch(r,n);if(i.status===401&&a){if(!le()&&!await ze())throw new Error("需要访问令牌");i=await fetch(r,N())}if(!i.ok){let c=`${i.status} ${i.statusText}`;try{let d=await i.json();typeof d.error=="string"&&d.error&&(c=d.error)}catch{}throw new Error(c)}let o=await i.blob(),s=URL.createObjectURL(o),l=document.createElement("a");l.href=s,l.download=t||"",l.rel="noopener",document.body.append(l),l.click(),l.remove(),setTimeout(()=>URL.revokeObjectURL(s),6e4)}typeof document<"u"&&document.addEventListener("click",e=>{let t=e.target;if(!(t instanceof Element))return;let r=t.closest("a[href]");if(!r||r.target==="_blank"||r.hasAttribute("data-no-fetch"))return;let a;try{a=new URL(r.href,location.href)}catch{return}a.origin===location.origin&&/\/(export|download)(\/|$)/.test(a.pathname)&&(e.preventDefault(),we(a.href,r.getAttribute("download")||"").catch(n=>b(`下载失败：${$(n)}`,!0)))},!0);async function fr(e,t={}){let r=await fetch(A(e),N(t));return r.status!==401||!le()&&!await ze()||(r=await fetch(A(e),N(t)),r.status!==401)||(gr(),!await ze())?r:fetch(A(e),N(t))}async function bt(e,t={}){let r=await fr(e,t);if(!r.ok){let a=`${r.status} ${r.statusText}`;try{let n=await r.json();typeof n.error=="string"&&n.error&&(a=n.error)}catch{}throw new Error(a)}return{data:await r.json(),response:r}}async function T(e,t={}){return(await bt(e,t)).data}function gt(e,t,r){let a=new Headers(r.headers||{});return a.has("content-type")||a.set("content-type","application/json"),{...r,method:e,headers:a,body:JSON.stringify(t??{})}}function O(e,t=void 0,r={}){return T(e,gt("POST",t,r))}function z(e,t=void 0,r={}){return T(e,gt("PUT",t,r))}document.addEventListener("error",e=>{let t=e.target;if(!(t instanceof HTMLImageElement)||!t.classList.contains("avatar")&&!t.classList.contains("msg-avatar"))return;t.hidden=!0;let r=t.nextElementSibling;r instanceof HTMLElement&&r.classList.contains("avatar-fallback")&&(r.hidden=!1)},!0);function B(e){return Array.from(String(e||"?").trim())[0]||"?"}var he={openai:"OpenAI",deepseek:"DeepSeek",moonshot:"Moonshot",openrouter:"OpenRouter",mistralai:"Mistral",groq:"Groq",xai:"xAI",fireworks:"Fireworks",siliconflow:"SiliconFlow",custom:"自定义 / 本地",claude:"Anthropic Claude",makersuite:"Google Gemini","text-generation-webui":"Text Generation WebUI",koboldai:"KoboldAI"};function Pe(e,t=""){let r=String(e||"").trim().toLowerCase(),a=String(t||"").trim();return r==="custom"||r==="openai"&&a&&!/^https:\/\/api\.openai\.com(?:\/|$)/i.test(a)?he.custom:he[r]||String(e||"")||he.custom}var mt=0;function b(e,t=!1){let r=document.getElementById("toast");r&&(r.textContent=e,r.classList.toggle("error",t),r.hidden=!1,clearTimeout(mt),mt=setTimeout(()=>{r.hidden=!0},t?4200:2400))}var xr=H,ht="cysj.admin.world",We="admin-scope-change",W={world:hr()};function hr(){try{return localStorage.getItem(ht)||""}catch{return""}}function R(){return W.world}function ft(e){W.world=e||"";try{localStorage.setItem(ht,W.world)}catch{}window.dispatchEvent(new CustomEvent(We))}function Y(e){return!W.world||(e||"")===W.world}var ve=[];async function yt(){if(ve.length)return ve;let e=await T("api/worlds");return ve=(Array.isArray(e)?e:[]).map(t=>String(t.name||"")).filter(Boolean),ve}var Be={},xt=!1;async function wt(){if(xt)return;xt=!0;let[e,t]=await Promise.all([T("api/actors").catch(()=>[]),T("api/groups").catch(()=>[])]);for(let r of Array.isArray(e)?e:[])r?.id&&(Be[`character:${r.id}`]=r.world_id||"");for(let r of Array.isArray(t)?t:[])r?.id&&(Be[`group:${r.id}`]=r.world_id||"")}function vt(e,t){return Be[`${e}:${t}`]||""}function yr(e,t){return`<div class="bsx-world-head"><span>${xr(e||"未归属世界")}</span><em>${t}</em></div>`}function ce(e,t,r){let a=e.filter(i=>Y(t(i)));if(!a.length)return"";if(W.world)return a.map(r).join("");let n=new Map;for(let i of a){let o=t(i)||"未归属世界",s=n.get(o);s?s.push(i):n.set(o,[i])}return[...n.entries()].sort((i,o)=>o[1].length-i[1].length||i[0].localeCompare(o[0],"zh")).map(([i,o])=>yr(i,o.length)+o.map(r).join("")).join("")}function kt(e,t){let r=ae`<option value="">全部世界</option>${t.map(n=>ae`<option value="${n}">${n}</option>`)}`;e.innerHTML=ae`
    <label class="bs-scope-field">
      <span>当前世界</span>
      <select id="bsWorldScopeSelect" aria-label="选择后台作用域世界">${r}</select>
    </label>`;let a=e.querySelector("#bsWorldScopeSelect");a&&(t.includes(W.world)?a.value=W.world:W.world&&ft(""),a.addEventListener("change",()=>ft(a.value)))}var q=H,wr=`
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

`;function $t(){if(document.getElementById("backstageRuntimeStyle"))return;let e=document.createElement("style");e.id="backstageRuntimeStyle",e.textContent=wr,document.head.append(e)}async function D(e,t,r){let a={},n={method:e,headers:a};r!==void 0&&(a["content-type"]="application/json",n.body=JSON.stringify(r));let i=await fetch(A(t),N(n));if(!i.ok){let o=`${i.status} ${i.statusText}`;try{o=(await i.json()).error||o}catch{}throw new Error(o)}return i.status===204?null:i.json()}function U({kicker:e,title:t,count:r,rows:a,detail:n}){return`
    <div class="bsx">
      <aside class="bsx-list">
        <div class="bsx-head">
          <div><div class="eyebrow">${q(e)}</div><h2>${q(t)}</h2></div>
          <div class="bsx-count">${q(r)}</div>
        </div>
        <div class="bsx-rows">${a}</div>
      </aside>
      <section class="bsx-detail">${n}</section>
    </div>`}function h(e,t,r,{textarea:a=!1,rows:n=3,type:i="text",placeholder:o=""}={}){let s=q(r??""),l=`bsx-${t}`;return a?`<div class="bsx-field"><label for="${l}">${q(e)}</label><textarea id="${l}" name="${q(t)}" rows="${n}">${s}</textarea></div>`:`<div class="bsx-field"><label for="${l}">${q(e)}</label><input id="${l}" name="${q(t)}" type="${q(i)}" value="${s}" placeholder="${q(o)}" autocomplete="off" /></div>`}function ke(e){let t=Number(e);return!Number.isFinite(t)||t<=0?"—":new Date(t).toLocaleString("zh-CN",{hour12:!1})}function Je(){return new Promise(e=>{let t=document.createElement("input");t.type="file",t.accept="application/json,.json",t.hidden=!0,t.addEventListener("change",()=>{let r=t.files?.[0]||null;t.remove(),e(r)}),t.addEventListener("cancel",()=>{t.remove(),e(null)}),document.body.appendChild(t),t.click()})}async function Ue(e){let t=await e.text();try{return JSON.parse(t)}catch(r){throw new Error(`JSON 解析失败：${$(r)}`)}}function Ke(e,t){return`${String(e||"").trim().replace(/[\\/:*?"<>|]+/g,"-").slice(0,80)||t}.json`}function $e(e,t){let r=e.querySelector(t);return r instanceof HTMLInputElement||r instanceof HTMLTextAreaElement||r instanceof HTMLSelectElement?r.value:""}function C(e,t=""){return`<div class="bsx-empty"><b>${q(e)}</b>${t?`<span>${q(t)}</span>`:""}</div>`}function de(e){return`<div class="bsx-error">读取失败：${q($(e))}</div>`}function Se(e){let t=Q(`api/characters/${encodeURIComponent(e)}/avatar`);return`${t}${t.includes("?")?"&":"?"}v=${Date.now()}`}function Ge(e){return String(e||"").split(/\r?\n/).map(t=>t.trim()).filter(Boolean)}function Ee(e,t){let r=String(e||"").trim();if(!r)return t;try{return JSON.parse(r)}catch(a){throw new Error(`JSON 格式错误：${$(a)}`)}}var De=["alloy","echo","fable","onyx","nova","shimmer"];function St(e){let t=e&&!De.includes(e)?[e,...De]:De;return['<option value="">跟随全局</option>'].concat(t.map(r=>`<option value="${r}"${r===e?" selected":""}>${r}</option>`)).join("")}async function Te(e,t=1024){if(!e||!/^image\//.test(e.type))throw new Error("请选择图片文件");let r=URL.createObjectURL(e);try{let a=await new Promise((l,c)=>{let d=new Image;d.onload=()=>l(d),d.onerror=()=>c(new Error("图片读取失败")),d.src=r}),n=Math.min(1,t/Math.max(a.naturalWidth,a.naturalHeight)),i=document.createElement("canvas");i.width=Math.max(1,Math.round(a.naturalWidth*n)),i.height=Math.max(1,Math.round(a.naturalHeight*n));let o=i.getContext("2d");if(!o)throw new Error("浏览器无法处理图片");o.drawImage(a,0,0,i.width,i.height);let s=await new Promise(l=>i.toBlob(l,"image/png"));if(!s)throw new Error("图片转 PNG 失败");return s}finally{URL.revokeObjectURL(r)}}var V=H,oe={scopes:null,groupIds:null},Et=new Map;function vr(e){let t=Et.get(e);return t||(t={scopeKey:"",status:"",records:[],record:null,isNew:!1,graph:null,showGraph:!1,loadedFor:""},Et.set(e,t)),t}function kr(e){return e.characterId?`character:${e.characterId}`:e.worldId?`world:${e.worldId}`:`group:${e.groupId||""}`}function $r(e,t){return e?t.characterId?String(e.character_id||"")===t.characterId:t.worldId?e.type==="world"&&String(e.world_id||"")===t.worldId:t.groupId?e.type==="group"&&String(e.group_id||"")===t.groupId:!1:!1}async function _t(e=!1){if(oe.scopes&&!e)return;let[t,r]=await Promise.all([T("api/memory/overview?all=true"),T("api/groups").catch(()=>null)]);oe.scopes=t.scopes||[],oe.groupIds=r?new Set(r.map(a=>a.id)):null}function X(e){let t={character:0,chat:1,group_member:2,group:0,world:0};return(oe.scopes||[]).filter(r=>!(!$r(r.scope,e)||r.scope.type==="group_member"&&oe.groupIds&&r.scope.group_id&&!oe.groupIds.has(String(r.scope.group_id)))).sort((r,a)=>(t[r.scope.type]??9)-(t[a.scope.type]??9))}function Ht(e,t){let r=new URLSearchParams;r.set("scope_type",e.type);for(let a of["character_id","chat_id","group_id","world_id"]){let n=e[a];typeof n=="string"&&n&&r.set(a,n)}return t&&r.set("status",t),r.toString()}function Sr(e){return{active:"有效",superseded:"已被取代",archived:"已归档"}[e||""]||e||"有效"}function Tt(e){if(!e)return"";let t=new Date(Number(e));if(Number.isNaN(t.getTime()))return"";let r=a=>String(a).padStart(2,"0");return`${t.getFullYear()}-${r(t.getMonth()+1)}-${r(t.getDate())}T${r(t.getHours())}:${r(t.getMinutes())}`}function Mt(e){let t=String(e||"").trim();if(!t)return null;let r=Date.parse(t);return Number.isFinite(r)?r:null}function Vt(e,t){return t.find(r=>JSON.stringify(r.scope)===e.scopeKey)||null}function Lt(e,t){let r=e.scope,a=` ${e.count??0}`;if(r.type==="character")return`个人${a}`;if(r.type==="group")return`群共享${a}`;if(r.type==="world")return`世界共享${a}`;if(r.type==="chat")return`会话${t&&e.label?` · ${e.label}`:""}${a}`;if(r.type==="group_member"){let n=String(e.label||"群像"),i=n.indexOf("@");return`${i>=0?n.slice(i+1).trim():n}${a}`}return`${e.label||r.type}${a}`}function Er(e){return{relationship:"#b85c5c",task:"#b08948",item:"#5c8b6a",event:"#6b6f9e",state:"#7b6a9e",entity:"#8a7a66",character:"#3d3a34"}[e]||"#7d776d"}function Tr(e){let t=e.nodes||[];if(t.length<=1)return'<div class="bsx-note">这个作用域还没有足够的记忆画图。</div>';let r=760,a=420,n=r/2,i=a/2,o=t.filter(m=>m.kind!=="character"&&m.kind!=="entity"),s=t.filter(m=>m.kind==="entity"),l=new Map;o.forEach((m,f)=>{let M=Math.PI*2*f/Math.max(1,o.length)-Math.PI/2;l.set(m.id,{x:n+Math.cos(M)*135,y:i+Math.sin(M)*135})});let c=new Map;s.forEach((m,f)=>{let M=Math.PI*2*f/Math.max(1,s.length)-Math.PI/2+.18;c.set(m.id,{x:n+Math.cos(M)*235,y:i+Math.sin(M)*235})});let d=m=>m==="root"?{x:n,y:i}:l.get(m)||c.get(m)||{x:n,y:i},y=(e.edges||[]).map(m=>{let f=d(m.source),M=d(m.target),_=m.kind==="subject";return`<g><line x1="${f.x}" y1="${f.y}" x2="${M.x}" y2="${M.y}" stroke="${_?"rgba(61,58,52,.22)":"rgba(61,58,52,.42)"}" stroke-width="${_?1:1.6}"><title>${V(m.label)}</title></line></g>`}).join(""),S=t.map(m=>{let f=d(m.id),M=m.id==="root",_=M?34:m.kind==="entity"?20:23,P=Er(m.kind),J=V(m.label.length>12?`${m.label.slice(0,12)}…`:m.label);return`<g class="bsx-graph-node"${m.record_id?` data-mem-graph-record="${V(m.record_id)}"`:""} transform="translate(${f.x} ${f.y})" style="cursor:${m.record_id?"pointer":"default"}">
      <circle r="${_}" fill="${P}" opacity="${M?.95:.82}" stroke="rgba(255,255,255,.7)" stroke-width="2"><title>${V(m.detail||m.label)}</title></circle>
      <text y="${_+15}" text-anchor="middle" font-size="${M?13:11}" fill="#3d3a34">${J}</text>
    </g>`}).join("");return`<div class="bsx-note" style="display:flex;justify-content:space-between;gap:10px;align-items:center"><span>${["relationship","task","item","event","state","fact"].map(m=>`${{relationship:"关系",task:"任务",item:"物品",event:"事件",state:"状态",fact:"事实"}[m]} ${e.counts[m]||0}`).join(" · ")}</span><span class="dim">点节点跳到对应记忆</span></div>
    <div style="overflow:auto;border:1px solid var(--line);border-radius:14px;background:rgba(255,255,255,.35);margin-bottom:12px">
      <svg viewBox="0 0 ${r} ${a}" style="width:100%;min-width:560px;display:block">${y}${S}</svg>
    </div>`}function Mr(e,t,r){let a=["fact","event","relationship","promise","preference","secret","world_state","summary"],n=[["active","有效"],["superseded","已被取代"],["archived","已归档"]],i=(e.audit||[]).slice(-6).reverse();return`
    <form class="bsx-form" data-form="memory" autocomplete="off" style="margin-top:12px;padding-top:12px;border-top:1px dashed var(--line)">
      <div class="bsx-detail-head">
        <div><h3>${V(t?"新增记忆":"编辑记忆")}</h3><span class="sub">${V(e.id||"尚未保存")}</span></div>
        <div class="bsx-actions">
          ${t?"":`<button class="bsx-btn" type="button" data-act="mem-archive">${e.status==="archived"?"恢复":"归档"}</button>`}
          ${t?"":'<button class="bsx-btn danger" type="button" data-act="mem-purge">隐私删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-grid">
        <div class="bsx-field"><label for="bsx-memory-kind">类型</label><select id="bsx-memory-kind" name="kind">${a.map(o=>`<option value="${o}" ${e.kind===o?"selected":""}>${o}</option>`).join("")}</select></div>
        <div class="bsx-field"><label for="bsx-memory-status">状态</label><select id="bsx-memory-status" name="status">${n.map(([o,s])=>`<option value="${o}" ${(e.status||"active")===o?"selected":""}>${s}</option>`).join("")}</select></div>
        ${h("主体","subject",e.subject||"")}
        ${h("重要度 0-100","importance",e.importance??50,{type:"number"})}
        ${h("可信度 0-1","confidence",e.confidence??.8,{type:"number"})}
        ${h("生效开始","valid_from_ms",Tt(e.valid_from_ms),{type:"datetime-local"})}
        ${h("生效结束","valid_to_ms",Tt(e.valid_to_ms),{type:"datetime-local"})}
        <div class="bsx-field"><label for="bsx-memory-visibility">可见性</label><select id="bsx-memory-visibility" name="visibility">${[["shared","shared · 作用域内公开"],["private","private · 指定角色"],["faction","faction · 指定阵营/角色"],["character_only","character_only · 仅所属角色"]].map(([o,s])=>`<option value="${o}" ${(e.visibility||"shared")===o?"selected":""}>${s}</option>`).join("")}</select></div>
        ${h("可见角色/阵营（逗号分隔）","visible_to",(e.visible_to||[]).join(", "),{placeholder:"lyra, night-watch"})}
      </div>
      ${h("正文","text",e.text||"",{textarea:!0,rows:5})}
      ${h("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      ${h("覆盖的旧记忆 id（逗号分隔）","supersedes",(e.supersedes||[]).join(", "))}
      ${h("来源 source（JSON，可修正）","source",JSON.stringify(e.source||{},null,2),{textarea:!0,rows:4})}
      <p class="bsx-note">所属作用域 ${V(r?`${r.type}${r.group_id?` · 群 ${r.group_id}`:""}`:"—")}。有效期留空表示永久有效；归档记录保留审计但不再召回。</p>
      <p class="bsx-note">现实时钟 created_at ${V(ke(e.created_at_ms))} · updated_at ${V(ke(e.updated_at_ms))}。</p>
      ${i.length?`<div class="bsx-note"><b>最近审计</b>${i.map(o=>`<div>${V(o.action)} · ${V(o.actor||"system")} · ${V(ke(o.at_ms))}${o.note?` · ${V(o.note)}`:""}</div>`).join("")}</div>`:""}
    </form>`}function Rt(e,t){if(e.scopeKey&&t.some(a=>JSON.stringify(a.scope)===e.scopeKey))return;let r=t.find(a=>Number(a.count||0)>0)||t[0];e.scopeKey=r?JSON.stringify(r.scope):"",e.record=null,e.isNew=!1,e.graph=null,e.showGraph=!1}function Z(e,t,r,a){if(!a.length){e.innerHTML=C(t.characterId?"这个角色还没有记忆作用域":t.worldId?"这本世界书还没有世界记忆作用域":"这个群像还没有群记忆","先在舞台里聊几句，长期记忆会按作用域沉淀在这里。");return}let n=Vt(r,a),i=n?.scope||null,o=a.length===1,s=o?"":`
    <div class="bsx-chips" role="tablist" aria-label="记忆作用域">
      ${a.map(v=>`
        <button class="bsx-chip ${JSON.stringify(v.scope)===r.scopeKey?"active":""}" type="button" role="tab" aria-selected="${JSON.stringify(v.scope)===r.scopeKey?"true":"false"}" data-mem-scope="${V(JSON.stringify(v.scope))}">${V(Lt(v,o))}</button>`).join("")}
    </div>`,l=r.records||[],c=[["","全部状态"],["active","有效"],["superseded","已被取代"],["archived","已归档"]],d=l.length?l.map(v=>`
      <button class="bsx-card ${r.record?.id===v.id?"active":""}" type="button" data-mem-record="${V(v.id)}" style="text-align:left;width:100%;cursor:pointer">
        <header><b>${V(v.kind||"fact")}</b><span>${V(String(v.importance??0))} 重要度 · ${V(Sr(v.status))}</span></header>
        <p>${V(v.text||"")}</p>
        <div class="meta">${(v.tags||[]).map(m=>`<span class="bsx-tag">${V(m)}</span>`).join("")}${v.audit?.length?`<span class="bsx-tag">审计 ${v.audit.length}</span>`:""}</div>
      </button>`).join(""):C("这个作用域还没有记忆","聊过几句后，长期记忆会沉淀在这里，可检查、编辑或删除。"),y=r.record?Mr(r.record,r.isNew,i):'<p class="bsx-note">选择一条记忆进行编辑，或新增一条。</p>',S=t.characterId?`记忆${t.title?` · ${t.title}`:""}`:t.worldId?`世界记忆${t.title?` · ${t.title}`:""}`:`群记忆${t.title?` · ${t.title}`:""}`;e.innerHTML=`
    <div class="bsx-detail-head">
      <div><h3>${V(S)}</h3><span class="sub">${V(n?`${o?n.label||n.scope.type:Lt(n,!1).replace(/\s\d+$/,"")}`:"记忆")} · 按作用域隔离 · 有有效期 · 归档不物理删除</span></div>
      <div class="bsx-actions">
        <select class="bsx-select" data-mem-status aria-label="按状态筛选">${c.map(([v,m])=>`<option value="${v}" ${r.status===v?"selected":""}>${m}</option>`).join("")}</select>
        <button class="bsx-btn" type="button" data-act="mem-graph">${r.showGraph?"收起图谱":"看图谱"}</button>
        <button class="bsx-btn primary" type="button" data-act="mem-new">新增记忆</button>
      </div>
    </div>
    ${s}
    ${r.showGraph&&r.graph?Tr(r.graph):""}
    <div class="bsx-cards">${d}</div>
    ${y}`}async function ue(e,t,r){await _t(!0);let a=X(t);Rt(r,a),await Ct(r,a),Z(e,t,r,a)}async function Ct(e,t){let r=Vt(e,t);if(!r){e.records=[],e.loadedFor="";return}let a=await T(`api/memory?${Ht(r.scope,e.status)}`);e.records=a.records||[],e.loadedFor=`${e.scopeKey}|${e.status}`}function Lr(e,t,r){if(e.dataset.memBound)return;e.dataset.memBound="1";let a=()=>{try{return r.scopeKey?JSON.parse(r.scopeKey):null}catch{return null}};e.addEventListener("click",async n=>{let i=n.target,o=i.closest("[data-mem-scope]");if(o&&e.contains(o)){try{r.scopeKey=o.dataset.memScope||"",r.record=null,r.isNew=!1,r.graph=null,r.showGraph=!1,r.loadedFor="",await ue(e,t,r)}catch(d){b($(d),!0)}return}let s=i.closest("[data-mem-record]");if(s&&e.contains(s)){r.record=r.records.find(d=>d.id===s.dataset.memRecord)||null,r.isNew=!1,Z(e,t,r,X(t));return}let l=i.closest("[data-mem-graph-record]");if(l&&e.contains(l)){r.record=r.records.find(d=>d.id===l.dataset.memGraphRecord)||null,r.isNew=!1,r.record&&Z(e,t,r,X(t));return}let c=i.closest("[data-act]")?.dataset.act;if(c==="mem-graph"){if(r.showGraph){r.showGraph=!1,Z(e,t,r,X(t));return}let d=a();if(!d)return;try{r.graph=await T(`api/memory/graph?${Ht(d,r.status)}`),r.showGraph=!0,Z(e,t,r,X(t))}catch(y){b(`读取记忆图谱失败：${$(y)}`,!0)}}if(c==="mem-new"){let d=a();if(!d)return;r.record={id:"",scope:d,kind:"fact",text:"",importance:50,confidence:.8,visibility:"shared",visible_to:[],tags:[]},r.isNew=!0,Z(e,t,r,X(t))}if(c==="mem-archive"&&r.record?.id){let d=r.record.status!=="archived";try{let y=await O("api/memory/archive",{scope:a(),id:r.record.id,archived:d,reason:d?"后台手动归档":"后台手动恢复"});r.record=y.record||y,await ue(e,t,r),b(d?"记忆已归档，不再参与召回":"记忆已恢复")}catch(y){b($(y),!0)}}if(c==="mem-purge"&&r.record?.id){if(!await F("隐私删除会物理移除这条记忆，并清掉同作用域覆盖链里的 id，不能撤销。继续？",{title:"隐私删除",confirmLabel:"永久删除"}))return;try{await O("api/memory/purge",{scope:a(),id:r.record.id,reason:"后台隐私删除"}),r.record=null,await ue(e,t,r),b("记忆已隐私删除")}catch(d){b($(d),!0)}}}),e.addEventListener("change",async n=>{let i=n.target;if(i.matches("[data-mem-status]")){r.status=String(i.value||""),r.record=null,r.graph=null,r.showGraph=!1,r.loadedFor="";try{await ue(e,t,r)}catch(o){b($(o),!0)}}}),e.addEventListener("submit",async n=>{let i=n.target;if(i.dataset.form!=="memory")return;n.preventDefault();let o=new FormData(i),s;try{let m=JSON.parse(String(o.get("source")||"{}"));if(!m||typeof m!="object"||Array.isArray(m)){b("来源 source 必须是 JSON 对象",!0);return}s=m}catch(m){b(`来源 source 不是合法 JSON：${$(m)}`,!0);return}let l=Number(o.get("confidence")??.8),c=Number(o.get("importance")??50),d=Mt(o.get("valid_from_ms")),y=Mt(o.get("valid_to_ms"));if(d!==null&&y!==null&&y<=d){b("生效结束必须晚于生效开始",!0);return}let S=a(),v={...r.record,id:r.record?.id||"",scope:S||void 0,kind:String(o.get("kind")||"fact"),status:String(o.get("status")||"active"),subject:String(o.get("subject")||"").trim()||null,text:String(o.get("text")||"").trim(),importance:Math.max(0,Math.min(100,Number.isFinite(c)?c:50)),confidence:Math.max(0,Math.min(1,Number.isFinite(l)?l:.8)),visibility:String(o.get("visibility")||"shared"),visible_to:String(o.get("visible_to")||"").split(",").map(m=>m.trim()).filter(Boolean),tags:String(o.get("tags")||"").split(",").map(m=>m.trim()).filter(Boolean),supersedes:String(o.get("supersedes")||"").split(",").map(m=>m.trim()).filter(Boolean),valid_from_ms:d,valid_to_ms:y,source:s};try{let m=v.id?await z(`api/memory/${encodeURIComponent(v.id)}`,v):await O("api/memory",v);r.record=m.record||m,r.isNew=!1,await ue(e,t,r),b("记忆已保存")}catch(m){b($(m),!0)}})}async function Me(e,t){let r=vr(kr(t));e.innerHTML='<div class="bsx-loading">读取记忆…</div>';try{await _t();let a=X(t);Rt(r,a),r.scopeKey&&r.loadedFor!==`${r.scopeKey}|${r.status}`&&await Ct(r,a),Z(e,t,r,a)}catch(a){e.innerHTML=de(a)}Lr(e,t,r)}var Le=[{key:"",label:"全部"},{key:"item",label:"物品"},{key:"faction",label:"势力"},{key:"nation",label:"国家"},{key:"location",label:"地点"},{key:"event",label:"历史事件"},{key:"rule",label:"规则体系"},{key:"race",label:"种族生物"},{key:"profession",label:"职业技能"},{key:"relation",label:"关系"},{key:"other",label:"其他"}];function jt(e){return Le.find(t=>t.key===(e||""))?.label||"未分类"}var L=H,It={item:[{key:"类别",label:"类型",placeholder:"法宝 / 丹药 / 兵器 / 消耗品"},{key:"外观",label:"外观与特征",long:!0},{key:"效果",label:"用途 / 效果",long:!0},{key:"来源",label:"来源 / 产地"},{key:"持有者",label:"持有者 / 归属",mutable:!0},{key:"品阶",label:"品阶 / 稀有度",placeholder:"凡品 / 灵品 / 传说",optional:!0,mutable:!0},{key:"代价",label:"代价 / 副作用",long:!0,optional:!0},{key:"规则限制",label:"使用限制",optional:!0}],faction:[{key:"类型",label:"势力类型",placeholder:"宗门 / 公司 / 帮派 / 组织"},{key:"领袖",label:"领袖 / 负责人",mutable:!0},{key:"驻地",label:"驻地 / 总部",mutable:!0},{key:"立场",label:"立场 / 阵营",mutable:!0},{key:"目标",label:"核心目标",long:!0,mutable:!0},{key:"成员构成",label:"成员构成",long:!0,mutable:!0},{key:"资源实力",label:"资源 / 实力",long:!0,optional:!0,mutable:!0},{key:"敌友关系",label:"盟友 / 敌对",optional:!0,mutable:!0},{key:"加入条件",label:"加入条件 / 规矩",optional:!0}],nation:[{key:"政体",label:"政体 / 统治方式",mutable:!0},{key:"首都",label:"首都 / 权力中心",mutable:!0},{key:"领土范围",label:"领土 / 疆域",mutable:!0},{key:"人口",label:"人口规模",mutable:!0},{key:"种族构成",label:"种族 / 民族构成",optional:!0},{key:"信仰",label:"信仰 / 宗教",optional:!0},{key:"经济资源",label:"经济 / 资源",long:!0,optional:!0,mutable:!0},{key:"军力",label:"军事力量",long:!0,optional:!0,mutable:!0},{key:"法律禁忌",label:"法律 / 禁忌",long:!0,optional:!0,mutable:!0},{key:"外交关系",label:"外交关系",optional:!0,mutable:!0}],location:[{key:"类型",label:"地点类型",placeholder:"城市 / 遗迹 / 宗门 / 自然地貌"},{key:"上级区域",label:"上级区域 / 归属"},{key:"位置交通",label:"位置 / 交通"},{key:"地形环境",label:"地形 / 环境",long:!0},{key:"控制势力",label:"控制势力 / 居民",mutable:!0},{key:"气候",label:"气候 / 天气",optional:!0},{key:"危险",label:"危险 / 禁忌",long:!0,optional:!0,mutable:!0},{key:"入口规则",label:"入口 / 进入规则",long:!0,optional:!0},{key:"资源",label:"资源 / 常见物产",optional:!0,mutable:!0},{key:"氛围",label:"氛围 / 印象",optional:!0,mutable:!0}],event:[{key:"时间",label:"发生时间"},{key:"地点",label:"发生地点"},{key:"参与者",label:"参与者 / 双方"},{key:"起因",label:"起因",long:!0},{key:"经过",label:"经过",long:!0},{key:"结果",label:"结果 / 影响",long:!0},{key:"遗留",label:"遗留问题 / 现状",long:!0,optional:!0,mutable:!0},{key:"相关势力",label:"相关势力 / 人物",optional:!0}],rule:[{key:"类别",label:"规则类别",placeholder:"力量体系 / 世界铁律 / 禁忌"},{key:"适用范围",label:"适用范围",long:!0},{key:"触发条件",label:"触发条件",long:!0},{key:"效果",label:"效果 / 作用",long:!0},{key:"代价",label:"代价 / 消耗",long:!0},{key:"例外",label:"例外 / 漏洞",long:!0,optional:!0},{key:"违反后果",label:"违反后果",long:!0,optional:!0},{key:"来源",label:"来源 / 制定者",optional:!0}],race:[{key:"类型",label:"种族 / 生物类型"},{key:"外形特征",label:"外形特征",long:!0},{key:"栖息地",label:"栖息地 / 分布"},{key:"优势",label:"能力 / 优势",long:!0},{key:"弱点",label:"弱点 / 限制",long:!0},{key:"寿命",label:"寿命 / 生命周期",optional:!0},{key:"社会结构",label:"社会结构 / 习性",long:!0,optional:!0},{key:"繁衍数量",label:"繁衍 / 数量",optional:!0,mutable:!0},{key:"文化信仰",label:"文化 / 信仰",optional:!0}],profession:[{key:"类型",label:"职业 / 流派类型"},{key:"核心能力",label:"核心能力",long:!0},{key:"入门门槛",label:"入门门槛 / 要求",long:!0},{key:"成长体系",label:"成长 / 进阶体系",long:!0},{key:"流派分支",label:"流派 / 分支",optional:!0},{key:"装备工具",label:"装备 / 工具",optional:!0},{key:"社会地位",label:"社会地位 / 收入",optional:!0},{key:"代表人物",label:"代表人物 / 组织",optional:!0}],relation:[{key:"双方",label:"关系双方"},{key:"关系类型",label:"关系类型",placeholder:"同盟 / 敌对 / 从属 / 亲缘"},{key:"状态",label:"当前状态 / 强度",mutable:!0},{key:"起因",label:"关系起因",long:!0},{key:"现状",label:"当前局势",long:!0,mutable:!0},{key:"共同利益",label:"共同利益",long:!0,optional:!0,mutable:!0},{key:"矛盾风险",label:"矛盾 / 风险",long:!0,optional:!0,mutable:!0},{key:"持续时间",label:"持续时间 / 期限",optional:!0,mutable:!0}],other:[{key:"类别",label:"补充类别"},{key:"关键信息",label:"关键信息",long:!0},{key:"备注",label:"补充说明",long:!0}]};function Xe(e){return jt(e)}var p={worlds:[],books:new Map,profiles:new Map,kind:"",search:"",selection:null,draft:null,draftIsNew:!1,view:"entries",loading:!1};function Ze(e){return JSON.parse(JSON.stringify(e||{}))}function _e(e,t){return`${e}\0${t}`}function _r(e,t){return{uid:e,key:[],keysecondary:[],comment:"新设定",content:"",constant:!1,disable:!1,selective:!0,selectiveLogic:0,addMemo:!1,order:100,position:0,depth:4,role:0,probability:100,useProbability:!0,excludeRecursion:!1,preventRecursion:!1,delayUntilRecursion:0,matchPersonaDescription:!1,matchCharacterDescription:!1,matchCharacterPersonality:!1,matchCharacterDepthPrompt:!1,matchScenario:!1,matchCreatorNotes:!1,ignoreBudget:!1,sticky:0,cooldown:0,delay:0,outletName:"",extensions:{},kind:t||"item",summary:"",tags:[],custom_fields:[],relations:[]}}function He(e){return Array.isArray(e)?e.map(String).map(t=>t.trim()).filter(Boolean):String(e??"").split(/[,，、\n]/).map(t=>t.trim()).filter(Boolean)}function et(e){let t=p.books.get(e)||{};return Object.entries(t).map(([r,a])=>({key:r,entry:a}))}function Ft(){let e=[];for(let t of p.worlds)for(let r of et(t))e.push({world:t,...r});return e}function tt(){let e=R(),t=p.search.trim().toLowerCase();return Ft().filter(r=>e&&r.world!==e||p.kind&&(r.entry.kind||"")!==p.kind?!1:t?[r.entry.comment,r.entry.summary,r.entry.content,...r.entry.tags||[],...(r.entry.custom_fields||[]).flatMap(n=>[n.key,n.value,n.note||""]),...r.entry.key||[],Xe(r.entry.kind)].join(" ").toLowerCase().includes(t):!0)}function Qe(e){let t=-1;for(let{key:r,entry:a}of et(e)){let n=Number(a.uid??r);Number.isFinite(n)&&n>t&&(t=n)}return t+1}async function Hr(e){p.loading=!0,e.innerHTML='<div class="bsx-loading">读取世界设定…</div>';try{let t=await T("api/worlds");p.worlds=(Array.isArray(t)?t:[]).map(i=>i.name).filter(Boolean);let r=R(),a=r?p.worlds.filter(i=>i===r):p.worlds,n=await Promise.all(a.map(async i=>{let o=await T(`api/worlds/${encodeURIComponent(i)}`),{entries:s,...l}=o||{};return[i,s||{},l]}));if(p.books=new Map(n.map(([i,o])=>[i,o])),p.profiles=new Map(n.map(([i,,o])=>[i,o])),p.selection){let i=p.books.get(p.selection.world);!i||!(p.selection.key in i)?(p.selection=null,p.draft=null,p.draftIsNew=!1):p.draft=Ze(i[p.selection.key])}p.loading=!1,ee(e)}catch(t){p.loading=!1,e.innerHTML=`<div class="bsx-detail">${L(String(t instanceof Error?t.message:t))}</div>`,b("世界设定读取失败",!0)}}function zt(){let e=tt();if(!e.length)return C(p.search||p.kind?"没有匹配的设定":"还没有设定条目","点右侧「新建设定」创建物品、势力、国家、历史事件、规则体系、种族生物、职业技能等条目。");let t=[...new Set(e.map(a=>a.world))],r=t.length>1||!R();return t.map(a=>{let n=e.filter(o=>o.world===a);return(r?`<div class="bsx-world-head"><span>${L(a)}</span><em>${n.length}</em></div>`:"")+n.map(o=>{let s=p.selection?.world===o.world&&p.selection?.key===o.key,l=Xe(o.entry.kind),c=(o.entry.tags||[]).slice(0,2).join(" · ");return`
          <button class="bsx-row ${s?"active":""}" type="button" data-lore-world="${L(o.world)}" data-lore-key="${L(o.key)}">
            <span class="bsx-avatar">${L(l.slice(0,1))}</span>
            <span class="bsx-row-text"><b>${L(o.entry.comment||`条目 ${o.key}`)}</b><small>${L([l,c].filter(Boolean).join(" · "))}</small></span>
          </button>`}).join("")}).join("")}function Vr(e,t){let r=p.selection?.world||"",a=et(r).filter(({key:i})=>i!==p.selection?.key),n=['<option value="">选择目标…</option>'];for(let{key:i,entry:o}of a){let s=o.comment||i;n.push(`<option value="${L(i)}"${i===t?" selected":""}>${L(s)}（${L(Xe(o.kind))}）</option>`)}return t&&!a.some(({key:i})=>i===t)&&n.push(`<option value="${L(t)}" selected>${L(t)}（外部）</option>`),n.join("")}var Ve={item:"核心：类型、外观、用途效果、来源、归属；可选：品阶、代价、使用限制",faction:"核心：类型、领袖、驻地、立场、目标、成员构成；可选：资源、敌友、加入条件",nation:"核心：政体、首都、领土、人口；可选：种族、信仰、经济、军力、法律、外交",location:"核心：类型、上级区域、位置、地形环境、控制势力；可选：气候、危险、入口、资源、氛围",event:"核心：时间、地点、参与者、起因、经过、结果；可选：遗留、相关势力",rule:"核心：类别、适用范围、触发条件、效果、代价；可选：例外、违反后果、来源",race:"核心：类型、外形、栖息地、优势、弱点；可选：寿命、社会结构、繁衍、文化",profession:"核心：类型、核心能力、入门门槛、成长体系；可选：流派、装备、地位、代表人物",relation:"核心：双方、关系类型、状态、起因、现状；可选：共同利益、矛盾风险、期限",other:"核心：类别、关键信息、备注；其他题材信息请用下面的自定义字段"};function Pt(e={key:"",value:"",note:""}){return`
    <div class="bsx-custom-row" data-cf-row>
      <input type="text" data-cf-key value="${L(e.key||"")}" placeholder="字段名，如 领袖 / 代价" aria-label="自定义字段名" autocomplete="off" />
      <input type="text" data-cf-value value="${L(e.value||"")}" placeholder="内容" aria-label="自定义字段内容" autocomplete="off" />
      <input type="text" data-cf-note value="${L(e.note||"")}" placeholder="备注（可选）" aria-label="自定义字段备注" autocomplete="off" />
      <button class="bsx-btn danger" type="button" data-act="lore-cf-remove">删除</button>
    </div>`}function rt(e){return It[e||"other"]||It.other}function At(e,t){let r=e.long?`<textarea rows="2" data-cf-value placeholder="${L(e.placeholder||"")}">${L(t?.value||"")}</textarea>`:`<input type="text" data-cf-value value="${L(t?.value||"")}" placeholder="${L(e.placeholder||"")}" autocomplete="off" />`,a=`<span class="bsx-mut-badge ${e.mutable?"mutable":"fixed"}" title="${e.mutable?"可随剧情推进更新":"核心设定，通常不随剧情改写"}">${e.mutable?"可变":"固定"}</span>`;return`<div class="bsx-field" data-cf-row data-base-field="1">
    <label>${L(e.label)} ${a}</label>
    <input type="hidden" data-cf-key value="${L(e.key)}" />
    <input type="hidden" data-cf-note value="${L(t?.note||"")}" />
    ${r}
  </div>`}function Bt(e,t){let r=new Map(t.filter(c=>c.key).map(c=>[c.key,c])),a=rt(e),n=a.filter(c=>!c.optional),i=a.filter(c=>c.optional),o=`<div class="bsx-grid bsx-core-fields">${n.map(c=>At(c,r.get(c.key))).join("")}</div>`;if(!i.length)return o;let l=`<details class="bsx-more"${i.some(c=>{let d=r.get(c.key);return!!(d&&(d.value||d.note))})?" open":""}>
    <summary>题材常用字段（可选，按需填写）</summary>
    <div class="bsx-grid bsx-optional-fields">${i.map(c=>At(c,r.get(c.key))).join("")}</div>
  </details>`;return`${o}${l}`}function Rr(e){let t=new Set(rt(e.kind).map(r=>r.key));return(e.custom_fields||[]).filter(r=>!r.key||!t.has(r.key))}function Wt(e){return e.length?e.map(t=>Pt(t)).join(""):'<p class="bsx-custom-empty">没有额外自定义字段。需要题材专属信息时可继续添加，不影响上面的分类基础字段。</p>'}function Dt(e){return Array.from(e.querySelectorAll("[data-cf-row]")).map(t=>({key:(t.querySelector("[data-cf-key]")?.value??"").trim(),value:(t.querySelector("[data-cf-value]")?.value??"").trim(),note:(t.querySelector("[data-cf-note]")?.value??"").trim()})).filter(t=>t.key||t.value||t.note)}function Cr(e,t){let r=e.querySelector('form[data-form="lore"]');if(!r)return;let a=Dt(r).filter(l=>l.key&&(l.value||l.note)||!l.key&&l.value),n=r.querySelector('[data-role="lore-base-fields"]'),i=r.querySelector('[data-role="lore-extra-fields"]'),o=new Set(rt(t).map(l=>l.key));n&&(n.innerHTML=Bt(t,a)),i&&(i.innerHTML=Wt(a.filter(l=>!l.key||!o.has(l.key))));let s=e.querySelector('[data-role="lore-kind-hint"]');s&&(s.textContent=Ve[t]||Ve.other)}function Ye(e){let t=e.relations||[];return t.length?t.map((r,a)=>`
      <div class="bsx-rel-row" data-rel-index="${a}">
        <select data-rel-field="target" aria-label="关系目标">${Vr(e,r.target||"")}</select>
        <input type="text" data-rel-field="label" value="${L(r.label||"")}" placeholder="关系，例如 属于 / 敌对 / 位于">
        <input type="text" data-rel-field="note" value="${L(r.note||"")}" placeholder="备注（可选）">
        <button class="bsx-btn danger" type="button" data-lore-rel-remove="${a}">删除</button>
      </div>`).join(""):'<p class="bsx-note">还没有关系。添加后会进入右侧关系网，并随条目一起保存在世界书 JSON 里。</p>'}function jr(e){let t=p.draftIsNew,r=p.selection?.world||"";return`
    <form class="bsx-form" data-form="lore" autocomplete="off">
      <div class="bsx-detail-head">
        <div>
          <h3>${L(e.comment||"未命名设定")}</h3>
          <span class="sub">${L(t?`新建于 ${r}`:`${r} · 条目 ${p.selection?.key||""}`)}</span>
        </div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="lore-new">新建</button>
          ${t?"":'<button class="bsx-btn danger" type="button" data-act="lore-delete">删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <p class="bsx-note">设定与普通世界书条目共用一份数据：触发词命中或常驻开启时照常进入提示词；分类、标签和关系只用于后台整理，不额外占提示词预算。</p>
      <div class="bsx-grid">
        ${h("名称","lore-comment",e.comment||"")}
        <div class="bsx-field">
          <label for="bsx-lore-kind">分类</label>
          <select id="bsx-lore-kind" data-lore-field="kind">
            ${Le.map(a=>`<option value="${L(a.key)}"${(e.kind||"")===a.key?" selected":""}>${L(a.key?a.label:"未分类")}</option>`).join("")}
          </select>
        </div>
      </div>
      <div class="bsx-grid">
        ${h("标签（逗号分隔，仅后台筛选）","lore-tags",(e.tags||[]).join(", "))}
        ${h("触发词 / 别名（逗号分隔）","lore-keys",(e.key||[]).join(", "))}
      </div>
      ${h("短摘要（目录与配置用，可为空）","lore-summary",e.summary||"",{textarea:!0,rows:2,placeholder:"一两句话说明这是什么、为什么重要"})}
      ${h("设定正文","lore-content",e.content||"",{textarea:!0,rows:10})}
      <div class="bsx-lore-block">
        <div class="bsx-detail-head" style="margin-bottom:8px">
          <div><h3 style="font-size:15px">通用基础字段</h3><span class="sub" data-role="lore-kind-hint">${L(Ve[e.kind||"other"]||Ve.other)}</span></div>
          <div class="bsx-actions">
            <button class="bsx-btn" type="button" data-act="lore-cf-add">添加自定义字段</button>
          </div>
        </div>
        <p class="bsx-note">字段分为「固定」和「可变」：固定是对象的核心身份设定，通常不随剧情改写；可变是当前状态，可随剧情推进更新，更新时优先改变可字段，避免覆盖核心事实。</p>
        <div data-role="lore-base-fields">${Bt(e.kind,e.custom_fields||[])}</div>
      </div>
      <div class="bsx-lore-block">
        <div class="bsx-detail-head" style="margin-bottom:8px">
          <div><h3 style="font-size:15px">自定义字段</h3><span class="sub">先填完上面的通用基础字段，再用这里放题材专属信息；保存后统一进 custom_fields。</span></div>
        </div>
        <div class="bsx-custom-rows" data-role="lore-extra-fields">${Wt(Rr(e))}</div>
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
        <div data-role="lore-relations">${Ye(e)}</div>
      </div>
    </form>`}function Ir(){let e=R(),t=Ft().filter(f=>!e||f.world===e),r=new Map,a=new Map;for(let f of t)r.set(_e(f.world,f.key),f),a.set(`${f.world}:${f.entry.comment||""}`,f);let n=[];for(let f of t)for(let M of f.entry.relations||[]){if(!M.target)continue;let _=r.get(_e(f.world,M.target))||a.get(`${f.world}:${M.target}`)||null,P=_?_e(_.world,_.key):`external:${f.world}:${M.target}`;n.push({from:_e(f.world,f.key),fromLabel:f.entry.comment||f.key,to:P,toLabel:_?.entry.comment||M.target,label:M.label||"关联"})}if(!n.length)return`${Nt()}
      <div class="bsx-detail-head"><div><h3>关系网</h3><span class="sub">还没有任何关系</span></div></div>
      <p class="bsx-note">在任意设定条目的「关系」里添加目标与关系名，这里会自动生成关系网。</p>`;let i=new Map;for(let f of n)i.has(f.from)||i.set(f.from,f.fromLabel),i.has(f.to)||i.set(f.to,f.toLabel);let o=[...i.entries()],s=820,l=460,c=s/2,d=l/2,y=Math.min(s,l)/2-70,S=new Map;o.forEach(([f],M)=>{let _=Math.PI*2*M/Math.max(o.length,1)-Math.PI/2;S.set(f,{x:c+Math.cos(_)*y,y:d+Math.sin(_)*y})});let v=n.map(f=>{let M=S.get(f.from),_=S.get(f.to);if(!M||!_)return"";let P=(M.x+_.x)/2,J=(M.y+_.y)/2;return`<line x1="${M.x.toFixed(1)}" y1="${M.y.toFixed(1)}" x2="${_.x.toFixed(1)}" y2="${_.y.toFixed(1)}"></line>
        <text class="lore-edge-label" x="${P.toFixed(1)}" y="${J.toFixed(1)}">${L(f.label)}</text>`}).join(""),m=o.map(([f,M])=>{let _=S.get(f);if(!_)return"";let P=f.startsWith("external:")?"":f.split("\0")[0],J=f.startsWith("external:")?"":f.split("\0")[1]||"",dt=J?` data-graph-world="${L(P)}" data-graph-key="${L(J)}"`:"",ur=M.length>8?`${M.slice(0,7)}…`:M;return`<g class="lore-node${J?"":" external"}"${dt}>
        <circle cx="${_.x.toFixed(1)}" cy="${_.y.toFixed(1)}" r="${J?7:5}"></circle>
        <text x="${_.x.toFixed(1)}" y="${(_.y+21).toFixed(1)}">${L(ur)}</text>
      </g>`}).join("");return`${Nt()}
    <div class="bsx-detail-head">
      <div><h3>关系网</h3><span class="sub">${o.length} 个节点 · ${n.length} 条关系${e?` · ${e}`:" · 全部世界"}</span></div>
    </div>
    <div class="lore-graph-wrap">
      <svg class="lore-graph" viewBox="0 0 ${s} ${l}" role="img" aria-label="设定关系网">
        ${v}${m}
      </svg>
    </div>
    <p class="bsx-note">点击节点可回到对应条目；外部节点表示目标不是当前分类库里的条目。</p>`}function Nt(){return`<div class="bsx-tabs" role="tablist" aria-label="设定视图">
    <button class="bsx-tab" type="button" role="tab" aria-selected="false" data-lore-view="entries">条目</button>
    <button class="bsx-tab active" type="button" role="tab" aria-selected="true" data-lore-view="graph">关系网</button>
  </div>`}function Ar(){if(p.view==="graph")return Ir();let e=`<div class="bsx-tabs" role="tablist" aria-label="设定视图">
    <button class="bsx-tab active" type="button" role="tab" aria-selected="true" data-lore-view="entries">条目</button>
    <button class="bsx-tab" type="button" role="tab" aria-selected="false" data-lore-view="graph">关系网</button>
  </div>`;if(!p.worlds.length)return`${e}${C("还没有世界书","先在「世界书」里新建一个世界，再回来添加物品、势力、国家等设定。")}`;if(p.draft)return e+jr(p.draft);let t=R()||p.worlds[0];return`${e}
    <div class="bsx-detail-head">
      <div><h3>设定库</h3><span class="sub">当前世界：${L(t)} · 物品 / 势力 / 国家 / 地点 / 历史 / 规则 / 种族 / 职业 / 关系</span></div>
      <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="lore-new">新建设定</button></div>
    </div>
    <p class="bsx-note">选择左侧条目编辑；新建会写进当前世界的世界书，和世界书条目共用数据。</p>`}function ee(e){let t=zt(),r=Le.map(n=>`
    <button class="lore-kind-chip${p.kind===n.key?" active":""}" type="button" data-lore-kind="${L(n.key)}">${L(n.label)}</button>`).join(""),a=tt().length;e.innerHTML=U({kicker:"Under World · Lore",title:"设定",count:`${a} 条`,rows:`<div class="lore-list-tools">
        <input type="search" data-role="lore-search" value="${L(p.search)}" placeholder="搜索名称、正文、标签" aria-label="搜索设定">
        <div class="lore-kinds" role="group" aria-label="设定分类">${r}</div>
      </div>
      <div data-role="lore-rows">${t}</div>`,detail:Ar()})}function Nr(e){let t=e.querySelector('[data-role="lore-rows"]');t&&(t.innerHTML=zt());let r=e.querySelector(".bsx-count");r&&(r.textContent=`${tt().length} 条`)}function Ot(e,t,r){let n=p.books.get(t)?.[r];n&&(p.selection={world:t,key:r},p.draft=Ze(n),p.draftIsNew=!1,p.view="entries",ee(e))}function Or(e){let t=R()||p.selection?.world||p.worlds[0];if(!t||!p.worlds.includes(t)){b("请先在顶部选择世界",!0);return}p.books.has(t)||p.books.set(t,{});let r=Qe(t),a=String(r),n=p.kind||"item";p.selection={world:t,key:a},p.draft=_r(r,n),p.draftIsNew=!0,p.view="entries",ee(e),e.querySelector('input[name="lore-comment"]')?.focus()}async function qr(e,t){if(!p.draft||!p.selection)return;let r=new FormData(t),a=p.draft;a.comment=String(r.get("lore-comment")??"").trim()||"未命名设定",a.kind=String(r.get("lore-kind")??a.kind??"other"),a.summary=String(r.get("lore-summary")??"").trim(),a.tags=He(r.get("lore-tags")),a.key=He(r.get("lore-keys")),a.content=String(r.get("lore-content")??""),a.custom_fields=Dt(t).filter(d=>d.value||d.note).map((d,y)=>({...d,key:d.key||`补充字段${y+1}`,note:d.note||""}));let n=d=>t.querySelector(`[data-lore-field="${d}"]`)?.checked===!0;a.constant=n("constant"),a.disable=n("disable"),a.relations=(a.relations||[]).map(d=>({target:String(d.target||"").trim(),label:String(d.label||"").trim()||"关联",note:String(d.note||"").trim()})).filter(d=>d.target);let i=p.selection.world,o=p.selection.key,s={...p.books.get(i)||{}},l=Number(a.uid??o);a.uid=Number.isFinite(l)?l:Qe(i),o in s||(a.uid in s||String(a.uid)!==o)&&(a.uid=Qe(i));let c=o in s?o:String(a.uid);s[c]=a;try{let d=p.profiles.get(i)||{};await z(`api/worlds/${encodeURIComponent(i)}`,{...d,entries:s}),p.books.set(i,s),p.selection={world:i,key:c},p.draft=Ze(a),p.draftIsNew=!1,window.dispatchEvent(new CustomEvent("admin-lore-changed",{detail:{world:i}})),ee(e),b("设定已保存")}catch(d){b(`保存设定失败：${d instanceof Error?d.message:String(d)}`,!0)}}async function Fr(e){if(!p.selection||p.draftIsNew)return;let{world:t,key:r}=p.selection,a=p.draft?.comment||r;if(!await F(`删除设定「${a}」？世界书里的这条内容会一起删除。`,{title:"删除设定",confirmLabel:"删除"}))return;let n={...p.books.get(t)||{}};delete n[r];for(let i of Object.keys(n)){let o=n[i];if(!o.relations?.length)continue;let s=o.relations.filter(l=>l.target!==r);s.length!==o.relations.length&&(n[i]={...o,relations:s})}try{let i=p.profiles.get(t)||{};await z(`api/worlds/${encodeURIComponent(t)}`,{...i,entries:n}),p.books.set(t,n),p.selection=null,p.draft=null,p.draftIsNew=!1,ee(e),b("设定已删除")}catch(i){b(`删除设定失败：${i instanceof Error?i.message:String(i)}`,!0)}}function qt(e,t){if(!p.draft)return;let r=t.closest("[data-rel-index]");if(r){let n=Number(r.dataset.relIndex),i=t.dataset.relField;Number.isInteger(n)&&i&&p.draft.relations?.[n]&&(p.draft.relations[n][i]=t.value);return}let a=t.dataset.loreField;if(a){if(a==="constant"||a==="disable"){let n=t;a==="constant"&&(p.draft.constant=n.checked),a==="disable"&&(p.draft.disable=n.checked);return}a==="tags"?p.draft.tags=He(t.value):a==="key"?p.draft.key=He(t.value):a==="kind"?p.draft.kind=t.value:a==="comment"?p.draft.comment=t.value:a==="summary"?p.draft.summary=t.value:a==="content"&&(p.draft.content=t.value)}}async function Jt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",t=>{let r=t.target,a=r.closest("[data-lore-kind]");if(a&&e.contains(a)){p.kind=a.dataset.loreKind||"",ee(e);return}let n=r.closest("[data-lore-view]");if(n&&e.contains(n)){p.view=n.dataset.loreView==="graph"?"graph":"entries",ee(e);return}let i=r.closest("[data-lore-world]");if(i&&e.contains(i)){Ot(e,i.dataset.loreWorld||"",i.dataset.loreKey||"");return}let o=r.closest("[data-graph-world]");if(o&&e.contains(o)){Ot(e,o.dataset.graphWorld||"",o.dataset.graphKey||"");return}let s=r.closest("[data-act]")?.dataset.act;if(s==="lore-new"){Or(e);return}if(s==="lore-delete"){Fr(e);return}if(s==="lore-rel-add"&&p.draft){p.draft.relations=[...p.draft.relations||[],{target:"",label:"关联",note:""}];let d=e.querySelector('[data-role="lore-relations"]');d&&(d.innerHTML=Ye(p.draft));return}if(s==="lore-cf-add"&&p.draft){let d=e.querySelector('[data-role="lore-extra-fields"]');d&&(d.querySelector(".bsx-custom-empty")?.remove(),d.insertAdjacentHTML("beforeend",Pt()),d.querySelector("[data-cf-row]:last-child [data-cf-key]")?.focus());return}let l=r.closest("[data-cf-row]");if(l&&!l.hasAttribute("data-base-field")&&r.closest("[data-act]")?.getAttribute("data-act")==="lore-cf-remove"){l.remove();return}let c=r.closest("[data-lore-rel-remove]")?.dataset.loreRelRemove;if(c!==void 0&&p.draft){p.draft.relations=(p.draft.relations||[]).filter((y,S)=>S!==Number(c));let d=e.querySelector('[data-role="lore-relations"]');d&&(d.innerHTML=Ye(p.draft))}}),e.addEventListener("input",t=>{let r=t.target;if(r instanceof HTMLInputElement||r instanceof HTMLTextAreaElement||r instanceof HTMLSelectElement){if(r.dataset.role==="lore-search"){p.search=r.value,Nr(e);return}qt(e,r)}}),e.addEventListener("change",t=>{let r=t.target;(r instanceof HTMLInputElement||r instanceof HTMLTextAreaElement||r instanceof HTMLSelectElement)&&(qt(e,r),r.matches('[data-lore-field="kind"]')&&(p.draft&&(p.draft.kind=r.value),Cr(e,r.value)))}),e.addEventListener("submit",t=>{let r=t.target;r.dataset.form==="lore"&&(t.preventDefault(),qr(e,r))})),await Hr(e)}var j=H,Ut=[{key:"portrait",label:"主立绘",hint:"全身立绘；新上传的一张会成为舞台右栏角色卡的当前展示图。"},{key:"turnaround",label:"三视图",hint:"正面 / 侧面 / 背面设定图；新上传的一张可在舞台右栏展开查看。"},{key:"expression",label:"表情差分",hint:"表情变化参考，可以上传多张。"},{key:"other",label:"其他参考",hint:"服装、道具、配色等补充参考图。"}],te=null;function Kt(e){let t=Q(e.url);return`${t}${t.includes("?")?"&":"?"}v=${e.updated_at_ms||Date.now()}`}function zr(e){return!Number.isFinite(e)||e<=0?"":e<1024?`${e} B`:e<1024*1024?`${(e/1024).toFixed(0)} KB`:`${(e/1024/1024).toFixed(1)} MB`}function Pr(e){return`
    <div class="bsx-asset-card" data-asset-id="${j(e.id)}">
      <button class="bsx-asset-preview" type="button" data-asset-open="${j(e.id)}" title="点击放大查看">
        <img src="${j(Kt(e))}" alt="${j(e.label||e.kind)}">
      </button>
      <div class="bsx-asset-meta">
        <b>${j(e.label||e.kind)}</b>
        <small>${j(zr(e.bytes))}</small>
      </div>
      <div class="bsx-asset-actions">
        <button class="bsx-btn danger" type="button" data-asset-delete="${j(e.id)}">删除</button>
      </div>
    </div>`}function pe(e,t){if(t.loading){e.innerHTML='<div class="bsx-loading">读取立绘资产…</div>';return}let r=Ut.map(a=>{let n=t.assets.filter(o=>o.kind===a.key),i=t.uploading===a.key;return`
      <section class="bsx-asset-section" data-asset-kind="${j(a.key)}">
        <div class="bsx-detail-head">
          <div>
            <h3>${j(a.label)}</h3>
            <span class="sub">${j(a.hint)}${n.length?` · 已有 ${n.length} 张`:""}</span>
          </div>
          <div class="bsx-actions">
            <button class="bsx-btn primary" type="button" data-asset-upload="${j(a.key)}"${i?" disabled":""}>${i?"上传中…":"上传图片"}</button>
          </div>
        </div>
        <div class="bsx-asset-grid">
          ${n.length?n.map(Pr).join(""):`<div class="bsx-asset-empty">还没有${j(a.label)}。点右上角上传 PNG/JPG/WebP，浏览器会转成 PNG 保存。</div>`}
        </div>
        <input type="file" accept="image/png,image/jpeg,image/webp" data-asset-input="${j(a.key)}" hidden>
      </section>`}).join("");e.innerHTML=`
    <p class="bsx-note" style="margin-bottom:12px">立绘资产独立于角色主头像保存，不会改角色卡文件；上传后在舞台右栏角色卡优先展示主立绘，三视图和表情差分可在后台随时查看。</p>
    ${r}`}async function Gt(e,t){t.loading=!0,pe(e,t);try{let r=await T(`api/characters/${encodeURIComponent(t.characterId)}/assets`);t.assets=Array.isArray(r.assets)?r.assets:[],t.loading=!1,pe(e,t)}catch(r){t.loading=!1,e.innerHTML=`<div class="bsx-detail">${j(String(r instanceof Error?r.message:r))}</div>`,b("立绘资产读取失败",!0)}}async function Br(e,t,r,a){if(t.characterId){t.uploading=r,pe(e,t);try{b("正在处理立绘…");let n=await Te(a,2048),i=a.name.replace(/\.[^.]+$/,"").trim()||Ut.find(l=>l.key===r)?.label||"",o=new URLSearchParams({kind:r,label:i}),s=await fetch(A(`api/characters/${encodeURIComponent(t.characterId)}/assets?${o.toString()}`),N({method:"POST",headers:{"content-type":"image/png"},body:n}));if(!s.ok){let l=await s.json().catch(()=>({}));throw new Error(l.error||`上传失败（${s.status}）`)}t.uploading="",await Gt(e,t),window.dispatchEvent(new CustomEvent(re.characterAssetsChanged,{detail:{id:t.characterId}})),b("立绘已上传")}catch(n){t.uploading="",pe(e,t),b(`立绘上传失败：${n instanceof Error?n.message:String(n)}`,!0)}}}async function Wr(e,t,r){let n=t.assets.find(i=>i.id===r)?.label||"这张立绘";if(await F(`删除「${n}」？`,{title:"删除立绘",confirmLabel:"删除"}))try{let i=await fetch(A(`api/characters/${encodeURIComponent(t.characterId)}/assets/${encodeURIComponent(r)}`),N({method:"DELETE"}));if(!i.ok){let o=await i.json().catch(()=>({}));throw new Error(o.error||`删除失败（${i.status}）`)}t.assets=t.assets.filter(o=>o.id!==r),pe(e,t),window.dispatchEvent(new CustomEvent(re.characterAssetsChanged,{detail:{id:t.characterId}})),b("立绘已删除")}catch(i){b(`删除立绘失败：${i instanceof Error?i.message:String(i)}`,!0)}}function Dr(e,t){e.querySelector(".bsx-asset-lightbox")?.remove();let r=document.createElement("div");r.className="bsx-asset-lightbox",r.innerHTML=`
    <button class="bsx-asset-lightbox-close" type="button" aria-label="关闭预览">×</button>
    <img src="${j(Kt(t))}" alt="${j(t.label||t.kind)}">
    <span>${j(t.label||t.kind)}</span>`,r.addEventListener("click",a=>{let n=a.target;(n.closest(".bsx-asset-lightbox-close")||n===r)&&r.remove()}),e.append(r)}async function Qt(e,t){let r={characterId:t.characterId,assets:[],loading:!0,uploading:""};te=r,e.dataset.assetsBound||(e.dataset.assetsBound="1",e.addEventListener("click",a=>{let n=a.target,i=n.closest("[data-asset-upload]");if(i&&e.contains(i)){e.querySelector(`[data-asset-input="${i.dataset.assetUpload||""}"]`)?.click();return}let o=n.closest("[data-asset-delete]");if(o&&e.contains(o)&&te){Wr(e,te,o.dataset.assetDelete||"");return}let s=n.closest("[data-asset-open]");if(s&&e.contains(s)&&te){let l=te.assets.find(c=>c.id===s.dataset.assetOpen);l&&Dr(e,l)}}),e.addEventListener("change",a=>{let n=a.target;if(!(n instanceof HTMLInputElement))return;let i=n.dataset.assetInput;if(!i)return;let o=n.files?.[0];n.value="",o&&te&&Br(e,te,i,o)})),await Gt(e,r)}var E=H,w={chats:[],selected:null,data:null,error:""};function je(e){return`${e.kind}:${e.group_id||e.character_id||e.owner||""}:${e.chat_id||e.chat}`}function Yt(e){return e?{kind:e.kind||"",owner:e.group_id||e.character_id||e.owner||"",chat:e.chat_id||e.chat||"",title:e.title||e.chat_id||e.chat||""}:null}function Ie(e,t=""){return e?e.kind==="group"?`api/groups/${encodeURIComponent(e.owner)}/chats/${encodeURIComponent(e.chat)}/state${t}`:`api/chats/${encodeURIComponent(e.owner)}/${encodeURIComponent(e.chat)}/state${t}`:""}function at(e){let t=String(e.kind||"character"),r=String(e.group_id||e.character_id||e.owner||"");return vt(t,r)}function Jr(){let e=w.chats.filter(t=>Y(at(t)));return e.length?ce(e,at,t=>{let r=t.group_id||t.character_id||"";return`
      <button class="bsx-row ${w.selected&&je(t)===je(w.selected)?"active":""}" type="button"
        data-scene-kind="${E(t.kind)}" data-scene-owner="${E(r)}" data-scene-chat="${E(t.chat_id)}"
        data-scene-title="${E(t.title||t.chat_id)}">
        <span class="bsx-avatar">${E(B(t.owner_name||r))}</span>
        <span class="bsx-row-text"><b>${E(t.title||t.chat_id)}</b><small>${E(t.owner_name||r)}</small></span>
      </button>`}):R()?C(`${R()} 还没有会话场景`,"场景跟着会话走；切换「全部世界」能看到其它世界，或回舞台开一场。"):C("还没有可编辑的会话，先在舞台里聊一句")}function ie(e,t,r,a,{type:n="text",textarea:i=!1}={}){let o=`belief-${t}-${Math.random().toString(36).slice(2,8)}`,s=i?`<textarea id="${o}" data-belief-key="${E(t)}" rows="2">${E(a||"")}</textarea>`:`<input id="${o}" data-belief-key="${E(t)}" type="${E(n)}" value="${E(a??"")}" autocomplete="off" />`;return`<div class="bsx-field"><label for="${o}">${E(r)}</label>${s}</div>`}function er(e={}){return`
    <article class="bsx-card" data-belief>
      <header><b>角色认知</b><button class="bsx-btn danger" type="button" data-act="belief-del">移除</button></header>
      <div class="bsx-grid">
        ${ie(e,"actor_id","持有者 id",e.actor_id)}
        ${ie(e,"target_id","认知对象 id",e.target_id)}
        ${ie(e,"attitude","态度",e.attitude,{textarea:!0})}
        ${ie(e,"trust","信任 -100…100",e.trust??0,{type:"number"})}
      </div>
      ${ie(e,"knows","认为对方知道（逗号分隔）",(e.knows||[]).join("，"))}
      ${ie(e,"notes","备注",e.notes,{textarea:!0})}
    </article>`}function Ur(e){let t=Array.isArray(e.causal)?e.causal:[],r=Array.isArray(e.offscreen)?e.offscreen:[],a=Array.isArray(e.plans)?e.plans:[],n=l=>l.kind==="reaction"?`${l.from||"?"} → ${l.to||"?"}`:l.source==="director"||l.kind==="director"?"导演调度":"玩家 → 在场",i=t.length?t.slice().reverse().map(l=>`<li><b>第 ${E(l.turn)} 拍</b> <span class="sub">${E(n(l))}</span> · 因：${E(l.cause||"—")} → 果：${E(l.effect||"未落地")} <span class="sub">${l.status==="open"?"待续":"已闭合"}</span></li>`).join(""):'<li class="bsx-note">还没有因果记录；下一拍生成后自动积累。</li>',o=r.length?r.slice().reverse().map(l=>`<li><b>${E(l.name||"?")}</b> · ${E(l.action||"—")}${l.intent?` → 打算：${E(l.intent)}`:""}</li>`).join(""):'<li class="bsx-note">导演还没有写角色暗线；打开导演后，没开口的角色也会推进自己的事。</li>',s=a.length?a.map(l=>`<li><b>${E(l.name||"?")}</b> · 目标：${E(l.goal||"—")} · 这一步：${E(l.current_step||"—")}${l.blocker?` · 卡点：${E(l.blocker)}`:""} <span class="sub">${E(l.status||"active")} · 第 ${E(l.updated_turn)} 拍</span></li>`).join(""):'<li class="bsx-note">还没有角色计划；导演写出暗线后会自动沉淀。</li>';return`<div class="bsx-card" style="margin-bottom:10px">
    <header><b>因果链 · 暗线 · 计划</b><span class="sub">只读 · 存在聊天 header</span></header>
    <div class="bsx-grid">
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">最近因果</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${i}</ul></div>
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">角色暗线</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${o}</ul></div>
      <div style="grid-column:1/-1"><div class="bsx-detail-head"><h3 style="font-size:14px">角色当前计划</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${s}</ul></div>
    </div>
  </div>`}function Kr(e){let t=Array.isArray(e.relationship_log)?e.relationship_log:[],r=o=>o==="manual"?"手动保存":o==="auto_scene"?"场景推断":o==="memory_extract"?"记忆抽取":o||"未知来源",a=o=>o==="formed"?"新形成":o==="shift"?"变化":o==="removed"?"移除":o||"变化",n=o=>{if(!o)return"";let s=new Date(o);return Number.isNaN(s.getTime())?"":s.toLocaleString("zh-CN",{month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit"})};return`<div class="bsx-card" style="margin-bottom:10px">
    <header><b>最近关系变化</b><span class="sub">只读 · 最多保留最近 80 条</span></header>
    <ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px" data-role="scene-relationship-log">${t.length?t.slice().reverse().slice(0,12).map(o=>{let s=Number(o.trust_delta||0),l=s>0?`+${s}`:`${s}`,c=Number(o.before_trust??0)!==Number(o.after_trust??0);return`<li><b>${E(o.actor_id||"?")} → ${E(o.target_id||"?")}</b>
          <span class="sub">${E(a(o.kind))} · ${E(r(o.source))}${o.at_ms?` · ${E(n(o.at_ms))}`:""}</span><br />
          ${E(o.summary||"关系发生变化")}${c?` <span class="sub">信任 ${E(o.before_trust??0)} → ${E(o.after_trust??0)}（${E(l)}）</span>`:""}</li>`}).join(""):'<li class="bsx-note">还没有关系变化。保存角色认知、自动推断场景或从记忆抽取关系后，会在这里按时间留下记录。</li>'}</ul>
  </div>`}function Gr(){if(!w.selected)return C("从左侧选择一个会话");if(w.error)return`<div class="bsx-error">${E(w.error)}</div>`;if(!w.data)return'<div class="bsx-loading">读取本场状态…</div>';let e=w.data.scene||{},t=Number.isFinite(Number(e.day))&&e.day!==null&&e.day!==""?e.day:"",r=w.data.beliefs||[];return`
    <div class="bsx-detail-head">
      <div><h3>${E(w.selected.title||w.selected.chat)}</h3><span class="sub">${E(w.selected.kind==="group"?"群聊":"单聊")} · ${E(w.selected.owner)} / ${E(w.selected.chat)} · 只在生成本场时注入</span></div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="scene-refresh">重新读取</button>
        <button class="bsx-btn" type="button" data-act="scene-extract">从最近对话推断</button>
        <button class="bsx-btn primary" type="button" data-act="scene-save">保存本场状态</button>
      </div>
    </div>
    <div class="bsx-note">场景状态和角色认知存在聊天 header 里，会跟着分支、导出和恢复一起走。角色认知只注入对应角色自己的提示词。</div>
    ${Ur(w.data)}
    ${Kr(w.data)}
    <div class="bsx-card" style="margin-bottom:10px">
      <header><b>场景图</b><button class="bsx-btn" type="button" data-act="scene-image">${e.image_url?"重新生成":"按本场状态生成"}</button></header>
      ${e.image_url?`<img src="${E(Q(e.image_url))}" alt="本场场景图" style="width:100%;border-radius:8px;display:block" />`:'<p class="bsx-note" style="margin:0">还没有场景图。生成时会读取地点、在场、最近事件和补充，不需要再写提示词。</p>'}
    </div>
    <form class="bsx-form" data-scene-form autocomplete="off">
      <div class="bsx-grid">
        ${h("地点","scene-location",e.location||"",{placeholder:"北境旅店 · 二楼"})}
        ${h("在场角色 id（逗号分隔）","scene-present",(e.present||[]).join("，"))}
      </div>
      ${h("最近发生（一行一条）","scene-events",(e.recent_events||[]).join(`
`),{textarea:!0,rows:4})}
      ${h("补充","scene-notes",e.notes||"",{textarea:!0,rows:3})}
      <div class="bsx-detail-head" style="margin:4px 0 0">
        <div><h3 style="font-size:15px">角色认知</h3><span class="sub">每个角色只看得到自己的那一份</span></div>
        <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="belief-add">新增认知</button></div>
      </div>
      <div class="bsx-cards" data-beliefs>${r.length?r.map(er).join(""):'<div class="bsx-empty">还没有角色认知</div>'}</div>
    </form>`}function me(e){e.innerHTML=U({kicker:"World · Scene",title:"会话场景",count:`${w.chats.length} 个会话`,rows:Jr(),detail:Gr()})}async function tr(e){e.innerHTML='<div class="bsx-loading">读取会话…</div>',await wt();let t=await T("api/chats/recent?limit=100");w.chats=(Array.isArray(t)?t:[]).filter(r=>r.kind==="character"||r.kind==="group").filter(r=>Y(at(r))),w.selected&&(w.selected=Yt(w.chats.find(r=>je(r)===je(w.selected)))),!w.selected&&w.chats.length&&(w.selected=Yt(w.chats[0])),w.data=null,w.error="",me(e),w.selected&&await Ce(e,w.selected)}async function Ce(e,t){w.error="",w.data=null,me(e);try{w.data=await T(Ie(t))}catch(r){w.error=$(r)}me(e)}function Re(e,t){let r=e.querySelector(`[name="${t}"]`);return r instanceof HTMLInputElement||r instanceof HTMLTextAreaElement||r instanceof HTMLSelectElement?r.value.trim():""}function Xt(e){return String(e||"").split(/[,，、\n]+/).map(t=>t.trim()).filter(Boolean)}function Qr(e){return String(e||"").split(/\n+/).map(t=>t.trim()).filter(Boolean)}async function Zt(e){let t=e.querySelector("[data-scene-form]");if(!t||!w.selected)return!1;let r=[...t.querySelectorAll("[data-belief]")].map(n=>{let i=s=>{let l=n.querySelector(`[data-belief-key="${s}"]`);return l instanceof HTMLInputElement||l instanceof HTMLTextAreaElement?l.value:""},o=Number(i("trust"));return{actor_id:String(i("actor_id")).trim(),target_id:String(i("target_id")).trim(),attitude:String(i("attitude")).trim(),trust:Number.isFinite(o)?o:0,knows:Xt(i("knows")),notes:String(i("notes")).trim()}}).filter(n=>n.actor_id&&n.target_id),a={scene:{location:Re(t,"scene-location"),present:Xt(Re(t,"scene-present")),recent_events:Qr(Re(t,"scene-events")),notes:Re(t,"scene-notes"),image_url:w.data?.scene?.image_url??null},beliefs:r};try{return w.data=await D("PUT",Ie(w.selected),a),w.error="",me(e),b("本场状态已保存"),!0}catch(n){return b($(n),!0),!1}}function rr(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target,a=r.closest("[data-scene-kind]");if(a){let i=a.dataset.sceneKind||"",o=a.dataset.sceneOwner||"",s=a.dataset.sceneChat||"",l=a.dataset.sceneTitle||s;w.selected={kind:i,owner:o,chat:s,title:l},await Ce(e,w.selected);return}let n=r.closest("[data-act]")?.dataset.act;if(n==="scene-refresh"){w.selected&&await Ce(e,w.selected);return}if(n==="belief-add"){let i=e.querySelector("[data-beliefs]");if(!i)return;i.querySelector(".bsx-empty")&&(i.innerHTML=""),i.insertAdjacentHTML("beforeend",er());return}if(n==="belief-del"){r.closest("[data-belief]")?.remove();return}if(n==="scene-extract"){if(!w.selected)return;let i=r.closest("[data-act]");i&&(i.disabled=!0);try{w.data=await D("POST",Ie(w.selected,"/extract"),{limit:20}),w.error="",me(e),b("已推断，确认后点保存")}catch(o){b($(o),!0)}finally{i?.isConnected&&(i.disabled=!1)}return}if(n==="scene-image"){if(!w.selected)return;let i=r.closest("[data-act]");i&&(i.disabled=!0);try{if(!await Zt(e))return;b("正在按本场状态生成场景图…");let o=await D("POST",Ie(w.selected,"/image"),{});b(o.url?"场景图已生成并写回本场状态":"场景图已生成"),await Ce(e,w.selected)}catch(o){b(`生成场景图失败：${$(o)}`,!0)}finally{i?.isConnected&&(i.disabled=!1)}return}n==="scene-save"&&await Zt(e)}))}var x=H,g={list:[],card:null,selected:"",view:"detail"},ge={},qe={},G={models:[],current:""};async function Yr(){if(!Object.keys(ge).length)try{let e=await T("api/actors");for(let t of e)qe[t.id]=t,t.world_id&&(ge[t.id]=t.world_id)}catch(e){console.warn("可选数据读取失败，角色暂不显示所属世界",e)}}async function Xr(){if(!G.models.length)try{let e=await T("api/models");G.models=Array.isArray(e.models)?e.models:[],G.current=String(e.current||"")}catch(e){console.warn("模型目录读取失败，角色模型暂只显示跟随全局",e)}}function ar(e){if(!e)return`跟随全局${G.current?` · ${G.current}`:""}`;let t=G.models.find(r=>r.id===e);return t?.display_name&&t.display_name!==e?`${t.display_name}（${e}）`:e}function Zr(e){let t=G.models,r=G.current,a=[],n=(o,s,l)=>{let c=o===e,d=`${s} ${l} ${o}`.toLowerCase();return`<button type="button" class="bsx-model-option${c?" active":""}" role="option" aria-selected="${c?"true":"false"}" data-char-model-option="${x(o)}" data-model-search="${x(d)}">
      <span class="bsx-model-option-text"><b>${x(s)}</b>${l?`<small>${x(l)}</small>`:""}</span>
      <span class="bsx-model-check" aria-hidden="true">✓</span>
    </button>`};a.push(n("","跟随全局",r?`使用全局演员模型 · ${r}`:"使用全局演员模型"));let i=new Set(["",e]);for(let o of t){let s=String(o?.id||"").trim();if(!s||i.has(s))continue;i.add(s);let l=o.display_name&&o.display_name!==s?String(o.display_name):s,c=Number(o.context_length||o.context_window||o.max_input_tokens||0),d=!Number.isFinite(c)||c<=0?"":c>=1e6?`${(c/1e6).toFixed(c%1e6===0?0:1)}M`:`${Math.round(c/1e3)}K`;a.push(n(s,l,`${s}${d?` · ${d}`:""}`))}return e&&!t.some(o=>o.id===e)&&a.push(n(e,e,"当前配置")),`<div class="bsx-model-picker" data-role="char-model-picker">
    <input type="hidden" name="actor_model" value="${x(e)}" data-role="char-model-value">
    <button type="button" class="bsx-model-trigger" data-act="char-model-toggle" aria-haspopup="listbox" aria-expanded="false">
      <span data-role="char-model-label">${x(ar(e))}</span>
      <span class="bsx-model-caret" aria-hidden="true">⌄</span>
    </button>
    <div class="bsx-model-pop" hidden data-role="char-model-pop">
      <input type="search" class="bsx-model-search" placeholder="搜索模型…" aria-label="搜索模型" autocomplete="off" data-role="char-model-search">
      <div class="bsx-model-list" role="listbox" aria-label="角色模型">${a.join("")}</div>
    </div>
  </div>`}function nr(e={key:"",value:"",note:""}){return`<div class="bsx-custom-row" data-char-cf-row>
    <input type="text" data-char-cf-key value="${x(e.key)}" placeholder="字段名，例如 惯用武器 / 口头禅" aria-label="角色自定义字段名" autocomplete="off" />
    <input type="text" data-char-cf-value value="${x(e.value)}" placeholder="内容" aria-label="角色自定义字段内容" autocomplete="off" />
    <input type="text" data-char-cf-note value="${x(e.note)}" placeholder="备注（可选）" aria-label="角色自定义字段备注" autocomplete="off" />
    <button class="bsx-btn danger" type="button" data-act="char-cf-remove">删除</button>
  </div>`}function ea(e){let t=e.profile?.custom_fields;return Array.isArray(t)?t.map(r=>({key:String(r.key??"").trim(),value:String(r.value??"").trim(),note:String(r.note??"").trim()})).filter(r=>r.key||r.value||r.note):[]}function ta(e){return Array.from(e.querySelectorAll("[data-char-cf-row]")).map(t=>({key:(t.querySelector("[data-char-cf-key]")?.value??"").trim(),value:(t.querySelector("[data-char-cf-value]")?.value??"").trim(),note:(t.querySelector("[data-char-cf-note]")?.value??"").trim()})).filter(t=>t.key||t.value||t.note)}function ra(e){let t=!e.id,r=e.profile||{},a=ea(e),n=e.id?String(qe[e.id]?.model||"").trim():"",i=e.has_avatar&&e.id?`<img src="${x(Se(e.id))}" alt="">`:x(B(e.name));return`
    <form class="bsx-form" data-form="character" autocomplete="off">
      <div class="bsx-detail-head">
        <div><h3>${x(t?"新角色":e.name||"未命名")}</h3><span class="sub">${x(t?"保存后写入角色库":`ID · ${e.id}`)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="char-new">新建</button>
          ${t?"":'<button class="bsx-btn danger" type="button" data-act="char-delete">删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-avatar-editor">
        <span class="bsx-avatar" data-role="char-avatar-preview">${i}</span>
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
        ${h("名称","name",e.name)}
        ${h("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      </div>
      <div class="bsx-field"><label for="bsx-character-voice">朗读音色</label><select id="bsx-character-voice" name="voice">${St(e.voice||"")}</select></div>
      <div class="bsx-field"><label>角色模型</label>${Zr(n)}</div>
      ${h("描述","description",e.description,{textarea:!0,rows:4})}
      ${h("人格","personality",e.personality,{textarea:!0,rows:3})}
      ${h("场景","scenario",e.scenario,{textarea:!0,rows:3})}
      ${h("开场白","first_mes",e.first_mes,{textarea:!0,rows:3})}
      <section class="bsx-world-profile" data-role="character-profile" aria-label="角色基础资料">
        <div><h4>角色基础资料</h4><p class="sub">结构化记录身份、外貌、价值观、目标、恐惧和秘密，方便筛选、设定互检与后续配置编辑；留空不写。</p></div>
        <div class="bsx-grid">
          ${h("性别 / 称谓","profile-gender",r.gender||"",{placeholder:"例如：女 / 无"})}
          ${h("年龄","profile-age",r.age||"",{placeholder:"例如：27 / 三百余岁"})}
          ${h("种族","profile-species",r.species||"",{placeholder:"例如：人类 / 灵体"})}
          ${h("职业 / 身份","profile-occupation",r.occupation||"",{placeholder:"例如：丹房执事"})}
        </div>
        ${h("外貌特征","profile-appearance",r.appearance||"",{textarea:!0,rows:2})}
        <div class="bsx-grid">
          ${h("价值观 / 底线","profile-values",r.values||"",{textarea:!0,rows:2})}
          ${h("目标 / 动机","profile-goals",r.goals||"",{textarea:!0,rows:2})}
        </div>
        <div class="bsx-grid">
          ${h("恐惧 / 软肋","profile-fears",r.fears||"",{textarea:!0,rows:2})}
          ${h("秘密（仅配置用）","profile-secrets",r.secrets||"",{textarea:!0,rows:2})}
        </div>
        <div class="bsx-field">
          <label>自定义字段</label>
          <div class="bsx-custom-rows" data-role="character-custom-rows">${a.length?a.map(nr).join(""):'<p class="bsx-custom-empty">还没有自定义字段。可按题材添加“惯用武器”“口头禅”等专属信息。</p>'}</div>
          <div><button class="bsx-btn" type="button" data-act="char-cf-add">+ 添加自定义字段</button></div>
        </div>
      </section>
      <details class="bsx-more">
        <summary>进阶设定：提示词与开场变体</summary>
        <div class="bsx-more-body">
          ${h("系统提示","system_prompt",e.system_prompt,{textarea:!0,rows:3})}
          ${h("后置指令","post_history_instructions",e.post_history_instructions,{textarea:!0,rows:3})}
          ${h("备选开场（每行一条）","alternate_greetings_text",(e.alternate_greetings||[]).join(`
`),{textarea:!0,rows:3})}
          ${h("群专用开场（每行一条）","group_only_greetings_text",(e.group_only_greetings||[]).join(`
`),{textarea:!0,rows:3})}
          ${h("对话示例","mes_example",e.mes_example,{textarea:!0,rows:4})}
          ${h("补充说明","creator_notes",e.creator_notes,{textarea:!0,rows:3})}
        </div>
      </details>
      <details class="bsx-more">
        <summary>开发者配置：世界书条目 / 正则脚本 / 深度提示（谨慎修改）</summary>
        <div class="bsx-more-body">
          <p class="bsx-note">这些是角色卡里的结构化配置，不是聊天记录等运行数据：内嵌世界书会并入该角色可用世界书，正则脚本在生成与编辑时改写文本，深度提示按深度插入提示词。普通创作不用填；修改前建议先备份角色卡。</p>
          <div class="bsx-grid">
            ${h("创作者","creator",e.creator)}
            ${h("版本","character_version",e.character_version)}
          </div>
          ${h("内嵌世界书 JSON（对象，entries 条目数组）","character_book_json",e.character_book?JSON.stringify(e.character_book,null,2):"",{textarea:!0,rows:4})}
          ${h("正则脚本 JSON 数组（find / replace / placement / enabled / promptOnly / minDepth / maxDepth / runOnEdit）","regex_scripts_json",JSON.stringify(e.regex_scripts||[],null,2),{textarea:!0,rows:4})}
          ${h("深度提示 JSON（depth / role / prompt）","depth_prompt_json",e.depth_prompt?JSON.stringify(e.depth_prompt,null,2):"",{textarea:!0,rows:3})}
        </div>
      </details>
    </form>`}function Ne(e){let r=(g.list||[]).filter(l=>Y(ge[l.id])),a=r.length?ce(r,l=>ge[l.id]||"",l=>`
      <button class="bsx-row ${l.id===g.selected?"active":""}" type="button" data-char="${x(l.id)}">
        <span class="bsx-avatar" data-role="char-row-avatar">${l.has_avatar?`<img src="${x(Se(l.id))}" alt="">`:x(B(l.name))}</span>
        <span class="bsx-row-text"><b>${x(l.name||l.id)}</b><small>${x(Array.from(new Set([...(l.tags||[]).slice(0,2)])).join(" · ")||l.id)}</small></span>
      </button>`):R()?C(`${R()} 还没有角色`,"这个世界的角色要在演员里绑定 world_id；切换「全部世界」能看到其它世界的角色，或直接新建一张卡。"):C("还没有角色","去设定师「成团」生成第一组，或从角色卡导入；新建后会在左侧出现。"),n=!!g.card?.id,i=n&&g.view==="memory"?"memory":n&&g.view==="assets"?"assets":"detail",o=n?`<div class="bsx-tabs" role="tablist" aria-label="角色详情">
        <button class="bsx-tab ${i==="detail"?"active":""}" type="button" role="tab" aria-selected="${i==="detail"?"true":"false"}" data-char-view="detail">角色设定</button>
        <button class="bsx-tab ${i==="assets"?"active":""}" type="button" role="tab" aria-selected="${i==="assets"?"true":"false"}" data-char-view="assets">立绘</button>
        <button class="bsx-tab ${i==="memory"?"active":""}" type="button" role="tab" aria-selected="${i==="memory"?"true":"false"}" data-char-view="memory">记忆</button>
      </div>`:"",s=g.card?i==="memory"?`${o}<div class="bsx-mem-host" data-role="char-memory"></div>`:i==="assets"?`${o}<div class="bsx-assets-host" data-role="char-assets"></div>`:`${o}${ra(g.card)}`:'<div class="bsx-detail-head"><div><h3>角色</h3><span class="sub">角色卡是跨世界素材，出场到哪个世界由演员的世界决定</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="char-new">新建角色</button></div></div>';if(e.innerHTML=U({kicker:"Under World",title:"角色",count:R()?`${r.length} 张 · ${R()}`:`${r.length} 张 · ${new Set(r.map(l=>ge[l.id]).filter(Boolean)).size} 个世界`,rows:a,detail:s}),i==="memory"&&g.card?.id){let l=e.querySelector('[data-role="char-memory"]');l&&Me(l,{characterId:g.card.id,title:g.card.name||g.card.id})}if(i==="assets"&&g.card?.id){let l=e.querySelector('[data-role="char-assets"]');l&&Qt(l,{characterId:g.card.id,characterName:g.card.name||g.card.id})}}function or(e,t,r,a=r){let n=x(B(g.card?.name||t)),i=r?`<img src="${x(Se(t))}" alt="">`:n,o=e.querySelector('[data-role="char-avatar-preview"]');o&&(o.innerHTML=i);for(let l of e.querySelectorAll("[data-char]")){if(l.dataset.char!==t)continue;let c=l.querySelector('[data-role="char-row-avatar"]');c&&(c.innerHTML=i)}let s=e.querySelector('[data-act="char-avatar-clear"]');s&&(s.hidden=!a)}async function ot(e){if(e.innerHTML='<div class="bsx-loading">读取角色库…</div>',await Promise.all([Yr(),Xr()]),g.list=await T("api/characters"),g.card&&!g.list.some(t=>t.id===g.card.id)&&(g.card=null),!g.card&&g.list.length&&(g.selected=g.list[0].id,g.card=await T(`api/characters/${encodeURIComponent(g.selected)}`)),g.card?.id){let t=g.list.find(r=>r.id===g.card.id);g.card.has_avatar=!!t?.has_avatar,g.card.has_custom_avatar=!!t?.has_custom_avatar}Ne(e)}function aa(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target,a=r.closest("[data-char-model-option]");if(a){let c=a.closest("[data-role='char-model-picker']");if(c){let d=a.dataset.charModelOption||"",y=c.querySelector("[data-role='char-model-value']"),S=c.querySelector("[data-role='char-model-label']"),v=c.querySelector("[data-role='char-model-pop']"),m=c.querySelector("[data-act='char-model-toggle']");y&&(y.value=d),S&&(S.textContent=ar(d));for(let f of c.querySelectorAll("[data-char-model-option]")){let M=(f.dataset.charModelOption||"")===d;f.classList.toggle("active",M),f.setAttribute("aria-selected",M?"true":"false")}v&&(v.hidden=!0),m&&m.setAttribute("aria-expanded","false")}return}let n=r.closest("[data-act='char-model-toggle']");if(n){let c=n.closest("[data-role='char-model-picker']"),d=c?.querySelector("[data-role='char-model-pop']");if(c&&d){let y=d.hidden;if(d.hidden=!y,n.setAttribute("aria-expanded",y?"true":"false"),y){let S=d.querySelector("[data-role='char-model-search']");if(S){S.value="";for(let v of d.querySelectorAll("[data-char-model-option]"))v.hidden=!1;S.focus()}}}return}let i=r.closest("[data-char-view]");if(i&&e.contains(i)){let c=i.dataset.charView;g.view=c==="memory"?"memory":c==="assets"?"assets":"detail",Ne(e);return}let o=r.closest("[data-char]");if(o&&e.contains(o)){try{g.selected=o.dataset.char||"",g.card=await T(`api/characters/${encodeURIComponent(g.selected)}`),g.card.has_avatar=!!g.list?.find(c=>c.id===g.selected)?.has_avatar,g.card.has_custom_avatar=!!g.list?.find(c=>c.id===g.selected)?.has_custom_avatar,Ne(e)}catch(c){b($(c),!0)}return}let s=r.closest("[data-act]")?.dataset.act;if(s==="char-avatar-pick"){e.querySelector('[data-role="char-avatar-input"]')?.click();return}if(s==="char-avatar-clear"&&g.card?.id){if(!await F("恢复角色卡自带头像？当前上传的头像会被删除。",{title:"恢复默认头像",confirmLabel:"恢复"}))return;try{await D("DELETE",`api/characters/${encodeURIComponent(g.card.id)}/avatar`),g.list=await T("api/characters");let c=g.list.find(d=>d.id===g.card.id);g.card.has_avatar=!!c?.has_avatar,g.card.has_custom_avatar=!1,or(e,g.card.id,g.card.has_avatar,!1),b("已恢复默认头像"),window.dispatchEvent(new CustomEvent(re.characterAvatarChanged,{detail:{id:g.card.id}}))}catch(c){b($(c),!0)}return}if(s==="char-cf-add"&&g.card){let c=e.querySelector('[data-role="character-custom-rows"]');c&&(c.querySelector(".bsx-custom-empty")?.remove(),c.insertAdjacentHTML("beforeend",nr()),c.querySelector("[data-char-cf-row]:last-child [data-char-cf-key]")?.focus());return}let l=r.closest("[data-char-cf-row]");if(l&&s==="char-cf-remove"){l.remove();return}if(s==="char-new"&&(g.selected="",g.card={name:"新角色",tags:[],has_avatar:!1,has_custom_avatar:!1},Ne(e),e.querySelector('input[name="name"]')?.focus()),s==="char-delete"&&g.card?.id){if(!await F(`删除角色「${g.card.name||g.card.id}」？聊天记录会保留。`,{title:"删除角色",confirmLabel:"删除"}))return;try{await D("DELETE",`api/characters/${encodeURIComponent(g.card.id)}`),g.card=null,g.selected="",await ot(e),b("角色已删除")}catch(c){b($(c),!0)}}}),e.addEventListener("input",t=>{let r=t.target.closest('[data-role="char-model-search"]');if(!r)return;let a=r.closest('[data-role="char-model-picker"]');if(!a)return;let n=r.value.trim().toLowerCase();for(let i of a.querySelectorAll("[data-char-model-option]"))i.hidden=!!n&&!String(i.dataset.modelSearch||"").includes(n)}),document.addEventListener("click",t=>{if(t.target instanceof Element&&!t.target.closest("[data-role='char-model-picker']")){for(let r of e.querySelectorAll('[data-role="char-model-pop"]'))r.hidden=!0;for(let r of e.querySelectorAll("[data-act='char-model-toggle']"))r.setAttribute("aria-expanded","false")}}),e.addEventListener("change",async t=>{let r=t.target.closest('[data-role="char-avatar-input"]');if(!r)return;let a=r.files?.[0];r.value="",a&&await na(e,a)}),e.addEventListener("submit",async t=>{let r=t.target;if(r.dataset.form!=="character")return;t.preventDefault();let a=new FormData(r),n={...g.card};for(let s of["name","creator","character_version","description","personality","scenario","first_mes","mes_example","creator_notes","system_prompt","post_history_instructions"])a.has(s)&&(n[s]=String(a.get(s)??""));n.tags=String(a.get("tags")||"").split(",").map(s=>s.trim()).filter(Boolean),n.voice=String(a.get("voice")||"").trim()||null;let i=String(a.get("actor_model")||"").trim(),o={...n.profile};for(let s of["gender","age","species","occupation","appearance","values","goals","fears","secrets"])a.has(`profile-${s}`)&&(o[s]=String(a.get(`profile-${s}`)??"").trim());o.custom_fields=ta(r),n.profile=o;try{if(a.has("alternate_greetings_text")&&(n.alternate_greetings=Ge(a.get("alternate_greetings_text"))),a.has("group_only_greetings_text")&&(n.group_only_greetings=Ge(a.get("group_only_greetings_text"))),a.has("character_book_json")&&(n.character_book=Ee(a.get("character_book_json"),null),n.character_book!==null&&(typeof n.character_book!="object"||Array.isArray(n.character_book))))throw new Error("内嵌世界书必须是 JSON 对象（含 entries 数组）");if(a.has("regex_scripts_json")&&(n.regex_scripts=Ee(a.get("regex_scripts_json"),[]),!Array.isArray(n.regex_scripts)))throw new Error("正则脚本必须是 JSON 数组");if(a.has("depth_prompt_json")&&(n.depth_prompt=Ee(a.get("depth_prompt_json"),null),n.depth_prompt!==null&&(typeof n.depth_prompt!="object"||Array.isArray(n.depth_prompt))))throw new Error("深度提示必须是 JSON 对象");delete n.has_avatar;let s=typeof n.id=="string"?n.id:"",l=s?await z(`api/characters/${encodeURIComponent(s)}`,n):await O("api/characters",n);if(g.card=l,g.selected=l.id||"",l.id){let c=qe[l.id]||{};try{let d=await z(`api/actors/${encodeURIComponent(l.id)}`,{...c,id:l.id,kind:c.kind||"character",display_name:c.display_name||l.name||l.id,model:i||null});qe[l.id]=d}catch(d){b(`角色已保存，但角色模型保存失败：${$(d)}`,!0)}}await ot(e),b("角色已保存")}catch(s){b($(s),!0)}}))}async function na(e,t){if(!g.card?.id){b("先保存角色，再上传头像",!0);return}try{b("正在处理头像…");let r=await Te(t),a=await fetch(A(`api/characters/${encodeURIComponent(g.card.id)}/avatar`),N({method:"PUT",headers:{"content-type":"image/png"},body:r}));if(!a.ok){let i=await a.json().catch(()=>({}));throw new Error(i.error||`上传失败（${a.status}）`)}g.card.has_avatar=!0,g.card.has_custom_avatar=!0;let n=g.list?.find(i=>i.id===g.card.id);n&&(n.has_avatar=!0),n&&(n.has_custom_avatar=!0),or(e,g.card.id,!0,!0),b("头像已更新"),window.dispatchEvent(new CustomEvent(re.characterAvatarChanged,{detail:{id:g.card.id}}))}catch(r){b(`头像上传失败：${$(r)}`,!0)}}var u={list:[],name:"",book:null,view:"book",consistency:null,consistencyLoading:!1,consistencyError:"",consistencyScope:"world",consistencyProjectId:"",consistencyText:"",projects:[]};function oa(e){let t=e.evidence||{};return typeof t.snippet=="string"&&t.snippet.trim()?`原文：${t.snippet}`:Array.isArray(t.entries)?`涉及条目：${t.entries.map(r=>String(r)).join("、")}`:Array.isArray(t.ids)?`涉及记忆：${t.ids.map(r=>String(r)).join("、")}`:e.code}function ir(){if(u.consistencyLoading)return'<section class="bsx-note" data-role="world-consistency" aria-live="polite">正在核对触发词、条目正文、角色与记忆…</section>';if(u.consistencyError)return`<section class="bsx-note" data-role="world-consistency">检查失败：${x(u.consistencyError)}</section>`;let e=u.consistency;if(!e)return"";let t=e.checked||{},r=[];t.world_entries!=null&&r.push(`${String(t.world_entries)} 条世界书设定`),t.project_entries!=null&&r.push(`${String(t.project_entries)} 条草稿设定`),t.characters!=null&&r.push(`${String(t.characters)} 位角色`),t.project_characters!=null&&r.push(`${String(t.project_characters)} 位草稿角色`),t.memories!=null&&r.push(`${String(t.memories)} 条记忆`),t.text_chars!=null&&r.push(`待检正文 ${String(t.text_chars)} 字`);let a=o=>o==="error"?"错误":o==="warning"?"提醒":"提示",n=o=>o==="error"?"错":o==="warning"?"醒":"提",i=e.issues.length?e.issues.map(o=>`<div class="bsx-row" data-consistency-severity="${x(o.severity)}">
        <span class="bsx-avatar">${n(o.severity)}</span>
        <span class="bsx-row-text"><b>${a(o.severity)} · ${x(o.message)}</b><small>${x(oa(o))}</small></span>
      </div>`).join(""):'<p class="sub">没有发现规则层面的冲突、重复或缺口。</p>';return`<section class="bsx-note" data-role="world-consistency" aria-label="一致性检查结果">
    <div><h4>一致性检查 · ${e.ok?"没有硬伤":"有错误项"}</h4><p class="sub">严重 ${e.counts.error} · 提醒 ${e.counts.warning} · 提示 ${e.counts.info}${r.length?` · 已检查 ${r.join("、")}`:""}</p></div>
    ${i}
  </section>`}function ia(){let e=u.consistencyScope==="project",t=u.consistencyProjectId||e&&u.projects[0]?.id||"",r=u.projects.length?u.projects.map(a=>{let n=[a.adopted_world?`世界：${a.adopted_world}`:"",typeof a.chapter_count=="number"?`${a.chapter_count} 章`:""].filter(Boolean);return`<option value="${x(a.id)}" ${a.id===t?"selected":""}>${x(a.title||a.id)}${n.length?`（${x(n.join(" · "))}）`:""}</option>`}).join(""):'<option value="">暂无小说草稿</option>';return`<section class="bsx-world-profile" data-role="world-consistency-controls" aria-label="一致性检查范围">
    <div><h4>一致性检查范围</h4><p class="sub">世界书范围检查已保存设定；小说草稿范围读取项目绑定的世界书、角色与场景文本。待检正文可选，小说草稿范围留空时检查草稿全文。</p></div>
    <div class="bsx-grid">
      <div class="bsx-field">
        <label for="consistencyScope">检查范围</label>
        <select id="consistencyScope" data-role="consistency-scope">
          <option value="world" ${e?"":"selected"}>当前世界书</option>
          <option value="project" ${e?"selected":""}>小说草稿 + 待检正文</option>
        </select>
      </div>
      <div class="bsx-field" data-role="consistency-project-field" ${e?"":"hidden"}>
        <label for="consistencyProject">小说项目</label>
        <select id="consistencyProject" data-role="consistency-project" ${u.projects.length?"":"disabled"}>${r}</select>
      </div>
    </div>
    <div class="bsx-field">
      <label for="consistencyText">待检正文（可选）</label>
      <textarea id="consistencyText" data-role="consistency-text" rows="3" placeholder="粘贴要检查的正文片段；小说草稿范围留空时使用草稿正文">${x(u.consistencyText)}</textarea>
    </div>
  </section>`}function Ae(e){let t=e.querySelector('[data-role="world-consistency-host"]');t&&(t.innerHTML=ir());let r=e.querySelector('[data-role="consistency-project-field"]');r&&(r.hidden=u.consistencyScope!=="project");let a=e.querySelector('[data-act="world-consistency"]');a&&(a.disabled=u.consistencyLoading,a.textContent=u.consistencyLoading?"检查中…":"一致性检查")}function sr(e){return`<div class="bsx-custom-row" data-world-custom-row>
    <input type="text" data-custom-key value="${x(e.key)}" placeholder="字段名，例如 灵气等级" aria-label="自定义字段名" autocomplete="off" />
    <input type="text" data-custom-value value="${x(e.value)}" placeholder="内容，例如 炼气→筑基→金丹" aria-label="自定义字段内容" autocomplete="off" />
    <input type="text" data-custom-note value="${x(e.note)}" placeholder="备注（可选）" aria-label="自定义字段备注" autocomplete="off" />
    <button class="bsx-btn danger" type="button" data-act="world-custom-remove">删除</button>
  </div>`}function lr(e){return e.length?e.map(sr).join(""):'<p class="bsx-custom-empty">还没有自定义字段。可添加“灵气等级”“科技水平”等本世界专属字段。</p>'}function sa(e){let t=e.custom_fields;return Array.isArray(t)?t.filter(r=>!!r&&typeof r=="object"&&!Array.isArray(r)).map(r=>({key:String(r.key??"").trim(),value:String(r.value??"").trim(),note:String(r.note??"").trim()})).filter(r=>r.key||r.value||r.note):[]}function la(e,t){let r=n=>e.querySelector(`[name="${n}"]`)?.value??"",a=Array.from(e.querySelectorAll("[data-world-custom-row]")).map(n=>({key:(n.querySelector("[data-custom-key]")?.value??"").trim(),value:(n.querySelector("[data-custom-value]")?.value??"").trim(),note:(n.querySelector("[data-custom-note]")?.value??"").trim()})).filter(n=>n.key||n.value||n.note);return{...t,genre:r("world-genre").trim(),summary:r("world-summary").trim(),era:r("world-era").trim(),tone:r("world-tone").trim(),tags:r("world-tags").split(/[,，、\n]/).map(n=>n.trim()).filter(Boolean),custom_fields:a}}function it(e){let t=u.list||[],r=t.length?t.map(o=>{let s=typeof o.genre=="string"?o.genre.trim():"";return`
      <button class="bsx-row ${o.name===u.name?"active":""}" type="button" data-world="${x(o.name)}">
        <span class="bsx-avatar">${x(B(o.name))}</span>
        <span class="bsx-row-text"><b>${x(o.name)}</b><small>${x(String(o.entries??0))} 条设定${s?` · ${x(s)}`:""}</small></span>
      </button>`}).join(""):C("还没有世界书","可去设定师「世界」生成，或新建一本世界书后添加条目。"),a=u.view==="memory"?"memory":"book",n=u.book?`<div class="bsx-tabs" role="tablist" aria-label="世界书详情">
        <button class="bsx-tab ${a==="book"?"active":""}" type="button" role="tab" aria-selected="${a==="book"?"true":"false"}" data-world-view="book">世界书</button>
        <button class="bsx-tab ${a==="memory"?"active":""}" type="button" role="tab" aria-selected="${a==="memory"?"true":"false"}" data-world-view="memory">世界记忆</button>
      </div>`:"",i=u.book?a==="memory"?`${n}<div class="bsx-mem-host" data-role="world-memory"></div>`:`${n}
      <div class="bsx-detail-head">
        <div><h3>${x(u.name)}</h3><span class="sub">世界资料 + 设定条目 · JSON 按 entries 对象写入</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="world-new">新建</button>
          <button class="bsx-btn" type="button" data-act="world-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="world-export">导出</button>
          <button class="bsx-btn" type="button" data-act="world-consistency" title="检查当前世界书、小说草稿或一段待检正文；有未保存改动请先保存">一致性检查</button>
          <button class="bsx-btn danger" type="button" data-act="world-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="world-save">保存</button>
        </div>
      </div>
      ${ia()}
      <div data-role="world-consistency-host">${ir()}</div>
      <section class="bsx-world-profile" data-role="world-profile" aria-label="世界资料">
        <div><h4>世界资料</h4><p class="sub">通用字段所有世界共用；题材不设限，特殊规则写进自定义字段，方便 Agent 按题材创造。</p></div>
        <div class="bsx-grid">
          ${h("题材 / 类型","world-genre",typeof u.book.genre=="string"?u.book.genre:"",{placeholder:"修仙、现代、末世或自创题材"})}
          ${h("时代与舞台","world-era",typeof u.book.era=="string"?u.book.era:"",{placeholder:"例如：灵气复苏三百年后"})}
          ${h("基调与氛围","world-tone",typeof u.book.tone=="string"?u.book.tone:"",{placeholder:"例如：克制、悬疑、冷幽默"})}
          ${h("标签（逗号分隔）","world-tags",Array.isArray(u.book.tags)?u.book.tags.join("、"):"",{placeholder:"东方玄幻, 宗门"})}
        </div>
        ${h("一句话简介","world-summary",typeof u.book.summary=="string"?u.book.summary:"",{textarea:!0,rows:2})}
        <div class="bsx-field">
          <label>自定义字段</label>
          <div class="bsx-custom-rows" data-role="world-custom-rows">${lr(sa(u.book))}</div>
          <div><button class="bsx-btn" type="button" data-act="world-custom-add">+ 添加自定义字段</button></div>
        </div>
      </section>
      <p class="bsx-note">键名是条目 UID，值是世界书条目。可以直接改 JSON；保存前会校验对象结构。</p>
      <textarea class="bsx-json" id="bsx-world-json" name="world-json" aria-label="世界书 entries JSON" data-role="world-json" spellcheck="false">${x(JSON.stringify(u.book.entries||{},null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>世界书</h3><span class="sub">选择左侧世界书，或新建一本</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button></div></div>';if(e.innerHTML=U({kicker:"World",title:"世界书",count:`${t.length} 本`,rows:r,detail:i}),a==="memory"&&u.book&&u.name){let o=e.querySelector('[data-role="world-memory"]');o&&Me(o,{worldId:u.name,title:u.name})}}async function be(e){e.innerHTML='<div class="bsx-loading">读取世界书…</div>',u.consistency=null,u.consistencyError="",u.consistencyLoading=!1,u.consistencyScope="world",u.consistencyProjectId="",u.consistencyText="",u.list=await T("api/worlds");try{let a=await T("api/creator/novel/projects");u.projects=Array.isArray(a?.projects)?a.projects:[]}catch{u.projects=[]}let t=R(),r=!!t&&u.list.some(a=>a.name===t);if(r&&u.name!==t&&(u.name=t,u.book=null),u.name&&!u.list.some(a=>a.name===u.name)&&(u.book=null),!u.book&&u.list.length){let a=r?t:u.list[0].name;u.name=a,u.book=await T(`api/worlds/${encodeURIComponent(u.name)}`)}it(e)}function ca(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target,a=r.closest("[data-world-view]");if(a&&e.contains(a)){u.view=a.dataset.worldView==="memory"?"memory":"book",it(e);return}let n=r.closest("[data-world]");if(n&&e.contains(n)){try{u.name=n.dataset.world||"",u.consistency=null,u.consistencyError="",u.consistencyScope="world",u.consistencyProjectId="",u.consistencyText="",u.book=await T(`api/worlds/${encodeURIComponent(u.name)}`),it(e)}catch(o){b($(o),!0)}return}let i=r.closest("[data-act]")?.dataset.act;if(i==="world-custom-add"&&u.book){let o=e.querySelector('[data-role="world-custom-rows"]');if(!o)return;o.querySelector(".bsx-custom-empty")?.remove(),o.insertAdjacentHTML("beforeend",sr({key:"",value:"",note:""}));return}if(i==="world-custom-remove"&&u.book){let o=r.closest("[data-world-custom-row]"),s=o?.parentElement;o?.remove(),s&&!s.querySelector("[data-world-custom-row]")&&(s.innerHTML=lr([]));return}if(i==="world-consistency"&&u.name){let o=e.querySelector('[data-role="consistency-scope"]'),s=e.querySelector('[data-role="consistency-project"]'),l=e.querySelector('[data-role="consistency-text"]'),c=o?.value==="project"?"project":"world",d=c==="project"?(s?.value||u.consistencyProjectId).trim():"";if(c==="project"&&!d){u.consistency=null,u.consistencyError="请选择小说草稿",Ae(e);return}u.consistencyScope=c,u.consistencyProjectId=d,u.consistencyText=l?.value??u.consistencyText,u.consistencyLoading=!0,u.consistencyError="",Ae(e);let y=c==="project"?{project_id:d}:{world:u.name},S=u.consistencyText.trim();S&&(y.text=S);try{u.consistency=await O("api/creator/consistency/check",y)}catch(v){u.consistency=null,u.consistencyError=$(v)}finally{u.consistencyLoading=!1,Ae(e)}return}if(i==="world-import")try{let o=await Je();if(!o)return;let s=await Ue(o),l=s&&typeof s=="object"&&!Array.isArray(s)?s:null,c=!!l&&!!l.entries&&typeof l.entries=="object"&&!Array.isArray(l.entries),d=l?c?l.entries:l:null;if(!d||typeof d!="object"||Array.isArray(d))throw new Error("世界书 JSON 必须是 { entries: {...} } 或条目对象");let y={};if(l&&c)for(let m of["genre","summary","era","tone","tags","custom_fields"])l[m]!==void 0&&(y[m]=l[m]);let S=o.name.replace(/\.json$/i,""),v=String(l?.name||S||"导入世界书").trim();if(u.list?.some(m=>m.name===v)&&!await F(`世界书「${v}」已存在，覆盖？`,{title:"覆盖世界书",confirmLabel:"覆盖"}))return;await O(`api/worlds/${encodeURIComponent(v)}`,{...y,entries:d}),u.name=v,u.book={...y,entries:d},await be(e),b(`世界书「${v}」已导入 ${Object.keys(d).length} 条`)}catch(o){b(`导入世界书失败：${$(o)}`,!0)}if(i==="world-export"&&u.name)try{await we(`api/worlds/${encodeURIComponent(u.name)}/export`,Ke(u.name,"world"))}catch(o){b(`导出世界书失败：${$(o)}`,!0)}if(i==="world-new"){let o=await xe({title:"新建世界书",message:"世界书名称（会作为文件名）",placeholder:"例如：主线世界",confirmLabel:"创建"});if(!o)return;try{let s=await O(`api/worlds/${encodeURIComponent(o.trim())}`,{entries:{}});u.name=s.name||o.trim(),u.book={entries:{}},await be(e),b("世界书已创建")}catch(s){b($(s),!0)}}if(i==="world-save"&&u.name)try{let o=$e(e,'[data-role="world-json"]')||"{}",s=JSON.parse(o);if(!s||typeof s!="object"||Array.isArray(s))throw new Error("entries 必须是对象");let c={...la(e,u.book||{}),entries:s};await z(`api/worlds/${encodeURIComponent(u.name)}`,c),u.book=c,await be(e),b("世界书已保存")}catch(o){b($(o),!0)}if(i==="world-delete"&&u.name){if(!await F(`删除世界书「${u.name}」？`,{title:"删除世界书",confirmLabel:"删除"}))return;try{await D("DELETE",`api/worlds/${encodeURIComponent(u.name)}`),u.name="",u.book=null,await be(e),b("世界书已删除")}catch(o){b($(o),!0)}}}),e.addEventListener("change",t=>{let r=t.target;if(r.matches('[data-role="consistency-scope"]')){let a=r;u.consistencyScope=a.value==="project"?"project":"world",u.consistencyScope==="project"&&!u.consistencyProjectId&&u.projects.length&&(u.consistencyProjectId=u.projects[0].id);let n=e.querySelector('[data-role="consistency-project"]');n&&u.consistencyScope==="project"&&!n.value&&u.consistencyProjectId&&(n.value=u.consistencyProjectId),Ae(e);return}r.matches('[data-role="consistency-project"]')&&(u.consistencyProjectId=r.value)}),e.addEventListener("input",t=>{let r=t.target;r.matches('[data-role="consistency-text"]')&&(u.consistencyText=r.value)}))}var k={list:[],id:"",group:null,view:"detail"};function cr(e={key:"",value:"",note:""}){return`<div class="bsx-custom-row" data-group-cf-row>
    <input type="text" data-group-cf-key value="${x(e.key)}" placeholder="字段名，例如 天气规则 / 暗线" aria-label="场景自定义字段名" autocomplete="off" />
    <input type="text" data-group-cf-value value="${x(e.value)}" placeholder="内容" aria-label="场景自定义字段内容" autocomplete="off" />
    <input type="text" data-group-cf-note value="${x(e.note)}" placeholder="备注（可选）" aria-label="场景自定义字段备注" autocomplete="off" />
    <button class="bsx-btn danger" type="button" data-act="group-cf-remove">删除</button>
  </div>`}function da(e){return Array.from(e.querySelectorAll("[data-group-cf-row]")).map(t=>({key:(t.querySelector("[data-group-cf-key]")?.value??"").trim(),value:(t.querySelector("[data-group-cf-value]")?.value??"").trim(),note:(t.querySelector("[data-group-cf-note]")?.value??"").trim()})).filter(t=>t.key||t.value||t.note)}function st(e){let r=(k.list||[]).filter(m=>Y(m.world_id||"")),a=r.length?ce(r,m=>m.world_id||"",m=>`
      <button class="bsx-row ${m.id===k.id?"active":""}" type="button" data-group="${x(m.id)}">
        <span class="bsx-avatar">${x(B(m.name))}</span>
        <span class="bsx-row-text"><b>${x(m.name||m.id)}</b><small>${x(String((m.members||[]).length))} 位成员</small></span>
      </button>`):R()?C(`${R()} 还没有群像`,"群像要在这场世界里成团；切换「全部世界」可以看其它世界，或回舞台用设定师生成。"):C("还没有群像","群像会结合多个角色生成；请先确认角色库里已有角色。"),n=!!k.id,i=n&&k.view==="memory"?"memory":"detail",o=n?`<div class="bsx-tabs" role="tablist" aria-label="群像详情">
        <button class="bsx-tab ${i==="detail"?"active":""}" type="button" role="tab" aria-selected="${i==="detail"?"true":"false"}" data-group-view="detail">群像配置</button>
        <button class="bsx-tab ${i==="memory"?"active":""}" type="button" role="tab" aria-selected="${i==="memory"?"true":"false"}" data-group-view="memory">群记忆</button>
      </div>`:"",s=k.group||{},l=s.scene_profile||{},c=(l.custom_fields||[]).map(m=>({key:String(m.key??""),value:String(m.value??""),note:String(m.note??"")})).filter(m=>m.key||m.value||m.note),d=(m,f,M,_={})=>{let P={..._};return h(m,`group-${f}`,String(M??""),P).replace(`name="group-${f}"`,`name="group-${f}" data-group-field="${f}"`)},y=(m,f,M,_={})=>{let P={..._};return h(m,`scene-${f}`,String(M??""),P).replace(`name="scene-${f}"`,`name="scene-${f}" data-scene-field="${f}"`)},S=`
      <div class="bsx-detail-head">
        <div><h3>${x(s.name||k.id)}</h3><span class="sub">群像 / 场景 · ${x(k.id)}</span></div>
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
          <div class="bsx-custom-rows" data-role="group-custom-rows">${c.length?c.map(cr).join(""):'<p class="bsx-custom-empty">还没有自定义字段。可按场景添加“暗线”“规则”等专属信息。</p>'}</div>
          <div><button class="bsx-btn" type="button" data-act="group-cf-add">+ 添加自定义字段</button></div>
        </div>
      </section>
      <p class="bsx-note">进阶 JSON（成员 / 发言策略 / 元数据）：</p>
      <textarea class="bsx-json" id="bsx-group-json" name="group-json" aria-label="群像 JSON" data-role="group-json" spellcheck="false">${x(JSON.stringify(k.group||{},null,2))}</textarea>`,v=k.group?i==="memory"?`${o}<div class="bsx-mem-host" data-role="group-memory"></div>`:`${o}${S}`:'<div class="bsx-detail-head"><div><h3>群像</h3><span class="sub">选择左侧群像查看配置</span></div></div>';if(e.innerHTML=U({kicker:"Under World",title:"群像",count:R()?`${r.length} 组 · ${R()}`:`${r.length} 组`,rows:a,detail:v}),i==="memory"&&k.id){let m=e.querySelector('[data-role="group-memory"]');m&&Me(m,{groupId:k.id,title:k.group?.name||k.id})}}async function Oe(e){e.innerHTML='<div class="bsx-loading">读取群像…</div>',k.list=await T("api/groups"),k.id&&!k.list.some(t=>t.id===k.id)&&(k.group=null),!k.group&&k.list.length&&(k.id=k.list[0].id,k.group=await T(`api/groups/${encodeURIComponent(k.id)}`)),st(e)}function ua(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target,a=r.closest("[data-group-view]");if(a&&e.contains(a)){k.view=a.dataset.groupView==="memory"?"memory":"detail",st(e);return}let n=r.closest("[data-group]");if(n&&e.contains(n)){try{k.id=n.dataset.group||"",k.group=await T(`api/groups/${encodeURIComponent(k.id)}`),st(e)}catch(s){b($(s),!0)}return}let i=r.closest("[data-act]")?.dataset.act;if(i==="group-import")try{let s=await Je();if(!s)return;let l=await Ue(s),c=await O("api/groups/import",l);k.id=c.id||"",k.group=c,await Oe(e),b(`群像「${c.name||c.id}」已导入`)}catch(s){b(`导入群像失败：${$(s)}`,!0)}if(i==="group-export"&&k.id)try{await we(`api/groups/${encodeURIComponent(k.id)}/export`,Ke(k.group?.name||k.id,"group"))}catch(s){b(`导出群像失败：${$(s)}`,!0)}if(i==="group-cf-add"){let s=e.querySelector('[data-role="group-custom-rows"]');s&&(s.querySelector(".bsx-custom-empty")?.remove(),s.insertAdjacentHTML("beforeend",cr()),s.querySelector("[data-group-cf-row]:last-child [data-group-cf-key]")?.focus());return}let o=r.closest("[data-group-cf-row]");if(o&&i==="group-cf-remove"){o.remove();return}if(i==="group-save"&&k.id)try{let s=$e(e,'[data-role="group-json"]')||"{}",l=JSON.parse(s);if(!l||typeof l!="object"||Array.isArray(l))throw new Error("群像必须是对象");let c=l;if(!Array.isArray(c.members)||!c.members?.length)throw new Error("群像至少需要一个成员");let d=y=>e.querySelector(y)?.value.trim()??"";c.name=d('[data-group-field="name"]')||c.name||"未命名群像",c.world_id=d('[data-group-field="world_id"]')||null,c.scene_name=d('[data-group-field="scene_name"]')||void 0,c.scenario=d('[data-group-field="scenario"]')||void 0,c.scene_profile={...c.scene_profile||{},place:d('[data-scene-field="place"]'),time:d('[data-scene-field="time"]'),mood:d('[data-scene-field="mood"]'),goal:d('[data-scene-field="goal"]'),summary:d('[data-scene-field="summary"]'),entry:d('[data-scene-field="entry"]'),exit:d('[data-scene-field="exit"]'),props:d('[data-scene-field="props"]'),danger:d('[data-scene-field="danger"]'),custom_fields:da(e)},k.group=await z(`api/groups/${encodeURIComponent(k.id)}`,c),await Oe(e),b("群像已保存")}catch(s){b($(s),!0)}if(i==="group-delete"&&k.id){if(!await F(`删除群像「${k.group?.name||k.id}」？群会话会一起删除。`,{title:"删除群像",confirmLabel:"删除"}))return;try{await D("DELETE",`api/groups/${encodeURIComponent(k.id)}`),k.id="",k.group=null,await Oe(e),b("群像已删除")}catch(s){b($(s),!0)}}}))}var K={quickReplies:[],regexRules:[]};function dr(e){e.innerHTML=`
    <div class="bsx-two">
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>快捷回复</h3><span class="sub">${K.quickReplies.length} 条 · 填字或执行命令</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="quick-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / label / message / command / automation_id。command 为空时把 message 填进输入框；非空时按行执行：send / insert / regenerate / continue / swipe / toast / delay。automation_id 匹配世界书条目的 automationId 时，条目激活后自动执行。</p>
        <textarea class="bsx-json" id="bsx-quick-json" name="quick-json" aria-label="快捷回复 JSON" style="min-height:260px" data-role="quick-json" spellcheck="false">${x(JSON.stringify(K.quickReplies,null,2))}</textarea>
      </section>
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>正则规则</h3><span class="sub">${K.regexRules.length} 条 · 生成前后替换</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="regex-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / name / pattern / replacement / enabled / target / min_depth / max_depth / display_only / prompt_only / run_on_edit。target 可选 user_input / assistant / slash_command（旁白与斜杠命令消息）/ world_info / reasoning / both。depth 省略或为 0 时只改当前这条消息；填 3 表示连同最近三条历史一起改（只改送进 prompt 的副本，不动聊天文件）。display_only 设为 true 时后端完全不碰它，只在工作台渲染消息时执行——适合"把星号换成动作描写""把 OOC 隐藏起来"这类只想换个看法、不想改存档的规则。prompt_only 设为 true 时只在拼提示词时生效（世界书正文、送进 prompt 的历史/当前输入副本；target=world_info 时 atDepth 条目还会按 min_depth/max_depth 过滤条目深度），不改落盘正文与显示。run_on_edit 设为 true 时，用户编辑已保存消息并保存后会重新套用这条规则；默认 false（编辑保存不改写用户输入的内容）。</p>
        <textarea class="bsx-json" id="bsx-regex-json" name="regex-json" aria-label="正则规则 JSON" style="min-height:260px" data-role="regex-json" spellcheck="false">${x(JSON.stringify(K.regexRules,null,2))}</textarea>
      </section>
    </div>`}async function pa(e){e.innerHTML='<div class="bsx-loading">读取快捷回复与正则…</div>';let[t,r]=await Promise.all([T("api/quick-replies"),T("api/regex-rules")]);K.quickReplies=t||[],K.regexRules=r||[],dr(e)}function ma(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target.closest("[data-act]")?.dataset.act;if(r!=="quick-save"&&r!=="regex-save")return;let a=r==="quick-save";try{let n=$e(e,`[data-role="${a?"quick":"regex"}-json"]`)||"[]",i=JSON.parse(n);if(!Array.isArray(i))throw new Error("必须是数组");await z(a?"api/quick-replies":"api/regex-rules",i),a?K.quickReplies=i:K.regexRules=i,dr(e),b("已保存")}catch(n){b($(n),!0)}}))}var lt={data:null};function ba(e){let t=lt.data?.extensions||[],r=lt.data?.summary||{},a=t.length?t.map(n=>`
      <article class="bsx-ext ${n.enabled?"":"off"}">
        <header>
          <div><b>${x(n.label||n.id)}</b><br><code>${x(n.id)}</code> <span class="bsx-tag">${n.builtin?"内置":"外部"}</span></div>
          <button class="bsx-btn ${n.enabled?"":"primary"}" type="button" data-ext="${x(n.id)}" data-enabled="${n.enabled?"1":"0"}">${n.enabled?"停用":"启用"}</button>
        </header>
        <p>${x(n.description||"")}</p>
        <div class="meta">${(n.endpoints||[]).map(i=>`<span class="bsx-tag">${x(i)}</span>`).join("")}</div>
      </article>`).join(""):C("没有已注册扩展","扩展通过插件接入，当前环境还没有已注册的扩展。");e.innerHTML=`
    <div class="bsx-detail-head">
      <div><h3>扩展</h3><span class="sub">${x(String(r.enabled??""))} 启用 / ${x(String(r.total??t.length))} 总计 · 改动即时生效</span></div>
      <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="ext-reload">重新扫描 data/extensions</button></div>
    </div>
    <div class="bsx-ext-grid">${a}</div>`}async function ct(e){e.innerHTML='<div class="bsx-loading">读取扩展…</div>',lt.data=await T("api/extensions"),ba(e)}function ga(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target;if(r.closest("[data-act]")?.dataset.act==="ext-reload"){try{await O("api/extensions/reload",{}),await ct(e),b("扩展清单已重新扫描")}catch(o){b($(o),!0)}return}let n=r.closest("[data-ext]");if(!n||!e.contains(n))return;let i=n.dataset.enabled==="1";try{await O(`api/extensions/${encodeURIComponent(n.dataset.ext||"")}`,{enabled:!i}),await ct(e),b(i?"扩展已停用":"扩展已启用")}catch(o){b($(o),!0)}}))}var fa=e=>({characters:e.querySelector("#panel-characters"),worlds:e.querySelector("#panel-worlds"),scene:e.querySelector("#panel-scene"),lore:e.querySelector("#panel-lore"),groups:e.querySelector("#panel-groups"),actions:e.querySelector("#panel-actions"),extensions:e.querySelector("#panel-extensions")}),nt={characters:ot,worlds:be,scene:tr,lore:Jt,groups:Oe,actions:pa,extensions:ct},xa={characters:aa,worlds:ca,scene:rr,lore:()=>{},groups:ua,actions:ma,extensions:ga};function ao(e,{tab:t="worlds",onTabChange:r}={}){if(!e)throw new Error("mountBackstage: root is required");$t();let a=fa(e);for(let[s,l]of Object.entries(a)){if(!l)throw new Error(`mountBackstage: missing panel-${s}`);xa[s](l)}let n={tab:a[t]?t:"worlds"};function i(s){let l=a[s]?s:"worlds";n.tab=l;let c=a[l];if(!c)return l;e.querySelectorAll("[data-tab]").forEach(S=>{S.classList.toggle("active",S.dataset.tab===l)}),Object.entries(a).forEach(([S,v])=>{v&&(v.hidden=S!==l)});let d=e.querySelector(`[data-tab="${l}"] span`)?.textContent?.trim()||e.querySelector(`[data-tab="${l}"]`)?.textContent?.trim()||"",y=e.querySelector("#crumb");return y&&(y.textContent=d),r?.(l),Promise.resolve(nt[l](c)).catch(S=>{c.innerHTML=de(S),b($(S),!0)}),l}e.querySelectorAll("[data-tab]").forEach(s=>{s.addEventListener("click",()=>i(s.dataset.tab||""))});let o=e.querySelector("#bsWorldScope");return yt().then(s=>{o&&kt(o,s)}).catch(s=>console.warn("世界列表读取失败，作用域选择器未渲染",s)),window.addEventListener(We,()=>{let s=a[n.tab];s&&Promise.resolve(nt[n.tab](s)).catch(l=>{s.innerHTML=de(l),b($(l),!0)})}),T("api/server").then(s=>{let l=e.querySelector("#serverModel"),c=e.querySelector("#serverData");l&&(l.textContent=s.model||"—"),c&&(c.textContent=s.data_dir||"—")}).catch(s=>console.warn("后台 server 信息读取失败",s)),T("api/settings").then(s=>{let l=e.querySelector("#adminProviderName"),c=e.querySelector("#tokenizerName");l&&(l.textContent=Pe(s.provider,s.api_base)),c&&(c.textContent=s.services?.embedding_model||"hash")}).catch(s=>console.warn("后台 settings 信息读取失败",s)),i(n.tab),{setTab:i,getTab:()=>n.tab,reload:()=>{let s=a[n.tab];return s?nt[n.tab](s):Promise.resolve()}}}export{ao as mountBackstage};
