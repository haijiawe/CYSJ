# Agent 前后端完善方案

> 范围：Windows 本机单用户版本。本文定义本轮要补齐的 Agent 工作台闭环，
> 以及明确不在本轮扩张的部分，避免把“通用 Agent”误做成一个没有边界的远程执行器。

## 1. 目标

让 `/api/agent/*` 从“能用 curl 调用的运行层”变成“能在浏览器里完成一次完整任务”的产品入口：

1. 用户能在页面里描述目标、选择协议、预算和本次放行的能力。
2. 页面能实时看到运行步骤、工具调用、观察结果和错误。
3. 写工具在执行前弹出审批；用户可以逐次批准或拒绝，而不是靠 `allow_write` 一揽子授权。
4. 运行结束后能查看历史轨迹，能取消正在跑的任务，能对 `running` 轨迹发起恢复。
5. 工具目录可查询，用户知道这次运行到底有哪些工具、哪些需要额外能力。

非目标（本轮不做）：

- 不新增任意 MCP 命令、URL 或环境变量；MCP 工具仍由宿主进程显式注入。
- `AgentTeam` 只以“并行只读会诊”的形式暴露：成员各自调用只读工具，最后由主编模型综合；不做成员间协商、共享黑板或递归委派。单 Agent 的审批与可观测闭环仍是主路径。
- 通用工具只在显式能力开关下注册可用：联网、工作区文件、命令执行都要运行层放行；写文件和执行命令还要逐次审批。文件工具固定限制在配置的 Agent 工作区（默认 `<data-dir>/agent-workspace`，可用 `--agent-workspace` 指向项目），不接受任意绝对路径。
- 不处理 Linux/macOS 沙箱；Windows AppContainer 之外的平台仍按能力闸门拒绝。

## 2. 现状与缺口

| 层 | 现状 | 缺口 |
| --- | --- | --- |
| 运行层 | 步骤循环、工具注册、取消、checkpoint、恢复、`ApprovalGate` trait 已存在 | API 没有实现并注入 gate |
| HTTP | `run` / `run_stream` / `runs` / `runs/{id}` / `cancel` / `resume` 已有 | 没有审批提交端点，没有工具目录端点 |
| SSE | `started` / `step` / `finished` 已推送 | 审批请求无法到达浏览器 |
| 前端 | 只有角色聊天与后台 | 没有 Agent 入口、运行表单、时间线、审批、历史 |
| 安全 | 沙箱能力闸门 + 写权限闸门 | `allow_write` 是整轮开关，缺少逐次确认 |

## 3. 后端合同

### 3.1 工具目录

`GET /api/agent/tools`

返回本次进程实际可用的工具（内置工具 + 宿主注入的 MCP 工具）：

```json
{
  "count": 38,
  "workspace": "E:\\GitHub\\CYSJ-hybrid-20261203",
  "draft_workspace": "E:\\GitHub\\CYSJ-recovery-20261203\\data-recovered-ui\\agent-workspace",
  "tools": [
    {
      "name": "web.search",
      "description": "联网搜索公开网页",
      "permission": "read",
      "capabilities": ["network"],
      "source": "builtin"
    }
  ]
}
```

- 内置目录随实现增长；2026-12-06 在未配置媒体端口时为 38 个
  （`chat.search`、`memory.search`、`memory.write`、`dice.roll`、`observation.read`、
  `worldbook.read`、`character.read`、`scene.read`、`scene.update`、`summary.create`、
  `web.search`、`web.fetch`、`file.list`、`file.read`、`file.write`、`file.edit`、
  `file.glob`、`file.grep`、`file.delete`、`file.move`、`file.patch`、`file.rollback`、
  `code.search`、`code.index`、`code.diagnostics`、`test.run`、`git.status`、
  `git.diff`、`git.log`、`shell.run`、`worldbook.patch`、`character.patch`、`story.check`、`rag.search`、`memory.consolidate`、`chapter.read`、`chapter.patch`、`outline.patch`）。
  `image.generate` / `tts.speak` 只在服务端配置了对应端口时注册。

- `workspace` 是本次进程给 `file.*` / `shell.run` 用的根目录；`draft_workspace` 是考证笔记和草稿箱固定使用的数据目录，两者相互独立。前端在「可用工具」下方直接显示这两个路径。

- `permission` 为 `read` / `write`；`write` 工具在开启审批时逐次请求确认。
- `capabilities` 为 `network` / `process` / `filesystem`；运行请求里的同名开关必须放行，否则运行层直接拒绝。
- `source` 仅用于界面区分 `builtin` 与 `host`，不参与权限判断。
- 不返回 `input_schema` 的完整内容也可用；如果返回，必须是工具真实 schema，不能在前端伪造。

#### 通用工具边界

| 工具 | 能力 | 行为 |
| --- | --- | --- |
| `web.search` | `network` | 中文查询走搜狗移动结果页，其他查询走 Bing RSS；返回去重后的标题、链接、摘要，最多 10 条。搜索入口不可用或要求人机验证时明确报错，不伪造结果。 |
| `web.fetch` | `network` | 读取公开 http/https 文本页面；拒绝 localhost、内网 IP、非 http(s) 协议和私有地址重定向；最多返回 10 万字符。 |
| `file.list` / `file.read` | `filesystem` | 只读列出或读取工作区内的相对路径；拒绝 `..`、绝对路径和符号链接逃逸；不读取二进制或超过 1MB 的单文件。 |
| `file.glob` | `filesystem` | 按 `*`、`?`、`**` 递归找文件；默认不区分大小写，返回相对路径，跳过 `.git`、`target`、`node_modules` 等重型目录，最多扫描 5 万个文件。 |
| `file.grep` | `filesystem` | 递归搜索文本行，返回路径、行号和命中行；默认字面量、不区分大小写，`regex=true` 才按正则解释；同样跳过重型目录，最多扫描 5 万个文件。 |
| `file.write` | `filesystem` + `write` | 写工作区文件；自动建父目录；需要 `allow_write`，流式运行逐次审批。 |
| `file.edit` | `filesystem` + `write` | 精确字符串替换；默认要求只匹配一处，`replace_all=true` 才全部替换；拒绝二进制、非 UTF-8 和超过 1MB 的文件。 |
| `file.delete` | `filesystem` + `write` | 只删除普通文件或空目录；不跟随符号链接，不递归删除非空目录；需要审批。 |
| `file.move` | `filesystem` + `write` | 在工作区内移动或重命名；目标必须不存在，不覆盖现有文件；需要审批。 |
| `file.patch` | `filesystem` + `write` | 应用标准 unified diff，支持多文件修改、创建和删除；先校验所有 hunk 再统一写入，写入前自动创建 checkpoint，任一写入失败自动回滚；需要审批。 |
| `file.rollback` | `filesystem` + `write` | 按 `file.patch` 返回的 checkpoint id 恢复文件；只接受当前工作区的 checkpoint，可重复回滚；需要审批。 |
| `code.search` | `filesystem` | 文本符号索引：`symbols` 列出函数/结构体/类等定义，`definition` 按名找定义，`references` 找标识符引用；不执行代码。 |
| `code.index` | `filesystem` | 语法级代码索引：`map` 输出仓库地图（文件、语言、行数、定义、导入），`outline` 输出单文件结构化大纲；Rust 用 `syn` AST，TS/JS、Python、Go 用轻量语法扫描；只读、不执行代码。 |
| `code.diagnostics` | `process` + `filesystem` + `write` | 运行诊断命令（默认 `cargo check --message-format=json --quiet`），解析文件、行列、错误码和消息；需要进程能力与审批，用于修改后复验。 |
| `test.run` | `process` + `filesystem` + `write` | 运行项目测试（默认 `cargo test --quiet`），解析 passed/failed/ignored、失败测试名、panic 消息、文件与行号；Windows 上当前 shell 没有 `link.exe` 时会自动注入已安装 Visual Studio 的 MSVC 与 Windows SDK 环境；需要进程能力与审批。 |
| `git.status` | `process` + `filesystem` | 执行 `git status --short --branch`，解析分支、暂存/未暂存/未跟踪条目和 clean；只读，不修改分支。 |
| `git.diff` | `process` + `filesystem` | 执行 `git diff --no-ext-diff --unified=3`，支持暂存区和单个工作区相对路径，最多返回 20KB；只读。 |
| `git.log` | `process` + `filesystem` | 执行 `git log --oneline --decorate -n N`，默认 10 条、最多 50 条；只读。 |
| `shell.run` | `process` + `filesystem` + `write` | 在 Agent 工作区执行命令；命令文本统一经过 `validate_command`：拒绝盘符/UNC/POSIX 绝对路径、`..` 跳出、变量展开、命令替换、解释器壳、内联代码和危险系统命令；需要 `allow_write`，流式运行逐次审批；默认 20 秒超时，stdout/stderr 各截断 20KB。**这是命令文本边界 + 用户审批门控，不是操作系统级文件/网络沙箱**：子进程仍能通过程序自身参数、配置文件或网络访问工作区外资源，需要强隔离时应放到独立系统账户/容器/虚拟机运行；超时和 `job.stop` 会回收整棵子进程树。 |

文件工具不支持任意磁盘路径，也不读取二进制；`web.fetch` 不做浏览器渲染，只返回服务端可见的文本/HTML/JSON/XML。

#### 创作域工具与工具画像

2026-12-06 新增 8 个创作域工具，全部注册进同一 `ToolRegistry`，原有工具不删减；未配置媒体服务时目录总数由 30 增至 38。随后又补 4 个模型/本地媒体工具，未配置本地技能时总数为 39，配置全部本地技能时总数为 44。

| 工具 | 权限 | 关键行为 |
| --- | --- | --- |
| `worldbook.patch` | `filesystem` + `write` | 按 `upsert` / `delete` 修改真实世界书，支持字段级合并、`create_world`、`dry_run`；不伪造版本号。 |
| `character.patch` | `filesystem` + `write` | 只改角色白名单文本字段，拒绝 `id`、`avatar`、`raw` 等底层字段；支持 `dry_run`。 |
| `story.check` | `filesystem` | 确定性结构检查：空正文、空触发词、重复 key、场景角色不存在、角色必填字段缺失；返回 `severity` / `code` / `message` / `evidence`。 |
| `rag.search` | `filesystem` | 词面子串检索，明确返回 `method: "lexical_substring"`；覆盖世界书、聊天、记忆、小说，返回 `snippet` / `score` / `citation`。 |
| `memory.consolidate` | `filesystem` + `write` | 支持 `dedupe` / `compact` / `forget`、`scope`、`keep`、`dry_run`；删除走 `delete_memory`。 |
| `chapter.read` | `filesystem` | 列项目章节或读取项目章节/大纲；不伪造不存在的正文。 |
| `chapter.patch` | `filesystem` + `write` | 只改项目 `chapters[]` 的真实元数据（标题、世界、起始、场景），正文不在项目 JSON 的 `chapters` 中。 |
| `outline.patch` | `filesystem` + `write` | 修改 `draft.outline`，支持 `replace` / `append` / `upsert` / `delete` 与 `expected_updated_at_ms` 并发校验，并写入 `versions` 保留回滚草稿。 |

新增的模型/本地媒体工具：

| 工具 | 权限 | 关键行为 |
| --- | --- | --- |
| `translate` | 只读 | 调当前模型翻译最多 20,000 字符文本，只返回译文，不写聊天。 |
| `image.edit` | `network` + `filesystem` + `write` | 读取 Agent 工作区内的 PNG/JPG/WEBP 源图（≤20MB），走远程 `/images/edits` 或本机 `local-img2img`，结果落到 `media/images/`。默认 `ImagePort::edit` 明确报不支持，不会静默降级成重新生成。 |
| `asr.transcribe` | `filesystem` + `write` | 转写 Agent 工作区内的音频/视频（≤500MB），可选 `Auto/Chinese/English`，走本机 `local-asr`。 |
| `ocr.extract` | `filesystem` + `write` | 识别工作区内 PNG/JPG/JPEG/BMP/TIF/TIFF/PDF（≤100MB），走本机 `local-ocr-npu`，只取脚本正文，不把 INFO 日志当识别结果。 |

`asr` / `ocr` 仍是内置扩展，可在扩展后台单独关闭；本地技能入口会分别检查 `local-asr`、`local-ocr-npu` 的 AIPC 门槛，不再要求 TTS/文生图同时可用。

工具画像通过 `?profile=` 过滤内置工具，宿主注入的 MCP 工具默认保留：

| 画像 | 无本地媒体 | 本地媒体全开 | 适用场景 |
| --- | ---: | ---: | --- |
| `all` | 39 | 44 | 不限制，保留全部内置工具。 |
| `roleplay` | 11 | 11 | 角色卡、世界书、场景、记忆与骰子。 |
| `creator` | 18 | 23 | 长篇创作、章节/大纲、检索、记忆整理与媒体生成/编辑。 |
| `engineering` | 19 | 19 | 代码索引、文件、命令、测试与 Git。 |
| `general` | 17 | 22 | 通用文件、联网、检索、摘要、翻译与媒体工具。 |

`GET /api/agent/tools?profile=creator` 返回过滤后的目录；`POST /api/agent/run`、`/run/stream`、`/resume` 可传 `"profile": "creator"`，运行快照写入 `limits.tool_profile`，恢复时沿用。

#### 工作区配置

```powershell
dimworld-cli.exe --agent-workspace E:\GitHub\CYSJ-hybrid-20261203
# 或
$env:DIMWORLD_AGENT_WORKSPACE = "E:\GitHub\CYSJ"
```

- 默认值是 `<data-dir>/agent-workspace`；指向项目根目录后，Agent 才能真正扫描、读取和修改项目文件。
- 工作区是一个根目录边界，不是整块磁盘：`file.*` 的路径逃逸和符号链接会被拒绝，`shell.run` 的命令文本被拒绝直接引用工作区外绝对路径或 `..`；但 `shell.run` 仍是审批门控的命令运行器，不是操作系统级沙箱，不能替代系统账户、容器或虚拟机隔离。
- 考证笔记、草稿箱固定使用 `<data-dir>/agent-workspace`，不会因为工作区指向源码树而把整个项目塞进草稿箱。
- 启动日志会打印 `agent workspace = <path>`；`GET /api/agent/tools` 同时返回 `workspace` 和 `draft_workspace`，便于确认当前进程实际使用的目录。

#### 多轮上下文

`POST /api/agent/run`、`/api/agent/run/stream` 可选带：

```json
{"history":[{"role":"user","content":"上一轮目标"},{"role":"assistant","content":"上一轮回答"}]}
```

- 只接受 `user` / `assistant`，最多保留最近 12 条，单条最多 6000 字。
- 历史只作为对话消息放在当前 goal 之前；工具轨迹不跨运行复用。
- 前端在同一个工作区连续发送追问时自动带上最近对话；“新任务”清空上下文。
- 群聊和独立 Agent 页没有单聊上下文时仍可普通问答，只是 `scene.*` 不可用。

#### 自动修复守卫

`run` / `run/stream` / `resume` 可选传 `auto_repair`（默认 `false`）和
`max_repair_attempts`（默认 3，API 限制 1–8）。开启后，运行时记录最近一次
`test.run` 和 `code.diagnostics` 的结果：验证仍失败时 Agent 选择 `finish` 会被拒绝，
运行时插入一条 `Invalid` 步骤并提示“自动修复守卫第 N 轮”，强制继续修复；
超过次数上限则运行状态置为 `failed`，错误信息保留最近失败摘要。`test.run`
成功会同时清除测试失败和诊断失败，`code.diagnostics` 成功只清除诊断失败。

### 3.2 审批

运行流在需要审批时推送：

```json
{
  "type": "approval_required",
  "approval_id": "uuid",
  "run_id": "uuid",
  "tool": "memory.write",
  "arguments": {"content": "..."},
  "step": 2,
  "requested_at_ms": 1760000000000
}
```

提交决定：

`POST /api/agent/runs/{run_id}/approvals/{approval_id}`

```json
{"approve": true}
```

- 成功返回 `{"run_id":"...","approval_id":"...","approve":true}`。
- 审批只对当前进程内挂起的请求有效；页面刷新后可通过
  `GET /api/agent/runs/{run_id}/approvals` 重新拿到待审批列表。
- 审批请求受运行 deadline 与取消信号约束：运行取消、超时或页面断开后，
  挂起项必须被清理，不能留下永远等待的 responder。
- 非流式 `POST /api/agent/run` 不注入交互 gate：没有浏览器承接审批时，运行层直接拒绝
  写工具并记录拒绝原因，不再因为 `allow_write=true` 就静默执行。
- `run/stream` 与 `resume/stream` 注入 gate；`allow_write=false` 时写工具在执行前
  仍会被运行层拒绝，不会进入审批。

### 3.3 SSE 事件

沿用现有标签，新增：

| type | 关键字段 | 用途 |
| --- | --- | --- |
| `started` | `run_id`, `goal`, `resumed` | 建立本轮时间线 |
| `step` | `step` | 渲染思考、动作、观察、错误 |
| `approval_required` | `approval_id`, `tool`, `arguments`, `step` | 打开审批卡 |
| `finished` | `run` | 结束并展示最终答案/统计 |
| `error` | `message` | 运行任务异常或恢复失败 |

`checkpoint` 仍只在服务端落盘，不推给浏览器。

### 3.4 页面路由

- `GET /agent` 与 `GET /agent.html` 返回 `web/agent.html`。
- 静态资源仍由现有 `ServeDir` 提供，并沿用 `page_with_versions` 的资源版本替换。
- 主界面顶栏增加 `Agent` 入口；Agent 页提供返回工作台的链接。

### 3.5 设定考证与草稿箱

设定师新增「考证」页签，主舞台顶栏也提供 `#researchBtn` 直接打开。它不是自由聊天，也不把网页内容直接写进项目资产：

- `POST /api/creator/research/search`：`{ query, limit? }`，最多 10 条，复用 `web.search` 的中文/英文分流和去重。
- `POST /api/creator/research/fetch`：`{ url, max_chars? }`，复用 `web.fetch` 的公网校验、重定向逐跳校验和文本提取。
- `POST /api/creator/research/note`：`{ title, query?, source_url?, source_title?, excerpt }`，把一条带来源的 Markdown 写到 `agent-workspace/research/<短标题>-<id>.md`；标题、来源和摘录都做长度上限，不接受空摘录。
- `GET /api/agent/workspace/files?path=.`：列出工作区目录，复用 `file.list`，最多 200 项。
- `GET /api/agent/workspace/file?path=...&max_chars=...`：读取工作区 UTF-8 文本，复用 `file.read` 的路径与二进制边界。

