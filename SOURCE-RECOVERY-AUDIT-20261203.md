# CYSJ 恢复工程验收（2026-12-03 第三轮）

## 结论

`E:\GitHub\CYSJ-hybrid-20261203` 已从“能编译、能启动、能读恢复数据”推进到“**单聊与群聊的生成租约、请求级配额、真实 usage 记账、MCP 配置与能力闸门、CLI 导演开关都已闭合**”。

当前可以确认：

- 恢复分支：`recovery-2026-12-03`
- 代码提交：`c50a0d4 recover: group usage/quota, group leases, cross-process quota ledger, MCP capabilities`
- `cargo check --workspace --all-targets` 通过
- `cargo test --workspace` 通过：**262 passed，0 failed，1 ignored doctest**
- `cargo clippy --workspace --all-targets` 退出码 0，零 warning
- `cargo fmt --all` 通过
- `cargo build -p dimworld-cli` 通过
- 8014 已用最终二进制启动，主舞台 200、4 个内置工具、10 个恢复群、2 个角色
- 群聊单轮真实生成已把上游 usage 记成 `kind:"group"`
- 跨进程配额账本已用两个真实进程验证：一个 200，一个 429
- MCP 工具能力位已从配置传到 `/api/agent/tools`，并在运行层验证拒绝/放行两条路径

它仍然不是原始 `.git` 的无损还原，也不是最新版 `creator/ensemble` 的逐字节副本。

## 1. 这一轮补了什么

### 1.1 群聊 usage 与配额结算

- `groups.rs` 在编译出 prompt 后按 `prompt_tokens + 1024` 预扣配额。
- `pump()` 返回的 `Reply` 解构出 `text/reasoning/usage`；上游有 usage 时用上游的 prompt/completion/cached，没有时回退本地估算。
- 生成成功后写 `record_generation_usage_tokens(..., "group", ...)`，再 `quota.record_actual(...)` 和 `quota.settle()`。
- 生成失败、上游错误、断流时，`QuotaReservation` 的 `Drop` 自动退回预扣。
- 单元测试新增断言：群聊生成后 `requests=1`，prompt/completion 均大于 0。

### 1.2 群聊生成租约

- `/api/groups/{group}/chats/{chat}/generate` 在读取群聊前获取 `kind="group"` 的跨进程租约；同一群会话并发生成返回 409。
- `/api/groups/{group}/chats/{chat}/scene` 也获取同一把租约，`/generate` 与 `/scene` 不能同时改同一个群 chat。
- 租约的 owner 用 `group_id`，不同群里的同名 chat 不会互相阻塞。
- 新增两个冲突测试：群聊单轮、群场景各一个；都验证第二次请求 409。

### 1.3 跨进程配额账本

- 移除 `ApiLimits.reserved_tokens` 和进程内 `AtomicU64`。
- 改为 `usage/quota-reservations.json` + `locks/quota.lock` 文件锁账本。
- `QuotaHold { tokens, expires_at_ms }`、`QuotaLedger { day_index, holds }`；跨日清空，清理超过 20 分钟 TTL 的残留预扣。
- `enforce_token_quota` 在锁内把“已记账用量 + 所有在途预扣”一起判断；预扣、释放、结算都在同一把锁内。
- `QuotaReservation` 保存 `hold_id`，`Drop`/`settle` 删除对应 hold。
- 测试 `quota_reservation_is_shared_across_state_instances` 验证两个 `ApiState` 共享同一账本；运行层再用两个真实进程做了验证。

### 1.4 MCP 能力位

- `McpServerConfig.capabilities` 默认 stdio 为 `Process + Network + Filesystem`；`McpHttpConfig.capabilities` 默认 `Network`。
- `mcp_config.rs` 支持 `process/network/filesystem/none`，`none` 不能与其它混用，未知值报错。
- `McpClient::parse_tools` 把 capabilities 写入每个 `ToolSpec::with_capabilities`。
- 运行层现在会按 `allow_process/allow_network/allow_filesystem` 拒绝 MCP 工具，而不是只看 `permission=read|write`。
- `mcp.example.json` 已补 capabilities 示例。

### 1.5 锁文件名与 CLI 导演开关

