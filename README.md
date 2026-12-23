# 次元世界（CYSJ）

本地优先的 AI 角色扮演与创作工作台。后端是 Rust + Axum，前端是无框架的原生 ES Module；单聊、群聊、世界书、长期记忆、向量召回、场景时间轴、Agent 工作台和后台管理都在同一个进程里。数据落在本地目录，会话正文默认存进内嵌 SQLite 消息库（`--no-messages-db` 可退回 JSONL）。

当前定位是**单用户、单实例**：一个 `dimworld-cli` 进程、一个数据目录、一个访问令牌，所有内容都保存在自己的机器上。

> 第一次使用、想看每项功能从哪里进、按什么顺序操作：先读 [`docs/使用说明.md`](docs/使用说明.md)。主舞台右上角「更多 → 开演指南」给三步上手路径，「更多 → 能力速览」把群聊、示例世界、小说导入、世界书、表情、幕间和本地数据收成可直接点开的入口。本文是项目概览与开发入口。

## 界面预览

主舞台：左侧场景与人物，中间是紧凑列表式对话（用户消息靠右、思考过程可展开），右侧常驻助手；顶栏可切阅读设置，输入区可选择场景、模型、思路强度与语音。

![主舞台](docs/screenshots/stage.png)

示例世界与模板库：8 套完整示例世界可一键载入为世界书、角色卡、开荒剧团与开场白；8 个题材模板可直接套进设定师。全部素材在本机，不经过云端。

![示例世界与模板库](docs/screenshots/starter-library.png)

阅读设置：字号、行距与版心宽度随选随生效，只保存在本机浏览器。

![阅读设置](docs/screenshots/reading-settings.png)

本地数据 · 世界包：把一个世界的世界书、绑定角色卡与群像设定打成一包迁移；换机整库迁移仍用备份与恢复。

![本地数据 · 世界包](docs/screenshots/data-worldpack.png)

后台 · 世界书：世界通用资料、题材与自定义字段、条目 JSON。

![后台 · 世界书](docs/screenshots/backstage-worlds.png)

后台 · 世界书一致性检查：空条目、重复与互相包含的触发词、疑似矛盾的条目会分级列出并附证据。

![后台 · 一致性检查](docs/screenshots/backstage-consistency.png)

后台 · 角色：角色设定、模型覆盖，以及立绘与记忆页签。

![后台 · 角色](docs/screenshots/backstage-characters.png)

## 1. 能力概览

