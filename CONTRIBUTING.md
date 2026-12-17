# 开发与贡献说明

面向后续接手这个仓库、在 GitHub 上继续推进的人。目标不是介绍所有功能，而是让一个新贡献者能在本地跑起来、知道该改哪里、提交前不踩坑。

当前仓库是**单用户、单实例、本地优先**的 Rust 角色扮演工作台。不要按多租户 SaaS 的假设改架构；多租户网关、RBAC、`/metrics` 已从当前代码移除。

通用规则与硬红线维护在根目录 [`AGENTS.md`](AGENTS.md)，长期架构决策见 [`docs/adr/`](docs/adr/README.md)；本文件补充本地开发与贡献流程。

## 1. 本地启动

### 依赖

- Rust：以 `rust-toolchain.toml` 为准。
- Node.js：以 `.nvmrc` 为准，只用于前端打包和 JS 测试。
- Windows 用 PowerShell 7；Linux/macOS 用 bash。

### 最短路径

```powershell
# 1. 构建后端
cargo build -p dimworld-cli

# 2. 构建前端
powershell -ExecutionPolicy Bypass -File web/build-bundles.ps1

# 3. 起一个临时实例（不要拿真实数据目录试）
cargo run -p dimworld-cli -- `
  --data-dir .\tmp-data `
  --web-dir .\web `
  --host 127.0.0.1 `
  --port 8014 `
  --token dev-token
```

打开 `http://127.0.0.1:8014/`，在页面里填 `dev-token`。

需要真实模型时再加：

```powershell
--provider custom `
--api-base http://127.0.0.1:3425/v1 `
--api-key <key> `
--model <model>
```

不要把真实 key、访问令牌、`data/`、`tmp-data/`、日志和截图提交进 Git。

## 2. 代码地图

| 目录 | 责任 | 不要放什么 |
| --- | --- | --- |
| `crates/dimworld-cli` | 参数、环境变量、进程启动 | 业务规则 |
| `crates/dimworld-api` | Axum 路由、鉴权、SSE、请求编排、错误映射 | 领域模型、文件格式细节 |
| `crates/dimworld-domain` | 角色卡、聊天、群、世界书、场景状态等结构 | HTTP 状态码、前端文案 |
| `crates/dimworld-store` | 文件落盘、索引、备份、向量持久化 | 模型调用、提示词 |
| `crates/dimworld-core` | 提示词编译、单聊/群聊生成编排、记忆 | 路由 |
| `crates/dimworld-prompt` | tokenizer、预算、模板片段 | 业务存储 |
| `crates/dimworld-llm` | OpenAI/Anthropic/Gemini 等协议客户端 | 角色扮演业务 |
| `crates/dimworld-agent` | Agent 循环、工具、审批、运行轨迹 | 普通聊天路由 |
| `web/assets/app` | 主舞台前端源码（原生 ES module） | 构建产物 |
| `web/assets/dist` | esbuild 产物，只由脚本生成 | 手写代码 |
| `web/backstage.html` | 后台入口，跳到主舞台 `#admin/*` | 独立后台前端 |
| `docs/` | 架构、接入、评测、设计说明 | 临时笔记 |
| `docs/adr/` | 架构决策记录（状态、日期、取舍与验收） | 未落地的讨论稿 |
| `AGENTS.md` | 唯一通用 AI/人工规则事实源；薄适配层只做指针 | 按工具复制的第二份规则 |

前端入口是 `web/index.html`，主 bundle 是 `web/assets/dist/app.bundle.js`。改了 `web/assets/app/*.ts` 或 `web/assets/*.css` 后，必须重新跑 `web/build-bundles.ps1`；直接改 bundle 会在下一次构建被覆盖。

## 3. 分支与提交

当前 GitHub 仓库是 <https://github.com/haijiawe/CYSJ>，本地恢复分支是 `recovery-2026-12-03`。建议：

- `main`：可运行、门禁通过的集成分支。
- `feat/<短名>`：新功能。
- `fix/<短名>`：缺陷修复。
- `docs/<短名>`：只改文档。

提交信息用 `type(scope): 摘要`，例如：

```text
feat(novel): 增加小说导入与采用端点
fix(creator): 修正采用失败后的 Actor 回滚
docs(contributing): 补充本地启动和门禁
```

一个 PR 只做一件事。不要把“重命名 + 格式化 + 功能 + 数据重灌”塞进同一个 PR。

## 4. 提交前门禁

```powershell
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline
node tests/sse.test.mjs
node --experimental-vm-modules tools/check-esm.mjs
node tools/check-boundary.mjs
node tools/check-architecture.mjs
node tools/check-openapi-routes.mjs
cd web; npm run typecheck; cd ..
powershell -ExecutionPolicy Bypass -File web/build-bundles.ps1
node tools/verify-release.mjs
```

`tools/verify-release.mjs` 会先真实执行 `cargo build --release --offline`（日志写 `<target>/release-build.log`），再启动隔离数据目录跑 `tools/smoke-workflows.mjs`；没有可用模型端点时用 `--skip-llm` 跳过真实生成步骤，有本地媒体技能时加 `--local-skills <技能根目录>`。多构建并行或默认目标盘文件锁冲突时，可先设 `CARGO_TARGET_DIR` 指向独立目录。