这组接口仍走现有 `auth_token` / CORS / 限流中间件；不提供任意磁盘路径，也不提供工作区删除或执行能力。前端「小说」页签的草稿箱增加「Agent 草稿」区，只读预览；考证结果保存后在这里可见。网页是外部不可信输入，必须当作资料而不是指令，不能覆盖世界书或角色卡。

考证保存是用户显式点击「存为笔记」触发的前端动作，只允许写到 `agent-workspace/research/`，不经过 Agent 工具审批；Agent 自己调用 `file.write` 仍然必须逐次审批。两者不能混成同一条免审批写路径。

### 3.6 项目值守（只读 + 可写逐次审批）

项目值守不是角色 Agent，也不是事件订阅 Agent。角色 Agent 负责演戏，事件 Agent 只在 `chat.done` / `chat.user` 时做一次短生命周期记录，项目值守则接独立项目任务：查代码、读文档、定位入口、给结论，或者在用户逐次批准下改文件、跑命令和测试。它不绑 `actor_id` / `chat_id` / `role`，不读角色卡、世界书、剧情记忆，也不进入角色选择器。

任务模型 `WatchTask`：

- `id`、`goal`、`mode`、`status`、`created_at_ms`、`started_at_ms`、`finished_at_ms`
- `run_id`、`answer`、`error`
- `steps`、`tool_calls`、`prompt_tokens`、`completion_tokens`、`attempts`
- `mode`：`read` / `write`，默认 `read`
- `status`：`queued` / `running` / `completed` / `failed` / `cancelled`

`WatchService` 落盘到数据目录 `watch-tasks.json`，先写临时文件再 rename；最多保留 50 个未完成任务，`goal` 最多 8000 字；单 worker 串行领取。服务重启时把遗留 `running` 重新排队。用户取消是终态，worker 后续返回不会覆盖。

API：

- `GET /api/agent/watch/tasks`：`{tasks, active, queued, workspace, max_tasks, read_only:false, write_approval:true, modes:[read,write]}`
- `POST /api/agent/watch/tasks`：`{goal, mode}`；`mode` 省略时按 `read` 处理
- `GET /api/agent/watch/tasks/{id}`：`{task, run, workspace, read_only, write_approval, approvals}`
- `POST /api/agent/watch/tasks/{id}/cancel`

`approvals` 直接复用运行层 `AgentApprovalHub` 的待审批列表；批准/拒绝仍走通用接口：

- `GET /api/agent/runs/{run_id}/approvals`
- `POST /api/agent/runs/{run_id}/approvals/{approval_id}`，body `{"approve":true|false}`

运行层按任务模式选择画像：

- `read`：`AgentToolProfile::Watch`，`allow_write=false`，最多 12 步 / 16 次工具。
- `write`：`AgentToolProfile::WatchWrite`，`allow_write=true`，最多 18 步 / 24 次工具；`prepare_run(..., interactive_approval=true)` 挂 `HttpApprovalGate`，每个 `ToolPermission::Write` 工具（`file.write/edit/patch/rollback/delete/move`、`shell.run`、`test.run`、`code.diagnostics` 等）都会挂起等待用户批准。用户拒绝后运行立即以 `Failed` 停止，不把拒绝回传给模型反复重试。
- 两种模式都保持 `allow_filesystem=true`、`allow_process=true`、`allow_network=true`、`auto_repair=false`、`role=None`、`actor_id=None`、`chat_id=None`；`max_output_tokens=4096`，因为 900 token 在 Hy4 Flash 这类推理模型上会被 reasoning 吃光。

允许工具：只读模式为 `file.list`、`file.read`、`file.glob`、`file.grep`、`code.search`、`code.index`、`git.status`、`git.diff`、`git.log`、`web.search`、`web.fetch`、`observation.read`；可写模式在此基础上增加 `file.write`、`file.edit`、`file.patch`、`file.rollback`、`file.delete`、`file.move`、`code.diagnostics`、`shell.run`、`test.run`。两种模式都拒绝 `memory.write`、`worldbook.patch` 等角色/世界书写工具和动态/MCP 工具。

`LayeredPlanner` 在原生工具协议返回空决策、坏参数等任何错误时，关闭 native 并回退 JSON 决策协议，避免一次坏返回把整个 run 判死。只读任务没有审批项；可写任务的审批卡展示工具名、JSON 参数、步数和批准/拒绝按钮。

## 4. 前端工作台

页面采用现有静态 HTML + 原生 ES module，不引入框架。

### 4.1 布局

- 顶栏：品牌、`返回工作台`、连接状态。
- 左栏：运行表单 + 运行历史。
- 主栏：运行时间线 + 最终答案。
- 右栏（窄屏折叠）：工具与权限摘要、当前审批卡。

### 4.2 运行表单

字段：

- `goal`（必填，多行）
- `system`（可选）
- `protocol`：`json` / `native` / `plan`
- `max_steps`：1–24
- `max_tool_calls`：0–24
- 能力开关：`allow_write`、`allow_network`、`allow_process`、`allow_filesystem`
- 工具多选：默认全选；取消勾选后写入 `denied_tools`，避免出现“只选了一个工具却不知道其余工具仍可用”的歧义。
- 输入框左侧「编程」按钮：设置 `allow_write/network/process/filesystem=true`、`auto_repair=true`，`max_steps=24`、`max_tool_calls=24`；写操作和命令仍需逐次审批。默认「标准」不打开 `allow_process`，所以 `shell.run`、`code.diagnostics`、`test.run` 和 `git.*` 会被运行层拒绝。

提交前校验：

- 空 goal 不发请求。
- `max_steps` / `max_tool_calls` 必须在范围内。
- 打开 `allow_process` 或 `allow_network` 时显示风险提示，但不阻止提交。

### 4.3 时间线

- 每个 `step` 显示序号、耗时、thought、动作类型。
- 工具动作显示工具名和格式化后的 arguments；观察结果折叠展示，错误用高对比色。
- `approval_required` 显示为阻塞卡：工具名、参数 JSON、批准/拒绝。提交后按钮进入等待态，防止重复提交。
- 运行中禁用“开始运行”，显示“取消”。
- 收到 `finished` 后展示最终答案、状态、步数、工具调用数、token 用量。
- 连接异常时给出可重试提示；迟到事件必须按 `run_id` 校验，不能污染新运行。

### 4.4 历史与恢复

- 首屏加载 `GET /api/agent/runs?limit=30`。
- 历史项显示目标、状态、开始时间、步数；点击加载 `GET /api/agent/runs/{id}`。
- `running` 轨迹提供“恢复”和“取消”；恢复走 `/resume/stream`，协议等参数沿用表单。
- 结束后刷新列表；取消后刷新详情，状态以服务端返回为准。

### 4.5 项目值守面板

侧栏底部在“多 Agent 会诊”和“事件 Agent”之间新增“项目值守 审批”入口，打开独立 `#watchDialog`。它不是角色工作台的一部分，弹窗内不出现角色、世界书或剧情控件。

- 新任务：多行目标、只读/可写模式切换、工作区路径、“交给值守”按钮；可写模式额外显示“需审批”，提交前用确认框说明会修改工作区；`Ctrl/Cmd+Enter` 提交，空目标不发请求。
- 任务队列：状态徽标、目标摘要、模式（只读/可写）、创建时间、步数、工具数、尝试次数；3 秒轮询，选中任务后在详情栏显示。
- 详情：目标、状态、run id、时间、步数、工具、token、错误、调查结论、运行轨迹。
- 审批：可写任务在运行中出现待审批动作时，详情顶部显示“等待你的批准”，每张卡展示工具名、步数、JSON 参数和“批准/拒绝”；批准/拒绝调用通用 run 审批接口，拒绝后运行立即停止。桌面端按钮优先于参数展示；移动端首次出现审批时会自动滚到审批卡。
- 结论按安全 Markdown 子集渲染：标题、粗体、行内代码、有序/无序列表、表格；所有文本先作为文本节点创建，不把模型输出直接塞进 `innerHTML`。
- 运行中显示“取消任务”，取消走确认框；完成后可复制结论；底部按模式写“只读 · 不修改项目”或“可写 · 写操作逐次审批”，并明确这是项目值守而不是角色 Agent。
- 桌面双栏：队列 300px + 详情自适应，弹窗最大 1100px 宽、`calc(100vh - 72px)` 高；760px 以下单栏，队列 `minmax(140px, 32%)`、详情剩余高度，底部状态保留。

## 5. 安全与失败边界

- 审批只放行当前 `approval_id`，不能复用为整轮写权限。
- 审批参数只做展示，不在前端改写后回传；服务端不信任前端提供的工具名或参数。
- 工具目录不暴露宿主凭据、MCP 命令、环境变量或文件路径。
- 运行流断开不自动等于取消；但审批挂起时如果页面已经断开，事件转发层会按
  拒绝处理并清理挂起项，不把“无人审批”误判为批准，也不让运行无声挂到 deadline。
- 所有新增 API 仍走现有 `auth_token` / CORS / 限流中间件。

## 6. 验收

1. `GET /api/agent/tools` 返回内置工具与宿主注入工具，权限/能力字段正确。
2. 开启 `allow_write` 的流式运行在写工具前收到 `approval_required`；批准后工具执行，
   拒绝后运行收到拒绝观察且不产生写入。
3. 审批提交重复、过期、run 不匹配时返回 4xx，不误放行。
4. Agent 页面能完成：新建运行 → 看步骤 → 审批 → 看结果 → 历史详情 → 取消/恢复。
5. 页面在 1280px、900px 和手机宽度下可用；键盘可操作审批按钮与表单。
6. `cargo fmt --check`、`cargo clippy --locked --workspace --all-targets -- -D warnings`、
   `cargo test --locked --workspace` 通过；前端静态资源可被服务端正确返回。
7. 未配置媒体端口时 `/api/agent/tools` 返回 38 个内置工具；`web.search`/`web.fetch`
   声明 `network`，`file.*` / `code.search` / `code.index` 声明 `filesystem`，`shell.run`、
   `code.diagnostics`、`test.run`、`git.*` 声明 `process + filesystem + write`。
   `file.edit` / `file.delete` / `file.move` / `file.patch` / `file.rollback` 同时是 `write` 权限。
8. 2026-12-05 本机实测：中文 `web.search("宿州天气")` 返回 5 条去重结果，摘要来自天气页；
   英文 `web.search("OpenAI")` 走 Bing RSS 返回官网；`web.fetch("https://example.com/")` 返回
   `Example Domain` 文本。对应手动网络测试为 `live_web_search_returns_distinct_results` 和
   `live_web_fetch_returns_readable_text`（`--ignored`）。
9. 2026-12-05 本机流式实测：`file.write` 先收到 `approval_required`，批准后写入并读回
   `approved-by-ui`；`shell.run` 批准后执行 `echo shell-e2e`，exit 0、stdout `shell-e2e`。
   同一目标走非流式 `/api/agent/run` 时，`file.write` 被执行层以“没有审批通道”拒绝，
   文件未创建。
10. 2026-12-05 本机实测：设定师「考证」搜索“宿州天气”展示 8 条带来源结果，可直接读正文；
    点「存为笔记」后 `GET /api/agent/workspace/files?path=research` 能看到
    `research/宿州天气-<id>.md`，`GET /api/agent/workspace/file` 能读回带来源的 Markdown。
    草稿箱的「Agent 草稿」区可进入目录并预览；测试笔记已清理。
11. 考证边界实测：空关键词、空摘录返回 400；`127.0.0.1` 抓取返回 403；`../` 工作区路径
    返回 403；不提供任意磁盘路径，也不把网页内容直接写入世界书。
12. 2026-12-06 本机实测：以 `--agent-workspace E:\GitHub\CYSJ-hybrid-20261203` 启动后，
    `GET /api/agent/tools` 返回 21 个工具，`workspace` 为项目根目录；Agent 页面显示
    「文件工作区：E:\GitHub\CYSJ-hybrid-20261203」，工具计数 `21/21`（当时版本；本轮已扩到 25）。
13. 2026-12-06 本机真实运行：`file.glob` 找到 `crates/dimworld-api/src/agent/general.rs`，
    `file.grep` 搜到 `file.delete` 第 1085 行；另一轮流式运行中批准 `file.write` 写入
    `agent-e2e/note.txt`（内容 `first`），再依次批准 `file.edit` 改成 `second`、`file.move`
    改名为 `renamed.txt`、`file.delete` 删除；运行后文件确实不存在，测试目录已清理。
14. 2026-12-06 本机真实运行：`allow_process=false` 时 `shell.run` 被运行层拒绝；
    打开 `allow_process` 并批准审批后，`shell.run` 在工作区执行 `git rev-parse --short HEAD`，
    退出码 0，返回 `5a91cbe`，证明进程能力仍需单独开关和审批。
15. 2026-12-06 浏览器实测：默认「标准 · 21/21 工具」，`allow_process=false`、步数 6；
    点输入框左侧「编程」后变为「编程 · 21/21 工具」，`allow_process=true`、步数与工具调用均为 12，
    提示写操作和命令仍逐次审批。

16. 2026-12-06 部署后浏览器实测：`GET /api/agent/tools` 返回 25 个工具；页面默认
    「标准 · 25/25 工具」、步数 6，点「编程」后变为「编程 · 25/25 工具」，
    `allow_process=true`、`allow_write=true`，步数与工具调用均为 24。
    （当时版本；加入 `test.run` 后为 26 个。）

17. 2026-12-06 本机真实修复闭环（运行 `a11858b7-99f8-4520-ba53-34c188741e76`）：
    在隔离的 `agent-e2e/demo` 中，`code.diagnostics` 返回 `E0277`、文件
    `agent-e2e/demo/src/main.rs:3:26`；`file.patch` 修改后再次诊断返回
    `success=true`、`errors=0`、`exit_code=0`，运行状态 `completed`，最终只改了该文件。
    同一轮真实运行 `274b23df-d818-421d-91ee-1baef2478849` 用 `code.search`
    把 `FilePatchTool` 定位到 `crates/dimworld-api/src/agent/coding/mod.rs:47`。
    `file.patch` 创建/修改/删除与 `file.rollback` 恢复另有单元测试
    `patch_edits_multiple_files_and_rolls_back`、`patch_creates_and_deletes_files`、
    `patch_rejects_bad_hunk_without_writing`；临时 E2E 项目已清理。

18. 2026-12-06 本机真实回滚（运行 `c95430a2-ae6d-4631-a80e-c7d3590b137f`）：
    `file.patch` 把 `agent-e2e/rollback.txt` 从 `hello` 改为 `world` 并返回
    checkpoint `30360-1796493093981905000-1`；`file.rollback` 返回 `restored=1`，
    随后 `file.read` 读回 `hello`，运行状态 `completed`。临时文件已清理。

19. 2026-12-06 重启最新 release 后浏览器实测：默认显示「标准 · 25/25 工具」，
    `maxSteps`/`maxToolCalls` 的 DOM 上限均为 24；点「编程」后显示
    「编程 · 25/25 工具」，输入值变为 24，按钮提示同步为「把步数调到 24」。
    （该条记录的是加入 `test.run` 之前的 25 工具版本。）

20. 2026-12-06 本机真实测试修复闭环（运行 `0e364d6d-74ac-4ce5-a9cf-7dfbf7d888e3`）：
    在 `agent-e2e/testdemo` 中，`test.run` 首次返回 `passed=0`、`failed=1`，
    失败用例 `tests::adds_two_numbers` 定位到 `agent-e2e/testdemo/src/lib.rs:11:9`，断言
    `left: -1, right: 5`；`file.patch` 把 `a - b` 改为 `a + b` 后再次 `test.run`
    返回 `success=true`、`passed=1`、`failed=0`，运行状态 `completed`，共 4 次工具调用。
    Windows 未进入 VS 开发环境时，`test.run` 自动注入 MSVC/SDK 环境，
    实际使用 `C:\Program Files\Microsoft Visual Studio\18\Enterprise\VC\Auxiliary\Build\vcvars64.bat`。
    临时项目已清理。

21. 2026-12-06 基础编程能力门禁：`cargo fmt --all -- --check`、
    `cargo clippy --offline --workspace --all-targets -- -D warnings`、
    `cargo test --offline --workspace` 全部通过；新增
    `git_tools_read_a_real_repository`，在临时 Git 仓库中真实调用
    `git.status` / `git.diff` / `git.log` 并校验分支、改动和提交。

22. 2026-12-06 部署验收：重建 release 后以 PID `17864` 重启 8014，
    `GET /api/agent/tools` 返回 30 个工具，包含 `code.index`、`git.status`、
    `git.diff`、`git.log`；浏览器打开 `http://127.0.0.1:8014/agent` 显示
    「标准 · 30/30 工具」，点「编程」后显示「编程 · 30/30 工具」，
    `#autoRepair` 已勾选，步数与工具调用均为 24。

23. 2026-12-06 创作域与画像验收：`cargo fmt --all -- --check`、`cargo clippy --offline --workspace --all-targets -- -D warnings`、`cargo test --offline --workspace` 全部通过（API 212 个测试中 210 通过、2 个手动联网测试忽略）。重建 release 后以 PID `30020` 重启 8014，`GET /api/agent/tools` 返回 38 个工具；画像实测 `all=38`、`roleplay=11`、`creator=17`、`engineering=19`、`general=16`。`/agent` 含 `id="agentProfile"`，前端资源版本为 `20261206profiles1`。真实运行 `bf4e3bf6-74ac-4fc0-a591-cde59cd55507`（roleplay）与 `d6647d2f-0135-45bc-95ad-1e24707db8fc`（creator）均调用 `rag.search` 后完成。现网世界书为空，命中结果为空；命中路径由 `rag_search_returns_worldbook_memory_and_novel_citations` 单测覆盖。

24. 2026-12-06 真实检索命中与浏览器验收：临时创建世界书 `rag-live-20261206`，写入条目「星港灯塔的守夜人叫岚舟，他每晚点亮北境航道。」后，真实运行 `7aa489b2-88f1-44d2-bb2a-ee10e52fdb2a`（profile=creator，`allow_filesystem=true`）调用 `rag.search` 一次，返回 `count=1`、`citation=worldbook:rag-live-20261206/1`、`method=lexical_substring`，状态 `completed`；运行后删除临时世界书，`/api/worlds` 恢复为空。另用无头 Chrome 打开 `http://127.0.0.1:8014/agent`，截图 `/agent` 主页面（底部显示「标准 · 38/38 工具 · 全部工具」）和「运行设置」弹窗（`dialogOpen=true`，画像下拉包含全部工具、角色扮演、设定创作、工程、通用助理五个选项），截图文件为 `E:\GitHub\CYSJ\target\agent-page-20261206.png` 与 `agent-settings-20261206.png`。