- **模型与上下文**：支持多服务商与模型目录，自动读取上游模型列表和上下文窗口；聊天框与后台都可选择模型，角色可单独覆盖模型和思路强度。群聊按角色各自的模型与思路强度生成，并保留工具轮的思考过程。
- **单聊 / 群聊**：角色卡导入、会话分支、滑动重生成、群成员发言策略、悄悄话与在场过滤；对话区采用紧凑列表模式，长对话更易读。
- **示例世界与模板库**：仓库内置 8 套可完整开演的示例世界（勇者、现代、二次元、修仙、武侠、民国、科幻、怪谈），每套含 13 条世界书、3 位角色和带开场白的开荒剧团；从「更多 → 能力速览」「示例世界与模板库」或设定师模板区载入后直接进入场景，不消耗模型额度。另有 8 个一句话题材模板，填入设定师成团输入框后可改再生成；8 套示例包由 `tools/build-starter-pack-assets.ps1` 从 `content/starter-packs` 生成到 `web/assets/starter-packs/`。
- **阅读设置**：顶栏「Aa」可调正文字号（小 / 中 / 大）、行距（紧 / 适中 / 松）和版心宽度（聚焦 / 舒适 / 铺满），即时作用于消息气泡并只记在浏览器 localStorage，可一键恢复默认。
- **本地数据与世界包**：顶栏「更多 → 数据管理」显示本机数据目录并可复制；「世界包」把一个世界的世界书、绑定角色卡与群像设定导出为版本化 JSON（`cysj-world-package` v1，不含聊天记录），导入时自动换新世界名、按 id/姓名复用已有角色、群像重名自动加后缀，不覆盖现有数据。整库备份/恢复与单文件导出仍在同一弹窗。
- **世界书**：关键词/常量触发、递归扫描、位置注入、角色内嵌世界书；世界资料提供通用字段与自定义字段，题材不限，方便为不同故事补全设定。后台世界书页的「一致性检查」只读核对空正文/空触发词、重复与互相包含的触发词、高度相似或疑似矛盾的条目、角色缺口和活跃记忆冲突，结果分级并附证据。
- **记忆**：长期记忆增删改查、作用域隔离（global / character / chat / group / member / world）、抽取、摘要、向量召回、后台治理。聊天向量命中会折算成语义分数并与关键词命中合并去重（保留「+语义」标记）；当前角色视角在相近分数带内小幅加分，同一主体/类型的较新近似事实会压制旧事实。
- **关系与群像调度**：手动保存、场景自动推断、记忆抽取三条路径统一记录关系变化（formed / shift / removed、前后信任与差值、摘要），随聊天 header 保留最近 80 条并在后台场景状态页展示。群聊选人按导演上下文打分：最近 3 位发言人的冷却衰减、被玩家点名的加权、对发言人的高信任或高敌意关系加权、角色目标/欲望与用户话题的重合加分。
- **创作者一致性助手**：`POST /api/creator/consistency/check` 可按世界书、角色、小说项目与待检文本做规则检查，支持「文本里触发词附近出现否定词」的疑似矛盾提示；只读、不调用模型、不改数据。
- **场景状态**：故事日/时段/地点/在场/最近事件 + 角色对彼此的私有认知 + 最近关系变化；单聊/群聊 header 持久化，生成时注入，后台可编辑，也能从最近对话推断出预览再确认保存。
- **设定库**：后台按「世界是父级」组织，包含角色、群像、场景和设定对象；设定对象覆盖物品、势力、国家、地点、历史事件、规则体系、种族生物、职业技能、关系与关系网，支持导入导出。
- **文字表情与立绘**：24 种情绪（平静/微笑/大笑/害羞/难过/生气/惊讶/思考/困倦/得意/困惑/紧张/害怕/尴尬/兴奋/温柔/赌气/冷淡/担心/安心/无聊/调皮/感动/坚定），每种同时配有小黄脸 Emoji 与颜文字两套展示，默认颜文字；单聊与群聊通过原生工具 `expression.pick` 让模型只选择情绪 id，后端按用户风格渲染到角色名旁（平静不显示，失败时退回离线关键词推断）；顶栏「表情」和设置面板可随时切换两套风格，首次打开会高亮提示选择，输入区「表情」菜单按当前风格插入。聊天渲染不依赖图片表情；角色详情「立绘」页签可另存主立绘、三视图、表情差分和其他参考图，仅作创作参考，角色头像仍使用主头像或默认首字头像。
- **Agent 工作台**：Plan-Act-Observe-Reflect 循环、工具注册表、MCP stdio 客户端、审批、取消、SSE 恢复、运行轨迹分页/删除/保留；内置联网搜索/网页读取、工作区文件读写/精确编辑/递归查找与搜索/删除/移动、多文件 unified patch 与 checkpoint 回滚、文本符号检索、语法级代码索引（`code.index`）、Rust/Syn 与多语言大纲、cargo 编译诊断、`test.run` 测试执行与失败解析、`git.status` / `git.diff` / `git.log` 只读 Git 工具、受控命令执行，另有 `translate`、`image.generate`、`image.edit`、`tts.speak`、`asr.transcribe`、`ocr.extract` 等模型/本地媒体工具，按能力开关与审批放行；测试或诊断失败后可开启自动修复守卫，强制 Agent 继续修到通过或达到次数上限。页面「编程」按钮会把文件、索引、Git、诊断、测试、自动修复和 24 步预算一次配好。工作区可用 `--agent-workspace` 指向真实项目目录，默认仍是 `<data-dir>/agent-workspace`。
- **小说导入**：舞台顶栏「小说导入」或顶栏「创作」打开助手里的设定师「小说」页签；整本 TXT/MD（最多 200 万字）可先「整本索引」按章节标题/3 万字边界拆章落盘并进入全文检索，再选任意一章（最多 3 万字）用六段 Agent 提取故事单元、人物图谱、世界书、大纲、角色和场景；导入预览带体检、世界书分类型/触发词/常驻/优先级/原文依据、角色与场景字段、开局包和审稿；确认后一次写入世界书、角色卡、Actor 和单人/多人群场景。导入后可输入自己的改编要求换大纲/剧情，原稿不覆盖。实现边界见 [`docs/小说导入与改编.md`](docs/小说导入与改编.md)。
- **设定考证与草稿箱**：助手里的设定师「考证」查公开网页的人物、地点、年代和术语，结果带来源；可把单条来源存成 `agent-workspace/research/` 下的 Markdown 笔记。小说草稿箱同时列出 Agent 工作区文件，可进目录、预览文本，不自动改世界书。
- **媒体服务**：OpenAI 兼容 TTS、翻译、图像生成/编辑、Embedding；未配置时对应接口返回 503，不影响核心聊天；本机 Intel AI PC 技能通过 AIPC 门槛后，可额外使用本地 TTS、文生图、图生图、ASR 和 OCR；图像支持本地与云端双后端，`--image-mode auto` 优先本地、本地失败回退云端，`local`/`cloud` 可强制指定，Agent 工具和 `/api/images/generate` 都接受 `provider`。普通 NVIDIA/CPU 机器可以用 `--comfy-base http://127.0.0.1:8188` 接 ComfyUI 作为本地后端；checkpoint 留空会自动取 `models/checkpoints` 里的第一个，也可用 `--comfy-checkpoint` 指定，或用 `--comfy-workflow` 换成自己的 API workflow JSON（支持 `{{prompt}}` 等模板变量）；图片编辑可用 `--comfy-edit-workflow` 指定单独的 workflow（额外支持 `{{image}}`，仓库自带 `deploy/comfy/qwen21-edit.json`）。Agent 的工具描述和规划提示词会明确要求：用户要图时调用 `image.generate` / `image.edit`，prompt 写清主体、风格、构图、光线和背景，返回的 `media/images/...` URL 原样保留，页面自动显示。没有图像 Key 时，主界面右侧 Agent 空状态会给出免费入口：智谱 CogView-3-Flash（注册免费 Key，推荐）和 Pollinations（零 Key，有水印、画质有限）；也可以启动时加 `--free-image` 直接启用 Pollinations 零 Key 文生图，或用 `--free-image-model sana|turbo` 选择免费模型。免费后端只支持文生图，图生图仍需本地 ComfyUI 或付费云端。Windows 10/11 还会自动回退到系统 `System.Speech`，提供离线 TTS、文件级 `POST /api/asr` 和 `/api/asr/stream` 实时 PCM 流式识别，不依赖 Intel 硬件。流式识别按 `partial/final/done` 回推，句尾补静音后定稿。
- **语音对话**：前端 `web/assets/app/voice.ts` 优先用 `ScriptProcessor` 把麦克风音频重采样为 16 kHz 单声道 PCM，推给 `/api/asr/stream`；VAD 停顿或 30 秒上限后发送 `end`，拿到 final 直接发送，失败时回退到 MediaRecorder → 16 kHz WAV → `/api/asr`。播放回复时检测到开口会暂停 TTS，形成可打断的免提对话。输入区下方新增语音状态条，持续显示正在聆听 / 听写 / 识别 / 发送 / 朗读 / 未配置朗读等状态、实时识别文本、音量动效与「停止语音」按钮；ASR 未配置时点「语音」会弹出配置说明，列出 ASR/TTS 状态并指路「语音与媒体」，不再只抛错误提示。运行设置可分别选择麦克风和扬声器；Windows 配对后的蓝牙耳机作为普通系统音频设备出现，输入按 deviceId 精确打开，输出在浏览器支持时用 `setSinkId` 切换。
- **部署**：单二进制 + 静态前端；systemd、Docker Compose、Caddy 反代。

