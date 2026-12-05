import assert from "node:assert/strict";
import { historyGoalLabel } from "../web/assets/agent-history-label.js";

const cases = [
  ["请写一篇约600字的散文，主题是初冬的清晨，不要调用任何工具。", "写一篇约600字的散文"],
  ["请用 dice.roll 掷一次 20 面骰子，然后只告诉我点数。", "掷一次 20 面骰子"],
  ["请必须调用 dice.roll 工具掷一个二十面骰，然后用一句话告诉我结果。", "掷一个二十面骰"],
  ["先调用 chat.search 搜索“白石凛”，再调用 dice.roll 掷 1d20。", "搜索“白石凛”"],
  ["用 memory.write 记住‘浏览器审批联调通过’，然后结束。", "浏览器审批联调通过"],
  ["连续掷两次六面骰（每次都是 1d6），分别告诉我两次点数。", "连续掷两次六面骰（每次都是 1d6）"],
  ["这是一段没有任何标点而且明显超过十八个字符的完整目标文本", "这是一段没有任何标点而且明显超过十八…"],
  ["", "未命名运行"],
];

for (const [goal, expected] of cases) {
  assert.equal(historyGoalLabel(goal), expected, `goal=${JSON.stringify(goal)}`);
}

console.log(`agent history label tests passed (${cases.length} cases)`);
