# 次元世界（Dimworld）项目规则（通用事实源）

> 定位：约束层，只写必须做、禁止做以及如何验证。设计背景见 `README.md`、`CONTRIBUTING.md`、`docs/` 和 `docs/adr/`。
> 本文件是唯一通用事实源；`CLAUDE.md`、`GEMINI.md`、`.github/copilot-instructions.md`、`.cursor/rules/project.mdc` 只做指针，不复制规则。

## 1. 项目名片

- 项目：`次元世界`（Dimworld，仓库代号 `CYSJ`），本地优先的单用户角色扮演工作台，提供单聊、群聊、世界书、长期记忆、Agent 工作台和后台管理。
- 技术栈：Rust 1.100.1（13 个 workspace crate，Axum/SSE，本地文件 + 可选内嵌 SQLite 消息库）；前端为无框架 TypeScript ES module，使用 esbuild 打包，Node 26.14.0 仅用于前端构建与检查。
- 入口：
  - 进程入口：`crates/dimworld-cli/src/main.rs`
  - HTTP 路由装配与鉴权：`crates/dimworld-api/src/lib.rs`
  - 主舞台页面：`web/index.html`，源码入口 `web/assets/app.ts`，构建产物 `web/assets/dist/app.bundle.js`
  - Agent 页面：`web/agent.html`，源码入口 `web/assets/agent.ts`
  - 后台入口：`web/backstage.html`，源码入口 `web/assets/backstage/main.ts`
- 常用命令：
  - 构建后端：`cargo build -p dimworld-cli`
  - 构建 release：`cargo build --release -p dimworld-cli --offline`
  - 构建前端：`powershell -ExecutionPolicy Bypass -File web/build-bundles.ps1`
  - 测试：`cargo test --workspace --offline`
  - 前端测试：`node tests/sse.test.mjs`、`node tests/agent-media.test.mjs`、`node tests/agent-history-label.test.mjs`、`node tests/html-escape.test.mjs`、`node tests/text-expressions.test.mjs`
  - 静态检查：`cargo fmt --all -- --check`、`cargo check --workspace --all-targets --offline`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cd web && npx --yes -p typescript@5.6.3 tsc -p tsconfig.json`
  - 门禁总入口：`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
  - 评测与冒烟：`node tools/verify-release.mjs --skip-llm`、`node tools/smoke-workflows.mjs`、`node tools/browser-smoke.mjs --base http://127.0.0.1:8081`

## 1.5 防误会：项目边界

- 本项目是**单用户、单实例、本地优先**应用：一个 `dimworld-cli` 进程、一个数据目录、一个访问令牌。不要按多租户 SaaS 假设改造；多租户网关、RBAC、`/api/admin/*`、`/metrics` 已移除，不要恢复。
- 业务域是角色扮演会话与 Agent 工作台：会话、消息、角色、群聊、世界书、记忆、场景状态、预设、小说导入、设定师草稿、媒体与 Agent 运行轨迹。
- 前端不引入 React/Vue 等框架，不增加第三方运行时依赖；构建产物由脚本生成，不手改。

## 2. 仓库地图与依赖方向

```text
crates/
  dimworld-domain/          领域模型与纯规则，无内部依赖
  dimworld-prompt/          提示词编译、tokenizer、上下文预算
  dimworld-store/           文件与 SQLite 存储、索引、备份、向量持久化
  dimworld-llm/             OpenAI/Anthropic/Gemini 等协议客户端
  dimworld-services/        TTS/图像/Embedding/向量/浏览器/本地语音
  dimworld-ext/             扩展 manifest 与开关
  dimworld-contract/        API 请求/响应契约
  dimworld-agent/           Agent 运行时、工具、审批、运行轨迹
  dimworld-subagent-worker/ 子代理进程 worker
  dimworld-core/            提示词编译、生成编排、群聊/记忆/摘要
  dimworld-api/             Axum 路由、鉴权、SSE、备份、MCP 管理
  dimworld-sdk/             嵌入宿主用 SDK
  dimworld-cli/             可执行入口、参数与环境变量
web/assets/
  app/                      主舞台功能模块
  app.ts / agent.ts / ...   主台与 Agent 模块入口
  agent-*.ts                Agent 页模块
  backstage/                后台群像模块
  dist/                     esbuild 产物，只由构建脚本生成
docs/                       架构、接入、评测、设计与 ADR
examples/                   嵌入示例（顶层消费者）
tools/                      构建、检查、冒烟脚本
tests/                      Node 测试与基线数据
```

