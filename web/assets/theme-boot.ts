// 首屏主题恢复：在正文解析前执行，避免先闪一下默认色再跳主题。
// 与 theme.ts 共用同一个 localStorage key 和主题 id（增删主题时两边要同步）。

const key = "dimworld.theme";
const ids = ["sakura", "sky", "night", "paper", "cyber", "manga", "ukiyo"] as const;

let saved: string | null = null;
try {
  saved = localStorage.getItem(key);
} catch {
  // 隐私模式禁用存储时使用 HTML 上的默认主题。
}

const theme = saved && (ids as readonly string[]).includes(saved) ? saved : "sakura";
for (const id of ids) document.body.classList.toggle(`theme-${id}`, id === theme);
document.body.dataset.theme = theme;
