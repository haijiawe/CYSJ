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

// 全局 prefers-reduced-motion 降级：组件各自只覆盖了部分动画，这里给所有页面兜底。
try {
  if (window.matchMedia?.("(prefers-reduced-motion: reduce)")) {
    const style = document.createElement("style");
    style.id = "reducedMotionFallback";
    style.textContent = "@media (prefers-reduced-motion: reduce){*,*::before,*::after{animation-duration:.01ms !important;animation-iteration-count:1 !important;transition-duration:.01ms !important;scroll-behavior:auto !important}}";
    document.head.appendChild(style);
  }
} catch {
  // 不支持 matchMedia 或受限环境时保持原样。
}
