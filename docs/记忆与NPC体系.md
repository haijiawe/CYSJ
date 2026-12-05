- 后台世界书页：世界记忆列表，新增/删除；只有绑定世界书的群聊才会显示世界记忆区。
- 群成员行：身份（角色/NPC/Bot/玩家）、权重、冷却、自动发言、静音、自动抽取；保存群时并发写 actor sidecar。
- 工作台右侧角色面板：Actor 的世界 ID、自动抽取记忆、自动更新场景/认知、允许群聊自动选中；角色库页可导出/导入角色卡。

## 10. 已验证与边界

已验证：

- `cargo test --workspace --no-fail-fast` 全绿，含记忆 CRUD/作用域隔离、actor sidecar、群聊私密消息隔离、`continue_group`、群共享抽取去重、群摘要不泄漏悄悄话、记忆生命周期、备份恢复、Persona、聊天搜索/隐藏、群聊 JSONL 导入导出和群聊轮转不自答等测试。
- 真实浏览器中验证了单聊记忆新增/编辑/注入、群聊共享/私有计数、后台记忆页的全部历史会话与群成员私有作用域、`?read=1` 只强制本次打开且不写 `localStorage`、悄悄话标签、四控件输入区、自动发言开关、世界记忆、群上下文预览、Persona 新增/绑定/恢复、聊天正文搜索、最近会话/隐藏、Markdown 渲染、备份创建/列表/删除和单聊 JSONL 导出。
- 通过真实 HTTP 服务验证了 `POST /api/backups`、`POST /api/backups/{id}/restore`（自动生成 `restore-safety` 后恢复成功，旧备份仍保留）以及 `GET /api/chats/{character}/{chat}/export` 的实际下载。
- 通过本机 OpenAI 兼容网关（`auto/deepseek-v4.1-flash`）实跑：单聊生成后抽取出 6 条事实并进入 `/context` 注入；群共享抽取不含“地下室藏狼”的悄悄话，Lyra 私有抽取包含该秘密，Rowan 私有抽取不包含；群共享摘要不泄漏秘密，Lyra 私有摘要包含秘密；悄悄话生成后自动连发仍保持 private；连续两次抽取不会新增近似记录。

当前边界：

- 真实模型验证走的是本机 OpenAI 兼容网关；Claude/Gemini/Text Completion 三个协议仍只有协议形状 mock，没有用真实厂商 key 跑过。
- 群聊已有 `POST /api/groups/{id}/chats/{chat}/context` 预览，返回本轮发言者、悄悄话对象、token、激活世界书和注入记忆；它不写消息、不调用模型。
- `auto_extract=true` 时生成后会后台触发抽取；`auto_scene=true` 时生成后会后台推断场景/角色认知并写回聊天 header。两者默认都关闭，避免静默扣费。失败只写 `tracing::warn`，可在日志排查；自动状态更新落盘前会抢生成租约，抢不到就跳过，避免覆盖下一轮消息。
- 暗场导演在群聊和单聊都可用：单聊只在新用户回合前跑一次，把 `add_event` / `add_scene` / `reveal_clue` 等舞台变化合并成 `[当前舞台]` 注，注入角色系统提示词；单聊没有群 cast，提示词和动作层都会禁用 `add_character`，不会凭空创建无法发言的角色卡。导演状态同样写在 `dimworld_director`，单聊 header 变化时会整份落盘。
- `data/memory/index/` 仍只是预留目录：记忆召回以关键词 + 重要性 + 新鲜度 + 置信度为主，没有把每条记忆预先 embedding 存盘；聊天消息的向量索引是另一条能力，命中会转成 chat scope 的临时记忆。`ChatSettings.auto_vector_index` 打开且嵌入服务可用时，单聊每轮生成后会重建本会话的聊天向量索引；群聊同样会重建 `group-<群 id>` 命名空间的索引，命中作为临时 `group` 记忆进入本轮 bundle；共享索引只收公开消息，悄悄话不会进入，避免成员间串私密内容。群聊也可手动调用 `/vectors/index` 与 `/vectors/search`。
- Actor 身份在角色库页只做了简化编辑（世界 ID、自动抽取、群聊自动选中）；群成员行可改 `kind`，`display_name` 由角色名同步，`faction` 暂未做独立编辑 UI。
- 近似去重用字符 bigram Jaccard，不做语义向量合并；同义改写但词面差异很大的两条事实仍可能并存。
