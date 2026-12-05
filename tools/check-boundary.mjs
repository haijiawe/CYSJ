// 许可与依赖边界检查。
//
// 目的：让「Apache-2.0、代码自研、没有 vendored 外部前端、没有 copyleft 依赖」这句
// 话可以被机器复核，而不是靠人记得。
//
//   node tools/check-boundary.mjs
//
// 退出码 1 表示越界。

import { readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = dirname(dirname(fileURLToPath(import.meta.url)));
const SKIP_DIRS = new Set([".git", "target", "data", "node_modules"]);
const DENY_LICENSE = /\b(?:A?GPL|LGPL|SSPL|BUSL|BSL|Commons Clause|CC-BY-NC)\b/i;

const problems = [];
const fail = (message) => problems.push(message);

function walk(dir, out = []) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.isDirectory()) {
      if (SKIP_DIRS.has(entry.name)) continue;
      walk(join(dir, entry.name), out);
    } else if (entry.isFile()) {
      out.push(join(dir, entry.name));
    }
  }
  return out;
}

const files = walk(ROOT).map((abs) => ({ abs, rel: relative(ROOT, abs).split(sep).join("/") }));

// 1. 仓库许可必须是 Apache-2.0
const license = readFileSync(join(ROOT, "LICENSE"), "utf8");
if (!/^Apache License\s+Version 2\.0/.test(license.trimStart())) {
  fail("LICENSE 不是 Apache License 2.0");
}

// 2. 前端必须保持零构建、零 vendored 依赖
for (const { rel } of files) {
  if (rel.startsWith("web/") && /(^|\/)package\.json$/.test(rel)) {
    fail(`${rel}：web/ 下出现 package.json，说明前端引入了构建链`);
  }
  if (/\.min\.js$/i.test(rel)) {
    fail(`${rel}：出现压缩后的第三方脚本，无法审计来源`);
  }
  if (/(^|\/)node_modules\//.test(rel)) {
    fail(`${rel}：出现 node_modules`);
  }
}

// 3. 清单里不能出现 copyleft 许可
for (const { abs, rel } of files) {
  if (!rel.endsWith("Cargo.toml")) continue;
  const text = readFileSync(abs, "utf8");
  for (const m of text.matchAll(/^\s*license\s*=\s*"([^"]+)"/gm)) {
    if (DENY_LICENSE.test(m[1])) {
      fail(`${rel}：license = "${m[1]}" 属于 copyleft，需要单独评估`);
    }
  }
}

// 4. 顺带报一下规模，和文档里的数字对得上就行
const count = (list) => list.reduce((sum, { abs }) => sum + statSync(abs).size, 0);
const rust = files.filter((f) => f.rel.endsWith(".rs") && !f.rel.startsWith("tools/"));
const webJs = files.filter((f) => f.rel.startsWith("web/") && f.rel.endsWith(".js"));
const linesOf = (list) =>
  list.reduce((sum, { abs }) => {
    const text = readFileSync(abs, "utf8");
    return sum + (text.length ? text.split(/\r?\n/).length - (text.endsWith("\n") ? 1 : 0) : 0);
  }, 0);

console.log(
  [
    `Rust      ${String(rust.length).padStart(3)} 文件 / ${linesOf(rust).toLocaleString("en-US")} 行 / ${(count(rust) / 1024).toFixed(0)} KB`,
    `前端 JS   ${String(webJs.length).padStart(3)} 文件 / ${linesOf(webJs).toLocaleString("en-US")} 行 / ${(count(webJs) / 1024).toFixed(0)} KB`,
  ].join("\n"),
);

if (problems.length) {
  console.error("\n边界检查失败：");
  for (const p of problems) console.error("  - " + p);
  process.exit(1);
}
console.log("边界检查通过：Apache-2.0、无 vendored 前端、无 copyleft 依赖");
