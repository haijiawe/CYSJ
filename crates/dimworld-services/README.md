# dimworld-services

共享媒体与记忆服务：TTS、转写、OCR、图像生成/编辑、内置浏览器、Embedding 与本地向量索引。上层只依赖端口 trait，默认实现走 OpenAI 兼容端点或本机进程；换厂商时替换实现即可。

## 目录

| 目录/文件 | 负责什么 |
| --- | --- |
| `src/lib.rs` | 共享 HTTP client、字符串截断、媒体技能输出解析、公开 re-export |
| `src/error.rs` | `ServiceError` 统一错误 |
| `src/audio.rs` | `TtsPort`、`TranscriptionPort`、`StreamingAsrPort`、`OcrPort` 与 OpenAI TTS 实现 |
| `src/image.rs` | 图像请求/编辑端口、OpenAI/Pollinations/ComfyUI 后端与 `RoutedImage` 路由 |
| `src/browser.rs` | `BrowserPort` 与基于本机 Node + Chrome CDP 的 `CdpBrowser` |
| `src/memory.rs` | `EmbeddingPort`、`OpenAiEmbedding`、`HashEmbedding`、JSON 向量索引与检索 |
| `src/local.rs` | Intel AI PC 技能桥接：本地 TTS/ASR/OCR/文生图/图生图 |
| `src/speech.rs` | Windows 自带 SAPI 离线 TTS/ASR 与流式识别 |
| `src/tests.rs` | 端口、后端、索引与本地技能适配的单元测试 |

```text
src/
├─ lib.rs
├─ error.rs
├─ audio.rs
├─ browser.rs
├─ image.rs
├─ local.rs
├─ memory.rs
├─ speech.rs
└─ tests.rs
```

根目录只保留 `lib.rs` 作为公开入口；`truncate`、`command_tail`、`temp_path`、`strip_ansi` 等跨模块共用的媒体辅助函数放在 `lib.rs`，不另建 `utils/`。
