# Troupe 代码质量审查（2026-12-01）

## 0. 结论摘要

审查初稿基线是 `96f20d1 fix: 修复代码审查发现的隐私、索引与计费问题`，当时工作区干净。当前 Rust 代码约 33,500 行、11 个 crate，前端 38 个 ES module、约 6,800 行。第二轮与第三批修复后重新执行了 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 和 `cargo test --workspace`，结果分别是通过、通过、**263 passed / 1 ignored**（另有 doc test 1 passed）。因此这不是一份“编译不过或测试大面积失败”的审查，而是面向长期可维护性、数据规模增长和异常路径的质量审查。

总体判断：项目的工程底线不差，原子写入、文件锁、ETag、配额预扣、生成超时、SSE 收尾等关键机制都有实际实现和测试；主要问题集中在四类：

1. **提示词 token 预算的核算口径不一致**，可能同时造成“历史被过度裁掉”和“最终请求超过预算”两种相反结果。
2. **辅助模型/媒体调用缺少统一的总超时和并发上限**，主生成链路有超时，但摘要、导演、设定师、翻译、TTS/图片仍可能长时间挂住，并占着配额预扣。
3. **少数旧数据/异常路径会改变语义**：群聊重名角色回填会归属到错误说话人；会话删除或重命名在主文件已变更后，记忆清理失败会让接口报错并留下孤儿记忆。
4. **性能路径按线性/全量扫描设计**：群聊每轮重复加载角色卡和世界书，搜索每次全量同步索引，头部更新每轮重写整份聊天。当前数据量只有 55 个群会话、索引约 7.6 MB，所以问题尚未致命；数据量上来后会直接体现在延迟和磁盘 I/O 上。

上述第 1、2、3 项已在第 0.1 节完成主要修复；第 4 项已修掉头部重写、群聊重复加载、搜索 N+1、两字中文全表扫描和每次查询全量同步，剩余的是单字/非中文短查询仍走 `LIKE`、actor sidecar 逐成员读取等更低频的路径。

结构性问题是 `troupe-store`、`troupe-api`、`troupe-prompt`、`troupe-domain`、`troupe-llm` 五个大文件，以及前端 `groups.js`。它们不是立刻要爆的缺陷，但会让每次新增会话类型、存储规则或协议适配都要改多处，属于最值得排期偿还的技术债。

**本文件初稿没有修改任何源码；第二轮至第六批已按第 0.1/0.2/0.3/0.4 节实际修复高/中严重度问题并复审，未提交 git commit。**

---

## 0.1 第二轮与第三批修复复审（2026-12-01）

工作从“只读审查”切换为“先修高严重度、再修性能与前端健壮性，最后重新验证”。所有改动都在工作区，未 `git commit`；HEAD 仍是 `96f20d1`。

### 验证结果

- `cargo fmt --all -- --check`：通过。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过。
- `cargo test --workspace`：**263 passed / 1 ignored**，doc test 1 passed。新增测试包括提示词预算、群聊重名、损坏聊天隔离、header-only 更新、扩展配置 fail-closed、自动摘要门、embedding 维度/非有限分量。
- `node tests/sse.test.mjs`：通过；`node --experimental-vm-modules tools/check-esm.mjs`：5 个入口、39 个模块全部可解析且被引用。
- 新增 `rust-toolchain.toml`，把本地与 CI 的 Rust 固定到 1.100.0（rustfmt + clippy；第 0.8 节已升到 1.100.1）。
- 没有跑浏览器 smoke、Windows CI、真实上游“连接后不返回 body”的集成测试；这些仍是验证缺口。

### 按原编号的修复状态

| 编号 | 状态 | 已落地的改动 | 仍缺什么 |
|---|---|---|---|
| H-1 | 已修复 | `fixed` 计入 Instruct 包装成本；`fill_history` 不再重复扣 depth/marker，只补扣 `chat_start`（无论 Instruct 是否开启）；新增 `instruct_budget_does_not_double_count_fixed_messages`、`chat_start_is_counted_even_when_instruct_is_off` | 没有覆盖所有宏展开的精确 token 误差；复杂预设仍建议做基准核对 |
| H-2 | 大部分修复 | 辅助 HTTP client 120s 总超时；导演 180s、设定师 240s 包住“请求 + 流循环”；摘要/翻译 120s；自动摘要进程级 gate（同会话去重、最多 2 并发，单聊和群聊共用）；TTS/图片落盘改 `state.blocking` | 没有 mock server “建立连接后不返回”的测试；手动摘要与自动摘要之间没有统一 gate |
| H-3 | 已修复 | `backfill_group_speakers` 先判断是否真的缺 speaker，再加载 roster；`speaker_ids_by_name` 对重名返回 `None`；新增 `duplicate_member_names_are_not_guessed` | 只覆盖纯函数，没有 HTTP 级旧消息回填测试 |
| H-4 | 已修复（降级告警） | `rename_chat` / `delete_chat` / `delete_group` / 群会话目录清理失败改为 `tracing::warn!` 后继续；主文件已变更不再回 500；新增 3 个删除/重命名辅助清理失败的故障注入测试 | 没有待清理 journal；孤儿记忆仍需人工/后续任务清理 |
| H-5 | 大部分修复 | `load_chat` 持写锁读取；新增 `load_chat_unlocked` 供已持锁路径使用；`read_chat_file` 对 `CorruptChat` 做一次 2ms 重试；`ChatIndex::sync` 与 fallback 扫描跳过坏聊天；fallback 改为有界 top-k | `append_chat_line` 仍不能修复已经写坏的半截 JSON 行；群聊 `load_group_chat` 仍未持锁；搜索 fallback 仍全量读文件 |
| M-1 | 已修复主路径 | 新增 `effective_settings_with_preset`，`build_context_with_card` 只读一次 preset；群聊 speaker actor 只读一次；`world_info_for_card`/`group_world_info` 使用 mtime+size 世界书缓存；`GroupContextInput` 新增 `group_cards`，`resolve_group_turn` 选人时加载的成员卡直接传给上下文构建，预览、单轮生成和 ensemble 都不再按成员重读；新增 `group_context_uses_preloaded_roster_instead_of_rereading` | actor sidecar 仍按成员逐个读；角色卡深拷贝未解决 |
| M-2 | 已修复主路径 | fallback 的无效 `continue` 改为有界 top-k；索引同步跳过坏文件；搜索按命中批量取 snippet，最近会话用一次 join 批量取 last_message；第五批给 `ChatIndex` 加 `last_sync` + `dirty` + 500ms TTL，写路径统一 `touch_search_index`，重复搜索不再全量遍历；新增 `message_bigrams` 表，两字中文查询走索引；新增 `write_after_search_is_visible_immediately`、`two_char_chinese_query_uses_bigram_index` | 单字查询和英文/混合短查询仍走 `LIKE`；owner 名称解析未缓存；外部手改文件最多滞后 500ms |
| M-3 | 已修复 | `update_chat_header` 对 JSONL 只重写第一行 header，消息行按字节保留；`split_jsonl_header` 排除纯 JSON 的 `messages` 对象，避免紧凑 JSON 被误判成 JSONL；`append_message` 对纯 JSON 会话走整份读取后重写，不再直接追加成混合格式；新增 `header_update_preserves_raw_message_lines`、`compact_json_chat_header_update_keeps_messages`、`append_message_to_compact_json_keeps_history` | header 没变化时仍会写一次；纯 JSON 追加会转换成 JSONL |
| M-4 | 大部分修复 | `context_preview` 的加载/构建/世界书读取进 `state.blocking`；`group_context_preview` 的群定义/会话/回填/regex/轮次解析与上下文构建也进 `state.blocking`；TTS/图片保存、creator 的 prompt/completion token 计数进 `state.blocking` | 预览仍会同步加载 roster；生成链路内其余同步小 IO 未逐一审计 |
| M-5 | 大部分修复 | preset/persona 读取失败改为 `tracing::warn!`；配额锁中毒用 `into_inner()`；API 错误只回通用文案；新增 `StoreError::CorruptChat` 映射 500；用户上传的坏聊天文件单独走 `from_chat_import` 返回 400；recall 的 scope/actor 读取失败告警；`page_with_versions` 不再回绝对路径；embedding 校验非有限分量与维度一致；`VectorStore::save/append` 新增索引级维度校验，拒绝旧索引和新响应维度混写；`load/take` 读取时也校验，避免旧索引被静默跳过一半 | 仍是检测后报错，不会自动重建；仍有少量冷路径 `.ok()` |
| M-6 | 已修复 | 扩展配置解析/读取失败 fail-closed；`set_enabled` 先临时文件 + rename 再改内存；锁中毒恢复；新增 `malformed_config_fails_closed_and_can_be_repaired` | 没有多进程并发切换开关的测试 |
| M-7 | 大部分修复 | `chunk_text` 用计数器消除 O(n²)；`search_index` 预计算 query 范数、有界 top-k；`VectorStore` 缓存 32 个会话并按会话失效；备份复制已排除 `index.sqlite3*` 与锁文件；备份统计写入 `backups/.meta/<id>.json`，`list_backups` 先读元数据，旧备份才回退递归统计，删除备份同步删元数据 | entry 范数未缓存；搜索索引仍每次 `sync` 遍历；旧备份首次列出仍递归 |
| M-8 | 大部分修复 | 新增共享 `web/assets/sse.js`：处理 CRLF、多行 `data:`、尾部无空行、`TextDecoder` flush；`generate.js`/`backstage/core.js` 共用；新增 `tests/sse.test.mjs`；多处静默 catch 改为 `console.warn` | 仍有少量可忽略 catch；没有浏览器级 SSE 错误回调测试 |
| M-9 | 部分改善 | 新增多个 Rust 回归测试（净增 7 个）和 1 个 Node SSE 测试；CI 增加 SSE 步骤；新增 `rust-toolchain.toml` 固定 1.100.0 | 索引/搜索、摘要、群聊回填仍缺故障注入测试；Windows CI 仍缺；真实上游“连接后不返回 body”未测 |

### 复审中新发现并修掉的问题

