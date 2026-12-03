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

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use futures_util::stream::{self, BoxStream, Stream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Serialize)]
pub struct InMessage {
    pub role: String,
    pub content: String,
    /// 示例对话用：example_user / example_assistant；群聊历史用角色名。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl InMessage {
    pub fn new(role: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
            name: None,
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatToolCall {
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

fn retryable(err: &LlmError) -> bool {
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
}

// ---------------------------------------------------------------------------
// 厂商目录
// ---------------------------------------------------------------------------

/// 协议族。厂商数量很多，但线上真正不同的请求/响应形态只有这四种。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderKind {
    #[serde(rename = "openai-compatible")]
    OpenAiCompatible,
    #[serde(rename = "text-completion")]
    TextCompletion,
    #[serde(rename = "anthropic")]
    Anthropic,
    #[serde(rename = "gemini")]
    Gemini,
}

impl ProviderKind {
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "openai-compatible" | "openai" | "chat" => Some(Self::OpenAiCompatible),
            "text-completion" | "text" | "completion" => Some(Self::TextCompletion),
            "anthropic" | "claude" => Some(Self::Anthropic),
            "gemini" | "google" => Some(Self::Gemini),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::OpenAiCompatible => "openai-compatible",
            Self::TextCompletion => "text-completion",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
        }
    }

    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::OpenAiCompatible | Self::TextCompletion => "https://api.openai.com/v1",
            Self::Anthropic => "https://api.anthropic.com/v1",
            Self::Gemini => "https://generativelanguage.googleapis.com/v1beta",
        }
    }
}

/// 一个可在 UI 里展示的厂商项。`base_url` 可被用户覆盖，所以只存默认值。
#[derive(Debug, Clone, Serialize)]
pub struct ProviderInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub protocol: &'static str,
    pub default_base_url: &'static str,
    pub default_model: &'static str,
}

/// 26 个上游来源归并成协议族后的目录。`id` 就是前端传给后端的选择。
pub const PROVIDERS: &[ProviderInfo] = &[
    ProviderInfo {
        id: "openai",
        label: "OpenAI",
        protocol: "openai-compatible",
        default_base_url: "https://api.openai.com/v1",
        default_model: "gpt-4o-mini",
    },
    ProviderInfo {
        id: "deepseek",
        label: "DeepSeek",
        protocol: "openai-compatible",
        default_base_url: "https://api.deepseek.com/v1",
        default_model: "deepseek-chat",
    },
    ProviderInfo {
        id: "moonshot",
        label: "Moonshot",
        protocol: "openai-compatible",
        default_base_url: "https://api.moonshot.cn/v1",
        default_model: "moonshot-v1-8k",
    },
    ProviderInfo {
        id: "openrouter",
        label: "OpenRouter",
        protocol: "openai-compatible",
        default_base_url: "https://openrouter.ai/api/v1",
        default_model: "openai/gpt-4o-mini",
    },
    ProviderInfo {
        id: "mistralai",
        label: "Mistral",
        protocol: "openai-compatible",
        default_base_url: "https://api.mistral.ai/v1",
        default_model: "mistral-small-latest",
    },
    ProviderInfo {
        id: "groq",
        label: "Groq",
        protocol: "openai-compatible",
        default_base_url: "https://api.groq.com/openai/v1",
        default_model: "llama-3.1-70b-versatile",
    },
    ProviderInfo {
        id: "xai",
        label: "xAI",
        protocol: "openai-compatible",
        default_base_url: "https://api.x.ai/v1",
        default_model: "grok-3-mini",
    },
    ProviderInfo {
        id: "fireworks",
        label: "Fireworks",
        protocol: "openai-compatible",
        default_base_url: "https://api.fireworks.ai/inference/v1",
        default_model: "accounts/fireworks/models/llama-v3p1-70b-instruct",
    },
    ProviderInfo {
        id: "siliconflow",
        label: "SiliconFlow",
        protocol: "openai-compatible",
        default_base_url: "https://api.siliconflow.cn/v1",
        default_model: "deepseek-ai/DeepSeek-V3",
    },
    ProviderInfo {
        id: "custom",
        label: "自定义 / 本地",
        protocol: "openai-compatible",
        default_base_url: "http://127.0.0.1:5001/v1",
        default_model: "local-model",
    },
    ProviderInfo {
        id: "claude",
        label: "Anthropic Claude",
        protocol: "anthropic",
        default_base_url: "https://api.anthropic.com/v1",
        default_model: "claude-sonnet-4-5",
    },
    ProviderInfo {
        id: "makersuite",
        label: "Google Gemini",
        protocol: "gemini",
        default_base_url: "https://generativelanguage.googleapis.com/v1beta",
        default_model: "gemini-2.5-flash",
    },
    ProviderInfo {
        id: "text-generation-webui",
        label: "Text Generation WebUI",
        protocol: "text-completion",
        default_base_url: "http://127.0.0.1:5000/v1",
        default_model: "local-model",
    },
    ProviderInfo {
        id: "koboldai",
        label: "KoboldAI",
        protocol: "text-completion",
        default_base_url: "http://127.0.0.1:5001/v1",
        default_model: "koboldcpp",
    },
];

