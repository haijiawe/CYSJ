# CYSJ 恢复工程验收（2026-12-03 第五轮）

## 结论

`E:\GitHub\CYSJ-hybrid-20261203` 已从“设定师与群像按当前运行时契约重写完成”继续推进到“**Agent 原生工具协议、原生历史回喂、usage 兜底、配额与锁压力测试全部收口**”。

这一轮不再只依赖文本摘要回喂，而是给 `InMessage` 增加 `tool_calls/tool_call_id`，让 OpenAI 兼容、Anthropic、Gemini 三类协议都能把上一轮 assistant tool_call 和工具结果原样带回模型；同时补上上游 usage 缺失时的本地估算，避免 Agent 运行记 0 用量。

当前可以确认：

- 恢复分支：`recovery-2026-12-03`
- 本轮代码提交：`3a3bc1d recover: native tool planning, usage fallback, quota stress and lease reuse`
- 本轮文档提交：`51d17fc docs: record native tool closure, usage fallback and quota stress results`
- `cargo fmt --all -- --check` 通过
- `cargo check --workspace --all-targets` 通过
- `cargo test --workspace` 通过：**278 个单测/集成测试 + 1 个 doctest 通过，0 failed，1 ignored doctest**
- `cargo clippy --workspace --all-targets` 退出码 0，零 warning
- `cargo build -p dimworld-cli` 通过
- 8014 已用本轮最终二进制启动：4 个内置工具、10 个恢复群、2 个角色，PID `36716`
- 单工具、多步工具链、同一工具重复调用三次真实模型回归都走原生路径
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
cargo test --workspace                  -> 264 passed; 0 failed; 1 ignored doctest
cargo clippy --workspace --all-targets  -> exit 0，零 warning
cargo build -p dimworld-cli             -> Finished
```

最终 CLI：

```text
E:\cysj-target-api\debug\dimworld-cli.exe
26,852,864 bytes
SHA256 A15E844EE54A3301023D21F1DA236C340B5DBD387C6CDFB6B28110F9CC29A9D8
```

### 3.2 实际运行

8014 当前：

```text
URL:      http://127.0.0.1:8014/
PID:      24972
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
| Rust 行数 | 38,683 |
| `dimworld-api/src/creator.rs` | 611 行 |
| `dimworld-api/src/ensemble.rs` | 1,434 行 |
| `dimworld-api/src/aux_stream.rs` | 42 行 |
| `dimworld-api/src/lib.rs` | 3,186 行 |
| 全工作区测试 | 264 passed、0 failed、1 ignored doctest |

## 5. 仍然缺什么

按优先级：

1. **最新版 `creator.rs` / `ensemble.rs` 的业务层没有逐字恢复**：请求、超时、配额和 usage 已按现契约重写，但提示词体系、细节分支和最新版行为仍以旧后端为底，不能称为逐字节副本。
2. **原始聊天数据不是完整恢复**：41 chats / 3,401 messages 是 SQLite 旧页与 WAL 的候选；角色卡、群配置、世界书、swipes 和完整 header 仍缺。
3. **`planner.rs` 仍是简化版**：`NativeToolPlanner` / `LayeredPlanner` 只是 `JsonModelPlanner` 的类型别名；`ChatRequest` 当前没有原生 tools 字段，真正原生工具规划还缺 LLM 层支持。
4. **`tests.rs` 仍是空模块，`aux_stream.rs` 只保留主体**：测试代码和更完整的功能分支没有恢复。
5. **MCP 只有静态配置文件入口**：还没有运行时增删 server、重连、工具刷新和 OAuth 交互式授权的 UI/API。
6. **配额账本没有做多进程压力测试**：已验证双进程互斥和 429，但没有并发 10+ 请求、进程崩溃恢复、跨日切换的压测；hold 最长占用 20 分钟。
7. **原始 `.git` 仍为 0%**：当前是 `recovery-2026-12-03` 上的新历史，不能冒充原始仓库。
8. **锁文件目录只增不减**：短名解决了文件名长度，但 `locks/` 下的锁文件会随会话数量累积，当前没有清理策略。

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

## 8. 本轮实际验证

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
- 残余风险：配额账本仍用同步 `std::fs::File::lock()` 包住读改写，在 async 上下文直接调用；高并发下可能阻塞 tokio worker。锁文件仍不自动删除，避免 inode 竞态。
