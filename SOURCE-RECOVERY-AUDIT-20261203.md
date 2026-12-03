# CYSJ 恢复工程验收（2026-12-03 第七轮）

## 结论

`E:\GitHub\CYSJ-hybrid-20261203` 已从“配额账本移出 async worker”继续推进到“**MCP 运行时状态可查、配置可热重载**”。

这一轮把 MCP 工具从 `ApiState` 里一个不可变的 `Vec` 拆成独立的可替换注册表：`mcp_tools: Arc<RwLock<Vec<Arc<dyn Tool>>>>`，并加上启动时配置路径和最近一次加载摘要。新增 `GET /api/agent/mcp` 与 `POST /api/agent/mcp/reload`；只有所有 server 都连接成功才整体替换，任一失败保留旧工具，避免一次网络抖动把所有 MCP 能力清空。

当前可以确认：

- 恢复分支：`recovery-2026-12-03`
- 本轮代码提交：`598ce81 recover: add MCP runtime status and reload`、`50eac6b recover: show MCP runtime status in agent settings`
- 本轮代码改动：MCP 工具注册表、状态接口、热重载接口、Agent 设置面板；新增运行时替换和失败保留旧工具测试
- `cargo fmt --all -- --check` 通过
- `cargo check --workspace --all-targets` 通过
- `cargo test --workspace` 通过：**281 个单测/集成测试 + 1 个 doctest 通过，0 failed，1 ignored doctest**
- `cargo clippy --workspace --all-targets` 退出码 0，零 warning
- `cargo build -p dimworld-cli` 通过
- 8014 已用本轮最终二进制启动：4 个内置工具、10 个恢复群、2 个角色，PID `32452`
- 独立 8015 真实 MCP 回归：`test.echo` 启动加载 1 个工具，工具目录 5 个；热重载成功；配置清空后回落到 4 个；恢复配置后回到 5 个
- 单工具、多步工具链、同一工具重复调用三次真实模型回归仍走原生路径
- 10 线程配额压测：上限 100、每笔 30，3 成功 7 拒绝
- 同一会话 50 次加锁/释放只保留 1 个 `lease-*.lock`

它仍然不是原始 `.git` 的无损还原，也不是最新版 `creator/ensemble` 的逐字节副本。当前重写的是请求与结算层，提示词体系和更细的业务分支仍以 2026-12-01 旧后端为底。

## 1. 这一轮重写了什么

### 1.1 设定师 `creator.rs`

- 每一轮尝试单独预扣配额：`estimate_prompt_tokens + max_tokens`。首轮超额直接返回 429；自修轮超额则保留首轮可用草稿，不再把结果一起丢掉。
- `run_model` 改用 `aux_stream::collect_stream`，统一 120 秒超时，不再自己维护一份流消费循环。
- 每次成功调用优先按上游 `ChatUsage` 记账，缺失时回退本地估算；usage 记录为 `kind:"creator"`、`character:"设定师"`。
- 保留原来的自修一次、结构化校验和 raw 回退行为。
- 空请求构造改用 `ChatRequest::default()`，避免协议新增字段时这里再次编译失败。

### 1.2 群像 `ensemble.rs`

- 在构建全部演员计划后，按每个演员的 `prompt_tokens + min(max_tokens, ACTOR_MAX_TOKENS)` 汇总预扣整轮配额。
- `QuotaReservation` 移入生成任务，演员与落盘完成、记忆回写任务启动后、导演后置前 `settle`；中途取消或断流由 `Drop` 退回。
- 演员额度在导演后置之前释放，避免仍在占用的演员预扣把导演挡住。
- `collect_actor_reply` 现在返回 `ChatUsage`；`run_actor_plan` 优先用上游 prompt/completion/cached 记账，缺失时回退 `plan.prompt_tokens` 和本地文本估算。
- 删除旧的 `record_generation_usage` 软记账函数，统一走 `record_generation_usage_tokens`。

### 1.3 `aux_stream.rs` 接入

- `lib.rs` 新增 `mod aux_stream;`，让此前存在但未编译的 `aux_stream.rs` 正式进入模块树。
- 该模块统一处理流消费、内容拼接、reasoning 拼接、usage 捕获和整体超时。
- 这解决了“文件存在但没人用、每个调用点各写一份流循环”的结构问题。

