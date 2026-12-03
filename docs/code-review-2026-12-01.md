# Troupe 代码审查报告（2026-12-01）

## 结论

这轮是只读审查，没有改源码。结论不是“代码风格还能再整理”，而是：**当前代码里有一批能从路径直接触发、会泄露隐藏内容、丢失数据或让记忆/索引错位的问题。**

按严重度先看这 7 条：

1. 隐藏消息只在历史渲染里被过滤，摘要、记忆抽取、搜索、向量和幕间小结仍会读。
2. 创建分支只截断消息，header 里的摘要、自动摘要计数、世界书计时和变量原样复制，早期分支会继承“未来剧情”。
3. 向量索引是只追加的日志，编辑、隐藏、改私密、删除消息和删除群聊都不会让它失效，旧内容仍可能被召回。
4. 自动摘要把“总消息数”写成“已覆盖数”，预算不足时未摘要的旧消息会被永久跳过。
5. 备份会跳过任意层级名为 `locks` 的目录，角色/群/会话叫 `locks` 时备份静默漏数据。
6. PNG 角色导入绕过同名冲突检查，会覆盖旧 PNG，或与同名 JSON 形成重复/影子角色。
7. 世界书合并只保留原 uid，而现有 8 本世界书的 uid 都从 0 开始，多书同时加载会串条。

另外还有群记忆策略被向量/摘要绕过、多演员 pass 不记账、后台群聊漏 token、批量编辑无效仍刷新 ETag 等问题。下面按级别列。

---

## 审查范围与边界

- Rust：`troupe-store`、`troupe-domain`、`troupe-core`、`troupe-api`（14 个模块）、`troupe-prompt`、`troupe-llm`、`troupe-services`、`troupe-cli`、`troupe-sdk`、`troupe-contract`、`troupe-ext`。
- 前端：`web/assets` 下 38 个 JS 模块、`index.html`、`backstage.html` 及关键 CSS；重点核对发送、搜索、幕间、后台群聊、角色导入、设置。
- 工具与门禁：`tools/*.mjs`、`tools/*.ps1`、`.github/workflows/ci.yml`、`docs/openapi.yaml`。
- 方法：模块面全覆盖；记忆、向量、摘要、分支、备份、导入、群聊选人、token 记账、世界书合并这些关键链路逐行核对。静态路径结论；需要特定数据状态的会在条目里注明。
- 本轮没有修改源码，也没有新增测试；上一轮同一份 Rust 代码的门禁结果是 `fmt/check/clippy` 通过，`cargo test` 为 253 passed、1 ignored。这里不把静态缺陷说成已经复现的线上故障。

---

## P0：数据、隐私、内容一致性

### 1. 隐藏消息只在历史里被过滤，摘要/搜索/向量/幕间仍会读

历史过滤本身是对的：

- 单聊 `fill_history`：`crates/troupe-core/src/lib.rs:2195`，`if msg.is_hidden() { continue; }`。
- 群聊 `build_group_context`：`crates/troupe-core/src/lib.rs:1293-1297`，`!message.is_hidden()`、`is_visible_to`、`present` 一起过滤。

但同一份 `is_hidden` 语义没有贯穿到其它读取路径：

- 单聊摘要 `summarize_memory`：`crates/troupe-core/src/lib.rs:784-788` 只过滤 `!is_system` 和非空文本，没有 `is_hidden()`。
- 群聊摘要 `summarize_group_memory`：`crates/troupe-core/src/lib.rs:899-906` 只按 `is_visible_to` 和系统/空文本过滤，隐藏消息仍会进入共享摘要。
- 记忆抽取 `memory_transcript`：`crates/troupe-api/src/memory.rs:242-243` 只过滤 system 和空文本，隐藏消息会进入事实抽取。
- 搜索索引 `upsert_chat`：`crates/troupe-store/src/index.rs:427` 只跳过空文本；`snippet_at` 在 `459-474` 返回正文片段；文件扫描回退 `collect_matches` 在 `crates/troupe-store/src/lib.rs:2716-2741` 也没有过滤隐藏。
- 向量索引 `index_chat_file_vectors`：`crates/troupe-api/src/vectors.rs:115-120` 只跳过空文本和 system；群聊只按 `visible_to` 是否出现过滤悄悄话，不检查 `is_hidden()`。
- 单聊相对时间查询 `story_time::transcript_for_query`：`crates/troupe-core/src/story_time.rs:276-300` 只按故事日筛选；`build_context_with_card` 在 `crates/troupe-core/src/lib.rs:1473` 把完整 `chat.messages` 传进去。
- 前端幕间 `renderSummary`：`web/assets/app/intermission.js:91-92` 取 `lastAssistant` 时没有排除隐藏消息，`unresolved` 直接显示 `messageText(lastAssistant)`。

