# web

TypeScript 源码 + esbuild 的静态前端。页面加载构建后的原生 ES module；类型只在构建期检查，生产不依赖 Node。

## 页面入口

| 文件 | 负责什么 |
| --- | --- |
| `index.html` | 主工作台：角色、会话、舞台视图、生成与设置 |
| `agent-shell.html` | Agent 工作台标记片段：只由主界面右侧常驻 Agent 装载，不独立成页 |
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
| `assets/backstage/` | 后台逻辑（TypeScript 源码），构建为 `dist/backstage.js`，内部复用 `shared.ts` / `sse.ts` |
| `assets/viewport.ts`、`browser-embed.ts`、`backstage-redirect.ts` | 页面解析早期执行的极小脚本，构建为 `dist/*.js` |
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