1. **`chat_start` 在 Instruct 关闭时没有计入预算**：原修复只补扣了 `Instruct` 开启时的 `chat_start`，关闭 Instruct 时正文仍可能把总量顶出预算；已改为无条件扣正文，包装成本只在开启时扣，并补测试。
2. **群聊自动摘要没有被 gate 覆盖**：第一版只给单聊加了 `AutoSummaryGate`，群聊仍可无限 spawn；现在群聊维护与单聊共用同一个 2 并发门，同群会话去重。
3. **导演/设定师的首个 `stream_chat` 在超时之外**：只包住流循环时，上游接受连接前的请求仍可能挂住；已把“发起请求 + 消费流”整体放进 timeout 闭包。
4. **错误分类依赖中文文案**：用 `message.contains("聊天文件")` 判断 500 太脆；已新增 `StoreError::CorruptChat`，解析层直接返回该变体，API 明确映射 500。
5. **记忆召回静默吞错**：global/character/world/chat scope 读取失败原本直接跳过，用户只能看到“没召回”；第三批改为 `tracing::warn!`，actor 的 `NotFound` 仍静默。
6. **损坏 actor sidecar 会被默认放进自动接话队列**：`load_actor(...).unwrap_or(true)` 把读取/解析失败当成“可自动发言”；第三批改为 `NotFound` 才默认允许，其他错误告警并本轮跳过。
7. **页面读取错误泄露绝对路径**：`page_with_versions` 把 `path.display()` 和 IO 文案回给浏览器；第三批改为日志记录路径，响应只回“页面资源读取失败”。
8. **embedding 静默丢分量**：`filter_map(Value::as_f64)` 会把 `null`/字符串分量直接丢掉，维度还可能不一致；第三批改为逐分量报错并校验同批维度，新增两个测试。
9. **纯 JSON 会话被误判成 JSONL**：单行紧凑 JSON 的第一行是整个 `ChatFile`，`split_jsonl_header` 原实现会把它当 header，`update_chat_header` 只写 header 时会丢消息；已检查 `messages` 字段，并让 `append_message` 对纯 JSON 走整份重写，新增 `compact_json_chat_header_update_keeps_messages`、`append_message_to_compact_json_keeps_history`。
10. **用户上传的坏聊天文件被报成 500**：`parse_chat_bytes` 的 `CorruptChat` 原本统一映射 500；导入路径改用 `from_chat_import` 返回 400，存量会话读取仍保持 500，新增 `corrupt_chat_import_is_bad_request`。

## 0.2 第四批尾部补齐（2026-12-01）

又补了一轮报告里明确点名的尾部项：

- **M-5 跨索引维度**：`VectorStore::save/append_shared` 在落盘前统一校验所有条目的向量维度，发现旧索引和新响应混写时直接返回 `Protocol`，不再让搜索静默跳过一半条目；新增 `vector_index_rejects_mixed_dimensions`。
- **M-7 备份列表**：备份创建时把 `files/bytes` 写入 `backups/.meta/<id>.json`，`list_backups` 优先读元数据，旧备份才回退递归统计；删除备份同步删元数据。
- **M-9 索引测试**：`index.rs` 新增 4 个模块测试，覆盖短查询 `LIKE`、FTS trigram、坏聊天文件跳过、最近会话最后一条 snippet、删除会话后的索引清理。
- **M-1 群聊 roster**：`GroupContextInput` 新增 `group_cards`；`resolve_group_turn` 选人时加载的成员卡直接传给上下文构建，预览、单轮生成和 ensemble 不再按成员重读；新增 `group_context_uses_preloaded_roster_instead_of_rereading`。
- **M-2 N+1**：搜索命中改为一次批量取 snippet；最近会话用一次 join 批量取最后一条消息，不再 50/100 次单查。

验证：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 通过；`cargo test --workspace` 为 **272 passed / 1 ignored**。M-2 的全量 `sync`、短中文 `LIKE`、M-5 的自动重建、M-9 的摘要/回填故障注入当时仍是残留项；其中 M-2 的两项已在第 0.3 节收口。

### 仍未收口的部分

- 结构性重构未做：`troupe-store/src/lib.rs` 单 `impl Store`、`troupe-api` 大模块、`PromptSettings` god config、`troupe-domain` 类型集中、`troupe-llm` 四协议混杂、前端 `groups.js` 过大。
- M-1/M-2/M-4/M-5/M-7/M-9 中列出的剩余项仍在；其中 M-1 主路径、M-2 的 N+1/全量 sync/两字中文索引、M-5 的索引维度校验、M-7 的备份列表已补掉，剩余是单字短查询、自动恢复、故障注入等覆盖率问题，不是本轮引入的回归。
- 没有 `git commit`；工作区有 29 个已修改文件和 4 个未跟踪文件（报告、SSE parser、SSE 测试、`rust-toolchain.toml`），当时 README 的测试数字已同步到 273，第六批再更新到 277。

## 0.3 第五批：M-2 索引同步与短中文查询（2026-12-01）

- **同步 TTL**：`ChatIndex` 新增 `last_sync`、`dirty` 和 `mark_dirty()`；原 `sync` 拆成“TTL 判断 + `sync_full`”，500ms 内且没有写入时直接返回，不再每次搜索都 `current_entries` 全量遍历；`rebuild` 与恢复路径重置同步状态，失败重新置脏。
- **写路径失效**：`Store::touch_search_index()` 与 `Store::write_chat_file()` 包装落地；聊天保存/追加/导入/头部更新、单聊与群聊重命名/删除、角色卡与群定义保存/删除都在成功后置脏，避免 TTL 内读到旧索引。
- **两字中文**：新增 `message_bigrams` 表和 `meta` 版本标记；聊天入库时为相邻汉字写二元组，两字中文查询走 `bigram` 索引，三字以上仍走 FTS5 trigram，单字和英文/混合短查询保留 `LIKE` 回退。旧索引首次打开会清空并按新 schema 回填。
- **测试**：新增 `write_after_search_is_visible_immediately`、`two_char_chinese_query_uses_bigram_index`，并把索引测试改为 5 个。

验证（本轮）：

- `cargo fmt --all -- --check`：通过。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过。
- `cargo test --workspace`：**273 passed / 1 ignored**，doc test 1 passed；拆分是 API 104、CLI 2、contract 2、core 28、domain 20、ext 3、llm 17、prompt 40、sdk 4、services 11、store 42。
- `node tests/sse.test.mjs`、`node --experimental-vm-modules tools/check-esm.mjs`（5 入口、39 模块）、`node tools/check-boundary.mjs`：通过。
- **环境说明**：本机 Windows 的 VS Enterprise 没有安装 C++ 工作负载，`link.exe` 缺失，无法在本机完成 Rust 链接；上述 Rust 全量验证在云主机 Linux + Rust 1.100.1 上执行（当时仓库固定的 1.100.0 仅差补丁版本）。本机只跑了 `cargo fmt` 和前端 Node 检查，不能声称 Windows 本地全量测试已通过；Windows CI 仍待首次运行。

仍残留：单字/英文短查询 `LIKE`、owner 名称解析缓存、外部手改文件最多 500ms 滞后；M-5 仍不会自动重建不一致索引；M-9 的删除/重命名故障注入与混合维度读取测试已在第 0.4 节补掉，其余故障注入和浏览器 smoke 仍未补。

## 0.4 第六批：M-9 故障注入与 M-5 读取校验（2026-12-01）

这一批补的是上一轮明确留下的两个尾部：删除/重命名“主文件已变更、辅助清理失败仍应成功”的故障注入，以及向量索引读取时的维度一致性。

- **M-9 删除/重命名部分成功**：`troupe-store` 新增 3 个故障注入测试：
  - `delete_chat_succeeds_when_memory_cleanup_fails`：用目录占住 `memory_path`，让 `delete_chat_memory` 的 `remove_file` 失败；断言 `delete_chat` 仍成功、聊天文件已删除、记忆目录仍在。
  - `rename_chat_succeeds_when_memory_move_fails`：用目录占住旧记忆路径，让 `move_chat_memory` 读取失败；断言 `rename_chat` 仍成功、新聊天文件存在、旧记忆目录仍在。
  - `delete_group_succeeds_when_chat_cleanup_fails`：把群会话目录替换成普通文件，让 `remove_dir_all` 失败；断言 `delete_group` 仍成功、群定义已删除、占位文件仍在。
- **M-5 读取时校验**：`VectorStore::load` 与 `VectorStore::take` 在解析成功后调用 `validate_vector_entries`，不再只拦写盘；已有混合维度索引会在读取时返回 `Protocol`，而不是让 `search_index` 静默跳过一半条目。新增 `loading_a_mixed_dimension_index_is_rejected`，同时断言 `load` 和 `take` 都拒绝。
- **README**：测试数字同步到 277，分布更新为 API 104、CLI 2、contract 2、core 28、domain 20、ext 3、llm 17、prompt 40、SDK 4、services 12、store 45（共 277），另有 1 个 SDK 文档测试（共 278 passed）。

验证（本轮）：

- `cargo fmt --all -- --check`：通过。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过。
- `cargo test --workspace`：**277 passed / 1 ignored**，doc test 1 passed；分布为 API 104、CLI 2、contract 2、core 28、domain 20、ext 3、llm 17、prompt 40、sdk 4、services 12、store 45。
- `node tests/sse.test.mjs`、`node --experimental-vm-modules tools/check-esm.mjs`（5 入口、39 模块）、`node tools/check-boundary.mjs`：通过。
- **环境说明**：本机 Windows 仍因 Visual Studio C++ 工作负载/构建环境缺失，`cargo test` 在编译 `aws-lc-sys` 的 C 代码时失败（`INCLUDE` 为空、`cl.exe` 报 `stdalign_check.c` 错误，NASM 也无法写 obj）；上述 Rust 全量验证在云主机 Linux + Rust 1.100.1 上执行。本机只跑了 `cargo fmt`，不能声称 Windows 本地全量测试已通过。

仍残留：M-5 仍不会自动重建不一致索引；M-9 还缺群聊重名回填的 HTTP 级测试、真实上游“连接后不返回 body”的超时测试和浏览器 smoke；Windows CI 仍待首次运行。

## 0.10 依赖、嵌入语义与结构拆分（2026-12-02）

这一节处理 0.9 节列出的可落地项。拆分只做行为保持的模块迁移，不用“行数变小”代替回归验证。

### 依赖升级