## 2. 目录结构

```text
crates/
  dimworld-cli/       可执行入口、参数与环境变量
  dimworld-api/       HTTP/SSE 路由、鉴权、限流、备份、MCP 管理
  dimworld-core/      生成编排、群聊/记忆/摘要、表情与人味规则
  dimworld-agent/     Agent 运行时、工具、审批、运行轨迹
  dimworld-domain/    领域模型（角色卡、聊天、记忆、群像、生成配置）
  dimworld-store/     文件存储、SQLite 消息库、索引、备份、向量持久化
  dimworld-llm/       四种协议族的流式客户端
  dimworld-services/  TTS / 图像 / Embedding / 向量 / 浏览器 / 本地语音
  dimworld-prompt/    tokenizer 与预算
  dimworld-ext/       扩展 manifest 与开关
  dimworld-sdk/       嵌入宿主用的 SDK
  dimworld-contract/  API 请求/响应契约
web/                  主舞台、Agent 页、后台与构建产物
deploy/               systemd / Compose / Caddy / 环境变量样例
docs/                 架构、接入、评测、设计文档
examples/             embed / host-sdk / prompt-only 示例
```

## 3. 快速开始

要求 Rust `1.100.1`（见 `rust-toolchain.toml`）和 Node `26.15.1`（见 `.nvmrc`；Node 只用于前端检查/构建）。Cargo 清单里的 `rust-version = "1.100"` 表示最低支持版本，不是实际编译器版本。

