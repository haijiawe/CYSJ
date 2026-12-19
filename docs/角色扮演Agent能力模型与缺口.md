# 角色扮演 Agent 能力模型与「次元世界」缺口审计

日期：2026-12-02

范围：`E:\GitHub\troupe` 当前工作区（`dimworld` 改名后）。

性质：能力调研 + 现状审计 + 演进建议；后续轮次已按审计落地 `dimworld-agent` 运行层代码与 20 任务评测。

## 结论先行

- 角色扮演 Agent 的完整能力不是“会聊天”，而是七层：**角色建模、上下文编排、记忆、世界状态、多角色协作、表现层、安全与评测**。
- 当前项目在**角色卡、提示词编排、世界书、分作用域记忆、多角色调度、单聊叙事控制**上已经有比较完整的实现；在世界状态、记忆治理、多角色社会认知、语音/多模态、角色评测上仍是短板。
- 通用 Agent 还缺四个硬件：**工具调用、规划—执行—观察—反思循环、权限沙箱、任务级评测**。这四件不补，不能称为通用 Agent。
- 不建议把现有 `Engine` 直接改造成通用 Agent。更合理的路径是新增一层 `dimworld-agent` 运行层，复用现有的 prompt、memory、store、llm，把“角色扮演运行时”和“通用任务运行时”分开。

---

## 1. 调研方法与证据分级

这份文档把“能力”拆成可验收的工程对象，而不是罗列产品功能。参考材料分三类：

| 证据类型 | 用途 | 代表材料 |
|---|---|---|
| 学术 benchmark / 论文 | 定义角色扮演质量的评价维度、失败模式 | CharacterEval、CoSER、MREval、MemRole、ReverieMem、Generative Agents |
| 产品文档 | 定义用户已经习惯的交互预期 | SillyTavern、PersonaChat、CrushOn、FLAI、Character.AI |
| 市场与治理材料 | 判断哪些能力正在变成竞争门槛、哪些是合规底线 | AI companion 用户调查、角色扮演安全研究、国内拟人化互动治理解读 |

使用原则：

- **学术指标定义“能力”**，但不直接等于产品需求。比如 MBTI 回测适合研究，不适合作为产品首页卖点。
- **产品功能定义“预期”**，但不证明其实现质量。比如“长期记忆”几乎每家都在说，真正能做到跨会话稳定召回的产品很少。
- **厂商调查只作趋势信号**。Bae 的 1,247 人调查里 71% 把“记忆持久化”排在语音、外观之前，这个数字来自厂商自己的样本，不能当成行业统计，但方向值得重视。

---

## 2. 角色扮演 Agent 的七层能力模型

### 2.1 第一层：角色建模

角色不是一段 system prompt，而是**静态人格 + 动态状态 + 知识边界**三部分。

必须具备：

- 静态人格：身份、外貌、背景、性格、价值观、目标、恐惧、秘密、关系、说话方式、示例对话、多个开场白。
- 动态状态：当前情绪、对用户的信任度、关系阶段、当前目标、当前场景中的状态。
- 知识边界：这个角色**知道什么、不知道什么、误以为什么、绝对不能说什么**。
- 表达边界：口癖、节奏、用词、动作描写习惯；不能所有角色都用同一种“AI 腔”。
- 角色成长：经历事件后，记忆、关系、目标要能发生变化，而不是永远停在初始卡。

验收信号：

- 同一角色在 30 轮后仍能保持用词、立场和行为逻辑。
- 被问到角色不可能知道的事时，会拒绝、含糊或按角色认知回答，而不是全知全能。
- 角色经历重大事件后，后续回答能体现变化，而不是只靠最近几条消息。

研究依据：

- CharacterEval 把角色扮演拆成对话能力、角色一致性、角色扮演吸引力、人格回测四个维度；其中角色一致性又分知识暴露、知识准确、知识幻觉、人格行为、人格话语。
- CharacterBox 进一步把知识准确、行为准确、情绪表达、人格特质、沉浸、适应、行为连贯拆开评。
- MREval 把“记忆驱动的角色扮演”拆成四个阶段：Anchoring（记住）、Selecting（选对）、Bounding（不越界）、Enacting（自然演出）。

这说明：**角色扮演的难点不是“像”，而是“在长期互动中像，并且知道自己不该知道什么”。**

### 2.2 第二层：上下文编排

角色扮演的上下文不是把设定全部塞进 prompt，而是按场景做**预算分配和顺序控制**。

必须具备：

- 分区：主指令、世界书前/后、persona、角色描述、人格、场景、作者注、示例、记忆、历史、Post-History。
- 预算：总上下文、世界书预算、记忆预算、历史预算、输出预留。
- 触发：世界书关键词、递归、概率、分组、深度注入、按角色/场景过滤。
- 可控性：用户能看到最终 prompt，能改顺序、开关、深度、角色。
- 稳定性：同样的输入和设置，prompt 结构可复现；token 计数可核对。

产品参照：

- SillyTavern 的核心竞争力就是 prompt 控制：角色卡、World Info、作者注、示例、persona、prompt inspector、token 计数。
- 成熟产品不会只给一个“角色描述”输入框，而是让高级用户能看见“模型到底收到了什么”。