pub fn provider_catalog() -> &'static [ProviderInfo] {
    PROVIDERS
}

pub fn provider_info(id: &str) -> Option<&'static ProviderInfo> {
    PROVIDERS.iter().find(|p| p.id == id)
}

/// 按厂商 id + 可选覆盖值创建模型。空 base_url 用目录默认值。
pub fn create_provider(provider_id: &str, base_url: &str, api_key: &str) -> Arc<dyn ModelPort> {
    let info = provider_info(provider_id);
    let kind = info
        .and_then(|p| ProviderKind::from_id(p.protocol))
        .unwrap_or(ProviderKind::OpenAiCompatible);
    let base = if base_url.trim().is_empty() {
        info.map(|p| p.default_base_url)
            .unwrap_or(ProviderKind::OpenAiCompatible.default_base_url())
    } else {
        base_url
    };
    create_provider_kind(kind, base, api_key)
}

pub fn create_provider_kind(
    kind: ProviderKind,
    base_url: &str,
    api_key: &str,
) -> Arc<dyn ModelPort> {
    let base = if base_url.trim().is_empty() {
        kind.default_base_url()
    } else {
        base_url
    };
    match kind {
        ProviderKind::OpenAiCompatible => Arc::new(OpenAiCompatible::new(base, api_key)),
        ProviderKind::TextCompletion => Arc::new(TextCompletion::new(base, api_key)),
        ProviderKind::Anthropic => Arc::new(Anthropic::new(base, api_key)),
        ProviderKind::Gemini => Arc::new(Gemini::new(base, api_key)),
    }
}

fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

// ---------------------------------------------------------------------------
// OpenAI Chat Completions
// ---------------------------------------------------------------------------

/// OpenAI 兼容实现。`base_url` 要带版本段，例如 `https://api.openai.com/v1`。
pub struct OpenAiCompatible {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
}

impl OpenAiCompatible {
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            client: http_client(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key: api_key.into(),
        }
    }
}

#[async_trait]
impl ModelPort for OpenAiCompatible {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        let url = format!("{}/chat/completions", self.base_url);
        let response = self
            .client
            .post(url)
            .bearer_auth(&self.api_key)
            .json(&build_request_body(&request))
            .send()
            .await?;
        ensure_success(response).await
    }
}

// ---------------------------------------------------------------------------
// OpenAI Text Completions
// ---------------------------------------------------------------------------

pub struct TextCompletion {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
}

impl TextCompletion {
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            client: http_client(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key: api_key.into(),
        }
    }
}

#[async_trait]
impl ModelPort for TextCompletion {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        let url = format!("{}/completions", self.base_url);
        let response = self
            .client
            .post(url)
            .bearer_auth(&self.api_key)
            .json(&build_text_completion_body(&request))
            .send()
            .await?;
        ensure_success_with(response, parse_text_completion_sse).await
    }
}

