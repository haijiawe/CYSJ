// 工作台 · 群聊"连说"的回合编排
//
// 服务端一次请求只出一条发言，`continue_group: true` 表示"不追加用户消息，
// 让下一位接话"（选人仍走群策略，会自动跳过刚说过的人）。要让 N 个角色
// 各回一条，就得按顺序发 N 次、每次都等上一句落盘——这就是这里的全部工作。
//
// 三条约定：单次失败立即停（不连着烧 token）、中途被用户停止也立即停、
// 上限 4 句（再多不如让用户自己点）。
import { isAbortError } from "./api.ts";

export const CHAIN_LIMIT = 4;

export interface ChainResult {
  /** 实际跑完的句数 */
  done: number;
  /** 停下来的原因：正常跑完 / 出错 / 用户中断 */
  stop: "done" | "error" | "aborted";
  error?: unknown;
}

export async function chainTurns(
  count: number,
  step: (index: number) => Promise<void>,
): Promise<ChainResult> {
  const rounds = Math.max(1, Math.min(Math.trunc(count) || 1, CHAIN_LIMIT));
  for (let index = 0; index < rounds; index += 1) {
    try {
      await step(index);
    } catch (err) {
      return { done: index, stop: isAbortError(err) ? "aborted" : "error", error: err };
    }
  }
  return { done: rounds, stop: "done" };
}