// 工作台 · 选择器小工具
// 默认按“DOM 控件”处理：调用点常直接读写 value/checked/src，需要精确元素类型时写泛型。
export interface DomControl extends HTMLElement {
  value: string;
  checked: boolean;
  disabled: boolean;
  placeholder: string;
  src: string;
  files: FileList | null;
  open: boolean;
  showModal(): void;
  close(): void;
  requestSubmit(): void;
  contentWindow: Window | null;
  alt: string;
  select(): void;
  setSelectionRange(start: number, end: number, direction?: "forward" | "backward" | "none"): void;
  play(): Promise<void>;
  pause(): void;
  currentTime: number;
}

export const $ = <T extends Element = DomControl>(
  sel: string,
  root: ParentNode = document,
): T => root.querySelector<T>(sel) as T;

export const $$ = <T extends Element = DomControl>(
  sel: string,
  root: ParentNode = document,
): T[] => Array.from(root.querySelectorAll<T>(sel));