// ---------------------------------------------------------------------------
// Anthropic Messages
// ---------------------------------------------------------------------------

pub struct Anthropic {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
}

impl Anthropic {
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            client: http_client(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key: api_key.into(),
        }
    }
}

#[async_trait]
impl ModelPort for Anthropic {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        let url = format!("{}/messages", self.base_url);
        let response = self
            .client
            .post(url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(&build_anthropic_body(&request))
            .send()
            .await?;
        ensure_success_with(response, parse_anthropic_sse).await
    }
}

// ---------------------------------------------------------------------------
// Gemini generateContent
// ---------------------------------------------------------------------------

pub struct Gemini {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
}

impl Gemini {
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            client: http_client(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key: api_key.into(),
        }
    }
}

#[async_trait]
impl ModelPort for Gemini {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        let url = format!(
            "{}/models/{}:streamGenerateContent?alt=sse",
            self.base_url, request.model
        );
        let response = self
            .client
            .post(url)
            .header("x-goog-api-key", &self.api_key)
            .json(&build_gemini_body(&request))
            .send()
            .await?;
        ensure_success_with(response, parse_gemini_sse).await
    }
}

// ---------------------------------------------------------------------------
// 请求体
// ---------------------------------------------------------------------------

fn build_request_body(request: &ChatRequest) -> Value {
    let mut body = json!({
        "model": request.model,
        "messages": request.messages,
        "stream": true,
        "temperature": request.temperature,
        "top_p": request.top_p,
        "frequency_penalty": request.frequency_penalty,
        "presence_penalty": request.presence_penalty,
    });
    if let Some(max) = request.max_tokens {
        body["max_tokens"] = json!(max);
    }
    if let Some(top_k) = request.top_k {
        body["top_k"] = json!(top_k);
    }
    if request.min_p > 0.0 {
        body["min_p"] = json!(request.min_p);
    }
    if (request.repetition_penalty - 1.0).abs() > f32::EPSILON {
        body["repetition_penalty"] = json!(request.repetition_penalty);
    }
    if request.dynatemp_range > 0.0 {
        body["dynatemp_range"] = json!(request.dynatemp_range);
        body["dynatemp_exponent"] = json!(request.dynatemp_exponent);
    }
    if !request.logit_bias.is_empty() {
        body["logit_bias"] = json!(request.logit_bias);
    }
    if let Some(effort) = &request.reasoning_effort {
        body["reasoning_effort"] = json!(effort);
    }
    if !request.stop.is_empty() {
        body["stop"] = json!(request.stop);
    }
    body
}

fn flatten_prompt(messages: &[InMessage]) -> String {
    let mut out = String::new();
    for message in messages {
        let role = match message.role.as_str() {
            "system" => "System",
            "assistant" => "Assistant",
            _ => "User",
        };
        if !out.is_empty() {
            out.push('\n');
        }
        if let Some(name) = &message.name {
            out.push_str(&format!("{role} ({name}): {}", message.content));
        } else {
            out.push_str(&format!("{role}: {}", message.content));
        }
    }
    out.push_str("\nAssistant:");
    out
}

fn build_text_completion_body(request: &ChatRequest) -> Value {
    let mut body = json!({
        "model": request.model,
        "prompt": flatten_prompt(&request.messages),
        "stream": true,
        "temperature": request.temperature,
        "top_p": request.top_p,
        "frequency_penalty": request.frequency_penalty,
        "presence_penalty": request.presence_penalty,
    });
    if let Some(max) = request.max_tokens {
        body["max_tokens"] = json!(max);
    }
    if let Some(top_k) = request.top_k {
        body["top_k"] = json!(top_k);
    }
    if request.min_p > 0.0 {
        body["min_p"] = json!(request.min_p);
    }
    if (request.repetition_penalty - 1.0).abs() > f32::EPSILON {
        body["repetition_penalty"] = json!(request.repetition_penalty);
    }
    if !request.logit_bias.is_empty() {
        body["logit_bias"] = json!(request.logit_bias);
    }
    if !request.stop.is_empty() {
        body["stop"] = json!(request.stop);
    }
    body
}

