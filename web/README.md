# web

零构建的静态前端。页面直接加载原生 ES module，生产入口再经 `build-bundles.ps1` 生成 `assets/dist/*`。

## 页面入口

| 文件 | 负责什么 |
| --- | --- |
| `index.html` | 主工作台：角色、会话、舞台、阅读视图、生成与设置 |
| `agent.html` | Agent 工作台：对话、运行轨迹、内置浏览器分栏 |
| `backstage.html` | 后台：角色库、世界书、服务设置、导入导出 |
| `browser.html` | 独立内置浏览器页 |
| `ui-layout.html` | 布局预览/验收页，不接生产数据 |

## 目录

| 目录/文件 | 负责什么 |
| --- | --- |
| `assets/app/` | 主工作台业务模块：`api`、`state`、`render`、`characters`、`chats`、`messages`、`scenes`、`generate`、`settings`、`memory`、`inspector`、`boot` 等 |
| `assets/backstage/` | 后台入口与后台业务逻辑 |
| `assets/app.js` | 主工作台 barrel：导入 `boot`、`agent-stage`、`state` 并启动 |
| `assets/agent.js` | Agent 工作台入口 |
| `assets/browser.js` | 内置浏览器页逻辑 |
| `assets/shared.js`、`sse.js`、`viewport.js` | 跨页面共享工具、SSE、视口处理 |
| `assets/*.css` | 样式按层拆分：`app`、`tokens`、`stage`、`anime`、`agent`、`layout`、`backstage`、`browser` |
| `assets/dist/` | `build-bundles.ps1` 生成的 bundle，禁止手改 |
| `build-bundles.ps1` | 用固定版本 esbuild 打包 JS/CSS |

## 构建

```powershell
powershell -ExecutionPolicy Bypass -File web/build-bundles.ps1
```

`assets/dist/` 是生成物；改源码后重新构建，不要把 bundle 当源码改。