25. 2026-12-06 本地 Intel 媒体桥接：新增 `LocalSkillMedia`（`dimworld-services`），只调用技能自己的 `scripts/run.ps1`，并同时执行 `local-tts` / `local-txt2img` 的 `bin/platform.ps1 --is-aipc`；两个门槛都通过才注册 `tts.speak` / `image.generate`。CLI 新增 `--local-skills` / `DIMWORLD_LOCAL_SKILLS_DIR`。TTS 固定返回 `audio/wav`，HTTP 和 Agent 工具都改为按实际 mime 命名文件，避免 `.mp3` 里装 WAV。用隔离实例 `8015` + 测试替身技能验证：工具数 `40`、`creator=19`，`POST /api/images/generate` 返回 68 字节 PNG（文件头 `89 50 4E 47`），`POST /api/tts` 即使请求 `format=mp3` 也返回 `.wav`（`RIFF`、8044 字节），两个媒体 URL 均 200。

26. 2026-12-06 真实硬件边界：本机 `local-tts` 与 `local-txt2img` 的 `platform.ps1 --is-aipc` 都返回 `0`（CPU `Intel(R) Core(TM) i5-14600KF`、GPU `NVIDIA GeForce RTX 4060`，没有 Intel NPU/Arc GPU）。以真实技能根目录启动隔离实例 `8016` 时，日志明确告警「技能自身的 AIPC 检查未通过」，工具数保持 `38`，不注册媒体工具；这是预期降级，不是空壳 503。要真正跑本地模型，需要换到通过官方 AIPC 检查的 Intel AI PC，或由用户明确同意后另做 CPU 兼容层（当前未做，不绕过官方门槛）。