### 1.4 测试

新增或加强：

- `creator_draft_rejects_when_token_quota_is_too_small`：设定师首轮配额不足返回 429。
- 设定师成功路径断言 `requests=1`、usage 的 prompt/completion 大于 0。
- 群场景成功路径断言两个演员都产生 usage。
- `generate_group_scene_rejects_when_token_quota_is_too_small`：整轮预扣不足时场景直接拒绝。
- 保留群场景并发冲突 409 测试。

## 2. 累计已闭合的运行层

### 2.1 生成租约

- 单聊、群聊单轮、群场景共用跨进程文件租约：进程内 `HashSet` + `data/locks/lease-<16hex>.lock`。
- 同一会话并发生成返回 409；`/generate` 与 `/scene` 不能同时改同一个群 chat。
- key 为 `canonicalize(数据目录):kind:owner:chat`，不同群里的同名 chat 不互相阻塞。
- 锁文件名用 FNV-1a 64 位，固定 16 个十六进制字符，不受原始 key 长度影响。

### 2.2 配额账本

- `usage/quota-reservations.json` + `locks/quota.lock` 跨进程记账。
- `QuotaHold { tokens, expires_at_ms }`、`QuotaLedger { day_index, holds }`；跨日清空，过期 hold 清理。
- 预扣、释放、结算都在同一把锁内；`QuotaReservation` 的 `Drop` 负责退回未结算额度。
- 8016/8017 两个真实进程共享上限 1,100，并发请求一个 200、一个 429，错误里在途额度 1,070。

### 2.3 Agent 运行时

- 四个内置工具：`chat.search`、`memory.search`、`memory.write`、`dice.roll`。
- 写工具逐次审批：SSE `approval_required`、审批列表、批准/拒绝、断线自动拒绝。
- 运行中取消会同时打断规划器和工具调用。
- 工具闸门顺序：`tool_block_reason` → `spec.capabilities` → 写权限 / `limits.allow_write` → 审批 → 实际调用。

### 2.4 MCP

- `--mcp-config PATH`、`DIMWORLD_MCP_CONFIG`；支持 `servers` 数组和 Claude Desktop `mcpServers` 对象。
- 支持 stdio / HTTP / OAuth、`permission=read|write`、`tool_prefix`、`protocol_version`、`timeout_ms`、`clear_env`、`allowed_hosts`、`app_container`。
- `capabilities` 支持 `process/network/filesystem/none`，并真正进入运行层闸门。
- `test.echo` 已验证：`allow_process=false` 拒绝，`true` 返回 `echo: hello`。

### 2.5 群聊与导演

- 群聊单轮 `/generate` 和 `/scene` 都走群会话租约与请求级预扣。
- 群场景支持多演员、指定发言者、悄悄话、失败跳过和部分成功。
- 导演后置支持 `full/economy/off`，可自动加来客；来客落成真实角色卡、演员档案和群成员。
- CLI 提供 `--director`、`--no-director`、`--director-mode`，不再依赖环境变量。

## 3. 实测记录

### 3.1 编译与测试

```text
cargo fmt --all                         -> ok
cargo check --workspace --all-targets   -> Finished
cargo test --workspace                  -> 281 passed; 0 failed; 1 ignored doctest
cargo clippy --workspace --all-targets  -> exit 0，零 warning
cargo build -p dimworld-cli             -> Finished
```

最终 CLI：

```text
E:\cysj-target-api\debug\dimworld-cli.exe
27,120,640 bytes
SHA256 C28471C1EF46EB24E00FF04B6476A8B46AD97F0760B908C26C61BAC696335128
```

### 3.2 实际运行

8014 当前：

```text
URL:      http://127.0.0.1:8014/
PID:      32452
数据目录: E:\GitHub\CYSJ-recovery-20261203\data-recovered-ui
Web 目录: E:\GitHub\CYSJ\web
参数:     --director --director-mode full
```

