`dimworld-api::router(state)` 仍然是普通 `Router`，可以 `nest` 进已有 axum 服务；低层装配示例见 `examples/embed`，一条依赖示例见 `examples/host-sdk`，只拿提示词见 `examples/prompt-only`：

```powershell
cargo run -p embed-example
# http://127.0.0.1:18001/host/ping
# http://127.0.0.1:18001/Dimworld/

cargo run -p host-sdk-example
# http://127.0.0.1:18002/

cargo run -p prompt-only-example
# messages=7 tokens=96 tokenizer=o200k_base exact=true
```

这条“导出包离开原仓库”的路径已经用工作区外的临时 Cargo 项目验证：只依赖导出的 `dimworld-sdk`，编译、health 和首页 200 都通过；`dimworld-prompt` 导出包也在另一个临时项目里跑通。

接入细节、数据兼容、自定义 `ModelPort`、许可边界见 [`docs/共享层接入指南.md`](docs/共享层接入指南.md)。

---

## 9. 开发命令

```powershell
cargo fmt --all
cargo check --workspace --all-targets
cargo test --workspace
Get-ChildItem web/assets/*.js, web/assets/app/*.js, web/assets/backstage/*.js | ForEach-Object { node --check $_.FullName }
# 改动 web/assets 后重打前端；产物在 web/assets/dist
powershell -ExecutionPolicy Bypass -File web/build-bundles.ps1
node --experimental-vm-modules tools/check-esm.mjs
# 许可与来源边界：MIT、无 vendored 前端、无 copyleft 依赖、无上游源码版权头
node tools/check-boundary.mjs
# 起好服务后，用真浏览器跑一遍首屏 / 发一轮 / 刷新落盘（需要本机有 Chrome 或 Edge）
node tools/browser-smoke.mjs --base http://127.0.0.1:8000
# 带上样式基线，颜色 / 字体 / 圆角 / 布局方式变了就报差异
node tools/browser-smoke.mjs --base http://127.0.0.1:8000 --digest tests/ui-style-baseline.json
```

样式基线的口径：只比 `background-color`、`color`、`font-family`、`font-size`、`line-height`、`border-radius`、`display`、`padding`、`gap`、`flex-direction`，**不比宽高和像素截图**——后者随系统字体和 Chrome 小版本漂移，基线会天天红。基线文件是 `tests/ui-style-baseline.json`，故意不改就重跑一次即可重写。

CI 三个 job：`test` 跑 fmt / check / clippy / 可移植清单 / cargo test / 前端语法 / 模块图 / 许可边界；`test-windows` 在 Windows 原生跑 fmt / check / clippy / cargo test；`ui` 用 `tools/ui-fixture.mjs` 造固定夹具、`tools/mock_openai.mjs` 当假模型，起真 `dimworld-cli` 之后用 headless Chrome 跑冒烟和样式基线，截图作为 artifact 上传。三条都不需要真实模型 key。

CI 在 `.github/workflows/ci.yml`；接口契约见 [`docs/openapi.yaml`](docs/openapi.yaml)。当前测试分布：API 124、contract 2、core 29、domain 20、ext 3、llm 17、prompt 40、SDK 4、services 12、store 47、CLI 3、agent 15（14 个单测 + 1 个 20 任务评测，共 316），另有 1 个 SDK 文档测试（共 317 passed）；唯一 ignored 是 core 的 1 个文档测试。

> 恢复说明：以上 317 条是原始工程口径。当前恢复工程可运行测试为 **302 passed、0 failed、1 ignored doctest**；差额主要来自 `dimworld-agent/src/tests.rs` 等测试文件未恢复，不代表原测试全部通过。以 `cargo test --workspace` 和 `RECOVERY-STATUS-20261203.md` 为准。MCP 管理已支持运行时增删改查、OAuth 授权码 + PKCE、配置路径持久化、refresh token 回写、resources/prompts 客户端复用、OAuth token 后台与 Agent 启动前自动续期；细节见 `SOURCE-RECOVERY-AUDIT-20261203.md` 第 13、14、15 节。

进一步的设计说明见 [`docs/共享层与协议架构.md`](docs/共享层与协议架构.md)、[`docs/共享层接入指南.md`](docs/共享层接入指南.md)、[`docs/UI布局方案.md`](docs/UI布局方案.md)、[`docs/许可与来源说明.md`](docs/许可与来源说明.md)。

## 10. 许可

本仓库代码与素材均由本项目自行编写。许可是 `MIT`，可以自由嵌入闭源项目、商用或对外提供服务，保留版权声明即可。
