# dimworld-api 目录规则

## 放置

- 新文件先选 `src/<domain>/`，不要往 `src/` 根新增实现文件。
- `src/agent/` 只放 Agent HTTP 入口、工具注册和审批；运行循环不要放这里。
- `src/chat/` 放聊天生成/群聊/消息/场景；角色资产放 `src/characters/`；记忆召回放 `src/memory/`。
- `src/creation/` 放设定师、小说、考证；不要和 `src/agent/creator.rs`（Agent 创作工具）混在一起。
- 真正跨 3 个以上领域、且不含业务词的纯函数才考虑 `src/shared/`；当前没有该目录，不要提前建。
- 测试放对应模块的 `tests.rs` 或 `src/tests/`，不要在生产模块里堆长测试。

## 模块路径

- 用 `#[path = "<dir>/<file>.rs"] mod <name>;` 保持 `crate::<module>` 不变。
- `agent`、`characters`、`media`、`memory` 使用目录 `mod.rs`，模块名不变。
- 公开类型继续从 crate 根或原模块 re-export；不要为了目录调整改外部 import。

## 边界

- 不改业务行为、不改公开 API、不升级依赖。
- 路由只做参数校验、状态读取和响应拼装；领域规则放 `dimworld-domain` / `dimworld-core`。
- 不直接操作生产数据目录；测试用临时目录。
- 门禁：
  - `cargo check -p dimworld-api`
  - `cargo test -p dimworld-api --all-targets`
  - `cargo clippy -p dimworld-api --all-targets -- -D warnings`
  - 全量：`cargo test --workspace --all-targets`