| 场景 | 结果 |
|---|---|
| 主舞台 `/` | 200 |
| `/api/agent/tools` | count=4，source 全为 builtin |
| `/api/groups` | 10 个恢复群，探针群已清理 |
| `/api/characters` | 2 个角色 |
| 设定师真实调用 | HTTP 200；返回“深夜便利店夜班店员”角色草稿；usage `kind:"creator"` 402 / 227 |
| 群像真实调用 | SSE `scene_done`，`spoke=2`、`failed=0`，两个演员都返回“收到。” |
| 群像 usage | 白石凛 884 / 3，顾长川 924 / 3，导演 1,488 / 68 |
| 群像并发冲突 | `/generate` 与 `/scene` 共用租约，第二次请求 409 |

### 3.3 恢复数据

8014 使用 `E:\GitHub\CYSJ-recovery-20261203\data-recovered-ui`：

- 1 个世界：`CYSJ-recovered`
- 10 个恢复群
- 2 个角色：白石凛、顾长川
- 36 个有消息的恢复会话
- 聊天候选：41 chats、3,401 messages

这些来自原始 SQLite 主库空闲页与 WAL 帧，不是原始聊天 JSONL；角色归属、swipes、chat header 和消息顺序不能保证与原始完全一致。

## 4. 当前规模

| 指标 | 数值 |
|---|---:|
| Rust 文件 | 53 |
| Rust 行数 | 40,030 |
| `dimworld-api/src/creator.rs` | 611 行 |
| `dimworld-api/src/ensemble.rs` | 1,434 行 |
| `dimworld-api/src/aux_stream.rs` | 42 行 |
| `dimworld-api/src/lib.rs` | 3,407 行 |
| `dimworld-api/src/agent.rs` | 1,214 行 |
| 全工作区测试 | 281 passed、0 failed、1 ignored doctest |

## 5. 仍然缺什么

按优先级：

1. **最新版 `creator.rs` / `ensemble.rs` 的提示词与细节业务没有逐字恢复**：当前保留了 2026-12-01 旧后端的提示词体系，请求、超时、配额和 usage 已按现契约重写，但不能称为最新版逐字节副本。
2. **原始聊天数据不是完整恢复**：41 chats / 3,401 messages 是 SQLite 旧页与 WAL 的候选；角色卡、群配置、世界书、swipes 和完整 header 仍缺。
3. **MCP 有状态与热重载，但没有运行时增删 server**：`GET /api/agent/mcp` 和 `POST /api/agent/mcp/reload` 已可用；增删 server 仍需改配置文件后重载，OAuth 交互式授权和前端按钮未做。
4. **原始 `.git` 仍为 0%**：当前是 `recovery-2026-12-03` 上的新历史，不能冒充原始仓库。
5. **锁文件目录仍不自动清理**：短名和复用已验证，`locks/` 规模由会话/群数量决定；不做自动删除是为了避开解锁与新建文件之间的 inode 竞态。
6. **配额路径已移出 async worker，但 `Drop` 仍是同步兜底**：正常预扣、检查和显式结算都走 `spawn_blocking`；取消/断流时若来不及显式结算，`Drop` 会在当前线程做一次短文件锁。极端取消风暴尚未单独压测。
7. **MCP 能力位是策略边界，不是内核级隔离**：stdio server 仍以宿主进程权限运行，除非配置 `app_container`。

## 6. 怎么运行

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

加载 MCP server 时追加：

```powershell
  --mcp-config E:\GitHub\CYSJ-hybrid-20261203\mcp.example.json
```

## 7. 边界

- 这不是原始 Git 仓库的无损还原。
- 旧后端来自云主机 2026-12-01 备份，与最新 CYSJ 存在代差。
- 轨迹重建存在 447 处 Edit 冲突；同一文件可能混入不同时间点片段。
- 8012 仍是原始空数据目录；8013/8014 使用恢复数据演示目录。
- 源目录消失原因仍未确认；本机、云主机和 GitHub `haijiawe` 均未找到最新完整副本。
- MCP 能力位是宿主声明的策略边界，不是内核级隔离；stdio server 仍以宿主进程权限运行，除非配置了 `app_container`。

## 8. 第五轮实际验证

