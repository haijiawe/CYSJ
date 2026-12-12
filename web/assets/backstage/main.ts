// 后台：八块资源管理。恢复版只保留这条可运行的实现，旧的分模块面板
// 仍留在目录里作为历史参考，但不再被加载，避免缺失依赖把整个入口拖成 404。
import {
  apiUrl,
  escapeHtml,
  getJSON,
  postJSON,
  putJSON,
  providerDisplayName,
  withToken,
  toast,
} from "./core.ts";
import { assetUrl, downloadFile, errorMessage } from "../shared.ts";
import type {
  CharacterCard,
  DepthPrompt,
  ExpressionItem,
  GroupRecord,
  PresetRecord,
  QuickReply,
  WorldRecord,
} from "../app/types.ts";

const esc = escapeHtml;

/// 记忆库面板的数据形状。
interface MemoryScope {
  type: string;
  character_id?: string;
  chat_id?: string;
  group_id?: string;
  world_id?: string;
  [key: string]: unknown;
}

interface MemoryScopeSummary {
  label?: string;
  owner?: string;
  count?: number;
  scope: MemoryScope;
  [key: string]: unknown;
}

interface MemoryAuditEntry {
  action?: string;
  actor?: string;
  at_ms?: number;
  note?: string;
  [key: string]: unknown;
}

interface MemoryRecord {
  id: string;
  scope?: MemoryScope;
  kind?: string;
  status?: string;
  subject?: string | null;
  text?: string;
  importance?: number;
  confidence?: number;
  visibility?: string;
  visible_to?: string[];
  tags?: string[];
  supersedes?: string[];
  in_world_time?: string | null;
  valid_from_ms?: number | null;
  valid_to_ms?: number | null;
  source?: Record<string, unknown>;
  created_at_ms?: number;
  updated_at_ms?: number;
  audit?: MemoryAuditEntry[];
  [key: string]: unknown;
}

interface MemoryGraphNode {
  id: string;
  label: string;
  kind: string;
  detail?: string;
  importance?: number;
  record_id?: string;
}

interface MemoryGraphEdge {
  source: string;
  target: string;
  label: string;
  kind: string;
}

interface MemoryGraphData {
  nodes: MemoryGraphNode[];
  edges: MemoryGraphEdge[];
  counts: Record<string, number>;
}

/// 扩展清单。
interface ExtensionItem {
  id: string;
  label?: string;
  enabled?: boolean;
  builtin?: boolean;
  description?: string;
  endpoints?: string[];
  [key: string]: unknown;
}

interface ExtensionsData {
  extensions?: ExtensionItem[];
  summary?: { enabled?: number; total?: number };
  [key: string]: unknown;
}

/// 快捷回复与正则规则。
interface RegexRule {
  id: string;
  name?: string;
  pattern?: string;
  replacement?: string;
  enabled?: boolean;
  target?: string;
  [key: string]: unknown;
}

/// 场景状态面板。
interface SceneChatRow {
  kind?: string;
  group_id?: string;
  character_id?: string;
  owner?: string;
  chat_id?: string;
  chat?: string;
  title?: string;
  owner_name?: string;
  [key: string]: unknown;
}

interface SceneSelection {
  kind: string;
  owner: string;
  chat: string;
  title: string;
  [key: string]: unknown;
}

interface SceneValue {
  day?: number | string | null;
  time_of_day?: string;
  location?: string;
  present?: string[];
  recent_events?: string[];
  notes?: string;
  image_url?: string | null;
  [key: string]: unknown;
}

interface SceneBelief {
  actor_id?: string;
  target_id?: string;
  attitude?: string;
  trust?: number;
  knows?: string[];
  notes?: string;
  [key: string]: unknown;
}

interface SceneCausalBeat {
  turn?: number;
  kind?: string;
  source?: string;
  from?: string;
  to?: string;
  cause?: string;
  effect?: string;
  status?: string;
  [key: string]: unknown;
}

interface SceneOffscreenBeat {
  name?: string;
  action?: string;
  intent?: string;
  [key: string]: unknown;
}

interface ScenePlan {
  name?: string;
  goal?: string;
  current_step?: string;
  blocker?: string;
  status?: string;
  updated_turn?: number;
  [key: string]: unknown;
}

interface SceneState {
  scene?: SceneValue;
  beliefs?: SceneBelief[];
  causal?: SceneCausalBeat[];
  offscreen?: SceneOffscreenBeat[];
  plans?: ScenePlan[];
  [key: string]: unknown;
}

/// 表情差分面板。后端 ExpressionSet 比通用类型多配色与发型。
interface ExpressionSetRecord {
  character_id?: string;
  palette?: Record<string, string>;
  hair_style?: string;
  items?: ExpressionItem[];
  [key: string]: unknown;
}

interface ExpressionCard {
  id: string;
  name?: string;
  [key: string]: unknown;
}

interface ExpressionStyle {
  palette: Record<string, string>;
  hair_style: string;
}

interface ExpressionGeneratePayload {
  engine: "svg" | "image";
  overwrite: boolean;
  emotions?: Array<string | undefined>;
}


const CSS = `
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

`;

function ensureStyles() {
  if (document.getElementById("backstageRuntimeStyle")) return;
  const style = document.createElement("style");
  style.id = "backstageRuntimeStyle";
  style.textContent = CSS;
  document.head.append(style);
}

