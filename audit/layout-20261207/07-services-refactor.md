# dimworld-services 目录重构记录

日期：2026-12-07

## 目标与边界

- 不改公开 API、不改默认后端选择、不改业务行为。
- 先按 crate 构建边界；crate 内按能力域分。
- 根目录 `src/*.rs` 从 2 个（`lib.rs`、`tests.rs`）收敛到 1 个入口 `lib.rs`。
- `include_str!("../../../tools/browser-cdp.mjs")` 与 `include_bytes!("../../../tools/windows-speech/bin/SpeechTool.exe")` 的文件深度不变，路径不修。

## 重构前

`crates/dimworld-services/src/lib.rs` 2848 行，单文件包含：

| 区块 | 行号 | 内容 |
| --- | --- | --- |
| 错误 | 24–39 | `ServiceError` |
| 共享 HTTP | 41–50 | `client()`、`trim_base()` |
| 图片扩展名 | 52–64 | `image_extension()` |
| 音频 | 66–299 | TTS、文件转写、流式 ASR、OCR |
| 图像 | 161–242、434–1412 | 端口、OpenAI/Pollinations/ComfyUI、路由 |
| 浏览器 | 301–433 | `BrowserPort`、`CdpBrowser` |
| 记忆 | 1413–2086 | Embedding、JSON 向量索引、`chunk_text` |
| 本地技能 | 2095–2436 | `LocalSkillMedia` |
| 系统语音 | 2438–末尾 | `WindowsSpeechMedia` |

`tests.rs` 535 行，原在 crate 根，依赖 lib 根部的 `use` 和私有辅助函数。重构后移到 `src/tests/mod.rs`，crate 根只留 8 个 `.rs`。

## 重构后

```text
crates/dimworld-services/src/
├─ lib.rs       207 行：公开 re-export、client/trim_base/truncate、媒体辅助函数
├─ error.rs      18 行：ServiceError
├─ audio.rs     163 行：TTS / 转写 / 流式 ASR / OCR
├─ image.rs    1084 行：图像端口与四个后端
├─ browser.rs   140 行：CDP 浏览器
├─ memory.rs    685 行：Embedding 与向量索引
├─ local.rs     348 行：Intel AI PC 技能桥接
├─ speech.rs    268 行：Windows SAPI
└─ tests/mod.rs 535 行：单元测试
```

模块路径通过 `pub use` 保持：`dimworld_services::TtsRequest`、`ImagePort`、`BrowserPort`、`VectorStore`、`ServiceError` 等外部 import 不变。

## 处理的关键依赖

- `truncate()` 被 TTS、图像、浏览器、记忆多处使用：留在 `lib.rs`，子模块通过 `super::*` 使用。
- `client()`、`trim_base()` 是共享 HTTP helper：留在 `lib.rs`，可见性为 `pub(crate)`。
- `newest_png_after()`、`clean_skill_text()`、`parse_ocr_text()`、`temp_path()`、`command_tail()`、`strip_ansi()`、`parse_generated_image_path()` 同时被本地技能和系统语音使用：移到 `lib.rs`，改为 `pub(crate)`，避免兄弟模块互相依赖。
- `tests.rs` 依赖的私有实现（`pollinations_url`、`comfy_size`、`apply_comfy_template`、`contains_comfy_placeholder`、`hash_embed`、`PollinationsImage::model_name`、`LocalSkillMedia.skills_root`）改为 `pub(crate)`，不扩大 crate 外部 API。
- `include_str!` / `include_bytes!` 所在文件仍在 `src/` 扁平层，相对路径深度与重构前一致。

## 门禁结果

```text
cargo test -p dimworld-services
test result: ok. 21 passed; 0 failed; 1 ignored

cargo clippy -p dimworld-services --all-targets -- -D warnings
Finished `dev` profile ...
```

日志：

- `target/services-test4.log`
- `target/services-clippy.log`

## 未做

- 未改 `web/`、`dimworld-cli`、`dimworld-contract`、`dimworld-ext`、`dimworld-llm`、`dimworld-sdk`；这些仍是单文件 crate，按审计结论保持原样。

## 恢复残留清理

2026-12-07 按用户确认删除 `dimworld-store/src/legacy/` 与 `dimworld-prompt/src/legacy/`：这些文件未在 `lib.rs` 声明、不参与编译，删除后存储/提示词测试及全量门禁通过。

## 全量门禁（7 个已重构 crate 合并后）

```text
cargo test --workspace --all-targets
test result: ok. 462 passed; 0 failed; 4 ignored

cargo clippy --workspace --all-targets -- -D warnings
Finished `dev` profile ...
```

日志：`audit/layout-20261207/workspace-test-final.log`、`workspace-clippy-final.log`。

## 最终根目录计数

```text
dimworld-services/src: 8 个 .rs + tests/ 目录
root .rs = lib.rs, audio.rs, browser.rs, error.rs, image.rs, local.rs, memory.rs, speech.rs
```

`tests/` 不计入根 `.rs`，满足根目录不超过 8 个源码文件的阈值。