```powershell
cargo run -p dimworld-cli -- `
  --data-dir data `
  --web-dir web `
  --host 127.0.0.1 `
  --port 8000
```

打开 `http://127.0.0.1:8000/`。首次启动会在 `data/` 下创建角色、会话、记忆、索引等目录。

最低配置：

```powershell
$env:DIMWORLD_API_KEY="sk-..."
$env:DIMWORLD_API_BASE="https://api.openai.com/v1"
$env:DIMWORLD_MODEL="gpt-4.1-mini"
$env:DIMWORLD_TOKEN="换成随机令牌"
cargo run -p dimworld-cli
```

`DIMWORLD_TOKEN` 为空表示不校验访问令牌；只监听 `127.0.0.1` 时可以这样用，暴露到网络前必须设置。设置后，页面会提示输入令牌，API 用 `Authorization: Bearer <token>` 或 `?token=`（仅媒体/下载场景建议）。未设令牌时服务端会拒绝以普通域名作为 `Host` 的受保护请求（防 DNS rebinding），请用 `localhost`、`127.0.0.1` / `[::1]` 或局域网 IP 访问。

## 4. 环境变量

大写 `DIMWORLD_*` 优先，历史小写 `dimworld_*` 仍然兼容。完整清单见 [`deploy/.env.example`](deploy/.env.example)。

| 变量 | 默认 | 说明 |
| --- | --- | --- |
| `DIMWORLD_PROVIDER` | `openai` | `openai` / `deepseek` / `claude` / `makersuite` / `custom` 等 |
| `DIMWORLD_API_BASE` | `https://api.openai.com/v1` | 兼容 `OPENAI_BASE_URL` |
| `DIMWORLD_API_KEY` | 空 | 兼容 `OPENAI_API_KEY` |
| `DIMWORLD_MODEL` | `gpt-4o-mini` | 上游模型名 |
| `DIMWORLD_MAX_CONTEXT` | `8192` | 上下文预算 |
| `DIMWORLD_TOKEN` | 空 | 访问令牌；空=不校验 |
| `DIMWORLD_ALLOW_BROWSER_LOCAL` | `0` | 允许 Agent/内置浏览器打开回环、私网地址；默认关闭，也可用 `--allow-browser-local` |
| `DIMWORLD_ALLOW_INSECURE_REMOTE` | `0` | 非回环监听且无 token 时仍允许启动；默认拒绝，风险极高 |
| `DIMWORLD_DAILY_TOKEN_LIMIT` | `0` | 每日 token 上限；0=不限 |
| `DIMWORLD_RATE_LIMIT_PER_MINUTE` | `0` | 每令牌每分钟请求上限；0=不限 |
| `DIMWORLD_AGENT_RUN_RETENTION` | `500` | Agent 运行轨迹保留条数；0=不自动清理 |
| `DIMWORLD_AGENT_WORKSPACE` | `<data-dir>/agent-workspace` | Agent 文件与命令工具的根目录；也可用 `--agent-workspace` |
| `DIMWORLD_TTS_*` / `DIMWORLD_IMAGE_*` / `DIMWORLD_EMBEDDING_*` | 空 | 可选媒体/向量服务；`DIMWORLD_IMAGE_MODE=auto|local|cloud` 控制出图后端，`auto` 优先本地、失败回退云端 |
| `DIMWORLD_COMFY_BASE_URL` / `DIMWORLD_COMFY_CHECKPOINT` / `DIMWORLD_COMFY_WORKFLOW` / `DIMWORLD_COMFY_EDIT_WORKFLOW` | 空 | ComfyUI 本地图像后端地址、checkpoint、可选文生图与图片编辑 workflow JSON；也可用 `--comfy-base` / `--comfy-checkpoint` / `--comfy-workflow` / `--comfy-edit-workflow` |
| `DIMWORLD_FREE_IMAGE` / `DIMWORLD_FREE_IMAGE_MODEL` | 关 / `sana` | 启用 Pollinations 零 Key 免费云端文生图；也可用 `--free-image` / `--free-image-model`。匿名层约 15 秒 1 张、可能带水印、画质有限，且不能和 `--image-base` 同时使用 |
| `DIMWORLD_LOCAL_SKILLS_DIR` | 空 | 本地 Intel AI PC 技能根目录；也可用 `--local-skills`。TTS/文生图通过 AIPC 检查后注册 `tts.speak` / `image.generate`，`local-asr` / `local-ocr-npu` 分别通过后注册 `asr.transcribe` / `ocr.extract`，`local-img2img` 用于 `image.edit` |
| `DIMWORLD_MCP_CONFIG` | 空 | MCP server 配置文件路径 |

