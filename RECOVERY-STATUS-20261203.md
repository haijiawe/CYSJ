# CYSJ 恢复进度与证据（2026-12-03）

## 一、结论先说

- **本地原始 `.git` 没有找回。** `E:\GitHub\CYSJ` 目前只有 `web` 和 `target`，`crates`、`Cargo.toml`、`Cargo.lock`、`.git` 都不存在。
- **找到了一份真实后端源码备份，但不是最新版。** 云主机 `/home/user/troupe-src` 是 2026-12-01 00:59 左右的旧 `troupe-*` 工程，已下载并解压到 `E:\GitHub\CYSJ-recovery-20261203\backend-troupe`。
- **从本会话轨迹里补回了相当一部分最新源码。** 共重建 101 个文件；另外用完整 Read 记录补齐 49 个缺失文件。仍有 447 处 Edit 冲突，说明这份“最新源码”是尽力重建，不是无损快照。
- **前端可用，后端二进制可用，用户聊天数据恢复出了一批候选内容，但原始聊天文件没有回来。** 当前 `E:\GitHub\CYSJ\web` 的 38 个文件是浏览器缓存恢复版；`dimworld-cli.exe` 还能启动 8012 服务；从 `index.sqlite3` 主库和 36 MB WAL 页帧中解析出 41 个 chats、3,401 条 messages，已导出为 JSONL/CSV，并做了一个离线查看器。数据库当前逻辑表仍是 `chats=0`、`messages=0`，说明这些内容来自旧页/WAL，不是可直接使用的原聊天 JSONL。
- **已建立新的 Git 恢复基线，并且源码已能整体编译。** 混合工程已初始化为 `recovery-2026-12-03` 分支；最新一轮把 `agent.rs` 骨架、`planner.rs`、`aux_stream.rs` 接回，补齐 Agent 路由与状态字段，`cargo check --workspace` 已通过，`cargo build -p dimworld-cli` 已生成可执行文件，并从恢复源码启动了 `8014` 服务。这是恢复仓库，不是原始 `.git` 历史。
- **第二轮补强（2026-12-03 下午）**：Agent 四内置工具、写工具逐次审批、运行时取消、沙箱策略闸门、真实进程内生成租约、MCP 客户端与全量测试已接通；`cargo test --workspace` 249 passed。最新状态与缺口以第十四节和 `SOURCE-RECOVERY-AUDIT-20261203.md` 为准，第二至六节保留第一轮取证快照。
- **第四轮重写（2026-12-03 深夜）**：不再等 `creator.rs` / `ensemble.rs` 的逐字节恢复，按当前运行时契约重写请求、超时、配额预扣和 usage 记账层，并把 `aux_stream.rs` 接入模块树。`cargo test --workspace` 264 passed、0 failed、1 ignored doctest；最终二进制 SHA256 `A15E844E...`；设定师与群像都已用真实模型跑通。第十节为详细记录。
- **第五轮原生工具闭环（2026-12-03 晚）**：`ChatRequest.tools`、OpenAI/Anthropic/Gemini 三类原生工具请求与流式解析、`NativeToolPlanner`/`LayeredPlanner`、assistant `tool_call` + `tool` 结果回喂全部接通；上游无 usage 时本地估算兜底。新增 10 线程配额压测和锁文件复用测试。`cargo test --workspace` 278 个单测/集成测试 + 1 个 doctest 通过；最终二进制 SHA256 `0A22EA53...`；8014 PID `36716`。第十一节为详细记录。
- **第八轮 MCP 运行时增删（2026-12-03 晚）**：新增 `POST /api/agent/mcp/servers` 和 `DELETE /api/agent/mcp/servers/{name}`，配置先写临时文件做真实连接预览，全部成功才原子替换并整体换工具；坏 server 返回 400 且保留旧配置/旧工具。`GET /api/agent/mcp` 增加安全 server 摘要，Agent 设置面板可直接新增和删除。`cargo test --workspace` 289 个单测/集成测试 + 1 个 doctest 通过；二进制 27,207,680 字节，SHA256 `7E3BB908...`；8014 PID `35160`。第十四节为详细记录。

## 二、已经落地的恢复物

### 1. 云主机旧后端源码

- 原路径：`/home/user/troupe-src`
- 本地保留：`E:\GitHub\CYSJ-recovery-20261203\backend-troupe`
- 压缩包：`crates-synced.zip`、`src.zip`、`examples.zip`
- 特征：11 个 `troupe-*` crate，没有 `web`、没有 `.git`、没有 `dimworld-agent`、没有 `/api/agent`。
- 已做 `cargo metadata --no-deps --offline`，清单可解析；核心 crate（`dimworld-domain`、`dimworld-contract`、`dimworld-prompt`、`dimworld-store`、`dimworld-ext`）的 `cargo check` 已通过。完整 `cargo check` 在 Windows 上先被 `aws-lc-sys` 的 MSVC/NASM 环境卡住；此外 `agent.rs` 缺失、`lib.rs` 尚无 Agent 路由，`planner.rs`、`tests.rs` 等 8 个文件仍是碎片，源码缺口与构建环境是两个独立问题。

### 2. 混合恢复工程

- 路径：`E:\GitHub\CYSJ-hybrid-20261203`
- 组成：
  - 云主机旧后端，目录和文本标识已替换为 `dimworld-*`；
  - 当前 `E:\GitHub\CYSJ\web` 前端；
  - 从轨迹 Write/Read 重建的最新文件覆盖层；
  - 旧工程真实 `dimworld-cli` / `dimworld-sdk` 入口已恢复，避免被兼容层误覆盖。
- 当前 Rust 文件数：58 个、40,926 行；**全部进入可编译工程**。`cargo check --workspace` 通过；`cargo build -p dimworld-cli` 通过；从源码启动的 `8014` 已能返回恢复世界、角色、场景和会话。`agent.rs` 已恢复到 1,223 行，内置工具、审批、取消、MCP 状态与增删入口均已接回；`mcp_admin.rs` 442 行；详细盘点见 `SOURCE-RECOVERY-AUDIT-20261203.md`。

### 3. 当前可运行兜底

