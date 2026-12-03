# CYSJ 恢复工程验收（2026-12-03 第二轮）

## 结论

`E:\GitHub\CYSJ-hybrid-20261203` 已经从“能编译、能启动、能读恢复数据”推进到“**Agent 工具、审批、取消、沙箱策略、MCP 客户端和测试链路基本闭合**”。

当前可以确认：

- 恢复分支：`recovery-2026-12-03`（最新提交见 `git log -1`）
- `cargo check --workspace` 通过，零 API 编译警告
- `cargo build -p dimworld-cli` 通过
- `cargo test --workspace` 通过：**249 passed，0 failed，1 ignored doctest**
- `cargo fmt --all -- --check` 通过
- 8014 实际启动、浏览器实际点击审批、实际取消运行均通过
- MCP stdio / Streamable HTTP / OAuth 白名单 / AppContainer 测试全部通过

但它仍然不是原始 `.git` 的无损还原，也不是最新 `agent.rs` 的逐字节副本。

## 1. 这一轮补了什么

### 1.1 Agent 写工具逐次审批闭环

- 运行层 `AgentRuntime` 新增 `approval_gate`，写工具在 `allow_write=true` 之后还要通过人工确认。
- API 侧新增 `HttpApprovalGate`，把审批请求转成 SSE `approval_required` 事件。
- 新增路由：
  - `GET /api/agent/runs/{id}/approvals`
  - `POST /api/agent/runs/{id}/approvals/{approval_id}`，body `{approve: bool}`
- 非流式 `/api/agent/run` 不挂审批，保持原 `allow_write` 语义；流式运行才请浏览器确认。
- SSE 先订阅审批广播再启动 runner，避免第一条审批丢失。
- 客户端断开时通过 `tx.closed()` 立即拒绝所有待审批，修复了“审批事件已经发出、页面被关掉、运行挂到 deadline”的漏洞。
- 审批错误映射：不存在 404，run 不匹配 / 已处理 / 运行结束 409，信箱不可用 500。

### 1.2 取消与配额

- `/api/agent/runs/{id}/cancel` 已能真正打断规划器调用和工具调用，运行落 `cancelled`。
- `ChatGenerationLease` 不再是“永远返回 Some”的占位，改为进程内 `HashSet` 真实互斥；它仍不是跨进程文件租约。
- `QuotaReservation` 不再是空实现：Agent 结束后会把实际 token 写入用量账本，`settle` 只结算一次，避免重复记账。当前仍是“先查总量、后记账”的软配额，不是并发安全的硬预扣。

### 1.3 内置工具与工具目录

四个内置工具已实现并在 8014 验证：

| 工具 | 权限 | 作用 |
|---|---|---|
| `chat.search` | read | 搜索单聊/群聊正文，空 query 返回最近会话 |
| `memory.search` | read | 按全局、角色、会话三个 scope 搜索记忆 |
| `memory.write` | write | 写入会话/角色/全局记忆，受 `allow_write` 与人工审批双重约束 |
| `dice.roll` | read | 纯函数掷骰，支持 2–1000 面、1–20 颗 |

`/api/agent/tools` 现在返回 `source: "builtin" | "host"`，宿主同名工具优先，内置版本跳过重复注册。

### 1.4 运行策略闸门

工具执行前依次检查：

1. `AgentPolicy::tool_block_reason`：禁止清单优先于允许清单
2. `ToolSpec.capabilities`：`allow_network / allow_process / allow_filesystem`
3. `ToolPermission::Write` 与 `limits.allow_write`
4. `approval_gate` 人工确认

`denied_tools`、`allow_network`、`allow_process`、`allow_filesystem` 已经从请求字段真正传到运行层，不再只是摆设。

### 1.5 MCP 模块恢复

之前因为与当前工具类型代差过大被移出模块树的 `mcp.rs` 已重新接入：

- `pub mod mcp;`
- 导出 `McpClient`、`McpServerConfig`、`McpHttpConfig`、`McpOAuthConfig`、`McpError`
- 修复结构体字段、分页游标、工具名前缀、annotations 权限映射、`set_handler`、`allowed_host` 等代差
- MCP 单元测试与真实子进程测试全部通过

MCP 代码能力已经回来，但 CLI/API 还没有“从配置文件加载 MCP server”的入口；当前仍需宿主代码显式 `McpClient::spawn_stdio` / `connect_http` 后把工具注入 `ApiState.agent_tools`。

## 2. 实测记录

### 2.1 编译与测试

```text
cargo check --workspace          -> Finished
cargo build -p dimworld-cli      -> Finished
cargo test --workspace           -> 249 passed; 0 failed
cargo fmt --all -- --check       -> ok
cargo clippy --workspace --all-targets -> 通过（仅剩测试/历史代码风格 warning）
```

### 2.2 实际运行

| 场景 | 结果 |
|---|---|
| `dice.roll` 掷 d20 | 成功，返回 `1d20 -> [12]` |
| `chat.search` 搜索“远望号” | 成功，命中 1 个群聊会话、1 条消息 |
| `denied_tools=["dice.roll"]` | 工具被执行策略拒绝，落 `denied` |
| 非流式 `memory.write` | `allow_write=true` 时写入成功，不弹审批 |
| 流式 `memory.write` | SSE 收到 `approval_required`，浏览器点“批准”后继续并写入 |
| 流式审批点“拒绝” | 运行落 `denied`，不重试，不写记忆 |
| 关闭页面不处理审批 | 运行自动按拒绝结束，不再挂到 deadline |
| 运行中取消 | 状态落 `cancelled`，错误为“运行已取消” |

