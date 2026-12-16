import assert from "node:assert/strict";
import {
  TEXT_EXPRESSION_LIST,
  emotionForMessage,
  inferEmotion,
  textExpression,
  textExpressionForMessage,
} from "../web/assets/app/expressions.ts";

assert.equal(TEXT_EXPRESSION_LIST.length, 10, "十种情绪都要有文字表情");
for (const item of TEXT_EXPRESSION_LIST) {
  assert.ok(item.emoji && item.kaomoji && item.label, `${item.emotion} 缺少文字表情`);
}
assert.equal(textExpression("smile")?.emoji, "😊");
assert.equal(textExpression("smile")?.kaomoji, "(＾▽＾)");
assert.equal(textExpression("nope"), null);

assert.equal(inferEmotion("哈哈哈，笑死我了"), "laugh");
assert.equal(inferEmotion("我有点困，先睡了"), "sleepy");
assert.equal(inferEmotion("嗯。"), "neutral");

assert.equal(emotionForMessage({ extra: { dimworld_emotion: "shy" }, mes: "嗯。" }), "shy");
assert.equal(emotionForMessage({ mes: "别过脸，耳根发红" }), "shy");
assert.equal(textExpressionForMessage({ mes: "谢谢，欢迎你来" })?.emotion, "smile");

console.log("text expression tests passed");