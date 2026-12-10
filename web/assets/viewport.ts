// 手机默认使用真正的响应式布局；桌面版仍可用 ?layout=desktop 或
// localStorage.dimworld_layout = "desktop" 强制打开，方便需要三栏对照的场景。
(() => {
  try {
    const params = new URLSearchParams(location.search);
    const chosen = params.get("layout") || localStorage.getItem("dimworld_layout") || "responsive";
    const screenW = Number(screen.width) || window.innerWidth || 0;
    const screenH = Number(screen.height) || window.innerHeight || 0;
    const isPhone = screenW > 0 && screenH > 0 && Math.min(screenW, screenH) <= 900;
    if (!isPhone || chosen === "responsive") return;

    const width = 1200;
    const scale = Math.max(0.2, Math.min(1, screenW / width));
    const meta = document.querySelector('meta[name="viewport"]');
    if (!meta) return;
    meta.setAttribute(
      "content",
      `width=${width}, initial-scale=${scale.toFixed(4)}, maximum-scale=5, interactive-widget=resizes-content`,
    );
    document.documentElement.classList.add("force-desktop");
    window.addEventListener("orientationchange", () => location.reload(), { once: true });
  } catch (_: unknown) {}
})();
