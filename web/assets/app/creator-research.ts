// 工作台 · 驻团设定师：联网考证（抓信源 → 摘要 → 存成笔记）。
//
// 考证自己的请求序号、已抓页面、已存集合都跟着这个模块走。

import { errorMessage, escapeAttr, escapeHtml, postJSON, toast } from "./api.ts";
import { $ } from "./dom.ts";
import type { ResearchPage, ResearchResult } from "./creator-types.ts";
// setBusy 留在 creator.ts（它要读当前类型），此处只是调用方；运行时循环依赖安全。
import { setBusy } from "./creator.ts";

let researchQuery = "";
let researchResults: ResearchResult[] = [];
const researchFetched = new Map<string, ResearchPage>();
const researchSaved = new Set<string>();
let researchRequestSeq = 0;

export function isResearchUrl(value: unknown) {
  return /^https?:\/\/\S+$/i.test(String(value || "").trim());
}

export function researchHost(url: string) {
  try {
    return new URL(url).hostname.replace(/^www\./i, "");
  } catch {
    return String(url || "");
  }
}

export function renderResearchHome() {
  const thread = $("#researchThread");
  if (!thread) return;
  thread.innerHTML = `<div class="research-home">
    <div class="novel-section-head">设定考证<span>公开网页 · 来源可追溯</span></div>
    <p class="creator-note">查人物、地点、年代、术语和背景资料。网页只作参考，不会自动写入世界书；觉得有用再点「存为笔记」。</p>
    <div class="research-status" id="researchStatus">输入关键词，或粘贴一个公开网址。Ctrl+Enter 开始。</div>
    <div class="research-results" id="researchResults"></div>
  </div>`;
  thread.dataset.ready = "1";
}

export function researchCardHtml(item: ResearchResult, index: number) {
  const url = String(item?.url || "");
  const title = String(item?.title || researchHost(url) || "未命名来源");
  const snippet = String(item?.snippet || "").trim();
  const fetched = researchFetched.get(url);
  const saved = researchSaved.has(url);
  const body = fetched
    ? `<div class="research-body">${escapeHtml(String(fetched.text || "").slice(0, 6000))}${fetched.truncated ? '<div class="research-more">正文已截断，可在来源页继续读。</div>' : ""}</div>`
    : "";
  return `<article class="research-source" data-research-index="${index}">
    <div class="research-source-head"><b>${escapeHtml(title)}</b><span>${escapeHtml(researchHost(url))}</span></div>
    <div class="research-url">${escapeHtml(url)}</div>
    ${snippet ? `<p class="research-snippet">${escapeHtml(snippet)}</p>` : ""}
    ${body}
    <div class="research-actions">
      <button class="continue-btn" type="button" data-research-fetch="${index}"${fetched ? " disabled" : ""}>${fetched ? "已读正文" : "读正文"}</button>
      <button class="continue-btn" type="button" data-research-note="${index}"${saved ? " disabled" : ""}>${saved ? "已存为笔记" : "存为笔记"}</button>
      <a class="research-open" href="${escapeAttr(url)}" target="_blank" rel="noopener noreferrer">打开来源</a>
    </div>
  </article>`;
}

export function renderResearchResults(status = "", failed = false) {
  const thread = $("#researchThread");
  if (!thread) return;
  if (!thread.querySelector(".research-home")) renderResearchHome();
  const statusEl = $("#researchStatus");
  if (statusEl) {
    statusEl.textContent = status || "输入关键词，或粘贴一个公开网址。Ctrl+Enter 开始。";
    statusEl.classList.toggle("is-error", failed);
  }
  const resultsEl = $("#researchResults");
  if (!resultsEl) return;
  resultsEl.innerHTML = researchResults.length
    ? researchResults.map((item, index) => researchCardHtml(item, index)).join("")
    : `<div class="research-empty">${failed ? "这次没有拿到可用结果；换关键词，或直接粘贴一个公开网址。" : "还没有结果。"}</div>`;
}

