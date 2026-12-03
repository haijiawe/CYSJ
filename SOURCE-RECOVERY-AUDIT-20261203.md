# CYSJ 恢复工程验收（2026-12-03 第八轮）

## 结论

`E:\GitHub\CYSJ-hybrid-20261203` 已从“MCP 状态可查、配置可热重载”继续推进到“**MCP server 可在运行时增删**”。

这一轮新增 `POST /api/agent/mcp/servers` 和 `DELETE /api/agent/mcp/servers/{name}`。接口不直接改工具表，而是先改配置 JSON，在临时文件上完成一次真实连接；全部 server 连接成功后才原子替换配置和工具。新增坏 server 会返回 400，配置文件保持不变，旧工具继续可用。`GET /api/agent/mcp` 也补了安全的 server 摘要，Agent 设置面板可以直接列出、新增和删除 server。

当前可以确认：

- 恢复分支：`recovery-2026-12-03`
- 本轮代码提交：`8cd50be recover: add runtime MCP server management`
- 本轮代码改动：运行时增删 server、配置原子替换、状态 server 摘要、Agent 设置面板增删表单
- `cargo fmt --all -- --check` 通过
- `cargo check --workspace --all-targets` 通过
- `cargo test --workspace` 通过：**289 个单测/集成测试 + 1 个 doctest 通过，0 failed，1 ignored doctest**
- `cargo clippy --workspace --all-targets` 退出码 0，零 warning
- `cargo build -p dimworld-cli` 通过
- 8014 已用本轮最终二进制启动：4 个内置工具、10 个恢复群、2 个角色，PID `35160`
- 独立 8015 真实 MCP 回归：空配置 4 个工具；新增 `test` 后 5 个；再加 `test2` 后 6 个；删除 `test2` 后 5 个；坏 server 返回 400 且配置未变；最后删除 `test` 回到 4 个
- Agent 设置面板真实浏览器回归：新增、删除、状态刷新和失败保留都可用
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
cargo test --workspace                  -> 289 passed; 0 failed; 1 ignored doctest
cargo clippy --workspace --all-targets  -> exit 0，零 warning
cargo build -p dimworld-cli             -> Finished
```

最终 CLI：

```text
E:\cysj-target-api\debug\dimworld-cli.exe
27,207,680 bytes
SHA256 7E3BB9081C9F4412CB44D5D83014F3C06A24E749CE8F623B36C843FF9E0E2DB9
```

### 3.2 实际运行

8014 当前：

```text
URL:      http://127.0.0.1:8014/
PID:      35160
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
| Rust 文件 | 58 |
| Rust 行数 | 40,926 |
| `dimworld-api/src/creator.rs` | 611 行 |
| `dimworld-api/src/ensemble.rs` | 1,434 行 |
| `dimworld-api/src/aux_stream.rs` | 42 行 |
| `dimworld-api/src/lib.rs` | 3,482 行 |
| `dimworld-api/src/agent.rs` | 1,223 行 |
| `dimworld-api/src/mcp_admin.rs` | 442 行 |
| 全工作区测试 | 289 passed、0 failed、1 ignored doctest |

## 5. 仍然缺什么

按优先级：

1. **最新版 `creator.rs` / `ensemble.rs` 的提示词与细节业务没有逐字恢复**：当前保留了 2026-12-01 旧后端的提示词体系，请求、超时、配额和 usage 已按现契约重写，但不能称为最新版逐字节副本。
2. **原始聊天数据不是完整恢复**：41 chats / 3,401 messages 是 SQLite 旧页与 WAL 的候选；角色卡、群配置、世界书、swipes 和完整 header 仍缺。
3. **MCP 运行时增删已可用，但授权与外部并发未完成**：`POST /api/agent/mcp/servers`、`DELETE /api/agent/mcp/servers/{name}` 和设置面板已可用；OAuth 交互式授权仍未做，增删用进程内锁串行化，外部手改配置仍可能与 API 写配置竞争，`servers` 数组里没有 `name` 的条目前端无法按名删除。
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

### 11.3 第七轮当时仍缺

