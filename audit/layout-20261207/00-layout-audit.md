# 源码目录审计（2026-12-07）

对象：`E:\GitHub\CYSJ-hybrid-20261203`，分支 `main`（原 `refactor/layout-audit` 已合入并删除）。

## 1. 构建边界与门禁

- 语言/构建：Rust workspace（`crates/*` + `examples/*`），前端为零构建静态 JS/CSS，`web/assets/dist/` 是生成的 bundle。
- Rust 入口：各 crate 的 `src/lib.rs`；可执行入口是 `dimworld-cli/src/main.rs`。
- 前端入口：`web/index.html`、`web/agent.html`、`web/backstage.html`、`web/browser.html`，统一加载 `web/assets/dist/*.bundle.js`。
- 测试：crate 内 `tests.rs`、`src/tests/`，以及 `crates/*/tests/`。
- 门禁：
  - `cargo check --workspace`
  - `cargo test --workspace --all-targets`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `node --experimental-vm-modules tools/check-esm.mjs`
  - `node tools/check-boundary.mjs`
  - `node tools/check-openapi-routes.mjs`
  - 前端改动后 `web/build-bundles.ps1`

## 2. 源码根盘点

| 源码根 | 文件数 | 现在混了哪些职责 | 建议目录 | 迁移风险 |
| --- | ---: | --- | --- | --- |
| `crates/dimworld-api/src/` | 34（根 1，已完成） | Agent HTTP/工具、聊天生成、群聊、角色资产、记忆/召回/向量、小说/设定师/考证、媒体、系统设置、浏览器 UI | `agent/`、`chat/`、`characters/`、`memory/`、`creation/`、`media/`、`browser/`、`settings/`、`tests/` | 高：26 个根模块互相 `super::*`，必须用 `#[path]` 保持 `crate::<module>` 不变 |
| `crates/dimworld-agent/src/` | 9（根 4，已完成） | 运行循环、规划器、MCP 客户端/配置、进程沙箱、运行轨迹、多 Agent 团队、测试 | `runtime/`、`planner/`、`mcp/`、`sandbox/`、`run/`、`team/` | 中：公开类型多，运行层与 MCP 耦合深 |
| `crates/dimworld-store/src/` | 8（根 1，已完成） | 存储门面、SQLite/FTS 索引、PNG 角色卡、角色/群/设置/用量、测试 | `assets/`、`index/`、`usage/`、`settings/`、`cards/` | 中：`lib.rs` 是门面，移动后要保留 re-export |
| `crates/dimworld-core/src/` | 3（根 1，已完成） | `Engine` 门面、故事内时间轴、测试 | `engine/`、`time/` | 低到中：依赖 domain/prompt/store |
| `crates/dimworld-domain/src/` | 3（根 1，已完成） | 领域类型、聊天模型、测试 | `chat/`、`assets/`、`generation/` | 高：公开类型和磁盘格式多，必须先冻结 API |
| `crates/dimworld-prompt/src/` | 3（根 1，已完成） | 提示词编译器、世界书、测试 | `compiler/`、`world_info/` | 中：纯函数，可用 golden 测试兜底 |
| `crates/dimworld-services/src/` | 8（根 8，已完成） | TTS/ASR/OCR、图像后端、浏览器 CDP、embedding/向量、Windows 语音/本地技能 | `audio.rs`、`image.rs`、`browser.rs`、`memory.rs`、`local.rs`、`speech.rs`、`error.rs` + `tests/` | 中：单文件 2848 行已按能力拆开；`include_str!`/`include_bytes!` 文件深度未变 |
| `crates/dimworld-cli/src/` | 1 | 启动参数、装配 | 保持 `main.rs` | 低 |
| `crates/dimworld-contract/src/` | 1 | HTTP 协议类型 | 保持 `lib.rs` | 低 |
| `crates/dimworld-ext/src/` | 1 | 扩展宿主 | 保持 `lib.rs` | 低 |
| `crates/dimworld-llm/src/` | 1 | 模型供应商客户端 | 保持 `lib.rs` | 低 |
| `crates/dimworld-sdk/src/` | 1 | 对外 SDK | 保持 `lib.rs` | 低 |
| `web/` | 60（44 JS / 10 CSS / 5 HTML） | 页面入口、`assets/app/` 27 个业务模块、`assets/` 13 个共享脚本、生成 bundle | 保持 `assets/app/` 功能分群，补 `web/README.md` 与 `web/AGENTS.md` | 中：HTML 仍引用 `assets/dist/*`，不能改 bundle 契约 |

## 3. 入口 / 测试 / 生成物

