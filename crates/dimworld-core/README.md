# dimworld-core

门面层：把存储、提示词编译、模型端口装成 `Engine`。领域类型在 `dimworld-domain`，持久化在 `dimworld-store`。

## 目录

| 目录/文件 | 负责什么 |
| --- | --- |
| `src/lib.rs` | `Engine`、上下文输入、生成流程和公开 re-export |
| `src/time/story_time.rs` | 故事内时间轴、消息的“第几天”标记 |
| `src/tests/` | Engine 与时间轴回归测试 |

```text
src/
├─ lib.rs
├─ time/story_time.rs
└─ tests/mod.rs
```

`story_time` 用 `#[path = "time/story_time.rs"]` 保持 `crate::story_time` 不变。
