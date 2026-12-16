// 前端模块图检查：每个 import 都要解析到真实文件，且每个源文件都要被入口引用。
// 零依赖，只读源码。
//
//   node tools/check-esm.mjs
//
// 源码已全部迁到 TypeScript，Node 的 vm 解析不了类型注解，所以这里不再做
// 「链接执行」，改成源码级扫描：
//   1. 抽 `import ... from "..."` / `export ... from "..."` / `import("...")`；
//   2. 相对说明符要能解析到 .ts / .js 或目录下的 index；
//   3. 除入口外，任何 .ts 都要被至少一处 import 引用，防拆模块时留下死文件。
// 导入符号是否存在由 `tsc --noEmit`（strict）负责，这里不重复。

import { readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";

const ROOT = resolve(import.meta.dirname, "..");

// 与 web/build-bundles.ps1 的打包入口一一对应。
const ENTRIES = [
  "web/assets/app.ts",
  "web/assets/agent.ts",
  "web/assets/browser.ts",
  "web/assets/backstage/main.ts",
  "web/assets/viewport.ts",
  "web/assets/theme-boot.ts",
  "web/assets/browser-embed.ts",
  "web/assets/backstage-redirect.ts",
];

const SCAN_DIRS = ["web/assets"];
const SKIP_DIRS = new Set(["dist"]);
const problems = [];
const referenced = new Set();

const IMPORT_RE = /(?:import|export)\s+(?:[^"'()]*?\s+from\s+)?["']([^"']+)["']|import\(\s*["']([^"']+)["']\s*\)/g;

function walk(dir, out = []) {
  for (const name of readdirSync(dir)) {
    if (SKIP_DIRS.has(name)) continue;
    const full = join(dir, name);
    if (statSync(full).isDirectory()) walk(full, out);
    else if (name.endsWith(".ts") && !name.endsWith(".d.ts")) out.push(full);
  }
  return out;
}

/** 相对说明符 → 真实文件；找不到返回 null。`?v=` 查询串先剥掉。 */
function resolveSpecifier(fromFile, specifier) {
  const clean = specifier.split("?")[0];
  const base = resolve(dirname(fromFile), clean);
  const candidates = [base, `${base}.ts`, `${base}.js`, join(base, "index.ts"), join(base, "index.js")];
  for (const candidate of candidates) {
    try {
      if (statSync(candidate).isFile()) return candidate;
    } catch {
      // 不存在就试下一个候选
    }
  }
    return null;
}

const files = SCAN_DIRS.flatMap((dir) => walk(join(ROOT, dir)));

for (const file of files) {
  const source = readFileSync(file, "utf8");
  for (const match of source.matchAll(IMPORT_RE)) {
    const specifier = match[1] || match[2];
    if (!specifier) continue;
    if (!specifier.startsWith(".")) {
      problems.push(`${relative(ROOT, file)}: 只支持相对说明符，收到 "${specifier}"`);
      continue;
    }
    const target = resolveSpecifier(file, specifier);
    if (!target) {
      problems.push(`${relative(ROOT, file)}: 找不到 "${specifier}"`);
      continue;
    }
    referenced.add(target);
  }
}

const entrySet = new Set(ENTRIES.map((entry) => resolve(ROOT, entry)));
for (const entry of ENTRIES) {
  try {
    if (!statSync(join(ROOT, entry)).isFile()) problems.push(`${entry}: 入口文件不存在`);
  } catch {
    problems.push(`${entry}: 入口文件不存在`);
  }
}

for (const file of files) {
  if (entrySet.has(file)) continue;
  if (!referenced.has(file)) problems.push(`${relative(ROOT, file)}: 没有任何入口引用它`);
}

// HTML 与 TS 里的静态资源不要手写 ?v=：服务端 versioned_html() 会按文件 mtime 追版本，
// 手写的串会把这条路堵掉——改了 bundle 浏览器还在读旧缓存，而且每次发版都要人去改数字。
const VERSIONED_ASSET_RE = /(?:assets|dist)\/[^"'\s>)]+\.(?:js|css)\?v=[^"'\s>)]*/g;
for (const file of files) {
  const text = readFileSync(file, "utf8");
  for (const match of text.matchAll(VERSIONED_ASSET_RE)) {
    problems.push(`${relative(ROOT, file)}: 手写了版本串 ${match[0]}，删掉 ?v= 交给服务端按 mtime 注入/协商缓存`);
  }
}
const htmlDir = join(ROOT, "web");
for (const name of readdirSync(htmlDir)) {
  if (!name.endsWith(".html")) continue;
  const text = readFileSync(join(htmlDir, name), "utf8");
  for (const match of text.matchAll(VERSIONED_ASSET_RE)) {
    problems.push(`web/${name}: 手写了版本串 ${match[0]}，删掉 ?v= 交给服务端按 mtime 注入`);
  }
}

if (problems.length) {
  console.error(`前端模块图检查失败（${problems.length} 条）：`);
  for (const problem of problems) console.error(`  - ${problem}`);
  process.exit(1);
}
console.log(
  `前端模块图检查通过：${ENTRIES.length} 个入口，${files.length} 个源文件全部可解析且被引用`,
);
