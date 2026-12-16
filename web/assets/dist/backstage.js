function C(e){return String(e??"").replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;").replace(/'/g,"&#39;")}var rt=(()=>{let e=location.pathname.replace(/\/[^/]*$/,"");return e==="/"?"":e.replace(/\/$/,"")})();function x(e){if(e instanceof Error)return e.message;if(typeof e=="string")return e;try{return JSON.stringify(e)}catch{return String(e)}}function T(e){return`${rt}/${e}`.replace(/\/{2,}/g,"/")}var re="dimworld_token";(()=>{try{let e=new URL(location.href),t=e.searchParams.get("token");if(!t||!t.trim())return;localStorage.setItem(re,t.trim()),e.searchParams.delete("token"),history.replaceState(null,"",`${e.pathname}${e.search}${e.hash}`)}catch{}})();function K(){try{return localStorage.getItem(re)||""}catch{return""}}function R(e={}){let t=K();if(!t)return e;let a=new Headers(e.headers||{});return a.set("x-dimworld-token",t),{...e,headers:a}}function nt(){try{localStorage.removeItem(re)}catch{}}function we(){let e=window.prompt("这个服务开启了访问令牌校验。请输入访问令牌（启动参数 --token 或环境变量 DIMWORLD_TOKEN）：");if(!e||!e.trim())return!1;try{localStorage.setItem(re,e.trim())}catch{}return!0}function J(e){let t=T(e),a=K();if(!a)return t;let s=t.includes("?")?"&":"?";return`${t}${s}token=${encodeURIComponent(a)}`}async function Q(e,t=""){let a=/^https?:\/\//i.test(e)?e:T(e),s=new URL(a,location.href).origin===location.origin,n=s?R():{},r=await fetch(a,n);if(r.status===401&&s){if(!K()&&!we())throw new Error("需要访问令牌");r=await fetch(a,R())}if(!r.ok){let S=`${r.status} ${r.statusText}`;try{let g=await r.json();typeof g.error=="string"&&g.error&&(S=g.error)}catch{}throw new Error(S)}let i=await r.blob(),c=URL.createObjectURL(i),o=document.createElement("a");o.href=c,o.download=t||"",o.rel="noopener",document.body.append(o),o.click(),o.remove(),setTimeout(()=>URL.revokeObjectURL(c),6e4)}typeof document<"u"&&document.addEventListener("click",e=>{let t=e.target;if(!(t instanceof Element))return;let a=t.closest("a[href]");if(!a||a.target==="_blank"||a.hasAttribute("data-no-fetch"))return;let s;try{s=new URL(a.href,location.href)}catch{return}s.origin===location.origin&&/\/(export|download)(\/|$)/.test(s.pathname)&&(e.preventDefault(),Q(s.href,a.getAttribute("download")||"").catch(n=>d(`下载失败：${x(n)}`,!0)))},!0);async function st(e,t={}){let a=await fetch(T(e),R(t));return a.status!==401||!K()&&!we()||(a=await fetch(T(e),R(t)),a.status!==401)||(nt(),!we())?a:fetch(T(e),R(t))}async function Te(e,t={}){let a=await st(e,t);if(!a.ok){let s=`${a.status} ${a.statusText}`;try{let n=await a.json();typeof n.error=="string"&&n.error&&(s=n.error)}catch{}throw new Error(s)}return{data:await a.json(),response:a}}async function w(e,t={}){return(await Te(e,t)).data}function Re(e,t,a){let s=new Headers(a.headers||{});return s.has("content-type")||s.set("content-type","application/json"),{...a,method:e,headers:s,body:JSON.stringify(t??{})}}function V(e,t=void 0,a={}){return w(e,Re("POST",t,a))}function P(e,t=void 0,a={}){return w(e,Re("PUT",t,a))}document.addEventListener("error",e=>{let t=e.target;if(!(t instanceof HTMLImageElement)||!t.classList.contains("avatar")&&!t.classList.contains("msg-avatar"))return;t.hidden=!0;let a=t.nextElementSibling;a instanceof HTMLElement&&a.classList.contains("avatar-fallback")&&(a.hidden=!1)},!0);var ae={openai:"OpenAI",deepseek:"DeepSeek",moonshot:"Moonshot",openrouter:"OpenRouter",mistralai:"Mistral",groq:"Groq",xai:"xAI",fireworks:"Fireworks",siliconflow:"SiliconFlow",custom:"自定义 / 本地",claude:"Anthropic Claude",makersuite:"Google Gemini","text-generation-webui":"Text Generation WebUI",koboldai:"KoboldAI"};function ye(e,t=""){let a=String(e||"").trim().toLowerCase(),s=String(t||"").trim();return a==="custom"||a==="openai"&&s&&!/^https:\/\/api\.openai\.com(?:\/|$)/i.test(s)?ae.custom:ae[a]||String(e||"")||ae.custom}var Me=0;function d(e,t=!1){let a=document.getElementById("toast");a&&(a.textContent=e,a.classList.toggle("error",t),a.hidden=!1,clearTimeout(Me),Me=setTimeout(()=>{a.hidden=!0},t?4200:2400))}var L=C,it=`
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

`;function Le(){if(document.getElementById("backstageRuntimeStyle"))return;let e=document.createElement("style");e.id="backstageRuntimeStyle",e.textContent=it,document.head.append(e)}async function _(e,t,a){let s={},n={method:e,headers:s};a!==void 0&&(s["content-type"]="application/json",n.body=JSON.stringify(a));let r=await fetch(T(t),R(n));if(!r.ok){let i=`${r.status} ${r.statusText}`;try{i=(await r.json()).error||i}catch{}throw new Error(i)}return r.status===204?null:r.json()}function O({kicker:e,title:t,count:a,rows:s,detail:n}){return`
    <div class="bsx">
      <aside class="bsx-list">
        <div class="bsx-head">
          <div><div class="eyebrow">${L(e)}</div><h2>${L(t)}</h2></div>
          <div class="bsx-count">${L(a)}</div>
        </div>
        <div class="bsx-rows">${s}</div>
      </aside>
      <section class="bsx-detail">${n}</section>
    </div>`}function $(e,t,a,{textarea:s=!1,rows:n=3,type:r="text",placeholder:i=""}={}){let c=L(a??""),o=`bsx-${t}`;return s?`<div class="bsx-field"><label for="${o}">${L(e)}</label><textarea id="${o}" name="${L(t)}" rows="${n}">${c}</textarea></div>`:`<div class="bsx-field"><label for="${o}">${L(e)}</label><input id="${o}" name="${L(t)}" type="${L(r)}" value="${c}" placeholder="${L(i)}" autocomplete="off" /></div>`}function ne(e){let t=Number(e);return!Number.isFinite(t)||t<=0?"—":new Date(t).toLocaleString("zh-CN",{hour12:!1})}function se(){return new Promise(e=>{let t=document.createElement("input");t.type="file",t.accept="application/json,.json",t.hidden=!0,t.addEventListener("change",()=>{let a=t.files?.[0]||null;t.remove(),e(a)}),t.addEventListener("cancel",()=>{t.remove(),e(null)}),document.body.appendChild(t),t.click()})}async function ie(e){let t=await e.text();try{return JSON.parse(t)}catch(a){throw new Error(`JSON 解析失败：${x(a)}`)}}function oe(e,t){return`${String(e||"").trim().replace(/[\\/:*?"<>|]+/g,"-").slice(0,80)||t}.json`}function U(e,t){let a=e.querySelector(t);return a instanceof HTMLInputElement||a instanceof HTMLTextAreaElement||a instanceof HTMLSelectElement?a.value:""}function j(e){return`<div class="bsx-empty">${L(e)}</div>`}function ce(e){return`<div class="bsx-error">读取失败：${L(x(e))}</div>`}function I(e){return Array.from(String(e||"?").trim())[0]||"?"}function de(e){let t=J(`api/characters/${encodeURIComponent(e)}/avatar`);return`${t}${t.includes("?")?"&":"?"}v=${Date.now()}`}function $e(e){return String(e||"").split(/\r?\n/).map(t=>t.trim()).filter(Boolean)}function le(e,t){let a=String(e||"").trim();if(!a)return t;try{return JSON.parse(a)}catch(s){throw new Error(`JSON 格式错误：${x(s)}`)}}var ve=["alloy","echo","fable","onyx","nova","shimmer"];function He(e){let t=e&&!ve.includes(e)?[e,...ve]:ve;return['<option value="">跟随全局</option>'].concat(t.map(a=>`<option value="${a}"${a===e?" selected":""}>${a}</option>`)).join("")}async function Ce(e){if(!e||!/^image\//.test(e.type))throw new Error("请选择图片文件");let t=URL.createObjectURL(e);try{let a=await new Promise((o,S)=>{let g=new Image;g.onload=()=>o(g),g.onerror=()=>S(new Error("图片读取失败")),g.src=t}),n=Math.min(1,1024/Math.max(a.naturalWidth,a.naturalHeight)),r=document.createElement("canvas");r.width=Math.max(1,Math.round(a.naturalWidth*n)),r.height=Math.max(1,Math.round(a.naturalHeight*n));let i=r.getContext("2d");if(!i)throw new Error("浏览器无法处理图片");i.drawImage(a,0,0,r.width,r.height);let c=await new Promise(o=>r.toBlob(o,"image/png"));if(!c)throw new Error("图片转 PNG 失败");return c}finally{URL.revokeObjectURL(t)}}var k=C,b={chats:[],selected:null,data:null,error:""};function me(e){return`${e.kind}:${e.group_id||e.character_id||e.owner||""}:${e.chat_id||e.chat}`}function je(e){return e?{kind:e.kind||"",owner:e.group_id||e.character_id||e.owner||"",chat:e.chat_id||e.chat||"",title:e.title||e.chat_id||e.chat||""}:null}function be(e,t=""){return e?e.kind==="group"?`api/groups/${encodeURIComponent(e.owner)}/chats/${encodeURIComponent(e.chat)}/state${t}`:`api/chats/${encodeURIComponent(e.owner)}/${encodeURIComponent(e.chat)}/state${t}`:""}function ot(){return b.chats.length?b.chats.map(e=>{let t=e.group_id||e.character_id||"";return`
      <button class="bsx-row ${b.selected&&me(e)===me(b.selected)?"active":""}" type="button"
        data-scene-kind="${k(e.kind)}" data-scene-owner="${k(t)}" data-scene-chat="${k(e.chat_id)}"
        data-scene-title="${k(e.title||e.chat_id)}">
        <span class="bsx-avatar">${k(I(e.owner_name||t))}</span>
        <span class="bsx-row-text"><b>${k(e.title||e.chat_id)}</b><small>${k(e.owner_name||t)} · ${k(e.chat_id)}</small></span>
      </button>`}).join(""):j("还没有可编辑的会话，先在舞台里聊一句")}function G(e,t,a,s,{type:n="text",textarea:r=!1}={}){let i=`belief-${t}-${Math.random().toString(36).slice(2,8)}`,c=r?`<textarea id="${i}" data-belief-key="${k(t)}" rows="2">${k(s||"")}</textarea>`:`<input id="${i}" data-belief-key="${k(t)}" type="${k(n)}" value="${k(s??"")}" autocomplete="off" />`;return`<div class="bsx-field"><label for="${i}">${k(a)}</label>${c}</div>`}function Ne(e={}){return`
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
    </article>`}function ct(e){let t=Array.isArray(e.causal)?e.causal:[],a=Array.isArray(e.offscreen)?e.offscreen:[],s=Array.isArray(e.plans)?e.plans:[],n=o=>o.kind==="reaction"?`${o.from||"?"} → ${o.to||"?"}`:o.source==="director"||o.kind==="director"?"导演调度":"玩家 → 在场",r=t.length?t.slice().reverse().map(o=>`<li><b>第 ${k(o.turn)} 拍</b> <span class="sub">${k(n(o))}</span> · 因：${k(o.cause||"—")} → 果：${k(o.effect||"未落地")} <span class="sub">${o.status==="open"?"待续":"已闭合"}</span></li>`).join(""):'<li class="bsx-note">还没有因果记录；下一拍生成后自动积累。</li>',i=a.length?a.slice().reverse().map(o=>`<li><b>${k(o.name||"?")}</b> · ${k(o.action||"—")}${o.intent?` → 打算：${k(o.intent)}`:""}</li>`).join(""):'<li class="bsx-note">导演还没有写角色暗线；打开导演后，没开口的角色也会推进自己的事。</li>',c=s.length?s.map(o=>`<li><b>${k(o.name||"?")}</b> · 目标：${k(o.goal||"—")} · 这一步：${k(o.current_step||"—")}${o.blocker?` · 卡点：${k(o.blocker)}`:""} <span class="sub">${k(o.status||"active")} · 第 ${k(o.updated_turn)} 拍</span></li>`).join(""):'<li class="bsx-note">还没有角色计划；导演写出暗线后会自动沉淀。</li>';return`<div class="bsx-card" style="margin-bottom:10px">
    <header><b>因果链 · 暗线 · 计划</b><span class="sub">只读 · 存在聊天 header</span></header>
    <div class="bsx-grid">
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">最近因果</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${r}</ul></div>
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">角色暗线</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${i}</ul></div>
      <div style="grid-column:1/-1"><div class="bsx-detail-head"><h3 style="font-size:14px">角色当前计划</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${c}</ul></div>
    </div>
  </div>`}function dt(){if(!b.selected)return j("从左侧选择一个会话");if(b.error)return`<div class="bsx-error">${k(b.error)}</div>`;if(!b.data)return'<div class="bsx-loading">读取本场状态…</div>';let e=b.data.scene||{},t=Number.isFinite(Number(e.day))&&e.day!==null&&e.day!==""?e.day:"",a=b.data.beliefs||[];return`
    <div class="bsx-detail-head">
      <div><h3>${k(b.selected.title||b.selected.chat)}</h3><span class="sub">${k(b.selected.kind==="group"?"群聊":"单聊")} · ${k(b.selected.owner)} / ${k(b.selected.chat)} · 只在生成本场时注入</span></div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="scene-refresh">重新读取</button>
        <button class="bsx-btn" type="button" data-act="scene-extract">从最近对话推断</button>
        <button class="bsx-btn primary" type="button" data-act="scene-save">保存本场状态</button>
      </div>
    </div>
    <div class="bsx-note">场景状态和角色认知存在聊天 header 里，会跟着分支、导出和恢复一起走。角色认知只注入对应角色自己的提示词。</div>
    ${ct(b.data)}
    <div class="bsx-card" style="margin-bottom:10px">
      <header><b>场景图</b><button class="bsx-btn" type="button" data-act="scene-image">${e.image_url?"重新生成":"按本场状态生成"}</button></header>
      ${e.image_url?`<img src="${k(J(e.image_url))}" alt="本场场景图" style="width:100%;border-radius:8px;display:block" />`:'<p class="bsx-note" style="margin:0">还没有场景图。生成时会读取地点、在场、最近事件和补充，不需要再写提示词。</p>'}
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
      <div class="bsx-cards" data-beliefs>${a.length?a.map(Ne).join(""):'<div class="bsx-empty">还没有角色认知</div>'}</div>
    </form>`}function X(e){e.innerHTML=O({kicker:"World · Scene",title:"场景状态",count:`${b.chats.length} 个会话`,rows:ot(),detail:dt()})}async function ze(e){e.innerHTML='<div class="bsx-loading">读取会话…</div>';let t=await w("api/chats/recent?limit=100");b.chats=(Array.isArray(t)?t:[]).filter(a=>a.kind==="character"||a.kind==="group"),b.selected&&(b.selected=je(b.chats.find(a=>me(a)===me(b.selected)))),!b.selected&&b.chats.length&&(b.selected=je(b.chats[0])),b.data=null,b.error="",X(e),b.selected&&await ue(e,b.selected)}async function ue(e,t){b.error="",b.data=null,X(e);try{b.data=await w(be(t))}catch(a){b.error=x(a)}X(e)}function pe(e,t){let a=e.querySelector(`[name="${t}"]`);return a instanceof HTMLInputElement||a instanceof HTMLTextAreaElement||a instanceof HTMLSelectElement?a.value.trim():""}function Oe(e){return String(e||"").split(/[,，、\n]+/).map(t=>t.trim()).filter(Boolean)}function lt(e){return String(e||"").split(/\n+/).map(t=>t.trim()).filter(Boolean)}async function Ie(e){let t=e.querySelector("[data-scene-form]");if(!t||!b.selected)return!1;let a=[...t.querySelectorAll("[data-belief]")].map(n=>{let r=c=>{let o=n.querySelector(`[data-belief-key="${c}"]`);return o instanceof HTMLInputElement||o instanceof HTMLTextAreaElement?o.value:""},i=Number(r("trust"));return{actor_id:String(r("actor_id")).trim(),target_id:String(r("target_id")).trim(),attitude:String(r("attitude")).trim(),trust:Number.isFinite(i)?i:0,knows:Oe(r("knows")),notes:String(r("notes")).trim()}}).filter(n=>n.actor_id&&n.target_id),s={scene:{location:pe(t,"scene-location"),present:Oe(pe(t,"scene-present")),recent_events:lt(pe(t,"scene-events")),notes:pe(t,"scene-notes"),image_url:b.data?.scene?.image_url??null},beliefs:a};try{return b.data=await _("PUT",be(b.selected),s),b.error="",X(e),d("本场状态已保存"),!0}catch(n){return d(x(n),!0),!1}}function Pe(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,s=a.closest("[data-scene-kind]");if(s){let r=s.dataset.sceneKind||"",i=s.dataset.sceneOwner||"",c=s.dataset.sceneChat||"",o=s.dataset.sceneTitle||c;b.selected={kind:r,owner:i,chat:c,title:o},await ue(e,b.selected);return}let n=a.closest("[data-act]")?.dataset.act;if(n==="scene-refresh"){b.selected&&await ue(e,b.selected);return}if(n==="belief-add"){let r=e.querySelector("[data-beliefs]");if(!r)return;r.querySelector(".bsx-empty")&&(r.innerHTML=""),r.insertAdjacentHTML("beforeend",Ne());return}if(n==="belief-del"){a.closest("[data-belief]")?.remove();return}if(n==="scene-extract"){if(!b.selected)return;let r=a.closest("[data-act]");r&&(r.disabled=!0);try{b.data=await _("POST",be(b.selected,"/extract"),{limit:20}),b.error="",X(e),d("已推断，确认后点保存")}catch(i){d(x(i),!0)}finally{r?.isConnected&&(r.disabled=!1)}return}if(n==="scene-image"){if(!b.selected)return;let r=a.closest("[data-act]");r&&(r.disabled=!0);try{if(!await Ie(e))return;d("正在按本场状态生成场景图…");let i=await _("POST",be(b.selected,"/image"),{});d(i.url?"场景图已生成并写回本场状态":"场景图已生成"),await ue(e,b.selected)}catch(i){d(`生成场景图失败：${x(i)}`,!0)}finally{r?.isConnected&&(r.disabled=!1)}return}n==="scene-save"&&await Ie(e)}))}var E=C,l={sets:[],cards:[],selectedId:"",imageReady:!1,imageModel:"",busy:!1,error:"",notice:""};function Y(e,t=""){return`api/characters/${encodeURIComponent(e)}/expressions${t}`}function F(){return l.sets.find(e=>e.character_id===l.selectedId)||null}function pt(){return l.cards.find(e=>e.id===l.selectedId)||null}function Je(e){return(e?.items||[]).filter(t=>t.url).length}function Ae(e,t){return/^#[0-9a-fA-F]{6}$/.test(String(e||""))?String(e):t}function ut(){return l.cards.length?l.cards.map(e=>{let t=l.sets.find(s=>s.character_id===e.id),a=Je(t);return`
      <button class="bsx-row ${e.id===l.selectedId?"active":""}" type="button" data-expression-id="${E(e.id)}">
        <span class="bsx-avatar">${E((e.name||"角").slice(0,1))}</span>
        <span class="bsx-row-text"><b>${E(e.name||e.id)}</b><small>${a}/10 张表情</small></span>
      </button>`}).join(""):'<div class="bsx-empty">还没有角色，先去角色库建一个。</div>'}function mt(e){let t={...xe,...e?.palette||{}},a=(s,n)=>`
    <label class="expr-color">
      <span>${n}</span>
      <input type="color" data-palette="${s}" value="${Ae(t[s],xe[s])}">
      <code>${E(Ae(t[s],xe[s]))}</code>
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
    </div>`}function bt(e,t){let a=e.emotion,s=e.label||Ge.find(([r])=>r===a)?.[1]||a,n=e.url?J(e.url):"";return`
    <article class="expr-card ${l.busy?"busy":""}" data-emotion="${a}">
      <div class="expr-thumb">
        ${n?`<img src="${E(n)}" alt="${E(s)}">`:"<span>未生成</span>"}
        <em>${E(s)}</em>
      </div>
      <div class="expr-meta"><b>${E(s)}</b><small>${E(a)}${e.source?` · ${E(e.source)}`:""}</small></div>
      <div class="expr-actions">
        <button type="button" data-act="expr-one-svg" ${l.busy?"disabled":""}>SVG</button>
        <button type="button" data-act="expr-one-image" ${l.busy||!l.imageReady?"disabled":""}>模型</button>
        <button type="button" data-act="expr-one-portrait" ${l.busy||!l.imageReady?"disabled":""} title="基于角色参考图保持同一角色，只换表情">立绘</button>
        <button type="button" data-act="expr-upload" ${l.busy?"disabled":""}>上传</button>
        ${n?`<button type="button" data-act="expr-clear" ${l.busy?"disabled":""}>清空</button>`:""}
      </div>
      <input type="file" data-expr-file accept="image/png,image/jpeg,image/webp" hidden>
    </article>`}function xt(){let e=pt(),t=F();if(!e)return'<div class="bsx-empty">左侧选一个角色，开始做表情差分。</div>';let a=new Map((t?.items||[]).map(r=>[r.emotion||"",r])),s=Ge.map(([r,i])=>{let c=a.get(r);return c?{...c,emotion:r,label:String(c.label||i)}:{emotion:r,label:i,url:null}}),n=Je(t);return`
    <div class="bsx-detail-head">
      <div>
        <h3>${E(e.name||e.id)}</h3>
        <span class="sub">${n}/10 张 · ${l.imageReady?`生图服务 ${E(l.imageModel||"已配置")}`:"未配置图像服务，当前只用代码 SVG"}</span>
      </div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="expr-save" ${l.busy?"disabled":""}>保存配色</button>
        <button class="bsx-btn primary" type="button" data-act="expr-missing" ${l.busy?"disabled":""}>补齐 SVG</button>
        <button class="bsx-btn" type="button" data-act="expr-redraw" ${l.busy?"disabled":""}>重绘 SVG</button>
        <button class="bsx-btn" type="button" data-act="expr-image" ${l.busy||!l.imageReady?"disabled":""}>模型补缺</button>
        <button class="bsx-btn" type="button" data-act="expr-portrait-all" ${l.busy||!l.imageReady?"disabled":""}>立绘全套</button>
      </div>
    </div>
    ${l.error?`<div class="bsx-error" style="margin-bottom:10px">${E(l.error)}</div>`:""}
    ${l.busy?'<div class="expr-busy">正在生成，十张图会逐张落盘，不要关页面。</div>':""}
    <div class="bsx-note">
      默认走自建 SVG 工作流：不依赖模型、十张图同一套发型与配色，适合先把角色立住。
      配了支持图片编辑的图像端点后，可用“立绘”基于角色主头像或已有 PNG 表情做一致性立绘重绘；
      重绘结果会替换该情绪，失败不会清掉旧图。
      ${(t?.items||[]).some(r=>r.url&&!String(r.url).endsWith(".svg"))?`<label class="expr-color" style="margin-top:6px"><span>立绘参考</span><select data-expr-reference><option value="">角色主头像</option>${(t?.items||[]).filter(r=>r.url&&!String(r.url).endsWith(".svg")).map(r=>`<option value="${E(r.emotion||"")}">已有表情 · ${E(r.label||r.emotion||"")}</option>`).join("")}</select><code>image_edit</code></label>`:""}
    </div>
    <form data-expr-palette autocomplete="off">${mt(t)}</form>
    <div class="expr-grid">${s.map(r=>bt(r,e)).join("")}</div>`}function N(e){e.innerHTML=O({kicker:"People · Expressions",title:"表情差分",count:`${l.cards.length} 个角色`,rows:ut(),detail:xt()})}async function Ue(e){e.innerHTML='<div class="bsx-loading">读取表情集…</div>',l.error="",l.notice="";try{let[t,a,s]=await Promise.all([w("api/expressions"),w("api/characters"),w("api/settings").catch(()=>null)]);l.sets=Array.isArray(t)?t:[],l.cards=Array.isArray(a)?a:[],l.imageReady=!!s?.services?.image,l.imageModel=s?.services?.image_model||"",l.cards.some(n=>n.id===l.selectedId)||(l.selectedId=l.cards[0]?.id||"")}catch(t){l.error=x(t),e.innerHTML=ce(t);return}N(e)}function De(e){let t=F(),a={};return e.querySelectorAll("[data-palette]").forEach(s=>{let n=s.dataset.palette;n&&(a[n]=s.value)}),{palette:{...xe,...t?.palette||{},...a},hair_style:U(e,"[data-hair-style]")||t?.hair_style||"bob"}}function ge(e){if(!e?.character_id)return;let t=l.sets.findIndex(a=>a.character_id===e.character_id);t>=0?l.sets[t]=e:l.sets.push(e)}function fe(){window.dispatchEvent(new CustomEvent("dimworld:expressions-changed"))}async function gt(e){let t=F();if(!t||l.busy)return;let a=t.character_id;if(!a)return;let s=De(e);l.busy=!0,N(e);try{let n=await w(Y(a)),r=await _("PUT",Y(a),{palette:s.palette,hair_style:s.hair_style,items:n.items||[]});ge(r),l.notice="配色已保存",l.error="",fe(),d("配色已保存")}catch(n){l.error=x(n),d(l.error,!0)}finally{l.busy=!1,e.isConnected&&N(e)}}async function D(e,t,a){let s=F();if(!s||l.busy)return;let n=s.character_id;if(!n)return;let r=De(e),i=e.querySelector("[data-expr-reference]")?.value||void 0,c=i?{...t,reference_emotion:i}:t;l.busy=!0,l.error="",N(e);try{let o=await _("POST",Y(n,"/generate"),{...c,...r});ge(o),l.notice=a,fe(),d(a)}catch(o){l.error=x(o),d(l.error,!0)}finally{l.busy=!1,e.isConnected&&N(e)}}async function ft(e,t){let a=F();if(!a||l.busy||!t)return;let s=a.character_id;if(s){l.busy=!0,l.error="",N(e);try{let n=await _("DELETE",Y(s,`/${encodeURIComponent(t)}`));ge(n),l.notice="已清空",fe(),d("已清空该表情")}catch(n){l.error=x(n),d(l.error,!0)}finally{l.busy=!1,e.isConnected&&N(e)}}}async function ht(e,t,a){let s=F();if(!s||!t||l.busy)return;let n=s.character_id;if(n){if(a.size>8*1024*1024){d("图片不能超过 8 MB",!0);return}if(!["image/png","image/jpeg","image/webp"].includes(a.type)){d("只支持 PNG / JPEG / WebP，SVG 请用代码生成",!0);return}l.busy=!0,l.error="",N(e);try{let r=await fetch(T(Y(n,`/${encodeURIComponent(t)}/upload`)),R({method:"POST",headers:{"content-type":a.type},body:a}));if(!r.ok){let i=`${r.status} ${r.statusText}`;try{i=(await r.json()).error||i}catch{}throw new Error(i)}ge(await r.json()),l.notice="上传完成",fe(),d("上传完成")}catch(r){l.error=x(r),d(l.error,!0)}finally{l.busy=!1,e.isConnected&&N(e)}}}function qe(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("submit",t=>t.preventDefault()),e.addEventListener("click",async t=>{let a=t.target,s=a.closest("[data-expression-id]");if(s){if(l.busy){d("正在生成，稍等再切角色",!0);return}l.selectedId=s.dataset.expressionId||"",l.error="",l.notice="",N(e);return}let r=a.closest("[data-act]")?.dataset.act;if(!r)return;if(r==="expr-save"){await gt(e);return}if(r==="expr-missing"){await D(e,{engine:"svg",overwrite:!1},"已补齐缺失的 SVG 表情");return}if(r==="expr-redraw"){await D(e,{engine:"svg",overwrite:!0},"十张 SVG 已重绘");return}if(r==="expr-image"){await D(e,{engine:"image",overwrite:!1},"模型已补齐缺失表情");return}if(r==="expr-portrait-all"){if(!window.confirm("用参考立绘重绘全部 10 张表情？会替换现有图片，失败不会清掉旧图。"))return;await D(e,{engine:"image_edit",overwrite:!0},"十张立绘表情已重绘");return}let i=a.closest("[data-emotion]"),c=i?.dataset.emotion;if(r==="expr-one-svg"){await D(e,{engine:"svg",overwrite:!0,emotions:[c]},"该表情已用 SVG 重绘");return}if(r==="expr-one-image"){await D(e,{engine:"image",overwrite:!0,emotions:[c]},"该表情已用模型重绘");return}if(r==="expr-one-portrait"){await D(e,{engine:"image_edit",overwrite:!0,emotions:[c]},"该表情已用立绘编辑重绘");return}if(r==="expr-upload"){i?.querySelector("[data-expr-file]")?.click();return}r==="expr-clear"&&await ft(e,c)}),e.addEventListener("change",async t=>{let a=t.target.closest("[data-expr-file]");if(!a)return;let s=a.closest("[data-emotion]"),n=a.files?.[0];a.value="",n&&s&&await ht(e,s.dataset.emotion,n)}))}var Ge=[["neutral","平静"],["smile","微笑"],["laugh","大笑"],["shy","害羞"],["sad","难过"],["angry","生气"],["surprised","惊讶"],["thinking","思考"],["sleepy","困倦"],["smug","得意"]],xe={hair:"#f2a7c3",eye:"#6ec8ff",skin:"#ffe6d8",outfit:"#3a3f5c",accent:"#ff7aa2"};var u=C,m={list:[],card:null,selected:""};function wt(e){let t=!e.id,a=e.has_avatar&&e.id?`<img src="${u(de(e.id))}" alt="">`:u(I(e.name));return`
    <form class="bsx-form" data-form="character" autocomplete="off">
      <div class="bsx-detail-head">
        <div><h3>${u(t?"新角色":e.name||"未命名")}</h3><span class="sub">${u(t?"保存后写入角色库":`ID · ${e.id}`)}</span></div>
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
        ${$("名称","name",e.name)}
        ${$("创作者","creator",e.creator)}
        ${$("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
        ${$("版本","character_version",e.character_version)}
        <div class="bsx-field"><label for="bsx-character-voice">朗读音色</label><select id="bsx-character-voice" name="voice">${He(e.voice||"")}</select></div>
      </div>
      ${$("描述","description",e.description,{textarea:!0,rows:4})}
      ${$("人格","personality",e.personality,{textarea:!0,rows:3})}
      ${$("场景","scenario",e.scenario,{textarea:!0,rows:3})}
      ${$("开场白","first_mes",e.first_mes,{textarea:!0,rows:3})}
      ${$("备选开场（每行一条）","alternate_greetings_text",(e.alternate_greetings||[]).join(`
`),{textarea:!0,rows:3})}
      ${$("群专用开场（每行一条）","group_only_greetings_text",(e.group_only_greetings||[]).join(`
`),{textarea:!0,rows:3})}
      ${$("对话示例","mes_example",e.mes_example,{textarea:!0,rows:4})}
      ${$("作者注","creator_notes",e.creator_notes,{textarea:!0,rows:3})}
      ${$("系统提示","system_prompt",e.system_prompt,{textarea:!0,rows:3})}
      ${$("后置指令","post_history_instructions",e.post_history_instructions,{textarea:!0,rows:3})}
      ${$("内嵌世界书 JSON（entries 数组）","character_book_json",e.character_book?JSON.stringify(e.character_book,null,2):"",{textarea:!0,rows:4})}
      ${$("正则脚本 JSON 数组（find / replace / enabled / placement / minDepth / maxDepth / runOnEdit / promptOnly）","regex_scripts_json",JSON.stringify(e.regex_scripts||[],null,2),{textarea:!0,rows:4})}
      ${$("深度提示 JSON（depth / prompt / role）","depth_prompt_json",e.depth_prompt?JSON.stringify(e.depth_prompt,null,2):"",{textarea:!0,rows:3})}
    </form>`}function Se(e){let t=m.list||[],a=t.length?t.map(n=>`
      <button class="bsx-row ${n.id===m.selected?"active":""}" type="button" data-char="${u(n.id)}">
        <span class="bsx-avatar" data-role="char-row-avatar">${n.has_avatar?`<img src="${u(de(n.id))}" alt="">`:u(I(n.name))}</span>
        <span class="bsx-row-text"><b>${u(n.name||n.id)}</b><small>${u((n.tags||[]).slice(0,3).join(" · ")||n.id)}</small></span>
      </button>`).join(""):j("还没有角色"),s=m.card?wt(m.card):'<div class="bsx-detail-head"><div><h3>角色库</h3><span class="sub">选择左侧角色，或新建一张卡</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="char-new">新建角色</button></div></div>';e.innerHTML=O({kicker:"Cast",title:"角色库",count:`${t.length} 张`,rows:a,detail:s})}function Ke(e,t,a,s=a){let n=u(I(m.card?.name||t)),r=a?`<img src="${u(de(t))}" alt="">`:n,i=e.querySelector('[data-role="char-avatar-preview"]');i&&(i.innerHTML=r);for(let o of e.querySelectorAll("[data-char]")){if(o.dataset.char!==t)continue;let S=o.querySelector('[data-role="char-row-avatar"]');S&&(S.innerHTML=r)}let c=e.querySelector('[data-act="char-avatar-clear"]');c&&(c.hidden=!s)}async function Ee(e){if(e.innerHTML='<div class="bsx-loading">读取角色库…</div>',m.list=await w("api/characters"),m.card&&!m.list.some(t=>t.id===m.card.id)&&(m.card=null),!m.card&&m.list.length&&(m.selected=m.list[0].id,m.card=await w(`api/characters/${encodeURIComponent(m.selected)}`)),m.card?.id){let t=m.list.find(a=>a.id===m.card.id);m.card.has_avatar=!!t?.has_avatar,m.card.has_custom_avatar=!!t?.has_custom_avatar}Se(e)}function yt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,s=a.closest("[data-char]");if(s&&e.contains(s)){try{m.selected=s.dataset.char||"",m.card=await w(`api/characters/${encodeURIComponent(m.selected)}`),m.card.has_avatar=!!m.list?.find(r=>r.id===m.selected)?.has_avatar,m.card.has_custom_avatar=!!m.list?.find(r=>r.id===m.selected)?.has_custom_avatar,Se(e)}catch(r){d(x(r),!0)}return}let n=a.closest("[data-act]")?.dataset.act;if(n==="char-avatar-pick"){e.querySelector('[data-role="char-avatar-input"]')?.click();return}if(n==="char-avatar-clear"&&m.card?.id){if(!confirm("恢复角色卡自带头像？当前上传的头像会被删除。"))return;try{await _("DELETE",`api/characters/${encodeURIComponent(m.card.id)}/avatar`),m.list=await w("api/characters");let r=m.list.find(i=>i.id===m.card.id);m.card.has_avatar=!!r?.has_avatar,m.card.has_custom_avatar=!1,Ke(e,m.card.id,m.card.has_avatar,!1),d("已恢复默认头像"),window.dispatchEvent(new CustomEvent("dimworld:character-avatar-changed",{detail:{id:m.card.id}}))}catch(r){d(x(r),!0)}return}if(n==="char-new"&&(m.selected="",m.card={name:"新角色",tags:[],has_avatar:!1,has_custom_avatar:!1},Se(e),e.querySelector('input[name="name"]')?.focus()),n==="char-delete"&&m.card?.id){if(!confirm(`删除角色「${m.card.name||m.card.id}」？聊天记录会保留。`))return;try{await _("DELETE",`api/characters/${encodeURIComponent(m.card.id)}`),m.card=null,m.selected="",await Ee(e),d("角色已删除")}catch(r){d(x(r),!0)}}}),e.addEventListener("change",async t=>{let a=t.target.closest('[data-role="char-avatar-input"]');if(!a)return;let s=a.files?.[0];a.value="",s&&await vt(e,s)}),e.addEventListener("submit",async t=>{let a=t.target;if(a.dataset.form!=="character")return;t.preventDefault();let s=new FormData(a),n={...m.card};for(let r of["name","creator","character_version","description","personality","scenario","first_mes","mes_example","creator_notes","system_prompt","post_history_instructions"])n[r]=String(s.get(r)??"");n.tags=String(s.get("tags")||"").split(",").map(r=>r.trim()).filter(Boolean),n.voice=String(s.get("voice")||"").trim()||null;try{if(n.alternate_greetings=$e(s.get("alternate_greetings_text")),n.group_only_greetings=$e(s.get("group_only_greetings_text")),n.character_book=le(s.get("character_book_json"),null),n.regex_scripts=le(s.get("regex_scripts_json"),[]),n.depth_prompt=le(s.get("depth_prompt_json"),null),n.character_book!==null&&(typeof n.character_book!="object"||Array.isArray(n.character_book)))throw new Error("内嵌世界书必须是 JSON 对象");if(!Array.isArray(n.regex_scripts))throw new Error("正则脚本必须是 JSON 数组");if(n.depth_prompt!==null&&(typeof n.depth_prompt!="object"||Array.isArray(n.depth_prompt)))throw new Error("深度提示必须是 JSON 对象");delete n.has_avatar;let r=typeof n.id=="string"?n.id:"",i=r?await P(`api/characters/${encodeURIComponent(r)}`,n):await V("api/characters",n);m.card=i,m.selected=i.id||"",await Ee(e),d("角色已保存")}catch(r){d(x(r),!0)}}))}async function vt(e,t){if(!m.card?.id){d("先保存角色，再上传头像",!0);return}try{d("正在处理头像…");let a=await Ce(t),s=await fetch(T(`api/characters/${encodeURIComponent(m.card.id)}/avatar`),R({method:"PUT",headers:{"content-type":"image/png"},body:a}));if(!s.ok){let r=await s.json().catch(()=>({}));throw new Error(r.error||`上传失败（${s.status}）`)}m.card.has_avatar=!0,m.card.has_custom_avatar=!0;let n=m.list?.find(r=>r.id===m.card.id);n&&(n.has_avatar=!0),n&&(n.has_custom_avatar=!0),Ke(e,m.card.id,!0,!0),d("头像已更新"),window.dispatchEvent(new CustomEvent("dimworld:character-avatar-changed",{detail:{id:m.card.id}}))}catch(a){d(`头像上传失败：${x(a)}`,!0)}}var y={list:[],name:"",book:null};function Qe(e){let t=y.list||[],a=t.length?t.map(n=>`
      <button class="bsx-row ${n.name===y.name?"active":""}" type="button" data-world="${u(n.name)}">
        <span class="bsx-avatar">${u(I(n.name))}</span>
        <span class="bsx-row-text"><b>${u(n.name)}</b><small>${u(String(n.entries??0))} 条设定</small></span>
      </button>`).join(""):j("还没有世界书"),s=y.book?`
      <div class="bsx-detail-head">
        <div><h3>${u(y.name)}</h3><span class="sub">JSON · 保存时按 entries 对象写入</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="world-new">新建</button>
          <button class="bsx-btn" type="button" data-act="world-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="world-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="world-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="world-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">键名是条目 UID，值是世界书条目。可以直接改 JSON；保存前会校验对象结构。</p>
      <textarea class="bsx-json" id="bsx-world-json" name="world-json" aria-label="世界书 entries JSON" data-role="world-json" spellcheck="false">${u(JSON.stringify(y.book.entries||{},null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>世界书</h3><span class="sub">选择左侧世界书，或新建一本</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button></div></div>';e.innerHTML=O({kicker:"World",title:"世界书",count:`${t.length} 本`,rows:a,detail:s})}async function Z(e){e.innerHTML='<div class="bsx-loading">读取世界书…</div>',y.list=await w("api/worlds"),y.name&&!y.list.some(t=>t.name===y.name)&&(y.book=null),!y.book&&y.list.length&&(y.name=y.list[0].name,y.book=await w(`api/worlds/${encodeURIComponent(y.name)}`)),Qe(e)}function $t(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,s=a.closest("[data-world]");if(s&&e.contains(s)){try{y.name=s.dataset.world||"",y.book=await w(`api/worlds/${encodeURIComponent(y.name)}`),Qe(e)}catch(r){d(x(r),!0)}return}let n=a.closest("[data-act]")?.dataset.act;if(n==="world-import")try{let r=await se();if(!r)return;let i=await ie(r),c=i&&typeof i=="object"&&!Array.isArray(i)?i:null,o=c?c.entries??c:null;if(!o||typeof o!="object"||Array.isArray(o))throw new Error("世界书 JSON 必须是 { entries: {...} } 或条目对象");let S=r.name.replace(/\.json$/i,""),g=String(c?.name||S||"导入世界书").trim();if(y.list?.some(H=>H.name===g)&&!confirm(`世界书「${g}」已存在，覆盖？`))return;await V(`api/worlds/${encodeURIComponent(g)}`,{entries:o}),y.name=g,y.book={entries:o},await Z(e),d(`世界书「${g}」已导入 ${Object.keys(o).length} 条`)}catch(r){d(`导入世界书失败：${x(r)}`,!0)}if(n==="world-export"&&y.name)try{await Q(`api/worlds/${encodeURIComponent(y.name)}/export`,oe(y.name,"world"))}catch(r){d(`导出世界书失败：${x(r)}`,!0)}if(n==="world-new"){let r=prompt("世界书名称");if(!r||!r.trim())return;try{let i=await V(`api/worlds/${encodeURIComponent(r.trim())}`,{entries:{}});y.name=i.name||r.trim(),y.book={entries:{}},await Z(e),d("世界书已创建")}catch(i){d(x(i),!0)}}if(n==="world-save"&&y.name)try{let r=U(e,'[data-role="world-json"]')||"{}",i=JSON.parse(r);if(!i||typeof i!="object"||Array.isArray(i))throw new Error("entries 必须是对象");await P(`api/worlds/${encodeURIComponent(y.name)}`,{entries:i}),y.book={entries:i},await Z(e),d("世界书已保存")}catch(r){d(x(r),!0)}if(n==="world-delete"&&y.name){if(!confirm(`删除世界书「${y.name}」？`))return;try{await _("DELETE",`api/worlds/${encodeURIComponent(y.name)}`),y.name="",y.book=null,await Z(e),d("世界书已删除")}catch(r){d(x(r),!0)}}}))}var p={scopes:[],scope:null,records:[],record:null,isNew:!1,status:"",graph:null,showGraph:!1};function Xe(e){let t=new URLSearchParams;t.set("scope_type",e.type);for(let a of["character_id","chat_id","group_id","world_id"]){let s=e[a];typeof s=="string"&&s&&t.set(a,s)}return p.status&&t.set("status",p.status),t.toString()}function kt(e){return{active:"有效",superseded:"已被取代",archived:"已归档"}[e||""]||e||"有效"}function Fe(e){if(!e)return"";let t=new Date(Number(e));if(Number.isNaN(t.getTime()))return"";let a=s=>String(s).padStart(2,"0");return`${t.getFullYear()}-${a(t.getMonth()+1)}-${a(t.getDate())}T${a(t.getHours())}:${a(t.getMinutes())}`}function Be(e){let t=String(e||"").trim();if(!t)return null;let a=Date.parse(t);return Number.isFinite(a)?a:null}function ke(e){return("label"in e?e.label:void 0)||e.scope?.type||"记忆"}function St(e){return{relationship:"#b85c5c",task:"#b08948",item:"#5c8b6a",event:"#6b6f9e",state:"#7b6a9e",entity:"#8a7a66",character:"#3d3a34"}[e]||"#7d776d"}function Et(e){let t=e.nodes||[];if(t.length<=1)return'<div class="bsx-note">这个作用域还没有足够的记忆画图。</div>';let a=760,s=420,n=a/2,r=s/2,i=t.filter(v=>v.kind!=="character"&&v.kind!=="entity"),c=t.filter(v=>v.kind==="entity"),o=new Map;i.forEach((v,z)=>{let M=Math.PI*2*z/Math.max(1,i.length)-Math.PI/2;o.set(v.id,{x:n+Math.cos(M)*135,y:r+Math.sin(M)*135})});let S=new Map;c.forEach((v,z)=>{let M=Math.PI*2*z/Math.max(1,c.length)-Math.PI/2+.18;S.set(v.id,{x:n+Math.cos(M)*235,y:r+Math.sin(M)*235})});let g=v=>v==="root"?{x:n,y:r}:o.get(v)||S.get(v)||{x:n,y:r},H=(e.edges||[]).map(v=>{let z=g(v.source),M=g(v.target),W=v.kind==="subject";return`<g><line x1="${z.x}" y1="${z.y}" x2="${M.x}" y2="${M.y}" stroke="${W?"rgba(61,58,52,.22)":"rgba(61,58,52,.42)"}" stroke-width="${W?1:1.6}"><title>${u(v.label)}</title></line></g>`}).join(""),te=t.map(v=>{let z=g(v.id),M=v.id==="root",W=M?34:v.kind==="entity"?20:23,tt=St(v.kind),at=u(v.label.length>12?`${v.label.slice(0,12)}…`:v.label);return`<g class="bsx-graph-node"${v.record_id?` data-mem-graph-record="${u(v.record_id)}"`:""} transform="translate(${z.x} ${z.y})" style="cursor:${v.record_id?"pointer":"default"}">
      <circle r="${W}" fill="${tt}" opacity="${M?.95:.82}" stroke="rgba(255,255,255,.7)" stroke-width="2"><title>${u(v.detail||v.label)}</title></circle>
      <text y="${W+15}" text-anchor="middle" font-size="${M?13:11}" fill="#3d3a34">${at}</text>
    </g>`}).join("");return`<div class="bsx-note" style="display:flex;justify-content:space-between;gap:10px;align-items:center"><span>${["relationship","task","item","event","state","fact"].map(v=>`${{relationship:"关系",task:"任务",item:"物品",event:"事件",state:"状态",fact:"事实"}[v]} ${e.counts[v]||0}`).join(" · ")}</span><span class="dim">点节点跳到对应记忆</span></div>
    <div style="overflow:auto;border:1px solid var(--line);border-radius:14px;background:rgba(255,255,255,.35);margin-bottom:12px">
      <svg viewBox="0 0 ${a} ${s}" style="width:100%;min-width:560px;display:block">${H}${te}</svg>
    </div>`}function q(e){let t=p.scopes||[],a=t.length?t.map(o=>`
      <button class="bsx-row ${p.scope&&JSON.stringify(o.scope)===JSON.stringify(p.scope)?"active":""}" type="button" data-mem-scope="${u(JSON.stringify(o.scope))}">
        <span class="bsx-avatar">${u(I(ke(o)))}</span>
        <span class="bsx-row-text"><b>${u(ke(o))}</b><small>${u(o.owner||"")} · ${u(String(o.count??0))} 条</small></span>
      </button>`).join(""):j("暂无记忆作用域"),s=p.records||[],n=s.length?s.map(o=>`
      <button class="bsx-card" type="button" data-mem-record="${u(o.id)}" style="text-align:left;width:100%;cursor:pointer">
        <header><b>${u(o.kind||"fact")}</b><span>${u(String(o.importance??0))} 重要度 · ${u(kt(o.status))}</span></header>
        <p>${u(o.text||"")}</p>
        <div class="meta">${(o.tags||[]).map(S=>`<span class="bsx-tag">${u(S)}</span>`).join("")}${o.audit?.length?`<span class="bsx-tag">审计 ${o.audit.length}</span>`:""}</div>
      </button>`).join(""):j("这个作用域还没有记忆"),r=p.record?_t(p.record,p.isNew):'<p class="bsx-note">选择一条记忆进行编辑，或新增一条。</p>',i=[["","全部状态"],["active","有效"],["superseded","已被取代"],["archived","已归档"]],c=`
    <div class="bsx-detail-head">
      <div><h3>${u(p.scope?ke(t.find(o=>JSON.stringify(o.scope)===JSON.stringify(p.scope))||{scope:p.scope}):"记忆")}</h3><span class="sub">按作用域隔离 · 有有效期 · 归档不物理删除</span></div>
      <div class="bsx-actions">
        <select class="bsx-select" data-mem-status aria-label="按状态筛选">${i.map(([o,S])=>`<option value="${o}" ${p.status===o?"selected":""}>${S}</option>`).join("")}</select>
        <button class="bsx-btn" type="button" data-act="mem-graph">${p.showGraph?"收起图谱":"看图谱"}</button>
        <button class="bsx-btn primary" type="button" data-act="mem-new">新增记忆</button>
      </div>
    </div>
    ${p.showGraph&&p.graph?Et(p.graph):""}
    <div class="bsx-cards">${n}</div>
    ${r}`;e.innerHTML=O({kicker:"Memory",title:"记忆",count:`${s.length} 条`,rows:a,detail:c})}function _t(e,t){let a=["fact","event","relationship","promise","preference","secret","world_state","summary"],s=[["active","有效"],["superseded","已被取代"],["archived","已归档"]],n=(e.audit||[]).slice(-6).reverse();return`
    <form class="bsx-form" data-form="memory" autocomplete="off" style="margin-top:12px;padding-top:12px;border-top:1px dashed var(--line)">
      <div class="bsx-detail-head">
        <div><h3>${u(t?"新增记忆":"编辑记忆")}</h3><span class="sub">${u(e.id||"尚未保存")}</span></div>
        <div class="bsx-actions">
          ${t?"":`<button class="bsx-btn" type="button" data-act="mem-archive">${e.status==="archived"?"恢复":"归档"}</button>`}
          ${t?"":'<button class="bsx-btn danger" type="button" data-act="mem-purge">隐私删除</button>'}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-grid">
        <div class="bsx-field"><label for="bsx-memory-kind">类型</label><select id="bsx-memory-kind" name="kind">${a.map(r=>`<option value="${r}" ${e.kind===r?"selected":""}>${r}</option>`).join("")}</select></div>
        <div class="bsx-field"><label for="bsx-memory-status">状态</label><select id="bsx-memory-status" name="status">${s.map(([r,i])=>`<option value="${r}" ${(e.status||"active")===r?"selected":""}>${i}</option>`).join("")}</select></div>
        ${$("主体","subject",e.subject||"")}
        ${$("重要度 0-100","importance",e.importance??50,{type:"number"})}
        ${$("可信度 0-1","confidence",e.confidence??.8,{type:"number"})}
        ${$("生效开始","valid_from_ms",Fe(e.valid_from_ms),{type:"datetime-local"})}
        ${$("生效结束","valid_to_ms",Fe(e.valid_to_ms),{type:"datetime-local"})}
        <div class="bsx-field"><label for="bsx-memory-visibility">可见性</label><select id="bsx-memory-visibility" name="visibility">${[["shared","shared · 作用域内公开"],["private","private · 指定角色"],["faction","faction · 指定阵营/角色"],["character_only","character_only · 仅所属角色"]].map(([r,i])=>`<option value="${r}" ${(e.visibility||"shared")===r?"selected":""}>${i}</option>`).join("")}</select></div>
        ${$("可见角色/阵营（逗号分隔）","visible_to",(e.visible_to||[]).join(", "),{placeholder:"lyra, night-watch"})}
      </div>
      ${$("正文","text",e.text||"",{textarea:!0,rows:5})}
      ${$("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      ${$("覆盖的旧记忆 id（逗号分隔）","supersedes",(e.supersedes||[]).join(", "))}
      ${$("来源 source（JSON，可修正）","source",JSON.stringify(e.source||{},null,2),{textarea:!0,rows:4})}
      <p class="bsx-note">现实时钟 created_at ${u(ne(e.created_at_ms))} · updated_at ${u(ne(e.updated_at_ms))}。有效期留空表示永久有效；归档记录保留审计但不再召回。</p>
      ${n.length?`<div class="bsx-note"><b>最近审计</b>${n.map(r=>`<div>${u(r.action)} · ${u(r.actor||"system")} · ${u(ne(r.at_ms))}${r.note?` · ${u(r.note)}`:""}</div>`).join("")}</div>`:""}
    </form>`}async function B(e){e.innerHTML='<div class="bsx-loading">读取记忆库…</div>';let t=await w("api/memory/overview?all=true");if(p.scopes=t.scopes||[],!p.scope&&p.scopes.length&&(p.scope=p.scopes[0].scope),!p.scope){p.records=[],q(e);return}let a=await w(`api/memory?${Xe(p.scope)}`);p.records=a.records||[],q(e)}function Vt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,s=a.closest("[data-mem-scope]");if(s&&e.contains(s)){try{p.scope=JSON.parse(s.dataset.memScope||"{}"),p.record=null,p.isNew=!1,p.graph=null,p.showGraph=!1,await B(e)}catch(c){d(x(c),!0)}return}let n=a.closest("[data-mem-record]");if(n&&e.contains(n)){p.record=p.records.find(c=>c.id===n.dataset.memRecord)||null,p.isNew=!1,q(e);return}let r=a.closest("[data-mem-graph-record]");if(r&&e.contains(r)){p.record=p.records.find(c=>c.id===r.dataset.memGraphRecord)||null,p.isNew=!1,p.record&&q(e);return}let i=a.closest("[data-act]")?.dataset.act;if(i==="mem-graph"){if(p.showGraph){p.showGraph=!1,q(e);return}if(!p.scope)return;try{p.graph=await w(`api/memory/graph?${Xe(p.scope)}`),p.showGraph=!0,q(e)}catch(c){d(`读取记忆图谱失败：${x(c)}`,!0)}}if(i==="mem-new"&&(p.record={id:"",scope:p.scope||void 0,kind:"fact",text:"",importance:50,confidence:.8,visibility:"shared",visible_to:[],tags:[]},p.isNew=!0,q(e)),i==="mem-archive"&&p.record?.id){let c=p.record.status!=="archived";try{let o=await V("api/memory/archive",{scope:p.scope,id:p.record.id,archived:c,reason:c?"后台手动归档":"后台手动恢复"});p.record=o.record||o,await B(e),d(c?"记忆已归档，不再参与召回":"记忆已恢复")}catch(o){d(x(o),!0)}}if(i==="mem-purge"&&p.record?.id){if(!confirm("隐私删除会物理移除这条记忆，并清掉同作用域覆盖链里的 id，不能撤销。继续？"))return;try{await V("api/memory/purge",{scope:p.scope,id:p.record.id,reason:"后台隐私删除"}),p.record=null,await B(e),d("记忆已隐私删除")}catch(c){d(x(c),!0)}}}),e.addEventListener("change",async t=>{let a=t.target;a.matches("[data-mem-status]")&&(p.status=String(a.value||""),p.record=null,p.graph=null,p.showGraph=!1,await B(e))}),e.addEventListener("submit",async t=>{let a=t.target;if(a.dataset.form!=="memory")return;t.preventDefault();let s=new FormData(a),n;try{let g=JSON.parse(String(s.get("source")||"{}"));if(!g||typeof g!="object"||Array.isArray(g)){d("来源 source 必须是 JSON 对象",!0);return}n=g}catch(g){d(`来源 source 不是合法 JSON：${x(g)}`,!0);return}let r=Number(s.get("confidence")??.8),i=Number(s.get("importance")??50),c=Be(s.get("valid_from_ms")),o=Be(s.get("valid_to_ms"));if(c!==null&&o!==null&&o<=c){d("生效结束必须晚于生效开始",!0);return}let S={...p.record,id:p.record?.id||"",scope:p.scope||void 0,kind:String(s.get("kind")||"fact"),status:String(s.get("status")||"active"),subject:String(s.get("subject")||"").trim()||null,text:String(s.get("text")||"").trim(),importance:Math.max(0,Math.min(100,Number.isFinite(i)?i:50)),confidence:Math.max(0,Math.min(1,Number.isFinite(r)?r:.8)),visibility:String(s.get("visibility")||"shared"),visible_to:String(s.get("visible_to")||"").split(",").map(g=>g.trim()).filter(Boolean),tags:String(s.get("tags")||"").split(",").map(g=>g.trim()).filter(Boolean),supersedes:String(s.get("supersedes")||"").split(",").map(g=>g.trim()).filter(Boolean),valid_from_ms:c,valid_to_ms:o,source:n};try{let g=S.id?await P(`api/memory/${encodeURIComponent(S.id)}`,S):await V("api/memory",S);p.record=g.record||g,p.isNew=!1,await B(e),d("记忆已保存")}catch(g){d(x(g),!0)}}))}var f={list:[],name:"",preset:null};function Ye(e){let t=f.list||[],a=t.length?t.map(n=>`
      <button class="bsx-row ${n.name===f.name?"active":""}" type="button" data-preset="${u(n.name)}">
        <span class="bsx-avatar">${u(I(n.name))}</span>
        <span class="bsx-row-text"><b>${u(n.name)}</b><small>${u(String(n.max_context??""))} ctx · ${u(String(n.max_tokens??""))} tokens</small></span>
      </button>`).join(""):j("还没有预设"),s=f.preset?`
      <div class="bsx-detail-head">
        <div><h3>${u(f.name)}</h3><span class="sub">JSON · 保存后覆盖同名预设</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="preset-new">新建</button>
          <button class="bsx-btn" type="button" data-act="preset-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="preset-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="preset-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="preset-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">这是完整的 GenerationPreset。采样参数、上下文预算、提示词顺序都可以直接改。</p>
      <textarea class="bsx-json" id="bsx-preset-json" name="preset-json" aria-label="预设 JSON" data-role="preset-json" spellcheck="false">${u(JSON.stringify(f.preset,null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>预设</h3><span class="sub">选择左侧预设，或新建一份</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="preset-new">新建预设</button></div></div>';e.innerHTML=O({kicker:"Tone",title:"预设",count:`${t.length} 份`,rows:a,detail:s})}async function ee(e){e.innerHTML='<div class="bsx-loading">读取预设…</div>',f.list=await w("api/presets"),f.name&&!f.list.some(t=>t.name===f.name)&&(f.preset=null),!f.preset&&f.list.length&&(f.name=f.list[0].name,f.preset=await w(`api/presets/${encodeURIComponent(f.name)}`)),Ye(e)}function Mt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,s=a.closest("[data-preset]");if(s&&e.contains(s)){try{f.name=s.dataset.preset||"",f.preset=await w(`api/presets/${encodeURIComponent(f.name)}`),Ye(e)}catch(r){d(x(r),!0)}return}let n=a.closest("[data-act]")?.dataset.act;if(n==="preset-import")try{let r=await se();if(!r)return;let i=await ie(r),c=String(i?.name||r.name.replace(/\.json$/i,"")||"导入预设").trim();if(f.list?.some(S=>S.name===c)&&!confirm(`预设「${c}」已存在，覆盖？`))return;let o=await V("api/presets/import",{name:c,data:i});f.name=o.name||c,f.preset=await w(`api/presets/${encodeURIComponent(f.name)}`),await ee(e),d(`预设「${f.name}」已导入`)}catch(r){d(`导入预设失败：${x(r)}`,!0)}if(n==="preset-export"&&f.name)try{await Q(`api/presets/${encodeURIComponent(f.name)}/export`,oe(f.name,"preset"))}catch(r){d(`导出预设失败：${x(r)}`,!0)}if(n==="preset-new"){let r=prompt("预设名称");if(!r||!r.trim())return;try{let i=await V("api/presets",{name:r.trim(),preset:{}});f.name=i.name||r.trim(),f.preset=await w(`api/presets/${encodeURIComponent(f.name)}`),await ee(e),d("预设已创建")}catch(i){d(x(i),!0)}}if(n==="preset-save"&&f.name)try{let r=U(e,'[data-role="preset-json"]')||"{}",i=JSON.parse(r);if(!i||typeof i!="object"||Array.isArray(i))throw new Error("预设必须是对象");f.preset=await P(`api/presets/${encodeURIComponent(f.name)}`,i),await ee(e),d("预设已保存")}catch(r){d(x(r),!0)}if(n==="preset-delete"&&f.name){if(!confirm(`删除预设「${f.name}」？`))return;try{await _("DELETE",`api/presets/${encodeURIComponent(f.name)}`),f.name="",f.preset=null,await ee(e),d("预设已删除")}catch(r){d(x(r),!0)}}}))}var h={list:[],id:"",group:null};function Ze(e){let t=h.list||[],a=t.length?t.map(n=>`
      <button class="bsx-row ${n.id===h.id?"active":""}" type="button" data-group="${u(n.id)}">
        <span class="bsx-avatar">${u(I(n.name))}</span>
        <span class="bsx-row-text"><b>${u(n.name||n.id)}</b><small>${u(String((n.members||[]).length))} 位成员 · ${u(n.world_id||"无世界")}</small></span>
      </button>`).join(""):j("还没有群像"),s=h.group?`
      <div class="bsx-detail-head">
        <div><h3>${u(h.group.name||h.id)}</h3><span class="sub">群像 · ${u(h.id)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="group-import">导入群像</button>
          <button class="bsx-btn" type="button" data-act="group-export">导出群像</button>
          <button class="bsx-btn danger" type="button" data-act="group-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="group-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">至少保留一位成员；成员是角色卡 id。群会话和聊天记录在舞台里管理。</p>
      <textarea class="bsx-json" id="bsx-group-json" name="group-json" aria-label="群像 JSON" data-role="group-json" spellcheck="false">${u(JSON.stringify(h.group,null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>群像</h3><span class="sub">选择左侧群像查看配置</span></div></div>';e.innerHTML=O({kicker:"Cast",title:"群像",count:`${t.length} 组`,rows:a,detail:s})}async function he(e){e.innerHTML='<div class="bsx-loading">读取群像…</div>',h.list=await w("api/groups"),h.id&&!h.list.some(t=>t.id===h.id)&&(h.group=null),!h.group&&h.list.length&&(h.id=h.list[0].id,h.group=await w(`api/groups/${encodeURIComponent(h.id)}`)),Ze(e)}function Tt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,s=a.closest("[data-group]");if(s&&e.contains(s)){try{h.id=s.dataset.group||"",h.group=await w(`api/groups/${encodeURIComponent(h.id)}`),Ze(e)}catch(r){d(x(r),!0)}return}let n=a.closest("[data-act]")?.dataset.act;if(n==="group-import")try{let r=await se();if(!r)return;let i=await ie(r),c=await V("api/groups/import",i);h.id=c.id||"",h.group=c,await he(e),d(`群像「${c.name||c.id}」已导入`)}catch(r){d(`导入群像失败：${x(r)}`,!0)}if(n==="group-export"&&h.id)try{await Q(`api/groups/${encodeURIComponent(h.id)}/export`,oe(h.group?.name||h.id,"group"))}catch(r){d(`导出群像失败：${x(r)}`,!0)}if(n==="group-save"&&h.id)try{let r=U(e,'[data-role="group-json"]')||"{}",i=JSON.parse(r);if(!i||typeof i!="object"||Array.isArray(i))throw new Error("群像必须是对象");if(!Array.isArray(i.members)||!i.members?.length)throw new Error("群像至少需要一个成员");h.group=await P(`api/groups/${encodeURIComponent(h.id)}`,i),await he(e),d("群像已保存")}catch(r){d(x(r),!0)}if(n==="group-delete"&&h.id){if(!confirm(`删除群像「${h.group?.name||h.id}」？群会话会一起删除。`))return;try{await _("DELETE",`api/groups/${encodeURIComponent(h.id)}`),h.id="",h.group=null,await he(e),d("群像已删除")}catch(r){d(x(r),!0)}}}))}var A={quickReplies:[],regexRules:[]};function et(e){e.innerHTML=`
    <div class="bsx-two">
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>快捷回复</h3><span class="sub">${A.quickReplies.length} 条 · 填字或执行命令</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="quick-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / label / message / command / automation_id。command 为空时把 message 填进输入框；非空时按行执行：send / insert / regenerate / continue / swipe / toast / delay。automation_id 匹配世界书条目的 automationId 时，条目激活后自动执行。</p>
        <textarea class="bsx-json" id="bsx-quick-json" name="quick-json" aria-label="快捷回复 JSON" style="min-height:260px" data-role="quick-json" spellcheck="false">${u(JSON.stringify(A.quickReplies,null,2))}</textarea>
      </section>
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>正则规则</h3><span class="sub">${A.regexRules.length} 条 · 生成前后替换</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="regex-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / name / pattern / replacement / enabled / target / min_depth / max_depth / display_only / prompt_only / run_on_edit。target 可选 user_input / assistant / slash_command（旁白与斜杠命令消息）/ world_info / reasoning / both。depth 省略或为 0 时只改当前这条消息；填 3 表示连同最近三条历史一起改（只改送进 prompt 的副本，不动聊天文件）。display_only 设为 true 时后端完全不碰它，只在工作台渲染消息时执行——适合"把星号换成动作描写""把 OOC 隐藏起来"这类只想换个看法、不想改存档的规则。prompt_only 设为 true 时只在拼提示词时生效（世界书正文、送进 prompt 的历史/当前输入副本；target=world_info 时 atDepth 条目还会按 min_depth/max_depth 过滤条目深度），不改落盘正文与显示。run_on_edit 设为 true 时，用户编辑已保存消息并保存后会重新套用这条规则；默认 false（编辑保存不改写用户输入的内容）。</p>
        <textarea class="bsx-json" id="bsx-regex-json" name="regex-json" aria-label="正则规则 JSON" style="min-height:260px" data-role="regex-json" spellcheck="false">${u(JSON.stringify(A.regexRules,null,2))}</textarea>
      </section>
    </div>`}async function Rt(e){e.innerHTML='<div class="bsx-loading">读取快捷回复与正则…</div>';let[t,a]=await Promise.all([w("api/quick-replies"),w("api/regex-rules")]);A.quickReplies=t||[],A.regexRules=a||[],et(e)}function Lt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target.closest("[data-act]")?.dataset.act;if(a!=="quick-save"&&a!=="regex-save")return;let s=a==="quick-save";try{let n=U(e,`[data-role="${s?"quick":"regex"}-json"]`)||"[]",r=JSON.parse(n);if(!Array.isArray(r))throw new Error("必须是数组");await P(s?"api/quick-replies":"api/regex-rules",r),s?A.quickReplies=r:A.regexRules=r,et(e),d("已保存")}catch(n){d(x(n),!0)}}))}var _e={data:null};function Ht(e){let t=_e.data?.extensions||[],a=_e.data?.summary||{},s=t.length?t.map(n=>`
      <article class="bsx-ext ${n.enabled?"":"off"}">
        <header>
          <div><b>${u(n.label||n.id)}</b><br><code>${u(n.id)}</code> <span class="bsx-tag">${n.builtin?"内置":"外部"}</span></div>
          <button class="bsx-btn ${n.enabled?"":"primary"}" type="button" data-ext="${u(n.id)}" data-enabled="${n.enabled?"1":"0"}">${n.enabled?"停用":"启用"}</button>
        </header>
        <p>${u(n.description||"")}</p>
        <div class="meta">${(n.endpoints||[]).map(r=>`<span class="bsx-tag">${u(r)}</span>`).join("")}</div>
      </article>`).join(""):j("没有已注册扩展");e.innerHTML=`
    <div class="bsx-detail-head">
      <div><h3>扩展</h3><span class="sub">${u(String(a.enabled??""))} 启用 / ${u(String(a.total??t.length))} 总计 · 改动即时生效</span></div>
      <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="ext-reload">重新扫描 data/extensions</button></div>
    </div>
    <div class="bsx-ext-grid">${s}</div>`}async function Ve(e){e.innerHTML='<div class="bsx-loading">读取扩展…</div>',_e.data=await w("api/extensions"),Ht(e)}function Ct(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target;if(a.closest("[data-act]")?.dataset.act==="ext-reload"){try{await V("api/extensions/reload",{}),await Ve(e),d("扩展清单已重新扫描")}catch(i){d(x(i),!0)}return}let n=a.closest("[data-ext]");if(!n||!e.contains(n))return;let r=n.dataset.enabled==="1";try{await V(`api/extensions/${encodeURIComponent(n.dataset.ext||"")}`,{enabled:!r}),await Ve(e),d(r?"扩展已停用":"扩展已启用")}catch(i){d(x(i),!0)}}))}var jt=e=>({characters:e.querySelector("#panel-characters"),expressions:e.querySelector("#panel-expressions"),worlds:e.querySelector("#panel-worlds"),memory:e.querySelector("#panel-memory"),scene:e.querySelector("#panel-scene"),presets:e.querySelector("#panel-presets"),groups:e.querySelector("#panel-groups"),actions:e.querySelector("#panel-actions"),extensions:e.querySelector("#panel-extensions")}),We={characters:Ee,expressions:Ue,worlds:Z,memory:B,scene:ze,presets:ee,groups:he,actions:Rt,extensions:Ve},Ot={characters:yt,expressions:qe,worlds:$t,memory:Vt,scene:Pe,presets:Mt,groups:Tt,actions:Lt,extensions:Ct};function Er(e,{tab:t="characters",onTabChange:a}={}){if(!e)throw new Error("mountBackstage: root is required");Le();let s=jt(e);for(let[i,c]of Object.entries(s)){if(!c)throw new Error(`mountBackstage: missing panel-${i}`);Ot[i](c)}let n={tab:s[t]?t:"characters"};function r(i){let c=s[i]?i:"characters";n.tab=c;let o=s[c];if(!o)return c;e.querySelectorAll("[data-tab]").forEach(H=>{H.classList.toggle("active",H.dataset.tab===c)}),Object.entries(s).forEach(([H,te])=>{te&&(te.hidden=H!==c)});let S=e.querySelector(`[data-tab="${c}"] span`)?.textContent?.trim()||e.querySelector(`[data-tab="${c}"]`)?.textContent?.trim()||"",g=e.querySelector("#crumb");return g&&(g.textContent=S),a?.(c),Promise.resolve(We[c](o)).catch(H=>{o.innerHTML=ce(H),d(x(H),!0)}),c}return e.querySelectorAll("[data-tab]").forEach(i=>{i.addEventListener("click",()=>r(i.dataset.tab||""))}),w("api/server").then(i=>{let c=e.querySelector("#serverModel"),o=e.querySelector("#serverData");c&&(c.textContent=i.model||"—"),o&&(o.textContent=i.data_dir||"—")}).catch(i=>console.warn("后台 server 信息读取失败",i)),w("api/settings").then(i=>{let c=e.querySelector("#providerName"),o=e.querySelector("#tokenizerName");c&&(c.textContent=ye(i.provider,i.api_base)),o&&(o.textContent=i.services?.embedding_model||"hash")}).catch(i=>console.warn("后台 settings 信息读取失败",i)),r(n.tab),{setTab:r,getTab:()=>n.tab,reload:()=>{let i=s[n.tab];return i?We[n.tab](i):Promise.resolve()}}}export{Er as mountBackstage};
