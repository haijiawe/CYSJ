#![allow(unused_imports)]
//! 单聊生成主流程：加载输入 → 编译上下文 → 流式下发 SSE → 收尾落盘。

use super::*;
use std::time::Duration;

#[path = "generate/commit.rs"]
mod commit;
#[path = "generate/finalize.rs"]
mod finalize;
#[path = "generate/orchestrator.rs"]
mod orchestrator;
#[path = "generate/prepare.rs"]
mod prepare;
#[path = "generate/stream.rs"]
mod stream;
#[path = "generate/types.rs"]
mod types;

pub(crate) use commit::*;
pub(crate) use finalize::*;
pub(crate) use orchestrator::*;
pub(crate) use prepare::*;
pub(crate) use stream::*;
pub(crate) use types::*;

#[cfg(test)]
#[path = "generate/tests.rs"]
mod tests;