- `lease_file_name` 从完整 key 的十六进制改为 FNV-1a 64 位，文件名固定为 `lease-<16hex>.lock`；完整 key 仍留在进程内。
- 新增 `lease_file_name_is_bounded_and_stable`：4,096 字符 key 的文件名长度固定、稳定、不同 key 不同名。
- CLI 新增 `--director`、`--no-director`、`--director-mode full|economy|off`；默认仍读 `dimworld_DIRECTOR` / `dimworld_DIRECTOR_MODE`。
- `ApiState` 新增 `director_enabled`、`director_mode`；`director::mode(api)` 读 state，不再直接读环境变量。
- 8014 已改用 `--director --director-mode full` 启动，不再依赖环境变量。

## 2. 实测记录

### 2.1 编译与测试

```text
cargo fmt --all                         -> ok
cargo check --workspace --all-targets   -> Finished
cargo test --workspace                  -> 262 passed; 0 failed; 1 ignored doctest
cargo clippy --workspace --all-targets  -> exit 0，零 warning
cargo build -p dimworld-cli             -> Finished
```

最终 CLI：

```text
E:\cysj-target-api\debug\dimworld-cli.exe
26,837,504 bytes
SHA256 91C1EC6D53EA59774A0681B75EE11F3696708B5ACF0F9A5B5C1E12236EBD574B
```

### 2.2 实际运行

8014 当前：

```text
URL:      http://127.0.0.1:8014/
PID:      17240
数据目录: E:\GitHub\CYSJ-recovery-20261203\data-recovered-ui
Web 目录: E:\GitHub\CYSJ\web
参数:     --director --director-mode full
```

| 场景 | 结果 |
|---|---|
| 主舞台 `/` | 200 |
| `/api/agent/tools` | count=4，source 全为 builtin |
| `/api/groups` | 10 个恢复群，冒烟群已清理 |
| `/api/characters` | 2 个角色 |
| 群聊真实生成 | SSE 返回“收到。”，`message_count=2`；usage 尾部 `kind:"group"` prompt 175 / completion 3，导演 1,398 / 71 |
| 群聊并发冲突 | 单轮与场景两个测试都返回 409 |
| MCP 能力位 | 配置 `capabilities:["process"]` 后，`/api/agent/tools` 的 `test.echo` 返回 `["process"]` |
| MCP 拒绝路径 | `allow_process=false`：`test.echo` 被能力闸门拒绝，`tool_calls=0`，answer 说明“运行策略未允许子进程能力” |
| MCP 放行路径 | `allow_process=true`：`test.echo` 返回 `echo: hello`，`tool_calls=1` |
| 跨进程配额 | 8016/8017 共享数据目录、上限 1,100；一个 200 SSE，一个 429：“已用 0，在途 1070，本次预估 1070，上限 1100” |

### 2.3 恢复数据

8014 使用 `E:\GitHub\CYSJ-recovery-20261203\data-recovered-ui`：

- 1 个世界：`CYSJ-recovered`
- 10 个恢复群
- 2 个角色：白石凛、顾长川
- 36 个有消息的恢复会话
- 聊天候选：41 chats、3,401 messages

这些来自原始 SQLite 主库空闲页与 WAL 帧，不是原始聊天 JSONL；角色归属、swipes、chat header 和消息顺序不能保证与原始完全一致。

## 3. 当前规模

| 指标 | 数值 |
|---|---:|
| Rust 文件 | 57 |
| Rust 行数 | 38,949 |
| `dimworld-api/src/agent.rs` | 1,137 行 |
| `dimworld-api/src/director.rs` | 1,355 行 |
| `dimworld-api/src/ensemble.rs` | 1,404 行 |
| `dimworld-api/src/generate.rs` | 669 行 |
| `dimworld-api/src/groups.rs` | 1,022 行 |
| `dimworld-agent/src/runtime.rs` | 671 行 |
| `dimworld-agent/src/mcp.rs` | 1,690 行 |
| `dimworld-agent/src/planner.rs` | 184 行 |
| `dimworld-api/src/aux_stream.rs` | 42 行 |
| 全工作区测试 | 262 passed、0 failed、1 ignored doctest |

## 4. 仍然缺什么

按优先级：