- Rust 依赖方向：`dimworld-domain` ← 基础能力（`dimworld-prompt` / `dimworld-store` / `dimworld-llm` / `dimworld-services` / `dimworld-ext`）← 编排与契约（`dimworld-core` / `dimworld-agent` / `dimworld-contract`）← `dimworld-api` ← `dimworld-cli` / `dimworld-sdk` / `examples/*`，箭头指向被依赖方。
- 上述方向由 `tools/check-architecture.mjs` 的白名单逐 crate 校验，禁止反向依赖、环依赖以及未登记的 crate 间依赖；新增依赖必须先改脚本中的白名单并在 `docs/adr/` 记录取舍。
- `dimworld-api` 只能被 `dimworld-cli`、`dimworld-sdk` 和 `examples/embed` 依赖；领域与基础 crate 不得依赖 `dimworld-api`、`dimworld-core` 或 `dimworld-store` 之外的业务编排层（以白名单为准）。
- 每个 crate 的 `Cargo.toml` 必须自包含：禁止 `workspace = true`，禁止把依赖提升为 `[workspace.dependencies]` 共享，保证单个 crate 可复制到其他项目独立解析。
- 前端源码不得 import `web/assets/dist/`；`web/assets/dist/` 只能由 `web/build-bundles.ps1` 生成；跨页面模块复用已有公共模块，不深引其他页面目录内部实现。
- 改 `crates/dimworld-api` 路由前先读 `docs/openapi.yaml` 与 `docs/共享层与协议架构.md`；改前端布局前先读 `docs/UI布局方案.md`。

## 3. 硬规则

