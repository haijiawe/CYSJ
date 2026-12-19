// 后台共享小工具：面板样式、请求、表单字段、JSON 读写、图片转 PNG。
import { apiUrl, escapeHtml, withToken } from "./core.ts";
import { assetUrl, downloadFile, errorMessage, firstChar } from "../shared.ts";

export { firstChar };

const esc = escapeHtml;

export const CSS = `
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

`;

export function ensureStyles() {
  if (document.getElementById("backstageRuntimeStyle")) return;
  const style = document.createElement("style");
  style.id = "backstageRuntimeStyle";
  style.textContent = CSS;
  document.head.append(style);
}

export async function send(method: string, path: string, body?: unknown) {
  const headers: Record<string, string> = {};
  const options: RequestInit = { method, headers };
  if (body !== undefined) {
    headers["content-type"] = "application/json";
    options.body = JSON.stringify(body);
  }
  const res = await fetch(apiUrl(path), withToken(options));
  if (!res.ok) {
    let message = `${res.status} ${res.statusText}`;
    try {
      const data = (await res.json()) as { error?: string };
      message = data.error || message;
    } catch {
      /* 响应不是 JSON 时沿用状态码文案 */
    }
    throw new Error(message);
  }
  if (res.status === 204) return null;
  return res.json();
}

export interface ShellView {
  kicker: string;
  title: string;
  count: string | number;
  rows: string;
  detail: string;
}

export function shell({ kicker, title, count, rows, detail }: ShellView) {
  return `
    <div class="bsx">
      <aside class="bsx-list">
        <div class="bsx-head">
          <div><div class="eyebrow">${esc(kicker)}</div><h2>${esc(title)}</h2></div>
          <div class="bsx-count">${esc(count)}</div>
        </div>
        <div class="bsx-rows">${rows}</div>
      </aside>
      <section class="bsx-detail">${detail}</section>
    </div>`;
}

export interface FieldOptions {
  textarea?: boolean;
  rows?: number;
  type?: string;
  placeholder?: string;
}

export function field(label: string, name: string, value: unknown, { textarea = false, rows = 3, type = "text", placeholder = "" }: FieldOptions = {}) {
  const v = esc(value ?? "");
  const id = `bsx-${name}`;
  if (textarea) {
    return `<div class="bsx-field"><label for="${id}">${esc(label)}</label><textarea id="${id}" name="${esc(name)}" rows="${rows}">${v}</textarea></div>`;
  }
  return `<div class="bsx-field"><label for="${id}">${esc(label)}</label><input id="${id}" name="${esc(name)}" type="${esc(type)}" value="${v}" placeholder="${esc(placeholder)}" autocomplete="off" /></div>`;
}

export function formatStamp(value: unknown) {
  const ms = Number(value);
  if (!Number.isFinite(ms) || ms <= 0) return "—";
  return new Date(ms).toLocaleString("zh-CN", { hour12: false });
}

/// 用户点按钮时选择一个 JSON 文件；取消返回 null。调用必须发生在
/// 点击手势里，否则浏览器会拦掉 file picker。
export function pickJsonFile(): Promise<File | null> {
  return new Promise<File | null>((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = "application/json,.json";
    input.hidden = true;
    input.addEventListener("change", () => {
      const file = input.files?.[0] || null;
      input.remove();
      resolve(file);
    });
    input.addEventListener("cancel", () => {
      input.remove();
      resolve(null);
    });
    document.body.appendChild(input);
    input.click();
  });
}

export async function readJsonFile(file: File): Promise<unknown> {
  const text = await file.text();
  try {
    return JSON.parse(text) as unknown;
  } catch (err) {
    throw new Error(`JSON 解析失败：${errorMessage(err)}`);
  }
}

export function safeFilename(name: unknown, fallback: unknown) {
  const base = String(name || "")
    .trim()
    .replace(/[\\/:*?"<>|]+/g, "-")
    .slice(0, 80);
  return `${base || fallback}.json`;
}

export function textValue(root: ParentNode, selector: string): string {
  const control = root.querySelector(selector);
  return control instanceof HTMLInputElement
    || control instanceof HTMLTextAreaElement
    || control instanceof HTMLSelectElement
    ? control.value
    : "";
}

export function empty(text: unknown, hint = "") {
  return `<div class="bsx-empty"><b>${esc(text)}</b>${hint ? `<span>${esc(hint)}</span>` : ""}</div>`;
}

export function errorBox(err: unknown) {
  return `<div class="bsx-error">读取失败：${esc(errorMessage(err))}</div>`;
}

export function characterAvatarUrl(id: string) {
  const base = assetUrl(`api/characters/${encodeURIComponent(id)}/avatar`);
  return `${base}${base.includes("?") ? "&" : "?"}v=${Date.now()}`;
}

export function linesOf(value: unknown): string[] {
  return String(value || "").split(/\r?\n/).map((line) => line.trim()).filter(Boolean);
}

export function jsonOf(value: unknown, fallback: unknown): unknown {
  const raw = String(value || "").trim();
  if (!raw) return fallback;
  try {
    return JSON.parse(raw) as unknown;
  } catch (err) {
    throw new Error(`JSON 格式错误：${errorMessage(err)}`);
  }
}

export const TTS_VOICES = ["alloy", "echo", "fable", "onyx", "nova", "shimmer"];

export function voiceOptions(selected: string) {
  const voices = selected && !TTS_VOICES.includes(selected)
    ? [selected, ...TTS_VOICES]
    : TTS_VOICES;
  return [`<option value="">跟随全局</option>`]
    .concat(voices.map((voice) => `<option value="${voice}"${voice === selected ? " selected" : ""}>${voice}</option>`))
    .join("");
}

export async function imageFileToPng(file: File, maxSize = 1024): Promise<Blob> {
  if (!file || !/^image\//.test(file.type)) throw new Error("请选择图片文件");
  const url = URL.createObjectURL(file);
  try {
    const image = await new Promise<HTMLImageElement>((resolve, reject) => {
      const img = new Image();
      img.onload = () => resolve(img);
      img.onerror = () => reject(new Error("图片读取失败"));
      img.src = url;
    });
    const scale = Math.min(1, maxSize / Math.max(image.naturalWidth, image.naturalHeight));
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(image.naturalWidth * scale));
    canvas.height = Math.max(1, Math.round(image.naturalHeight * scale));
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("浏览器无法处理图片");
    ctx.drawImage(image, 0, 0, canvas.width, canvas.height);
    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
    if (!blob) throw new Error("图片转 PNG 失败");
    return blob;
  } finally {
    URL.revokeObjectURL(url);
  }
}