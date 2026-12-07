# dimworld-store 目录规则

## 放置

- 存储门面、路径布局、聊天/角色/群/设置/备份实现放 `src/lib.rs`；新增独立格式或编解码放 `src/cards/` 或对应子目录。
- 测试放 `src/tests/` 或模块内 `mod tests`；外部集成测试放 `tests/`。
- `src/legacy/` 只读，不参与编译；不要在这里新增或修改实现。
- 不改磁盘目录布局、不改 JSONL 字段；旧数据必须原样可读。

## 模块路径

- 用 `#[path = "<dir>/<file>.rs"]` 保持 `crate::<module>` 不变。
- `Store`、`StoreError`、`safe_id` 等公开符号继续从 crate 根导出。

## 边界

- 不改业务行为、不改公开 API、不升级依赖。
- 写文件必须临时文件 + rename；不要绕过 `Store` 直接写数据目录。
- 门禁：
  - `cargo check -p dimworld-store`
  - `cargo test -p dimworld-store --all-targets`
  - `cargo clippy -p dimworld-store --all-targets -- -D warnings`
