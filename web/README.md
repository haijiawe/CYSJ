# web

TypeScript 源码 + esbuild 的静态前端。页面加载构建后的原生 ES module；类型只在构建期检查，生产不依赖 Node。

## 页面入口

| 文件 | 负责什么 |
| --- | --- |
| `index.html` | 主工作台：角色、会话、舞台视图、生成与设置 |
| `agent.html` | Agent 工作台：对话、运行轨迹、内置浏览器分栏 |
| `backstage.html` | 后台：角色库、世界书、服务设置、导入导出 |
| `browser.html` | 独立内置浏览器页 |
| `ui-layout.html` | 布局预览/验收页，不接生产数据 |

## 目录

| 目录/文件 | 负责什么 |
| --- | --- |
| `assets/app/` | 主工作台业务模块（TypeScript）：`api`、`state`、`render`、`characters`、`chats`、`messages`、`scenes`、`generate`、`settings`、`memory`、`inspector`、`boot` 等 |
| `assets/app.ts` | 主工作台入口：导入 `boot`、`agent-stage`、`state` 并启动 |
| `assets/agent.ts` | Agent 工作台入口 |
| `assets/browser.ts` | 内置浏览器页入口，构建为 `dist/browser.bundle.js` |
| `assets/shared.ts`、`sse.ts`、`group-session.ts` | 跨页面共享工具、SSE、群会话快照 |
| `assets/backstage/` | 旧后台逻辑（仍是直载 JS，通过 `dist/shared.js` / `dist/sse.js` 复用 TS 工具） |
| `assets/viewport.js`、`browser-embed.js`、`backstage-redirect.js` | 必须在页面解析早期直载的极小脚本，保留 JS |
| `assets/*.css` | 样式按层拆分：`app`、`tokens`、`stage`、`anime`、`agent`、`layout`、`backstage`、`browser` |
| `assets/types/` | 迁移期全局类型垫片 |
| `assets/dist/` | `build-bundles.ps1` 生成的 bundle，禁止手改 |

## 构建

```powershell
cd web
npm run typecheck
powershell -ExecutionPolicy Bypass -File build-bundles.ps1
```

`assets/dist/` 是生成物；改源码后重新构建，不要把 bundle 当源码改。TypeScript 只做类型擦除，不提升运行时性能。
