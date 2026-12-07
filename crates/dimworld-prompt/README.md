# dimworld-prompt

提示词编译器：把角色卡、世界书、历史和预算编译成一次请求的 messages。核心约束是纯函数，可用 golden 向量钉住语义。

## 目录

| 目录/文件 | 负责什么 |
| --- | --- |
| `src/lib.rs` | 提示词编译、世界书扫描、token 预算、公开类型 |
| `src/tests/` | golden 向量与回归测试 |
| `src/legacy/world_info.rs` | 恢复快照残留的未编译片段，仅作参考 |

```text
src/
├─ lib.rs
├─ tests/mod.rs
└─ legacy/world_info.rs
```

`legacy/` 不在 `lib.rs` 声明，不参与编译。