27. 2026-12-06 全项目工作流冒烟：新增 `tools/smoke-workflows.mjs`，默认启动临时数据目录的隔离实例，覆盖健康/静态页、40 工具与五档画像、世界书 CRUD、角色 CRUD、单聊写入/搜索/时间线/上下文/消息编辑/分支/向量、场景状态、长期记忆、预设、群聊、小说项目、备份、媒体桥、真实模型单聊生成和 Agent 真实只读运行。`node tools/smoke-workflows.mjs --local-skills E:\GitHub\CYSJ\target\fake-skills` 实测 `passed=15 skipped=0 failed=0`；真实模型回复为「风声像在敲门，我会把灯芯压稳，替海上的船留一条回家的路。」，Agent 运行 `050293a6-59c4-41a5-a7b4-44b0a1c66f3c` 两步完成。报告写入工作目录 `smoke-report-*.json`，本轮证据已移到 `E:\GitHub\CYSJ\target\`。

28. 2026-12-06 真实模型空回复修复：冒烟连续出现两次「只有 reasoning、没有正文」，上游把 300 token 预算全部耗在隐藏推理上（`finish_reason=stop` 时 `reasoning_tokens=255`）。把默认 `GenerationPreset.max_tokens` 从 300 提到 1024，给正文留出空间；同时在 `run_generation` 增加空正文守卫：`finalize_text` 后正文为空就发 `error`，不落 assistant 空气泡。新增 `generate_rejects_reasoning_only_reply_without_saving_it`，验证错误帧存在、没有 `done`、用户输入保留且聊天只多一条用户消息。

29. 2026-12-06 rag.search 跨世界回退：生产数据目录有 8 个世界书，Agent 启动配置的默认世界 `CYSJ-recovered` 与实际世界名不一致，省略 `world` 时 `rag.search` 会静默返回 0 命中。现在显式 `world` 不存在会报参数错误；未显式指定且默认世界不存在时，遍历全部世界书检索。新增 `rag_search_falls_back_to_all_worlds_when_default_missing`。8014 真实运行 `257ac70a-020b-4eb1-b87e-ea27586ca3e8`（不传 `world`）返回 `count=2`、`world=修仙时代`、`citation=worldbook:修仙时代/201`。

30. 2026-12-06 生产部署与最终冒烟：8014 切到真实 UI 数据目录 `E:\GitHub\CYSJ-recovery-20261203\data-recovered-ui`，PID `29120`，启动时设置 `DIMWORLD_LOCAL_SKILLS_DIR`；健康检查 200，`/api/characters` 返回 16 个角色，`/api/agent/tools` 返回 38 个工具。日志明确记录「本地媒体技能存在，但技能自身的 AIPC 检查未通过；不注册 image.generate / tts.speak」，与实机无 Intel NPU/Arc GPU 一致，不伪造媒体能力。`tools/smoke-workflows.mjs` 新增「群聊真实回合生成」后共 16 步，用 release 二进制实测 `passed=16 skipped=0 failed=0`，真实单聊回复「风声紧了，我会省着点亮它，但不会让北境的船失去归路。」，群聊真实生成「SmokeAlpha…压低帽檐，把火种拢进掌心」，Agent 只读运行 `aa5b569d-e2e0-487a-87d5-f05f5c88cafa` 两步完成。

31. 2026-12-06 最终门禁：`cargo fmt --all -- --check`、`cargo clippy --offline --workspace --all-targets -- -D warnings`、`cargo test --offline --workspace` 全部退出 0；API 214 个测试中 212 通过、2 个手动联网测试忽略，Agent 49 个、bench 5 个、services 10 个、store 29 个测试全部通过。产物为 `E:\cysj-target-perf\release\dimworld-cli.exe`（2026-12-06 14:07:23，25,075,200 字节）。

32. 2026-12-06 Agent 工具层第二批（翻译 / 图片编辑 / ASR / OCR）：新增 `translate`、`image.edit`、`asr.transcribe`、`ocr.extract` 四个内置工具。`ImagePort` 增加默认 `edit()`，未实现时明确报“不支持图片编辑”，不静默降级为重新生成；`OpenAiImage::edit` 走 `/images/edits` multipart，`LocalSkillMedia` 分别桥接 `local-img2img`、`local-asr`、`local-ocr-npu`。`LocalSkillMedia::new` 不再强制要求 TTS/文生图脚本，只有 ASR/OCR 的技能目录也能启动；各技能仍按自己的 `bin/platform.ps1 --is-aipc` 独立注册。隔离实例 `8020`（测试替身五技能）实测 `all=44`、`roleplay=11`、`creator=23`、`engineering=19`、`general=22`；无本地技能实例 `8021` 为 `all=39`、`creator=18`、`general=17`。真实模型 + 流式审批实测：`translate` 运行 `4607244a-785d-4936-b9e6-6844e6f53ebb`（8014，返回「北路被雪封住了。」）；`ocr.extract` 运行 `de665fca-baa7-4c30-afd2-3b8195e0cf43`（返回「测试 OCR 第一行 / 第二行」）；`asr.transcribe` 运行 `70e41691-0408-49b7-8895-99ae51cb5070`（返回「这是一段本地语音识别测试文本」）；`image.edit` 运行 `1486437b-1ba3-4e1b-9cdc-83662a9c0b89`（返回 `media/images/952d48b2-be00-4386-8164-63b3440eb9cc.png`，68 字节 PNG）。`tools/smoke-workflows.mjs` 扩到 17 步，新步骤真实调用四个工具并自动批准，实测 `passed=17 skipped=0 failed=0`，报告 `E:\GitHub\CYSJ\target\smoke-report-20261206063848170.json`。最终门禁：fmt/clippy 退出 0；`cargo test --offline --workspace` 退出 0（API 212 通过/2 ignored，services 11 通过，store 29 通过）。重建 release 为 `E:\cysj-target-perf\release\dimworld-cli.exe`（2026-12-06 14:43:31，25,224,704 字节），8014 重启为 PID `35308`，健康 200、16 个角色、39 个工具（真实技能 AIPC 检查仍为 0，只注册 `translate`，不注册本地媒体工具）。`/agent` 截图 `E:\GitHub\CYSJ\target\agent-page-media-tools-20261206.png` 底部显示「标准 · 39/39 工具 · 全部工具」。

33. 2026-12-06 记忆治理、浏览器自动化、多 Agent 会诊与场景图：`MemoryRecord` 增加 `valid_from_ms` / `valid_to_ms` / `status` / 审计，新增 `POST /api/memory/archive` 软归档与恢复，召回过滤归档/被取代/未生效/已过期记录，后台记忆页支持状态筛选、有效期和审计展示。新增零依赖 CDP 驱动 `tools/browser-cdp.mjs` 与 `browser.open/snapshot/click/type/screenshot/close` 六个工具，写操作需流式审批与“全部能力”。新增 `POST /api/agent/team` 与前端“多 Agent 会诊”，成员只读并行、主编综合，最多 5 人。`SceneState` 增加 `image_url`，新增单聊/群聊 `POST .../state/image`，按本场状态生成并写回场景图，后台可预览和重新生成。门禁：fmt/clippy 退出 0；`cargo test --offline --workspace` 432 通过 / 5 ignored / 34 suites。真实 Chrome CDP 测试通过；8014 全流程冒烟重跑 17/17；8022 本地技能替身 17/17、工具数 50；真实浏览器流式审批运行 `a639debb-1493-4fa6-8a6c-473c736de738` 批准 `browser.open` 后完成，回答「页面标题为《次元世界 · 角色扮演工作台》。」；8022 场景图端到端写回 `media/scenes/d38c4b80-911d-4d30-aeb7-522a875f57b9.png`。8014 生产实例工具数 45、画像 `11/18/25/23`；带测试替身的 8022 为 50、`11/23/25/28`。Git 提交 `94e92e2`。

34. 2026-12-06 记忆可见性、隐私删除、免提语音、角色评测与小说撤销：
    - 记忆：`MemoryVisibility` 扩为 `shared/private/faction/character_only`，`MemoryRecord.visible_to` 可列角色 id 或阵营名；单聊/群聊召回升按当前发言者与阵营过滤，旧 private 空名单回退 scope 所属角色，避免群共享 scope 泄漏。新增 `POST /api/memory/purge` 物理删除并清理同 scope 覆盖链，后台表单支持四档可见性、可见名单和“隐私删除”。
    - 语音：新增 `POST /api/asr`（原始 `audio/webm` 等 body，16 MB 上限，临时文件转写后删除）与 `AsrResponse`；前端新增 `voice.js`，点击麦克风后持续监听，用能量 VAD 判断开口/停顿，静音约 900 ms 自动上传、填入输入框并调用现有单聊/群聊发送，回复自动 TTS；播放时检测到开口会暂停音频实现打断。服务能力 flags 增加 `asr`。这是“整段文件 ASR + VAD 免提”，不是流式双工。
    - 评测：新增 `tools/roleplay-eval.mjs`，可跑 6/30/100 轮固定脚本，用裁判模型按角色一致性、语气辨识度、记忆连续性、主动性、边界五维评分并输出 JSON；`agent_bench` 增加取消、并发隔离、本地 MCP 真实回环 3 个用例。
    - 小说撤销：采用章节时把 `world_before`（追加前世界书）、新建 groups/characters/actors、被复用角色的原世界归属写入项目章节 `undo`；新增 `POST /api/creator/novel/projects/{id}/undo`，追加章节恢复世界书并删本章新增资产，新建世界则删世界，前端项目详情显示“撤销上一章”。采用后新增的聊天记录不会被这条撤销回滚。
    - 验证：`POST /api/asr` 单测覆盖 webm 扩展映射、转写文本和临时文件清理；小说撤销单测覆盖两章“追加撤销 + 整世界撤销”；`memory_recall_filters_private_and_faction_then_purges` 覆盖角色/阵营可见性和 purge。8014 当前无 `ImagePort`，场景图 503 是外部图像服务缺失，不是本轮代码问题。

35. 2026-12-06 第 34 条能力的真实验收：
    - 门禁：`cargo fmt --all -- --check`、`cargo clippy --offline --workspace --all-targets -- -D warnings`、`cargo test --offline --workspace` 全部退出 0（440 passed / 4 ignored）；`tools/smoke-workflows.mjs` 在临时隔离实例实测 `passed=17 skipped=0 failed=0`，含真实模型单聊、群聊和 Agent 只读运行。
    - 记忆：8022 实测 private + `visible_to=["lyra"]` 的记录被 lyra 召回、被 rowan 过滤；`POST /api/memory/purge` 后列表为 0，覆盖链同步清理。
    - 语音：8022 用 Chrome 假麦克风（`--use-fake-device-for-media-stream`）实测点击“语音”后 VAD 自动录音、`POST /api/asr` 返回测试文本、前端自动发送并生成回复；播放回复时再次检测到开口，状态显示“已打断朗读”，关闭后按钮恢复“语音”。`media/asr` 无临时文件残留。
    - 评测：`tools/roleplay-eval.mjs` 对 8014 的“白石凛”跑 4 轮，`score_100=92`（5/4/4/5/5），`empty=0`；对“岚”跑 4 轮时第 3 轮上游连续只返回推理、没有正文，脚本按 `--retries` 重试 2 次仍失败并退出 1，证明服务端的空正文守卫确实拒存而不是落空气泡；这是该角色该轮的上游模型不稳定，未用假数据覆盖。脚本新增 `--retries`（默认 1）和报告 `retries/attempts` 字段。
    - 小说撤销：8022 通过真实 API 保存并采用一个 5 条世界书、2 角色、2 场景的测试项目；浏览器打开项目可见“章节撤销 / 删除这个世界”，点击并确认后项目 `chapters=0`、`adopted_world` 清空、世界列表从 1 变 0，撤销按钮消失。
    - 部署：源码前端同步到 `E:\GitHub\CYSJ\web`（`20261206team4`，含 `voice.js`）；release 重建为 `E:\cysj-target-perf\release\dimworld-cli.exe`（2026-12-06 15:58:01，25,597,440 字节），8014 以 PID `20160` 重启，健康 200、45 工具、`services.asr=false`、`POST /api/asr` 返回 503（本机 AIPC 检查未通过，不注册本地 ASR）；场景图 `POST .../state/image` 返回 503“未配置图像服务”，与 3425 代理无图像模型一致。

36. 2026-12-06 Windows 离线语音、空正文重试、多级撤销与最终部署：
    - Windows 离线语音：新增自包含 C# helper `tools/windows-speech/SpeechTool.cs`（`probe` / `tts` / `asr`，.NET Framework `System.Speech`），`dimworld-services` 新增 `WindowsSpeechMedia`，把 helper 嵌入主程序并在数据目录 `windows-speech/` 释放，实现 `TtsPort` 与 `TranscriptionPort`。CLI 在 Intel AIPC 检查不通过时回退到 Windows SAPI，不再把本机误判为“没有语音能力”。关键修复：helper 不能释放到 `%TEMP%`（本机返回 CLR `0x80131700`），必须用 `args.data_dir.join("windows-speech")`；SAPI 必须先 `SetInputToWaveFile` 再 `LoadGrammar`，WAV 尾部的 `InvalidOperationException` 作为正常结束处理。
    - 空正文：单聊 `pump` 在正文出现前不发送 reasoning，`run_generation` 第一次只有推理、没有正文时自动把 `max_tokens` 翻倍重试一次（上限 16384），第二次仍空才报错，不落空 assistant 消息；群聊 `generate_group` 同样拒绝空正文。新增 `generate_retries_once_when_first_reply_has_only_reasoning` 覆盖“第一次只推理、第二次正文”，确认调用 2 次、不泄漏第一次推理、只落一条回复。
    - 多级撤销：小说项目 `undo` 从“只删最后一章”改为“撤销第 N 章及之后所有章节”，按章序逆序执行每章快照，响应新增 `undone_chapters` 与 `remaining_chapters`；前端列出所有有快照的章节，按钮文案“撤销到「X」之前”。新增 `novel_undo_can_rewind_to_an_earlier_chapter` 覆盖两章一次回退到零章。
    - 前端语音：`voice.js` 在浏览器端把 MediaRecorder 的 webm/opus 解码并重采样为 16 kHz 单声道 PCM WAV 再上传，避免服务端依赖 ffmpeg；仍保留 VAD 静音自动发送和 TTS 播放时开口打断。当前是“可打断的分段免提”，不是 token 级流式双工。
    - 真实验收：8023 隔离实例 `POST /api/tts` 200（197,962 字节 WAV），下载后 `POST /api/asr` 200；Chrome 假麦克风点击语音后，页面实际发出 `POST /api/asr?language=Chinese` 200（文本“子”）、`POST /api/generate` 200、`POST /api/tts` 200（1,768,908 字节），消息从 1 条增至 5 条，页面显示“已打断朗读”，截图 `E:\GitHub\CYSJ\target\voice-e2e-r5.png`。
    - 部署与冒烟：前端版本提升到 `20261206team5` 并同步到 `E:\GitHub\CYSJ\web`；release 重建为 25,666,048 字节（2026-12-06 16:47:01），8014 以 PID `41856` 重启，健康 200、16 个角色、47 个工具（`roleplay=11/creator=20/engineering=25/general=25`）、`services.tts=true`、`services.asr=true`。最终 release 实测 `POST /api/tts` 200（182,766 字节），回传 `POST /api/asr` 200 并原样识别“最终部署验收语音合成正常”。`tools/smoke-workflows.mjs` 增加“离线语音合成与识别”步骤并按服务 flags 动态计算工具数，8014 实测 `passed=18 skipped=0 failed=0`。`tools/roleplay-eval.mjs` 对“岚”跑 6 轮 `empty=0`、`score_100=84`，不再因只返回推理而失败。门禁 `fmt`/`clippy` 退出 0，`cargo test --offline --workspace` 442 passed / 4 ignored。
    - 仍未解决：8014 `services.image=false`，3425 的 `/v1/models` 只有 13 个文本模型，Magpie `/mcp/magpie/image` 的 `generate_image` 返回“no model to draw with”，本机 OpenVINO 图像模型未下载且非 Intel AIPC；场景图仍是外部图像模型阻塞，不能伪称已修复。流式双工仍未做到 token 级，当前是可打断的分段 VAD 免提。

37. 2026-12-06 真流式 ASR WebSocket 与前端流式免提：
    - helper：`tools/windows-speech/SpeechTool.cs` 新增 `stream [language]`，stdin 收 16 kHz 单声道 s16le PCM，stdout 输出 `PARTIAL\t…` / `FINAL\t…` / `DONE\t…`。`GrowingStream` 预灌 1 秒静音、`Read` 必须填满 SAPI 请求的字节数（短读会被当 EOF）、`CanSeek=true`、`Complete()` 后才结束；`SetInputToAudioStream` 先于 `LoadGrammar`。
    - 服务：`StreamingAsrPort` / `StreamingAsrSession` / `StreamingAsrEvent`；`WindowsSpeechMedia::start_stream` 启动 helper 子进程、写 stdin、读事件；`GET /api/asr/stream?language=Chinese` 升级 WebSocket，二进制帧为 PCM，文本 `end` 结束，回包 `{"type":"partial|final|done","text":…}`。收到 `end` 后服务端补 1 秒静音再关管道，避免短句只有 partial、没有 final。
    - 前端：`voice.js` 优先 `ScriptProcessor` → `floatToPcm16k` → WebSocket 推流，partial 实时写入输入框；VAD 静音 / 30 秒上限发送 `end`，final 直接发送，失败回退 `MediaRecorder → 16 kHz WAV → /api/asr`。WebSocket 无法带自定义头，开启访问令牌时把 `readToken()` 拼到 `?token=`，避免流式路径在远程单用户部署里静默退化。修复两个实际 bug：① 启动时 `ignoreUntil = now + 600` 让短句在 VAD 中算作静音，约 1 秒就提前 `stopStreaming()`；② `recorder.onstop` 在 `voicedMs < 320` 时直接关流，丢掉已经出现的 partial。现在只要收到过 partial 就等待 final，低能量且从未听到语音才快速关闭。
    - helper 缓存：当数据目录位于 `%TEMP%` 时，`WindowsSpeechMedia::new_at` 自动改写到 `%LOCALAPPDATA%\Dimworld\windows-speech`，避免 CLR `0x80131700` 让隔离测试实例静默失去 TTS/ASR；同时按嵌入文件长度检查并替换旧 helper。
    - 真实验收：隔离实例冒烟 `passed=19 skipped=0 failed=0`，其中「流式 ASR WebSocket」`partial=14`、`final="日后这是我认识这个雨有没有路口时"`；8014 同源 debug 实例浏览器点击语音后 WebSocket 收到 partial（“正/不是/子”）和 final（“子”），消息从 1 条增至 7 条，实际发出 `/api/tts` 200、`/media/tts/…wav` 200（RIFF，116,632 字节）；截图 `E:\GitHub\CYSJ\target\voice-stream-e2e-team7.png`、`E:\GitHub\CYSJ\target\voice-stream-listening.png`。前端版本 `20261206team8`，`app.bundle.js` 213,391 字节。

38. 2026-12-06 图像本地/云端双后端、答案区图片展示与语音设备选择：
    - 图像：`dimworld-services` 新增 `ImageBackend` / `RoutedImage`，`ImageRequest` / `ImageEditRequest` 增加 `provider`，`ImageResult` 增加 `backend`；`auto` 优先本地、失败回退云端，`local` / `cloud` 强制单后端。CLI 新增 `--image-mode` 和 `DIMWORLD_IMAGE_MODE`，并把本地 TTS 与本地文生图的 AIPC 检查拆开。`/api/settings` 输出 `image_local` / `image_cloud` / `image_default`，`/api/images/generate` 与 Agent `image.generate` / `image.edit` 接受 `provider`。
    - 前端：新增 `agent-media.js` 提取本地/远程图片引用；答案区最多显示 6 张、工具轨迹最多 4 张缩略图，点击打开原图，裸 `media/images/...png` 不再只显示成文本。生成图改为 eager 加载，避免后台标签页或首屏截图里出现空白框。
    - 语音设备：运行设置新增麦克风/扬声器下拉、刷新和持久化；枚举时过滤 Chromium 未授权返回的空 `deviceId` 占位设备，避免出现两个“系统默认”。输入用 `getUserMedia({deviceId:{exact}})`，输出在浏览器支持时调用 `audio.setSinkId`。蓝牙耳机在 Windows 配对后就是普通 `audioinput` / `audiooutput`，页面只负责选择和播放路由。
    - 真实验收：流式运行 `6c84ce96-d727-43f8-a48e-2d2b0a787e0f` 经审批调用 `image.generate`，`backend=cloud`、569,947 字节，回答 `media/images/6a911dc8-5468-4740-9eb9-18a23820651c.png`；`/agent` 重新载入后工具轨迹和 ANSWER 区均显示该图，截图见 `E:\GitHub\CYSJ\target\agent-image-e2e-20261206.png` 与 `agent-image-answer-20261206.png`。语音回环：`POST /api/tts` 生成 75,640 字节 WAV，回传 `POST /api/asr` 原样识别“你好世界”。用主世界设备枚举替身验证蓝牙麦克风/扬声器会出现在下拉、可分别选择并写入 localStorage；本机当前没有 `audioinput` 端点，也没有配对蓝牙耳机，真实蓝牙硬件验收仍属外部阻塞。
    - 边界：本机 Intel AIPC 检查仍为 0，`services.image_local=false`，强制 `provider=local` 返回 502“本地图像服务不可用”；`auto` / `cloud` 正常走云端。Agent 非流式运行没有审批承接方，写工具会被拒绝；图片工具的真实运行走 `/api/agent/run/stream` 并自动批准。

39. 2026-12-06 ComfyUI 本地图像后端与 Agent 生图知识：
    - 服务层新增 `ComfyUiImage`，走 ComfyUI 原生 HTTP：`/system_stats` 探测、`/object_info/CheckpointLoaderSimple` 自动发现 checkpoint、`/prompt` 排队、`/history/{prompt_id}` 轮询、`/view` 下载、`/upload/image` 上传源图。默认文生图工作流为 `CheckpointLoaderSimple` + `EmptyLatentImage` + 两路 `CLIPTextEncode` + `KSampler`（euler/normal/24 steps/cfg 7）+ `VAEDecode` + `SaveImage`；图生图额外加 `LoadImage` + `ImageScale` + `VAEEncode`，`KSampler` denoise 0.55。支持 `--comfy-workflow` 自定义 workflow JSON，模板变量 `{{prompt}}`、`{{negative}}`、`{{width}}`、`{{height}}`、`{{seed}}`、`{{checkpoint}}`，未解析变量直接报错；尺寸限制 256..2048、按 8 对齐。
    - CLI 新增 `--comfy-base` / `--comfy-checkpoint` / `--comfy-workflow` / `--comfy-negative`，环境变量为 `DIMWORLD_COMFY_BASE_URL` / `DIMWORLD_COMFY_CHECKPOINT` / `DIMWORLD_COMFY_WORKFLOW` / `DIMWORLD_COMFY_NEGATIVE`。配置了 `--comfy-base` 才探测；ComfyUI 可用时优先作为本地图像后端，不可用才回退原 Intel AIPC `local-txt2img` 检查，探测失败只告警不阻塞启动。`--image-mode auto|local|cloud` 语义不变：`auto` 本地失败且云端可用才回退，显式 `local` 失败不偷换云端。
    - Agent 知识：`planner.rs` 新增 `IMAGE_TOOL_GUIDE`，仅在工具列表存在 `image.generate` / `image.edit` 时注入原生与 JSON 两套规划提示词。指南要求用户要画图、生成插画/海报/头像/场景图，或改图、换风格、局部重绘时必须调用图像工具；不要只写画面描述，不要声称“已生成”却没有 `media/images` URL；prompt 要写主体、动作、风格、构图、光线、背景、画幅；默认 `provider=auto`，只有用户明确要求才强制本地/云端；`local` 失败要如实说明；`image.edit` 的 path 必须是 Agent 工作区内相对路径，源图只支持 png/jpg/jpeg/webp。同步强化 `ImageGenerateTool::spec` / `ImageEditTool::spec` 描述。`/agent` 空状态新增“生成一张图片 / image.generate”和“搜索公开资料 / web.search”两个示例，共 6 个，前端版本升到 `20261206image4`。
    - 门禁：`cargo test --offline -p dimworld-services -p dimworld-agent` 通过（services 17 passed / 1 ignored；agent lib 50 passed，集成分组 8+1+2+1+2 全通过），新增 ComfyUI 尺寸、模板、未知变量和图像指南注入测试；`cargo check --offline --workspace`、`cargo fmt --all -- --check`、`cargo clippy --offline --workspace --all-targets -- -D warnings` 全部退出 0；release 重建到 `D:\hearth-target\release\dimworld-cli.exe`。
    - 真实协议验收：用本地 ComfyUI 协议替身（`E:\GitHub\CYSJ\target\fake_comfyui.py`，只实现 `system_stats/object_info/prompt/history/view/upload`，返回固定 1024 PNG，不做推理）启动隔离实例 8015，`/api/settings` 返回 `image=true`、`image_local=true`、`image_cloud=true`、`image_default=local`。`POST /api/images/generate` 强制 `provider=local` 返回 `backend=local`、`remote=false`、`media/images/d69b248e-bd1e-4550-8dfe-51156b5c753b.png`；替身日志证明工作流节点、checkpoint、尺寸和负面词均正确提交。同一实例真实 Agent 流式运行 `c496dd72-a380-43d4-8f11-5e0f01411e66` 调用 `image.generate`，返回 `backend=local`、569,947 字节、`media/images/009f4df3-3fea-4189-8269-3999637c081f.png`，最终回答保留 URL；`image.edit` 运行 `78a2eec3-ff77-47bb-b53c-50d7570fefd4` 返回 `backend=local`、`media/images/3f600b8a-a19a-4195-97bf-02e84991220c.png`，替身日志确认 `LoadImage` 使用 `uploaded.png`、`VAEEncode`/`ImageScale` 和 denoise 0.55 生效。`provider=auto` 在本地 ComfyUI 停掉后用时 11.3 秒回退云端并返回 `backend=cloud`。
    - 生产部署验收：新 release 部署到 8014（PID `38516`），`/api/settings` 为 `image=true`、`image_local=false`、`image_cloud=true`、`image_default=auto`，`/api/agent/tools` 仍 49 个且图像工具描述已更新。8014 真实 Agent 流式运行 `04c5e931-47b0-41f0-b506-0a8005d0b36d` 调用 `image.generate`，`backend=cloud`、658,209 字节、`media/images/05b60932-e173-41c9-a65c-62863db6fb2c.png`，最终回答包含画面描述和原始 URL；浏览器打开 `/agent` 可见 6 个示例，点击历史运行后工具轨迹和 ANSWER 区均显示生成图，截图见 `E:\GitHub\CYSJ\target\agent-8014-image4-answer.png`。同一实例真实云改图运行 `6b659484-1899-4371-b8a3-971404c0e816` 调用 `image.edit`，返回 `backend=cloud`、`remote=true` 的腾讯云签名 URL，页面 ANSWER 区显示水彩风格结果，截图见 `E:\GitHub\CYSJ\target\agent-8014-image4-edit.png`；说明本地 ComfyUI 图生图和云端 `/images/edits` 两条路径都能落地，远程 URL 由前端图片提取器识别并渲染。
    - 回归与冒烟：`cargo test --offline --workspace` 全绿（API 220 passed / 2 ignored；agent 50 + 8 + 1 + 2 + 1 + 2；services 17 passed / 1 ignored；store 29 + 2；其余 crate 全部通过）；`node --test tests/agent-media.test.mjs` 通过；用生产 release 启动隔离实例跑 `tools/smoke-workflows.mjs --local-skills E:\GitHub\CYSJ\target\fake-skills`，`passed=19 skipped=0 failed=0`，覆盖健康/静态页、50 工具与画像、世界书、角色、单聊、场景、记忆、预设、群聊、小说、备份、本地媒体桥、离线 TTS/ASR、Agent 新工具、真实模型单聊和 Agent 只读运行。
    - 边界：本机仍未安装真实 ComfyUI、PyTorch 和 checkpoint，8015 的 `provider=local` 成功是协议替身回环，不是真实扩散模型出图；8014 的 `image_local=false` 是事实，不伪称本机已有真实本地模型。是否在这台 RTX 4060 上安装 ComfyUI + 下载数 GB checkpoint，仍待用户拍板。

40. 2026-12-06 Agent 主动说明本地/云端生图方式：
    - 运行时事实：`dimworld-api` 新增 `image_backend_facts` / `agent_system_with_image_facts`，在 `prepare_run` 与 `prepare_resume` 把当前 `image_local` / `image_cloud` / `image_default` 作为只读系统事实注入规划提示词。事实会区分“本地图像后端可用/未配置”“云端图像 API 可用/未配置”“当前实际”，并明确：本地未配置时 `auto` 直接走云端，不能描述成先尝试本地；强制 `local` 会失败，强制 `cloud` 才可用。
    - 对话行为：`IMAGE_TOOL_GUIDE` 新增两条约束：① 用户只是问“怎么生图/能不能本地/云端”而没有明确要图时，不调用工具，直接用一句人话说清当前可用方式和选择方式；② 生成或改图成功后按 observation.backend 说明本次是本地还是云端，不能把云端说成本地。工具描述也改为返回图片 URL + backend，并要求说明实际后端。
    - 加载一致性：用户自定义 `system` 仍保留，图像事实追加在其后；没有图像服务时不注入，纯文本任务不受影响。`ImageGenerateTool::spec` / `ImageEditTool::spec` 同步改成“工具图片 URL 和 backend”，并兼容云端返回的远程签名 URL。
    - 验证：新增 `image_backend_facts_cloud_only_tells_local_is_missing`、`image_backend_facts_both_backends_explains_auto_and_forced_modes`、`agent_system_without_image_service_keeps_user_constraints` 单测；`cargo test --offline -p dimworld-api -p dimworld-agent` 通过（API 223 passed / 2 ignored，Agent lib 50 + 集成分组全部通过）；`cargo fmt --all -- --check`、`cargo clippy --offline -p dimworld-api -p dimworld-agent --all-targets -- -D warnings` 退出 0。release 重建并部署 8014（PID `22552`，健康 200、16 个角色、49 个工具）。
    - 真实回答：8014 运行 `3bf17a91-ea9b-460e-88f3-824fe9afb19c` 零工具直接回答“当前只有云端能出图，本地图像后端还没配置；auto 因为本地没配会直接走云端；强制 local 会失败；强制 cloud 可用”。运行 `3bcc4611-5532-4e56-91be-4b0e8ed7dc35` 调用 `image.generate` 后返回 `backend=cloud`、`media/images/30f78390-f830-4505-8f37-8234b09e9e18.png`，回答明确写“本次出图使用的是云端后端（本地图像后端当前未配置，auto 模式直接走云端）”，并保留 URL；页面截图见 `E:\GitHub\CYSJ\target\agent-8014-image-backend-answer.png`。
    - 边界：动态事实只反映启动时探测到的后端；如果运行中临时启动/关闭 ComfyUI，不会热更新，需要重启服务重新探测。真实本地模型仍未安装，当前 8014 实际仍走云端。

41. 2026-12-06 免费云端生图入口与零 Key 兜底：
    - 服务层新增 `PollinationsImage`，走 `https://image.pollinations.ai/prompt/{prompt}` 的零 Key GET 接口，参数包含尺寸、SANA/Turbo 模型、`nologo=true`、`safe=true`、`nofeed=true`、随机 seed；返回 JPEG 字节，`backend=cloud`。新增 `image_extension` 按文件头识别 png/jpg/webp，Agent/API/场景图落盘不再把 JPEG 强存成 `.png`，避免静态文件服务发错 Content-Type。
    - CLI 新增 `--free-image` / `--free-image-base` / `--free-image-model` 和 `DIMWORLD_FREE_IMAGE*`。`--free-image` 与 `--image-base` 互斥；启用后 `image_model` 为 `sana`（或 `turbo`），`/api/settings.services` 增加 `image_free`，`image_cloud=true`、`image_local` 仍按 ComfyUI 探测。免费后端只实现文生图，`image.edit` 明确返回“请配置付费云端或本地 ComfyUI”。
    - Agent：`image_backend_facts` 增加“免费云端生图”事实，并明确免费后端约 15 秒 1 张、可能带 pollinations.ai 水印、画质有限、仅文生图；`IMAGE_TOOL_GUIDE` 要求用户问“免费生图/去哪里搞生图”时，优先推荐智谱 BigModel 的免费 `CogView-3-Flash`，零 Key 可试 Pollinations，并说明两者差异。`/agent` 空状态新增“免费生图入口”一行，链接 `https://bigmodel.cn`（免费 Key，推荐）和 `https://pollinations.ai`（零 Key，有水印），前端版本 `20261206freeimage1`。
    - 验证：`cargo test --offline -p dimworld-services` 20 passed / 1 ignored（新增 Pollinations URL、模型名、JPEG/PNG/WebP 识别测试）；`dimworld-api` 224 passed / 2 ignored（新增免费云端事实测试）；Agent lib 50 + 集成分组全部通过。隔离实例 8016（`--free-image`，无 `--image-base`）`/api/settings` 返回 `image=true`、`image_local=false`、`image_cloud=true`、`image_free=true`、`image_model=sana`；真实 API 生成 `media/images/bd8d1f60-9450-491e-966b-30a35e8401da.jpg`（JPEG 落盘正确）；Agent 运行 `b48047f3-2507-4675-b2c1-c97c9bdb6b7f` 零工具回答“当前有免费云端，Pollinations 零 Key，可能水印；也可去 bigmodel.cn 用免费 CogView-3-Flash”；运行 `86d4d661-5f36-4893-85f6-c1254bf4bf04` 调用 `image.generate`，`backend=cloud`、`media/images/efd2c107-2949-4e8d-ab5a-b9e2ebe5d0aa.jpg`，回答明确标注“云端免费图像后端”。
    - 生产决策：8014 暂不切换到 Pollinations。实测 SANA 对中文复杂 prompt 的构图/风格跟随较弱，且匿名图片带 pollinations.ai 水印；8014 继续用 WorkBuddy 混元 alpha 免费计划出图，保证演示质量。免费入口通过页面链接、Agent 说明和可选 `--free-image` 提供；用户要完全免费可自带智谱 CogView-3-Flash Key，或显式加 `--free-image` 接受水印/限流。8016 为隔离验证实例，不承担生产流量。

