# ADR 0001：单用户本地优先架构与依赖方向基线

- 状态：已接受
- 日期：2026-12-17
- 决策者：项目维护者
- 关联约束：`AGENTS.md`、`tools/check-architecture.mjs`、`.github/workflows/ci.yml`

## 背景

次元世界（Dimworld，仓库代号 CYSJ）是一个单用户、单实例、本地优先的角色扮演工作台。随着 Rust workspace 增长到 13 个 crate、前端拆分为主舞台 / Agent / 后台多组 ES module，需要把数据边界、依赖方向和构建职责固定为可执行规则，避免后续功能绕过分层或把构建产物当源码维护。

## 决策

1. **运行定位冻结为单用户单实例**：一个 `dimworld-cli` 进程、一个数据目录、一个访问令牌；不恢复多租户网关、RBAC、`/api/admin/*`、`/metrics`。
2. **Rust 依赖方向固定为自底向上**：
   - `dimworld-domain` 是领域模型底座，不依赖任何内部 crate。
   - 基础能力层 `dimworld-prompt` / `dimworld-store` / `dimworld-llm` / `dimworld-services` / `dimworld-ext` 只依赖领域底座或被允许的低层能力。
   - 编排与契约层 `dimworld-core` / `dimworld-agent` / `dimworld-contract` 依赖基础能力，不依赖 HTTP 层。
   - `dimworld-api` 依赖编排与基础能力，只能被 `dimworld-cli`、`dimworld-sdk` 与 `examples/embed` 依赖。
   - 每个 crate 的 `Cargo.toml` 必须自包含，不使用 `workspace = true`，保证单个 crate 可独立解析。
3. **机器校验代替口头约定**：`tools/check-architecture.mjs` 维护逐 crate 的内部依赖白名单，并检查环依赖、`workspace = true` 与前端源码误导入 `web/assets/dist/`。CI 与 `scripts/check.ps1` 均执行该检查；新增内部依赖必须同时修改脚本白名单并新增或更新 ADR。
4. **前端源码与产物分离**：`web/assets/**` 的 TypeScript 源文件是事实源，`web/assets/dist/` 只由 `web/build-bundles.ps1` 生成；静态服务禁止直接下发 `.ts` 源码，源码扩展名判断必须先对路径做完整 percent-decoding。
5. **HTTP 契约以 `docs/openapi.yaml` 为准**：新增或修改路由、请求/响应字段、错误码必须同步更新契约，并通过 `node tools/check-openapi-routes.mjs`。
6. **发布与数据保护**：生产部署目录修改前先备份；测试使用隔离端口和临时数据目录，不写入真实用户数据；密钥、令牌、截图与 `data/` 不入库。

## 影响

- 正向：依赖方向可由 CI 机器判定；新贡献者和 AI 工具都能从 `AGENTS.md` 与 ADR 找到唯一事实源；前端构建产物不会被手改覆盖。
- 约束：新增 crate 或跨层依赖需要显式更新 `tools/check-architecture.mjs` 与 ADR，不能只改 `Cargo.toml`。

## 验收

- `node tools/check-architecture.mjs` 在当前仓库通过。
- `node tools/check-architecture.mjs` 对反向内部依赖、环依赖、`workspace = true` 和前端源码导入 `dist/` 返回非零退出码。
- CI 的 `Check architecture` 步骤与本地 `scripts/check.ps1` 均调用该脚本。