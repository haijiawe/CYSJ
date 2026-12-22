// Agent 值守 · 任务回答的轻量 Markdown 渲染。
// 只生成 DOM 节点并全部使用 textContent，不拼接 innerHTML。
export function node<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = "",
  text = "",
): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  if (className) element.className = className;
  if (text) element.textContent = text;
  return element;
}


function appendInline(parent: HTMLElement, text: string): void {
  const pattern = /(\*\*[^*]+\*\*|`[^`]+`)/g;
  let last = 0;
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(text))) {
    if (match.index > last) parent.append(document.createTextNode(text.slice(last, match.index)));
    const token = match[0];
    if (token.startsWith("**")) {
      parent.append(node("strong", "", token.slice(2, -2)));
    } else {
      parent.append(node("code", "", token.slice(1, -1)));
    }
    last = match.index + token.length;
  }
  if (last < text.length) parent.append(document.createTextNode(text.slice(last)));
}

function isTableSeparator(line: string): boolean {
  return /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)+\|?\s*$/.test(line);
}

function tableCells(line: string): string[] {
  return line.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((cell) => cell.trim());
}

export function renderAnswer(container: HTMLElement, text: string): void {
  container.replaceChildren();
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  let paragraph: string[] = [];
  let list: HTMLUListElement | HTMLOListElement | null = null;
  let listType: "ul" | "ol" | null = null;

  const flushParagraph = () => {
    if (!paragraph.length) return;
    const p = node("p", "watch-rich-p");
    appendInline(p, paragraph.join(" "));
    container.append(p);
    paragraph = [];
  };
  const flushList = () => {
    if (!list) return;
    container.append(list);
    list = null;
    listType = null;
  };
  const flush = () => {
    flushParagraph();
    flushList();
  };

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i].trim();
    if (!line) {
      flush();
      continue;
    }

    if (line.includes("|") && i + 1 < lines.length && isTableSeparator(lines[i + 1])) {
      flush();
      const wrap = node("div", "watch-table-wrap");
      const table = node("table", "watch-table");
      const head = node("thead");
      const headRow = node("tr");
      for (const cell of tableCells(line)) {
        const th = node("th", "", "");
        appendInline(th, cell);
        headRow.append(th);
      }
      head.append(headRow);
      table.append(head);
      const body = node("tbody");
      i += 2;
      while (i < lines.length && lines[i].includes("|") && lines[i].trim()) {
        const row = node("tr");
        for (const cell of tableCells(lines[i])) {
          const td = node("td", "", "");
          appendInline(td, cell);
          row.append(td);
        }
        body.append(row);
        i += 1;
      }
      i -= 1;
      table.append(body);
      wrap.append(table);
      container.append(wrap);
      continue;
    }

    const heading = line.match(/^(#{1,4})\s+(.+)$/);
    if (heading) {
      flush();
      const h = node("h4", "watch-rich-h");
      h.dataset.level = String(heading[1].length);
      appendInline(h, heading[2]);
      container.append(h);
      continue;
    }

    const bullet = line.match(/^[-*]\s+(.+)$/);
    if (bullet) {
      flushParagraph();
      if (listType !== "ul") {
        flushList();
        list = node("ul", "watch-rich-list");
        listType = "ul";
      }
      const li = node("li");
      appendInline(li, bullet[1]);
      list!.append(li);
      continue;
    }

    const ordered = line.match(/^\d+[.)]\s+(.+)$/);
    if (ordered) {
      flushParagraph();
      if (listType !== "ol") {
        flushList();
        list = node("ol", "watch-rich-list watch-rich-list-ordered");
        listType = "ol";
      }
      const li = node("li");
      appendInline(li, ordered[1]);
      list!.append(li);
      continue;
    }

    if (line.startsWith(">")) {
      flush();
      const quote = node("p", "watch-rich-quote");
      appendInline(quote, line.replace(/^>\s?/, ""));
      container.append(quote);
      continue;
    }

    flushList();
    paragraph.push(line);
  }
  flush();
}