浏览器截图：`E:\GitHub\CYSJ\target\source-built-8014-agent-approval-1440.png`

### 2.3 恢复数据

8014 仍使用 `E:\GitHub\CYSJ-recovery-20261203\data-recovered-ui`：

- 1 个世界：`CYSJ-recovered`
- 10 个场景
- 2 个角色
- 36 个有消息的恢复会话
- 聊天候选：41 chats、3,401 messages

这些来自原始 SQLite 主库空闲页与 WAL 帧，不是原始聊天 JSONL，角色归属、swipes、chat header 和消息顺序不能保证与原始完全一致。

## 3. 当前规模

| 指标 | 数值 |
|---|---:|
| Rust 文件 | 50 |
| Rust 行数 | 37,327 |
| `dimworld-api/src/agent.rs` | 1,131 行（原最终版 1,461 行） |
| `dimworld-agent/src/runtime.rs` | 671 行 |
| `dimworld-agent/src/mcp.rs` | 1,651 行 |
| `dimworld-agent/src/planner.rs` | 184 行 |
| `dimworld-api/src/aux_stream.rs` | 42 行 |
| 全工作区测试 | 257 passed、0 failed、1 ignored doctest |

> 2026-12-03 晚补强后：新增 `mcp_config.rs`、跨进程租约测试、导演来客落地测试；`dimworld-api/src/generate.rs` 增加租约/配额/超时/usage；`director.rs` 增加来客落盘和 usage。原 249 基线已过时。

## 4. 仍然缺什么

按优先级：

0. **本轮已关闭原第 3、6 项**：生成租约已跨进程；MCP 已接 `--mcp-config` / `DIMWORLD_MCP_CONFIG`。原第 1 项只是部分关闭：`generate` 和 `director` 做了局部补强，`creator` 和 `ensemble` 仍是旧版。
1. **最新版 `creator.rs` / `ensemble.rs` 没有完全恢复**：当前仍是 2026-12-01 旧后端版本；`director.rs`、`generate.rs` 也只是旧版加本轮补强，不是原始最新版。
2. **原始聊天数据不是完整恢复**：41 chats / 3,401 messages 是 SQLite 旧页与 WAL 的候选，不是原始聊天 JSONL；角色卡、群配置、世界书、swipes 和完整 header 仍缺。
3. **生成租约的锁文件命名是完整 key 的十六进制**：极长数据目录 + 会话名可能接近 Windows 255 字符文件名上限；当前没有截断/哈希回退。
4. **`planner.rs` 仍是简化版**：`NativeToolPlanner` / `LayeredPlanner` 只是 `JsonModelPlanner` 的类型别名，不是原实现。
5. **`tests.rs` 仍是空模块，`aux_stream.rs` 只保留主体**：测试代码没有恢复。
6. **MCP 工具的能力声明仍为空**：运行层无法按 network/process 能力单独约束 MCP 工具；目前只靠 `permission=read|write` 和 server 侧沙箱配置。
7. **原始 `.git` 仍为 0%**：当前是 `recovery-2026-12-03` 上的新历史，不能冒充原始仓库。

## 5. 怎么运行

```powershell
$env:CARGO_TARGET_DIR='E:\cysj-target-api'
cd E:\GitHub\CYSJ-hybrid-20261203
cargo run -p dimworld-cli -- `
  --data-dir E:\GitHub\CYSJ-recovery-20261203\data-recovered-ui `
  --web-dir  E:\GitHub\CYSJ\web `
  --host 127.0.0.1 --port 8014 `
  --token <token> `
  --provider custom `
  --api-base http://127.0.0.1:3425/v1 `
  --api-key <key> `
  --model auto/deepseek-v4.1-flash
```

访问：

- 主舞台：`http://127.0.0.1:8014/`
- Agent：`http://127.0.0.1:8014/agent`
- 鉴权头：`x-dimworld-token: <token>`

## 6. 边界

- 这不是原始 Git 仓库的无损还原。
- 旧后端来自云主机 2026-12-01 备份，与最新 CYSJ 存在代差。
- 轨迹重建存在 447 处 Edit 冲突；同一文件可能混入不同时间点片段。
- 8012 仍是原始空数据目录；8013/8014 使用恢复数据演示目录。
- 源目录消失原因仍未确认；本机、云主机和 GitHub `haijiawe` 均未找到最新完整副本。

## 7. 本轮实际验证

- `cargo check --workspace --all-targets`：通过。
- `cargo test --workspace`：257 passed、0 failed、1 ignored doctest。
- `cargo build -p dimworld-cli`：通过；二进制 SHA256 `A92A7EE436268A679A93F949745719906E4FBCFE8E2BCB2BF9AC697B27202293`。
- `cargo clippy --workspace --all-targets`：退出码 0，保留历史测试告警。
- 跨进程租约：`lease_cross_process.rs` 真实启动第二个测试进程，验证同一会话互斥、释放后可重取。
- MCP 配置：用 `mcp_test_server.exe` 通过 `--mcp-config` 启动 8015，`/api/agent/tools` 出现 `test.echo`（source=host）。
- 单聊生成：8014 真实调用 `auto/deepseek-v4.1-flash`，SSE 返回“收到。”，`/api/usage` 记录 prompt 46 / completion 3。
- 导演来客：真实群聊中导演选择 `add_character`，生成“托克”角色卡、演员档案并加入群成员；随后以新角色 id 发言成功。冒烟群组和角色已清理，演示数据恢复为 2 个角色、10 个群。
- 进程稳定性：验证过程中曾有一次 8014 无日志退出，未复现；重启后连续多轮生成正常。归因未确认。