- 运行时增删 server 还没有独立 API：现在要改配置文件再调 `reload`，没有“把某个 server 写回配置/删除某个 server”的接口。
- OAuth 交互式授权仍未做；当前 OAuth 只在配置里给 token_url/client 信息，不能弹授权页、接收回调或刷新 token。
- `creator/ensemble` 最新版提示词、原始聊天 JSONL/角色卡/世界书/swipes、原始 `.git` 仍未找回。

## 12. 第八轮：MCP server 运行时增删

### 12.1 改了什么

- 新增 `crates/dimworld-api/src/mcp_admin.rs`：`upsert_server`、`delete_server`、配置规范化、`servers` 数组与 `mcpServers` 对象两种形态的增删、安全摘要。
- 新增 `POST /api/agent/mcp/servers`：请求体就是 server 配置对象，必须有非空 `name`；同名更新，不同名追加。
- 新增 `DELETE /api/agent/mcp/servers/{name}`：同时按 `servers[].name`、`mcpServers` 的 key 和显式 `name` 匹配删除，名称不存在返回 404。
- 写配置采用“预览连接 → 原子替换”：
  1. 读当前配置到内存；
  2. 写入同目录临时文件 `.<name>.<pid>.<seq>.tmp`；
  3. 调 `load_mcp_config` 对临时文件做一次完整连接；
  4. 任一 server 失败返回 400，删除临时文件，实际配置和旧工具不变；
  5. 全部成功才 `rename` 覆盖实际配置，再整体替换 `mcp_tools` 和 `mcp_status`。
- `GET /api/agent/mcp` 增加 `servers` 摘要和 `config_error`。摘要只返回 `name`、`enabled`、`transport`、`permission`、`tool_prefix`，不返回 command/url/headers/env/oauth。
- `ApiError` 增加 `message()`，供状态摘要取错误文本。
- Agent 设置面板“可用工具”下新增 server 列表和删除按钮；“新增 / 更新 server”JSON 文本域默认折叠，未配置 `--mcp-config` 时整个表单隐藏。
- 前端新增 `renderMcpServers`、`addMcpServer`、`removeMcpServer`；保存或删除后同时刷新工具目录和 MCP 状态。

### 12.2 验证

```text
cargo fmt --all                                   -> ok
cargo check --workspace --all-targets             -> Finished
cargo test --workspace                            -> 289 passed; 0 failed; 1 ignored doctest
cargo clippy --workspace --all-targets            -> exit 0，零 warning
cargo build -p dimworld-cli                       -> Finished
```

真实 8015 回归（临时数据目录 + `mcp_test_server.exe`）：

- 空配置：工具 4 个。
- 新增 `test`（`test.` 前缀、`process` 能力）：返回 `applied:true`、`tools:5`，工具列表出现 `test.echo`。
- 新增 `test2`：工具 6 个。
- 删除 `test2`：工具 5 个。
- 新增不存在的命令 `bad`：HTTP 400，错误含 `系统找不到指定的文件。 (os error 2)`，配置文件逐字不变，工具仍 5 个。
- 删除 `test`：工具 4 个，配置回到 `{"servers":[]}`。

Agent 设置面板真实浏览器回归：

- 新增 `test` 后显示“MCP 1 个工具 · 1/1 个 server”、工具 5/5，server 行含 `test`、stdio、启用、读、`test.` 和删除按钮。
- 点击删除后显示“MCP 0 个工具 · 0/0 个 server”、工具 4/4，toast 为“MCP server test 已删除”。
- 通过 JSON 文本域重新添加成功，toast 为“MCP server test 已保存”。
- 未配置 `--mcp-config` 的 8014 上，表单隐藏，状态显示“MCP 未配置”，工具 4/4。

8014 已换本轮最终二进制：27,207,680 字节，SHA256 `7E3BB9081C9F4412CB44D5D83014F3C06A24E749CE8F623B36C843FF9E0E2DB9`；PID `35160`，4 个内置工具、10 个恢复群、2 个角色，主舞台和 Agent 页均 200。

