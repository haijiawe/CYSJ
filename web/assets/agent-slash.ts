// 斜杠命令与输入框的 `/` 指令台：命令表、参数提示与执行入口。
import { apiUrl, toast } from "./shared.ts";
import { $, el } from "./agent-shell.ts";
import { state } from "./agent-state.ts";
import { cycleTheme, THEMES } from "./theme.ts";
import { openModelMenu } from "./agent-models.ts";
import { openTeamDialog } from "./agent-roles.ts";

// 主模块注入的动作：命令台要能开设置、换会话、发消息，但不该反向依赖 agent.ts。
export const slashHooks = {
  cancelRun: () => {},
  focusComposer: () => {},
  isCoarsePointer: () => false,
  openSettings: (_section: string) => {},
  setBrowserDock: (_open: boolean, _options?: { focus?: boolean }) => {},
  setComposerText: (_text: string) => {},
  startNewChat: () => {},
};

// 安装完成后由 installSlashCommands 赋值；主模块通过 live binding 调用。
export let syncSlashMenu: () => void = () => {};
export let takeSlashCommand: (text: string) => boolean = () => false;
export let toggleSlashMenu: () => void = () => {};
/* ── 输入框的 `/` 指令台 ─────────────────────────────────
 *
 * 不是塞给模型的咒语，是工作台自己的捷径：敲 `/` 就地跳面板、改状态、铺底稿，
 * 不必再去顶栏翻按钮。中英文都能匹配（`/停` 与 `/stop` 是同一个）；
 * 参数按「命令 空格 内容」走，只有铺底稿型的命令会改写输入框，其余立刻执行。
 */

export type SlashCommand = {
  id: string;
  word: string;
  label: string;
  hint: string;
  words: string[];
  run?: () => void;
  text?: (arg: string) => string;
};