## 5. 前端构建

`web/index.html`、`web/backstage.html` 加载 `web/assets/dist/*.bundle.js`；Agent 工作台不是独立页面，只在主界面右侧常驻面板内展示（窄屏从顶栏「助手」打开），标记片段来自 `web/agent-shell.html`（旧 `/agent` 链接只做兼容跳转回 `/?agent=1`）。Agent 入口会按需拆出 `web/assets/dist/chunks/` 分块（语音、团队工作板等首次点击时才加载）。改 `web/assets/**` 后必须重打：

```powershell
powershell -ExecutionPolicy Bypass -File web/build-bundles.ps1
node --experimental-vm-modules tools/check-esm.mjs
```

`check-esm` 会从 `ENTRIES` 列表（与 `web/build-bundles.ps1` 一一对应，覆盖 `web/assets` 下的全部 `.ts` 源文件，包含 `web/assets/browser.ts` 与 `web/assets/browser-embed.ts`）遍历模块图，检查导入路径和未引用模块；说明符上的 `?v=` 查询串会先剥掉再解析。后台入口是 `web/backstage.html`，会跳到主舞台的 `#admin/characters`。

## 6. 测试与门禁

```powershell
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
node tests/sse.test.mjs
node tests/agent-media.test.mjs
node tests/agent-history-label.test.mjs
node tests/html-escape.test.mjs
node --experimental-vm-modules tools/check-esm.mjs
node tools/check-boundary.mjs
node tools/check-architecture.mjs
node tools/check-unsafe-comments.mjs
node tools/check-openapi-routes.mjs
node tools/check-css-colors.mjs
cargo deny check
```

`tools/check-openapi-routes.mjs` 会从 Axum router 提取 path/method，和 `docs/openapi.yaml` 对比；当前 201 个 path、245 个 operation 全覆盖，全部标记为 `x-dimworld-contract-level: core`，门禁会拒绝 `inventory` 占位并校验 2xx 响应 schema 与请求体 schema。`docs/openapi.yaml` 的核心业务路由带详细 DTO schema，其余 DTO 未拆分的 `serde_json::Value` 路由统一引用 `JsonPayload` 宽泛 JSON schema。

`tools/smoke-workflows.mjs` 会自己启动隔离实例，覆盖世界书、角色、单聊、场景、记忆、群聊、小说项目、整本索引与全文检索、备份、媒体、`translate` / `image.edit` / `asr.transcribe` / `ocr.extract`、离线 TTS/ASR、流式 ASR WebSocket、真实模型生成和 Agent 只读运行；不会碰现有数据目录：

```powershell
node tools/smoke-workflows.mjs --local-skills <技能根目录>
```

`tools/verify-release.mjs` 把真实 release 构建和这套冒烟合并成常规发布门禁（日志 `target/release-build.log`）：

```powershell
node tools/verify-release.mjs --skip-llm
```

不传 `--skip-llm` 会额外跑真实模型步骤；不传 `--local-skills` 时媒体步骤跳过；`--base-url http://127.0.0.1:8014` 可直接冒烟现有实例。若默认 `target/release` 被其他构建占用或所在盘出现文件锁，可用 `CARGO_TARGET_DIR` 指向独立目标目录，脚本会同时使用该目录下的 release 二进制与构建日志。

测试数以 `cargo test --workspace` 为准。

### token 口径与上下文窗口

`/api/server` 里的 `tokenizer` / `tokenizer_exact` 是照实报的：DeepSeek、Qwen 这类模型没有可嵌入的公开 BPE 表，所以只能给 `estimate`，`tokenizer_exact` 也就一直是 `false`。在这个前提下，有两件具体的事做了处理：

