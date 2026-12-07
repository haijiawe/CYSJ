# dimworld-domain

领域层：只放类型和纯规则，不做 IO。字段名沿用角色卡 v2、聊天消息、世界书等磁盘格式，保证旧数据可导入。

## 目录

| 目录/文件 | 负责什么 |
| --- | --- |
| `src/lib.rs` | 角色、世界书、记忆、群组、预设等核心领域类型 |
| `src/chat/mod.rs` | 聊天文件、消息、聊天设置、分支/时间线相关模型 |
| `src/tests/` | 领域类型与磁盘格式回归测试 |

```text
src/
├─ lib.rs
├─ chat/mod.rs
└─ tests/mod.rs
```

`chat` 使用目录 `mod.rs`，`crate::chat` 路径不变。