本次基线：OpenAPI 205 path / 253 operation 全部 `core`，无 inventory 占位；前端 `typecheck`、`check-esm` 与 Rust 测试以当次输出为准。

只改文档也要至少跑 `cargo fmt --check` 和链接检查；只改前端也要跑 `check-esm` 和对应页面手测。

## 5. 新增后端功能的顺序

1. 先在 `dimworld-domain` 定结构，确认序列化字段和默认值。
2. 在 `dimworld-store` 加落盘/读取/删除，补幂等和失败路径。
3. 在 `dimworld-api` 加路由和请求校验；错误用现有 `ApiError` 映射，不新造状态码风格。
4. 补测试：
   - 单元测试：解析、校验、边界、回滚。
   - 路由测试：成功、400、404、冲突、空数据。
   - 真实文件测试：用临时目录，不碰 `data/`。
5. 如果暴露给前端，更新 `docs/openapi.yaml` 和前端调用。
6. 如果改变用户可见行为，更新 `README.md` 或 `docs/`。

### 采用/写入类功能的硬要求

- 先写“草稿”，用户确认后再落盘；不要一生成就改真实数据。
- 多资源写入必须有回滚顺序，例如：群 → Actor → 角色 → 世界。
- 名称冲突要可预测：世界加序号，角色加 `·2`，群名加序号。
- 失败返回要能让前端展示，不要只打日志。
- 测试结束清理测试数据；不要在共享数据目录里留“测试·xxx”。

## 6. 新增设定师工作面

设定师是舞台右侧的结构化生成器，不是自由聊天 Agent。当前工作面：

`成团 / 角色 / 世界 / 场景 / 小说`

新增一个工作面时，按这条链改：

1. `crates/dimworld-api/src/creation/creator.rs`：`kind` 分发、请求字段、检查与修复。
2. `crates/dimworld-api/src/lib.rs`：路由注册与路由测试。
3. `web/index.html`：页签和输入区 DOM。
4. `web/assets/app/creator.js`：`KIND_LABEL`、预览卡、检查、采用函数。
5. `web/assets/stage.css`：只加该工作面需要的样式，不复用别的工作面的类名。
6. `docs/驻团编剧设计.md` 或独立文档：写清输入、输出、预算、采用和回滚。

边界：设定师只出草稿，采用才落盘；不替用户改已有角色卡；不把整段聊天历史喂进去；不承诺一次写好。

## 7. 小说导入模块

详细说明见 [`docs/小说导入与改编.md`](docs/小说导入与改编.md)。开发时记住四条：

1. **分块不是全文精读**：10,000 字一块，最多 6 块；超出按头/中/尾抽样，必须在 `notes` 里说明。
2. **token 预算包含推理 token**：分块 6,144、合并 16,384；如果 `finish_reason=length`，先压缩输出字段，不要只加超时。
3. **分块提示词要短**：最多 4 人、5 条设定、5 个事件、1 个场面；否则模型会把预算花在人物小传上。
4. **采用失败要回滚**：群、Actor、角色、世界按逆序删；新增资源要先记 id。

当前已知限制：

- 超过约 6 万字的原文是抽样阅读，不是逐章全读。
- 分块串行调用模型，3 块约 2 分钟；更长会等更久。
- 不生成头像，导入角色先用占位图。
- 没有章节库、全文检索、向量化；这些是后续能力，不要假装已经支持。

## 8. 前端约定

- 原生 ES module，不引入 React/Vue。
- 所有用户输入进 DOM 前走 `escapeHtml` 或等价转义。
- 异步操作必须有 busy 态、失败 toast、重复点击保护。
- 弹层/侧栏要覆盖 1440 宽和窄屏；改了布局至少手测 1440×900 和 1024×768。
- 构建后用真实浏览器走一遍入口到结果，不只看 DOM 存在。

## 9. 数据、密钥与隐私

- `data/`、`tmp-data/`、`target/`、`*.log`、截图、模型 key、访问 token 不提交。
- 测试用临时数据目录；不要对用户真实数据做删除/覆盖。
- 需要共享复现数据时，放最小脱敏样本到 `tests/fixtures/`，不要拷整个数据目录。
- 报错信息里不要带完整 API key；日志里不要打印用户正文全文。

## 10. 发布

```powershell
cargo build -p dimworld-cli --release
powershell -ExecutionPolicy Bypass -File web/build-bundles.ps1
```

发布物至少包含：

- `dimworld-cli` 可执行文件
- `web/` 下的 HTML、`assets/dist`、静态资源
- `deploy/` 中对应的启动配置

启动参数、数据目录和 web 目录必须显式传，不依赖当前工作目录。升级前备份数据目录；回滚时同时回滚二进制和前端 bundle。

## 11. 后续可推进

按价值排序，供 GitHub issue 拆解：

1. 小说导入并发化：分块并发 2–3 路，降低长文等待。
2. 小说库：保存原文、章节、分块摘要，支持重新改编和增量更新。
3. 小说导入的 OpenAPI 契约与前端 e2e 测试。
4. 角色头像/场景图的本地二次元生图工作流（当前占位）。
5. 采用后的一键撤销，替代只靠失败回滚。
6. 大体量数据的索引与备份策略。

做任何一项之前，先开 issue 写清：用户场景、输入输出、失败路径、回滚方式、验证命令。没有这五项，不要直接写代码。