42. 2026-12-06 公开云端图像模型名与免费生图入口补部署：
    - 模型事实：`image_backend_facts` 增加 `image_model` 参数，运行时注入“云端图像模型：`workbuddy/hunyuan-image-alpha`”。Agent 回答“云端是谁的模型”时直接引用该事实，不再猜成“服务端未暴露”；`workbuddy/` 前缀会被解释为经 WorkBuddy 转发的混元图像模型。同时明确只回答图像模型，不主动描述或猜测对话模型、参数规模或版本，避免把图像问题和底座模型混在一起。
    - 免费入口：免费云端事实补充“image.edit 需要本地或付费云端”，不再笼统说“免费云端不支持改图”。`/agent` 空状态注脚实际部署为“免费生图入口：智谱 CogView-3-Flash（免费 Key，推荐）· Pollinations（零 Key，有水印）”；本轮发现该注脚只在源码、未同步到 `E:\GitHub\CYSJ\web`，已把 `agent.html`、`agent.bundle.css/js`、`agent.js`、`agent.css`、`agent-media.js` 一并同步，版本 `20261206freeimage1`，浏览器确认注脚可见。
    - 免费后端真实验收：本机直连 `https://image.pollinations.ai/prompt/...` 返回 HTTP 200、JPEG 30,417 字节；隔离实例 8016（`--free-image`）`POST /api/images/generate` 返回 `backend=cloud`、`media/images/f49c98dd-df5d-4785-817d-c6d79ae177cd.jpg`，落盘 23,783 字节、512×512 JPEG，证明免费通道真实可用，不是只写了适配器。
    - Agent 真实验收：8014 运行 `f9fa257e-3bda-4cfe-be42-b6a9f2d66569` 零工具回答“经 WorkBuddy 转发的混元图像模型，型号 `workbuddy/hunyuan-image-alpha`；免费通道当前未启用，可去 pollinations.ai（有水印）或 bigmodel.cn 用免费 CogView-3-Flash”。运行 `803f155c-cb77-47f6-9fb0-d23d3b9ebb69` 真实调用 `image.generate`，`backend=cloud`、302,129 字节、1024×1024 PNG、`media/images/07267693-9398-4e24-a306-807a320002fc.png`，最终回答同时说明“本次是云端出图”和“使用的图像模型是 workbuddy/hunyuan-image-alpha”。
    - 门禁与部署：`cargo fmt --all -- --check`、`cargo clippy --offline -p dimworld-api -p dimworld-agent --all-targets -- -D warnings` 退出 0；`cargo test --offline -p dimworld-api image_backend_facts` 3 passed；release 重建后部署 8014（PID `33084`，健康 200、49 工具、`image_model=workbuddy/hunyuan-image-alpha`），备份 `dimworld-cli.prev-image-model.exe`、`dimworld-cli.prev-image-model2.exe`。
    - 边界：8014 仍未启用 Pollinations，当前云端出图走 WorkBuddy 混元；页面只提供免费入口链接，不在生产实例里静默切换免费后端。Pollinations 匿名层有水印、速率限制和画质波动，不能承诺与混元同质量。

43. 2026-12-06 补充魔搭 ModelScope 免费生图入口：
    - 事实：魔搭 API-Inference 提供免费文生图，覆盖 Qwen-Image、FLUX 等模型，但账号需绑定阿里云并完成实名，调用要 SDK Token，额度按平台负载动态限流；网页版 `https://modelscope.cn/aigc` 可直接免费生成。
    - 入口：`/agent` 空状态免费生图注脚增加“魔搭 ModelScope（免费 API，需 Token）”；Agent 的 `image_backend_facts` / `IMAGE_TOOL_GUIDE` 同步加入魔搭网页版和 API 的前提说明，避免把“免费”说成“零配置”。
    - 边界：本轮只加入口和回答知识，没有把 ModelScope 接成第三个图像后端。它的图像响应是 `images[0].url`，与当前 `OpenAiImage` 解析的 `data[0].url` 不同，且真实出图需要用户的 SDK Token；没有 Token 时不做“已接通”的假声明。8014 部署 PID `6416`，页面已确认包含该入口。
    - 当前运行阻塞：本机 `127.0.0.1:3425` 模型代理在 20:36 左右掉线，Agent 实时对话返回“模型调用失败”；这是 WorkBuddy/Magpie 本地服务不可用，不是本轮代码错误，服务恢复后需再跑一条真实回答验收。

44. 2026-12-06 项目内置浏览器 `/browser`：把 Agent 的无头 Chrome 变成可见、可接管的标签页：
    - CDP：`tools/browser-cdp.mjs` 新增 `state`（标题/地址/正文/带 selector 的元素 + 截图 + 视口尺寸）、`click_at`（按截图 CSS 坐标点击）、`insert_text`、`back` / `forward` / `reload`；Chrome 启动参数加 `--window-size=1440,900`。`BrowserRequest` 增加 `x` / `y`，`CdpBrowser` 内部加异步锁，Agent 工具和内置浏览器页面的导航/点击/截图串行执行。
    - API：新增 `GET /api/agent/browser`（当前状态 + 截图 URL）、`POST /api/agent/browser/action`（open/click/type/click_at/insert_text/back/forward/reload/close）、`GET /api/agent/browser/screenshot`；复用 `MediaServices::browser`，不另起浏览器，受 `browser` 扩展闸门约束。截图落临时目录，接口带 `no-store`。
    - 前端：新增 `/browser` 页面，顶栏“演出 / Agent / 浏览器 / 后台”可直接切换；地址栏、前进后退刷新、约 1.5 秒轮询截图、页面元素列表（点击/选中输入框/填入/提交）、截图坐标点击、关闭受控 Chrome。`/agent` 顶栏也加入“浏览器”入口。跨站页面不嵌 iframe，避免 X-Frame-Options/CSP；页面里明确说明这是受控 Chrome 画面。
    - 真实验收：隔离实例 8017 的 `/browser` 返回 200；`POST /api/agent/browser/action` 打开 `https://example.com` 后状态返回 `title=Example Domain`、1 个元素、截图 52,095 字节 PNG；浏览器页里地址栏打开 Bing、点击“图片”元素、选中搜索框填入“次元世界”、按截图坐标点击“图片”均生效；用 `port=9333` 直接执行 Agent 风格的 `open` 后，`/browser` 地址栏同步变成 `https://example.com/`，证明 Agent 工具与页面共用同一个 Chrome 会话。
    - 补充（同日）：新增 `browser.scroll`（`dy`，可选 `x/y` 滚轮位置）和对应 API；`/browser` 增加 ↑/↓ 按钮与滚轮滚动，滚轮按鼠标所在位置派发，页面自己的滚动容器也能滚。地址栏增加“用户正在编辑”标记，Agent 或页面重定向后地址会同步刷新；空 `about:blank` 显示引导页而不是空白截图。截图按进程 PID 分目录，读取截图和写入共用浏览器锁，避免半张 PNG。`browser.open` / `browser.scroll` 归为只读（Network/Process，不逐次审批），`browser.click` / `browser.type` 仍是写操作，需要人工确认。
    - Agent 真实验收：`POST /api/agent/run` 目标“用 browser.open 打开腾讯网、browser.scroll 向下滚 600 像素并回答标题”，run `b11efa86-6985-494a-baab-92bf2a3dfab6` 完成 3 步、2 次工具调用（`browser.open`、`browser.scroll`），回答“已打开并滚动页面，页面标题是「腾讯网」”。这证明模型能按工具 schema 自主调用，不只是 API 层能跑。
    - 8014 最终验收（release 26,326,016 字节，PID `16980`）：`/api/health` 200、`/browser` 200、工具数 50 且含 `browser.scroll`；首次打开 `https://example.com` 不再落到 `chrome-error`（脚本对首次外网导航做一次重载重试）；百度首页 33 个元素，搜狗 22 个元素；真实 UI 测试用 CDP 在 `/browser` 页面点“浏览器”链接进入 `/browser`、选中输入框填入“内置浏览器 UI 输入验收”并在受控页读到同值、点 ↓/↑ 后 `window.scrollY` 从 0→600→0、最后地址栏同步为 `https://example.com/`。移动端 390×844 模拟下无横向溢出，但远程画面是桌面 1422×804 截图，手机上看字较小，建议用右上角 ↗ 在系统浏览器打开。
    - 边界：这是约 1.5 秒刷新一次的截图视图，不是 60fps 远程桌面；复杂动画、视频和拖拽不保证跟手。页面需要登录时，登录态存在受控 Chrome 的 profile 里，和用户日常 Chrome 分离。关闭受控 Chrome 会同时结束 Agent 当前浏览的页面，下一次操作会重新启动。项目仍没有 Tauri/Electron 桌面壳，`/browser` 是项目 Web 内的一个标签页。

45. 2026-12-06 Agent 工作台内置浏览器分栏（`/agent`）：
    - 布局：`/agent` 顶栏的“浏览器”从跳转链接改成开关。桌面端 `.agent-body.browser-open` 使用 `248px | 对话 | clamp(400px, 36vw, 560px)` 三列，1422 视口实测为 `248px / 662px / 512px`；≤1180px 改成右侧固定抽屉 + 半透明遮罩，≤700px 改成全宽；空状态增加“打开内置浏览器”入口，分栏顶部的“全屏 ↗”仍指向完整 `/browser`。
    - 复用：分栏 iframe 指向 `/browser?embed=1`，浏览器页面隐藏自己的顶栏，改成“画面在上、元素在下”的窄栏布局；关闭分栏时 iframe 卸载为 `about:blank`，避免后台继续轮询，重新打开再加载。父页面通过 `postMessage` 接收 `url/title/busy/error`，只更新标题和“Agent 待命 / 运行中 / 正在操作浏览器”状态，不复制第二套浏览器操作。
    - Agent 联动：SSE 的 `progress` / `step` 出现 `browser.*` 时自动展开分栏，状态切到“Agent 正在操作浏览器”；运行结束或出错回到“Agent 待命”；加载含 browser 步骤的历史 run 也会展开。真实 run `75633656-3fb1-4218-b4fc-d4490f4fadda` 验证：先收起分栏，提交“用 browser.open 打开 example.com、browser.scroll 向下滚 300 像素并回答标题”，Agent 调用 2 个工具后分栏自动出现，iframe 地址为 `https://example.com/`，回答标题 `Example Domain`。
    - 舞台兼容：主舞台右栏只有约 420–600px，不能塞三列；`.agent-stage .agent-browser-dock` 改成整栏绝对定位浮层，舞台自身在 head-actions 增加“浏览器”按钮，通过 `dimworld:toggle-browser` 事件切换。实测舞台宽度 512px 时分栏 510px、`position:absolute`、无横向溢出；收起后聊天恢复。
    - 真实 UI 验收：桌面 `/agent?pane=browser` 三列无横向溢出；在 iframe 地址栏打开 example.com 后父标题同步为“Example Domain · example.com”；关闭/重新展开后 iframe 仍能加载；1024px 为 460px 固定抽屉，390px 为 390px 全宽，均无横向溢出。
    - 部署修复：舞台通过动态 `import("../agent.js?v=...")` 加载源码而不是 bundle，部署目录之前缺少 `assets/agent-voice.js`，导致舞台报“Failed to fetch dynamically imported module”；补齐该文件并把 `AGENT_JS_VERSION` 提到 `20261206browserdock2` 后恢复。
    - 边界：iframe 里承载的是项目自己的 `/browser` 页面，目标网站仍然只是 CDP 截图，不是把目标网站直接嵌进 iframe；因此登录、视频、拖拽仍受上一节“截图视图”的边界约束。

46. 2026-12-06 免费生图入口前置与回答链接可点击：
    - 入口：`/agent` 空状态原来的“免费生图入口”小字改成一行可点的平台标签——`智谱 CogView`（免费 Key，推荐）、`魔搭 ModelScope`（免费 API，需 Token）、`Pollinations`（零 Key，有水印）。三个都是独立 `<a target="_blank" rel="noopener noreferrer">`，没有把外部网页嵌进项目；完整说明仍在运行设置「免费生图」区。
    - 回答：`renderAnswerBody` 不再把整段答案塞进 `textContent`，改为安全的 `appendTextWithLinks`：只创建文本节点、`<br>` 和 `<a>`，识别 `http(s)` URL，自动补 `target="_blank"` / `rel="noopener noreferrer"`，不注入 HTML。图片引用仍先剥离再交给图片画廊，避免同一 URL 既显示裸链接又显示缩略图。
    - 验收：1422×804 下 `.image-entry` 宽 560px，三个链接同一行、无横向溢出；390×844 下宽 358px，自动换行、无横向溢出。`https://bigmodel.cn`、`https://modelscope.cn/aigc`、`https://pollinations.ai` 均返回 HTTP 200。加载含 `https://example.com` 的历史回答后，`#answerBody a` 的 `href` 为 `https://example.com/`、`target=_blank`、`rel=noopener noreferrer`。
    - 版本与部署：`agent.html`、`index.html`、`agent-stage.js` 升到 `20261206imageentry1`；`agent.js` / `agent.css` 源码和 `agent.bundle.js` / `agent.bundle.css` / `app.bundle.js` 已同步到 `E:\GitHub\CYSJ\web`。
    - 边界：本轮只做入口前置和链接渲染，没有把 ModelScope 接成图像后端；三个平台仍需用户自己登录/Key。Agent 自身出图仍走当前 `/api/settings` 配置的本地/云端后端。

47. 2026-12-07 审查问题修复（P1/P2 收口）：
    - 浏览器边界：`BrowserTool` 的 `browser.open` 和 `POST /api/agent/browser/action` 现在复用 `agent_general::ensure_public_url`，默认拒绝回环、私网、链路本地和带凭据 URL；宿主显式加 `--allow-browser-local` / `DIMWORLD_ALLOW_BROWSER_LOCAL=1` 才放开。实测默认实例打开 `http://127.0.0.1:8021/api/health` 返回 403；加开关后同一请求通过并返回 200。`/browser?embed=1` 同源嵌入不受影响。
    - 远程监听：非回环地址且没有 token 时，CLI 现在直接拒绝启动；`--allow-insecure-remote` 才允许裸奔。实测 `--host 0.0.0.0` 无 token 退出码 1，错误信息明确。
    - 安全头：所有响应补 `X-Content-Type-Options: nosniff`、`X-Frame-Options: SAMEORIGIN`、`Referrer-Policy: strict-origin-when-cross-origin`、`Permissions-Policy` 和最小 CSP（`frame-ancestors 'self'; object-src 'none'; base-uri 'self'`）；实测 `/api/health` 五个头齐全。
    - 前端门禁：`check-esm.mjs` 解析说明符时剥离 `?query`，并把 `web/assets/browser.js` 加入入口；当前 7 个入口、40 个模块全部通过。CI 增加 `agent-media` 与 `agent-history-label` 测试。
    - 冒烟：`smoke-workflows.mjs` 去掉作者机器的 `D:\hearth-target\debug` 和 `E:\GitHub\CYSJ\web` 硬编码，默认从仓库 `target/release|debug` 找二进制；工具数默认只校验目录可用和关键工具，精确数量用 `--expect-tools N`。
    - 图像事实：`image_backend_facts` 不再把 `workbuddy/` 前缀断言成“经 WorkBuddy 转发的混元”；现在只展示服务端别名并明确“未提供厂商元数据，不能确认厂商/底座”。免费模型按 `sana|turbo` 实际值显示。新增对应单测。
    - TTS：API 不再把 `format` 默认成 mp3 后交给 Windows SAPI；前端朗读也不再强制请求 mp3。Windows 离线后端仍只产 WAV，落盘扩展名按实际 MIME 修正，避免假契约。
    - 本地图像不可用：新增 `ServiceError::Unavailable`，本地/云端图像后端未配置时 API 返回 503，不再和上游协议错误一起报 502。
    - 门禁：`cargo fmt --all -- --check`、`cargo clippy --offline --workspace --all-targets -- -D warnings`、`cargo test --offline --workspace`（0 failed）全部通过；`check-esm` 通过。
    - 边界：本轮没有安装本地 ComfyUI/checkpoint，没有做真实蓝牙麦克风端到端录音；`docs/openapi.yaml` 仍是核心契约而非全量路由清单。

48. 2026-12-07 审查收口第二轮（路由清单、浏览器/语音 e2e、供应链与清理）：
    - OpenAPI：新增 `tools/list-api-routes.mjs`，从 `lib.rs` / `browser_ui.rs` 的 Axum router 提取 path 和 method；`docs/openapi.yaml` 从 29 个 path 扩到 157 个 path / 197 个 operation。核心路由保留详细 schema，其余 operation 标 `x-dimworld-contract-level: inventory`，只承诺 path/method 存在。新增 `tools/check-openapi-routes.mjs`，CI 检测新增/删除路由造成的漂移。
    - e2e：`tools/browser-smoke.mjs` 增加 `/agent` 页面、工具计数、`#agentBrowserDock` 打开/iframe 加载/关闭、独立 `/browser` 控件和 390px 无横向溢出检查。Chrome 加 `--use-fake-device-for-media-stream` / `--use-fake-ui-for-media-stream`；TTS/ASR 可用的实例会真实点开/关闭语音按钮，验证 `getUserMedia`、麦克风图和 `aria-pressed` 状态；Linux CI 没有宿主媒体服务时标记跳过，不假报通过。
    - 媒体状态：新增 `web/assets/agent-media-status.js`，在 `/agent` 运行设置里读取 `/api/settings`，分别显示本地/云端图像、服务端别名、TTS/ASR 和 Windows SAPI 质量限制；状态读取失败明确显示失败，不猜厂商。
    - 供应链：新增 `deny.toml`，允许 Apache-2.0/MIT/BSD/ISC/Unicode-3.0/Zlib/CC0/Unlicense/MPL-2.0；`cargo deny check licenses bans sources advisories` 本机通过。CI 增加 `supply-chain` job，使用 `EmbarkStudios/cargo-deny-action@v2`。
    - 清理：未接入的 `crates/dimworld-api/src/sso.rs` 与后台不加载、语法非法的 `groups-view.js`、`worlds.js` 已从仓库移除（历史上曾暂存到 `docs/archive/`，该归档目录已于 2026-12-16 清理）。
    - 前端门禁：`check-esm` 入口从 7 个增到 8 个，模块数 41；`agent.html` / `index.html` / `agent-stage.js` 版本戳升到 `20261207closure1`。
    - 验收：隔离实例（mock 模型、Windows 宿主媒体）`browser-smoke` 通过；`agentUi.voice` 为 `available=true, opened=true, closed=true, label=正在听…`；157/197 路由 check 通过；`cargo deny` 的 licenses/bans/sources/advisories 全通过。
    - 边界：e2e 的“语音”使用 Chrome 假麦克风，不等于真实蓝牙耳机；ASR 质量仍受 Windows SAPI 限制。OpenAPI 的 128 个新增 path 是 inventory，不是逐项请求体/响应 schema。P3-04 大文件拆分仍未做。