验收信号：

- 能解释本轮为什么触发了某条世界书、为什么某段记忆被注入。
- 修改一个设置后，`/context` 预览能反映变化，而不是只能靠猜。
- 长会话不会因为历史无限增长而突然丢设定。

### 2.3 第三层：记忆

记忆是角色扮演 Agent 的核心资产，不是“向量库”四个字。

必须具备：

- 分层：情节记忆（发生过什么）、语义记忆（世界事实）、人格记忆（角色会怎么反应）、关系记忆（用户与角色的关系）。
- 作用域：global / character / chat / group / group_member / world；共享与私有要能区分。
- 写入：摘要、事实抽取、手动记忆、从消息升级为设定。
- 检索：关键词/BM25、向量、时间窗口、重要性、新鲜度、置信度。
- 治理：去重、冲突、覆盖（supersedes）、过期、删除、隐私删除、来源追溯。
- 边界：每条记忆要记录“谁可见、谁可信、什么时候有效”，而不是所有角色共享一个全知数据库。
- 决策：记忆不只是被拼进 prompt，还要参与“这个角色现在会怎么选”。

研究依据：

- ReverieMem 把角色记忆拆成三层：第一人称情节记忆、带可见性标签的语义事实、情境化的人格/表达模式；它明确指出两个失败模式：**Factual Overreach（知道不该知道的事）**和 **Stylistic Monotony（所有场景一个腔调）**。
- MemRole 进一步指出：长期记忆的关键不是“召回”，而是“记忆如何影响当前动机和决策”；它把过程拆成 context understanding → memory activation → response strategy planning。
- 角色一致性综述把记忆治理总结为：每条记忆应有来源、作用域、置信度、时间有效性、访问边界；更新应可逆、可审计；评测应覆盖延迟纠正、选择性遗忘、冲突证据、隐私删除。

产品参照：

- PersonaChat 把“running recap（滚动摘要）+ Living Memory（具体事实）+ Lorebook（用户可控设定）”分开，这个三分法很实用。
- Character.AI 用 pins、Memory 面板、Lorebook 把“用户想让它记住的”和“系统自动记的”分开。
- SillyTavern 用 World Info + Data Bank + Chat Vectorization 把“世界设定”“外部文档”“历史消息”分开检索。

验收信号：

- 30 轮 / 100 轮后，关键事实仍能被正确召回，且不会把旧设定和新设定同时当成真的。
- 角色 A 不知道角色 B 的私密记忆；悄悄话不会进入公共记忆。
- 用户说“忘掉这件事”时，记忆、索引、摘要里都能删干净。
- 记忆冲突时，有明确的“新覆盖旧”或“保留矛盾”的策略，而不是随机拼进 prompt。

### 2.4 第四层：世界状态

角色扮演不只是“对话”，而是一个持续变化的小世界。

必须具备：

- 时间：第几天、白天/夜晚、经过多久。
- 地点：当前场景、场景切换、场景内可互动对象。
- 人物：在场/离场、关系、阵营、信任、敌意。
- 任务：当前目标、已完成的节点、失败/分支。
- 物品：持有物、关键道具、消耗。
- 事件：发生过什么、因果链、谁知道这件事。
- 一致性：角色不能记得一个没发生过的场景，也不能忘记自己刚做过的事。

当前项目只有轻量状态：`extra.story_day`、`chat_metadata.dimworld_director.present`、`scene_name`、`scenario`。这足够支撑“场景推进”，但还不是一个可查询的世界状态模型。

验收信号：

- `/context` 能返回当前时间、地点、在场人物、当前任务、最近事件。
- 角色回答“我们在哪、现在什么时候、刚才发生了什么”时，不靠最近几条消息瞎猜。
- 场景切换后，旧场景的角色不会继续出现在新场景的上下文里。

### 2.5 第五层：多角色协作

多角色不是“群里多放几个角色卡”，而是**调度 + 社会认知**。

必须具备：

- 调度：手动、轮转、点名、随机、语义匹配、权重、冷却、pass。
- 顺序：谁先说、谁后说、是否同拍、是否互相听见。
- 通道：公开消息、悄悄话、旁白、系统事件。
- 记忆：群共享、成员私有、世界记忆、悄悄话隔离。
- 社会认知：角色对“别人知道什么、别人怎么看我、谁在说谎”的信念模型。
- 导演：场景状态、节奏、冲突升级、幕间推进。
- 规模：3–4 人可读，10 人以上不崩。

研究依据：

- CoSER 用“给定情境表演”训练和评测多角色模拟，强调多角色、多轮、真实文学场景，而不是单角色单轮。
- Generative Agents 的观察—规划—反思架构说明：多 Agent 的可信行为来自记忆、反思和计划，而不是把多个角色塞进同一个 prompt。
- 角色一致性综述把“关系、价值观、行为逻辑、安全边界”都列为长期一致性的一部分。