- 服务：`http://127.0.0.1:8012/`
- 鉴权头：`x-dimworld-token: <token>`
- 当前二进制：`E:\GitHub\CYSJ\target\debug\dimworld-cli.exe`（36,297,728 字节）
- `/api/server`、`/api/settings` 正常；`/api/worlds`、`/api/characters`、`/api/actors`、`/api/chats/recent` 都返回空数组。

### 4. 恢复源码编译运行（8014）

- 路径：`E:\cysj-target-api\debug\dimworld-cli.exe`
- 启动参数的数据目录：`E:\GitHub\CYSJ-recovery-20261203\data-recovered-ui`
- 服务：`http://127.0.0.1:8014/`
- 已验证：`/api/worlds` 返回 `CYSJ-recovered`，`/api/characters` 2 个，`/api/groups` 10 个，`/api/chats/recent` 可读，`/agent.html` 200。
- 这是“恢复源码能真正跑起来”的验证实例，不是原始数据目录。

## 三、数据库取证结果

样本：`E:\GitHub\CYSJ\target\stage-final-data\index.sqlite3` 及其 WAL。

- 主库大小：50,831,360 字节。
- `PRAGMA quick_check`：`ok`。
- `page_count`：12,410。
- `freelist_count`：11,850，约 95.5% 是空闲页。
- 表：`chats`、`messages`、`messages_fts`、`message_bigrams`、`chat_grams`、`meta`。
- 记录：`chats=0`、`messages=0`、`messages_fts=0`、`meta=2`。
- 原始字节扫描：大量重复的 `勇者新手村出发日` 等测试场景名；未检出 `assistant`、`user`、`role`、`content` 形式的聊天正文。
- 结论：逻辑表本身是空的；但主库旧页和 WAL 页帧里仍保留着大量旧记录，不能只看 `chats=0`、`messages=0` 就判断聊天内容已经彻底不存在。

### 3.1 WAL / 旧页恢复结果（本轮新增）

- 扫描 `index.sqlite3` 的 12,410 个页和 WAL 的 8,799 个帧，按 b-tree table leaf 页解析，并按 `chats`（9 列）和 `messages`（5 列）结构分类。
- 得到 **41 个 chats、3,401 条 messages**；其中 36 个会话至少有一条可读消息。
- 内容以 `勇者新手村出发日` 的 `pilot-resume*`、`eval-100`、`scene-test*` 等测试/评测记录为主，另有 `白石凛` 在 2026-12-03 08:23–08:25 的 3 个会话、以及若干 starter-pack 场景的单条开场。
- 这些记录来自旧页/WAL，**不是原始聊天 JSONL 文件**；不能保证消息顺序、角色归属、swipes 和 chat header 与原始文件完全一致。
- 导出位置：`E:\GitHub\CYSJ-recovery-20261203\data-recovered`
  - `chats.jsonl`、`messages.jsonl`、`messages.csv`
  - `index.sqlite3`（仅含恢复记录的独立副本）
  - `recovered-chats.html`（离线查看器，支持会话筛选、全文搜索）
  - `RECOVERY-DATA-REPORT.json`
- 另建了一个可运行的恢复数据目录：`E:\GitHub\CYSJ-recovery-20261203\data-recovered-ui`，补了 world/group/character/chat JSONL sidecar，8013 服务可显示 10 个场景和最近会话；它不是原始数据目录，也没有写回 `E:\GitHub\CYSJ`。
- 已打包：`E:\GitHub\CYSJ-recovered-chats-20261203.zip`（约 2.0 MB，含 41 个会话、3,401 条消息、离线查看器、恢复 SQLite 和 1440 截图）。

只读取证副本在：

- `E:\GitHub\CYSJ-recovery-20261203\data-state-raw\index.sqlite3`
- `...\index.sqlite3-wal`
- `...\index.sqlite3-shm`

不要在原库上做写入、VACUUM 或删 WAL；否则会进一步破坏取证条件。

## 四、没有找到的位置

已检查但仍无 CYSJ 最新源码或原始 Git：