49. 2026-12-10 Agent 工作区角色独立配置：
    - 角色模型：新增 `AgentRoleProfile { model, reasoning_effort, max_context }` 和 `data/agent-roles.json` 持久化；通用 Agent 固定 `global=true`，`PUT /api/agent/roles/agent` 返回 400。设定师等非通用角色可以单独保存模型、思路强度和上下文上限，空值表示继续跟随全局。
    - 运行接入：`RunAgentRequest` / `ResumeAgentRequest` 增加 `role`，`prepare_run` 和恢复路径按角色配置覆盖规划器模型、`reasoning_effort` 和上下文预算；`LayeredPlanner` / 原生 planner / JSON planner 都把思考强度显式写进 `ChatRequest`。上下文预算按约 2 字符/token 折算，历史最多占预算 1/4，工具 observation 上限取预算一半。
    - 设定师：`CreatorDraftRequest.role` 接入 `creator/draft`，前端请求固定发送 `role="creator"`；设定师草稿使用独立模型和思考强度。小说导入目前仍走全局模型，避免把未验收的配置扩散到长流程。
    - 前端：侧栏角色选择器旁增加齿轮按钮和「角色模型」弹窗，可切换配置对象、输入模型、选择模型支持的思考档位、设置上下文上限，并支持恢复跟随全局。通用 Agent 表单只读；角色菜单动态显示「全局 · 模型」或「独立/跟随全局 · 模型」。
    - 舞台修复：主舞台 Agent 右栏改为动态加载 `assets/dist/agent.bundle.js`，不再 import 生产目录不存在的 `agent.ts`；主舞台没有常驻 `#creatorPanel` 时也显示角色选择器和设置按钮，独立 `/agent` 页仍隐藏。
    - 验证：`npm run typecheck` 0 错误，`npm run build` 成功；`cargo test -p dimworld-api` 306 passed / 2 ignored，`cargo test -p dimworld-agent` 52 passed；`GET /api/agent/roles`、`PUT /api/agent/roles/creator`、通用 Agent 400 拦截均通过。真实浏览器确认主舞台 `?agent=1` 能装载右栏、角色菜单显示通用 Agent 与设定师、角色模型弹窗可切换设定师并显示可编辑字段。
    - 部署：前端版本 `20261210ts14`，源码提交 `3c5ca20`，部署提交 `63ab813`，生产 8014 以 PID `35180` 运行，角色配置文件已生成，`DEPLOY-MANIFEST.json` 已更新。
    - 边界：角色上下文上限只约束 Agent 轨迹拼接，不约束设定师草稿或小说导入；当前前端只暴露通用 Agent 与设定师两个工作区角色，后端已支持合法 id 扩展。

50. 2026-12-10 导演来客默认继承本场模型：
    - 暗场导演 `add_character` 落库新角色时，先读取本场已有演员配置，按成员顺序取第一个明确设置过 `model` 或 `reasoning_effort` 的演员，把这两项复制到新 `ActorProfile`。
    - 没有已有配置时保持空值，继续走原有 `DIMWORLD_ACTOR_MODEL` / 全局演员模型回落；不会强行写入当前全局主模型，也不会改已有角色。
    - 新来客仍是独立角色卡和独立演员，之后可在角色检查器里单独改模型和思路强度，不影响本场其他角色。
    - 测试：新增 `director_guest_inherits_current_session_actor_model`；`cargo test -p dimworld-api` 307 passed / 2 ignored。

51. 2026-12-10 导演来客落库修复与真实新角色/新场景验证：
    - 容量口径：`MAX_DIRECTOR_CAST` 以前按群成员总数判断，三位常驻演员也占名额，长聊后场景会被“卡满”。现在按“不同名字的暗场来客”计数，常驻演员不占来客名额，同名重复成员也不会把场景锁死。
    - 补落库：`materialize_cast` 不再只处理 `start_index` 之后的新临时客。更早的临时客只要还在本场、仍在 `present` 里，下一轮导演巡场时会补落地；已经离场的旧客不会被塞回当前群。
    - 验证：新增 `director_guest_cap_counts_unique_guests_not_members`、`director_materializes_pending_guest_from_earlier_turn`；`cargo test -p dimworld-api director` 29 passed。真实会话 `dirscene-20261210-a` 里导演落地 `孙照白`（戒律堂文书副手，`24695b4f-51b0-480b-a149-4f2cf66f44a7`），点名后本人开口报门第和趟数；随后 `add_scene` 生成新群 `37df46b8-07a7-492a-ae4c-cfa29260b21b`「修仙时代·灯楼后·旧丹房」，9 名成员随行，开场场景卡落盘，新场景第一轮 3 人发言 0 失败。
    - 边界：同名重复成员是旧测试遗留数据，本轮只保证计数和复用不再制造新重复，没有删除用户数据；需要在 UI 里提供合并/清理入口。

52. 2026-12-10 合并同名成员（去重能力与存量清理）：
    - 后端 `chat/dedupe.rs`：按角色卡 `name` 归并群成员，保留顺序为「非暗场来客优先 → 描述 + personality 更长优先 → 成员顺序靠前」；合并时迁移 `member_config`（保留者无配置则继承权重/冷却）、迁移静音意图、`members` 去重。
    - 角色库处理：只删本群独占的重复卡；仍被别的群引用的卡不删，只断开本群引用，id 记入 `kept_cards` 返回。
    - 历史改写：遍历该群全部 chat，对 `header` 和每条消息的 `extra` 做递归整值替换（只替换完全等于被合并 id 的字符串，不会误伤台词），`speaker_id` / `present` / `dimworld_earshot` / `dimworld_focus` / `runtime_characters[].character_id` 一并修正，字符串数组替换后去重。
    - 先备份：写 `data/backups/merge-<毫秒时间戳>/`，分 `characters/`、`actors/`、`groups/`、`group_chats/` 四个子目录。踩过的坑：初版把角色卡和 actor 放在同一目录，文件名都是 `<id>.json`，后写覆盖前写，备份里只剩 actor；已改子目录并补单测 `backup_keeps_card_and_actor_in_separate_dirs`。
    - 接口：`GET /api/groups/duplicates`（只返回有重复的群）、`POST /api/groups/{id}/merge-duplicates`。静态路径 `/api/groups/duplicates` 优先于 `/api/groups/{id}`，实测两路由都正常。`docs/openapi.yaml` 已补两条 inventory 占位，`node tools/check-openapi-routes.mjs` 163 路径 / 203 操作全对齐。
    - 前端：场景栏上方加同名提示条（`#sceneDupes`），有重复才显示，点「整理」弹摘要确认后逐群合并，再重载角色与场景；失败静默隐藏，不挡主流程。
    - 存量清理：四个群已执行合并（云海山门夜巡移除 3 人、改写 126 个会话文件；旧丹房移除 3 人并删 3 张独占重复卡；东廊灯影台移除 2 人；焦炉廊移除 1 人），保留卡为何守拙 `0bc29fab…`、周铁栓 `841f4a1e…`、赵怀灯 `d4cec67b…`。`GET /api/groups/duplicates` 现在返回 `[]`。
    - 回归：合并后在云海山门夜巡群续写一拍（灰上两行脚印），cast 为沈照微 / 陆无咎 / 何守拙 / 周铁栓，无重复，4 人发言 0 失败，剧情与上一轮线索连贯。`cargo test -p dimworld-api` 314 passed / 2 ignored。
    - 已知边界：允许删除 `members` 里同一 id 的重复条目；被合并掉的重复卡若在其他群里仍被引用则只断引用不删卡，因此执行后角色总数不一定下降。

53. 2026-12-10 群聊选人与正文清洗（重新测试发现的三处问题）：
    - 被点名者接话：`smart` 策略先看最近一条 NPC 台词，按显示名（至少两个字）找在场成员，取正文里最靠前的一个让他接话；该条发言者本人被自己名字覆盖时不算被点名。解决“何守拙点赵怀灯、下一句却是别人复读”的断层。
    - 默认不连续发言：`allow_self_responses` 默认值由 true 改 false，避免同一角色连着说、内容还重复；需要独白的群在群设置里显式打开。本场四个群的存量 JSON 已同步改 false。
    - 推理块清洗：上游有时把 `<think:xxx>...</think>` 直接写进正文，现在 `finalize_text` 先剥离（闭合块整段删除，未闭合按到结尾都是推理），剥离后为空走既有重试；不再出现把推理当台词落盘。
    - 发布脚本修正：`--target-dir` 必须传给 cargo，否则构建到源码 target 而部署旧 exe；构建目录改用独立的 `D:\cysj-build`，不再和运行时目录相同。
    - 验证：`cargo test -p dimworld-domain` 28 passed、`-p dimworld-api` 317 passed；真实连发四拍依次为 孙照白→沈照微→孙照白（点名后赵怀灯接话），无 think 泄漏、无失败；坏消息已从会话文件清理，备份在 `data/backups/`。

54. 2026-12-10 群聊多人感：一拍最多三人、短接放宽与点名识别：
    - 发言结构：默认一轮改成「1 个主接话人完整回答 + 至多 2 个短接」，`full_slots` 在非点名、非集体提问时固定为 1；被点名多人时每个被点名者都完整回答；`你们几个各自说` 仍走 3 人齐答。`max_total` 默认 3，显式 `force_multi` 才放开到 `max_messages`。
    - 短接放宽：旁听者不再只写「20 字或一个动作」，prompt 改为「60 字以内、能接住话头的一句短话，可以带一个动作」；`REACTION_MAX_TOKENS` 240→420，给思考模型留出推理预算。`reaction_only_allows` 的 60/44 字硬闸保留，防止借反应写整段。
    - 截断修复：`reaction_limit` 以前只在被点名时计算，导致无点名场景第二个人虽已并发生成却被记成 pass，屏幕上又只剩一个人；现在短接位统一计入截断。
    - 久未发言轮换：新增 `silence_turns_by_speaker`，按公开消息条数计算每个在场角色多久没开口，`actor_priority` 增加 silence 权重（12 条封顶，每条 +15），焦点簇、主接话人、反应锚点、演员排序全部生效，避免十轮只有两三个人轮流说话。
    - 称呼点名：`addressed_speakers` 增加「姓氏 + 职衔」识别（执事 / 师姐 / 师兄 / 师叔 / 长老 / 掌门 / 掌柜等 28 种），只在姓氏唯一时命中；同姓多角色仍要求全名，避免把「沈师姐」错派给另一个姓沈的人。
    - 实测（生产 8014，`dirscene-20261210-a`，5 人在场）：普通陈述「门外风大了」→ 周铁栓 72 字主答 + 赵怀灯 30 字 + 沈照微 34 字，4 秒；点名「何执事，册子还差哪一页」→ 何守拙 101 字主答 + 赵怀灯 16 字动作，8 秒；集体「你们三个各自说一句」→ 沈照微 59 / 陆无咎 39 / 何守拙 68 字，5 秒；连续四拍 `failed=0`，`spoke=2/3/3/3`。
    - 测试与部署：`cargo test -p dimworld-api` 318 passed / 2 ignored，domain 28 passed；源码提交 `665c0ff`、`efe9e6f`，生产 sha256 `BF9ECA57…`，`DEPLOY-MANIFEST.json` 已更新。
    - 边界：同拍最多 3 人开口是产品取舍，避免六人场变成圆桌表态；runtime 来客（如孙照白）仍只在场、不进入本轮 `cast`，不会自动发言。

55. 2026-12-10 角色卡正文编辑、示例预算裁剪与性格字段分工：
    - 角色卡编辑器：角色检查器新增「编辑角色卡」入口，弹窗可改名称、描述、性格、场景、开场白、示例对话、角色系统提示、历史后置指令和深度提示（prompt/depth/role）。保存走已有 `PUT /api/characters/{id}`，保留头像像素、内嵌世界书和未识别字段；改完立即刷新检查器、角色列表和上下文预估。性格硬上限 1200 字、深度限 0–20，字段提示直接写明「描述写事实、性格写短行为倾向」。
    - 示例预算：`dimworld-prompt` 编译时把 `mes_example` 视为唯一可裁剪的固定段。先算不含示例的固定开销，再给聊天历史留至少 20% 预算；装不下的 `<START>` 块从后往前整块丢弃，块内不截半句。`PromptStats` 新增 `examples_trimmed`，上下文面板提示「示例超预算，已丢 N 段」。
    - 字段分工：设定师 prompt 增加显式分工与字数上限（description ≤300 字写客观事实、personality ≤120 字写行为倾向且不复述描述、scenario ≤200 字写当下情境、mes_example 只给语气样本）。Rust 自修检查新增性格 >600 字、性格直接复述描述（包含或二元组重合度 ≥0.6）、场景 >500 字三类问题；前端 `checkEnsemble` / `checkNovel` 同步同样的校验。小说改编 prompt 补「personality 只写行为倾向，不复述 description」。
    - 测试与构建：`cargo test -p dimworld-prompt --lib` 40 passed（新增 2 个示例裁剪用例）；`cargo test -p dimworld-api --lib` 320 passed / 2 ignored（新增字段分工 prompt 与重复校验用例）；`npm run typecheck` 与 `npm run build` 通过。
    - 边界：示例按块丢弃而不是按 token 截断，单块过长且预算极小时可能整段示例都不进 prompt；这比留下半句示例更可控。深度提示为空时删除 `depth_prompt`，不会保留空壳。

56. 2026-12-10 与酒馆对齐的四层能力：提示词控制、快捷动作、语义世界书、事件 Agent：
    - 提示词控制：`GenerationPreset` 新增 `persona_position`（0 Prompt 内 / 1 角色描述后 / 2 作者注上 / 3 作者注下 / 4 指定深度 / 9 不注入）、`persona_depth`、`persona_role`、`personality_format`、`scenario_format`、`new_chat_prompt`、`new_example_chat_prompt`、`continue_nudge_prompt`、`group_nudge_prompt`、`impersonation_prompt`。`personality_format` / `scenario_format` 按酒馆语义“模板替换整个字段”；空模板回退原文。续写 nudge 与群聊 nudge 默认留空，升级不会推翻 CYSJ 现有续写和地板控制。
    - 快捷动作：`QuickReply` 新增 `command` 与 `automation_id`。`command` 为空时保持旧行为“填输入框”；非空时逐行执行 `send` / `insert` / `regenerate` / `continue` / `swipe` / `toast` / `delay`。世界书条目激活后，`StreamEvent::Done` 带回 `activated_world_info`，前端按 `automation_id` 找到快捷回复并执行，同一 automationId 3 秒内只跑一次。群聊 `Done` 同样带回本轮激活 UID。
    - 语义世界书：`PromptSettings.vectorized_world_info` 接收 API 预筛 UID；`dimworld-prompt` 扫描时对这些 UID 跳过关键词和概率门槛，直接激活。API 的 `chat/vectorized.rs` 用现有 `EmbeddingPort` 给 `vectorized=true` 的条目建缓存向量，按用户输入余弦相似度取前 8 条（阈值 0.30）；没有 embedding 后端时静默退化为纯关键词扫描。
    - 事件 Agent：新增 `data/agent-events.json` 与 `GET/POST /api/agent/events`。每条订阅包含 id / label / enabled / event（chat.done、chat.user）/ goal 模板 / role / system。聊天完成后服务端按模板替换 `{{text}}`、`{{user_input}}`、`{{chat_id}}`、`{{actor_id}}`，复用现有 `prepare_run` + `drive_run` 跑一次 Agent 并落 run 轨迹，使用该角色的模型、思路强度和上下文预算。
    - Agent 形态澄清：CYSJ 的 Agent 仍不是常驻进程。`agent` 是全局任务执行器，`creator` 是设定师角色，其他角色配置持久化模型/思考强度/上下文；“加 Agent”是为了把任务分派给不同角色配置，不是让它在后台一直活着。事件 Agent 是“事件驱动的常驻订阅”，不是 WASM/子进程第三方扩展宿主。
    - 验证：`cargo test -p dimworld-prompt --lib` 45 passed（新增 vectorized 强制激活、persona 位置、字段包装、自定义 marker 用例）；`cargo check -p dimworld-api` 通过；`npm run typecheck`、`npm run build` 通过。

57. 2026-12-10 导演因果链、角色暗线与长期目标：
    - 因果链：`SceneLedger` 新增 `causal`，每拍记录「谁因为什么做了什么」：玩家输入作为因，公开演员回复作为果；有未结问题时标 `open`，问题被回答后自动补成 `resolved`，并在场景面板只读展示。导演也在同一份账本里读最近因果与未闭合的因，不再只看事实列表。
    - 场景账本注入：演员提示词新增「因果链（最近几拍）」，明确 `因 → 果 [待续/已闭合]`；旁白拿压缩版；导演请求新增 `causal_ledger`。这样演员不能只接最后一句话，导演也不能在后果没落地时连续换场。
    - 角色暗线：`DirectorState` 新增 `offscreen`，导演每拍可给 0–3 个没开口的角色写「这一拍做了什么 / 下一步打算」。不改变时间、地点、在场和公开账本，不写内心独白；只注入该角色本人下一次开口的提示词，其他角色看不到。导演输出 `offscreen` 数组，名字按本场真实角色过滤，最多保留 12 条。
    - 长期目标：`ActorProfile` 新增 `goal`，角色检查器新增「长期目标」输入。导演在成员列表里能看到目标；演员自己拿到「你的长期目标」提示，可以不等点名主动做事。目标为空时导演从角色描述推断短期意图，不写回角色卡。
    - 可观察性：`GET /api/groups/{group}/chats/{chat}/state` 的 `ChatStateResponse` 新增只读 `causal` 与 `offscreen`；后台「场景状态」页新增「因果链与暗线」卡片，显示最近因果、状态和每个角色的暗线。旧聊天 header 没有这些字段时按空处理，不影响分支、导出和恢复。
    - 成本：暗线复用导演调用，不新增每轮 LLM 请求；导演关闭或 economy 检查点未到时不会推进。演员只多一段很短的私有提示，不改变模型选择。
    - 验证：新增 `causal_chain_records_player_cause_and_actor_effect`、`director_prompt_and_state_carry_offscreen_beats`；`cargo test -p dimworld-api` 324 passed / 2 ignored，`cargo test --workspace` 全通过；`npm run typecheck`、`npm run build` 通过；`cargo fmt --all -- --check` 与 `cargo clippy --offline --workspace --all-targets -- -D warnings` 退出 0。
    - 生产实测：提交 `d107014` 后用干净工作树部署，真实群 `37df46b8-07a7-492a-ae4c-cfa29260b21b` / 会话 `opening` 连续跑了多轮 `/scene`。最终状态含 turn 1–5 因果和 turn 4–6 暗线；每轮 `spoke=2 failed=0`。普通群聊已接入 `SceneLedger`；单聊注入长期目标与暗线，但尚未接完整场景账本。`scene.present` 为空时改用导演在场名单兜底，后台「在场角色」不再空着。
    - 边界：当前暗线只在导演实际运行时更新；economy 模式每 4 轮才推进，不会每拍更新。单聊还没有完整因果链；旧测试会话里早期 seed 留下的错挂记录未清洗，新逻辑已阻止继续产生。

