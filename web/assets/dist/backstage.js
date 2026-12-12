var Fe=(()=>{let e=location.pathname.replace(/\/[^/]*$/,"");return e==="/"?"":e.replace(/\/$/,"")})();function g(e){if(e instanceof Error)return e.message;if(typeof e=="string")return e;try{return JSON.stringify(e)}catch{return String(e)}}function M(e){return`${Fe}/${e}`.replace(/\/{2,}/g,"/")}var ee="dimworld_token";(()=>{try{let e=new URL(location.href),t=e.searchParams.get("token");if(!t||!t.trim())return;localStorage.setItem(ee,t.trim()),e.searchParams.delete("token"),history.replaceState(null,"",`${e.pathname}${e.search}${e.hash}`)}catch{}})();function U(){try{return localStorage.getItem(ee)||""}catch{return""}}function T(e={}){let t=U();if(!t)return e;let a=new Headers(e.headers||{});return a.set("x-dimworld-token",t),{...e,headers:a}}function We(){try{localStorage.removeItem(ee)}catch{}}function de(){let e=window.prompt("这个服务开启了访问令牌校验。请输入访问令牌（启动参数 --token 或环境变量 DIMWORLD_TOKEN）：");if(!e||!e.trim())return!1;try{localStorage.setItem(ee,e.trim())}catch{}return!0}function D(e){let t=M(e),a=U();if(!a)return t;let i=t.includes("?")?"&":"?";return`${t}${i}token=${encodeURIComponent(a)}`}async function G(e,t=""){let a=/^https?:\/\//i.test(e)?e:M(e),i=new URL(a,location.href).origin===location.origin,r=i?T():{},n=await fetch(a,r);if(n.status===401&&i){if(!U()&&!de())throw new Error("需要访问令牌");n=await fetch(a,T())}if(!n.ok){let k=`${n.status} ${n.statusText}`;try{let x=await n.json();typeof x.error=="string"&&x.error&&(k=x.error)}catch{}throw new Error(k)}let s=await n.blob(),d=URL.createObjectURL(s),c=document.createElement("a");c.href=d,c.download=t||"",c.rel="noopener",document.body.append(c),c.click(),c.remove(),setTimeout(()=>URL.revokeObjectURL(d),6e4)}typeof document<"u"&&document.addEventListener("click",e=>{let t=e.target;if(!(t instanceof Element))return;let a=t.closest("a[href]");if(!a||a.target==="_blank"||a.hasAttribute("data-no-fetch"))return;let i;try{i=new URL(a.href,location.href)}catch{return}i.origin===location.origin&&/\/(export|download)(\/|$)/.test(i.pathname)&&(e.preventDefault(),G(i.href,a.getAttribute("download")||"").catch(r=>l(`下载失败：${g(r)}`,!0)))},!0);async function Ke(e,t={}){let a=await fetch(M(e),T(t));return a.status!==401||!U()&&!de()||(a=await fetch(M(e),T(t)),a.status!==401)||(We(),!de())?a:fetch(M(e),T(t))}async function Se(e,t={}){let a=await Ke(e,t);if(!a.ok){let i=`${a.status} ${a.statusText}`;try{let r=await a.json();typeof r.error=="string"&&r.error&&(i=r.error)}catch{}throw new Error(i)}return{data:await a.json(),response:a}}async function $(e,t={}){return(await Se(e,t)).data}function Ee(e,t,a){let i=new Headers(a.headers||{});return i.has("content-type")||i.set("content-type","application/json"),{...a,method:e,headers:i,body:JSON.stringify(t??{})}}function S(e,t=void 0,a={}){return $(e,Ee("POST",t,a))}function j(e,t=void 0,a={}){return $(e,Ee("PUT",t,a))}function te(e){return String(e??"").replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;").replace(/'/g,"&#39;")}document.addEventListener("error",e=>{let t=e.target;if(!(t instanceof HTMLImageElement)||!t.classList.contains("avatar")&&!t.classList.contains("msg-avatar"))return;t.hidden=!0;let a=t.nextElementSibling;a instanceof HTMLElement&&a.classList.contains("avatar-fallback")&&(a.hidden=!1)},!0);var Z={openai:"OpenAI",deepseek:"DeepSeek",moonshot:"Moonshot",openrouter:"OpenRouter",mistralai:"Mistral",groq:"Groq",xai:"xAI",fireworks:"Fireworks",siliconflow:"SiliconFlow",custom:"自定义 / 本地",claude:"Anthropic Claude",makersuite:"Google Gemini","text-generation-webui":"Text Generation WebUI",koboldai:"KoboldAI"};function le(e,t=""){let a=String(e||"").trim().toLowerCase(),i=String(t||"").trim();return a==="custom"||a==="openai"&&i&&!/^https:\/\/api\.openai\.com(?:\/|$)/i.test(i)?Z.custom:Z[a]||String(e||"")||Z.custom}var ke=0;function l(e,t=!1){let a=document.getElementById("toast");a&&(a.textContent=e,a.classList.toggle("error",t),a.hidden=!1,clearTimeout(ke),ke=setTimeout(()=>{a.hidden=!0},t?4200:2400))}var o=te,Qe=`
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

`;function Xe(){if(document.getElementById("backstageRuntimeStyle"))return;let e=document.createElement("style");e.id="backstageRuntimeStyle",e.textContent=Qe,document.head.append(e)}async function V(e,t,a){let i={},r={method:e,headers:i};a!==void 0&&(i["content-type"]="application/json",r.body=JSON.stringify(a));let n=await fetch(M(t),T(r));if(!n.ok){let s=`${n.status} ${n.statusText}`;try{s=(await n.json()).error||s}catch{}throw new Error(s)}return n.status===204?null:n.json()}function O({kicker:e,title:t,count:a,rows:i,detail:r}){return`
    <div class="bsx">
      <aside class="bsx-list">
        <div class="bsx-head">
          <div><div class="eyebrow">${o(e)}</div><h2>${o(t)}</h2></div>
          <div class="bsx-count">${o(a)}</div>
        </div>
        <div class="bsx-rows">${i}</div>
      </aside>
      <section class="bsx-detail">${r}</section>
    </div>`}function y(e,t,a,{textarea:i=!1,rows:r=3,type:n="text",placeholder:s=""}={}){let d=o(a??""),c=`bsx-${t}`;return i?`<div class="bsx-field"><label for="${c}">${o(e)}</label><textarea id="${c}" name="${o(t)}" rows="${r}">${d}</textarea></div>`:`<div class="bsx-field"><label for="${c}">${o(e)}</label><input id="${c}" name="${o(t)}" type="${o(n)}" value="${d}" placeholder="${o(s)}" autocomplete="off" /></div>`}function pe(e){let t=Number(e);return!Number.isFinite(t)||t<=0?"—":new Date(t).toLocaleString("zh-CN",{hour12:!1})}function we(){return new Promise(e=>{let t=document.createElement("input");t.type="file",t.accept="application/json,.json",t.hidden=!0,t.addEventListener("change",()=>{let a=t.files?.[0]||null;t.remove(),e(a)}),t.addEventListener("cancel",()=>{t.remove(),e(null)}),document.body.appendChild(t),t.click()})}async function ye(e){let t=await e.text();try{return JSON.parse(t)}catch(a){throw new Error(`JSON 解析失败：${g(a)}`)}}function ve(e,t){return`${String(e||"").trim().replace(/[\\/:*?"<>|]+/g,"-").slice(0,80)||t}.json`}function X(e,t){let a=e.querySelector(t);return a instanceof HTMLInputElement||a instanceof HTMLTextAreaElement||a instanceof HTMLSelectElement?a.value:""}function H(e){return`<div class="bsx-empty">${o(e)}</div>`}function Ce(e){return`<div class="bsx-error">读取失败：${o(g(e))}</div>`}function I(e){return Array.from(String(e||"?").trim())[0]||"?"}function $e(e){let t=D(`api/characters/${encodeURIComponent(e)}/avatar`);return`${t}${t.includes("?")?"&":"?"}v=${Date.now()}`}function _e(e){return String(e||"").split(/\r?\n/).map(t=>t.trim()).filter(Boolean)}function ue(e,t){let a=String(e||"").trim();if(!a)return t;try{return JSON.parse(a)}catch(i){throw new Error(`JSON 格式错误：${g(i)}`)}}var me=["alloy","echo","fable","onyx","nova","shimmer"];function Ye(e){let t=e&&!me.includes(e)?[e,...me]:me;return['<option value="">跟随全局</option>'].concat(t.map(a=>`<option value="${a}"${a===e?" selected":""}>${a}</option>`)).join("")}async function Ze(e){if(!e||!/^image\//.test(e.type))throw new Error("请选择图片文件");let t=URL.createObjectURL(e);try{let a=await new Promise((c,k)=>{let x=new Image;x.onload=()=>c(x),x.onerror=()=>k(new Error("图片读取失败")),x.src=t}),r=Math.min(1,1024/Math.max(a.naturalWidth,a.naturalHeight)),n=document.createElement("canvas");n.width=Math.max(1,Math.round(a.naturalWidth*r)),n.height=Math.max(1,Math.round(a.naturalHeight*r));let s=n.getContext("2d");if(!s)throw new Error("浏览器无法处理图片");s.drawImage(a,0,0,n.width,n.height);let d=await new Promise(c=>n.toBlob(c,"image/png"));if(!d)throw new Error("图片转 PNG 失败");return d}finally{URL.revokeObjectURL(t)}}var m={list:[],card:null,selected:""};function et(e){let t=!e.id,a=e.has_avatar&&e.id?`<img src="${o($e(e.id))}" alt="">`:o(I(e.name));return`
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
        <div class="bsx-field"><label for="bsx-character-voice">朗读音色</label><select id="bsx-character-voice" name="voice">${Ye(e.voice||"")}</select></div>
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
    </form>`}function ge(e){let t=m.list||[],a=t.length?t.map(r=>`
      <button class="bsx-row ${r.id===m.selected?"active":""}" type="button" data-char="${o(r.id)}">
        <span class="bsx-avatar" data-role="char-row-avatar">${r.has_avatar?`<img src="${o($e(r.id))}" alt="">`:o(I(r.name))}</span>
        <span class="bsx-row-text"><b>${o(r.name||r.id)}</b><small>${o((r.tags||[]).slice(0,3).join(" · ")||r.id)}</small></span>
      </button>`).join(""):H("还没有角色"),i=m.card?et(m.card):'<div class="bsx-detail-head"><div><h3>角色库</h3><span class="sub">选择左侧角色，或新建一张卡</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="char-new">新建角色</button></div></div>';e.innerHTML=O({kicker:"Cast",title:"角色库",count:`${t.length} 张`,rows:a,detail:i})}function Ie(e,t,a,i=a){let r=o(I(m.card?.name||t)),n=a?`<img src="${o($e(t))}" alt="">`:r,s=e.querySelector('[data-role="char-avatar-preview"]');s&&(s.innerHTML=n);for(let c of e.querySelectorAll("[data-char]")){if(c.dataset.char!==t)continue;let k=c.querySelector('[data-role="char-row-avatar"]');k&&(k.innerHTML=n)}let d=e.querySelector('[data-act="char-avatar-clear"]');d&&(d.hidden=!i)}async function xe(e){if(e.innerHTML='<div class="bsx-loading">读取角色库…</div>',m.list=await $("api/characters"),m.card&&!m.list.some(t=>t.id===m.card.id)&&(m.card=null),!m.card&&m.list.length&&(m.selected=m.list[0].id,m.card=await $(`api/characters/${encodeURIComponent(m.selected)}`)),m.card?.id){let t=m.list.find(a=>a.id===m.card.id);m.card.has_avatar=!!t?.has_avatar,m.card.has_custom_avatar=!!t?.has_custom_avatar}ge(e)}function tt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,i=a.closest("[data-char]");if(i&&e.contains(i)){try{m.selected=i.dataset.char||"",m.card=await $(`api/characters/${encodeURIComponent(m.selected)}`),m.card.has_avatar=!!m.list?.find(n=>n.id===m.selected)?.has_avatar,m.card.has_custom_avatar=!!m.list?.find(n=>n.id===m.selected)?.has_custom_avatar,ge(e)}catch(n){l(g(n),!0)}return}let r=a.closest("[data-act]")?.dataset.act;if(r==="char-avatar-pick"){e.querySelector('[data-role="char-avatar-input"]')?.click();return}if(r==="char-avatar-clear"&&m.card?.id){if(!confirm("恢复角色卡自带头像？当前上传的头像会被删除。"))return;try{await V("DELETE",`api/characters/${encodeURIComponent(m.card.id)}/avatar`),m.list=await $("api/characters");let n=m.list.find(s=>s.id===m.card.id);m.card.has_avatar=!!n?.has_avatar,m.card.has_custom_avatar=!1,Ie(e,m.card.id,m.card.has_avatar,!1),l("已恢复默认头像"),window.dispatchEvent(new CustomEvent("dimworld:character-avatar-changed",{detail:{id:m.card.id}}))}catch(n){l(g(n),!0)}return}if(r==="char-new"&&(m.selected="",m.card={name:"新角色",tags:[],has_avatar:!1,has_custom_avatar:!1},ge(e),e.querySelector('input[name="name"]')?.focus()),r==="char-delete"&&m.card?.id){if(!confirm(`删除角色「${m.card.name||m.card.id}」？聊天记录会保留。`))return;try{await V("DELETE",`api/characters/${encodeURIComponent(m.card.id)}`),m.card=null,m.selected="",await xe(e),l("角色已删除")}catch(n){l(g(n),!0)}}}),e.addEventListener("change",async t=>{let a=t.target.closest('[data-role="char-avatar-input"]');if(!a)return;let i=a.files?.[0];a.value="",i&&await at(e,i)}),e.addEventListener("submit",async t=>{let a=t.target;if(a.dataset.form!=="character")return;t.preventDefault();let i=new FormData(a),r={...m.card};for(let n of["name","creator","character_version","description","personality","scenario","first_mes","mes_example","creator_notes","system_prompt","post_history_instructions"])r[n]=String(i.get(n)??"");r.tags=String(i.get("tags")||"").split(",").map(n=>n.trim()).filter(Boolean),r.voice=String(i.get("voice")||"").trim()||null;try{if(r.alternate_greetings=_e(i.get("alternate_greetings_text")),r.group_only_greetings=_e(i.get("group_only_greetings_text")),r.character_book=ue(i.get("character_book_json"),null),r.regex_scripts=ue(i.get("regex_scripts_json"),[]),r.depth_prompt=ue(i.get("depth_prompt_json"),null),r.character_book!==null&&(typeof r.character_book!="object"||Array.isArray(r.character_book)))throw new Error("内嵌世界书必须是 JSON 对象");if(!Array.isArray(r.regex_scripts))throw new Error("正则脚本必须是 JSON 数组");if(r.depth_prompt!==null&&(typeof r.depth_prompt!="object"||Array.isArray(r.depth_prompt)))throw new Error("深度提示必须是 JSON 对象");delete r.has_avatar;let n=typeof r.id=="string"?r.id:"",s=n?await j(`api/characters/${encodeURIComponent(n)}`,r):await S("api/characters",r);m.card=s,m.selected=s.id||"",await xe(e),l("角色已保存")}catch(n){l(g(n),!0)}}))}async function at(e,t){if(!m.card?.id){l("先保存角色，再上传头像",!0);return}try{l("正在处理头像…");let a=await Ze(t),i=await fetch(M(`api/characters/${encodeURIComponent(m.card.id)}/avatar`),T({method:"PUT",headers:{"content-type":"image/png"},body:a}));if(!i.ok){let n=await i.json().catch(()=>({}));throw new Error(n.error||`上传失败（${i.status}）`)}m.card.has_avatar=!0,m.card.has_custom_avatar=!0;let r=m.list?.find(n=>n.id===m.card.id);r&&(r.has_avatar=!0),r&&(r.has_custom_avatar=!0),Ie(e,m.card.id,!0,!0),l("头像已更新"),window.dispatchEvent(new CustomEvent("dimworld:character-avatar-changed",{detail:{id:m.card.id}}))}catch(a){l(`头像上传失败：${g(a)}`,!0)}}var w={list:[],name:"",book:null};function Ne(e){let t=w.list||[],a=t.length?t.map(r=>`
      <button class="bsx-row ${r.name===w.name?"active":""}" type="button" data-world="${o(r.name)}">
        <span class="bsx-avatar">${o(I(r.name))}</span>
        <span class="bsx-row-text"><b>${o(r.name)}</b><small>${o(String(r.entries??0))} 条设定</small></span>
      </button>`).join(""):H("还没有世界书"),i=w.book?`
      <div class="bsx-detail-head">
        <div><h3>${o(w.name)}</h3><span class="sub">JSON · 保存时按 entries 对象写入</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="world-new">新建</button>
          <button class="bsx-btn" type="button" data-act="world-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="world-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="world-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="world-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">键名是条目 UID，值是世界书条目。可以直接改 JSON；保存前会校验对象结构。</p>
      <textarea class="bsx-json" id="bsx-world-json" name="world-json" aria-label="世界书 entries JSON" data-role="world-json" spellcheck="false">${o(JSON.stringify(w.book.entries||{},null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>世界书</h3><span class="sub">选择左侧世界书，或新建一本</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button></div></div>';e.innerHTML=O({kicker:"World",title:"世界书",count:`${t.length} 本`,rows:a,detail:i})}async function F(e){e.innerHTML='<div class="bsx-loading">读取世界书…</div>',w.list=await $("api/worlds"),w.name&&!w.list.some(t=>t.name===w.name)&&(w.book=null),!w.book&&w.list.length&&(w.name=w.list[0].name,w.book=await $(`api/worlds/${encodeURIComponent(w.name)}`)),Ne(e)}function nt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,i=a.closest("[data-world]");if(i&&e.contains(i)){try{w.name=i.dataset.world||"",w.book=await $(`api/worlds/${encodeURIComponent(w.name)}`),Ne(e)}catch(n){l(g(n),!0)}return}let r=a.closest("[data-act]")?.dataset.act;if(r==="world-import")try{let n=await we();if(!n)return;let s=await ye(n),d=s&&typeof s=="object"&&!Array.isArray(s)?s:null,c=d?d.entries??d:null;if(!c||typeof c!="object"||Array.isArray(c))throw new Error("世界书 JSON 必须是 { entries: {...} } 或条目对象");let k=n.name.replace(/\.json$/i,""),x=String(d?.name||k||"导入世界书").trim();if(w.list?.some(_=>_.name===x)&&!confirm(`世界书「${x}」已存在，覆盖？`))return;await S(`api/worlds/${encodeURIComponent(x)}`,{entries:c}),w.name=x,w.book={entries:c},await F(e),l(`世界书「${x}」已导入 ${Object.keys(c).length} 条`)}catch(n){l(`导入世界书失败：${g(n)}`,!0)}if(r==="world-export"&&w.name)try{await G(`api/worlds/${encodeURIComponent(w.name)}/export`,ve(w.name,"world"))}catch(n){l(`导出世界书失败：${g(n)}`,!0)}if(r==="world-new"){let n=prompt("世界书名称");if(!n||!n.trim())return;try{let s=await S(`api/worlds/${encodeURIComponent(n.trim())}`,{entries:{}});w.name=s.name||n.trim(),w.book={entries:{}},await F(e),l("世界书已创建")}catch(s){l(g(s),!0)}}if(r==="world-save"&&w.name)try{let n=X(e,'[data-role="world-json"]')||"{}",s=JSON.parse(n);if(!s||typeof s!="object"||Array.isArray(s))throw new Error("entries 必须是对象");await j(`api/worlds/${encodeURIComponent(w.name)}`,{entries:s}),w.book={entries:s},await F(e),l("世界书已保存")}catch(n){l(g(n),!0)}if(r==="world-delete"&&w.name){if(!confirm(`删除世界书「${w.name}」？`))return;try{await V("DELETE",`api/worlds/${encodeURIComponent(w.name)}`),w.name="",w.book=null,await F(e),l("世界书已删除")}catch(n){l(g(n),!0)}}}))}var u={scopes:[],scope:null,records:[],record:null,isNew:!1,status:"",graph:null,showGraph:!1};function Oe(e){let t=new URLSearchParams;t.set("scope_type",e.type);for(let a of["character_id","chat_id","group_id","world_id"]){let i=e[a];typeof i=="string"&&i&&t.set(a,i)}return u.status&&t.set("status",u.status),t.toString()}function rt(e){return{active:"有效",superseded:"已被取代",archived:"已归档"}[e||""]||e||"有效"}function Ve(e){if(!e)return"";let t=new Date(Number(e));if(Number.isNaN(t.getTime()))return"";let a=i=>String(i).padStart(2,"0");return`${t.getFullYear()}-${a(t.getMonth()+1)}-${a(t.getDate())}T${a(t.getHours())}:${a(t.getMinutes())}`}function Me(e){let t=String(e||"").trim();if(!t)return null;let a=Date.parse(t);return Number.isFinite(a)?a:null}function be(e){return("label"in e?e.label:void 0)||e.scope?.type||"记忆"}function it(e){return{relationship:"#b85c5c",task:"#b08948",item:"#5c8b6a",event:"#6b6f9e",state:"#7b6a9e",entity:"#8a7a66",character:"#3d3a34"}[e]||"#7d776d"}function st(e){let t=e.nodes||[];if(t.length<=1)return'<div class="bsx-note">这个作用域还没有足够的记忆画图。</div>';let a=760,i=420,r=a/2,n=i/2,s=t.filter(v=>v.kind!=="character"&&v.kind!=="entity"),d=t.filter(v=>v.kind==="entity"),c=new Map;s.forEach((v,L)=>{let E=Math.PI*2*L/Math.max(1,s.length)-Math.PI/2;c.set(v.id,{x:r+Math.cos(E)*135,y:n+Math.sin(E)*135})});let k=new Map;d.forEach((v,L)=>{let E=Math.PI*2*L/Math.max(1,d.length)-Math.PI/2+.18;k.set(v.id,{x:r+Math.cos(E)*235,y:n+Math.sin(E)*235})});let x=v=>v==="root"?{x:r,y:n}:c.get(v)||k.get(v)||{x:r,y:n},_=(e.edges||[]).map(v=>{let L=x(v.source),E=x(v.target),q=v.kind==="subject";return`<g><line x1="${L.x}" y1="${L.y}" x2="${E.x}" y2="${E.y}" stroke="${q?"rgba(61,58,52,.22)":"rgba(61,58,52,.42)"}" stroke-width="${q?1:1.6}"><title>${o(v.label)}</title></line></g>`}).join(""),Y=t.map(v=>{let L=x(v.id),E=v.id==="root",q=E?34:v.kind==="entity"?20:23,Ge=it(v.kind),Be=o(v.label.length>12?`${v.label.slice(0,12)}…`:v.label);return`<g class="bsx-graph-node"${v.record_id?` data-mem-graph-record="${o(v.record_id)}"`:""} transform="translate(${L.x} ${L.y})" style="cursor:${v.record_id?"pointer":"default"}">
      <circle r="${q}" fill="${Ge}" opacity="${E?.95:.82}" stroke="rgba(255,255,255,.7)" stroke-width="2"><title>${o(v.detail||v.label)}</title></circle>
      <text y="${q+15}" text-anchor="middle" font-size="${E?13:11}" fill="#3d3a34">${Be}</text>
    </g>`}).join("");return`<div class="bsx-note" style="display:flex;justify-content:space-between;gap:10px;align-items:center"><span>${["relationship","task","item","event","state","fact"].map(v=>`${{relationship:"关系",task:"任务",item:"物品",event:"事件",state:"状态",fact:"事实"}[v]} ${e.counts[v]||0}`).join(" · ")}</span><span class="dim">点节点跳到对应记忆</span></div>
    <div style="overflow:auto;border:1px solid var(--line);border-radius:14px;background:rgba(255,255,255,.35);margin-bottom:12px">
      <svg viewBox="0 0 ${a} ${i}" style="width:100%;min-width:560px;display:block">${_}${Y}</svg>
    </div>`}function N(e){let t=u.scopes||[],a=t.length?t.map(c=>`
      <button class="bsx-row ${u.scope&&JSON.stringify(c.scope)===JSON.stringify(u.scope)?"active":""}" type="button" data-mem-scope="${o(JSON.stringify(c.scope))}">
        <span class="bsx-avatar">${o(I(be(c)))}</span>
        <span class="bsx-row-text"><b>${o(be(c))}</b><small>${o(c.owner||"")} · ${o(String(c.count??0))} 条</small></span>
      </button>`).join(""):H("暂无记忆作用域"),i=u.records||[],r=i.length?i.map(c=>`
      <button class="bsx-card" type="button" data-mem-record="${o(c.id)}" style="text-align:left;width:100%;cursor:pointer">
        <header><b>${o(c.kind||"fact")}</b><span>${o(String(c.importance??0))} 重要度 · ${o(rt(c.status))}</span></header>
        <p>${o(c.text||"")}</p>
        <div class="meta">${(c.tags||[]).map(k=>`<span class="bsx-tag">${o(k)}</span>`).join("")}${c.audit?.length?`<span class="bsx-tag">审计 ${c.audit.length}</span>`:""}</div>
      </button>`).join(""):H("这个作用域还没有记忆"),n=u.record?ot(u.record,u.isNew):'<p class="bsx-note">选择一条记忆进行编辑，或新增一条。</p>',s=[["","全部状态"],["active","有效"],["superseded","已被取代"],["archived","已归档"]],d=`
    <div class="bsx-detail-head">
      <div><h3>${o(u.scope?be(t.find(c=>JSON.stringify(c.scope)===JSON.stringify(u.scope))||{scope:u.scope}):"记忆")}</h3><span class="sub">按作用域隔离 · 有有效期 · 归档不物理删除</span></div>
      <div class="bsx-actions">
        <select class="bsx-select" data-mem-status aria-label="按状态筛选">${s.map(([c,k])=>`<option value="${c}" ${u.status===c?"selected":""}>${k}</option>`).join("")}</select>
        <button class="bsx-btn" type="button" data-act="mem-graph">${u.showGraph?"收起图谱":"看图谱"}</button>
        <button class="bsx-btn primary" type="button" data-act="mem-new">新增记忆</button>
      </div>
    </div>
    ${u.showGraph&&u.graph?st(u.graph):""}
    <div class="bsx-cards">${r}</div>
    ${n}`;e.innerHTML=O({kicker:"Memory",title:"记忆",count:`${i.length} 条`,rows:a,detail:d})}function ot(e,t){let a=["fact","event","relationship","promise","preference","secret","world_state","summary"],i=[["active","有效"],["superseded","已被取代"],["archived","已归档"]],r=(e.audit||[]).slice(-6).reverse();return`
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
        <div class="bsx-field"><label for="bsx-memory-status">状态</label><select id="bsx-memory-status" name="status">${i.map(([n,s])=>`<option value="${n}" ${(e.status||"active")===n?"selected":""}>${s}</option>`).join("")}</select></div>
        ${y("主体","subject",e.subject||"")}
        ${y("重要度 0-100","importance",e.importance??50,{type:"number"})}
        ${y("可信度 0-1","confidence",e.confidence??.8,{type:"number"})}
        ${y("故事内时间","in_world_time",e.in_world_time||"",{placeholder:"第 3 天傍晚"})}
        ${y("生效开始","valid_from_ms",Ve(e.valid_from_ms),{type:"datetime-local"})}
        ${y("生效结束","valid_to_ms",Ve(e.valid_to_ms),{type:"datetime-local"})}
        <div class="bsx-field"><label for="bsx-memory-visibility">可见性</label><select id="bsx-memory-visibility" name="visibility">${[["shared","shared · 作用域内公开"],["private","private · 指定角色"],["faction","faction · 指定阵营/角色"],["character_only","character_only · 仅所属角色"]].map(([n,s])=>`<option value="${n}" ${(e.visibility||"shared")===n?"selected":""}>${s}</option>`).join("")}</select></div>
        ${y("可见角色/阵营（逗号分隔）","visible_to",(e.visible_to||[]).join(", "),{placeholder:"lyra, night-watch"})}
      </div>
      ${y("正文","text",e.text||"",{textarea:!0,rows:5})}
      ${y("标签（逗号分隔）","tags",(e.tags||[]).join(", "))}
      ${y("覆盖的旧记忆 id（逗号分隔）","supersedes",(e.supersedes||[]).join(", "))}
      ${y("来源 source（JSON，可修正）","source",JSON.stringify(e.source||{},null,2),{textarea:!0,rows:4})}
      <p class="bsx-note">现实时钟 created_at ${o(pe(e.created_at_ms))} · updated_at ${o(pe(e.updated_at_ms))}。有效期留空表示永久有效；归档记录保留审计但不再召回。</p>
      ${r.length?`<div class="bsx-note"><b>最近审计</b>${r.map(n=>`<div>${o(n.action)} · ${o(n.actor||"system")} · ${o(pe(n.at_ms))}${n.note?` · ${o(n.note)}`:""}</div>`).join("")}</div>`:""}
    </form>`}async function A(e){e.innerHTML='<div class="bsx-loading">读取记忆库…</div>';let t=await $("api/memory/overview?all=true");if(u.scopes=t.scopes||[],!u.scope&&u.scopes.length&&(u.scope=u.scopes[0].scope),!u.scope){u.records=[],N(e);return}let a=await $(`api/memory?${Oe(u.scope)}`);u.records=a.records||[],N(e)}function ct(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,i=a.closest("[data-mem-scope]");if(i&&e.contains(i)){try{u.scope=JSON.parse(i.dataset.memScope||"{}"),u.record=null,u.isNew=!1,u.graph=null,u.showGraph=!1,await A(e)}catch(d){l(g(d),!0)}return}let r=a.closest("[data-mem-record]");if(r&&e.contains(r)){u.record=u.records.find(d=>d.id===r.dataset.memRecord)||null,u.isNew=!1,N(e);return}let n=a.closest("[data-mem-graph-record]");if(n&&e.contains(n)){u.record=u.records.find(d=>d.id===n.dataset.memGraphRecord)||null,u.isNew=!1,u.record&&N(e);return}let s=a.closest("[data-act]")?.dataset.act;if(s==="mem-graph"){if(u.showGraph){u.showGraph=!1,N(e);return}if(!u.scope)return;try{u.graph=await $(`api/memory/graph?${Oe(u.scope)}`),u.showGraph=!0,N(e)}catch(d){l(`读取记忆图谱失败：${g(d)}`,!0)}}if(s==="mem-new"&&(u.record={id:"",scope:u.scope||void 0,kind:"fact",text:"",importance:50,confidence:.8,visibility:"shared",visible_to:[],tags:[]},u.isNew=!0,N(e)),s==="mem-archive"&&u.record?.id){let d=u.record.status!=="archived";try{let c=await S("api/memory/archive",{scope:u.scope,id:u.record.id,archived:d,reason:d?"后台手动归档":"后台手动恢复"});u.record=c.record||c,await A(e),l(d?"记忆已归档，不再参与召回":"记忆已恢复")}catch(c){l(g(c),!0)}}if(s==="mem-purge"&&u.record?.id){if(!confirm("隐私删除会物理移除这条记忆，并清掉同作用域覆盖链里的 id，不能撤销。继续？"))return;try{await S("api/memory/purge",{scope:u.scope,id:u.record.id,reason:"后台隐私删除"}),u.record=null,await A(e),l("记忆已隐私删除")}catch(d){l(g(d),!0)}}}),e.addEventListener("change",async t=>{let a=t.target;a.matches("[data-mem-status]")&&(u.status=String(a.value||""),u.record=null,u.graph=null,u.showGraph=!1,await A(e))}),e.addEventListener("submit",async t=>{let a=t.target;if(a.dataset.form!=="memory")return;t.preventDefault();let i=new FormData(a),r;try{let x=JSON.parse(String(i.get("source")||"{}"));if(!x||typeof x!="object"||Array.isArray(x)){l("来源 source 必须是 JSON 对象",!0);return}r=x}catch(x){l(`来源 source 不是合法 JSON：${g(x)}`,!0);return}let n=Number(i.get("confidence")??.8),s=Number(i.get("importance")??50),d=Me(i.get("valid_from_ms")),c=Me(i.get("valid_to_ms"));if(d!==null&&c!==null&&c<=d){l("生效结束必须晚于生效开始",!0);return}let k={...u.record,id:u.record?.id||"",scope:u.scope||void 0,kind:String(i.get("kind")||"fact"),status:String(i.get("status")||"active"),subject:String(i.get("subject")||"").trim()||null,text:String(i.get("text")||"").trim(),importance:Math.max(0,Math.min(100,Number.isFinite(s)?s:50)),confidence:Math.max(0,Math.min(1,Number.isFinite(n)?n:.8)),visibility:String(i.get("visibility")||"shared"),visible_to:String(i.get("visible_to")||"").split(",").map(x=>x.trim()).filter(Boolean),tags:String(i.get("tags")||"").split(",").map(x=>x.trim()).filter(Boolean),supersedes:String(i.get("supersedes")||"").split(",").map(x=>x.trim()).filter(Boolean),in_world_time:String(i.get("in_world_time")||"").trim()||null,valid_from_ms:d,valid_to_ms:c,source:r};try{let x=k.id?await j(`api/memory/${encodeURIComponent(k.id)}`,k):await S("api/memory",k);u.record=x.record||x,u.isNew=!1,await A(e),l("记忆已保存")}catch(x){l(g(x),!0)}}))}var f={list:[],name:"",preset:null};function ze(e){let t=f.list||[],a=t.length?t.map(r=>`
      <button class="bsx-row ${r.name===f.name?"active":""}" type="button" data-preset="${o(r.name)}">
        <span class="bsx-avatar">${o(I(r.name))}</span>
        <span class="bsx-row-text"><b>${o(r.name)}</b><small>${o(String(r.max_context??""))} ctx · ${o(String(r.max_tokens??""))} tokens</small></span>
      </button>`).join(""):H("还没有预设"),i=f.preset?`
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
      <textarea class="bsx-json" id="bsx-preset-json" name="preset-json" aria-label="预设 JSON" data-role="preset-json" spellcheck="false">${o(JSON.stringify(f.preset,null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>预设</h3><span class="sub">选择左侧预设，或新建一份</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="preset-new">新建预设</button></div></div>';e.innerHTML=O({kicker:"Tone",title:"预设",count:`${t.length} 份`,rows:a,detail:i})}async function W(e){e.innerHTML='<div class="bsx-loading">读取预设…</div>',f.list=await $("api/presets"),f.name&&!f.list.some(t=>t.name===f.name)&&(f.preset=null),!f.preset&&f.list.length&&(f.name=f.list[0].name,f.preset=await $(`api/presets/${encodeURIComponent(f.name)}`)),ze(e)}function dt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,i=a.closest("[data-preset]");if(i&&e.contains(i)){try{f.name=i.dataset.preset||"",f.preset=await $(`api/presets/${encodeURIComponent(f.name)}`),ze(e)}catch(n){l(g(n),!0)}return}let r=a.closest("[data-act]")?.dataset.act;if(r==="preset-import")try{let n=await we();if(!n)return;let s=await ye(n),d=String(s?.name||n.name.replace(/\.json$/i,"")||"导入预设").trim();if(f.list?.some(k=>k.name===d)&&!confirm(`预设「${d}」已存在，覆盖？`))return;let c=await S("api/presets/import",{name:d,data:s});f.name=c.name||d,f.preset=await $(`api/presets/${encodeURIComponent(f.name)}`),await W(e),l(`预设「${f.name}」已导入`)}catch(n){l(`导入预设失败：${g(n)}`,!0)}if(r==="preset-export"&&f.name)try{await G(`api/presets/${encodeURIComponent(f.name)}/export`,ve(f.name,"preset"))}catch(n){l(`导出预设失败：${g(n)}`,!0)}if(r==="preset-new"){let n=prompt("预设名称");if(!n||!n.trim())return;try{let s=await S("api/presets",{name:n.trim(),preset:{}});f.name=s.name||n.trim(),f.preset=await $(`api/presets/${encodeURIComponent(f.name)}`),await W(e),l("预设已创建")}catch(s){l(g(s),!0)}}if(r==="preset-save"&&f.name)try{let n=X(e,'[data-role="preset-json"]')||"{}",s=JSON.parse(n);if(!s||typeof s!="object"||Array.isArray(s))throw new Error("预设必须是对象");f.preset=await j(`api/presets/${encodeURIComponent(f.name)}`,s),await W(e),l("预设已保存")}catch(n){l(g(n),!0)}if(r==="preset-delete"&&f.name){if(!confirm(`删除预设「${f.name}」？`))return;try{await V("DELETE",`api/presets/${encodeURIComponent(f.name)}`),f.name="",f.preset=null,await W(e),l("预设已删除")}catch(n){l(g(n),!0)}}}))}var h={list:[],id:"",group:null};function Pe(e){let t=h.list||[],a=t.length?t.map(r=>`
      <button class="bsx-row ${r.id===h.id?"active":""}" type="button" data-group="${o(r.id)}">
        <span class="bsx-avatar">${o(I(r.name))}</span>
        <span class="bsx-row-text"><b>${o(r.name||r.id)}</b><small>${o(String((r.members||[]).length))} 位成员 · ${o(r.world_id||"无世界")}</small></span>
      </button>`).join(""):H("还没有群像"),i=h.group?`
      <div class="bsx-detail-head">
        <div><h3>${o(h.group.name||h.id)}</h3><span class="sub">群像 · ${o(h.id)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="group-import">导入群像</button>
          <button class="bsx-btn" type="button" data-act="group-export">导出群像</button>
          <button class="bsx-btn danger" type="button" data-act="group-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="group-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">至少保留一位成员；成员是角色卡 id。群会话和聊天记录在舞台里管理。</p>
      <textarea class="bsx-json" id="bsx-group-json" name="group-json" aria-label="群像 JSON" data-role="group-json" spellcheck="false">${o(JSON.stringify(h.group,null,2))}</textarea>`:'<div class="bsx-detail-head"><div><h3>群像</h3><span class="sub">选择左侧群像查看配置</span></div></div>';e.innerHTML=O({kicker:"Cast",title:"群像",count:`${t.length} 组`,rows:a,detail:i})}async function ae(e){e.innerHTML='<div class="bsx-loading">读取群像…</div>',h.list=await $("api/groups"),h.id&&!h.list.some(t=>t.id===h.id)&&(h.group=null),!h.group&&h.list.length&&(h.id=h.list[0].id,h.group=await $(`api/groups/${encodeURIComponent(h.id)}`)),Pe(e)}function lt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,i=a.closest("[data-group]");if(i&&e.contains(i)){try{h.id=i.dataset.group||"",h.group=await $(`api/groups/${encodeURIComponent(h.id)}`),Pe(e)}catch(n){l(g(n),!0)}return}let r=a.closest("[data-act]")?.dataset.act;if(r==="group-import")try{let n=await we();if(!n)return;let s=await ye(n),d=await S("api/groups/import",s);h.id=d.id||"",h.group=d,await ae(e),l(`群像「${d.name||d.id}」已导入`)}catch(n){l(`导入群像失败：${g(n)}`,!0)}if(r==="group-export"&&h.id)try{await G(`api/groups/${encodeURIComponent(h.id)}/export`,ve(h.group?.name||h.id,"group"))}catch(n){l(`导出群像失败：${g(n)}`,!0)}if(r==="group-save"&&h.id)try{let n=X(e,'[data-role="group-json"]')||"{}",s=JSON.parse(n);if(!s||typeof s!="object"||Array.isArray(s))throw new Error("群像必须是对象");if(!Array.isArray(s.members)||!s.members?.length)throw new Error("群像至少需要一个成员");h.group=await j(`api/groups/${encodeURIComponent(h.id)}`,s),await ae(e),l("群像已保存")}catch(n){l(g(n),!0)}if(r==="group-delete"&&h.id){if(!confirm(`删除群像「${h.group?.name||h.id}」？群会话会一起删除。`))return;try{await V("DELETE",`api/groups/${encodeURIComponent(h.id)}`),h.id="",h.group=null,await ae(e),l("群像已删除")}catch(n){l(g(n),!0)}}}))}var C={quickReplies:[],regexRules:[]};function Ae(e){e.innerHTML=`
    <div class="bsx-two">
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>快捷回复</h3><span class="sub">${C.quickReplies.length} 条 · 填字或执行命令</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="quick-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / label / message / command / automation_id。command 为空时把 message 填进输入框；非空时按行执行：send / insert / regenerate / continue / swipe / toast / delay。automation_id 匹配世界书条目的 automationId 时，条目激活后自动执行。</p>
        <textarea class="bsx-json" id="bsx-quick-json" name="quick-json" aria-label="快捷回复 JSON" style="min-height:260px" data-role="quick-json" spellcheck="false">${o(JSON.stringify(C.quickReplies,null,2))}</textarea>
      </section>
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>正则规则</h3><span class="sub">${C.regexRules.length} 条 · 生成前后替换</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="regex-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / name / pattern / replacement / enabled / target。</p>
        <textarea class="bsx-json" id="bsx-regex-json" name="regex-json" aria-label="正则规则 JSON" style="min-height:260px" data-role="regex-json" spellcheck="false">${o(JSON.stringify(C.regexRules,null,2))}</textarea>
      </section>
    </div>`}async function pt(e){e.innerHTML='<div class="bsx-loading">读取快捷回复与正则…</div>';let[t,a]=await Promise.all([$("api/quick-replies"),$("api/regex-rules")]);C.quickReplies=t||[],C.regexRules=a||[],Ae(e)}function ut(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target.closest("[data-act]")?.dataset.act;if(a!=="quick-save"&&a!=="regex-save")return;let i=a==="quick-save";try{let r=X(e,`[data-role="${i?"quick":"regex"}-json"]`)||"[]",n=JSON.parse(r);if(!Array.isArray(n))throw new Error("必须是数组");await j(i?"api/quick-replies":"api/regex-rules",n),i?C.quickReplies=n:C.regexRules=n,Ae(e),l("已保存")}catch(r){l(g(r),!0)}}))}var fe={data:null};function mt(e){let t=fe.data?.extensions||[],a=fe.data?.summary||{},i=t.length?t.map(r=>`
      <article class="bsx-ext ${r.enabled?"":"off"}">
        <header>
          <div><b>${o(r.label||r.id)}</b><br><code>${o(r.id)}</code> <span class="bsx-tag">${r.builtin?"内置":"外部"}</span></div>
          <button class="bsx-btn ${r.enabled?"":"primary"}" type="button" data-ext="${o(r.id)}" data-enabled="${r.enabled?"1":"0"}">${r.enabled?"停用":"启用"}</button>
        </header>
        <p>${o(r.description||"")}</p>
        <div class="meta">${(r.endpoints||[]).map(n=>`<span class="bsx-tag">${o(n)}</span>`).join("")}</div>
      </article>`).join(""):H("没有已注册扩展");e.innerHTML=`
    <div class="bsx-detail-head">
      <div><h3>扩展</h3><span class="sub">${o(String(a.enabled??""))} 启用 / ${o(String(a.total??t.length))} 总计 · 改动即时生效</span></div>
      <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="ext-reload">重新扫描 data/extensions</button></div>
    </div>
    <div class="bsx-ext-grid">${i}</div>`}async function he(e){e.innerHTML='<div class="bsx-loading">读取扩展…</div>',fe.data=await $("api/extensions"),mt(e)}function bt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target;if(a.closest("[data-act]")?.dataset.act==="ext-reload"){try{await S("api/extensions/reload",{}),await he(e),l("扩展清单已重新扫描")}catch(s){l(g(s),!0)}return}let r=a.closest("[data-ext]");if(!r||!e.contains(r))return;let n=r.dataset.enabled==="1";try{await S(`api/extensions/${encodeURIComponent(r.dataset.ext||"")}`,{enabled:!n}),await he(e),l(n?"扩展已停用":"扩展已启用")}catch(s){l(g(s),!0)}}))}var b={chats:[],selected:null,data:null,error:""};function ie(e){return`${e.kind}:${e.group_id||e.character_id||e.owner||""}:${e.chat_id||e.chat}`}function Te(e){return e?{kind:e.kind||"",owner:e.group_id||e.character_id||e.owner||"",chat:e.chat_id||e.chat||"",title:e.title||e.chat_id||e.chat||""}:null}function se(e,t=""){return e?e.kind==="group"?`api/groups/${encodeURIComponent(e.owner)}/chats/${encodeURIComponent(e.chat)}/state${t}`:`api/chats/${encodeURIComponent(e.owner)}/${encodeURIComponent(e.chat)}/state${t}`:""}function gt(){return b.chats.length?b.chats.map(e=>{let t=e.group_id||e.character_id||"";return`
      <button class="bsx-row ${b.selected&&ie(e)===ie(b.selected)?"active":""}" type="button"
        data-scene-kind="${o(e.kind)}" data-scene-owner="${o(t)}" data-scene-chat="${o(e.chat_id)}"
        data-scene-title="${o(e.title||e.chat_id)}">
        <span class="bsx-avatar">${o(I(e.owner_name||t))}</span>
        <span class="bsx-row-text"><b>${o(e.title||e.chat_id)}</b><small>${o(e.owner_name||t)} · ${o(e.chat_id)}</small></span>
      </button>`}).join(""):H("还没有可编辑的会话，先在舞台里聊一句")}function z(e,t,a,i,{type:r="text",textarea:n=!1}={}){let s=`belief-${t}-${Math.random().toString(36).slice(2,8)}`,d=n?`<textarea id="${s}" data-belief-key="${o(t)}" rows="2">${o(i||"")}</textarea>`:`<input id="${s}" data-belief-key="${o(t)}" type="${o(r)}" value="${o(i??"")}" autocomplete="off" />`;return`<div class="bsx-field"><label for="${s}">${o(a)}</label>${d}</div>`}function Je(e={}){return`
    <article class="bsx-card" data-belief>
      <header><b>角色认知</b><button class="bsx-btn danger" type="button" data-act="belief-del">移除</button></header>
      <div class="bsx-grid">
        ${z(e,"actor_id","持有者 id",e.actor_id)}
        ${z(e,"target_id","认知对象 id",e.target_id)}
        ${z(e,"attitude","态度",e.attitude,{textarea:!0})}
        ${z(e,"trust","信任 -100…100",e.trust??0,{type:"number"})}
      </div>
      ${z(e,"knows","认为对方知道（逗号分隔）",(e.knows||[]).join("，"))}
      ${z(e,"notes","备注",e.notes,{textarea:!0})}
    </article>`}function xt(e){let t=Array.isArray(e.causal)?e.causal:[],a=Array.isArray(e.offscreen)?e.offscreen:[],i=Array.isArray(e.plans)?e.plans:[],r=c=>c.kind==="reaction"?`${c.from||"?"} → ${c.to||"?"}`:c.source==="director"||c.kind==="director"?"导演调度":"玩家 → 在场",n=t.length?t.slice().reverse().map(c=>`<li><b>第 ${o(c.turn)} 拍</b> <span class="sub">${o(r(c))}</span> · 因：${o(c.cause||"—")} → 果：${o(c.effect||"未落地")} <span class="sub">${c.status==="open"?"待续":"已闭合"}</span></li>`).join(""):'<li class="bsx-note">还没有因果记录；下一拍生成后自动积累。</li>',s=a.length?a.slice().reverse().map(c=>`<li><b>${o(c.name||"?")}</b> · ${o(c.action||"—")}${c.intent?` → 打算：${o(c.intent)}`:""}</li>`).join(""):'<li class="bsx-note">导演还没有写角色暗线；打开导演后，没开口的角色也会推进自己的事。</li>',d=i.length?i.map(c=>`<li><b>${o(c.name||"?")}</b> · 目标：${o(c.goal||"—")} · 这一步：${o(c.current_step||"—")}${c.blocker?` · 卡点：${o(c.blocker)}`:""} <span class="sub">${o(c.status||"active")} · 第 ${o(c.updated_turn)} 拍</span></li>`).join(""):'<li class="bsx-note">还没有角色计划；导演写出暗线后会自动沉淀。</li>';return`<div class="bsx-card" style="margin-bottom:10px">
    <header><b>因果链 · 暗线 · 计划</b><span class="sub">只读 · 存在聊天 header</span></header>
    <div class="bsx-grid">
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">最近因果</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${n}</ul></div>
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">角色暗线</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${s}</ul></div>
      <div style="grid-column:1/-1"><div class="bsx-detail-head"><h3 style="font-size:14px">角色当前计划</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${d}</ul></div>
    </div>
  </div>`}function ft(){if(!b.selected)return H("从左侧选择一个会话");if(b.error)return`<div class="bsx-error">${o(b.error)}</div>`;if(!b.data)return'<div class="bsx-loading">读取本场状态…</div>';let e=b.data.scene||{},t=Number.isFinite(Number(e.day))&&e.day!==null&&e.day!==""?e.day:"",a=b.data.beliefs||[];return`
    <div class="bsx-detail-head">
      <div><h3>${o(b.selected.title||b.selected.chat)}</h3><span class="sub">${o(b.selected.kind==="group"?"群聊":"单聊")} · ${o(b.selected.owner)} / ${o(b.selected.chat)} · 只在生成本场时注入</span></div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="scene-refresh">重新读取</button>
        <button class="bsx-btn" type="button" data-act="scene-extract">从最近对话推断</button>
        <button class="bsx-btn primary" type="button" data-act="scene-save">保存本场状态</button>
      </div>
    </div>
    <div class="bsx-note">场景状态和角色认知存在聊天 header 里，会跟着分支、导出和恢复一起走。角色认知只注入对应角色自己的提示词。</div>
    ${xt(b.data)}
    <div class="bsx-card" style="margin-bottom:10px">
      <header><b>场景图</b><button class="bsx-btn" type="button" data-act="scene-image">${e.image_url?"重新生成":"按本场状态生成"}</button></header>
      ${e.image_url?`<img src="${o(D(e.image_url))}" alt="本场场景图" style="width:100%;border-radius:8px;display:block" />`:'<p class="bsx-note" style="margin:0">还没有场景图。生成时会读取故事日、时段、地点、在场、最近事件和补充，不需要再写提示词。</p>'}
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
      <div class="bsx-cards" data-beliefs>${a.length?a.map(Je).join(""):'<div class="bsx-empty">还没有角色认知</div>'}</div>
    </form>`}function K(e){e.innerHTML=O({kicker:"World · Scene",title:"场景状态",count:`${b.chats.length} 个会话`,rows:gt(),detail:ft()})}async function ht(e){e.innerHTML='<div class="bsx-loading">读取会话…</div>';let t=await $("api/chats/recent?limit=100");b.chats=(Array.isArray(t)?t:[]).filter(a=>a.kind==="character"||a.kind==="group"),b.selected&&(b.selected=Te(b.chats.find(a=>ie(a)===ie(b.selected)))),!b.selected&&b.chats.length&&(b.selected=Te(b.chats[0])),b.data=null,b.error="",K(e),b.selected&&await ne(e,b.selected)}async function ne(e,t){b.error="",b.data=null,K(e);try{b.data=await $(se(t))}catch(a){b.error=g(a)}K(e)}function P(e,t){let a=e.querySelector(`[name="${t}"]`);return a instanceof HTMLInputElement||a instanceof HTMLTextAreaElement||a instanceof HTMLSelectElement?a.value.trim():""}function Re(e){return String(e||"").split(/[,，、\n]+/).map(t=>t.trim()).filter(Boolean)}function wt(e){return String(e||"").split(/\n+/).map(t=>t.trim()).filter(Boolean)}async function Le(e){let t=e.querySelector("[data-scene-form]");if(!t||!b.selected)return!1;let a=P(t,"scene-day"),i=a===""?null:Number(a);if(i!==null&&!Number.isFinite(i))return l("故事日必须是数字",!0),!1;let r=[...t.querySelectorAll("[data-belief]")].map(s=>{let d=k=>{let x=s.querySelector(`[data-belief-key="${k}"]`);return x instanceof HTMLInputElement||x instanceof HTMLTextAreaElement?x.value:""},c=Number(d("trust"));return{actor_id:String(d("actor_id")).trim(),target_id:String(d("target_id")).trim(),attitude:String(d("attitude")).trim(),trust:Number.isFinite(c)?c:0,knows:Re(d("knows")),notes:String(d("notes")).trim()}}).filter(s=>s.actor_id&&s.target_id),n={scene:{day:i,time_of_day:P(t,"scene-time"),location:P(t,"scene-location"),present:Re(P(t,"scene-present")),recent_events:wt(P(t,"scene-events")),notes:P(t,"scene-notes"),image_url:b.data?.scene?.image_url??null},beliefs:r};try{return b.data=await V("PUT",se(b.selected),n),b.error="",K(e),l("本场状态已保存"),!0}catch(s){return l(g(s),!0),!1}}function yt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("click",async t=>{let a=t.target,i=a.closest("[data-scene-kind]");if(i){let n=i.dataset.sceneKind||"",s=i.dataset.sceneOwner||"",d=i.dataset.sceneChat||"",c=i.dataset.sceneTitle||d;b.selected={kind:n,owner:s,chat:d,title:c},await ne(e,b.selected);return}let r=a.closest("[data-act]")?.dataset.act;if(r==="scene-refresh"){b.selected&&await ne(e,b.selected);return}if(r==="belief-add"){let n=e.querySelector("[data-beliefs]");if(!n)return;n.querySelector(".bsx-empty")&&(n.innerHTML=""),n.insertAdjacentHTML("beforeend",Je());return}if(r==="belief-del"){a.closest("[data-belief]")?.remove();return}if(r==="scene-extract"){if(!b.selected)return;let n=a.closest("[data-act]");n&&(n.disabled=!0);try{b.data=await V("POST",se(b.selected,"/extract"),{limit:20}),b.error="",K(e),l("已推断，确认后点保存")}catch(s){l(g(s),!0)}finally{n?.isConnected&&(n.disabled=!1)}return}if(r==="scene-image"){if(!b.selected)return;let n=a.closest("[data-act]");n&&(n.disabled=!0);try{if(!await Le(e))return;l("正在按本场状态生成场景图…");let s=await V("POST",se(b.selected,"/image"),{});l(s.url?"场景图已生成并写回本场状态":"场景图已生成"),await ne(e,b.selected)}catch(s){l(`生成场景图失败：${g(s)}`,!0)}finally{n?.isConnected&&(n.disabled=!1)}return}r==="scene-save"&&await Le(e)}))}var qe=[["neutral","平静"],["smile","微笑"],["laugh","大笑"],["shy","害羞"],["sad","难过"],["angry","生气"],["surprised","惊讶"],["thinking","思考"],["sleepy","困倦"],["smug","得意"]],re={hair:"#f2a7c3",eye:"#6ec8ff",skin:"#ffe6d8",outfit:"#3a3f5c",accent:"#ff7aa2"},p={sets:[],cards:[],selectedId:"",imageReady:!1,imageModel:"",busy:!1,error:"",notice:""};function Q(e,t=""){return`api/characters/${encodeURIComponent(e)}/expressions${t}`}function J(){return p.sets.find(e=>e.character_id===p.selectedId)||null}function vt(){return p.cards.find(e=>e.id===p.selectedId)||null}function Ue(e){return(e?.items||[]).filter(t=>t.url).length}function He(e,t){return/^#[0-9a-fA-F]{6}$/.test(String(e||""))?String(e):t}function $t(){return p.cards.length?p.cards.map(e=>{let t=p.sets.find(i=>i.character_id===e.id),a=Ue(t);return`
      <button class="bsx-row ${e.id===p.selectedId?"active":""}" type="button" data-expression-id="${o(e.id)}">
        <span class="bsx-avatar">${o((e.name||"角").slice(0,1))}</span>
        <span class="bsx-row-text"><b>${o(e.name||e.id)}</b><small>${a}/10 张表情</small></span>
      </button>`}).join(""):'<div class="bsx-empty">还没有角色，先去角色库建一个。</div>'}function kt(e){let t={...re,...e?.palette||{}},a=(i,r)=>`
    <label class="expr-color">
      <span>${r}</span>
      <input type="color" data-palette="${i}" value="${He(t[i],re[i])}">
      <code>${o(He(t[i],re[i]))}</code>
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
          ${["bob","long","twin"].map(i=>`<option value="${i}" ${e?.hair_style===i?"selected":""}>${i==="bob"?"短发":i==="long"?"长发":"双马尾"}</option>`).join("")}
        </select>
        <code>SVG 同款</code>
      </label>
    </div>`}function St(e,t){let a=e.emotion,i=e.label||qe.find(([n])=>n===a)?.[1]||a,r=e.url?D(e.url):"";return`
    <article class="expr-card ${p.busy?"busy":""}" data-emotion="${a}">
      <div class="expr-thumb">
        ${r?`<img src="${o(r)}" alt="${o(i)}">`:"<span>未生成</span>"}
        <em>${o(i)}</em>
      </div>
      <div class="expr-meta"><b>${o(i)}</b><small>${o(a)}${e.source?` · ${o(e.source)}`:""}</small></div>
      <div class="expr-actions">
        <button type="button" data-act="expr-one-svg" ${p.busy?"disabled":""}>SVG</button>
        <button type="button" data-act="expr-one-image" ${p.busy||!p.imageReady?"disabled":""}>模型</button>
        <button type="button" data-act="expr-upload" ${p.busy?"disabled":""}>上传</button>
        ${r?`<button type="button" data-act="expr-clear" ${p.busy?"disabled":""}>清空</button>`:""}
      </div>
      <input type="file" data-expr-file accept="image/png,image/jpeg,image/webp" hidden>
    </article>`}function Et(){let e=vt(),t=J();if(!e)return'<div class="bsx-empty">左侧选一个角色，开始做表情差分。</div>';let a=new Map((t?.items||[]).map(n=>[n.emotion||"",n])),i=qe.map(([n,s])=>{let d=a.get(n);return d?{...d,emotion:n,label:String(d.label||s)}:{emotion:n,label:s,url:null}}),r=Ue(t);return`
    <div class="bsx-detail-head">
      <div>
        <h3>${o(e.name||e.id)}</h3>
        <span class="sub">${r}/10 张 · ${p.imageReady?`生图服务 ${o(p.imageModel||"已配置")}`:"未配置图像服务，当前只用代码 SVG"}</span>
      </div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="expr-save" ${p.busy?"disabled":""}>保存配色</button>
        <button class="bsx-btn primary" type="button" data-act="expr-missing" ${p.busy?"disabled":""}>补齐 SVG</button>
        <button class="bsx-btn" type="button" data-act="expr-redraw" ${p.busy?"disabled":""}>重绘 SVG</button>
        <button class="bsx-btn" type="button" data-act="expr-image" ${p.busy||!p.imageReady?"disabled":""}>模型补缺</button>
      </div>
    </div>
    ${p.error?`<div class="bsx-error" style="margin-bottom:10px">${o(p.error)}</div>`:""}
    ${p.busy?'<div class="expr-busy">正在生成，十张图会逐张落盘，不要关页面。</div>':""}
    <div class="bsx-note">
      默认走自建 SVG 工作流：不依赖模型、十张图同一套发型与配色，适合先把角色立住。
      配了 OpenAI 兼容生图端点后，可逐张“模型”重绘；重绘结果会替换该情绪，失败不会清掉旧图。
    </div>
    <form data-expr-palette autocomplete="off">${kt(t)}</form>
    <div class="expr-grid">${i.map(n=>St(n,e)).join("")}</div>`}function R(e){e.innerHTML=O({kicker:"People · Expressions",title:"表情差分",count:`${p.cards.length} 个角色`,rows:$t(),detail:Et()})}async function _t(e){e.innerHTML='<div class="bsx-loading">读取表情集…</div>',p.error="",p.notice="";try{let[t,a,i]=await Promise.all([$("api/expressions"),$("api/characters"),$("api/settings").catch(()=>null)]);p.sets=Array.isArray(t)?t:[],p.cards=Array.isArray(a)?a:[],p.imageReady=!!i?.services?.image,p.imageModel=i?.services?.image_model||"",p.cards.some(r=>r.id===p.selectedId)||(p.selectedId=p.cards[0]?.id||"")}catch(t){p.error=g(t),e.innerHTML=Ce(t);return}R(e)}function De(e){let t=J(),a={};return e.querySelectorAll("[data-palette]").forEach(i=>{let r=i.dataset.palette;r&&(a[r]=i.value)}),{palette:{...re,...t?.palette||{},...a},hair_style:X(e,"[data-hair-style]")||t?.hair_style||"bob"}}function oe(e){if(!e?.character_id)return;let t=p.sets.findIndex(a=>a.character_id===e.character_id);t>=0?p.sets[t]=e:p.sets.push(e)}function ce(){window.dispatchEvent(new CustomEvent("dimworld:expressions-changed"))}async function Vt(e){let t=J();if(!t||p.busy)return;let a=t.character_id;if(!a)return;let i=De(e);p.busy=!0,R(e);try{let r=await $(Q(a)),n=await V("PUT",Q(a),{palette:i.palette,hair_style:i.hair_style,items:r.items||[]});oe(n),p.notice="配色已保存",p.error="",ce(),l("配色已保存")}catch(r){p.error=g(r),l(p.error,!0)}finally{p.busy=!1,e.isConnected&&R(e)}}async function B(e,t,a){let i=J();if(!i||p.busy)return;let r=i.character_id;if(!r)return;let n=De(e);p.busy=!0,p.error="",R(e);try{let s=await V("POST",Q(r,"/generate"),{...t,...n});oe(s),p.notice=a,ce(),l(a)}catch(s){p.error=g(s),l(p.error,!0)}finally{p.busy=!1,e.isConnected&&R(e)}}async function Mt(e,t){let a=J();if(!a||p.busy||!t)return;let i=a.character_id;if(i){p.busy=!0,p.error="",R(e);try{let r=await V("DELETE",Q(i,`/${encodeURIComponent(t)}`));oe(r),p.notice="已清空",ce(),l("已清空该表情")}catch(r){p.error=g(r),l(p.error,!0)}finally{p.busy=!1,e.isConnected&&R(e)}}}async function Tt(e,t,a){let i=J();if(!i||!t||p.busy)return;let r=i.character_id;if(r){if(a.size>8*1024*1024){l("图片不能超过 8 MB",!0);return}if(!["image/png","image/jpeg","image/webp"].includes(a.type)){l("只支持 PNG / JPEG / WebP，SVG 请用代码生成",!0);return}p.busy=!0,p.error="",R(e);try{let n=await fetch(M(Q(r,`/${encodeURIComponent(t)}/upload`)),T({method:"POST",headers:{"content-type":a.type},body:a}));if(!n.ok){let s=`${n.status} ${n.statusText}`;try{s=(await n.json()).error||s}catch{}throw new Error(s)}oe(await n.json()),p.notice="上传完成",ce(),l("上传完成")}catch(n){p.error=g(n),l(p.error,!0)}finally{p.busy=!1,e.isConnected&&R(e)}}}function Rt(e){e.dataset.bound||(e.dataset.bound="1",e.addEventListener("submit",t=>t.preventDefault()),e.addEventListener("click",async t=>{let a=t.target,i=a.closest("[data-expression-id]");if(i){if(p.busy){l("正在生成，稍等再切角色",!0);return}p.selectedId=i.dataset.expressionId||"",p.error="",p.notice="",R(e);return}let n=a.closest("[data-act]")?.dataset.act;if(!n)return;if(n==="expr-save"){await Vt(e);return}if(n==="expr-missing"){await B(e,{engine:"svg",overwrite:!1},"已补齐缺失的 SVG 表情");return}if(n==="expr-redraw"){await B(e,{engine:"svg",overwrite:!0},"十张 SVG 已重绘");return}if(n==="expr-image"){await B(e,{engine:"image",overwrite:!1},"模型已补齐缺失表情");return}let s=a.closest("[data-emotion]"),d=s?.dataset.emotion;if(n==="expr-one-svg"){await B(e,{engine:"svg",overwrite:!0,emotions:[d]},"该表情已用 SVG 重绘");return}if(n==="expr-one-image"){await B(e,{engine:"image",overwrite:!0,emotions:[d]},"该表情已用模型重绘");return}if(n==="expr-upload"){s?.querySelector("[data-expr-file]")?.click();return}n==="expr-clear"&&await Mt(e,d)}),e.addEventListener("change",async t=>{let a=t.target.closest("[data-expr-file]");if(!a)return;let i=a.closest("[data-emotion]"),r=a.files?.[0];a.value="",r&&i&&await Tt(e,i.dataset.emotion,r)}))}var Lt=e=>({characters:e.querySelector("#panel-characters"),expressions:e.querySelector("#panel-expressions"),worlds:e.querySelector("#panel-worlds"),memory:e.querySelector("#panel-memory"),scene:e.querySelector("#panel-scene"),presets:e.querySelector("#panel-presets"),groups:e.querySelector("#panel-groups"),actions:e.querySelector("#panel-actions"),extensions:e.querySelector("#panel-extensions")}),je={characters:xe,expressions:_t,worlds:F,memory:A,scene:ht,presets:W,groups:ae,actions:pt,extensions:he},Ht={characters:tt,expressions:Rt,worlds:nt,memory:ct,scene:yt,presets:dt,groups:lt,actions:ut,extensions:bt};function Wt(e,{tab:t="characters",onTabChange:a}={}){if(!e)throw new Error("mountBackstage: root is required");Xe();let i=Lt(e);for(let[s,d]of Object.entries(i)){if(!d)throw new Error(`mountBackstage: missing panel-${s}`);Ht[s](d)}let r={tab:i[t]?t:"characters"};function n(s){let d=i[s]?s:"characters";r.tab=d;let c=i[d];if(!c)return d;e.querySelectorAll("[data-tab]").forEach(_=>{_.classList.toggle("active",_.dataset.tab===d)}),Object.entries(i).forEach(([_,Y])=>{Y&&(Y.hidden=_!==d)});let k=e.querySelector(`[data-tab="${d}"] span`)?.textContent?.trim()||e.querySelector(`[data-tab="${d}"]`)?.textContent?.trim()||"",x=e.querySelector("#crumb");return x&&(x.textContent=k),a?.(d),Promise.resolve(je[d](c)).catch(_=>{c.innerHTML=Ce(_),l(g(_),!0)}),d}return e.querySelectorAll("[data-tab]").forEach(s=>{s.addEventListener("click",()=>n(s.dataset.tab||""))}),$("api/server").then(s=>{let d=e.querySelector("#serverModel"),c=e.querySelector("#serverData");d&&(d.textContent=s.model||"—"),c&&(c.textContent=s.data_dir||"—")}).catch(s=>console.warn("后台 server 信息读取失败",s)),$("api/settings").then(s=>{let d=e.querySelector("#providerName"),c=e.querySelector("#tokenizerName");d&&(d.textContent=le(s.provider,s.api_base)),c&&(c.textContent=s.services?.embedding_model||"hash")}).catch(s=>console.warn("后台 settings 信息读取失败",s)),n(r.tab),{setTab:n,getTab:()=>r.tab,reload:()=>{let s=i[r.tab];return s?je[r.tab](s):Promise.resolve()}}}export{Wt as mountBackstage};
