// 工作台 · 插件钩子：直接编辑 hooks.json，保存后立即重载。
import { errorMessage, getJSON, putJSON, toast } from "./api.ts";
import { $ } from "./dom.ts";

interface HookSpec {
  id?: string;
  event?: string;
  url?: string;
  enabled?: boolean;
  timeout_ms?: number | null;
}

interface HooksPayload {
  path?: string;
  allow_remote?: boolean;
  hooks?: HookSpec[];
}

function textarea(): HTMLTextAreaElement | null {
  return $("#hooksJson") as HTMLTextAreaElement | null;
}

function render(data: HooksPayload) {
  const hooks = data.hooks || [];
  const allowRemote = data.allow_remote === true;
  const badge = $("#hooksBadge");
  if (badge) {
    const active = hooks.filter((hook) => hook.enabled !== false).length;
    badge.textContent = `${active} / ${hooks.length} 生效${allowRemote ? " · 允许远端" : ""}`;
  }
  const input = textarea();
  if (input) {
    input.value = JSON.stringify({ version: 1, allow_remote: allowRemote, hooks }, null, 2);
  }
}

async function loadHooks(showToast = false) {
  try {
    const data = await getJSON<HooksPayload>("api/hooks");
    render(data);
    if (showToast) toast("已重新读取钩子配置");
  } catch (err) {
    toast(`读取钩子失败：${errorMessage(err)}`, true);
  }
}

async function saveHooks() {
  const input = textarea();
  if (!input) return;
  let parsed: unknown;
  try {
    parsed = JSON.parse(input.value.trim() || "{}");
  } catch {
    toast("JSON 语法不对，先修好再保存", true);
    return;
  }
  const hooks = (parsed as { hooks?: unknown })?.hooks;
  if (!Array.isArray(hooks)) {
    toast("配置里需要 hooks 数组", true);
    return;
  }
  const allowRemote = (parsed as { allow_remote?: unknown })?.allow_remote === true;
  try {
    const result = await putJSON<{ active?: number }>("api/hooks", {
      version: 1,
      allow_remote: allowRemote,
      hooks,
    });
    toast(`已保存，${result.active ?? 0} 个钩子生效`);
    await loadHooks();
  } catch (err) {
    toast(`保存失败：${errorMessage(err)}`, true);
  }
}

export function initHooks() {
  $("#hooksReloadBtn")?.addEventListener("click", () => void loadHooks(true));
  $("#hooksSaveBtn")?.addEventListener("click", () => void saveHooks());
  void loadHooks();
}
