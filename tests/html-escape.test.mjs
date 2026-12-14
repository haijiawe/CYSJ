import assert from "node:assert/strict";
import test from "node:test";
import { escapeAttr, escapeHtml } from "../web/assets/html.ts";

test("escapeHtml 挡住标签与引号", () => {
  assert.equal(escapeHtml("<script>alert(1)</script>"), "&lt;script&gt;alert(1)&lt;/script&gt;");
  assert.equal(escapeHtml('a"b'), "a&quot;b");
  assert.equal(escapeHtml("a'b"), "a&#39;b");
  assert.equal(escapeHtml("a&b"), "a&amp;b");
});

test("escapeHtml 先转 & 再转别的，不会二次转义", () => {
  // 顺序错了会得到 &amp;lt; 这种"看得见转义符"的假安全。
  assert.equal(escapeHtml("&lt;"), "&amp;lt;");
  assert.equal(escapeHtml("&"), "&amp;");
});

test("escapeHtml 对非字符串输入不炸", () => {
  assert.equal(escapeHtml(null), "");
  assert.equal(escapeHtml(undefined), "");
  assert.equal(escapeHtml(0), "0");
  assert.equal(escapeHtml(false), "false");
});

test("属性上下文额外挡反引号", () => {
  assert.equal(escapeAttr("`"), "&#96;");
  assert.equal(escapeAttr("<a `onmouseover=x`>"), "&lt;a &#96;onmouseover=x&#96;&gt;");
});

test("典型注入载荷全部失去可执行性", () => {
  const payloads = [
    `<img src=x onerror="alert(1)">`,
    `"><svg onload=alert(1)>`,
    `';fetch('//evil')//`,
    `<iframe srcdoc="<script>1</script>">`,
    `</textarea><script>alert(1)</script>`,
  ];
  for (const payload of payloads) {
    const escaped = escapeAttr(payload);
    for (const forbidden of ["<", ">", '"', "'", "`"]) {
      assert.ok(!escaped.includes(forbidden), `载荷没被转义干净: ${payload} → ${escaped}`);
    }
  }
});