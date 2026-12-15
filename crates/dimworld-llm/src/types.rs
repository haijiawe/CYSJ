// 从 lib.rs 拆出：请求/响应/错误类型与重试策略。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

#[derive(Debug, Clone, Serialize)]
pub struct InMessage {
    pub role: String,
    pub content: String,
    /// 示例对话用：example_user / example_assistant；群聊历史用角色名。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// 原生工具协议：assistant 消息携带的 tool_call。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ChatToolCall>,
    /// 原生工具协议：工具结果消息对应的 call id。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

impl InMessage {
    pub fn new(role: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
            name: None,
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    pub fn named(
        role: impl Into<String>,
        name: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
            name: Some(name.into()),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    /// assistant 的原生工具调用消息。`content` 留空时按协议输出 null/空块。
    pub fn tool_call(
        id: impl Into<String>,
        name: impl Into<String>,
        arguments: impl Into<String>,
    ) -> Self {
        Self {
            role: "assistant".into(),
            content: String::new(),
            name: None,
            tool_calls: vec![ChatToolCall {
                index: 0,
                id: id.into(),
                name: name.into(),
                arguments: arguments.into(),
            }],
            tool_call_id: None,
        }
    }

    /// 工具执行结果消息；`name` 供 Gemini functionResponse 使用。
    pub fn tool_result(
        call_id: impl Into<String>,
        name: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        Self {
            role: "tool".into(),
            content: content.into(),
            name: Some(name.into()),
            tool_calls: Vec::new(),
            tool_call_id: Some(call_id.into()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<InMessage>,
    pub temperature: f32,
    pub top_p: f32,
    pub max_tokens: Option<u32>,
    pub frequency_penalty: f32,
    pub presence_penalty: f32,
    pub top_k: Option<i64>,
    pub min_p: f32,
    pub repetition_penalty: f32,
    pub dynatemp_range: f32,
    pub dynatemp_exponent: f32,
    pub logit_bias: std::collections::BTreeMap<String, f32>,
    pub reasoning_effort: Option<String>,
    pub stop: Vec<String>,
    /// 原生 function calling 的工具定义；空表示走文本协议。
    pub tools: Vec<ChatToolSpec>,
}

impl Default for ChatRequest {
    fn default() -> Self {
        Self {
            model: String::new(),
            messages: Vec::new(),
            temperature: 0.8,
            top_p: 0.95,
            max_tokens: None,
            frequency_penalty: 0.0,
            presence_penalty: 0.0,
            top_k: None,
            min_p: 0.0,
            repetition_penalty: 1.0,
            dynatemp_range: 0.0,
            dynatemp_exponent: 1.0,
            logit_bias: std::collections::BTreeMap::new(),
            reasoning_effort: None,
            stop: Vec::new(),
            tools: Vec::new(),
        }
    }
}

/// 原生工具定义。`parameters` 是 JSON Schema；不同协议只在请求体里换字段名。
#[derive(Debug, Clone, PartialEq)]
pub struct ChatToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

impl ChatToolSpec {
    pub fn new(name: impl Into<String>, description: impl Into<String>, parameters: Value) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            parameters,
        }
    }
}

/// 上游返回的 token 用量。旧版 llm 没有这个类型，Agent 运行层需要它做预算结算。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChatUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub cached_tokens: u64,
}

/// 模型请求的工具调用片段。运行层只透传，不在这里执行。
///
/// `index` 用来把流式片段归并到同一次调用；OpenAI 兼容协议会分片返回
/// `id/name/arguments`，Anthropic 只给 `input_json_delta`，Gemini 一次给完整对象。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChatToolCall {
    pub index: u32,
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    #[error("HTTP 错误: {0}")]
    Http(#[from] reqwest::Error),
    #[error("上游返回 {0}: {1}")]
    Upstream(u16, String),
    #[error("协议错误: {0}")]
    Protocol(String),
    #[error("流中断: {0}")]
    Stream(String),
}

/// 上游流的一个片段。正文与推理分开到达，API 可以分别推送。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatDelta {
    Content(String),
    Reasoning(String),
    ToolCall(ChatToolCall),
    Usage(ChatUsage),
}

/// 把底层流包一层，避免把 `BoxStream` 的具体类型泄漏给 API 层。
pub struct ChatStream {
    inner: BoxStream<'static, Result<ChatDelta, LlmError>>,
}

impl ChatStream {
    pub fn new<S>(stream: S) -> Self
    where
        S: Stream<Item = Result<ChatDelta, LlmError>> + Send + 'static,
    {
        Self {
            inner: stream.boxed(),
        }
    }

