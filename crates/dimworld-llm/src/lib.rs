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

/// 按模型 id 的第一段路由到不同服务商。
///
/// 约定：`<provider>/<model>` 命中已注册服务商时，只把 `<model>` 交给该服务商；
/// 没有命中时整串交给默认服务商。这样既兼容现有网关把 `provider/model`
/// 直接当模型名的行为，也能让用户新增的服务商真正走自己的 Base URL。
pub struct ProviderRouter {
    default: RwLock<Arc<dyn ModelPort>>,
    routes: RwLock<BTreeMap<String, Arc<dyn ModelPort>>>,
    catalogs: RwLock<BTreeMap<String, Vec<ModelCatalogEntry>>>,
    /// 备用模型链，按顺序尝试。只在主模型还没吐出第一个 delta 时切换；
    /// 已经出字再换会重放半句话，比报错更伤体验。
    fallbacks: RwLock<Vec<String>>,
}

impl ProviderRouter {
    pub fn new(default: Arc<dyn ModelPort>) -> Self {
        Self {
            default: RwLock::new(default),
            routes: RwLock::new(BTreeMap::new()),
            catalogs: RwLock::new(BTreeMap::new()),
            fallbacks: RwLock::new(Vec::new()),
        }
    }

    /// 设置备用模型链（`provider/model` 形式）。最多保留 4 个，去空去重。
    pub fn set_fallbacks(&self, models: Vec<String>) {
        let mut cleaned: Vec<String> = Vec::new();
        for model in models {
            let model = model.trim().to_string();
            if model.is_empty() || cleaned.contains(&model) {
                continue;
            }
            cleaned.push(model);
            if cleaned.len() >= 4 {
                break;
            }
        }
        if let Ok(mut guard) = self.fallbacks.write() {
            *guard = cleaned;
        }
    }

    pub fn fallbacks(&self) -> Vec<String> {
        self.fallbacks
            .read()
            .map(|models| models.clone())
            .unwrap_or_default()
    }

    /// 换掉默认网关。设置页把「内置网关」改成自己的地址后，无前缀模型马
    /// 上走新地址，不用重启。
    pub fn set_default(&self, port: Arc<dyn ModelPort>) {
        match self.default.write() {
            Ok(mut slot) => *slot = port,
            Err(err) => *err.into_inner() = port,
        }
    }

    fn default_port(&self) -> Arc<dyn ModelPort> {
        match self.default.read() {
            Ok(port) => Arc::clone(&port),
            Err(err) => Arc::clone(&err.into_inner()),
        }
    }

    pub fn install(&self, id: impl Into<String>, port: Arc<dyn ModelPort>) {
        if let Ok(mut routes) = self.routes.write() {
            routes.insert(id.into(), port);
        }
    }

    /// 保存服务商自己声明的模型目录；目录存在时不再向上游请求，避免
    /// 每次打开模型菜单都打一次 `/models`。
    pub fn install_catalog(&self, id: impl Into<String>, models: Vec<ModelCatalogEntry>) {
        if let Ok(mut catalogs) = self.catalogs.write() {
            catalogs.insert(id.into(), models);
        }
    }

    pub fn remove(&self, id: &str) {
        if let Ok(mut routes) = self.routes.write() {
            routes.remove(id);
        }
        if let Ok(mut catalogs) = self.catalogs.write() {
            catalogs.remove(id);
        }
    }