### 12.3 仍缺

- OAuth 交互式授权仍未做；当前 OAuth 只在配置里给 token_url/client 信息，不能弹授权页、接收回调或刷新 token。
- 增删用进程内 `tokio::sync::Mutex` 串行化；外部同时手改配置文件仍可能与 API 写配置竞争，没有跨进程配置锁。
- `GET /api/agent/mcp` 在 async handler 里同步读配置文件生成 `servers` 摘要；文件很小，但严格说仍在 async worker 上做同步 IO。
- `servers` 数组里没有 `name` 的条目前端无法按名删除；加载器会生成 `server-N`，但删除接口目前只匹配显式名称。
- `creator/ensemble` 最新版提示词、原始聊天 JSONL/角色卡/世界书/swipes、原始 `.git` 仍未找回。

## 13. 第九轮：MCP 管理全量补齐（2026-12-03）

这一轮把上一节列出的 MCP 缺口全部落到可运行代码，不再只做“最小三块”。

### 13.1 配置写入与并发

- `ApiState.mcp_config_path` 改为 `Arc<RwLock<Option<PathBuf>>>`，运行时可以切换配置文件。
- `ApiState.mcp_oauth_pending` 保存一次性 OAuth state / PKCE verifier，10 分钟过期。
- 新增 `ConfigWriteLock`：进程内 `tokio::sync::Mutex` 串行化，配置旁 `.lock` 文件做跨进程短临界区；最多等 5 秒，超时返回 409；加锁放在 `spawn_blocking`。
- 每次写配置前自动备份到 `<配置父目录>/mcp-backups/<配置文件名去扩展名>/`，每个配置保留最近 20 份；恢复前再备份当前配置。

### 13.2 单 server 与批量配置

- `GET/PUT/PATCH/DELETE /api/agent/mcp/servers/{name}`；PUT 支持安全改名，重名 409；PATCH 用于启停和局部字段，禁止改 `name`。
- `POST /api/agent/mcp/test` 接收任意 server JSON，在临时目录写单 server 配置做真实连接，不写实际配置。
- `POST /api/agent/mcp/servers/{name}/test` 测当前配置中的某个 server。
- `POST /api/agent/mcp/import` 接受 `servers` 数组、`mcpServers` 对象，以及旧版导出接口包了一层 `{config: ...}` 的形态；全部连接成功才替换。无 `servers` / `mcpServers` 的对象返回 400，避免误清空配置。
- `GET /api/agent/mcp/export` 直接返回可再导入的根配置，不再包 `{ok,path,config}`。最终真实 UI 导入验证发现旧包装会被当成配置写回，已在本轮修正。
- `PUT /api/agent/mcp/config`，body `{path, create}`；路径为空清除配置路径和工具；不存在且 `create=true` 时创建 `{"servers":[]}`。
- `servers` 数组里没有 `name` 的条目使用 `server-{index}` 作为有效名称，查找、删除、摘要都按生成名工作。

### 13.3 OAuth 授权码 + PKCE

- `McpOAuthConfig` / `RawOAuth` 增加 `authorization_url`、`redirect_uri`、`access_token`、`refresh_token`、`expires_at_ms`。
- `fetch_oauth_token` 优先使用未过期 access token；过期且有 refresh token 时走 `grant_type=refresh_token`，失败回退 client_credentials。
- `POST /api/agent/mcp/servers/{name}/oauth/start` 生成 state + verifier，返回带 `response_type=code`、`state`、`code_challenge`、`code_challenge_method=S256`、scope 的授权 URL。
- 回调 `GET /oauth/mcp/callback` 在 `require_token` 层之后注册，浏览器直接打开不需要自定义鉴权头；靠一次性 state 防伪。换到 token 后写回该 server 的 `oauth` 对象并重载配置。
- 新增 `sha2`、`base64` 直接依赖，`url` 改为直接依赖。

### 13.4 resources / prompts

