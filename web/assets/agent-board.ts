// 团队工作板：一个纯前端视图，读写走 /api/agent/boards。
// 工作板是多人/多 Agent 共享的任务队列；所有写操作都带 revision，
// 页面拿到 409 就刷新，不替用户覆盖别人的认领。

type TaskStatus = "pending" | "in_progress" | "completed";

type BoardTask = {
  id: string;
  title: string;
  detail: string;
  status: TaskStatus;
  assignee?: string;
  depends_on: string[];
  scopes: string[];
  result?: string;
};

type BoardProblem = {
  kind: string;
  dependent: string;
  dependency: string;
};

type BoardSnapshot = {
  name: string;
  revision: number;
  tasks: BoardTask[];
  ready: string[];
  in_progress: string[];
  problems: BoardProblem[];
};

type BoardList = { boards: string[] };

let currentBoard = "";
let currentSnapshot: BoardSnapshot | null = null;

function byId<T extends HTMLElement>(id: string): T {
  const element = document.getElementById(id);
  if (!element) throw new Error(`缺少元素 #${id}`);
  return element as T;
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

async function request<T>(url: string, init?: RequestInit): Promise<T> {
  const response = await fetch(url, {
    headers: { "content-type": "application/json" },
    ...init,
  });
  const text = await response.text();
  let body: unknown = {};
  if (text) {
    try {
      body = JSON.parse(text);
    } catch {
      body = { error: text };
    }
  }
  if (!response.ok) {
    const message =
      typeof body === "object" && body !== null && "error" in body
        ? String((body as { error?: unknown }).error ?? "")
        : "";
    throw new Error(message || `请求失败 (${response.status})`);
  }
  return body as T;
}

function setStatus(text: string, isError = false): void {
  const status = byId<HTMLElement>("boardStatus");
  status.textContent = text;
  status.classList.toggle("is-error", isError);
}

function workerName(): string {
  const input = byId<HTMLInputElement>("boardWorker");
  return input.value.trim() || "我";
}

function taskMeta(task: BoardTask): string {
  const parts: string[] = [];
  if (task.assignee) parts.push(`认领：${task.assignee}`);
  if (task.depends_on.length) parts.push(`依赖：${task.depends_on.join(", ")}`);
  if (task.scopes.length) parts.push(`范围：${task.scopes.join(", ")}`);
  if (task.result) parts.push(`结果：${task.result}`);
  return parts.join(" · ");
}

function taskButtons(task: BoardTask): string {
  if (task.status === "pending") {
    return `<button class="btn board-task-btn" type="button" data-action="claim" data-id="${escapeHtml(task.id)}">认领</button>`;
  }
  if (task.status === "in_progress") {
    return `<button class="btn primary board-task-btn" type="button" data-action="complete" data-id="${escapeHtml(task.id)}">完成</button>
      <button class="btn board-task-btn" type="button" data-action="reassign" data-id="${escapeHtml(task.id)}">改派</button>`;
  }
  return `<button class="btn board-task-btn" type="button" data-action="reopen" data-id="${escapeHtml(task.id)}">重开</button>`;
}

const STATUS_LABEL: Record<TaskStatus, string> = {
  pending: "待认领",
  in_progress: "进行中",
  completed: "已完成",
};

function render(snapshot: BoardSnapshot): void {
  currentSnapshot = snapshot;
  currentBoard = snapshot.name;
  byId<HTMLElement>("boardTitle").textContent = snapshot.name;
  byId<HTMLElement>("boardRevision").textContent = `rev ${snapshot.revision}`;
  byId<HTMLElement>("boardCount").textContent = `${snapshot.tasks.length} 个任务 · ${snapshot.ready.length} 个可认领`;
  const list = byId<HTMLElement>("boardList");
  if (snapshot.tasks.length === 0) {
    list.innerHTML = `<p class="board-empty">还没有任务。先加一件，写清标题、依赖和允许碰的范围。</p>`;
    return;
  }
  list.innerHTML = snapshot.tasks
    .map(
      (task) => `
      <article class="board-task" data-status="${task.status}">
        <div class="board-task-head">
          <div>
            <span class="board-task-id">${escapeHtml(task.id)}</span>
            <strong>${escapeHtml(task.title)}</strong>
          </div>
          <span class="board-task-status status-${task.status}">${STATUS_LABEL[task.status]}</span>
        </div>
        ${task.detail ? `<p class="board-task-detail">${escapeHtml(task.detail)}</p>` : ""}
        ${taskMeta(task) ? `<p class="board-task-meta">${escapeHtml(taskMeta(task))}</p>` : ""}
        <div class="board-task-actions">${taskButtons(task)}</div>
      </article>`,
    )
    .join("");
  const problems = byId<HTMLElement>("boardProblems");
  if (snapshot.problems.length === 0) {
    problems.hidden = true;
    problems.textContent = "";
  } else {
    problems.hidden = false;
    problems.textContent = snapshot.problems
      .map((problem) => `${problem.dependent} → ${problem.dependency}（${problem.kind}）`)
      .join("；");
  }
}

async function refreshBoard(): Promise<void> {
  if (!currentBoard) return;
  try {
    const snapshot = await request<BoardSnapshot>(
      `/api/agent/boards/${encodeURIComponent(currentBoard)}`,
    );
    render(snapshot);
    setStatus(`已刷新 · rev ${snapshot.revision}`);
  } catch (error) {
    setStatus(error instanceof Error ? error.message : String(error), true);
  }
}

async function loadBoards(): Promise<void> {
  try {
    const data = await request<BoardList>("/api/agent/boards");
    const select = byId<HTMLSelectElement>("boardSelect");
    const previous = select.value || currentBoard;
    select.innerHTML = data.boards
      .map((name) => `<option value="${escapeHtml(name)}">${escapeHtml(name)}</option>`)
      .join("");
    if (!data.boards.length) {
      select.innerHTML = `<option value="">（还没有工作板）</option>`;
      byId<HTMLElement>("boardList").innerHTML =
        `<p class="board-empty">还没有工作板。在右边输入名字，点“打开/新建”。</p>`;
      return;
    }
    setStatus(`已发现 ${data.boards.length} 个工作板`);
    if (previous && data.boards.includes(previous)) {
      select.value = previous;
      if (!currentBoard) await openBoard(previous);
    } else if (!currentBoard) {
      await openBoard(data.boards[0]);
    }
  } catch (error) {
    setStatus(error instanceof Error ? error.message : String(error), true);
  }
}

async function openBoard(name: string): Promise<void> {
  const trimmed = name.trim();
  if (!trimmed) {
    setStatus("工作板名字不能为空", true);
    return;
  }
  currentBoard = trimmed;
  byId<HTMLInputElement>("boardNewName").value = "";
  try {
    await refreshBoard();
    await loadBoards();
    byId<HTMLSelectElement>("boardSelect").value = currentBoard;
    setStatus(`已打开 ${currentBoard}`);
  } catch (error) {
    setStatus(error instanceof Error ? error.message : String(error), true);
  }
}

async function addTask(): Promise<void> {
  if (!currentBoard) {
    setStatus("先打开一个工作板", true);
    return;
  }
  const title = byId<HTMLInputElement>("boardTaskTitle").value.trim();
  if (!title) {
    setStatus("任务标题不能为空", true);
    return;
  }
  const explicitId = byId<HTMLInputElement>("boardTaskId").value.trim();
  const id = explicitId || `task-${Date.now().toString(36)}`;
  const depends = byId<HTMLInputElement>("boardTaskDepends")
    .value.split(",")
    .map((value) => value.trim())
    .filter(Boolean);
  const scopes = byId<HTMLInputElement>("boardTaskScopes")
    .value.split(",")
    .map((value) => value.trim())
    .filter(Boolean);
  try {
    const snapshot = await request<BoardSnapshot>(
      `/api/agent/boards/${encodeURIComponent(currentBoard)}/tasks`,
      {
        method: "POST",
        body: JSON.stringify({
          id,
          title,
          detail: byId<HTMLTextAreaElement>("boardTaskDetail").value.trim(),
          depends_on: depends,
          scopes,
        }),
      },
    );
    render(snapshot);
    byId<HTMLInputElement>("boardTaskId").value = "";
    byId<HTMLInputElement>("boardTaskTitle").value = "";
    byId<HTMLTextAreaElement>("boardTaskDetail").value = "";
    byId<HTMLInputElement>("boardTaskDepends").value = "";
    byId<HTMLInputElement>("boardTaskScopes").value = "";
    setStatus(`已加入 ${id} · rev ${snapshot.revision}`);
  } catch (error) {
    setStatus(error instanceof Error ? error.message : String(error), true);
  }
}

async function taskAction(action: string, id: string, result?: string): Promise<void> {
  if (!currentSnapshot) return;
  const revision = currentSnapshot.revision;
  const base = `/api/agent/boards/${encodeURIComponent(currentBoard)}/tasks/${encodeURIComponent(id)}`;
  let url = `${base}/${action}`;
  let body: Record<string, unknown> = { expected_revision: revision };
  if (action === "claim" || action === "reassign") {
    body = { ...body, worker: workerName() };
  } else if (action === "complete") {
    const note = result?.trim() ?? "";
    if (!note) {
      setStatus("完成说明不能为空", true);
      return;
    }
    body = { ...body, worker: taskAssignee(id) || workerName(), result: note };
  } else if (action === "reopen") {
    url = `${base}/reopen`;
  } else {
    setStatus(`未知操作 ${action}`, true);
    return;
  }
  try {
    const snapshot = await request<BoardSnapshot>(url, {
      method: "POST",
      body: JSON.stringify(body),
    });
    render(snapshot);
    closeCompletePanel();
    setStatus(`${action} 完成 · rev ${snapshot.revision}`);
  } catch (error) {
    setStatus(error instanceof Error ? error.message : String(error), true);
    await refreshBoard();
  }
}

let pendingCompleteId = "";

function openCompletePanel(id: string): void {
  const task = currentSnapshot?.tasks.find((item) => item.id === id);
  if (!task) return;
  pendingCompleteId = id;
  byId<HTMLElement>("boardCompleteTitle").textContent = task.title;
  const input = byId<HTMLTextAreaElement>("boardCompleteResult");
  input.value = "";
  byId<HTMLElement>("boardCompletePanel").hidden = false;
  input.focus();
}

function closeCompletePanel(): void {
  pendingCompleteId = "";
  byId<HTMLElement>("boardCompletePanel").hidden = true;
  byId<HTMLTextAreaElement>("boardCompleteResult").value = "";
}

function taskAssignee(id: string): string {
  return currentSnapshot?.tasks.find((task) => task.id === id)?.assignee ?? "";
}

function openPanel(): void {
  const panel = byId<HTMLElement>("boardDialog");
  document.getElementById("watchClose")?.click();
  panel.hidden = false;
  void loadBoards();
}

function closePanel(): void {
  byId<HTMLElement>("boardDialog").hidden = true;
}

export function initAgentBoard(): void {
  const entry = document.getElementById("agentBoardBtn");
  if (!entry) return;
  entry.addEventListener("click", openPanel);
  byId<HTMLButtonElement>("boardClose").addEventListener("click", closePanel);
  byId<HTMLButtonElement>("boardRefresh").addEventListener("click", () => void refreshBoard());
  byId<HTMLButtonElement>("boardOpenBtn").addEventListener("click", () => {
    const name = byId<HTMLInputElement>("boardNewName").value.trim() ||
      byId<HTMLSelectElement>("boardSelect").value;
    void openBoard(name);
  });
  byId<HTMLButtonElement>("boardAddBtn").addEventListener("click", () => void addTask());
  byId<HTMLSelectElement>("boardSelect").addEventListener("change", (event) => {
    const target = event.target;
    if (target instanceof HTMLSelectElement && target.value) void openBoard(target.value);
  });
  byId<HTMLElement>("boardList").addEventListener("click", (event) => {
    const target = event.target;
    if (!(target instanceof HTMLElement)) return;
    const button = target.closest<HTMLButtonElement>("button[data-action][data-id]");
    if (!button) return;
    const action = button.dataset.action ?? "";
    const id = button.dataset.id ?? "";
    if (action === "complete") {
      openCompletePanel(id);
      return;
    }
    void taskAction(action, id);
  });
  byId<HTMLButtonElement>("boardCompleteCancel").addEventListener("click", closeCompletePanel);
  byId<HTMLButtonElement>("boardCompleteConfirm").addEventListener("click", () => {
    if (!pendingCompleteId) return;
    const result = byId<HTMLTextAreaElement>("boardCompleteResult").value;
    void taskAction("complete", pendingCompleteId, result);
  });
}
