var ve={agentContext:"dimworld:agent-context",agentDraftsChanged:"dimworld:agent-drafts-changed",agentRoleChanged:"dimworld:agent-role-changed",characterAvatarChanged:"dimworld:character-avatar-changed",chatLoaded:"dimworld:chat-loaded",closeCreator:"dimworld:close-creator",composerModeChanged:"dimworld:composer-mode-changed",creatorClosed:"dimworld:creator-closed",creatorOpened:"dimworld:creator-opened",expressionStyleChanged:"dimworld:expression-style-changed",groupSession:"dimworld:group-session",openAgent:"dimworld:open-agent",openCreator:"dimworld:open-creator",sceneChanged:"dimworld:scene-changed",sceneChatsChanged:"dimworld:scene-chats-changed",switchScene:"dimworld:switch-scene",themechange:"dimworld:themechange",toggleBrowser:"dimworld:toggle-browser",usageRefresh:"dimworld:usage-refresh",worldInfoActivated:"dimworld:world-info-activated"};function E(e){return String(e??"").replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;").replace(/'/g,"&#39;")}function Q(e){return E(e).replace(/`/g,"&#96;")}var F=null,M=null,$e=null;function wt(){if(F)return F;let e=document.createElement("div");return e.className="modal-backdrop",e.id="dialogOverlay",e.hidden=!0,e.innerHTML=`
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="dialogTitle" tabindex="-1">
      <div class="modal-head"><h3 id="dialogTitle"></h3></div>
      <div class="modal-body" id="dialogBody"></div>
      <div class="modal-foot">
        <button class="ghost-btn" id="dialogCancel" type="button">取消</button>
        <button class="send-btn" id="dialogConfirm" type="button">确认</button>
      </div>
    </div>`,document.body.append(e),e.addEventListener("click",a=>{a.target===e&&M?.finish(!1)}),e.querySelector("#dialogCancel")?.addEventListener("click",()=>M?.finish(!1)),e.querySelector("#dialogConfirm")?.addEventListener("click",()=>M?.finish(!0)),window.addEventListener("keydown",a=>{if(!(!M||!F||F.hidden)){if(a.key==="Escape"){a.preventDefault(),a.stopPropagation(),M.finish(!1);return}if(a.key==="Tab"){let t=F.querySelector(".modal");if(!t)return;let r=[...t.querySelectorAll("input, textarea, button:not([disabled])")].filter(n=>n.getClientRects().length>0);if(!r.length)return;a.preventDefault();let i=r.indexOf(document.activeElement),o=a.shiftKey?i<=0?r.length-1:i-1:i<0||i===r.length-1?0:i+1;r[o].focus();return}if(a.key==="Enter"&&M.kind==="text"&&M.input){if(M.input instanceof HTMLTextAreaElement&&!a.ctrlKey&&!a.metaKey)return;a.preventDefault(),a.stopPropagation(),M.finish(!0)}}},!0),F=e,e}function Be(e,a,t,r,i,o,n){let d=wt(),s=d.querySelector("#dialogTitle"),u=d.querySelector("#dialogBody"),g=d.querySelector("#dialogCancel"),$=d.querySelector("#dialogConfirm");if(!s||!u||!g||!$){n(!1);return}$e=document.activeElement instanceof HTMLElement?document.activeElement:null,s.textContent=a,u.innerHTML=t,g.textContent="取消",$.textContent=r,$.classList.toggle("danger",i),d.hidden=!1;let _={kind:e,input:u.querySelector("#dialogText")||void 0,finish:p=>{if(M!==_)return;M=null,p&&o(d),d.hidden=!0;let V=$e;$e=null,V&&V.isConnected&&!V.closest("[inert]")&&V.focus({preventScroll:!0}),n(p)}};M=_;let k=_.input||$;setTimeout(()=>{M===_&&(k.focus(),_.input instanceof HTMLInputElement&&_.input.select())},30)}function A(e,a={}){return new Promise(t=>{Be("confirm",a.title||"请确认",`<p class="dialog-message">${E(e)}</p>`,a.confirmLabel||"确认",a.danger!==!1,()=>{},r=>t(r))})}function ie(e){return new Promise(a=>{let t=null,r=e.multiline?`<textarea id="dialogText" rows="4" placeholder="${Q(e.placeholder||"")}">${E(e.defaultValue||"")}</textarea>`:`<input id="dialogText" type="text" value="${Q(e.defaultValue||"")}" placeholder="${Q(e.placeholder||"")}">`,i=`${e.message?`<p class="dialog-message">${E(e.message)}</p>`:""}<div class="field"><div class="field-head"><span class="field-label">${E(e.title)}</span></div>${r}</div>`;Be("text",e.title,i,e.confirmLabel||"确认",!1,o=>{t=(o.querySelector("#dialogText")?.value||"").trim()},o=>a(o?t:null))})}var yt=(()=>{let e=location.pathname.replace(/\/[^/]*$/,"");return e==="/"?"":e.replace(/\/$/,"")})();function f(e){if(e instanceof Error)return e.message;if(typeof e=="string")return e;try{return JSON.stringify(e)}catch{return String(e)}}function O(e){return`${yt}/${e}`.replace(/\/{2,}/g,"/")}var se="dimworld_token";(()=>{try{let e=new URL(location.href),a=e.searchParams.get("token");if(!a||!a.trim())return;localStorage.setItem(se,a.trim()),e.searchParams.delete("token"),history.replaceState(null,"",`${e.pathname}${e.search}${e.hash}`)}catch{}})();function Y(){try{return localStorage.getItem(se)||""}catch{return""}}function j(e={}){let a=Y();if(!a)return e;let t=new Headers(e.headers||{});return t.set("x-dimworld-token",a),{...e,headers:t}}function vt(){try{localStorage.removeItem(se)}catch{}}async function ke(){let e=await ie({title:"访问令牌",message:"这个服务开启了访问令牌校验。请输入访问令牌（启动参数 --token 或环境变量 DIMWORLD_TOKEN）：",placeholder:"访问令牌",confirmLabel:"保存"});if(!e)return!1;try{localStorage.setItem(se,e)}catch{}return!0}function X(e){let a=O(e),t=Y();if(!t)return a;let r=a.includes("?")?"&":"?";return`${a}${r}token=${encodeURIComponent(t)}`}async function de(e,a=""){let t=/^https?:\/\//i.test(e)?e:O(e),r=new URL(t,location.href).origin===location.origin,i=r?j():{},o=await fetch(t,i);if(o.status===401&&r){if(!Y()&&!await ke())throw new Error("需要访问令牌");o=await fetch(t,j())}if(!o.ok){let u=`${o.status} ${o.statusText}`;try{let g=await o.json();typeof g.error=="string"&&g.error&&(u=g.error)}catch{}throw new Error(u)}let n=await o.blob(),d=URL.createObjectURL(n),s=document.createElement("a");s.href=d,s.download=a||"",s.rel="noopener",document.body.append(s),s.click(),s.remove(),setTimeout(()=>URL.revokeObjectURL(d),6e4)}typeof document<"u"&&document.addEventListener("click",e=>{let a=e.target;if(!(a instanceof Element))return;let t=a.closest("a[href]");if(!t||t.target==="_blank"||t.hasAttribute("data-no-fetch"))return;let r;try{r=new URL(t.href,location.href)}catch{return}r.origin===location.origin&&/\/(export|download)(\/|$)/.test(r.pathname)&&(e.preventDefault(),de(r.href,t.getAttribute("download")||"").catch(i=>l(`下载失败：${f(i)}`,!0)))},!0);async function $t(e,a={}){let t=await fetch(O(e),j(a));return t.status!==401||!Y()&&!await ke()||(t=await fetch(O(e),j(a)),t.status!==401)||(vt(),!await ke())?t:fetch(O(e),j(a))}async function Je(e,a={}){let t=await $t(e,a);if(!t.ok){let r=`${t.status} ${t.statusText}`;try{let i=await t.json();typeof i.error=="string"&&i.error&&(r=i.error)}catch{}throw new Error(r)}return{data:await t.json(),response:t}}async function y(e,a={}){return(await Je(e,a)).data}function De(e,a,t){let r=new Headers(t.headers||{});return r.has("content-type")||r.set("content-type","application/json"),{...t,method:e,headers:r,body:JSON.stringify(a??{})}}function C(e,a=void 0,t={}){return y(e,De("POST",a,t))}function B(e,a=void 0,t={}){return y(e,De("PUT",a,t))}document.addEventListener("error",e=>{let a=e.target;if(!(a instanceof HTMLImageElement)||!a.classList.contains("avatar")&&!a.classList.contains("msg-avatar"))return;a.hidden=!0;let t=a.nextElementSibling;t instanceof HTMLElement&&t.classList.contains("avatar-fallback")&&(t.hidden=!1)},!0);function N(e){return Array.from(String(e||"?").trim())[0]||"?"}var oe={openai:"OpenAI",deepseek:"DeepSeek",moonshot:"Moonshot",openrouter:"OpenRouter",mistralai:"Mistral",groq:"Groq",xai:"xAI",fireworks:"Fireworks",siliconflow:"SiliconFlow",custom:"自定义 / 本地",claude:"Anthropic Claude",makersuite:"Google Gemini","text-generation-webui":"Text Generation WebUI",koboldai:"KoboldAI"};function Se(e,a=""){let t=String(e||"").trim().toLowerCase(),r=String(a||"").trim();return t==="custom"||t==="openai"&&r&&!/^https:\/\/api\.openai\.com(?:\/|$)/i.test(r)?oe.custom:oe[t]||String(e||"")||oe.custom}var qe=0;function l(e,a=!1){let t=document.getElementById("toast");t&&(t.textContent=e,t.classList.toggle("error",a),t.hidden=!1,clearTimeout(qe),qe=setTimeout(()=>{t.hidden=!0},a?4200:2400))}var _e=E,Ue="cysj.admin.world",Ve="admin-scope-change",I={world:kt()};function kt(){try{return localStorage.getItem(Ue)||""}catch{return""}}function L(){return I.world}function Pe(e){I.world=e||"";try{localStorage.setItem(Ue,I.world)}catch{}window.dispatchEvent(new CustomEvent(Ve))}function J(e){return!I.world||(e||"")===I.world}var ce=[];async function We(){if(ce.length)return ce;let e=await y("api/worlds");return ce=(Array.isArray(e)?e:[]).map(a=>String(a.name||"")).filter(Boolean),ce}var Ee={},Fe=!1;async function Ge(){if(Fe)return;Fe=!0;let[e,a]=await Promise.all([y("api/actors").catch(()=>[]),y("api/groups").catch(()=>[])]);for(let t of Array.isArray(e)?e:[])t?.id&&(Ee[`character:${t.id}`]=t.world_id||"");for(let t of Array.isArray(a)?a:[])t?.id&&(Ee[`group:${t.id}`]=t.world_id||"")}function Ke(e,a){return Ee[`${e}:${a}`]||""}function St(e,a){return`<div class="bsx-world-head"><span>${_e(e||"未归属世界")}</span><em>${a}</em></div>`}function Z(e,a,t){let r=e.filter(o=>J(a(o)));if(!r.length)return"";if(I.world)return r.map(t).join("");let i=new Map;for(let o of r){let n=a(o)||"未归属世界",d=i.get(n);d?d.push(o):i.set(n,[o])}return[...i.entries()].sort((o,n)=>n[1].length-o[1].length||o[0].localeCompare(n[0],"zh")).map(([o,n])=>St(o,n.length)+n.map(t).join("")).join("")}function Qe(e,a){let t=['<option value="">全部世界</option>'].concat(a.map(i=>`<option value="${_e(i)}">${_e(i)}</option>`)).join("");e.innerHTML=`
    <label class="bs-scope-field">
      <span>当前世界</span>
      <select id="bsWorldScopeSelect" aria-label="选择后台作用域世界">${t}</select>
    </label>`;let r=e.querySelector("#bsWorldScopeSelect");r&&(a.includes(I.world)?r.value=I.world:I.world&&Pe(""),r.addEventListener("change",()=>Pe(r.value)))}var R=E,_t=`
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

`;function Ye(){if(document.getElementById("backstageRuntimeStyle"))return;let e=document.createElement("style");e.id="backstageRuntimeStyle",e.textContent=_t,document.head.append(e)}async function z(e,a,t){let r={},i={method:e,headers:r};t!==void 0&&(r["content-type"]="application/json",i.body=JSON.stringify(t));let o=await fetch(O(a),j(i));if(!o.ok){let n=`${o.status} ${o.statusText}`;try{n=(await o.json()).error||n}catch{}throw new Error(n)}return o.status===204?null:o.json()}function U({kicker:e,title:a,count:t,rows:r,detail:i}){return`
    <div class="bsx">
      <aside class="bsx-list">
        <div class="bsx-head">
          <div><div class="eyebrow">${R(e)}</div><h2>${R(a)}</h2></div>
          <div class="bsx-count">${R(t)}</div>
        </div>
        <div class="bsx-rows">${r}</div>
      </aside>
      <section class="bsx-detail">${i}</section>
    </div>`}function h(e,a,t,{textarea:r=!1,rows:i=3,type:o="text",placeholder:n=""}={}){let d=R(t??""),s=`bsx-${a}`;return r?`<div class="bsx-field"><label for="${s}">${R(e)}</label><textarea id="${s}" name="${R(a)}" rows="${i}">${d}</textarea></div>`:`<div class="bsx-field"><label for="${s}">${R(e)}</label><input id="${s}" name="${R(a)}" type="${R(o)}" value="${d}" placeholder="${R(n)}" autocomplete="off" /></div>`}function le(e){let a=Number(e);return!Number.isFinite(a)||a<=0?"—":new Date(a).toLocaleString("zh-CN",{hour12:!1})}function Me(){return new Promise(e=>{let a=document.createElement("input");a.type="file",a.accept="application/json,.json",a.hidden=!0,a.addEventListener("change",()=>{let t=a.files?.[0]||null;a.remove(),e(t)}),a.addEventListener("cancel",()=>{a.remove(),e(null)}),document.body.appendChild(a),a.click()})}async function Le(e){let a=await e.text();try{return JSON.parse(a)}catch(t){throw new Error(`JSON 解析失败：${f(t)}`)}}function Re(e,a){return`${String(e||"").trim().replace(/[\\/:*?"<>|]+/g,"-").slice(0,80)||a}.json`}function pe(e,a){let t=e.querySelector(a);return t instanceof HTMLInputElement||t instanceof HTMLTextAreaElement||t instanceof HTMLSelectElement?t.value:""}function T(e,a=""){return`<div class="bsx-empty"><b>${R(e)}</b>${a?`<span>${R(a)}</span>`:""}</div>`}function ee(e){return`<div class="bsx-error">读取失败：${R(f(e))}</div>`}function ue(e){let a=X(`api/characters/${encodeURIComponent(e)}/avatar`);return`${a}${a.includes("?")?"&":"?"}v=${Date.now()}`}function He(e){return String(e||"").split(/\r?\n/).map(a=>a.trim()).filter(Boolean)}function me(e,a){let t=String(e||"").trim();if(!t)return a;try{return JSON.parse(t)}catch(r){throw new Error(`JSON 格式错误：${f(r)}`)}}var Te=["alloy","echo","fable","onyx","nova","shimmer"];function Xe(e){let a=e&&!Te.includes(e)?[e,...Te]:Te;return['<option value="">跟随全局</option>'].concat(a.map(t=>`<option value="${t}"${t===e?" selected":""}>${t}</option>`)).join("")}async function Ze(e){if(!e||!/^image\//.test(e.type))throw new Error("请选择图片文件");let a=URL.createObjectURL(e);try{let t=await new Promise((s,u)=>{let g=new Image;g.onload=()=>s(g),g.onerror=()=>u(new Error("图片读取失败")),g.src=a}),i=Math.min(1,1024/Math.max(t.naturalWidth,t.naturalHeight)),o=document.createElement("canvas");o.width=Math.max(1,Math.round(t.naturalWidth*i)),o.height=Math.max(1,Math.round(t.naturalHeight*i));let n=o.getContext("2d");if(!n)throw new Error("浏览器无法处理图片");n.drawImage(t,0,0,o.width,o.height);let d=await new Promise(s=>o.toBlob(s,"image/png"));if(!d)throw new Error("图片转 PNG 失败");return d}finally{URL.revokeObjectURL(a)}}var S=E,W={scopes:null,groupIds:null},et=new Map;function Et(e){let a=et.get(e);return a||(a={scopeKey:"",status:"",records:[],record:null,isNew:!1,graph:null,showGraph:!1,loadedFor:""},et.set(e,a)),a}function Vt(e){return e.characterId?`character:${e.characterId}`:e.worldId?`world:${e.worldId}`:`group:${e.groupId||""}`}function Tt(e,a){return e?a.characterId?String(e.character_id||"")===a.characterId:a.worldId?e.type==="world"&&String(e.world_id||"")===a.worldId:a.groupId?e.type==="group"&&String(e.group_id||"")===a.groupId:!1:!1}async function nt(e=!1){if(W.scopes&&!e)return;let[a,t]=await Promise.all([y("api/memory/overview?all=true"),y("api/groups").catch(()=>null)]);W.scopes=a.scopes||[],W.groupIds=t?new Set(t.map(r=>r.id)):null}function D(e){let a={character:0,chat:1,group_member:2,group:0,world:0};return(W.scopes||[]).filter(t=>!(!Tt(t.scope,e)||t.scope.type==="group_member"&&W.groupIds&&t.scope.group_id&&!W.groupIds.has(String(t.scope.group_id)))).sort((t,r)=>(a[t.scope.type]??9)-(a[r.scope.type]??9))}function it(e,a){let t=new URLSearchParams;t.set("scope_type",e.type);for(let r of["character_id","chat_id","group_id","world_id"]){let i=e[r];typeof i=="string"&&i&&t.set(r,i)}return a&&t.set("status",a),t.toString()}function Mt(e){return{active:"有效",superseded:"已被取代",archived:"已归档"}[e||""]||e||"有效"}function tt(e){if(!e)return"";let a=new Date(Number(e));if(Number.isNaN(a.getTime()))return"";let t=r=>String(r).padStart(2,"0");return`${a.getFullYear()}-${t(a.getMonth()+1)}-${t(a.getDate())}T${t(a.getHours())}:${t(a.getMinutes())}`}function at(e){let a=String(e||"").trim();if(!a)return null;let t=Date.parse(a);return Number.isFinite(t)?t:null}function ot(e,a){return a.find(t=>JSON.stringify(t.scope)===e.scopeKey)||null}function rt(e,a){let t=e.scope,r=` ${e.count??0}`;if(t.type==="character")return`个人${r}`;if(t.type==="group")return`群共享${r}`;if(t.type==="world")return`世界共享${r}`;if(t.type==="chat")return`会话${a&&e.label?` · ${e.label}`:""}${r}`;if(t.type==="group_member"){let i=String(e.label||"群像"),o=i.indexOf("@");return`${o>=0?i.slice(o+1).trim():i}${r}`}return`${e.label||t.type}${r}`}function Lt(e){return{relationship:"#b85c5c",task:"#b08948",item:"#5c8b6a",event:"#6b6f9e",state:"#7b6a9e",entity:"#8a7a66",character:"#3d3a34"}[e]||"#7d776d"}function Rt(e){let a=e.nodes||[];if(a.length<=1)return'<div class="bsx-note">这个作用域还没有足够的记忆画图。</div>';let t=760,r=420,i=t/2,o=r/2,n=a.filter(p=>p.kind!=="character"&&p.kind!=="entity"),d=a.filter(p=>p.kind==="entity"),s=new Map;n.forEach((p,V)=>{let H=Math.PI*2*V/Math.max(1,n.length)-Math.PI/2;s.set(p.id,{x:i+Math.cos(H)*135,y:o+Math.sin(H)*135})});let u=new Map;d.forEach((p,V)=>{let H=Math.PI*2*V/Math.max(1,d.length)-Math.PI/2+.18;u.set(p.id,{x:i+Math.cos(H)*235,y:o+Math.sin(H)*235})});let g=p=>p==="root"?{x:i,y:o}:s.get(p)||u.get(p)||{x:i,y:o},$=(e.edges||[]).map(p=>{let V=g(p.source),H=g(p.target),K=p.kind==="subject";return`<g><line x1="${V.x}" y1="${V.y}" x2="${H.x}" y2="${H.y}" stroke="${K?"rgba(61,58,52,.22)":"rgba(61,58,52,.42)"}" stroke-width="${K?1:1.6}"><title>${S(p.label)}</title></line></g>`}).join(""),_=a.map(p=>{let V=g(p.id),H=p.id==="root",K=H?34:p.kind==="entity"?20:23,ft=Lt(p.kind),ht=S(p.label.length>12?`${p.label.slice(0,12)}…`:p.label);return`<g class="bsx-graph-node"${p.record_id?` data-mem-graph-record="${S(p.record_id)}"`:""} transform="translate(${V.x} ${V.y})" style="cursor:${p.record_id?"pointer":"default"}">
      <circle r="${K}" fill="${ft}" opacity="${H?.95:.82}" stroke="rgba(255,255,255,.7)" stroke-width="2"><title>${S(p.detail||p.label)}</title></circle>
      <text y="${K+15}" text-anchor="middle" font-size="${H?13:11}" fill="#3d3a34">${ht}</text>
    </g>`}).join("");return`<div class="bsx-note" style="display:flex;justify-content:space-between;gap:10px;align-items:center"><span>${["relationship","task","item","event","state","fact"].map(p=>`${{relationship:"关系",task:"任务",item:"物品",event:"事件",state:"状态",fact:"事实"}[p]} ${e.counts[p]||0}`).join(" · ")}</span><span class="dim">点节点跳到对应记忆</span></div>
    <div style="overflow:auto;border:1px solid var(--line);border-radius:14px;background:rgba(255,255,255,.35);margin-bottom:12px">
      <svg viewBox="0 0 ${t} ${r}" style="width:100%;min-width:560px;display:block">${$}${_}</svg>
    </div>`}function Ht(e,a,t){let r=["fact","event","relationship","promise","preference","secret","world_state","summary"],i=[["active","有效"],["superseded","已被取代"],["archived","已归档"]],o=(e.audit||[]).slice(-6).reverse();return`
    <form class="bsx-form" data-form="memory" autocomplete="off" style="margin-top:12px;padding-top:12px;border-top:1px dashed var(--line)">
      <div class="bsx-detail-head">
        <div><h3>${S(a?"新增记忆":"编辑记忆")}</h3><span class="sub">${S(e.id||"尚未保存")}</span></div>
        <div class="bsx-actions">
          ${a?"":`<button class="bsx-btn" type="button" data-act="mem-archive">${e.status==="archived"?"恢复":"归档"}</button>`}
          ${a?"":'<button class="bsx-btn danger" type="button" data-act="mem-purge">隐私删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-grid">
        <div class="bsx-field"><label for="bsx-memory-kind">类型</label><select id="bsx-memory-kind" name="kind">${r.map(n=>`<option value="${n}" ${e.kind===n?"selected":""}>${n}</option>`).join("")}</select></div>
        <div class="bsx-field"><label for="bsx-memory-status">状态</label><select id="bsx-memory-status" name="status">${i.map(([n,d])=>`<option value="${n}" ${(e.status||"active")===n?"selected":""}>${d}</option>`).join("")}</select></div>
        ${h("主体","subject",e.subject||"")}
        ${h("重要度 0-100","importance",e.importance??50,{type:"number"})}
        ${h("可信度 0-1","confidence",e.confidence??.8,{type:"number"})}
        ${h("生效开始","valid_from_ms",tt(e.valid_from_ms),{type:"datetime-local"})}
        ${h("生效结束","valid_to_ms",tt(e.valid_to_ms),{type:"datetime-local"})}
        <div class="bsx-field"><label for="bsx-memory-visibility">可见性</label><select id="bsx-memory-visibility" name="visibility">${[["shared","shared · 作用域内公开"],["private","private · 指定角色"],["faction","faction · 指定阵营/角色"],["character_only","character_only · 仅所属角色"]].map(([n,d])=>`<option value="${n}" ${(e.visibility||"shared")===n?"selected":""}>${d}</option>`).join("")}</select></div>
        ${h("可见角色/阵营（逗号分隔）","visible_to",(e.visible_to||[]).join(", "),{placeholder:"lyra, night-watch"})}
      </div>
      ${h("正文","text",e.text||"",{textarea:!0,rows:5})}
      ${h("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      ${h("覆盖的旧记忆 id（逗号分隔）","supersedes",(e.supersedes||[]).join(", "))}
      ${h("来源 source（JSON，可修正）","source",JSON.stringify(e.source||{},null,2),{textarea:!0,rows:4})}
      <p class="bsx-note">所属作用域 ${S(t?`${t.type}${t.group_id?` · 群 ${t.group_id}`:""}`:"—")}。有效期留空表示永久有效；归档记录保留审计但不再召回。</p>
      <p class="bsx-note">现实时钟 created_at ${S(le(e.created_at_ms))} · updated_at ${S(le(e.updated_at_ms))}。</p>
      ${o.length?`<div class="bsx-note"><b>最近审计</b>${o.map(n=>`<div>${S(n.action)} · ${S(n.actor||"system")} · ${S(le(n.at_ms))}${n.note?` · ${S(n.note)}`:""}</div>`).join("")}</div>`:""}
    </form>`}function st(e,a){if(e.scopeKey&&a.some(r=>JSON.stringify(r.scope)===e.scopeKey))return;let t=a.find(r=>Number(r.count||0)>0)||a[0];e.scopeKey=t?JSON.stringify(t.scope):"",e.record=null,e.isNew=!1,e.graph=null,e.showGraph=!1}function P(e,a,t,r){if(!r.length){e.innerHTML=T(a.characterId?"这个角色还没有记忆作用域":a.worldId?"这本世界书还没有世界记忆作用域":"这个群像还没有群记忆","先在舞台里聊几句，长期记忆会按作用域沉淀在这里。");return}let i=ot(t,r),o=i?.scope||null,n=r.length===1,d=n?"":`
    <div class="bsx-chips" role="tablist" aria-label="记忆作用域">
      ${r.map(k=>`
        <button class="bsx-chip ${JSON.stringify(k.scope)===t.scopeKey?"active":""}" type="button" role="tab" aria-selected="${JSON.stringify(k.scope)===t.scopeKey?"true":"false"}" data-mem-scope="${S(JSON.stringify(k.scope))}">${S(rt(k,n))}</button>`).join("")}
    </div>`,s=t.records||[],u=[["","全部状态"],["active","有效"],["superseded","已被取代"],["archived","已归档"]],g=s.length?s.map(k=>`
      <button class="bsx-card ${t.record?.id===k.id?"active":""}" type="button" data-mem-record="${S(k.id)}" style="text-align:left;width:100%;cursor:pointer">
        <header><b>${S(k.kind||"fact")}</b><span>${S(String(k.importance??0))} 重要度 · ${S(Mt(k.status))}</span></header>
        <p>${S(k.text||"")}</p>
        <div class="meta">${(k.tags||[]).map(p=>`<span class="bsx-tag">${S(p)}</span>`).join("")}${k.audit?.length?`<span class="bsx-tag">审计 ${k.audit.length}</span>`:""}</div>
      </button>`).join(""):T("这个作用域还没有记忆","聊过几句后，长期记忆会沉淀在这里，可检查、编辑或删除。"),$=t.record?Ht(t.record,t.isNew,o):'<p class="bsx-note">选择一条记忆进行编辑，或新增一条。</p>',_=a.characterId?`记忆${a.title?` · ${a.title}`:""}`:a.worldId?`世界记忆${a.title?` · ${a.title}`:""}`:`群记忆${a.title?` · ${a.title}`:""}`;e.innerHTML=`
    <div class="bsx-detail-head">
      <div><h3>${S(_)}</h3><span class="sub">${S(i?`${n?i.label||i.scope.type:rt(i,!1).replace(/\s\d+$/,"")}`:"记忆")} · 按作用域隔离 · 有有效期 · 归档不物理删除</span></div>
      <div class="bsx-actions">
        <select class="bsx-select" data-mem-status aria-label="按状态筛选">${u.map(([k,p])=>`<option value="${k}" ${t.status===k?"selected":""}>${p}</option>`).join("")}</select>
        <button class="bsx-btn" type="button" data-act="mem-graph">${t.showGraph?"收起图谱":"看图谱"}</button>
        <button class="bsx-btn primary" type="button" data-act="mem-new">新增记忆</button>
      </div>
    </div>
    ${d}
    ${t.showGraph&&t.graph?Rt(t.graph):""}
    <div class="bsx-cards">${g}</div>
    ${$}`}async function te(e,a,t){await nt(!0);let r=D(a);st(t,r),await dt(t,r),P(e,a,t,r)}async function dt(e,a){let t=ot(e,a);if(!t){e.records=[],e.loadedFor="";return}let r=await y(`api/memory?${it(t.scope,e.status)}`);e.records=r.records||[],e.loadedFor=`${e.scopeKey}|${e.status}`}function Ct(e,a,t){if(e.dataset.memBound)return;e.dataset.memBound="1";let r=()=>{try{return t.scopeKey?JSON.parse(t.scopeKey):null}catch{return null}};e.addEventListener("click",async i=>{let o=i.target,n=o.closest("[data-mem-scope]");if(n&&e.contains(n)){try{t.scopeKey=n.dataset.memScope||"",t.record=null,t.isNew=!1,t.graph=null,t.showGraph=!1,t.loadedFor="",await te(e,a,t)}catch(g){l(f(g),!0)}return}let d=o.closest("[data-mem-record]");if(d&&e.contains(d)){t.record=t.records.find(g=>g.id===d.dataset.memRecord)||null,t.isNew=!1,P(e,a,t,D(a));return}let s=o.closest("[data-mem-graph-record]");if(s&&e.contains(s)){t.record=t.records.find(g=>g.id===s.dataset.memGraphRecord)||null,t.isNew=!1,t.record&&P(e,a,t,D(a));return}let u=o.closest("[data-act]")?.dataset.act;if(u==="mem-graph"){if(t.showGraph){t.showGraph=!1,P(e,a,t,D(a));return}let g=r();if(!g)return;try{t.graph=await y(`api/memory/graph?${it(g,t.status)}`),t.showGraph=!0,P(e,a,t,D(a))}catch($){l(`读取记忆图谱失败：${f($)}`,!0)}}if(u==="mem-new"){let g=r();if(!g)return;t.record={id:"",scope:g,kind:"fact",text:"",importance:50,confidence:.8,visibility:"shared",visible_to:[],tags:[]},t.isNew=!0,P(e,a,t,D(a))}if(u==="mem-archive"&&t.record?.id){let g=t.record.status!=="archived";try{let $=await C("api/memory/archive",{scope:r(),id:t.record.id,archived:g,reason:g?"后台手动归档":"后台手动恢复"});t.record=$.record||$,await te(e,a,t),l(g?"记忆已归档，不再参与召回":"记忆已恢复")}catch($){l(f($),!0)}}if(u==="mem-purge"&&t.record?.id){if(!await A("隐私删除会物理移除这条记忆，并清掉同作用域覆盖链里的 id，不能撤销。继续？",{title:"隐私删除",confirmLabel:"永久删除"}))return;try{await C("api/memory/purge",{scope:r(),id:t.record.id,reason:"后台隐私删除"}),t.record=null,await te(e,a,t),l("记忆已隐私删除")}catch(g){l(f(g),!0)}}}),e.addEventListener("change",async i=>{let o=i.target;if(o.matches("[data-mem-status]")){t.status=String(o.value||""),t.record=null,t.graph=null,t.showGraph=!1,t.loadedFor="";try{await te(e,a,t)}catch(n){l(f(n),!0)}}}),e.addEventListener("submit",async i=>{let o=i.target;if(o.dataset.form!=="memory")return;i.preventDefault();let n=new FormData(o),d;try{let p=JSON.parse(String(n.get("source")||"{}"));if(!p||typeof p!="object"||Array.isArray(p)){l("来源 source 必须是 JSON 对象",!0);return}d=p}catch(p){l(`来源 source 不是合法 JSON：${f(p)}`,!0);return}let s=Number(n.get("confidence")??.8),u=Number(n.get("importance")??50),g=at(n.get("valid_from_ms")),$=at(n.get("valid_to_ms"));if(g!==null&&$!==null&&$<=g){l("生效结束必须晚于生效开始",!0);return}let _=r(),k={...t.record,id:t.record?.id||"",scope:_||void 0,kind:String(n.get("kind")||"fact"),status:String(n.get("status")||"active"),subject:String(n.get("subject")||"").trim()||null,text:String(n.get("text")||"").trim(),importance:Math.max(0,Math.min(100,Number.isFinite(u)?u:50)),confidence:Math.max(0,Math.min(1,Number.isFinite(s)?s:.8)),visibility:String(n.get("visibility")||"shared"),visible_to:String(n.get("visible_to")||"").split(",").map(p=>p.trim()).filter(Boolean),tags:String(n.get("tags")||"").split(",").map(p=>p.trim()).filter(Boolean),supersedes:String(n.get("supersedes")||"").split(",").map(p=>p.trim()).filter(Boolean),valid_from_ms:g,valid_to_ms:$,source:d};try{let p=k.id?await B(`api/memory/${encodeURIComponent(k.id)}`,k):await C("api/memory",k);t.record=p.record||p,t.isNew=!1,await te(e,a,t),l("记忆已保存")}catch(p){l(f(p),!0)}})}async function be(e,a){let t=Et(Vt(a));e.innerHTML='<div class="bsx-loading">读取记忆…</div>';try{await nt();let r=D(a);st(t,r),t.scopeKey&&t.loadedFor!==`${t.scopeKey}|${t.status}`&&await dt(t,r),P(e,a,t,r)}catch(r){e.innerHTML=ee(r)}Ct(e,a,t)}var v=E,m={chats:[],selected:null,data:null,error:""};function fe(e){return`${e.kind}:${e.group_id||e.character_id||e.owner||""}:${e.chat_id||e.chat}`}function ct(e){return e?{kind:e.kind||"",owner:e.group_id||e.character_id||e.owner||"",chat:e.chat_id||e.chat||"",title:e.title||e.chat_id||e.chat||""}:null}function he(e,a=""){return e?e.kind==="group"?`api/groups/${encodeURIComponent(e.owner)}/chats/${encodeURIComponent(e.chat)}/state${a}`:`api/chats/${encodeURIComponent(e.owner)}/${encodeURIComponent(e.chat)}/state${a}`:""}function Ce(e){let a=String(e.kind||"character"),t=String(e.group_id||e.character_id||e.owner||"");return Ke(a,t)}function Ot(){let e=m.chats.filter(a=>J(Ce(a)));return e.length?Z(e,Ce,a=>{let t=a.group_id||a.character_id||"";return`
      <button class="bsx-row ${m.selected&&fe(a)===fe(m.selected)?"active":""}" type="button"
        data-scene-kind="${v(a.kind)}" data-scene-owner="${v(t)}" data-scene-chat="${v(a.chat_id)}"
        data-scene-title="${v(a.title||a.chat_id)}">
        <span class="bsx-avatar">${v(N(a.owner_name||t))}</span>
        <span class="bsx-row-text"><b>${v(a.title||a.chat_id)}</b><small>${v(a.owner_name||t)}</small></span>
      </button>`}):L()?T(`${L()} 还没有会话场景`,"场景跟着会话走；切换「全部世界」能看到其它世界，或回舞台开一场。"):T("还没有可编辑的会话，先在舞台里聊一句")}function G(e,a,t,r,{type:i="text",textarea:o=!1}={}){let n=`belief-${a}-${Math.random().toString(36).slice(2,8)}`,d=o?`<textarea id="${n}" data-belief-key="${v(a)}" rows="2">${v(r||"")}</textarea>`:`<input id="${n}" data-belief-key="${v(a)}" type="${v(i)}" value="${v(r??"")}" autocomplete="off" />`;return`<div class="bsx-field"><label for="${n}">${v(t)}</label>${d}</div>`}function ut(e={}){return`
    <article class="bsx-card" data-belief>
      <header><b>角色认知</b><button class="bsx-btn danger" type="button" data-act="belief-del">移除</button></header>
      <div class="bsx-grid">
        ${G(e,"actor_id","持有者 id",e.actor_id)}
        ${G(e,"target_id","认知对象 id",e.target_id)}
        ${G(e,"attitude","态度",e.attitude,{textarea:!0})}
        ${G(e,"trust","信任 -100…100",e.trust??0,{type:"number"})}
      </div>
      ${G(e,"knows","认为对方知道（逗号分隔）",(e.knows||[]).join("，"))}
      ${G(e,"notes","备注",e.notes,{textarea:!0})}
    </article>`}function jt(e){let a=Array.isArray(e.causal)?e.causal:[],t=Array.isArray(e.offscreen)?e.offscreen:[],r=Array.isArray(e.plans)?e.plans:[],i=s=>s.kind==="reaction"?`${s.from||"?"} → ${s.to||"?"}`:s.source==="director"||s.kind==="director"?"导演调度":"玩家 → 在场",o=a.length?a.slice().reverse().map(s=>`<li><b>第 ${v(s.turn)} 拍</b> <span class="sub">${v(i(s))}</span> · 因：${v(s.cause||"—")} → 果：${v(s.effect||"未落地")} <span class="sub">${s.status==="open"?"待续":"已闭合"}</span></li>`).join(""):'<li class="bsx-note">还没有因果记录；下一拍生成后自动积累。</li>',n=t.length?t.slice().reverse().map(s=>`<li><b>${v(s.name||"?")}</b> · ${v(s.action||"—")}${s.intent?` → 打算：${v(s.intent)}`:""}</li>`).join(""):'<li class="bsx-note">导演还没有写角色暗线；打开导演后，没开口的角色也会推进自己的事。</li>',d=r.length?r.map(s=>`<li><b>${v(s.name||"?")}</b> · 目标：${v(s.goal||"—")} · 这一步：${v(s.current_step||"—")}${s.blocker?` · 卡点：${v(s.blocker)}`:""} <span class="sub">${v(s.status||"active")} · 第 ${v(s.updated_turn)} 拍</span></li>`).join(""):'<li class="bsx-note">还没有角色计划；导演写出暗线后会自动沉淀。</li>';return`<div class="bsx-card" style="margin-bottom:10px">
    <header><b>因果链 · 暗线 · 计划</b><span class="sub">只读 · 存在聊天 header</span></header>
    <div class="bsx-grid">
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">最近因果</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${o}</ul></div>
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">角色暗线</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${n}</ul></div>
      <div style="grid-column:1/-1"><div class="bsx-detail-head"><h3 style="font-size:14px">角色当前计划</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${d}</ul></div>
    </div>
  </div>`}function Nt(){if(!m.selected)return T("从左侧选择一个会话");if(m.error)return`<div class="bsx-error">${v(m.error)}</div>`;if(!m.data)return'<div class="bsx-loading">读取本场状态…</div>';let e=m.data.scene||{},a=Number.isFinite(Number(e.day))&&e.day!==null&&e.day!==""?e.day:"",t=m.data.beliefs||[];return`
    <div class="bsx-detail-head">
      <div><h3>${v(m.selected.title||m.selected.chat)}</h3><span class="sub">${v(m.selected.kind==="group"?"群聊":"单聊")} · ${v(m.selected.owner)} / ${v(m.selected.chat)} · 只在生成本场时注入</span></div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="scene-refresh">重新读取</button>
        <button class="bsx-btn" type="button" data-act="scene-extract">从最近对话推断</button>
        <button class="bsx-btn primary" type="button" data-act="scene-save">保存本场状态</button>
      </div>
    </div>
    <div class="bsx-note">场景状态和角色认知存在聊天 header 里，会跟着分支、导出和恢复一起走。角色认知只注入对应角色自己的提示词。</div>
    ${jt(m.data)}
    <div class="bsx-card" style="margin-bottom:10px">
      <header><b>场景图</b><button class="bsx-btn" type="button" data-act="scene-image">${e.image_url?"重新生成":"按本场状态生成"}</button></header>
      ${e.image_url?`<img src="${v(X(e.image_url))}" alt="本场场景图" style="width:100%;border-radius:8px;display:block" />`:'<p class="bsx-note" style="margin:0">还没有场景图。生成时会读取地点、在场、最近事件和补充，不需要再写提示词。</p>'}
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
      <div class="bsx-cards" data-beliefs>${t.length?t.map(ut).join(""):'<div class="bsx-empty">还没有角色认知</div>'}</div>
    </form>`}function ae(e){e.innerHTML=U({kicker:"World · Scene",title:"会话场景",count:`${m.chats.length} 个会话`,rows:Ot(),detail:Nt()})}async function mt(e){e.innerHTML='<div class="bsx-loading">读取会话…</div>',await Ge();let a=await y("api/chats/recent?limit=100");m.chats=(Array.isArray(a)?a:[]).filter(t=>t.kind==="character"||t.kind==="group").filter(t=>J(Ce(t))),m.selected&&(m.selected=ct(m.chats.find(t=>fe(t)===fe(m.selected)))),!m.selected&&m.chats.length&&(m.selected=ct(m.chats[0])),m.data=null,m.error="",ae(e),m.selected&&await xe(e,m.selected)}async function xe(e,a){m.error="",m.data=null,ae(e);try{m.data=await y(he(a))}catch(t){m.error=f(t)}ae(e)}function ge(e,a){let t=e.querySelector(`[name="${a}"]`);return t instanceof HTMLInputElement||t instanceof HTMLTextAreaElement||t instanceof HTMLSelectElement?t.value.trim():""}function lt(e){return String(e||"").split(/[,，、\n]+/).map(a=>a.trim()).filter(Boolean)}function It(e){return String(e||"").split(/\n+/).map(a=>a.trim()).filter(Boolean)}async function pt(e){let a=e.querySelector("[data-scene-form]");if(!a||!m.selected)return!1;let t=[...a.querySelectorAll("[data-belief]")].map(i=>{let o=d=>{let s=i.querySelector(`[data-belief-key="${d}"]`);return s instanceof HTMLInputElement||s instanceof HTMLTextAreaElement?s.value:""},n=Number(o("trust"));return{actor_id:String(o("actor_id")).trim(),target_id:String(o("target_id")).trim(),attitude:String(o("attitude")).trim(),trust:Number.isFinite(n)?n:0,knows:lt(o("knows")),notes:String(o("notes")).trim()}}).filter(i=>i.actor_id&&i.target_id),r={scene:{location:ge(a,"scene-location"),present:lt(ge(a,"scene-present")),recent_events:It(ge(a,"scene-events")),notes:ge(a,"scene-notes"),image_url:m.data?.scene?.image_url??null},beliefs:t};try{return m.data=await z("PUT",he(m.selected),r),m.error="",ae(e),l("本场状态已保存"),!0}catch(i){return l(f(i),!0),!1}}function bt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async a=>{let t=a.target,r=t.closest("[data-scene-kind]");if(r){let o=r.dataset.sceneKind||"",n=r.dataset.sceneOwner||"",d=r.dataset.sceneChat||"",s=r.dataset.sceneTitle||d;m.selected={kind:o,owner:n,chat:d,title:s},await xe(e,m.selected);return}let i=t.closest("[data-act]")?.dataset.act;if(i==="scene-refresh"){m.selected&&await xe(e,m.selected);return}if(i==="belief-add"){let o=e.querySelector("[data-beliefs]");if(!o)return;o.querySelector(".bsx-empty")&&(o.innerHTML=""),o.insertAdjacentHTML("beforeend",ut());return}if(i==="belief-del"){t.closest("[data-belief]")?.remove();return}if(i==="scene-extract"){if(!m.selected)return;let o=t.closest("[data-act]");o&&(o.disabled=!0);try{m.data=await z("POST",he(m.selected,"/extract"),{limit:20}),m.error="",ae(e),l("已推断，确认后点保存")}catch(n){l(f(n),!0)}finally{o?.isConnected&&(o.disabled=!1)}return}if(i==="scene-image"){if(!m.selected)return;let o=t.closest("[data-act]");o&&(o.disabled=!0);try{if(!await pt(e))return;l("正在按本场状态生成场景图…");let n=await z("POST",he(m.selected,"/image"),{});l(n.url?"场景图已生成并写回本场状态":"场景图已生成"),await xe(e,m.selected)}catch(n){l(`生成场景图失败：${f(n)}`,!0)}finally{o?.isConnected&&(o.disabled=!1)}return}i==="scene-save"&&await pt(e)}))}var w=E,c={list:[],card:null,selected:"",view:"detail"},ne={};async function zt(){if(!Object.keys(ne).length)try{let e=await y("api/actors");for(let a of e)a.world_id&&(ne[a.id]=a.world_id)}catch(e){console.warn("可选数据读取失败，角色暂不显示所属世界",e)}}function At(e){let a=!e.id,t=e.has_avatar&&e.id?`<img src="${w(ue(e.id))}" alt="">`:w(N(e.name));return`
    <form class="bsx-form" data-form="character" autocomplete="off">
      <div class="bsx-detail-head">
        <div><h3>${w(a?"新角色":e.name||"未命名")}</h3><span class="sub">${w(a?"保存后写入角色库":`ID · ${e.id}`)}</span></div>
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
        ${h("名称","name",e.name)}
        ${h("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      </div>
      <div class="bsx-field"><label for="bsx-character-voice">朗读音色</label><select id="bsx-character-voice" name="voice">${Xe(e.voice||"")}</select></div>
      ${h("描述","description",e.description,{textarea:!0,rows:4})}
      ${h("人格","personality",e.personality,{textarea:!0,rows:3})}
      ${h("场景","scenario",e.scenario,{textarea:!0,rows:3})}
      ${h("开场白","first_mes",e.first_mes,{textarea:!0,rows:3})}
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
    </form>`}function we(e){let t=(c.list||[]).filter(s=>J(ne[s.id])),r=t.length?Z(t,s=>ne[s.id]||"",s=>`
      <button class="bsx-row ${s.id===c.selected?"active":""}" type="button" data-char="${w(s.id)}">
        <span class="bsx-avatar" data-role="char-row-avatar">${s.has_avatar?`<img src="${w(ue(s.id))}" alt="">`:w(N(s.name))}</span>
        <span class="bsx-row-text"><b>${w(s.name||s.id)}</b><small>${w(Array.from(new Set([...(s.tags||[]).slice(0,2)])).join(" · ")||s.id)}</small></span>
      </button>`):L()?T(`${L()} 还没有角色`,"这个世界的角色要在演员里绑定 world_id；切换「全部世界」能看到其它世界的角色，或直接新建一张卡。"):T("还没有角色","去设定师「成团」生成第一组，或从角色卡导入；新建后会在左侧出现。"),i=!!c.card?.id,o=i&&c.view==="memory"?"memory":"detail",n=i?`<div class="bsx-tabs" role="tablist" aria-label="角色详情">
        <button class="bsx-tab ${o==="detail"?"active":""}" type="button" role="tab" aria-selected="${o==="detail"?"true":"false"}" data-char-view="detail">角色设定</button>
        <button class="bsx-tab ${o==="memory"?"active":""}" type="button" role="tab" aria-selected="${o==="memory"?"true":"false"}" data-char-view="memory">记忆</button>
      </div>`:"",d=c.card?o==="memory"?`${n}<div class="bsx-mem-host" data-role="char-memory"></div>`:`${n}${At(c.card)}`:'<div class="bsx-detail-head"><div><h3>角色</h3><span class="sub">角色卡是跨世界素材，出场到哪个世界由演员的世界决定</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="char-new">新建角色</button></div></div>';if(e.innerHTML=U({kicker:"Under World",title:"角色",count:L()?`${t.length} 张 · ${L()}`:`${t.length} 张 · ${new Set(t.map(s=>ne[s.id]).filter(Boolean)).size} 个世界`,rows:r,detail:d}),o==="memory"&&c.card?.id){let s=e.querySelector('[data-role="char-memory"]');s&&be(s,{characterId:c.card.id,title:c.card.name||c.card.id})}}function gt(e,a,t,r=t){let i=w(N(c.card?.name||a)),o=t?`<img src="${w(ue(a))}" alt="">`:i,n=e.querySelector('[data-role="char-avatar-preview"]');n&&(n.innerHTML=o);for(let s of e.querySelectorAll("[data-char]")){if(s.dataset.char!==a)continue;let u=s.querySelector('[data-role="char-row-avatar"]');u&&(u.innerHTML=o)}let d=e.querySelector('[data-act="char-avatar-clear"]');d&&(d.hidden=!r)}async function je(e){if(e.innerHTML='<div class="bsx-loading">读取角色库…</div>',await zt(),c.list=await y("api/characters"),c.card&&!c.list.some(a=>a.id===c.card.id)&&(c.card=null),!c.card&&c.list.length&&(c.selected=c.list[0].id,c.card=await y(`api/characters/${encodeURIComponent(c.selected)}`)),c.card?.id){let a=c.list.find(t=>t.id===c.card.id);c.card.has_avatar=!!a?.has_avatar,c.card.has_custom_avatar=!!a?.has_custom_avatar}we(e)}function Bt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async a=>{let t=a.target,r=t.closest("[data-char-view]");if(r&&e.contains(r)){c.view=r.dataset.charView==="memory"?"memory":"detail",we(e);return}let i=t.closest("[data-char]");if(i&&e.contains(i)){try{c.selected=i.dataset.char||"",c.card=await y(`api/characters/${encodeURIComponent(c.selected)}`),c.card.has_avatar=!!c.list?.find(n=>n.id===c.selected)?.has_avatar,c.card.has_custom_avatar=!!c.list?.find(n=>n.id===c.selected)?.has_custom_avatar,we(e)}catch(n){l(f(n),!0)}return}let o=t.closest("[data-act]")?.dataset.act;if(o==="char-avatar-pick"){e.querySelector('[data-role="char-avatar-input"]')?.click();return}if(o==="char-avatar-clear"&&c.card?.id){if(!await A("恢复角色卡自带头像？当前上传的头像会被删除。",{title:"恢复默认头像",confirmLabel:"恢复"}))return;try{await z("DELETE",`api/characters/${encodeURIComponent(c.card.id)}/avatar`),c.list=await y("api/characters");let n=c.list.find(d=>d.id===c.card.id);c.card.has_avatar=!!n?.has_avatar,c.card.has_custom_avatar=!1,gt(e,c.card.id,c.card.has_avatar,!1),l("已恢复默认头像"),window.dispatchEvent(new CustomEvent(ve.characterAvatarChanged,{detail:{id:c.card.id}}))}catch(n){l(f(n),!0)}return}if(o==="char-new"&&(c.selected="",c.card={name:"新角色",tags:[],has_avatar:!1,has_custom_avatar:!1},we(e),e.querySelector('input[name="name"]')?.focus()),o==="char-delete"&&c.card?.id){if(!await A(`删除角色「${c.card.name||c.card.id}」？聊天记录会保留。`,{title:"删除角色",confirmLabel:"删除"}))return;try{await z("DELETE",`api/characters/${encodeURIComponent(c.card.id)}`),c.card=null,c.selected="",await je(e),l("角色已删除")}catch(n){l(f(n),!0)}}}),e.addEventListener("change",async a=>{let t=a.target.closest('[data-role="char-avatar-input"]');if(!t)return;let r=t.files?.[0];t.value="",r&&await qt(e,r)}),e.addEventListener("submit",async a=>{let t=a.target;if(t.dataset.form!=="character")return;a.preventDefault();let r=new FormData(t),i={...c.card};for(let o of["name","creator","character_version","description","personality","scenario","first_mes","mes_example","creator_notes","system_prompt","post_history_instructions"])r.has(o)&&(i[o]=String(r.get(o)??""));i.tags=String(r.get("tags")||"").split(",").map(o=>o.trim()).filter(Boolean),i.voice=String(r.get("voice")||"").trim()||null;try{if(r.has("alternate_greetings_text")&&(i.alternate_greetings=He(r.get("alternate_greetings_text"))),r.has("group_only_greetings_text")&&(i.group_only_greetings=He(r.get("group_only_greetings_text"))),r.has("character_book_json")&&(i.character_book=me(r.get("character_book_json"),null),i.character_book!==null&&(typeof i.character_book!="object"||Array.isArray(i.character_book))))throw new Error("内嵌世界书必须是 JSON 对象（含 entries 数组）");if(r.has("regex_scripts_json")&&(i.regex_scripts=me(r.get("regex_scripts_json"),[]),!Array.isArray(i.regex_scripts)))throw new Error("正则脚本必须是 JSON 数组");if(r.has("depth_prompt_json")&&(i.depth_prompt=me(r.get("depth_prompt_json"),null),i.depth_prompt!==null&&(typeof i.depth_prompt!="object"||Array.isArray(i.depth_prompt))))throw new Error("深度提示必须是 JSON 对象");delete i.has_avatar;let o=typeof i.id=="string"?i.id:"",n=o?await B(`api/characters/${encodeURIComponent(o)}`,i):await C("api/characters",i);c.card=n,c.selected=n.id||"",await je(e),l("角色已保存")}catch(o){l(f(o),!0)}}))}async function qt(e,a){if(!c.card?.id){l("先保存角色，再上传头像",!0);return}try{l("正在处理头像…");let t=await Ze(a),r=await fetch(O(`api/characters/${encodeURIComponent(c.card.id)}/avatar`),j({method:"PUT",headers:{"content-type":"image/png"},body:t}));if(!r.ok){let o=await r.json().catch(()=>({}));throw new Error(o.error||`上传失败（${r.status}）`)}c.card.has_avatar=!0,c.card.has_custom_avatar=!0;let i=c.list?.find(o=>o.id===c.card.id);i&&(i.has_avatar=!0),i&&(i.has_custom_avatar=!0),gt(e,c.card.id,!0,!0),l("头像已更新"),window.dispatchEvent(new CustomEvent(ve.characterAvatarChanged,{detail:{id:c.card.id}}))}catch(t){l(`头像上传失败：${f(t)}`,!0)}}var b={list:[],name:"",book:null,view:"book"};function Ne(e){let a=b.list||[],t=a.length?a.map(n=>`
      <button class="bsx-row ${n.name===b.name?"active":""}" type="button" data-world="${w(n.name)}">
        <span class="bsx-avatar">${w(N(n.name))}</span>
        <span class="bsx-row-text"><b>${w(n.name)}</b><small>${w(String(n.entries??0))} 条设定</small></span>
      </button>`).join(""):T("还没有世界书","可去设定师「世界」生成，或新建一本世界书后添加条目。"),r=b.view==="memory"?"memory":"book",i=b.book?`<div class="bsx-tabs" role="tablist" aria-label="世界书详情">
        <button class="bsx-tab ${r==="book"?"active":""}" type="button" role="tab" aria-selected="${r==="book"?"true":"false"}" data-world-view="book">世界书</button>
        <button class="bsx-tab ${r==="memory"?"active":""}" type="button" role="tab" aria-selected="${r==="memory"?"true":"false"}" data-world-view="memory">世界记忆</button>
      </div>`:"",o=b.book?r==="memory"?`${i}<div class="bsx-mem-host" data-role="world-memory"></div>`:`${i}
      <div class="bsx-detail-head">
        <div><h3>${w(b.name)}</h3><span class="sub">JSON · 保存时按 entries 对象写入</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="world-new">新建</button>
          <button class="bsx-btn" type="button" data-act="world-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="world-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="world-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="world-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">键名是条目 UID，值是世界书条目。可以直接改 JSON；保存前会校验对象结构。</p>
      <textarea class="bsx-json" id="bsx-world-json" name="world-json" aria-label="世界书 entries JSON" data-role="world-json" spellcheck="false">${w(JSON.stringify(b.book.entries||{},null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>世界书</h3><span class="sub">选择左侧世界书，或新建一本</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button></div></div>';if(e.innerHTML=U({kicker:"World",title:"世界书",count:`${a.length} 本`,rows:t,detail:o}),r==="memory"&&b.book&&b.name){let n=e.querySelector('[data-role="world-memory"]');n&&be(n,{worldId:b.name,title:b.name})}}async function re(e){e.innerHTML='<div class="bsx-loading">读取世界书…</div>',b.list=await y("api/worlds");let a=L(),t=!!a&&b.list.some(r=>r.name===a);if(t&&b.name!==a&&(b.name=a,b.book=null),b.name&&!b.list.some(r=>r.name===b.name)&&(b.book=null),!b.book&&b.list.length){let r=t?a:b.list[0].name;b.name=r,b.book=await y(`api/worlds/${encodeURIComponent(b.name)}`)}Ne(e)}function Jt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async a=>{let t=a.target,r=t.closest("[data-world-view]");if(r&&e.contains(r)){b.view=r.dataset.worldView==="memory"?"memory":"book",Ne(e);return}let i=t.closest("[data-world]");if(i&&e.contains(i)){try{b.name=i.dataset.world||"",b.book=await y(`api/worlds/${encodeURIComponent(b.name)}`),Ne(e)}catch(n){l(f(n),!0)}return}let o=t.closest("[data-act]")?.dataset.act;if(o==="world-import")try{let n=await Me();if(!n)return;let d=await Le(n),s=d&&typeof d=="object"&&!Array.isArray(d)?d:null,u=s?s.entries??s:null;if(!u||typeof u!="object"||Array.isArray(u))throw new Error("世界书 JSON 必须是 { entries: {...} } 或条目对象");let g=n.name.replace(/\.json$/i,""),$=String(s?.name||g||"导入世界书").trim();if(b.list?.some(_=>_.name===$)&&!await A(`世界书「${$}」已存在，覆盖？`,{title:"覆盖世界书",confirmLabel:"覆盖"}))return;await C(`api/worlds/${encodeURIComponent($)}`,{entries:u}),b.name=$,b.book={entries:u},await re(e),l(`世界书「${$}」已导入 ${Object.keys(u).length} 条`)}catch(n){l(`导入世界书失败：${f(n)}`,!0)}if(o==="world-export"&&b.name)try{await de(`api/worlds/${encodeURIComponent(b.name)}/export`,Re(b.name,"world"))}catch(n){l(`导出世界书失败：${f(n)}`,!0)}if(o==="world-new"){let n=await ie({title:"新建世界书",message:"世界书名称（会作为文件名）",placeholder:"例如：主线世界",confirmLabel:"创建"});if(!n)return;try{let d=await C(`api/worlds/${encodeURIComponent(n.trim())}`,{entries:{}});b.name=d.name||n.trim(),b.book={entries:{}},await re(e),l("世界书已创建")}catch(d){l(f(d),!0)}}if(o==="world-save"&&b.name)try{let n=pe(e,'[data-role="world-json"]')||"{}",d=JSON.parse(n);if(!d||typeof d!="object"||Array.isArray(d))throw new Error("entries 必须是对象");await B(`api/worlds/${encodeURIComponent(b.name)}`,{entries:d}),b.book={entries:d},await re(e),l("世界书已保存")}catch(n){l(f(n),!0)}if(o==="world-delete"&&b.name){if(!await A(`删除世界书「${b.name}」？`,{title:"删除世界书",confirmLabel:"删除"}))return;try{await z("DELETE",`api/worlds/${encodeURIComponent(b.name)}`),b.name="",b.book=null,await re(e),l("世界书已删除")}catch(n){l(f(n),!0)}}}))}var x={list:[],id:"",group:null,view:"detail"};function Ie(e){let t=(x.list||[]).filter(u=>J(u.world_id||"")),r=t.length?Z(t,u=>u.world_id||"",u=>`
      <button class="bsx-row ${u.id===x.id?"active":""}" type="button" data-group="${w(u.id)}">
        <span class="bsx-avatar">${w(N(u.name))}</span>
        <span class="bsx-row-text"><b>${w(u.name||u.id)}</b><small>${w(String((u.members||[]).length))} 位成员</small></span>
      </button>`):L()?T(`${L()} 还没有群像`,"群像要在这场世界里成团；切换「全部世界」可以看其它世界，或回舞台用设定师生成。"):T("还没有群像","群像会结合多个角色生成；请先确认角色库里已有角色。"),i=!!x.id,o=i&&x.view==="memory"?"memory":"detail",n=i?`<div class="bsx-tabs" role="tablist" aria-label="群像详情">
        <button class="bsx-tab ${o==="detail"?"active":""}" type="button" role="tab" aria-selected="${o==="detail"?"true":"false"}" data-group-view="detail">群像配置</button>
        <button class="bsx-tab ${o==="memory"?"active":""}" type="button" role="tab" aria-selected="${o==="memory"?"true":"false"}" data-group-view="memory">群记忆</button>
      </div>`:"",d=`
      <div class="bsx-detail-head">
        <div><h3>${w(x.group?.name||x.id)}</h3><span class="sub">群像 · ${w(x.id)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="group-import">导入群像</button>
          <button class="bsx-btn" type="button" data-act="group-export">导出群像</button>
          <button class="bsx-btn danger" type="button" data-act="group-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="group-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">至少保留一位成员；成员是角色卡 id。群会话和聊天记录在舞台里管理；成员各自的记忆在角色的「记忆」页里。</p>
      <textarea class="bsx-json" id="bsx-group-json" name="group-json" aria-label="群像 JSON" data-role="group-json" spellcheck="false">${w(JSON.stringify(x.group||{},null,2))}</textarea>`,s=x.group?o==="memory"?`${n}<div class="bsx-mem-host" data-role="group-memory"></div>`:`${n}${d}`:'<div class="bsx-detail-head"><div><h3>群像</h3><span class="sub">选择左侧群像查看配置</span></div></div>';if(e.innerHTML=U({kicker:"Under World",title:"群像",count:L()?`${t.length} 组 · ${L()}`:`${t.length} 组`,rows:r,detail:s}),o==="memory"&&x.id){let u=e.querySelector('[data-role="group-memory"]');u&&be(u,{groupId:x.id,title:x.group?.name||x.id})}}async function ye(e){e.innerHTML='<div class="bsx-loading">读取群像…</div>',x.list=await y("api/groups"),x.id&&!x.list.some(a=>a.id===x.id)&&(x.group=null),!x.group&&x.list.length&&(x.id=x.list[0].id,x.group=await y(`api/groups/${encodeURIComponent(x.id)}`)),Ie(e)}function Dt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async a=>{let t=a.target,r=t.closest("[data-group-view]");if(r&&e.contains(r)){x.view=r.dataset.groupView==="memory"?"memory":"detail",Ie(e);return}let i=t.closest("[data-group]");if(i&&e.contains(i)){try{x.id=i.dataset.group||"",x.group=await y(`api/groups/${encodeURIComponent(x.id)}`),Ie(e)}catch(n){l(f(n),!0)}return}let o=t.closest("[data-act]")?.dataset.act;if(o==="group-import")try{let n=await Me();if(!n)return;let d=await Le(n),s=await C("api/groups/import",d);x.id=s.id||"",x.group=s,await ye(e),l(`群像「${s.name||s.id}」已导入`)}catch(n){l(`导入群像失败：${f(n)}`,!0)}if(o==="group-export"&&x.id)try{await de(`api/groups/${encodeURIComponent(x.id)}/export`,Re(x.group?.name||x.id,"group"))}catch(n){l(`导出群像失败：${f(n)}`,!0)}if(o==="group-save"&&x.id)try{let n=pe(e,'[data-role="group-json"]')||"{}",d=JSON.parse(n);if(!d||typeof d!="object"||Array.isArray(d))throw new Error("群像必须是对象");if(!Array.isArray(d.members)||!d.members?.length)throw new Error("群像至少需要一个成员");x.group=await B(`api/groups/${encodeURIComponent(x.id)}`,d),await ye(e),l("群像已保存")}catch(n){l(f(n),!0)}if(o==="group-delete"&&x.id){if(!await A(`删除群像「${x.group?.name||x.id}」？群会话会一起删除。`,{title:"删除群像",confirmLabel:"删除"}))return;try{await z("DELETE",`api/groups/${encodeURIComponent(x.id)}`),x.id="",x.group=null,await ye(e),l("群像已删除")}catch(n){l(f(n),!0)}}}))}var q={quickReplies:[],regexRules:[]};function xt(e){e.innerHTML=`
    <div class="bsx-two">
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>快捷回复</h3><span class="sub">${q.quickReplies.length} 条 · 填字或执行命令</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="quick-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / label / message / command / automation_id。command 为空时把 message 填进输入框；非空时按行执行：send / insert / regenerate / continue / swipe / toast / delay。automation_id 匹配世界书条目的 automationId 时，条目激活后自动执行。</p>
        <textarea class="bsx-json" id="bsx-quick-json" name="quick-json" aria-label="快捷回复 JSON" style="min-height:260px" data-role="quick-json" spellcheck="false">${w(JSON.stringify(q.quickReplies,null,2))}</textarea>
      </section>
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>正则规则</h3><span class="sub">${q.regexRules.length} 条 · 生成前后替换</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="regex-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / name / pattern / replacement / enabled / target / min_depth / max_depth / display_only / prompt_only / run_on_edit。target 可选 user_input / assistant / slash_command（旁白与斜杠命令消息）/ world_info / reasoning / both。depth 省略或为 0 时只改当前这条消息；填 3 表示连同最近三条历史一起改（只改送进 prompt 的副本，不动聊天文件）。display_only 设为 true 时后端完全不碰它，只在工作台渲染消息时执行——适合"把星号换成动作描写""把 OOC 隐藏起来"这类只想换个看法、不想改存档的规则。prompt_only 设为 true 时只在拼提示词时生效（世界书正文、送进 prompt 的历史/当前输入副本；target=world_info 时 atDepth 条目还会按 min_depth/max_depth 过滤条目深度），不改落盘正文与显示。run_on_edit 设为 true 时，用户编辑已保存消息并保存后会重新套用这条规则；默认 false（编辑保存不改写用户输入的内容）。</p>
        <textarea class="bsx-json" id="bsx-regex-json" name="regex-json" aria-label="正则规则 JSON" style="min-height:260px" data-role="regex-json" spellcheck="false">${w(JSON.stringify(q.regexRules,null,2))}</textarea>
      </section>
    </div>`}async function Pt(e){e.innerHTML='<div class="bsx-loading">读取快捷回复与正则…</div>';let[a,t]=await Promise.all([y("api/quick-replies"),y("api/regex-rules")]);q.quickReplies=a||[],q.regexRules=t||[],xt(e)}function Ft(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async a=>{let t=a.target.closest("[data-act]")?.dataset.act;if(t!=="quick-save"&&t!=="regex-save")return;let r=t==="quick-save";try{let i=pe(e,`[data-role="${r?"quick":"regex"}-json"]`)||"[]",o=JSON.parse(i);if(!Array.isArray(o))throw new Error("必须是数组");await B(r?"api/quick-replies":"api/regex-rules",o),r?q.quickReplies=o:q.regexRules=o,xt(e),l("已保存")}catch(i){l(f(i),!0)}}))}var ze={data:null};function Ut(e){let a=ze.data?.extensions||[],t=ze.data?.summary||{},r=a.length?a.map(i=>`
      <article class="bsx-ext ${i.enabled?"":"off"}">
        <header>
          <div><b>${w(i.label||i.id)}</b><br><code>${w(i.id)}</code> <span class="bsx-tag">${i.builtin?"内置":"外部"}</span></div>
          <button class="bsx-btn ${i.enabled?"":"primary"}" type="button" data-ext="${w(i.id)}" data-enabled="${i.enabled?"1":"0"}">${i.enabled?"停用":"启用"}</button>
        </header>
        <p>${w(i.description||"")}</p>
        <div class="meta">${(i.endpoints||[]).map(o=>`<span class="bsx-tag">${w(o)}</span>`).join("")}</div>
      </article>`).join(""):T("没有已注册扩展","扩展通过插件接入，当前环境还没有已注册的扩展。");e.innerHTML=`
    <div class="bsx-detail-head">
      <div><h3>扩展</h3><span class="sub">${w(String(t.enabled??""))} 启用 / ${w(String(t.total??a.length))} 总计 · 改动即时生效</span></div>
      <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="ext-reload">重新扫描 data/extensions</button></div>
    </div>
    <div class="bsx-ext-grid">${r}</div>`}async function Ae(e){e.innerHTML='<div class="bsx-loading">读取扩展…</div>',ze.data=await y("api/extensions"),Ut(e)}function Wt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async a=>{let t=a.target;if(t.closest("[data-act]")?.dataset.act==="ext-reload"){try{await C("api/extensions/reload",{}),await Ae(e),l("扩展清单已重新扫描")}catch(n){l(f(n),!0)}return}let i=t.closest("[data-ext]");if(!i||!e.contains(i))return;let o=i.dataset.enabled==="1";try{await C(`api/extensions/${encodeURIComponent(i.dataset.ext||"")}`,{enabled:!o}),await Ae(e),l(o?"扩展已停用":"扩展已启用")}catch(n){l(f(n),!0)}}))}var Gt=e=>({characters:e.querySelector("#panel-characters"),worlds:e.querySelector("#panel-worlds"),scene:e.querySelector("#panel-scene"),groups:e.querySelector("#panel-groups"),actions:e.querySelector("#panel-actions"),extensions:e.querySelector("#panel-extensions")}),Oe={characters:je,worlds:re,scene:mt,groups:ye,actions:Pt,extensions:Ae},Kt={characters:Bt,worlds:Jt,scene:bt,groups:Dt,actions:Ft,extensions:Wt};function yr(e,{tab:a="worlds",onTabChange:t}={}){if(!e)throw new Error("mountBackstage: root is required");Ye();let r=Gt(e);for(let[d,s]of Object.entries(r)){if(!s)throw new Error(`mountBackstage: missing panel-${d}`);Kt[d](s)}let i={tab:r[a]?a:"worlds"};function o(d){let s=r[d]?d:"worlds";i.tab=s;let u=r[s];if(!u)return s;e.querySelectorAll("[data-tab]").forEach(_=>{_.classList.toggle("active",_.dataset.tab===s)}),Object.entries(r).forEach(([_,k])=>{k&&(k.hidden=_!==s)});let g=e.querySelector(`[data-tab="${s}"] span`)?.textContent?.trim()||e.querySelector(`[data-tab="${s}"]`)?.textContent?.trim()||"",$=e.querySelector("#crumb");return $&&($.textContent=g),t?.(s),Promise.resolve(Oe[s](u)).catch(_=>{u.innerHTML=ee(_),l(f(_),!0)}),s}e.querySelectorAll("[data-tab]").forEach(d=>{d.addEventListener("click",()=>o(d.dataset.tab||""))});let n=e.querySelector("#bsWorldScope");return We().then(d=>{n&&Qe(n,d)}).catch(d=>console.warn("世界列表读取失败，作用域选择器未渲染",d)),window.addEventListener(Ve,()=>{let d=r[i.tab];d&&Promise.resolve(Oe[i.tab](d)).catch(s=>{d.innerHTML=ee(s),l(f(s),!0)})}),y("api/server").then(d=>{let s=e.querySelector("#serverModel"),u=e.querySelector("#serverData");s&&(s.textContent=d.model||"—"),u&&(u.textContent=d.data_dir||"—")}).catch(d=>console.warn("后台 server 信息读取失败",d)),y("api/settings").then(d=>{let s=e.querySelector("#adminProviderName"),u=e.querySelector("#tokenizerName");s&&(s.textContent=Se(d.provider,d.api_base)),u&&(u.textContent=d.services?.embedding_model||"hash")}).catch(d=>console.warn("后台 settings 信息读取失败",d)),o(i.tab),{setTab:o,getTab:()=>i.tab,reload:()=>{let d=r[i.tab];return d?Oe[i.tab](d):Promise.resolve()}}}export{yr as mountBackstage};