- `McpClient` 增加 `list_resources`、`read_resource`、`list_prompts`、`get_prompt`。
- `mcp_config.rs` 增加 `connect_configured_server(path, name)`，按配置找 server 并复用 `connect_server`；禁用的 server 拒绝连接。
- API：`GET /servers/{name}/resources`、`POST /resources/read`、`GET /servers/{name}/prompts`、`POST /prompts/get`。每次请求按需连接，不缓存 client。

### 13.5 前端 MCP 面板

- server 行显示连接状态点、名称、transport/启用/权限/tool_prefix/tool_count/oauth 状态；操作：编辑、测试、启停、重新授权、资源、提示词、删除；失败显示 `last_error`。
- 配置路径输入 + “切换 / 创建” + “清除”，解决 8014 启动时未配置 `--mcp-config` 时表单不可用的问题。
- 导出配置、导入配置、刷新备份、备份列表/恢复。
- 编辑入口 GET 完整 server JSON 预填 textarea，按钮变“保存修改”；取消编辑恢复新增状态。
- 资源/提示词只读弹窗，支持读取资源、按参数 JSON 取提示词。
- 真实 UI 导入用 `DataTransfer` + `File` 走完整 change 事件，确认弹窗、试连、状态刷新和 toast 都验证过。

### 13.6 验证

```text
cargo fmt --all                                  -> ok
cargo test --workspace                           -> 298 passed; 0 failed; 0 ignored
cargo clippy --workspace --all-targets           -> exit 0，零 warning
cargo build -p dimworld-cli                      -> Finished
```

API 单测 112；`mcp_admin` 模块 8 个测试。最终二进制 `E:\cysj-target-api\debug\dimworld-cli.exe`，27,837,440 字节，SHA256 `65F38DA1379AC770FC74A72FEE58099D2B858F5AF0A830AAEFEB30A4BD9C221A`。

真实 API 回归（8016，最终二进制）：

- `GET /export` 顶层只有 `servers`，2 个 server。
- 用导出的根配置 `POST /import` 返回 `applied:true`、`tools:1`、`connected:["probe (1 个工具)"]`，状态恢复 1 个工具 / 2 个 server。
- `POST /import` 传 `{"ok":true}` 返回 400，配置未被清空。
- OAuth start 返回 `pkce=S256`，授权 URL 含 `code_challenge_method=S256`；无效 state 回调返回 200 错误页，含“不存在或已经使用过”。

8016、OAuth mock 与探针进程在验证后已停止，`mcp-full-smoke` 临时目录已删除。

真实浏览器回归：

- 8016 1440 设置面板：`MCP 1 个工具 · 1/1 个 server`，工具 5/5；`probe` 与 `oauthprobe` 两行操作按钮齐全；资源弹窗可读 `mem://welcome`；提示词 `greet` 可用 `{"who":"UI"}` 取到 `hello UI`；停用/启用、配置路径切换均正常。
- 8016 1024×768：设置面板宽 758px，MCP 路径/导入/导出/备份可见，server 行在滚动区完整显示，无横向溢出。
- 8014 1440 未配置态：`MCP 未配置`、工具 4/4、路径输入为空、无 server 行；页面加载 `agent.js?v=1796301000`，控制台无报错。

### 13.7 仍然存在的限制

> 下面第 1–3 项已在第 14 节（第十轮）补齐；本节保留当时的交付状态。

1. `PUT /api/agent/mcp/config` 的路径只在当前进程有效；8014 重启后仍回到启动参数状态，不会自动恢复上次 UI 设置的路径。
2. OAuth refresh token 换到的新 token 在运行时内存中使用，未把轮换后的 refresh token 回写磁盘。
3. resources/prompts 每次请求重新连接 server（stdio 会启动子进程），没有复用 `McpClient` 缓存；功能可用，但高频浏览有启动成本。
4. 原始聊天 JSONL、角色卡、世界书、swipes、完整 header 和原始 `.git` 仍未找回；`creator/ensemble` 不是最新版逐字副本。

## 14. 2026-12-03 第十轮：补齐 MCP 三个技术边界

### 14.1 已落地