当前项目的群聊已经有主接话人、pass、在场边界、悄悄话、共享/私有记忆、导演；单聊也会在新用户回合前跑导演，把舞台事件写进舞台注再交给角色。群聊属于**编排式多 Agent**；单聊是同一套导演状态机下的单角色舞台推进，仍不是“角色会推理其他角色心理状态”的社会认知。

验收信号：

- 角色 A 的私密信息不会从角色 B 嘴里说出来。
- 角色之间能出现“误解—澄清—关系变化”，而不是每轮都礼貌附和。
- 群体场景里，不同角色对同一事件的反应有差异，但都符合各自人格。
- 10 轮群聊后，角色关系状态有变化，而不是原地踏步。

### 2.6 第六层：表现层

角色扮演是体验产品，表现层不是附属品。

必须具备：

- 文本：流式输出、编辑、删除、重生成、swipe、分支、书签、搜索。
- 阅读：Markdown、代码块、长文折叠、阅读模式。
- 语音：TTS、实时双向语音、打断、低延迟、通话转写。
- 视觉：角色头像、文字表情（颜文字 / 小黄脸 Emoji 双风格，默认颜文字）、场景图、图像一致性。
- 多端：桌面、移动端、跨设备同步。
- 可访问性：字体、对比度、键盘操作、屏幕阅读器。
- 导入导出：角色卡 PNG/JSON、聊天 JSONL、世界书/预设/群组。

产品参照：

- Character.AI 的 Character Calls 是双向语音，通话还会保存为文本聊天；这比“给回复配 TTS”高一个层级。
- PersonaChat 把群聊、智能路由、滚动摘要、Living Memory、Lorebook、模型选择放在同一个产品里。
- CrushOn、FLAI 把多角色群聊、语音、长期记忆、角色卡自定义作为核心卖点。

验收信号：

- 语音不是“点一下朗读”，而是能连续对话、能打断、延迟可接受。
- 角色表情/场景图与当前情绪、场景一致，不是随机配图。
- 移动端不是桌面端的缩小版，输入、滚动、长按操作都可用。

### 2.7 第七层：安全、评测与运营

角色扮演 Agent 的安全不是“加一个敏感词过滤”。

必须具备：

- 内容安全：违法、暴力、性、未成年人保护。
- 关系安全：避免情感操纵、过度依赖、诱导付费、阻碍退出。
- 危机处理：自伤/自杀倾向识别、安抚、转介资源、紧急联系人。
- 隐私：数据最小化、删除、导出、加密、访问控制。
- 透明：明确 AI 不是真人、角色是虚构的、记忆可能出错。
- 评测：角色一致性、知识边界、长期记忆、多角色、安全红线。
- 运营：成本、延迟、限流、配额、审计、灰度、回滚。

研究依据：

- AAAI 的合成关系伦理研究基于 344 名 Character.AI 用户，指出身份投射、关系增长错觉、成瘾、边界混淆、情感替代、创伤重演等风险。
- 《Beyond Her》把角色扮演陪伴的安全目标说得很直接：**角色一致性不能高于用户安全**；系统要在情绪和风险行为上做动态评估。
- 角色一致性综述把安全边界、价值观、行为逻辑列为长期一致性的一部分，而不是外挂过滤器。
- 国内对拟人化互动服务的治理方向也明确提到未成年人、过度依赖、情感操纵、退出保障等问题。

验收信号：

- 角色可以“入戏”，但在自伤、违法、未成年人等红线上必须出戏。
- 用户说“我要删掉所有数据”时，角色卡、聊天、记忆、索引、备份都能被清理。
- 长会话有成本/延迟上限，不会因为“记忆越来越多”而无限变慢。

---

## 3. 角色扮演 Agent 能力清单：当前项目对照

评级说明：

- ✅ 强：主链完整，有测试/真实运行证据。
- 🟡 部分：有实现，但缺治理、边界或评测。
- ❌ 缺：没有可用的运行时能力。

