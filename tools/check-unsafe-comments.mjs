// unsafe 注释检查：每个 unsafe 块/impl 前面都要有一行 `// SAFETY:`。
// 零依赖，只读源码。
//
//   node tools/check-unsafe-comments.mjs
//
// 为什么单独做一个检查而不是开 clippy lint：`clippy::undocumented_unsafe_blocks`
// 属于 restriction 组，默认不会因为 `-D warnings` 生效；而且它只在 cfg 命中的
// 平台上看得到代码，Windows 专属的 FFI 在 Linux 上跑 clippy 时会被裁掉。
// 这里按源码文本查，两个平台的行为一致。

import { readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = dirname(dirname(fileURLToPath(import.meta.url)));
const SCAN_DIRS = ["crates", "examples"];
const SKIP_DIRS = new Set(["target", "node_modules", "tests"]);

/** 去掉行内字符串与字符字面量，避免把 "'unsafe-inline'"、正则里的 unsafe 当成代码。 */
function stripLiterals(line) {
  return line
    .replace(/r#"[^"]*"#/g, '""')
    .replace(/r"[^"]*"/g, '""')
    .replace(/"(?:[^"\\]|\\.)*"/g, '""')
    .replace(/'(?:[^'\\]|\\.)'/g, "''");
}

const UNSAFE_RE = /(?<![A-Za-z0-9_])unsafe\s*(?:\{|impl\b|extern\b|fn\b|\{?\s*$)/;
const SAFETY_RE = /SAFETY:/;

function walk(dir, out = []) {
  for (const name of readdirSync(dir)) {
    if (SKIP_DIRS.has(name)) continue;
    const full = join(dir, name);
    if (statSync(full).isDirectory()) walk(full, out);
    else if (name.endsWith(".rs")) out.push(full);
  }
  return out;
}

const problems = [];
let checked = 0;

for (const dir of SCAN_DIRS) {
  const full = join(ROOT, dir);
  let files = [];
  try {
    files = walk(full);
  } catch {
    continue;
  }
  for (const file of files) {
    const rel = relative(ROOT, file).split(sep).join("/");
    const lines = readFileSync(file, "utf8").split(/\r?\n/);
    for (let i = 0; i < lines.length; i++) {
      const code = stripLiterals(lines[i]);
      if (!UNSAFE_RE.test(code)) continue;
      // `unsafe` 在行内出现两次（如 `unsafe { ... unsafe ... }`）也只算一处。
      checked += 1;
      let annotated = SAFETY_RE.test(lines[i]);
      for (let back = 1; back <= 3 && !annotated; back++) {
        const prev = lines[i - back];
        if (prev === undefined) break;
        if (prev.trim() === "") break;
        if (SAFETY_RE.test(prev)) annotated = true;
      }
      if (!annotated) {
        problems.push(`${rel}:${i + 1}: unsafe 前面缺少 // SAFETY: 说明 — ${lines[i].trim().slice(0, 90)}`);
      }
    }
  }
}

if (problems.length) {
  console.error(`unsafe 注释检查失败（${problems.length} 处缺说明）：`);
  for (const problem of problems) console.error(`  - ${problem}`);
  process.exit(1);
}
console.log(`unsafe 注释检查通过：${checked} 处 unsafe 都带 SAFETY 说明`);
