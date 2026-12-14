// 前端纯函数的 Node 用例。
//
// 用法：node tools/test-web.mjs
//
// 前端没有测试框架，也不该为了几个纯函数引入整套 jest：这里用 Node 自带
// node:test，把目标模块先在临时目录里用 esbuild 转成 ESM 再 import。
// 被测模块必须不带 DOM 副作用（见 web/assets/html.ts 的注释）。

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import test from "node:test";

const ESBUILD = "esbuild@0.25.0";

function bundleOnce(source, name) {
  const dir = mkdtempSync(join(tmpdir(), "dimworld-web-test-"));
  const out = join(dir, name);
  execFileSync(
    "npx",
    ["--yes", ESBUILD, source, "--format=esm", `--outfile=${out}`],
    // Windows 上 npx 是 .cmd，必须过一层 shell 才能 spawn。
    { stdio: "pipe", shell: process.platform === "win32" },
  );
  return { dir, url: pathToFileURL(out).href };
}

const html = await (async () => {
  const { dir, url } = bundleOnce(join("web", "assets", "html.ts"), "html.mjs");
  const module = await import(url);
  process.on("exit", () => rmSync(dir, { recursive: true, force: true }));
  return module;
})();

test("escapeHtml 挡住标签与引号", () => {
  assert.equal(html.escapeHtml("<script>alert(1)</script>"), "&lt;script&gt;alert(1)&lt;/script&gt;");
  assert.equal(html.escapeHtml('a"b'), "a&quot;b");
  assert.equal(html.escapeHtml("a'b"), "a&#39;b");
  assert.equal(html.escapeHtml("a&b"), "a&amp;b");
});

test("escapeHtml 先转 & 再转别的，不会二次转义", () => {
  // 顺序错了就会得到 &amp;lt; 这种"看得见转义符"的假安全。
  assert.equal(html.escapeHtml("&lt;"), "&amp;lt;");
  assert.equal(html.escapeHtml("&"), "&amp;");
});

test("escapeHtml 对非字符串输入不炸", () => {
  assert.equal(html.escapeHtml(null), "");
  assert.equal(html.escapeHtml(undefined), "");
  assert.equal(html.escapeHtml(0), "0");
  assert.equal(html.escapeHtml(false), "false");
});

test("属性上下文额外挡反引号", () => {
  assert.equal(html.escapeAttr("`"), "&#96;");
  assert.equal(html.escapeAttr("<a `onmouseover=x`>"), "&lt;a &#96;onmouseover=x&#96;&gt;");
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
    const escaped = html.escapeAttr(payload);
    for (const forbidden of ["<", ">", '"', "'", "`"]) {
      assert.ok(!escaped.includes(forbidden), `载荷没被转义干净: ${payload} → ${escaped}`);
    }
  }
});