- 配置路径持久化：数据目录新增 `mcp-config-path.json`。`PUT /api/agent/mcp/config` 成功切换后写入，清空路径时删除；CLI 未显式传 `--mcp-config` 时读取该指针并加载。显式 `--mcp-config` 仍优先，指针失效时按未配置启动，不会阻塞启动。
- OAuth token 回写：`dimworld-agent` 新增公开的 `refresh_mcp_oauth_token` 与 `mcp_oauth_token_is_fresh`。API 在切换配置、重载、单 server 测试和 resources/prompts 重连前，把过期且带 refresh token 的 server 刷新一次，并将 `access_token`、轮换后的 `refresh_token`、`expires_at_ms` 原子写回配置；写回前自动备份。
- resources/prompts 连接复用：`mcp_admin` 增加进程内 `McpClient` 缓存，key 为配置路径 + server 名 + 配置修改时间；命中直接复用，配置写入/路径切换/备份恢复/清空时整体失效；单次请求失败会驱逐该 server，下一次重连。缓存上限 32 个，超过后淘汰最早插入项。
- 兼容性：不改变已有 API 形状，不改变 `GET /export` 的根配置返回，不回退上一轮 MCP 增删改查能力。

### 14.2 验证

```text
cargo fmt --all                                  -> ok
cargo test --workspace                           -> 302 passed; 0 failed; 0 ignored
cargo clippy --workspace --all-targets -- -D warnings -> exit 0，零 warning
cargo build -p dimworld-cli                      -> Finished
```

新二进制：`E:\cysj-target-api\debug\dimworld-cli.exe`，27,923,456 字节，SHA256 `3A172C0F9F92A6E7BEC21DFC6CED504BDF4544B61356D8D339F1B0F089B133FE`。

真实 API 回归（8017，独立数据目录 + Python MCP 探针 + OAuth HTTP mock）：

- 通过 `PUT /api/agent/mcp/config` 切到过期 token 配置：mock 收到 `refresh_token=refresh-1`，配置写回 `access_token=access-2`、`refresh_token=refresh-2`、新的 `expires_at_ms`；数据目录出现 `mcp-config-path.json`。
- 停止 8017，把配置改回过期 `refresh-2`，不带 `--mcp-config` 重启：日志出现“沿用上次在界面里选择的 MCP 配置路径”，mock 收到 `refresh_token=refresh-2`，配置写回 `access-3` / `refresh-3`；`GET /api/agent/mcp` 显示 `configured:true` 和该路径。
- 切到 stdio 探针配置后，连续两次 `GET /resources`、两次 `GET /prompts`：探针启动日志只增加 1 次（`starts_before=1 -> starts_after=2`），说明后三次复用了同一个 `McpClient`。
- 手工改写 stdio 配置后再取 resources：探针启动日志再增加 1 次，说明配置修改时间变化会让缓存失效。
- `PUT /api/agent/mcp/config` 传空路径：返回 `configured:false`，`mcp-config-path.json` 被删除。

验证后已停止 8017、OAuth mock，清理探针进程和 `three-boundaries-smoke` 临时目录。8014 用新二进制重启（PID `35844`），仍保持未配置 MCP，4/4 内置工具，`/api/health` 200。

### 14.3 仍然存在的限制

1. 原始聊天 JSONL、角色卡、世界书、swipes、完整 header 和原始 `.git` 仍未找回；这不是本轮代码能补回的内容。
2. resources/prompts 缓存只覆盖这两个只读接口；Agent 工具调用仍使用启动/重载时注册的 `McpClient`，长时间运行后 token 过期需要重载 MCP 才会换新 token。
3. SQLite/文件级多进程配置写锁仍按上一轮策略工作；锁文件不自动删除。



## 15. 2026-12-03 第十一轮：MCP OAuth 自动续期

### 15.1 已落地

