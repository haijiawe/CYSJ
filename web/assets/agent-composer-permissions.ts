// Agent 输入区 · 权限预设与本地持久化。
export interface PermissionPreset {
  write: boolean;
  network: boolean;
  process: boolean;
  filesystem: boolean;
  label: string;
  detail: string;
}

export const PERMISSION_PRESETS: Record<string, PermissionPreset> = {
  read: {
    write: false,
    network: false,
    process: false,
    filesystem: false,
    label: "只读",
    detail: "查询与规划，不改动任何东西",
  },
  standard: {
    write: true,
    network: true,
    process: false,
    filesystem: true,
    label: "标准",
    detail: "联网搜索、网页与工作区文件；写入逐次确认；内置浏览器需“全部能力”",
  },
  full: {
    write: true,
    network: true,
    process: true,
    filesystem: true,
    label: "全部能力",
    detail: "联网、进程、文件工具；写操作仍逐次审批",
  },
};

export const PERMISSION_KEY = "dimworld.agent.permissionMode";

export function loadPermissionMode(): string {
  try {
    const saved = localStorage.getItem(PERMISSION_KEY) || "";
    if (PERMISSION_PRESETS[saved]) return saved;
  } catch {
    /* 隐私模式下读取失败时回退到标准 */
  }
  return "standard";
}

export function rememberPermissionMode(mode: string) {
  try {
    localStorage.setItem(PERMISSION_KEY, mode);
  } catch {
    /* 隐私模式下 localStorage 可能不可写 */
  }
}