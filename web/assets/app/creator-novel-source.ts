// 驻团设定师 · 小说章节来源：整本索引、章节载入、文件选择与清空。
import { errorMessage, getJSON, html, postJSON, toast, trustedHtml } from "./api.ts";
import { $ } from "./dom.ts";
import { novelBookIndexHtml } from "./creator-novel-view.ts";

export function createCreatorNovelSource() {
  let novelText = "";
  let novelName = "";
async function indexNovelBook() {
  const text = novelText.trim();
  if (text.length < 200) {
    toast("先选择或粘贴小说正文，至少 200 字", true);
    return;
  }
  const title = novelName || String($("#creatorBrief")?.value || "").trim() || "未命名小说";
  const thread = $("#creatorThread");
  const button = $("#creatorNovelIndex") as HTMLButtonElement | null;
  if (button) button.disabled = true;
  if (thread) thread.innerHTML = html`<div class="draft-raw">正在拆章并建立原文索引…</div>`;
  try {
    const result = await postJSON("api/creator/novel/books/index", { title, novel: novelText });
    if (thread) thread.innerHTML = trustedHtml(novelBookIndexHtml(result));
    const meta = $("#creatorNovelMeta");
    if (meta) meta.textContent = `${title} · ${novelText.length} 字 · 已索引 ${result.chapter_count || 0} 章`;
    toast(`已索引 ${result.chapter_count || 0} 章，可点章节载入拆解或全文搜索`);
  } catch (err: unknown) {
    if (thread) thread.innerHTML = html`<div class="draft-raw">整本索引失败：${errorMessage(err)}</div>`;
    toast(`整本索引失败：${errorMessage(err)}`, true);
  } finally {
    if (button) button.disabled = false;
  }
}

async function openNovelSource(hash: string) {
  if (!hash) return;
  try {
    const source = await getJSON(`api/creator/novel/sources/${encodeURIComponent(hash)}`);
    const content = String(source.content || "").replace(/\r\n/g, "\n");
    if (!content.trim()) throw new Error("章节正文为空");
    if (content.length > 30000) throw new Error("这一章超过 3 万字，请重新建立整本索引后再选章");
    novelText = content;
    novelName = String(source.chapter_title || source.title || "小说章节");
    const meta = $("#creatorNovelMeta");
    if (meta) {
      meta.textContent = `${novelName} · ${novelText.length} 字${source.chapter_index ? ` · 第 ${source.chapter_index} 章` : ""}`;
      meta.classList.add("ready");
    }
    const brief = $("#creatorBrief");
    if (brief && !brief.value.trim()) brief.value = novelName;
    toast(`已载入「${novelName}」，点「拆这一章」开始拆解`);
  } catch (err: unknown) {
    toast(`载入章节失败：${errorMessage(err)}`, true);
  }
}

function setNovelFile(file: File) {
  if (!file) return;
  if (file.size > 8 * 1024 * 1024) {
    toast("文件太大：单次导入请控制在 8 MB 以内", true);
    return;
  }
  const reader = new FileReader();
  reader.onload = () => {
    novelText = String(reader.result || "").replace(/\r\n/g, "\n");
    if (novelText.length > 2000000) {
      novelText = "";
      const meta = $("#creatorNovelMeta");
      if (meta) meta.textContent = "整本超过 200 万字，请按卷拆成多个文件";
      toast("整本超过 200 万字，请按卷拆成多个文件", true);
      return;
    }
    novelName = file.name.replace(/\.(txt|md|markdown)$/i, "") || "小说章节";
    const meta = $("#creatorNovelMeta");
    if (meta) {
      meta.textContent = novelText.length > 30000
        ? `${file.name} · ${novelText.length} 字 · 点「整本索引」拆章`
        : `${file.name} · ${novelText.length} 字`;
      meta.classList.add("ready");
    }
    const brief = $("#creatorBrief");
    if (brief && !brief.value.trim()) brief.value = novelName;
    toast(`已载入：${file.name}`);
  };
  reader.onerror = () => toast("文件读取失败，换一个 UTF-8 的 TXT/MD 再试", true);
  reader.readAsText(file, "utf-8");
}

function clearNovelFile() {
  novelText = "";
  novelName = "";
  const input = $("#creatorNovelFile");
  if (input) input.value = "";
  const meta = $("#creatorNovelMeta");
  if (meta) {
    meta.textContent = "TXT / MD · 单章 3 万字以内 · 整本可索引";
    meta.classList.remove("ready");
  }
}


  return { indexNovelBook, openNovelSource, setNovelFile, clearNovelFile, getNovelText: () => novelText, getNovelName: () => novelName };
}