- `agent::reload_mcp_runtime`：把原来只在 HTTP handler 里的重载逻辑抽成共享函数，工具替换、状态更新和失败保留旧工具的行为不变。
- `dimworld_api::refresh_mcp_runtime_tokens`：检查当前配置路径，调用已有的全量 OAuth 刷新；只有实际写回 token 时才重载 MCP 工具，没配置或 token 仍新鲜时直接返回。
- `dimworld_api::spawn_mcp_token_refresh`：进程启动后每 15 秒检查一次；刷新成功后重载，重载失败只记录 warning 并保留旧工具。
- `dimworld-cli` 在 `ApiState` 组装完成后启动该后台任务；没有 MCP 配置时不会读文件、不会重连，也不会刷日志。`interval` 的第一拍被显式跳过，避免启动阶段重复刷新。`prepare_run` 在构建工具注册表前再调用一次 `refresh_mcp_runtime_tokens`，用户刚好处在两次轮询之间发起 run 时也不会拿到过期 token。

### 15.2 验证

```text
cargo fmt --all                                        -> ok
cargo test --workspace                                 -> 302 passed; 0 failed; 0 ignored
cargo clippy --workspace --all-targets -- -D warnings  -> exit 0，零 warning
cargo build -p dimworld-cli                            -> Finished
```

新二进制（release）：`E:\cysj-target-api\release\dimworld-cli.exe`，19,915,264 字节，SHA256 `736B179E52CFB65770C22CD093CA71B0E4CE3125333FB6F6E1454A865B4CEC39`。

真实 API 回归（8017，Python HTTP MCP mock 9098 + OAuth mock 9099，`expires_in=2`）：

- 启动后 mock 依次收到 `refresh-0`、`refresh-1`，MCP 用 `access-2` 完成 initialize / tools/list，`/api/agent/tools` 为 5 个工具。
- 15 秒后日志出现 `MCP OAuth token 已自动续期并重载工具`，mock 再次收到 refresh，MCP 用新 token 重新 initialize / tools/list；未人工调用 `/reload`。
- 在 token 只剩 2 秒过期时，启动 4 秒后直接 `POST /api/agent/run`（未等 15 秒后台周期），mock 立即收到新一轮 refresh 并重新 initialize / tools/list；模型请求因测试地址不可用而失败，但 MCP 刷新发生在构建注册表之前。
- 再等一轮后配置写回 `access_token=access-10`、`refresh_token=refresh-10`，`/api/agent/tools` 仍为 5，`/api/agent/mcp` 显示 `connected=refreshprobe (1 个工具)`。
- 验证后 8017、mock 9098/9099 和 `auto-refresh-smoke` 临时目录均已清理。
- 8014 用新二进制重启（PID `32704`），MCP 未配置，4/4 内置工具，`/api/health` 200；等待一个后台周期后 stderr 为空。

### 15.3 仍然存在的限制

1. 原始聊天 JSONL、角色卡、世界书、swipes、完整 header 和原始 `.git` 仍未找回；这不是本轮代码能补回的内容。
2. 后台检查间隔 15 秒；每次 Agent run 启动前会额外检查一次，因此新 run 不会撞上两次轮询之间的窗口。只有 run 已经开始、token 又在执行中途过期时，本次 run 的后续工具调用仍可能失败，下一次 run 会自动恢复。
3. 配置写锁文件按上一轮策略保留，不自动删除。

## 16. 2026-12-03 第十二轮：前端打包与本地 native 构建

### 16.1 前端打包