后果：

- 用户把消息设为隐藏后，主聊天区确实不显示，但摘要、记忆抽取和向量仍会读取；摘要/记忆之后又作为提示词注入，等于把隐藏内容“复活”到后续生成里。
- 群聊隐藏消息会进入共享摘要和共享向量，可能被所有演员看到，是最直接的隐私破坏。
- 搜索片段会在 UI 里显示隐藏正文；幕间“本场小结”也会直接露出隐藏内容。
- 相对时间查询会把隐藏正文作为“这段时间的原始记录”塞回单聊提示词。

修法：抽一个统一的 `message_is_prompt_visible`/`message_is_indexable` 谓词，至少覆盖 `is_hidden`、`is_visible_to`、`present` 的统一语义；摘要、抽取、FTS、向量、相对时间、幕间都走同一判断。隐藏消息可以保留在磁盘和主历史，但不进入摘要、检索索引、向量和幕间正文。搜索如果确实要显示“这里有隐藏消息”，也只返回占位，不返回正文。

### 2. 创建分支复制 header，早期分支继承未来的摘要、计数和世界书计时

`create_branch` 在 `crates/troupe-store/src/lib.rs:1258-1262` 构造分支：

```rust
let mut branch = ChatFile {
    header: chat.header.clone(),
    messages: chat.messages[..=message_index].to_vec(),
    ..Default::default()
};
```

它只截断了 `messages`，没有清理 `header` 里的会话状态。具体会带过去：

- `chat_metadata.troupe_rust_settings.memory_summary`（`ChatSettings.memory_summary`，定义在 `crates/troupe-domain/src/lib.rs:1866`）。
- `chat_metadata.troupe_auto_summary_count`（`auto_summary_count`，`crates/troupe-domain/src/lib.rs:2081`）。
- `chat_metadata.timedWorldInfo`（世界书 sticky/cooldown 状态）。
- `chat_metadata.variables`（当前全局/本地变量值）。

触发条件很普通：一个已经自动摘要过的长会话，从中间某条消息创建分支。分支只有前面几条消息，但 `memory_summary` 是整段会话的摘要，`auto_summary_count` 可能是原会话总消息数。之后：

- 分支提示词会注入分支点之后的剧情摘要，属于剧透/未来事实泄露。
- `auto_summary_count` 大于分支消息数，自动摘要会判断“已经覆盖”，分支继续写也不会补摘要；旧摘要一直留着。
- `timedWorldInfo` 可能带着未来才生效的 sticky/cooldown，变量也可能带着未来状态。

修法：非尾部创建分支时，清空或按分支前缀重算 `memory_summary`；把 `troupe_auto_summary_count` 重置为 0 或分支消息数；清空 `timedWorldInfo`/变量，或至少在分支点做快照。只有 `message_index + 1 == chat.messages.len()` 时才原样复制这些状态。补一个“从中间分支后摘要不包含未来消息”的测试。

### 3. 向量索引没有失效机制，编辑/隐藏/删除/群重建都可能召回旧内容

`index_chat_file_vectors` 的增量逻辑在 `crates/troupe-api/src/vectors.rs:80-105`：

```rust
let covered = ((max_index as usize) + 1).min(chat.messages.len());
start = covered;
index.entries.retain(|entry| message_index < covered);
```

它只用“最大 message_index + 1”和当前会话长度做游标，没有比较消息正文、可见性、隐藏状态，也没有记录前缀指纹。后果是：

- 编辑一条已索引消息：条数不变，`start=covered`，旧文本向量保留。
- 把公开消息改成 private 或隐藏：条数不变，旧向量保留，群聊仍可能召回。
- 删除中间一条：后面的消息整体前移，旧条目还按旧 index 保留，召回会返回“已删除的那条”或错位的旧文本。
- 群聊删除/重建：`Store::delete_group_chat`（`crates/troupe-store/src/lib.rs:1621-1629`）只删 `.jsonl`；`Store::delete_group`（`1412-1425`）只删群定义和 `group_chats/<id>`，不删 `vectors/group-<id>`。单聊 `delete_chat`（`1094-1108`）反而会删向量文件，群聊路径漏了这一步。
- 删光消息或删到没有可索引文本：`vectors.rs:136-146` 如果 `index.entries` 非空，只 `remember` 缓存、不 `save_shared`；如果为空则直接返回 400，旧向量文件完全不清。进程重启或缓存失效后会重新读到已删除内容。

