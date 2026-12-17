// 架构依赖方向检查。
//
// 目的：把 AGENTS.md 与 docs/adr/0001-architecture-baseline.md 里的仓库边界
// 变成可执行门禁，而不是靠 Reviewer 记忆。
//
//   node tools/check-architecture.mjs
//
// 退出码 1 表示越界。检查内容：
// 1. crates/*/Cargo.toml 的内部依赖必须命中白名单；
// 2. 内部依赖不得成环；
// 3. crates/ 与 examples/ 下的 manifest 必须自包含（禁止 workspace = true）；
// 4. 前端源码不得 import web/assets/dist/ 下的构建产物。

import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = dirname(dirname(fileURLToPath(import.meta.url)));
const problems = [];
const fail = (message) => problems.push(message);

// 内部依赖白名单：新增 crate 或新跨层依赖时，必须同步更新这里与 ADR。
const ALLOWED_INTERNAL_DEPS = {
  "dimworld-domain": [],
  "dimworld-prompt": ["dimworld-domain"],
  "dimworld-store": ["dimworld-domain"],
  "dimworld-llm": [],
  "dimworld-services": [],
  "dimworld-ext": [],
  "dimworld-contract": ["dimworld-domain"],
  "dimworld-agent": ["dimworld-llm"],
  "dimworld-core": [
    "dimworld-domain",
    "dimworld-prompt",
    "dimworld-store",
    "dimworld-llm",
  ],
  "dimworld-api": [
    "dimworld-core",
    "dimworld-domain",
    "dimworld-store",
    "dimworld-contract",
    "dimworld-llm",
    "dimworld-services",
    "dimworld-ext",
    "dimworld-agent",
    "dimworld-prompt",
  ],
  "dimworld-subagent-worker": ["dimworld-llm"],
  "dimworld-sdk": [
    "dimworld-api",
    "dimworld-contract",
    "dimworld-core",
    "dimworld-domain",
    "dimworld-ext",
    "dimworld-llm",
    "dimworld-prompt",
    "dimworld-services",
    "dimworld-store",
  ],
  "dimworld-cli": [
    "dimworld-api",
    "dimworld-agent",
    "dimworld-ext",
    "dimworld-core",
    "dimworld-llm",
    "dimworld-prompt",
    "dimworld-services",
    "dimworld-store",
  ],
};

const rel = (abs) => relative(ROOT, abs).split(sep).join("/");
const walk = (dir, out = []) => {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const abs = join(dir, entry.name);
    if (entry.isDirectory()) {
      if ([".git", "target", "node_modules", "dist"].includes(entry.name)) continue;
      walk(abs, out);
    } else if (entry.isFile()) {
      out.push(abs);
    }
  }
  return out;
};

function parseManifest(abs) {
  const text = readFileSync(abs, "utf8");
  const name = text.match(/^\s*name\s*=\s*"([^"]+)"/m)?.[1] ?? "";
  const deps = new Set();
  const sections = [];
  let section = "";
  for (const rawLine of text.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) continue;
    if (line.includes("workspace = true") || /^workspace\s*=\s*true\b/.test(line)) {
      fail(`${rel(abs)}：复用 crate/example 的 manifest 禁止使用 workspace = true`);
    }
    if (line.startsWith("[")) {
      section = line.replace(/^\[|\]$/g, "").trim();
      sections.push(section);
      const tableDep = section.match(
        /(?:^|\.)(?:dependencies|dev-dependencies|build-dependencies)\.(dimworld-[a-z0-9-]+)$/,
      );
      if (tableDep) deps.add(tableDep[1]);
      continue;
    }
    const inDependencySection =
      /^(?:dependencies|dev-dependencies|build-dependencies)$/.test(section) ||
      /\.(?:dependencies|dev-dependencies|build-dependencies)$/.test(section);
    if (!inDependencySection) continue;
    const inlineDep = line.match(/^(dimworld-[a-z0-9-]+)\s*=/);
    if (inlineDep) deps.add(inlineDep[1]);
  }
  return { name, deps: [...deps].sort(), sections };
}

