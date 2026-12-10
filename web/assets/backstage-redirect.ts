// 旧 /backstage 入口只负责把 tab 带进舞台；独立文件是为了让 CSP 不需要放行内联脚本。
(() => {
  const raw = (location.hash || "").replace(/^#/, "");
  const parts = raw.split("/");
  const head = parts[0];
  const candidate = head === "admin" || head === "backstage" ? parts[1] : head;
  const tab = candidate || "characters";
  location.replace(new URL("./#admin/" + encodeURIComponent(tab), location.href).href);
})();