这条和隐藏消息问题是叠加的：隐藏消息本来就在向量索引里，群聊删除/重建又可能把旧向量带回来。修法不是“再点一次全量重建”，而是让索引有内容指纹/可见性指纹：

- 每条 entry 存正文 hash、`is_hidden`、`visible_to` 摘要；前缀 hash 不变才允许增量追加。
- 编辑、删除、改私密/隐藏、重命名都触发对应会话重建。
- `delete_group_chat`/`delete_group` 删除对应向量命名空间；群名重建时不能复用旧向量。
- `rewrite=true` 但 `texts.is_empty()` 时也要落盘空索引，而不是 return 400 留旧文件。
- 自动索引优先用前缀 hash 判断，不要只看最大 index。

### 4. 单聊自动向量索引每轮全量重建，群聊反而增量

`crates/troupe-api/src/memory.rs:1674` 单聊自动索引调用：

```rust
index_chat_file_vectors(..., true, false) // incremental = false
```

而 `index_chat_file_vectors` 的注释（`vectors.rs:63-65`）明确写着自动索引每轮都跑，全量重建会把成本推成 O(n²)。群聊自动索引在 `memory.rs:1809` 反而传的是 `incremental=true`。这正好反了。

后果：

- 单聊每轮回复都重嵌入整段会话，配了付费 embedding 时成本和延迟随历史线性增长，整体是 O(n²)。
- `EmbeddingService::embed` 不分批（`crates/troupe-services/src/lib.rs:293-305`），长会话可能超过 OpenAI embeddings 的输入条数上限，自动索引直接失败，旧索引继续留着。
- 这不是“慢一点”，是把索引成本和失败率都放大。

修法：单聊自动索引改成增量，但必须和上一条配合，用前缀 hash 判断内容是否变化；embedding 请求按批切分；失败时记录诊断，不要静默。

### 5. 自动摘要把“总消息数”写成“已覆盖数”，未摘要的旧消息被永久跳过

`summarize_memory` 返回的 `covered_messages` 是实际被选中的消息数（`crates/troupe-core/src/lib.rs:879`），但单聊自动分支在 `crates/troupe-api/src/memory.rs:1601-1644` 写的是：

```rust
latest.set_auto_summary_count(total);
```

`total` 统计的是所有非 system、非空文本消息，不是 `result.covered_messages`，也不是实际覆盖到的消息边界。预算不足、消息很长或隐藏/私有消息较多时，`summarize_memory` 只选了一部分旧消息，但计数器却认为全部已覆盖。之后不会再补摘要，最早那段历史就静默缺失。

群聊更绕：

- `summarize_group_memory` 的 `total_messages` 只统计对 `""` 可见的消息（`crates/troupe-core/src/lib.rs:1013` 附近），private 被排除，hidden 仍包含。
- 自动分支在 `memory.rs:1764` 写 `set_auto_summary_count(total_messages)`。
- 下一轮触发判断却用“全部消息总数 - covered”。两套计数混用，private 多时会反复触发共享摘要，或让共享摘要长期滞后。

另外，删除/截断消息时 `auto_summary_count` 没有下调或校正；删掉早期消息后 covered 可能大于当前总数，自动摘要停摆，旧摘要仍引用已删除内容。分支问题见第 2 条。

修法：`set_auto_summary_count` 使用实际覆盖边界（从第几条开始已覆盖），不是总条数；删除/截断/分支时同步调整；群聊触发和写入统一用“共享可见消息”的计数，不要把 private 算进共享摘要阈值。

### 6. 备份跳过任意层级名为 `locks` 的目录，特定 ID 会静默漏数据

`copy_tree` 在 `crates/troupe-store/src/lib.rs:2592` 对每一层递归都执行：

```rust
if name == "locks" {
    continue;
}
```

它想跳过的是运行时锁目录 `data/locks`，但实际会跳过任意层级的 `locks`。触发方式：

