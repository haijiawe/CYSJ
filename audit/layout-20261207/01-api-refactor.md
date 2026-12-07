# dimworld-api 样板重构记录

分支：`main`（原 `refactor/layout-audit` 已合入并删除）
范围：只移动源码文件、补 `#[path]` 和目录文档；不改业务行为、公开 API、依赖。

## 结果

- `crates/dimworld-api/src/` 根目录 `.rs`：**26 → 1**（只保留 `lib.rs`）。
- 全部 34 个 Rust 源文件仍在 crate 内，测试和公开 re-export 不变。
- `dimworld-api` 单包：`cargo check` / `cargo test --all-targets` / `cargo clippy -D warnings` 全通过。
- workspace：`cargo test --workspace --all-targets`、`cargo clippy --workspace --all-targets -- -D warnings` 全通过。
- 前端：ESM 9 入口 / 42 模块通过；边界检查通过。
- OpenAPI：157 路径 / 197 操作，missing/stale 均为 0。

## 文件归属映射

| 原文件 | 新位置 | 功能域 |
| --- | --- | --- |
| `src/agent.rs` | `src/agent/mod.rs` | Agent 入口 |
| `src/agent_approval.rs` | `src/agent/approval.rs` | Agent 审批 |
| `src/agent_coding.rs` | `src/agent/coding/mod.rs` | Agent 代码工具 |
| `src/agent_coding/tests.rs` | `src/agent/coding/tests.rs` | Agent 代码工具测试 |
| `src/agent_creator.rs` | `src/agent/creator.rs` | Agent 创作工具 |
| `src/agent_general.rs` | `src/agent/general.rs` | Agent 通用工具 |
| `src/aux_stream.rs` | `src/agent/aux_stream.rs` | 辅助流消费 |
| `src/browser_ui.rs` | `src/browser/ui.rs` | 内置浏览器 UI |
| `src/creator.rs` | `src/creation/creator.rs` | 驻团设定师 |
| `src/novel.rs` | `src/creation/novel/mod.rs` | 小说导入/改编 |
| `src/novel/normalize.rs` | `src/creation/novel/normalize.rs` | 小说文本归一 |
| `src/novel/tests.rs` | `src/creation/novel/tests.rs` | 小说测试 |
| `src/research.rs` | `src/creation/research.rs` | 设定考证 |
| `src/characters.rs` | `src/characters/mod.rs` | 角色资产 |
| `src/expressions.rs` | `src/characters/expressions.rs` | 表情差分 |
| `src/memory.rs` | `src/memory/mod.rs` | 记忆 |
| `src/recall.rs` | `src/memory/recall.rs` | 记忆召回 |
| `src/vectors.rs` | `src/memory/vectors.rs` | 向量索引 |
| `src/media.rs` | `src/media/mod.rs` | TTS/翻译/生图路由 |
| `src/prefs.rs` | `src/settings/prefs.rs` | 用户偏好 |
| `src/system.rs` | `src/settings/system.rs` | 服务设置 |
| `src/mcp_admin.rs` | `src/settings/mcp.rs` | MCP 配置管理 |
| `src/director.rs` | `src/chat/director.rs` | 暗场导演 |
| `src/ensemble.rs` | `src/chat/ensemble.rs` | 群聊接话 |
| `src/generate.rs` | `src/chat/generate.rs` | 单聊生成 |
| `src/groups.rs` | `src/chat/groups.rs` | 群聊 |
| `src/messages.rs` | `src/chat/messages.rs` | 消息 |
| `src/scene.rs` | `src/chat/scene.rs` | 场景状态 |

## 仍然保留的平铺/小目录

- `src/lib.rs`：模块清单、共享状态、`router` 装配，符合“根目录只留入口/清单”。
- `src/tests/`：HTTP 回归测试，独立于业务目录。
- `src/agent/`：Agent 是一个构建边界内的运行域，工具、审批、媒体适配放在同一目录；没有再把 `agent` 拆成 `tools/` 和 `approval/`，避免为目录而目录。
- `src/creation/novel/`：小说导入本身包含管线、归一化和测试，保持一个子域。

## 后续

按 `audit/layout-20261207/00-layout-audit.md` 的顺序继续：`dimworld-agent` → `dimworld-store` → `dimworld-core` → `dimworld-domain` → `dimworld-prompt` → `dimworld-services`。每个 crate 单独 commit，单独跑测试和 clippy。