- **`rusqlite 0.37.0 -> 0.43.0`**：改用 `features = ["bundled"]`，不再用 `bundled-full`。后者会拉入 `chrono 0.4.45`，触发 `RUSTSEC-2026-0543`（unmaintained，无修复版本）；业务代码没有使用 chrono。FTS5、bigram 索引、导入导出和 45 个 store 测试全部通过。
- **`tower-http 0.6.11 -> 0.7.1`**：`troupe-api` 和 `examples/embed` 的直接依赖都已升级，CORS、静态文件、TraceLayer 编译与运行正常。`reqwest 0.13.5` 仍传递依赖 `tower-http 0.6.11`，这不是本项目直接依赖残留，不能通过改本仓库清单消除。
- **`fs2 0.4.3 -> fs4 1.1.0`**：启用 `sync` 特性。`fs4` 把 API 改名为 `lock` / `try_lock`，并返回 `TryLockError`；store 的跨进程写锁、生成租约和“锁冲突返回 409”路径已迁移，`generation_lease_is_exclusive_across_store_instances` 等测试通过。
- `Cargo.lock` 已更新；`cargo check --locked --workspace --all-targets` 通过。

### 自动向量索引的配置语义

- CLI 新增 `embedding_explicit`：只有显式给出 `--embedding-base` / `--embedding-key` / `--embedding-model`（或对应环境变量）才启用远程 `/embeddings`。未显式配置时使用本地 `HashEmbedding`，不会把 OpenAI 兼容主端点隐式复用成 embedding 端点。
- 本地模式启动日志明确写“自动向量索引不会请求 /embeddings”；显式配置但缺 base/key 时告警并退回本地，不再静默发请求。
- 本地向量索引的模型名改为 `hash-128`，不再伪装成 `text-embedding-3-small`。这避免从本地模式切到远程模式时，旧索引因“模型名相同”被误判为可增量复用，混入不同维度的向量。
- 新增 `remote_embedding_requires_explicit_configuration`，覆盖未显式配置、复用主端点、独立端点、缺 key、强制本地五种分支。
- 真实运行中 `GET /api/chats/Lyra/default/vectors/status` 返回 `{"entries":5,"model":"hash-128","embedding_configured":true}`；服务日志没有 `自动向量索引失败` 或 `/embeddings` 警告。

### 结构拆分

- `troupe-store/src/lib.rs` 从约 2,452 行降到 **852 行**；角色卡、单聊、群聊、用量、快捷回复/预设/世界书分别拆到 `characters.rs`（179）、`chats.rs`（726）、`groups.rs`（328）、`usage.rs`（72）、`settings.rs`（150）。`impl Store` 的公开 API 不变，45 个 store 测试通过。
- `troupe-api/src/memory.rs` 从约 2,039 行降到 **1,687 行**；生成后的自动摘要/向量维护拆到 `memory/auto.rs`（300 行），路由和召回逻辑留在原模块。
- `troupe-prompt/src/lib.rs` 从约 4,392 行降到 **2,422 行**，测试移入 `tests.rs`（1,827 行）；`troupe-domain` 从约 3,289 行降到 **2,530 行**，测试移入 `tests.rs`（577 行）；`troupe-core` 从约 3,136 行降到 **2,013 行**，测试移入 `tests.rs`（1,033 行）。
- 仍未拆：`PromptSettings` 的 god config、`troupe-domain` 的类型集中、`troupe-llm` 的四协议混杂，以及前端 `backstage/groups.js`（731 行）。这些需要改变类型/事件边界，不是纯文件搬迁；本轮没有为了行数强行拆。

### RustSec 依赖漏洞扫描

- 使用官方预编译 `cargo-audit 0.23.0`，加载本地 RustSec advisory 快照 **1,593 条**，扫描 `Cargo.lock` 的 **240 个 crate 依赖**：**没有发现 vulnerability**。
- 之前 `cargo-audit` 从 git 拉 advisory 数据库时网络握手超时，因此改用 `codeload.github.com` 下载快照并指定 `--db ... --no-fetch --stale`。这是一次本地快照扫描，不是“刚从 git 更新到最新”的扫描。
- 去掉 `bundled-full` 后，`chrono` 的 unmaintained 警告也消失；当前扫描输出为空。

### 验证（最终代码）

- `cargo fmt --all -- --check`：通过。
- `cargo check --locked --workspace --all-targets`：通过。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过。
- `cargo test --workspace`：**284 个单元/集成测试 + 1 个 SDK 文档测试 = 285 passed，1 ignored**。分布为 API 109、CLI 3、contract 2、core 29、domain 20、ext 3、llm 17、prompt 40、SDK 4、services 12、store 45。
- Node 26.14.0：45 个 JS/MJS `node --check`、`tests/sse.test.mjs`、`check-esm.mjs`（5 入口、39 模块）、`check-boundary.mjs` 全部通过。
- 真实 Chrome 冒烟：首屏 1 角色/3 消息；发送后 5 条，最后一条 `Hello, traveler.`；刷新仍 5 条；停服务重启同一数据目录后 `GET /api/chats/Lyra/default` 仍 5 条。后台 4 个分组卡片、12 个 tab，控制台错误为空。截图在 `docs/audit-2026-12-02/shots-0.10/`。
- 无令牌监听 `0.0.0.0` 仍以退出码 1 拒绝启动。

### 仍存在

- Windows CI 仍未在 GitHub Actions 远端实跑；本机 Windows 门禁已全部通过。
- `troupe-prompt`、`troupe-domain`、`troupe-core` 仍在 2,000 行以上，`groups.js` 仍是单文件控制器；类型/协议边界重构未做。
- 单字/英文/混合短查询仍走 `LIKE`；外部手改聊天文件仍受 `ChatIndex` 500ms TTL 影响。
- `tower-http 0.6.11` 仍由 `reqwest 0.13.5` 传递依赖；RustSec 使用本地快照，未接入 CI 定时更新。

> 上述 `troupe-prompt` / `troupe-domain` / `troupe-core` 行数、`groups.js` 单文件和 `ChatIndex` 500ms TTL 已由第 0.11 节处理；单字/英文短查询仍保留为已知边界。

## 0.11 剩余结构收口与复验（2026-12-02）

这一节处理 0.10 末尾列出的结构项和索引 TTL。原则仍是行为保持：先按原文件行区间搬移，再逐 crate `cargo check --all-targets`，最后统一跑 fmt、clippy、全量测试和 Chrome 冒烟。

### `troupe-domain`：从类型集中拆成 7 个模块

- `lib.rs` 从约 2,530 行降到 **23 行**，只保留模块声明、`pub use` 和 `mod tests`。
- `character.rs` 369 行：`DepthPrompt`、`CharacterCard`、角色卡解析/导出、内嵌世界书转换。
- `chat.rs` 589 行：`ChatMessage`、`FloorEvent`、`ChatFile` 及其 `meta_*` / `floor_event_line`。
- `actor_group.rs` 641 行：`ActorKind`、`ActorProfile`、`GroupMemberProfile`、`Group` 和群选人语义。
- `settings.rs` 498 行：快捷回复、正则、`PromptSection`、`InstructSettings`、`Persona`、`VariableStore`、`ChatSettings`。
- `world.rs` 245 行：`WorldInfoEntry`、`WorldInfoBook`、`TimedWorldInfo` 和 serde 默认值。
- `memory.rs` 206 行、`preset.rs` 171 行；`tests.rs` 577 行保持 `use super::*`。
- 拆分中修掉的编译问题：世界书 serde 引用的 `default_*` 随类型移入 `world.rs`；`actor_group` 补 `ChatFile`；`chat` 补 `DEFAULT_PROMPT_ORDER` / `LEGACY_DEFAULT_PROMPT_ORDER` / `TimedWorldInfo`。20 个 domain 测试通过。

### `troupe-prompt`：宏与世界书扫描移出主文件

- `lib.rs` 从约 4,392 行（拆分前）降到 **1,402 行**；`macros.rs` 559 行，包含 `MacroContext`、`apply_macros`、变量 / `if` / `roll` 宏、`expand_macros`、`wrap_context_template`。
- `world_info.rs` 633 行，包含扫描文本缓存、关键词/次关键词、概率门、包含组、递归、延迟层级和 `scan_world_info`；`splitmix64` 一并移入，宏模块通过 `crate::world_info::splitmix64` 使用。
- 跨模块可见性只做最小调整：`MacroContext` 及字段、`apply_macros` / `expand_macros` / `wrap_context_template`、`WorldScanInput` 及字段、`scan_world_info`、`contains_key`、`splitmix64` 改为 `pub(crate)`；`contains_key` 仅在测试构建下从根再导出。
- `tests.rs` 1,828 行；40 个 prompt 测试通过。

### `troupe-core`：时间/正则/事实解析辅助移出主文件

- `lib.rs` 从约 3,136 行降到 **1,742 行**；`helpers.rs` 370 行，包含 `WinSystemTime` / `GetLocalTime`、`macro_time_now`、`WEEKDAYS`、`unix_*` / `civil_from_days`、`clip_chars`、`validate_regex`、`strip_leading_assistant_tag`、`apply_character_regex_scripts`、`apply_regex_rules`、`parse_extracted_facts`。
- `lib.rs` 用 `mod helpers; pub use helpers::*;` 保持公开 API；`parse_extracted_facts`、`clip_chars` 改为 `pub(crate)`；`RegexRule` / `RegexTarget` 从 core 根公开再导出，避免 `tests.rs` 的 `use super::*` 失效。
- 29 个 core 测试和 1 个 ignored 文档测试通过。

### `groups.js`：控制器按职责拆成 5 个模块

- 原 **763 行**单文件 `web/assets/backstage/groups.js` 改为 **112 行**入口，只保留 `mount` 事件分发和 `reload` 再导出。
- `groups-context.js` 44 行：会话发布/清除、`groupSpeaker`、上下文快照。
- `groups-data.js` 50 行：`reload`、`loadChats`、`loadChat`。
- `groups-memory.js` 88 行：群记忆读取、追加、摘要、抽取。
- `groups-admin.js` 248 行：成员收集/配置、actor 设置、群保存/删除、群会话新建/重命名/删除、会话设置、向量索引、群/会话导入导出。
- `groups-chat.js` 264 行：上下文预览、旁白、单轮生成、场景连发、自动连发、`sceneRow`。
- 6 个模块 `node --check` 通过；`node --experimental-vm-modules tools/check-esm.mjs` 从 39 个模块增至 **5 个入口 / 44 个模块**。Node 26 下不带 `--experimental-vm-modules` 会因 `vm.SourceTextModule` 不是构造函数而失败，这是运行参数问题，不是模块图错误。

### `ChatIndex` TTL