- 角色 ID 为 `locks`，聊天目录是 `chats/locks/`，备份整棵跳过。
- 群 ID 为 `locks`，`group_chats/locks/` 跳过。
- 分支/会话名是 `locks`，对应 `.jsonl` 或目录也跳过。

备份会显示成功，恢复后这些聊天缺失，属于静默数据丢失。修法：只跳过根目录的 `self.root.join("locks")`，不要按目录名全局判断；补一个 `chats/locks` 的备份恢复测试。

### 7. PNG 角色导入绕过同名冲突检查，覆盖旧卡或产生重复/影子角色

`Store::import_png`（`crates/troupe-store/src/lib.rs:604-626`）根据角色名生成 `id` 后直接：

```rust
atomic_write(characters/<id>.png, bytes)
```

没有检查同名 PNG/JSON 是否存在。对比 `save_character_json`（`628-674`）在新建时会检查 `png.exists() || json.exists()` 并返回 Conflict，`import_png` 绕过了这个保护。

具体后果：

- 已有同名 PNG：直接覆盖旧角色卡，用户自定义的头像/字段丢失，没有任何确认。
- 已有同名 JSON：只写 PNG，留下 `.png` 和 `.json` 两份同 ID 角色。
- `list_characters`（`562-584`）同时扫描 `.png` 和 `.json`，同一 ID 会返回两张卡。
- `load_character`（`586-596`）优先读 PNG，所以 JSON 变成影子；如果 PNG 损坏，`load_character` 直接返回 PNG 解析错误，不会回退到仍可用的 JSON。

修法：导入走和 `save_character_json` 相同的冲突检查，或显式提供 `overwrite` 参数并在 UI 二次确认；`list_characters` 按 ID 去重；`load_character` 在 PNG 解析失败时尝试 JSON，并记录诊断。

---

## P1：功能、计费、权限

### 8. 群记忆策略只挡住静态记忆，向量命中和群摘要仍无条件注入

`recall_group_memory_sync`（`crates/troupe-api/src/memory.rs:1308-1343`）确实按 `actor.memory_policy` 控制 global/character/group_shared/group_private。但：

- `recall_group_memory_bundle` 在 `memory.rs:1268-1280` 调用 `recall_group_chat_memory` 后，把向量命中直接 `bundle.chat.push(...)`，没有看 `allow_group_shared`/`allow_group_private`。
- `build_context_with_card` 在 `crates/troupe-core/src/lib.rs:1470` 把 `settings.memory_summary` 无条件传给 `render_memory`；群共享摘要即使演员 `allow_group_shared=false` 也会进入提示词。

触发条件：用户给某个演员关闭群共享记忆。它仍然会看到群向量命中的内容，以及群摘要。若向量索引里还有已改 private/隐藏的旧消息（第 3 条），策略关闭也挡不住。

修法：把 actor policy 传进向量召回，命中按来源过滤；`memory_summary` 在 `allow_group_shared=false` 时不注入，或按来源标记为“群共享”再统一过滤。补一个“关闭群共享后提示词不出现群摘要/群向量”的测试。

### 9. 多演员 pass / 空文本调用不计 token，配额和用量明细低估

`run_actor_plan`（`crates/troupe-api/src/ensemble.rs:1054-1065`）拿到 `usage` 后：

- `decision.speak == false` 直接 `quota.settle().await; return ActorOutcome::Passed;`。
- `text.trim().is_empty()` 同样直接返回。

两处都没有 `record_generation_usage_tokens`，也没有 `quota.record_actual`。`QuotaReservation::settle`（`crates/troupe-api/src/lib.rs:219-234`）只释放预留，不把 actual 计入 used。多演员场景里 pass 是常态（“没话说就 pass”），这些上游 prompt/completion 既不进入每日配额，也不进入后台 Token 明细。

修法：无论 pass、空文本还是成功，只要拿到了上游 usage，就先 `record_generation_usage_tokens` 和 `quota.record_actual`，再 `settle`；usage 缺失时至少按 plan.prompt_tokens 估算。补一个 pass 场景的配额断言。

### 10. 后台群聊三个发送入口漏 `withToken`，配 `--token` 后全部 401

`web/assets/backstage/groups.js`：

- `sendGroup` 约 `581` 行。
- `sendGroupScene` 约 `639` 行。
- `autoContinue` 约 `724` 行。

