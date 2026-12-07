# dimworld-prompt 目录规则

- 新实现先放 `src/lib.rs` 的对应纯函数区，或新建明确领域子目录；不要按 `utils/`、`helpers/` 分。
- 测试放 `src/tests/`；golden 数据必须跟测试走。
- `src/legacy/` 只读，不参与编译；不要在这里新增代码。
- 不改公开 API、不改提示词默认顺序和预算语义。
- 门禁：`cargo test -p dimworld-prompt --all-targets`、`cargo clippy -p dimworld-prompt --all-targets -- -D warnings`。