- 入口：各 crate `lib.rs`；`dimworld-cli/src/main.rs`；`web/assets/app.js` 是前端 barrel。
- 测试：`dimworld-api/src/tests/{mod,part1,part2}.rs`；`dimworld-agent/tests/`、`dimworld-core/tests/`、`dimworld-store/tests/`；其余 crate 的 `tests.rs`。
- 生成物：`web/assets/dist/`（bundle）、`target/`、部署目录的 exe/web 副本；不搬、不手改。
- 夹具/模板：`content/starter-packs/`、`deploy/tenants/`、`tests/e2e/`；与源码分离，保持原位。
- 平台相关：`dimworld-services` 的 `CdpBrowser`、`WindowsSpeechMedia`；`tools/windows-speech/bin/SpeechTool.exe`；`tools/browser-cdp.mjs`。
- `include_str!`/`include_bytes!`：现在在 `dimworld-services/src/browser.rs` 与 `speech.rs`，仍引用 `tools/browser-cdp.mjs` 与 `tools/windows-speech/bin/SpeechTool.exe`；因为仍在 `src/` 扁平层，相对路径深度与拆分前一致。

## 4. 建议推进顺序

1. `dimworld-api` 做样板：只移动文件，不改行为；用 `#[path]` 保持模块路径，根目录只留 `lib.rs`。
2. 样板验证通过后，再按 `dimworld-agent` → `dimworld-store` → `dimworld-core` → `dimworld-domain` → `dimworld-prompt` → `dimworld-services` 推进。
3. 每个 crate 一个 commit，提交信息：
   `refactor(<package>): organize by feature domain`
4. 每完成一个 crate，补该 crate 的 `README.md` 与 `AGENTS.md`，再跑单包测试和 clippy。
5. 全部完成后再跑 workspace 测试、ESM/边界/OpenAPI 检查和文档链接检查。

## 5. 样板包目标树（dimworld-api）

```text
crates/dimworld-api/src/
├─ lib.rs                 # 模块清单、公开 re-export、router 装配
├─ agent/
│  ├─ mod.rs              # Agent HTTP 入口
│  ├─ approval.rs
│  ├─ aux_stream.rs
│  ├─ coding/{mod.rs,tests.rs}
│  ├─ creator.rs
│  ├─ general.rs
│  ├─ media.rs
│  └─ tests.rs
├─ browser/ui.rs
├─ chat/{director,ensemble,generate,groups,messages,scene}.rs
├─ characters/{mod.rs,expressions.rs}
├─ creation/{creator.rs,research.rs,novel/{mod.rs,normalize.rs,tests.rs}}
├─ media/mod.rs
├─ memory/{mod.rs,recall.rs,vectors.rs}
├─ settings/{prefs.rs,system.rs,mcp.rs}
└─ tests/{mod.rs,part1.rs,part2.rs}
```

模块名保持不变，例如：

```rust
#[path = "chat/generate.rs"]
mod generate;

#[path = "agent/coding/mod.rs"]
mod agent_coding;
```

这样 `crate::generate`、`crate::agent_coding` 等现有路径不变，外部 import 和公开 API 不受影响。

## 6. 执行结果

| 包 | 根 `.rs` 前 → 后 | 提交 | 单包门禁 |
| --- | --- | --- | --- |
| `dimworld-api` | 26 → 1 | `ab31e53` | 227 passed；clippy 通过 |
| `dimworld-agent` | 9 → 4 | `315cbe2` | 通过 |
| `dimworld-store` | 8 → 1 | `64f2e76` | 31 + 2 passed；clippy 通过 |
| `dimworld-core` | 3 → 1 | `767f2f1` | 通过 |
| `dimworld-domain` | 3 → 1 | `3da6109` | 25 passed；clippy 通过 |
| `dimworld-prompt` | 3 → 1 | `76799bc` | 38 passed；clippy 通过 |
| `dimworld-services` | 2 → 8（含 `tests/`） | `540b87d`、`dbb7aa8` | 21 passed + 1 ignored；clippy 通过 |

全量门禁：

```text
cargo test --workspace --all-targets
test result: ok. 462 passed; 0 failed; 4 ignored

cargo clippy --workspace --all-targets -- -D warnings
Finished `dev` profile ...
```

`web/assets/app/` 已有业务分群，未改 bundle 契约；已补 `web/README.md` 与 `web/AGENTS.md` 说明页面入口和放置规则。`dimworld-cli`、`dimworld-contract`、`dimworld-ext`、`dimworld-llm`、`dimworld-sdk` 保持单文件。