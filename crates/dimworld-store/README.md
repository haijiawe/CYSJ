# dimworld-store

文件存储层。JSONL 是聊天真源，索引只是加速层；写文件统一走“临时文件 + rename”，避免中途崩溃写坏聊天。

## 目录

| 目录/文件 | 负责什么 | 边界 |
| --- | --- | --- |
| `src/lib.rs` | `Store` 门面、路径布局、聊天/角色/群/设置/备份/搜索等实现 | 不做 HTTP、不拼提示词 |
| `src/cards/png.rs` | PNG 角色卡 `tEXt` 块读写 | 只处理卡片块，不解码像素 |
| `src/tests/` | 存储层回归测试 | 用临时目录，不碰生产数据 |
| `src/legacy/` | 2026-12-03 恢复时留下的未编译片段/旧索引草稿 | **不参与编译，不要在这里新增代码**；仅作恢复参考 |

## 完整源码树

```text
src/
├─ lib.rs
├─ cards/png.rs
├─ tests/mod.rs
└─ legacy/
   ├─ characters.rs
   ├─ groups.rs
   ├─ index.rs
   ├─ settings.rs
   └─ usage.rs
```

## 说明

`legacy/` 里的文件没有在 `lib.rs` 声明，也没有被其他模块引用；它们是恢复快照里残留的 impl 片段或旧索引草稿。保留原文件是为了不丢恢复线索，不参与构建。若确认不再需要，应单独提交删除，不要混在目录重构里。