58. 2026-12-10 多人世界账本二期：角色关系、私密知识、角色计划与自主节奏：
    - 角色→角色因果边：`CausalBeat` 新增 `from` / `to` / `kind`；同一拍公开回复按相邻顺序生成最多 2 条 `reaction` 边，演员只看到与自己有关的边，导演看全量 `A → B`。旧聊天没有新字段时按空处理。
    - 知识边界：`SceneLedger` 新增 `private_facts`，从悄悄话、私聊回复和 `dimworld_earshot` 推断所有者；只有 `owners` 匹配的角色本人提示词会出现「你私下知道」，导演另有一份「只作调度、不要公开转述」的全量私密事实。
    - 角色计划状态机：`SceneLedger` 新增 `plans`，每拍从导演 `offscreen` 沉淀 `goal / current_step / blocker / status / updated_turn`；角色本人看到自己的计划，导演和后台看到全量。这是第一版，完成/失败仍由导演暗线文本驱动，没有独立事件回写。
    - 场景时间线 UI：后台「场景状态」的卡片改为「因果链 · 暗线 · 计划」，reaction 行显示 `A → B`，并新增角色当前计划列表。
    - 自主节奏与成本：每个群可在 `metadata.dimworld_director_mode` 覆盖全局 `full / economy / off`，用 `metadata.dimworld_offscreen_limit` 限制暗线条数（1–12）；导演状态里会写入 `autonomy`，提示词同步说明本群上限。默认不配置，行为与旧版一致。
    - 工程收口：`publish.ps1` 的 exe 复制改为 500ms 重试 20 次，避免停端口后 Windows 句柄未释放导致的 `file is being used by another process`；后台与主 bundle 的缓存版本升到 `20261210causal2`。群会话删除仍由 API 先清向量、再删文件，快照按设计保留；后台 `main.js` 的 TS 迁移和构建 hash 化留作独立改造，不做一次性硬迁。
    - 验证：`cargo test -p dimworld-api` 328 passed / 2 ignored，`cargo test --workspace` 通过；`cargo clippy --offline --workspace --all-targets -- -D warnings`、`cargo fmt --all -- --check`、`npm run typecheck`、`npm run build`、`node --check web/assets/dist/backstage.js` 均通过。
    - 部署与实测：源码提交 `2360832`，生产 exe sha256 `D699142A…`，`/api/health` 返回 `ok:true`。在旧测试群新建 `opening2`，设置 `dimworld_director_mode=full`、`dimworld_offscreen_limit=2` 后连跑两拍：第一拍 6.5 秒 `spoke=2 failed=0`，第二拍 11.9 秒 `spoke=3 failed=0`；`/state` 返回 `causal=2`（一条玩家因果 + 一条 `沈照微 → 周铁栓` reaction）、`offscreen=2`、`plans=2`（周铁栓、赵怀灯的计划均带目标、当前步骤和第 1 拍）。私密事实由单元测试覆盖，尚未在生产会话里构造悄悄话。

    - 上游波动：第三拍首次请求 `spoke=0 failed=2`，重试后何守拙、孙照白正常落台词，陆无咎遇到网关 `502 ECONNRESET`，该轮记为 `failed=1`；其余角色和账本不受影响。这说明失败来自模型网关连接重置，不是新账本逻辑崩溃，但“失败角色”仍会在 `scene_done` 里如实计数。

59. 2026-12-10 前端源码全面 TypeScript 化：
    - 源码迁移：`assets/backstage/main.js`、`assets/backstage/core.js`、`assets/viewport.js`、`assets/browser-embed.js`、`assets/backstage-redirect.js` 全部改为 `.ts`；`assets/` 下（不含 `dist/`）已经没有 `.js` 源文件。
    - 构建方式：`build-bundles.ps1` 新增 `assets/backstage/main.ts` 入口，打成自包含的 `assets/dist/backstage.js`；`core.ts` 直接从 `../shared.ts` / `../sse.ts` 复用，不再依赖运行时 `core.js`。三个早期小脚本也分别构建为 `dist/viewport.js`、`dist/browser-embed.js`、`dist/backstage-redirect.js`，HTML 改为引用构建产物。
    - 类型收口：后台入口补了 `RequestInit`、`Promise<HTMLImageElement>`、`File | null`、`mountBackstage` 选项等边界类型；`npm run typecheck` 不再报错，且没有用 `@ts-nocheck` 绕过。
    - 缓存入口：后台动态 import 改为 `../dist/backstage.js?v=20261210ts1`，主包版本同步升到 `20261210ts1`。
    - 验证：`npm run typecheck`、`npm run build` 通过；`node --check` 检查 `dist/backstage.js` / `dist/viewport.js` / `dist/browser-embed.js` / `dist/backstage-redirect.js` / `dist/app.bundle.js` 全部通过。浏览器实测：主工作台正常加载；“后台 → 场景状态 → opening2”能看到因果链、暗线和 4 条角色计划；`backstage.html#admin/scene` 正确重定向；`browser.html?embed=1` 正确加上 `browser-embed` 类。控制台只有模型目录 502 的既有告警，没有前端模块解析错误。
    - 部署：源码提交 `83e0427`，生产 `/api/health` 返回 `ok:true`，manifest 指向该提交。
    - 边界：`assets/dist/*.js` 是浏览器必须加载的构建产物，不能删除；`tools/*.mjs` 和 `tests/*.mjs` 仍是 Node 直跑脚本，不属于前端运行时源码。构建 hash 仍是手写版本号，后续可改成构建时注入。

60. 2026-12-10 TypeScript 严格门禁与存量 any 盘点：
    - 配置收紧：`web/tsconfig.json` 改为 `strict: true`、`allowJs: false`、`include` 只收 `assets/**/*.ts`；前端源码不再允许 `.js` 混入类型检查。
    - 错误面：全开 strict 后首轮 1330 个错误，主要是无类型参数、`null` 初始化变量和动态 JSON 状态；逐项处理后 `npm run typecheck` 为 0 错误。
    - 处理方式：基础状态、面板状态、权限预设、模型/推理标签、音频 session、SSE、图片引用等改成了明确类型；旧后台和动态 API 记录保留显式 `any`，不再让编译器隐式推断。
    - 现状边界：显式 `any` 仍有约 1531 处，集中在 `backstage/main.ts`、`app/creator.ts`、`agent.ts`、`app/scenes.ts` 等大模块；这次完成的是“strict 门禁 + 隐式 any 清零”，不是“所有 any 清零”。下一步应按模块把动态 JSON 收成接口。
    - 单测：`tests/*.test.mjs` 的导入从旧 `.js` 改为 `.ts`，用 `node --experimental-strip-types --test tests/*.test.mjs` 跑，3 个测试全过。
    - 构建：`npm run typecheck` 与 `npm run build` 通过；缓存版本升到 `20261210strict1`。

61. 2026-12-11 项目值守第一版（通用 + 编程任务的只读闭环）：
    - 职责边界：新增 `crates/dimworld-api/src/agent/watch.rs`，把“常驻 Agent”从聊天旁路的事件检查器推进成独立项目任务队列；不绑 `actor_id` / `chat_id` / `role`，不读角色卡、世界书、剧情记忆，不进角色选择器。角色 Agent 演戏、事件 Agent 当场记、项目值守干活，三者共用 run 循环和工具层，不共用身份与上下文。
    - 任务与接口：`WatchTask` / `WatchTaskSummary`，状态 `queued/running/completed/failed/cancelled`；`watch-tasks.json` 临时文件 + rename 落盘，最多 50 个未完成任务，goal 最多 8000 字，单 worker 串行；服务重启把遗留 `running` 重新排队，用户取消是终态。四个 API：列表、详情、创建、取消；返回 `workspace` 与 `read_only`。
    - 只读画像：`AgentToolProfile::Watch` 只允许 `file.list/read/glob/grep`、`code.search/index`、`git.status/diff/log`、`web.search/fetch`、`observation.read`；禁止 `file.write/edit/patch/rollback/delete/move`、`shell.run`、`test.run`、`code.diagnostics`、`memory.write`、`worldbook.patch`，并拒绝不在内建清单里的动态/MCP 工具（其他画像仍保留宿主注入工具）。运行预算 12 步 / 16 次工具；`max_output_tokens=4096`，并在 `prepare_run` 里把配额估算按该值计算。
    - 规划器修复：`LayeredPlanner` 遇到原生工具协议的空决策、坏参数等任何错误时关闭 native、撤回预览并回退 JSON 决策协议；新增 `layered_planner_falls_back_to_json_after_empty_native_decision`。这解决 Hy4 Flash 工具结果回填后偶发空内容导致整个 run 判死的问题。
    - 后端验证：`cargo test --offline -p dimworld-api watch` 4 passed；`cargo test --offline -p dimworld-api profile` 3 passed；`cargo test --offline -p dimworld-agent layered_planner` 4 passed。`watch.rs` 覆盖任务创建/列表/详情/取消、取消后 worker 不覆盖、重启重新排队、goal/任务数量边界、只读工具画像。
    - 真实运行（8015 调试服务，数据目录 `.tmp-watch-data`）：成功任务 `01063f1a-48d5-48f5-9261-b7038a3dc180`（run `c412e946-0542-4e5d-a955-789681ef1116`），目标为只读 `web/assets/agent-watch.ts` 并列出项目值守 API 路径与行号；6 步、5 次工具、prompt 58369、completion 1062、状态 `completed`，回答列出列表/详情/创建/取消 4 条路径（行 357/393/436/458），并诚实标注 393 行是推断、文件被截断。此前 4 个失败任务保留为调试数据，不作为生产数据。
    - 前端：新增 `web/assets/agent-watch.ts`；`agent.ts` 引入并在 `init()` 调用 `initAgentWatch()`；`agent.html` 增加侧栏入口与完整 `#watchDialog`；`human.css` 增加暖纸样式。前端支持列表/详情/创建/取消/刷新/复制结论、3 秒轮询、`Ctrl/Cmd+Enter`、ESC/遮罩关闭、状态徽标、运行轨迹、只读脚注。
    - 前端修复：`<dialog>` 原有 `.agent-dialog` 宽度 760px 会把 1100px 卡片裁掉，改为 `.watch-dialog` 自身宽 `min(1100px, calc(100vw - 32px))`、卡片 `width:100%`、高 `min(760px, calc(100vh - 72px))`；移动端单栏队列 140px 起、详情占剩余高度，并保留底部“只读 · 不修改项目”。结论从原始 `pre-wrap` 文本改为安全 Markdown 子集渲染，表格不再暴露 `##`、`**` 和竖线原文。
    - 真实 UI 验收：用 Chrome CDP 直接执行 DOM 点击，确认入口 `#agentWatchBtn` 可打开弹窗；创建任务 `cda96139-1d70-44fb-ab49-36108ec5230b` 经页面按钮进入 `调查中`，worker 完成后详情显示“存在。工作区根目录下存在 `README.md` 文件。”；另创建任务后点“取消任务”，状态变 `已取消`、详情显示“用户取消了任务”；桌面 1100×732、390×760 单栏均无横向溢出。`npm run typecheck` 0 错误，`build-bundles.ps1` 通过，最终资源版本 `20261211watch3` / `20261211human20`。
    - 全量门禁：`cargo fmt --all -- --check`、`cargo clippy --offline --workspace --all-targets -- -D warnings`、`cargo test --offline --workspace` 全部退出 0；34 个测试套件合计 587 passed、0 failed、5 ignored（5 个为手动联网/真实环境测试）。`node --experimental-strip-types --test tests/*.test.mjs` 3 passed。
    - 生产部署：源码提交 `f0ce2714a0e073f11f21984ee2486139a43b1179`（含 Watch 画像拒绝动态/MCP 工具的收紧），发布产物 `E:\cysj-target-perf\release\dimworld-cli.exe` 的 SHA256 为 `A382F926B79B27C85B3CF5B4A68D77DA6AA8EDC2ABCCE7345A39500BA7D75C67`，web 81 个文件；8014 以 PID 7740 重启，`/api/health` 返回 `ok:true`，`/api/agent/watch/tasks` 返回 `read_only:true`、`workspace:E:\GitHub\CYSJ-source`、空任务列表；浏览器打开 `http://127.0.0.1:8014/agent.html` 能看到“项目值守 只读”入口、空队列和“选一个任务，查看结论、证据和运行轨迹”的空状态，资源版本为 `20261211watch3` / `20261211human20`。
    - 当前边界：写权限仍未开启，没有审批项；不绑定角色卡、世界书、剧情记忆；`examples/embed` 只构造 `ApiState.watch`，未启动 worker。

62. 2026-12-11 项目值守第二版（可写任务与逐次审批）：
    - 任务模式：`WatchTask` 增加 `mode: read|write`，旧 `watch-tasks.json` 缺省按 `read` 读取；创建请求接受 `{goal, mode}`，列表返回 `modes:[read,write]`、`read_only:false`、`write_approval:true`，详情返回 `approvals`。
    - 可写画像：`AgentToolProfile::WatchWrite` 在只读清单上增加 `file.write/edit/patch/rollback/delete/move`、`code.diagnostics`、`shell.run`、`test.run`；仍拒绝 `memory.write`、`worldbook.patch` 和动态/MCP 工具。可写预算 18 步 / 24 次工具，只读仍为 12 / 16。
    - 审批链路：可写任务 `prepare_run(..., interactive_approval=true)` 挂 `HttpApprovalGate`，运行层对每个 `ToolPermission::Write` 工具挂起；详情轮询直接读 `AgentApprovalHub` 的待审批列表，前端用通用 `POST /api/agent/runs/{run_id}/approvals/{approval_id}` 批准/拒绝。`AgentRuntime` 新增 `with_stop_on_denied`，项目值守拒绝后立即以 `Failed` 停止，避免模型反复请求同一写动作。
    - 后端验证：`cargo test --offline -p dimworld-api` 335 passed；`cargo test --offline -p dimworld-agent` 53+9+1+2+1+2 passed；新增 `stop_on_denied_halts_before_the_model_can_retry`。`cargo fmt --all -- --check`、`cargo clippy --offline --workspace --all-targets -- -D warnings`、`cargo test --offline --workspace` 全部退出 0（591 passed / 5 ignored）。
    - 真实审批验收（8015 调试服务 + 本地确定性 OpenAI 兼容替身，模型不会真的写文件）：创建 `mode:"write"` 任务后详情出现 `file.write` 待审批项，批准前目标文件不存在；批准后文件写入 `approved`、run 2 步完成、`tool_calls=1`。第二个可写任务拒绝后 run 状态 `failed`、错误“工具 file.write 被人工拒绝，任务已停止”，不再产生第二次审批，目标文件不存在。替换模型只是为了让验收可重复，不把替身输出当成真实模型记录。
    - 前端：入口改为“项目值守 审批”，新建区增加只读/可写切换和动态提示；列表/详情显示模式徽标；详情顶部显示“等待你的批准”卡，卡内先放批准/拒绝按钮、再放 JSON 参数；移动端首次出现审批自动滚到审批卡；运行中/完成/失败状态与底部脚注按模式动态更新。`npm run typecheck` 0 错误，`build-bundles.ps1` 通过，资源版本 `20261211watch4` / `20261211human21`。
    - 真实 UI 验收：桌面 1440×900 下可写模式显示“可写 · 逐次审批”，待审批卡按钮可见；点“批准”后任务 `completed`，点“拒绝”后任务 `failed` 且无第二次审批；移动端 390×760 打开可写任务会自动滚到审批卡，无横向溢出。截图保存在 `.tmp-watch-data/watch-write-mode.png`、`watch-approval-pending4.png`、`watch-approval-approved.png`、`watch-write-mobile4.png`。
    - 提交：`87744ab399cd8b5adcdb4b993df92d2c38624634`（feat(agent): 项目值守支持可写任务与逐次审批）。
    - 部署：生产 `8014` 已由 `tools/publish.ps1` 更新到 `87744ab`，二进制 SHA256 `3926C93189ADC8754D62C353AC241CEF0CA259DA21F37D4AA4DC3B274C3AA3EA`，PID `29836`；`/api/health` 返回 `ok:true`，`/api/agent/watch/tasks` 返回 `read_only:false`、`write_approval:true`、`modes:["read","write"]`，页面资源 `20261211watch4` / `20261211human21`。生产为空队列，没有塞演示任务。
    - 边界：本轮仍不自动提交 Git、不自动部署、不允许审批记忆化；审批等待超时仍按运行 deadline（约 300 秒）以 `Timeout` 失败；`examples/embed` 仍未启动 watch worker。

63. 2026-12-11 项目值守第三版（右侧常驻协作栏、现场上下文与审批预览）：
    - 形态：移除 `#watchDialog` 的模态 `<dialog>` 与遮罩，改为 `.agent-body` 内第三列 `<aside id="watchDialog" class="watch-dialog agent-watch-dock">`；桌面 `248px minmax(0,1fr) min(clamp(380px,31vw,440px),38vw)`，浏览器栏同时打开时四列；`max-width:1200px` 固定右侧抽屉，`max-width:760px` 全宽覆盖。主界面不再被阻塞，值守栏可随时收起。
    - 信息架构：值守头部压缩为 `PROJECT WATCH` + 标题 + 状态徽标；新增“现在 / 任务”页签。“现在”显示当前页面、地址、上一步点击和“我卡住了，帮我看”；“任务”显示新建、队列和详情。任务选中后切换为 master-detail：隐藏新建和队列，详情占满整栏，左上角“返回任务队列”。
    - 现场上下文：`WatchTask.context` 最多 4000 字；前端 `captureContextRows()` 采集页面标题、地址、当前 dialog 标题、激活面板、焦点控件标签和值、可见错误、上一步点击。密码、token、密钥、授权码字段值显示“（已隐藏）”，只读字段不采集；只在打开/刷新“现在”页或点“我卡住了”时生成，不做持续监视。`run_task` 把现场追加到用户目标后，并要求模型“现场没有提供的状态不要臆测”。
    - 求助流程：`askForHelp()` 要求用户先用一句话描述卡点，创建只读任务并携带现场；成功后自动切到“任务”页选中该任务。实测点击后任务进入队列，详情显示“随任务带来的界面现场”，完成后结论会引用现场而不是只给通用建议。
    - 审批预览：`approval_preview()` 在 `get_task` 返回审批项时实时计算，不落盘、不写文件。`file.write` 覆盖时给旧/新行级 diff，追加显示 `+` 行，新文件标记“新建文件”；`file.edit` 计算匹配次数并按 `replace_all` 生成替换后 diff；`file.patch` 展示 patch 文本；删除/移动/回滚展示目标和风险；`shell.run` / `test.run` 展示命令、cwd、timeout。行级 diff 使用 600 行内 LCS，预览上限 14,000 字符。
    - 前端审批卡：先给“批准一次 / 拒绝并停止”，再给工具、路径、headline、diff 和原始参数折叠；diff 按 `+/-/@@/上下文` 着色。拒绝 toast 修正为“已拒绝，任务已停止”，与后端 refusal 即失败一致。
    - 真实 UI 验收：桌面 1440×804 下右栏在主界面右侧，审批卡完整显示“覆盖写入 + diff + 批准/拒绝”，批准后任务 2 步完成；拒绝后任务 `failed`，错误“工具 file.write 被人工拒绝，任务已停止”，无第二次审批。1100×800 为固定右侧抽屉，390×760 为全宽栏；浏览器与值守同时打开时四列并存。资源版本 `20261211watch7` / `20261211human23`。
    - 构建门禁：`cargo fmt --all`、`cargo clippy --offline --workspace --all-targets -- -D warnings`、`cargo test --offline --workspace` 通过（591 passed / 5 ignored）；`npm run typecheck` 0 错误，`build-bundles.ps1` 通过。
    - 提交：`9cba2101fef80c6ed8c46fd6755d5adb22ddf76a`（feat(agent): 项目值守改为右侧常驻栏并补审批预览）。
    - 部署：`tools/publish.ps1` 构建 release 并更新生产 8014，二进制 SHA256 `30069818557CB75BB93BA26B8DAB59913B2568C7AF2102884294B968C2D69AA7`，PID `24500`；`/api/health` 返回 `ok:true`，`/api/agent/watch/tasks` 返回 `read_only:false`、`write_approval:true`、`modes:["read","write"]`、空任务列表；生产页面资源 `20261211watch7` / `20261211human23`，右栏与主界面并排，未向生产塞演示任务。
    - 边界：本轮仍是“现场快照 + 判断卡点 + 指引”，不替用户自动点击主界面；审批预览是只读估算，不是 dry-run；审批超时仍按运行 deadline；`examples/embed` 仍未启动 watch worker。


