function C(e){return String(e??"").replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;").replace(/'/g,"&#39;")}function Le(e){return C(e).replace(/`/g,"&#96;")}var Me=class{constructor(t){this.value=t}toString(){return this.value}};function Nt(e){return e instanceof Me?e.value:Array.isArray(e)?e.map(Nt).join(""):e==null||e===!1||e===!0?"":C(e)}function k(e,...t){let r=e[0]??"";for(let a=0;a<t.length;a+=1)r+=Nt(t[a]),r+=e[a+1]??"";return new Me(r)}function H(e){return new Me(String(e??""))}var xe=null,Y=null,ut=null;function zr(){if(xe)return xe;let e=document.createElement("div");return e.className="modal-backdrop",e.id="dialogOverlay",e.hidden=!0,e.innerHTML=k`
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="dialogTitle" tabindex="-1">
      <div class="modal-head"><h3 id="dialogTitle"></h3></div>
      <div class="modal-body" id="dialogBody"></div>
      <div class="modal-foot">
        <button class="ghost-btn" id="dialogCancel" type="button">取消</button>
        <button class="send-btn" id="dialogConfirm" type="button">确认</button>
      </div>
    </div>`,document.body.append(e),e.addEventListener("click",t=>{t.target===e&&Y?.finish(!1)}),e.querySelector("#dialogCancel")?.addEventListener("click",()=>Y?.finish(!1)),e.querySelector("#dialogConfirm")?.addEventListener("click",()=>Y?.finish(!0)),window.addEventListener("keydown",t=>{if(!(!Y||!xe||xe.hidden)){if(t.key==="Escape"){t.preventDefault(),t.stopPropagation(),Y.finish(!1);return}if(t.key==="Tab"){let r=xe.querySelector(".modal");if(!r)return;let a=[...r.querySelectorAll("input, textarea, button:not([disabled])")].filter(o=>o.getClientRects().length>0);if(!a.length)return;t.preventDefault();let n=a.indexOf(document.activeElement),i=t.shiftKey?n<=0?a.length-1:n-1:n<0||n===a.length-1?0:n+1;a[i].focus();return}if(t.key==="Enter"&&Y.kind==="text"&&Y.input){if(Y.input instanceof HTMLTextAreaElement&&!t.ctrlKey&&!t.metaKey)return;t.preventDefault(),t.stopPropagation(),Y.finish(!0)}}},!0),xe=e,e}function It(e,t,r,a,n,i,o){let l=zr(),s=l.querySelector("#dialogTitle"),c=l.querySelector("#dialogBody"),d=l.querySelector("#dialogCancel"),g=l.querySelector("#dialogConfirm");if(!s||!c||!d||!g){o(!1);return}ut=document.activeElement instanceof HTMLElement?document.activeElement:null,s.textContent=t,c.innerHTML=H(r),d.textContent="取消",g.textContent=a,g.classList.toggle("danger",n),l.hidden=!1;let v={kind:e,input:c.querySelector("#dialogText")||void 0,finish:u=>{if(Y!==v)return;Y=null,u&&i(l),l.hidden=!0;let S=ut;ut=null,S&&S.isConnected&&!S.closest("[inert]")&&S.focus({preventScroll:!0}),o(u)}};Y=v;let h=v.input||g;setTimeout(()=>{Y===v&&(h.focus(),v.input instanceof HTMLInputElement&&v.input.select())},30)}function G(e,t={}){return new Promise(r=>{It("confirm",t.title||"请确认",`<p class="dialog-message">${C(e)}</p>`,t.confirmLabel||"确认",t.danger!==!1,()=>{},a=>r(a))})}function Be(e){return new Promise(t=>{let r=null,a=e.multiline?`<textarea id="dialogText" rows="4" placeholder="${Le(e.placeholder||"")}">${C(e.defaultValue||"")}</textarea>`:`<input id="dialogText" type="text" value="${Le(e.defaultValue||"")}" placeholder="${Le(e.placeholder||"")}">`,n=`${e.message?`<p class="dialog-message">${C(e.message)}</p>`:""}<div class="field"><div class="field-head"><span class="field-label">${C(e.title)}</span></div>${a}</div>`;It("text",e.title,n,e.confirmLabel||"确认",!1,i=>{r=(i.querySelector("#dialogText")?.value||"").trim()},i=>t(i?r:null))})}var Dr=(()=>{let e=location.pathname.replace(/\/[^/]*$/,"");return e==="/"?"":e.replace(/\/$/,"")})();function $(e){if(e instanceof Error)return e.message;if(typeof e=="string")return e;try{return JSON.stringify(e)}catch{return String(e)}}function X(e){return`${Dr}/${e}`.replace(/\/{2,}/g,"/")}var ze="dimworld_token";(()=>{try{let e=new URL(location.href),t=e.searchParams.get("token");if(!t||!t.trim())return;localStorage.setItem(ze,t.trim()),e.searchParams.delete("token"),history.replaceState(null,"",`${e.pathname}${e.search}${e.hash}`)}catch{}})();function _e(){try{return localStorage.getItem(ze)||""}catch{return""}}function Z(e={}){let t=_e();if(!t)return e;let r=new Headers(e.headers||{});return r.set("x-dimworld-token",t),{...e,headers:r}}function Jr(){try{localStorage.removeItem(ze)}catch{}}async function mt(){let e=await Be({title:"访问令牌",message:"这个服务开启了访问令牌校验。请输入访问令牌（启动参数 --token 或环境变量 DIMWORLD_TOKEN）：",placeholder:"访问令牌",confirmLabel:"保存"});if(!e)return!1;try{localStorage.setItem(ze,e)}catch{}return!0}function pe(e){let t=X(e),r=_e();if(!r)return t;let a=t.includes("?")?"&":"?";return`${t}${a}token=${encodeURIComponent(r)}`}async function He(e,t=""){let r=/^https?:\/\//i.test(e)?e:X(e),a=new URL(r,location.href).origin===location.origin,n=a?Z():{},i=await fetch(r,n);if(i.status===401&&a){if(!_e()&&!await mt())throw new Error("需要访问令牌");i=await fetch(r,Z())}if(!i.ok){let c=`${i.status} ${i.statusText}`;try{let d=await i.json();typeof d.error=="string"&&d.error&&(c=d.error)}catch{}throw new Error(c)}let o=await i.blob(),l=URL.createObjectURL(o),s=document.createElement("a");s.href=l,s.download=t||"",s.rel="noopener",document.body.append(s),s.click(),s.remove(),setTimeout(()=>URL.revokeObjectURL(l),6e4)}typeof document<"u"&&document.addEventListener("click",e=>{let t=e.target;if(!(t instanceof Element))return;let r=t.closest("a[href]");if(!r||r.target==="_blank"||r.hasAttribute("data-no-fetch"))return;let a;try{a=new URL(r.href,location.href)}catch{return}a.origin===location.origin&&/\/(export|download)(\/|$)/.test(a.pathname)&&(e.preventDefault(),He(a.href,r.getAttribute("download")||"").catch(n=>b(`下载失败：${$(n)}`,!0)))},!0);async function Ur(e,t={}){let r=await fetch(X(e),Z(t));return r.status!==401||!_e()&&!await mt()||(r=await fetch(X(e),Z(t)),r.status!==401)||(Jr(),!await mt())?r:fetch(X(e),Z(t))}async function Ft(e,t={}){let r=await Ur(e,t);if(!r.ok){let a=`${r.status} ${r.statusText}`;try{let n=await r.json();typeof n.error=="string"&&n.error&&(a=n.error)}catch{}throw new Error(a)}return{data:await r.json(),response:r}}async function E(e,t={}){return(await Ft(e,t)).data}function Wt(e,t,r){let a=new Headers(r.headers||{});return a.has("content-type")||a.set("content-type","application/json"),{...r,method:e,headers:a,body:JSON.stringify(t??{})}}function U(e,t=void 0,r={}){return E(e,Wt("POST",t,r))}function K(e,t=void 0,r={}){return E(e,Wt("PUT",t,r))}document.addEventListener("error",e=>{let t=e.target;if(!(t instanceof HTMLImageElement)||!t.classList.contains("avatar")&&!t.classList.contains("msg-avatar"))return;t.hidden=!0;let r=t.nextElementSibling;r instanceof HTMLElement&&r.classList.contains("avatar-fallback")&&(r.hidden=!1)},!0);function ee(e){return Array.from(String(e||"?").trim())[0]||"?"}var Pe={openai:"OpenAI",deepseek:"DeepSeek",moonshot:"Moonshot",openrouter:"OpenRouter",mistralai:"Mistral",groq:"Groq",xai:"xAI",fireworks:"Fireworks",siliconflow:"SiliconFlow",custom:"自定义 / 本地",claude:"Anthropic Claude",makersuite:"Google Gemini","text-generation-webui":"Text Generation WebUI",koboldai:"KoboldAI"};function bt(e,t=""){let r=String(e||"").trim().toLowerCase(),a=String(t||"").trim();return r==="custom"||r==="openai"&&a&&!/^https:\/\/api\.openai\.com(?:\/|$)/i.test(a)?Pe.custom:Pe[r]||String(e||"")||Pe.custom}var Ot=0;function b(e,t=!1){let r=document.getElementById("toast");r&&(r.textContent=e,r.classList.toggle("error",t),r.hidden=!1,clearTimeout(Ot),Ot=setTimeout(()=>{r.hidden=!0},t?4200:2400))}var Kr=C,Pt="cysj.admin.world",ft="admin-scope-change",se={world:Gr()};function Gr(){try{return localStorage.getItem(Pt)||""}catch{return""}}function O(){return se.world}function qt(e){se.world=e||"";try{localStorage.setItem(Pt,se.world)}catch{}window.dispatchEvent(new CustomEvent(ft))}function ce(e){return!se.world||(e||"")===se.world}var De=[];async function zt(){if(De.length)return De;let e=await E("api/worlds");return De=(Array.isArray(e)?e:[]).map(t=>String(t.name||"")).filter(Boolean),De}var gt={},Bt=!1;async function Dt(){if(Bt)return;Bt=!0;let[e,t]=await Promise.all([E("api/actors").catch(()=>[]),E("api/groups").catch(()=>[])]);for(let r of Array.isArray(e)?e:[])r?.id&&(gt[`character:${r.id}`]=r.world_id||"");for(let r of Array.isArray(t)?t:[])r?.id&&(gt[`group:${r.id}`]=r.world_id||"")}function Jt(e,t){return gt[`${e}:${t}`]||""}function Qr(e,t){return`<div class="bsx-world-head"><span>${Kr(e||"未归属世界")}</span><em>${t}</em></div>`}function ye(e,t,r){let a=e.filter(i=>ce(t(i)));if(!a.length)return"";if(se.world)return a.map(r).join("");let n=new Map;for(let i of a){let o=t(i)||"未归属世界",l=n.get(o);l?l.push(i):n.set(o,[i])}return[...n.entries()].sort((i,o)=>o[1].length-i[1].length||i[0].localeCompare(o[0],"zh")).map(([i,o])=>Qr(i,o.length)+o.map(r).join("")).join("")}function Ut(e,t){let r=k`<option value="">全部世界</option>${t.map(n=>k`<option value="${n}">${n}</option>`)}`;e.innerHTML=k`
    <label class="bs-scope-field">
      <span>当前世界</span>
      <select id="bsWorldScopeSelect" aria-label="选择后台作用域世界">${r}</select>
    </label>`;let a=e.querySelector("#bsWorldScopeSelect");a&&(t.includes(se.world)?a.value=se.world:se.world&&qt(""),a.addEventListener("change",()=>qt(a.value)))}var Kt=`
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

`;var Yr=Kt;var Q=C;function Gt(){if(document.getElementById("backstageRuntimeStyle"))return;let e=document.createElement("style");e.id="backstageRuntimeStyle",e.textContent=Yr,document.head.append(e)}async function ae(e,t,r){let a={},n={method:e,headers:a};r!==void 0&&(a["content-type"]="application/json",n.body=JSON.stringify(r));let i=await fetch(X(t),Z(n));if(!i.ok){let o=`${i.status} ${i.statusText}`;try{o=(await i.json()).error||o}catch{}throw new Error(o)}return i.status===204?null:i.json()}function ne({kicker:e,title:t,count:r,rows:a,detail:n}){return`
    <div class="bsx">
      <aside class="bsx-list">
        <div class="bsx-head">
          <div><div class="eyebrow">${Q(e)}</div><h2>${Q(t)}</h2></div>
          <div class="bsx-count">${Q(r)}</div>
        </div>
        <div class="bsx-rows">${a}</div>
      </aside>
      <section class="bsx-detail">${n}</section>
    </div>`}function y(e,t,r,{textarea:a=!1,rows:n=3,type:i="text",placeholder:o=""}={}){let l=Q(r??""),s=`bsx-${t}`;return a?`<div class="bsx-field"><label for="${s}">${Q(e)}</label><textarea id="${s}" name="${Q(t)}" rows="${n}">${l}</textarea></div>`:`<div class="bsx-field"><label for="${s}">${Q(e)}</label><input id="${s}" name="${Q(t)}" type="${Q(i)}" value="${l}" placeholder="${Q(o)}" autocomplete="off" /></div>`}function Je(e){let t=Number(e);return!Number.isFinite(t)||t<=0?"—":new Date(t).toLocaleString("zh-CN",{hour12:!1})}function Ue(){return new Promise(e=>{let t=document.createElement("input");t.type="file",t.accept="application/json,.json",t.hidden=!0,t.addEventListener("change",()=>{let r=t.files?.[0]||null;t.remove(),e(r)}),t.addEventListener("cancel",()=>{t.remove(),e(null)}),document.body.appendChild(t),t.click()})}async function Ke(e){let t=await e.text();try{return JSON.parse(t)}catch(r){throw new Error(`JSON 解析失败：${$(r)}`)}}function Ge(e,t){return`${String(e||"").trim().replace(/[\\/:*?"<>|]+/g,"-").slice(0,80)||t}.json`}function he(e,t){let r=e.querySelector(t);return r instanceof HTMLInputElement||r instanceof HTMLTextAreaElement||r instanceof HTMLSelectElement?r.value:""}function P(e,t=""){return`<div class="bsx-empty"><b>${Q(e)}</b>${t?`<span>${Q(t)}</span>`:""}</div>`}function Qe(e){return`<div class="bsx-skeleton" role="status" aria-live="polite">
    <div class="bsx-skeleton-label">${Q(e)}</div>
    <span class="bsx-skeleton-line"></span>
    <span class="bsx-skeleton-line short"></span>
    <span class="bsx-skeleton-line"></span>
  </div>`}function Ve(e){return`<div class="bsx-error">读取失败：${Q($(e))}</div>`}function Ce(e){let t=pe(`api/characters/${encodeURIComponent(e)}/avatar`);return`${t}${t.includes("?")?"&":"?"}v=${Date.now()}`}function yt(e){return String(e||"").split(/\r?\n/).map(t=>t.trim()).filter(Boolean)}function Ye(e,t){let r=String(e||"").trim();if(!r)return t;try{return JSON.parse(r)}catch(a){throw new Error(`JSON 格式错误：${$(a)}`)}}var xt=["alloy","echo","fable","onyx","nova","shimmer"];function Qt(e){let t=e&&!xt.includes(e)?[e,...xt]:xt;return['<option value="">跟随全局</option>'].concat(t.map(r=>`<option value="${r}"${r===e?" selected":""}>${r}</option>`)).join("")}async function Xe(e,t=1024){if(!e||!/^image\//.test(e.type))throw new Error("请选择图片文件");let r=URL.createObjectURL(e);try{let a=await new Promise((s,c)=>{let d=new Image;d.onload=()=>s(d),d.onerror=()=>c(new Error("图片读取失败")),d.src=r}),n=Math.min(1,t/Math.max(a.naturalWidth,a.naturalHeight)),i=document.createElement("canvas");i.width=Math.max(1,Math.round(a.naturalWidth*n)),i.height=Math.max(1,Math.round(a.naturalHeight*n));let o=i.getContext("2d");if(!o)throw new Error("浏览器无法处理图片");o.drawImage(a,0,0,i.width,i.height);let l=await new Promise(s=>i.toBlob(s,"image/png"));if(!l)throw new Error("图片转 PNG 失败");return l}finally{URL.revokeObjectURL(r)}}var Re=[{key:"",label:"全部"},{key:"item",label:"物品"},{key:"faction",label:"势力"},{key:"nation",label:"国家"},{key:"location",label:"地点"},{key:"event",label:"历史事件"},{key:"rule",label:"规则体系"},{key:"race",label:"种族生物"},{key:"profession",label:"职业技能"},{key:"relation",label:"关系"},{key:"other",label:"其他"}];function Yt(e){return Re.find(t=>t.key===(e||""))?.label||"未分类"}var ht={item:[{key:"类别",label:"类型",placeholder:"法宝 / 丹药 / 兵器 / 消耗品"},{key:"外观",label:"外观与特征",long:!0},{key:"效果",label:"用途 / 效果",long:!0},{key:"来源",label:"来源 / 产地"},{key:"持有者",label:"持有者 / 归属",mutable:!0},{key:"品阶",label:"品阶 / 稀有度",placeholder:"凡品 / 灵品 / 传说",optional:!0,mutable:!0},{key:"代价",label:"代价 / 副作用",long:!0,optional:!0},{key:"规则限制",label:"使用限制",optional:!0}],faction:[{key:"类型",label:"势力类型",placeholder:"宗门 / 公司 / 帮派 / 组织"},{key:"领袖",label:"领袖 / 负责人",mutable:!0},{key:"驻地",label:"驻地 / 总部",mutable:!0},{key:"立场",label:"立场 / 阵营",mutable:!0},{key:"目标",label:"核心目标",long:!0,mutable:!0},{key:"成员构成",label:"成员构成",long:!0,mutable:!0},{key:"资源实力",label:"资源 / 实力",long:!0,optional:!0,mutable:!0},{key:"敌友关系",label:"盟友 / 敌对",optional:!0,mutable:!0},{key:"加入条件",label:"加入条件 / 规矩",optional:!0}],nation:[{key:"政体",label:"政体 / 统治方式",mutable:!0},{key:"首都",label:"首都 / 权力中心",mutable:!0},{key:"领土范围",label:"领土 / 疆域",mutable:!0},{key:"人口",label:"人口规模",mutable:!0},{key:"种族构成",label:"种族 / 民族构成",optional:!0},{key:"信仰",label:"信仰 / 宗教",optional:!0},{key:"经济资源",label:"经济 / 资源",long:!0,optional:!0,mutable:!0},{key:"军力",label:"军事力量",long:!0,optional:!0,mutable:!0},{key:"法律禁忌",label:"法律 / 禁忌",long:!0,optional:!0,mutable:!0},{key:"外交关系",label:"外交关系",optional:!0,mutable:!0}],location:[{key:"类型",label:"地点类型",placeholder:"城市 / 遗迹 / 宗门 / 自然地貌"},{key:"上级区域",label:"上级区域 / 归属"},{key:"位置交通",label:"位置 / 交通"},{key:"地形环境",label:"地形 / 环境",long:!0},{key:"控制势力",label:"控制势力 / 居民",mutable:!0},{key:"气候",label:"气候 / 天气",optional:!0},{key:"危险",label:"危险 / 禁忌",long:!0,optional:!0,mutable:!0},{key:"入口规则",label:"入口 / 进入规则",long:!0,optional:!0},{key:"资源",label:"资源 / 常见物产",optional:!0,mutable:!0},{key:"氛围",label:"氛围 / 印象",optional:!0,mutable:!0}],event:[{key:"时间",label:"发生时间"},{key:"地点",label:"发生地点"},{key:"参与者",label:"参与者 / 双方"},{key:"起因",label:"起因",long:!0},{key:"经过",label:"经过",long:!0},{key:"结果",label:"结果 / 影响",long:!0},{key:"遗留",label:"遗留问题 / 现状",long:!0,optional:!0,mutable:!0},{key:"相关势力",label:"相关势力 / 人物",optional:!0}],rule:[{key:"类别",label:"规则类别",placeholder:"力量体系 / 世界铁律 / 禁忌"},{key:"适用范围",label:"适用范围",long:!0},{key:"触发条件",label:"触发条件",long:!0},{key:"效果",label:"效果 / 作用",long:!0},{key:"代价",label:"代价 / 消耗",long:!0},{key:"例外",label:"例外 / 漏洞",long:!0,optional:!0},{key:"违反后果",label:"违反后果",long:!0,optional:!0},{key:"来源",label:"来源 / 制定者",optional:!0}],race:[{key:"类型",label:"种族 / 生物类型"},{key:"外形特征",label:"外形特征",long:!0},{key:"栖息地",label:"栖息地 / 分布"},{key:"优势",label:"能力 / 优势",long:!0},{key:"弱点",label:"弱点 / 限制",long:!0},{key:"寿命",label:"寿命 / 生命周期",optional:!0},{key:"社会结构",label:"社会结构 / 习性",long:!0,optional:!0},{key:"繁衍数量",label:"繁衍 / 数量",optional:!0,mutable:!0},{key:"文化信仰",label:"文化 / 信仰",optional:!0}],profession:[{key:"类型",label:"职业 / 流派类型"},{key:"核心能力",label:"核心能力",long:!0},{key:"入门门槛",label:"入门门槛 / 要求",long:!0},{key:"成长体系",label:"成长 / 进阶体系",long:!0},{key:"流派分支",label:"流派 / 分支",optional:!0},{key:"装备工具",label:"装备 / 工具",optional:!0},{key:"社会地位",label:"社会地位 / 收入",optional:!0},{key:"代表人物",label:"代表人物 / 组织",optional:!0}],relation:[{key:"双方",label:"关系双方"},{key:"关系类型",label:"关系类型",placeholder:"同盟 / 敌对 / 从属 / 亲缘"},{key:"状态",label:"当前状态 / 强度",mutable:!0},{key:"起因",label:"关系起因",long:!0},{key:"现状",label:"当前局势",long:!0,mutable:!0},{key:"共同利益",label:"共同利益",long:!0,optional:!0,mutable:!0},{key:"矛盾风险",label:"矛盾 / 风险",long:!0,optional:!0,mutable:!0},{key:"持续时间",label:"持续时间 / 期限",optional:!0,mutable:!0}],other:[{key:"类别",label:"补充类别"},{key:"关键信息",label:"关键信息",long:!0},{key:"备注",label:"补充说明",long:!0}]},je={item:"核心：类型、外观、用途效果、来源、归属；可选：品阶、代价、使用限制",faction:"核心：类型、领袖、驻地、立场、目标、成员构成；可选：资源、敌友、加入条件",nation:"核心：政体、首都、领土、人口；可选：种族、信仰、经济、军力、法律、外交",location:"核心：类型、上级区域、位置、地形环境、控制势力；可选：气候、危险、入口、资源、氛围",event:"核心：时间、地点、参与者、起因、经过、结果；可选：遗留、相关势力",rule:"核心：类别、适用范围、触发条件、效果、代价；可选：例外、违反后果、来源",race:"核心：类型、外形、栖息地、优势、弱点；可选：寿命、社会结构、繁衍、文化",profession:"核心：类型、核心能力、入门门槛、成长体系；可选：流派、装备、地位、代表人物",relation:"核心：双方、关系类型、状态、起因、现状；可选：共同利益、矛盾风险、期限",other:"核心：类别、关键信息、备注；其他题材信息请用下面的自定义字段"};function Xt(e){let{lore:t,currentWorld:r,entriesOf:a,allEntries:n,visibleEntries:i,entryKey:o,kindLabel:l,esc:s}=e;function c(){let x=i();if(!x.length)return P(t.search||t.kind?"没有匹配的设定":"还没有设定条目","点右侧「新建设定」创建物品、势力、国家、历史事件、规则体系、种族生物、职业技能等条目。");let M=[...new Set(x.map(j=>j.world))],R=M.length>1||!r();return M.map(j=>{let J=x.filter(A=>A.world===j);return(R?`<div class="bsx-world-head"><span>${s(j)}</span><em>${J.length}</em></div>`:"")+J.map(A=>{let re=t.selection?.world===A.world&&t.selection?.key===A.key,F=l(A.entry.kind),I=(A.entry.tags||[]).slice(0,2).join(" · ");return`
          <button class="bsx-row ${re?"active":""}" type="button" data-lore-world="${s(A.world)}" data-lore-key="${s(A.key)}">
            <span class="bsx-avatar">${s(F.slice(0,1))}</span>
            <span class="bsx-row-text"><b>${s(A.entry.comment||`条目 ${A.key}`)}</b><small>${s([F,I].filter(Boolean).join(" · "))}</small></span>
          </button>`}).join("")}).join("")}function d(x,M){let R=t.selection?.world||"",j=a(R).filter(({key:N})=>N!==t.selection?.key),J=['<option value="">选择目标…</option>'];for(let{key:N,entry:A}of j){let re=A.comment||N;J.push(`<option value="${s(N)}"${N===M?" selected":""}>${s(re)}（${s(l(A.kind))}）</option>`)}return M&&!j.some(({key:N})=>N===M)&&J.push(`<option value="${s(M)}" selected>${s(M)}（外部）</option>`),J.join("")}function g(x={key:"",value:"",note:""}){return`
    <div class="bsx-custom-row" data-cf-row>
      <input type="text" data-cf-key value="${s(x.key||"")}" placeholder="字段名，如 领袖 / 代价" aria-label="自定义字段名" autocomplete="off" />
      <input type="text" data-cf-value value="${s(x.value||"")}" placeholder="内容" aria-label="自定义字段内容" autocomplete="off" />
      <input type="text" data-cf-note value="${s(x.note||"")}" placeholder="备注（可选）" aria-label="自定义字段备注" autocomplete="off" />
      <button class="bsx-btn danger" type="button" data-act="lore-cf-remove">删除</button>
    </div>`}function v(x){return ht[x||"other"]||ht.other}function h(x,M){let R=x.long?`<textarea rows="2" data-cf-value placeholder="${s(x.placeholder||"")}">${s(M?.value||"")}</textarea>`:`<input type="text" data-cf-value value="${s(M?.value||"")}" placeholder="${s(x.placeholder||"")}" autocomplete="off" />`,j=`<span class="bsx-mut-badge ${x.mutable?"mutable":"fixed"}" title="${x.mutable?"可随剧情推进更新":"核心设定，通常不随剧情改写"}">${x.mutable?"可变":"固定"}</span>`;return`<div class="bsx-field" data-cf-row data-base-field="1">
    <label>${s(x.label)} ${j}</label>
    <input type="hidden" data-cf-key value="${s(x.key)}" />
    <input type="hidden" data-cf-note value="${s(M?.note||"")}" />
    ${R}
  </div>`}function u(x,M){let R=new Map(M.filter(I=>I.key).map(I=>[I.key,I])),j=v(x),J=j.filter(I=>!I.optional),N=j.filter(I=>I.optional),A=`<div class="bsx-grid bsx-core-fields">${J.map(I=>h(I,R.get(I.key))).join("")}</div>`;if(!N.length)return A;let F=`<details class="bsx-more"${N.some(I=>{let Ee=R.get(I.key);return!!(Ee&&(Ee.value||Ee.note))})?" open":""}>
    <summary>题材常用字段（可选，按需填写）</summary>
    <div class="bsx-grid bsx-optional-fields">${N.map(I=>h(I,R.get(I.key))).join("")}</div>
  </details>`;return`${A}${F}`}function S(x){let M=new Set(v(x.kind).map(R=>R.key));return(x.custom_fields||[]).filter(R=>!R.key||!M.has(R.key))}function V(x){return x.length?x.map(M=>g(M)).join(""):'<p class="bsx-custom-empty">没有额外自定义字段。需要题材专属信息时可继续添加，不影响上面的分类基础字段。</p>'}function q(x){return Array.from(x.querySelectorAll("[data-cf-row]")).map(M=>({key:(M.querySelector("[data-cf-key]")?.value??"").trim(),value:(M.querySelector("[data-cf-value]")?.value??"").trim(),note:(M.querySelector("[data-cf-note]")?.value??"").trim()})).filter(M=>M.key||M.value||M.note)}function D(x,M){let R=x.querySelector('form[data-form="lore"]');if(!R)return;let j=q(R).filter(F=>F.key&&(F.value||F.note)||!F.key&&F.value),J=R.querySelector('[data-role="lore-base-fields"]'),N=R.querySelector('[data-role="lore-extra-fields"]'),A=new Set(v(M).map(F=>F.key));J&&(J.innerHTML=H(u(M,j))),N&&(N.innerHTML=H(V(j.filter(F=>!F.key||!A.has(F.key)))));let re=x.querySelector('[data-role="lore-kind-hint"]');re&&(re.textContent=je[M]||je.other)}function ie(x){let M=x.relations||[];return M.length?M.map((R,j)=>`
      <div class="bsx-rel-row" data-rel-index="${j}">
        <select data-rel-field="target" aria-label="关系目标">${d(x,R.target||"")}</select>
        <input type="text" data-rel-field="label" value="${s(R.label||"")}" placeholder="关系，例如 属于 / 敌对 / 位于">
        <input type="text" data-rel-field="note" value="${s(R.note||"")}" placeholder="备注（可选）">
        <button class="bsx-btn danger" type="button" data-lore-rel-remove="${j}">删除</button>
      </div>`).join(""):'<p class="bsx-note">还没有关系。添加后会进入右侧关系网，并随条目一起保存在世界书 JSON 里。</p>'}function Rt(x){let M=t.draftIsNew,R=t.selection?.world||"";return`
    <form class="bsx-form" data-form="lore" autocomplete="off">
      <div class="bsx-detail-head">
        <div>
          <h3>${s(x.comment||"未命名设定")}</h3>
          <span class="sub">${s(M?`新建于 ${R}`:`${R} · 条目 ${t.selection?.key||""}`)}</span>
        </div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="lore-new">新建</button>
          ${M?"":'<button class="bsx-btn danger" type="button" data-act="lore-delete">删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <p class="bsx-note">设定与普通世界书条目共用一份数据：触发词命中或常驻开启时照常进入提示词；分类、标签和关系只用于后台整理，不额外占提示词预算。</p>
      <div class="bsx-grid">
        ${y("名称","lore-comment",x.comment||"")}
        <div class="bsx-field">
          <label for="bsx-lore-kind">分类</label>
          <select id="bsx-lore-kind" data-lore-field="kind">
            ${Re.map(j=>`<option value="${s(j.key)}"${(x.kind||"")===j.key?" selected":""}>${s(j.key?j.label:"未分类")}</option>`).join("")}
          </select>
        </div>
      </div>
      <div class="bsx-grid">
        ${y("标签（逗号分隔，仅后台筛选）","lore-tags",(x.tags||[]).join(", "))}
        ${y("触发词 / 别名（逗号分隔）","lore-keys",(x.key||[]).join(", "))}
      </div>
      ${y("短摘要（目录与配置用，可为空）","lore-summary",x.summary||"",{textarea:!0,rows:2,placeholder:"一两句话说明这是什么、为什么重要"})}
      ${y("设定正文","lore-content",x.content||"",{textarea:!0,rows:10})}
      <div class="bsx-lore-block">
        <div class="bsx-detail-head" style="margin-bottom:8px">
          <div><h3 style="font-size:15px">通用基础字段</h3><span class="sub" data-role="lore-kind-hint">${s(je[x.kind||"other"]||je.other)}</span></div>
          <div class="bsx-actions">
            <button class="bsx-btn" type="button" data-act="lore-cf-add">添加自定义字段</button>
          </div>
        </div>
        <p class="bsx-note">字段分为「固定」和「可变」：固定是对象的核心身份设定，通常不随剧情改写；可变是当前状态，可随剧情推进更新，更新时优先改变可字段，避免覆盖核心事实。</p>
        <div data-role="lore-base-fields">${u(x.kind,x.custom_fields||[])}</div>
      </div>
      <div class="bsx-lore-block">
        <div class="bsx-detail-head" style="margin-bottom:8px">
          <div><h3 style="font-size:15px">自定义字段</h3><span class="sub">先填完上面的通用基础字段，再用这里放题材专属信息；保存后统一进 custom_fields。</span></div>
        </div>
        <div class="bsx-custom-rows" data-role="lore-extra-fields">${V(S(x))}</div>
      </div>
      <div class="bsx-inline-checks">
        <label class="bsx-check"><input type="checkbox" data-lore-field="constant"${x.constant?" checked":""}> <span>常驻注入（不靠触发词，每轮都带）</span></label>
        <label class="bsx-check"><input type="checkbox" data-lore-field="disable"${x.disable?" checked":""}> <span>停用（保留文本，不进入提示词）</span></label>
      </div>
      <div class="bsx-lore-block">
        <div class="bsx-detail-head" style="margin-bottom:8px">
          <div><h3 style="font-size:15px">关系</h3><span class="sub">把势力、国家、人物、物品之间的关联写清楚；关系网会汇总展示。</span></div>
          <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="lore-rel-add">添加关系</button></div>
        </div>
        <div data-role="lore-relations">${ie(x)}</div>
      </div>
    </form>`}function Or(){let x=r(),M=n().filter(_=>!x||_.world===x),R=new Map,j=new Map;for(let _ of M)R.set(o(_.world,_.key),_),j.set(`${_.world}:${_.entry.comment||""}`,_);let J=[];for(let _ of M)for(let B of _.entry.relations||[]){if(!B.target)continue;let W=R.get(o(_.world,B.target))||j.get(`${_.world}:${B.target}`)||null,Te=W?o(W.world,W.key):`external:${_.world}:${B.target}`;J.push({from:o(_.world,_.key),fromLabel:_.entry.comment||_.key,to:Te,toLabel:W?.entry.comment||B.target,label:B.label||"关联"})}if(!J.length)return`${jt()}
      <div class="bsx-detail-head"><div><h3>关系网</h3><span class="sub">还没有任何关系</span></div></div>
      <p class="bsx-note">在任意设定条目的「关系」里添加目标与关系名，这里会自动生成关系网。</p>`;let N=new Map;for(let _ of J)N.has(_.from)||N.set(_.from,_.fromLabel),N.has(_.to)||N.set(_.to,_.toLabel);let A=[...N.entries()],re=820,F=460,I=re/2,Ee=F/2,At=Math.min(re,F)/2-70,qe=new Map;A.forEach(([_],B)=>{let W=Math.PI*2*B/Math.max(A.length,1)-Math.PI/2;qe.set(_,{x:I+Math.cos(W)*At,y:Ee+Math.sin(W)*At})});let Wr=J.map(_=>{let B=qe.get(_.from),W=qe.get(_.to);if(!B||!W)return"";let Te=(B.x+W.x)/2,fe=(B.y+W.y)/2;return`<line x1="${B.x.toFixed(1)}" y1="${B.y.toFixed(1)}" x2="${W.x.toFixed(1)}" y2="${W.y.toFixed(1)}"></line>
        <text class="lore-edge-label" x="${Te.toFixed(1)}" y="${fe.toFixed(1)}">${s(_.label)}</text>`}).join(""),qr=A.map(([_,B])=>{let W=qe.get(_);if(!W)return"";let Te=_.startsWith("external:")?"":_.split("\0")[0],fe=_.startsWith("external:")?"":_.split("\0")[1]||"",Br=fe?` data-graph-world="${s(Te)}" data-graph-key="${s(fe)}"`:"",Pr=B.length>8?`${B.slice(0,7)}…`:B;return`<g class="lore-node${fe?"":" external"}"${Br}>
        <circle cx="${W.x.toFixed(1)}" cy="${W.y.toFixed(1)}" r="${fe?7:5}"></circle>
        <text x="${W.x.toFixed(1)}" y="${(W.y+21).toFixed(1)}">${s(Pr)}</text>
      </g>`}).join("");return`${jt()}
    <div class="bsx-detail-head">
      <div><h3>关系网</h3><span class="sub">${A.length} 个节点 · ${J.length} 条关系${x?` · ${x}`:" · 全部世界"}</span></div>
    </div>
    <div class="lore-graph-wrap">
      <svg class="lore-graph" viewBox="0 0 ${re} ${F}" role="img" aria-label="设定关系网">
        ${Wr}${qr}
      </svg>
    </div>
    <p class="bsx-note">点击节点可回到对应条目；外部节点表示目标不是当前分类库里的条目。</p>`}function jt(){return`<div class="bsx-tabs" role="tablist" aria-label="设定视图">
    <button class="bsx-tab" type="button" role="tab" aria-selected="false" data-lore-view="entries">条目</button>
    <button class="bsx-tab active" type="button" role="tab" aria-selected="true" data-lore-view="graph">关系网</button>
  </div>`}function Fr(){if(t.view==="graph")return Or();let x=`<div class="bsx-tabs" role="tablist" aria-label="设定视图">
    <button class="bsx-tab active" type="button" role="tab" aria-selected="true" data-lore-view="entries">条目</button>
    <button class="bsx-tab" type="button" role="tab" aria-selected="false" data-lore-view="graph">关系网</button>
  </div>`;if(!t.worlds.length)return`${x}${P("还没有世界书","先在「世界书」里新建一个世界，再回来添加物品、势力、国家等设定。")}`;if(t.draft)return x+Rt(t.draft);let M=r()||t.worlds[0];return`${x}
    <div class="bsx-detail-head">
      <div><h3>设定库</h3><span class="sub">当前世界：${s(M)} · 物品 / 势力 / 国家 / 地点 / 历史 / 规则 / 种族 / 职业 / 关系</span></div>
      <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="lore-new">新建设定</button></div>
    </div>
    <p class="bsx-note">选择左侧条目编辑；新建会写进当前世界的世界书，和世界书条目共用数据。</p>`}return{rowsHtml:c,detailHtml:Fr,relationRowsHtml:ie,customFieldRowHtml:g,readCustomFields:q,renderKindFields:D}}var Ze=C;function rr(e){return Yt(e)}var m={worlds:[],books:new Map,profiles:new Map,kind:"",search:"",selection:null,draft:null,draftIsNew:!1,view:"entries",loading:!1},Xr=Xt({lore:m,currentWorld:O,entriesOf:kt,allEntries:nr,visibleEntries:$t,entryKey:aa,kindLabel:rr,esc:Ze}),{rowsHtml:ar,detailHtml:Zr,relationRowsHtml:Zt,customFieldRowHtml:ea,readCustomFields:ta,renderKindFields:ra}=Xr;function vt(e){return JSON.parse(JSON.stringify(e||{}))}function aa(e,t){return`${e}\0${t}`}function na(e,t){return{uid:e,key:[],keysecondary:[],comment:"新设定",content:"",constant:!1,disable:!1,selective:!0,selectiveLogic:0,addMemo:!1,order:100,position:0,depth:4,role:0,probability:100,useProbability:!0,excludeRecursion:!1,preventRecursion:!1,delayUntilRecursion:0,matchPersonaDescription:!1,matchCharacterDescription:!1,matchCharacterPersonality:!1,matchCharacterDepthPrompt:!1,matchScenario:!1,matchCreatorNotes:!1,ignoreBudget:!1,sticky:0,cooldown:0,delay:0,outletName:"",extensions:{},kind:t||"item",summary:"",tags:[],custom_fields:[],relations:[]}}function et(e){return Array.isArray(e)?e.map(String).map(t=>t.trim()).filter(Boolean):String(e??"").split(/[,，、\n]/).map(t=>t.trim()).filter(Boolean)}function kt(e){let t=m.books.get(e)||{};return Object.entries(t).map(([r,a])=>({key:r,entry:a}))}function nr(){let e=[];for(let t of m.worlds)for(let r of kt(t))e.push({world:t,...r});return e}function $t(){let e=O(),t=m.search.trim().toLowerCase();return nr().filter(r=>e&&r.world!==e||m.kind&&(r.entry.kind||"")!==m.kind?!1:t?[r.entry.comment,r.entry.summary,r.entry.content,...r.entry.tags||[],...(r.entry.custom_fields||[]).flatMap(n=>[n.key,n.value,n.note||""]),...r.entry.key||[],rr(r.entry.kind)].join(" ").toLowerCase().includes(t):!0)}function wt(e){let t=-1;for(let{key:r,entry:a}of kt(e)){let n=Number(a.uid??r);Number.isFinite(n)&&n>t&&(t=n)}return t+1}async function oa(e){m.loading=!0,e.innerHTML=k`<div class="bsx-loading">读取世界设定…</div>`;try{let t=await E("api/worlds");m.worlds=(Array.isArray(t)?t:[]).map(i=>i.name).filter(Boolean);let r=O(),a=r?m.worlds.filter(i=>i===r):m.worlds,n=await Promise.all(a.map(async i=>{let o=await E(`api/worlds/${encodeURIComponent(i)}`),{entries:l,...s}=o||{};return[i,l||{},s]}));if(m.books=new Map(n.map(([i,o])=>[i,o])),m.profiles=new Map(n.map(([i,,o])=>[i,o])),m.selection){let i=m.books.get(m.selection.world);!i||!(m.selection.key in i)?(m.selection=null,m.draft=null,m.draftIsNew=!1):m.draft=vt(i[m.selection.key])}m.loading=!1,ue(e)}catch(t){m.loading=!1,e.innerHTML=k`<div class="bsx-detail">${String(t instanceof Error?t.message:t)}</div>`,b("世界设定读取失败",!0)}}function ue(e){let t=ar(),r=Re.map(n=>`
    <button class="lore-kind-chip${m.kind===n.key?" active":""}" type="button" data-lore-kind="${Ze(n.key)}">${Ze(n.label)}</button>`).join(""),a=$t().length;e.innerHTML=H(ne({kicker:"Under World · Lore",title:"设定",count:`${a} 条`,rows:`<div class="lore-list-tools">
        <input type="search" data-role="lore-search" value="${Ze(m.search)}" placeholder="搜索名称、正文、标签" aria-label="搜索设定">
        <div class="lore-kinds" role="group" aria-label="设定分类">${r}</div>
      </div>
      <div data-role="lore-rows">${t}</div>`,detail:Zr()}))}function ia(e){let t=e.querySelector('[data-role="lore-rows"]');t&&(t.innerHTML=H(ar()));let r=e.querySelector(".bsx-count");r&&(r.textContent=`${$t().length} 条`)}function er(e,t,r){let n=m.books.get(t)?.[r];n&&(m.selection={world:t,key:r},m.draft=vt(n),m.draftIsNew=!1,m.view="entries",ue(e))}function sa(e){let t=O()||m.selection?.world||m.worlds[0];if(!t||!m.worlds.includes(t)){b("请先在顶部选择世界",!0);return}m.books.has(t)||m.books.set(t,{});let r=wt(t),a=String(r),n=m.kind||"item";m.selection={world:t,key:a},m.draft=na(r,n),m.draftIsNew=!0,m.view="entries",ue(e),e.querySelector('input[name="lore-comment"]')?.focus()}async function la(e,t){if(!m.draft||!m.selection)return;let r=new FormData(t),a=m.draft;a.comment=String(r.get("lore-comment")??"").trim()||"未命名设定",a.kind=String(r.get("lore-kind")??a.kind??"other"),a.summary=String(r.get("lore-summary")??"").trim(),a.tags=et(r.get("lore-tags")),a.key=et(r.get("lore-keys")),a.content=String(r.get("lore-content")??""),a.custom_fields=ta(t).filter(d=>d.value||d.note).map((d,g)=>({...d,key:d.key||`补充字段${g+1}`,note:d.note||""}));let n=d=>t.querySelector(`[data-lore-field="${d}"]`)?.checked===!0;a.constant=n("constant"),a.disable=n("disable"),a.relations=(a.relations||[]).map(d=>({target:String(d.target||"").trim(),label:String(d.label||"").trim()||"关联",note:String(d.note||"").trim()})).filter(d=>d.target);let i=m.selection.world,o=m.selection.key,l={...m.books.get(i)||{}},s=Number(a.uid??o);a.uid=Number.isFinite(s)?s:wt(i),o in l||(a.uid in l||String(a.uid)!==o)&&(a.uid=wt(i));let c=o in l?o:String(a.uid);l[c]=a;try{let d=m.profiles.get(i)||{};await K(`api/worlds/${encodeURIComponent(i)}`,{...d,entries:l}),m.books.set(i,l),m.selection={world:i,key:c},m.draft=vt(a),m.draftIsNew=!1,window.dispatchEvent(new CustomEvent("admin-lore-changed",{detail:{world:i}})),ue(e),b("设定已保存")}catch(d){b(`保存设定失败：${d instanceof Error?d.message:String(d)}`,!0)}}async function ca(e){if(!m.selection||m.draftIsNew)return;let{world:t,key:r}=m.selection,a=m.draft?.comment||r;if(!await G(`删除设定「${a}」？世界书里的这条内容会一起删除。`,{title:"删除设定",confirmLabel:"删除"}))return;let n={...m.books.get(t)||{}};delete n[r];for(let i of Object.keys(n)){let o=n[i];if(!o.relations?.length)continue;let l=o.relations.filter(s=>s.target!==r);l.length!==o.relations.length&&(n[i]={...o,relations:l})}try{let i=m.profiles.get(t)||{};await K(`api/worlds/${encodeURIComponent(t)}`,{...i,entries:n}),m.books.set(t,n),m.selection=null,m.draft=null,m.draftIsNew=!1,ue(e),b("设定已删除")}catch(i){b(`删除设定失败：${i instanceof Error?i.message:String(i)}`,!0)}}function tr(e,t){if(!m.draft)return;let r=t.closest("[data-rel-index]");if(r){let n=Number(r.dataset.relIndex),i=t.dataset.relField;Number.isInteger(n)&&i&&m.draft.relations?.[n]&&(m.draft.relations[n][i]=t.value);return}let a=t.dataset.loreField;if(a){if(a==="constant"||a==="disable"){let n=t;a==="constant"&&(m.draft.constant=n.checked),a==="disable"&&(m.draft.disable=n.checked);return}a==="tags"?m.draft.tags=et(t.value):a==="key"?m.draft.key=et(t.value):a==="kind"?m.draft.kind=t.value:a==="comment"?m.draft.comment=t.value:a==="summary"?m.draft.summary=t.value:a==="content"&&(m.draft.content=t.value)}}async function or(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",t=>{let r=t.target,a=r.closest("[data-lore-kind]");if(a&&e.contains(a)){m.kind=a.dataset.loreKind||"",ue(e);return}let n=r.closest("[data-lore-view]");if(n&&e.contains(n)){m.view=n.dataset.loreView==="graph"?"graph":"entries",ue(e);return}let i=r.closest("[data-lore-world]");if(i&&e.contains(i)){er(e,i.dataset.loreWorld||"",i.dataset.loreKey||"");return}let o=r.closest("[data-graph-world]");if(o&&e.contains(o)){er(e,o.dataset.graphWorld||"",o.dataset.graphKey||"");return}let l=r.closest("[data-act]")?.dataset.act;if(l==="lore-new"){sa(e);return}if(l==="lore-delete"){ca(e);return}if(l==="lore-rel-add"&&m.draft){m.draft.relations=[...m.draft.relations||[],{target:"",label:"关联",note:""}];let d=e.querySelector('[data-role="lore-relations"]');d&&(d.innerHTML=H(Zt(m.draft)));return}if(l==="lore-cf-add"&&m.draft){let d=e.querySelector('[data-role="lore-extra-fields"]');d&&(d.querySelector(".bsx-custom-empty")?.remove(),d.insertAdjacentHTML("beforeend",ea()),d.querySelector("[data-cf-row]:last-child [data-cf-key]")?.focus());return}let s=r.closest("[data-cf-row]");if(s&&!s.hasAttribute("data-base-field")&&r.closest("[data-act]")?.getAttribute("data-act")==="lore-cf-remove"){s.remove();return}let c=r.closest("[data-lore-rel-remove]")?.dataset.loreRelRemove;if(c!==void 0&&m.draft){m.draft.relations=(m.draft.relations||[]).filter((g,v)=>v!==Number(c));let d=e.querySelector('[data-role="lore-relations"]');d&&(d.innerHTML=H(Zt(m.draft)))}}),e.addEventListener("input",t=>{let r=t.target;if(r instanceof HTMLInputElement||r instanceof HTMLTextAreaElement||r instanceof HTMLSelectElement){if(r.dataset.role==="lore-search"){m.search=r.value,ia(e);return}tr(e,r)}}),e.addEventListener("change",t=>{let r=t.target;(r instanceof HTMLInputElement||r instanceof HTMLTextAreaElement||r instanceof HTMLSelectElement)&&(tr(e,r),r.matches('[data-lore-field="kind"]')&&(m.draft&&(m.draft.kind=r.value),ra(e,r.value)))}),e.addEventListener("submit",t=>{let r=t.target;r.dataset.form==="lore"&&(t.preventDefault(),la(e,r))})),await oa(e)}var L=C,w={chats:[],selected:null,data:null,error:""};function at(e){return`${e.kind}:${e.group_id||e.character_id||e.owner||""}:${e.chat_id||e.chat}`}function ir(e){return e?{kind:e.kind||"",owner:e.group_id||e.character_id||e.owner||"",chat:e.chat_id||e.chat||"",title:e.title||e.chat_id||e.chat||""}:null}function nt(e,t=""){return e?e.kind==="group"?`api/groups/${encodeURIComponent(e.owner)}/chats/${encodeURIComponent(e.chat)}/state${t}`:`api/chats/${encodeURIComponent(e.owner)}/${encodeURIComponent(e.chat)}/state${t}`:""}function St(e){let t=String(e.kind||"character"),r=String(e.group_id||e.character_id||e.owner||"");return Jt(t,r)}function da(){let e=w.chats.filter(t=>ce(St(t)));return e.length?ye(e,St,t=>{let r=t.group_id||t.character_id||"";return`
      <button class="bsx-row ${w.selected&&at(t)===at(w.selected)?"active":""}" type="button"
        data-scene-kind="${L(t.kind)}" data-scene-owner="${L(r)}" data-scene-chat="${L(t.chat_id)}"
        data-scene-title="${L(t.title||t.chat_id)}">
        <span class="bsx-avatar">${L(ee(t.owner_name||r))}</span>
        <span class="bsx-row-text"><b>${L(t.title||t.chat_id)}</b><small>${L(t.owner_name||r)}</small></span>
      </button>`}):O()?P(`${O()} 还没有会话场景`,"场景跟着会话走；切换「全部世界」能看到其它世界，或回舞台开一场。"):P("还没有可编辑的会话，先在舞台里聊一句")}function we(e,t,r,a,{type:n="text",textarea:i=!1}={}){let o=`belief-${t}-${Math.random().toString(36).slice(2,8)}`,l=i?`<textarea id="${o}" data-belief-key="${L(t)}" rows="2">${L(a||"")}</textarea>`:`<input id="${o}" data-belief-key="${L(t)}" type="${L(n)}" value="${L(a??"")}" autocomplete="off" />`;return`<div class="bsx-field"><label for="${o}">${L(r)}</label>${l}</div>`}function cr(e={}){return`
    <article class="bsx-card" data-belief>
      <header><b>角色认知</b><button class="bsx-btn danger" type="button" data-act="belief-del">移除</button></header>
      <div class="bsx-grid">
        ${we(e,"actor_id","持有者 id",e.actor_id)}
        ${we(e,"target_id","认知对象 id",e.target_id)}
        ${we(e,"attitude","态度",e.attitude,{textarea:!0})}
        ${we(e,"trust","信任 -100…100",e.trust??0,{type:"number"})}
      </div>
      ${we(e,"knows","认为对方知道（逗号分隔）",(e.knows||[]).join("，"))}
      ${we(e,"notes","备注",e.notes,{textarea:!0})}
    </article>`}function pa(e){let t=Array.isArray(e.causal)?e.causal:[],r=Array.isArray(e.offscreen)?e.offscreen:[],a=Array.isArray(e.plans)?e.plans:[],n=s=>s.kind==="reaction"?`${s.from||"?"} → ${s.to||"?"}`:s.source==="director"||s.kind==="director"?"导演调度":"玩家 → 在场",i=t.length?t.slice().reverse().map(s=>`<li><b>第 ${L(s.turn)} 拍</b> <span class="sub">${L(n(s))}</span> · 因：${L(s.cause||"—")} → 果：${L(s.effect||"未落地")} <span class="sub">${s.status==="open"?"待续":"已闭合"}</span></li>`).join(""):'<li class="bsx-note">还没有因果记录；下一拍生成后自动积累。</li>',o=r.length?r.slice().reverse().map(s=>`<li><b>${L(s.name||"?")}</b> · ${L(s.action||"—")}${s.intent?` → 打算：${L(s.intent)}`:""}</li>`).join(""):'<li class="bsx-note">导演还没有写角色暗线；打开导演后，没开口的角色也会推进自己的事。</li>',l=a.length?a.map(s=>`<li><b>${L(s.name||"?")}</b> · 目标：${L(s.goal||"—")} · 这一步：${L(s.current_step||"—")}${s.blocker?` · 卡点：${L(s.blocker)}`:""} <span class="sub">${L(s.status||"active")} · 第 ${L(s.updated_turn)} 拍</span></li>`).join(""):'<li class="bsx-note">还没有角色计划；导演写出暗线后会自动沉淀。</li>';return`<div class="bsx-card" style="margin-bottom:10px">
    <header><b>因果链 · 暗线 · 计划</b><span class="sub">只读 · 存在聊天 header</span></header>
    <div class="bsx-grid">
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">最近因果</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${i}</ul></div>
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">角色暗线</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${o}</ul></div>
      <div style="grid-column:1/-1"><div class="bsx-detail-head"><h3 style="font-size:14px">角色当前计划</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${l}</ul></div>
    </div>
  </div>`}function ua(e){let t=Array.isArray(e.relationship_log)?e.relationship_log:[],r=o=>o==="manual"?"手动保存":o==="auto_scene"?"场景推断":o==="memory_extract"?"记忆抽取":o||"未知来源",a=o=>o==="formed"?"新形成":o==="shift"?"变化":o==="removed"?"移除":o||"变化",n=o=>{if(!o)return"";let l=new Date(o);return Number.isNaN(l.getTime())?"":l.toLocaleString("zh-CN",{month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit"})};return`<div class="bsx-card" style="margin-bottom:10px">
    <header><b>最近关系变化</b><span class="sub">只读 · 最多保留最近 80 条</span></header>
    <ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px" data-role="scene-relationship-log">${t.length?t.slice().reverse().slice(0,12).map(o=>{let l=Number(o.trust_delta||0),s=l>0?`+${l}`:`${l}`,c=Number(o.before_trust??0)!==Number(o.after_trust??0);return`<li><b>${L(o.actor_id||"?")} → ${L(o.target_id||"?")}</b>
          <span class="sub">${L(a(o.kind))} · ${L(r(o.source))}${o.at_ms?` · ${L(n(o.at_ms))}`:""}</span><br />
          ${L(o.summary||"关系发生变化")}${c?` <span class="sub">信任 ${L(o.before_trust??0)} → ${L(o.after_trust??0)}（${L(s)}）</span>`:""}</li>`}).join(""):'<li class="bsx-note">还没有关系变化。保存角色认知、自动推断场景或从记忆抽取关系后，会在这里按时间留下记录。</li>'}</ul>
  </div>`}function ma(){if(!w.selected)return P("从左侧选择一个会话");if(w.error)return`<div class="bsx-error">${L(w.error)}</div>`;if(!w.data)return'<div class="bsx-loading">读取本场状态…</div>';let e=w.data.scene||{},t=Number.isFinite(Number(e.day))&&e.day!==null&&e.day!==""?e.day:"",r=w.data.beliefs||[];return`
    <div class="bsx-detail-head">
      <div><h3>${L(w.selected.title||w.selected.chat)}</h3><span class="sub">${L(w.selected.kind==="group"?"群聊":"单聊")} · ${L(w.selected.owner)} / ${L(w.selected.chat)} · 只在生成本场时注入</span></div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="scene-refresh">重新读取</button>
        <button class="bsx-btn" type="button" data-act="scene-extract">从最近对话推断</button>
        <button class="bsx-btn primary" type="button" data-act="scene-save">保存本场状态</button>
      </div>
    </div>
    <div class="bsx-note">场景状态和角色认知存在聊天 header 里，会跟着分支、导出和恢复一起走。角色认知只注入对应角色自己的提示词。</div>
    ${pa(w.data)}
    ${ua(w.data)}
    <div class="bsx-card" style="margin-bottom:10px">
      <header><b>场景图</b><button class="bsx-btn" type="button" data-act="scene-image">${e.image_url?"重新生成":"按本场状态生成"}</button></header>
      ${e.image_url?`<img src="${L(pe(e.image_url))}" alt="本场场景图" style="width:100%;border-radius:8px;display:block" />`:'<p class="bsx-note" style="margin:0">还没有场景图。生成时会读取地点、在场、最近事件和补充，不需要再写提示词。</p>'}
    </div>
    <form class="bsx-form" data-scene-form autocomplete="off">
      <div class="bsx-grid">
        ${y("地点","scene-location",e.location||"",{placeholder:"北境旅店 · 二楼"})}
        ${y("在场角色 id（逗号分隔）","scene-present",(e.present||[]).join("，"))}
      </div>
      ${y("最近发生（一行一条）","scene-events",(e.recent_events||[]).join(`
`),{textarea:!0,rows:4})}
      ${y("补充","scene-notes",e.notes||"",{textarea:!0,rows:3})}
      <div class="bsx-detail-head" style="margin:4px 0 0">
        <div><h3 style="font-size:15px">角色认知</h3><span class="sub">每个角色只看得到自己的那一份</span></div>
        <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="belief-add">新增认知</button></div>
      </div>
      <div class="bsx-cards" data-beliefs>${r.length?r.map(cr).join(""):'<div class="bsx-empty">还没有角色认知</div>'}</div>
    </form>`}function Ae(e){e.innerHTML=k`${H(ne({kicker:"World · Scene",title:"会话场景",count:`${w.chats.length} 个会话`,rows:da(),detail:ma()}))}`}async function dr(e){e.innerHTML=k`<div class="bsx-loading">读取会话…</div>`,await Dt();let t=await E("api/chats/recent?limit=100");w.chats=(Array.isArray(t)?t:[]).filter(r=>r.kind==="character"||r.kind==="group").filter(r=>ce(St(r))),w.selected&&(w.selected=ir(w.chats.find(r=>at(r)===at(w.selected)))),!w.selected&&w.chats.length&&(w.selected=ir(w.chats[0])),w.data=null,w.error="",Ae(e),w.selected&&await rt(e,w.selected)}async function rt(e,t){w.error="",w.data=null,Ae(e);try{w.data=await E(nt(t))}catch(r){w.error=$(r)}Ae(e)}function tt(e,t){let r=e.querySelector(`[name="${t}"]`);return r instanceof HTMLInputElement||r instanceof HTMLTextAreaElement||r instanceof HTMLSelectElement?r.value.trim():""}function sr(e){return String(e||"").split(/[,，、\n]+/).map(t=>t.trim()).filter(Boolean)}function ba(e){return String(e||"").split(/\n+/).map(t=>t.trim()).filter(Boolean)}async function lr(e){let t=e.querySelector("[data-scene-form]");if(!t||!w.selected)return!1;let r=[...t.querySelectorAll("[data-belief]")].map(n=>{let i=l=>{let s=n.querySelector(`[data-belief-key="${l}"]`);return s instanceof HTMLInputElement||s instanceof HTMLTextAreaElement?s.value:""},o=Number(i("trust"));return{actor_id:String(i("actor_id")).trim(),target_id:String(i("target_id")).trim(),attitude:String(i("attitude")).trim(),trust:Number.isFinite(o)?o:0,knows:sr(i("knows")),notes:String(i("notes")).trim()}}).filter(n=>n.actor_id&&n.target_id),a={scene:{location:tt(t,"scene-location"),present:sr(tt(t,"scene-present")),recent_events:ba(tt(t,"scene-events")),notes:tt(t,"scene-notes"),image_url:w.data?.scene?.image_url??null},beliefs:r};try{return w.data=await ae("PUT",nt(w.selected),a),w.error="",Ae(e),b("本场状态已保存"),!0}catch(n){return b($(n),!0),!1}}function pr(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target,a=r.closest("[data-scene-kind]");if(a){let i=a.dataset.sceneKind||"",o=a.dataset.sceneOwner||"",l=a.dataset.sceneChat||"",s=a.dataset.sceneTitle||l;w.selected={kind:i,owner:o,chat:l,title:s},await rt(e,w.selected);return}let n=r.closest("[data-act]")?.dataset.act;if(n==="scene-refresh"){w.selected&&await rt(e,w.selected);return}if(n==="belief-add"){let i=e.querySelector("[data-beliefs]");if(!i)return;i.querySelector(".bsx-empty")&&(i.innerHTML=""),i.insertAdjacentHTML("beforeend",cr());return}if(n==="belief-del"){r.closest("[data-belief]")?.remove();return}if(n==="scene-extract"){if(!w.selected)return;let i=r.closest("[data-act]");i&&(i.disabled=!0);try{w.data=await ae("POST",nt(w.selected,"/extract"),{limit:20}),w.error="",Ae(e),b("已推断，确认后点保存")}catch(o){b($(o),!0)}finally{i?.isConnected&&(i.disabled=!1)}return}if(n==="scene-image"){if(!w.selected)return;let i=r.closest("[data-act]");i&&(i.disabled=!0);try{if(!await lr(e))return;b("正在按本场状态生成场景图…");let o=await ae("POST",nt(w.selected,"/image"),{});b(o.url?"场景图已生成并写回本场状态":"场景图已生成"),await rt(e,w.selected)}catch(o){b(`生成场景图失败：${$(o)}`,!0)}finally{i?.isConnected&&(i.disabled=!1)}return}n==="scene-save"&&await lr(e)}))}var ve={agentContext:"dimworld:agent-context",agentDraftsChanged:"dimworld:agent-drafts-changed",agentRoleChanged:"dimworld:agent-role-changed",characterAvatarChanged:"dimworld:character-avatar-changed",characterAssetsChanged:"dimworld:character-assets-changed",chatLoaded:"dimworld:chat-loaded",closeCreator:"dimworld:close-creator",composerModeChanged:"dimworld:composer-mode-changed",creatorClosed:"dimworld:creator-closed",creatorOpened:"dimworld:creator-opened",expressionStyleChanged:"dimworld:expression-style-changed",groupSession:"dimworld:group-session",openAgent:"dimworld:open-agent",openCreator:"dimworld:open-creator",sceneChanged:"dimworld:scene-changed",sceneChatsChanged:"dimworld:scene-chats-changed",switchScene:"dimworld:switch-scene",themechange:"dimworld:themechange",toggleBrowser:"dimworld:toggle-browser",usageRefresh:"dimworld:usage-refresh",worldInfoActivated:"dimworld:world-info-activated"};function ur(e,t){return e?t.characterId?String(e.character_id||"")===t.characterId:t.worldId?e.type==="world"&&String(e.world_id||"")===t.worldId:t.groupId?e.type==="group"&&String(e.group_id||"")===t.groupId:!1:!1}function Et(e,t){let r=new URLSearchParams;r.set("scope_type",e.type);for(let a of["character_id","chat_id","group_id","world_id"]){let n=e[a];typeof n=="string"&&n&&r.set(a,n)}return t&&r.set("status",t),r.toString()}function mr(e){return{active:"有效",superseded:"已被取代",archived:"已归档"}[e||""]||e||"有效"}function Tt(e){if(!e)return"";let t=new Date(Number(e));if(Number.isNaN(t.getTime()))return"";let r=a=>String(a).padStart(2,"0");return`${t.getFullYear()}-${r(t.getMonth()+1)}-${r(t.getDate())}T${r(t.getHours())}:${r(t.getMinutes())}`}function Mt(e){let t=String(e||"").trim();if(!t)return null;let r=Date.parse(t);return Number.isFinite(r)?r:null}function Lt(e,t){let r=e.scope,a=` ${e.count??0}`;if(r.type==="character")return`个人${a}`;if(r.type==="group")return`群共享${a}`;if(r.type==="world")return`世界共享${a}`;if(r.type==="chat")return`会话${t&&e.label?` · ${e.label}`:""}${a}`;if(r.type==="group_member"){let n=String(e.label||"群像"),i=n.indexOf("@");return`${i>=0?n.slice(i+1).trim():n}${a}`}return`${e.label||r.type}${a}`}function br(e){return{relationship:"#b85c5c",task:"#b08948",item:"#5c8b6a",event:"#6b6f9e",state:"#7b6a9e",entity:"#8a7a66",character:"#3d3a34"}[e]||"#7d776d"}var ot=C;function gr(e){let t=e.nodes||[];if(t.length<=1)return'<div class="bsx-note">这个作用域还没有足够的记忆画图。</div>';let r=760,a=420,n=r/2,i=a/2,o=t.filter(u=>u.kind!=="character"&&u.kind!=="entity"),l=t.filter(u=>u.kind==="entity"),s=new Map;o.forEach((u,S)=>{let V=Math.PI*2*S/Math.max(1,o.length)-Math.PI/2;s.set(u.id,{x:n+Math.cos(V)*135,y:i+Math.sin(V)*135})});let c=new Map;l.forEach((u,S)=>{let V=Math.PI*2*S/Math.max(1,l.length)-Math.PI/2+.18;c.set(u.id,{x:n+Math.cos(V)*235,y:i+Math.sin(V)*235})});let d=u=>u==="root"?{x:n,y:i}:s.get(u)||c.get(u)||{x:n,y:i},g=(e.edges||[]).map(u=>{let S=d(u.source),V=d(u.target),q=u.kind==="subject";return`<g><line x1="${S.x}" y1="${S.y}" x2="${V.x}" y2="${V.y}" stroke="${q?"rgba(61,58,52,.22)":"rgba(61,58,52,.42)"}" stroke-width="${q?1:1.6}"><title>${ot(u.label)}</title></line></g>`}).join(""),v=t.map(u=>{let S=d(u.id),V=u.id==="root",q=V?34:u.kind==="entity"?20:23,D=br(u.kind),ie=ot(u.label.length>12?`${u.label.slice(0,12)}…`:u.label);return`<g class="bsx-graph-node"${u.record_id?` data-mem-graph-record="${ot(u.record_id)}"`:""} transform="translate(${S.x} ${S.y})" style="cursor:${u.record_id?"pointer":"default"}">
      <circle r="${q}" fill="${D}" opacity="${V?.95:.82}" stroke="rgba(255,255,255,.7)" stroke-width="2"><title>${ot(u.detail||u.label)}</title></circle>
      <text y="${q+15}" text-anchor="middle" font-size="${V?13:11}" fill="#3d3a34">${ie}</text>
    </g>`}).join("");return`<div class="bsx-note" style="display:flex;justify-content:space-between;gap:10px;align-items:center"><span>${["relationship","task","item","event","state","fact"].map(u=>`${{relationship:"关系",task:"任务",item:"物品",event:"事件",state:"状态",fact:"事实"}[u]} ${e.counts[u]||0}`).join(" · ")}</span><span class="dim">点节点跳到对应记忆</span></div>
    <div style="overflow:auto;border:1px solid var(--line);border-radius:14px;background:rgba(255,255,255,.35);margin-bottom:12px">
      <svg viewBox="0 0 ${r} ${a}" style="width:100%;min-width:560px;display:block">${g}${v}</svg>
    </div>`}var le=C,ke={scopes:null,groupIds:null},fr=new Map;function ga(e){let t=fr.get(e);return t||(t={scopeKey:"",status:"",records:[],record:null,isNew:!1,graph:null,showGraph:!1,loadedFor:""},fr.set(e,t)),t}function fa(e){return e.characterId?`character:${e.characterId}`:e.worldId?`world:${e.worldId}`:`group:${e.groupId||""}`}async function xr(e=!1){if(ke.scopes&&!e)return;let[t,r]=await Promise.all([E("api/memory/overview?all=true"),E("api/groups").catch(()=>null)]);ke.scopes=t.scopes||[],ke.groupIds=r?new Set(r.map(a=>a.id)):null}function me(e){let t={character:0,chat:1,group_member:2,group:0,world:0};return(ke.scopes||[]).filter(r=>!(!ur(r.scope,e)||r.scope.type==="group_member"&&ke.groupIds&&r.scope.group_id&&!ke.groupIds.has(String(r.scope.group_id)))).sort((r,a)=>(t[r.scope.type]??9)-(t[a.scope.type]??9))}function yr(e,t){return t.find(r=>JSON.stringify(r.scope)===e.scopeKey)||null}function xa(e,t,r){let a=["fact","event","relationship","promise","preference","secret","world_state","summary"],n=[["active","有效"],["superseded","已被取代"],["archived","已归档"]],i=(e.audit||[]).slice(-6).reverse();return`
    <form class="bsx-form" data-form="memory" autocomplete="off" style="margin-top:12px;padding-top:12px;border-top:1px dashed var(--line)">
      <div class="bsx-detail-head">
        <div><h3>${le(t?"新增记忆":"编辑记忆")}</h3><span class="sub">${le(e.id||"尚未保存")}</span></div>
        <div class="bsx-actions">
          ${t?"":`<button class="bsx-btn" type="button" data-act="mem-archive">${e.status==="archived"?"恢复":"归档"}</button>`}
          ${t?"":'<button class="bsx-btn danger" type="button" data-act="mem-purge">隐私删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-grid">
        <div class="bsx-field"><label for="bsx-memory-kind">类型</label><select id="bsx-memory-kind" name="kind">${a.map(o=>`<option value="${o}" ${e.kind===o?"selected":""}>${o}</option>`).join("")}</select></div>
        <div class="bsx-field"><label for="bsx-memory-status">状态</label><select id="bsx-memory-status" name="status">${n.map(([o,l])=>`<option value="${o}" ${(e.status||"active")===o?"selected":""}>${l}</option>`).join("")}</select></div>
        ${y("主体","subject",e.subject||"")}
        ${y("重要度 0-100","importance",e.importance??50,{type:"number"})}
        ${y("可信度 0-1","confidence",e.confidence??.8,{type:"number"})}
        ${y("生效开始","valid_from_ms",Tt(e.valid_from_ms),{type:"datetime-local"})}
        ${y("生效结束","valid_to_ms",Tt(e.valid_to_ms),{type:"datetime-local"})}
        <div class="bsx-field"><label for="bsx-memory-visibility">可见性</label><select id="bsx-memory-visibility" name="visibility">${[["shared","shared · 作用域内公开"],["private","private · 指定角色"],["faction","faction · 指定阵营/角色"],["character_only","character_only · 仅所属角色"]].map(([o,l])=>`<option value="${o}" ${(e.visibility||"shared")===o?"selected":""}>${l}</option>`).join("")}</select></div>
        ${y("可见角色/阵营（逗号分隔）","visible_to",(e.visible_to||[]).join(", "),{placeholder:"lyra, night-watch"})}
      </div>
      ${y("正文","text",e.text||"",{textarea:!0,rows:5})}
      ${y("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      ${y("覆盖的旧记忆 id（逗号分隔）","supersedes",(e.supersedes||[]).join(", "))}
      ${y("来源 source（JSON，可修正）","source",JSON.stringify(e.source||{},null,2),{textarea:!0,rows:4})}
      <p class="bsx-note">所属作用域 ${le(r?`${r.type}${r.group_id?` · 群 ${r.group_id}`:""}`:"—")}。有效期留空表示永久有效；归档记录保留审计但不再召回。</p>
      <p class="bsx-note">现实时钟 created_at ${le(Je(e.created_at_ms))} · updated_at ${le(Je(e.updated_at_ms))}。</p>
      ${i.length?`<div class="bsx-note"><b>最近审计</b>${i.map(o=>`<div>${le(o.action)} · ${le(o.actor||"system")} · ${le(Je(o.at_ms))}${o.note?` · ${le(o.note)}`:""}</div>`).join("")}</div>`:""}
    </form>`}function hr(e,t){if(e.scopeKey&&t.some(a=>JSON.stringify(a.scope)===e.scopeKey))return;let r=t.find(a=>Number(a.count||0)>0)||t[0];e.scopeKey=r?JSON.stringify(r.scope):"",e.record=null,e.isNew=!1,e.graph=null,e.showGraph=!1}function be(e,t,r,a){if(!a.length){e.innerHTML=H(P(t.characterId?"这个角色还没有记忆作用域":t.worldId?"这本世界书还没有世界记忆作用域":"这个群像还没有群记忆","先在舞台里聊几句，长期记忆会按作用域沉淀在这里。"));return}let n=yr(r,a),i=n?.scope||null,o=a.length===1,l=o?k``:k`
    <div class="bsx-chips" role="tablist" aria-label="记忆作用域">
      ${a.map(h=>k`
        <button class="bsx-chip ${JSON.stringify(h.scope)===r.scopeKey?"active":""}" type="button" role="tab" aria-selected="${JSON.stringify(h.scope)===r.scopeKey?"true":"false"}" data-mem-scope="${JSON.stringify(h.scope)}">${Lt(h,o)}</button>`)}
    </div>`,s=r.records||[],c=[["","全部状态"],["active","有效"],["superseded","已被取代"],["archived","已归档"]],d=s.length?k`${s.map(h=>k`
      <button class="bsx-card ${r.record?.id===h.id?"active":""}" type="button" data-mem-record="${h.id}" style="text-align:left;width:100%;cursor:pointer">
        <header><b>${h.kind||"fact"}</b><span>${String(h.importance??0)} 重要度 · ${mr(h.status)}</span></header>
        <p>${h.text||""}</p>
        <div class="meta">${(h.tags||[]).map(u=>k`<span class="bsx-tag">${u}</span>`)}${h.audit?.length?k`<span class="bsx-tag">审计 ${h.audit.length}</span>`:""}</div>
      </button>`)}`:H(P("这个作用域还没有记忆","聊过几句后，长期记忆会沉淀在这里，可检查、编辑或删除。")),g=r.record?H(xa(r.record,r.isNew,i)):k`<p class="bsx-note">选择一条记忆进行编辑，或新增一条。</p>`,v=t.characterId?`记忆${t.title?` · ${t.title}`:""}`:t.worldId?`世界记忆${t.title?` · ${t.title}`:""}`:`群记忆${t.title?` · ${t.title}`:""}`;e.innerHTML=k`
    <div class="bsx-detail-head">
      <div><h3>${v}</h3><span class="sub">${n?`${o?n.label||n.scope.type:Lt(n,!1).replace(/\s\d+$/,"")}`:"记忆"} · 按作用域隔离 · 有有效期 · 归档不物理删除</span></div>
      <div class="bsx-actions">
        <select class="bsx-select" data-mem-status aria-label="按状态筛选">${c.map(([h,u])=>k`<option value="${h}" ${r.status===h?"selected":""}>${u}</option>`)}</select>
        <button class="bsx-btn" type="button" data-act="mem-graph">${r.showGraph?"收起图谱":"看图谱"}</button>
        <button class="bsx-btn primary" type="button" data-act="mem-new">新增记忆</button>
      </div>
    </div>
    ${l}
    ${r.showGraph&&r.graph?H(gr(r.graph)):""}
    <div class="bsx-cards">${d}</div>
    ${g}`}async function Ne(e,t,r){await xr(!0);let a=me(t);hr(r,a),await wr(r,a),be(e,t,r,a)}async function wr(e,t){let r=yr(e,t);if(!r){e.records=[],e.loadedFor="";return}let a=await E(`api/memory?${Et(r.scope,e.status)}`);e.records=a.records||[],e.loadedFor=`${e.scopeKey}|${e.status}`}function ya(e,t,r){if(e.dataset.memBound)return;e.dataset.memBound="1";let a=()=>{try{return r.scopeKey?JSON.parse(r.scopeKey):null}catch{return null}};e.addEventListener("click",async n=>{let i=n.target,o=i.closest("[data-mem-scope]");if(o&&e.contains(o)){try{r.scopeKey=o.dataset.memScope||"",r.record=null,r.isNew=!1,r.graph=null,r.showGraph=!1,r.loadedFor="",await Ne(e,t,r)}catch(d){b($(d),!0)}return}let l=i.closest("[data-mem-record]");if(l&&e.contains(l)){r.record=r.records.find(d=>d.id===l.dataset.memRecord)||null,r.isNew=!1,be(e,t,r,me(t));return}let s=i.closest("[data-mem-graph-record]");if(s&&e.contains(s)){r.record=r.records.find(d=>d.id===s.dataset.memGraphRecord)||null,r.isNew=!1,r.record&&be(e,t,r,me(t));return}let c=i.closest("[data-act]")?.dataset.act;if(c==="mem-graph"){if(r.showGraph){r.showGraph=!1,be(e,t,r,me(t));return}let d=a();if(!d)return;try{r.graph=await E(`api/memory/graph?${Et(d,r.status)}`),r.showGraph=!0,be(e,t,r,me(t))}catch(g){b(`读取记忆图谱失败：${$(g)}`,!0)}}if(c==="mem-new"){let d=a();if(!d)return;r.record={id:"",scope:d,kind:"fact",text:"",importance:50,confidence:.8,visibility:"shared",visible_to:[],tags:[]},r.isNew=!0,be(e,t,r,me(t))}if(c==="mem-archive"&&r.record?.id){let d=r.record.status!=="archived";try{let g=await U("api/memory/archive",{scope:a(),id:r.record.id,archived:d,reason:d?"后台手动归档":"后台手动恢复"});r.record=g.record||g,await Ne(e,t,r),b(d?"记忆已归档，不再参与召回":"记忆已恢复")}catch(g){b($(g),!0)}}if(c==="mem-purge"&&r.record?.id){if(!await G("隐私删除会物理移除这条记忆，并清掉同作用域覆盖链里的 id，不能撤销。继续？",{title:"隐私删除",confirmLabel:"永久删除"}))return;try{await U("api/memory/purge",{scope:a(),id:r.record.id,reason:"后台隐私删除"}),r.record=null,await Ne(e,t,r),b("记忆已隐私删除")}catch(d){b($(d),!0)}}}),e.addEventListener("change",async n=>{let i=n.target;if(i.matches("[data-mem-status]")){r.status=String(i.value||""),r.record=null,r.graph=null,r.showGraph=!1,r.loadedFor="";try{await Ne(e,t,r)}catch(o){b($(o),!0)}}}),e.addEventListener("submit",async n=>{let i=n.target;if(i.dataset.form!=="memory")return;n.preventDefault();let o=new FormData(i),l;try{let u=JSON.parse(String(o.get("source")||"{}"));if(!u||typeof u!="object"||Array.isArray(u)){b("来源 source 必须是 JSON 对象",!0);return}l=u}catch(u){b(`来源 source 不是合法 JSON：${$(u)}`,!0);return}let s=Number(o.get("confidence")??.8),c=Number(o.get("importance")??50),d=Mt(o.get("valid_from_ms")),g=Mt(o.get("valid_to_ms"));if(d!==null&&g!==null&&g<=d){b("生效结束必须晚于生效开始",!0);return}let v=a(),h={...r.record,id:r.record?.id||"",scope:v||void 0,kind:String(o.get("kind")||"fact"),status:String(o.get("status")||"active"),subject:String(o.get("subject")||"").trim()||null,text:String(o.get("text")||"").trim(),importance:Math.max(0,Math.min(100,Number.isFinite(c)?c:50)),confidence:Math.max(0,Math.min(1,Number.isFinite(s)?s:.8)),visibility:String(o.get("visibility")||"shared"),visible_to:String(o.get("visible_to")||"").split(",").map(u=>u.trim()).filter(Boolean),tags:String(o.get("tags")||"").split(",").map(u=>u.trim()).filter(Boolean),supersedes:String(o.get("supersedes")||"").split(",").map(u=>u.trim()).filter(Boolean),valid_from_ms:d,valid_to_ms:g,source:l};try{let u=h.id?await K(`api/memory/${encodeURIComponent(h.id)}`,h):await U("api/memory",h);r.record=u.record||u,r.isNew=!1,await Ne(e,t,r),b("记忆已保存")}catch(u){b($(u),!0)}})}async function $e(e,t){let r=ga(fa(t));e.innerHTML=k`<div class="bsx-loading">读取记忆…</div>`;try{await xr();let a=me(t);hr(r,a),r.scopeKey&&r.loadedFor!==`${r.scopeKey}|${r.status}`&&await wr(r,a),be(e,t,r,a)}catch(a){e.innerHTML=H(Ve(a))}ya(e,t,r)}var vr=[{key:"portrait",label:"主立绘",hint:"全身立绘；新上传的一张会成为舞台右栏角色卡的当前展示图。"},{key:"turnaround",label:"三视图",hint:"正面 / 侧面 / 背面设定图；新上传的一张可在舞台右栏展开查看。"},{key:"expression",label:"表情差分",hint:"表情变化参考，可以上传多张。"},{key:"other",label:"其他参考",hint:"服装、道具、配色等补充参考图。"}],ge=null;function kr(e){let t=pe(e.url);return`${t}${t.includes("?")?"&":"?"}v=${e.updated_at_ms||Date.now()}`}function ha(e){return!Number.isFinite(e)||e<=0?"":e<1024?`${e} B`:e<1024*1024?`${(e/1024).toFixed(0)} KB`:`${(e/1024/1024).toFixed(1)} MB`}function wa(e){return k`
    <div class="bsx-asset-card" data-asset-id="${e.id}">
      <button class="bsx-asset-preview" type="button" data-asset-open="${e.id}" title="点击放大查看">
        <img src="${kr(e)}" alt="${e.label||e.kind}">
      </button>
      <div class="bsx-asset-meta">
        <b>${e.label||e.kind}</b>
        <small>${ha(e.bytes)}</small>
      </div>
      <div class="bsx-asset-actions">
        <button class="bsx-btn danger" type="button" data-asset-delete="${e.id}">删除</button>
      </div>
    </div>`}function Ie(e,t){if(t.loading){e.innerHTML=k`<div class="bsx-loading">读取立绘资产…</div>`;return}let r=vr.map(a=>{let n=t.assets.filter(o=>o.kind===a.key),i=t.uploading===a.key;return k`
      <section class="bsx-asset-section" data-asset-kind="${a.key}">
        <div class="bsx-detail-head">
          <div>
            <h3>${a.label}</h3>
            <span class="sub">${a.hint}${n.length?` · 已有 ${n.length} 张`:""}</span>
          </div>
          <div class="bsx-actions">
            <button class="bsx-btn primary" type="button" data-asset-upload="${a.key}"${i?" disabled":""}>${i?"上传中…":"上传图片"}</button>
          </div>
        </div>
        <div class="bsx-asset-grid">
          ${n.length?n.map(o=>wa(o)):k`<div class="bsx-asset-empty">还没有${a.label}。点右上角上传 PNG/JPG/WebP，浏览器会转成 PNG 保存。</div>`}
        </div>
        <input type="file" accept="image/png,image/jpeg,image/webp" data-asset-input="${a.key}" hidden>
      </section>`});e.innerHTML=k`
    <p class="bsx-note" style="margin-bottom:12px">立绘资产独立于角色主头像保存，不会改角色卡文件；上传后在舞台右栏角色卡优先展示主立绘，三视图和表情差分可在后台随时查看。</p>
    ${r}`}async function $r(e,t){t.loading=!0,Ie(e,t);try{let r=await E(`api/characters/${encodeURIComponent(t.characterId)}/assets`);t.assets=Array.isArray(r.assets)?r.assets:[],t.loading=!1,Ie(e,t)}catch(r){t.loading=!1,e.innerHTML=k`<div class="bsx-detail">${String(r instanceof Error?r.message:r)}</div>`,b("立绘资产读取失败",!0)}}async function va(e,t,r,a){if(t.characterId){t.uploading=r,Ie(e,t);try{b("正在处理立绘…");let n=await Xe(a,2048),i=a.name.replace(/\.[^.]+$/,"").trim()||vr.find(s=>s.key===r)?.label||"",o=new URLSearchParams({kind:r,label:i}),l=await fetch(X(`api/characters/${encodeURIComponent(t.characterId)}/assets?${o.toString()}`),Z({method:"POST",headers:{"content-type":"image/png"},body:n}));if(!l.ok){let s=await l.json().catch(()=>({}));throw new Error(s.error||`上传失败（${l.status}）`)}t.uploading="",await $r(e,t),window.dispatchEvent(new CustomEvent(ve.characterAssetsChanged,{detail:{id:t.characterId}})),b("立绘已上传")}catch(n){t.uploading="",Ie(e,t),b(`立绘上传失败：${n instanceof Error?n.message:String(n)}`,!0)}}}async function ka(e,t,r){let n=t.assets.find(i=>i.id===r)?.label||"这张立绘";if(await G(`删除「${n}」？`,{title:"删除立绘",confirmLabel:"删除"}))try{let i=await fetch(X(`api/characters/${encodeURIComponent(t.characterId)}/assets/${encodeURIComponent(r)}`),Z({method:"DELETE"}));if(!i.ok){let o=await i.json().catch(()=>({}));throw new Error(o.error||`删除失败（${i.status}）`)}t.assets=t.assets.filter(o=>o.id!==r),Ie(e,t),window.dispatchEvent(new CustomEvent(ve.characterAssetsChanged,{detail:{id:t.characterId}})),b("立绘已删除")}catch(i){b(`删除立绘失败：${i instanceof Error?i.message:String(i)}`,!0)}}function $a(e,t){e.querySelector(".bsx-asset-lightbox")?.remove();let r=document.createElement("div");r.className="bsx-asset-lightbox",r.innerHTML=k`
    <button class="bsx-asset-lightbox-close" type="button" aria-label="关闭预览">×</button>
    <img src="${kr(t)}" alt="${t.label||t.kind}">
    <span>${t.label||t.kind}</span>`,r.addEventListener("click",a=>{let n=a.target;(n.closest(".bsx-asset-lightbox-close")||n===r)&&r.remove()}),e.append(r)}async function Sr(e,t){let r={characterId:t.characterId,assets:[],loading:!0,uploading:""};ge=r,e.dataset.assetsBound||(e.dataset.assetsBound="1",e.addEventListener("click",a=>{let n=a.target,i=n.closest("[data-asset-upload]");if(i&&e.contains(i)){e.querySelector(`[data-asset-input="${i.dataset.assetUpload||""}"]`)?.click();return}let o=n.closest("[data-asset-delete]");if(o&&e.contains(o)&&ge){ka(e,ge,o.dataset.assetDelete||"");return}let l=n.closest("[data-asset-open]");if(l&&e.contains(l)&&ge){let s=ge.assets.find(c=>c.id===l.dataset.assetOpen);s&&$a(e,s)}}),e.addEventListener("change",a=>{let n=a.target;if(!(n instanceof HTMLInputElement))return;let i=n.dataset.assetInput;if(!i)return;let o=n.files?.[0];n.value="",o&&ge&&va(e,ge,i,o)})),await $r(e,r)}var te=C;function Er(e){let{getActorRecord:t,modelCatalog:r}=e;function a(c){if(!c)return`跟随全局${r().current?` · ${r().current}`:""}`;let d=r().models.find(g=>g.id===c);return d?.display_name&&d.display_name!==c?`${d.display_name}（${c}）`:c}function n(c){let d=r().models,g=r().current,v=[],h=(S,V,q)=>{let D=S===c,ie=`${V} ${q} ${S}`.toLowerCase();return`<button type="button" class="bsx-model-option${D?" active":""}" role="option" aria-selected="${D?"true":"false"}" data-char-model-option="${te(S)}" data-model-search="${te(ie)}">
      <span class="bsx-model-option-text"><b>${te(V)}</b>${q?`<small>${te(q)}</small>`:""}</span>
      <span class="bsx-model-check" aria-hidden="true">✓</span>
    </button>`};v.push(h("","跟随全局",g?`使用全局演员模型 · ${g}`:"使用全局演员模型"));let u=new Set(["",c]);for(let S of d){let V=String(S?.id||"").trim();if(!V||u.has(V))continue;u.add(V);let q=S.display_name&&S.display_name!==V?String(S.display_name):V,D=Number(S.context_length||S.context_window||S.max_input_tokens||0),ie=!Number.isFinite(D)||D<=0?"":D>=1e6?`${(D/1e6).toFixed(D%1e6===0?0:1)}M`:`${Math.round(D/1e3)}K`;v.push(h(V,q,`${V}${ie?` · ${ie}`:""}`))}return c&&!d.some(S=>S.id===c)&&v.push(h(c,c,"当前配置")),`<div class="bsx-model-picker" data-role="char-model-picker">
    <input type="hidden" name="actor_model" value="${te(c)}" data-role="char-model-value">
    <button type="button" class="bsx-model-trigger" data-act="char-model-toggle" aria-haspopup="listbox" aria-expanded="false">
      <span data-role="char-model-label">${te(a(c))}</span>
      <span class="bsx-model-caret" aria-hidden="true">⌄</span>
    </button>
    <div class="bsx-model-pop" hidden data-role="char-model-pop">
      <input type="search" class="bsx-model-search" placeholder="搜索模型…" aria-label="搜索模型" autocomplete="off" data-role="char-model-search">
      <div class="bsx-model-list" role="listbox" aria-label="角色模型">${v.join("")}</div>
    </div>
  </div>`}function i(c={key:"",value:"",note:""}){return`<div class="bsx-custom-row" data-char-cf-row>
    <input type="text" data-char-cf-key value="${te(c.key)}" placeholder="字段名，例如 惯用武器 / 口头禅" aria-label="角色自定义字段名" autocomplete="off" />
    <input type="text" data-char-cf-value value="${te(c.value)}" placeholder="内容" aria-label="角色自定义字段内容" autocomplete="off" />
    <input type="text" data-char-cf-note value="${te(c.note)}" placeholder="备注（可选）" aria-label="角色自定义字段备注" autocomplete="off" />
    <button class="bsx-btn danger" type="button" data-act="char-cf-remove">删除</button>
  </div>`}function o(c){let d=c.profile?.custom_fields;return Array.isArray(d)?d.map(g=>({key:String(g.key??"").trim(),value:String(g.value??"").trim(),note:String(g.note??"").trim()})).filter(g=>g.key||g.value||g.note):[]}function l(c){return Array.from(c.querySelectorAll("[data-char-cf-row]")).map(d=>({key:(d.querySelector("[data-char-cf-key]")?.value??"").trim(),value:(d.querySelector("[data-char-cf-value]")?.value??"").trim(),note:(d.querySelector("[data-char-cf-note]")?.value??"").trim()})).filter(d=>d.key||d.value||d.note)}function s(c){let d=!c.id,g=c.profile||{},v=o(c),h=c.id?String(t(c.id)?.model||"").trim():"",u=c.has_avatar&&c.id?`<img src="${te(Ce(c.id))}" alt="">`:te(ee(c.name));return`
    <form class="bsx-form" data-form="character" autocomplete="off">
      <div class="bsx-detail-head">
        <div><h3>${te(d?"新角色":c.name||"未命名")}</h3><span class="sub">${te(d?"保存后写入角色库":`ID · ${c.id}`)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="char-new">新建</button>
          ${d?"":'<button class="bsx-btn danger" type="button" data-act="char-delete">删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-avatar-editor">
        <span class="bsx-avatar" data-role="char-avatar-preview">${u}</span>
        <div class="bsx-avatar-copy">
          <b>角色主头像</b>
          <small>${d?"先保存角色，再上传头像。":"支持 PNG/JPEG/WebP，浏览器会转成 1024 以内的 PNG；上传后聊天使用主头像，清空后回到默认头像。"}</small>
          <div class="bsx-avatar-actions">
            <button class="bsx-btn" type="button" data-act="char-avatar-pick" ${d?"disabled":""}>选择图片</button>
            <button class="bsx-btn danger" type="button" data-act="char-avatar-clear" ${c.has_custom_avatar&&!d?"":"hidden"}>恢复默认</button>
          </div>
        </div>
        <input type="file" data-role="char-avatar-input" accept="image/png,image/jpeg,image/webp" hidden>
      </div>
      <div class="bsx-grid">
        ${y("名称","name",c.name)}
        ${y("标签（逗号分隔）","tags",(c.tags||[]).join(", "))}
      </div>
      <div class="bsx-field"><label for="bsx-character-voice">朗读音色</label><select id="bsx-character-voice" name="voice">${Qt(c.voice||"")}</select></div>
      <div class="bsx-field"><label>角色模型</label>${n(h)}</div>
      ${y("描述","description",c.description,{textarea:!0,rows:4})}
      ${y("人格","personality",c.personality,{textarea:!0,rows:3})}
      ${y("场景","scenario",c.scenario,{textarea:!0,rows:3})}
      ${y("开场白","first_mes",c.first_mes,{textarea:!0,rows:3})}
      <section class="bsx-world-profile" data-role="character-profile" aria-label="角色基础资料">
        <div><h4>角色基础资料</h4><p class="sub">结构化记录身份、外貌、价值观、目标、恐惧和秘密，方便筛选、设定互检与后续配置编辑；留空不写。</p></div>
        <div class="bsx-grid">
          ${y("性别 / 称谓","profile-gender",g.gender||"",{placeholder:"例如：女 / 无"})}
          ${y("年龄","profile-age",g.age||"",{placeholder:"例如：27 / 三百余岁"})}
          ${y("种族","profile-species",g.species||"",{placeholder:"例如：人类 / 灵体"})}
          ${y("职业 / 身份","profile-occupation",g.occupation||"",{placeholder:"例如：丹房执事"})}
        </div>
        ${y("外貌特征","profile-appearance",g.appearance||"",{textarea:!0,rows:2})}
        <div class="bsx-grid">
          ${y("价值观 / 底线","profile-values",g.values||"",{textarea:!0,rows:2})}
          ${y("目标 / 动机","profile-goals",g.goals||"",{textarea:!0,rows:2})}
        </div>
        <div class="bsx-grid">
          ${y("恐惧 / 软肋","profile-fears",g.fears||"",{textarea:!0,rows:2})}
          ${y("秘密（仅配置用）","profile-secrets",g.secrets||"",{textarea:!0,rows:2})}
        </div>
        <div class="bsx-field">
          <label>自定义字段</label>
          <div class="bsx-custom-rows" data-role="character-custom-rows">${v.length?v.map(i).join(""):'<p class="bsx-custom-empty">还没有自定义字段。可按题材添加“惯用武器”“口头禅”等专属信息。</p>'}</div>
          <div><button class="bsx-btn" type="button" data-act="char-cf-add">+ 添加自定义字段</button></div>
        </div>
      </section>
      <details class="bsx-more">
        <summary>进阶设定：提示词与开场变体</summary>
        <div class="bsx-more-body">
          ${y("系统提示","system_prompt",c.system_prompt,{textarea:!0,rows:3})}
          ${y("后置指令","post_history_instructions",c.post_history_instructions,{textarea:!0,rows:3})}
          ${y("备选开场（每行一条）","alternate_greetings_text",(c.alternate_greetings||[]).join(`
`),{textarea:!0,rows:3})}
          ${y("群专用开场（每行一条）","group_only_greetings_text",(c.group_only_greetings||[]).join(`
`),{textarea:!0,rows:3})}
          ${y("对话示例","mes_example",c.mes_example,{textarea:!0,rows:4})}
          ${y("补充说明","creator_notes",c.creator_notes,{textarea:!0,rows:3})}
        </div>
      </details>
      <details class="bsx-more">
        <summary>开发者配置：世界书条目 / 正则脚本 / 深度提示（谨慎修改）</summary>
        <div class="bsx-more-body">
          <p class="bsx-note">这些是角色卡里的结构化配置，不是聊天记录等运行数据：内嵌世界书会并入该角色可用世界书，正则脚本在生成与编辑时改写文本，深度提示按深度插入提示词。普通创作不用填；修改前建议先备份角色卡。</p>
          <div class="bsx-grid">
            ${y("创作者","creator",c.creator)}
            ${y("版本","character_version",c.character_version)}
          </div>
          ${y("内嵌世界书 JSON（对象，entries 条目数组）","character_book_json",c.character_book?JSON.stringify(c.character_book,null,2):"",{textarea:!0,rows:4})}
          ${y("正则脚本 JSON 数组（find / replace / placement / enabled / promptOnly / minDepth / maxDepth / runOnEdit）","regex_scripts_json",JSON.stringify(c.regex_scripts||[],null,2),{textarea:!0,rows:4})}
          ${y("深度提示 JSON（depth / role / prompt）","depth_prompt_json",c.depth_prompt?JSON.stringify(c.depth_prompt,null,2):"",{textarea:!0,rows:3})}
        </div>
      </details>
    </form>`}return{characterModelLabel:a,characterModelPickerHtml:n,characterCustomRowHtml:i,characterCustomFields:o,characterCustomFieldsFromPanel:l,characterForm:s}}var Oe=C,f={list:[],card:null,selected:"",view:"detail"},Fe={},lt={},it={models:[],current:""};async function Sa(){if(!Object.keys(Fe).length)try{let e=await E("api/actors");for(let t of e)lt[t.id]=t,t.world_id&&(Fe[t.id]=t.world_id)}catch(e){console.warn("可选数据读取失败，角色暂不显示所属世界",e)}}async function Ea(){if(!it.models.length)try{let e=await E("api/models");it.models=Array.isArray(e.models)?e.models:[],it.current=String(e.current||"")}catch(e){console.warn("模型目录读取失败，角色模型暂只显示跟随全局",e)}}var Ta=Er({getActorRecord:e=>lt[e],modelCatalog:()=>it}),{characterModelLabel:Ma,characterCustomRowHtml:La,characterCustomFieldsFromPanel:_a,characterForm:Ha}=Ta;function st(e){let r=(f.list||[]).filter(s=>ce(Fe[s.id])),a=r.length?ye(r,s=>Fe[s.id]||"",s=>`
      <button class="bsx-row ${s.id===f.selected?"active":""}" type="button" data-char="${Oe(s.id)}">
        <span class="bsx-avatar" data-role="char-row-avatar">${s.has_avatar?`<img src="${Oe(Ce(s.id))}" alt="">`:Oe(ee(s.name))}</span>
        <span class="bsx-row-text"><b>${Oe(s.name||s.id)}</b><small>${Oe(Array.from(new Set([...(s.tags||[]).slice(0,2)])).join(" · ")||s.id)}</small></span>
      </button>`):O()?P(`${O()} 还没有角色`,"这个世界的角色要在演员里绑定 world_id；切换「全部世界」能看到其它世界的角色，或直接新建一张卡。"):P("还没有角色","去设定师「成团」生成第一组，或从角色卡导入；新建后会在左侧出现。"),n=!!f.card?.id,i=n&&f.view==="memory"?"memory":n&&f.view==="assets"?"assets":"detail",o=n?`<div class="bsx-tabs" role="tablist" aria-label="角色详情">
        <button class="bsx-tab ${i==="detail"?"active":""}" type="button" role="tab" aria-selected="${i==="detail"?"true":"false"}" data-char-view="detail">角色设定</button>
        <button class="bsx-tab ${i==="assets"?"active":""}" type="button" role="tab" aria-selected="${i==="assets"?"true":"false"}" data-char-view="assets">立绘</button>
        <button class="bsx-tab ${i==="memory"?"active":""}" type="button" role="tab" aria-selected="${i==="memory"?"true":"false"}" data-char-view="memory">记忆</button>
      </div>`:"",l=f.card?i==="memory"?`${o}<div class="bsx-mem-host" data-role="char-memory"></div>`:i==="assets"?`${o}<div class="bsx-assets-host" data-role="char-assets"></div>`:`${o}${Ha(f.card)}`:'<div class="bsx-detail-head"><div><h3>角色</h3><span class="sub">角色卡是跨世界素材，出场到哪个世界由演员的世界决定</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="char-new">新建角色</button></div></div>';if(e.innerHTML=H(ne({kicker:"Under World",title:"角色",count:O()?`${r.length} 张 · ${O()}`:`${r.length} 张 · ${new Set(r.map(s=>Fe[s.id]).filter(Boolean)).size} 个世界`,rows:a,detail:l})),i==="memory"&&f.card?.id){let s=e.querySelector('[data-role="char-memory"]');s&&$e(s,{characterId:f.card.id,title:f.card.name||f.card.id})}if(i==="assets"&&f.card?.id){let s=e.querySelector('[data-role="char-assets"]');s&&Sr(s,{characterId:f.card.id,characterName:f.card.name||f.card.id})}}function Tr(e,t,r,a=r){let n=ee(f.card?.name||t),i=r?k`<img src="${Ce(t)}" alt="">`:k`${n}`,o=e.querySelector('[data-role="char-avatar-preview"]');o&&(o.innerHTML=i);for(let s of e.querySelectorAll("[data-char]")){if(s.dataset.char!==t)continue;let c=s.querySelector('[data-role="char-row-avatar"]');c&&(c.innerHTML=i)}let l=e.querySelector('[data-act="char-avatar-clear"]');l&&(l.hidden=!a)}async function ct(e){if(e.innerHTML=H(Qe("读取角色库…")),Ea(),await Sa(),f.list=await E("api/characters"),f.card&&!f.list.some(t=>t.id===f.card.id)&&(f.card=null),!f.card&&f.list.length&&(f.selected=f.list[0].id,f.card=await E(`api/characters/${encodeURIComponent(f.selected)}`)),f.card?.id){let t=f.list.find(r=>r.id===f.card.id);f.card.has_avatar=!!t?.has_avatar,f.card.has_custom_avatar=!!t?.has_custom_avatar}st(e)}function Mr(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target,a=r.closest("[data-char-model-option]");if(a){let c=a.closest("[data-role='char-model-picker']");if(c){let d=a.dataset.charModelOption||"",g=c.querySelector("[data-role='char-model-value']"),v=c.querySelector("[data-role='char-model-label']"),h=c.querySelector("[data-role='char-model-pop']"),u=c.querySelector("[data-act='char-model-toggle']");g&&(g.value=d),v&&(v.textContent=Ma(d));for(let S of c.querySelectorAll("[data-char-model-option]")){let V=(S.dataset.charModelOption||"")===d;S.classList.toggle("active",V),S.setAttribute("aria-selected",V?"true":"false")}h&&(h.hidden=!0),u&&u.setAttribute("aria-expanded","false")}return}let n=r.closest("[data-act='char-model-toggle']");if(n){let c=n.closest("[data-role='char-model-picker']"),d=c?.querySelector("[data-role='char-model-pop']");if(c&&d){let g=d.hidden;if(d.hidden=!g,n.setAttribute("aria-expanded",g?"true":"false"),g){let v=d.querySelector("[data-role='char-model-search']");if(v){v.value="";for(let h of d.querySelectorAll("[data-char-model-option]"))h.hidden=!1;v.focus()}}}return}let i=r.closest("[data-char-view]");if(i&&e.contains(i)){let c=i.dataset.charView;f.view=c==="memory"?"memory":c==="assets"?"assets":"detail",st(e);return}let o=r.closest("[data-char]");if(o&&e.contains(o)){try{f.selected=o.dataset.char||"",f.card=await E(`api/characters/${encodeURIComponent(f.selected)}`),f.card.has_avatar=!!f.list?.find(c=>c.id===f.selected)?.has_avatar,f.card.has_custom_avatar=!!f.list?.find(c=>c.id===f.selected)?.has_custom_avatar,st(e)}catch(c){b($(c),!0)}return}let l=r.closest("[data-act]")?.dataset.act;if(l==="char-avatar-pick"){e.querySelector('[data-role="char-avatar-input"]')?.click();return}if(l==="char-avatar-clear"&&f.card?.id){if(!await G("恢复角色卡自带头像？当前上传的头像会被删除。",{title:"恢复默认头像",confirmLabel:"恢复"}))return;try{await ae("DELETE",`api/characters/${encodeURIComponent(f.card.id)}/avatar`),f.list=await E("api/characters");let c=f.list.find(d=>d.id===f.card.id);f.card.has_avatar=!!c?.has_avatar,f.card.has_custom_avatar=!1,Tr(e,f.card.id,f.card.has_avatar,!1),b("已恢复默认头像"),window.dispatchEvent(new CustomEvent(ve.characterAvatarChanged,{detail:{id:f.card.id}}))}catch(c){b($(c),!0)}return}if(l==="char-cf-add"&&f.card){let c=e.querySelector('[data-role="character-custom-rows"]');c&&(c.querySelector(".bsx-custom-empty")?.remove(),c.insertAdjacentHTML("beforeend",La()),c.querySelector("[data-char-cf-row]:last-child [data-char-cf-key]")?.focus());return}let s=r.closest("[data-char-cf-row]");if(s&&l==="char-cf-remove"){s.remove();return}if(l==="char-new"&&(f.selected="",f.card={name:"新角色",tags:[],has_avatar:!1,has_custom_avatar:!1},st(e),e.querySelector('input[name="name"]')?.focus()),l==="char-delete"&&f.card?.id){if(!await G(`删除角色「${f.card.name||f.card.id}」？聊天记录会保留。`,{title:"删除角色",confirmLabel:"删除"}))return;try{await ae("DELETE",`api/characters/${encodeURIComponent(f.card.id)}`),f.card=null,f.selected="",await ct(e),b("角色已删除")}catch(c){b($(c),!0)}}}),e.addEventListener("input",t=>{let r=t.target.closest('[data-role="char-model-search"]');if(!r)return;let a=r.closest('[data-role="char-model-picker"]');if(!a)return;let n=r.value.trim().toLowerCase();for(let i of a.querySelectorAll("[data-char-model-option]"))i.hidden=!!n&&!String(i.dataset.modelSearch||"").includes(n)}),document.addEventListener("click",t=>{if(t.target instanceof Element&&!t.target.closest("[data-role='char-model-picker']")){for(let r of e.querySelectorAll('[data-role="char-model-pop"]'))r.hidden=!0;for(let r of e.querySelectorAll("[data-act='char-model-toggle']"))r.setAttribute("aria-expanded","false")}}),e.addEventListener("change",async t=>{let r=t.target.closest('[data-role="char-avatar-input"]');if(!r)return;let a=r.files?.[0];r.value="",a&&await Va(e,a)}),e.addEventListener("submit",async t=>{let r=t.target;if(r.dataset.form!=="character")return;t.preventDefault();let a=new FormData(r),n={...f.card};for(let l of["name","creator","character_version","description","personality","scenario","first_mes","mes_example","creator_notes","system_prompt","post_history_instructions"])a.has(l)&&(n[l]=String(a.get(l)??""));n.tags=String(a.get("tags")||"").split(",").map(l=>l.trim()).filter(Boolean),n.voice=String(a.get("voice")||"").trim()||null;let i=String(a.get("actor_model")||"").trim(),o={...n.profile};for(let l of["gender","age","species","occupation","appearance","values","goals","fears","secrets"])a.has(`profile-${l}`)&&(o[l]=String(a.get(`profile-${l}`)??"").trim());o.custom_fields=_a(r),n.profile=o;try{if(a.has("alternate_greetings_text")&&(n.alternate_greetings=yt(a.get("alternate_greetings_text"))),a.has("group_only_greetings_text")&&(n.group_only_greetings=yt(a.get("group_only_greetings_text"))),a.has("character_book_json")&&(n.character_book=Ye(a.get("character_book_json"),null),n.character_book!==null&&(typeof n.character_book!="object"||Array.isArray(n.character_book))))throw new Error("内嵌世界书必须是 JSON 对象（含 entries 数组）");if(a.has("regex_scripts_json")&&(n.regex_scripts=Ye(a.get("regex_scripts_json"),[]),!Array.isArray(n.regex_scripts)))throw new Error("正则脚本必须是 JSON 数组");if(a.has("depth_prompt_json")&&(n.depth_prompt=Ye(a.get("depth_prompt_json"),null),n.depth_prompt!==null&&(typeof n.depth_prompt!="object"||Array.isArray(n.depth_prompt))))throw new Error("深度提示必须是 JSON 对象");delete n.has_avatar;let l=typeof n.id=="string"?n.id:"",s=l?await K(`api/characters/${encodeURIComponent(l)}`,n):await U("api/characters",n);if(f.card=s,f.selected=s.id||"",s.id){let c=lt[s.id]||{};try{let d=await K(`api/actors/${encodeURIComponent(s.id)}`,{...c,id:s.id,kind:c.kind||"character",display_name:c.display_name||s.name||s.id,model:i||null});lt[s.id]=d}catch(d){b(`角色已保存，但角色模型保存失败：${$(d)}`,!0)}}await ct(e),b("角色已保存")}catch(l){b($(l),!0)}}))}async function Va(e,t){if(!f.card?.id){b("先保存角色，再上传头像",!0);return}try{b("正在处理头像…");let r=await Xe(t),a=await fetch(X(`api/characters/${encodeURIComponent(f.card.id)}/avatar`),Z({method:"PUT",headers:{"content-type":"image/png"},body:r}));if(!a.ok){let i=await a.json().catch(()=>({}));throw new Error(i.error||`上传失败（${a.status}）`)}f.card.has_avatar=!0,f.card.has_custom_avatar=!0;let n=f.list?.find(i=>i.id===f.card.id);n&&(n.has_avatar=!0),n&&(n.has_custom_avatar=!0),Tr(e,f.card.id,!0,!0),b("头像已更新"),window.dispatchEvent(new CustomEvent(ve.characterAvatarChanged,{detail:{id:f.card.id}}))}catch(r){b(`头像上传失败：${$(r)}`,!0)}}var z=C,p={list:[],name:"",book:null,view:"book",consistency:null,consistencyLoading:!1,consistencyError:"",consistencyScope:"world",consistencyProjectId:"",consistencyText:"",projects:[]};function Ca(e){let t=e.evidence||{};return typeof t.snippet=="string"&&t.snippet.trim()?`原文：${t.snippet}`:Array.isArray(t.entries)?`涉及条目：${t.entries.map(r=>String(r)).join("、")}`:Array.isArray(t.ids)?`涉及记忆：${t.ids.map(r=>String(r)).join("、")}`:e.code}function Lr(){if(p.consistencyLoading)return'<section class="bsx-note" data-role="world-consistency" aria-live="polite">正在核对触发词、条目正文、角色与记忆…</section>';if(p.consistencyError)return`<section class="bsx-note" data-role="world-consistency">检查失败：${z(p.consistencyError)}</section>`;let e=p.consistency;if(!e)return"";let t=e.checked||{},r=[];t.world_entries!=null&&r.push(`${String(t.world_entries)} 条世界书设定`),t.project_entries!=null&&r.push(`${String(t.project_entries)} 条草稿设定`),t.characters!=null&&r.push(`${String(t.characters)} 位角色`),t.project_characters!=null&&r.push(`${String(t.project_characters)} 位草稿角色`),t.memories!=null&&r.push(`${String(t.memories)} 条记忆`),t.text_chars!=null&&r.push(`待检正文 ${String(t.text_chars)} 字`);let a=o=>o==="error"?"错误":o==="warning"?"提醒":"提示",n=o=>o==="error"?"错":o==="warning"?"醒":"提",i=e.issues.length?e.issues.map(o=>`<div class="bsx-row" data-consistency-severity="${z(o.severity)}">
        <span class="bsx-avatar">${n(o.severity)}</span>
        <span class="bsx-row-text"><b>${a(o.severity)} · ${z(o.message)}</b><small>${z(Ca(o))}</small></span>
      </div>`).join(""):'<p class="sub">没有发现规则层面的冲突、重复或缺口。</p>';return`<section class="bsx-note" data-role="world-consistency" aria-label="一致性检查结果">
    <div><h4>一致性检查 · ${e.ok?"没有硬伤":"有错误项"}</h4><p class="sub">严重 ${e.counts.error} · 提醒 ${e.counts.warning} · 提示 ${e.counts.info}${r.length?` · 已检查 ${r.join("、")}`:""}</p></div>
    ${i}
  </section>`}function Ra(){let e=p.consistencyScope==="project",t=p.consistencyProjectId||e&&p.projects[0]?.id||"",r=p.projects.length?p.projects.map(a=>{let n=[a.adopted_world?`世界：${a.adopted_world}`:"",typeof a.chapter_count=="number"?`${a.chapter_count} 章`:""].filter(Boolean);return`<option value="${z(a.id)}" ${a.id===t?"selected":""}>${z(a.title||a.id)}${n.length?`（${z(n.join(" · "))}）`:""}</option>`}).join(""):'<option value="">暂无小说草稿</option>';return`<section class="bsx-world-profile" data-role="world-consistency-controls" aria-label="一致性检查范围">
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
        <select id="consistencyProject" data-role="consistency-project" ${p.projects.length?"":"disabled"}>${r}</select>
      </div>
    </div>
    <div class="bsx-field">
      <label for="consistencyText">待检正文（可选）</label>
      <textarea id="consistencyText" data-role="consistency-text" rows="3" placeholder="粘贴要检查的正文片段；小说草稿范围留空时使用草稿正文">${z(p.consistencyText)}</textarea>
    </div>
  </section>`}function dt(e){let t=e.querySelector('[data-role="world-consistency-host"]');t&&(t.innerHTML=H(Lr()));let r=e.querySelector('[data-role="consistency-project-field"]');r&&(r.hidden=p.consistencyScope!=="project");let a=e.querySelector('[data-act="world-consistency"]');a&&(a.disabled=p.consistencyLoading,a.textContent=p.consistencyLoading?"检查中…":"一致性检查")}function _r(e){return`<div class="bsx-custom-row" data-world-custom-row>
    <input type="text" data-custom-key value="${z(e.key)}" placeholder="字段名，例如 灵气等级" aria-label="自定义字段名" autocomplete="off" />
    <input type="text" data-custom-value value="${z(e.value)}" placeholder="内容，例如 炼气→筑基→金丹" aria-label="自定义字段内容" autocomplete="off" />
    <input type="text" data-custom-note value="${z(e.note)}" placeholder="备注（可选）" aria-label="自定义字段备注" autocomplete="off" />
    <button class="bsx-btn danger" type="button" data-act="world-custom-remove">删除</button>
  </div>`}function Hr(e){return e.length?e.map(_r).join(""):'<p class="bsx-custom-empty">还没有自定义字段。可添加“灵气等级”“科技水平”等本世界专属字段。</p>'}function ja(e){let t=e.custom_fields;return Array.isArray(t)?t.filter(r=>!!r&&typeof r=="object"&&!Array.isArray(r)).map(r=>({key:String(r.key??"").trim(),value:String(r.value??"").trim(),note:String(r.note??"").trim()})).filter(r=>r.key||r.value||r.note):[]}function Aa(e,t){let r=n=>e.querySelector(`[name="${n}"]`)?.value??"",a=Array.from(e.querySelectorAll("[data-world-custom-row]")).map(n=>({key:(n.querySelector("[data-custom-key]")?.value??"").trim(),value:(n.querySelector("[data-custom-value]")?.value??"").trim(),note:(n.querySelector("[data-custom-note]")?.value??"").trim()})).filter(n=>n.key||n.value||n.note);return{...t,genre:r("world-genre").trim(),summary:r("world-summary").trim(),era:r("world-era").trim(),tone:r("world-tone").trim(),tags:r("world-tags").split(/[,，、\n]/).map(n=>n.trim()).filter(Boolean),custom_fields:a}}function _t(e){let t=p.list||[];if(!t.length){e.innerHTML=H(`<div class="bsx bsx-solo">
      <section class="bsx-detail bsx-solo-empty">
        <div class="bsx-detail-head">
          <div><h3>世界书</h3><span class="sub">全局设定库：角色、群像和本场对话都会从这里取设定</span></div>
          <div class="bsx-actions">
            <button class="bsx-btn" type="button" data-act="world-import">导入 JSON</button>
            <button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button>
          </div>
        </div>
        <div class="bsx-empty"><b>还没有世界书</b><span>可去设定师「世界」生成草稿，采用后会自动建一本世界书；也可以直接新建后添加条目。</span></div>
      </section>
    </div>`);return}let r=t.map(o=>{let l=typeof o.genre=="string"?o.genre.trim():"";return`
      <button class="bsx-row ${o.name===p.name?"active":""}" type="button" data-world="${z(o.name)}">
        <span class="bsx-avatar">${z(ee(o.name))}</span>
        <span class="bsx-row-text"><b>${z(o.name)}</b><small>${z(String(o.entries??0))} 条设定${l?` · ${z(l)}`:""}</small></span>
      </button>`}).join(""),a=p.view==="memory"?"memory":"book",n=p.book?`<div class="bsx-tabs" role="tablist" aria-label="世界书详情">
        <button class="bsx-tab ${a==="book"?"active":""}" type="button" role="tab" aria-selected="${a==="book"?"true":"false"}" data-world-view="book">世界书</button>
        <button class="bsx-tab ${a==="memory"?"active":""}" type="button" role="tab" aria-selected="${a==="memory"?"true":"false"}" data-world-view="memory">世界记忆</button>
      </div>`:"",i=p.book?a==="memory"?`${n}<div class="bsx-mem-host" data-role="world-memory"></div>`:`${n}
      <div class="bsx-detail-head">
        <div><h3>${z(p.name)}</h3><span class="sub">世界资料 + 设定条目 · JSON 按 entries 对象写入</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="world-new">新建</button>
          <button class="bsx-btn" type="button" data-act="world-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="world-export">导出</button>
          <button class="bsx-btn" type="button" data-act="world-consistency" title="检查当前世界书、小说草稿或一段待检正文；有未保存改动请先保存">一致性检查</button>
          <button class="bsx-btn danger" type="button" data-act="world-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="world-save">保存</button>
        </div>
      </div>
      ${Ra()}
      <div data-role="world-consistency-host">${Lr()}</div>
      <section class="bsx-world-profile" data-role="world-profile" aria-label="世界资料">
        <div><h4>世界资料</h4><p class="sub">通用字段所有世界共用；题材不设限，特殊规则写进自定义字段，方便 Agent 按题材创造。</p></div>
        <div class="bsx-grid">
          ${y("题材 / 类型","world-genre",typeof p.book.genre=="string"?p.book.genre:"",{placeholder:"修仙、现代、末世或自创题材"})}
          ${y("时代与舞台","world-era",typeof p.book.era=="string"?p.book.era:"",{placeholder:"例如：灵气复苏三百年后"})}
          ${y("基调与氛围","world-tone",typeof p.book.tone=="string"?p.book.tone:"",{placeholder:"例如：克制、悬疑、冷幽默"})}
          ${y("标签（逗号分隔）","world-tags",Array.isArray(p.book.tags)?p.book.tags.join("、"):"",{placeholder:"东方玄幻, 宗门"})}
        </div>
        ${y("一句话简介","world-summary",typeof p.book.summary=="string"?p.book.summary:"",{textarea:!0,rows:2})}
        <div class="bsx-field">
          <label>自定义字段</label>
          <div class="bsx-custom-rows" data-role="world-custom-rows">${Hr(ja(p.book))}</div>
          <div><button class="bsx-btn" type="button" data-act="world-custom-add">+ 添加自定义字段</button></div>
        </div>
      </section>
      <p class="bsx-note">键名是条目 UID，值是世界书条目。可以直接改 JSON；保存前会校验对象结构。</p>
      <textarea class="bsx-json" id="bsx-world-json" name="world-json" aria-label="世界书 entries JSON" data-role="world-json" spellcheck="false">${z(JSON.stringify(p.book.entries||{},null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>世界书</h3><span class="sub">选择左侧世界书，或新建一本</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button></div></div>';if(e.innerHTML=H(ne({kicker:"World",title:"世界书",count:`${t.length} 本`,rows:r,detail:i})),a==="memory"&&p.book&&p.name){let o=e.querySelector('[data-role="world-memory"]');o&&$e(o,{worldId:p.name,title:p.name})}}async function Se(e){e.innerHTML=H(Qe("读取世界书…")),p.consistency=null,p.consistencyError="",p.consistencyLoading=!1,p.consistencyScope="world",p.consistencyProjectId="",p.consistencyText="",p.list=await E("api/worlds");try{let a=await E("api/creator/novel/projects");p.projects=Array.isArray(a?.projects)?a.projects:[]}catch{p.projects=[]}let t=O(),r=!!t&&p.list.some(a=>a.name===t);if(r&&p.name!==t&&(p.name=t,p.book=null),p.name&&!p.list.some(a=>a.name===p.name)&&(p.book=null),!p.book&&p.list.length){let a=r?t:p.list[0].name;p.name=a,p.book=await E(`api/worlds/${encodeURIComponent(p.name)}`)}_t(e)}function Vr(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target,a=r.closest("[data-world-view]");if(a&&e.contains(a)){p.view=a.dataset.worldView==="memory"?"memory":"book",_t(e);return}let n=r.closest("[data-world]");if(n&&e.contains(n)){try{p.name=n.dataset.world||"",p.consistency=null,p.consistencyError="",p.consistencyScope="world",p.consistencyProjectId="",p.consistencyText="",p.book=await E(`api/worlds/${encodeURIComponent(p.name)}`),_t(e)}catch(o){b($(o),!0)}return}let i=r.closest("[data-act]")?.dataset.act;if(i==="world-custom-add"&&p.book){let o=e.querySelector('[data-role="world-custom-rows"]');if(!o)return;o.querySelector(".bsx-custom-empty")?.remove(),o.insertAdjacentHTML("beforeend",_r({key:"",value:"",note:""}));return}if(i==="world-custom-remove"&&p.book){let o=r.closest("[data-world-custom-row]"),l=o?.parentElement;o?.remove(),l&&!l.querySelector("[data-world-custom-row]")&&(l.innerHTML=H(Hr([])));return}if(i==="world-consistency"&&p.name){let o=e.querySelector('[data-role="consistency-scope"]'),l=e.querySelector('[data-role="consistency-project"]'),s=e.querySelector('[data-role="consistency-text"]'),c=o?.value==="project"?"project":"world",d=c==="project"?(l?.value||p.consistencyProjectId).trim():"";if(c==="project"&&!d){p.consistency=null,p.consistencyError="请选择小说草稿",dt(e);return}p.consistencyScope=c,p.consistencyProjectId=d,p.consistencyText=s?.value??p.consistencyText,p.consistencyLoading=!0,p.consistencyError="",dt(e);let g=c==="project"?{project_id:d}:{world:p.name},v=p.consistencyText.trim();v&&(g.text=v);try{p.consistency=await U("api/creator/consistency/check",g)}catch(h){p.consistency=null,p.consistencyError=$(h)}finally{p.consistencyLoading=!1,dt(e)}return}if(i==="world-import")try{let o=await Ue();if(!o)return;let l=await Ke(o),s=l&&typeof l=="object"&&!Array.isArray(l)?l:null,c=!!s&&!!s.entries&&typeof s.entries=="object"&&!Array.isArray(s.entries),d=s?c?s.entries:s:null;if(!d||typeof d!="object"||Array.isArray(d))throw new Error("世界书 JSON 必须是 { entries: {...} } 或条目对象");let g={};if(s&&c)for(let u of["genre","summary","era","tone","tags","custom_fields"])s[u]!==void 0&&(g[u]=s[u]);let v=o.name.replace(/\.json$/i,""),h=String(s?.name||v||"导入世界书").trim();if(p.list?.some(u=>u.name===h)&&!await G(`世界书「${h}」已存在，覆盖？`,{title:"覆盖世界书",confirmLabel:"覆盖"}))return;await U(`api/worlds/${encodeURIComponent(h)}`,{...g,entries:d}),p.name=h,p.book={...g,entries:d},await Se(e),b(`世界书「${h}」已导入 ${Object.keys(d).length} 条`)}catch(o){b(`导入世界书失败：${$(o)}`,!0)}if(i==="world-export"&&p.name)try{await He(`api/worlds/${encodeURIComponent(p.name)}/export`,Ge(p.name,"world"))}catch(o){b(`导出世界书失败：${$(o)}`,!0)}if(i==="world-new"){let o=await Be({title:"新建世界书",message:"世界书名称（会作为文件名）",placeholder:"例如：主线世界",confirmLabel:"创建"});if(!o)return;try{let l=await U(`api/worlds/${encodeURIComponent(o.trim())}`,{entries:{}});p.name=l.name||o.trim(),p.book={entries:{}},await Se(e),b("世界书已创建")}catch(l){b($(l),!0)}}if(i==="world-save"&&p.name)try{let o=he(e,'[data-role="world-json"]')||"{}",l=JSON.parse(o);if(!l||typeof l!="object"||Array.isArray(l))throw new Error("entries 必须是对象");let c={...Aa(e,p.book||{}),entries:l};await K(`api/worlds/${encodeURIComponent(p.name)}`,c),p.book=c,await Se(e),b("世界书已保存")}catch(o){b($(o),!0)}if(i==="world-delete"&&p.name){if(!await G(`删除世界书「${p.name}」？`,{title:"删除世界书",confirmLabel:"删除"}))return;try{await ae("DELETE",`api/worlds/${encodeURIComponent(p.name)}`),p.name="",p.book=null,await Se(e),b("世界书已删除")}catch(o){b($(o),!0)}}}),e.addEventListener("change",t=>{let r=t.target;if(r.matches('[data-role="consistency-scope"]')){let a=r;p.consistencyScope=a.value==="project"?"project":"world",p.consistencyScope==="project"&&!p.consistencyProjectId&&p.projects.length&&(p.consistencyProjectId=p.projects[0].id);let n=e.querySelector('[data-role="consistency-project"]');n&&p.consistencyScope==="project"&&!n.value&&p.consistencyProjectId&&(n.value=p.consistencyProjectId),dt(e);return}r.matches('[data-role="consistency-project"]')&&(p.consistencyProjectId=r.value)}),e.addEventListener("input",t=>{let r=t.target;r.matches('[data-role="consistency-text"]')&&(p.consistencyText=r.value)}))}var oe=C,T={list:[],id:"",group:null,view:"detail"};function Cr(e={key:"",value:"",note:""}){return`<div class="bsx-custom-row" data-group-cf-row>
    <input type="text" data-group-cf-key value="${oe(e.key)}" placeholder="字段名，例如 天气规则 / 暗线" aria-label="场景自定义字段名" autocomplete="off" />
    <input type="text" data-group-cf-value value="${oe(e.value)}" placeholder="内容" aria-label="场景自定义字段内容" autocomplete="off" />
    <input type="text" data-group-cf-note value="${oe(e.note)}" placeholder="备注（可选）" aria-label="场景自定义字段备注" autocomplete="off" />
    <button class="bsx-btn danger" type="button" data-act="group-cf-remove">删除</button>
  </div>`}function Na(e){return Array.from(e.querySelectorAll("[data-group-cf-row]")).map(t=>({key:(t.querySelector("[data-group-cf-key]")?.value??"").trim(),value:(t.querySelector("[data-group-cf-value]")?.value??"").trim(),note:(t.querySelector("[data-group-cf-note]")?.value??"").trim()})).filter(t=>t.key||t.value||t.note)}function Ht(e){let r=(T.list||[]).filter(u=>ce(u.world_id||"")),a=r.length?ye(r,u=>u.world_id||"",u=>`
      <button class="bsx-row ${u.id===T.id?"active":""}" type="button" data-group="${oe(u.id)}">
        <span class="bsx-avatar">${oe(ee(u.name))}</span>
        <span class="bsx-row-text"><b>${oe(u.name||u.id)}</b><small>${oe(String((u.members||[]).length))} 位成员</small></span>
      </button>`):O()?P(`${O()} 还没有群像`,"群像要在这场世界里成团；切换「全部世界」可以看其它世界，或回舞台用设定师生成。"):P("还没有群像","群像会结合多个角色生成；请先确认角色库里已有角色。"),n=!!T.id,i=n&&T.view==="memory"?"memory":"detail",o=n?`<div class="bsx-tabs" role="tablist" aria-label="群像详情">
        <button class="bsx-tab ${i==="detail"?"active":""}" type="button" role="tab" aria-selected="${i==="detail"?"true":"false"}" data-group-view="detail">群像配置</button>
        <button class="bsx-tab ${i==="memory"?"active":""}" type="button" role="tab" aria-selected="${i==="memory"?"true":"false"}" data-group-view="memory">群记忆</button>
      </div>`:"",l=T.group||{},s=l.scene_profile||{},c=(s.custom_fields||[]).map(u=>({key:String(u.key??""),value:String(u.value??""),note:String(u.note??"")})).filter(u=>u.key||u.value||u.note),d=(u,S,V,q={})=>{let D={...q};return y(u,`group-${S}`,String(V??""),D).replace(`name="group-${S}"`,`name="group-${S}" data-group-field="${S}"`)},g=(u,S,V,q={})=>{let D={...q};return y(u,`scene-${S}`,String(V??""),D).replace(`name="scene-${S}"`,`name="scene-${S}" data-scene-field="${S}"`)},v=`
      <div class="bsx-detail-head">
        <div><h3>${oe(l.name||T.id)}</h3><span class="sub">群像 / 场景 · ${oe(T.id)}</span></div>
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
          ${d("名称","name",l.name)}
          ${d("所属世界","world_id",l.world_id||"",{placeholder:"留空表示独立群像"})}
          ${d("场景名","scene_name",l.scene_name||"",{placeholder:"例如：东廊灯影台"})}
        </div>
        ${d("场景提示文本（会进入提示词）","scenario",l.scenario||"",{textarea:!0,rows:3})}
        <div><h4>场景资料</h4><p class="sub">结构化记录地点、时间、氛围、目标与出入条件，方便筛选和后续配置编辑；不替代上方场景提示文本。</p></div>
        <div class="bsx-grid">
          ${g("地点","place",s.place||"",{placeholder:"例如：云海山门·东廊灯影台"})}
          ${g("时间","time",s.time||"",{placeholder:"例如：夜巡时分"})}
          ${g("氛围","mood",s.mood||"",{placeholder:"例如：潮湿、压抑"})}
        </div>
        ${g("本场目标","goal",s.goal||"",{textarea:!0,rows:2})}
        ${g("场景概要","summary",s.summary||"",{textarea:!0,rows:3})}
        <div class="bsx-grid">
          ${g("入场条件 / 入口","entry",s.entry||"",{textarea:!0,rows:2})}
          ${g("退场条件 / 出口","exit",s.exit||"",{textarea:!0,rows:2})}
        </div>
        <div class="bsx-grid">
          ${g("道具 / 环境细节","props",s.props||"",{textarea:!0,rows:2})}
          ${g("危险 / 禁忌","danger",s.danger||"",{textarea:!0,rows:2})}
        </div>
        <div class="bsx-field">
          <label>场景自定义字段</label>
          <div class="bsx-custom-rows" data-role="group-custom-rows">${c.length?c.map(Cr).join(""):'<p class="bsx-custom-empty">还没有自定义字段。可按场景添加“暗线”“规则”等专属信息。</p>'}</div>
          <div><button class="bsx-btn" type="button" data-act="group-cf-add">+ 添加自定义字段</button></div>
        </div>
      </section>
      <p class="bsx-note">进阶 JSON（成员 / 发言策略 / 元数据）：</p>
      <textarea class="bsx-json" id="bsx-group-json" name="group-json" aria-label="群像 JSON" data-role="group-json" spellcheck="false">${oe(JSON.stringify(T.group||{},null,2))}</textarea>`,h=T.group?i==="memory"?`${o}<div class="bsx-mem-host" data-role="group-memory"></div>`:`${o}${v}`:'<div class="bsx-detail-head"><div><h3>群像</h3><span class="sub">选择左侧群像查看配置</span></div></div>';if(e.innerHTML=H(ne({kicker:"Under World",title:"群像",count:O()?`${r.length} 组 · ${O()}`:`${r.length} 组`,rows:a,detail:h})),i==="memory"&&T.id){let u=e.querySelector('[data-role="group-memory"]');u&&$e(u,{groupId:T.id,title:T.group?.name||T.id})}}async function We(e){e.innerHTML=k`<div class="bsx-loading">读取群像…</div>`,T.list=await E("api/groups"),T.id&&!T.list.some(t=>t.id===T.id)&&(T.group=null),!T.group&&T.list.length&&(T.id=T.list[0].id,T.group=await E(`api/groups/${encodeURIComponent(T.id)}`)),Ht(e)}function Rr(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target,a=r.closest("[data-group-view]");if(a&&e.contains(a)){T.view=a.dataset.groupView==="memory"?"memory":"detail",Ht(e);return}let n=r.closest("[data-group]");if(n&&e.contains(n)){try{T.id=n.dataset.group||"",T.group=await E(`api/groups/${encodeURIComponent(T.id)}`),Ht(e)}catch(l){b($(l),!0)}return}let i=r.closest("[data-act]")?.dataset.act;if(i==="group-import")try{let l=await Ue();if(!l)return;let s=await Ke(l),c=await U("api/groups/import",s);T.id=c.id||"",T.group=c,await We(e),b(`群像「${c.name||c.id}」已导入`)}catch(l){b(`导入群像失败：${$(l)}`,!0)}if(i==="group-export"&&T.id)try{await He(`api/groups/${encodeURIComponent(T.id)}/export`,Ge(T.group?.name||T.id,"group"))}catch(l){b(`导出群像失败：${$(l)}`,!0)}if(i==="group-cf-add"){let l=e.querySelector('[data-role="group-custom-rows"]');l&&(l.querySelector(".bsx-custom-empty")?.remove(),l.insertAdjacentHTML("beforeend",Cr()),l.querySelector("[data-group-cf-row]:last-child [data-group-cf-key]")?.focus());return}let o=r.closest("[data-group-cf-row]");if(o&&i==="group-cf-remove"){o.remove();return}if(i==="group-save"&&T.id)try{let l=he(e,'[data-role="group-json"]')||"{}",s=JSON.parse(l);if(!s||typeof s!="object"||Array.isArray(s))throw new Error("群像必须是对象");let c=s;if(!Array.isArray(c.members)||!c.members?.length)throw new Error("群像至少需要一个成员");let d=g=>e.querySelector(g)?.value.trim()??"";c.name=d('[data-group-field="name"]')||c.name||"未命名群像",c.world_id=d('[data-group-field="world_id"]')||null,c.scene_name=d('[data-group-field="scene_name"]')||void 0,c.scenario=d('[data-group-field="scenario"]')||void 0,c.scene_profile={...c.scene_profile||{},place:d('[data-scene-field="place"]'),time:d('[data-scene-field="time"]'),mood:d('[data-scene-field="mood"]'),goal:d('[data-scene-field="goal"]'),summary:d('[data-scene-field="summary"]'),entry:d('[data-scene-field="entry"]'),exit:d('[data-scene-field="exit"]'),props:d('[data-scene-field="props"]'),danger:d('[data-scene-field="danger"]'),custom_fields:Na(e)},T.group=await K(`api/groups/${encodeURIComponent(T.id)}`,c),await We(e),b("群像已保存")}catch(l){b($(l),!0)}if(i==="group-delete"&&T.id){if(!await G(`删除群像「${T.group?.name||T.id}」？群会话会一起删除。`,{title:"删除群像",confirmLabel:"删除"}))return;try{await ae("DELETE",`api/groups/${encodeURIComponent(T.id)}`),T.id="",T.group=null,await We(e),b("群像已删除")}catch(l){b($(l),!0)}}}))}var de={quickReplies:[],regexRules:[]};function jr(e){e.innerHTML=k`
    <div class="bsx-two">
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>快捷回复</h3><span class="sub">${de.quickReplies.length} 条 · 填字或执行命令</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="quick-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / label / message / command / automation_id。command 为空时把 message 填进输入框；非空时按行执行：send / insert / regenerate / continue / swipe / toast / delay。automation_id 匹配世界书条目的 automationId 时，条目激活后自动执行。</p>
        <textarea class="bsx-json" id="bsx-quick-json" name="quick-json" aria-label="快捷回复 JSON" style="min-height:260px" data-role="quick-json" spellcheck="false">${JSON.stringify(de.quickReplies,null,2)}</textarea>
      </section>
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>正则规则</h3><span class="sub">${de.regexRules.length} 条 · 生成前后替换</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="regex-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / name / pattern / replacement / enabled / target / min_depth / max_depth / display_only / prompt_only / run_on_edit。target 可选 user_input / assistant / slash_command（旁白与斜杠命令消息）/ world_info / reasoning / both。depth 省略或为 0 时只改当前这条消息；填 3 表示连同最近三条历史一起改（只改送进 prompt 的副本，不动聊天文件）。display_only 设为 true 时后端完全不碰它，只在工作台渲染消息时执行——适合"把星号换成动作描写""把 OOC 隐藏起来"这类只想换个看法、不想改存档的规则。prompt_only 设为 true 时只在拼提示词时生效（世界书正文、送进 prompt 的历史/当前输入副本；target=world_info 时 atDepth 条目还会按 min_depth/max_depth 过滤条目深度），不改落盘正文与显示。run_on_edit 设为 true 时，用户编辑已保存消息并保存后会重新套用这条规则；默认 false（编辑保存不改写用户输入的内容）。</p>
        <textarea class="bsx-json" id="bsx-regex-json" name="regex-json" aria-label="正则规则 JSON" style="min-height:260px" data-role="regex-json" spellcheck="false">${JSON.stringify(de.regexRules,null,2)}</textarea>
      </section>
    </div>`}async function Ar(e){e.innerHTML=k`<div class="bsx-loading">读取快捷回复与正则…</div>`;let[t,r]=await Promise.all([E("api/quick-replies"),E("api/regex-rules")]);de.quickReplies=t||[],de.regexRules=r||[],jr(e)}function Nr(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target.closest("[data-act]")?.dataset.act;if(r!=="quick-save"&&r!=="regex-save")return;let a=r==="quick-save";try{let n=he(e,`[data-role="${a?"quick":"regex"}-json"]`)||"[]",i=JSON.parse(n);if(!Array.isArray(i))throw new Error("必须是数组");await K(a?"api/quick-replies":"api/regex-rules",i),a?de.quickReplies=i:de.regexRules=i,jr(e),b("已保存")}catch(n){b($(n),!0)}}))}var Vt={data:null};function Ia(e){let t=Vt.data?.extensions||[],r=Vt.data?.summary||{},a=t.length?k`${t.map(n=>k`
      <article class="bsx-ext ${n.enabled?"":"off"}">
        <header>
          <div><b>${n.label||n.id}</b><br><code>${n.id}</code> <span class="bsx-tag">${n.builtin?"内置":"外部"}</span></div>
          <button class="bsx-btn ${n.enabled?"":"primary"}" type="button" data-ext="${n.id}" data-enabled="${n.enabled?"1":"0"}">${n.enabled?"停用":"启用"}</button>
        </header>
        <p>${n.description||""}</p>
        <div class="meta">${(n.endpoints||[]).map(i=>k`<span class="bsx-tag">${i}</span>`)}</div>
      </article>`)}`:H(P("没有已注册扩展","扩展通过插件接入，当前环境还没有已注册的扩展。"));e.innerHTML=k`
    <div class="bsx-detail-head">
      <div><h3>扩展</h3><span class="sub">${String(r.enabled??"")} 启用 / ${String(r.total??t.length)} 总计 · 改动即时生效</span></div>
      <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="ext-reload">重新扫描 data/extensions</button></div>
    </div>
    <div class="bsx-ext-grid">${a}</div>`}async function pt(e){e.innerHTML=k`<div class="bsx-loading">读取扩展…</div>`,Vt.data=await E("api/extensions"),Ia(e)}function Ir(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let r=t.target;if(r.closest("[data-act]")?.dataset.act==="ext-reload"){try{await U("api/extensions/reload",{}),await pt(e),b("扩展清单已重新扫描")}catch(o){b($(o),!0)}return}let n=r.closest("[data-ext]");if(!n||!e.contains(n))return;let i=n.dataset.enabled==="1";try{await U(`api/extensions/${encodeURIComponent(n.dataset.ext||"")}`,{enabled:!i}),await pt(e),b(i?"扩展已停用":"扩展已启用")}catch(o){b($(o),!0)}}))}var Oa=e=>({characters:e.querySelector("#panel-characters"),worlds:e.querySelector("#panel-worlds"),scene:e.querySelector("#panel-scene"),lore:e.querySelector("#panel-lore"),groups:e.querySelector("#panel-groups"),actions:e.querySelector("#panel-actions"),extensions:e.querySelector("#panel-extensions")}),Ct={characters:ct,worlds:Se,scene:dr,lore:or,groups:We,actions:Ar,extensions:pt},Fa={characters:Mr,worlds:Vr,scene:pr,lore:()=>{},groups:Rr,actions:Nr,extensions:Ir};function El(e,{tab:t="worlds",onTabChange:r}={}){if(!e)throw new Error("mountBackstage: root is required");Gt();let a=Oa(e);for(let[l,s]of Object.entries(a)){if(!s)throw new Error(`mountBackstage: missing panel-${l}`);Fa[l](s)}let n={tab:a[t]?t:"worlds"};function i(l){let s=a[l]?l:"worlds";n.tab=s;let c=a[s];if(!c)return s;e.querySelectorAll("[data-tab]").forEach(v=>{v.classList.toggle("active",v.dataset.tab===s)}),Object.entries(a).forEach(([v,h])=>{h&&(h.hidden=v!==s)});let d=e.querySelector(`[data-tab="${s}"] span`)?.textContent?.trim()||e.querySelector(`[data-tab="${s}"]`)?.textContent?.trim()||"",g=e.querySelector("#crumb");return g&&(g.textContent=d),r?.(s),Promise.resolve(Ct[s](c)).catch(v=>{c.innerHTML=H(Ve(v)),b($(v),!0)}),s}e.querySelectorAll("[data-tab]").forEach(l=>{l.addEventListener("click",()=>i(l.dataset.tab||""))});let o=e.querySelector("#bsWorldScope");return zt().then(l=>{o&&Ut(o,l)}).catch(l=>console.warn("世界列表读取失败，作用域选择器未渲染",l)),window.addEventListener(ft,()=>{let l=a[n.tab];l&&Promise.resolve(Ct[n.tab](l)).catch(s=>{l.innerHTML=H(Ve(s)),b($(s),!0)})}),E("api/server").then(l=>{let s=e.querySelector("#serverModel"),c=e.querySelector("#serverData");s&&(s.textContent=l.model||"—"),c&&(c.textContent=l.data_dir||"—")}).catch(l=>console.warn("后台 server 信息读取失败",l)),E("api/settings").then(l=>{let s=e.querySelector("#adminProviderName"),c=e.querySelector("#tokenizerName");s&&(s.textContent=bt(l.provider,l.api_base)),c&&(c.textContent=l.services?.embedding_model||"hash")}).catch(l=>console.warn("后台 settings 信息读取失败",l)),i(n.tab),{setTab:i,getTab:()=>n.tab,reload:()=>{let l=a[n.tab];return l?Ct[n.tab](l):Promise.resolve()}}}export{El as mountBackstage};
