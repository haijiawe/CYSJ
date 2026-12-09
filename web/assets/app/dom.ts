// 工作台 · 选择器小工具
// 迁移期默认返回 any，调用方可以显式给元素类型；新代码优先写泛型。
export const $ = <T extends Element = any>(
  sel: string,
  root: ParentNode = document,
): T | null => root.querySelector<T>(sel);

export const $$ = <T extends Element = any>(
  sel: string,
  root: ParentNode = document,
): T[] => Array.from(root.querySelectorAll<T>(sel));