- `E:\GitHub` 下各本地仓库；`E:\GitHub\troupe` 已不存在。
- `E:\GitHub` 下已无 `.bundle`；此前四个历史 bundle 在早先清理中被删除。
- Windows 卷影副本 / 还原点：权限拒绝；文件历史未启用。
- C、D、E 回收站：没有 `ensemble.rs`、`stage.css` 或 CYSJ/troupe/dimworld 源文件。
- WSL `/home/ai`：没有 CYSJ/troupe/dimworld 目录或 `.git`。
- Trae CN AI 快照：只有空的 `version_file_first_graph.json`。
- GitHub 账号 `haijiawe`：仓库列表没有 CYSJ/troupe/dimworld 项目。
- `D:\`、`C:\Users\MSUser` 下仅找到 `dimworld-api` 的构建目录，不是源码。

## 五、当前仍然缺什么

1. **最新版 `crates/dimworld-api/src/lib.rs`**：当前混合工程用的是旧 `troupe-api` 的 `lib.rs`，不包含 Agent 路由。
2. **`crates/dimworld-api/src/agent.rs`**：轨迹里只有 Read/Edit，没有完整 Write，尚无法无损重建。
3. **原始 `.git` 历史**：没有找到；只能新建一个恢复仓库，不能冒充原历史。
4. **用户聊天数据**：已从主库旧页和 WAL 恢复出 41 个 chats、3,401 条候选 messages；但原始聊天 JSONL、角色卡、群配置和世界书没有找回，当前 8012 数据库逻辑表仍为空。恢复内容中大部分是测试/评测记录，不能直接等同于用户平时的聊天。
5. **完整编译验证**：核心 crate（`dimworld-domain`、`dimworld-contract`、`dimworld-prompt`、`dimworld-store`、`dimworld-ext`）的 `cargo check` 已通过；`dimworld-api` 仍被 Windows 的 `aws-lc-sys`/NASM/MSVC 环境卡住，但即使解决该环境，仍需补 `agent.rs`、`lib.rs` 的 Agent 路由和 8 个碎片文件，不能把当前状态描述为“只差构建环境”。

## 六、建议的下一步

- 先以 `E:\GitHub\CYSJ-hybrid-20261203` 作为“可继续开发的恢复基线”，不要覆盖现有 `E:\GitHub\CYSJ`。
- 用 Linux 或补齐 VS Build Tools + NASM 后跑 `cargo check`，把旧后端真正编译起来。
- 如果还能找到外部备份（另一台电脑、移动硬盘、网盘、GitHub 私有仓库、云主机快照），优先从那里面找 `dimworld-api/src/agent.rs` 和原始 `.git`。
- 数据方面不要再写当前库；如果用户记得曾经的聊天标题/角色名，我可以按关键词再对原始字节和 WAL 做定向检索。

## 七、第二轮补强与最新状态（2026-12-03 下午）

### 7.1 已闭合

- 四个内置工具：`chat.search`、`memory.search`、`memory.write`、`dice.roll`，`/api/agent/tools` 返回 `source: builtin | host`。
- 写工具逐次审批：SSE `approval_required`，`GET /api/agent/runs/{id}/approvals`，`POST /api/agent/runs/{id}/approvals/{approval_id}`；批准、拒绝、断线自动拒绝都已实测。
- 运行时取消：`/api/agent/runs/{id}/cancel` 不只改 token，规划器与工具调用都会 `select!` 响应，运行落 `cancelled`。
- 沙箱策略闸门：`denied_tools`、`allow_network/process/filesystem`、`allow_write` 在工具执行前生效。
- 生成租约：`ChatGenerationLease` 从占位改为进程内真实互斥；跨进程文件租约仍缺。
- MCP：`mcp.rs` 重新进入模块树，stdio / Streamable HTTP / OAuth 白名单 / AppContainer 测试全部通过；CLI 配置加载入口仍缺。
- 配额：Agent 结束后实际 token 写入用量账本，`settle` 只结算一次；仍是软配额，不是硬预扣。

### 7.2 验证

```text
cargo check --workspace      -> Finished
cargo build -p dimworld-cli  -> Finished
cargo test --workspace       -> 249 passed; 0 failed; 1 ignored doctest
cargo fmt --all -- --check   -> ok
```

8014 实测：dice d20、chat.search“远望号”、denied_tools 拒绝、非流式写入、流式审批批准/拒绝、断线自动拒绝、运行取消全部通过。

### 7.3 最新规模

- Rust：50 个文件、37,327 行
- `agent.rs`：1,131 行（原最终版 1,461 行）
- `runtime.rs`：671 行
- `mcp.rs`：1,651 行
- `planner.rs`：184 行
- `aux_stream.rs`：42 行
- `tests.rs`：空模块

### 7.4 仍然缺

1. 最新版 `creator.rs` / `director.rs` / `ensemble.rs` / `generate.rs` 仍是 2026-12-01 旧后端版本。
2. 原始聊天 JSONL、角色卡、群配置、世界书、swipes 和完整 header 没有找回；现有 41 chats / 3,401 messages 只是旧页与 WAL 候选。
3. 跨进程生成租约未恢复。
4. `NativeToolPlanner` / `LayeredPlanner` 仍是类型别名。
5. MCP 没有 CLI/API 配置加载入口。
6. 原始 `.git` 仍为 0%。

## 8. 2026-12-03 晚补强

### 8.1 已闭合

- 跨进程生成租约：`data/locks/` 下的 OS 文件锁 + 进程内集合；`lease_cross_process.rs` 用真实子进程验证互斥。
- 单聊生成：会话租约（冲突 409）、请求级 token 预扣、30s 连接 / 120s 空闲 / 15min 总超时、上游 usage 优先记账。
- MCP 配置入口：`--mcp-config PATH`、`DIMWORLD_MCP_CONFIG`；支持 `servers` 数组和 `mcpServers` 对象，stdio/HTTP/OAuth/权限/前缀/沙箱配置；示例 `mcp.example.json`。
- 导演自动来客：`add_character` 落成真实角色卡 + `ActorProfile` + 群成员 + `member_config`，角色卡 id 回写导演状态；真实模型联调中“托克”已加入群并独立发言。
- 硬预扣：`ApiLimits.reserved_tokens` + CAS 预扣；`QuotaReservation::Drop` 退回，`settle_agent` 记账。
- 导演输出上限：full 1,200 → 2,000 token，减少 JSON 截断。

### 8.2 验证

```text
cargo check --workspace --all-targets   -> Finished
cargo test --workspace                  -> 257 passed; 0 failed; 1 ignored doctest
cargo build -p dimworld-cli             -> Finished
cargo clippy --workspace --all-targets  -> exit 0
```

8014 实测：单聊 SSE 正常返回并记录 usage；MCP 配置启动 8015 后 `/api/agent/tools` 出现 `test.echo`；导演真实加人、角色卡/演员/群成员落盘、新来客独立发言均通过。

### 8.3 仍然缺

1. `creator.rs` / `ensemble.rs` 仍是 2026-12-01 旧版；`director/generate` 只是局部补强。
2. 原始聊天 JSONL、角色卡、世界书、swipes 和完整 header 仍缺。
3. `planner.rs` 仍是类型别名；`tests.rs` 仍空；`aux_stream.rs` 只有主体。
4. MCP 工具的 `capabilities` 仍为空，运行层不能单独约束 network/process。
5. 原始 `.git` 仍为 0%。
6. 锁文件使用完整 key 的十六进制命名，极长路径可能接近 Windows 文件名上限。

## 9. 2026-12-03 第三轮收口

### 9.1 已闭合

- 群聊 usage/配额：`groups.rs` 按 prompt 预扣，`Reply` 解构上游 usage，成功后写 `kind:"group"`，失败由 `Drop` 退回。
- 群聊生成租约：`/generate` 与 `/scene` 都获取 `kind="group"` 的跨进程租约，冲突返回 409；新增两个冲突测试。
- 跨进程配额账本：移除进程内 `reserved_tokens`，改为 `usage/quota-reservations.json` + `locks/quota.lock`；20 分钟 hold TTL，跨日清空。
- MCP 能力位：stdio 默认 `Process/Network/Filesystem`，HTTP 默认 `Network`；配置支持 `process/network/filesystem/none`，`ToolSpec.capabilities` 真正进入运行层闸门。
- 锁文件名：FNV-1a 64 位，固定 `lease-<16hex>.lock`，4,096 字符 key 也不会超 Windows 文件名上限。
- CLI 导演开关：`--director`、`--no-director`、`--director-mode full|economy|off`；`ApiState` 持有导演状态，`director::mode` 不再读环境变量。
- Clippy 清理：`ApiLimits` 无效 `..Default::default()`、`mcp.rs` `let_and_return`、`agent_bench` 未使用导入，以及 `connect_with_child` 的参数数量告警。

### 9.2 验证

```text
cargo fmt --all                         -> ok
cargo check --workspace --all-targets   -> Finished
cargo test --workspace                  -> 262 passed; 0 failed; 1 ignored doctest
cargo clippy --workspace --all-targets  -> exit 0，零 warning
cargo build -p dimworld-cli             -> Finished
```

最终二进制：`E:\cysj-target-api\debug\dimworld-cli.exe`，26,837,504 字节，SHA256 `91C1EC6D53EA59774A0681B75EE11F3696708B5ACF0F9A5B5C1E12236EBD574B`。

8014 用最终二进制、`--director --director-mode full` 启动，PID `17240`；主舞台 200、4 个内置工具、10 个恢复群、2 个角色。

运行层实测：

- 群聊真实生成 SSE 返回“收到。”，usage 尾部 `kind:"group"` prompt 175 / completion 3，导演 1,398 / 71。
- MCP `test.echo` 配置 `capabilities:["process"]` 后出现在 `/api/agent/tools`；`allow_process=false` 被能力闸门拒绝，`true` 时返回 `echo: hello`。
- 8016/8017 两个真实进程共享配额账本、上限 1,100；并发请求一个 200、一个 429，在途额度 1,070。
- 临时群、临时会话、MCP/配额测试目录已清理；8015/8016/8017 已停止。

### 9.3 仍然缺

1. `creator.rs` / `ensemble.rs` 仍是 2026-12-01 旧版；`director/generate` 只是局部补强。
2. 原始聊天 JSONL、角色卡、世界书、swipes 和完整 header 仍缺。
3. `planner.rs` 仍是类型别名；`tests.rs` 仍空；`aux_stream.rs` 只有主体。
4. MCP 只有静态配置文件入口，没有运行时增删/重连/刷新/OAuth 交互授权。
5. 配额账本没有多进程压力测试；hold TTL 20 分钟，进程崩溃最多占用 20 分钟额度。
6. `locks/` 下锁文件只增不减，尚无清理策略。
7. 原始 `.git` 仍为 0%。

## 10. 2026-12-03 第四轮：重写设定师与群像

### 10.1 已闭合

- `creator.rs`：每轮尝试单独按 `estimate_prompt_tokens + max_tokens` 预扣；首轮超额返回 429，自修轮超额保留首轮草稿。`run_model` 改用 `aux_stream::collect_stream`，统一 120 秒超时；成功调用按上游 `ChatUsage` 记账，缺失时回退本地估算，记录 `kind:"creator"`、`character:"设定师"`。
- `ensemble.rs`：构建全部演员计划后按 `prompt_tokens + min(max_tokens, ACTOR_MAX_TOKENS)` 汇总预扣整轮配额；演员与落盘完成、记忆回写任务启动后、导演后置前 `settle`，避免挡住导演。`collect_actor_reply` 返回 `ChatUsage`，演员优先按上游 prompt/completion/cached 记账，缺失时回退计划估算和本地文本估算。
- `lib.rs`：新增 `mod aux_stream;`，让此前未编译的 `aux_stream.rs` 进入模块树；删除旧的 `record_generation_usage` 软记账函数；新增 creator 配额 429、creator usage、群场景 usage、群场景配额 429 测试。
- 保留原有提示词、结构校验、自修一次、raw 回退和群像多演员/悄悄话/失败跳过行为，避免整文件推倒造成大面积回归。
- 代码提交：`af4c0b3 recover: rewrite creator and ensemble request/quota layers`。

### 10.2 验证

```text
cargo fmt --all                         -> ok
cargo check --workspace --all-targets   -> Finished
cargo test --workspace                  -> 264 passed; 0 failed; 1 ignored doctest
cargo clippy --workspace --all-targets  -> exit 0，零 warning
cargo build -p dimworld-cli             -> Finished
```

最终二进制：`E:\cysj-target-api\debug\dimworld-cli.exe`，26,852,864 字节，SHA256 `A15E844EE54A3301023D21F1DA236C340B5DBD387C6CDFB6B28110F9CC29A9D8`。

8014 用该二进制、`--director --director-mode full` 启动，PID `24972`；4 个内置工具、10 个恢复群、2 个角色。

运行层实测：

- 设定师真实调用：HTTP 200，返回“深夜便利店夜班店员”结构化角色草稿，usage `kind:"creator"` 402 / 227。
- 群像真实调用：SSE `scene_done`，`spoke=2`、`failed=0`，白石凛和顾长川都返回“收到。”；usage 884 / 3、924 / 3，导演 1,488 / 68。
- 临时群、设定师/群像探针文件和 SSE 文件已清理；8014 恢复为 10 个群、2 个角色。

### 10.3 仍然缺

1. 这轮重写的是 `creator/ensemble` 的请求、超时、配额和 usage 层；最新版提示词体系、细节分支和完整业务逻辑仍以 2026-12-01 旧后端为底，不是逐字节副本。
2. 原始聊天 JSONL、角色卡、世界书、swipes 和完整 header 仍缺；现有 41 chats / 3,401 messages 只是旧页与 WAL 候选。
3. `planner.rs` 仍是类型别名；`tests.rs` 仍空；`aux_stream.rs` 只有统一流消费主体。（第 11 节已补原生工具规划与测试，历史描述保留。）
4. MCP 只有静态配置文件入口，没有运行时增删/重连/刷新/OAuth 交互授权。
5. 配额账本没有多进程压力测试；hold TTL 20 分钟，进程崩溃最多占用 20 分钟额度。（第 11 节已补 10 线程并发测试；同步文件锁仍在 async 上下文调用，属于残余风险。）
6. `locks/` 下锁文件只增不减，尚无清理策略。（第 11 节已验证同一 key 复用、目录规模由会话数决定；仍不做删除，避免 inode 竞态。）
7. 原始 `.git` 仍为 0%。

## 11. 2026-12-03 第五轮：Agent 原生工具闭环、usage 兜底与配额/锁压力测试

### 11.1 已闭合

- **LLM 原生工具协议**：`ChatRequest.tools` 携带 `ChatToolSpec`；`ChatToolCall` 增加 `index` 用于流式分片归并。OpenAI 兼容、Anthropic、Gemini 三类请求体和 SSE 解析都已实现；`ModelPort::supports_native_tools()` 由各协议实现返回，`RetryingModel` 透传。
- **原生历史闭环**：`InMessage` 增加 `tool_calls` / `tool_call_id`；`build_native_messages` 把每个已完成工具步骤重建为 `assistant tool_call` + `tool` 结果消息。OpenAI 输出 `tool_calls/tool_call_id`，Anthropic 输出 `tool_use/tool_result` 块，Gemini 输出 `functionCall/functionResponse`。模型不再只看到文字摘要，重复调用同一工具的问题从协议层解决。
- **规划器**：新增 `NativeToolPlanner` 和 `LayeredPlanner`。原生请求失败（非 `InvalidDecision`）时本运行内回退 JSON 协议；纯文本 finish、多个工具拒绝、JSON 兼容路径都有测试。`tests.rs` 从空模块变为 8 个回归测试。
- **Agent usage 兜底**：上游没有返回 usage 时，按 prompt 消息和输出文本本地估算，避免 `AgentRun.usage=0` 导致配额少记。真实探针的 usage 已从 0 变为 659/25、1,128/55、1,087/64。
- **配额并发压力测试**：新增真实 10 个 OS 线程同时预扣的测试，上限 100、每笔 30，结果固定为 3 成功、7 拒绝；原有顺序预扣和跨 `ApiState` 共享账本测试保留。
- **锁文件复用验证**：新增同一会话 50 次加锁/释放测试，`locks/` 下只保留 1 个 `lease-*.lock`。锁文件按 key 固定复用，不随请求次数增长；目录规模由会话/群数量决定。仍不删除锁文件，避免解锁与新建文件之间的 inode 竞态。
- **验证口径修正**：全量测试从 264 提升到 278 个单测/集成测试 + 1 个 doctest 通过，1 个 doctest ignored。

### 11.2 验证

```text
cargo fmt --all -- --check             -> exit 0
cargo clippy --workspace --all-targets -> exit 0，零 warning
cargo test --workspace                 -> 278 passed; 0 failed; 1 doctest passed; 1 ignored doctest
cargo build -p dimworld-cli            -> Finished
```

最终二进制：`E:\cysj-target-api\debug\dimworld-cli.exe`，26,994,688 字节，SHA256 `0A22EA53BE65B7C7D642B95C499983AAC824D9D397FB3A2CE154733FB412B45A`。

8014 用该二进制、`--director --director-mode full` 启动，PID `36716`；4 个内置工具、10 个恢复群、2 个角色。

真实模型回归：

- 单工具：`dice.roll` 一次，`status=completed`，答复“掷出的二十面骰结果是 4 点。”，usage 659 / 25。
- 多步工具链：`chat.search` → `dice.roll`，2 次工具调用，答复同时总结 0 条搜索结果和 1d6=2，usage 1,128 / 55。
- 同一工具重复调用：连续两次 `dice.roll(1d6)` 都真实执行，答复分别给出两次点数，usage 1,087 / 64。
- `service.err.log` 没有“原生工具调用失败/回退 JSON”记录，三次回归都走原生路径。

### 11.3 仍然缺

1. `creator/ensemble` 仍只重写了请求、超时、配额和 usage 层；最新版提示词体系、细节分支和完整业务逻辑仍是 2026-12-01 旧后端加补强。
2. 原始聊天 JSONL、角色卡、世界书、swipes 和完整 header 仍缺；现有 41 chats / 3,401 messages 只是旧页与 WAL 候选。
3. MCP 仍只有静态配置文件入口，没有运行时增删、重连、刷新和 OAuth 交互授权。
4. 配额账本的 `with_quota_ledger` 仍是同步 `std::fs::File::lock()`，在 async 上下文直接调用；10 线程压测通过，但高并发下仍可能阻塞 tokio worker，后续应改为 `spawn_blocking` 或独立锁线程。
5. 锁文件已证明按 key 复用、不随请求增长，但仍没有安全的自动删除策略；当前策略是保留，接受目录随会话数缓慢增长。
6. 原始 `.git` 仍为 0%。

## 12. 2026-12-03 第六轮：配额账本移出 async worker

### 12.1 已闭合

- `enforce_token_quota` 改为异步函数，内部用 `ApiState::blocking` 把 `usage_summary` 和账本读改写放到 `spawn_blocking`；creator、ensemble、generate、groups、director 五个调用点全部 `.await`。
- `reserve_token_quota_for` 的预扣不再在 async 线程直接拿 `std::fs::File::lock()`，而是整段账本操作走阻塞线程池。
- `QuotaReservation::settle` / `settle_agent` 改为异步释放，显式结算也走阻塞线程池；`Drop` 保留同步 `release_blocking`，只作为无法 await 时的兜底。
- 新增 `enforce_token_quota_counts_active_holds_without_blocking_worker`：空账本放行、整额预扣占满、检查返回 429、结算后恢复放行。
- 原有 10 线程并发预扣测试保留，仍固定 3 成功 7 拒绝。
- 代码提交：`905d438 recover: move quota ledger IO off async workers`。

### 12.2 验证

```text
cargo fmt --all                                   -> ok
cargo test -p dimworld-api quota -- --nocapture   -> 7 passed; 0 failed
cargo test --workspace                            -> 279 passed; 0 failed; 1 ignored doctest
cargo clippy --workspace --all-targets            -> exit 0，零 warning
cargo build -p dimworld-cli                       -> Finished
```

新二进制：`E:\cysj-target-api\debug\dimworld-cli.exe`，27,077,632 字节，SHA256 `15307FCECB2AEDAE89CE1234638D968DB3FD473AFC449DCCBE0DBD4771FAFE37`。

8014 已用新二进制重启，PID `27972`；健康检查、主舞台、Agent 页面均 200，数据仍是 10 个恢复群、2 个角色。

真实生成冒烟：`POST /api/generate`（顾长川 / default，输入“只回一句：收到。”）返回 200，SSE 以 `{"type":"done","text":"收到。","message_count":3}` 结束；验证后把会话文件恢复为原始 470 字节，`service.err.log` 为空。

### 12.3 和 2026-12-01 旧后端（“1 号”）的关系

- 旧后端已有 `creator.rs` / `ensemble.rs` 的提示词体系、群聊接话规则、导演逻辑，以及基础 `enforce_token_quota` / `record_generation_usage`。
- 旧后端没有 creator 逐轮预扣、跨进程 `quota-reservations.json`、Agent 原生工具协议、工具历史回喂、MCP 配置入口和请求级 `QuotaReservation`。
- 所以提示词和群聊业务是 1 号原有能力，当前保留；配额账本、原生工具、MCP 和跨进程租约是恢复后补的。

### 12.4 仍然缺

1. `creator/ensemble` 最新版提示词和细节业务不是逐字副本。
2. 原始聊天 JSONL、角色卡、世界书、swipes 和完整 header 仍缺。
3. MCP 仍只有静态配置文件入口，没有运行时增删、重连、刷新和 OAuth 交互授权。
4. 原始 `.git` 仍为 0%。
5. 锁文件仍不自动删除，当前策略是保留以避免 inode 竞态。
6. `QuotaReservation::Drop` 的同步兜底仍在当前线程做短文件锁，极端取消风暴尚未单独压测。

## 13. 2026-12-03 第七轮：MCP 运行时状态与热重载

### 13.1 已闭合

- `ApiState` 增加独立的 MCP 工具注册表 `mcp_tools: Arc<RwLock<Vec<Arc<dyn Tool>>>>`、启动配置路径 `mcp_config_path` 和加载摘要 `mcp_status`；宿主注入的 `agent_tools` 保持只读 Vec，SDK 接入方式不变。
- 新增 `GET /api/agent/mcp`：查看配置路径、MCP 工具数、连接/失败列表和最近加载时间。
- 新增 `POST /api/agent/mcp/reload`：按启动时路径重新加载；全部 server 成功才整体替换，任一失败保留旧工具。
- `/api/agent/tools` 同时列出宿主工具和 MCP 工具，MCP 标记为 `source:"host"`。
- Agent 设置抽屉“可用工具”下新增 MCP 状态行和重载按钮，成功、失败、保留旧工具都会显示。
- CLI、SDK、embed 示例都已适配新字段；新增运行时替换和失败保留旧工具两个测试。
- 代码提交：`598ce81 recover: add MCP runtime status and reload`、`50eac6b recover: show MCP runtime status in agent settings`。

### 13.2 验证

```text
cargo fmt --all                                  -> ok
cargo check --workspace --all-targets            -> Finished
cargo test --workspace                           -> 281 passed; 0 failed; 1 ignored doctest
cargo clippy --workspace --all-targets           -> exit 0，零 warning
cargo build -p dimworld-cli                      -> Finished
```

真实 8015 回归：`test.echo` 启动后工具目录 5 个、MCP 状态 1 个；热重载成功；配置清空后回落到 4 个；恢复配置后回到 5 个；临时目录和进程已清理。

真实浏览器回归：8015 设置抽屉显示“MCP 1 个工具 · 1/1 个 server”、工具 5/5；把命令改成不存在路径后重载，显示“重载失败，已保留旧工具”及 `os error 2`，工具仍为 5/5；恢复配置后重载回到正常。

8014 新二进制：27,120,640 字节，SHA256 `C28471C1EF46EB24E00FF04B6476A8B46AD97F0760B908C26C61BAC696335128`；PID `32452`，4 个内置工具、10 个恢复群、2 个角色，主舞台和 Agent 页均 200。当前未配置 `--mcp-config`，状态为 `configured:false`，重载返回 400。

### 13.3 第七轮当时仍缺

1. 运行时增删 server 仍要改配置文件再重载，没有独立的新增/删除 API。
2. OAuth 交互式授权未做，不能弹授权页、接回调或刷新 token。
3. `creator/ensemble` 最新版提示词和细节业务不是逐字副本。
4. 原始聊天 JSONL、角色卡、世界书、swipes 和完整 header 仍缺。
5. 原始 `.git` 仍为 0%。
6. 锁文件仍不自动删除，当前策略是保留以避免 inode 竞态。

## 14. 2026-12-03 第八轮：MCP server 运行时增删

### 14.1 已闭合

- 新增 `POST /api/agent/mcp/servers`：请求体是完整 server 配置对象，必须有非空 `name`；同名更新，不同名追加。
- 新增 `DELETE /api/agent/mcp/servers/{name}`：同时匹配 `servers[].name`、`mcpServers` 的 key 和显式 `name`；找不到返回 404。
- 写配置走“临时文件预览连接 → 全部成功 → 原子 rename → 整体替换 `mcp_tools`/`mcp_status`”。任一 server 失败返回 400，临时文件删除，实际配置和旧工具不变。
- `GET /api/agent/mcp` 增加 `servers` 摘要和 `config_error`。摘要只返回 `name`、`enabled`、`transport`、`permission`、`tool_prefix`，不暴露 command/url/headers/env/oauth。
- Agent 设置抽屉新增 server 列表、删除按钮和“新增 / 更新 server”JSON 文本域；未配置 `--mcp-config` 时表单隐藏。
- 代码提交：`8cd50be recover: add runtime MCP server management`。

### 14.2 验证

```text
cargo fmt --all                                  -> ok
cargo check --workspace --all-targets            -> Finished
cargo test --workspace                           -> 289 passed; 0 failed; 1 ignored doctest
cargo clippy --workspace --all-targets           -> exit 0，零 warning
cargo build -p dimworld-cli                      -> Finished
```

真实 8015 回归：空配置 4 个工具；新增 `test` 后 5 个；再加 `test2` 后 6 个；删除 `test2` 后 5 个；新增不存在命令 `bad` 返回 400、配置文件逐字不变；删除 `test` 后 4 个、配置回到 `{"servers":[]}`。

真实浏览器回归：8015 设置抽屉新增 `test` 后显示“MCP 1 个工具 · 1/1 个 server”、工具 5/5；点击删除后回到 0/0、4/4，toast 为“MCP server test 已删除”；通过 JSON 文本域重新添加成功，toast 为“MCP server test 已保存”。8014 未配置 MCP 时表单隐藏，状态“MCP 未配置”，工具 4/4。

8014 新二进制：27,207,680 字节，SHA256 `7E3BB9081C9F4412CB44D5D83014F3C06A24E749CE8F623B36C843FF9E0E2DB9`；PID `35160`，4 个内置工具、10 个恢复群、2 个角色，主舞台和 Agent 页均 200。

8015、临时配置目录和 `mcp_test_server` 子进程已清理。

### 14.3 仍然缺

1. OAuth 交互式授权未做，不能弹授权页、接回调或刷新 token。
2. 增删用进程内 `tokio::sync::Mutex` 串行化；外部同时手改配置文件仍可能与 API 写配置竞争，没有跨进程配置锁。
3. `GET /api/agent/mcp` 在 async handler 里同步读配置文件生成摘要；文件很小，但严格说仍是 async worker 上的同步 IO。
4. `servers` 数组里没有 `name` 的条目前端无法按名删除；加载器会生成 `server-N`，删除接口目前只匹配显式名称。
5. `creator/ensemble` 最新版提示词和细节业务不是逐字副本。
6. 原始聊天 JSONL、角色卡、世界书、swipes 和完整 header 仍缺。
7. 原始 `.git` 仍为 0%。
8. 锁文件仍不自动删除，当前策略是保留以避免 inode 竞态。

## 15. 2026-12-03 第九轮：MCP 管理全量补齐

### 15.1 已落地

- 配置锁：进程内 `tokio::sync::Mutex` + 配置旁 `.lock` 文件，5 秒超时返回 409；加锁在 `spawn_blocking`。
- 单 server：`GET/PUT/PATCH/DELETE /api/agent/mcp/servers/{name}`，PUT 支持安全改名，PATCH 支持启停/局部字段。
- 测试：`POST /api/agent/mcp/test` 临时目录真实试连；`POST /api/agent/mcp/servers/{name}/test` 测当前 server。
- 导入导出：`POST /import` 全部试连成功才替换；`GET /export` 直接返回根配置；无 `servers`/`mcpServers` 的对象返回 400。
- 配置路径：`PUT /api/agent/mcp/config` 支持运行时切换/创建/清除；路径只在当前进程有效。
- 备份：`GET /backups`、`POST /backups/{name}/restore`；每个配置保留最近 20 份。
- 非具名 server：按 `server-{index}` 查找、删除、摘要。
- OAuth：授权码 + PKCE S256；`POST /servers/{name}/oauth/start`；`GET /oauth/mcp/callback` 一次性 state 防伪；token 写回配置。
- resources/prompts：列出/读取资源、列出/取提示词，四个 API + 前端只读弹窗。
- 前端：状态点、编辑、测试、启停、重新授权、资源、提示词、删除、路径切换、导入导出、备份恢复全部接入。

### 15.2 验证

```text
cargo fmt --all                                  -> ok
cargo test --workspace                           -> 298 passed; 0 failed; 0 ignored
cargo clippy --workspace --all-targets           -> exit 0，零 warning
cargo build -p dimworld-cli                      -> Finished
```

最终二进制：`E:\cysj-target-api\debug\dimworld-cli.exe`，27,837,440 字节，SHA256 `65F38DA1379AC770FC74A72FEE58099D2B858F5AF0A830AAEFEB30A4BD9C221A`。

8016 最终冒烟（PID `26348`）：2 个 server、1 个工具；`/export` 顶层 `servers` 2 条；用导出的根配置 `/import` 成功；`{"ok":true}` 被 400 拒绝；OAuth start 为 PKCE S256，无效 state 回调返回错误页。1440 和 1024 设置面板、资源/提示词弹窗、启停、路径切换和真实 UI 文件导入均已验证。验证后已停止 8016、OAuth mock 和探针进程，并删除 `mcp-full-smoke` 临时目录。

8014 最终实例（PID `29556`）：仍为未配置 MCP，4/4 内置工具，`MCP 未配置`，页面加载 `agent.js?v=1796301000`，控制台无报错。

### 15.3 已知限制

> 下面第 1–3 项已在第 16 节（第十轮）补齐；本节保留当时的交付状态。

1. 配置路径不持久化，8014 重启后回到启动参数状态。
2. OAuth refresh 轮换后的 refresh token 未回写磁盘。
3. resources/prompts 每次请求重连 server，不缓存 client。
4. 原始聊天 JSONL、角色卡、世界书、swipes、完整 header 和原始 `.git` 仍未找回。

## 16. 2026-12-03 第十轮：三个 MCP 技术边界补齐

### 16.1 已落地

1. 配置路径跨重启持久化：数据目录写入 `mcp-config-path.json`；API 切换/清除路径时同步写入/删除；CLI 无 `--mcp-config` 时回退读取；显式参数优先，指针失效按未配置启动。
2. OAuth refresh token 回写：agent 暴露刷新函数与新鲜度判断；API 在切换配置、重载、单 server 测试、resources/prompts 重连前刷新过期 token，把 access/refresh/expires 原子写回配置并自动备份。
3. resources/prompts 复用 `McpClient`：按“配置路径 + server 名 + 配置修改时间”缓存；配置写入、路径切换、备份恢复、清空时失效；请求失败驱逐并下次重连。

### 16.2 验证

```text
cargo fmt --all                                        -> ok
cargo test --workspace                                 -> 302 passed; 0 failed; 0 ignored
cargo clippy --workspace --all-targets -- -D warnings  -> exit 0，零 warning
cargo build -p dimworld-cli                            -> Finished
```

新二进制 `E:\cysj-target-api\debug\dimworld-cli.exe`：27,923,456 字节，SHA256 `3A172C0F9F92A6E7BEC21DFC6CED504BDF4544B61356D8D339F1B0F089B133FE`。

真实回归（8017 + Python stdio 探针 + OAuth HTTP mock）：

- 过期 token 配置经 API 切换后，mock 收到 `refresh-1`，配置写回 `access-2` / `refresh-2` / 新过期时间。
- 停掉 8017，把配置改回过期 `refresh-2`，不带 `--mcp-config` 重启：日志显示沿用记住的路径，mock 收到 `refresh-2`，配置写回 `access-3` / `refresh-3`。
- stdio 探针连续两次 resources + 两次 prompts，只新增 1 个探针进程；手工改配置后再请求，新增 1 个探针进程，证明复用与失效都生效。
- 空路径清除后 `mcp-config-path.json` 消失，`configured:false`。

验证后 8017、OAuth mock、探针进程和临时目录已清理。8014 用新二进制重启（PID `35844`），MCP 未配置，4/4 内置工具，`/api/health` 200。

### 16.3 仍然缺

1. 原始聊天 JSONL、角色卡、世界书、swipes、完整 header、原始 `.git` 仍缺，无法由代码补回。
2. Agent 工具执行使用的 MCP client 仍是启动/重载时注册的那一批；长时间运行后 token 过期需要重载 MCP 才会换新 token。
3. 锁文件按上一轮策略保留，不自动删除。



## 17. 2026-12-03 第十一轮：MCP OAuth 自动续期

### 17.1 已落地

1. 抽出 `reload_mcp_runtime`，HTTP `/reload` 与后台任务共用同一套重载、状态更新和失败保留逻辑。
2. 新增 `refresh_mcp_runtime_tokens`：只有 OAuth 真的写回了新 token 才重载，避免每 15 秒无意义地重启 server。
3. CLI 启动 `spawn_mcp_token_refresh` 后台任务；没有 MCP 配置时静默跳过，刷新失败只记 warning 并保留旧工具。后台第一拍被跳过，避免启动重复刷新。
4. `prepare_run` 在构建工具注册表前再检查一次 token；用户处在两次轮询之间发起 run 时也能先换新 token。

### 17.2 验证

```text
cargo fmt --all                                        -> ok
cargo test --workspace                                 -> 302 passed; 0 failed; 0 ignored
cargo clippy --workspace --all-targets -- -D warnings  -> exit 0，零 warning
cargo build -p dimworld-cli                            -> Finished
```

新二进制（release）`E:\cysj-target-api\release\dimworld-cli.exe`：19,915,264 字节，SHA256 `736B179E52CFB65770C22CD093CA71B0E4CE3125333FB6F6E1454A865B4CEC39`。

真实回归（8017 + 9098 MCP mock + 9099 OAuth mock，`expires_in=2`）：

- 启动后自动刷新并用新 token 连接，工具数 5。
- 15 秒后日志出现自动续期并重载，mock 收到新 refresh，MCP 重新 initialize / tools/list；未人工点重载。
- 在 token 只剩 2 秒过期时，启动 4 秒后直接 `POST /api/agent/run`（未等 15 秒后台周期），mock 立即收到新一轮 refresh 并重新 initialize / tools/list；run 前检查生效。
- 配置最终写回 `access-10` / `refresh-10`，工具仍 5/5，`connected=refreshprobe`。
- 8014 用新二进制重启（PID `32704`），MCP 未配置，4/4 内置工具，健康检查 200；后台周期无报错。

### 17.3 仍然缺

1. 原始聊天 JSONL、角色卡、世界书、swipes、完整 header、原始 `.git` 仍缺，无法由代码补回。
2. 后台轮询间隔 15 秒，但每次 Agent run 启动前会额外检查一次，新 run 不会撞窗口；只有 run 执行中途 token 过期时，本次 run 的后续工具调用可能失败，下一次 run 自动恢复。
3. 锁文件按上一轮策略保留，不自动删除。

## 18. 2026-12-03 第十二轮：前端打包与 native 实验

- 新增 `web/build-bundles.ps1`，把 31 个 JS / 5 个 CSS 打成 2 个 JS + 2 个 CSS；HTML 已切到 `assets/dist/`，原始模块保留。
- 首页和 Agent 页静态请求都降到 4 个，控制台无报错；1440 与 390 截图已归档到 `E:\GitHub\CYSJ\target\`。
- 额外构建了 `target-cpu=native` 的本地专用二进制，20,249,088 字节，SHA256 `4322391A58EC18D001E0D79509A7C6606285304DE5273987D936B895EA7C810D`；健康检查 200、4/4 工具。
- `/api/agent/tools` 600 次对比：默认 p50 0.217 ms，native p50 0.224 ms，没有可测优势；8014 继续跑默认 release，native 仅归档，不切换。
- 8014 当前 PID `32704`，健康检查 200，MCP 未配置，4/4 工具。
- 边界：改前端源文件后必须重跑打包脚本；没有 source map；native 不能跨 CPU 保证。
- `tools/check-esm.mjs` 已改为检查活动模块图，6 个入口 / 34 个模块通过，exit 0。

## 19. 2026-12-03 第十三轮：后台入口修复

- 重写 `web/assets/backstage/main.js`，后台不再依赖缺失的 `characters.js`、`memory.js`、`presets.js`、`actions.js`、`extensions.js` 和残片 `worlds.js`；旧文件保留。
- 七个面板接真实 API：角色、世界书、记忆、预设、群像、快捷回复/正则、扩展。角色是表单，其余是 JSON 编辑器或开关；没有空壳按钮。
- 后台样式由模块注入，补上恢复版缺失的基础布局；运行目录同步了 `assets/backstage/main.js`、`core.js`、`assets/backstage.css`。
- 8021 临时实例实测写入：角色新建/保存/删除、世界书保存、记忆保存、预设新建、快捷回复保存、扩展停用/启用；8014 实测后台打开无 404、2 张恢复角色卡可见、七个面板无控制台 error。
- `tools/check-esm.mjs`：`6 个入口，34 个模块全部可解析且被引用`，exit 0。旧后台模块不再计入活动图。
- 范围：群聊生成与上下文预览仍留在舞台，群像面板只编辑群配置；没有把 `groups.js` 的整套群聊 UI 搬进后台。