- `SYNC_INTERVAL` 从 `500ms` 降到 `100ms`，减少外部直接改写 JSONL 后搜索看不到的时间窗。
- 新增 `external_edit_is_visible_after_sync_interval`：搜索建立索引后直接改写 `data/chats/hero/main.jsonl`（不经过 `Store::save_chat`、不置 dirty），睡眠 150ms 再搜索“南境”，断言命中且“北境”为空。该测试通过，store 测试从 45 增至 **46**。
- 单字中文、英文/混合 1–2 字查询仍走 `LIKE`。本轮没有为这些查询建立英文 ngram 索引：单字索引的选择性过低，英文二元组会把整本聊天拆成大量行，收益和写放大都不划算；这条保留为已知边界，而不是把它伪装成已解决。

### 验证（最终代码）

- `cargo fmt --all -- --check`：通过。
- `cargo check --locked --workspace --all-targets`：通过。
- `cargo clippy --locked --workspace --all-targets -- -D warnings`：通过。
- `cargo test --locked --workspace`：**285 个单元/集成测试 + 1 个 SDK 文档测试 = 286 passed，1 ignored**。分布为 API 109、CLI 3、contract 2、core 29、domain 20、ext 3、llm 17、prompt 40、SDK 4、services 12、store 46。
- Node 26.14.0：6 个 groups 模块 `node --check`、`tests/sse.test.mjs`、`check-esm.mjs`（5 入口 / 44 模块）、`check-boundary.mjs` 全部通过；边界检查统计 Rust 57 文件 / 37,815 行，前端 44 文件 / 7,291 行。
- 重建 `D:\hearth-target\debug\troupe-cli.exe`（2026-12-02 01:41:37）后跑真实 Chrome 冒烟：首屏 1 角色 / 3 消息；发送后 5 条，最后一条 `Hello, traveler.`；刷新仍 5 条；停服务后用同一数据目录重启，`GET /api/chats/Lyra/default` 仍返回 5 条；后台 4 个分组卡片、12 个 tab，`bootErrors` / `sendErrors` / `manageErrors` 均为空。截图与结果在 `docs/audit-2026-12-02/shots-0.11/` 和 `docs/audit-2026-12-02/browser-smoke-0.11.json`。

### 仍存在

- Windows CI 仍未在 GitHub Actions 远端实跑；本机 Windows 门禁已全部通过。
- 单字中文、英文/混合 1–2 字查询仍走 `LIKE`；没有英文 ngram 索引。
- `PromptSettings` 的 god config、`troupe-llm` 的四协议混杂、`troupe-api/src/memory.rs`（约 1,687 行）仍未重构；这些需要改类型/协议边界，不是纯文件搬迁。
- `groups.js` 拆分后的模块只做了语法、模块图、浏览器首屏/发送/后台加载验证；群定义保存、导入导出、记忆摘要等低频交互没有逐项点测。
- 未 `git commit`、未打包。

> 上面列出的短查询、`PromptSettings`、`troupe-llm`、`troupe-api/memory` 和群聊低频点测已由第 0.12 节处理；GitHub Actions 远端与提交/打包仍未做。

## 0.12 剩余项收口：短查询、协议/模块拆分、`PromptSettings` 与群聊点测（2026-12-02）

这一节处理 0.11 末尾列出的剩余项，并把“只做结构搬迁”推进到“低频交互也有真实浏览器证据”。

### 1–2 字短查询：`chat_grams` 候选索引

- `troupe-store/src/index.rs` 为每个会话维护去重后的单字和相邻二字表 `chat_grams`，主键 `(kind, owner_id, chat_id, gram)`，并建 `chat_grams_lookup(gram)`；写入聊天时随 `upsert_chat` 批量 `INSERT OR IGNORE`，删除会话、重建索引和 bigram 迁移都会同步清理。
- 1–2 字且不是“两字汉字”的查询不再全表 `LIKE`：先从 `chat_grams` 精确取候选会话，再只 join 这些会话的 `messages`，用 `LOWER(m.text) LIKE` 做最终校验，保留大小写不敏感和精确匹配语义。两字汉字仍走 `message_bigrams`，3 字以上仍走 FTS5 trigram。
- 新增迁移版本键 `chat_grams=1`；旧索引首次打开会整体清空，由下一次 sync 重建。新增 `one_and_two_char_non_cjk_queries_use_chat_gram_candidates`：单字“北”和英文二字“mo”都能命中，且 `chat_grams` 中对应 gram 各有一行；store 测试从 46 增至 **47**。

### `troupe-llm`：四协议拆成独立模块

- `lib.rs` 从约 1,528 行降到 **726 行**，只保留公共类型、`ModelPort` / `RetryingModel`、厂商目录、`create_provider`、模块声明和公开再导出。
- `openai.rs` 301 行、`anthropic.rs` 150 行、`gemini.rs` 149 行分别承载三种请求体与 SSE 解析；`stream.rs` 244 行承载公共 HTTP、SSE 边界、usage 合并和错误读取。
- 公开 API 用 `pub use` 保持不变；测试需要的私有函数用 `#[cfg(test)] pub(crate) use` 从各模块再导出。`cargo check -p troupe-llm --all-targets` 通过，17 个测试通过。

### `troupe-api/src/memory.rs`：按摘要/抽取/召回拆目录模块

- 原约 1,743 行单文件改为 `memory/mod.rs`（11 行）加 `summarize.rs` 261 行、`extract.rs` 476 行、`recall.rs` 1,013 行；`auto.rs` 继续承载自动摘要/向量维护。
- `mod.rs` 只做模块声明和 `pub(crate)` 再导出；跨模块访问的 `begin_auto_summary`、`settle_memory_usage`、`AutoSummaryLease`、`ContextRequest` 字段收敛为 `pub(crate)`。`cargo check -p troupe-api --all-targets` 通过，109 个测试通过。

### `PromptSettings`：23 个顶层字段收成四组

- 新增 `PromptBudget`（预算与分词）、`WorldScanSettings`（扫描/递归/计时）、`PromptLayout`（区块顺序/Instruct/自定义条目/额外深度）、`MacroSettings`（时间/变量/模型/群聊上下文）。
- `PromptSettings` 现在只有 `budget`、`world`、`layout`、`macros` 四个字段，默认值分别由子结构实现；所有 `settings.<字段>` 读取和 `PromptSettings { ... }` 构造点同步迁移，`cargo check --locked --workspace --all-targets` 通过，prompt 40 / core 29 个测试通过。

### 群聊后台低频交互点测

- `tools/ui-fixture.mjs` 增加 `groups/smoke-inn.json` 和 `group_chats/smoke-inn/night.jsonl`（8 条公开消息），让后台有可点的群定义、会话和记忆数据。
- `tools/browser-smoke.mjs` 新增 `groupsUi`：切到群聊 tab、选中群和会话、校验群/会话导出与导入按钮、点“预览上下文”、改群名并保存、点群共享摘要和抽取；`window.confirm` 在测试中自动确认。
- `tools/mock_openai.mjs` 对“长期记忆抽取器”请求返回合法 JSON 数组，其余请求继续走固定流式短回复。
- 最新真实 Chrome 结果：群列表 1 行；群导出 `/api/groups/smoke-inn/export`；预览 `本轮发言者：Lyra … Token207 / 7680`；保存 toast `群聊已保存`；摘要 `摘要已写入（覆盖 2/8 条消息）`；抽取 `抽取完成：1 条记忆（已自动去重）`；`groupsUi.errors` 为空。

### 最终门禁与证据

- `cargo fmt --all`、`cargo check --locked --workspace --all-targets`、`cargo clippy --workspace --all-targets -- -D warnings` 全部通过。
- `cargo test --workspace`：**286 个单元/集成测试 + 1 个 SDK 文档测试 = 287 passed，1 ignored**；分布为 API 109、CLI 3、contract 2、core 29、domain 20、ext 3、llm 17、prompt 40、SDK 4、services 12、store 47。
- 重建 `D:\hearth-target\debug\troupe-cli.exe`（2026-12-02 02:00:48）后跑真实 Chrome 冒烟：首屏 1 角色 / 3 消息；发送后 5 条，最后 `Hello, traveler.`；刷新仍 5 条；后台 4 分组 / 12 tab；`bootErrors` / `sendErrors` / `manageErrors` 为空。结果与截图在 `docs/audit-2026-12-02/browser-smoke-0.12.json` 和 `docs/audit-2026-12-02/shots-0.12/`。

### 仍存在

- `git remote -v` 为空，GitHub Actions 仍无法在远端实跑；本机 Windows 门禁已全部通过。
- 1–2 字查询仍有候选会话内的最终 `LIKE` 校验，但已经不再扫描全库消息；候选集过大时仍会退化为多会话扫描，需要按真实数据量观察。
- 未 `git commit`、未打包；工作区改动保留原样。

## 1. 审查范围与证据边界

### 1.1 已检查

- 11 个 crate 的 `Cargo.toml`、根 `Cargo.toml`、`Cargo.lock`、CI、README 中的工具链说明。
- `troupe-store` 的单聊/群聊文件读写、索引、备份恢复、记忆、锁与原子写入。
- `troupe-core` 的上下文构建、`effective_settings` / `effective_preset`、世界书加载、群成员注入、摘要入口。
- `troupe-prompt` 的 `PromptSettings`、`compile_impl`、历史填充和 token 统计。
- `troupe-api` 的错误映射、生成/导演/设定师/记忆/群聊/媒体/搜索路由。
- `troupe-services` 的 TTS、图片、Embedding、VectorStore、`chunk_text`。
- 前端 `app/generate.js`、`backstage/core.js`、`backstage/groups.js` 等关键状态与 SSE 路径。
- 测试分布、CI 矩阵、平台分支和依赖解析结果。

### 1.2 未完全覆盖

- 没有逐行读完 `troupe-api/src/ensemble.rs`、`creator.rs`、`prefs.rs`、`characters.rs`、`system.rs` 的全部实现，也没有逐行读完前端所有页面组件。
- 没有做运行时 profiling、分配统计、SQLite `EXPLAIN QUERY PLAN` 或前端性能录制。性能结论是代码路径和复杂度推断，不是实测延迟。
- 初稿时没有实际执行 `rusqlite 0.37 -> 0.43`、`tower-http 0.6 -> 0.7`、`fs2 -> fs4` 的升级验证；这三项已在第 0.10 节于 Windows 本机实际升级并通过门禁。
- 没有跑覆盖率、fuzz、property test；Windows CI 也仍未在 GitHub Actions 远端实跑。初稿时 Rust 门禁在云主机 Linux 通过、Windows 本地只跑了 `cargo fmt` 与前端 Node 检查；第 0.10 节最终代码已在本机 Windows 跑完 `cargo fmt`、`cargo check`、`cargo clippy`、`cargo test` 和 Chrome 冒烟。文中标注“推断”的性能项，仍需要基准测试确认。