fn build_anthropic_body(request: &ChatRequest) -> Value {
    let system: String = request
        .messages
        .iter()
        .filter(|m| m.role == "system")
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let messages: Vec<Value> = request
        .messages
        .iter()
        .filter(|m| m.role != "system")
        .map(|m| {
            let role = if m.role == "assistant" {
                "assistant"
            } else {
                "user"
            };
            let content = match &m.name {
                Some(name) if !name.trim().is_empty() => {
                    format!("{name}: {}", m.content)
                }
                _ => m.content.clone(),
            };
            json!({"role": role, "content": content})
        })
        .collect();
    let mut body = json!({
        "model": request.model,
        "messages": messages,
        "max_tokens": request.max_tokens.unwrap_or(1024),
        "stream": true,
        "temperature": request.temperature,
        "top_p": request.top_p,
    });
    if !system.trim().is_empty() {
        body["system"] = json!(system);
    }
    if let Some(top_k) = request.top_k {
        body["top_k"] = json!(top_k);
    }
    if !request.stop.is_empty() {
        body["stop_sequences"] = json!(request.stop);
    }
    body
}

fn build_gemini_body(request: &ChatRequest) -> Value {
    let system: String = request
        .messages
        .iter()
        .filter(|m| m.role == "system")
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut contents: Vec<Value> = Vec::new();
    let mut last_role = "";
    for message in request.messages.iter().filter(|m| m.role != "system") {
        let role = if message.role == "assistant" {
            "model"
        } else {
            "user"
        };
        let text = match &message.name {
            Some(name) if !name.trim().is_empty() => format!("{name}: {}", message.content),
            _ => message.content.clone(),
        };
        if role == last_role
            && let Some(parts) = contents
                .last_mut()
                .and_then(|c| c.get_mut("parts"))
                .and_then(Value::as_array_mut)
        {
            parts.push(json!({"text": text}));
            continue;
        }
        contents.push(json!({"role": role, "parts": [{"text": text}]}));
        last_role = role;
    }
    let mut body = json!({
        "contents": contents,
        "generationConfig": {
            "temperature": request.temperature,
            "topP": request.top_p,
            "maxOutputTokens": request.max_tokens.unwrap_or(1024),
        },
    });
    if !system.trim().is_empty() {
        body["systemInstruction"] = json!({"parts": [{"text": system}]});
    }
    if let Some(top_k) = request.top_k {
        body["generationConfig"]["topK"] = json!(top_k);
    }
    if !request.stop.is_empty() {
        body["generationConfig"]["stopSequences"] = json!(request.stop);
    }
    body
}

// ---------------------------------------------------------------------------
// 响应与 SSE
// ---------------------------------------------------------------------------

async fn ensure_success(response: reqwest::Response) -> Result<ChatStream, LlmError> {
    ensure_success_with(response, parse_openai_sse).await
}

async fn ensure_success_with(
    response: reqwest::Response,
    parser: fn(&str) -> SseBlock,
) -> Result<ChatStream, LlmError> {
    let status = response.status();
    if !status.is_success() {
        let text = response.text().await.unwrap_or_default();
        return Err(LlmError::Upstream(status.as_u16(), truncate(&text, 400)));
    }
    Ok(sse_stream(response, parser))
}