export async function fetchResearchSource(index: number, options: { silent?: boolean } = {}) {
  const item = researchResults[index];
  if (!item?.url) return;
  const requestSeq = researchRequestSeq;
  const button = $("#researchThread")?.querySelector<HTMLButtonElement>(`[data-research-fetch="${index}"]`);
  if (button) {
    button.disabled = true;
    button.textContent = "读取…";
  }
  try {
    const fetched = await postJSON("api/creator/research/fetch", {
      url: item.url,
      max_chars: 20000,
    });
    if (requestSeq !== researchRequestSeq) return;
    researchFetched.set(item.url, fetched);
    renderResearchResults(`${options.silent ? "已读取网址" : "已读取正文"} · ${researchHost(item.url)}`);
  } catch (err: unknown) {
    if (requestSeq !== researchRequestSeq) return;
    renderResearchResults(`读正文失败：${errorMessage(err)}`, true);
    if (!options.silent) toast(`读正文失败：${errorMessage(err)}`, true);
  }
}

export async function runResearch(raw: unknown) {
  const query = String(raw || "").trim();
  if (!query) {
    $("#creatorBrief")?.focus();
    toast("先输入关键词或公开网址", true);
    return;
  }
  if (query.length > 300) {
    toast("关键词最多 300 字", true);
    return;
  }
  const requestSeq = ++researchRequestSeq;
  researchQuery = query;
  researchResults = [];
  researchFetched.clear();
  researchSaved.clear();
  renderResearchHome();
  setBusy(true);
  try {
    if (isResearchUrl(query)) {
      researchResults = [
        {
          title: researchHost(query),
          url: query,
          snippet: "直接读取的公开网页",
        },
      ];
      renderResearchResults("正在读取网址…");
      await fetchResearchSource(0, { silent: true });
    } else {
      renderResearchResults("正在查公开网页…");
      const response = await postJSON("api/creator/research/search", {
        query,
        limit: 8,
      });
      if (requestSeq !== researchRequestSeq) return;
      researchResults = Array.isArray(response?.results) ? response.results : [];
      renderResearchResults(`找到 ${researchResults.length} 条 · 来源可追溯，内容只作参考`);
    }
  } catch (err: unknown) {
    if (requestSeq !== researchRequestSeq) return;
    renderResearchResults(`查资料失败：${errorMessage(err)}`, true);
    toast(`查资料失败：${errorMessage(err)}`, true);
  } finally {
    if (requestSeq === researchRequestSeq) setBusy(false);
  }
}

export async function saveResearchNote(index: number, button: HTMLButtonElement) {
  const item = researchResults[index];
  if (!item?.url) return;
  const requestSeq = researchRequestSeq;
  const fetched = researchFetched.get(item.url);
  const excerpt = String(fetched?.text || item.snippet || "").trim();
  if (!excerpt) {
    toast("这条来源还没有正文或摘要；先点「读正文」再存", true);
    return;
  }
  if (button) {
    button.disabled = true;
    button.textContent = "保存中…";
  }
  try {
    const saved = await postJSON("api/creator/research/note", {
      title: isResearchUrl(researchQuery) ? researchHost(item.url) : researchQuery || item.title || researchHost(item.url),
      query: researchQuery,
      source_url: item.url,
      source_title: item.title || "",
      excerpt,
    });
    document.dispatchEvent(new CustomEvent("dimworld:agent-drafts-changed"));
    toast(`已存为笔记：${saved.path || "research/"}`);
    if (requestSeq !== researchRequestSeq) return;
    researchSaved.add(item.url);
    renderResearchResults(`已存到草稿箱：${saved.path || "research/"}`);
  } catch (err: unknown) {
    if (button) {
      button.disabled = false;
      button.textContent = "存为笔记";
    }
    toast(`存笔记失败：${errorMessage(err)}`, true);
  }
}