都是裸 `fetch(url, { headers: { "content-type": "application/json" } })`，没有带 `withToken`。工作台 `web/assets/app/generate.js:137` 用了 `withToken`，后台其它 `postJSON` 也走统一封装，只有这三个群聊入口漏了。

触发条件：服务端配置 `--token` / `TROUPE_TOKEN`。工作台正常，后台群聊发送、场景生成、自动连发全部 401。修法：三处改用 `withToken`，并补一个 token-enabled 的后台群聊冒烟。

### 11. 批量编辑越界仍重写聊天文件，ETag 被无意义刷新

`batch_update_messages`（`crates/troupe-api/src/messages.rs:93-119`）先用 `find` 检查越界，越界时在闭包里 `return`，没有修改任何消息。但 `Store::update_chat`（`crates/troupe-store/src/lib.rs:785-799`）无论闭包是否修改都会 `write_chat_file`，生成新修订号。随后 API 返回 400。

后果：一次失败请求无意义地改变聊天文件版本，让其他客户端的 `If-Match` 全部过期；并发编辑时会出现莫名其妙的 412。`Store` 已有 `update_chat_result`（`803-817`）可以在闭包返回 Err 时不写文件，这里没用。

同类：`set_swipe`（`messages.rs:212-232`）对非法 `swipe_id` 也是闭包 no-op，但 `update_message`（`1191-1210`）仍写文件并返回 200。

修法：批量接口改用 `update_chat_result`，参数非法时直接返回 Err；`set_swipe` 在闭包外先校验 `swipe_id`。补一个“非法批量编辑后修订号不变”的测试。

### 12. `@` 点名使用子串匹配，`@Anna` 可能点到 `Ann`

`Group::mentioned_member`（`crates/troupe-domain/src/lib.rs:1175-1194`）用：

```rust
lower.contains(&format!("@{}", name.to_lowercase()))
```

成员同时有 `Ann` 和 `Anna` 时，`@anna` 包含 `@ann`；如果 `Ann` 在成员列表先被遍历，会先返回 `Ann`。中文名同样，`雨` 和 `小雨` 会误匹配。`Mention`/`Smart` 策略都受影响。

修法：按名字长度从长到短匹配，并要求 `@name` 后面是边界（空白、标点或结尾）；或者用正则/分词做 mention 解析。补一个前缀同名成员的测试。

### 13. 世界书 UID 跨书碰撞，多世界/角色内嵌书同时加载会串条

`Engine::world_info_for_card`（`crates/troupe-core/src/lib.rs:1674-1699`）把 `default_book.entries`、角色内嵌书、角色书、`extra_book.entries` 直接 extend 成一个 Vec，只按 `key+content` 去重，不重新编号 UID。

但后续多处按 `uid` 做 key：

- `ScanTexts.entry_texts` 是 `BTreeMap<u64, String>`，`crates/troupe-prompt/src/lib.rs:1132-1142` 直接 `entry_texts.insert(entry.uid, text)`；`text_for` 在 `1152` 按 uid 取。
- `TimedWorldInfo::record`（`crates/troupe-domain/src/lib.rs:2496-2518`）用 `entries.iter().find(|entry| entry.uid == *uid)` 取第一条。
- `ChatSettings.disabled_world_info` 是 `Vec<u64>`（`crates/troupe-domain/src/lib.rs:1898`），禁用一条会同时禁用另一本书同 uid 的条目。

我核对过 `data/worlds` 下的 8 本世界书，uid 都从 0 开始（0、1、10、11……）。默认世界 + 角色书 + 额外世界同时加载时，碰撞是常态，不是理论风险：

- 某条目的扫描文本可能用另一本书的同 uid 文本。
- sticky/cooldown 可能套到另一本书的同 uid 条目。
- 禁用一条世界书会误伤另一本。
- 上下文预览的 `activated_world_info` 用 uid 反查也只显示第一条。

修法：合并时给每条 entry 一个带书来源的复合 key（如 `source_id:uid`），或者重新编号；`disabled_world_info`/`TimedWorldInfo`/`ScanTexts` 全部改用复合 key。补一个“两本书同 uid 不互相覆盖”的测试。

---

## P2：兼容性、健壮性、可诊断性

### 14. 分支名/actor ID 清洗后为空仍会落盘

