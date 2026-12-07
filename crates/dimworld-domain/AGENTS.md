# dimworld-domain 目录规则

- 新文件先选 `src/chat/` 或对应领域；`src/lib.rs` 只放跨聊天域的核心类型和公开导出。
- 聊天文件/消息/设置放 `src/chat/`；不要按 `models/`、`dto/` 这类横切目录分。
- 不改字段名、序列化形状和磁盘格式；旧数据必须原样可读。
- 用 `#[path]` 保持模块路径不变。
- 门禁：`cargo test -p dimworld-domain --all-targets`、`cargo clippy -p dimworld-domain --all-targets -- -D warnings`。