1. **最新版 `creator.rs` / `ensemble.rs` 没有完全恢复**：当前仍是 2026-12-01 旧后端版本；`director.rs`、`generate.rs` 是旧版加补强，不是原始最新版。
2. **原始聊天数据不是完整恢复**：41 chats / 3,401 messages 是 SQLite 旧页与 WAL 的候选，不是原始聊天 JSONL；角色卡、群配置、世界书、swipes 和完整 header 仍缺。
3. **`planner.rs` 仍是简化版**：`NativeToolPlanner` / `LayeredPlanner` 只是 `JsonModelPlanner` 的类型别名。
4. **`tests.rs` 仍是空模块，`aux_stream.rs` 只保留主体**：测试代码没有恢复。
5. **MCP 只有静态配置文件入口**：还没有运行时增删 server、重连、工具刷新和 OAuth 交互式授权的 UI/API。
6. **配额账本没有做多进程压力测试**：当前验证了双进程互斥和 429，但没有并发 10+ 请求、进程崩溃恢复、跨日切换的压测；hold 最长占用 20 分钟。
7. **原始 `.git` 仍为 0%**：当前是 `recovery-2026-12-03` 上的新历史，不能冒充原始仓库。
8. **锁文件目录只增不减**：短名解决了文件名长度，但 `locks/` 下的锁文件会随会话数量累积，当前没有清理策略。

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
  --model auto/deepseek-v4.1-flash `
  --director --director-mode full
```

访问：

- 主舞台：`http://127.0.0.1:8014/`
- Agent：`http://127.0.0.1:8014/agent`
- 鉴权头：`x-dimworld-token: <token>`

加载 MCP server：

```powershell
cargo run -p dimworld-cli -- `
  --data-dir E:\GitHub\CYSJ-recovery-20261203\data-recovered-ui `
  --web-dir  E:\GitHub\CYSJ\web `
  --host 127.0.0.1 --port 8014 `
  --token <token> `
  --provider custom `
  --api-base http://127.0.0.1:3425/v1 `
  --api-key <key> `
  --model auto/deepseek-v4.1-flash `
  --mcp-config E:\GitHub\CYSJ-hybrid-20261203\mcp.example.json
```

## 6. 边界

- 这不是原始 Git 仓库的无损还原。
- 旧后端来自云主机 2026-12-01 备份，与最新 CYSJ 存在代差。
- 轨迹重建存在 447 处 Edit 冲突；同一文件可能混入不同时间点片段。
- 8012 仍是原始空数据目录；8013/8014 使用恢复数据演示目录。
- 源目录消失原因仍未确认；本机、云主机和 GitHub `haijiawe` 均未找到最新完整副本。
- MCP 能力位是宿主声明的策略边界，不是内核级隔离；stdio server 仍以宿主进程权限运行，除非配置了 `app_container`。

## 7. 本轮实际验证

- `cargo fmt --all`：通过。
- `cargo check --workspace --all-targets`：通过。
- `cargo test --workspace`：262 passed、0 failed、1 ignored doctest。
- `cargo clippy --workspace --all-targets`：退出码 0，零 warning。
- `cargo build -p dimworld-cli`：通过；二进制 SHA256 `91C1EC6D53EA59774A0681B75EE11F3696708B5ACF0F9A5B5C1E12236EBD574B`。
- 跨进程租约：`lease_cross_process.rs` 真实启动子进程，验证同一会话互斥、释放后可重取；锁文件名短名测试验证 4,096 字符 key 不会超长。
- 跨进程配额：8016/8017 两个真实进程共享 `usage/quota-reservations.json`，并发请求一个 200、一个 429，错误里的在途额度为 1,070。
- 群聊 usage：8014 真实调用 `auto/deepseek-v4.1-flash`，SSE 返回“收到。”，usage 尾部出现 `kind:"group"` 175/3 和导演 1,398/71。
- 群聊租约：单轮和场景各有一个 409 测试；覆盖 `/generate` 与 `/scene` 共用同一把群会话锁。
- MCP 能力：8015 用 `--mcp-config` 加载 `test.echo`，`/api/agent/tools` 显示 `capabilities:["process"]`；`allow_process=false` 时运行层拒绝，`true` 时真实回显 `hello`。
- CLI 导演：8014 不设置环境变量，只用 `--director --director-mode full` 启动成功。
- 清理：临时群、临时会话、MCP/配额测试目录和临时文件已删除；8015/8016/8017 已停止；8014 恢复为 10 个群、2 个角色。