- `create_branch`（`crates/troupe-store/src/lib.rs:1246-1250`）只过滤原始空串，然后 `safe_id`；传入 `"!!!"` 会得到空串，写出 `chats/<角色>/.jsonl`，返回空分支名。
- `save_actor`（`2270-2281`）只在 `profile.id.trim().is_empty()` 时生成 ID；`id: "!!!"` 经 `safe_id` 为空后直接写 `actors/.json`；`load_actor`（2259-2268）又把传入的原始 ID 写回 profile，和磁盘 ID 不一致。

修法：`safe_id` 之后再次检查空串，直接返回 400/Conflict；`load_actor` 用磁盘 ID 回填。对照 `rename_chat`/`save_character_json` 的空 ID 校验，这里漏了。

### 15. Claude/Gemini 流式 usage 没有解析，token 明细不完整

`troupe-llm/src/lib.rs`：

- `parse_anthropic_sse`（`1033-1058`）只处理 `content_block_delta` 和 `message_stop`，没有处理 `message_start` 的 `usage.input_tokens`、`message_delta` 的 `usage.output_tokens`，也不产生 `ChatDelta::Usage`；`thinking_delta` 也被忽略。
- `parse_gemini_sse`（`1061-1089`）只读 `candidates[0].content.parts[].text`，不读 `usageMetadata`。

后果：使用 Claude/Gemini 时，后台 token 明细、每日配额结算只能退回估算或 0；记忆抽取这类 `usage=None` 的路径会直接记 0。修法：解析两家 usage，统一产出 `ChatDelta::Usage`；补 provider 级单测。

### 16. 世界书“整词匹配”只看第一次出现的子串，可能漏触发

`crates/troupe-prompt/src/lib.rs:890-908` 的 `contains_key` 在开启 `whole_words` 后只 `hay.find(&needle)` 一次。如果第一次出现在另一个单词内部（例如 `concatenate` 里的 `cat`），`before_ok` 为 false，直接返回 false，不会继续找后面独立出现的 `cat`。

修法：用 `match_indices`/循环找所有出现位置，任意一处满足边界就返回 true；补一个“第一次在词内、第二次独立”的测试。

### 17. Instruct 前缀/后缀未计入预算，`macro_enabled` 是死配置

- `fill_history`（`crates/troupe-prompt/src/lib.rs:2236-2241`）按原始消息内容计算 `history_tokens` 并卡 `plan.budget`；`compile_impl` 在 `2454-2455` 才 `apply_instruct`，给每条消息加 `prefix/suffix`，没有重新扣预算。`chat_start`、depth 消息也在预算计算后插入。
- 用户配置很长的 instruct 前缀/后缀，或 `wrap` 模式逐条包裹时，最终 prompt 可能超过 `max_context`，上游报上下文超限；`plan.stats.history_tokens` 也会偏低。
- `InstructSettings.macro_enabled` 定义在 `crates/troupe-domain/src/lib.rs:1648`，默认 true；全仓库只有定义和默认值，没有读取。`apply_instruct` 仍对前缀/后缀调用 `env.text()` 展开宏，所以导入预设把 `macro_enabled` 设为 false 也不生效。

修法：在预算里预先扣除 instruct wrapper 和 chat_start/depth 的成本，或在 apply 后重新计算并裁剪；`apply_instruct` 读取 `macro_enabled`，关闭时跳过宏展开。补长前缀/关闭宏的测试。

### 18. 坏角色/群/actor 文件静默消失，坏 PNG 会挡住可用 JSON

`list_characters`（`crates/troupe-store/src/lib.rs:578`）、`list_groups`（`1346`）、`list_actors`（`2299`）都用 `if let Ok(...)` 吞掉单个文件的读取错误。单个 JSON/PNG 损坏、权限不足、编码错误时，对应条目从列表消失，没有错误、没有日志、没有诊断接口，用户容易以为数据被删除。

`load_character`（`586-596`）优先读 PNG；如果同 ID 的 PNG 损坏，它直接返回 PNG 解析错误，不会回退到仍可用的 JSON。

修法：列表保留“损坏条目”占位并记录 warning；提供诊断/修复入口；`load_character` 在 PNG 解析失败时尝试 JSON，并在响应里说明降级来源。

### 19. 上下文预览不是只读：会写全局变量

`build_context_with_card` 在 `crates/troupe-core/src/lib.rs:1489-1493` 无论调用方是谁都会：

