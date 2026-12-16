import assert from "node:assert/strict";
import {
  EXPRESSION_EMOTIONS,
  TEXT_EXPRESSION_LIST,
  emotionForMessage,
  getExpressionStyle,
  hasChosenExpressionStyle,
  inferEmotion,
  isExpressionStyle,
  setExpressionStyle,
  textExpression,
  textExpressionForMessage,
} from "../web/assets/app/expressions.ts";

assert.equal(EXPRESSION_EMOTIONS.length, 24, "24 种情绪都要有文字表情");
assert.equal(TEXT_EXPRESSION_LIST.length, 24, "表情菜单覆盖全部情绪");
for (const item of TEXT_EXPRESSION_LIST) {
  assert.ok(item.emoji && item.kaomoji && item.label, `${item.emotion} 缺少文字表情`);
}
assert.equal(new Set(TEXT_EXPRESSION_LIST.map((item) => item.emoji)).size, 24, "Emoji 不应重复");
assert.equal(new Set(TEXT_EXPRESSION_LIST.map((item) => item.kaomoji)).size, 24, "颜文字不应重复");
assert.equal(getExpressionStyle(), "kaomoji", "默认风格应为颜文字");
assert.equal(isExpressionStyle("kaomoji"), true);
assert.equal(isExpressionStyle("emoji"), true);
assert.equal(isExpressionStyle("nope"), false);

assert.equal(textExpression("smile")?.emoji, "😊");
assert.equal(textExpression("smile")?.kaomoji, "(＾▽＾)");
assert.equal(textExpression("smile")?.text, "(＾▽＾)", "默认展示颜文字");
assert.equal(textExpression("smile", "emoji")?.text, "😊");
assert.equal(textExpression("smile", "kaomoji")?.text, "(＾▽＾)");
assert.equal(textExpression("nope"), null);

assert.equal(inferEmotion("哈哈哈，笑死我了"), "laugh");
assert.equal(inferEmotion("我有点困，先睡了"), "sleepy");
assert.equal(inferEmotion("嗯。"), "neutral");
assert.equal(inferEmotion("这也太尴尬了，简直社死"), "embarrassed");
assert.equal(inferEmotion("我心里有点紧张，心跳得厉害"), "nervous");
assert.equal(inferEmotion("好感动，鼻子一酸"), "touched");
assert.equal(inferEmotion("下定决心，绝不退缩"), "determined");

assert.equal(emotionForMessage({ extra: { dimworld_emotion: "shy" }, mes: "嗯。" }), "shy");
assert.equal(emotionForMessage({ mes: "别过脸，耳根发红" }), "shy");
assert.equal(textExpressionForMessage({ mes: "谢谢，欢迎你来" })?.emotion, "smile");
assert.equal(textExpressionForMessage({ extra: { dimworld_emotion: "touched" }, mes: "……" }, "emoji")?.text, "🥹");

const store = new Map();
globalThis.localStorage = {
  getItem: (key) => (store.has(key) ? store.get(key) : null),
  setItem: (key, value) => store.set(key, String(value)),
};
assert.equal(hasChosenExpressionStyle(), false);
assert.equal(getExpressionStyle(), "kaomoji");
setExpressionStyle("emoji");
assert.equal(hasChosenExpressionStyle(), true);
assert.equal(getExpressionStyle(), "emoji");
assert.equal(textExpression("smile")?.text, "😊", "切到小黄脸后按当前风格显示");
assert.equal(textExpressionForMessage({ extra: { dimworld_emotion: "touched" }, mes: "……" })?.text, "🥹");
setExpressionStyle("kaomoji");
assert.equal(getExpressionStyle(), "kaomoji");
assert.equal(textExpression("smile")?.text, "(＾▽＾)");

console.log("text expression tests passed");