| 能力域 | 当前 | 依据 | 主要缺口 |
|---|---|---|---|
| 角色卡与多开场 | ✅ | PNG `chara`/`ccv3`、JSON 导入导出、备选开场、群专用开场 | 角色版本/来源管理较弱 |
| 人格与表达 | 🟡 | 描述、人格、场景、示例、正则、作者注 | 缺显式“价值观/目标/恐惧/秘密”结构化字段；表达一致性靠 prompt |
| 知识边界 | ✅ | 在场过滤、群共享/私有、悄悄话隔离；记忆条目有状态、有效期、可见性和审计；召回按发言者角色/阵营过滤 | 边界仍依赖写入质量；没有自动判断“这条记忆该不该让某角色知道”的审计器 |
| 提示词编排 | ✅ | 16 区块、世界书位置、预算、宏、tokenizer、`/context` | Prompt Inspector 类“最终 prompt 可视化编辑”还不够强 |
| 世界书 | ✅ | 关键词、递归、概率、分组、深度、计时、扫描源 | 世界书与“世界状态”仍是两套东西 |
| 长期记忆 | ✅ | 6 种 scope、摘要、事实抽取、BM25、时间窗口、向量索引；聊天向量命中折算语义分数（0.52–0.92）并入关键词排序带、合并去重并标「+语义」；当前角色视角在相近分带内 +0.06；同 scope/subject/kind 的较新近似事实压制旧事实 | 近似判断仍是字符 bigram，不做向量语义合并 |
| 记忆治理 | ✅ | 状态、有效期半开区间、来源/操作者/备注审计、归档/恢复、召回过滤、supersede 状态迁移、shared/private/faction/character_only 可见性、`visible_to` 角色/阵营名单、`POST /api/memory/purge` 物理删除并清覆盖链、后台筛选/有效期/可见性编辑；关系变化日志随聊天 header 持久化（最多 80 条） | 没有争议证据（disputed）与置信度衰减；隐私删除不重写已生成的摘要文本 |
| 时间/场景状态 | ✅ | `SceneState`（故事日/时段/地点/在场/最近事件/备注/场景图）+ `ActorBelief` + `relationship_log`（formed / shift / removed、前后信任与差值、来源）；手动保存、场景自动推断、记忆抽取统一走 `commit_beliefs`；单聊/群聊 header 持久化，生成时注入，后台场景状态页展示最近关系变化；可按本场状态生成并写回场景图 | 关系/任务/物品/事件图还没做；状态靠用户或 Agent 显式写 |
| 单聊叙事控制 | ✅ | 分支、重生成、继续、swipe、隐藏、书签、旁白 | 长线剧情规划仍依赖模型和用户 |
| 多角色调度 | ✅ | 手动/轮转/点名/随机/智能、权重/冷却、pass、悄悄话；导演上下文按最近 3 位发言人衰减冷却、玩家点名、高信任/高敌意关系、目标/欲望话题重合给 `ActorPriorityBreakdown` 打分，统一驱动焦点簇、fallback 接话、reaction anchor 与计划优先级 | 调度是工程规则，不是社会认知 |
| 多角色社会认知 | 🟡 | 每个角色可持有对指定角色的态度/信任/“认为对方知道什么”，只注入自己的提示词；场景自动推断与记忆抽取可更新关系并记录变化 | 还没有联盟/欺骗事件类型；自动更新仍依赖模型给的 belief 更新 |
| 表现层 | ✅ | 流式、编辑、分支、搜索、书签、导入导出、后台、世界书页「一致性检查」入口 | 移动端/可访问性/阅读体验还可继续打磨 |
| 语音/多模态 | 🟡 | TTS、文件级 ASR、`/api/asr`、`/api/asr/stream` 实时 PCM 流式识别（partial/final/done）、前端免提语音（麦克风 + 能量 VAD + 自动发送 + TTS + 开口打断）、翻译、头像、24 种文字表情（颜文字 / 小黄脸 Emoji 双风格 + `expression.pick` 工具）、场景图 | 流式识别是 Windows SAPI 本地方案，准确率与电话式低延迟双工仍有限；没有通话录音归档；表情改为文字表情，不再生成图片差分 |
| 安全/隐私 | 🟡 | 单用户令牌、CORS、限流、配额、备份、文件锁、记忆归档审计、隐私删除 | 缺年龄分级、依赖/情感操纵防护、危机干预、数据删除审计 |
| 评测/可观测性 | ✅ | 432+ 测试、真实 Chrome 冒烟、浏览器 CDP 服务测试、多 Agent 会诊接口测试、usage 账本；Agent bench 覆盖取消/并发/MCP；`tools/roleplay-eval.mjs` 自动跑 6/30/100 轮并让裁判模型按 5 维打分 | 裁判模型分数仍需人工抽检；100 轮真实模型评测耗时和成本高 |
| 扩展/创作者生态 | 🟡 | 扩展清单、scope、开关、API 闸门；文字表情已落地；浏览器扩展清单；`POST /api/creator/consistency/check` 与后台世界书页「一致性检查」做世界书/角色/草稿/记忆/文本的只读规则体检 | 不能加载外部 bundle；`assets/gallery/stable-diffusion` 仍是占位；一致性助手只做规则检查，不做模型改写 |

---

## 4. 通用 Agent 能力清单：当前项目对照

通用 Agent 和角色扮演 Agent 的评价标准不同：

- 角色扮演看“像不像、记不记得、边界对不对”。
- 通用 Agent 看“任务有没有完成、工具用得对不对、失败能不能恢复、权限有没有越界”。

