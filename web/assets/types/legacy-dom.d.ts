// 迁移期 DOM 垫片：旧代码大量直接操作 HTML 元素，但选择器返回的是 Element。
// 这些成员在运行时都存在；等调用点逐步换成具体 HTMLElement 泛型后再删掉。
interface Element {
  dataset: DOMStringMap;
  hidden: boolean | string;
  click(): void;
  focus(options?: FocusOptions): void;
  media: string;
}

interface EventTarget {
  closest(selector: string): Element | null;
}

interface Event {
  detail?: { fromAgent?: boolean; kind?: string; [key: string]: unknown } | null;
  relatedTarget?: EventTarget | null;
}

interface Window {
  __dimworldAgentContext?: Record<string, unknown> | null;
  __dimworldGetAgentContext?: () => Record<string, unknown> | null;
  __cysjAgentVoiceBridge?: Record<string, unknown>;
  webkitAudioContext?: typeof AudioContext;
  webkitOfflineAudioContext?: typeof OfflineAudioContext;
}
