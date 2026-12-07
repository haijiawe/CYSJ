# dimworld-services 目录规则

- 先按能力分：音频、图像、浏览器、记忆、本地技能、系统语音；不要按 `utils/`、`helpers/`、`common/` 分。
- 新后端实现放进对应能力文件；只有跨两个以上能力的媒体辅助函数才放 `src/lib.rs`。
- 端口 trait 和请求/响应类型保持公开；后端结构体可以按需公开，但不要把内部字段暴露成公开 API。
- `tests.rs` 只放单元测试；测试需要内部函数时用 `pub(crate)`，不要为了测试把整块实现改成公开。
- 不改公开 API、不改默认后端选择、不改 `include_str!` / `include_bytes!` 的相对路径。
- 门禁：`cargo test -p dimworld-services --all-targets`、`cargo clippy -p dimworld-services --all-targets -- -D warnings`。