---

## 2. 高严重度问题

### H-1 提示词 token 预算存在重复扣除和漏计，预算结果不可信

**位置**：`crates/troupe-prompt/src/lib.rs`

- `fixed` 在 `2444-2477` 计算，已经把 `depth_messages` 和 `new_chat_marker` 计入固定开销。
- `fill_history` 在 `2209-2220` 又在 `instruct.enabled` 时从 `plan.budget` 里扣一次 `new_chat_marker` 和每一条 depth 消息。
- `fixed` 只统计消息正文，不统计 `apply_instruct` 给固定区块加上的前后缀；`total_tokens` 在 `2500-2508` 才按最终消息重新统计。
- `PromptStats.budget_tokens` 对外表示预算是 `max_context - reserved_tokens`，但最终 `total_tokens` 并没有被强制约束在这个值内。

**影响范围**：所有单聊、群聊、续写、群聊 ensemble 的提示词构建；启用 Instruct 的预设尤其明显。

**后果**：

- 历史预算被重复扣减，模型实际能看到的历史比配置允许的更少，表现为“明明上下文还够，却提前丢历史”。
- 固定区块的 Instruct 前后缀没有进入 `fixed`，最终请求可能超过 `max_context`，上游可能返回 400、截断或静默丢弃。
- 预算统计不可信，后续做“上下文使用率” UI 或自动压缩时会建立在错误数字上。

**建议**：把预算计算收敛到一个 `TokenBudget`，只对“最终准备发送的消息序列”统计一次；`fixed` 不应同时包含 depth/marker 又被 `fill_history` 重复扣。补一个带 `instruct.enabled = true`、depth prompt 和 new-chat marker 的测试，断言 `total_tokens <= budget_tokens`，并断言历史没有被过度裁剪。

---

### H-2 辅助模型/媒体调用缺少总超时，后台维护任务没有并发上限

**位置**：

- `crates/troupe-services/src/lib.rs:34-39`：HTTP client 只设置 20 秒 connect timeout。
- `crates/troupe-api/src/director.rs:923-928`：导演直接 `stream_chat` 并循环读取，没有 idle/total timeout。
- `crates/troupe-api/src/creator.rs:210-228`：设定师同样直接消费 stream，没有超时。
- `crates/troupe-api/src/memory.rs:1583-1697`、`1701-1838`：每次生成完成后 `tokio::spawn` 自动摘要/向量维护，没有按会话去重、没有全局 Semaphore、没有任务超时。
- TTS、图片、Embedding 也使用只带 connect timeout 的 client；连接建立后上游不返回 body 时，请求可以长期挂住。

**影响范围**：摘要、导演、设定师、翻译、TTS、图片、向量索引；主生成链路不在此列，`generate.rs:7-11` 已有 30 秒 connect、120 秒 idle、15 分钟总超时，ensemble 也有 45 秒单演员超时。

**后果**：

- 上游“接受连接但不吐数据”时，请求线程和 `QuotaReservation` 会一直占着；用户看到的是长时间无响应，后台看到的是配额被预扣但无法结算。
- 每个生成任务都可能启动一个后台摘要任务，快速连续生成时会出现同一会话多个摘要并发，浪费 token，也可能互相覆盖摘要结果。
- 关闭页面/取消请求不一定能取消后台任务，进程退出前可能还有未完成任务。

**建议**：抽一个统一的 `RequestPolicy`（connect / idle / total 三层超时），至少覆盖 director、creator、memory summary、translate、TTS、image、embedding。自动维护用 `Semaphore` 限制全局并发，并用 `(character, chat)` 去重；任务开始时登记，结束/取消时确保 reservation 释放。补一个 mock server“建立连接后不返回”的测试。

---

### H-3 群聊旧消息回填在角色重名时会把消息归给错误的说话人

**位置**：`crates/troupe-api/src/groups.rs:400-419`

注释写的是“找不到或重名时保留空值”，但实现是：

```rust
names.entry(card.name.clone()).or_insert_with(|| member_id.clone());
```

同一个名字第二次出现时，`or_insert_with` 不会覆盖，最终会稳定命中第一个成员，而不是保留空值。

**影响范围**：所有只有角色名、没有 `speaker_id` 的旧群消息；尤其是用户自己建了两个同名角色，或导入的角色卡重名时。

**后果**：旧消息会被归到第一个同名成员，后续群上下文、角色记忆、向量索引、说话人 UI 都基于错误归属。这个错误不会报错，只会让模型“记错谁说了什么”。

**建议**：用 `HashMap<String, Option<String>>`，第一次插入 `Some(id)`，发现重复时改成 `None`；回填时只处理 `None` 的缺失说话人。补一个“两个同名成员 + 一条旧消息”的测试，断言 `speaker_id` 仍为空，而不是落到第一个成员。

另外，`backfill_group_speakers` 目前在每次 GET 群会话和群上下文预览时都会先加载全部成员角色卡，即使所有消息都已有 `speaker_id`。建议先扫描是否存在缺失 speaker 的消息，再决定是否加载 roster。

---

### H-4 会话删除/重命名在主文件已变更后，辅助清理失败会留下不一致状态

**位置**：

- `crates/troupe-store/src/lib.rs:1095-1130`：`rename_chat` 先 `fs::rename` 主聊天文件，再 `move_chat_memory(...)?`。
- `crates/troupe-store/src/lib.rs:1133-1150`：`delete_chat` 先删除主聊天文件，再 `delete_chat_memory(...)?`。
- `crates/troupe-api/src/groups.rs:148-163`：`delete_group` 先删群定义，再删群记忆。
- 相关注释明确写着“索引/记忆删除失败不阻塞会话删除”，但代码用了 `?`，实际会阻塞并返回错误。

**影响范围**：删除会话、重命名会话、删除群聊；当记忆文件被占用、权限异常、磁盘只读或解析失败时触发。

**后果**：

- 主聊天文件已经消失或改名，接口却返回 500；前端可能提示“删除失败”，用户重试后得到 NotFound，状态与提示不一致。
- 更严重的是孤儿记忆：删除会话时记忆没删掉，之后用同一个 ID 重建会话，可能读回上一轮的旧记忆，造成语义污染甚至隐私泄露。
- 重命名时主文件已改名，但记忆仍挂在旧 chat_id 下，后续摘要/召回会写到错误 scope。

**建议**：把“主文件变更”和“辅助清理”分成明确的两阶段。辅助清理失败应记录 `tracing::warn` 并继续返回成功，或者写入一个待清理 journal 由下次启动补偿；不要在主文件已不可逆变更后把错误直接抛给客户端。若要保持强一致，需要先做可回滚的临时移动/备份，再提交。补一个“记忆文件不可删除”的注入测试，验证接口不会留下半完成状态。

---

### H-5 读取路径不加锁，单个损坏聊天会让全局搜索失败

**位置**：

- `crates/troupe-store/src/lib.rs:767-796`：`load_chat` 直接 `fs::read`，不拿写锁；`load_chat_with_revision` 才拿锁。
- `crates/troupe-store/src/lib.rs:973-1045`：文件扫描回退中每个聊天都用 `read_chat_file(&path)?`，任意一个解析错误会中止整个搜索。
- `crates/troupe-store/src/index.rs:277-282`：索引 `sync` 读取聊天失败时直接返回错误，没有跳过或隔离坏文件。
- `crates/troupe-store/src/lib.rs:1009`：`if query.is_none() && hits.len() >= limit * 4 { continue; }` 只是继续当前内层循环，并没有提前退出，属于无效优化。

**影响范围**：会话加载、搜索、最近会话、索引同步、群聊上下文预览。

**后果**：

- `append_chat_line` 在写锁内追加一行，但 `load_chat` 不拿锁；并发生成和 GET 可能读到写了一半的行。`parse_chat_bytes` 对坏行是“报错而不是跳过”，于是一次普通的页面刷新就可能返回 400/500。
- 任意一个聊天文件损坏后，`sync` 和文件扫描回退都会整体失败，搜索不是“少一个会话”，而是“全部不可用”。
- 进程崩在 `write_all` 中间时，`append_chat_line` 只会补一个换行，不能修复半截 JSON；后续追加会让坏行永久留在文件里，直到人工处理。

**建议**：读路径至少做“读锁或 revision 重试”：读到解析错误时，比较文件 revision，若已变化则重试一次；仍失败则把该聊天标记为坏文件并跳过，记录 warning。索引同步也应跳过单个坏聊天并继续，只有显式 `rebuild_search_index` 才把完整错误返回。补一个“追加过程中并发读取”的测试和一个“坏聊天不影响其他搜索结果”的测试。

---

## 3. 中严重度问题

### M-1 群聊每轮重复加载角色卡/预设/世界书，可能退化为 O(N²)

**位置**：

- `crates/troupe-api/src/groups.rs:678-761`：`resolve_group_turn` 对每个成员 `load_character`，再对每个成员 `load_actor`，最后又单独 `load_character(&speaker_id)`；一个 N 人群回合约 2N+1 次角色卡读取。
- `crates/troupe-core/src/lib.rs:1393-1397`：`build_context_with_card` 先 `effective_settings(chat)`，紧接着又 `effective_preset(chat)`；前者内部已经调用过 `effective_preset`。
- `crates/troupe-core/src/lib.rs:1471-1497`：群聊分支又遍历 `group.members` 重新 `load_character`，只为拼 names/depth prompts。
- `crates/troupe-core/src/lib.rs:1690` 起：`world_info_for_card` 每次构建都重新读取/解析默认世界书、角色书和额外书，没有 mtime 缓存。
- ensemble 每个演员构建一次上下文时，会重复上述工作，最坏可退化为 O(N²) 文件读取和解析。

**影响范围**：群聊生成、群聊上下文预览、ensemble；单聊也受 preset/world book 重复读取影响。

