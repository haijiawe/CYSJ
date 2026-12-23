# 次元世界（Dimworld）项目规则

> 定位：给 AI 编码工具和人共读的唯一规则源，只写约束与验证；设计取舍放 `docs/adr/`，背景见 `README.md` 与 `docs/`。
> 适配原则：其他工具的规则文件只做薄适配，指向本文件，不复制第二份规则。

## 1. 项目名片

- 项目：次元世界（Dimworld，仓库代号 CYSJ），本地优先的单用户角色扮演工作台，提供单聊、群聊、世界书、长期记忆、Agent 工作台与后台管理。
- 技术栈：Rust 1.100.1（13 个 workspace crate，Axum/SSE，本地文件 + 可选内嵌 SQLite 消息库）；无框架 TypeScript ES module 前端，esbuild 打包，Node 26.15.1 仅用于前端构建与检查。
- 入口：
  - 进程入口：`crates/dimworld-cli/src/main.rs`
  - HTTP 路由装配：`crates/dimworld-api/src/router.rs`；`crates/dimworld-api/src/lib.rs` 暴露 `router()` 与 `ApiState`
  - 页面入口：`web/index.html`、`web/backstage.html`、`web/browser.html`；Agent 不是独立页面，其标记片段在 `web/agent-shell.html`，只由主界面右侧常驻 Agent 装载（旧 `/agent`、`/agent.html` 重定向到 `/?agent=1`）；前端源码入口为 `web/assets/app.ts`、`web/assets/agent.ts`、`web/assets/backstage/main.ts`
- 常用命令（均已在本机运行并确认退出码为 0）：
  - 安装依赖：`cargo fetch --locked --offline`
  - 启动参数检查：`cargo run -p dimworld-cli -- --help`
  - 单模块测试：`cargo test -p dimworld-core expression --offline`（适用：单模块/单功能改动）
  - 全量 Rust 测试：`cargo test --workspace --offline`
  - lint / 类型检查：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cd web; npx -p typescript@7.1.2 tsc -p tsconfig.json`
  - 架构检查：`node tools/check-architecture.mjs`
  - 构建前端：`powershell -NoProfile -ExecutionPolicy Bypass -File web/build-bundles.ps1`
  - 全量门禁：`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1 -SkipBundle`

## 2. 仓库地图与依赖方向

```text
crates/
  dimworld-domain/           领域模型与纯规则，无内部依赖
  dimworld-prompt/           提示词编译、tokenizer、上下文预算
  dimworld-store/            文件与可选 SQLite 存储、索引、备份、向量持久化
  dimworld-llm/              LLM 协议客户端
  dimworld-services/         TTS、图像、Embedding、本地语音等服务
  dimworld-ext/              扩展 manifest 与开关
  dimworld-contract/         API 请求/响应契约
  dimworld-agent/            Agent 运行时、工具、审批、运行轨迹
  dimworld-subagent-worker/  子代理进程 worker
  dimworld-core/             引擎、提示词/表情/人味规则等纯编排
  dimworld-api/              Axum 路由、鉴权、SSE、业务 handler
  dimworld-sdk/              嵌入宿主用 SDK
  dimworld-cli/              可执行入口、参数与环境变量
