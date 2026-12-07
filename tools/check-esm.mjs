// 前端模块图检查：每个 import 都要解析到真实文件，导入的名字要真的被导出。
// 零依赖，只用 Node 的 vm.SourceTextModule。
//
//   node --experimental-vm-modules tools/check-esm.mjs
//
// 用 `--experimental-vm-modules` 是因为这里只做「链接」不做「执行」：链接阶段
// 就会校验说明符能否解析、导入的名字是否存在，比 node --check 的语法检查更能
// 抓住拆模块时最常见的漏改 import。
//
// 旧后台分模块面板仍留在 backstage/ 作为历史参考；这里按真实入口检查活动
// 模块图，避免把「保留但不加载」的残片当成线上断链。活动 app/ 目录仍做孤儿
// 检查。旧的 manage/ 残片已删除，不再跳过。

import { readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import vm from "node:vm";

const ROOT = resolve(import.meta.dirname, "..");
const ENTRIES = [
  "web/assets/app.js",
  "web/assets/agent.js",
  "web/assets/agent-media-status.js",
  "web/assets/browser-embed.js",
  "web/assets/browser.js",
  "web/assets/backstage/main.js",
  "web/assets/backstage-redirect.js",
  "web/assets/viewport.js",
  "web/assets/shared.js",
];
const SCAN_DIRS = ["web/assets"];
// 旧后台分模块面板已清理；backstage/ 现在和 app/ 一样做完整模块图与孤儿检查。
const SKIP_DIRS = new Set(["dist"]);
const context = vm.createContext({});
const cache = new Map();
const problems = [];

function toAbs(id) {
  return resolve(id.startsWith("file:") ? new URL(id).pathname.replace(/^\/([A-Za-z]:)/, "$1") : id);
}

function load(file) {
  const abs = toAbs(file);
  if (cache.has(abs)) return cache.get(abs);
  const source = readFileSync(abs, "utf8");
  const mod = new vm.SourceTextModule(source, {
    identifier: abs.split(sep).join("/"),
    context,
    initializeImportMeta(meta) {
      meta.url = `file:///${abs.split(sep).join("/")}`;
    },
  });
  cache.set(abs, mod);
  return mod;
}

function walkJs(dir, out = []) {
  for (const name of readdirSync(dir)) {
    if (SKIP_DIRS.has(name)) continue;
    const full = join(dir, name);
    if (statSync(full).isDirectory()) walkJs(full, out);
    else if (name.endsWith(".js")) out.push(full);
  }
  return out;
}

async function checkEntry(entry) {
  const mod = load(join(ROOT, entry));
  // 入口可能已经作为别的入口的依赖被链接过，重复链接会直接抛错
  if (mod.status !== "unlinked") return;
  await mod.link(async (specifier, referrer) => {
    if (!specifier.startsWith(".")) {
      throw new Error(`${relative(ROOT, referrer.identifier)}: 只支持相对说明符，收到 "${specifier}"`);
    }
    const target = resolve(
      dirname(referrer.identifier),
      specifier.split("?")[0],
    );
    load(target); // 文件不存在时 readFileSync 直接抛出，错误信息里带路径
    return cache.get(target);
  });
}

for (const entry of ENTRIES) {
  try {
    await checkEntry(entry);
  } catch (err) {
    problems.push(`${entry}: ${err.message}`);
  }
}

const linked = new Set(cache.keys());
const all = SCAN_DIRS.flatMap((dir) => walkJs(join(ROOT, dir)));
for (const file of all) {
  if (!linked.has(resolve(file))) problems.push(`${relative(ROOT, file)}: 没有任何入口引用它`);
}

if (problems.length) {
  console.error(`前端模块图检查失败（${problems.length} 条）：`);
  for (const p of problems) console.error(`  - ${p}`);
  process.exit(1);
}
console.log(`前端模块图检查通过：${ENTRIES.length} 个入口，${linked.size} 个模块全部可解析且被引用`);