fn sse_stream(response: reqwest::Response, parse: fn(&str) -> SseBlock) -> ChatStream {
    type ByteStream = BoxStream<'static, Result<Bytes, reqwest::Error>>;
    let bytes: ByteStream = response.bytes_stream().boxed();

    let stream = stream::unfold(
        (bytes, Vec::<u8>::new(), false, Vec::<ChatDelta>::new()),
        move |(mut bytes, mut buffer, mut finished, mut pending)| async move {
            loop {
                if !pending.is_empty() {
                    return Some((Ok(pending.remove(0)), (bytes, buffer, finished, pending)));
                }
                if let Some(idx) = find_subsequence(&buffer, b"\n\n") {
                    let block: Vec<u8> = buffer.drain(..idx + 2).collect();
                    match parse(&String::from_utf8_lossy(&block)) {
                        SseBlock::Delta { content, reasoning } => {
                            if let Some(text) = reasoning {
                                pending.push(ChatDelta::Reasoning(text));
                            }
                            if let Some(text) = content {
                                pending.push(ChatDelta::Content(text));
                            }
                            if !pending.is_empty() {
                                return Some((
                                    Ok(pending.remove(0)),
                                    (bytes, buffer, finished, pending),
                                ));
                            }
                            continue;
                        }
                        SseBlock::Done => finished = true,
                        SseBlock::Ignore => continue,
                        SseBlock::Error(err) => {
                            return Some((Err(err), (bytes, buffer, true, pending)));
                        }
                    }
                    if finished {
                        return None;
                    }
                    continue;
                }

                if finished {
                    return None;
                }

                match bytes.next().await {
                    Some(Ok(chunk)) => buffer.extend_from_slice(&chunk),
                    Some(Err(err)) => {
                        return Some((
                            Err(LlmError::Stream(err.to_string())),
                            (bytes, buffer, true, pending),
                        ));
                    }
                    None => {
                        if buffer.iter().all(|b| b.is_ascii_whitespace()) {
                            return None;
                        }
                        return Some((
                            Err(LlmError::Protocol("流在收到完整事件前结束".into())),
                            (bytes, buffer, true, pending),
                        ));
                    }
                }
            }
        },
    );
    ChatStream::new(stream)
}

enum SseBlock {
    Delta {
        content: Option<String>,
        reasoning: Option<String>,
    },
    Done,
    Ignore,
    Error(LlmError),
}

fn data_payloads(block: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for raw_line in block.lines() {
        let line = raw_line
            .trim_start_matches('\u{feff}')
            .trim_end_matches('\r');
        let Some(payload) = line.strip_prefix("data:") else {
            continue;
        };
        let payload = payload.trim();
        if payload.is_empty() {
            continue;
        }
        if let Ok(value) = serde_json::from_str::<Value>(payload) {
            out.push(value);
        }
    }
    out
}

fn upstream_error(value: &Value) -> Option<String> {
    value
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}