**后果**：当前 55 个群会话、2.5 MB 数据下还能接受；成员数增长、聊天变长后，首 token 延迟和磁盘 I/O 会明显上升。角色卡带 `raw` / `character_book` 时，`character.clone()` 还会深拷贝大字段。

**建议**：引入一次加载的 `GroupRoster`（`Vec<Arc<CharacterCard>>` + actors），在 `resolve_group_turn` 后传给上下文构建器；增加 `effective_settings_with_preset(chat, preset)`，避免二次读取；世界书按路径 + mtime 缓存，角色卡用 `Arc` 或把导入用的 raw 字段与运行时字段分离。验收可以用一个 12 人群的基准，记录每轮 `load_character` 次数和首 token 时间。

---

### M-2 聊天搜索/最近会话每次全量同步索引，短中文查询退化为全表扫描

**位置**：`crates/troupe-store/src/index.rs`

- `sync`（`236-305`）每次搜索/最近会话前调用 `current_entries`（`352-388`）：解析所有角色卡、遍历所有群和所有会话、对每个聊天文件 `stat`。当前规模可接受，会话数上千后是明显的线性成本。
- 查询长度少于 3 个字符时走 `LOWER(m.text) LIKE '%q%'`（`147-162`）。前导通配符无法利用普通索引；中文两字词非常常见，等于扫描全部消息。
- 命中后逐条 `snippet_at`（`169-171`），最近会话逐条 `last_message`（`216-221`），都是 N+1 SQL。
- 索引不可用时回退到 `collect_chat_hits`，会读取并解析全部聊天；`limit` 在回退分支里没有真正生效，`1009` 的 `continue` 是无效优化。

**影响范围**：`/api/search`、最近会话列表、后台会话导航；数据量增长后直接影响首屏和搜索响应。

**后果**：两字中文搜索和每次搜索的索引同步会随消息/会话数线性增长；N+1 查询增加 SQLite 往返；回退路径可能一次性把大量命中放进内存，`limit` 形同虚设。

**建议**：优先把索引改成写入时增量更新（或持久化 `mtime` 元数据，启动时只做一次全量校验），不要在每次查询前全量 `current_entries`；为中文短查询增加 bigram/前缀索引，或把最小 FTS 长度和分词策略做成可配置；snippet/last message 用 JOIN、窗口函数或批量查询一次取回；回退路径用有标签的 `break` 或 top-k 堆，真正执行 `limit`。建议用 1,000 个会话的合成数据做基准，分别测 2 字、3 字和英文查询。

---

### M-3 `update_chat_header` 每轮重写整份聊天，和“只改头信息”的文档相反

**位置**：

- `crates/troupe-store/src/lib.rs:883-894`：文档说“只改消息列表之外的头信息，不重写消息”，实现却直接调用 `update_chat`，后者加载并重写完整 JSONL。
- `crates/troupe-api/src/generate.rs:686-696`：每轮需要推进 timed world info 时调用 `update_chat_header`。
- `crates/troupe-store/src/lib.rs:1153-1163`：`append_message` 也是“加载整份 → push → 全量写回”，与已经存在的 O(1) `append_chat_line` 语义重复。

**影响范围**：每个需要推进计时世界书的生成回合；长聊天尤其明显。

**后果**：生成路径已经用 `append_chat_line` 做到了追加成本与历史长度无关，但收尾的 header 更新又把整份聊天读一遍、写一遍，长会话下会抵消追加优化的收益，并延长全局写锁持有时间。

**建议**：把 header 独立成 sidecar 文件，或只重写 JSONL 第一行并原样拼回剩余字节；至少要做到“内容没变化就不写”。`append_message` 要么标记 deprecated 并引导使用 `append_chat_line`，要么实现真正的追加语义，避免 SDK 使用者误用 O(n) 接口。

---

### M-4 部分 async handler 仍在 Tokio worker 上做同步文件 IO / CPU 工作

**位置**：

- `crates/troupe-api/src/memory.rs:1368-1425`：`context_preview` 在 async handler 中直接 `load_chat`、构建上下文、加载世界书。
- `crates/troupe-api/src/groups.rs:772-829`：`group_context_preview` 直接加载群、回填 speaker、构建上下文。
- `crates/troupe-api/src/media.rs:37`、`98`：TTS/图片结果直接在 handler 中 `save_media_bytes`。
- `crates/troupe-api/src/creator.rs:112`：在 async 路径中同步 `count_tokens`，精确 tokenizer 下会占用 worker。

**影响范围**：调试预览、图片/语音生成、设定师草稿；不是主生成，但与 SSE/普通 CRUD 并发时会争抢 Tokio worker。

**后果**：长聊天、大角色卡或多成员群聊时，预览请求会阻塞其它请求的调度；项目已经有 `ApiState::blocking`，这些路径属于实现不一致，而不是架构限制。

**建议**：把所有同步 store IO 和重 CPU 的 prompt 编译放进 `state.blocking`；异步的 embedding/recall 留在外层，加载和构建包进闭包。`count_tokens` 如果使用精确 tokenizer，也应放进 blocking 或做缓存。

---

### M-5 异常处理存在静默降级、错误分类不准和内部信息泄露

**位置与现象**：

- `crates/troupe-core/src/lib.rs:1558-1574`：`effective_preset` 对 preset 读取/解析错误 `.ok()` 后静默回落到服务默认预设；`effective_settings` 对 persona 读取 `.ok()?` 静默丢弃。损坏的预设不会留下日志，生成参数会悄悄变化。
- `crates/troupe-api/src/memory.rs:1341-1360`：recall 对每个 scope 的 `load_memory` 使用 `if let Ok(...)`，单个 scope 失败会静默返回不完整记忆。
- `crates/troupe-api/src/groups.rs:701-709`：`load_actor(...).unwrap_or(true)` 把 actor sidecar 读取失败当成“允许自动发言”。
- `crates/troupe-api/src/lib.rs:615-657`：`StoreError::Card`（包括聊天文件损坏、索引锁中毒、索引已关闭）统一映射成 400；IO/SQLite 的完整错误文案直接进入 HTTP 响应。`page_with_versions`（`1008-1018`）还会把服务器绝对路径带进错误。
- `crates/troupe-api/src/lib.rs:223-234`：`QuotaReservation::release_local` 在锁中毒时直接跳过释放，预扣额度可能永久留在 tracker；`troupe-ext` 的 `expect("扩展清单锁")` 会让锁中毒直接 panic。
- `crates/troupe-services/src/lib.rs:329-334`：Embedding 响应用 `filter_map(Value::as_f64)` 丢弃非数字分量；`search_index` 又静默跳过维度不一致的 entry，坏上游最终表现为“没有召回”而不是协议错误。

**影响范围**：预设/persona、记忆召回、群聊自动发言、搜索/索引错误、配额、扩展开关、向量检索。

**后果**：损坏数据改变行为但无日志；服务端数据错误被标成 400，客户端以为是自己请求有问题；绝对路径、SQL/上游正文泄露到响应；锁中毒时配额泄漏或 panic；向量维度错误被伪装成“无结果”。

**建议**：区分“不存在”“解析失败”“暂不可用”三种情况：不存在可以回落到默认值，解析失败要 `tracing::warn` 并保留可诊断信息；新增 `StoreError::Corrupt` / `Unavailable`，5xx 返回通用文案，详细错误只写日志；锁中毒统一用 `unwrap_or_else(PoisonError::into_inner)` 或显式恢复；Embedding 校验每个分量和维度，维度不一致返回 `ServiceError::Protocol`。

---

### M-6 扩展配置损坏会 fail-open，且写入不是原子的

**位置**：`crates/troupe-ext/src/lib.rs:75-84`、`103-125`

`ExtensionHost::new` 对 `extensions.json` 的读取和解析都用了 `if let Ok(...)`，解析失败就保留 `builtin_manifests()` 的默认状态，也就是所有内置扩展默认启用。`set_enabled` 用 `std::fs::write` 直接覆盖文件，崩溃或并发写入可能留下截断的 JSON；下一次启动又会 fail-open。

**影响范围**：TTS、图片、向量、分支、群聊、预设、世界书等所有通过扩展闸门控制的能力。

**后果**：用户明确关闭过的能力可能在配置损坏后被重新打开；并发切换两个扩展时，后写覆盖前写，用户会看到“开关自己变回去了”；截断文件不会被发现。

**建议**：配置解析失败要记录 error，并采用 fail-closed（保留上次已知状态或拒绝启动扩展）而不是默认全开；写入用临时文件 + rename 的原子写；并发开关在同一个写锁内完成“改内存 + 写文件”。补一个损坏 `extensions.json` 的测试，断言不会静默启用全部能力。

---

### M-7 向量检索、文本切分和备份路径存在可避免的 CPU/内存开销

**位置**：

- `crates/troupe-services/src/lib.rs:916-920`：`chunk_text` 每 push 一个字符就 `current.chars().count()`，长段落是 O(n²) 字符计数。
- `crates/troupe-services/src/lib.rs:858-885`：`search_index` 先克隆所有正分命中的 `id/text/metadata`，再排序截断；`cosine` 对每个 entry 都重新计算 query 范数。
- `crates/troupe-services/src/lib.rs:467-478`：`VectorStore` 只缓存最近一个 `(character, chat)`，切换会话会重新反序列化整份可能数 MB 的 JSON。
- `crates/troupe-store/src/lib.rs:1764-1768`：备份只排除 `backups/` 和 `locks/`，会复制可重建的 `index.sqlite3`（当前约 7.6 MB）及其 WAL/SHM；恢复后又会 `rebuild` 索引。
- `crates/troupe-store/src/lib.rs:1785-1823`：`list_backups` 每次都递归统计每个备份的文件数和字节数。

**影响范围**：长消息的向量索引、向量召回、备份创建和备份列表。

**后果**：当前数据规模下不至于致命，但长段落切分和多次会话切换会放大 CPU/IO；备份体积被索引文件主导，且复制打开的 SQLite/WAL 不是一致性快照，恢复时还要重建。

**建议**：`chunk_text` 维护字符计数器或按 `char_indices` 切片；检索用固定大小 top-k 堆，只克隆最终结果，并缓存 query 范数/entry 范数；VectorStore 改成小型 LRU（2–4 个会话）；备份排除 `index.sqlite3*`，恢复后重建索引；备份列表持久化 manifest 或缓存统计。

---

### M-8 前端 SSE 解析不处理尾部缓冲，且大量静默 catch 会隐藏状态错误

**位置**：

