# dimworld-core 目录规则

- 新文件先选 `src/time/` 或对应领域；`src/lib.rs` 只放门面、装配和公开导出。
- 时间轴实现放 `src/time/`；测试放 `src/tests/`。
- 用 `#[path = "<dir>/<file>.rs"]` 保持 `crate::<module>` 不变。
- 不改公开 API、不改生成行为、不升级依赖。
- 门禁：`cargo test -p dimworld-core --all-targets`、`cargo clippy -p dimworld-core --all-targets -- -D warnings`。
