# ADR 0002：收敛 API 层体积与同步存储适配边界

- 状态：已接受
- 日期：2026-12-17
- 决策者：项目维护者
- 关联约束：`AGENTS.md`、`docs/adr/0001-architecture-baseline.md`

## 背景

代码库审查发现 `dimworld-api` 同时承担 HTTP 路由装配和大量纯角色扮演提示词编排，`lib.rs` 接近 2000 行；`dimworld-store` 保持同步设计，但 API async handler 仍有直接同步调用，在高并发或网络盘场景可能阻塞 async worker。

## 决策

1. **纯领域无关的角色扮演提示逻辑下沉 core**：把原 `chat/expression.rs`（表情工具规格与调用解析）与 `chat/performance.rs`（复读检测与“人味”提示常量）迁入 `dimworld-core`，作为 `dimworld_core::expression` 与 `dimworld_core::performance` 公共模块；API 层只通过 `use dimworld_core::{expression, performance}` 复用，不再持有这两块纯逻辑源码。
2. **路由装配独立成模块**：`dimworld-api` 新增 `router.rs`，承载 `router()` 的完整路由表、中间件顺序与静态资源兜底；`lib.rs` 只保留 `pub use router::router`，业务 handler 仍留在各自模块。
3. **同步 Store 经阻塞线程池适配**：`dimworld-store` 不引入 tokio 依赖；API 层新增 `StoreBlocking` 扩展 trait，通过 `spawn_blocking` 执行 `Store` 闭包。新增 async handler 调用 Store 时优先使用 `Store::run_blocking` 或 `ApiState::blocking`；已有 `metrics` 与 `memory_overview` 已迁移。

## 影响

- 正向：`lib.rs` 路由声明移出后显著变短；纯提示词逻辑可被 core 复用并由 core 单测覆盖；同步存储调用有统一的异步适配入口。
- 约束：后续新增纯角色扮演提示/规则逻辑优先放入 `dimworld-core`；新增 API async handler 不得无约束地直接调用同步 Store 重 I/O。

## 验收

- `cargo check --workspace --all-targets --offline`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline` 通过。
- `/api/metrics` 与 `/api/memory/overview` 保持原有响应结构，现有 API 测试通过。