- 新增 `web/build-bundles.ps1`，固定使用 `esbuild 0.25.0`，输出 4 个文件：`app.bundle.js`、`agent.bundle.js`、`base.bundle.css`、`agent.bundle.css`。
- `index.html` / `agent.html` 已切到 `assets/dist/`；原始模块文件全部保留，没有删除源码，也没有引入 React/Vue/Webpack。
- `app/admin.js` 的 `../backstage/main.js` 和 `app/agent-stage.js` 的 `../agent.js` 保持 external，打包后路径仍落在 `assets/` 下。
- 实测首页静态请求 4 个（viewport + base css + app js + agent css），总请求 20 个；Agent 页静态请求 4 个，总请求 8 个，控制台无报错。原先生效的是 31 个 JS 源文件和 5 个 CSS，分开发出。
- 打包体积：`app.bundle.js` 148,514；`agent.bundle.js` 48,563；`base.bundle.css` 139,566；`agent.bundle.css` 44,706。源文件合计 315,067 JS + 215,891 CSS，dist 合计 381,349。
- 1440 首页、1440 Agent、390 Agent 三张验收图已归档到 `E:\GitHub\CYSJ\target\`。

### 16.2 本地 native 构建

- 用独立 target 目录和 `RUSTFLAGS=-C target-cpu=native` 构建，不改 `Cargo.toml`、不改默认发布配置：20,249,088 字节，SHA256 `4322391A58EC18D001E0D79509A7C6606285304DE5273987D936B895EA7C810D`。
- 8018 冒烟：健康检查 200，4/4 内置工具；单次启动到健康约 537 ms（100 ms 轮询粒度，不是精确基准）。
- `/api/agent/tools` 600 次 keep-alive 对比：默认 release p50 `0.217 ms`、p95 `0.284 ms`；native p50 `0.224 ms`、p95 `0.309 ms`。native 在这个轻接口上没有优势，因此 8014 继续跑默认 release，没有切换。
- native 二进制仅适用于这台 i5-14600KF，归档在 `E:\GitHub\CYSJ-recovery-20261203\bin\dimworld-cli-native.exe`；换 CPU 可能直接 illegal instruction。

### 16.3 仍然存在的边界

1. 改 `web/assets` 源文件后必须重跑 `web/build-bundles.ps1`，否则页面仍用旧 bundle。
2. 没有 source map；线上排错仍要对照源模块。
3. native 构建没有做 tokenizer/长上下文这类 CPU 密集基准，不能声称端到端加速。
4. 8014 当前 PID `32704`，默认 release，健康检查 200，MCP 未配置，4/4 工具。
5. `tools/check-esm.mjs` 已改为按真实入口检查活动模块图：6 个入口、34 个模块全部可解析，exit 0。旧 `backstage/` 分模块面板和 `manage/` 残片保留在源码中作为历史参考，但不再被页面加载，也不再被当成线上断链。

### 16.4 后台入口修复

恢复版里后台曾有两层问题：源码 `backstage/main.js` 引用 5 个不存在的模块，`worlds.js` 只有模板残片；运行目录 `E:\GitHub\CYSJ\web` 连 `backstage` 目录和 `backstage.css` 都没有。点「后台」必然 404，`check-esm` 也一直报 8 条。

- 重写 `web/assets/backstage/main.js` 为单文件可运行后台，只依赖 `core.js`，不再引用缺失的 5 个模块。旧模块文件原样保留，没有被删除。
- 七个面板全部接真实 API：角色（表单 CRUD）、世界书（entries JSON CRUD）、记忆（作用域列表、记录 CRUD）、预设（完整 GenerationPreset JSON CRUD）、群像（JSON 编辑/删除）、快捷回复与正则（数组 JSON 保存）、扩展（启停）。
- 后台样式改为模块注入，补上恢复版缺失的 `.manage-*` 基础布局；不再依赖残缺的 `backstage.css` 才能显示。
- 运行目录同步了 `assets/backstage/main.js`、`core.js`、`assets/backstage.css`。
- 8021 临时实例（源码 web + 独立数据目录）实测：角色新建/保存/删除、世界书保存、记忆保存、预设新建、快捷回复保存、扩展停用/启用均落库；1440 与 390 布局正常。
- 8014 生产实例实测：点「后台」不再 404，角色库读到 2 张恢复角色卡，七个面板均可加载，控制台无 error。
- `tools/check-esm.mjs` 入口改为 `app.js`、`agent.js`、`backstage/main.js`、`backstage-redirect.js`、`viewport.js`、`shared.js`；孤儿检查覆盖活动 `web/assets`，跳过保留但不加载的 `backstage/`、`manage/`；结果 `6 个入口，34 个模块全部可解析且被引用`，exit 0。
- 未做的事：没有把旧 `backstage/groups.js` 的群聊生成/上下文预览搬回后台；群像面板目前只编辑群配置，群会话仍在舞台里管理。这是有意的范围控制，不是占位。