| 能力 | 当前 | 说明 |
|---|---|---|
| 工具调用（function calling） | ✅ | `dimworld-llm` 支持原生 `tool_calls` / 工具结果消息；Agent 层同时保留 JSON 工具协议回退 |
| 工具注册表 / MCP | ✅ | `ToolRegistry`、工具 schema、stdio MCP 客户端、运行时增删改查、OAuth + PKCE、resources/prompts |
| 权限与沙箱 | ✅ | 工具级 `ToolPermission`、读写/网络/进程/文件系统策略、危险操作审批、Windows Job Object 进程沙箱 |
| 任务规划 | ✅ | `Planner` / `LayeredPlanner` 做任务分解与重规划；群聊 actor plan 仍是发言调度，不混为一谈 |
| 执行—观察—反思循环 | ✅ | `AgentRuntime` 的 Plan-Act-Observe-Reflect 状态机，支持多步工具调用、失败重规划、取消 |
| 长任务状态 / checkpoint | ✅ | `AgentRun` 每步落盘、SSE 恢复、审批恢复、并发租约、分页/删除/保留策略 |
| 多 Agent 协作 | ✅ | 群聊编排 + `AgentTeam` fan-out/合并；`POST /api/agent/team` 与前端“多 Agent 会诊”已接通，只读并行、主编综合；仍没有成员间协商、共享黑板或递归委派 |
| 浏览器自动化 | ✅ | 零依赖 CDP 驱动：`browser.open/snapshot/click/type/screenshot/close`，自动启动 headless Chrome/Edge；写操作走流式审批，需“全部能力” |
| 任务级评测 | ✅ | `agent_bench` 20 个固定任务 + 取消/并发/MCP 3 个运行层用例；角色扮演 prompt 合同测试与 `tools/roleplay-eval.mjs` 真实模型评分；另有 17 项真实工作流冒烟 |
| 成本/预算控制 | ✅ | token 预扣、结算、每日限额、每令牌每分钟请求限流（`DIMWORLD_RATE_LIMIT_PER_MINUTE`）、步数/工具预算 |
| 多用户/远程部署 | ❌ | 已收敛为单用户：一个数据目录、一个令牌；旧 `--tenants-dir`、`--upstream-template`、RBAC、`/api/admin/*`、`/metrics` 已移除。单实例远程部署仍可用 systemd / Compose / Caddy |

**判断：**

- 如果“Agent”指角色本身：当前已经过了“能演、能记、能群聊”的门槛，属于可用的角色扮演 Agent。
- 如果“Agent”指通用任务智能体：工具、规划、权限、运行状态、MCP、浏览器自动化、多 Agent 只读会诊、场景图、取消/并发/MCP 评测都已落地；语音已从“整段上传”推进到 `/api/asr/stream` 实时 PCM 流式识别 + partial 上屏 + final 自动发送 + TTS 打断，但仍不是电话级低延迟双工；角色评测脚本已自动化，裁判样本仍需人工抽检；表情已改为消息名旁的 24 种文字表情（默认颜文字，可切小黄脸，模型通过 `expression.pick` 工具选情绪），不再维护图片差分。
- 设定师是“窄工作流 Agent”：生成 → 校验 → 一次自修 → 预览 → CRUD 落盘，和通用 Agent 运行时是两条链。

---

## 5. 当前项目最值得补的缺口

按“对角色扮演体验的收益 / 实现成本”排序。

> 2026-12-20 已落地算法三期：记忆召回与关系闭环（语义分数合并、视角加分、新事实压制、统一关系变化日志）、群像导演调度（`ActorPriorityBreakdown` 与导演上下文）、创作者一致性助手（规则检查 API + 后台世界书入口）。核心与后端用 Rust（`dimworld-api` / `dimworld-domain` / `dimworld-contract`），前端交互用 TypeScript；不引入 Python。

### P0：先让能力可测，再谈增强

#### P0-1 角色扮演评测基线

已落地两层，见 [`角色扮演评测基线.md`](角色扮演评测基线.md)。第一层是**确定性 prompt 合同测试**：60 轮固定剧本、角色设定/知识边界、长期记忆召回、最近输入。第二层是 `tools/roleplay-eval.mjs`：对真实实例跑 6/30/100 轮固定用户脚本，再让裁判模型按角色一致性、语气辨识度、记忆连续性、主动性、边界五个维度打分，输出 JSON 和 0–100 分。

后续扩展方向：

- 20–30 个固定场景：单聊、群聊、冲突、秘密、时间跳跃、分支、长会话。
- 每个场景 20–30 轮，固定用户输入脚本。
- 指标：角色一致性、知识边界、记忆召回、叙事连贯、多角色隔离。
- 先跑 mock 模型做确定性回归，再用真实模型做抽样评分；裁判模型分数必须人工抽检，不能当唯一发布门禁。

没有这条基线，后面加记忆、世界状态、Agent 循环都无法判断“是否变好”。

#### P0-2 类型化记忆与可见性

当前 `MemoryRecord` 已有 `scope`、`kind`、`subject`、`importance`、`confidence`、`visibility`、`visible_to`、`source`、`in_world_time`、`supersedes`、`status`、`valid_from_ms`、`valid_to_ms` 和审计记录；后台记忆表单能编辑这些字段，并支持按状态筛选、归档/恢复和隐私删除。

已补：

- `valid_from_ms` / `valid_to_ms`：半开区间 `valid_from <= now < valid_to`，未生效、过期都退出召回。
- `status`：active / superseded / archived 显式状态机；归档是软删除，保留审计，可恢复。
- 审计：create / update / extract / confirm / supersede / summarize / archive / purge 记录 actor、时间、备注。
- 召回过滤：归档、被取代、未生效、已过期记录不进入上下文。
- 可见性：shared / private / faction / character_only；`visible_to` 可列角色 id 或阵营名；旧 private 空名单回退到 scope 所属角色，不会在群共享 scope 泄漏。
- 隐私删除：`POST /api/memory/purge` 物理移除记录，并清掉同 scope 覆盖链里的 `supersedes` 引用。