- `web/assets/app/generate.js:192-213` 和 `web/assets/backstage/core.js:40-60` 都在 `done` 时直接退出，没有 `decoder.decode()` flush，也没有处理 `buffer` 中最后一个没有 `\n\n` 结尾的事件。
- `core.js` 每个 block 只取第一条 `data:` 行，和 `generate.js` 的多行处理不一致。
- 前端有 14 处 `.catch(() => {})` / `.catch(() => null)`，包括生成结束后 `loadChat` 失败、usage 读取失败、creator 回滚删除失败等。

**影响范围**：流式生成结束事件、最后一个 token/usage、多字节字符、生成后的 UI 状态。

**后果**：代理或上游在最后一个 `done` 事件后直接关闭连接时，前端可能收不到最终事件；`TextDecoder` 未 flush 时最后一个多字节字符可能丢失；生成结束后的 `loadChat` 失败会被吞掉，用户看到旧消息但没有提示。

**建议**：抽一个共享的 SSE parser，循环结束后 `buffer += decoder.decode()`，再按最后一个空行/完整事件处理残留；对 JSON 解析失败和流读取失败给出统一错误回调；静默 catch 只保留真正可忽略的场景（如 usage 刷新），生成收尾、删除回滚、保存失败至少 toast 或写入统一错误区。补一个“无尾空行/最后多字节字符”的 Node 单测。

---

### M-9 测试覆盖集中在主路径，索引、向量、摘要、前端和 Windows 分支缺口明显

**位置/事实**：

- `cargo test --workspace` 初稿时 256 passed、1 ignored，当前 263 passed、1 ignored；主生成、群聊、记忆 CRUD、ETag、配额、导入导出等有不少集成测试，这是优点。
- `troupe-api/src/memory.rs`、`groups.rs`、`messages.rs`、`generate.rs`、`system.rs`、`characters.rs`、`vectors.rs`、`prefs.rs` 没有模块内测试；摘要、向量、搜索、分支、备份 HTTP 路由主要依赖 store/core 层测试或没有直接测试。
- `troupe-store/src/index.rs` 没有模块测试，FTS5 trigram、短查询 `LIKE` 回退、索引同步删除、mtime 变化、SQLite 不可用回退都没有自动化覆盖。
- 前端 6,800 行现在有 `tests/sse.test.mjs` 覆盖共享 SSE 解析器，但其余仍只有 `node --check`、ES module 图检查、许可边界和 headless Chrome 冒烟；`groups.js` 的 20 个 `data-action`、creator 的草稿采用/回滚、presets 的设置保存没有行为测试。
- CI 原有 `test` 和 `ui` 两个 Ubuntu job；本轮新增 `test-windows`，跑 fmt/check/clippy/test，覆盖 Windows `GetLocalTime`、文件锁、路径分隔符和原子替换分支。首次 CI 运行结果仍需观察；`ui` job 已有 Ubuntu 的 headless Chrome 冒烟。

**影响范围**：索引/搜索、向量、摘要、群聊回填、删除/重命名异常、前端状态机、Windows 构建。

**后果**：这类问题通常不会在 happy path 冒烟里暴露，但一旦数据量或平台变化就会出现在用户侧；当前 263 个测试给了不错的底线，但不能覆盖上述高风险路径。

**建议**：优先补四组测试：① `index.rs` 的同步/短查询/坏文件；② 群聊重名回填和 actor 读取失败；③ 删除/重命名时记忆清理失败；④ 真实上游“连接后不返回 body”的超时。SSE 尾部缓冲已有 `tests/sse.test.mjs`。前端可以继续用 Node 内置 `node:test` 对纯函数和 controller 做无浏览器测试，成本低。CI 增加 `windows-latest` 的 `cargo test`（至少 `troupe-store`、`troupe-core`、`troupe-api` 的单元测试），并考虑 `cargo llvm-cov` 只做趋势、不设硬门槛。

---

## 4. 需要重构的模块/函数（按收益排序）

| 优先级 | 模块/函数 | 现状与原因 | 建议拆分/改造 |
|---|---|---|---|
| 1 | `crates/troupe-store/src/lib.rs` | 约 3,034 行、167 个函数集中在一个 `impl Store`；聊天、群聊、角色、PNG、世界书、预设、记忆、备份、媒体、向量清理、搜索全在一起。单聊和群聊存在大量平行方法（`load_chat*` / `load_group_chat*`、`save_chat*` / `save_group_chat*`、`update_chat*` / `update_group_chat*`、`list_chats` / `list_group_chats`、`rename_chat` / `rename_group_chat`、`delete_chat` / `delete_group_chat`）。 | 抽出 `ChatScope`/路径解析和通用 JSONL 读写，把 Store 拆成 `characters`、`chats`、`groups`、`worlds`、`presets`、`memory`、`backup`、`search`、`media` 模块；单聊/群聊只保留一层薄包装。 |
| 2 | `crates/troupe-api/src/memory.rs` / `groups.rs` / `messages.rs` / `generate.rs` / `director.rs` | 合计约 5,600 行生产代码；群聊回合解析、记忆维护、导演状态、提示词组织、HTTP 参数校验混在一起。很多逻辑只能通过 `ApiState` 和 handler 测试，难以独立复用。 | 把群聊回合、记忆维护、导演状态机提升为应用服务或独立 crate；HTTP 层只做反序列化、参数校验、状态码和 SSE 序列化。 |
| 3 | `crates/troupe-domain/src/lib.rs` | 约 2,709 行集中了角色卡、聊天、世界书、预设、记忆、群组全部领域类型和大量 `from_value` 解析。 | 按聚合拆成 `character.rs`、`chat.rs`、`world.rs`、`preset.rs`、`memory.rs`、`group.rs`，`lib.rs` 只做重导出；解析逻辑跟随类型放。 |
| 4 | `crates/troupe-prompt/src/lib.rs` | 约 2,533 行；`PromptSettings` 同时承载上下文预算、tokenizer、宏、世界书、instruct、变量、群成员、depth prompt、custom prompts，`compile_impl` 约 160 行串起宏展开、世界书扫描、历史填充、预算和最终组装。 | 拆出 `MacroExpander`、`WorldInfoScanner`、`HistoryFiller`、`TokenBudget`；`PromptSettings` 按“模型参数 / 世界书 / 模板 / 群聊”分组，先做内部拆分再考虑公开字段兼容。 |
| 5 | `crates/troupe-llm/src/lib.rs` | 约 1,240 行同时包含 OpenAI Chat、Text Completion、Anthropic、Gemini 四套请求/响应、SSE 解析、重试和厂商目录。 | 按协议拆模块，共用 `SseBlock`、`merge_usage` 和 `RetryingModel`；新增厂商不再改一个巨型文件。 |
| 6 | `web/assets/backstage/groups.js` | 730 行、约 20 个 `data-action` 分支，同时负责列表加载、草稿编辑、群保存、会话 CRUD、记忆摘要/抽取、向量索引、生成与自动连发。 | 按“成员 / 会话 / 记忆 / 生成”拆 controller；纯渲染已经在 `groups-view.js`，继续把网络副作用和状态迁移从视图事件中分离。 |
| 7 | `web/assets/app/creator.js`、`presets.js` | 分别为 593、567 行，草稿采用/回滚、设置保存、SSE 流程混在一个模块。 | 抽出表单状态 reducer 和 API client；与 `groups.js` 共享错误提示/SSE 解析。 |
| 8 | `crates/troupe-api/src/lib.rs` | 生产代码约 1,080 行，但内联测试使文件接近 3,800 行；大量 API 集成测试和路由定义在同一文件。 | 测试移到 `crates/troupe-api/tests/` 或按领域拆 `#[cfg(test)] mod`，生产路由文件只保留装配。 |

重构建议分批做，不要一次性大迁移：先做 Store 的路径/单聊群聊抽象和 API 的服务层提取，再做 prompt/domain 拆分，最后拆前端 controller。每批都以现有 263 个测试为回归基线，并为被拆函数补模块测试。

---

## 5. 性能热点汇总

| 热点 | 当前行为 | 复杂度/触发条件 | 建议 |
|---|---|---|---|
| 群聊回合角色/actor 加载 | `resolve_group_turn` 每成员加载 card + actor，再单独加载 speaker；`build_context_with_card` 又加载群成员 | N 人群约 2N+1 次 card 读取；ensemble 每个演员重复，最坏 O(N²) | roster 一次加载，`Arc` 传入；actor 一起缓存 |
| 预设/世界书重复解析 | `effective_settings` 内部调用 `effective_preset`，调用方又调一次；`world_info_for_card` 每次读文件 | 每个上下文构建至少多一次 preset 读取；群聊每个演员重复 | `effective_settings_with_preset`；world book mtime 缓存 |
| 头部更新 | `update_chat_header` 委托 `update_chat`，每轮推进 timed world info 时重写整份 JSONL | O(聊天长度) 每轮，长会话明显 | 独立 header sidecar 或只改第一行；无变化不写 |
| 搜索同步 | `ChatIndex::sync` 每次搜索前 `current_entries` 全量遍历 | O(角色 + 群 + 会话 + 文件 stat) 每次查询 | 写入时增量更新；持久化 mtime 元数据 |
| 短中文查询 | `<3` 字符走 `LIKE '%q%'` | 前导通配符全表扫描，中文两字词常见 | bigram/前缀索引或可配置最小长度 |
| 搜索/最近 N+1 | 命中后逐条 `snippet_at` / `last_message` | 最多 50/100 次额外查询 | JOIN、窗口函数或批量查询 |
| 文件扫描回退 | `collect_chat_hits` 读取全部聊天；`limit` 未生效 | O(全部聊天 + 全部消息)，内存持有全部命中 | 有标签 break/top-k 堆，真正截断 |
| Token 计数重复 | `fill_history` 每条计一次，`fixed` 再计固定区块，最后 `total_tokens` 再全量计一次 | 精确 tokenizer 下 3 倍左右 BPE 编码 | 构建时缓存 token 数，最终只累加 |
| 向量检索 | `search_index` 克隆所有正分命中，`cosine` 每条重算 query 范数 | O(entries × dim) + 全量克隆 | top-k 堆、预计算范数、只克隆最终结果 |
| 文本切分 | `chunk_text` 每个字符 `chars().count()` | 长段落 O(n²) | 维护计数器/`char_indices` |
| 备份 | 复制可重建的 `index.sqlite3` 和 WAL，`list_backups` 递归统计 | 备份体积被索引主导；列表 O(备份文件数) | 排除索引，恢复后 rebuild；缓存 manifest |