fn parse_openai_sse(block: &str) -> SseBlock {
    if block.contains("[DONE]") {
        return SseBlock::Done;
    }
    let mut last_content: Option<String> = None;
    let mut last_reasoning: Option<String> = None;
    for value in data_payloads(block) {
        if let Some(err) = upstream_error(&value) {
            return SseBlock::Error(LlmError::Upstream(200, err));
        }
        let delta = value
            .get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("delta"));
        let Some(delta) = delta else { continue };
        let content = delta
            .get("content")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        if let Some(text) = content {
            last_content = Some(text.to_string());
        }
        let reasoning = delta
            .get("reasoning_content")
            .or_else(|| delta.get("reasoning"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        if let Some(text) = reasoning {
            last_reasoning = Some(text.to_string());
        }
        // OpenRouter 的推理有时在 reasoning_details 数组里，逐段拼接。
        if let Some(details) = delta.get("reasoning_details").and_then(Value::as_array) {
            let text: String = details
                .iter()
                .filter_map(|item| item.get("text").and_then(Value::as_str))
                .collect();
            if !text.is_empty() {
                last_reasoning = Some(text);
            }
        }
    }
    match (last_content, last_reasoning) {
        (Some(content), Some(reasoning)) => SseBlock::Delta {
            content: Some(content),
            reasoning: Some(reasoning),
        },
        (Some(content), None) => SseBlock::Delta {
            content: Some(content),
            reasoning: None,
        },
        (None, Some(reasoning)) => SseBlock::Delta {
            content: None,
            reasoning: Some(reasoning),
        },
        (None, None) => SseBlock::Ignore,
    }
}

fn parse_text_completion_sse(block: &str) -> SseBlock {
    if block.contains("[DONE]") {
        return SseBlock::Done;
    }
    let mut last_delta: Option<String> = None;
    for value in data_payloads(block) {
        if let Some(err) = upstream_error(&value) {
            return SseBlock::Error(LlmError::Upstream(200, err));
        }
        let text = value
            .get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("text"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        if let Some(text) = text {
            last_delta = Some(text.to_string());
        }
    }
    match last_delta {
        Some(text) => SseBlock::Delta {
            content: Some(text),
            reasoning: None,
        },
        None => SseBlock::Ignore,
    }
}

fn parse_anthropic_sse(block: &str) -> SseBlock {
    for value in data_payloads(block) {
        if let Some(err) = upstream_error(&value) {
            return SseBlock::Error(LlmError::Upstream(200, err));
        }
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if kind == "message_stop" {
            return SseBlock::Done;
        }
        if kind == "content_block_delta"
            && let Some(text) = value
                .get("delta")
                .and_then(|d| d.get("text"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        {
            return SseBlock::Delta {
                content: Some(text.to_string()),
                reasoning: None,
            };
        }
    }
    SseBlock::Ignore
}

fn parse_gemini_sse(block: &str) -> SseBlock {
    let mut text = String::new();
    for value in data_payloads(block) {
        if let Some(err) = upstream_error(&value) {
            return SseBlock::Error(LlmError::Upstream(200, err));
        }
        if let Some(parts) = value
            .get("candidates")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("content"))
            .and_then(|c| c.get("parts"))
            .and_then(Value::as_array)
        {
            for part in parts {
                if let Some(piece) = part.get("text").and_then(Value::as_str) {
                    text.push_str(piece);
                }
            }
        }
    }
    if text.is_empty() {
        SseBlock::Ignore
    } else {
        SseBlock::Delta {
            content: Some(text),
            reasoning: None,
        }
    }
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect::<String>() + "…"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_request() -> ChatRequest {
        ChatRequest {
            model: "test-model".into(),
            messages: vec![
                InMessage::new("system", "You write {{char}}."),
                InMessage::named("user", "example_user", "Hello"),
                InMessage::named("assistant", "example_assistant", "Well met."),
                InMessage::new("user", "Open the door."),
            ],
            temperature: 1.0,
            top_p: 0.9,
            max_tokens: Some(300),
            frequency_penalty: 0.4,
            presence_penalty: 0.2,
            top_k: Some(40),
            min_p: 0.05,
            repetition_penalty: 1.1,
            dynatemp_range: 0.0,
            dynatemp_exponent: 1.0,
            logit_bias: std::collections::BTreeMap::from([("50256".into(), -1.0)]),
            reasoning_effort: Some("medium".into()),
            stop: vec!["\nUser:".into()],
        }
    }

    #[test]
    fn parses_openai_sse_delta() {
        match parse_openai_sse("data: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}]}\n\n") {
            SseBlock::Delta { content, .. } => assert_eq!(content.as_deref(), Some("Hello")),
            _ => panic!("expected delta"),
        }
    }

    #[test]
    fn parses_anthropic_delta_and_stop() {
        let delta = "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Bonjour\"}}\n\n";
        match parse_anthropic_sse(delta) {
            SseBlock::Delta { content, .. } => assert_eq!(content.as_deref(), Some("Bonjour")),
            _ => panic!("expected delta"),
        }
        assert!(matches!(
            parse_anthropic_sse("event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"),
            SseBlock::Done
        ));
    }

    #[test]
    fn parses_gemini_parts() {
        let block = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"你好\"},{\"text\":\"，旅人\"}]}}]}\n\n";
        match parse_gemini_sse(block) {
            SseBlock::Delta { content, .. } => assert_eq!(content.as_deref(), Some("你好，旅人")),
            _ => panic!("expected delta"),
        }
    }

    #[test]
    fn parses_text_completion_delta() {
        match parse_text_completion_sse("data: {\"choices\":[{\"text\":\"Once\"}]}\n\n") {
            SseBlock::Delta { content, .. } => assert_eq!(content.as_deref(), Some("Once")),
            _ => panic!("expected delta"),
        }
    }

    #[test]
    fn request_body_carries_sampling_and_names() {
        let body = build_request_body(&sample_request());
        assert_eq!(body["model"], "test-model");
        assert!((body["top_p"].as_f64().unwrap() - 0.9).abs() < 1e-6);
        assert!((body["frequency_penalty"].as_f64().unwrap() - 0.4).abs() < 1e-6);
        assert!((body["presence_penalty"].as_f64().unwrap() - 0.2).abs() < 1e-6);
        assert_eq!(body["max_tokens"], 300);
        assert_eq!(body["stop"][0], "\nUser:");
        assert_eq!(body["messages"][1]["name"], "example_user");
    }

    #[test]
    fn anthropic_moves_system_out_and_keeps_names() {
        let body = build_anthropic_body(&sample_request());
        assert_eq!(body["system"], "You write {{char}}.");
        assert_eq!(body["messages"].as_array().unwrap().len(), 3);
        assert_eq!(body["messages"][0]["role"], "user");
        assert_eq!(body["messages"][0]["content"], "example_user: Hello");
        assert_eq!(body["max_tokens"], 300);
        assert_eq!(body["stop_sequences"][0], "\nUser:");
    }

    #[test]
    fn gemini_uses_model_role_and_system_instruction() {
        let body = build_gemini_body(&sample_request());
        assert_eq!(body["contents"].as_array().unwrap().len(), 3);
        assert_eq!(body["contents"][1]["role"], "model");
        assert_eq!(
            body["systemInstruction"]["parts"][0]["text"],
            "You write {{char}}."
        );
        assert_eq!(body["generationConfig"]["maxOutputTokens"], 300);
    }

    #[test]
    fn text_completion_flattens_messages() {
        let body = build_text_completion_body(&sample_request());
        let prompt = body["prompt"].as_str().unwrap();
        assert!(prompt.contains("System: You write {{char}}."));
        assert!(prompt.ends_with("\nAssistant:"));
    }

    #[test]
    fn finds_event_boundary() {
        assert_eq!(find_subsequence(b"a\n\nb", b"\n\n"), Some(1));
        assert_eq!(find_subsequence(b"ab", b"\n\n"), None);
    }

    struct FlakyModel {
        failures: usize,
        calls: std::sync::atomic::AtomicUsize,
        status: u16,
    }

    impl FlakyModel {
        fn new(failures: usize, status: u16) -> Arc<Self> {
            Arc::new(Self {
                failures,
                calls: std::sync::atomic::AtomicUsize::new(0),
                status,
            })
        }
    }

    #[async_trait]
    impl ModelPort for FlakyModel {
        async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
            let call = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            if call <= self.failures {
                return Err(LlmError::Upstream(self.status, "temporary".into()));
            }
            Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
                ChatDelta::Content("ok".to_string()),
            )])))
        }
    }

    #[tokio::test]
    async fn retries_retryable_upstream_errors_then_succeeds() {
        let model = FlakyModel::new(2, 503);
        let retrying = RetryingModel::new(model.clone(), RetryPolicy::new(3, 0));
        assert!(retrying.stream_chat(sample_request()).await.is_ok());
        assert_eq!(model.calls.load(std::sync::atomic::Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn does_not_retry_bad_request_or_exhausted_attempts() {
        let bad = FlakyModel::new(9, 400);
        let retrying = RetryingModel::new(bad.clone(), RetryPolicy::new(3, 0));
        assert!(retrying.stream_chat(sample_request()).await.is_err());
        assert_eq!(bad.calls.load(std::sync::atomic::Ordering::SeqCst), 1);

        let down = FlakyModel::new(9, 503);
        let retrying = RetryingModel::new(down.clone(), RetryPolicy::new(3, 0));
        assert!(retrying.stream_chat(sample_request()).await.is_err());
        assert_eq!(down.calls.load(std::sync::atomic::Ordering::SeqCst), 3);
    }
}
