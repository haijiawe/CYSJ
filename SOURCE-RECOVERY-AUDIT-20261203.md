# CYSJ 源码追回盘点（2026-12-03，编译通过版）

## 结论

这已经不再只是“把文件拼在一起”，而是一份**能整体通过 `cargo check --workspace`、能构建 `dimworld-cli`、能启动并返回真实恢复数据**的恢复工程。

- 恢复工程：`E:\GitHub\CYSJ-hybrid-20261203`
- Git 分支：`recovery-2026-12-03`
- 当前 HEAD：`c790bcd`
- 当前规模：**54 个 Rust 文件、36,874 行**
- 全工作区检查：`cargo check --workspace` **通过**
- CLI 构建：`cargo build -p dimworld-cli` **通过**
- 从源码启动：`http://127.0.0.1:8014/`，PID `24112`，数据目录 `data-recovered-ui`
- 8014 已验证：`/api/worlds`、`/api/characters`、`/api/groups`、`/api/chats/recent`、`/api/agent/tools`、`/agent.html` 全部 200

它仍然不是原始 `.git` 的无损还原，也不是最新 1,461 行 `agent.rs` 的全文；但“源码只有碎片、后端不能编译”的阶段已经结束。

## 1. 当前源码规模

统计口径：排除 `.git`、`target`、日志与截图；行数按 UTF-8 文本行统计。

| 类别 | 文件数 | 行数 |
|---|---:|---:|
| Rust | 54 | 36,874 |
| JavaScript | 46 | 8,348 |
| CSS | 8 | 5,112 |
| HTML | 8 | 1,992 |
| MJS | 6 | 792 |

Rust 文件按 crate：

| crate | 文件数 | 行数 |
|---|---:|---:|
| `dimworld-agent` | 13 | 5,762 |
| `dimworld-api` | 18 | 13,103 |
| `dimworld-cli` | 1 | 400 |
| `dimworld-contract` | 1 | 528 |
| `dimworld-core` | 2 | 3,123 |
| `dimworld-domain` | 1 | 3,009 |
| `dimworld-ext` | 1 | 258 |
| `dimworld-llm` | 1 | 1,146 |
| `dimworld-prompt` | 2 | 4,026 |
| `dimworld-sdk` | 1 | 311 |
| `dimworld-services` | 2 | 1,221 |
| `dimworld-store` | 7 | 3,624 |

## 2. 这一轮实际解决了什么

### 2.1 编译链路打通

- 绕开 Windows 上 `aws-lc-sys` 的 NASM 构建问题：把 `reqwest` 的 TLS 后端从 `rustls` 切到 `native-tls`。
- 补回 `ChatUsage`、`ChatDelta::Usage`、`ChatDelta::ToolCall` 和 `ChatRequest::default`，让新旧 Agent 代码能对接同一套 LLM 协议。
- 给 `ApiState` 补 `blocking()`、Agent 取消表、工具表、审批信箱字段。
- 在 `dimworld-api/src/lib.rs` 接回：
  - `mod agent; mod agent_approval;`
  - `/agent`、`/agent.html`
  - `/api/agent/run`、`/run/stream`、`/tools`、`/runs`、`/runs/{id}`、`/runs/{id}/cancel`、`/runs/{id}/resume`、`/resume/stream`
- 给 `dimworld-store` 补 `ChatGenerationLease` 兼容类型和 `try_lock_generation()` 占位，使生成链路可以编译；并发互斥语义仍需后续补回。

### 2.2 关键文件恢复

| 文件 | 当前状态 |
|---|---|
| `crates/dimworld-api/src/agent.rs` | **634 行**，从轨迹 22140/22143 拼成，语法与编译通过；原始最终版 1,461 行，尾部 494 行仍未找回 |
| `crates/dimworld-agent/src/planner.rs` | **199 行**，来自轨迹 22383 的完整 198 行快照 + 一个兼容分支；只含 `JsonModelPlanner` |
| `crates/dimworld-api/src/aux_stream.rs` | **42 行**，来自轨迹 30488 的主体；尾部测试在快照里被截断，已裁掉 |
| `crates/dimworld-agent/src/tests.rs` | 空模块占位，避免 workspace 因缺失文件失败 |
| `crates/dimworld-agent/src/process_sandbox.rs` | 1,389 行，已通过语法检查 |
| `crates/dimworld-api/src/agent_approval.rs` | 完整 160 行，已编译；路由尚未全部挂上 |