1. 每次改动后必须跑与改动面相匹配的验证；改动涉及 Rust 时至少跑 `cargo fmt --all -- --check`、`cargo check --workspace --all-targets --offline`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline`；改动涉及前端时必须跑 `tsc`、`node --experimental-vm-modules tools/check-esm.mjs`、`node tools/check-css-colors.mjs`、相关 Node 测试并重新执行 `web/build-bundles.ps1`。失败时不得声称任务完成。
2. 新增源文件放在所属功能目录（后端放入对应 crate 的 `src/` 模块，前端放入 `web/assets/app/`、`web/assets/backstage/` 或根 `web/assets/` 的既有职责位置）；不得在仓库根重建按技术层平铺的 `data/`、`domain/`、`util/` 目录代替功能目录。测试与夹具放 `tests/` 或 crate 内 `tests` 模块。
3. 一个文件只承担一个职责，文件名用一个词或短语概括。新增功能优先扩展现有模块边界内的实现；超过职责边界时拆文件，不把生成、渲染、存储、路由塞进同一文件。
4. 命名约定：Rust crate 与模块用 `dimworld-*` / `snake_case`，公开函数与类型用描述性英文 `snake_case` / `PascalCase`；前端源文件与被导入的标识用 `kebab-case.ts` / `camelCase`；事件名集中在 `web/assets/events.ts`，不散落字符串字面量。
5. 对外只暴露最小接口：Rust 只公开调用方需要的类型与函数，跨 crate 不依赖对方私有实现；前端跨模块复用只从模块明确导出入口导入。任何 HTTP 路由、请求/响应字段或错误码变更必须同步更新 `docs/openapi.yaml`，并用 `node tools/check-openapi-routes.mjs` 验证。
6. 禁止以下行为：绕过 `crates/dimworld-api/src/lib.rs` 的鉴权/限流/静态资源过滤直接新增旁路；把 `.ts`/`.tsx` 等源码通过静态目录直接下发（路径判断必须先做完整 percent-decoding）；手改 `web/assets/dist/`；把真实模型 key、访问 token、用户 `data/` 或截图提交进仓库；放宽 `tools/check-css-colors.mjs` 的颜色与 `!important` 预算。
7. 验证反馈必须结构化：说明运行的命令、失败的文件与行号、失败的断言或错误信息、复现输入与实际输出；不得只说“测试失败”或“已修复”。无法运行时明确写出未验证项、原因和可复现命令。
8. 项目专属红线：
   - 修改生产部署目录 `E:\GitHub\CYSJ` 前先备份被替换的 `web/` 或二进制，验证使用隔离数据目录与独立端口，不碰真实数据。
   - 单用户、单实例定位不变；不引入多租户、RBAC、`/api/admin/*`、`/metrics`。
   - 桌面端 Agent 常驻右侧、播放器式舞台，不做布局切换开关；不抬升 `check-css-colors` 预算。
   - 对外行为变更必须更新 `README.md`、`docs/` 或 `docs/openapi.yaml` 中对应契约，不把临时笔记留在 `docs/`。
9. 提交信息使用 `type(scope): 摘要`（如 `feat(novel): ...`、`fix(api): ...`）；一个提交或一个 PR 只做一件事，不把重命名、格式化和功能混在一起。

## 4. 契约与变更流程

- `docs/openapi.yaml` 是 HTTP 接口的上游契约；实现前写清 Scope In / Scope Out、接口路径、字段、错误码与验收用例。
- 涉及架构边界、存储模型、鉴权或依赖方向的取舍，在 `docs/adr/` 新增 ADR，注明状态（提议 / 已接受 / 已废弃）与生效日期；当前架构基线与依赖白名单见 `docs/adr/0001-architecture-baseline.md`。
- 契约冻结后改边界走变更流程；实现过程不得扩大范围或顺手改造无关模块。
- 机器可读约束随代码版本管理：OpenAPI 由 `tools/check-openapi-routes.mjs` 校验，许可证与依赖边界由 `tools/check-boundary.mjs` 校验，crate 依赖方向与可移植 manifest 由 `tools/check-architecture.mjs` 校验。

## 5. 验证与评测门禁

- CI 配置：`.github/workflows/ci.yml`，覆盖 Rust 格式化/检查/clippy/全量测试、前端类型检查与模块图检查、契约/许可证/颜色预算/架构检查、Linux 与 Windows 浏览器冒烟、cargo-deny 供应链检查。
- 本地推前门禁：`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`；快速 Rust 检查可加 `-Fast`；只跑前端检查不重建 bundle 可加 `-SkipBundle`。
- 架构与依赖方向检查：`node tools/check-architecture.mjs`。新增 crate 或新增内部依赖时，如果不在白名单会直接失败，必须同步更新该脚本与 ADR。
- 角色扮演评测基线：`docs/角色扮演评测基线.md` 与 `tools/roleplay-eval.mjs`；Agent 运行层基线：`docs/Agent运行层评测基线.md`。
- 发布与端到端回归：`node tools/verify-release.mjs --skip-llm`（真实 release 构建 + `tools/smoke-workflows.mjs`）；有模型端点时去掉 `--skip-llm`；前端页面改动还须跑 `node tools/browser-smoke.mjs --base http://127.0.0.1:8081` 或隔离实例冒烟。
- 测试数据只放临时目录或 `tests/fixtures/` 的脱敏最小样本，不修改共享或真实数据目录。

## 6. 规则自检（提交前逐项确认）

- [ ] 每条规则都能判定做到或没做到，已写明对应的检查命令或可复核条件。
- [ ] 每条规则都限定了作用范围（文件类型 / 目录 / 场景），没有“优雅”“合理”“尽量”等不可验证要求。
- [ ] 本次新增或修改的依赖方向、契约、命令与 `AGENTS.md` 一致，且运行了对应门禁。
- [ ] 未新增占位符、示例词或未实现承诺；`docs/` 与 `docs/openapi.yaml` 已同步。
- [ ] 当前工具已加载本文件（根目录 `AGENTS.md` 是唯一事实源，薄适配层只指向它）。

## 7. 工具薄适配层

| 工具 | 入口 | 做法 |
| --- | --- | --- |
| Codex / 通用 AGENTS 工具 | `AGENTS.md` | 通用事实源 |
| Claude Code | `CLAUDE.md` | 只保留对 `AGENTS.md` 的引用和运行命令入口 |
| Gemini CLI | `GEMINI.md` | 只保留对 `AGENTS.md` 的引用 |
| GitHub Copilot | `.github/copilot-instructions.md` | 只保留对 `AGENTS.md` 的引用 |
| Cursor | `.cursor/rules/project.mdc` | 只保留对 `AGENTS.md` 的引用 |

## 8. 给人读的指引

- 新人 onboarding：先读 `README.md` 第 1、2 节，再读本文件第 1、2 节，按仓库地图跳读 `docs/`。
- Code Review：对照本文件第 3 节硬规则、`docs/adr/` 决策与 CI 门禁；机器人检查和人工检查使用同一套命令。
- 分工：人定义并批准边界与契约，AI 在冻结的契约内实现；双方都不得自行扩大范围。
- 机器门禁是最终裁判：同一套 `scripts/check.ps1` 与 `.github/workflows/ci.yml`，人和 AI 都必须通过。