    pub fn route_ids(&self) -> Vec<String> {
        self.routes
            .read()
            .map(|routes| routes.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn has_route(&self, id: &str) -> bool {
        self.routes
            .read()
            .map(|routes| routes.contains_key(id))
            .unwrap_or(false)
    }

    fn port_for(&self, model: &str) -> (Arc<dyn ModelPort>, String) {
        let Some((provider, rest)) = model.split_once('/') else {
            return (self.default_port(), model.to_string());
        };
        if rest.trim().is_empty() {
            return (self.default_port(), model.to_string());
        }
        let port = self
            .routes
            .read()
            .ok()
            .and_then(|routes| routes.get(provider).cloned());
        match port {
            Some(port) => (port, rest.to_string()),
            None => (self.default_port(), model.to_string()),
        }
    }
}

struct FallbackCursor {
    stream: ChatStream,
    remaining: Vec<(Arc<dyn ModelPort>, String)>,
    request: ChatRequest,
    emitted: bool,
}

#[async_trait]
impl ModelPort for ProviderRouter {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        let primary = self.port_for(&request.model);
        let mut targets: Vec<(Arc<dyn ModelPort>, String)> = vec![primary.clone()];
        let mut labels = vec![request.model.clone()];
        for fallback in self.fallbacks() {
            if fallback == request.model {
                continue;
            }
            let (port, model) = self.port_for(&fallback);
            if targets.iter().any(|(_, existing)| existing == &model) {
                continue;
            }
            targets.push((port, model));
            labels.push(fallback);
        }

        let mut last_error: Option<LlmError> = None;
        let mut chosen: Option<(ChatStream, usize)> = None;
        for index in 0..targets.len() {
            let (port, model) = targets[index].clone();
            let mut attempt = request.clone();
            attempt.model = model;
            match port.stream_chat(attempt).await {
                Ok(stream) => {
                    chosen = Some((stream, index));
                    break;
                }
                Err(err) => {
                    tracing::warn!(
                        model = %labels[index],
                        error = %err,
                        "模型不可用，尝试备用"
                    );
                    last_error = Some(err);
                }
            }
        }
        let Some((stream, index)) = chosen else {
            return Err(last_error.unwrap_or_else(|| LlmError::Stream("没有可用模型".into())));
        };
        let remaining: Vec<(Arc<dyn ModelPort>, String)> = targets[index + 1..].to_vec();
        let cursor = FallbackCursor {
            stream,
            remaining,
            request,
            emitted: false,
        };
        let stream = stream::unfold(cursor, |mut cursor| async move {
            loop {
                match cursor.stream.next().await {
                    Some(Ok(delta)) => {
                        cursor.emitted = true;
                        return Some((Ok(delta), cursor));
                    }
                    Some(Err(err)) => {
                        if cursor.emitted || cursor.remaining.is_empty() {
                            return Some((Err(err), cursor));
                        }
                        // 还没出字，可以安静地换下一个；一旦换成功就继续读。
                        let mut switched = None;
                        while let Some((port, model)) = cursor.remaining.first().cloned() {
                            cursor.remaining.remove(0);
                            let mut attempt = cursor.request.clone();
                            attempt.model = model;
                            match port.stream_chat(attempt).await {
                                Ok(next) => {
                                    switched = Some(next);
                                    break;
                                }
                                Err(next_err) => {
                                    tracing::warn!(error = %next_err, "备用模型也失败");
                                }
                            }
                        }
                        match switched {
                            Some(next) => {
                                cursor.stream = next;
                                continue;
                            }
                            None => return Some((Err(err), cursor)),
                        }
                    }
                    None => return None,
                }
            }
        });
        Ok(ChatStream::new(stream))
    }

    fn supports_native_tools(&self) -> bool {
        if self.default_port().supports_native_tools() {
            return true;
        }
        self.routes
            .read()
            .map(|routes| routes.values().any(|port| port.supports_native_tools()))
            .unwrap_or(false)
    }

    async fn list_models(&self) -> Result<Vec<ModelCatalogEntry>, LlmError> {
        let mut models = self.default_port().list_models().await.unwrap_or_default();
        let routes: Vec<(String, Arc<dyn ModelPort>)> = self
            .routes
            .read()
            .map(|routes| {
                routes
                    .iter()
                    .map(|(id, port)| (id.clone(), Arc::clone(port)))
                    .collect()
            })
            .unwrap_or_default();
        let catalogs = self
            .catalogs
            .read()
            .map(|catalogs| catalogs.clone())
            .unwrap_or_default();
        for (id, port) in routes {
            let entries = if let Some(catalog) = catalogs.get(&id) {
                catalog.clone()
            } else {
                port.list_models().await.unwrap_or_default()
            };
            for mut entry in entries {
                entry.id = format!("{id}/{}", entry.id);
                models.push(entry);
            }
        }
        Ok(models)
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
            .post(&url)
            .bearer_auth(&self.api_key)
            .json(&build_request_body(&request))
            .send()
            .await?;
        let status = response.status().as_u16();
        if matches!(status, 400 | 422) {
            let text = response.text().await?;
            if rejects_stream_options(status, &text) {
                tracing::warn!(status, "上游不认 stream_options，去掉 usage 请求后重试");
                let retry = self
                    .client
                    .post(&url)
                    .bearer_auth(&self.api_key)
                    .json(&build_request_body_without_usage(&request))
                    .send()
                    .await?;
                return ensure_success(retry).await;
            }
            return Err(LlmError::Upstream(status, text));
        }
        ensure_success(response).await
    }

    fn supports_native_tools(&self) -> bool {
        true
    }

    async fn list_models(&self) -> Result<Vec<ModelCatalogEntry>, LlmError> {
        let url = format!("{}/models", self.base_url);
        let response = self
            .client
            .get(url)
            .bearer_auth(&self.api_key)
            .send()
            .await?;
        let status = response.status();
        let body = response.text().await?;
        if !status.is_success() {
            return Err(LlmError::Upstream(status.as_u16(), body));
        }
        let value: Value = serde_json::from_str(&body)
            .map_err(|err| LlmError::Protocol(format!("模型目录不是 JSON: {err}")))?;
        parse_model_catalog(&value)
    }
}

fn parse_model_catalog(value: &Value) -> Result<Vec<ModelCatalogEntry>, LlmError> {
    let rows = value
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| LlmError::Protocol("模型目录缺少 data 数组".into()))?;
    let mut models = Vec::new();
    for row in rows {
        let Some(id) = row.get("id").and_then(Value::as_str) else {
            continue;
        };
        let levels = row
            .get("reasoning_levels")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|item| !item.is_empty())
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .filter(|items| !items.is_empty())
            .or_else(|| {
                row.get("supported_reasoning_levels")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item.get("effort").and_then(Value::as_str))
                            .map(str::trim)
                            .filter(|item| !item.is_empty())
                            .map(str::to_string)
                            .collect::<Vec<_>>()
                    })
                    .filter(|items| !items.is_empty())
            })
            .unwrap_or_default();
        let reasoning = row
            .get("reasoning")
            .and_then(Value::as_bool)
            .unwrap_or(!levels.is_empty());
        models.push(ModelCatalogEntry {
            id: id.to_string(),
            display_name: row
                .get("display_name")
                .and_then(Value::as_str)
                .map(str::to_string),
            owned_by: row
                .get("owned_by")
                .and_then(Value::as_str)
                .map(str::to_string),
            context_length: row.get("context_length").and_then(Value::as_u64),
            context_window: row.get("context_window").and_then(Value::as_u64),
            max_input_tokens: row.get("max_input_tokens").and_then(Value::as_u64),
            max_output_tokens: row.get("max_output_tokens").and_then(Value::as_u64),
            created: row.get("created").and_then(Value::as_i64),
            created_at: row
                .get("created_at")
                .and_then(Value::as_str)
                .map(str::to_string),
            object: row
                .get("object")
                .and_then(Value::as_str)
                .map(str::to_string),
            model_type: row.get("type").and_then(Value::as_str).map(str::to_string),
            magpie_label: row
                .get("magpie_label")
                .and_then(Value::as_str)
                .map(str::to_string),
            reasoning,
            reasoning_levels: levels,
            tool_call: row
                .get("tool_call")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            supported_parameters: json_string_array(row.get("supported_parameters")),
            input_modalities: modality_array(row, "input"),
            output_modalities: modality_array(row, "output"),
            native_endpoints: json_string_array(row.get("native_endpoints")),
            pricing: pricing_map(row),
        });
    }
    models.sort_by(|left, right| left.id.cmp(&right.id));
    models.dedup_by(|left, right| left.id == right.id);
    Ok(models)
}