    pub async fn next(&mut self) -> Option<Result<ChatDelta, LlmError>> {
        self.inner.next().await
    }
}

#[async_trait]
pub trait ModelPort: Send + Sync {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError>;

    /// 读取网关声明的模型目录与能力。默认不支持；OpenAI 兼容实现会请求
    /// `GET {base_url}/models`，失败时由上层回退到手填模型 id。
    async fn list_models(&self) -> Result<Vec<ModelCatalogEntry>, LlmError> {
        Err(LlmError::Protocol("当前模型协议不支持模型目录".into()))
    }

    /// 协议层是否支持原生工具调用。默认 false；具体实现只在请求体能
    /// 携带 tools 且响应能解析 tool call 时返回 true。
    fn supports_native_tools(&self) -> bool {
        false
    }
}

/// 网关 `/v1/models` 里对角色设置有用的字段。不同厂商会缺字段，统一按
/// “缺失 = 未声明”处理，不猜默认值。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCatalogEntry {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owned_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_length: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub model_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub magpie_label: Option<String>,
    #[serde(default)]
    pub reasoning: bool,
    /// 网关声明的可用思考档位；空表示该模型未声明或没有可调档位。
    #[serde(default)]
    pub reasoning_levels: Vec<String>,
    /// 是否支持原生工具调用；与 `supported_parameters` 里的 `tools`
    /// 分开保留，前者是模型能力，后者是网关接受的请求参数。
    #[serde(default)]
    pub tool_call: bool,
    #[serde(default)]
    pub supported_parameters: Vec<String>,
    #[serde(default)]
    pub input_modalities: Vec<String>,
    #[serde(default)]
    pub output_modalities: Vec<String>,
    #[serde(default)]
    pub native_endpoints: Vec<String>,
    /// 网关按 token 报的原始价格字符串；CYSJ 只在界面上折算展示，不做计费。
    #[serde(default)]
    pub pricing: BTreeMap<String, String>,
}

/// 上游重试策略。只重试“请求还没开始出字”的失败；流到一半断了不能悄悄重来，
/// 否则用户会看到重复的半句话。默认 3 次尝试，500ms 起指数退避。
#[derive(Debug, Clone, Copy)]
pub struct RetryPolicy {
    pub attempts: u32,
    pub base_delay_ms: u64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            attempts: 3,
            base_delay_ms: 500,
        }
    }
}

impl RetryPolicy {
    pub fn new(attempts: u32, base_delay_ms: u64) -> Self {
        Self {
            attempts: attempts.max(1),
            base_delay_ms,
        }
    }
}

/// 包在任意 [`ModelPort`] 外面的重试层，不绑定具体协议。
pub struct RetryingModel {
    inner: Arc<dyn ModelPort>,
    policy: RetryPolicy,
}

impl RetryingModel {
    pub fn new(inner: Arc<dyn ModelPort>, policy: RetryPolicy) -> Self {
        Self { inner, policy }
    }

    pub fn policy(&self) -> RetryPolicy {
        self.policy
    }
}

pub(crate) fn retryable(err: &LlmError) -> bool {
    match err {
        LlmError::Http(_) => true,
        LlmError::Upstream(status, _) => {
            matches!(*status, 408 | 425 | 429 | 500..=599)
        }
        LlmError::Protocol(_) | LlmError::Stream(_) => false,
    }
}

#[async_trait]
impl ModelPort for RetryingModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        let mut last_err = None;
        for attempt in 1..=self.policy.attempts {
            match self.inner.stream_chat(request.clone()).await {
                Ok(stream) => return Ok(stream),
                Err(err) => {
                    let can_retry = retryable(&err) && attempt < self.policy.attempts;
                    if !can_retry {
                        return Err(err);
                    }
                    tracing::warn!(
                        attempt,
                        max = self.policy.attempts,
                        error = %err,
                        "上游请求失败，准备退避重试"
                    );
                    let delay = self
                        .policy
                        .base_delay_ms
                        .saturating_mul(1u64 << (attempt - 1).min(4));
                    if delay > 0 {
                        tokio::time::sleep(Duration::from_millis(delay)).await;
                    }
                    last_err = Some(err);
                }
            }
        }
        Err(last_err.unwrap_or_else(|| LlmError::Protocol("重试未执行".into())))
    }

    fn supports_native_tools(&self) -> bool {
        self.inner.supports_native_tools()
    }

    async fn list_models(&self) -> Result<Vec<ModelCatalogEntry>, LlmError> {
        self.inner.list_models().await
    }
}

// ---------------------------------------------------------------------------
// 多服务商路由
// ---------------------------------------------------------------------------
