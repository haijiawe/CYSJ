// 工作台 · 选择器小工具
// 默认返回 HTMLElement；需要 value/files 等专属属性时由调用方写泛型。
export const $ = <T extends Element = any>(
  sel: string,
  root: ParentNode = document,
): T | null => root.querySelector<T>(sel);

export const $$ = <T extends Element = any>(
  sel: string,
  root: ParentNode = document,
): T[] => Array.from(root.querySelectorAll<T>(sel));
