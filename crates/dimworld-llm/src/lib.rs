//! 模型端口与协议适配。
//!
//! 上层只认识 [`ModelPort`]：给一组消息，拿回一个 `Result<String, LlmError>` 的流。
//! 这里覆盖四个协议族，而不是给每个厂商复制一套代码：
//!
//! - OpenAI Chat Completions（OpenAI、DeepSeek、Moonshot、OpenRouter、vLLM…）
//! - OpenAI Text Completions（text-generation-webui、KoboldAI 一类纯文本补全）
//! - Anthropic Messages（Claude）
//! - Google Gemini generateContent（Gemini / Vertex 的 API key 模式）
//!
//! 厂商差异放进 [`ProviderInfo`] 目录（base URL、协议、默认模型），选择厂商时
//! 只换目录项，不换调用方。

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use futures_util::stream::{self, BoxStream, Stream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod types;
pub use types::*;
mod catalog;
pub use catalog::*;
mod router;
pub use router::*;
mod providers;
pub use providers::*;
mod body;
use body::*;
mod responses;
use responses::*;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
