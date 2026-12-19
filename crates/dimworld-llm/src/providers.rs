// 从 lib.rs 拆出：四种协议族的服务商实现。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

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

pub(crate) fn http_client() -> reqwest::Client {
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

pub(crate) fn parse_model_catalog(value: &Value) -> Result<Vec<ModelCatalogEntry>, LlmError> {
    // 不同网关的模型目录形状不完全一致：标准 OpenAI 兼容端点用
    // `{"data":[...]}`，部分本地网关用 `{"models":[...]}` 或直接返回数组。
    // 只要每项带 id，就尽量收进列表，而不是因为多包一层就整页为空。
    let rows = value
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| value.get("models").and_then(Value::as_array))
        .or_else(|| value.as_array())
        .ok_or_else(|| LlmError::Protocol("模型目录缺少 data 数组".into()))?;
    let mut models = Vec::new();
    for row in rows {
        let id = row
            .get("id")
            .and_then(Value::as_str)
            .or_else(|| row.get("name").and_then(Value::as_str));
        let Some(id) = id else {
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
        let display_name = row
            .get("display_name")
            .and_then(Value::as_str)
            .or_else(|| {
                row.get("name")
                    .and_then(Value::as_str)
                    .filter(|name| *name != id)
            })
            .map(str::to_string);
        let context_length = positive_u64(row.get("context_length"))
            .or_else(|| positive_u64(row.pointer("/limit/context")))
            .or_else(|| positive_u64(row.pointer("/top_provider/context_length")));
        let max_output_tokens = positive_u64(row.get("max_output_tokens"))
            .or_else(|| positive_u64(row.pointer("/limit/output")))
            .or_else(|| positive_u64(row.pointer("/top_provider/max_completion_tokens")));
        models.push(ModelCatalogEntry {
            id: id.to_string(),
            display_name,
            owned_by: row
                .get("owned_by")
                .and_then(Value::as_str)
                .map(str::to_string),
            context_length,
            context_window: positive_u64(row.get("context_window")),
            max_input_tokens: positive_u64(row.get("max_input_tokens")),
            max_output_tokens,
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

fn positive_u64(value: Option<&Value>) -> Option<u64> {
    value.and_then(Value::as_u64).filter(|number| *number > 0)
}

pub(crate) fn json_string_array(value: Option<&Value>) -> Vec<String> {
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

pub(crate) fn modality_array(row: &Value, key: &str) -> Vec<String> {
    json_string_array(row.pointer(&format!("/modalities/{key}")))
}

pub(crate) fn pricing_map(row: &Value) -> BTreeMap<String, String> {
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
