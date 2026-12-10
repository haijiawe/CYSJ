var Pe=(()=>{let e=location.pathname.replace(/\/[^/]*$/,"");return e==="/"?"":e.replace(/\/$/,"")})();function g(e){if(e instanceof Error)return e.message;if(typeof e=="string")return e;try{return JSON.stringify(e)}catch{return String(e)}}function E(e){return`${Pe}/${e}`.replace(/\/{2,}/g,"/")}var W="dimworld_token";(()=>{try{let e=new URL(location.href),t=e.searchParams.get("token");if(!t||!t.trim())return;localStorage.setItem(W,t.trim()),e.searchParams.delete("token"),history.replaceState(null,"",`${e.pathname}${e.search}${e.hash}`)}catch{}})();function A(){try{return localStorage.getItem(W)||""}catch{return""}}function _(e={}){let t=A();if(!t)return e;let a=new Headers(e.headers||{});return a.set("x-dimworld-token",t),{...e,headers:a}}function qe(){try{localStorage.removeItem(W)}catch{}}function re(){let e=window.prompt("这个服务开启了访问令牌校验。请输入访问令牌（启动参数 --token 或环境变量 DIMWORLD_TOKEN）：");if(!e||!e.trim())return!1;try{localStorage.setItem(W,e.trim())}catch{}return!0}function J(e){let t=E(e),a=A();if(!a)return t;let s=t.includes("?")?"&":"?";return`${t}${s}token=${encodeURIComponent(a)}`}async function P(e,t=""){let a=/^https?:\/\//i.test(e)?e:E(e),s=new URL(a,location.href).origin===location.origin,r=s?_():{},n=await fetch(a,r);if(n.status===401&&s){if(!A()&&!re())throw new Error("需要访问令牌");n=await fetch(a,_())}if(!n.ok){let $=`${n.status} ${n.statusText}`;try{let x=await n.json();typeof x.error=="string"&&x.error&&($=x.error)}catch{}throw new Error($)}let i=await n.blob(),d=URL.createObjectURL(i),c=document.createElement("a");c.href=d,c.download=t||"",c.rel="noopener",document.body.append(c),c.click(),c.remove(),setTimeout(()=>URL.revokeObjectURL(d),6e4)}typeof document<"u"&&document.addEventListener("click",e=>{let t=e.target;if(!(t instanceof Element))return;let a=t.closest("a[href]");if(!a||a.target==="_blank"||a.hasAttribute("data-no-fetch"))return;let s;try{s=new URL(a.href,location.href)}catch{return}s.origin===location.origin&&/\/(export|download)(\/|$)/.test(s.pathname)&&(e.preventDefault(),P(s.href,a.getAttribute("download")||"").catch(r=>l(`下载失败：${g(r)}`,!0)))},!0);async function Ue(e,t={}){let a=await fetch(E(e),_(t));return a.status!==401||!A()&&!re()||(a=await fetch(E(e),_(t)),a.status!==401)||(qe(),!re())?a:fetch(E(e),_(t))}async function ye(e,t={}){let a=await Ue(e,t);if(!a.ok){let s=`${a.status} ${a.statusText}`;try{let r=await a.json();typeof r.error=="string"&&r.error&&(s=r.error)}catch{}throw new Error(s)}return{data:await a.json(),response:a}}async function v(e,t={}){return(await ye(e,t)).data}function ve(e,t,a){let s=new Headers(a.headers||{});return s.has("content-type")||s.set("content-type","application/json"),{...a,method:e,headers:s,body:JSON.stringify(t??{})}}function k(e,t=void 0,a={}){return v(e,ve("POST",t,a))}function R(e,t=void 0,a={}){return v(e,ve("PUT",t,a))}function K(e){return String(e??"").replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;").replace(/'/g,"&#39;")}document.addEventListener("error",e=>{let t=e.target;if(!(t instanceof HTMLImageElement)||!t.classList.contains("avatar")&&!t.classList.contains("msg-avatar"))return;t.hidden=!0;let a=t.nextElementSibling;a instanceof HTMLElement&&a.classList.contains("avatar-fallback")&&(a.hidden=!1)},!0);var G={openai:"OpenAI",deepseek:"DeepSeek",moonshot:"Moonshot",openrouter:"OpenRouter",mistralai:"Mistral",groq:"Groq",xai:"xAI",fireworks:"Fireworks",siliconflow:"SiliconFlow",custom:"自定义 / 本地",claude:"Anthropic Claude",makersuite:"Google Gemini","text-generation-webui":"Text Generation WebUI",koboldai:"KoboldAI"};function se(e,t=""){let a=String(e||"").trim().toLowerCase(),s=String(t||"").trim();return a==="custom"||a==="openai"&&s&&!/^https:\/\/api\.openai\.com(?:\/|$)/i.test(s)?G.custom:G[a]||String(e||"")||G.custom}var he=0;function l(e,t=!1){let a=document.getElementById("toast");a&&(a.textContent=e,a.classList.toggle("error",t),a.hidden=!1,clearTimeout(he),he=setTimeout(()=>{a.hidden=!0},t?4200:2400))}var o=K,ze=`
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
`;function De(){if(document.getElementById("backstageRuntimeStyle"))return;let e=document.createElement("style");e.id="backstageRuntimeStyle",e.textContent=ze,document.head.append(e)}async function S(e,t,a){let s={},r={method:e,headers:s};a!==void 0&&(s["content-type"]="application/json",r.body=JSON.stringify(a));let n=await fetch(E(t),_(r));if(!n.ok){let i=`${n.status} ${n.statusText}`;try{i=(await n.json()).error||i}catch{}throw new Error(i)}return n.status===204?null:n.json()}function j({kicker:e,title:t,count:a,rows:s,detail:r}){return`
    <div class="bsx">
      <aside class="bsx-list">
        <div class="bsx-head">
          <div><div class="eyebrow">${o(e)}</div><h2>${o(t)}</h2></div>
          <div class="bsx-count">${o(a)}</div>
        </div>
        <div class="bsx-rows">${s}</div>
      </aside>
      <section class="bsx-detail">${r}</section>
    </div>`}function y(e,t,a,{textarea:s=!1,rows:r=3,type:n="text",placeholder:i=""}={}){let d=o(a??""),c=`bsx-${t}`;return s?`<div class="bsx-field"><label for="${c}">${o(e)}</label><textarea id="${c}" name="${o(t)}" rows="${r}">${d}</textarea></div>`:`<div class="bsx-field"><label for="${c}">${o(e)}</label><input id="${c}" name="${o(t)}" type="${o(n)}" value="${d}" placeholder="${o(i)}" autocomplete="off" /></div>`}function ie(e){let t=Number(e);return!Number.isFinite(t)||t<=0?"—":new Date(t).toLocaleString("zh-CN",{hour12:!1})}function be(){return new Promise(e=>{let t=document.createElement("input");t.type="file",t.accept="application/json,.json",t.hidden=!0,t.addEventListener("change",()=>{let a=t.files?.[0]||null;t.remove(),e(a)}),t.addEventListener("cancel",()=>{t.remove(),e(null)}),document.body.appendChild(t),t.click()})}async function ge(e){let t=await e.text();try{return JSON.parse(t)}catch(a){throw new Error(`JSON 解析失败：${g(a)}`)}}function xe(e,t){return`${String(e||"").trim().replace(/[\\/:*?"<>|]+/g,"-").slice(0,80)||t}.json`}function F(e,t){let a=e.querySelector(t);return a instanceof HTMLInputElement||a instanceof HTMLTextAreaElement||a instanceof HTMLSelectElement?a.value:""}function L(e){return`<div class="bsx-empty">${o(e)}</div>`}function Re(e){return`<div class="bsx-error">读取失败：${o(g(e))}</div>`}function H(e){return Array.from(String(e||"?").trim())[0]||"?"}function fe(e){let t=J(`api/characters/${encodeURIComponent(e)}/avatar`);return`${t}${t.includes("?")?"&":"?"}v=${Date.now()}`}function $e(e){return String(e||"").split(/\r?\n/).map(t=>t.trim()).filter(Boolean)}function oe(e,t){let a=String(e||"").trim();if(!a)return t;try{return JSON.parse(a)}catch(s){throw new Error(`JSON 格式错误：${g(s)}`)}}var ce=["alloy","echo","fable","onyx","nova","shimmer"];function Be(e){let t=e&&!ce.includes(e)?[e,...ce]:ce;return['<option value="">跟随全局</option>'].concat(t.map(a=>`<option value="${a}"${a===e?" selected":""}>${a}</option>`)).join("")}async function Fe(e){if(!e||!/^image\//.test(e.type))throw new Error("请选择图片文件");let t=URL.createObjectURL(e);try{let a=await new Promise((c,$)=>{let x=new Image;x.onload=()=>c(x),x.onerror=()=>$(new Error("图片读取失败")),x.src=t}),r=Math.min(1,1024/Math.max(a.naturalWidth,a.naturalHeight)),n=document.createElement("canvas");n.width=Math.max(1,Math.round(a.naturalWidth*r)),n.height=Math.max(1,Math.round(a.naturalHeight*r));let i=n.getContext("2d");if(!i)throw new Error("浏览器无法处理图片");i.drawImage(a,0,0,n.width,n.height);let d=await new Promise(c=>n.toBlob(c,"image/png"));if(!d)throw new Error("图片转 PNG 失败");return d}finally{URL.revokeObjectURL(t)}}var p={list:[],card:null,selected:""};function Ge(e){let t=!e.id,a=e.has_avatar&&e.id?`<img src="${o(fe(e.id))}" alt="">`:o(H(e.name));return`
    <form class="bsx-form" data-form="character" autocomplete="off">
      <div class="bsx-detail-head">
        <div><h3>${o(t?"新角色":e.name||"未命名")}</h3><span class="sub">${o(t?"保存后写入角色库":`ID · ${e.id}`)}</span></div>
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
          <small>${t?"先保存角色，再上传头像。":"支持 PNG/JPEG/WebP，浏览器会转成 1024 以内的 PNG；上传后聊天头像优先用主头像，清空后回到表情差分。"}</small>
          <div class="bsx-avatar-actions">
            <button class="bsx-btn" type="button" data-act="char-avatar-pick" ${t?"disabled":""}>选择图片</button>
            <button class="bsx-btn danger" type="button" data-act="char-avatar-clear" ${e.has_custom_avatar&&!t?"":"hidden"}>恢复默认</button>
          </div>
        </div>
        <input type="file" data-role="char-avatar-input" accept="image/png,image/jpeg,image/webp" hidden>
      </div>
      <div class="bsx-grid">
        ${y("名称","name",e.name)}
        ${y("创作者","creator",e.creator)}
        ${y("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
        ${y("版本","character_version",e.character_version)}
        <div class="bsx-field"><label for="bsx-character-voice">朗读音色</label><select id="bsx-character-voice" name="voice">${Be(e.voice||"")}</select></div>
      </div>
      ${y("描述","description",e.description,{textarea:!0,rows:4})}
      ${y("人格","personality",e.personality,{textarea:!0,rows:3})}
      ${y("场景","scenario",e.scenario,{textarea:!0,rows:3})}
      ${y("开场白","first_mes",e.first_mes,{textarea:!0,rows:3})}
      ${y("备选开场（每行一条）","alternate_greetings_text",(e.alternate_greetings||[]).join(`
`),{textarea:!0,rows:3})}
      ${y("群专用开场（每行一条）","group_only_greetings_text",(e.group_only_greetings||[]).join(`
`),{textarea:!0,rows:3})}
      ${y("对话示例","mes_example",e.mes_example,{textarea:!0,rows:4})}
      ${y("作者注","creator_notes",e.creator_notes,{textarea:!0,rows:3})}
      ${y("系统提示","system_prompt",e.system_prompt,{textarea:!0,rows:3})}
      ${y("后置指令","post_history_instructions",e.post_history_instructions,{textarea:!0,rows:3})}
      ${y("内嵌世界书 JSON（entries 数组）","character_book_json",e.character_book?JSON.stringify(e.character_book,null,2):"",{textarea:!0,rows:4})}
      ${y("正则脚本 JSON 数组（find / replace / enabled / placement）","regex_scripts_json",JSON.stringify(e.regex_scripts||[],null,2),{textarea:!0,rows:4})}
      ${y("深度提示 JSON（depth / prompt / role）","depth_prompt_json",e.depth_prompt?JSON.stringify(e.depth_prompt,null,2):"",{textarea:!0,rows:3})}
    </form>`}function le(e){let t=p.list||[],a=t.length?t.map(r=>`
      <button class="bsx-row ${r.id===p.selected?"active":""}" type="button" data-char="${o(r.id)}">
        <span class="bsx-avatar" data-role="char-row-avatar">${r.has_avatar?`<img src="${o(fe(r.id))}" alt="">`:o(H(r.name))}</span>
        <span class="bsx-row-text"><b>${o(r.name||r.id)}</b><small>${o((r.tags||[]).slice(0,3).join(" · ")||r.id)}</small></span>
      </button>`).join(""):L("还没有角色"),s=p.card?Ge(p.card):'<div class="bsx-detail-head"><div><h3>角色库</h3><span class="sub">选择左侧角色，或新建一张卡</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="char-new">新建角色</button></div></div>';e.innerHTML=j({kicker:"Cast",title:"角色库",count:`${t.length} 张`,rows:a,detail:s})}function Ve(e,t,a,s=a){let r=o(H(p.card?.name||t)),n=a?`<img src="${o(fe(t))}" alt="">`:r,i=e.querySelector('[data-role="char-avatar-preview"]');i&&(i.innerHTML=n);for(let c of e.querySelectorAll("[data-char]")){if(c.dataset.char!==t)continue;let $=c.querySelector('[data-role="char-row-avatar"]');$&&($.innerHTML=n)}let d=e.querySelector('[data-act="char-avatar-clear"]');d&&(d.hidden=!s)}async function ue(e){if(e.innerHTML='<div class="bsx-loading">读取角色库…</div>',p.list=await v("api/characters"),p.card&&!p.list.some(t=>t.id===p.card.id)&&(p.card=null),!p.card&&p.list.length&&(p.selected=p.list[0].id,p.card=await v(`api/characters/${encodeURIComponent(p.selected)}`)),p.card?.id){let t=p.list.find(a=>a.id===p.card.id);p.card.has_avatar=!!t?.has_avatar,p.card.has_custom_avatar=!!t?.has_custom_avatar}le(e)}function We(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,s=a.closest("[data-char]");if(s&&e.contains(s)){try{p.selected=s.dataset.char||"",p.card=await v(`api/characters/${encodeURIComponent(p.selected)}`),p.card.has_avatar=!!p.list?.find(n=>n.id===p.selected)?.has_avatar,p.card.has_custom_avatar=!!p.list?.find(n=>n.id===p.selected)?.has_custom_avatar,le(e)}catch(n){l(g(n),!0)}return}let r=a.closest("[data-act]")?.dataset.act;if(r==="char-avatar-pick"){e.querySelector('[data-role="char-avatar-input"]')?.click();return}if(r==="char-avatar-clear"&&p.card?.id){if(!confirm("恢复角色卡自带头像？当前上传的头像会被删除。"))return;try{await S("DELETE",`api/characters/${encodeURIComponent(p.card.id)}/avatar`),p.list=await v("api/characters");let n=p.list.find(i=>i.id===p.card.id);p.card.has_avatar=!!n?.has_avatar,p.card.has_custom_avatar=!1,Ve(e,p.card.id,p.card.has_avatar,!1),l("已恢复默认头像"),window.dispatchEvent(new CustomEvent("dimworld:character-avatar-changed",{detail:{id:p.card.id}}))}catch(n){l(g(n),!0)}return}if(r==="char-new"&&(p.selected="",p.card={name:"新角色",tags:[],has_avatar:!1,has_custom_avatar:!1},le(e),e.querySelector('input[name="name"]')?.focus()),r==="char-delete"&&p.card?.id){if(!confirm(`删除角色「${p.card.name||p.card.id}」？聊天记录会保留。`))return;try{await S("DELETE",`api/characters/${encodeURIComponent(p.card.id)}`),p.card=null,p.selected="",await ue(e),l("角色已删除")}catch(n){l(g(n),!0)}}}),e.addEventListener("change",async t=>{let a=t.target.closest('[data-role="char-avatar-input"]');if(!a)return;let s=a.files?.[0];a.value="",s&&await Ke(e,s)}),e.addEventListener("submit",async t=>{let a=t.target;if(a.dataset.form!=="character")return;t.preventDefault();let s=new FormData(a),r={...p.card};for(let n of["name","creator","character_version","description","personality","scenario","first_mes","mes_example","creator_notes","system_prompt","post_history_instructions"])r[n]=String(s.get(n)??"");r.tags=String(s.get("tags")||"").split(",").map(n=>n.trim()).filter(Boolean),r.voice=String(s.get("voice")||"").trim()||null;try{if(r.alternate_greetings=$e(s.get("alternate_greetings_text")),r.group_only_greetings=$e(s.get("group_only_greetings_text")),r.character_book=oe(s.get("character_book_json"),null),r.regex_scripts=oe(s.get("regex_scripts_json"),[]),r.depth_prompt=oe(s.get("depth_prompt_json"),null),r.character_book!==null&&(typeof r.character_book!="object"||Array.isArray(r.character_book)))throw new Error("内嵌世界书必须是 JSON 对象");if(!Array.isArray(r.regex_scripts))throw new Error("正则脚本必须是 JSON 数组");if(r.depth_prompt!==null&&(typeof r.depth_prompt!="object"||Array.isArray(r.depth_prompt)))throw new Error("深度提示必须是 JSON 对象");delete r.has_avatar;let n=typeof r.id=="string"?r.id:"",i=n?await R(`api/characters/${encodeURIComponent(n)}`,r):await k("api/characters",r);p.card=i,p.selected=i.id||"",await ue(e),l("角色已保存")}catch(n){l(g(n),!0)}}))}async function Ke(e,t){if(!p.card?.id){l("先保存角色，再上传头像",!0);return}try{l("正在处理头像…");let a=await Fe(t),s=await fetch(E(`api/characters/${encodeURIComponent(p.card.id)}/avatar`),_({method:"PUT",headers:{"content-type":"image/png"},body:a}));if(!s.ok){let n=await s.json().catch(()=>({}));throw new Error(n.error||`上传失败（${s.status}）`)}p.card.has_avatar=!0,p.card.has_custom_avatar=!0;let r=p.list?.find(n=>n.id===p.card.id);r&&(r.has_avatar=!0),r&&(r.has_custom_avatar=!0),Ve(e,p.card.id,!0,!0),l("头像已更新"),window.dispatchEvent(new CustomEvent("dimworld:character-avatar-changed",{detail:{id:p.card.id}}))}catch(a){l(`头像上传失败：${g(a)}`,!0)}}var h={list:[],name:"",book:null};function He(e){let t=h.list||[],a=t.length?t.map(r=>`
      <button class="bsx-row ${r.name===h.name?"active":""}" type="button" data-world="${o(r.name)}">
        <span class="bsx-avatar">${o(H(r.name))}</span>
        <span class="bsx-row-text"><b>${o(r.name)}</b><small>${o(String(r.entries??0))} 条设定</small></span>
      </button>`).join(""):L("还没有世界书"),s=h.book?`
      <div class="bsx-detail-head">
        <div><h3>${o(h.name)}</h3><span class="sub">JSON · 保存时按 entries 对象写入</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="world-new">新建</button>
          <button class="bsx-btn" type="button" data-act="world-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="world-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="world-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="world-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">键名是条目 UID，值是世界书条目。可以直接改 JSON；保存前会校验对象结构。</p>
      <textarea class="bsx-json" id="bsx-world-json" name="world-json" aria-label="世界书 entries JSON" data-role="world-json" spellcheck="false">${o(JSON.stringify(h.book.entries||{},null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>世界书</h3><span class="sub">选择左侧世界书，或新建一本</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button></div></div>';e.innerHTML=j({kicker:"World",title:"世界书",count:`${t.length} 本`,rows:a,detail:s})}async function U(e){e.innerHTML='<div class="bsx-loading">读取世界书…</div>',h.list=await v("api/worlds"),h.name&&!h.list.some(t=>t.name===h.name)&&(h.book=null),!h.book&&h.list.length&&(h.name=h.list[0].name,h.book=await v(`api/worlds/${encodeURIComponent(h.name)}`)),He(e)}function Qe(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,s=a.closest("[data-world]");if(s&&e.contains(s)){try{h.name=s.dataset.world||"",h.book=await v(`api/worlds/${encodeURIComponent(h.name)}`),He(e)}catch(n){l(g(n),!0)}return}let r=a.closest("[data-act]")?.dataset.act;if(r==="world-import")try{let n=await be();if(!n)return;let i=await ge(n),d=i&&typeof i=="object"&&!Array.isArray(i)?i:null,c=d?d.entries??d:null;if(!c||typeof c!="object"||Array.isArray(c))throw new Error("世界书 JSON 必须是 { entries: {...} } 或条目对象");let $=n.name.replace(/\.json$/i,""),x=String(d?.name||$||"导入世界书").trim();if(h.list?.some(M=>M.name===x)&&!confirm(`世界书「${x}」已存在，覆盖？`))return;await k(`api/worlds/${encodeURIComponent(x)}`,{entries:c}),h.name=x,h.book={entries:c},await U(e),l(`世界书「${x}」已导入 ${Object.keys(c).length} 条`)}catch(n){l(`导入世界书失败：${g(n)}`,!0)}if(r==="world-export"&&h.name)try{await P(`api/worlds/${encodeURIComponent(h.name)}/export`,xe(h.name,"world"))}catch(n){l(`导出世界书失败：${g(n)}`,!0)}if(r==="world-new"){let n=prompt("世界书名称");if(!n||!n.trim())return;try{let i=await k(`api/worlds/${encodeURIComponent(n.trim())}`,{entries:{}});h.name=i.name||n.trim(),h.book={entries:{}},await U(e),l("世界书已创建")}catch(i){l(g(i),!0)}}if(r==="world-save"&&h.name)try{let n=F(e,'[data-role="world-json"]')||"{}",i=JSON.parse(n);if(!i||typeof i!="object"||Array.isArray(i))throw new Error("entries 必须是对象");await R(`api/worlds/${encodeURIComponent(h.name)}`,{entries:i}),h.book={entries:i},await U(e),l("世界书已保存")}catch(n){l(g(n),!0)}if(r==="world-delete"&&h.name){if(!confirm(`删除世界书「${h.name}」？`))return;try{await S("DELETE",`api/worlds/${encodeURIComponent(h.name)}`),h.name="",h.book=null,await U(e),l("世界书已删除")}catch(n){l(g(n),!0)}}}))}var b={scopes:[],scope:null,records:[],record:null,isNew:!1,status:""};function Xe(e){let t=new URLSearchParams;t.set("scope_type",e.type);for(let a of["character_id","chat_id","group_id","world_id"]){let s=e[a];typeof s=="string"&&s&&t.set(a,s)}return b.status&&t.set("status",b.status),t.toString()}function Ye(e){return{active:"有效",superseded:"已被取代",archived:"已归档"}[e||""]||e||"有效"}function ke(e){if(!e)return"";let t=new Date(Number(e));if(Number.isNaN(t.getTime()))return"";let a=s=>String(s).padStart(2,"0");return`${t.getFullYear()}-${a(t.getMonth()+1)}-${a(t.getDate())}T${a(t.getHours())}:${a(t.getMinutes())}`}function Se(e){let t=String(e||"").trim();if(!t)return null;let a=Date.parse(t);return Number.isFinite(a)?a:null}function de(e){return("label"in e?e.label:void 0)||e.scope?.type||"记忆"}function Z(e){let t=b.scopes||[],a=t.length?t.map(c=>`
      <button class="bsx-row ${b.scope&&JSON.stringify(c.scope)===JSON.stringify(b.scope)?"active":""}" type="button" data-mem-scope="${o(JSON.stringify(c.scope))}">
        <span class="bsx-avatar">${o(H(de(c)))}</span>
        <span class="bsx-row-text"><b>${o(de(c))}</b><small>${o(c.owner||"")} · ${o(String(c.count??0))} 条</small></span>
      </button>`).join(""):L("暂无记忆作用域"),s=b.records||[],r=s.length?s.map(c=>`
      <button class="bsx-card" type="button" data-mem-record="${o(c.id)}" style="text-align:left;width:100%;cursor:pointer">
        <header><b>${o(c.kind||"fact")}</b><span>${o(String(c.importance??0))} 重要度 · ${o(Ye(c.status))}</span></header>
        <p>${o(c.text||"")}</p>
        <div class="meta">${(c.tags||[]).map($=>`<span class="bsx-tag">${o($)}</span>`).join("")}${c.audit?.length?`<span class="bsx-tag">审计 ${c.audit.length}</span>`:""}</div>
      </button>`).join(""):L("这个作用域还没有记忆"),n=b.record?Ze(b.record,b.isNew):'<p class="bsx-note">选择一条记忆进行编辑，或新增一条。</p>',i=[["","全部状态"],["active","有效"],["superseded","已被取代"],["archived","已归档"]],d=`
    <div class="bsx-detail-head">
      <div><h3>${o(b.scope?de(t.find(c=>JSON.stringify(c.scope)===JSON.stringify(b.scope))||{scope:b.scope}):"记忆")}</h3><span class="sub">按作用域隔离 · 有有效期 · 归档不物理删除</span></div>
      <div class="bsx-actions">
        <select class="bsx-select" data-mem-status aria-label="按状态筛选">${i.map(([c,$])=>`<option value="${c}" ${b.status===c?"selected":""}>${$}</option>`).join("")}</select>
        <button class="bsx-btn primary" type="button" data-act="mem-new">新增记忆</button>
      </div>
    </div>
    <div class="bsx-cards">${r}</div>
    ${n}`;e.innerHTML=j({kicker:"Memory",title:"记忆",count:`${s.length} 条`,rows:a,detail:d})}function Ze(e,t){let a=["fact","event","relationship","promise","preference","secret","world_state","summary"],s=[["active","有效"],["superseded","已被取代"],["archived","已归档"]],r=(e.audit||[]).slice(-6).reverse();return`
    <form class="bsx-form" data-form="memory" autocomplete="off" style="margin-top:12px;padding-top:12px;border-top:1px dashed var(--line)">
      <div class="bsx-detail-head">
        <div><h3>${o(t?"新增记忆":"编辑记忆")}</h3><span class="sub">${o(e.id||"尚未保存")}</span></div>
        <div class="bsx-actions">
          ${t?"":`<button class="bsx-btn" type="button" data-act="mem-archive">${e.status==="archived"?"恢复":"归档"}</button>`}
          ${t?"":'<button class="bsx-btn danger" type="button" data-act="mem-purge">隐私删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-grid">
        <div class="bsx-field"><label for="bsx-memory-kind">类型</label><select id="bsx-memory-kind" name="kind">${a.map(n=>`<option value="${n}" ${e.kind===n?"selected":""}>${n}</option>`).join("")}</select></div>
        <div class="bsx-field"><label for="bsx-memory-status">状态</label><select id="bsx-memory-status" name="status">${s.map(([n,i])=>`<option value="${n}" ${(e.status||"active")===n?"selected":""}>${i}</option>`).join("")}</select></div>
        ${y("主体","subject",e.subject||"")}
        ${y("重要度 0-100","importance",e.importance??50,{type:"number"})}
        ${y("可信度 0-1","confidence",e.confidence??.8,{type:"number"})}
        ${y("故事内时间","in_world_time",e.in_world_time||"",{placeholder:"第 3 天傍晚"})}
        ${y("生效开始","valid_from_ms",ke(e.valid_from_ms),{type:"datetime-local"})}
        ${y("生效结束","valid_to_ms",ke(e.valid_to_ms),{type:"datetime-local"})}
        <div class="bsx-field"><label for="bsx-memory-visibility">可见性</label><select id="bsx-memory-visibility" name="visibility">${[["shared","shared · 作用域内公开"],["private","private · 指定角色"],["faction","faction · 指定阵营/角色"],["character_only","character_only · 仅所属角色"]].map(([n,i])=>`<option value="${n}" ${(e.visibility||"shared")===n?"selected":""}>${i}</option>`).join("")}</select></div>
        ${y("可见角色/阵营（逗号分隔）","visible_to",(e.visible_to||[]).join(", "),{placeholder:"lyra, night-watch"})}
      </div>
      ${y("正文","text",e.text||"",{textarea:!0,rows:5})}
      ${y("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      ${y("覆盖的旧记忆 id（逗号分隔）","supersedes",(e.supersedes||[]).join(", "))}
      ${y("来源 source（JSON，可修正）","source",JSON.stringify(e.source||{},null,2),{textarea:!0,rows:4})}
      <p class="bsx-note">现实时钟 created_at ${o(ie(e.created_at_ms))} · updated_at ${o(ie(e.updated_at_ms))}。有效期留空表示永久有效；归档记录保留审计但不再召回。</p>
      ${r.length?`<div class="bsx-note"><b>最近审计</b>${r.map(n=>`<div>${o(n.action)} · ${o(n.actor||"system")} · ${o(ie(n.at_ms))}${n.note?` · ${o(n.note)}`:""}</div>`).join("")}</div>`:""}
    </form>`}async function N(e){e.innerHTML='<div class="bsx-loading">读取记忆库…</div>';let t=await v("api/memory/overview?all=true");if(b.scopes=t.scopes||[],!b.scope&&b.scopes.length&&(b.scope=b.scopes[0].scope),!b.scope){b.records=[],Z(e);return}let a=await v(`api/memory?${Xe(b.scope)}`);b.records=a.records||[],Z(e)}function et(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,s=a.closest("[data-mem-scope]");if(s&&e.contains(s)){try{b.scope=JSON.parse(s.dataset.memScope||"{}"),b.record=null,b.isNew=!1,await N(e)}catch(i){l(g(i),!0)}return}let r=a.closest("[data-mem-record]");if(r&&e.contains(r)){b.record=b.records.find(i=>i.id===r.dataset.memRecord)||null,b.isNew=!1,Z(e);return}let n=a.closest("[data-act]")?.dataset.act;if(n==="mem-new"&&(b.record={id:"",scope:b.scope||void 0,kind:"fact",text:"",importance:50,confidence:.8,visibility:"shared",visible_to:[],tags:[]},b.isNew=!0,Z(e)),n==="mem-archive"&&b.record?.id){let i=b.record.status!=="archived";try{let d=await k("api/memory/archive",{scope:b.scope,id:b.record.id,archived:i,reason:i?"后台手动归档":"后台手动恢复"});b.record=d.record||d,await N(e),l(i?"记忆已归档，不再参与召回":"记忆已恢复")}catch(d){l(g(d),!0)}}if(n==="mem-purge"&&b.record?.id){if(!confirm("隐私删除会物理移除这条记忆，并清掉同作用域覆盖链里的 id，不能撤销。继续？"))return;try{await k("api/memory/purge",{scope:b.scope,id:b.record.id,reason:"后台隐私删除"}),b.record=null,await N(e),l("记忆已隐私删除")}catch(i){l(g(i),!0)}}}),e.addEventListener("change",async t=>{let a=t.target;a.matches("[data-mem-status]")&&(b.status=String(a.value||""),b.record=null,await N(e))}),e.addEventListener("submit",async t=>{let a=t.target;if(a.dataset.form!=="memory")return;t.preventDefault();let s=new FormData(a),r;try{let x=JSON.parse(String(s.get("source")||"{}"));if(!x||typeof x!="object"||Array.isArray(x)){l("来源 source 必须是 JSON 对象",!0);return}r=x}catch(x){l(`来源 source 不是合法 JSON：${g(x)}`,!0);return}let n=Number(s.get("confidence")??.8),i=Number(s.get("importance")??50),d=Se(s.get("valid_from_ms")),c=Se(s.get("valid_to_ms"));if(d!==null&&c!==null&&c<=d){l("生效结束必须晚于生效开始",!0);return}let $={...b.record,id:b.record?.id||"",scope:b.scope||void 0,kind:String(s.get("kind")||"fact"),status:String(s.get("status")||"active"),subject:String(s.get("subject")||"").trim()||null,text:String(s.get("text")||"").trim(),importance:Math.max(0,Math.min(100,Number.isFinite(i)?i:50)),confidence:Math.max(0,Math.min(1,Number.isFinite(n)?n:.8)),visibility:String(s.get("visibility")||"shared"),visible_to:String(s.get("visible_to")||"").split(",").map(x=>x.trim()).filter(Boolean),tags:String(s.get("tags")||"").split(",").map(x=>x.trim()).filter(Boolean),supersedes:String(s.get("supersedes")||"").split(",").map(x=>x.trim()).filter(Boolean),in_world_time:String(s.get("in_world_time")||"").trim()||null,valid_from_ms:d,valid_to_ms:c,source:r};try{let x=$.id?await R(`api/memory/${encodeURIComponent($.id)}`,$):await k("api/memory",$);b.record=x.record||x,b.isNew=!1,await N(e),l("记忆已保存")}catch(x){l(g(x),!0)}}))}var f={list:[],name:"",preset:null};function je(e){let t=f.list||[],a=t.length?t.map(r=>`
      <button class="bsx-row ${r.name===f.name?"active":""}" type="button" data-preset="${o(r.name)}">
        <span class="bsx-avatar">${o(H(r.name))}</span>
        <span class="bsx-row-text"><b>${o(r.name)}</b><small>${o(String(r.max_context??""))} ctx · ${o(String(r.max_tokens??""))} tokens</small></span>
      </button>`).join(""):L("还没有预设"),s=f.preset?`
      <div class="bsx-detail-head">
        <div><h3>${o(f.name)}</h3><span class="sub">JSON · 保存后覆盖同名预设</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="preset-new">新建</button>
          <button class="bsx-btn" type="button" data-act="preset-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="preset-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="preset-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="preset-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">这是完整的 GenerationPreset。采样参数、上下文预算、提示词顺序都可以直接改。</p>
      <textarea class="bsx-json" id="bsx-preset-json" name="preset-json" aria-label="预设 JSON" data-role="preset-json" spellcheck="false">${o(JSON.stringify(f.preset,null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>预设</h3><span class="sub">选择左侧预设，或新建一份</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="preset-new">新建预设</button></div></div>';e.innerHTML=j({kicker:"Tone",title:"预设",count:`${t.length} 份`,rows:a,detail:s})}async function z(e){e.innerHTML='<div class="bsx-loading">读取预设…</div>',f.list=await v("api/presets"),f.name&&!f.list.some(t=>t.name===f.name)&&(f.preset=null),!f.preset&&f.list.length&&(f.name=f.list[0].name,f.preset=await v(`api/presets/${encodeURIComponent(f.name)}`)),je(e)}function tt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,s=a.closest("[data-preset]");if(s&&e.contains(s)){try{f.name=s.dataset.preset||"",f.preset=await v(`api/presets/${encodeURIComponent(f.name)}`),je(e)}catch(n){l(g(n),!0)}return}let r=a.closest("[data-act]")?.dataset.act;if(r==="preset-import")try{let n=await be();if(!n)return;let i=await ge(n),d=String(i?.name||n.name.replace(/\.json$/i,"")||"导入预设").trim();if(f.list?.some($=>$.name===d)&&!confirm(`预设「${d}」已存在，覆盖？`))return;let c=await k("api/presets/import",{name:d,data:i});f.name=c.name||d,f.preset=await v(`api/presets/${encodeURIComponent(f.name)}`),await z(e),l(`预设「${f.name}」已导入`)}catch(n){l(`导入预设失败：${g(n)}`,!0)}if(r==="preset-export"&&f.name)try{await P(`api/presets/${encodeURIComponent(f.name)}/export`,xe(f.name,"preset"))}catch(n){l(`导出预设失败：${g(n)}`,!0)}if(r==="preset-new"){let n=prompt("预设名称");if(!n||!n.trim())return;try{let i=await k("api/presets",{name:n.trim(),preset:{}});f.name=i.name||n.trim(),f.preset=await v(`api/presets/${encodeURIComponent(f.name)}`),await z(e),l("预设已创建")}catch(i){l(g(i),!0)}}if(r==="preset-save"&&f.name)try{let n=F(e,'[data-role="preset-json"]')||"{}",i=JSON.parse(n);if(!i||typeof i!="object"||Array.isArray(i))throw new Error("预设必须是对象");f.preset=await R(`api/presets/${encodeURIComponent(f.name)}`,i),await z(e),l("预设已保存")}catch(n){l(g(n),!0)}if(r==="preset-delete"&&f.name){if(!confirm(`删除预设「${f.name}」？`))return;try{await S("DELETE",`api/presets/${encodeURIComponent(f.name)}`),f.name="",f.preset=null,await z(e),l("预设已删除")}catch(n){l(g(n),!0)}}}))}var w={list:[],id:"",group:null};function Ce(e){let t=w.list||[],a=t.length?t.map(r=>`
      <button class="bsx-row ${r.id===w.id?"active":""}" type="button" data-group="${o(r.id)}">
        <span class="bsx-avatar">${o(H(r.name))}</span>
        <span class="bsx-row-text"><b>${o(r.name||r.id)}</b><small>${o(String((r.members||[]).length))} 位成员 · ${o(r.world_id||"无世界")}</small></span>
      </button>`).join(""):L("还没有群像"),s=w.group?`
      <div class="bsx-detail-head">
        <div><h3>${o(w.group.name||w.id)}</h3><span class="sub">群像 · ${o(w.id)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="group-import">导入群像</button>
          <button class="bsx-btn" type="button" data-act="group-export">导出群像</button>
          <button class="bsx-btn danger" type="button" data-act="group-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="group-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">至少保留一位成员；成员是角色卡 id。群会话和聊天记录在舞台里管理。</p>
      <textarea class="bsx-json" id="bsx-group-json" name="group-json" aria-label="群像 JSON" data-role="group-json" spellcheck="false">${o(JSON.stringify(w.group,null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>群像</h3><span class="sub">选择左侧群像查看配置</span></div></div>';e.innerHTML=j({kicker:"Cast",title:"群像",count:`${t.length} 组`,rows:a,detail:s})}async function Q(e){e.innerHTML='<div class="bsx-loading">读取群像…</div>',w.list=await v("api/groups"),w.id&&!w.list.some(t=>t.id===w.id)&&(w.group=null),!w.group&&w.list.length&&(w.id=w.list[0].id,w.group=await v(`api/groups/${encodeURIComponent(w.id)}`)),Ce(e)}function at(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,s=a.closest("[data-group]");if(s&&e.contains(s)){try{w.id=s.dataset.group||"",w.group=await v(`api/groups/${encodeURIComponent(w.id)}`),Ce(e)}catch(n){l(g(n),!0)}return}let r=a.closest("[data-act]")?.dataset.act;if(r==="group-import")try{let n=await be();if(!n)return;let i=await ge(n),d=await k("api/groups/import",i);w.id=d.id||"",w.group=d,await Q(e),l(`群像「${d.name||d.id}」已导入`)}catch(n){l(`导入群像失败：${g(n)}`,!0)}if(r==="group-export"&&w.id)try{await P(`api/groups/${encodeURIComponent(w.id)}/export`,xe(w.group?.name||w.id,"group"))}catch(n){l(`导出群像失败：${g(n)}`,!0)}if(r==="group-save"&&w.id)try{let n=F(e,'[data-role="group-json"]')||"{}",i=JSON.parse(n);if(!i||typeof i!="object"||Array.isArray(i))throw new Error("群像必须是对象");if(!Array.isArray(i.members)||!i.members?.length)throw new Error("群像至少需要一个成员");w.group=await R(`api/groups/${encodeURIComponent(w.id)}`,i),await Q(e),l("群像已保存")}catch(n){l(g(n),!0)}if(r==="group-delete"&&w.id){if(!confirm(`删除群像「${w.group?.name||w.id}」？群会话会一起删除。`))return;try{await S("DELETE",`api/groups/${encodeURIComponent(w.id)}`),w.id="",w.group=null,await Q(e),l("群像已删除")}catch(n){l(g(n),!0)}}}))}var V={quickReplies:[],regexRules:[]};function Ie(e){e.innerHTML=`
    <div class="bsx-two">
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>快捷回复</h3><span class="sub">${V.quickReplies.length} 条 · 填字或执行命令</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="quick-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / label / message / command / automation_id。command 为空时把 message 填进输入框；非空时按行执行：send / insert / regenerate / continue / swipe / toast / delay。automation_id 匹配世界书条目的 automationId 时，条目激活后自动执行。</p>
        <textarea class="bsx-json" id="bsx-quick-json" name="quick-json" aria-label="快捷回复 JSON" style="min-height:260px" data-role="quick-json" spellcheck="false">${o(JSON.stringify(V.quickReplies,null,2))}</textarea>
      </section>
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>正则规则</h3><span class="sub">${V.regexRules.length} 条 · 生成前后替换</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="regex-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / name / pattern / replacement / enabled / target。</p>
        <textarea class="bsx-json" id="bsx-regex-json" name="regex-json" aria-label="正则规则 JSON" style="min-height:260px" data-role="regex-json" spellcheck="false">${o(JSON.stringify(V.regexRules,null,2))}</textarea>
      </section>
    </div>`}async function nt(e){e.innerHTML='<div class="bsx-loading">读取快捷回复与正则…</div>';let[t,a]=await Promise.all([v("api/quick-replies"),v("api/regex-rules")]);V.quickReplies=t||[],V.regexRules=a||[],Ie(e)}function rt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target.closest("[data-act]")?.dataset.act;if(a!=="quick-save"&&a!=="regex-save")return;let s=a==="quick-save";try{let r=F(e,`[data-role="${s?"quick":"regex"}-json"]`)||"[]",n=JSON.parse(r);if(!Array.isArray(n))throw new Error("必须是数组");await R(s?"api/quick-replies":"api/regex-rules",n),s?V.quickReplies=n:V.regexRules=n,Ie(e),l("已保存")}catch(r){l(g(r),!0)}}))}var pe={data:null};function st(e){let t=pe.data?.extensions||[],a=pe.data?.summary||{},s=t.length?t.map(r=>`
      <article class="bsx-ext ${r.enabled?"":"off"}">
        <header>
          <div><b>${o(r.label||r.id)}</b><br><code>${o(r.id)}</code> <span class="bsx-tag">${r.builtin?"内置":"外部"}</span></div>
          <button class="bsx-btn ${r.enabled?"":"primary"}" type="button" data-ext="${o(r.id)}" data-enabled="${r.enabled?"1":"0"}">${r.enabled?"停用":"启用"}</button>
        </header>
        <p>${o(r.description||"")}</p>
        <div class="meta">${(r.endpoints||[]).map(n=>`<span class="bsx-tag">${o(n)}</span>`).join("")}</div>
      </article>`).join(""):L("没有已注册扩展");e.innerHTML=`
    <div class="bsx-detail-head">
      <div><h3>扩展</h3><span class="sub">${o(String(a.enabled??""))} 启用 / ${o(String(a.total??t.length))} 总计 · 改动即时生效</span></div>
      <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="ext-reload">重新扫描 data/extensions</button></div>
    </div>
    <div class="bsx-ext-grid">${s}</div>`}async function me(e){e.innerHTML='<div class="bsx-loading">读取扩展…</div>',pe.data=await v("api/extensions"),st(e)}function it(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target;if(a.closest("[data-act]")?.dataset.act==="ext-reload"){try{await k("api/extensions/reload",{}),await me(e),l("扩展清单已重新扫描")}catch(i){l(g(i),!0)}return}let r=a.closest("[data-ext]");if(!r||!e.contains(r))return;let n=r.dataset.enabled==="1";try{await k(`api/extensions/${encodeURIComponent(r.dataset.ext||"")}`,{enabled:!n}),await me(e),l(n?"扩展已停用":"扩展已启用")}catch(i){l(g(i),!0)}}))}var m={chats:[],selected:null,data:null,error:""};function ee(e){return`${e.kind}:${e.group_id||e.character_id||e.owner||""}:${e.chat_id||e.chat}`}function Ee(e){return e?{kind:e.kind||"",owner:e.group_id||e.character_id||e.owner||"",chat:e.chat_id||e.chat||"",title:e.title||e.chat_id||e.chat||""}:null}function te(e,t=""){return e?e.kind==="group"?`api/groups/${encodeURIComponent(e.owner)}/chats/${encodeURIComponent(e.chat)}/state${t}`:`api/chats/${encodeURIComponent(e.owner)}/${encodeURIComponent(e.chat)}/state${t}`:""}function ot(){return m.chats.length?m.chats.map(e=>{let t=e.group_id||e.character_id||"";return`
      <button class="bsx-row ${m.selected&&ee(e)===ee(m.selected)?"active":""}" type="button"
        data-scene-kind="${o(e.kind)}" data-scene-owner="${o(t)}" data-scene-chat="${o(e.chat_id)}"
        data-scene-title="${o(e.title||e.chat_id)}">
        <span class="bsx-avatar">${o(H(e.owner_name||t))}</span>
        <span class="bsx-row-text"><b>${o(e.title||e.chat_id)}</b><small>${o(e.owner_name||t)} · ${o(e.chat_id)}</small></span>
      </button>`}).join(""):L("还没有可编辑的会话，先在舞台里聊一句")}function C(e,t,a,s,{type:r="text",textarea:n=!1}={}){let i=`belief-${t}-${Math.random().toString(36).slice(2,8)}`,d=n?`<textarea id="${i}" data-belief-key="${o(t)}" rows="2">${o(s||"")}</textarea>`:`<input id="${i}" data-belief-key="${o(t)}" type="${o(r)}" value="${o(s??"")}" autocomplete="off" />`;return`<div class="bsx-field"><label for="${i}">${o(a)}</label>${d}</div>`}function Ne(e={}){return`
    <article class="bsx-card" data-belief>
      <header><b>角色认知</b><button class="bsx-btn danger" type="button" data-act="belief-del">移除</button></header>
      <div class="bsx-grid">
        ${C(e,"actor_id","持有者 id",e.actor_id)}
        ${C(e,"target_id","认知对象 id",e.target_id)}
        ${C(e,"attitude","态度",e.attitude,{textarea:!0})}
        ${C(e,"trust","信任 -100…100",e.trust??0,{type:"number"})}
      </div>
      ${C(e,"knows","认为对方知道（逗号分隔）",(e.knows||[]).join("，"))}
      ${C(e,"notes","备注",e.notes,{textarea:!0})}
    </article>`}function ct(e){let t=Array.isArray(e.causal)?e.causal:[],a=Array.isArray(e.offscreen)?e.offscreen:[],s=Array.isArray(e.plans)?e.plans:[],r=c=>c.kind==="reaction"?`${c.from||"?"} → ${c.to||"?"}`:c.source==="director"||c.kind==="director"?"导演调度":"玩家 → 在场",n=t.length?t.slice().reverse().map(c=>`<li><b>第 ${o(c.turn)} 拍</b> <span class="sub">${o(r(c))}</span> · 因：${o(c.cause||"—")} → 果：${o(c.effect||"未落地")} <span class="sub">${c.status==="open"?"待续":"已闭合"}</span></li>`).join(""):'<li class="bsx-note">还没有因果记录；下一拍生成后自动积累。</li>',i=a.length?a.slice().reverse().map(c=>`<li><b>${o(c.name||"?")}</b> · ${o(c.action||"—")}${c.intent?` → 打算：${o(c.intent)}`:""}</li>`).join(""):'<li class="bsx-note">导演还没有写角色暗线；打开导演后，没开口的角色也会推进自己的事。</li>',d=s.length?s.map(c=>`<li><b>${o(c.name||"?")}</b> · 目标：${o(c.goal||"—")} · 这一步：${o(c.current_step||"—")}${c.blocker?` · 卡点：${o(c.blocker)}`:""} <span class="sub">${o(c.status||"active")} · 第 ${o(c.updated_turn)} 拍</span></li>`).join(""):'<li class="bsx-note">还没有角色计划；导演写出暗线后会自动沉淀。</li>';return`<div class="bsx-card" style="margin-bottom:10px">
    <header><b>因果链 · 暗线 · 计划</b><span class="sub">只读 · 存在聊天 header</span></header>
    <div class="bsx-grid">
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">最近因果</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${n}</ul></div>
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">角色暗线</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${i}</ul></div>
      <div style="grid-column:1/-1"><div class="bsx-detail-head"><h3 style="font-size:14px">角色当前计划</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${d}</ul></div>
    </div>
  </div>`}function dt(){if(!m.selected)return L("从左侧选择一个会话");if(m.error)return`<div class="bsx-error">${o(m.error)}</div>`;if(!m.data)return'<div class="bsx-loading">读取本场状态…</div>';let e=m.data.scene||{},t=Number.isFinite(Number(e.day))&&e.day!==null&&e.day!==""?e.day:"",a=m.data.beliefs||[];return`
    <div class="bsx-detail-head">
      <div><h3>${o(m.selected.title||m.selected.chat)}</h3><span class="sub">${o(m.selected.kind==="group"?"群聊":"单聊")} · ${o(m.selected.owner)} / ${o(m.selected.chat)} · 只在生成本场时注入</span></div>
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
      ${e.image_url?`<img src="${o(J(e.image_url))}" alt="本场场景图" style="width:100%;border-radius:8px;display:block" />`:'<p class="bsx-note" style="margin:0">还没有场景图。生成时会读取故事日、时段、地点、在场、最近事件和补充，不需要再写提示词。</p>'}
    </div>
    <form class="bsx-form" data-scene-form autocomplete="off">
      <div class="bsx-grid">
        ${y("故事日","scene-day",e.day??"",{type:"number"})}
        ${y("时段","scene-time",e.time_of_day||"",{placeholder:"傍晚 / 深夜 / 清晨"})}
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
      <div class="bsx-cards" data-beliefs>${a.length?a.map(Ne).join(""):'<div class="bsx-empty">还没有角色认知</div>'}</div>
    </form>`}function D(e){e.innerHTML=j({kicker:"World · Scene",title:"场景状态",count:`${m.chats.length} 个会话`,rows:ot(),detail:dt()})}async function lt(e){e.innerHTML='<div class="bsx-loading">读取会话…</div>';let t=await v("api/chats/recent?limit=100");m.chats=(Array.isArray(t)?t:[]).filter(a=>a.kind==="character"||a.kind==="group"),m.selected&&(m.selected=Ee(m.chats.find(a=>ee(a)===ee(m.selected)))),!m.selected&&m.chats.length&&(m.selected=Ee(m.chats[0])),m.data=null,m.error="",D(e),m.selected&&await X(e,m.selected)}async function X(e,t){m.error="",m.data=null,D(e);try{m.data=await v(te(t))}catch(a){m.error=g(a)}D(e)}function I(e,t){let a=e.querySelector(`[name="${t}"]`);return a instanceof HTMLInputElement||a instanceof HTMLTextAreaElement||a instanceof HTMLSelectElement?a.value.trim():""}function _e(e){return String(e||"").split(/[,，、\n]+/).map(t=>t.trim()).filter(Boolean)}function ut(e){return String(e||"").split(/\n+/).map(t=>t.trim()).filter(Boolean)}async function Te(e){let t=e.querySelector("[data-scene-form]");if(!t||!m.selected)return!1;let a=I(t,"scene-day"),s=a===""?null:Number(a);if(s!==null&&!Number.isFinite(s))return l("故事日必须是数字",!0),!1;let r=[...t.querySelectorAll("[data-belief]")].map(i=>{let d=$=>{let x=i.querySelector(`[data-belief-key="${$}"]`);return x instanceof HTMLInputElement||x instanceof HTMLTextAreaElement?x.value:""},c=Number(d("trust"));return{actor_id:String(d("actor_id")).trim(),target_id:String(d("target_id")).trim(),attitude:String(d("attitude")).trim(),trust:Number.isFinite(c)?c:0,knows:_e(d("knows")),notes:String(d("notes")).trim()}}).filter(i=>i.actor_id&&i.target_id),n={scene:{day:s,time_of_day:I(t,"scene-time"),location:I(t,"scene-location"),present:_e(I(t,"scene-present")),recent_events:ut(I(t,"scene-events")),notes:I(t,"scene-notes"),image_url:m.data?.scene?.image_url??null},beliefs:r};try{return m.data=await S("PUT",te(m.selected),n),m.error="",D(e),l("本场状态已保存"),!0}catch(i){return l(g(i),!0),!1}}function pt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,s=a.closest("[data-scene-kind]");if(s){let n=s.dataset.sceneKind||"",i=s.dataset.sceneOwner||"",d=s.dataset.sceneChat||"",c=s.dataset.sceneTitle||d;m.selected={kind:n,owner:i,chat:d,title:c},await X(e,m.selected);return}let r=a.closest("[data-act]")?.dataset.act;if(r==="scene-refresh"){m.selected&&await X(e,m.selected);return}if(r==="belief-add"){let n=e.querySelector("[data-beliefs]");if(!n)return;n.querySelector(".bsx-empty")&&(n.innerHTML=""),n.insertAdjacentHTML("beforeend",Ne());return}if(r==="belief-del"){a.closest("[data-belief]")?.remove();return}if(r==="scene-extract"){if(!m.selected)return;let n=a.closest("[data-act]");n&&(n.disabled=!0);try{m.data=await S("POST",te(m.selected,"/extract"),{limit:20}),m.error="",D(e),l("已推断，确认后点保存")}catch(i){l(g(i),!0)}finally{n?.isConnected&&(n.disabled=!1)}return}if(r==="scene-image"){if(!m.selected)return;let n=a.closest("[data-act]");n&&(n.disabled=!0);try{if(!await Te(e))return;l("正在按本场状态生成场景图…");let i=await S("POST",te(m.selected,"/image"),{});l(i.url?"场景图已生成并写回本场状态":"场景图已生成"),await X(e,m.selected)}catch(i){l(`生成场景图失败：${g(i)}`,!0)}finally{n?.isConnected&&(n.disabled=!1)}return}r==="scene-save"&&await Te(e)}))}var Oe=[["neutral","平静"],["smile","微笑"],["laugh","大笑"],["shy","害羞"],["sad","难过"],["angry","生气"],["surprised","惊讶"],["thinking","思考"],["sleepy","困倦"],["smug","得意"]],Y={hair:"#f2a7c3",eye:"#6ec8ff",skin:"#ffe6d8",outfit:"#3a3f5c",accent:"#ff7aa2"},u={sets:[],cards:[],selectedId:"",imageReady:!1,imageModel:"",busy:!1,error:"",notice:""};function B(e,t=""){return`api/characters/${encodeURIComponent(e)}/expressions${t}`}function O(){return u.sets.find(e=>e.character_id===u.selectedId)||null}function mt(){return u.cards.find(e=>e.id===u.selectedId)||null}function Ae(e){return(e?.items||[]).filter(t=>t.url).length}function Me(e,t){return/^#[0-9a-fA-F]{6}$/.test(String(e||""))?String(e):t}function bt(){return u.cards.length?u.cards.map(e=>{let t=u.sets.find(s=>s.character_id===e.id),a=Ae(t);return`
      <button class="bsx-row ${e.id===u.selectedId?"active":""}" type="button" data-expression-id="${o(e.id)}">
        <span class="bsx-avatar">${o((e.name||"角").slice(0,1))}</span>
        <span class="bsx-row-text"><b>${o(e.name||e.id)}</b><small>${a}/10 张表情</small></span>
      </button>`}).join(""):'<div class="bsx-empty">还没有角色，先去角色库建一个。</div>'}function gt(e){let t={...Y,...e?.palette||{}},a=(s,r)=>`
    <label class="expr-color">
      <span>${r}</span>
      <input type="color" data-palette="${s}" value="${Me(t[s],Y[s])}">
      <code>${o(Me(t[s],Y[s]))}</code>
    </label>`;return`
    <div class="expr-palette">
      ${a("hair","发色")}
      ${a("eye","瞳色")}
      ${a("skin","肤色")}
      ${a("outfit","衣服")}
      ${a("accent","点缀")}
      <label class="expr-color">
        <span>发型</span>
        <select data-hair-style>
          ${["bob","long","twin"].map(s=>`<option value="${s}" ${e?.hair_style===s?"selected":""}>${s==="bob"?"短发":s==="long"?"长发":"双马尾"}</option>`).join("")}
        </select>
        <code>SVG 同款</code>
      </label>
    </div>`}function xt(e,t){let a=e.emotion,s=e.label||Oe.find(([n])=>n===a)?.[1]||a,r=e.url?J(e.url):"";return`
    <article class="expr-card ${u.busy?"busy":""}" data-emotion="${a}">
      <div class="expr-thumb">
        ${r?`<img src="${o(r)}" alt="${o(s)}">`:"<span>未生成</span>"}
        <em>${o(s)}</em>
      </div>
      <div class="expr-meta"><b>${o(s)}</b><small>${o(a)}${e.source?` · ${o(e.source)}`:""}</small></div>
      <div class="expr-actions">
        <button type="button" data-act="expr-one-svg" ${u.busy?"disabled":""}>SVG</button>
        <button type="button" data-act="expr-one-image" ${u.busy||!u.imageReady?"disabled":""}>模型</button>
        <button type="button" data-act="expr-upload" ${u.busy?"disabled":""}>上传</button>
        ${r?`<button type="button" data-act="expr-clear" ${u.busy?"disabled":""}>清空</button>`:""}
      </div>
      <input type="file" data-expr-file accept="image/png,image/jpeg,image/webp" hidden>
    </article>`}function ft(){let e=mt(),t=O();if(!e)return'<div class="bsx-empty">左侧选一个角色，开始做表情差分。</div>';let a=new Map((t?.items||[]).map(n=>[n.emotion||"",n])),s=Oe.map(([n,i])=>{let d=a.get(n);return d?{...d,emotion:n,label:String(d.label||i)}:{emotion:n,label:i,url:null}}),r=Ae(t);return`
    <div class="bsx-detail-head">
      <div>
        <h3>${o(e.name||e.id)}</h3>
        <span class="sub">${r}/10 张 · ${u.imageReady?`生图服务 ${o(u.imageModel||"已配置")}`:"未配置图像服务，当前只用代码 SVG"}</span>
      </div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="expr-save" ${u.busy?"disabled":""}>保存配色</button>
        <button class="bsx-btn primary" type="button" data-act="expr-missing" ${u.busy?"disabled":""}>补齐 SVG</button>
        <button class="bsx-btn" type="button" data-act="expr-redraw" ${u.busy?"disabled":""}>重绘 SVG</button>
        <button class="bsx-btn" type="button" data-act="expr-image" ${u.busy||!u.imageReady?"disabled":""}>模型补缺</button>
      </div>
    </div>
    ${u.error?`<div class="bsx-error" style="margin-bottom:10px">${o(u.error)}</div>`:""}
    ${u.busy?'<div class="expr-busy">正在生成，十张图会逐张落盘，不要关页面。</div>':""}
    <div class="bsx-note">
      默认走自建 SVG 工作流：不依赖模型、十张图同一套发型与配色，适合先把角色立住。
      配了 OpenAI 兼容生图端点后，可逐张“模型”重绘；重绘结果会替换该情绪，失败不会清掉旧图。
    </div>
    <form data-expr-palette autocomplete="off">${gt(t)}</form>
    <div class="expr-grid">${s.map(n=>xt(n,e)).join("")}</div>`}function T(e){e.innerHTML=j({kicker:"People · Expressions",title:"表情差分",count:`${u.cards.length} 个角色`,rows:bt(),detail:ft()})}async function wt(e){e.innerHTML='<div class="bsx-loading">读取表情集…</div>',u.error="",u.notice="";try{let[t,a,s]=await Promise.all([v("api/expressions"),v("api/characters"),v("api/settings").catch(()=>null)]);u.sets=Array.isArray(t)?t:[],u.cards=Array.isArray(a)?a:[],u.imageReady=!!s?.services?.image,u.imageModel=s?.services?.image_model||"",u.cards.some(r=>r.id===u.selectedId)||(u.selectedId=u.cards[0]?.id||"")}catch(t){u.error=g(t),e.innerHTML=Re(t);return}T(e)}function Je(e){let t=O(),a={};return e.querySelectorAll("[data-palette]").forEach(s=>{let r=s.dataset.palette;r&&(a[r]=s.value)}),{palette:{...Y,...t?.palette||{},...a},hair_style:F(e,"[data-hair-style]")||t?.hair_style||"bob"}}function ae(e){if(!e?.character_id)return;let t=u.sets.findIndex(a=>a.character_id===e.character_id);t>=0?u.sets[t]=e:u.sets.push(e)}function ne(){window.dispatchEvent(new CustomEvent("dimworld:expressions-changed"))}async function ht(e){let t=O();if(!t||u.busy)return;let a=t.character_id;if(!a)return;let s=Je(e);u.busy=!0,T(e);try{let r=await v(B(a)),n=await S("PUT",B(a),{palette:s.palette,hair_style:s.hair_style,items:r.items||[]});ae(n),u.notice="配色已保存",u.error="",ne(),l("配色已保存")}catch(r){u.error=g(r),l(u.error,!0)}finally{u.busy=!1,e.isConnected&&T(e)}}async function q(e,t,a){let s=O();if(!s||u.busy)return;let r=s.character_id;if(!r)return;let n=Je(e);u.busy=!0,u.error="",T(e);try{let i=await S("POST",B(r,"/generate"),{...t,...n});ae(i),u.notice=a,ne(),l(a)}catch(i){u.error=g(i),l(u.error,!0)}finally{u.busy=!1,e.isConnected&&T(e)}}async function yt(e,t){let a=O();if(!a||u.busy||!t)return;let s=a.character_id;if(s){u.busy=!0,u.error="",T(e);try{let r=await S("DELETE",B(s,`/${encodeURIComponent(t)}`));ae(r),u.notice="已清空",ne(),l("已清空该表情")}catch(r){u.error=g(r),l(u.error,!0)}finally{u.busy=!1,e.isConnected&&T(e)}}}async function vt(e,t,a){let s=O();if(!s||!t||u.busy)return;let r=s.character_id;if(r){if(a.size>8*1024*1024){l("图片不能超过 8 MB",!0);return}if(!["image/png","image/jpeg","image/webp"].includes(a.type)){l("只支持 PNG / JPEG / WebP，SVG 请用代码生成",!0);return}u.busy=!0,u.error="",T(e);try{let n=await fetch(E(B(r,`/${encodeURIComponent(t)}/upload`)),_({method:"POST",headers:{"content-type":a.type},body:a}));if(!n.ok){let i=`${n.status} ${n.statusText}`;try{i=(await n.json()).error||i}catch{}throw new Error(i)}ae(await n.json()),u.notice="上传完成",ne(),l("上传完成")}catch(n){u.error=g(n),l(u.error,!0)}finally{u.busy=!1,e.isConnected&&T(e)}}}function $t(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("submit",t=>t.preventDefault()),e.addEventListener("click",async t=>{let a=t.target,s=a.closest("[data-expression-id]");if(s){if(u.busy){l("正在生成，稍等再切角色",!0);return}u.selectedId=s.dataset.expressionId||"",u.error="",u.notice="",T(e);return}let n=a.closest("[data-act]")?.dataset.act;if(!n)return;if(n==="expr-save"){await ht(e);return}if(n==="expr-missing"){await q(e,{engine:"svg",overwrite:!1},"已补齐缺失的 SVG 表情");return}if(n==="expr-redraw"){await q(e,{engine:"svg",overwrite:!0},"十张 SVG 已重绘");return}if(n==="expr-image"){await q(e,{engine:"image",overwrite:!1},"模型已补齐缺失表情");return}let i=a.closest("[data-emotion]"),d=i?.dataset.emotion;if(n==="expr-one-svg"){await q(e,{engine:"svg",overwrite:!0,emotions:[d]},"该表情已用 SVG 重绘");return}if(n==="expr-one-image"){await q(e,{engine:"image",overwrite:!0,emotions:[d]},"该表情已用模型重绘");return}if(n==="expr-upload"){i?.querySelector("[data-expr-file]")?.click();return}n==="expr-clear"&&await yt(e,d)}),e.addEventListener("change",async t=>{let a=t.target.closest("[data-expr-file]");if(!a)return;let s=a.closest("[data-emotion]"),r=a.files?.[0];a.value="",r&&s&&await vt(e,s.dataset.emotion,r)}))}var kt=e=>({characters:e.querySelector("#panel-characters"),expressions:e.querySelector("#panel-expressions"),worlds:e.querySelector("#panel-worlds"),memory:e.querySelector("#panel-memory"),scene:e.querySelector("#panel-scene"),presets:e.querySelector("#panel-presets"),groups:e.querySelector("#panel-groups"),actions:e.querySelector("#panel-actions"),extensions:e.querySelector("#panel-extensions")}),Le={characters:ue,expressions:wt,worlds:U,memory:N,scene:lt,presets:z,groups:Q,actions:nt,extensions:me},St={characters:We,expressions:$t,worlds:Qe,memory:et,scene:pt,presets:tt,groups:at,actions:rt,extensions:it};function At(e,{tab:t="characters",onTabChange:a}={}){if(!e)throw new Error("mountBackstage: root is required");De();let s=kt(e);for(let[i,d]of Object.entries(s)){if(!d)throw new Error(`mountBackstage: missing panel-${i}`);St[i](d)}let r={tab:s[t]?t:"characters"};function n(i){let d=s[i]?i:"characters";r.tab=d;let c=s[d];if(!c)return d;e.querySelectorAll("[data-tab]").forEach(M=>{M.classList.toggle("active",M.dataset.tab===d)}),Object.entries(s).forEach(([M,we])=>{we&&(we.hidden=M!==d)});let $=e.querySelector(`[data-tab="${d}"] span`)?.textContent?.trim()||e.querySelector(`[data-tab="${d}"]`)?.textContent?.trim()||"",x=e.querySelector("#crumb");return x&&(x.textContent=$),a?.(d),Promise.resolve(Le[d](c)).catch(M=>{c.innerHTML=Re(M),l(g(M),!0)}),d}return e.querySelectorAll("[data-tab]").forEach(i=>{i.addEventListener("click",()=>n(i.dataset.tab||""))}),v("api/server").then(i=>{let d=e.querySelector("#serverModel"),c=e.querySelector("#serverData");d&&(d.textContent=i.model||"—"),c&&(c.textContent=i.data_dir||"—")}).catch(i=>console.warn("后台 server 信息读取失败",i)),v("api/settings").then(i=>{let d=e.querySelector("#providerName"),c=e.querySelector("#tokenizerName");d&&(d.textContent=se(i.provider,i.api_base)),c&&(c.textContent=i.services?.embedding_model||"hash")}).catch(i=>console.warn("后台 settings 信息读取失败",i)),n(r.tab),{setTab:n,getTab:()=>r.tab,reload:()=>{let i=s[r.tab];return i?Le[r.tab](i):Promise.resolve()}}}export{At as mountBackstage};