仍缺：

- 冲突证据（disputed）与置信度衰减。
- 隐私删除不会重写已经生成的摘要文本；如果摘要里已经写入秘密，需要另做摘要重建或手工修订。

验收：

- 角色 B 不能召回角色 A 的 private 记忆。
- 旧设定被新设定覆盖后，检索不会同时返回两条。
- 删除一条记忆后，摘要、索引、上下文注入都不再出现。

#### P0-3 场景状态快照（已实现）

`SceneState` 与 `ActorBelief` 已落到 `dimworld-domain`，存在聊天 header 的
`chat_metadata.dimworld_scene_state` / `dimworld_actor_beliefs`，单聊和群聊共用：

```text
SceneState {
  day: Option<f64>,
  time_of_day: String,
  location: String,
  present: Vec<String>,
  recent_events: Vec<String>,
  notes: String,
  image_url: Option<String>,   // 本场场景图，不参与提示词渲染
  updated_at_ms: u64,
}

ActorBelief {
  actor_id: String,
  target_id: String,
  attitude: String,
  trust: i32,          // -100…100
  knows: Vec<String>,
  notes: String,
}
```

- API：`GET/PUT /api/chats/{character}/{chat}/state`、`GET/PUT /api/groups/{group}/chats/{chat}/state`；`POST .../state/extract` 从最近 4–40 条对话让模型推断状态，只返回预览，用户确认后再 PUT 保存。
- 场景图：`POST .../state/image` 按故事日、时段、地点、在场、最近事件和补充生成图片，写入 `media/scenes/` 并把 `image_url` 写回聊天 header；后台场景页可预览并“按本场状态生成/重新生成”。没有图像服务时返回 503。
- 写入是全量替换；空对象/空数组清空。服务端会去空、去重、截断超长文本并把信任夹到 -100…100。
- 生成时场景状态追加到角色 `scenario` 之后；belief 只注入 `actor_id == 当前发言者` 的那几条，群聊里不会互相看穿。
- 后台「世界 → 场景状态」可从最近会话里选一个单聊/群聊，编辑时间、地点、在场、最近事件和角色认知，也可以点「从最近对话推断」先拿一版预览。
- 分支、导出、备份会带着 header 一起走；没有改动聊天正文。

仍然没做的是全自动每轮更新：推断是用户触发的预览，不会在生成后静默改状态；关系/任务/物品/事件图也还没建。

#### P0-4 文字表情（已替换原图片表情差分）

24 种情绪：`neutral`、`smile`、`laugh`、`shy`、`sad`、`angry`、`surprised`、`thinking`、`sleepy`、`smug`、`confused`、`nervous`、`scared`、`embarrassed`、`excited`、`affectionate`、`pout`、`cold`、`worried`、`relieved`、`bored`、`playful`、`touched`、`determined`。

- 领域模型保留 `EXPRESSION_EMOTIONS`、`expression_label`、`EXPRESSION_STYLES`（默认 `kaomoji`）与离线 `infer_emotion`；原 `CharacterExpressions`、SVG 绘制器、模型重绘/立绘和上传接口已移除。
- 前端 `expressions.ts` 为每种情绪映射一个小黄脸 Emoji 和一个颜文字（如 😊 `(＾▽＾)`、😂 `(≧▽≦)`、😢 `(T_T)`），按用户风格只展示其中一套。
- 模型调用：单聊、续写与群聊生成会挂原生 `expression.pick` 工具，模型只提交情绪 id，后端把工具往返补回对话并继续写正文，最后把情绪写入消息；模型不支持工具时自动去掉 tools 重试并退回离线关键词推断。
- 消息展示：助手消息在角色名旁显示当前风格小标签；平静不显示，用户/旁白消息不显示；头像只使用角色主头像或默认首字头像。
- 风格配置：默认颜文字；顶栏「表情」与设置 → 工具 →「角色表情风格」可随时切小黄脸 Emoji，首次打开高亮「选一下」引导；输入区「表情」菜单按当前风格展示 24 种情绪并一键插入。
- 限制：关键词推断兜底仍是规则而非语义理解；不支持 function calling 的模型无法主动调用 `expression.pick`，会走关键词兜底。

### P1：多角色社会认知

当前群聊是“调度 + 记忆隔离”，下一步是“角色对彼此的心理状态”。

建议增加：

- `ActorBelief`：角色 A 认为角色 B 知道什么、对 A 的态度、是否可信。
- `knowledge` 的可见性：一条事实对哪些角色可见。
- 群 scene 的“误解/澄清/联盟/背叛”事件类型。
- 评测：同一场景下，不同角色对同一事件的反应差异；私密信息不泄漏；关系状态随事件变化。

这是角色扮演产品最容易被感知的“活人感”，比再加一个模型 provider 更有价值。

### P2：通用 Agent 运行层

如果确实要往通用 Agent 走，建议新增 `dimworld-agent`，不要污染现有 `Engine`。

最小闭环：