fn json_string_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn modality_array(row: &Value, key: &str) -> Vec<String> {
    json_string_array(row.pointer(&format!("/modalities/{key}")))
}

fn pricing_map(row: &Value) -> BTreeMap<String, String> {
    row.get("pricing")
        .and_then(Value::as_object)
        .map(|pricing| {
            pricing
                .iter()
                .filter_map(|(key, value)| {
                    let text = match value {
                        Value::String(text) => text.clone(),
                        Value::Number(number) => number.to_string(),
                        _ => return None,
                    };
                    Some((key.clone(), text))
                })
                .collect()
        })
        .unwrap_or_default()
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
            .post(&url)
            .bearer_auth(&self.api_key)
            .json(&build_text_completion_body(&request))
            .send()
            .await?;
        let status = response.status().as_u16();
        if matches!(status, 400 | 422) {
            let text = response.text().await?;
            if rejects_stream_options(status, &text) {
                tracing::warn!(status, "上游不认 stream_options，去掉 usage 请求后重试");
                let retry = self
                    .client
                    .post(&url)
                    .bearer_auth(&self.api_key)
                    .json(&build_text_completion_body_without_usage(&request))
                    .send()
                    .await?;
                return ensure_success_with(retry, parse_text_completion_sse).await;
            }
            return Err(LlmError::Upstream(status, text));
        }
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

    fn supports_native_tools(&self) -> bool {
        true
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

    fn supports_native_tools(&self) -> bool {
        true
    }
}

// ---------------------------------------------------------------------------
// 请求体
// ---------------------------------------------------------------------------

fn openai_messages(messages: &[InMessage]) -> Vec<Value> {
    messages
        .iter()
        .map(|message| {
            if !message.tool_calls.is_empty() {
                let calls: Vec<Value> = message
                    .tool_calls
                    .iter()
                    .map(|call| {
                        json!({
                            "id": call.id,
                            "type": "function",
                            "function": {
                                "name": call.name,
                                "arguments": call.arguments,
                            }
                        })
                    })
                    .collect();
                return json!({
                    "role": "assistant",
                    "content": if message.content.is_empty() {
                        Value::Null
                    } else {
                        json!(message.content)
                    },
                    "tool_calls": calls,
                });
            }
            if let Some(call_id) = &message.tool_call_id {
                return json!({
                    "role": "tool",
                    "tool_call_id": call_id,
                    "content": message.content,
                });
            }
            let mut value = json!({"role": message.role, "content": message.content});
            if let Some(name) = &message.name {
                value["name"] = json!(name);
            }
            value
        })
        .collect()
}

/// OpenAI 兼容协议只有带上 `stream_options.include_usage` 才会在流末尾补一帧
/// `usage`。不带这帧时 token 记账只能靠估算，校准也永远拿不到样本。
fn build_request_body(request: &ChatRequest) -> Value {
    build_chat_body(request, true)
}

fn build_request_body_without_usage(request: &ChatRequest) -> Value {
    build_chat_body(request, false)
}

/// 老版本 OpenAI 兼容实现会把 `stream_options` 当未知字段直接 400。
fn rejects_stream_options(status: u16, body: &str) -> bool {
    matches!(status, 400 | 422) && body.contains("stream_options")
}

fn build_chat_body(request: &ChatRequest, include_usage: bool) -> Value {
    let mut body = json!({
        "model": request.model,
        "messages": openai_messages(&request.messages),
        "stream": true,
        "temperature": request.temperature,
        "top_p": request.top_p,
        "frequency_penalty": request.frequency_penalty,
        "presence_penalty": request.presence_penalty,
    });
    if include_usage {
        body["stream_options"] = json!({"include_usage": true});
    }
    if let Some(max) = request.max_tokens {
        body["max_tokens"] = json!(max);
    }
    if !request.tools.is_empty() {
        body["tools"] = json!(
            request
                .tools
                .iter()
                .map(|tool| json!({
                    "type": "function",
                    "function": {
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.parameters,
                    }
                }))
                .collect::<Vec<_>>()
        );
        body["tool_choice"] = json!("auto");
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
    build_text_body(request, true)
}

fn build_text_completion_body_without_usage(request: &ChatRequest) -> Value {
    build_text_body(request, false)
}

fn build_text_body(request: &ChatRequest, include_usage: bool) -> Value {
    let mut body = json!({
        "model": request.model,
        "prompt": flatten_prompt(&request.messages),
        "stream": true,
        "temperature": request.temperature,
        "top_p": request.top_p,
        "frequency_penalty": request.frequency_penalty,
        "presence_penalty": request.presence_penalty,
    });
    if include_usage {
        body["stream_options"] = json!({"include_usage": true});
    }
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

fn tool_input_json(arguments: &str) -> Value {
    serde_json::from_str(arguments).unwrap_or_else(|_| json!({"_raw": arguments}))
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
            if !m.tool_calls.is_empty() {
                let mut blocks = Vec::new();
                if !m.content.trim().is_empty() {
                    blocks.push(json!({"type": "text", "text": m.content}));
                }
                for call in &m.tool_calls {
                    blocks.push(json!({
                        "type": "tool_use",
                        "id": call.id,
                        "name": call.name,
                        "input": tool_input_json(&call.arguments),
                    }));
                }
                return json!({"role": "assistant", "content": blocks});
            }
            if let Some(call_id) = &m.tool_call_id {
                return json!({
                    "role": "user",
                    "content": [{
                        "type": "tool_result",
                        "tool_use_id": call_id,
                        "content": m.content,
                    }],
                });
            }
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
    if !request.tools.is_empty() {
        body["tools"] = json!(
            request
                .tools
                .iter()
                .map(|tool| json!({
                    "name": tool.name,
                    "description": tool.description,
                    "input_schema": tool.parameters,
                }))
                .collect::<Vec<_>>()
        );
        body["tool_choice"] = json!({"type": "auto"});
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
        if !message.tool_calls.is_empty() {
            let parts: Vec<Value> = message
                .tool_calls
                .iter()
                .map(|call| {
                    json!({
                        "functionCall": {
                            "name": call.name,
                            "args": tool_input_json(&call.arguments),
                        }
                    })
                })
                .collect();
            contents.push(json!({"role": "model", "parts": parts}));
            last_role = "model";
            continue;
        }
        if message.tool_call_id.is_some() {
            let name = message.name.as_deref().unwrap_or("tool");
            let response = serde_json::from_str::<Value>(&message.content)
                .unwrap_or_else(|_| json!({"result": message.content}));
            contents.push(json!({
                "role": "user",
                "parts": [{
                    "functionResponse": {
                        "name": name,
                        "response": response,
                    }
                }],
            }));
            last_role = "user";
            continue;
        }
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
    if !request.tools.is_empty() {
        body["tools"] = json!([{
            "functionDeclarations": request
                .tools
                .iter()
                .map(|tool| json!({
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": tool.parameters,
                }))
                .collect::<Vec<_>>()
        }]);
        body["toolConfig"] = json!({"functionCallingConfig": {"mode": "AUTO"}});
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
                        SseBlock::Delta {
                            content,
                            reasoning,
                            tool_calls,
                        } => {
                            if let Some(text) = reasoning {
                                pending.push(ChatDelta::Reasoning(text));
                            }
                            if let Some(text) = content {
                                pending.push(ChatDelta::Content(text));
                            }
                            pending.extend(tool_calls.into_iter().map(ChatDelta::ToolCall));
                            if !pending.is_empty() {
                                return Some((
                                    Ok(pending.remove(0)),
                                    (bytes, buffer, finished, pending),
                                ));
                            }
                            continue;
                        }
                        SseBlock::Usage(usage) => {
                            return Some((
                                Ok(ChatDelta::Usage(usage)),
                                (bytes, buffer, finished, pending),
                            ));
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
        tool_calls: Vec<ChatToolCall>,
    },
    /// 只有用量、没有正文的收尾帧。OpenAI 兼容端点（`stream_options.
    /// include_usage`）和 DeepSeek 都在 `[DONE]` 前单独发一帧
    /// `{"choices":[],"usage":{...}}`；此前这里被当成空块丢掉，导致
    /// `reply.usage` 永远是 None，记账只能用估算值。
    Usage(ChatUsage),
    Done,
    Ignore,
    Error(LlmError),
}

/// 从 OpenAI 兼容的帧里抽 `usage`。DeepSeek 直接给 `cached_tokens`，
/// OpenAI 套一层 `prompt_tokens_details`，两种都认。
fn parse_openai_usage(value: &Value) -> Option<ChatUsage> {
    let usage = value.get("usage")?;
    let prompt_tokens = usage.get("prompt_tokens").and_then(Value::as_u64)?;
    let completion_tokens = usage
        .get("completion_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cached_tokens = usage
        .get("prompt_tokens_details")
        .and_then(|details| details.get("cached_tokens"))
        .and_then(Value::as_u64)
        .or_else(|| usage.get("cached_tokens").and_then(Value::as_u64))
        .unwrap_or(0);
    Some(ChatUsage {
        prompt_tokens,
        completion_tokens,
        cached_tokens,
    })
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

fn tool_argument_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn parse_openai_tool_calls(delta: &Value) -> Vec<ChatToolCall> {
    let Some(items) = delta.get("tool_calls").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .filter_map(|(position, item)| {
            let index = item
                .get("index")
                .and_then(Value::as_u64)
                .unwrap_or(position as u64) as u32;
            let id = item
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let function = item.get("function");
            let name = function
                .and_then(|f| f.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let arguments = function
                .and_then(|f| f.get("arguments"))
                .map(tool_argument_text)
                .unwrap_or_default();
            if id.is_empty() && name.is_empty() && arguments.is_empty() {
                return None;
            }
            Some(ChatToolCall {
                index,
                id,
                name,
                arguments,
            })
        })
        .collect()
}

fn parse_openai_sse(block: &str) -> SseBlock {
    if block.contains("[DONE]") {
        return SseBlock::Done;
    }
    let mut last_content: Option<String> = None;
    let mut last_reasoning: Option<String> = None;
    let mut tool_calls = Vec::new();
    let mut usage: Option<ChatUsage> = None;
    for value in data_payloads(block) {
        if let Some(err) = upstream_error(&value) {
            return SseBlock::Error(LlmError::Upstream(200, err));
        }
        // usage 先取：收尾帧的 `choices` 是空数组，下面的 delta 守卫会直接跳过。
        if let Some(found) = parse_openai_usage(&value) {
            usage = Some(found);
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
        tool_calls.extend(parse_openai_tool_calls(delta));
    }
    if last_content.is_none() && last_reasoning.is_none() && tool_calls.is_empty() {
        // 正文和 usage 挤在同一帧时优先保正文：主流端点都是分开发，不值得为此
        // 把 SseBlock::Delta 也塞一个 usage 字段。
        match usage {
            Some(usage) => SseBlock::Usage(usage),
            None => SseBlock::Ignore,
        }
    } else {
        SseBlock::Delta {
            content: last_content,
            reasoning: last_reasoning,
            tool_calls,
        }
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
            tool_calls: Vec::new(),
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
        let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as u32;
        if kind == "message_stop" {
            return SseBlock::Done;
        }
        if kind == "content_block_start" {
            let content_block = value.get("content_block");
            if content_block
                .and_then(|b| b.get("type"))
                .and_then(Value::as_str)
                == Some("tool_use")
            {
                let content_block = content_block.expect("tool_use block");
                return SseBlock::Delta {
                    content: None,
                    reasoning: None,
                    tool_calls: vec![ChatToolCall {
                        index,
                        id: content_block
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        name: content_block
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        arguments: String::new(),
                    }],
                };
            }
        }
        if kind == "content_block_delta" {
            let delta = value.get("delta");
            let delta_type = delta
                .and_then(|d| d.get("type"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            if delta_type == "input_json_delta" {
                let partial = delta
                    .and_then(|d| d.get("partial_json"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if !partial.is_empty() {
                    return SseBlock::Delta {
                        content: None,
                        reasoning: None,
                        tool_calls: vec![ChatToolCall {
                            index,
                            id: String::new(),
                            name: String::new(),
                            arguments: partial.to_string(),
                        }],
                    };
                }
            }
            if let Some(text) = delta
                .and_then(|d| d.get("text"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                return SseBlock::Delta {
                    content: Some(text.to_string()),
                    reasoning: None,
                    tool_calls: Vec::new(),
                };
            }
        }
    }
    SseBlock::Ignore
}

fn parse_gemini_sse(block: &str) -> SseBlock {
    let mut text = String::new();
    let mut tool_calls = Vec::new();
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
            for (index, part) in parts.iter().enumerate() {
                if let Some(piece) = part.get("text").and_then(Value::as_str) {
                    text.push_str(piece);
                }
                if let Some(call) = part.get("functionCall") {
                    let name = call
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let arguments = call.get("args").map(tool_argument_text).unwrap_or_default();
                    if !name.is_empty() {
                        tool_calls.push(ChatToolCall {
                            index: index as u32,
                            id: String::new(),
                            name,
                            arguments,
                        });
                    }
                }
            }
        }
    }
    if text.is_empty() && tool_calls.is_empty() {
        SseBlock::Ignore
    } else {
        SseBlock::Delta {
            content: (!text.is_empty()).then_some(text),
            reasoning: None,
            tool_calls,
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
            tools: Vec::new(),
        }
    }

    #[test]
    fn parses_openai_usage_only_frame() {
        // OpenAI `stream_options.include_usage` 的收尾帧：choices 空、只有 usage。
        match parse_openai_sse(
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":1234,\"completion_tokens\":56,\"prompt_tokens_details\":{\"cached_tokens\":1024}}}\n\n",
        ) {
            SseBlock::Usage(usage) => {
                assert_eq!(usage.prompt_tokens, 1234);
                assert_eq!(usage.completion_tokens, 56);
                assert_eq!(usage.cached_tokens, 1024);
            }
            _ => panic!("期望解析出 usage 帧"),
        }
    }

    #[test]
    fn parses_deepseek_style_usage_without_details() {
        match parse_openai_sse(
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":900,\"completion_tokens\":12,\"cached_tokens\":640}}\n\n",
        ) {
            SseBlock::Usage(usage) => assert_eq!(usage.cached_tokens, 640),
            _ => panic!("DeepSeek 的 cached_tokens 直接挂在 usage 上"),
        }
    }

    #[test]
    fn usage_frame_without_prompt_tokens_is_still_ignored() {
        // 有的端点只报 completion_tokens；缺 prompt_tokens 时不能当成账，
        // 否则用量统计会莫名其妙归零。
        match parse_openai_sse("data: {\"choices\":[],\"usage\":{\"completion_tokens\":7}}\n\n") {
            SseBlock::Ignore => {}
            _ => panic!("不完整的 usage 应当忽略"),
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
    fn request_body_asks_for_usage_frame() {
        let request = sample_request();
        let body = build_request_body(&request);
        assert_eq!(body["stream_options"]["include_usage"], true);
        let bare = build_request_body_without_usage(&request);
        assert!(bare.get("stream_options").is_none());
        let text = build_text_completion_body(&request);
        assert_eq!(text["stream_options"]["include_usage"], true);
        let text_bare = build_text_completion_body_without_usage(&request);
        assert!(text_bare.get("stream_options").is_none());
    }

    #[test]
    fn only_4xx_complaining_about_stream_options_triggers_fallback() {
        assert!(rejects_stream_options(
            400,
            r#"{"error":{"message":"Unrecognized request argument supplied: stream_options"}}"#
        ));
        assert!(rejects_stream_options(422, "unknown field stream_options"));
        assert!(!rejects_stream_options(400, "context length exceeded"));
        assert!(!rejects_stream_options(500, "stream_options boom"));
    }

    fn sample_tool() -> ChatToolSpec {
        ChatToolSpec::new(
            "dice.roll",
            "掷骰子",
            json!({"type": "object", "properties": {"sides": {"type": "integer"}}}),
        )
    }

    #[test]
    fn request_body_carries_native_tools() {
        let mut request = sample_request();
        request.tools = vec![sample_tool()];
        let body = build_request_body(&request);
        assert_eq!(body["tools"][0]["type"], "function");
        assert_eq!(body["tools"][0]["function"]["name"], "dice.roll");
        assert_eq!(body["tool_choice"], "auto");

        let anthropic = build_anthropic_body(&request);
        assert_eq!(anthropic["tools"][0]["name"], "dice.roll");
        assert_eq!(anthropic["tools"][0]["input_schema"]["type"], "object");
        assert_eq!(anthropic["tool_choice"]["type"], "auto");

        let gemini = build_gemini_body(&request);
        assert_eq!(
            gemini["tools"][0]["functionDeclarations"][0]["name"],
            "dice.roll"
        );
        assert_eq!(
            gemini["toolConfig"]["functionCallingConfig"]["mode"],
            "AUTO"
        );
    }

    #[test]
    fn request_body_carries_tool_history() {
        let mut request = sample_request();
        request.messages = vec![
            InMessage::new("system", "你是决策器"),
            InMessage::new("user", "掷骰"),
            InMessage::tool_call("call_1", "dice.roll", "{\"sides\":20}"),
            InMessage::tool_result("call_1", "dice.roll", "{\"total\":16}"),
            InMessage::new("user", "继续"),
        ];

        let openai = build_request_body(&request);
        assert_eq!(openai["messages"][2]["role"], "assistant");
        assert_eq!(openai["messages"][2]["tool_calls"][0]["id"], "call_1");
        assert_eq!(
            openai["messages"][2]["tool_calls"][0]["function"]["name"],
            "dice.roll"
        );
        assert_eq!(openai["messages"][3]["role"], "tool");
        assert_eq!(openai["messages"][3]["tool_call_id"], "call_1");

        let anthropic = build_anthropic_body(&request);
        assert_eq!(anthropic["messages"][1]["content"][0]["type"], "tool_use");
        assert_eq!(anthropic["messages"][1]["content"][0]["name"], "dice.roll");
        assert_eq!(
            anthropic["messages"][2]["content"][0]["type"],
            "tool_result"
        );
        assert_eq!(
            anthropic["messages"][2]["content"][0]["tool_use_id"],
            "call_1"
        );

        let gemini = build_gemini_body(&request);
        assert_eq!(
            gemini["contents"][1]["parts"][0]["functionCall"]["name"],
            "dice.roll"
        );
        assert_eq!(
            gemini["contents"][2]["parts"][0]["functionResponse"]["name"],
            "dice.roll"
        );
    }

    #[test]
    fn parses_openai_tool_call_fragments() {
        let block = r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"dice.roll","arguments":"{\"sides\":20}"}}]}}]}"#;
        match parse_openai_sse(block) {
            SseBlock::Delta { tool_calls, .. } => {
                assert_eq!(tool_calls.len(), 1);
                assert_eq!(tool_calls[0].index, 0);
                assert_eq!(tool_calls[0].id, "call_1");
                assert_eq!(tool_calls[0].name, "dice.roll");
                assert_eq!(tool_calls[0].arguments, r#"{"sides":20}"#);
            }
            _ => panic!("expected tool call delta"),
        }
    }

    #[test]
    fn parses_anthropic_tool_use_stream() {
        let start = r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"dice.roll","input":{}}}"#;
        match parse_anthropic_sse(start) {
            SseBlock::Delta { tool_calls, .. } => {
                assert_eq!(tool_calls[0].index, 1);
                assert_eq!(tool_calls[0].id, "toolu_1");
                assert_eq!(tool_calls[0].name, "dice.roll");
                assert!(tool_calls[0].arguments.is_empty());
            }
            _ => panic!("expected tool_use start"),
        }

        let delta = r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"sides\":20}"}}"#;
        match parse_anthropic_sse(delta) {
            SseBlock::Delta { tool_calls, .. } => {
                assert_eq!(tool_calls[0].index, 1);
                assert_eq!(tool_calls[0].arguments, r#"{"sides":20}"#);
            }
            _ => panic!("expected input_json_delta"),
        }
    }

    #[test]
    fn parses_gemini_function_call() {
        let block = r#"data: {"candidates":[{"content":{"parts":[{"functionCall":{"name":"dice.roll","args":{"sides":20}}}]}}]}"#;
        match parse_gemini_sse(block) {
            SseBlock::Delta { tool_calls, .. } => {
                assert_eq!(tool_calls[0].name, "dice.roll");
                assert_eq!(tool_calls[0].arguments, r#"{"sides":20}"#);
            }
            _ => panic!("expected function call"),
        }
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

    #[test]
    fn parses_model_catalog_with_and_without_reasoning_levels() {
        let catalog = parse_model_catalog(&json!({
            "data": [
                {
                    "id": "vendor/alpha",
                    "display_name": "Alpha",
                    "context_length": 1000000,
                    "context_window": 1000000,
                    "max_input_tokens": 900000,
                    "max_output_tokens": 64000,
                    "created": 0,
                    "created_at": "2025-01-01T00:00:00Z",
                    "object": "model",
                    "type": "model",
                    "magpie_label": "Alpha · routing group",
                    "native_endpoints": ["/v1/chat/completions"],
                    "pricing": {
                        "prompt": "0.00000015",
                        "completion": "0.0000006",
                        "input_cache_read": 0
                    },
                    "reasoning": true,
                    "reasoning_levels": ["low", "high", "max"],
                    "tool_call": true,
                    "supported_parameters": ["tools", "tool_choice", "reasoning"],
                    "modalities": {"input": ["text", "image"], "output": ["text"]}
                },
                {
                    "id": "vendor/beta",
                    "supported_reasoning_levels": [{"effort": "none"}, {"effort": "high"}]
                },
                {"id": "vendor/gamma"}
            ]
        }))
        .unwrap();
        assert_eq!(catalog.len(), 3);
        assert_eq!(catalog[0].id, "vendor/alpha");
        assert_eq!(catalog[0].reasoning_levels, ["low", "high", "max"]);
        assert_eq!(catalog[0].context_length, Some(1_000_000));
        assert_eq!(catalog[0].context_window, Some(1_000_000));
        assert_eq!(catalog[0].max_input_tokens, Some(900_000));
        assert_eq!(catalog[0].created, Some(0));
        assert_eq!(
            catalog[0].created_at.as_deref(),
            Some("2025-01-01T00:00:00Z")
        );
        assert_eq!(catalog[0].object.as_deref(), Some("model"));
        assert_eq!(catalog[0].model_type.as_deref(), Some("model"));
        assert_eq!(
            catalog[0].magpie_label.as_deref(),
            Some("Alpha · routing group")
        );
        assert_eq!(catalog[0].native_endpoints, ["/v1/chat/completions"]);
        assert_eq!(
            catalog[0].pricing.get("prompt").map(String::as_str),
            Some("0.00000015")
        );
        assert_eq!(
            catalog[0]
                .pricing
                .get("input_cache_read")
                .map(String::as_str),
            Some("0")
        );
        assert!(catalog[0].tool_call);
        assert_eq!(
            catalog[0].supported_parameters,
            ["tools", "tool_choice", "reasoning"]
        );
        assert_eq!(catalog[0].input_modalities, ["text", "image"]);
        assert_eq!(catalog[0].output_modalities, ["text"]);
        assert_eq!(catalog[1].reasoning_levels, ["none", "high"]);
        assert!(!catalog[2].reasoning);
        assert!(catalog[2].reasoning_levels.is_empty());
    }

    struct TaggedModel {
        tag: &'static str,
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }

    #[async_trait]
    impl ModelPort for TaggedModel {
        async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
            self.seen
                .lock()
                .expect("seen")
                .push(format!("{}:{}", self.tag, request.model));
            Ok(ChatStream::new(stream::iter(vec![Ok(ChatDelta::Content(
                self.tag.to_string(),
            ))])))
        }

        async fn list_models(&self) -> Result<Vec<ModelCatalogEntry>, LlmError> {
            Ok(vec![ModelCatalogEntry {
                id: self.tag.to_string(),
                display_name: None,
                owned_by: None,
                context_length: None,
                context_window: None,
                max_input_tokens: None,
                max_output_tokens: None,
                created: None,
                created_at: None,
                object: None,
                model_type: None,
                magpie_label: None,
                reasoning: false,
                reasoning_levels: Vec::new(),
                tool_call: false,
                supported_parameters: Vec::new(),
                input_modalities: Vec::new(),
                output_modalities: Vec::new(),
                native_endpoints: Vec::new(),
                pricing: BTreeMap::new(),
            }])
        }
    }

    #[tokio::test]
    async fn router_dispatches_by_provider_prefix_and_aggregates_models() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let default = Arc::new(TaggedModel {
            tag: "default",
            seen: Arc::clone(&seen),
        });
        let vendor = Arc::new(TaggedModel {
            tag: "vendor",
            seen: Arc::clone(&seen),
        });
        let router = ProviderRouter::new(default);
        router.install("vendor", vendor);
        router
            .stream_chat(ChatRequest {
                model: "vendor/model-a".into(),
                ..sample_request()
            })
            .await
            .expect("routed");
        router
            .stream_chat(ChatRequest {
                model: "gateway/model-b".into(),
                ..sample_request()
            })
            .await
            .expect("default");
        assert_eq!(
            seen.lock().expect("seen").as_slice(),
            ["vendor:model-a", "default:gateway/model-b"]
        );
        let ids: Vec<String> = router
            .list_models()
            .await
            .expect("catalog")
            .into_iter()
            .map(|entry| entry.id)
            .collect();
        assert!(ids.contains(&"default".to_string()));
        assert!(ids.contains(&"vendor/vendor".to_string()));
    }

    struct BrokenModel;

    #[async_trait]
    impl ModelPort for BrokenModel {
        async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
            Err(LlmError::Upstream(503, "unavailable".into()))
        }
    }

    struct HalfThenBroken;

    #[async_trait]
    impl ModelPort for HalfThenBroken {
        async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
            Ok(ChatStream::new(stream::iter(vec![
                Ok(ChatDelta::Content("半".into())),
                Err(LlmError::Stream("中途断开".into())),
            ])))
        }
    }

    async fn collect_text(stream: &mut ChatStream) -> (String, Option<LlmError>) {
        let mut text = String::new();
        while let Some(item) = stream.next().await {
            match item {
                Ok(ChatDelta::Content(chunk)) => text.push_str(&chunk),
                Ok(_) => {}
                Err(err) => return (text, Some(err)),
            }
        }
        (text, None)
    }

    #[tokio::test]
    async fn router_switches_to_fallback_when_primary_fails_before_first_delta() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = ProviderRouter::new(Arc::new(BrokenModel));
        router.install(
            "backup",
            Arc::new(TaggedModel {
                tag: "backup",
                seen: Arc::clone(&seen),
            }),
        );
        router.set_fallbacks(vec!["backup/model-b".into()]);
        let mut stream = router
            .stream_chat(ChatRequest {
                model: "gateway/model-a".into(),
                ..sample_request()
            })
            .await
            .expect("fallback stream");
        let (text, error) = collect_text(&mut stream).await;
        assert!(error.is_none());
        assert_eq!(text, "backup");
        assert_eq!(seen.lock().expect("seen").as_slice(), ["backup:model-b"]);
    }

    #[tokio::test]
    async fn router_does_not_replay_after_the_first_delta() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = ProviderRouter::new(Arc::new(HalfThenBroken));
        router.install(
            "backup",
            Arc::new(TaggedModel {
                tag: "backup",
                seen: Arc::clone(&seen),
            }),
        );
        router.set_fallbacks(vec!["backup/model-b".into()]);
        let mut stream = router
            .stream_chat(ChatRequest {
                model: "gateway/model-a".into(),
                ..sample_request()
            })
            .await
            .expect("primary stream");
        let (text, error) = collect_text(&mut stream).await;
        assert_eq!(text, "半");
        assert!(
            error.is_some(),
            "已经出字后断开必须报错，不能悄悄换模型重放"
        );
        assert!(seen.lock().expect("seen").is_empty(), "备用模型不应被调用");
    }

    #[tokio::test]
    async fn router_leaves_fallback_untouched_when_primary_works() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = ProviderRouter::new(Arc::new(TaggedModel {
            tag: "default",
            seen: Arc::clone(&seen),
        }));
        router.install(
            "backup",
            Arc::new(TaggedModel {
                tag: "backup",
                seen: Arc::clone(&seen),
            }),
        );
        router.set_fallbacks(vec!["backup/model-b".into()]);
        let mut stream = router.stream_chat(sample_request()).await.expect("primary");
        let (text, error) = collect_text(&mut stream).await;
        assert!(error.is_none());
        assert_eq!(text, "default");
        assert_eq!(
            seen.lock().expect("seen").as_slice(),
            ["default:test-model"]
        );
    }

    #[test]
    fn fallback_chain_is_trimmed_deduped_and_capped() {
        let router = ProviderRouter::new(Arc::new(BrokenModel));
        router.set_fallbacks(vec![
            " a/one ".into(),
            "a/one".into(),
            "".into(),
            "b/two".into(),
            "c/three".into(),
            "d/four".into(),
            "e/five".into(),
        ]);
        assert_eq!(router.fallbacks(), ["a/one", "b/two", "c/three", "d/four"]);
    }
}
