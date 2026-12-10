var Ae=(()=>{let e=location.pathname.replace(/\/[^/]*$/,"");return e==="/"?"":e.replace(/\/$/,"")})();function H(e){if(e instanceof Error)return e.message;if(typeof e=="string")return e;try{return JSON.stringify(e)}catch{return String(e)}}function S(e){return`${Ae}/${e}`.replace(/\/{2,}/g,"/")}var W="dimworld_token";(()=>{try{let e=new URL(location.href),t=e.searchParams.get("token");if(!t||!t.trim())return;localStorage.setItem(W,t.trim()),e.searchParams.delete("token"),history.replaceState(null,"",`${e.pathname}${e.search}${e.hash}`)}catch{}})();function J(){try{return localStorage.getItem(W)||""}catch{return""}}function _(e={}){let t=J();if(!t)return e;let n=new Headers(e.headers||{});return n.set("x-dimworld-token",t),{...e,headers:n}}function Ue(){try{localStorage.removeItem(W)}catch{}}function re(){let e=window.prompt("这个服务开启了访问令牌校验。请输入访问令牌（启动参数 --token 或环境变量 DIMWORLD_TOKEN）：");if(!e||!e.trim())return!1;try{localStorage.setItem(W,e.trim())}catch{}return!0}function q(e){let t=S(e),n=J();if(!n)return t;let r=t.includes("?")?"&":"?";return`${t}${r}token=${encodeURIComponent(n)}`}async function A(e,t=""){let n=/^https?:\/\//i.test(e)?e:S(e),r=new URL(n,location.href).origin===location.origin,a=r?_():{},s=await fetch(n,a);if(s.status===401&&r){if(!J()&&!re())throw new Error("需要访问令牌");s=await fetch(n,_())}if(!s.ok){let y=`${s.status} ${s.statusText}`;try{let v=await s.json();typeof v.error=="string"&&v.error&&(y=v.error)}catch{}throw new Error(y)}let o=await s.blob(),p=URL.createObjectURL(o),c=document.createElement("a");c.href=p,c.download=t||"",c.rel="noopener",document.body.append(c),c.click(),c.remove(),setTimeout(()=>URL.revokeObjectURL(p),6e4)}typeof document<"u"&&document.addEventListener("click",e=>{let t=e.target;if(!(t instanceof Element))return;let n=t.closest("a[href]");if(!n||n.target==="_blank"||n.hasAttribute("data-no-fetch"))return;let r;try{r=new URL(n.href,location.href)}catch{return}r.origin===location.origin&&/\/(export|download)(\/|$)/.test(r.pathname)&&(e.preventDefault(),A(r.href,n.getAttribute("download")||"").catch(a=>d(`下载失败：${H(a)}`,!0)))},!0);async function ze(e,t={}){let n=await fetch(S(e),_(t));return n.status!==401||!J()&&!re()||(n=await fetch(S(e),_(t)),n.status!==401)||(Ue(),!re())?n:fetch(S(e),_(t))}async function we(e,t={}){let n=await ze(e,t);if(!n.ok){let r=`${n.status} ${n.statusText}`;try{let a=await n.json();typeof a.error=="string"&&a.error&&(r=a.error)}catch{}throw new Error(r)}return{data:await n.json(),response:n}}async function w(e,t={}){return(await we(e,t)).data}function ve(e,t,n){let r=new Headers(n.headers||{});return r.has("content-type")||r.set("content-type","application/json"),{...n,method:e,headers:r,body:JSON.stringify(t??{})}}function $(e,t=void 0,n={}){return w(e,ve("POST",t,n))}function T(e,t=void 0,n={}){return w(e,ve("PUT",t,n))}function K(e){return String(e??"").replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;").replace(/'/g,"&#39;")}document.addEventListener("error",e=>{let t=e.target;if(!(t instanceof HTMLImageElement)||!t.classList.contains("avatar")&&!t.classList.contains("msg-avatar"))return;t.hidden=!0;let n=t.nextElementSibling;n instanceof HTMLElement&&n.classList.contains("avatar-fallback")&&(n.hidden=!1)},!0);var G={openai:"OpenAI",deepseek:"DeepSeek",moonshot:"Moonshot",openrouter:"OpenRouter",mistralai:"Mistral",groq:"Groq",xai:"xAI",fireworks:"Fireworks",siliconflow:"SiliconFlow",custom:"自定义 / 本地",claude:"Anthropic Claude",makersuite:"Google Gemini","text-generation-webui":"Text Generation WebUI",koboldai:"KoboldAI"};function se(e,t=""){let n=String(e||"").trim().toLowerCase(),r=String(t||"").trim();return n==="custom"||n==="openai"&&r&&!/^https:\/\/api\.openai\.com(?:\/|$)/i.test(r)?G.custom:G[n]||String(e||"")||G.custom}var he=0;function d(e,t=!1){let n=document.getElementById("toast");n&&(n.textContent=e,n.classList.toggle("error",t),n.hidden=!1,clearTimeout(he),he=setTimeout(()=>{n.hidden=!0},t?4200:2400))}var i=K,Pe=`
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
#adminView .expr-palette{
  display:grid;grid-template-columns:repeat(5,minmax(0,1fr)) 150px;gap:8px;
  padding:9px 10px;border:1px solid var(--line);border-radius:8px;background:rgba(0,0,0,.12);
}
#adminView .expr-color{display:flex;flex-direction:column;gap:4px;min-width:0}
#adminView .expr-color span{font-size:8.5px;letter-spacing:.12em;color:var(--faint);text-transform:uppercase}
#adminView .expr-color input[type=color]{
  width:100%;height:26px;padding:0;border:1px solid var(--line);border-radius:5px;
  background:transparent;cursor:pointer;
}
#adminView .expr-color code{font-size:8.5px;color:var(--muted);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
#adminView .expr-color select{
  width:100%;box-sizing:border-box;height:26px;padding:2px 5px;border:1px solid var(--line);
  border-radius:5px;background:rgba(0,0,0,.2);color:var(--ink);font:inherit;font-size:10.5px;
}
#adminView .expr-grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(132px,1fr));gap:9px;margin-top:11px}
#adminView .expr-card{
  display:flex;flex-direction:column;gap:6px;padding:7px;border:1px solid var(--line);
  border-radius:9px;background:rgba(0,0,0,.14);min-width:0;
}
#adminView .expr-card.busy{opacity:.55}
#adminView .expr-thumb{
  position:relative;display:grid;place-items:center;aspect-ratio:1;overflow:hidden;
  border:1px solid rgba(236,227,212,.08);border-radius:7px;
  background:radial-gradient(circle at 50% 38%,rgba(211,165,102,.13),rgba(0,0,0,.24));
}
#adminView .expr-thumb img{width:100%;height:100%;object-fit:cover;display:block}
#adminView .expr-thumb span{font-size:9.5px;color:var(--faint);letter-spacing:.08em}
#adminView .expr-thumb em{
  position:absolute;left:5px;top:5px;padding:1px 5px;border-radius:999px;
  background:rgba(12,10,8,.7);border:1px solid rgba(236,227,212,.14);
  color:#e2c692;font-style:normal;font-size:8px;letter-spacing:.08em;
}
#adminView .expr-meta{display:flex;align-items:baseline;justify-content:space-between;gap:5px;min-width:0}
#adminView .expr-meta b{font-family:var(--serif);font-size:12px;font-weight:500;color:var(--ink)}
#adminView .expr-meta small{font-size:8px;color:var(--faint);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
#adminView .expr-actions{display:flex;flex-wrap:wrap;gap:3px}
#adminView .expr-actions button{
  flex:1;padding:3px 2px;border:1px solid var(--line);border-radius:4px;
  background:rgba(0,0,0,.16);color:var(--muted);font:inherit;font-size:8.5px;cursor:pointer;white-space:nowrap;
}
#adminView .expr-actions button:hover{color:var(--ink);border-color:rgba(211,165,102,.45)}
#adminView .expr-actions button:disabled{opacity:.4;cursor:default}
#adminView .expr-busy{
  padding:8px 10px;margin:0 0 10px;border:1px solid rgba(211,165,102,.3);border-radius:7px;
  background:rgba(211,165,102,.08);font-size:10px;color:#e2c692;
}
@media (max-width:1100px){
  #adminView .expr-palette{grid-template-columns:repeat(3,minmax(0,1fr))}
}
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
  #adminView .expr-palette{grid-template-columns:repeat(2,minmax(0,1fr))}
  #adminView .expr-grid{grid-template-columns:repeat(2,minmax(0,1fr))}
  #adminView .bsx-rows{max-height:210px}
  #adminView .bsx-grid,#adminView .bsx-two{grid-template-columns:1fr}
  #adminView .bsx-detail{padding:11px}
}
`;function De(){if(document.getElementById("backstageRuntimeStyle"))return;let e=document.createElement("style");e.id="backstageRuntimeStyle",e.textContent=Pe,document.head.append(e)}async function k(e,t,n){let r={},a={method:e,headers:r};n!==void 0&&(r["content-type"]="application/json",a.body=JSON.stringify(n));let s=await fetch(S(t),_(a));if(!s.ok){let o=`${s.status} ${s.statusText}`;try{o=(await s.json()).error||o}catch{}throw new Error(o)}return s.status===204?null:s.json()}function M({kicker:e,title:t,count:n,rows:r,detail:a}){return`
    <div class="bsx">
      <aside class="bsx-list">
        <div class="bsx-head">
          <div><div class="eyebrow">${i(e)}</div><h2>${i(t)}</h2></div>
          <div class="bsx-count">${i(n)}</div>
        </div>
        <div class="bsx-rows">${r}</div>
      </aside>
      <section class="bsx-detail">${a}</section>
    </div>`}function h(e,t,n,{textarea:r=!1,rows:a=3,type:s="text",placeholder:o=""}={}){let p=i(n??""),c=`bsx-${t}`;return r?`<div class="bsx-field"><label for="${c}">${i(e)}</label><textarea id="${c}" name="${i(t)}" rows="${a}">${p}</textarea></div>`:`<div class="bsx-field"><label for="${c}">${i(e)}</label><input id="${c}" name="${i(t)}" type="${i(s)}" value="${p}" placeholder="${i(o)}" autocomplete="off" /></div>`}function ie(e){let t=Number(e);return!Number.isFinite(t)||t<=0?"—":new Date(t).toLocaleString("zh-CN",{hour12:!1})}function be(){return new Promise(e=>{let t=document.createElement("input");t.type="file",t.accept="application/json,.json",t.hidden=!0,t.addEventListener("change",()=>{let n=t.files?.[0]||null;t.remove(),e(n)}),t.addEventListener("cancel",()=>{t.remove(),e(null)}),document.body.appendChild(t),t.click()})}async function xe(e){let t=await e.text();try{return JSON.parse(t)}catch(n){throw new Error(`JSON 解析失败：${H(n)}`)}}function ge(e,t){return`${String(e||"").trim().replace(/[\\/:*?"<>|]+/g,"-").slice(0,80)||t}.json`}function B(e,t){let n=e.querySelector(t);return n instanceof HTMLInputElement||n instanceof HTMLTextAreaElement||n instanceof HTMLSelectElement?n.value:""}function V(e){return`<div class="bsx-empty">${i(e)}</div>`}function Re(e){return`<div class="bsx-error">读取失败：${i(H(e))}</div>`}function R(e){return Array.from(String(e||"?").trim())[0]||"?"}function fe(e){let t=q(`api/characters/${encodeURIComponent(e)}/avatar`);return`${t}${t.includes("?")?"&":"?"}v=${Date.now()}`}function $e(e){return String(e||"").split(/\r?\n/).map(t=>t.trim()).filter(Boolean)}function oe(e,t){let n=String(e||"").trim();if(!n)return t;try{return JSON.parse(n)}catch(r){throw new Error(`JSON 格式错误：${H(r)}`)}}var ce=["alloy","echo","fable","onyx","nova","shimmer"];function Fe(e){let t=e&&!ce.includes(e)?[e,...ce]:ce;return['<option value="">跟随全局</option>'].concat(t.map(n=>`<option value="${n}"${n===e?" selected":""}>${n}</option>`)).join("")}async function Be(e){if(!e||!/^image\//.test(e.type))throw new Error("请选择图片文件");let t=URL.createObjectURL(e);try{let n=await new Promise((c,y)=>{let v=new Image;v.onload=()=>c(v),v.onerror=()=>y(new Error("图片读取失败")),v.src=t}),a=Math.min(1,1024/Math.max(n.naturalWidth,n.naturalHeight)),s=document.createElement("canvas");s.width=Math.max(1,Math.round(n.naturalWidth*a)),s.height=Math.max(1,Math.round(n.naturalHeight*a));let o=s.getContext("2d");if(!o)throw new Error("浏览器无法处理图片");o.drawImage(n,0,0,s.width,s.height);let p=await new Promise(c=>s.toBlob(c,"image/png"));if(!p)throw new Error("图片转 PNG 失败");return p}finally{URL.revokeObjectURL(t)}}var u={list:[],card:null,selected:""};function Ge(e){let t=!e.id,n=e.has_avatar&&e.id?`<img src="${i(fe(e.id))}" alt="">`:i(R(e.name));return`
    <form class="bsx-form" data-form="character" autocomplete="off">
      <div class="bsx-detail-head">
        <div><h3>${i(t?"新角色":e.name||"未命名")}</h3><span class="sub">${i(t?"保存后写入角色库":`ID · ${e.id}`)}</span></div>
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
          <small>${t?"先保存角色，再上传头像。":"支持 PNG/JPEG/WebP，浏览器会转成 1024 以内的 PNG；上传后聊天头像优先用主头像，清空后回到表情差分。"}</small>
          <div class="bsx-avatar-actions">
            <button class="bsx-btn" type="button" data-act="char-avatar-pick" ${t?"disabled":""}>选择图片</button>
            <button class="bsx-btn danger" type="button" data-act="char-avatar-clear" ${e.has_custom_avatar&&!t?"":"hidden"}>恢复默认</button>
          </div>
        </div>
        <input type="file" data-role="char-avatar-input" accept="image/png,image/jpeg,image/webp" hidden>
      </div>
      <div class="bsx-grid">
        ${h("名称","name",e.name)}
        ${h("创作者","creator",e.creator)}
        ${h("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
        ${h("版本","character_version",e.character_version)}
        <div class="bsx-field"><label for="bsx-character-voice">朗读音色</label><select id="bsx-character-voice" name="voice">${Fe(e.voice||"")}</select></div>
      </div>
      ${h("描述","description",e.description,{textarea:!0,rows:4})}
      ${h("人格","personality",e.personality,{textarea:!0,rows:3})}
      ${h("场景","scenario",e.scenario,{textarea:!0,rows:3})}
      ${h("开场白","first_mes",e.first_mes,{textarea:!0,rows:3})}
      ${h("备选开场（每行一条）","alternate_greetings_text",(e.alternate_greetings||[]).join(`
`),{textarea:!0,rows:3})}
      ${h("群专用开场（每行一条）","group_only_greetings_text",(e.group_only_greetings||[]).join(`
`),{textarea:!0,rows:3})}
      ${h("对话示例","mes_example",e.mes_example,{textarea:!0,rows:4})}
      ${h("作者注","creator_notes",e.creator_notes,{textarea:!0,rows:3})}
      ${h("系统提示","system_prompt",e.system_prompt,{textarea:!0,rows:3})}
      ${h("后置指令","post_history_instructions",e.post_history_instructions,{textarea:!0,rows:3})}
      ${h("内嵌世界书 JSON（entries 数组）","character_book_json",e.character_book?JSON.stringify(e.character_book,null,2):"",{textarea:!0,rows:4})}
      ${h("正则脚本 JSON 数组（find / replace / enabled / placement）","regex_scripts_json",JSON.stringify(e.regex_scripts||[],null,2),{textarea:!0,rows:4})}
      ${h("深度提示 JSON（depth / prompt / role）","depth_prompt_json",e.depth_prompt?JSON.stringify(e.depth_prompt,null,2):"",{textarea:!0,rows:3})}
    </form>`}function le(e){let t=u.list||[],n=t.length?t.map(a=>`
      <button class="bsx-row ${a.id===u.selected?"active":""}" type="button" data-char="${i(a.id)}">
        <span class="bsx-avatar" data-role="char-row-avatar">${a.has_avatar?`<img src="${i(fe(a.id))}" alt="">`:i(R(a.name))}</span>
        <span class="bsx-row-text"><b>${i(a.name||a.id)}</b><small>${i((a.tags||[]).slice(0,3).join(" · ")||a.id)}</small></span>
      </button>`).join(""):V("还没有角色"),r=u.card?Ge(u.card):'<div class="bsx-detail-head"><div><h3>角色库</h3><span class="sub">选择左侧角色，或新建一张卡</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="char-new">新建角色</button></div></div>';e.innerHTML=M({kicker:"Cast",title:"角色库",count:`${t.length} 张`,rows:n,detail:r})}function je(e,t,n,r=n){let a=i(R(u.card?.name||t)),s=n?`<img src="${i(fe(t))}" alt="">`:a,o=e.querySelector('[data-role="char-avatar-preview"]');o&&(o.innerHTML=s);for(let c of e.querySelectorAll("[data-char]")){if(c.dataset.char!==t)continue;let y=c.querySelector('[data-role="char-row-avatar"]');y&&(y.innerHTML=s)}let p=e.querySelector('[data-act="char-avatar-clear"]');p&&(p.hidden=!r)}async function pe(e){if(e.innerHTML='<div class="bsx-loading">读取角色库…</div>',u.list=await w("api/characters"),u.card&&!u.list.some(t=>t.id===u.card.id)&&(u.card=null),!u.card&&u.list.length&&(u.selected=u.list[0].id,u.card=await w(`api/characters/${encodeURIComponent(u.selected)}`)),u.card?.id){let t=u.list.find(n=>n.id===u.card.id);u.card.has_avatar=!!t?.has_avatar,u.card.has_custom_avatar=!!t?.has_custom_avatar}le(e)}function We(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let n=t.target.closest("[data-char]");if(n&&e.contains(n)){try{u.selected=n.dataset.char,u.card=await w(`api/characters/${encodeURIComponent(u.selected)}`),u.card.has_avatar=!!u.list?.find(a=>a.id===u.selected)?.has_avatar,u.card.has_custom_avatar=!!u.list?.find(a=>a.id===u.selected)?.has_custom_avatar,le(e)}catch(a){d(a.message,!0)}return}let r=t.target.closest("[data-act]")?.dataset.act;if(r==="char-avatar-pick"){e.querySelector('[data-role="char-avatar-input"]')?.click();return}if(r==="char-avatar-clear"&&u.card?.id){if(!confirm("恢复角色卡自带头像？当前上传的头像会被删除。"))return;try{await k("DELETE",`api/characters/${encodeURIComponent(u.card.id)}/avatar`),u.list=await w("api/characters");let a=u.list.find(s=>s.id===u.card.id);u.card.has_avatar=!!a?.has_avatar,u.card.has_custom_avatar=!1,je(e,u.card.id,u.card.has_avatar,!1),d("已恢复默认头像"),window.dispatchEvent(new CustomEvent("dimworld:character-avatar-changed",{detail:{id:u.card.id}}))}catch(a){d(a.message,!0)}return}if(r==="char-new"&&(u.selected="",u.card={name:"新角色",tags:[],has_avatar:!1,has_custom_avatar:!1},le(e),e.querySelector('input[name="name"]')?.focus()),r==="char-delete"&&u.card?.id){if(!confirm(`删除角色「${u.card.name||u.card.id}」？聊天记录会保留。`))return;try{await k("DELETE",`api/characters/${encodeURIComponent(u.card.id)}`),u.card=null,u.selected="",await pe(e),d("角色已删除")}catch(a){d(a.message,!0)}}}),e.addEventListener("change",async t=>{let n=t.target.closest('[data-role="char-avatar-input"]');if(!n)return;let r=n.files?.[0];n.value="",r&&await Ke(e,r)}),e.addEventListener("submit",async t=>{if(t.target.dataset.form!=="character")return;t.preventDefault();let n=t.target,r=new FormData(n),a={...u.card};for(let s of["name","creator","character_version","description","personality","scenario","first_mes","mes_example","creator_notes","system_prompt","post_history_instructions"])a[s]=String(r.get(s)??"");a.tags=String(r.get("tags")||"").split(",").map(s=>s.trim()).filter(Boolean),a.voice=String(r.get("voice")||"").trim()||null;try{if(a.alternate_greetings=$e(r.get("alternate_greetings_text")),a.group_only_greetings=$e(r.get("group_only_greetings_text")),a.character_book=oe(r.get("character_book_json"),null),a.regex_scripts=oe(r.get("regex_scripts_json"),[]),a.depth_prompt=oe(r.get("depth_prompt_json"),null),a.character_book!==null&&(typeof a.character_book!="object"||Array.isArray(a.character_book)))throw new Error("内嵌世界书必须是 JSON 对象");if(!Array.isArray(a.regex_scripts))throw new Error("正则脚本必须是 JSON 数组");if(a.depth_prompt!==null&&(typeof a.depth_prompt!="object"||Array.isArray(a.depth_prompt)))throw new Error("深度提示必须是 JSON 对象");delete a.has_avatar;let s=a.id?await T(`api/characters/${encodeURIComponent(a.id)}`,a):await $("api/characters",a);u.card=s,u.selected=s.id,await pe(e),d("角色已保存")}catch(s){d(s.message,!0)}}))}async function Ke(e,t){if(!u.card?.id){d("先保存角色，再上传头像",!0);return}try{d("正在处理头像…");let n=await Be(t),r=await fetch(S(`api/characters/${encodeURIComponent(u.card.id)}/avatar`),_({method:"PUT",headers:{"content-type":"image/png"},body:n}));if(!r.ok){let s=await r.json().catch(()=>({}));throw new Error(s.error||`上传失败（${r.status}）`)}u.card.has_avatar=!0,u.card.has_custom_avatar=!0;let a=u.list?.find(s=>s.id===u.card.id);a&&(a.has_avatar=!0),a&&(a.has_custom_avatar=!0),je(e,u.card.id,!0,!0),d("头像已更新"),window.dispatchEvent(new CustomEvent("dimworld:character-avatar-changed",{detail:{id:u.card.id}}))}catch(n){d(`头像上传失败：${n.message}`,!0)}}var f={list:[],name:"",book:null};function Me(e){let t=f.list||[],n=t.length?t.map(a=>`
      <button class="bsx-row ${a.name===f.name?"active":""}" type="button" data-world="${i(a.name)}">
        <span class="bsx-avatar">${i(R(a.name))}</span>
        <span class="bsx-row-text"><b>${i(a.name)}</b><small>${i(String(a.entries??0))} 条设定</small></span>
      </button>`).join(""):V("还没有世界书"),r=f.book?`
      <div class="bsx-detail-head">
        <div><h3>${i(f.name)}</h3><span class="sub">JSON · 保存时按 entries 对象写入</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="world-new">新建</button>
          <button class="bsx-btn" type="button" data-act="world-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="world-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="world-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="world-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">键名是条目 UID，值是世界书条目。可以直接改 JSON；保存前会校验对象结构。</p>
      <textarea class="bsx-json" id="bsx-world-json" name="world-json" aria-label="世界书 entries JSON" data-role="world-json" spellcheck="false">${i(JSON.stringify(f.book.entries||{},null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>世界书</h3><span class="sub">选择左侧世界书，或新建一本</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button></div></div>';e.innerHTML=M({kicker:"World",title:"世界书",count:`${t.length} 本`,rows:n,detail:r})}async function z(e){e.innerHTML='<div class="bsx-loading">读取世界书…</div>',f.list=await w("api/worlds"),f.name&&!f.list.some(t=>t.name===f.name)&&(f.book=null),!f.book&&f.list.length&&(f.name=f.list[0].name,f.book=await w(`api/worlds/${encodeURIComponent(f.name)}`)),Me(e)}function Qe(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let n=t.target.closest("[data-world]");if(n&&e.contains(n)){try{f.name=n.dataset.world,f.book=await w(`api/worlds/${encodeURIComponent(f.name)}`),Me(e)}catch(a){d(a.message,!0)}return}let r=t.target.closest("[data-act]")?.dataset.act;if(r==="world-import")try{let a=await be();if(!a)return;let s=await xe(a),o=s&&typeof s=="object"&&!Array.isArray(s)?s:null,p=o?o.entries??o:null;if(!p||typeof p!="object"||Array.isArray(p))throw new Error("世界书 JSON 必须是 { entries: {...} } 或条目对象");let c=a.name.replace(/\.json$/i,""),y=String(o?.name||c||"导入世界书").trim();if(f.list?.some(v=>v.name===y)&&!confirm(`世界书「${y}」已存在，覆盖？`))return;await $(`api/worlds/${encodeURIComponent(y)}`,{entries:p}),f.name=y,f.book={entries:p},await z(e),d(`世界书「${y}」已导入 ${Object.keys(p).length} 条`)}catch(a){d(`导入世界书失败：${a.message}`,!0)}if(r==="world-export"&&f.name)try{await A(`api/worlds/${encodeURIComponent(f.name)}/export`,ge(f.name,"world"))}catch(a){d(`导出世界书失败：${a.message}`,!0)}if(r==="world-new"){let a=prompt("世界书名称");if(!a||!a.trim())return;try{let s=await $(`api/worlds/${encodeURIComponent(a.trim())}`,{entries:{}});f.name=s.name||a.trim(),f.book={entries:{}},await z(e),d("世界书已创建")}catch(s){d(s.message,!0)}}if(r==="world-save"&&f.name)try{let a=B(e,'[data-role="world-json"]')||"{}",s=JSON.parse(a);if(!s||typeof s!="object"||Array.isArray(s))throw new Error("entries 必须是对象");await T(`api/worlds/${encodeURIComponent(f.name)}`,{entries:s}),f.book={entries:s},await z(e),d("世界书已保存")}catch(a){d(a.message,!0)}if(r==="world-delete"&&f.name){if(!confirm(`删除世界书「${f.name}」？`))return;try{await k("DELETE",`api/worlds/${encodeURIComponent(f.name)}`),f.name="",f.book=null,await z(e),d("世界书已删除")}catch(a){d(a.message,!0)}}}))}var b={scopes:[],scope:null,records:[],record:null,isNew:!1,status:""};function Xe(e){let t=new URLSearchParams;t.set("scope_type",e.type);for(let n of["character_id","chat_id","group_id","world_id"])e[n]&&t.set(n,e[n]);return b.status&&t.set("status",b.status),t.toString()}function Ye(e){return{active:"有效",superseded:"已被取代",archived:"已归档"}[e]||e||"有效"}function ke(e){if(!e)return"";let t=new Date(Number(e));if(Number.isNaN(t.getTime()))return"";let n=r=>String(r).padStart(2,"0");return`${t.getFullYear()}-${n(t.getMonth()+1)}-${n(t.getDate())}T${n(t.getHours())}:${n(t.getMinutes())}`}function Se(e){let t=String(e||"").trim();if(!t)return null;let n=Date.parse(t);return Number.isFinite(n)?n:null}function de(e){return e.label||e.scope?.type||"记忆"}function Z(e){let t=b.scopes||[],n=t.length?t.map(c=>`
      <button class="bsx-row ${b.scope&&JSON.stringify(c.scope)===JSON.stringify(b.scope)?"active":""}" type="button" data-mem-scope="${i(JSON.stringify(c.scope))}">
        <span class="bsx-avatar">${i(R(de(c)))}</span>
        <span class="bsx-row-text"><b>${i(de(c))}</b><small>${i(c.owner||"")} · ${i(String(c.count??0))} 条</small></span>
      </button>`).join(""):V("暂无记忆作用域"),r=b.records||[],a=r.length?r.map(c=>`
      <button class="bsx-card" type="button" data-mem-record="${i(c.id)}" style="text-align:left;width:100%;cursor:pointer">
        <header><b>${i(c.kind||"fact")}</b><span>${i(String(c.importance??0))} 重要度 · ${i(Ye(c.status))}</span></header>
        <p>${i(c.text||"")}</p>
        <div class="meta">${(c.tags||[]).map(y=>`<span class="bsx-tag">${i(y)}</span>`).join("")}${c.audit?.length?`<span class="bsx-tag">审计 ${c.audit.length}</span>`:""}</div>
      </button>`).join(""):V("这个作用域还没有记忆"),s=b.record?Ze(b.record,b.isNew):'<p class="bsx-note">选择一条记忆进行编辑，或新增一条。</p>',o=[["","全部状态"],["active","有效"],["superseded","已被取代"],["archived","已归档"]],p=`
    <div class="bsx-detail-head">
      <div><h3>${i(b.scope?de(t.find(c=>JSON.stringify(c.scope)===JSON.stringify(b.scope))||{scope:b.scope}):"记忆")}</h3><span class="sub">按作用域隔离 · 有有效期 · 归档不物理删除</span></div>
      <div class="bsx-actions">
        <select class="bsx-select" data-mem-status aria-label="按状态筛选">${o.map(([c,y])=>`<option value="${c}" ${b.status===c?"selected":""}>${y}</option>`).join("")}</select>
        <button class="bsx-btn primary" type="button" data-act="mem-new">新增记忆</button>
      </div>
    </div>
    <div class="bsx-cards">${a}</div>
    ${s}`;e.innerHTML=M({kicker:"Memory",title:"记忆",count:`${r.length} 条`,rows:n,detail:p})}function Ze(e,t){let n=["fact","event","relationship","promise","preference","secret","world_state","summary"],r=[["active","有效"],["superseded","已被取代"],["archived","已归档"]],a=(e.audit||[]).slice(-6).reverse();return`
    <form class="bsx-form" data-form="memory" autocomplete="off" style="margin-top:12px;padding-top:12px;border-top:1px dashed var(--line)">
      <div class="bsx-detail-head">
        <div><h3>${i(t?"新增记忆":"编辑记忆")}</h3><span class="sub">${i(e.id||"尚未保存")}</span></div>
        <div class="bsx-actions">
          ${t?"":`<button class="bsx-btn" type="button" data-act="mem-archive">${e.status==="archived"?"恢复":"归档"}</button>`}
          ${t?"":'<button class="bsx-btn danger" type="button" data-act="mem-purge">隐私删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-grid">
        <div class="bsx-field"><label for="bsx-memory-kind">类型</label><select id="bsx-memory-kind" name="kind">${n.map(s=>`<option value="${s}" ${e.kind===s?"selected":""}>${s}</option>`).join("")}</select></div>
        <div class="bsx-field"><label for="bsx-memory-status">状态</label><select id="bsx-memory-status" name="status">${r.map(([s,o])=>`<option value="${s}" ${(e.status||"active")===s?"selected":""}>${o}</option>`).join("")}</select></div>
        ${h("主体","subject",e.subject||"")}
        ${h("重要度 0-100","importance",e.importance??50,{type:"number"})}
        ${h("可信度 0-1","confidence",e.confidence??.8,{type:"number"})}
        ${h("故事内时间","in_world_time",e.in_world_time||"",{placeholder:"第 3 天傍晚"})}
        ${h("生效开始","valid_from_ms",ke(e.valid_from_ms),{type:"datetime-local"})}
        ${h("生效结束","valid_to_ms",ke(e.valid_to_ms),{type:"datetime-local"})}
        <div class="bsx-field"><label for="bsx-memory-visibility">可见性</label><select id="bsx-memory-visibility" name="visibility">${[["shared","shared · 作用域内公开"],["private","private · 指定角色"],["faction","faction · 指定阵营/角色"],["character_only","character_only · 仅所属角色"]].map(([s,o])=>`<option value="${s}" ${(e.visibility||"shared")===s?"selected":""}>${o}</option>`).join("")}</select></div>
        ${h("可见角色/阵营（逗号分隔）","visible_to",(e.visible_to||[]).join(", "),{placeholder:"lyra, night-watch"})}
      </div>
      ${h("正文","text",e.text||"",{textarea:!0,rows:5})}
      ${h("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      ${h("覆盖的旧记忆 id（逗号分隔）","supersedes",(e.supersedes||[]).join(", "))}
      ${h("来源 source（JSON，可修正）","source",JSON.stringify(e.source||{},null,2),{textarea:!0,rows:4})}
      <p class="bsx-note">现实时钟 created_at ${i(ie(e.created_at_ms))} · updated_at ${i(ie(e.updated_at_ms))}。有效期留空表示永久有效；归档记录保留审计但不再召回。</p>
      ${a.length?`<div class="bsx-note"><b>最近审计</b>${a.map(s=>`<div>${i(s.action)} · ${i(s.actor||"system")} · ${i(ie(s.at_ms))}${s.note?` · ${i(s.note)}`:""}</div>`).join("")}</div>`:""}
    </form>`}async function O(e){e.innerHTML='<div class="bsx-loading">读取记忆库…</div>';let t=await w("api/memory/overview?all=true");if(b.scopes=t.scopes||[],!b.scope&&b.scopes.length&&(b.scope=b.scopes[0].scope),!b.scope){b.records=[],Z(e);return}let n=await w(`api/memory?${Xe(b.scope)}`);b.records=n.records||[],Z(e)}function et(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let n=t.target.closest("[data-mem-scope]");if(n&&e.contains(n)){try{b.scope=JSON.parse(n.dataset.memScope),b.record=null,b.isNew=!1,await O(e)}catch(s){d(s.message,!0)}return}let r=t.target.closest("[data-mem-record]");if(r&&e.contains(r)){b.record=b.records.find(s=>s.id===r.dataset.memRecord)||null,b.isNew=!1,Z(e);return}let a=t.target.closest("[data-act]")?.dataset.act;if(a==="mem-new"&&(b.record={id:"",scope:b.scope,kind:"fact",text:"",importance:50,confidence:.8,visibility:"shared",visible_to:[],tags:[]},b.isNew=!0,Z(e)),a==="mem-archive"&&b.record?.id){let s=b.record.status!=="archived";try{let o=await $("api/memory/archive",{scope:b.scope,id:b.record.id,archived:s,reason:s?"后台手动归档":"后台手动恢复"});b.record=o.record||o,await O(e),d(s?"记忆已归档，不再参与召回":"记忆已恢复")}catch(o){d(o.message,!0)}}if(a==="mem-purge"&&b.record?.id){if(!confirm("隐私删除会物理移除这条记忆，并清掉同作用域覆盖链里的 id，不能撤销。继续？"))return;try{await $("api/memory/purge",{scope:b.scope,id:b.record.id,reason:"后台隐私删除"}),b.record=null,await O(e),d("记忆已隐私删除")}catch(s){d(s.message,!0)}}}),e.addEventListener("change",async t=>{t.target.matches("[data-mem-status]")&&(b.status=String(t.target.value||""),b.record=null,await O(e))}),e.addEventListener("submit",async t=>{if(t.target.dataset.form!=="memory")return;t.preventDefault();let n=new FormData(t.target),r;try{r=JSON.parse(String(n.get("source")||"{}"))}catch(y){d(`来源 source 不是合法 JSON：${y.message}`,!0);return}if(!r||typeof r!="object"||Array.isArray(r)){d("来源 source 必须是 JSON 对象",!0);return}let a=Number(n.get("confidence")??.8),s=Number(n.get("importance")??50),o=Se(n.get("valid_from_ms")),p=Se(n.get("valid_to_ms"));if(o!==null&&p!==null&&p<=o){d("生效结束必须晚于生效开始",!0);return}let c={...b.record,scope:b.scope,kind:String(n.get("kind")||"fact"),status:String(n.get("status")||"active"),subject:String(n.get("subject")||"").trim()||null,text:String(n.get("text")||"").trim(),importance:Math.max(0,Math.min(100,Number.isFinite(s)?s:50)),confidence:Math.max(0,Math.min(1,Number.isFinite(a)?a:.8)),visibility:String(n.get("visibility")||"shared"),visible_to:String(n.get("visible_to")||"").split(",").map(y=>y.trim()).filter(Boolean),tags:String(n.get("tags")||"").split(",").map(y=>y.trim()).filter(Boolean),supersedes:String(n.get("supersedes")||"").split(",").map(y=>y.trim()).filter(Boolean),in_world_time:String(n.get("in_world_time")||"").trim()||null,valid_from_ms:o,valid_to_ms:p,source:r};try{let y=c.id?await T(`api/memory/${encodeURIComponent(c.id)}`,c):await $("api/memory",c);b.record=y.record||y,b.isNew=!1,await O(e),d("记忆已保存")}catch(y){d(y.message,!0)}}))}var x={list:[],name:"",preset:null};function Ne(e){let t=x.list||[],n=t.length?t.map(a=>`
      <button class="bsx-row ${a.name===x.name?"active":""}" type="button" data-preset="${i(a.name)}">
        <span class="bsx-avatar">${i(R(a.name))}</span>
        <span class="bsx-row-text"><b>${i(a.name)}</b><small>${i(String(a.max_context??""))} ctx · ${i(String(a.max_tokens??""))} tokens</small></span>
      </button>`).join(""):V("还没有预设"),r=x.preset?`
      <div class="bsx-detail-head">
        <div><h3>${i(x.name)}</h3><span class="sub">JSON · 保存后覆盖同名预设</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="preset-new">新建</button>
          <button class="bsx-btn" type="button" data-act="preset-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="preset-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="preset-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="preset-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">这是完整的 GenerationPreset。采样参数、上下文预算、提示词顺序都可以直接改。</p>
      <textarea class="bsx-json" id="bsx-preset-json" name="preset-json" aria-label="预设 JSON" data-role="preset-json" spellcheck="false">${i(JSON.stringify(x.preset,null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>预设</h3><span class="sub">选择左侧预设，或新建一份</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="preset-new">新建预设</button></div></div>';e.innerHTML=M({kicker:"Tone",title:"预设",count:`${t.length} 份`,rows:n,detail:r})}async function P(e){e.innerHTML='<div class="bsx-loading">读取预设…</div>',x.list=await w("api/presets"),x.name&&!x.list.some(t=>t.name===x.name)&&(x.preset=null),!x.preset&&x.list.length&&(x.name=x.list[0].name,x.preset=await w(`api/presets/${encodeURIComponent(x.name)}`)),Ne(e)}function tt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let n=t.target.closest("[data-preset]");if(n&&e.contains(n)){try{x.name=n.dataset.preset,x.preset=await w(`api/presets/${encodeURIComponent(x.name)}`),Ne(e)}catch(a){d(a.message,!0)}return}let r=t.target.closest("[data-act]")?.dataset.act;if(r==="preset-import")try{let a=await be();if(!a)return;let s=await xe(a),o=String(s?.name||a.name.replace(/\.json$/i,"")||"导入预设").trim();if(x.list?.some(c=>c.name===o)&&!confirm(`预设「${o}」已存在，覆盖？`))return;let p=await $("api/presets/import",{name:o,data:s});x.name=p.name||o,x.preset=await w(`api/presets/${encodeURIComponent(x.name)}`),await P(e),d(`预设「${x.name}」已导入`)}catch(a){d(`导入预设失败：${a.message}`,!0)}if(r==="preset-export"&&x.name)try{await A(`api/presets/${encodeURIComponent(x.name)}/export`,ge(x.name,"preset"))}catch(a){d(`导出预设失败：${a.message}`,!0)}if(r==="preset-new"){let a=prompt("预设名称");if(!a||!a.trim())return;try{let s=await $("api/presets",{name:a.trim(),preset:{}});x.name=s.name||a.trim(),x.preset=await w(`api/presets/${encodeURIComponent(x.name)}`),await P(e),d("预设已创建")}catch(s){d(s.message,!0)}}if(r==="preset-save"&&x.name)try{let a=B(e,'[data-role="preset-json"]')||"{}",s=JSON.parse(a);if(!s||typeof s!="object"||Array.isArray(s))throw new Error("预设必须是对象");x.preset=await T(`api/presets/${encodeURIComponent(x.name)}`,s),await P(e),d("预设已保存")}catch(a){d(a.message,!0)}if(r==="preset-delete"&&x.name){if(!confirm(`删除预设「${x.name}」？`))return;try{await k("DELETE",`api/presets/${encodeURIComponent(x.name)}`),x.name="",x.preset=null,await P(e),d("预设已删除")}catch(a){d(a.message,!0)}}}))}var g={list:[],id:"",group:null};function Ce(e){let t=g.list||[],n=t.length?t.map(a=>`
      <button class="bsx-row ${a.id===g.id?"active":""}" type="button" data-group="${i(a.id)}">
        <span class="bsx-avatar">${i(R(a.name))}</span>
        <span class="bsx-row-text"><b>${i(a.name||a.id)}</b><small>${i(String((a.members||[]).length))} 位成员 · ${i(a.world_id||"无世界")}</small></span>
      </button>`).join(""):V("还没有群像"),r=g.group?`
      <div class="bsx-detail-head">
        <div><h3>${i(g.group.name||g.id)}</h3><span class="sub">群像 · ${i(g.id)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="group-import">导入群像</button>
          <button class="bsx-btn" type="button" data-act="group-export">导出群像</button>
          <button class="bsx-btn danger" type="button" data-act="group-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="group-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">至少保留一位成员；成员是角色卡 id。群会话和聊天记录在舞台里管理。</p>
      <textarea class="bsx-json" id="bsx-group-json" name="group-json" aria-label="群像 JSON" data-role="group-json" spellcheck="false">${i(JSON.stringify(g.group,null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>群像</h3><span class="sub">选择左侧群像查看配置</span></div></div>';e.innerHTML=M({kicker:"Cast",title:"群像",count:`${t.length} 组`,rows:n,detail:r})}async function Q(e){e.innerHTML='<div class="bsx-loading">读取群像…</div>',g.list=await w("api/groups"),g.id&&!g.list.some(t=>t.id===g.id)&&(g.group=null),!g.group&&g.list.length&&(g.id=g.list[0].id,g.group=await w(`api/groups/${encodeURIComponent(g.id)}`)),Ce(e)}function at(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let n=t.target.closest("[data-group]");if(n&&e.contains(n)){try{g.id=n.dataset.group,g.group=await w(`api/groups/${encodeURIComponent(g.id)}`),Ce(e)}catch(a){d(a.message,!0)}return}let r=t.target.closest("[data-act]")?.dataset.act;if(r==="group-import")try{let a=await be();if(!a)return;let s=await xe(a),o=await $("api/groups/import",s);g.id=o.id||"",g.group=o,await Q(e),d(`群像「${o.name||o.id}」已导入`)}catch(a){d(`导入群像失败：${a.message}`,!0)}if(r==="group-export"&&g.id)try{await A(`api/groups/${encodeURIComponent(g.id)}/export`,ge(g.group?.name||g.id,"group"))}catch(a){d(`导出群像失败：${a.message}`,!0)}if(r==="group-save"&&g.id)try{let a=B(e,'[data-role="group-json"]')||"{}",s=JSON.parse(a);if(!s||typeof s!="object"||Array.isArray(s))throw new Error("群像必须是对象");if(!Array.isArray(s.members)||!s.members.length)throw new Error("群像至少需要一个成员");g.group=await T(`api/groups/${encodeURIComponent(g.id)}`,s),await Q(e),d("群像已保存")}catch(a){d(a.message,!0)}if(r==="group-delete"&&g.id){if(!confirm(`删除群像「${g.group?.name||g.id}」？群会话会一起删除。`))return;try{await k("DELETE",`api/groups/${encodeURIComponent(g.id)}`),g.id="",g.group=null,await Q(e),d("群像已删除")}catch(a){d(a.message,!0)}}}))}var L={quickReplies:[],regexRules:[]};function Oe(e){e.innerHTML=`
    <div class="bsx-two">
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>快捷回复</h3><span class="sub">${L.quickReplies.length} 条 · 填字或执行命令</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="quick-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / label / message / command / automation_id。command 为空时把 message 填进输入框；非空时按行执行：send / insert / regenerate / continue / swipe / toast / delay。automation_id 匹配世界书条目的 automationId 时，条目激活后自动执行。</p>
        <textarea class="bsx-json" id="bsx-quick-json" name="quick-json" aria-label="快捷回复 JSON" style="min-height:260px" data-role="quick-json" spellcheck="false">${i(JSON.stringify(L.quickReplies,null,2))}</textarea>
      </section>
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>正则规则</h3><span class="sub">${L.regexRules.length} 条 · 生成前后替换</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="regex-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / name / pattern / replacement / enabled / target。</p>
        <textarea class="bsx-json" id="bsx-regex-json" name="regex-json" aria-label="正则规则 JSON" style="min-height:260px" data-role="regex-json" spellcheck="false">${i(JSON.stringify(L.regexRules,null,2))}</textarea>
      </section>
    </div>`}async function nt(e){e.innerHTML='<div class="bsx-loading">读取快捷回复与正则…</div>';let[t,n]=await Promise.all([w("api/quick-replies"),w("api/regex-rules")]);L.quickReplies=t||[],L.regexRules=n||[],Oe(e)}function rt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let n=t.target.closest("[data-act]")?.dataset.act;if(n!=="quick-save"&&n!=="regex-save")return;let r=n==="quick-save";try{let a=B(e,`[data-role="${r?"quick":"regex"}-json"]`)||"[]",s=JSON.parse(a);if(!Array.isArray(s))throw new Error("必须是数组");await T(r?"api/quick-replies":"api/regex-rules",s),r?L.quickReplies=s:L.regexRules=s,Oe(e),d("已保存")}catch(a){d(a.message,!0)}}))}var ue={data:null};function st(e){let t=ue.data?.extensions||[],n=ue.data?.summary||{},r=t.length?t.map(a=>`
      <article class="bsx-ext ${a.enabled?"":"off"}">
        <header>
          <div><b>${i(a.label||a.id)}</b><br><code>${i(a.id)}</code> <span class="bsx-tag">${a.builtin?"内置":"外部"}</span></div>
          <button class="bsx-btn ${a.enabled?"":"primary"}" type="button" data-ext="${i(a.id)}" data-enabled="${a.enabled?"1":"0"}">${a.enabled?"停用":"启用"}</button>
        </header>
        <p>${i(a.description||"")}</p>
        <div class="meta">${(a.endpoints||[]).map(s=>`<span class="bsx-tag">${i(s)}</span>`).join("")}</div>
      </article>`).join(""):V("没有已注册扩展");e.innerHTML=`
    <div class="bsx-detail-head">
      <div><h3>扩展</h3><span class="sub">${i(String(n.enabled??""))} 启用 / ${i(String(n.total??t.length))} 总计 · 改动即时生效</span></div>
      <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="ext-reload">重新扫描 data/extensions</button></div>
    </div>
    <div class="bsx-ext-grid">${r}</div>`}async function me(e){e.innerHTML='<div class="bsx-loading">读取扩展…</div>',ue.data=await w("api/extensions"),st(e)}function it(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{if(t.target.closest("[data-act]")?.dataset.act==="ext-reload"){try{await $("api/extensions/reload",{}),await me(e),d("扩展清单已重新扫描")}catch(s){d(s.message,!0)}return}let r=t.target.closest("[data-ext]");if(!r||!e.contains(r))return;let a=r.dataset.enabled==="1";try{await $(`api/extensions/${encodeURIComponent(r.dataset.ext)}`,{enabled:!a}),await me(e),d(a?"扩展已停用":"扩展已启用")}catch(s){d(s.message,!0)}}))}var m={chats:[],selected:null,data:null,error:""};function ee(e){return`${e.kind}:${e.group_id||e.character_id||e.owner||""}:${e.chat_id||e.chat}`}function _e(e){return e?{kind:e.kind,owner:e.group_id||e.character_id||e.owner||"",chat:e.chat_id||e.chat,title:e.title||e.chat_id||e.chat}:null}function te(e,t=""){return e?e.kind==="group"?`api/groups/${encodeURIComponent(e.owner)}/chats/${encodeURIComponent(e.chat)}/state${t}`:`api/chats/${encodeURIComponent(e.owner)}/${encodeURIComponent(e.chat)}/state${t}`:""}function ot(){return m.chats.length?m.chats.map(e=>{let t=e.group_id||e.character_id||"";return`
      <button class="bsx-row ${m.selected&&ee(e)===ee(m.selected)?"active":""}" type="button"
        data-scene-kind="${i(e.kind)}" data-scene-owner="${i(t)}" data-scene-chat="${i(e.chat_id)}"
        data-scene-title="${i(e.title||e.chat_id)}">
        <span class="bsx-avatar">${i(R(e.owner_name||t))}</span>
        <span class="bsx-row-text"><b>${i(e.title||e.chat_id)}</b><small>${i(e.owner_name||t)} · ${i(e.chat_id)}</small></span>
      </button>`}).join(""):V("还没有可编辑的会话，先在舞台里聊一句")}function N(e,t,n,r,{type:a="text",textarea:s=!1}={}){let o=`belief-${t}-${Math.random().toString(36).slice(2,8)}`,p=s?`<textarea id="${o}" data-belief-key="${i(t)}" rows="2">${i(r||"")}</textarea>`:`<input id="${o}" data-belief-key="${i(t)}" type="${i(a)}" value="${i(r??"")}" autocomplete="off" />`;return`<div class="bsx-field"><label for="${o}">${i(n)}</label>${p}</div>`}function Ie(e={}){return`
    <article class="bsx-card" data-belief>
      <header><b>角色认知</b><button class="bsx-btn danger" type="button" data-act="belief-del">移除</button></header>
      <div class="bsx-grid">
        ${N(e,"actor_id","持有者 id",e.actor_id)}
        ${N(e,"target_id","认知对象 id",e.target_id)}
        ${N(e,"attitude","态度",e.attitude,{textarea:!0})}
        ${N(e,"trust","信任 -100…100",e.trust??0,{type:"number"})}
      </div>
      ${N(e,"knows","认为对方知道（逗号分隔）",(e.knows||[]).join("，"))}
      ${N(e,"notes","备注",e.notes,{textarea:!0})}
    </article>`}function ct(e){let t=Array.isArray(e.causal)?e.causal:[],n=Array.isArray(e.offscreen)?e.offscreen:[],r=Array.isArray(e.plans)?e.plans:[],a=c=>c.kind==="reaction"?`${c.from||"?"} → ${c.to||"?"}`:c.source==="director"||c.kind==="director"?"导演调度":"玩家 → 在场",s=t.length?t.slice().reverse().map(c=>`<li><b>第 ${i(c.turn)} 拍</b> <span class="sub">${i(a(c))}</span> · 因：${i(c.cause||"—")} → 果：${i(c.effect||"未落地")} <span class="sub">${c.status==="open"?"待续":"已闭合"}</span></li>`).join(""):'<li class="bsx-note">还没有因果记录；下一拍生成后自动积累。</li>',o=n.length?n.slice().reverse().map(c=>`<li><b>${i(c.name||"?")}</b> · ${i(c.action||"—")}${c.intent?` → 打算：${i(c.intent)}`:""}</li>`).join(""):'<li class="bsx-note">导演还没有写角色暗线；打开导演后，没开口的角色也会推进自己的事。</li>',p=r.length?r.map(c=>`<li><b>${i(c.name||"?")}</b> · 目标：${i(c.goal||"—")} · 这一步：${i(c.current_step||"—")}${c.blocker?` · 卡点：${i(c.blocker)}`:""} <span class="sub">${i(c.status||"active")} · 第 ${i(c.updated_turn)} 拍</span></li>`).join(""):'<li class="bsx-note">还没有角色计划；导演写出暗线后会自动沉淀。</li>';return`<div class="bsx-card" style="margin-bottom:10px">
    <header><b>因果链 · 暗线 · 计划</b><span class="sub">只读 · 存在聊天 header</span></header>
    <div class="bsx-grid">
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">最近因果</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${s}</ul></div>
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">角色暗线</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${o}</ul></div>
      <div style="grid-column:1/-1"><div class="bsx-detail-head"><h3 style="font-size:14px">角色当前计划</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${p}</ul></div>
    </div>
  </div>`}function dt(){if(!m.selected)return V("从左侧选择一个会话");if(m.error)return`<div class="bsx-error">${i(m.error)}</div>`;if(!m.data)return'<div class="bsx-loading">读取本场状态…</div>';let e=m.data.scene||{},t=Number.isFinite(Number(e.day))&&e.day!==null&&e.day!==""?e.day:"",n=m.data.beliefs||[];return`
    <div class="bsx-detail-head">
      <div><h3>${i(m.selected.title||m.selected.chat)}</h3><span class="sub">${i(m.selected.kind==="group"?"群聊":"单聊")} · ${i(m.selected.owner)} / ${i(m.selected.chat)} · 只在生成本场时注入</span></div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="scene-refresh">重新读取</button>
        <button class="bsx-btn" type="button" data-act="scene-extract">从最近对话推断</button>
        <button class="bsx-btn primary" type="button" data-act="scene-save">保存本场状态</button>
      </div>
    </div>
    <div class="bsx-note">场景状态和角色认知存在聊天 header 里，会跟着分支、导出和恢复一起走。角色认知只注入对应角色自己的提示词。</div>
    ${ct(m.data)}
    <div class="bsx-card" style="margin-bottom:10px">
      <header><b>场景图</b><button class="bsx-btn" type="button" data-act="scene-image">${e.image_url?"重新生成":"按本场状态生成"}</button></header>
      ${e.image_url?`<img src="${i(q(e.image_url))}" alt="本场场景图" style="width:100%;border-radius:8px;display:block" />`:'<p class="bsx-note" style="margin:0">还没有场景图。生成时会读取故事日、时段、地点、在场、最近事件和补充，不需要再写提示词。</p>'}
    </div>
    <form class="bsx-form" data-scene-form autocomplete="off">
      <div class="bsx-grid">
        ${h("故事日","scene-day",e.day??"",{type:"number"})}
        ${h("时段","scene-time",e.time_of_day||"",{placeholder:"傍晚 / 深夜 / 清晨"})}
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
      <div class="bsx-cards" data-beliefs>${n.length?n.map(Ie).join(""):'<div class="bsx-empty">还没有角色认知</div>'}</div>
    </form>`}function D(e){e.innerHTML=M({kicker:"World · Scene",title:"场景状态",count:`${m.chats.length} 个会话`,rows:ot(),detail:dt()})}async function lt(e){e.innerHTML='<div class="bsx-loading">读取会话…</div>';let t=await w("api/chats/recent?limit=100");m.chats=(Array.isArray(t)?t:[]).filter(n=>n.kind==="character"||n.kind==="group"),m.selected&&(m.selected=_e(m.chats.find(n=>ee(n)===ee(m.selected)))),!m.selected&&m.chats.length&&(m.selected=_e(m.chats[0])),m.data=null,m.error="",D(e),m.selected&&await X(e,m.selected)}async function X(e,t){m.error="",m.data=null,D(e);try{m.data=await w(te(t))}catch(n){m.error=n.message||String(n)}D(e)}function C(e,t){return e.querySelector(`[name="${t}"]`)?.value?.trim()||""}function Ee(e){return String(e||"").split(/[,，、\n]+/).map(t=>t.trim()).filter(Boolean)}function pt(e){return String(e||"").split(/\n+/).map(t=>t.trim()).filter(Boolean)}async function Ve(e){let t=e.querySelector("[data-scene-form]");if(!t||!m.selected)return!1;let n=C(t,"scene-day"),r=n===""?null:Number(n);if(r!==null&&!Number.isFinite(r))return d("故事日必须是数字",!0),!1;let a=[...t.querySelectorAll("[data-belief]")].map(o=>{let p=y=>o.querySelector(`[data-belief-key="${y}"]`)?.value??"",c=Number(p("trust"));return{actor_id:String(p("actor_id")).trim(),target_id:String(p("target_id")).trim(),attitude:String(p("attitude")).trim(),trust:Number.isFinite(c)?c:0,knows:Ee(p("knows")),notes:String(p("notes")).trim()}}).filter(o=>o.actor_id&&o.target_id),s={scene:{day:r,time_of_day:C(t,"scene-time"),location:C(t,"scene-location"),present:Ee(C(t,"scene-present")),recent_events:pt(C(t,"scene-events")),notes:C(t,"scene-notes"),image_url:m.data?.scene?.image_url??null},beliefs:a};try{return m.data=await k("PUT",te(m.selected),s),m.error="",D(e),d("本场状态已保存"),!0}catch(o){return d(o.message,!0),!1}}function ut(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let n=t.target.closest("[data-scene-kind]");if(n){let a=n.dataset.sceneKind,s=n.dataset.sceneOwner,o=n.dataset.sceneChat,p=n.dataset.sceneTitle||o;m.selected={kind:a,owner:s,chat:o,title:p},await X(e,m.selected);return}let r=t.target.closest("[data-act]")?.dataset.act;if(r==="scene-refresh"){m.selected&&await X(e,m.selected);return}if(r==="belief-add"){let a=e.querySelector("[data-beliefs]");if(!a)return;a.querySelector(".bsx-empty")&&(a.innerHTML=""),a.insertAdjacentHTML("beforeend",Ie());return}if(r==="belief-del"){t.target.closest("[data-belief]")?.remove();return}if(r==="scene-extract"){if(!m.selected)return;let a=t.target.closest("[data-act]");a&&(a.disabled=!0);try{m.data=await k("POST",te(m.selected,"/extract"),{limit:20}),m.error="",D(e),d("已推断，确认后点保存")}catch(s){d(s.message,!0)}finally{a?.isConnected&&(a.disabled=!1)}return}if(r==="scene-image"){if(!m.selected)return;let a=t.target.closest("[data-act]");a&&(a.disabled=!0);try{if(!await Ve(e))return;d("正在按本场状态生成场景图…");let s=await k("POST",te(m.selected,"/image"),{});d(s.url?"场景图已生成并写回本场状态":"场景图已生成"),await X(e,m.selected)}catch(s){d(`生成场景图失败：${s.message}`,!0)}finally{a?.isConnected&&(a.disabled=!1)}return}r==="scene-save"&&await Ve(e)}))}var He=[["neutral","平静"],["smile","微笑"],["laugh","大笑"],["shy","害羞"],["sad","难过"],["angry","生气"],["surprised","惊讶"],["thinking","思考"],["sleepy","困倦"],["smug","得意"]],Y={hair:"#f2a7c3",eye:"#6ec8ff",skin:"#ffe6d8",outfit:"#3a3f5c",accent:"#ff7aa2"},l={sets:[],cards:[],selectedId:"",imageReady:!1,imageModel:"",busy:!1,error:"",notice:""};function F(e,t=""){return`api/characters/${encodeURIComponent(e)}/expressions${t}`}function I(){return l.sets.find(e=>e.character_id===l.selectedId)||null}function mt(){return l.cards.find(e=>e.id===l.selectedId)||null}function Je(e){return(e?.items||[]).filter(t=>t.url).length}function Te(e,t){return/^#[0-9a-fA-F]{6}$/.test(String(e||""))?String(e):t}function bt(){return l.cards.length?l.cards.map(e=>{let t=l.sets.find(r=>r.character_id===e.id),n=Je(t);return`
      <button class="bsx-row ${e.id===l.selectedId?"active":""}" type="button" data-expression-id="${i(e.id)}">
        <span class="bsx-avatar">${i((e.name||"角").slice(0,1))}</span>
        <span class="bsx-row-text"><b>${i(e.name||e.id)}</b><small>${n}/10 张表情</small></span>
      </button>`}).join(""):'<div class="bsx-empty">还没有角色，先去角色库建一个。</div>'}function xt(e){let t={...Y,...e?.palette||{}},n=(r,a)=>`
    <label class="expr-color">
      <span>${a}</span>
      <input type="color" data-palette="${r}" value="${Te(t[r],Y[r])}">
      <code>${i(Te(t[r],Y[r]))}</code>
    </label>`;return`
    <div class="expr-palette">
      ${n("hair","发色")}
      ${n("eye","瞳色")}
      ${n("skin","肤色")}
      ${n("outfit","衣服")}
      ${n("accent","点缀")}
      <label class="expr-color">
        <span>发型</span>
        <select data-hair-style>
          ${["bob","long","twin"].map(r=>`<option value="${r}" ${e?.hair_style===r?"selected":""}>${r==="bob"?"短发":r==="long"?"长发":"双马尾"}</option>`).join("")}
        </select>
        <code>SVG 同款</code>
      </label>
    </div>`}function gt(e,t){let n=e.emotion,r=e.label||He.find(([s])=>s===n)?.[1]||n,a=e.url?q(e.url):"";return`
    <article class="expr-card ${l.busy?"busy":""}" data-emotion="${n}">
      <div class="expr-thumb">
        ${a?`<img src="${i(a)}" alt="${i(r)}">`:"<span>未生成</span>"}
        <em>${i(r)}</em>
      </div>
      <div class="expr-meta"><b>${i(r)}</b><small>${i(n)}${e.source?` · ${i(e.source)}`:""}</small></div>
      <div class="expr-actions">
        <button type="button" data-act="expr-one-svg" ${l.busy?"disabled":""}>SVG</button>
        <button type="button" data-act="expr-one-image" ${l.busy||!l.imageReady?"disabled":""}>模型</button>
        <button type="button" data-act="expr-upload" ${l.busy?"disabled":""}>上传</button>
        ${a?`<button type="button" data-act="expr-clear" ${l.busy?"disabled":""}>清空</button>`:""}
      </div>
      <input type="file" data-expr-file accept="image/png,image/jpeg,image/webp" hidden>
    </article>`}function ft(){let e=mt(),t=I();if(!e)return'<div class="bsx-empty">左侧选一个角色，开始做表情差分。</div>';let n=new Map((t?.items||[]).map(s=>[s.emotion,s])),r=He.map(([s,o])=>n.get(s)||{emotion:s,label:o,url:null}),a=Je(t);return`
    <div class="bsx-detail-head">
      <div>
        <h3>${i(e.name||e.id)}</h3>
        <span class="sub">${a}/10 张 · ${l.imageReady?`生图服务 ${i(l.imageModel||"已配置")}`:"未配置图像服务，当前只用代码 SVG"}</span>
      </div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="expr-save" ${l.busy?"disabled":""}>保存配色</button>
        <button class="bsx-btn primary" type="button" data-act="expr-missing" ${l.busy?"disabled":""}>补齐 SVG</button>
        <button class="bsx-btn" type="button" data-act="expr-redraw" ${l.busy?"disabled":""}>重绘 SVG</button>
        <button class="bsx-btn" type="button" data-act="expr-image" ${l.busy||!l.imageReady?"disabled":""}>模型补缺</button>
      </div>
    </div>
    ${l.error?`<div class="bsx-error" style="margin-bottom:10px">${i(l.error)}</div>`:""}
    ${l.busy?'<div class="expr-busy">正在生成，十张图会逐张落盘，不要关页面。</div>':""}
    <div class="bsx-note">
      默认走自建 SVG 工作流：不依赖模型、十张图同一套发型与配色，适合先把角色立住。
      配了 OpenAI 兼容生图端点后，可逐张“模型”重绘；重绘结果会替换该情绪，失败不会清掉旧图。
    </div>
    <form data-expr-palette autocomplete="off">${xt(t)}</form>
    <div class="expr-grid">${r.map(s=>gt(s,e)).join("")}</div>`}function E(e){e.innerHTML=M({kicker:"People · Expressions",title:"表情差分",count:`${l.cards.length} 个角色`,rows:bt(),detail:ft()})}async function yt(e){e.innerHTML='<div class="bsx-loading">读取表情集…</div>',l.error="",l.notice="";try{let[t,n,r]=await Promise.all([w("api/expressions"),w("api/characters"),w("api/settings").catch(()=>null)]);l.sets=Array.isArray(t)?t:[],l.cards=Array.isArray(n)?n:[],l.imageReady=!!r?.services?.image,l.imageModel=r?.services?.image_model||"",l.cards.some(a=>a.id===l.selectedId)||(l.selectedId=l.cards[0]?.id||"")}catch(t){l.error=t.message||String(t),e.innerHTML=Re(t);return}E(e)}function qe(e){let t=I(),n={};return e.querySelectorAll("[data-palette]").forEach(r=>{let a=r.dataset.palette;a&&(n[a]=r.value)}),{palette:{...Y,...t?.palette||{},...n},hair_style:B(e,"[data-hair-style]")||t?.hair_style||"bob"}}function ae(e){if(!e?.character_id)return;let t=l.sets.findIndex(n=>n.character_id===e.character_id);t>=0?l.sets[t]=e:l.sets.push(e)}function ne(){window.dispatchEvent(new CustomEvent("dimworld:expressions-changed"))}async function ht(e){let t=I();if(!t||l.busy)return;let n=qe(e);l.busy=!0,E(e);try{let r=await w(F(t.character_id)),a=await k("PUT",F(t.character_id),{palette:n.palette,hair_style:n.hair_style,items:r.items||[]});ae(a),l.notice="配色已保存",l.error="",ne(),d("配色已保存")}catch(r){l.error=r.message||String(r),d(l.error,!0)}finally{l.busy=!1,e.isConnected&&E(e)}}async function U(e,t,n){let r=I();if(!r||l.busy)return;let a=qe(e);l.busy=!0,l.error="",E(e);try{let s=await k("POST",F(r.character_id,"/generate"),{...t,...a});ae(s),l.notice=n,ne(),d(n)}catch(s){l.error=s.message||String(s),d(l.error,!0)}finally{l.busy=!1,e.isConnected&&E(e)}}async function wt(e,t){let n=I();if(!(!n||l.busy||!t)){l.busy=!0,l.error="",E(e);try{let r=await k("DELETE",F(n.character_id,`/${encodeURIComponent(t)}`));ae(r),l.notice="已清空",ne(),d("已清空该表情")}catch(r){l.error=r.message||String(r),d(l.error,!0)}finally{l.busy=!1,e.isConnected&&E(e)}}}async function vt(e,t,n){let r=I();if(!(!r||!n||l.busy)){if(n.size>8*1024*1024){d("图片不能超过 8 MB",!0);return}if(!["image/png","image/jpeg","image/webp"].includes(n.type)){d("只支持 PNG / JPEG / WebP，SVG 请用代码生成",!0);return}l.busy=!0,l.error="",E(e);try{let a=await fetch(S(F(r.character_id,`/${encodeURIComponent(t)}/upload`)),_({method:"POST",headers:{"content-type":n.type},body:n}));if(!a.ok){let s=`${a.status} ${a.statusText}`;try{s=(await a.json()).error||s}catch{}throw new Error(s)}ae(await a.json()),l.notice="上传完成",ne(),d("上传完成")}catch(a){l.error=a.message||String(a),d(l.error,!0)}finally{l.busy=!1,e.isConnected&&E(e)}}}function $t(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("submit",t=>t.preventDefault()),e.addEventListener("click",async t=>{let n=t.target.closest("[data-expression-id]");if(n){if(l.busy){d("正在生成，稍等再切角色",!0);return}l.selectedId=n.dataset.expressionId,l.error="",l.notice="",E(e);return}let a=t.target.closest("[data-act]")?.dataset.act;if(!a)return;if(a==="expr-save"){await ht(e);return}if(a==="expr-missing"){await U(e,{engine:"svg",overwrite:!1},"已补齐缺失的 SVG 表情");return}if(a==="expr-redraw"){await U(e,{engine:"svg",overwrite:!0},"十张 SVG 已重绘");return}if(a==="expr-image"){await U(e,{engine:"image",overwrite:!1},"模型已补齐缺失表情");return}let s=t.target.closest("[data-emotion]"),o=s?.dataset.emotion;if(a==="expr-one-svg"){await U(e,{engine:"svg",overwrite:!0,emotions:[o]},"该表情已用 SVG 重绘");return}if(a==="expr-one-image"){await U(e,{engine:"image",overwrite:!0,emotions:[o]},"该表情已用模型重绘");return}if(a==="expr-upload"){s?.querySelector("[data-expr-file]")?.click();return}a==="expr-clear"&&await wt(e,o)}),e.addEventListener("change",async t=>{let n=t.target.closest("[data-expr-file]");if(!n)return;let r=n.closest("[data-emotion]"),a=n.files?.[0];n.value="",a&&r&&await vt(e,r.dataset.emotion,a)}))}var kt=e=>({characters:e.querySelector("#panel-characters"),expressions:e.querySelector("#panel-expressions"),worlds:e.querySelector("#panel-worlds"),memory:e.querySelector("#panel-memory"),scene:e.querySelector("#panel-scene"),presets:e.querySelector("#panel-presets"),groups:e.querySelector("#panel-groups"),actions:e.querySelector("#panel-actions"),extensions:e.querySelector("#panel-extensions")}),Le={characters:pe,expressions:yt,worlds:z,memory:O,scene:lt,presets:P,groups:Q,actions:nt,extensions:me},St={characters:We,expressions:$t,worlds:Qe,memory:et,scene:ut,presets:tt,groups:at,actions:rt,extensions:it};function Jt(e,{tab:t="characters",onTabChange:n}={}){if(!e)throw new Error("mountBackstage: root is required");De();let r=kt(e);for(let[o,p]of Object.entries(r)){if(!p)throw new Error(`mountBackstage: missing panel-${o}`);St[o](p)}let a={tab:r[t]?t:"characters"};function s(o){let p=r[o]?o:"characters";a.tab=p;let c=r[p];if(!c)return p;e.querySelectorAll("[data-tab]").forEach(j=>{j.classList.toggle("active",j.dataset.tab===p)}),Object.entries(r).forEach(([j,ye])=>{ye&&(ye.hidden=j!==p)});let y=e.querySelector(`[data-tab="${p}"] span`)?.textContent?.trim()||e.querySelector(`[data-tab="${p}"]`)?.textContent?.trim()||"",v=e.querySelector("#crumb");return v&&(v.textContent=y),n?.(p),Promise.resolve(Le[p](c)).catch(j=>{c.innerHTML=Re(j),d(j.message,!0)}),p}return e.querySelectorAll("[data-tab]").forEach(o=>{o.addEventListener("click",()=>s(o.dataset.tab))}),w("api/server").then(o=>{let p=e.querySelector("#serverModel"),c=e.querySelector("#serverData");p&&(p.textContent=o.model||"—"),c&&(c.textContent=o.data_dir||"—")}).catch(o=>console.warn("后台 server 信息读取失败",o)),w("api/settings").then(o=>{let p=e.querySelector("#providerName"),c=e.querySelector("#tokenizerName");p&&(p.textContent=se(o.provider,o.api_base)),c&&(c.textContent=o.services?.embedding_model||"hash")}).catch(o=>console.warn("后台 settings 信息读取失败",o)),s(a.tab),{setTab:s,getTab:()=>a.tab,reload:()=>{let o=r[a.tab];return o?Le[a.tab](o):Promise.resolve()}}}export{Jt as mountBackstage};
