// 许可与依赖边界检查。
//
// 目的：让「PolyForm-Noncommercial-1.0.0、代码自研、没有 vendored 外部前端、
// 没有 copyleft 依赖」这句话可以被机器复核，而不是靠人记得。
//
//   node tools/check-boundary.mjs
//
// 退出码 1 表示越界。

import { readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = dirname(dirname(fileURLToPath(import.meta.url)));
const SKIP_DIRS = new Set([".git", "target", "data", "node_modules"]);
const PROJECT_LICENSE = "PolyForm-Noncommercial-1.0.0";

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

// 1. 仓库许可必须是 PolyForm Noncommercial 1.0.0
const license = readFileSync(join(ROOT, "LICENSE"), "utf8");
if (!/^#?\s*PolyForm Noncommercial License 1\.0\.0/m.test(license.trimStart())) {
  fail("LICENSE 不是 PolyForm Noncommercial License 1.0.0");
}
if (!license.includes("Noncommercial Purposes")) {
  fail("LICENSE 缺少 Noncommercial Purposes 条款，可能不是完整正文");
}
if (/Apache License|Apache-2\.0/.test(license)) {
  fail("LICENSE 仍含 Apache 许可文本");
}
const notice = readFileSync(join(ROOT, "NOTICE"), "utf8");
if (!notice.includes("Required Notice:") || !notice.includes("PolyForm Noncommercial")) {
  fail("NOTICE 缺少 Required Notice 或 PolyForm 许可说明");
}

// 2. 前端运行期零第三方依赖：web/package.json 只承载 typecheck/build 脚本；
//    dependencies 等运行期依赖不得出现，只允许精确锁定的构建工具
//    devDependencies（esbuild / typescript），也不允许 vendored 压缩脚本或 node_modules。
for (const { rel, abs } of files) {
  if (rel === "web/package.json") {
    let pkg;
    try {
      pkg = JSON.parse(readFileSync(abs, "utf8"));
    } catch (err) {
      fail(`web/package.json：不是合法 JSON（${err.message}）`);
      continue;
    }
    if (pkg.license !== PROJECT_LICENSE) {
      fail(`web/package.json：license 必须是 "${PROJECT_LICENSE}"`);
    }
    for (const field of ["dependencies", "peerDependencies", "optionalDependencies"]) {
      const value = pkg[field];
      if (value && Object.keys(value).length > 0) {
        fail(`web/package.json：出现 ${field}，前端运行期不能引入第三方依赖`);
      }
    }
    const allowedDevDependencies = { esbuild: "0.25.0", typescript: "5.6.3" };
    for (const [name, version] of Object.entries(pkg.devDependencies ?? {})) {
      if (!Object.hasOwn(allowedDevDependencies, name)) {
        fail(`web/package.json：devDependencies 不允许新增 ${name}`);
      } else if (version !== allowedDevDependencies[name]) {
        fail(`web/package.json：devDependencies.${name} 必须精确锁定为 ${allowedDevDependencies[name]}`);
      }
    }
    continue;
  }
  if (rel.startsWith("web/") && /(^|\/)package\.json$/.test(rel)) {
    fail(`${rel}：web/ 下只允许根级 package.json 作为脚本清单`);
  }
  if (/\.min\.js$/i.test(rel)) {
    fail(`${rel}：出现压缩后的第三方脚本，无法审计来源`);
  }
  if (/(^|\/)node_modules\//.test(rel)) {
    fail(`${rel}：出现 node_modules`);
  }
}

// 3. 所有本地 Cargo 包必须声明同一个项目许可
for (const { abs, rel } of files) {
  if (!rel.endsWith("Cargo.toml")) continue;
  const text = readFileSync(abs, "utf8");
  if (!/^\s*\[package\]/m.test(text)) continue;
  const matches = [...text.matchAll(/^\s*license\s*=\s*"([^"]+)"/gm)];
  if (matches.length === 0) {
    fail(`${rel}：[package] 缺少 license 字段`);
    continue;
  }
  for (const m of matches) {
    if (m[1] !== PROJECT_LICENSE) {
      fail(`${rel}：license = "${m[1]}"，必须是 "${PROJECT_LICENSE}"`);
    }
  }
}

// 4. 顺带报一下规模，和文档里的数字对得上就行
const count = (list) => list.reduce((sum, { abs }) => sum + statSync(abs).size, 0);
const rust = files.filter((f) => f.rel.endsWith(".rs") && !f.rel.startsWith("tools/"));
const webSrc = files.filter(
  (f) =>
    f.rel.startsWith("web/assets/") &&
    !f.rel.includes("/dist/") &&
    (f.rel.endsWith(".ts") || f.rel.endsWith(".css")),
);
const linesOf = (list) =>
  list.reduce((sum, { abs }) => {
    const text = readFileSync(abs, "utf8");
    return sum + (text.length ? text.split(/\r?\n/).length - (text.endsWith("\n") ? 1 : 0) : 0);
  }, 0);

console.log(
  [
    `Rust      ${String(rust.length).padStart(3)} 文件 / ${linesOf(rust).toLocaleString("en-US")} 行 / ${(count(rust) / 1024).toFixed(0)} KB`,
    `前端源码  ${String(webSrc.length).padStart(3)} 文件 / ${linesOf(webSrc).toLocaleString("en-US")} 行 / ${(count(webSrc) / 1024).toFixed(0)} KB`,
  ].join("\n"),
);

if (problems.length) {
  console.error("\n边界检查失败：");
  for (const p of problems) console.error("  - " + p);
  process.exit(1);
}
console.log("边界检查通过：PolyForm-Noncommercial-1.0.0、无 vendored 前端、无 copyleft 依赖");
