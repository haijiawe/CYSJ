// 从 Axum router 源码提取路由清单。
// 只做静态扫描：找 `.route("...", get(...).post(...))`，不执行源码。
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const SOURCES = [
  "crates/dimworld-api/src/lib.rs",
  "crates/dimworld-api/src/router.rs",
  "crates/dimworld-api/src/browser/ui.rs",
];

/** 从 openParen 位置找到配对的右括号，跳过字符串与注释。 */
function matchingParen(text, openParen) {
  let depth = 0;
  let quote = "";
  let escaped = false;
  let lineComment = false;
  let blockComment = false;
  for (let i = openParen; i < text.length; i += 1) {
    const ch = text[i];
    const next = text[i + 1];
    if (lineComment) {
      if (ch === "\n") lineComment = false;
      continue;
    }
    if (blockComment) {
      if (ch === "*" && next === "/") {
        blockComment = false;
        i += 1;
      }
      continue;
    }
    if (quote) {
      if (escaped) escaped = false;
      else if (ch === "\\") escaped = true;
      else if (ch === quote) quote = "";
      continue;
    }
    if (ch === "/" && next === "/") {
      lineComment = true;
      i += 1;
      continue;
    }
    if (ch === "/" && next === "*") {
      blockComment = true;
      i += 1;
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      continue;
    }
    if (ch === "(") depth += 1;
    else if (ch === ")") {
      depth -= 1;
      if (depth === 0) return i;
    }
  }
  throw new Error("route( 括号不配对");
}

function unquote(raw) {
  return raw.replace(/\\(["\\])/g, "$1");
}

export function extractRoutes(root = process.cwd()) {
  const routes = new Map();
  for (const file of SOURCES) {
    const text = readFileSync(resolve(root, file), "utf8");
    let cursor = 0;
    while ((cursor = text.indexOf(".route(", cursor)) >= 0) {
      const open = cursor + ".route".length;
      const close = matchingParen(text, open);
      const block = text.slice(open + 1, close).trim();
      cursor = close + 1;
      const pathMatch = block.match(/^"((?:[^"\\]|\\.)*)"/);
      if (!pathMatch) continue;
      const path = unquote(pathMatch[1]);
      const calls = [...block.matchAll(/\b(get|post|put|delete|patch|head|options)\s*\(\s*([A-Za-z_][\w:]*)/g)];
      if (!calls.length) continue;
      const entry = routes.get(path) || { path, methods: [], handlers: {} };
      for (const call of calls) {
        const method = call[1].toLowerCase();
        const handler = call[2];
        if (!entry.methods.includes(method)) entry.methods.push(method);
        if (!entry.handlers[method]) entry.handlers[method] = handler;
      }
      routes.set(path, entry);
    }
  }
  return [...routes.values()].sort((a, b) => a.path.localeCompare(b.path));
}

if (process.argv[1]?.replace(/\\/g, "/").endsWith("/tools/list-api-routes.mjs")) {
  const routes = extractRoutes();
  const summary = {
    paths: routes.length,
    operations: routes.reduce((sum, route) => sum + route.methods.length, 0),
    routes,
  };
  console.log(JSON.stringify(summary, null, 2));
}