web/assets/                  前端 TS 源码（app/、agent-*.ts、backstage/）
web/assets/dist/             仅由 web/build-bundles.ps1 生成的构建产物
docs/                        架构、接入、评测、设计与 ADR
examples/                    嵌入示例（顶层消费者）
tools/                       构建、检查与冒烟脚本
tests/                       Node 测试与夹具
```

- 目录职责：`crates/` 放 Rust 模块，`web/assets/` 放前端源码，`docs/` 放设计与契约，`examples/` 只做顶层消费者；禁止把业务代码放 `web/assets/dist/`（适用：对应目录）。
- 依赖方向：`dimworld-domain` ← 基础能力（`dimworld-prompt` / `dimworld-store` / `dimworld-llm` / `dimworld-services` / `dimworld-ext`）← 编排与契约（`dimworld-core` / `dimworld-agent` / `dimworld-contract`）← `dimworld-api` ← `dimworld-cli` / `dimworld-sdk` / `examples/*`，箭头指向被依赖方；逐 crate 白名单以 `tools/check-architecture.mjs` 为准，禁止反向依赖、环依赖与未登记内部依赖（适用：全仓）。
- 每个 crate 的 `Cargo.toml` 必须自包含，禁止 `workspace = true`，不把依赖提升为 `[workspace.dependencies]`（适用：所有 crate manifest）。
- 跨 crate 只依赖公开接口，前端跨模块只从模块导出入口导入，不深引其他页面目录的内部实现（适用：全仓 Rust/TS 源码）。
- 改 HTTP 路由/契约前先读 `docs/openapi.yaml` 与 `docs/共享层与协议架构.md`；改前端布局前先读 `docs/前端布局落地.md` 与 `docs/视觉主题-赛璐璐.md`（历史推演见 `docs/UI布局方案.md`，适用：对应改动）。

## 3. 硬规则（每条都能判定做到 / 没做到）

1. 改动后必须跑与改动面相匹配的验证；改 Rust 至少跑 `cargo fmt --all -- --check`、`cargo check --workspace --all-targets --offline`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline`；改前端至少跑 `tsc`、`node --experimental-vm-modules tools/check-esm.mjs`、`node tools/check-css-colors.mjs`、相关 Node 测试并重新执行 `web/build-bundles.ps1`；失败时不得声称任务完成（适用：所有代码改动）。
2. 新增源文件放在所属功能目录（Rust 放对应 crate 的 `src/` 或 `tests/`，前端放 `web/assets/app/`、`web/assets/backstage/` 或根 `web/assets/` 的既有职责位置）；不得在仓库根重建 `data/`、`domain/`、`util/` 等技术层平铺目录（适用：新增文件）。
3. 一个文件只承担一个职责，文件名用一个词或短语概括；不得把生成、渲染、存储、路由塞进同一个文件，超出职责边界时拆文件（适用：`crates/**` 与 `web/assets/**` 源码）。
4. 命名：Rust crate 用 `dimworld-*`，模块/函数/字段用 `snake_case`，类型用 `PascalCase`；前端文件用 `kebab-case.ts`，标识符用 `camelCase`；事件名集中在 `web/assets/events.ts`，不散落字符串字面量（适用：新增或改名源码）。
5. 对外只暴露最小接口；HTTP 路由、请求/响应字段或错误码变更必须同步更新 `docs/openapi.yaml`，并跑 `node tools/check-openapi-routes.mjs`（适用：公共 API 与跨模块入口）。
6. 禁止绕过 `crates/dimworld-api/src/router.rs` 的鉴权、限流与静态资源过滤；禁止把 `.ts`/`.tsx` 等源码经静态目录下发（路径判断必须先做完整 percent-decoding）；禁止手改 `web/assets/dist/`；禁止提交真实模型 key、访问 token、用户 `data/` 或截图；禁止放宽 `tools/check-css-colors.mjs` 的颜色与 `!important` 预算（适用：全仓）。
7. 验证反馈必须结构化：写明运行的命令、失败文件与行号、失败断言或错误原文、复现输入与实际输出；无法运行时写明未验证项、原因与可复现命令；不得只说“测试失败”或“已修复”（适用：所有验证反馈）。
8. 项目红线：修改生产部署目录 `E:\GitHub\CYSJ` 前先备份被替换的 `web/` 或二进制，验证使用隔离数据目录与独立端口；单用户、单实例定位不变，不恢复多租户、RBAC、`/api/admin/*`、`/metrics`；桌面端 Agent 常驻右侧、播放器式舞台，不做布局切换开关；对外行为变更同步 `README.md`、`docs/` 或 `docs/openapi.yaml`（适用：部署、架构与界面改动）。
9. 提交信息使用 `type(scope): 摘要`；一个提交或 PR 只做一件事，不混重命名、格式化与功能改动（适用：所有提交）。

## 4. 安全与授权边界

- 永远禁止提交密钥、token、真实用户数据；禁止把 `.env` 或凭据内容写进日志、提交信息或回复（适用：全仓）。
- 先问再做：修改依赖清单、数据库迁移、CI 或部署配置、公开 API 契约（适用：对应文件）。
- 先问再做：删除、覆盖、重写不是本轮自己创建的文件（适用：全仓）。

## 5. 契约与变更流程

- 设计文档是上游契约，写清 Scope In / Scope Out、接口路径、表名列名、错误码与验收用例；契约冻结后改边界走变更流程，不得自行扩大范围（适用：接口、数据模型与架构变更）。
- 架构决策记录在 `docs/adr/`，注明状态（提议/已接受/已废弃）与生效日期；现有基线见 `docs/adr/0001-architecture-baseline.md` 与 `docs/adr/0002-api-boundary-slimming.md`（适用：架构、存储、鉴权与依赖方向取舍）。
- 机器可读约束随代码版本管理：OpenAPI 由 `tools/check-openapi-routes.mjs` 校验，crate 依赖方向与可移植 manifest 由 `tools/check-architecture.mjs` 校验，许可证边界由 `tools/check-boundary.mjs` 校验（适用：契约与依赖变更）。

## 6. 验证与门禁

- CI 配置为 `.github/workflows/ci.yml`，覆盖 Rust fmt/check/clippy/全量测试、前端类型与模块图检查、契约/许可证/颜色/架构检查、浏览器冒烟与 cargo-deny（适用：所有推送与 PR）。
- 本地门禁统一跑 `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`；仅 Rust 可加 `-Fast`，只跑前端检查不重建 bundle 可加 `-SkipBundle`（适用：提交前）。
- 架构规则由 `node tools/check-architecture.mjs` 机器校验；新增 crate 或内部依赖必须同步更新该脚本与 `docs/adr/`（适用：依赖与架构变更）。
- 角色扮演与 Agent 评测基线分别见 `docs/角色扮演评测基线.md` 与 `docs/Agent运行层评测基线.md`（适用：相关行为改动）。
- 测试数据只放临时目录或 `tests/fixtures/` 的脱敏最小样本，不修改共享或真实数据目录（适用：测试与夹具）。

## 7. 各工具入口

| 工具 | 入口文件 | 做法 |
|---|---|---|
| Codex / 通用 AGENTS 工具 | `AGENTS.md` | 放本文件全部内容 |
| Claude Code | `CLAUDE.md` | 只写一行 `@AGENTS.md` 导入 |
| GitHub Copilot | `.github/copilot-instructions.md` | 按文件范围指向本文件 |
| Cursor | `.cursor/rules/project.mdc` | 按规则范围指向本文件 |
| Gemini CLI | `GEMINI.md` | 指向本文件 |