```rust
chat_out.set_variables(&plan.variables.chat);
self.store.save_global_variables(&plan.variables.global)?;
```

`context_preview`（`crates/troupe-api/src/memory.rs:1357-1413`）直接调用 `build_context_from_chat_memory`，没有“只预览不写”的开关。用户只是打开上下文预览，`{{setglobalvar}}` 之类的宏也会写 `data/variables.json`；而 `chat_out` 又被丢弃，本地变量反而不落盘，行为不一致。

修法：给构建加 `dry_run`/`persist_variables` 参数；预览模式要么完全不写，要么把变量写回预览副本并明确标注。这个不是崩溃，但属于用户可感知的副作用，建议在预览入口修掉。

---

## 低优先级/健壮性候选

这些不是当前最该修的，但都是真实代码路径：

- `troupe-store` 的记忆方法大量使用 `self.memory_lock.lock().expect("memory lock poisoned")`（`save_memory_record`/`save_memory_records`/`delete_memory`/`move_chat_memory`/`clone_chat_memory` 等，约 `1962`、`1990`、`2013`、`2034`、`2107`、`2151`、`2162` 行）。一旦有线程持锁 panic，后续所有记忆读写都会 panic；其它锁多数做了 `unwrap_or_else` 或错误返回。建议改成 `map_err`。
- 搜索/向量索引用 `mtime` 毫秒 + 文件长度判断变化（`troupe-store/src/index.rs:273-275`，`troupe-services/src/lib.rs:603-612`）。同一毫秒内、长度相同的改写，指纹不变，索引不重建；Windows 上普通编辑通常变长度，触发概率不高，但属于正确性隐患。建议用内容 hash。
- `sse_stream` 在 EOF 时如果 buffer 里还有非空内容，直接返回 `Protocol("流在收到完整事件前结束")`（`crates/troupe-llm/src/lib.rs:866-874`），不会先尝试解析 buffer 里已经完整的 `data:` 事件。部分上游最后一个事件不补空行时会丢最后一段正文/usage。
- `VectorStore::append_shared` 并发追加时，缓存只 `remember` 调用方自己的索引（`crates/troupe-services/src/lib.rs` 约 `735` 行），另一个 writer 刚追加的 entry 可能不在缓存里，直到下一次写入才刷新；同进程并发索引时可能短暂少召回。属于本地并发健壮性，不是主路径。
- `SearchQuery.limit` 的文档写最大 50，但 `crates/troupe-store/src/index.rs` 的搜索实现没有截断；只是文档/实现不一致，低优先级。

---

## 建议修复顺序

1. **隐藏消息统一过滤**：摘要、抽取、FTS、向量、相对时间、幕间全部走同一个谓词；这是隐私和语义正确性的根。
2. **向量索引失效**：内容/可见性指纹、编辑/删除/隐藏重建、群聊删除/重建清向量、空索引落盘；同时把单聊自动索引改成增量。
3. **分支 header 重置 + 自动摘要实际覆盖计数**：分支不能继承未来摘要/计数；摘要计数必须用实际覆盖边界。
4. **备份 `locks` + PNG 导入冲突**：两个都是数据丢失/覆盖级，修起来不复杂。
5. **群记忆策略、pass 记账、后台 token**：策略要贯穿向量/摘要；pass 要计费；后台群聊要用 `withToken`。
6. **世界书复合 key、`@` 点名边界、批量编辑不写、Instruct 预算**：功能正确性和上下文稳定性。
7. 最后补低优先级健壮性：记忆锁、索引指纹、SSE 尾事件、坏文件诊断。

---

## 验证状态

- 本轮只读审查，没有修改源码；只新增了本报告。
- 上一轮同一份 Rust 代码的门禁：`cargo fmt --all --check`、`cargo check --workspace --all-targets`、`cargo clippy --workspace --all-targets -- -D warnings` 通过；`cargo test --workspace --no-fail-fast` 为 252 个单元/集成测试 + 1 个 SDK 文档测试 = 253 passed，1 ignored。
- 本轮没有重新跑门禁，也没有为上述缺陷补复现测试；条目里的路径是静态代码证据。分支 header、PNG 导入、备份 `locks`、后台 token 这几条可以直接构造复现；向量/摘要问题需要构造编辑、隐藏、群删除或长会话数据。
- 没有恢复任何企业/多用户能力，也没有动 `data/` 里的用户数据。