- **usage 帧不再被丢**：OpenAI 兼容端点在 `[DONE]` 前会单独发一帧 `{"choices":[],"usage":{...}}`，之前被当成空块忽略，于是 `reply.usage` 永远是 `None`，记账、每日额度、校准全都只能用估算值。现在解析成 `ChatDelta::Usage`，记账用上游真实 token 数。
- **估算比例可校准**：每次上游返回 `usage.prompt_tokens`，就用它除以本轮 prompt 的估算值，EWMA 收进 `data/tokenizer-calibration.json`（`estimate_scale`，默认 1.0），下次启动生效。`/api/server` 的 `estimate_scale` / `tokenizer_samples` 可以直接看到学到的乘子和样本数；`tokenizer_exact` 不会因此变成 true。
- **窗口不靠猜**：不传 `--max-context` 时按四档解析——启动先拉一次 `GET /v1/models`，端点自报的 `context_length` / `context_window` / `max_input_tokens` 优先（同族多条命中取最小值）；端点不报才按模型族推断（`context_window_hint`：gemini 1M、claude / o 系 200K、gpt-4.1 1M、gpt-4o 128K、deepseek / qwen 等 128K、名字带 `1m` 的按 1M）；再不行回落 131072。启动日志会打 `model / max_context / window_source`（`flag` / `provider` / `model` / `fallback`）说明这一档是从哪来的。

想强制用精确编码，可以显式传 `--tokenizer o200k` / `cl100k`；对不上模型时它只是更贵，不会更准。

角色扮演基线见 [`docs/角色扮演评测基线.md`](docs/角色扮演评测基线.md)，Agent 运行层基线见 [`docs/Agent运行层评测基线.md`](docs/Agent运行层评测基线.md)。

## 7. 部署

单用户部署说明在 [`deploy/README.md`](deploy/README.md)：

- systemd：`deploy/dimworld.service`
- Compose：`deploy/docker-compose.yml`
- Caddy：`deploy/Caddyfile`
- 环境变量：`deploy/.env.example`

## 8. API 与嵌入

- HTTP 路径与核心契约：[`docs/openapi.yaml`](docs/openapi.yaml)，可用 `node tools/check-openapi-routes.mjs` 校验路由漂移
- 共享层接入：[`docs/共享层接入指南.md`](docs/共享层接入指南.md)
- 协议架构：[`docs/共享层与协议架构.md`](docs/共享层与协议架构.md)
- 嵌入示例：

```powershell
cargo run -p embed-example        # http://127.0.0.1:18001/Dimworld/
cargo run -p host-sdk-example     # http://127.0.0.1:18002/
cargo run -p prompt-only-example  # 只构建提示词，不起服务
```

`dimworld-api::router(state)` 是普通 Axum `Router`，可以 `nest` 进已有服务；低层装配看 `examples/embed`，SDK 看 `examples/host-sdk`。

## 9. 开发与贡献

首次接手、提 PR 或继续推进 GitHub 版本，先读根目录 [`AGENTS.md`](AGENTS.md)（项目唯一通用规则事实源）与 [`CONTRIBUTING.md`](CONTRIBUTING.md)。全部文档入口见 [`docs/README.md`](docs/README.md)，长期架构决策见 [`docs/adr/`](docs/adr/README.md)。

- 后端分层与改动边界：`crates/dimworld-api` 只做 HTTP/鉴权/编排，领域模型在 `dimworld-domain`，落盘在 `dimworld-store`，提示词在 `dimworld-core` / `dimworld-prompt`；crate 依赖方向由 `node tools/check-architecture.mjs` 校验。
- 前端源码在 `web/assets/app`，构建产物在 `web/assets/dist`；改源码后必须跑 `web/build-bundles.ps1`，不要手改 bundle。
- 小说导入的设计、分块预算、落盘回滚和已知限制：[`docs/小说导入与改编.md`](docs/小说导入与改编.md)。
- 设定师与成团边界：[`docs/驻团编剧设计.md`](docs/驻团编剧设计.md)。

## 10. 许可

PolyForm Noncommercial License 1.0.0（SPDX：`PolyForm-Noncommercial-1.0.0`，见根目录 `LICENSE` 与 `NOTICE`）。**仅允许非商业用途；未经版权方另行书面授权，禁止任何商业使用**，包括收费产品/服务、商业 SaaS 或托管、商业分发，以及以商业获利为目的的使用。非商业的研究、学习、实验、个人娱乐和爱好项目按许可证允许。分发时必须附带本许可证文本或官方 URL，以及 `Required Notice` 与 `NOTICE`。代码与素材由本项目自行编写；不包含 vendored 前端框架或上游源码版权头。第三方依赖仍适用其各自许可证（如 MIT、Apache-2.0 等），本项目许可证不会改变依赖的许可；详见 `Cargo.lock` 与 [`docs/许可与来源说明.md`](docs/许可与来源说明.md)。商业授权请联系 1391358293@qq.com。