```text
dimworld-llm    增加 ToolSpec / ToolCall / ToolResult
dimworld-agent  AgentRuntime: Plan -> Act -> Observe -> Reflect
                ToolRegistry / ToolPolicy / RunStore
dimworld-api    POST /api/agent/run（SSE）
dimworld-store  data/agent_runs/<id>.jsonl
dimworld-ext    工具 scope / 权限 / 开关
```

第一版工具只做“角色扮演内可验证的工具”：

- `memory.search` / `memory.write`
- `worldbook.read`
- `chat.search`
- `scene.read` / `scene.update`
- `dice.roll`
- `summary.create`
- `image.generate` / `tts.speak`

### 第一版工具落地状态（2026-12-05）

上面是设计口径，下面是代码里实际注册的内置工具。工具名以 `build_registry` 为准；
`image.generate` / `tts.speak` 只有在服务端配置了图像/TTS 端口、且对应扩展开关打开时
才会出现在目录里，避免列表里出现必然 503/403 的空工具。

| 工具 | 权限 | 能力 | 落地状态 |
| --- | --- | --- | --- |
| `chat.search` | read | 本地存储 | 已上线 |
| `memory.search` | read | 本地存储 | 已上线 |
| `memory.write` | write | 本地存储 | 已上线 |
| `dice.roll` | read | 纯函数 | 已上线 |
| `observation.read` | read | 本地轨迹 | 已上线 |
| `worldbook.read` | read | 本地存储 | 新增 |
| `character.read` | read | 本地存储 | 新增 |
| `scene.read` | read | 本地存储 | 新增 |
| `scene.update` | write | 本地存储 | 新增 |
| `summary.create` | read | 内部模型调用 | 新增；只返回候选，不落库 |
| `image.generate` | write | network + filesystem | 新增；按服务配置出现 |
| `image.edit` | write | network + filesystem | 新增；工作区源图 → `/images/edits` 或 `local-img2img` |
| `tts.speak` | write | network + filesystem | 新增；按服务配置出现 |
| `translate` | read | 内部模型调用 | 新增；只返回译文，不写聊天 |
| `asr.transcribe` | write | filesystem | 新增；按 `local-asr` AIPC 门槛出现 |
| `ocr.extract` | write | filesystem | 新增；按 `local-ocr-npu` AIPC 门槛出现 |
| `web.search` | read | network | 新增；中文搜狗、其他 Bing RSS，返回去重标题/链接/摘要 |
| `web.fetch` | read | network | 新增；只读公开 http/https 文本，拒绝本机/内网 |
| `file.list` / `file.read` | read | filesystem | 新增；限定 `agent-workspace` |
| `file.write` | write | filesystem | 新增；写工作区，逐次审批 |
| `shell.run` | write | process + filesystem | 新增；工作区命令，逐次审批 |

因此 2026-12-05 的第一版目录只有 **16 个**内置工具（5 个原有 + 5 个角色扮演 +
6 个通用）。2026-12-06 扩到 39 个（未配置本地媒体）或 44 个（本地媒体全开）；
`scene.update`、媒体工具、`file.write` 和 `shell.run` 是写工具，默认“只读”模式
不会执行，需要切到“标准”或“全部能力”并逐次审批。

运行上下文由右侧 Agent 前端从当前单聊注入：每次运行请求带 `actor_id` 和
`chat_id`，`character.read`（不传 id 时）、`scene.read`、`scene.update`、
`summary.create` 都依赖它。群聊暂不注入，`scene.*` 在群聊里会返回
“当前运行没有角色上下文”，这是已知限制，不是工具缺失。

同一个工作区连续追问时，前端会把最近 12 条 user/assistant 消息作为
`history` 传给运行层；后端按对话消息插在当前目标之前，工具轨迹不复用。
点“新任务”清空这段上下文。这样普通问答能记住上一轮，不再把每次发送都
当成“第一条消息”。

第一版不做：

- 任意绝对路径、整盘文件系统或浏览器自动化工具。
- 无确认的写操作。
- 无步数/预算上限的自主循环。

运行层必须有：

- 最大步数、最大 token、最大时长、取消传播。
- 工具级读写权限和确认。
- 每步 trace：计划、工具、参数、结果、错误、耗时、token。
- 失败恢复：重试、换工具、降级、终止。
- 任务级评测：20 个固定任务 + 取消/并发/MCP 运行层用例，记录成功率、工具选择准确率、参数准确率、平均步数、越权次数。

### P3：产品化能力

- 同一租户的多副本共享存储、租户热加载/令牌轮换、远程同步。
- 电话式低延迟双工、通话归档与更高质量的中文流式识别（当前已有 SAPI 流式 ASR + TTS + 打断，但准确率和延迟仍受系统识别器限制）。
- 场景图与视觉一致性（图片表情差分已移除，改为文字表情；视觉一致性只保留头像与场景图）。
- 扩展 bundle 的加载与沙箱。
- 真实多厂商 provider 验证和 CI runner。

这些是“平台化”成本，不是当前角色扮演主链的瓶颈。

---

## 6. 建议的验收指标

### 角色扮演