当前数据量（26 个角色、55 个群会话、索引 7.63 MB）下，这些热点多数不会造成明显卡顿；上表是初稿的增长曲线和长会话场景判断，不是实测延迟。表中群聊 roster、header-only 更新、搜索同步、两字中文查询、搜索/最近 N+1、文件扫描 top-k 已在第 0.1/0.2/0.3 节修复或显著改善；单字/英文短查询和回退路径仍需按数据规模继续观察。

---

## 6. 死代码、未使用项与依赖

### 6.1 编译器层面

`cargo clippy --workspace --all-targets -- -D warnings` 已通过，说明没有编译器可见的未使用局部变量、未使用私有函数或明显死代码。剩余问题主要是公共 API 和无效分支。

### 6.2 公共 API / 死分支候选

| 项目 | 证据 | 判断/建议 |
|---|---|---|
| `VectorStore::upsert` | 生产代码没有调用，只有 `troupe-services` 测试 `1004` 使用 | 如果它是 SDK 公共契约，补文档和测试；否则收敛为测试辅助或 `pub(crate)` |
| `VectorStore::append_shared` | 生产走 `save_shared`；该方法只在 services 测试和 `examples/vec-bench.rs` 使用 | 同上；benchmark 用 `#[cfg(test)]`/示例专用入口，避免公共面膨胀 |
| `VectorStore::load` | 只在 `vec-bench` 示例使用 | 确认是否是外部 API；否则移除或标注示例用途 |
| `Store::update_chat_header` | 有生产调用（`generate.rs:693`），但文档说“不重写消息”，实际全量重写 | 不是死代码，是误导性 API；改名或实现真正的 header-only 更新 |
| `Store::append_message` | 被 `troupe-core` 的 `commit_user` / `commit_assistant` 使用，生产 HTTP 生成主路径已改用 `append_chat_line` | 保留但标注 O(n) 成本；长期统一追加入口 |
| `collect_chat_hits` 的 `continue` | `store/lib.rs:1009` 在内层循环中 `continue`，没有提前退出 | 死分支/无效优化，改成有标签 break 或 top-k |
| `troupe-ext` 的 `expect("扩展清单锁")` | `ext/src/lib.rs:92`、`108` | 不是死代码，但锁中毒会 panic；改为 poison 恢复 |

### 6.3 依赖

没有发现明显未使用的直接依赖：`troupe-store` 的 `tracing`、`fs2`、`flate2`、`base64`、`rusqlite` 都有实际调用；`troupe-sdk` 的 `async-trait`/`axum`/`tokio`/`thiserror` 有 re-export 或使用。`cargo tree -d` 主要是 `base64 0.22`（经 `tiktoken-rs`）与 `base64 0.23`，以及 proc-macro 链的 `syn 2`/`syn 3`，属于传递依赖，不是业务代码重复。

---

## 7. 版本与兼容性评估

### 7.1 当前版本

| 项目 | 当前 | 截至 2026-12-02 的最新稳定版 | 判断 |
|---|---|---|---|
| Rust toolchain | 1.100.1 | 1.100.1 | 匹配；edition 2024、resolver 3 正常 |
| axum | 0.8.9 | 0.8.9 | 已最新，无需升级 |
| tokio | 1.54.1 | 1.54.1 | 已最新 |
| reqwest | 0.13.5 | 0.13.5 | 已最新 |
| rusqlite | 0.37.0 | 0.43.0 | 落后 6 个 minor，优先评估 |
| tower-http | 0.6.11 | 0.7.1 | 落后一个 minor，需查 API/feature |
| fs2 | 0.4.3 | 0.4.3（但 2018 年后基本无维护） | 维护性风险，考虑 `fs4` |
| tiktoken-rs | 0.12.1 | 0.12.1 | 已最新 |
| base64 / thiserror / flate2 / uuid / tracing-subscriber / serde / regex | 0.23.1 / 2.0.21 / 1.1.11 / 1.29.3 / 0.3.23 / 1.0.229 / 1.13.2 | 均为最新 | 无需动作 |

### 7.2 升级风险与建议

**`rusqlite 0.37 -> 0.43`（中高风险，优先级最高）**

- 跨 6 个 minor，`Connection`、`params!`、FTS5 行为和 bundled SQLite 版本都可能变化。当前索引代码集中在 `troupe-store/src/index.rs`，升级范围可控。
- 必须回归：FTS5 trigram 搜索、短查询 `LIKE` 回退、索引重建、索引同步删除、备份/恢复后的 `reopen + rebuild`、Windows 文件锁下的并发写。
- 建议单独开 PR，不夹带功能改动；先跑 `cargo test -p troupe-store` 和 API 搜索集成测试，再用现有数据做一次索引重建和搜索结果对比。
- 收益是 SQLite/FTS5 的修复和安全补丁，以及减少后续继续落后的成本。

**`tower-http 0.6.11 -> 0.7.1`（中风险）**

- 当前只用到 `cors`、`trace`、`fs` 三类 layer，但要确认 `ServeDir`、`CorsLayer`、`TraceLayer` 在 0.7 的 API/feature 组合，以及 axum 0.8 的 `tower`/`http` 版本矩阵。
- 建议先做一个只改依赖版本的分支，编译 + 浏览器冒烟 + CORS 预检/静态资源缓存测试通过后再合并。不要把 tower-http 升级和路由重构放在同一个提交。

**`fs2 -> fs4`（中风险，维护性优先）**

- `fs2 0.4.3` 发布于 2018 年，长期未维护；`fs4 1.1.0` 或 `fd-lock 4.0.4` 更活跃。
- 文件锁是本项目的关键正确性机制（聊天写入、备份/恢复），不能只看编译通过。替换后要测 Windows `LockFileEx` 行为、锁释放、进程崩溃后的锁恢复、并发追加。
- 建议先封装一个 `FileLock` trait，隔离 `fs2`，再替换实现；这样未来换库不影响 Store。

**Rust MSRV / 工具链**

- 所有 crate `rust-version = "1.100.1"`，README 写 Rust 1.100.1+，CI 固定 1.100.1；当前工具链匹配。
- 仓库已有 `rust-toolchain.toml` 固定 `1.100.1`，开发者用 1.100.0 或更早版本会在 Cargo 解析阶段失败；CI 与本地不再漂移。
- 当前决定只支持 Rust 1.100.1+，不再保留 1.100.0 的构建预期；`edition 2024` / `resolver 3` 保持最新 edition 设定，不需要额外迁移。

**工程化建议**

- 加 `cargo audit`（或 `cargo deny`）到 CI 的定时任务，至少覆盖 RustSec 公告；当前没有发现明显安全公告级问题，但 `rusqlite`/`fs2` 这类长期依赖需要持续看。
- 根 `Cargo.toml` 没有 workspace lints；可以加 `[workspace.lints.clippy]` 统一 `dbg_macro`、`todo`、`unwrap_used`（先 allow 现有 31 处，再逐步收紧）。注意项目刻意不使用 workspace dependencies，不要为了 lint 破坏“crate 可单独复制”的约束。
- CI 已加 `test-windows` job（fmt/check/clippy/test）；首次运行结果待确认，仍建议补 `troupe-store`/`troupe-core`/`troupe-api` 的 Windows 故障注入测试，覆盖 `GetLocalTime`、文件锁、路径和原子替换。

---

## 8. 建议的修复顺序

**第一批（正确性/可用性，建议先做）**

1. H-1 token 预算：统一核算，补 `total_tokens <= budget_tokens` 测试。
2. H-3 群聊重名回填：重复名字保持空值，补测试。
3. H-4 删除/重命名部分成功：辅助清理不再把已完成的主动作变成 500，补孤儿记忆测试。
4. H-5 读取/损坏隔离：读锁或 revision 重试；索引跳过坏聊天；补并发/坏文件测试。
5. H-2 超时/后台并发：先覆盖 director、creator、memory summary、media，再加 Semaphore/去重。

**第二批（性能与可观测性）**

6. M-1 roster/preset/world book 缓存，先做群聊路径。
7. M-2 索引增量同步、短查询索引、snippet/last message 批量化（已完成，见第 0.3 节）。
8. M-3 header-only 更新，停止每轮全量重写。
9. M-4 把预览/媒体同步 IO 放进 `blocking`。
10. M-5/M-6 错误分类、日志、扩展配置原子写/fail-closed。

**第三批（结构与工具链，单独排期）**

11. 按第 4 节拆 Store/API/domain/prompt/LLM；每拆一层先补模块测试。
12. 前端拆 controller、共享 SSE parser、补 Node 单测。
13. `rusqlite` 单独升级 PR；`tower-http`、`fs2` 分别评估；确认新增的 Windows CI 首次运行稳定。

---

## 9. 已确认做得好的地方

- 第二轮与第三批修复后 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 全部通过；263 passed、1 ignored。
- `atomic_write` 使用唯一临时文件 + rename + `sync_all`，避免半截文件；`append_chat_line` 已经做到追加成本与历史长度无关，并处理了缺少尾换行的情况。
- `save_global_variables` 会先读取比较，内容相同不重写，不是“每轮无条件写盘”。
- 主生成链路有 connect/idle/total 三层超时，ensemble 有单演员 45 秒超时；问题主要在辅助路径，而不是主生成。
- `tiktoken-rs` 的 tokenizer singleton 已缓存；`Cargo.lock` 被跟踪，依赖可复现。
- 注释整体质量较高，很多地方解释了“为什么”而不是“做了什么”；这对后续重构是资产，不是负担。
- 没有发现业务代码层面的重复大依赖；`cargo tree -d` 的重复主要是传递依赖。

---

## 10. 审查边界声明

本报告基于 `96f20d1` 的静态代码、当前测试结果和公开依赖版本，不包含：

- 逐行审查所有 33,500 行 Rust 和 6,800 行前端代码；
- 运行时 profiling、内存分配、SQLite 查询计划和真实上游延迟测量；
- `rusqlite`/`tower-http`/`fs2` 的实际升级验证；
- Windows CI、fuzz、覆盖率或前端自动化行为测试。

因此，H/M 级问题是“有代码路径和证据的风险”，性能数字是“复杂度判断”而非实测。需要落地时，建议按第 8 节分批做，每批都以现有测试和新增回归测试为门禁。