### 2.3 旧后端模块回填

`dimworld-api` 的 `creator.rs`、`director.rs`、`ensemble.rs`、`generate.rs` 已切回云主机 `troupe-src` 的 2026-12-01 版本（仅做 `troupe_` → `dimworld_` 改名）。这是为了让它们与旧版 `lib.rs`/`core`/`store` 的类型严格对齐；轨迹里的更新版本仍保存在 `E:\GitHub\CYSJ-recovery-20261203\recovered-partials`，后续可以逐文件再升级。

代价是：这几个模块缺少最新轨迹版本里的部分修正。它们不是“最新版”，但它们是**真实源码、能编译、能启动**的版本。

## 3. 运行验证

### 3.1 编译

```text
cargo check --workspace   -> Finished
cargo build -p dimworld-cli -> Finished
```

日志：

- `cargo-check-workspace.log`
- `cargo-build-cli.log`
- `cargo-check-api7.log`
- `cargo-check-cli.log`

### 3.2 从恢复源码启动

```text
E:\cysj-target-api\debug\dimworld-cli.exe
  --data-dir E:\GitHub\CYSJ-recovery-20261203\data-recovered-ui
  --web-dir  E:\GitHub\CYSJ\web
  --host 127.0.0.1 --port 8014
  --token <token>
```

已验证接口：

| 接口 | 状态 | 返回 |
|---|---:|---|
| `/api/server` | 200 | 模型与数据目录 |
| `/api/worlds` | 200 | `CYSJ-recovered` |
| `/api/characters` | 200 | 2 个角色 |
| `/api/groups` | 200 | 10 个场景 |
| `/api/chats/recent?limit=3` | 200 | 3 条恢复会话 |
| `/api/agent/tools` | 200 | `{"count":0,"tools":[]}` |
| `/agent.html` | 200 | Agent 工作台页面 |

`/api/agent/tools` 为空，是因为 `agent.rs` 尾部内置工具（`chat.search`、`memory.search`、`memory.write`、`dice.roll`）没有随 634 行骨架回来；路由本身已经可用。

## 4. 仍然缺什么

1. **`agent.rs` 尾部 494 行**：原始 1,461 行，当前 634 行。缺的是内置工具实现、审批决定、`cancel_run` 之外的尾部函数等。
2. **最新 `lib.rs` 的完整路由**：当前已接回 Agent 主路由，但没有审批列表/决定、`/runs/{id}/approvals` 等最新接口。
3. **`planner.rs` 的 `NativeToolPlanner` / `LayeredPlanner`**：当前用类型别名指向 `JsonModelPlanner`，不是原实现。
4. **`tests.rs` 与 `aux_stream.rs` 测试**：测试代码没有恢复；`aux_stream` 只保留主体。
5. **MCP 模块**：`mcp.rs` 与当前 `lib.rs` 的工具类型代差过大，已暂时从模块树移除；MCP 客户端能力不在这一版里。
6. **生成租约的并发互斥**：`ChatGenerationLease` 是占位实现，能编译、能跑，但不阻止同会话并发生成。
7. **原始 `.git`**：仍未找回；当前是 `recovery-2026-12-03` 分支上的新历史。

## 5. 怎么理解“追回多少”

- **按可运行性**：从“只有前端和空数据库”到“源码可编译、CLI 可构建、8014 可启动、恢复数据可读”，这是决定性质变。
- **按文件数**：54 个 Rust 文件全部进入可编译工程；其中约 31 个来自旧后端基线，10 个来自轨迹原样恢复，其余为补读/重建/兼容层。
- **按最新度**：核心域/存储/提示词基本齐；旧 API/CLI 大部分在；最新 Agent 运行层约八成；最新 Agent HTTP 层仍缺尾部；MCP 与审批路由未完全恢复。
- **按原始 Git**：0%；原始 `.git` 没有找到，当前仓库不能冒充原始历史。

## 6. 边界说明

- 这不是原始 Git 仓库的无损还原。
- 旧后端来自云主机 2026-12-01 备份，和最新 CYSJ 有明显代差。
- 轨迹重建存在 447 处 Edit 冲突；同一文件可能混入不同时间点的片段。
- 用户数据只恢复了 SQLite 旧页/WAL 中的 41 个 chats、3,401 条 messages 候选，不是原始聊天 JSONL。
- 8012 仍是原始空数据目录；8013 是恢复数据演示；8014 是“恢复源码 + 恢复数据”的编译运行验证。