async function send(method: string, path: string, body?: unknown) {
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

interface ShellView {
  kicker: string;
  title: string;
  count: string | number;
  rows: string;
  detail: string;
}

function shell({ kicker, title, count, rows, detail }: ShellView) {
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

interface FieldOptions {
  textarea?: boolean;
  rows?: number;
  type?: string;
  placeholder?: string;
}

function field(label: string, name: string, value: unknown, { textarea = false, rows = 3, type = "text", placeholder = "" }: FieldOptions = {}) {
  const v = esc(value ?? "");
  const id = `bsx-${name}`;
  if (textarea) {
    return `<div class="bsx-field"><label for="${id}">${esc(label)}</label><textarea id="${id}" name="${esc(name)}" rows="${rows}">${v}</textarea></div>`;
  }
  return `<div class="bsx-field"><label for="${id}">${esc(label)}</label><input id="${id}" name="${esc(name)}" type="${esc(type)}" value="${v}" placeholder="${esc(placeholder)}" autocomplete="off" /></div>`;
}

function formatStamp(value: unknown) {
  const ms = Number(value);
  if (!Number.isFinite(ms) || ms <= 0) return "—";
  return new Date(ms).toLocaleString("zh-CN", { hour12: false });
}

/// 用户点按钮时选择一个 JSON 文件；取消返回 null。调用必须发生在
/// 点击手势里，否则浏览器会拦掉 file picker。
function pickJsonFile(): Promise<File | null> {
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

async function readJsonFile(file: File): Promise<unknown> {
  const text = await file.text();
  try {
    return JSON.parse(text) as unknown;
  } catch (err) {
    throw new Error(`JSON 解析失败：${errorMessage(err)}`);
  }
}

function safeFilename(name: unknown, fallback: unknown) {
  const base = String(name || "")
    .trim()
    .replace(/[\\/:*?"<>|]+/g, "-")
    .slice(0, 80);
  return `${base || fallback}.json`;
}

function textValue(root: ParentNode, selector: string): string {
  const control = root.querySelector(selector);
  return control instanceof HTMLInputElement
    || control instanceof HTMLTextAreaElement
    || control instanceof HTMLSelectElement
    ? control.value
    : "";
}

function empty(text: unknown) {  return `<div class="bsx-empty">${esc(text)}</div>`;
}

function errorBox(err: unknown) {
  return `<div class="bsx-error">读取失败：${esc(errorMessage(err))}</div>`;
}

function firstChar(name: unknown) {
  return Array.from(String(name || "?").trim())[0] || "?";
}

function characterAvatarUrl(id: string) {
  const base = assetUrl(`api/characters/${encodeURIComponent(id)}/avatar`);
  return `${base}${base.includes("?") ? "&" : "?"}v=${Date.now()}`;
}

function linesOf(value: unknown): string[] {
  return String(value || "").split(/\r?\n/).map((line) => line.trim()).filter(Boolean);
}

function jsonOf(value: unknown, fallback: unknown): unknown {
  const raw = String(value || "").trim();
  if (!raw) return fallback;
  try {
    return JSON.parse(raw) as unknown;
  } catch (err) {
    throw new Error(`JSON 格式错误：${errorMessage(err)}`);
  }
}

const TTS_VOICES = ["alloy", "echo", "fable", "onyx", "nova", "shimmer"];

function voiceOptions(selected: string) {
  const voices = selected && !TTS_VOICES.includes(selected)
    ? [selected, ...TTS_VOICES]
    : TTS_VOICES;
  return [`<option value="">跟随全局</option>`]
    .concat(voices.map((voice) => `<option value="${voice}"${voice === selected ? " selected" : ""}>${voice}</option>`))
    .join("");
}

async function imageFileToPng(file: File): Promise<Blob> {
  if (!file || !/^image\//.test(file.type)) throw new Error("请选择图片文件");
  const url = URL.createObjectURL(file);
  try {
    const image = await new Promise<HTMLImageElement>((resolve, reject) => {
      const img = new Image();
      img.onload = () => resolve(img);
      img.onerror = () => reject(new Error("图片读取失败"));
      img.src = url;
    });
    const max = 1024;
    const scale = Math.min(1, max / Math.max(image.naturalWidth, image.naturalHeight));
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

// ── 角色 ────────────────────────────────────────────────────────────
type CharacterDraft = {
  [K in keyof CharacterCard as K extends "id" ? never : K]: CharacterCard[K];
} & { id?: string };

const chars: { list: CharacterCard[]; card: CharacterDraft | null; selected: string } = { list: [], card: null, selected: "" };

function characterForm(card: CharacterDraft) {
  const isNew = !card.id;
  const avatar = card.has_avatar && card.id
    ? `<img src="${esc(characterAvatarUrl(card.id))}" alt="">`
    : esc(firstChar(card.name));
  return `
    <form class="bsx-form" data-form="character" autocomplete="off">
      <div class="bsx-detail-head">
        <div><h3>${esc(isNew ? "新角色" : card.name || "未命名")}</h3><span class="sub">${esc(isNew ? "保存后写入角色库" : `ID · ${card.id}`)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="char-new">新建</button>
          ${isNew ? "" : `<button class="bsx-btn danger" type="button" data-act="char-delete">删除</button>`}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-avatar-editor">
        <span class="bsx-avatar" data-role="char-avatar-preview">${avatar}</span>
        <div class="bsx-avatar-copy">
          <b>角色主头像</b>
          <small>${isNew ? "先保存角色，再上传头像。" : "支持 PNG/JPEG/WebP，浏览器会转成 1024 以内的 PNG；上传后聊天头像优先用主头像，清空后回到表情差分。"}</small>
          <div class="bsx-avatar-actions">
            <button class="bsx-btn" type="button" data-act="char-avatar-pick" ${isNew ? "disabled" : ""}>选择图片</button>
            <button class="bsx-btn danger" type="button" data-act="char-avatar-clear" ${card.has_custom_avatar && !isNew ? "" : "hidden"}>恢复默认</button>
          </div>
        </div>
        <input type="file" data-role="char-avatar-input" accept="image/png,image/jpeg,image/webp" hidden>
      </div>
      <div class="bsx-grid">
        ${field("名称", "name", card.name)}
        ${field("创作者", "creator", card.creator)}
        ${field("标签（逗号分隔）", "tags", (card.tags || []).join(", "))}
        ${field("版本", "character_version", card.character_version)}
        <div class="bsx-field"><label for="bsx-character-voice">朗读音色</label><select id="bsx-character-voice" name="voice">${voiceOptions(card.voice || "")}</select></div>
      </div>
      ${field("描述", "description", card.description, { textarea: true, rows: 4 })}
      ${field("人格", "personality", card.personality, { textarea: true, rows: 3 })}
      ${field("场景", "scenario", card.scenario, { textarea: true, rows: 3 })}
      ${field("开场白", "first_mes", card.first_mes, { textarea: true, rows: 3 })}
      ${field("备选开场（每行一条）", "alternate_greetings_text", (card.alternate_greetings || []).join("\n"), { textarea: true, rows: 3 })}
      ${field("群专用开场（每行一条）", "group_only_greetings_text", (card.group_only_greetings || []).join("\n"), { textarea: true, rows: 3 })}
      ${field("对话示例", "mes_example", card.mes_example, { textarea: true, rows: 4 })}
      ${field("作者注", "creator_notes", card.creator_notes, { textarea: true, rows: 3 })}
      ${field("系统提示", "system_prompt", card.system_prompt, { textarea: true, rows: 3 })}
      ${field("后置指令", "post_history_instructions", card.post_history_instructions, { textarea: true, rows: 3 })}
      ${field("内嵌世界书 JSON（entries 数组）", "character_book_json", card.character_book ? JSON.stringify(card.character_book, null, 2) : "", { textarea: true, rows: 4 })}
      ${field("正则脚本 JSON 数组（find / replace / enabled / placement）", "regex_scripts_json", JSON.stringify(card.regex_scripts || [], null, 2), { textarea: true, rows: 4 })}
      ${field("深度提示 JSON（depth / prompt / role）", "depth_prompt_json", card.depth_prompt ? JSON.stringify(card.depth_prompt, null, 2) : "", { textarea: true, rows: 3 })}
    </form>`;
}

function renderCharacters(panel: HTMLElement) {
  const list = chars.list || [];
  const rows = list.length
    ? list.map((item) => `
      <button class="bsx-row ${item.id === chars.selected ? "active" : ""}" type="button" data-char="${esc(item.id)}">
        <span class="bsx-avatar" data-role="char-row-avatar">${item.has_avatar ? `<img src="${esc(characterAvatarUrl(item.id))}" alt="">` : esc(firstChar(item.name))}</span>
        <span class="bsx-row-text"><b>${esc(item.name || item.id)}</b><small>${esc((item.tags || []).slice(0, 3).join(" · ") || item.id)}</small></span>
      </button>`).join("")
    : empty("还没有角色");
  const detail = chars.card
    ? characterForm(chars.card)
    : `<div class="bsx-detail-head"><div><h3>角色库</h3><span class="sub">选择左侧角色，或新建一张卡</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="char-new">新建角色</button></div></div>`;
  panel.innerHTML = shell({
    kicker: "Cast",
    title: "角色库",
    count: `${list.length} 张`,
    rows,
    detail,
  });
}

function updateCharacterAvatarVisuals(panel: HTMLElement, id: string, hasAvatar: boolean, hasCustom = hasAvatar) {
  const initial = esc(firstChar(chars.card?.name || id));
  const html = hasAvatar ? `<img src="${esc(characterAvatarUrl(id))}" alt="">` : initial;
  const preview = panel.querySelector('[data-role="char-avatar-preview"]');
  if (preview) preview.innerHTML = html;
  for (const row of panel.querySelectorAll("[data-char]")) {
    if (row.dataset.char !== id) continue;
    const slot = row.querySelector('[data-role="char-row-avatar"]');
    if (slot) slot.innerHTML = html;
  }
  const clear = panel.querySelector('[data-act="char-avatar-clear"]');
  if (clear) clear.hidden = !hasCustom;
}

async function loadCharacters(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取角色库…</div>`;
  chars.list = await getJSON<CharacterCard[]>("api/characters");
  if (chars.card && !chars.list.some((item) => item.id === chars.card!.id)) chars.card = null;
  if (!chars.card && chars.list.length) {
    chars.selected = chars.list[0].id;
    chars.card = await getJSON<CharacterDraft>(`api/characters/${encodeURIComponent(chars.selected)}`);
  }
  if (chars.card?.id) {
    const summary = chars.list.find((item) => item.id === chars.card!.id);
    chars.card!.has_avatar = !!summary?.has_avatar;
    chars.card!.has_custom_avatar = !!summary?.has_custom_avatar;
  }
  renderCharacters(panel);
}

function bindCharacters(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const row = target.closest<HTMLElement>("[data-char]");
    if (row && panel.contains(row)) {
      try {
        chars.selected = row.dataset.char || "";
        chars.card = await getJSON<CharacterDraft>(`api/characters/${encodeURIComponent(chars.selected)}`);
        chars.card!.has_avatar = !!chars.list?.find((item) => item.id === chars.selected)?.has_avatar;
        chars.card!.has_custom_avatar = !!chars.list?.find((item) => item.id === chars.selected)?.has_custom_avatar;
        renderCharacters(panel);
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "char-avatar-pick") {
      panel.querySelector<HTMLElement>('[data-role="char-avatar-input"]')?.click();
      return;
    }
    if (act === "char-avatar-clear" && chars.card?.id) {
      if (!confirm("恢复角色卡自带头像？当前上传的头像会被删除。")) return;
      try {
        await send("DELETE", `api/characters/${encodeURIComponent(chars.card!.id)}/avatar`);
        chars.list = await getJSON<CharacterCard[]>("api/characters");
        const summary = chars.list.find((item) => item.id === chars.card!.id);
        chars.card!.has_avatar = !!summary?.has_avatar;
        chars.card!.has_custom_avatar = false;
        updateCharacterAvatarVisuals(panel, chars.card!.id, chars.card!.has_avatar, false);
        toast("已恢复默认头像");
        window.dispatchEvent(new CustomEvent("dimworld:character-avatar-changed", { detail: { id: chars.card!.id } }));
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    if (act === "char-new") {
      chars.selected = "";
      chars.card = { name: "新角色", tags: [], has_avatar: false, has_custom_avatar: false };
      renderCharacters(panel);
      panel.querySelector<HTMLInputElement>('input[name="name"]')?.focus();
    }
    if (act === "char-delete" && chars.card?.id) {
      if (!confirm(`删除角色「${chars.card!.name || chars.card!.id}」？聊天记录会保留。`)) return;
      try {
        await send("DELETE", `api/characters/${encodeURIComponent(chars.card!.id)}`);
        chars.card = null;
        chars.selected = "";
        await loadCharacters(panel);
        toast("角色已删除");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
  });
  panel.addEventListener("change", async (event: Event) => {
    const input = (event.target as HTMLElement).closest<HTMLInputElement>('[data-role="char-avatar-input"]');
    if (!input) return;
    const file = input.files?.[0];
    input.value = "";
    if (file) await uploadCharacterAvatar(panel, file);
  });
  panel.addEventListener("submit", async (event: SubmitEvent) => {
    const form = event.target as HTMLFormElement;
    if (form.dataset.form !== "character") return;
    event.preventDefault();
    const data = new FormData(form);
    const card: Record<string, unknown> = { ...chars.card };
    for (const key of ["name", "creator", "character_version", "description", "personality", "scenario", "first_mes", "mes_example", "creator_notes", "system_prompt", "post_history_instructions"]) {
      card[key] = String(data.get(key) ?? "");
    }
    card.tags = String(data.get("tags") || "").split(",").map((v) => v.trim()).filter(Boolean);
    card.voice = String(data.get("voice") || "").trim() || null;
    try {
      card.alternate_greetings = linesOf(data.get("alternate_greetings_text"));
      card.group_only_greetings = linesOf(data.get("group_only_greetings_text"));
      card.character_book = jsonOf(data.get("character_book_json"), null) as Record<string, unknown> | null;
      card.regex_scripts = jsonOf(data.get("regex_scripts_json"), []) as unknown[];
      card.depth_prompt = jsonOf(data.get("depth_prompt_json"), null) as DepthPrompt | null;
      if (card.character_book !== null && (typeof card.character_book !== "object" || Array.isArray(card.character_book))) {
        throw new Error("内嵌世界书必须是 JSON 对象");
      }
      if (!Array.isArray(card.regex_scripts)) throw new Error("正则脚本必须是 JSON 数组");
      if (card.depth_prompt !== null && (typeof card.depth_prompt !== "object" || Array.isArray(card.depth_prompt))) {
        throw new Error("深度提示必须是 JSON 对象");
      }
      delete card.has_avatar;
      const id = typeof card.id === "string" ? card.id : "";
      const saved = id
        ? await putJSON<CharacterDraft>(`api/characters/${encodeURIComponent(id)}`, card)
        : await postJSON<CharacterDraft>("api/characters", card);
      chars.card = saved;
      chars.selected = saved.id || "";
      await loadCharacters(panel);
      toast("角色已保存");
    } catch (err) {
      toast(errorMessage(err), true);
    }
  });
}

async function uploadCharacterAvatar(panel: HTMLElement, file: File) {
  if (!chars.card?.id) {
    toast("先保存角色，再上传头像", true);
    return;
  }
  try {
    toast("正在处理头像…");
    const blob = await imageFileToPng(file);
    const response = await fetch(
      apiUrl(`api/characters/${encodeURIComponent(chars.card!.id)}/avatar`),
      withToken({
        method: "PUT",
        headers: { "content-type": "image/png" },
        body: blob,
      }),
    );
    if (!response.ok) {
      const body = (await response.json().catch(() => ({}))) as { error?: string };
      throw new Error(body.error || `上传失败（${response.status}）`);
    }
    chars.card!.has_avatar = true;
    chars.card!.has_custom_avatar = true;
    const summary = chars.list?.find((item) => item.id === chars.card!.id);
    if (summary) summary.has_avatar = true;
    if (summary) summary.has_custom_avatar = true;
    updateCharacterAvatarVisuals(panel, chars.card!.id, true, true);
    toast("头像已更新");
    window.dispatchEvent(new CustomEvent("dimworld:character-avatar-changed", { detail: { id: chars.card!.id } }));
  } catch (err) {
    toast(`头像上传失败：${errorMessage(err)}`, true);
  }
}

// ── 世界书 ──────────────────────────────────────────────────────────
interface WorldBookDetail {
  name?: string;
  entries?: Record<string, unknown>;
  [key: string]: unknown;
}

const worlds: { list: WorldRecord[]; name: string; book: WorldBookDetail | null } = { list: [], name: "", book: null };

function renderWorlds(panel: HTMLElement) {
  const list = worlds.list || [];
  const rows = list.length
    ? list.map((item) => `
      <button class="bsx-row ${item.name === worlds.name ? "active" : ""}" type="button" data-world="${esc(item.name)}">
        <span class="bsx-avatar">${esc(firstChar(item.name))}</span>
        <span class="bsx-row-text"><b>${esc(item.name)}</b><small>${esc(String(item.entries ?? 0))} 条设定</small></span>
      </button>`).join("")
    : empty("还没有世界书");
  const detail = worlds.book
    ? `
      <div class="bsx-detail-head">
        <div><h3>${esc(worlds.name)}</h3><span class="sub">JSON · 保存时按 entries 对象写入</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="world-new">新建</button>
          <button class="bsx-btn" type="button" data-act="world-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="world-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="world-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="world-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">键名是条目 UID，值是世界书条目。可以直接改 JSON；保存前会校验对象结构。</p>
      <textarea class="bsx-json" id="bsx-world-json" name="world-json" aria-label="世界书 entries JSON" data-role="world-json" spellcheck="false">${esc(JSON.stringify(worlds.book.entries || {}, null, 2))}</textarea>`
    : `<div class="bsx-detail-head"><div><h3>世界书</h3><span class="sub">选择左侧世界书，或新建一本</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="world-new">新建世界书</button></div></div>`;
  panel.innerHTML = shell({ kicker: "World", title: "世界书", count: `${list.length} 本`, rows, detail });
}

async function loadWorlds(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取世界书…</div>`;
  worlds.list = await getJSON<WorldRecord[]>("api/worlds");
  if (worlds.name && !worlds.list.some((item) => item.name === worlds.name)) worlds.book = null;
  if (!worlds.book && worlds.list.length) {
    worlds.name = worlds.list[0].name;
    worlds.book = await getJSON<WorldBookDetail>(`api/worlds/${encodeURIComponent(worlds.name)}`);
  }
  renderWorlds(panel);
}

function bindWorlds(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const row = target.closest<HTMLElement>("[data-world]");
    if (row && panel.contains(row)) {
      try {
        worlds.name = row.dataset.world || "";
        worlds.book = await getJSON<WorldBookDetail>(`api/worlds/${encodeURIComponent(worlds.name)}`);
        renderWorlds(panel);
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "world-import") {
      try {
        const file = await pickJsonFile();
        if (!file) return;
        const rawValue = await readJsonFile(file);
        const raw = rawValue && typeof rawValue === "object" && !Array.isArray(rawValue)
          ? rawValue as Record<string, unknown>
          : null;
        const entries = raw ? (raw.entries ?? raw) : null;
        if (!entries || typeof entries !== "object" || Array.isArray(entries)) {
          throw new Error("世界书 JSON 必须是 { entries: {...} } 或条目对象");
        }
        const fallbackName = file.name.replace(/\.json$/i, "");
        const name = String(raw?.name || fallbackName || "导入世界书").trim();
        if (worlds.list?.some((item) => item.name === name) && !confirm(`世界书「${name}」已存在，覆盖？`)) {
          return;
        }
        await postJSON(`api/worlds/${encodeURIComponent(name)}`, { entries });
        worlds.name = name;
        worlds.book = { entries: entries as Record<string, unknown> };
        await loadWorlds(panel);
        toast(`世界书「${name}」已导入 ${Object.keys(entries).length} 条`);
      } catch (err) {
        toast(`导入世界书失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "world-export" && worlds.name) {
      try {
        await downloadFile(
          `api/worlds/${encodeURIComponent(worlds.name)}/export`,
          safeFilename(worlds.name, "world"),
        );
      } catch (err) {
        toast(`导出世界书失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "world-new") {
      const name = prompt("世界书名称");
      if (!name || !name.trim()) return;
      try {
        const saved = await postJSON<{ name?: string }>(`api/worlds/${encodeURIComponent(name.trim())}`, { entries: {} });
        worlds.name = saved.name || name.trim();
        worlds.book = { entries: {} };
        await loadWorlds(panel);
        toast("世界书已创建");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
    if (act === "world-save" && worlds.name) {
      try {
        const raw = textValue(panel, '[data-role="world-json"]') || "{}";
        const entries: unknown = JSON.parse(raw);
        if (!entries || typeof entries !== "object" || Array.isArray(entries)) throw new Error("entries 必须是对象");
        await putJSON(`api/worlds/${encodeURIComponent(worlds.name)}`, { entries });
        worlds.book = { entries: entries as Record<string, unknown> };
        await loadWorlds(panel);
        toast("世界书已保存");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
    if (act === "world-delete" && worlds.name) {
      if (!confirm(`删除世界书「${worlds.name}」？`)) return;
      try {
        await send("DELETE", `api/worlds/${encodeURIComponent(worlds.name)}`);
        worlds.name = "";
        worlds.book = null;
        await loadWorlds(panel);
        toast("世界书已删除");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
  });
}

// ── 记忆 ────────────────────────────────────────────────────────────
const memory: {
  scopes: MemoryScopeSummary[];
  scope: MemoryScope | null;
  records: MemoryRecord[];
  record: MemoryRecord | null;
  isNew: boolean;
  status: string;
  graph: MemoryGraphData | null;
  showGraph: boolean;
} = { scopes: [], scope: null, records: [], record: null, isNew: false, status: "", graph: null, showGraph: false };

function memoryQuery(scope: MemoryScope) {
  const params = new URLSearchParams();
  params.set("scope_type", scope.type);
  for (const key of ["character_id", "chat_id", "group_id", "world_id"]) {
    const value = scope[key];
    if (typeof value === "string" && value) params.set(key, value);
  }
  if (memory.status) params.set("status", memory.status);
  return params.toString();
}

function memoryStatusLabel(status: string | undefined) {
  return ({ active: "有效", superseded: "已被取代", archived: "已归档" } as Record<string, string>)[status || ""] || status || "有效";
}

function memoryStatusTag(status: string | undefined) {
  return `<span class="bsx-tag">${esc(memoryStatusLabel(status))}</span>`;
}

function memoryStampInput(ms: unknown) {
  if (!ms) return "";
  const date = new Date(Number(ms));
  if (Number.isNaN(date.getTime())) return "";
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function memoryStampValue(value: unknown) {
  const text = String(value || "").trim();
  if (!text) return null;
  const stamp = Date.parse(text);
  return Number.isFinite(stamp) ? stamp : null;
}

function memoryScopeLabel(item: MemoryScopeSummary | { scope: MemoryScope }) {
  const label = "label" in item ? item.label : undefined;
  return label || item.scope?.type || "记忆";
}

function graphKindColor(kind: string) {
  return ({
    relationship: "#b85c5c",
    task: "#b08948",
    item: "#5c8b6a",
    event: "#6b6f9e",
    state: "#7b6a9e",
    entity: "#8a7a66",
    character: "#3d3a34",
  } as Record<string, string>)[kind] || "#7d776d";
}

function renderMemoryGraph(data: MemoryGraphData) {
  const nodes = data.nodes || [];
  if (nodes.length <= 1) return `<div class="bsx-note">这个作用域还没有足够的记忆画图。</div>`;
  const width = 760;
  const height = 420;
  const centerX = width / 2;
  const centerY = height / 2;
  const records = nodes.filter((node) => node.kind !== "character" && node.kind !== "entity");
  const entities = nodes.filter((node) => node.kind === "entity");
  const recordPos = new Map<string, { x: number; y: number }>();
  records.forEach((node, index) => {
    const angle = (Math.PI * 2 * index) / Math.max(1, records.length) - Math.PI / 2;
    recordPos.set(node.id, {
      x: centerX + Math.cos(angle) * 135,
      y: centerY + Math.sin(angle) * 135,
    });
  });
  const entityPos = new Map<string, { x: number; y: number }>();
  entities.forEach((node, index) => {
    const angle = (Math.PI * 2 * index) / Math.max(1, entities.length) - Math.PI / 2 + 0.18;
    entityPos.set(node.id, {
      x: centerX + Math.cos(angle) * 235,
      y: centerY + Math.sin(angle) * 235,
    });
  });
  const nodePos = (id: string) => id === "root"
    ? { x: centerX, y: centerY }
    : recordPos.get(id) || entityPos.get(id) || { x: centerX, y: centerY };
  const edges = (data.edges || []).map((edge) => {
    const from = nodePos(edge.source);
    const to = nodePos(edge.target);
    const subtle = edge.kind === "subject";
    return `<g><line x1="${from.x}" y1="${from.y}" x2="${to.x}" y2="${to.y}" stroke="${subtle ? "rgba(61,58,52,.22)" : "rgba(61,58,52,.42)"}" stroke-width="${subtle ? 1 : 1.6}"><title>${esc(edge.label)}</title></line></g>`;
  }).join("");
  const nodeSvg = nodes.map((node) => {
    const pos = nodePos(node.id);
    const isCenter = node.id === "root";
    const radius = isCenter ? 34 : node.kind === "entity" ? 20 : 23;
    const fill = graphKindColor(node.kind);
    const text = esc(node.label.length > 12 ? `${node.label.slice(0, 12)}…` : node.label);
    const recordAttr = node.record_id ? ` data-mem-graph-record="${esc(node.record_id)}"` : "";
    return `<g class="bsx-graph-node"${recordAttr} transform="translate(${pos.x} ${pos.y})" style="cursor:${node.record_id ? "pointer" : "default"}">
      <circle r="${radius}" fill="${fill}" opacity="${isCenter ? 0.95 : 0.82}" stroke="rgba(255,255,255,.7)" stroke-width="2"><title>${esc(node.detail || node.label)}</title></circle>
      <text y="${radius + 15}" text-anchor="middle" font-size="${isCenter ? 13 : 11}" fill="#3d3a34">${text}</text>
    </g>`;
  }).join("");
  const counts = ["relationship", "task", "item", "event", "state", "fact"]
    .map((kind) => `${({ relationship: "关系", task: "任务", item: "物品", event: "事件", state: "状态", fact: "事实" } as Record<string, string>)[kind]} ${data.counts[kind] || 0}`)
    .join(" · ");
  return `<div class="bsx-note" style="display:flex;justify-content:space-between;gap:10px;align-items:center"><span>${counts}</span><span class="dim">点节点跳到对应记忆</span></div>
    <div style="overflow:auto;border:1px solid var(--line);border-radius:14px;background:rgba(255,255,255,.35);margin-bottom:12px">
      <svg viewBox="0 0 ${width} ${height}" style="width:100%;min-width:560px;display:block">${edges}${nodeSvg}</svg>
    </div>`;
}

function renderMemory(panel: HTMLElement) {
  const scopes = memory.scopes || [];
  const scopeRows = scopes.length
    ? scopes.map((item) => `
      <button class="bsx-row ${memory.scope && JSON.stringify(item.scope) === JSON.stringify(memory.scope) ? "active" : ""}" type="button" data-mem-scope="${esc(JSON.stringify(item.scope))}">
        <span class="bsx-avatar">${esc(firstChar(memoryScopeLabel(item)))}</span>
        <span class="bsx-row-text"><b>${esc(memoryScopeLabel(item))}</b><small>${esc(item.owner || "")} · ${esc(String(item.count ?? 0))} 条</small></span>
      </button>`).join("")
    : empty("暂无记忆作用域");
  const records = memory.records || [];
  const recordCards = records.length
    ? records.map((item) => `
      <button class="bsx-card" type="button" data-mem-record="${esc(item.id)}" style="text-align:left;width:100%;cursor:pointer">
        <header><b>${esc(item.kind || "fact")}</b><span>${esc(String(item.importance ?? 0))} 重要度 · ${esc(memoryStatusLabel(item.status))}</span></header>
        <p>${esc(item.text || "")}</p>
        <div class="meta">${(item.tags || []).map((tag) => `<span class="bsx-tag">${esc(tag)}</span>`).join("")}${item.audit?.length ? `<span class="bsx-tag">审计 ${item.audit.length}</span>` : ""}</div>
      </button>`).join("")
    : empty("这个作用域还没有记忆");
  const form = memory.record
    ? memoryForm(memory.record, memory.isNew)
    : `<p class="bsx-note">选择一条记忆进行编辑，或新增一条。</p>`;
  const statusOptions: Array<[string, string]> = [["", "全部状态"], ["active", "有效"], ["superseded", "已被取代"], ["archived", "已归档"]];
  const detail = `
    <div class="bsx-detail-head">
      <div><h3>${esc(memory.scope ? memoryScopeLabel(scopes.find((s) => JSON.stringify(s.scope) === JSON.stringify(memory.scope)) || { scope: memory.scope }) : "记忆")}</h3><span class="sub">按作用域隔离 · 有有效期 · 归档不物理删除</span></div>
      <div class="bsx-actions">
        <select class="bsx-select" data-mem-status aria-label="按状态筛选">${statusOptions.map(([value, label]) => `<option value="${value}" ${memory.status === value ? "selected" : ""}>${label}</option>`).join("")}</select>
        <button class="bsx-btn" type="button" data-act="mem-graph">${memory.showGraph ? "收起图谱" : "看图谱"}</button>
        <button class="bsx-btn primary" type="button" data-act="mem-new">新增记忆</button>
      </div>
    </div>
    ${memory.showGraph && memory.graph ? renderMemoryGraph(memory.graph) : ""}
    <div class="bsx-cards">${recordCards}</div>
    ${form}`;
  panel.innerHTML = shell({ kicker: "Memory", title: "记忆", count: `${records.length} 条`, rows: scopeRows, detail });
}

function memoryForm(record: MemoryRecord, isNew: boolean) {
  const kinds = ["fact", "event", "relationship", "promise", "preference", "secret", "world_state", "summary"];
  const statuses: Array<[string, string]> = [["active", "有效"], ["superseded", "已被取代"], ["archived", "已归档"]];
  const audit = (record.audit || []).slice(-6).reverse();
  return `
    <form class="bsx-form" data-form="memory" autocomplete="off" style="margin-top:12px;padding-top:12px;border-top:1px dashed var(--line)">
      <div class="bsx-detail-head">
        <div><h3>${esc(isNew ? "新增记忆" : "编辑记忆")}</h3><span class="sub">${esc(record.id || "尚未保存")}</span></div>
        <div class="bsx-actions">
          ${isNew ? "" : `<button class="bsx-btn" type="button" data-act="mem-archive">${record.status === "archived" ? "恢复" : "归档"}</button>`}
          ${isNew ? "" : `<button class="bsx-btn danger" type="button" data-act="mem-purge">隐私删除</button>`}
          <button class="bsx-btn primary" type="submit">保存</button>
        </div>
      </div>
      <div class="bsx-grid">
        <div class="bsx-field"><label for="bsx-memory-kind">类型</label><select id="bsx-memory-kind" name="kind">${kinds.map((kind) => `<option value="${kind}" ${record.kind === kind ? "selected" : ""}>${kind}</option>`).join("")}</select></div>
        <div class="bsx-field"><label for="bsx-memory-status">状态</label><select id="bsx-memory-status" name="status">${statuses.map(([value, label]) => `<option value="${value}" ${(record.status || "active") === value ? "selected" : ""}>${label}</option>`).join("")}</select></div>
        ${field("主体", "subject", record.subject || "")}
        ${field("重要度 0-100", "importance", record.importance ?? 50, { type: "number" })}
        ${field("可信度 0-1", "confidence", record.confidence ?? 0.8, { type: "number" })}
        ${field("故事内时间", "in_world_time", record.in_world_time || "", { placeholder: "第 3 天傍晚" })}
        ${field("生效开始", "valid_from_ms", memoryStampInput(record.valid_from_ms), { type: "datetime-local" })}
        ${field("生效结束", "valid_to_ms", memoryStampInput(record.valid_to_ms), { type: "datetime-local" })}
        <div class="bsx-field"><label for="bsx-memory-visibility">可见性</label><select id="bsx-memory-visibility" name="visibility">${[
          ["shared", "shared · 作用域内公开"],
          ["private", "private · 指定角色"],
          ["faction", "faction · 指定阵营/角色"],
          ["character_only", "character_only · 仅所属角色"],
        ].map(([value, label]) => `<option value="${value}" ${(record.visibility || "shared") === value ? "selected" : ""}>${label}</option>`).join("")}</select></div>
        ${field("可见角色/阵营（逗号分隔）", "visible_to", (record.visible_to || []).join(", "), { placeholder: "lyra, night-watch" })}
      </div>
      ${field("正文", "text", record.text || "", { textarea: true, rows: 5 })}
      ${field("标签（逗号分隔）", "tags", (record.tags || []).join(", "))}
      ${field("覆盖的旧记忆 id（逗号分隔）", "supersedes", (record.supersedes || []).join(", "))}
      ${field("来源 source（JSON，可修正）", "source", JSON.stringify(record.source || {}, null, 2), { textarea: true, rows: 4 })}
      <p class="bsx-note">现实时钟 created_at ${esc(formatStamp(record.created_at_ms))} · updated_at ${esc(formatStamp(record.updated_at_ms))}。有效期留空表示永久有效；归档记录保留审计但不再召回。</p>
      ${audit.length ? `<div class="bsx-note"><b>最近审计</b>${audit.map((entry) => `<div>${esc(entry.action)} · ${esc(entry.actor || "system")} · ${esc(formatStamp(entry.at_ms))}${entry.note ? ` · ${esc(entry.note)}` : ""}</div>`).join("")}</div>` : ""}
    </form>`;
}

async function loadMemory(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取记忆库…</div>`;
  const overview = await getJSON<{ scopes?: MemoryScopeSummary[] }>("api/memory/overview?all=true");
  memory.scopes = overview.scopes || [];
  if (!memory.scope && memory.scopes.length) memory.scope = memory.scopes[0].scope;
  if (!memory.scope) {
    memory.records = [];
    renderMemory(panel);
    return;
  }
  const data = await getJSON<{ records?: MemoryRecord[] }>(`api/memory?${memoryQuery(memory.scope)}`);
  memory.records = data.records || [];
  renderMemory(panel);
}

function bindMemory(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const scopeButton = target.closest<HTMLElement>("[data-mem-scope]");
    if (scopeButton && panel.contains(scopeButton)) {
      try {
        memory.scope = JSON.parse(scopeButton.dataset.memScope || "{}") as MemoryScope;
        memory.record = null;
        memory.isNew = false;
        memory.graph = null;
        memory.showGraph = false;
        await loadMemory(panel);
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    const recordButton = target.closest<HTMLElement>("[data-mem-record]");
    if (recordButton && panel.contains(recordButton)) {
      memory.record = memory.records.find((item) => item.id === recordButton.dataset.memRecord) || null;
      memory.isNew = false;
      renderMemory(panel);
      return;
    }
    const graphNode = target.closest<HTMLElement>("[data-mem-graph-record]");
    if (graphNode && panel.contains(graphNode)) {
      memory.record = memory.records.find((item) => item.id === graphNode.dataset.memGraphRecord) || null;
      memory.isNew = false;
      if (memory.record) renderMemory(panel);
      return;
    }
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "mem-graph") {
      if (memory.showGraph) {
        memory.showGraph = false;
        renderMemory(panel);
        return;
      }
      if (!memory.scope) return;
      try {
        memory.graph = await getJSON<MemoryGraphData>(`api/memory/graph?${memoryQuery(memory.scope)}`);
        memory.showGraph = true;
        renderMemory(panel);
      } catch (err) {
        toast(`读取记忆图谱失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "mem-new") {
      memory.record = { id: "", scope: memory.scope || undefined, kind: "fact", text: "", importance: 50, confidence: 0.8, visibility: "shared", visible_to: [], tags: [] };
      memory.isNew = true;
      renderMemory(panel);
    }
    if (act === "mem-archive" && memory.record?.id) {
      const archived = memory.record.status !== "archived";
      try {
        const saved = await postJSON<MemoryRecord & { record?: MemoryRecord }>("api/memory/archive", {
          scope: memory.scope,
          id: memory.record.id,
          archived,
          reason: archived ? "后台手动归档" : "后台手动恢复",
        });
        memory.record = saved.record || saved;
        await loadMemory(panel);
        toast(archived ? "记忆已归档，不再参与召回" : "记忆已恢复");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
    if (act === "mem-purge" && memory.record?.id) {
      if (!confirm("隐私删除会物理移除这条记忆，并清掉同作用域覆盖链里的 id，不能撤销。继续？")) return;
      try {
        await postJSON("api/memory/purge", {
          scope: memory.scope,
          id: memory.record.id,
          reason: "后台隐私删除",
        });
        memory.record = null;
        await loadMemory(panel);
        toast("记忆已隐私删除");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
  });
  panel.addEventListener("change", async (event: Event) => {
    const target = event.target as HTMLInputElement;
    if (!target.matches("[data-mem-status]")) return;
    memory.status = String(target.value || "");
    memory.record = null;
    memory.graph = null;
    memory.showGraph = false;
    await loadMemory(panel);
  });
  panel.addEventListener("submit", async (event: SubmitEvent) => {
    const form = event.target as HTMLFormElement;
    if (form.dataset.form !== "memory") return;
    event.preventDefault();
    const data = new FormData(form);
    let source: Record<string, unknown>;
    try {
      const parsed: unknown = JSON.parse(String(data.get("source") || "{}"));
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
        toast("来源 source 必须是 JSON 对象", true);
        return;
      }
      source = parsed as Record<string, unknown>;
    } catch (err) {
      toast(`来源 source 不是合法 JSON：${errorMessage(err)}`, true);
      return;
    }
    const confidence = Number(data.get("confidence") ?? 0.8);
    const importance = Number(data.get("importance") ?? 50);
    const validFrom = memoryStampValue(data.get("valid_from_ms"));
    const validTo = memoryStampValue(data.get("valid_to_ms"));
    if (validFrom !== null && validTo !== null && validTo <= validFrom) {
      toast("生效结束必须晚于生效开始", true);
      return;
    }
    const record: MemoryRecord = {
      ...memory.record,
      id: memory.record?.id || "",
      scope: memory.scope || undefined,
      kind: String(data.get("kind") || "fact"),
      status: String(data.get("status") || "active"),
      subject: String(data.get("subject") || "").trim() || null,
      text: String(data.get("text") || "").trim(),
      importance: Math.max(0, Math.min(100, Number.isFinite(importance) ? importance : 50)),
      confidence: Math.max(0, Math.min(1, Number.isFinite(confidence) ? confidence : 0.8)),
      visibility: String(data.get("visibility") || "shared"),
      visible_to: String(data.get("visible_to") || "").split(",").map((v) => v.trim()).filter(Boolean),
      tags: String(data.get("tags") || "").split(",").map((v) => v.trim()).filter(Boolean),
      supersedes: String(data.get("supersedes") || "").split(",").map((v) => v.trim()).filter(Boolean),
      in_world_time: String(data.get("in_world_time") || "").trim() || null,
      valid_from_ms: validFrom,
      valid_to_ms: validTo,
      source,
    };
    try {
      const saved = record.id
        ? await putJSON<MemoryRecord & { record?: MemoryRecord }>(`api/memory/${encodeURIComponent(record.id)}`, record)
        : await postJSON<MemoryRecord & { record?: MemoryRecord }>("api/memory", record);
      memory.record = saved.record || saved;
      memory.isNew = false;
      await loadMemory(panel);
      toast("记忆已保存");
    } catch (err) {
      toast(errorMessage(err), true);
    }
  });
}

// ── 预设 ────────────────────────────────────────────────────────────
type PresetDetail = PresetRecord & { max_context?: number; max_tokens?: number };

const presets: { list: PresetDetail[]; name: string; preset: PresetDetail | null } = { list: [], name: "", preset: null };

function renderPresets(panel: HTMLElement) {
  const list = presets.list || [];
  const rows = list.length
    ? list.map((item) => `
      <button class="bsx-row ${item.name === presets.name ? "active" : ""}" type="button" data-preset="${esc(item.name)}">
        <span class="bsx-avatar">${esc(firstChar(item.name))}</span>
        <span class="bsx-row-text"><b>${esc(item.name)}</b><small>${esc(String(item.max_context ?? ""))} ctx · ${esc(String(item.max_tokens ?? ""))} tokens</small></span>
      </button>`).join("")
    : empty("还没有预设");
  const detail = presets.preset
    ? `
      <div class="bsx-detail-head">
        <div><h3>${esc(presets.name)}</h3><span class="sub">JSON · 保存后覆盖同名预设</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="preset-new">新建</button>
          <button class="bsx-btn" type="button" data-act="preset-import">导入 JSON</button>
          <button class="bsx-btn" type="button" data-act="preset-export">导出</button>
          <button class="bsx-btn danger" type="button" data-act="preset-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="preset-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">这是完整的 GenerationPreset。采样参数、上下文预算、提示词顺序都可以直接改。</p>
      <textarea class="bsx-json" id="bsx-preset-json" name="preset-json" aria-label="预设 JSON" data-role="preset-json" spellcheck="false">${esc(JSON.stringify(presets.preset, null, 2))}</textarea>`
    : `<div class="bsx-detail-head"><div><h3>预设</h3><span class="sub">选择左侧预设，或新建一份</span></div><div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="preset-new">新建预设</button></div></div>`;
  panel.innerHTML = shell({ kicker: "Tone", title: "预设", count: `${list.length} 份`, rows, detail });
}

async function loadPresets(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取预设…</div>`;
  presets.list = await getJSON<PresetDetail[]>("api/presets");
  if (presets.name && !presets.list.some((item) => item.name === presets.name)) presets.preset = null;
  if (!presets.preset && presets.list.length) {
    presets.name = presets.list[0].name;
    presets.preset = await getJSON<PresetDetail>(`api/presets/${encodeURIComponent(presets.name)}`);
  }
  renderPresets(panel);
}

function bindPresets(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const row = target.closest<HTMLElement>("[data-preset]");
    if (row && panel.contains(row)) {
      try {
        presets.name = row.dataset.preset || "";
        presets.preset = await getJSON<PresetDetail>(`api/presets/${encodeURIComponent(presets.name)}`);
        renderPresets(panel);
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "preset-import") {
      try {
        const file = await pickJsonFile();
        if (!file) return;
        const data = await readJsonFile(file) as { name?: string; [key: string]: unknown };
        const name = String(data?.name || file.name.replace(/\.json$/i, "") || "导入预设").trim();
        if (presets.list?.some((item) => item.name === name) && !confirm(`预设「${name}」已存在，覆盖？`)) {
          return;
        }
        const saved = await postJSON<{ name?: string }>("api/presets/import", { name, data });
        presets.name = saved.name || name;
        presets.preset = await getJSON<PresetDetail>(`api/presets/${encodeURIComponent(presets.name)}`);
        await loadPresets(panel);
        toast(`预设「${presets.name}」已导入`);
      } catch (err) {
        toast(`导入预设失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "preset-export" && presets.name) {
      try {
        await downloadFile(
          `api/presets/${encodeURIComponent(presets.name)}/export`,
          safeFilename(presets.name, "preset"),
        );
      } catch (err) {
        toast(`导出预设失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "preset-new") {
      const name = prompt("预设名称");
      if (!name || !name.trim()) return;
      try {
        const saved = await postJSON<{ name?: string }>("api/presets", { name: name.trim(), preset: {} });
        presets.name = saved.name || name.trim();
        presets.preset = await getJSON<PresetDetail>(`api/presets/${encodeURIComponent(presets.name)}`);
        await loadPresets(panel);
        toast("预设已创建");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
    if (act === "preset-save" && presets.name) {
      try {
        const raw = textValue(panel, '[data-role="preset-json"]') || "{}";
        const preset: unknown = JSON.parse(raw);
        if (!preset || typeof preset !== "object" || Array.isArray(preset)) throw new Error("预设必须是对象");
        presets.preset = await putJSON<PresetDetail>(`api/presets/${encodeURIComponent(presets.name)}`, preset);
        await loadPresets(panel);
        toast("预设已保存");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
    if (act === "preset-delete" && presets.name) {
      if (!confirm(`删除预设「${presets.name}」？`)) return;
      try {
        await send("DELETE", `api/presets/${encodeURIComponent(presets.name)}`);
        presets.name = "";
        presets.preset = null;
        await loadPresets(panel);
        toast("预设已删除");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
  });
}

// ── 群像 ────────────────────────────────────────────────────────────
const groups: { list: GroupRecord[]; id: string; group: GroupRecord | null } = { list: [], id: "", group: null };

function renderGroups(panel: HTMLElement) {
  const list = groups.list || [];
  const rows = list.length
    ? list.map((item) => `
      <button class="bsx-row ${item.id === groups.id ? "active" : ""}" type="button" data-group="${esc(item.id)}">
        <span class="bsx-avatar">${esc(firstChar(item.name))}</span>
        <span class="bsx-row-text"><b>${esc(item.name || item.id)}</b><small>${esc(String((item.members || []).length))} 位成员 · ${esc(item.world_id || "无世界")}</small></span>
      </button>`).join("")
    : empty("还没有群像");
  const detail = groups.group
    ? `
      <div class="bsx-detail-head">
        <div><h3>${esc(groups.group.name || groups.id)}</h3><span class="sub">群像 · ${esc(groups.id)}</span></div>
        <div class="bsx-actions">
          <button class="bsx-btn" type="button" data-act="group-import">导入群像</button>
          <button class="bsx-btn" type="button" data-act="group-export">导出群像</button>
          <button class="bsx-btn danger" type="button" data-act="group-delete">删除</button>
          <button class="bsx-btn primary" type="button" data-act="group-save">保存</button>
        </div>
      </div>
      <p class="bsx-note">至少保留一位成员；成员是角色卡 id。群会话和聊天记录在舞台里管理。</p>
      <textarea class="bsx-json" id="bsx-group-json" name="group-json" aria-label="群像 JSON" data-role="group-json" spellcheck="false">${esc(JSON.stringify(groups.group, null, 2))}</textarea>`
    : `<div class="bsx-detail-head"><div><h3>群像</h3><span class="sub">选择左侧群像查看配置</span></div></div>`;
  panel.innerHTML = shell({ kicker: "Cast", title: "群像", count: `${list.length} 组`, rows, detail });
}

async function loadGroups(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取群像…</div>`;
  groups.list = await getJSON<GroupRecord[]>("api/groups");
  if (groups.id && !groups.list.some((item) => item.id === groups.id)) groups.group = null;
  if (!groups.group && groups.list.length) {
    groups.id = groups.list[0].id;
    groups.group = await getJSON<GroupRecord>(`api/groups/${encodeURIComponent(groups.id)}`);
  }
  renderGroups(panel);
}

function bindGroups(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const row = target.closest<HTMLElement>("[data-group]");
    if (row && panel.contains(row)) {
      try {
        groups.id = row.dataset.group || "";
        groups.group = await getJSON<GroupRecord>(`api/groups/${encodeURIComponent(groups.id)}`);
        renderGroups(panel);
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "group-import") {
      try {
        const file = await pickJsonFile();
        if (!file) return;
        const raw = await readJsonFile(file);
        const saved = await postJSON<GroupRecord>("api/groups/import", raw);
        groups.id = saved.id || "";
        groups.group = saved;
        await loadGroups(panel);
        toast(`群像「${saved.name || saved.id}」已导入`);
      } catch (err) {
        toast(`导入群像失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "group-export" && groups.id) {
      try {
        await downloadFile(
          `api/groups/${encodeURIComponent(groups.id)}/export`,
          safeFilename(groups.group?.name || groups.id, "group"),
        );
      } catch (err) {
        toast(`导出群像失败：${errorMessage(err)}`, true);
      }
    }
    if (act === "group-save" && groups.id) {
      try {
        const raw = textValue(panel, '[data-role="group-json"]') || "{}";
        const group: unknown = JSON.parse(raw);
        if (!group || typeof group !== "object" || Array.isArray(group)) throw new Error("群像必须是对象");
        if (!Array.isArray((group as GroupRecord).members) || !(group as GroupRecord).members?.length) throw new Error("群像至少需要一个成员");
        groups.group = await putJSON<GroupRecord>(`api/groups/${encodeURIComponent(groups.id)}`, group);
        await loadGroups(panel);
        toast("群像已保存");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
    if (act === "group-delete" && groups.id) {
      if (!confirm(`删除群像「${groups.group?.name || groups.id}」？群会话会一起删除。`)) return;
      try {
        await send("DELETE", `api/groups/${encodeURIComponent(groups.id)}`);
        groups.id = "";
        groups.group = null;
        await loadGroups(panel);
        toast("群像已删除");
      } catch (err) {
        toast(errorMessage(err), true);
      }
    }
  });
}

// ── 快捷回复与正则 ──────────────────────────────────────────────────
const actions: { quickReplies: QuickReply[]; regexRules: RegexRule[] } = { quickReplies: [], regexRules: [] };

function renderActions(panel: HTMLElement) {
  panel.innerHTML = `
    <div class="bsx-two">
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>快捷回复</h3><span class="sub">${actions.quickReplies.length} 条 · 填字或执行命令</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="quick-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / label / message / command / automation_id。command 为空时把 message 填进输入框；非空时按行执行：send / insert / regenerate / continue / swipe / toast / delay。automation_id 匹配世界书条目的 automationId 时，条目激活后自动执行。</p>
        <textarea class="bsx-json" id="bsx-quick-json" name="quick-json" aria-label="快捷回复 JSON" style="min-height:260px" data-role="quick-json" spellcheck="false">${esc(JSON.stringify(actions.quickReplies, null, 2))}</textarea>
      </section>
      <section class="bsx-detail">
        <div class="bsx-detail-head">
          <div><h3>正则规则</h3><span class="sub">${actions.regexRules.length} 条 · 生成前后替换</span></div>
          <div class="bsx-actions"><button class="bsx-btn primary" type="button" data-act="regex-save">保存</button></div>
        </div>
        <p class="bsx-note">数组项：id / name / pattern / replacement / enabled / target。</p>
        <textarea class="bsx-json" id="bsx-regex-json" name="regex-json" aria-label="正则规则 JSON" style="min-height:260px" data-role="regex-json" spellcheck="false">${esc(JSON.stringify(actions.regexRules, null, 2))}</textarea>
      </section>
    </div>`;
}

async function loadActions(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取快捷回复与正则…</div>`;
  const [quickReplies, regexRules] = await Promise.all([
    getJSON<QuickReply[]>("api/quick-replies"),
    getJSON<RegexRule[]>("api/regex-rules"),
  ]);
  actions.quickReplies = quickReplies || [];
  actions.regexRules = regexRules || [];
  renderActions(panel);
}

function bindActions(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const act = (event.target as HTMLElement).closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act !== "quick-save" && act !== "regex-save") return;
    const isQuick = act === "quick-save";
    try {
      const raw = textValue(panel, `[data-role="${isQuick ? "quick" : "regex"}-json"]`) || "[]";
      const list: unknown = JSON.parse(raw);
      if (!Array.isArray(list)) throw new Error("必须是数组");
      await putJSON(isQuick ? "api/quick-replies" : "api/regex-rules", list);
      if (isQuick) actions.quickReplies = list as QuickReply[];
      else actions.regexRules = list as RegexRule[];
      renderActions(panel);
      toast("已保存");
    } catch (err) {
      toast(errorMessage(err), true);
    }
  });
}

// ── 扩展 ────────────────────────────────────────────────────────────
const extensions: { data: ExtensionsData | null } = { data: null };

function renderExtensions(panel: HTMLElement) {
  const items = extensions.data?.extensions || [];
  const summary = extensions.data?.summary || {};
  const cards = items.length
    ? items.map((item) => `
      <article class="bsx-ext ${item.enabled ? "" : "off"}">
        <header>
          <div><b>${esc(item.label || item.id)}</b><br><code>${esc(item.id)}</code> <span class="bsx-tag">${item.builtin ? "内置" : "外部"}</span></div>
          <button class="bsx-btn ${item.enabled ? "" : "primary"}" type="button" data-ext="${esc(item.id)}" data-enabled="${item.enabled ? "1" : "0"}">${item.enabled ? "停用" : "启用"}</button>
        </header>
        <p>${esc(item.description || "")}</p>
        <div class="meta">${(item.endpoints || []).map((endpoint) => `<span class="bsx-tag">${esc(endpoint)}</span>`).join("")}</div>
      </article>`).join("")
    : empty("没有已注册扩展");
  panel.innerHTML = `
    <div class="bsx-detail-head">
      <div><h3>扩展</h3><span class="sub">${esc(String(summary.enabled ?? ""))} 启用 / ${esc(String(summary.total ?? items.length))} 总计 · 改动即时生效</span></div>
      <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="ext-reload">重新扫描 data/extensions</button></div>
    </div>
    <div class="bsx-ext-grid">${cards}</div>`;
}

async function loadExtensions(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取扩展…</div>`;
  extensions.data = await getJSON<ExtensionsData>("api/extensions");
  renderExtensions(panel);
}

function bindExtensions(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "ext-reload") {
      try {
        await postJSON("api/extensions/reload", {});
        await loadExtensions(panel);
        toast("扩展清单已重新扫描");
      } catch (err) {
        toast(errorMessage(err), true);
      }
      return;
    }
    const button = target.closest<HTMLButtonElement>("[data-ext]");
    if (!button || !panel.contains(button)) return;
    const enabled = button.dataset.enabled === "1";
    try {
      await postJSON(`api/extensions/${encodeURIComponent(button.dataset.ext || "")}`, { enabled: !enabled });
      await loadExtensions(panel);
      toast(enabled ? "扩展已停用" : "扩展已启用");
    } catch (err) {
      toast(errorMessage(err), true);
    }
  });
}

// ── 场景状态 ────────────────────────────────────────────────────────
const scene: {
  chats: SceneChatRow[];
  selected: SceneSelection | null;
  data: SceneState | null;
  error: string;
} = { chats: [], selected: null, data: null, error: "" };

function sceneKey(item: SceneChatRow) {
  return `${item.kind}:${item.group_id || item.character_id || item.owner || ""}:${item.chat_id || item.chat}`;
}

function sceneSelection(item: SceneChatRow | undefined | null): SceneSelection | null {
  if (!item) return null;
  return {
    kind: item.kind || "",
    owner: item.group_id || item.character_id || item.owner || "",
    chat: item.chat_id || item.chat || "",
    title: item.title || item.chat_id || item.chat || "",
  };
}

function scenePath(selected: SceneSelection | null, suffix = "") {
  if (!selected) return "";
  if (selected.kind === "group") {
    return `api/groups/${encodeURIComponent(selected.owner)}/chats/${encodeURIComponent(selected.chat)}/state${suffix}`;
  }
  return `api/chats/${encodeURIComponent(selected.owner)}/${encodeURIComponent(selected.chat)}/state${suffix}`;
}

function sceneRows() {
  if (!scene.chats.length) return empty("还没有可编辑的会话，先在舞台里聊一句");
  return scene.chats.map((item) => {
    const owner = item.group_id || item.character_id || "";
    const active = scene.selected && sceneKey(item) === sceneKey(scene.selected);
    return `
      <button class="bsx-row ${active ? "active" : ""}" type="button"
        data-scene-kind="${esc(item.kind)}" data-scene-owner="${esc(owner)}" data-scene-chat="${esc(item.chat_id)}"
        data-scene-title="${esc(item.title || item.chat_id)}">
        <span class="bsx-avatar">${esc(firstChar(item.owner_name || owner))}</span>
        <span class="bsx-row-text"><b>${esc(item.title || item.chat_id)}</b><small>${esc(item.owner_name || owner)} · ${esc(item.chat_id)}</small></span>
      </button>`;
  }).join("");
}

interface BeliefFieldOptions {
  type?: string;
  textarea?: boolean;
}

function beliefField(card: SceneBelief, key: string, label: string, value: unknown, { type = "text", textarea = false }: BeliefFieldOptions = {}) {
  const id = `belief-${key}-${Math.random().toString(36).slice(2, 8)}`;
  const input = textarea
    ? `<textarea id="${id}" data-belief-key="${esc(key)}" rows="2">${esc(value || "")}</textarea>`
    : `<input id="${id}" data-belief-key="${esc(key)}" type="${esc(type)}" value="${esc(value ?? "")}" autocomplete="off" />`;
  return `<div class="bsx-field"><label for="${id}">${esc(label)}</label>${input}</div>`;
}

function beliefCard(belief: SceneBelief = {}) {
  return `
    <article class="bsx-card" data-belief>
      <header><b>角色认知</b><button class="bsx-btn danger" type="button" data-act="belief-del">移除</button></header>
      <div class="bsx-grid">
        ${beliefField(belief, "actor_id", "持有者 id", belief.actor_id)}
        ${beliefField(belief, "target_id", "认知对象 id", belief.target_id)}
        ${beliefField(belief, "attitude", "态度", belief.attitude, { textarea: true })}
        ${beliefField(belief, "trust", "信任 -100…100", belief.trust ?? 0, { type: "number" })}
      </div>
      ${beliefField(belief, "knows", "认为对方知道（逗号分隔）", (belief.knows || []).join("，"))}
      ${beliefField(belief, "notes", "备注", belief.notes, { textarea: true })}
    </article>`;
}

function sceneLedgerCard(data: SceneState) {
  const causal = Array.isArray(data.causal) ? data.causal : [];
  const offscreen = Array.isArray(data.offscreen) ? data.offscreen : [];
  const plans = Array.isArray(data.plans) ? data.plans : [];
  const kindLabel = (beat: SceneCausalBeat) => {
    if (beat.kind === "reaction") return `${beat.from || "?"} → ${beat.to || "?"}`;
    if (beat.source === "director" || beat.kind === "director") return "导演调度";
    return "玩家 → 在场";
  };
  const causalRows = causal.length
    ? causal.slice().reverse().map((beat) => `<li><b>第 ${esc(beat.turn)} 拍</b> <span class="sub">${esc(kindLabel(beat))}</span> · 因：${esc(beat.cause || "—")} → 果：${esc(beat.effect || "未落地")} <span class="sub">${beat.status === "open" ? "待续" : "已闭合"}</span></li>`).join("")
    : `<li class="bsx-note">还没有因果记录；下一拍生成后自动积累。</li>`;
  const offRows = offscreen.length
    ? offscreen.slice().reverse().map((beat) => `<li><b>${esc(beat.name || "?")}</b> · ${esc(beat.action || "—")}${beat.intent ? ` → 打算：${esc(beat.intent)}` : ""}</li>`).join("")
    : `<li class="bsx-note">导演还没有写角色暗线；打开导演后，没开口的角色也会推进自己的事。</li>`;
  const planRows = plans.length
    ? plans.map((plan) => `<li><b>${esc(plan.name || "?")}</b> · 目标：${esc(plan.goal || "—")} · 这一步：${esc(plan.current_step || "—")}${plan.blocker ? ` · 卡点：${esc(plan.blocker)}` : ""} <span class="sub">${esc(plan.status || "active")} · 第 ${esc(plan.updated_turn)} 拍</span></li>`).join("")
    : `<li class="bsx-note">还没有角色计划；导演写出暗线后会自动沉淀。</li>`;
  return `<div class="bsx-card" style="margin-bottom:10px">
    <header><b>因果链 · 暗线 · 计划</b><span class="sub">只读 · 存在聊天 header</span></header>
    <div class="bsx-grid">
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">最近因果</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${causalRows}</ul></div>
      <div><div class="bsx-detail-head"><h3 style="font-size:14px">角色暗线</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${offRows}</ul></div>
      <div style="grid-column:1/-1"><div class="bsx-detail-head"><h3 style="font-size:14px">角色当前计划</h3></div><ul style="margin:6px 0 0;padding-left:18px;line-height:1.7;font-size:12px">${planRows}</ul></div>
    </div>
  </div>`;
}

function sceneDetail() {
  if (!scene.selected) return empty("从左侧选择一个会话");
  if (scene.error) return `<div class="bsx-error">${esc(scene.error)}</div>`;
  if (!scene.data) return `<div class="bsx-loading">读取本场状态…</div>`;
  const value = scene.data.scene || {};
  const day = Number.isFinite(Number(value.day)) && value.day !== null && value.day !== "" ? value.day : "";
  const beliefs = scene.data.beliefs || [];
  return `
    <div class="bsx-detail-head">
      <div><h3>${esc(scene.selected.title || scene.selected.chat)}</h3><span class="sub">${esc(scene.selected.kind === "group" ? "群聊" : "单聊")} · ${esc(scene.selected.owner)} / ${esc(scene.selected.chat)} · 只在生成本场时注入</span></div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="scene-refresh">重新读取</button>
        <button class="bsx-btn" type="button" data-act="scene-extract">从最近对话推断</button>
        <button class="bsx-btn primary" type="button" data-act="scene-save">保存本场状态</button>
      </div>
    </div>
    <div class="bsx-note">场景状态和角色认知存在聊天 header 里，会跟着分支、导出和恢复一起走。角色认知只注入对应角色自己的提示词。</div>
    ${sceneLedgerCard(scene.data)}
    <div class="bsx-card" style="margin-bottom:10px">
      <header><b>场景图</b><button class="bsx-btn" type="button" data-act="scene-image">${value.image_url ? "重新生成" : "按本场状态生成"}</button></header>
      ${value.image_url
        ? `<img src="${esc(assetUrl(value.image_url))}" alt="本场场景图" style="width:100%;border-radius:8px;display:block" />`
        : `<p class="bsx-note" style="margin:0">还没有场景图。生成时会读取故事日、时段、地点、在场、最近事件和补充，不需要再写提示词。</p>`}
    </div>
    <form class="bsx-form" data-scene-form autocomplete="off">
      <div class="bsx-grid">
        ${field("故事日", "scene-day", value.day ?? "", { type: "number" })}
        ${field("时段", "scene-time", value.time_of_day || "", { placeholder: "傍晚 / 深夜 / 清晨" })}
        ${field("地点", "scene-location", value.location || "", { placeholder: "北境旅店 · 二楼" })}
        ${field("在场角色 id（逗号分隔）", "scene-present", (value.present || []).join("，"))}
      </div>
      ${field("最近发生（一行一条）", "scene-events", (value.recent_events || []).join("\n"), { textarea: true, rows: 4 })}
      ${field("补充", "scene-notes", value.notes || "", { textarea: true, rows: 3 })}
      <div class="bsx-detail-head" style="margin:4px 0 0">
        <div><h3 style="font-size:15px">角色认知</h3><span class="sub">每个角色只看得到自己的那一份</span></div>
        <div class="bsx-actions"><button class="bsx-btn" type="button" data-act="belief-add">新增认知</button></div>
      </div>
      <div class="bsx-cards" data-beliefs>${beliefs.length ? beliefs.map(beliefCard).join("") : `<div class="bsx-empty">还没有角色认知</div>`}</div>
    </form>`;
}

function renderScene(panel: HTMLElement) {
  panel.innerHTML = shell({
    kicker: "World · Scene",
    title: "场景状态",
    count: `${scene.chats.length} 个会话`,
    rows: sceneRows(),
    detail: sceneDetail(),
  });
}

async function loadScene(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取会话…</div>`;
  const hits = await getJSON<SceneChatRow[]>("api/chats/recent?limit=100");
  scene.chats = (Array.isArray(hits) ? hits : []).filter((item) => item.kind === "character" || item.kind === "group");
  if (scene.selected) {
    scene.selected = sceneSelection(scene.chats.find((item) => sceneKey(item) === sceneKey(scene.selected!)));
  }
  if (!scene.selected && scene.chats.length) scene.selected = sceneSelection(scene.chats[0]);
  scene.data = null;
  scene.error = "";
  renderScene(panel);
  if (scene.selected) await loadSceneState(panel, scene.selected);
}

async function loadSceneState(panel: HTMLElement, selected: SceneSelection) {
  scene.error = "";
  scene.data = null;
  renderScene(panel);
  try {
    scene.data = await getJSON<SceneState>(scenePath(selected));
  } catch (err) {
    scene.error = errorMessage(err);
  }
  renderScene(panel);
}

function sceneFormValue(form: HTMLElement, name: string) {
  const control = form.querySelector(`[name="${name}"]`);
  return control instanceof HTMLInputElement
    || control instanceof HTMLTextAreaElement
    || control instanceof HTMLSelectElement
    ? control.value.trim()
    : "";
}

function splitList(value: unknown) {
  return String(value || "")
    .split(/[,，、\n]+/)
    .map((item) => item.trim())
    .filter(Boolean);
}

function splitLines(value: unknown) {
  return String(value || "")
    .split(/\n+/)
    .map((item) => item.trim())
    .filter(Boolean);
}

async function saveScene(panel: HTMLElement) {
  const form = panel.querySelector<HTMLFormElement>("[data-scene-form]");
  if (!form || !scene.selected) return false;
  const dayText = sceneFormValue(form, "scene-day");
  const day = dayText === "" ? null : Number(dayText);
  if (day !== null && !Number.isFinite(day)) {
    toast("故事日必须是数字", true);
    return false;
  }
  const beliefs = [...form.querySelectorAll<HTMLElement>("[data-belief]")].map((card) => {
    const get = (key: string) => {
      const control = card.querySelector(`[data-belief-key="${key}"]`);
      return control instanceof HTMLInputElement || control instanceof HTMLTextAreaElement
        ? control.value
        : "";
    };
    const trust = Number(get("trust"));
    return {
      actor_id: String(get("actor_id")).trim(),
      target_id: String(get("target_id")).trim(),
      attitude: String(get("attitude")).trim(),
      trust: Number.isFinite(trust) ? trust : 0,
      knows: splitList(get("knows")),
      notes: String(get("notes")).trim(),
    };
  }).filter((belief) => belief.actor_id && belief.target_id);
  const body = {
    scene: {
      day,
      time_of_day: sceneFormValue(form, "scene-time"),
      location: sceneFormValue(form, "scene-location"),
      present: splitList(sceneFormValue(form, "scene-present")),
      recent_events: splitLines(sceneFormValue(form, "scene-events")),
      notes: sceneFormValue(form, "scene-notes"),
      image_url: scene.data?.scene?.image_url ?? null,
    },
    beliefs,
  };
  try {
    scene.data = await send("PUT", scenePath(scene.selected), body) as SceneState;
    scene.error = "";
    renderScene(panel);
    toast("本场状态已保存");
    return true;
  } catch (err) {
    toast(errorMessage(err), true);
    return false;
  }
}

function bindScene(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const row = target.closest<HTMLElement>("[data-scene-kind]");
    if (row) {
      const kind = row.dataset.sceneKind || "";
      const owner = row.dataset.sceneOwner || "";
      const chat = row.dataset.sceneChat || "";
      const title = row.dataset.sceneTitle || chat;
      scene.selected = { kind, owner, chat, title };
      await loadSceneState(panel, scene.selected);
      return;
    }
    const act = target.closest<HTMLElement>("[data-act]")?.dataset.act;
    if (act === "scene-refresh") {
      if (scene.selected) await loadSceneState(panel, scene.selected);
      return;
    }
    if (act === "belief-add") {
      const list = panel.querySelector<HTMLElement>("[data-beliefs]");
      if (!list) return;
      if (list.querySelector(".bsx-empty")) list.innerHTML = "";
      list.insertAdjacentHTML("beforeend", beliefCard());
      return;
    }
    if (act === "belief-del") {
      target.closest("[data-belief]")?.remove();
      return;
    }
    if (act === "scene-extract") {
      if (!scene.selected) return;
      const button = target.closest<HTMLButtonElement>("[data-act]");
      if (button) button.disabled = true;
      try {
        scene.data = await send("POST", scenePath(scene.selected, "/extract"), { limit: 20 }) as SceneState;
        scene.error = "";
        renderScene(panel);
        toast("已推断，确认后点保存");
      } catch (err) {
        toast(errorMessage(err), true);
      } finally {
        if (button?.isConnected) button.disabled = false;
      }
      return;
    }
    if (act === "scene-image") {
      if (!scene.selected) return;
      const button = target.closest<HTMLButtonElement>("[data-act]");
      if (button) button.disabled = true;
      try {
        if (!(await saveScene(panel))) return;
        toast("正在按本场状态生成场景图…");
        const result = await send("POST", scenePath(scene.selected, "/image"), {}) as { url?: string };
        toast(result.url ? "场景图已生成并写回本场状态" : "场景图已生成");
        await loadSceneState(panel, scene.selected);
      } catch (err) {
        toast(`生成场景图失败：${errorMessage(err)}`, true);
      } finally {
        if (button?.isConnected) button.disabled = false;
      }
      return;
    }
    if (act === "scene-save") {
      await saveScene(panel);
    }
  });
}

// ── 表情差分 ────────────────────────────────────────────────────────
const EXPRESSION_ITEMS = [
  ["neutral", "平静"],
  ["smile", "微笑"],
  ["laugh", "大笑"],
  ["shy", "害羞"],
  ["sad", "难过"],
  ["angry", "生气"],
  ["surprised", "惊讶"],
  ["thinking", "思考"],
  ["sleepy", "困倦"],
  ["smug", "得意"],
];

const EXPRESSION_DEFAULT_PALETTE: Record<string, string> = {
  hair: "#f2a7c3",
  eye: "#6ec8ff",
  skin: "#ffe6d8",
  outfit: "#3a3f5c",
  accent: "#ff7aa2",
};

interface ExpressionDisplayItem extends Omit<ExpressionItem, "url"> {
  emotion: string;
  label?: string;
  source?: string;
  url?: string | null;
}

const expression: {
  sets: ExpressionSetRecord[];
  cards: ExpressionCard[];
  selectedId: string;
  imageReady: boolean;
  imageModel: string;
  busy: boolean;
  error: string;
  notice: string;
} = {
  sets: [],
  cards: [],
  selectedId: "",
  imageReady: false,
  imageModel: "",
  busy: false,
  error: "",
  notice: "",
};

function expressionPath(id: string, suffix = "") {
  return `api/characters/${encodeURIComponent(id)}/expressions${suffix}`;
}

function expressionCurrentSet() {
  return expression.sets.find((item) => item.character_id === expression.selectedId) || null;
}

function expressionCurrentCard() {
  return expression.cards.find((item) => item.id === expression.selectedId) || null;
}

function expressionGeneratedCount(set: ExpressionSetRecord | null | undefined) {
  return (set?.items || []).filter((item) => item.url).length;
}

function safeColor(value: unknown, fallback: string) {
  return /^#[0-9a-fA-F]{6}$/.test(String(value || "")) ? String(value) : fallback;
}

function expressionRows() {
  if (!expression.cards.length) return `<div class="bsx-empty">还没有角色，先去角色库建一个。</div>`;
  return expression.cards.map((card) => {
    const set = expression.sets.find((item) => item.character_id === card.id);
    const count = expressionGeneratedCount(set);
    return `
      <button class="bsx-row ${card.id === expression.selectedId ? "active" : ""}" type="button" data-expression-id="${esc(card.id)}">
        <span class="bsx-avatar">${esc((card.name || "角").slice(0, 1))}</span>
        <span class="bsx-row-text"><b>${esc(card.name || card.id)}</b><small>${count}/10 张表情</small></span>
      </button>`;
  }).join("");
}

function expressionPalette(set: ExpressionSetRecord | null) {
  const palette: Record<string, string> = { ...EXPRESSION_DEFAULT_PALETTE, ...(set?.palette || {}) };
  const color = (key: string, label: string) => `
    <label class="expr-color">
      <span>${label}</span>
      <input type="color" data-palette="${key}" value="${safeColor(palette[key], EXPRESSION_DEFAULT_PALETTE[key])}">
      <code>${esc(safeColor(palette[key], EXPRESSION_DEFAULT_PALETTE[key]))}</code>
    </label>`;
  return `
    <div class="expr-palette">
      ${color("hair", "发色")}
      ${color("eye", "瞳色")}
      ${color("skin", "肤色")}
      ${color("outfit", "衣服")}
      ${color("accent", "点缀")}
      <label class="expr-color">
        <span>发型</span>
        <select data-hair-style>
          ${["bob", "long", "twin"].map((style) => `<option value="${style}" ${set?.hair_style === style ? "selected" : ""}>${style === "bob" ? "短发" : style === "long" ? "长发" : "双马尾"}</option>`).join("")}
        </select>
        <code>SVG 同款</code>
      </label>
    </div>`;
}

function expressionCard(item: ExpressionDisplayItem, card: ExpressionCard) {
  const emotion = item.emotion;
  const label = item.label || EXPRESSION_ITEMS.find(([key]) => key === emotion)?.[1] || emotion;
  const url = item.url ? assetUrl(item.url) : "";
  return `
    <article class="expr-card ${expression.busy ? "busy" : ""}" data-emotion="${emotion}">
      <div class="expr-thumb">
        ${url ? `<img src="${esc(url)}" alt="${esc(label)}">` : `<span>未生成</span>`}
        <em>${esc(label)}</em>
      </div>
      <div class="expr-meta"><b>${esc(label)}</b><small>${esc(emotion)}${item.source ? ` · ${esc(item.source)}` : ""}</small></div>
      <div class="expr-actions">
        <button type="button" data-act="expr-one-svg" ${expression.busy ? "disabled" : ""}>SVG</button>
        <button type="button" data-act="expr-one-image" ${expression.busy || !expression.imageReady ? "disabled" : ""}>模型</button>
        <button type="button" data-act="expr-upload" ${expression.busy ? "disabled" : ""}>上传</button>
        ${url ? `<button type="button" data-act="expr-clear" ${expression.busy ? "disabled" : ""}>清空</button>` : ""}
      </div>
      <input type="file" data-expr-file accept="image/png,image/jpeg,image/webp" hidden>
    </article>`;
}

function expressionDetail() {
  const card = expressionCurrentCard();
  const set = expressionCurrentSet();
  if (!card) return `<div class="bsx-empty">左侧选一个角色，开始做表情差分。</div>`;
  const byEmotion = new Map((set?.items || []).map((item) => [item.emotion || "", item]));
  const items: ExpressionDisplayItem[] = EXPRESSION_ITEMS.map(([emotion, label]) => {
    const existing = byEmotion.get(emotion);
    return existing ? { ...existing, emotion, label: String(existing.label || label) } : { emotion, label, url: null };
  });
  const generated = expressionGeneratedCount(set);
  return `
    <div class="bsx-detail-head">
      <div>
        <h3>${esc(card.name || card.id)}</h3>
        <span class="sub">${generated}/10 张 · ${expression.imageReady ? `生图服务 ${esc(expression.imageModel || "已配置")}` : "未配置图像服务，当前只用代码 SVG"}</span>
      </div>
      <div class="bsx-actions">
        <button class="bsx-btn" type="button" data-act="expr-save" ${expression.busy ? "disabled" : ""}>保存配色</button>
        <button class="bsx-btn primary" type="button" data-act="expr-missing" ${expression.busy ? "disabled" : ""}>补齐 SVG</button>
        <button class="bsx-btn" type="button" data-act="expr-redraw" ${expression.busy ? "disabled" : ""}>重绘 SVG</button>
        <button class="bsx-btn" type="button" data-act="expr-image" ${expression.busy || !expression.imageReady ? "disabled" : ""}>模型补缺</button>
      </div>
    </div>
    ${expression.error ? `<div class="bsx-error" style="margin-bottom:10px">${esc(expression.error)}</div>` : ""}
    ${expression.busy ? `<div class="expr-busy">正在生成，十张图会逐张落盘，不要关页面。</div>` : ""}
    <div class="bsx-note">
      默认走自建 SVG 工作流：不依赖模型、十张图同一套发型与配色，适合先把角色立住。
      配了 OpenAI 兼容生图端点后，可逐张“模型”重绘；重绘结果会替换该情绪，失败不会清掉旧图。
    </div>
    <form data-expr-palette autocomplete="off">${expressionPalette(set)}</form>
    <div class="expr-grid">${items.map((item) => expressionCard(item, card)).join("")}</div>`;
}

function renderExpressions(panel: HTMLElement) {
  panel.innerHTML = shell({
    kicker: "People · Expressions",
    title: "表情差分",
    count: `${expression.cards.length} 个角色`,
    rows: expressionRows(),
    detail: expressionDetail(),
  });
}

async function loadExpressionAdmin(panel: HTMLElement) {
  panel.innerHTML = `<div class="bsx-loading">读取表情集…</div>`;
  expression.error = "";
  expression.notice = "";
  try {
    const [sets, cards, settings] = await Promise.all([
      getJSON<ExpressionSetRecord[]>("api/expressions"),
      getJSON<CharacterCard[]>("api/characters"),
      getJSON<{ services?: { image?: boolean; image_model?: string } }>("api/settings").catch(() => null),
    ]);
    expression.sets = Array.isArray(sets) ? sets : [];
    expression.cards = Array.isArray(cards) ? cards : [];
    expression.imageReady = Boolean(settings?.services?.image);
    expression.imageModel = settings?.services?.image_model || "";
    if (!expression.cards.some((card) => card.id === expression.selectedId)) {
      expression.selectedId = expression.cards[0]?.id || "";
    }
  } catch (err) {
    expression.error = errorMessage(err);
    panel.innerHTML = errorBox(err);
    return;
  }
  renderExpressions(panel);
}

function collectExpressionStyle(panel: HTMLElement) {
  const set = expressionCurrentSet();
  const palette: Record<string, string> = {};
  panel.querySelectorAll<HTMLInputElement>("[data-palette]").forEach((input) => {
    const key = input.dataset.palette;
    if (key) palette[key] = input.value;
  });
  return {
    palette: { ...EXPRESSION_DEFAULT_PALETTE, ...(set?.palette || {}), ...palette },
    hair_style: textValue(panel, "[data-hair-style]") || set?.hair_style || "bob",
  };
}

function cacheExpressionSet(set: ExpressionSetRecord | null) {
  if (!set?.character_id) return;
  const index = expression.sets.findIndex((item) => item.character_id === set.character_id);
  if (index >= 0) expression.sets[index] = set;
  else expression.sets.push(set);
}

function broadcastExpressions() {
  window.dispatchEvent(new CustomEvent("dimworld:expressions-changed"));
}

async function saveExpressionPalette(panel: HTMLElement) {
  const set = expressionCurrentSet();
  if (!set || expression.busy) return;
  const characterId = set.character_id;
  if (!characterId) return;
  const style = collectExpressionStyle(panel);
  expression.busy = true;
  renderExpressions(panel);
  try {
    // 只改配色时先取当前表情集，避免用页面上的旧 URL 覆盖刚生成的新图。
    const fresh = await getJSON<ExpressionSetRecord>(expressionPath(characterId));
    const saved = await send("PUT", expressionPath(characterId), {
      palette: style.palette,
      hair_style: style.hair_style,
      items: fresh.items || [],
    }) as ExpressionSetRecord;
    cacheExpressionSet(saved);
    expression.notice = "配色已保存";
    expression.error = "";
    broadcastExpressions();
    toast("配色已保存");
  } catch (err) {
    expression.error = errorMessage(err);
    toast(expression.error, true);
  } finally {
    expression.busy = false;
    if (panel.isConnected) renderExpressions(panel);
  }
}

async function generateExpressions(panel: HTMLElement, payload: ExpressionGeneratePayload, successText: string) {
  const set = expressionCurrentSet();
  if (!set || expression.busy) return;
  const characterId = set.character_id;
  if (!characterId) return;
  const style = collectExpressionStyle(panel);
  expression.busy = true;
  expression.error = "";
  renderExpressions(panel);
  try {
    const result = await send("POST", expressionPath(characterId, "/generate"), {
      ...payload,
      ...style,
    }) as ExpressionSetRecord;
    cacheExpressionSet(result);
    expression.notice = successText;
    broadcastExpressions();
    toast(successText);
  } catch (err) {
    expression.error = errorMessage(err);
    toast(expression.error, true);
  } finally {
    expression.busy = false;
    if (panel.isConnected) renderExpressions(panel);
  }
}

async function clearExpression(panel: HTMLElement, emotion: string | undefined) {
  const set = expressionCurrentSet();
  if (!set || expression.busy || !emotion) return;
  const characterId = set.character_id;
  if (!characterId) return;
  expression.busy = true;
  expression.error = "";
  renderExpressions(panel);
  try {
    const saved = await send("DELETE", expressionPath(characterId, `/${encodeURIComponent(emotion)}`)) as ExpressionSetRecord;
    cacheExpressionSet(saved);
    expression.notice = "已清空";
    broadcastExpressions();
    toast("已清空该表情");
  } catch (err) {
    expression.error = errorMessage(err);
    toast(expression.error, true);
  } finally {
    expression.busy = false;
    if (panel.isConnected) renderExpressions(panel);
  }
}

async function uploadExpression(panel: HTMLElement, emotion: string | undefined, file: File) {
  const set = expressionCurrentSet();
  if (!set || !emotion || expression.busy) return;
  const characterId = set.character_id;
  if (!characterId) return;
  if (file.size > 8 * 1024 * 1024) {
    toast("图片不能超过 8 MB", true);
    return;
  }
  if (!["image/png", "image/jpeg", "image/webp"].includes(file.type)) {
    toast("只支持 PNG / JPEG / WebP，SVG 请用代码生成", true);
    return;
  }
  expression.busy = true;
  expression.error = "";
  renderExpressions(panel);
  try {
    const res = await fetch(apiUrl(expressionPath(characterId, `/${encodeURIComponent(emotion)}/upload`)), withToken({
      method: "POST",
      headers: { "content-type": file.type },
      body: file,
    }));
    if (!res.ok) {
      let message = `${res.status} ${res.statusText}`;
      try {
        const data = (await res.json()) as { error?: string };
        message = data.error || message;
      } catch {}
      throw new Error(message);
    }
    cacheExpressionSet(await res.json() as ExpressionSetRecord);
    expression.notice = "上传完成";
    broadcastExpressions();
    toast("上传完成");
  } catch (err) {
    expression.error = errorMessage(err);
    toast(expression.error, true);
  } finally {
    expression.busy = false;
    if (panel.isConnected) renderExpressions(panel);
  }
}

function bindExpressions(panel: HTMLElement) {
  if (panel.dataset.bound) return;
  panel.dataset.bound = "1";
  panel.addEventListener("submit", (event: SubmitEvent) => event.preventDefault());
  panel.addEventListener("click", async (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    const row = target.closest<HTMLElement>("[data-expression-id]");
    if (row) {
      if (expression.busy) {
        toast("正在生成，稍等再切角色", true);
        return;
      }
      expression.selectedId = row.dataset.expressionId || "";
      expression.error = "";
      expression.notice = "";
      renderExpressions(panel);
      return;
    }
    const button = target.closest<HTMLElement>("[data-act]");
    const act = button?.dataset.act;
    if (!act) return;
    if (act === "expr-save") {
      await saveExpressionPalette(panel);
      return;
    }
    if (act === "expr-missing") {
      await generateExpressions(panel, { engine: "svg", overwrite: false }, "已补齐缺失的 SVG 表情");
      return;
    }
    if (act === "expr-redraw") {
      await generateExpressions(panel, { engine: "svg", overwrite: true }, "十张 SVG 已重绘");
      return;
    }
    if (act === "expr-image") {
      await generateExpressions(panel, { engine: "image", overwrite: false }, "模型已补齐缺失表情");
      return;
    }
    const card = target.closest<HTMLElement>("[data-emotion]");
    const emotion = card?.dataset.emotion;
    if (act === "expr-one-svg") {
      await generateExpressions(panel, { engine: "svg", overwrite: true, emotions: [emotion] }, "该表情已用 SVG 重绘");
      return;
    }
    if (act === "expr-one-image") {
      await generateExpressions(panel, { engine: "image", overwrite: true, emotions: [emotion] }, "该表情已用模型重绘");
      return;
    }
    if (act === "expr-upload") {
      card?.querySelector<HTMLElement>("[data-expr-file]")?.click();
      return;
    }
    if (act === "expr-clear") {
      await clearExpression(panel, emotion);
    }
  });
  panel.addEventListener("change", async (event: Event) => {
    const input = (event.target as HTMLElement).closest<HTMLInputElement>("[data-expr-file]");
    if (!input) return;
    const card = input.closest<HTMLElement>("[data-emotion]");
    const file = input.files?.[0];
    input.value = "";
    if (file && card) await uploadExpression(panel, card.dataset.emotion, file);
  });
}

// ── 外壳 ────────────────────────────────────────────────────────────
const panelsOf = (root: HTMLElement): Record<string, HTMLElement | null> => ({
  characters: root.querySelector("#panel-characters"),
  expressions: root.querySelector("#panel-expressions"),
  worlds: root.querySelector("#panel-worlds"),
  memory: root.querySelector("#panel-memory"),
  scene: root.querySelector("#panel-scene"),
  presets: root.querySelector("#panel-presets"),
  groups: root.querySelector("#panel-groups"),
  actions: root.querySelector("#panel-actions"),
  extensions: root.querySelector("#panel-extensions"),
});

const loaders: Record<string, (panel: HTMLElement) => Promise<void> | void> = {
  characters: loadCharacters,
  expressions: loadExpressionAdmin,
  worlds: loadWorlds,
  memory: loadMemory,
  scene: loadScene,
  presets: loadPresets,
  groups: loadGroups,
  actions: loadActions,
  extensions: loadExtensions,
};

const binders: Record<string, (panel: HTMLElement) => void> = {
  characters: bindCharacters,
  expressions: bindExpressions,
  worlds: bindWorlds,
  memory: bindMemory,
  scene: bindScene,
  presets: bindPresets,
  groups: bindGroups,
  actions: bindActions,
  extensions: bindExtensions,
};

export function mountBackstage(
  root: HTMLElement,
  { tab = "characters", onTabChange }: { tab?: string; onTabChange?: (tab: string) => void } = {},
) {
  if (!root) throw new Error("mountBackstage: root is required");
  ensureStyles();
  const panels = panelsOf(root);
  for (const [name, panel] of Object.entries(panels)) {
    if (!panel) throw new Error(`mountBackstage: missing panel-${name}`);
    binders[name](panel);
  }
  const state: { tab: string } = { tab: panels[tab] ? tab : "characters" };

  function setTab(next: string) {
    const active = panels[next] ? next : "characters";
    state.tab = active;
    const panel = panels[active];
    if (!panel) return active;
    root.querySelectorAll<HTMLElement>("[data-tab]").forEach((button) => {
      button.classList.toggle("active", button.dataset.tab === active);
    });
    Object.entries(panels).forEach(([name, item]) => {
      if (item) item.hidden = name !== active;
    });
    const label = root.querySelector(`[data-tab="${active}"] span`)?.textContent?.trim()
      || root.querySelector(`[data-tab="${active}"]`)?.textContent?.trim()
      || "";
    const crumb = root.querySelector("#crumb");
    if (crumb) crumb.textContent = label;
    onTabChange?.(active);
    Promise.resolve(loaders[active](panel)).catch((err) => {
      panel.innerHTML = errorBox(err);
      toast(errorMessage(err), true);
    });
    return active;
  }

  root.querySelectorAll<HTMLElement>("[data-tab]").forEach((button) => {
    button.addEventListener("click", () => setTab(button.dataset.tab || ""));
  });

  getJSON<{ model?: string; data_dir?: string }>("api/server").then((info) => {
    const model = root.querySelector("#serverModel");
    const data = root.querySelector("#serverData");
    if (model) model.textContent = info.model || "—";
    if (data) data.textContent = info.data_dir || "—";
  }).catch((err) => console.warn("后台 server 信息读取失败", err));

  getJSON<{ provider?: string; api_base?: string; services?: { embedding_model?: string } }>("api/settings").then((settings) => {
    const provider = root.querySelector("#providerName");
    const tokenizer = root.querySelector("#tokenizerName");
    if (provider) provider.textContent = providerDisplayName(settings.provider, settings.api_base);
    if (tokenizer) tokenizer.textContent = settings.services?.embedding_model || "hash";
  }).catch((err) => console.warn("后台 settings 信息读取失败", err));

  setTab(state.tab);
  return {
    setTab,
    getTab: () => state.tab,
    reload: () => {
      const panel = panels[state.tab];
      return panel ? loaders[state.tab](panel) : Promise.resolve();
    },
  };
}
