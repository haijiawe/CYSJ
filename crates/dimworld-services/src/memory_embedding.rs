//! 向量嵌入端口与内置实现：OpenAI 兼容、本地哈希嵌入。

use super::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbeddingRequest {
    pub texts: Vec<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[async_trait]
pub trait EmbeddingPort: Send + Sync {
    async fn embed(&self, request: EmbeddingRequest) -> Result<Vec<Vec<f32>>, ServiceError>;
}

pub struct OpenAiEmbedding {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
    model: String,
}

impl OpenAiEmbedding {
    pub fn new(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
    ) -> Self {
        Self {
            client: client(),
            base_url: trim_base(&base_url.into()),
            api_key: api_key.into(),
            model: model.into(),
        }
    }
}

#[async_trait]
impl EmbeddingPort for OpenAiEmbedding {
    async fn embed(&self, request: EmbeddingRequest) -> Result<Vec<Vec<f32>>, ServiceError> {
        let body = json!({
            "model": request.model.as_deref().unwrap_or(&self.model),
            "input": request.texts,
            "encoding_format": "float",
        });
        let response = self
            .client
            .post(format!("{}/embeddings", self.base_url))
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await?;
        if !response.status().is_success() {
            let status = response.status().as_u16();
            let text = response.text().await.unwrap_or_default();
            return Err(ServiceError::Upstream(status, truncate(&text, 400)));
        }
        let value: Value = response.json().await?;
        if let Some(err) = value
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
        {
            return Err(ServiceError::Upstream(200, err.to_string()));
        }
        let data = value
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(|| ServiceError::Protocol("嵌入响应缺少 data".into()))?;
        let mut out = Vec::with_capacity(data.len());
        for item in data {
            let vector = item
                .get("embedding")
                .and_then(Value::as_array)
                .ok_or_else(|| ServiceError::Protocol("嵌入响应缺少 embedding".into()))?;
            let values = vector
                .iter()
                .filter_map(Value::as_f64)
                .map(|v| v as f32)
                .collect::<Vec<_>>();
            out.push(values);
        }
        Ok(out)
    }
}

/// 无网络时的确定性本地嵌入。它不是语义模型，但仍是可检索的向量，
/// 让离线测试、纯本地模式和 CI 不会因为缺 API key 直接失效。
pub struct HashEmbedding {
    dimensions: usize,
}

impl HashEmbedding {
    pub fn new(dimensions: usize) -> Self {
        Self {
            dimensions: dimensions.max(8),
        }
    }
}

impl Default for HashEmbedding {
    fn default() -> Self {
        Self::new(128)
    }
}

#[async_trait]
impl EmbeddingPort for HashEmbedding {
    async fn embed(&self, request: EmbeddingRequest) -> Result<Vec<Vec<f32>>, ServiceError> {
        Ok(request
            .texts
            .iter()
            .map(|text| hash_embed(text, self.dimensions))
            .collect())
    }
}

pub(crate) fn hash_embed(text: &str, dimensions: usize) -> Vec<f32> {
    let mut vector = vec![0.0f32; dimensions];
    let mut token = String::new();
    let flush = |token: &mut String, vector: &mut Vec<f32>| {
        if token.is_empty() {
            return;
        }
        hash_piece(token, 1.0, vector);
        let chars: Vec<char> = token.chars().collect();
        let cjk = chars.iter().all(|ch| (*ch as u32) >= 0x2E80);
        if cjk {
            // 中文按单字与二元组同时入桶：连续词与拆开的词能共享子串，
            // 比整词哈希更适合没有分词器的本地离线嵌入。
            for ch in &chars {
                hash_piece(&ch.to_string(), 0.45, vector);
            }
            for pair in chars.windows(2) {
                let piece: String = pair.iter().collect();
                hash_piece(&piece, 0.8, vector);
            }
        }
        token.clear();
    };
    for ch in text.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_alphanumeric() || (lower as u32) >= 0x2E80 {
            token.push(lower);
        } else {
            flush(&mut token, &mut vector);
        }
    }
    flush(&mut token, &mut vector);
    normalize(&mut vector);
    vector
}

fn hash_piece(piece: &str, weight: f32, vector: &mut [f32]) {
    if piece.is_empty() {
        return;
    }
    let hash = fnv1a(piece);
    let index = (hash % vector.len() as u64) as usize;
    vector[index] += weight;
}

fn fnv1a(text: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in text.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn normalize(vector: &mut [f32]) {
    let norm = vector.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 0.0 {
        for value in vector.iter_mut() {
            *value /= norm;
        }
    }
}
