// 检查 docs/openapi.yaml 是否覆盖 router 中的全部 path 和 method。
// CI 用；不依赖 YAML 库，只按 OpenAPI 的固定缩进读取 path 块。
import { readFileSync } from "node:fs";
import { extractRoutes } from "./list-api-routes.mjs";

const yaml = readFileSync("docs/openapi.yaml", "utf8").replace(/\r\n/g, "\n");
const lines = yaml.split("\n");
const paths = new Map();
let current = null;
for (let i = 0; i < lines.length; i += 1) {
  const line = lines[i];
  const pathMatch = line.match(/^  (?:"([^"]+)"|'([^']+)'|(\/[^:]*)):\s*$/);
  if (pathMatch) {
    current = { path: pathMatch[1] || pathMatch[2] || pathMatch[3], methods: new Set(), start: i };
    paths.set(current.path, current);
    continue;
  }
  if (current) {
    const methodMatch = line.match(/^    (get|post|put|delete|patch|head|options):\s*$/);
    if (methodMatch) current.methods.add(methodMatch[1]);
  }
}

const routes = extractRoutes();
const missingPaths = [];
const missingMethods = [];
const stalePaths = [];
for (const route of routes) {
  const entry = paths.get(route.path);
  if (!entry) {
    missingPaths.push(route.path);
    continue;
  }
  for (const method of route.methods) {
    if (!entry.methods.has(method)) missingMethods.push(`${method.toUpperCase()} ${route.path}`);
  }
}
const routerPaths = new Set(routes.map((route) => route.path));
for (const path of paths.keys()) {
  if (!routerPaths.has(path)) stalePaths.push(path);
}

const report = {
  routerPaths: routes.length,
  routerOperations: routes.reduce((sum, route) => sum + route.methods.length, 0),
  openapiPaths: paths.size,
  openapiOperations: [...paths.values()].reduce((sum, entry) => sum + entry.methods.size, 0),
  missingPaths,
  missingMethods,
  stalePaths,
};
console.log(JSON.stringify(report, null, 2));
if (missingPaths.length || missingMethods.length || stalePaths.length) process.exit(1);
