//! 辅助模型请求的统一超时与流消费。
//!
//! 导演、设定师这类“发起请求后要等完整文本”的调用，必须把
//! `stream_chat` 的连接/首包和后续流消费一起包进 timeout；只包流循环会让
//! 上游接受连接但不返回 body 时永久占住 handler。

use std::sync::Arc;
use std::time::Duration;

use dimworld_llm::{ChatDelta, ChatRequest, ChatUsage, ModelPort};

#[derive(Debug)]
pub(crate) enum AuxStreamError {
    Upstream(String),
    Timeout,
}

pub(crate) async fn collect_stream(
    model: Arc<dyn ModelPort>,
    request: ChatRequest,
    timeout: Duration,
) -> Result<(String, Option<ChatUsage>), AuxStreamError> {
    let result = tokio::time::timeout(timeout, async move {
        let mut stream = model
            .stream_chat(request)
            .await
            .map_err(|err| AuxStreamError::Upstream(err.to_string()))?;
        let mut out = String::new();
        let mut usage = None;
        while let Some(item) = stream.next().await {
            match item {
                Ok(ChatDelta::Content(text)) => out.push_str(&text),
                Ok(ChatDelta::Reasoning(_)) => {}
                Ok(ChatDelta::ToolCall(_)) => {}
                Ok(ChatDelta::Usage(value)) => usage = Some(value),
                Err(err) => return Err(AuxStreamError::Upstream(err.to_string())),
            }
        }
        Ok((out, usage))
    })
    .await;
    match result {
        Ok(result) => result,
        Err(_) => Err(AuxStreamError::Timeout),
    }
}