export function installSlashCommands(): void {
  const root = $("composerSlash");
  const list = $("composerSlashList");
  const foot = $("composerSlashFoot");
  if (!root || !list || !foot) return;

  const entries: SlashCommand[] = [
    {
      id: "stage",
      word: "stage",
      label: "回主舞台",
      hint: "跳回次元世界，接着上一场演",
      words: ["舞台", "主页", "次元世界", "回去"],
      run: () => { window.location.href = apiUrl(""); },
    },
    {
      id: "cast",
      word: "cast",
      label: "角色卡",
      hint: "主舞台的人物列：导入新卡、改头像、改口吻",
      words: ["角色", "人物", "角色卡", "人设"],
      run: () => { window.location.href = apiUrl("?tab=character"); },
    },
    {
      id: "world",
      word: "world",
      label: "世界书",
      hint: "关键词怎么触发、哪些条目常驻",
      words: ["世界", "世界书", "设定集", "lore"],
      run: () => { window.location.href = apiUrl("?tab=world"); },
    },
    {
      id: "memory",
      word: "memory",
      label: "长期记忆",
      hint: "抽出来的旧账，按人按群翻",
      words: ["记忆", "回忆", "旧账", "memory"],
      run: () => { window.location.href = apiUrl("?tab=memory"); },
    },
    {
      id: "preset",
      word: "preset",
      label: "生成配置",
      hint: "采样参数、提示词顺序、作者注释都在这儿",
      words: ["采样", "提示词", "prompt", "配置", "生成配置"],
      run: () => { window.location.href = apiUrl("?tab=preset"); },
    },
    {
      id: "new",
      word: "new",
      label: "新任务",
      hint: "清掉这一轮，开一条新对话",
      words: ["新", "新任务", "清空对话", "reset"],
      run: () => slashHooks.startNewChat(),
    },
    {
      id: "stop",
      word: "stop",
      label: "停止",
      hint: "停下正在跑的这一轮",
      words: ["停", "停止", "取消", "cancel"],
      run: () => {
        if (!state.streaming && !state.pendingSubmit) {
          toast("现在没有在跑的任务。");
          return;
        }
        void slashHooks.cancelRun();
      },
    },
    {
      id: "retry",
      word: "retry",
      label: "重试上一条",
      hint: "把上一次的目标填回输入框",
      words: ["重试", "再来", "again"],
      run: () => {
        const goal = String(state.run?.goal || "").trim();
        if (!goal) {
          toast("还没有可以重试的目标。");
          return;
        }
        slashHooks.setComposerText(goal);
        toast("上一次的目标已填回，回车就重发。");
      },
    },
    {
      id: "plan",
      word: "plan",
      label: "先列计划",
      hint: "把目标包成「先列步骤，再动手」",
      words: ["计划", "先计划", "拆解"],
      text: (arg: string) => (
        arg
          ? `先列出你准备怎么完成，再开始执行。目标：${arg}`
          : "先列出你准备怎么完成这个任务，再开始执行。"
      ),
    },
    {
      id: "clear",
      word: "clear",
      label: "清空草稿",
      hint: "只清输入框，不动对话",
      words: ["清空", "清", "删掉"],
      run: () => {
        slashHooks.setComposerText("");
        toast("草稿已清空。");
      },
    },
    {
      id: "files",
      word: "files",
      label: "添加文件",
      hint: "打开文件选择，也能直接拖进来",
      words: ["附件", "文件", "上传", "file"],
      run: () => el.composerFileInput?.click(),
    },
    {
      id: "coding",
      word: "coding",
      label: "编程模式",
      hint: "文件、Git、测试，步数拉到 24",
      words: ["编程", "代码", "工程"],
      run: () => el.codingModeBtn?.click(),
    },
    {
      id: "run",
      word: "run",
      label: "运行设置",
      hint: "步数、工具画像、权限细项",
      words: ["设置", "运行设置", "步数", "权限"],
      run: () => slashHooks.openSettings("run"),
    },
    {
      id: "tools",
      word: "tools",
      label: "工具目录",
      hint: "看这次到底开了哪些工具",
      words: ["工具", "工具目录"],
      run: () => slashHooks.openSettings("tools"),
    },
    {
      id: "model",
      word: "model",
      label: "模型座位",
      hint: "换模型、调思考强度",
      words: ["模型", "换模型", "思考"],
      run: () => openModelMenu("root"),
    },
    {
      id: "browser",
      word: "browser",
      label: "内置浏览器",
      hint: "打开右侧那个受控浏览器",
      words: ["浏览器", "网页", "打开网页"],
      run: () => slashHooks.setBrowserDock(true, { focus: true }),
    },
    {
      id: "watch",
      word: "watch",
      label: "项目值守",
      hint: "带着当前现场去查项目",
      words: ["值守", "项目值守", "卡住"],
      run: () => document.getElementById("agentWatchBtn")?.click(),
    },
    {
      id: "team",
      word: "team",
      label: "多 Agent 会诊",
      hint: "几个视角并行读一遍再合",
      words: ["会诊", "多agent", "评审"],
      run: () => openTeamDialog(),
    },
    {
      id: "voice",
      word: "voice",
      label: "语音",
      hint: "开口说，说完自动发",
      words: ["语音", "说话", "麦克风", "朗读"],
      run: () => document.getElementById("agentVoiceBtn")?.click(),
    },
    {
      id: "theme",
      word: "theme",
      label: "换主题",
      hint: "轮到下一个界面场景",
      words: ["主题", "皮肤", "场景"],
      run: () => {
        const id = cycleTheme();
        const meta = THEMES.find((theme) => theme.id === id);
        toast(`主题：${meta?.name || id}`);
      },
    },
    {
      id: "help",
      word: "help",
      label: "全部命令",
      hint: "把清单重新摊开",
      words: ["帮助", "命令", "?"],
      run: () => {
        index = 0;
        render("");
      },
    },
  ];

  let open = false;
  let index = 0;
  let items: SlashCommand[] = [];
  let lastQuery = "";
  let lastRenderKey = "";

  // 分组只影响空查询时的视觉节奏；过滤时按匹配度排，不插小标题。
  const GROUPS: Record<string, string> = {
    stage: "去舞台", cast: "去舞台", world: "去舞台", memory: "去舞台", preset: "去舞台",
    new: "动手", stop: "动手", retry: "动手", plan: "动手", clear: "动手",
    files: "输入", coding: "输入",
    run: "面板", tools: "面板", model: "面板", browser: "面板",
    watch: "面板", team: "面板", voice: "面板", theme: "画面",
    help: "其它",
  };

  /** 把输入框文字读成「命令 + 参数」；不是命令输入就返回 null。 */
  function parseInput(text: string): { name: string; arg: string | null } | null {
    if (!text.startsWith("/") || text.includes("\n") || text.length > 64) return null;
    const body = text.slice(1);
    const gap = body.search(/\s/);
    if (gap < 0) return { name: body.trim().toLowerCase(), arg: null };
    return { name: body.slice(0, gap).toLowerCase(), arg: body.slice(gap + 1).trim() };
  }

  function findEntry(name: string): SlashCommand | null {
    if (!name) return null;
    return entries.find((entry) => (
      entry.word === name || entry.words.some((word) => word.toLowerCase() === name)
    )) || null;
  }

  function match(query: string): SlashCommand[] {
    if (!query) return entries.slice();
    const q = query.toLowerCase();
    const hits: Array<{ entry: SlashCommand; score: number }> = [];
    for (const entry of entries) {
      let score = -1;
      if (entry.word.startsWith(q)) score = 0;
      else if (entry.words.some((word) => word.toLowerCase().startsWith(q))) score = 1;
      else if (entry.word.includes(q) || entry.words.some((word) => word.toLowerCase().includes(q) || word.includes(query))) score = 2;
      else if (entry.label.includes(query) || entry.hint.includes(query)) score = 3;
      if (score >= 0) hits.push({ entry, score });
    }
    return hits.sort((a, b) => a.score - b.score).map((hit) => hit.entry);
  }

  function render(query: string): void {
    items = match(query);
    index = Math.min(index, Math.max(items.length - 1, 0));
    const renderKey = `${query}\u0000${index}\u0000${items.length}`;
    if (open && !root.hidden && renderKey === lastRenderKey) return;
    lastRenderKey = renderKey;
    if (!items.length) {
      list.innerHTML = `<p class="composer-slash-empty">没有这条命令 · 试试 <b>/help</b></p>`;
      foot.textContent = "";
      root.hidden = false;
      open = true;
      el.composerAddBtn?.setAttribute("aria-expanded", "true");
      return;
    }
    let html = "";
    let lastGroup = "";
    items.forEach((entry, i) => {
      if (!query) {
        const group = GROUPS[entry.id] || "其它";
        if (group !== lastGroup) {
          lastGroup = group;
          html += `<p class="composer-slash-group" role="presentation">${group}</p>`;
        }
      }
      html += (
        `<button type="button" class="composer-slash-item${i === index ? " is-on" : ""}" role="option"`
        + ` data-slash="${entry.id}" aria-selected="${i === index}">`
        + `<span class="composer-slash-word">/${entry.word}</span>`
        + `<span class="composer-slash-copy"><b>${entry.label}</b><small>${entry.hint}</small></span>`
        + `</button>`
      );
    });
    list.innerHTML = html;
    foot.textContent = query
      ? `${items.length} 条 · Enter 执行`
      : `共 ${items.length} 条 · 滚动看全 · Enter 执行`;
    root.hidden = false;
    open = true;
    el.composerAddBtn?.setAttribute("aria-expanded", "true");
  }

  function close(): void {
    if (!open) return;
    open = false;
    items = [];
    lastQuery = "";
    lastRenderKey = "";
    root.hidden = true;
    list.innerHTML = "";
    foot.textContent = "";
    el.composerAddBtn?.setAttribute("aria-expanded", "false");
  }

  function move(delta: number): void {
    if (!items.length) return;
    index = (index + delta + items.length) % items.length;
    // 列表里夹着分组标题，按 [data-slash] 取按钮，索引才和 items 对齐。
    const nodes = Array.from(list.querySelectorAll<HTMLElement>("[data-slash]"));
    nodes.forEach((node, i) => {
      const on = i === index;
      node.classList.toggle("is-on", on);
      node.setAttribute("aria-selected", String(on));
    });
    nodes[index]?.scrollIntoView({ block: "nearest" });
  }

  function complete(): void {
    const entry = items[index];
    if (!entry) return;
    slashHooks.setComposerText(`/${entry.word} `);
    close();
    slashHooks.focusComposer();
  }

  function execute(entry: SlashCommand, arg: string | null): void {
    if (entry.text) {
      slashHooks.setComposerText(entry.text(arg ?? ""));
      close();
      slashHooks.focusComposer();
      toast(`/${entry.word} 铺好了底稿，改完再发。`);
      return;
    }
    slashHooks.setComposerText("");
    close();
    slashHooks.focusComposer();
    entry.run?.();
  }

  syncSlashMenu = () => {
    if (!state.composer) return;
    const parsed = parseInput(el.goal.value);
    if (!parsed || parsed.arg !== null) {
      close();
      return;
    }
    // 只有查询词变了才把光标复位；同一批候选项里按 ↓ 选中的位置不该被重渲染吃掉。
    if (parsed.name !== lastQuery) {
      index = 0;
      lastQuery = parsed.name;
    }
    render(parsed.name);
  };

  takeSlashCommand = (text: string) => {
    const parsed = parseInput(text);
    if (!parsed || parsed.arg === null) return false;
    const entry = findEntry(parsed.name);
    if (!entry?.text) return false;
    execute(entry, parsed.arg);
    return true;
  };

  toggleSlashMenu = () => {
    if (open) {
      close();
      return;
    }
    const text = el.goal?.value ?? "";
    if (!text.trim()) {
      slashHooks.setComposerText("/");
      slashHooks.focusComposer();
      return;
    }
    if (!text.startsWith("/")) {
      toast("命令会替换当前草稿：先清空输入框，或在开头敲 /");
      return;
    }
    slashHooks.focusComposer();
    syncSlashMenu();
  };

  list.addEventListener("click", (event: MouseEvent) => {
    const item = (event.target as HTMLElement).closest<HTMLElement>("[data-slash]");
    if (!item) return;
    event.preventDefault();
    event.stopPropagation();
    const entry = entries.find((candidate) => candidate.id === item.dataset.slash);
    if (entry) execute(entry, null);
  });

  // 鼠标扫过就跟键盘选中同步，避免「看着 A 按回车执行 B」。
  list.addEventListener("mousemove", (event: MouseEvent) => {
    const item = (event.target as HTMLElement).closest<HTMLElement>("[data-slash]");
    if (!item) return;
    const at = items.findIndex((entry) => entry.id === item.dataset.slash);
    if (at >= 0 && at !== index) move(at - index);
  });

  // 捕获阶段拦在编辑器自己身上：先于它的 Enter 提交和撤回，焦点在哪也只会有一份处理。
  el.composerEditor?.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.isComposing || event.keyCode === 229) return;
    const key = event.key;
    // 输入渲染按帧合并；按键前先按当前草稿刷新菜单，避免快速输入后 Enter 执行到旧候选。
    if (open) syncSlashMenu();
    if (!open) {
      // 移动端 Esc 收键盘：菜单没开时把焦点交还系统，草稿原样留着。
      if (key === "Escape" && slashHooks.isCoarsePointer()) el.composerEditor?.blur();
      return;
    }
    if (key === "ArrowDown" || key === "ArrowUp") {
      event.preventDefault();
      event.stopPropagation();
      move(key === "ArrowDown" ? 1 : -1);
      return;
    }
    if (key === "Tab") {
      event.preventDefault();
      event.stopPropagation();
      complete();
      return;
    }
    if (key === "Enter" && !event.shiftKey) {
      if (!items.length) {
        close();
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      const entry = items[index];
      if (entry) execute(entry, null);
      return;
    }
    if (key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close();
    }
  }, true);

  document.addEventListener("mousedown", (event: MouseEvent) => {
    if (!open) return;
    const target = event.target as Node;
    if (root.contains(target) || el.composerEditor?.contains(target)) return;
    close();
  });
}