function manifestsUnder(dir) {
  const out = [];
  if (!existsSync(dir)) return out;
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const manifest = join(dir, entry.name, "Cargo.toml");
    if (existsSync(manifest) && statSync(manifest).isFile()) out.push(manifest);
  }
  return out;
}

const crateManifests = manifestsUnder(join(ROOT, "crates"));
const exampleManifests = manifestsUnder(join(ROOT, "examples"));
const crateNames = new Set();
const graph = new Map();

for (const manifest of crateManifests) {
  const parsed = parseManifest(manifest);
  if (!parsed.name) {
    fail(`${rel(manifest)}：缺少 package.name`);
    continue;
  }
  if (!(parsed.name in ALLOWED_INTERNAL_DEPS)) {
    fail(
      `${rel(manifest)}：新 crate ${parsed.name} 未登记在 tools/check-architecture.mjs 白名单；` +
        `请同步更新脚本与 docs/adr/ 中的决策`,
    );
    continue;
  }
  crateNames.add(parsed.name);
  graph.set(parsed.name, parsed.deps);
}

for (const [name, deps] of graph) {
  const allowed = new Set(ALLOWED_INTERNAL_DEPS[name]);
  for (const dep of deps) {
    if (!crateNames.has(dep)) {
      fail(`${name}：依赖了不存在的内部 crate ${dep}`);
      continue;
    }
    if (!allowed.has(dep)) {
      fail(`${name}：禁止依赖 ${dep}（不在该 crate 的允许方向白名单内）`);
    }
  }
}

for (const manifest of exampleManifests) {
  const parsed = parseManifest(manifest);
  if (!parsed.name) {
    fail(`${rel(manifest)}：缺少 package.name`);
    continue;
  }
  for (const dep of parsed.deps) {
    if (!crateNames.has(dep)) {
      fail(`${rel(manifest)}：依赖了不存在的内部 crate ${dep}`);
    }
  }
}

// 检测内部依赖环（示例不参与环检测，它们只能做顶层消费者）。
const visiting = new Set();
const visited = new Set();
function visit(name, stack = []) {
  if (visiting.has(name)) {
    const cycle = [...stack.slice(stack.indexOf(name)), name].join(" -> ");
    fail(`内部 crate 依赖成环：${cycle}`);
    return;
  }
  if (visited.has(name)) return;
  visiting.add(name);
  for (const dep of graph.get(name) ?? []) visit(dep, [...stack, name]);
  visiting.delete(name);
  visited.add(name);
}
for (const name of graph.keys()) visit(name);

// 前端源码不得 import 构建产物目录。
const frontendRoot = join(ROOT, "web", "assets");
if (existsSync(frontendRoot)) {
  for (const abs of walk(frontendRoot)) {
    if (!/\.(?:ts|tsx|js|mjs)$/.test(abs)) continue;
    const text = readFileSync(abs, "utf8");
    const specs = [
      ...text.matchAll(
        /(?:from\s*|import\s*\(\s*|import\s+|export\s+\*\s+from\s*|export\s+\{[^}]*\}\s+from\s*)["']([^"']+)["']/g,
      ),
    ].map((match) => match[1]);
    for (const spec of specs) {
      if (/(?:^|\/)dist\//.test(spec)) {
        fail(`${rel(abs)}：前端源码不得 import 构建产物 ${spec}`);
      }
    }
  }
}

if (problems.length > 0) {
  console.error("架构检查未通过：");
  for (const problem of problems) console.error(`- ${problem}`);
  process.exit(1);
}

console.log(
  `架构检查通过：${crateManifests.length} 个 crate、${exampleManifests.length} 个 example，依赖方向与 manifest 边界正常`,
);