- `cargo fmt --all -- --check`：通过。
- `cargo check --workspace --all-targets`：通过。
- `cargo test --workspace`：278 个单测/集成测试 + 1 个 doctest 通过、0 failed、1 ignored doctest。
- `cargo clippy --workspace --all-targets`：退出码 0，零 warning。
- `cargo build -p dimworld-cli`：通过；二进制 26,994,688 字节，SHA256 `0A22EA53BE65B7C7D642B95C499983AAC824D9D397FB3A2CE154733FB412B45A`。
- 8014 用该二进制启动，PID `36716`；4 个内置工具、10 个恢复群、2 个角色。
- 单工具真实回归：`dice.roll` 一次，`status=completed`，答复“掷出的二十面骰结果是 4 点。”，usage 659 / 25。
- 多步工具链：`chat.search` → `dice.roll`，2 次工具调用，usage 1,128 / 55；答复同时总结 0 条搜索结果和 1d6=2。
- 同一工具重复调用：连续两次 `dice.roll(1d6)` 都真实执行，usage 1,087 / 64；证明原生历史回喂后不会误把合法的重复调用去重。
- `service.err.log` 没有“原生工具调用失败/回退 JSON”记录，三次回归都走原生路径。
- 设定师/群像第三、四轮证据仍有效，见 `RECOVERY-STATUS-20261203.md` 第 9、10 节。

## 9. 原生工具与配额收口

- `dimworld-llm`：`ChatRequest.tools`、`ChatToolSpec`、`ChatToolCall.index`；OpenAI/Anthropic/Gemini 请求体与 SSE tool call 解析；`InMessage` 增加 `tool_calls/tool_call_id`，三类协议都支持工具历史回喂。
- `dimworld-agent`：`NativeToolPlanner`、`LayeredPlanner`；原生失败回退 JSON；`tests.rs` 8 个回归测试；上游无 usage 时本地估算兜底。
- `dimworld-api`：Agent 两处 planner 改为 `LayeredPlanner`；新增真实 10 线程并发预扣测试，上限 100、每笔 30，固定 3 成功 7 拒绝。
- `dimworld-store`：同一会话 50 次加锁/释放只保留 1 个 `lease-*.lock`，证明锁文件按 key 复用、不随请求次数增长。
- 第五轮残余风险：配额账本仍用同步 `std::fs::File::lock()` 包住读改写，在 async 上下文直接调用；高并发下可能阻塞 tokio worker。该风险已在第六轮处理。

## 10. 第六轮：配额账本移出 async worker

### 10.1 改了什么

- `enforce_token_quota` 改为 `async fn`，内部通过 `ApiState::blocking` 把 `usage_summary` 和 `with_quota_ledger` 放到 `spawn_blocking`；五个调用点（creator、ensemble、generate、groups、director）改为 `.await?` / `.await.is_err()`。
- `reserve_token_quota_for` 的账本读改写同样走 `state.blocking`，async 线程不再直接拿同步文件锁。
- `QuotaReservation::settle` / `settle_agent` 改为 `release_async`，显式结算也走阻塞线程池；`Drop` 保留 `release_blocking` 作为无法 await 时的兜底。
- 新增 `enforce_token_quota_counts_active_holds_without_blocking_worker`：空账本放行 → 整额预扣占满 → 检查返回 429 → 结算后恢复放行。
- 10 线程压测注释同步改为“预扣和显式结算内部已切到 spawn_blocking”。
- 代码提交：`905d438 recover: move quota ledger IO off async workers`。

### 10.2 验证结果

```text
cargo fmt --all                                      -> ok
cargo test -p dimworld-api quota -- --nocapture      -> 7 passed; 0 failed
cargo test --workspace                               -> 279 passed; 0 failed; 1 ignored doctest
cargo clippy --workspace --all-targets               -> exit 0，零 warning
cargo build -p dimworld-cli                          -> Finished
```

新二进制：

```text
E:\cysj-target-api\debug\dimworld-cli.exe
27,077,632 bytes
SHA256 15307FCECB2AEDAE89CE1234638D968DB3FD473AFC449DCCBE0DBD4771FAFE37
```

8014 已用新二进制重启，PID `27972`，健康检查、主舞台、Agent 页面均 200；数据仍是 10 个恢复群、2 个角色。

真实生成冒烟：`POST /api/generate`（顾长川 / default，输入“只回一句：收到。”）返回 200，SSE 以 `{"type":"done","text":"收到。","message_count":3}` 结束；验证后把会话文件恢复为原始 470 字节，`service.err.log` 为空。

### 10.3 和 2026-12-01 旧后端（“1 号”）的关系

