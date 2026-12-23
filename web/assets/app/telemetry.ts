// 工作台 · 前端轻量可观测：只上报归一化错误与慢请求/长任务，不发送业务内容。

const SLOW_REQUEST_MS = 1500;
const RATE_LIMIT_MS = 5_000;
const lastSent = new Map<string, number>();

function throttle(key: string): boolean {
  const now = Date.now();
  const previous = lastSent.get(key) ?? 0;
  if (now - previous < RATE_LIMIT_MS) return false;
  lastSent.set(key, now);
  return true;
}

function send(kind: "error" | "rejection" | "long_task" | "slow_request", durationMs?: number): void {
  if (!throttle(kind)) return;
  if (typeof window === "undefined") return;
  const payload = JSON.stringify({ kind, duration_ms: durationMs });
  try {
    if (navigator.sendBeacon) {
      const blob = new Blob([payload], { type: "application/json" });
      if (navigator.sendBeacon("/api/client-metrics", blob)) return;
    }
  } catch {
    // 忽略上报失败，不能影响主流程。
  }
  try {
    void fetch("/api/client-metrics", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: payload,
      keepalive: true,
    }).catch(() => undefined);
  } catch {
    // 同上。
  }
}

let installed = false;

/** 安装全局错误与性能观测；重复调用安全。 */
export function installTelemetry(): void {
  if (installed || typeof window === "undefined") return;
  installed = true;

  window.addEventListener("error", () => send("error"));
  window.addEventListener("unhandledrejection", () => send("rejection"));

  const observerCtor = (window as unknown as { PerformanceObserver?: typeof PerformanceObserver }).PerformanceObserver;
  if (observerCtor) {
    try {
      const observer = new observerCtor((list) => {
        for (const entry of list.getEntries()) {
          if (entry.duration >= 50) send("long_task", Math.round(entry.duration));
        }
      });
      observer.observe({ entryTypes: ["longtask"] });
    } catch {
      // 浏览器不支持 longtask 时静默跳过。
    }
  }

  const originalFetch = window.fetch.bind(window);
  window.fetch = async (input: RequestInfo | URL, init?: RequestInit): Promise<Response> => {
    const started = performance.now();
    try {
      return await originalFetch(input, init);
    } catch (err) {
      send("error");
      throw err;
    } finally {
      const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
      const elapsed = performance.now() - started;
      if (elapsed >= SLOW_REQUEST_MS && url.startsWith("/api/")) {
        send("slow_request", Math.round(elapsed));
      }
    }
  };
}