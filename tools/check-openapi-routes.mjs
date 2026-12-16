// 检查 docs/openapi.yaml 是否覆盖 router 中的全部 path 和 method，
// 并校验契约元数据：每个 operation 必须是 core 且有 2xx JSON schema，
// 禁止 inventory 占位；operationId 如存在必须唯一；引用的 components schema 必须真实存在。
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
    current = {
      path: pathMatch[1] || pathMatch[2] || pathMatch[3],
      methods: new Set(),
      methodStarts: new Map(),
      start: i,
    };
    paths.set(current.path, current);
    continue;
  }
  if (current) {
    const methodMatch = line.match(/^    (get|post|put|delete|patch|head|options):\s*$/);
    if (methodMatch) {
      current.methods.add(methodMatch[1]);
      current.methodStarts.set(methodMatch[1], i);
    }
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

const componentsStart = lines.findIndex((line) => /^components:\s*$/.test(line));
const schemasStart = lines.findIndex((line, index) => index > componentsStart && /^  schemas:\s*$/.test(line));
const definedSchemas = new Set();
if (schemasStart >= 0) {
  for (let i = schemasStart + 1; i < lines.length; i += 1) {
    if (/^\S/.test(lines[i])) break;
    const schemaName = lines[i].match(/^    ([A-Za-z0-9_]+):\s*$/);
    if (schemaName) definedSchemas.add(schemaName[1]);
  }
}

const pathEntries = [...paths.values()];
const contractErrors = [];
const seenOperationIds = new Set();
let coreOperations = 0;
let inventoryOperations = 0;
for (let index = 0; index < pathEntries.length; index += 1) {
  const entry = pathEntries[index];
  const pathEnd = index + 1 < pathEntries.length ? pathEntries[index + 1].start : lines.length;
  for (const [method, start] of entry.methodStarts.entries()) {
    const methodEnd = Math.min(
      ...[...entry.methodStarts.values()].filter((line) => line > start).map((line) => line),
      pathEnd,
    );
    const block = lines.slice(start + 1, methodEnd).join("\n");
    const label = `${method.toUpperCase()} ${entry.path}`;
    const operationId = block.match(/^\s+operationId:\s*(\S+)/m)?.[1];
    if (operationId) {
      if (seenOperationIds.has(operationId)) contractErrors.push(`${label}: operationId 重复 ${operationId}`);
      else seenOperationIds.add(operationId);
    }
    const level = block.match(/x-dimworld-contract-level:\s*(core|inventory)/)?.[1];
    if (!level) {
      contractErrors.push(`${label}: 缺 x-dimworld-contract-level（必须为 core）`);
      continue;
    }
    if (level !== "core") {
      inventoryOperations += 1;
      contractErrors.push(`${label}: 禁止 inventory 占位；请补齐请求/响应 schema 并标记 core`);
      continue;
    }
    coreOperations += 1;
    // WebSocket 升级接口只有 101，没有 JSON 响应体。
    const isWebSocket = /'?101'?:\s*\n\s+description:/.test(block);
    if (!isWebSocket && !/responses:\s*\n\s+'?2\d\d'?:[\s\S]*?content:[\s\S]*?schema:/.test(block)) {
      contractErrors.push(`${label}: core 路由缺 2xx 响应 schema`);
    }
    if (/requestBody:/.test(block) && !/requestBody:[\s\S]*?schema:/.test(block)) {
      contractErrors.push(`${label}: core 路由有 requestBody 但缺 schema`);
    }
    for (const ref of block.matchAll(/#\/components\/schemas\/([A-Za-z0-9_]+)/g)) {
      if (!definedSchemas.has(ref[1])) contractErrors.push(`${label}: 引用了未定义的 schema ${ref[1]}`);
    }
  }
}

const report = {
  routerPaths: routes.length,
  routerOperations: routes.reduce((sum, route) => sum + route.methods.length, 0),
  openapiPaths: paths.size,
  openapiOperations: [...paths.values()].reduce((sum, entry) => sum + entry.methods.size, 0),
  coreOperations,
  inventoryOperations,
  contractErrors,
  missingPaths,
  missingMethods,
  stalePaths,
};
console.log(JSON.stringify(report, null, 2));
if (missingPaths.length || missingMethods.length || stalePaths.length || contractErrors.length) process.exit(1);
