# dimworld-api

HTTP/SSE 层。这个 crate 只做协议适配、路由和请求/响应编排；运行循环在 `dimworld-agent`，领域类型在 `dimworld-domain`，持久化在 `dimworld-store`，媒体/向量适配在 `dimworld-services`。

## 目录

`src/lib.rs` 只保留模块清单、公开 re-export、共享状态和 `router` 装配。实现按功能域分目录。

| 目录 | 负责什么 | 边界 |
| --- | --- | --- |
| `src/agent/` | Agent HTTP 入口、审批、规划辅助、通用工具、代码工具、创作工具、MCP 管理、Agent 媒体工具 | 不实现 Agent 运行循环；权限由 `dimworld-agent` 决定 |
| `src/browser/` | 内置浏览器页面与 CDP 展示接口 | 浏览器进程和 CDP 适配在 `dimworld-services` |
| `src/chat/` | 单聊生成、群聊、消息、场景、导演、群聊接话 | 不直接读写 JSONL；通过 `dimworld-store` |
| `src/characters/` | 角色卡 CRUD、头像、演员档案、导入导出、表情差分 | 角色领域类型在 `dimworld-domain` |
| `src/creation/` | 驻团设定师、小说导入/改编、设定考证与草稿箱 | 创作管线不直接改用户原稿 |
| `src/media/` | TTS、翻译、生图等媒体路由 | 具体后端在 `dimworld-services` |
| `src/memory/` | 记忆 CRUD、召回算法、向量索引路由 | 召回打分是纯函数；向量存储在 `dimworld-services` |
| `src/settings/` | 用户偏好、服务设置、MCP 配置管理 | 不承载聊天业务规则 |
| `src/tests/` | HTTP/SSE 回归测试 | 测试数据用临时目录，不碰生产数据 |

## 完整源码树

```text
src/
├─ lib.rs
├─ agent/
│  ├─ mod.rs
│  ├─ approval.rs
│  ├─ aux_stream.rs
│  ├─ coding/{mod.rs,tests.rs}
│  ├─ creator.rs
│  ├─ general.rs
│  ├─ media.rs
│  └─ tests.rs
├─ browser/ui.rs
├─ chat/{director,ensemble,generate,groups,messages,scene}.rs
├─ characters/{mod.rs,expressions.rs}
├─ creation/
│  ├─ creator.rs
│  ├─ research.rs
│  └─ novel/{mod.rs,normalize.rs,tests.rs}
├─ media/mod.rs
├─ memory/{mod.rs,recall.rs,vectors.rs}
├─ settings/{prefs.rs,system.rs,mcp.rs}
└─ tests/{mod.rs,part1.rs,part2.rs}
```

## 模块路径

目录只改变文件位置，不改变模块路径。`src/lib.rs` 用 `#[path]` 把原模块名继续挂在 crate 根：

```rust
#[path = "chat/generate.rs"]
mod generate;

#[path = "agent/coding/mod.rs"]
mod agent_coding;
```

因此 `crate::generate`、`crate::agent_coding`、`crate::agent_approval` 等路径保持不变，外部 import 和公开 API 不受影响。

## 新增文件

先选功能域目录，再在 `src/lib.rs` 增加 `#[path = "<dir>/<file>.rs"] mod <name>;`。不要往 `src/` 根新增实现文件，也不要把业务代码放进 `src/tests/`。