64. 2026-12-11 项目值守自动批准与权限记忆：
    - 自动批准：右侧值守栏“任务”页签行新增 `自动批准：关/开` 开关；开启后，值守的 `file.write/edit/patch/delete/move`、`shell.run`、`test.run` 等写/执行动作不再逐次弹“批准一次”，由前端按现有审批 API 逐个放行；关闭后恢复逐次确认。开关状态写入 `localStorage` 的 `dimworld.watch.autoApprove`，刷新后保留。
    - 交互细节：等待中的审批卡在自动批准开启时显示“自动批准已开启，正在放行这个动作…”；详情徽标从“可写 · 逐次审批”变为“可写 · 自动批准”；底栏说明和值守状态同步。自动批准 API 失败时自动切回逐次确认并提示，避免卡在“正在放行”。
    - 权限记忆：Agent 输入框下方的权限预设（只读/标准/全部能力）选择写入 `localStorage` 的 `dimworld.agent.permissionMode`，`init()` 时恢复上次选择；没有保存过时仍回退到“标准”。这样用户选过一次“全部能力”后，不再每次刷新都回到“标准”。
    - 安全边界：自动批准只在当前页面打开时生效；关闭页面后，新的写/执行动作仍会在后端挂起等待批准。它不改变后端 `HttpApprovalGate`，也不把审批结果持久化为“永久信任”；用户随时可点开关恢复逐次确认。
    - 验证：`npm run typecheck` 0 错误，`build-bundles.ps1` 通过。Chrome CDP 实测：在审批卡显示“批准一次 / 拒绝并停止”时点“自动批准：开”，任务从 `running` 变为 `completed`，2 步、1 次工具、无审批残留；关闭自动批准创建可写任务仍会出现审批卡。权限选“全部能力”后重载，摘要仍为“全部能力 · 48/48 工具 · 全部工具”，`localStorage` 值为 `full`。
    - 提交：`387a541a5029f19ad3d5007d8b3db463ddf646ab`（feat(agent): 项目值守支持自动批准并记住权限模式）。
    - 部署：`tools/publish.ps1 -SkipBuild -TargetDir D:\hearth-target` 完成生产部署，源码提交 `49114d0dac5d5f2cf7a7b936c3cbd941f7b68aa1`，二进制 SHA256 `B1E8A796177727F3486BF1FCD15BB93F6E619BBF964A736D4A4F09C365501F8A`，PID `26472`；web 81 个文件，资源版本 `20261211watch8` / `20261211human24`；`/api/health` 返回 `ok:true`，`/api/agent/watch/tasks` 返回 `read_only:false`、`write_approval:true`、空队列。页面可见“自动批准：关”开关，桌面与 390×760 移动端均无横向溢出。

65. 2026-12-11 四套二次元主题与顶栏选择器：
    - 根因：`index.html` / `agent.html` / `browser.html` 的 body 一直写 `theme-anime human`，而 `human.css` 里 1342 条 `body.theme-anime.human` 规则把 `anime.css` 的霓虹色完全覆盖成暖纸；`theme-anime` 只是名不副实的类名，页面实际一直是暖纸风。
    - 版式基座：把 `human.css` 的 1342 条选择器改为 `body.human[data-theme]`，让阅读版成为四套主题共用骨架；新增 `--paper/--ink/--wine/--gold/--forest` 等语义色和 `--*-rgb` 分量，硬编码的浅色表面、错误色、输入底色、头像底和侧栏文字 token 化。`human.bundle.css` 从 196KB 回落到 145.2KB，接近改造前 142KB。
    - 四套主题：`sakura` 樱花日和（奶油纸 / 樱粉 / 墨紫，默认）、`sky` 青空教室（雾蓝纸 / 海蓝 / 暖金）、`night` 星夜放映（夜墨 / 旧玫瑰 / 星金，暗色）、`paper` 暖纸剧场（米纸 / 酒红 / 森林绿）。标题继续用宋体、正文无衬线；酒红只做动作和选中，暖金只做小标签。
    - 选择器：新增 `web/assets/theme.ts`，在 `.topbar-actions` 最前面注入“主题”按钮与菜单，支持点击、方向键、Esc、外点关闭和跨标签 `storage` 同步；localStorage key 为 `dimworld.theme`。`theme-boot.ts` 在 body 开头、正文解析前恢复主题，避免首屏先闪默认色。
    - 视觉细节：侧栏加入半调网点与金色柔光，Agent 徽标改硬边偏移投影和不对称圆角，输入框加纸面硬投影，空态右侧加大号浅色“01”页码；浏览器页把纸面装饰压到 0.24 透明度并关闭大柔光圈。
    - 验证：`npm run typecheck` 0 错误，`build-bundles.ps1` 通过；Chrome 截图确认四主题桌面 1440×900、1024×768、768×900 和 390×760 移动端均无横向溢出；点击“星夜放映”后 `data-theme=night`、localStorage=`night`、选中项与背景正确，刷新后仍保持。
    - 部署：源码提交 `c162d3dd010c5d7dc73f499851c6dfc8d44a80ad`，生产 web 86 个文件，资源版本统一为 `20261211theme1`；生产 PID `29780`，`/api/health` 返回 `ok:true`，`/api/agent/watch/tasks` 仍为 `read_only:false`、`write_approval:true`、空队列；生产页实测 `theme=sakura`、主题选择器存在、390px 无横向溢出，点击夜间主题并刷新后保持。
    - 边界：本轮只改前端 CSS / TS / HTML 与构建脚本，不改后端、不迁移数据；`anime.css` 仍被打进 base bundle，但 body 不再带 `theme-anime`，当前完全休眠。

66. 2026-12-11 主题第二版：从“四套换色”改成“四套 CSS 场景”：
    - 判断：第一版四套主题共用同一张空态版式，只换纸色、点缀和阴影，实际仍像同一个后台换了四种底色；这轮不再做色板微调，改为让每套主题有自己的场景、版式性格和小部件。
    - 场景底图：全部用 CSS 渐变、重复渐变和遮罩绘制，不引入图片。`sakura` 是右上日轮、漫画集中线和散落花瓣；`sky` 是教室窗格、云团和斜进来的日光；`night` 是星点、月亮、放映光和月晕；`paper` 是两侧幕布、头顶脚灯和纸纹。底图在内容区用遮罩淡出，避免压住正文。
    - 版式与部件：主舞台和 Agent 空态都加主题字（花 / 空 / 夜 / 幕）；空态建议从透明列表改成带编号的纸片/玻璃片网格；输入框、消息卡、侧栏、品牌章和主题菜单分别改变圆角、边框、阴影和排印。四套主题的 `--radius-s/m/l` 也不同（樱花 10/14/22、青空 4/6/8、星夜 2/6/10、暖纸 3/8/12），形状不只是换颜色。
    - 主舞台：`.main` 从实色纸改为半透明纸面，让场景从纸背后透出，同时保留正文对比度；舞台空态也有主题字和边框。
    - 主题菜单：标题改为“换一张舞台 / SCENE”，四个色片改成四张迷你场景；夜间菜单改为深色纸面，不再出现浅色弹窗。
    - 验证：`npm run typecheck` 0 错误，`build-bundles.ps1` 通过；四主题 1440×900、1024×768、390×760 截图无横向溢出；主题点击后 `data-theme`、`localStorage`、选中项和背景一致，刷新后保持；浏览器页和舞台页均检查过。
    - 部署：源码提交 `b4bd9aaa7a57ee55893f8fecaac963a64369dcdd`（feat(web): rebuild themes as CSS scenes），生产 web 86 个文件，资源版本统一升到 `20261211theme2`，二进制 SHA256 仍为 `B1E8A796177727F3486BF1FCD15BB93F6E619BBF964A736D4A4F09C365501F8A`；生产 PID `37312`，`/api/health` 返回 `ok:true`，`/api/agent/watch/tasks` 仍为 `read_only:false`、`write_approval:true`、空队列。生产页实测星夜舞台、Agent 页和移动端均显示第二轮场景主题，不再是第一轮的单纯换色。
    - 边界：仍然是纯前端主题层，不改后端和数据；主题底图是 CSS 装饰，不承担信息表达，正文仍使用高对比墨色。

67. 2026-12-11 主题第三版：从“场景换色”改成“二次元游戏界面”：
    - 判断：第二版虽然有日轮、窗格、星夜和幕布，但空态仍是一张横向白卡，信息密度、排印层级和小部件都更像后台；这轮不再加渐变，而是按二次元游戏 UI 的共同语言重做骨架。参考方向集中在高饱和场景底、玻璃章节卡、深色描边、大号章节数字、英文微标签、场景化菜单和视觉小说式台词窗，不引入角色立绘或生成图片。
    - 视觉系统：`themes.css` 末尾追加第三轮覆盖层，新增 `--anime-accent / --anime-accent-2 / --anime-panel / --anime-card / --anime-outline / --anime-shadow / --anime-glow` 等变量；四套主题分别使用樱粉+夕橙、青蓝+暖黄、星紫+青蓝、酒红+暖金。背景改为真正的场景：樱花夕照与日轮、教室窗格与云团、星海月晕与极光、酒红幕布与脚灯；统一修正 `body::before` 的 `background-size` / `repeat`，避免星夜月亮被平铺成一排。
    - Agent 空态：`.thread-empty` 变成章节卡，2px 深色描边、3px 强调色顶边、`8px 26px 26px 26px` 不对称圆角、硬偏移阴影、玻璃底；右上角放巨大 `01–04`，右侧竖排 `SAKURA DAYS / AOZORA CLASS / STARLIGHT / PAPER STAGE`，左上角六边形“次”徽章和 `SCENE 01` 胶囊标签。标题放大到 `clamp(34px, 4vw, 48px)`，下方加斜切双色渐变条。
    - 建议卡：从分隔表改成带编号的卡片网格；桌面 1440 使用 4 列，第五张“搜索公开资料”横跨整行作为横向动作条；1200 以下回退 2 列，720 以下单列。卡片保留 2px 深色描边、不对称圆角、右下编号章，hover 上浮并出现硬偏移彩色阴影。
    - 其他部件：顶栏改玻璃条和双色渐变底线；品牌章改六边形渐变徽章；主题按钮改白色玻璃胶囊；主题菜单改成 320px 的“选择场景 / SELECT SCENE”卡，每个主题一张 62×46 迷你场景色片和 `01–04` 编号；Agent 侧栏改深色渐变、左侧强调色竖线和右上圆环；输入框、发送按钮、Agent 消息气泡和舞台台词窗统一成游戏 UI 的圆角/描边/光圈。主舞台空态也从横向白卡改成 640×356 的视觉小说式章节封面：中文标题、`STAGE 01`、`SELECT A SCENE`、居中的导入角色卡按钮和右上大号场景数字；1024×768 / 低高度窗口自动压缩为 280px 高，避免被底部输入框截断。
    - 移动端修复：第三轮首次截图发现 390×760 下 Agent 空态被推到页面下方、标题和建议列表被输入框遮住。根因是主题层给 `.agent-sidebar` 加了 `position:relative`，覆盖了 `agent.css` 在 ≤900px 的 `position:absolute` 抽屉规则，侧栏因此重新占据 grid 第一行 367px。改为只在 `min-width:901px` 给侧栏 `position:relative`，移动端恢复绝对定位；修复后 390×760 的 `.agent-main` 从 y=425 回到 y=58，内容区高度 702px，空态从 y=154 开始，无横向溢出。
    - 验证：`npm run typecheck` 0 错误，`build-bundles.ps1` 通过，3 个 Node 测试通过；1440×900 四主题与主题菜单、1024×768 星夜、390×760 四主题和移动端菜单均已截图检查；主题点击后 `data-theme=night`、`localStorage=night`、菜单关闭、刷新后保持。主舞台 1440×900 和 1024×768 均确认空态卡完整显示，1024 下按钮不被输入框遮挡；390×760 无横向溢出。资源版本最终升到 `20261211theme4`。
    - 部署：源码提交 `b4a4efc6dcad5a81803eefc9ce5ad0783bde9104`（feat(web): make stage empty state a chapter cover），生产 8014 由 `tools/publish.ps1 -SkipBuild` 更新，web 86 个文件，二进制 SHA256 仍为 `B1E8A796177727F3486BF1FCD15BB93F6E619BBF964A736D4A4F09C365501F8A`，生产 PID `30596`，部署仓库提交 `cb80269`；`/api/health` 返回 `ok:true`，项目值守接口保持 `read_only:false`、`write_approval:true`、空队列。生产页面资源版本为 `20261211theme4`，Agent 空态、主题菜单和主舞台章节封面均已上线。
    - 边界：仍是纯前端 CSS / TS 主题层，不改后端、数据或权限；没有引入图片或角色立绘；主题底图只承担氛围，正文保持高对比；移动端章节卡内容超过一屏时使用内部滚动，不把输入框顶出视口。

68. 2026-12-11 主题第四版：保留四套场景，再加三套完全不同的美术语言：
    - 判断：第三版已经解决了“像后台”的问题，但四套仍然共享同一套章节卡骨架，只是场景、色相和强调色不同。用户要求“创意一些，各种风都可以走”，因此这轮不再微调原四套，而是新增三套从构图、边框、字体气质到小部件都不同的实验主题，总数变成 7 套；仍然不生成图片，全部用 CSS 完成。
    - 05 赛博终端：深黑底 + 透视网格 + 扫描线覆盖，青色 `#00e5ff` 与品红 `#ff2d95` 双霓虹；顶栏、侧栏、章节卡、建议卡、输入框都改成切角矩形（`clip-path`），标题与编号改用无衬线宽字距，章节卡内加入 `CYBER // NEON`、`NODE 05` 等 HUD 微标签；发送按钮和第五张建议卡使用霓虹渐变，整体是终端 / HUD 气质。
    - 06 黑白漫画：暖白纸 + 网点 + 放射状速度线，纯黑 3–4px 实线边框、零圆角、硬偏移黑色投影；标题改用重宋体，章节数字做成红色描边空心字，红色只做印章式点色（编号、发送、阴影、选中）；第五张“搜索公开资料”反转成黑底白字。主题菜单也是白纸黑框，选中项反黑并加红色偏移阴影，整体像漫画分镜格。
    - 07 浮世绘：深蓝墨底 + 青海波纹样 + 右上金箔日轮，金色 `#e0b15f` 与青蓝 `#74c9d8`；章节卡、输入框和按钮回到 1–2px 细金边、双线内框和小圆角，标题用宋体，编号用金色描边；章节标签改成 `UKIYO / WAVE`、`WAVE 07`，输入框和发送按钮用金箔渐变，整体是蓝墨金箔的浮世绘屏风气质。
    - 主题系统：`theme.ts` 的 `THEMES` 增加 `cyber / manga / ukiyo`，编号 `05–07`；`theme-boot.ts` 的 `ids` 同步为 7 个，保证刷新后新主题不会被重置成樱花。主题菜单仍为“选择场景 / SELECT SCENE”，7 项在 1440×900 下高 533px、最后一项底部 579px、菜单底部 590px，完整可见；菜单增加 `max-height: min(72vh, 640px)` 和内部滚动，低高度窗口和 390px 移动端可滚动查看全部 7 项。
    - 主舞台补全：主舞台与 Agent 工作台是两套输入结构。Agent 用 `.agent-composer-box / .agent-send-btn`，主舞台用 `.composer / .send-btn / .composer::before / .empty-action`，且后者被 `.app:not(.is-read)` 和 `#messages .empty-state` 的高优先级规则覆盖。这轮分别按主题补齐主舞台的输入框、发送按钮、`PANEL / INPUT / UKIYO` 标签和“导入角色卡”按钮，避免出现“Agent 页已经是新主题、舞台页输入区还是暖纸色”的半套效果。
    - 验证：`npm run typecheck` 0 错误，`build-bundles.ps1` 通过，3 个 Node 测试通过；1440×900 的 cyber / manga / ukiyo Agent 页、主舞台、主题菜单，1024×768 的 cyber，390×760 的三套移动端和漫画菜单均已截图检查，均无横向溢出；逐项点击 7 个主题后 `data-theme`、`localStorage`、选中项和背景一致，刷新后保持 `ukiyo`；主题菜单 `count=7`、`scrollHeight=533`、`lastBottom=579`，没有截断。旧的四套主题（以 night 为例）回归截图正常。
    - 部署：源码提交 `6d56c9fa36ff6d3a73995d27b843b7350a2ca83f`（feat(web): add cyber, manga and ukiyo themes），生产 8014 由 `tools/publish.ps1 -SkipBuild` 更新，web 86 个文件，资源版本升到 `20261211theme5`，二进制 SHA256 仍为 `B1E8A796177727F3486BF1FCD15BB93F6E619BBF964A736D4A4F09C365501F8A`；生产 PID `24696`，部署仓库提交 `2508a13`；`/api/health` 返回 `ok:true`，项目值守接口保持 `read_only:false`、`write_approval:true`、空队列。生产页已实测 cyber / manga / ukiyo 和 7 项主题菜单。
    - 边界：仍是纯前端 CSS / TS 主题层，不改后端、数据或权限；没有引入图片或角色立绘；七套主题共用同一份 HTML 语义和交互，主题只改变视觉层；低高度窗口主题菜单使用内部滚动；新增主题不改变默认 `sakura` 和已有用户的 `localStorage` 主题选择。