- 旧后端已有 `creator.rs` / `ensemble.rs` 的提示词体系、群聊接话规则、导演逻辑，以及基础的 `enforce_token_quota` / `record_generation_usage`。
- 旧后端没有：creator 的逐轮配额预扣、跨进程 `quota-reservations.json` 账本、Agent 原生工具协议与工具历史回喂、MCP 配置入口、请求级 `QuotaReservation`。
- 因此“1 号没做这些么”要分两层看：提示词和群聊业务它做了，当前也保留了；配额账本、原生工具、MCP 和跨进程租约是恢复后补的，不是 1 号原有能力。

## 11. 第七轮：MCP 运行时状态与热重载

### 11.1 改了什么

- `ApiState` 新增 `mcp_tools: Arc<RwLock<Vec<Arc<dyn Tool>>>>`、`mcp_config_path: Option<PathBuf>`、`mcp_status: Arc<Mutex<McpRuntimeStatus>>`；原先宿主注入的 `agent_tools: Vec<Arc<dyn Tool>>` 保持不变，SDK 接入方式不被破坏。
- `build_registry` 同时注册宿主工具和当前 MCP 工具；`/api/agent/tools` 把 MCP 工具标为 `source:"host"`。
- 新增 `GET /api/agent/mcp`：返回是否配置、配置路径、MCP 工具数、宿主工具数、最近一次连接成功/失败列表和加载时间。
- 新增 `POST /api/agent/mcp/reload`：只读启动时 `--mcp-config` 的路径，不接受请求方传路径。只有所有 server 都连接成功才整体替换；任一失败则保留旧工具，返回 `ok:false`、`applied:false` 和失败列表。
- CLI 启动时把 MCP 工具和加载摘要装入新字段；`dimworld-sdk` 与 `examples/embed` 补默认空注册表。
- 新增测试 `mcp_runtime_tools_replace_and_list_as_host`、`mcp_reload_failure_keeps_old_tools`。

### 11.2 验证

```text
cargo fmt --all                                   -> ok
cargo check --workspace --all-targets             -> Finished
cargo test --workspace                            -> 281 passed; 0 failed; 1 ignored doctest
cargo clippy --workspace --all-targets            -> exit 0，零 warning
cargo build -p dimworld-cli                       -> Finished
```

真实 MCP 回归（独立 8015，临时数据目录，`mcp_test_server.exe`）：

- 启动配置 1 个 server、1 个工具 `test.echo`；`/api/agent/mcp` 返回 `configured:true`、`tools:1`、`connected:["test (1 个工具)"]`。
- `/api/agent/tools` 返回 5 个工具，`test.echo` 的 `source` 为 `host`。
- `POST /api/agent/mcp/reload` 返回 `ok:true`、`applied:true`、`tools:1`。
- 把配置改成 `{"servers":[]}` 后重载，工具目录回到 4 个；恢复配置再重载，回到 5 个。
- Agent 设置抽屉“可用工具”下新增 MCP 状态行和重载按钮。真实浏览器验证：正常配置显示“MCP 1 个工具 · 1/1 个 server”、工具 5/5；把命令改成不存在的路径后点击重载，页面显示“重载失败，已保留旧工具”并给出失败原因，工具仍为 5/5；恢复配置再重载，状态回到正常。
- 临时 8015、配置目录和测试 server 已清理。

8014 已换新二进制：27,120,640 字节，SHA256 `C28471C1EF46EB24E00FF04B6476A8B46AD97F0760B908C26C61BAC696335128`；PID `32452`，4 个内置工具、10 个恢复群、2 个角色，主舞台和 Agent 页均 200。当前未配置 `--mcp-config`，因此 `/api/agent/mcp` 返回 `configured:false`，重载返回 400；这是预期行为。

### 11.3 仍缺

- 运行时增删 server 还没有独立 API：现在要改配置文件再调 `reload`，没有“把某个 server 写回配置/删除某个 server”的接口。
- OAuth 交互式授权仍未做；当前 OAuth 只在配置里给 token_url/client 信息，不能弹授权页、接收回调或刷新 token。
- `creator/ensemble` 最新版提示词、原始聊天 JSONL/角色卡/世界书/swipes、原始 `.git` 仍未找回。