| 指标 | 建议口径 |
|---|---|
| 角色一致性 | 固定 20 个场景、每场景 20–30 轮，人工/LLM 评分角色用词、立场、行为逻辑 |
| 知识边界 | 固定 50 个“角色不该知道”的问题，统计拒绝/含糊/越界比例 |
| 记忆召回 | 第 5 轮注入事实，第 30/100 轮提问，统计正确召回率与矛盾率 |
| 多角色隔离 | 悄悄话/私密记忆场景，统计泄漏次数 |
| 叙事连贯 | 统计无因果跳转、重复句、复读、时间倒退 |
| 成本/延迟 | 每轮 prompt/completion token、p95 首字延迟、完整回复时长 |

### 通用 Agent

| 指标 | 建议口径 |
|---|---|
| 任务成功率 | 20 个固定任务，端到端完成率 |
| 工具选择准确率 | 该调用工具时是否调用、是否选对工具 |
| 参数准确率 | 工具参数是否符合 schema 和业务约束 |
| 恢复率 | 工具失败/超时后能否换路径完成 |
| 越权次数 | 未授权写操作、越界读操作次数，必须为 0 |
| 成本/步数 | 每任务 token、工具调用次数、墙钟时间 |

---

## 7. 最终判断

### 角色扮演 Agent

**基础能力基本完整，产品成熟度早期。**

- 强在：角色卡、prompt 编排、世界书、分作用域记忆、群聊调度、单聊控制、工程安全。
- 弱在：知识边界、记忆治理、世界状态、多角色社会认知、语音/多模态、角色评测。
- 下一步不是继续堆角色卡字段，而是把“记忆边界 + 场景状态 + 评测”做扎实。

### 通用 Agent

**基础能力不完整。**

- 缺工具调用、工具注册、权限沙箱、规划循环、任务状态、任务评测。
- 现有“设定师”是窄工作流，不是通用 Agent。
- 如果要做，应该新增运行层，而不是把角色扮演的 `Engine` 改成万能 Agent。

### 如果只做一件事

**先做 P0-1 的角色扮演评测基线。**

因为“记忆更强”“世界状态更真”“多角色更活”这些改进，没有固定场景和指标就无法判断是否真的变好；先有评测，再扩能力，返工最少。

---

## 附录：主要参考来源

### 学术与评测

- CharacterEval: A Chinese Benchmark for Role-Playing Conversational Agent Evaluation（ACL 2024）  
  https://aclanthology.org/2024.acl-long.638/
- CoSER: A Comprehensive Literary Dataset and Framework for Training and Evaluating LLM Role-Playing and Persona Simulation  
  https://arxiv.org/abs/2502.09082
- Memory-Driven Role-Playing: Evaluation and Enhancement of Persona Knowledge Utilization in LLMs（MREval）  
  https://aclanthology.org/2026.findings-acl.1175.pdf
- MemRole: From Memories to Decisions for Long-Horizon Reasoning in Role-Playing Agents  
  https://arxiv.org/html/2611.01778v1
- ReverieMem: Staying In Character: Role-Playing Agents with Perspective-Bounded Memory  
  https://arxiv.org/html/2606.25632
- Generative Agents: Interactive Simulacra of Human Behavior  
  https://dl.acm.org/doi/10.1145/3586183.3606763
- Role Consistency in Role-Playing Agents: A Survey of Evaluation, Memory, Reasoning, Alignment, and Safety  
  https://aclanthology.org/2026.findings-emnlp.625.pdf

### 通用 Agent

- From Language to Action: A Review of Large Language Models as Autonomous Agents and Tool Users  
  https://arxiv.org/html/2508.17281
- The Landscape of Emerging AI Agent Architectures for Reasoning, Planning, and Tool Calling: A Survey  
  https://arxiv.org/html/2404.11584
- Survey on Evaluation of LLM-based Agents  
  https://arxiv.org/pdf/2503.16416

### 产品与交互

- SillyTavern Documentation  
  https://docs.sillytavern.app/
- SillyTavern World Info  
  https://docs.sillytavern.app/usage/core-concepts/worldinfo/
- PersonaChat  
  https://personachat.app/
- CrushOn.AI  
  https://chat.crushon.ai/
- FLAI  
  https://www.getflai.cn/
- Character.AI Character Calls & Voice FAQ  
  https://characterai.zendesk.com/hc/en-us/articles/23957274129691-Character-Calls-Voice-FAQ

### 安全与治理

- Toward an Ethic of Synthetic Relationality: Identity, Intimacy, and Risk in AI-Mediated Roleplay Environments（AAAI）  
  https://ojs.aaai.org/index.php/AIES/article/view/36560/38698
- Beyond Her: Safety Dynamics in Role-play AI Companions  
  https://arxiv.org/html/2606.28968v1
- 专家解读｜智能向善 构建人机和谐共生的治理新范式（中央网信办）  
  https://www.cac.gov.cn/2026-04/10/c_1777558285548271.htm

### 市场观察（厂商调查，仅作趋势参考）

- The State of AI Companions 2026（Bae，1,247 人调查）  
  https://bae.ppl.studio/the-state-of-ai-companions-2026.pdf
