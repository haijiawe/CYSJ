# dimworld-agent 目录规则

## 放置

- 新文件先选 `src/mcp/`、`src/run/`、`src/sandbox/` 或对应单文件模块；不要往 `src/` 根新增实现文件。
- MCP 协议/配置放 `src/mcp/`；运行循环与运行轨迹放 `src/run/`；进程约束放 `src/sandbox/`。
- 规划器放 `src/planner.rs`；多 Agent 协作放 `src/team.rs`。
- 测试放模块内 `mod tests` 或 `src/tests.rs`；外部集成测试放 `tests/`。

## 模块路径

- 用 `#[path = "<dir>/<file>.rs"]` 保持 `crate::<module>` 不变。
- 公开类型继续从 `src/lib.rs` re-export；不要为了目录调整改外部 import。

## 边界

- 不改业务行为、不改公开 API、不升级依赖。
- 运行层不直接依赖角色扮演业务；新增能力通过 `Tool` 注册。
- 门禁：
  - `cargo check -p dimworld-agent`
  - `cargo test -p dimworld-agent --all-targets`
  - `cargo clippy -p dimworld-agent --all-targets -- -D warnings`
