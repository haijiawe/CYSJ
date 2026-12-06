//! 共享服务层：TTS、图像、向量记忆。
//!
//! 这些能力和聊天协议解耦：上层只依赖端口 trait，默认实现走 OpenAI 兼容端点，
//! 换厂商时替换实现即可。翻译不在这里，它复用 [`dimworld_llm::ModelPort`]，
//! 因为“把一段话翻译成另一种语言”本质仍是一次模型调用。
//!
//! 向量索引采用本地 JSON + 余弦相似度。它适合单机几千条消息；
//! 数据量再大时替换 [`VectorStore`] 的持久化即可，调用方不用改。

use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, ChildStdin};
use tokio::sync::mpsc;

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("HTTP 错误: {0}")]
    Http(#[from] reqwest::Error),
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON 错误: {0}")]
    Json(#[from] serde_json::Error),
    #[error("上游返回 {0}: {1}")]
    Upstream(u16, String),
    #[error("协议错误: {0}")]
    Protocol(String),
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(20))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

fn trim_base(base_url: &str) -> String {
    base_url.trim_end_matches('/').to_string()
}

// ---------------------------------------------------------------------------
// TTS
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtsRequest {
    pub text: String,
    #[serde(default)]
    pub voice: Option<String>,
    /// mp3 / opus / aac / flac / wav / pcm
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default = "default_speed")]
    pub speed: f32,
    #[serde(default)]
    pub model: Option<String>,
}

fn default_speed() -> f32 {
    1.0
}

#[derive(Debug, Clone)]
pub struct AudioResult {
    pub bytes: Vec<u8>,
    pub mime: String,
}

#[async_trait]
pub trait TtsPort: Send + Sync {
    async fn synthesize(&self, request: TtsRequest) -> Result<AudioResult, ServiceError>;
}

pub struct OpenAiTts {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
    model: String,
    voice: String,
}

impl OpenAiTts {
    pub fn new(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
        voice: impl Into<String>,
    ) -> Self {
        Self {
            client: client(),
            base_url: trim_base(&base_url.into()),
            api_key: api_key.into(),
            model: model.into(),
            voice: voice.into(),
        }
    }
}

#[async_trait]
impl TtsPort for OpenAiTts {
    async fn synthesize(&self, request: TtsRequest) -> Result<AudioResult, ServiceError> {
        let format = request.format.as_deref().unwrap_or("mp3");
        let body = json!({
            "model": request.model.as_deref().unwrap_or(&self.model),
            "input": request.text,
            "voice": request.voice.as_deref().unwrap_or(&self.voice),
            "response_format": format,
            "speed": request.speed.clamp(0.25, 4.0),
        });
        let response = self
            .client
            .post(format!("{}/audio/speech", self.base_url))
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await?;
        if !response.status().is_success() {
            let status = response.status().as_u16();
            let text = response.text().await.unwrap_or_default();
            return Err(ServiceError::Upstream(status, truncate(&text, 400)));
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("audio/mpeg")
            .to_string();
        let bytes = response.bytes().await?.to_vec();
        Ok(AudioResult {
            bytes,
            mime: content_type,
        })
    }
}

// ---------------------------------------------------------------------------
// 图像
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageRequest {
    pub prompt: String,
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    /// `b64_json` 或 `url`；本地保存优先 b64。
    #[serde(default)]
    pub response_format: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ImageResult {
    pub bytes: Option<Vec<u8>>,
    pub url: Option<String>,
    pub revised_prompt: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ImageEditRequest {
    /// 源图字节；由调用方从受限工作区读取，服务层不解析任意路径。
    pub image: Vec<u8>,
    /// 源图扩展名，不含点；用于临时文件和 multipart mime。
    pub extension: String,
    pub prompt: String,
    pub size: Option<String>,
    pub model: Option<String>,
}

#[async_trait]
pub trait ImagePort: Send + Sync {
    async fn generate(&self, request: ImageRequest) -> Result<ImageResult, ServiceError>;

    /// 图生图/图片编辑。默认明确报不支持，避免把编辑请求悄悄降级成重新生成。
    async fn edit(&self, _request: ImageEditRequest) -> Result<ImageResult, ServiceError> {
        Err(ServiceError::Protocol(
            "当前图像服务不支持图片编辑（image.edit）".into(),
        ))
    }
}

#[derive(Debug, Clone)]
pub struct TranscriptionRequest {
    /// 已由调用方限制在 Agent 工作区内的音视频文件。
    pub path: PathBuf,
    pub language: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TranscriptionResult {
    pub text: String,
}

#[async_trait]
pub trait TranscriptionPort: Send + Sync {
    async fn transcribe(
        &self,
        request: TranscriptionRequest,
    ) -> Result<TranscriptionResult, ServiceError>;
}

/// 流式识别的增量事件。`Partial` 是还在变化的假设，`Final` 是一句话
/// 的稳定结果，`Done` 表示这一路音频结束。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamingAsrEvent {
    Partial(String),
    Final(String),
    Done(Option<String>),
}

pub struct StreamingAsrSession {
    pub child: Child,
    pub stdin: ChildStdin,
    pub events: mpsc::Receiver<StreamingAsrEvent>,
}

/// 真流式 ASR：调用方持续写 16 kHz 单声道 s16le PCM，按事件读取部分结果。
/// 只有支持原生流式输入的实现才注册它；普通文件转写仍走 `TranscriptionPort`。
#[async_trait]
pub trait StreamingAsrPort: Send + Sync {
    async fn start_stream(&self, language: &str) -> Result<StreamingAsrSession, ServiceError>;
}

#[derive(Debug, Clone)]
pub struct OcrRequest {
    /// 已由调用方限制在 Agent 工作区内的图片或 PDF。
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct OcrResult {
    pub text: String,
}

#[async_trait]
pub trait OcrPort: Send + Sync {
    async fn extract(&self, request: OcrRequest) -> Result<OcrResult, ServiceError>;
}

// ---------------------------------------------------------------------------
// 浏览器自动化（Chrome DevTools Protocol）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BrowserRequest {
    pub action: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub selector: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub submit: bool,
    #[serde(default)]
    pub path: Option<PathBuf>,
    #[serde(default)]
    pub expression: Option<String>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserResult {
    pub value: serde_json::Value,
}

#[async_trait]
pub trait BrowserPort: Send + Sync {
    async fn run(&self, request: BrowserRequest) -> Result<BrowserResult, ServiceError>;
}

/// 用本机 Node 驱动 Chrome CDP；脚本编译进二进制，不依赖项目目录。
pub struct CdpBrowser {
    node: String,
    profile: PathBuf,
    port: u16,
}

impl CdpBrowser {
    pub fn new(profile_root: impl Into<PathBuf>) -> Self {
        let port = std::env::var("DIMWORLD_BROWSER_PORT")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(9333);
        Self {
            node: std::env::var("DIMWORLD_NODE").unwrap_or_else(|_| "node".into()),
            profile: profile_root.into().join("browser-profile"),
            port,
        }
    }

    fn script_path() -> Result<PathBuf, ServiceError> {
        static SCRIPT: std::sync::OnceLock<Result<PathBuf, String>> = std::sync::OnceLock::new();
        SCRIPT
            .get_or_init(|| {
                let path = std::env::temp_dir().join("dimworld-browser-cdp.mjs");
                let source = include_str!("../../../tools/browser-cdp.mjs");
                std::fs::write(&path, source).map_err(|error| error.to_string())?;
                Ok(path)
            })
            .clone()
            .map_err(ServiceError::Protocol)
    }
}

#[async_trait]
impl BrowserPort for CdpBrowser {
    async fn run(&self, request: BrowserRequest) -> Result<BrowserResult, ServiceError> {
        let script = Self::script_path()?;
        let payload = serde_json::json!({
            "action": request.action,
            "url": request.url,
            "selector": request.selector,
            "text": request.text,
            "submit": request.submit,
            "path": request.path,
            "expression": request.expression,
            "timeout_ms": request.timeout_ms,
            "port": self.port,
            "profile": self.profile,
        });
        let mut command = tokio::process::Command::new(&self.node);
        command.arg(script).arg(payload.to_string());
        let timeout =
            std::time::Duration::from_millis(request.timeout_ms.unwrap_or(30_000).max(5_000));
        let output = tokio::time::timeout(timeout, command.output())
            .await
            .map_err(|_| ServiceError::Protocol("浏览器操作超时".into()))??;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let line = stdout
            .lines()
            .rev()
            .find(|line| line.trim_start().starts_with('{'))
            .ok_or_else(|| {
                ServiceError::Protocol(format!(
                    "浏览器脚本没有返回 JSON：{}",
                    truncate(stderr.trim(), 400)
                ))
            })?;
        let value: serde_json::Value = serde_json::from_str(line)
            .map_err(|error| ServiceError::Protocol(format!("浏览器返回 JSON 无效：{error}")))?;
        if value.get("ok").and_then(serde_json::Value::as_bool) != Some(true) {
            return Err(ServiceError::Protocol(
                value
                    .get("error")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("浏览器操作失败")
                    .to_string(),
            ));
        }
        Ok(BrowserResult { value })
    }
}

pub struct OpenAiImage {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
    model: String,
}

impl OpenAiImage {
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
impl ImagePort for OpenAiImage {
    async fn generate(&self, request: ImageRequest) -> Result<ImageResult, ServiceError> {
        let body = json!({
            "model": request.model.as_deref().unwrap_or(&self.model),
            "prompt": request.prompt,
            "size": request.size.as_deref().unwrap_or("1024x1024"),
            "n": 1,
            "response_format": request.response_format.as_deref().unwrap_or("b64_json"),
        });
        let response = self
            .client
            .post(format!("{}/images/generations", self.base_url))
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
        parse_image_response(value)
    }

    async fn edit(&self, request: ImageEditRequest) -> Result<ImageResult, ServiceError> {
        let extension = request
            .extension
            .trim_start_matches('.')
            .to_ascii_lowercase();
        let mime = match extension.as_str() {
            "jpg" | "jpeg" => "image/jpeg",
            "webp" => "image/webp",
            "png" => "image/png",
            _ => {
                return Err(ServiceError::Protocol(
                    "图片编辑只支持 png/jpg/jpeg/webp 源图".into(),
                ));
            }
        };
        let filename = format!("source.{extension}");
        let part = reqwest::multipart::Part::bytes(request.image)
            .file_name(filename)
            .mime_str(mime)
            .map_err(|e| ServiceError::Protocol(format!("构造图片 multipart 失败: {e}")))?;
        let form = reqwest::multipart::Form::new()
            .part("image", part)
            .text("prompt", request.prompt)
            .text("model", request.model.unwrap_or_else(|| self.model.clone()))
            .text("size", request.size.unwrap_or_else(|| "1024x1024".into()))
            .text("n", "1");
        let response = self
            .client
            .post(format!("{}/images/edits", self.base_url))
            .bearer_auth(&self.api_key)
            .multipart(form)
            .send()
            .await?;
        if !response.status().is_success() {
            let status = response.status().as_u16();
            let text = response.text().await.unwrap_or_default();
            return Err(ServiceError::Upstream(status, truncate(&text, 400)));
        }
        let value: Value = response.json().await?;
        parse_image_response(value)
    }
}

fn parse_image_response(value: Value) -> Result<ImageResult, ServiceError> {
    if let Some(err) = value
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
    {
        return Err(ServiceError::Upstream(200, err.to_string()));
    }
    let first = value
        .get("data")
        .and_then(|d| d.get(0))
        .ok_or_else(|| ServiceError::Protocol("图像响应缺少 data[0]".into()))?;
    let b64 = first.get("b64_json").and_then(Value::as_str);
    let url = first.get("url").and_then(Value::as_str).map(str::to_string);
    let revised_prompt = first
        .get("revised_prompt")
        .and_then(Value::as_str)
        .map(str::to_string);
    if let Some(data) = b64 {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|e| ServiceError::Protocol(format!("b64 解码失败: {e}")))?;
        return Ok(ImageResult {
            bytes: Some(bytes),
            url,
            revised_prompt,
        });
    }
    if url.is_some() {
        return Ok(ImageResult {
            bytes: None,
            url,
            revised_prompt,
        });
    }
    Err(ServiceError::Protocol(
        "图像响应既没有 b64_json 也没有 url".into(),
    ))
}

// ---------------------------------------------------------------------------
// 向量嵌入
// ---------------------------------------------------------------------------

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

fn hash_embed(text: &str, dimensions: usize) -> Vec<f32> {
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

// ---------------------------------------------------------------------------
// 向量索引
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct VectorEntry {
    pub id: String,
    pub text: String,
    pub vector: Vec<f32>,
    pub metadata: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct VectorIndex {
    pub model: String,
    pub entries: Vec<VectorEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorHit {
    pub id: String,
    pub text: String,
    pub score: f32,
    pub metadata: Value,
}

/// 单槽索引缓存。
///
/// 生成每轮都要读一次索引来做向量召回，索引是几百 KB 到几 MB 的 JSON，
/// 反序列化是纯浪费。命中判据是「同一个 (角色, 会话) + 文件 mtime 和长度没变」，
/// 因此外部重建索引也能立刻失效。缓存只留最近一个会话，换会话自然淘汰。
#[derive(Debug)]
struct CachedIndex {
    character: String,
    chat: String,
    stamp: (u128, u64),
    index: Arc<VectorIndex>,
}

/// 索引文件的格式标记。首行是 header，之后每行一条 entry。
///
/// 老格式（整份一个 JSON 对象）继续能读，`parse_index` 按首行是否带标记分流；
/// 第一次写入时自然升级成新格式。
const FORMAT_TAG: &str = "dimworld-vectors-v1";

#[derive(serde::Deserialize)]
struct IndexHeader {
    model: String,
}

/// 解析索引文件：新格式按行读，老格式整份反序列化。
///
/// 逐行解析时遇到坏行就跳过而不是整体失败——追加写被进程杀掉会留下半行，
/// 丢一条索引比整份索引读不出来好。
fn parse_index(text: &str) -> Result<VectorIndex, ServiceError> {
    let mut lines = text.lines();
    let Some(first) = lines.next() else {
        return Ok(VectorIndex::default());
    };
    if !first.contains(FORMAT_TAG) {
        let index = serde_json::from_str::<VectorIndex>(text)?;
        return Ok(dedup(index));
    }
    let header: IndexHeader = serde_json::from_str(first)?;
    let mut entries = Vec::new();
    for line in lines {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(entry) = serde_json::from_str::<VectorEntry>(line) {
            entries.push(entry);
        }
    }
    Ok(dedup(VectorIndex {
        model: header.model,
        entries,
    }))
}

/// 按 id 去重，后者胜出。
///
/// 两个生成请求同时做完、各自触发一次自动索引时，两次 append 都会成功，
/// 同一条消息就会在文件里出现两遍——召回时返回两条一模一样的，白吃两份预算。
/// 与其在写路径上加锁（锁不到跨进程），不如在唯一的读出口兜一次。
/// 正常情况下没有重复，先用借用版 HashSet 扫一遍，命中才做真正的去重。
fn dedup(mut index: VectorIndex) -> VectorIndex {
    if index.entries.len() < 2 {
        return index;
    }
    let mut seen = std::collections::HashSet::with_capacity(index.entries.len());
    if index
        .entries
        .iter()
        .all(|entry| seen.insert(entry.id.as_str()))
    {
        return index;
    }
    // 重复时原位覆盖：顺序按第一次出现，内容用最后一次。
    let mut slot: std::collections::HashMap<String, usize> =
        std::collections::HashMap::with_capacity(index.entries.len());
    let mut kept: Vec<VectorEntry> = Vec::with_capacity(index.entries.len());
    for entry in index.entries.drain(..) {
        if let Some(&at) = slot.get(&entry.id) {
            kept[at] = entry;
        } else {
            slot.insert(entry.id.clone(), kept.len());
            kept.push(entry);
        }
    }
    index.entries = kept;
    index
}

/// 一次 open 同时判断两件事：首行是不是新格式（能不能追加）、末尾是不是换行（有没有写断）。
///
/// 拆成两次 open 的话每次都要重新打开同一个文件，在 Windows 上要多付一次
/// 杀毒/索引器的首次访问成本，实测每轮多 100 μs 以上。
fn inspect_tail(path: &Path) -> (bool, bool) {
    let Ok(mut file) = fs::OpenOptions::new().read(true).open(path) else {
        return (false, true);
    };
    let Ok(len) = file.metadata().map(|meta| meta.len()) else {
        return (false, true);
    };
    // 首行读 256 字节就够覆盖 header 和格式标记。
    let mut head = Vec::with_capacity(256);
    if (&file).take(256).read_to_end(&mut head).is_err() {
        return (false, true);
    }
    let head = String::from_utf8_lossy(&head);
    let format_ok = head.split('\n').next().unwrap_or("").contains(FORMAT_TAG);
    if len == 0 {
        return (format_ok, true);
    }
    let tail_ok = file
        .seek(SeekFrom::End(-1))
        .and_then(|_| {
            let mut last = [0u8; 1];
            file.read_exact(&mut last)?;
            Ok(last[0] == b'\n')
        })
        .unwrap_or(true);
    (format_ok, tail_ok)
}

#[derive(Debug, Clone)]
pub struct VectorStore {
    root: PathBuf,
    cache: Arc<Mutex<Option<CachedIndex>>>,
}

impl VectorStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            cache: Arc::new(Mutex::new(None)),
        }
    }

    pub fn index_path(&self, character_id: &str, chat_id: &str) -> PathBuf {
        self.root
            .join(safe_id(character_id))
            .join(format!("{}.json", safe_id(chat_id)))
    }

    /// 文件指纹：mtime（纳秒）+ 长度。rename 落盘会同时改动两者。
    fn stamp(path: &Path) -> Option<(u128, u64)> {
        let meta = fs::metadata(path).ok()?;
        let mtime = meta
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos();
        Some((mtime, meta.len()))
    }

    fn cached(
        &self,
        character_id: &str,
        chat_id: &str,
        stamp: (u128, u64),
    ) -> Option<Arc<VectorIndex>> {
        let guard = self.cache.lock().ok()?;
        let hit = guard.as_ref()?;
        if hit.character == character_id && hit.chat == chat_id && hit.stamp == stamp {
            Some(Arc::clone(&hit.index))
        } else {
            None
        }
    }

    /// 把已读出的索引重新放回缓存（内容没有变化时用，免掉一次落盘）。
    pub fn remember(&self, character_id: &str, chat_id: &str, index: Arc<VectorIndex>) {
        let Some(stamp) = Self::stamp(&self.index_path(character_id, chat_id)) else {
            return;
        };
        if let Ok(mut guard) = self.cache.lock() {
            *guard = Some(CachedIndex {
                character: character_id.to_string(),
                chat: chat_id.to_string(),
                stamp,
                index,
            });
        }
    }

    /// 只读访问：命中缓存时只有一次 stat，不反序列化、不拷贝 entries。
    pub fn shared(
        &self,
        character_id: &str,
        chat_id: &str,
    ) -> Result<Arc<VectorIndex>, ServiceError> {
        let path = self.index_path(character_id, chat_id);
        let Some(stamp) = Self::stamp(&path) else {
            return Ok(Arc::new(VectorIndex::default()));
        };
        if let Some(hit) = self.cached(character_id, chat_id, stamp) {
            return Ok(hit);
        }
        let text = fs::read_to_string(&path)?;
        let index = Arc::new(parse_index(&text)?);
        if let Ok(mut guard) = self.cache.lock() {
            *guard = Some(CachedIndex {
                character: character_id.to_string(),
                chat: chat_id.to_string(),
                stamp,
                index: Arc::clone(&index),
            });
        }
        Ok(index)
    }

    /// 需要改索引（增量追加）时用：把缓存里的那份移出来，调用方成为唯一持有者，
    /// 后续 `Arc::make_mut` 不会触发整份拷贝。
    pub fn take(
        &self,
        character_id: &str,
        chat_id: &str,
    ) -> Result<Arc<VectorIndex>, ServiceError> {
        let path = self.index_path(character_id, chat_id);
        let Some(stamp) = Self::stamp(&path) else {
            return Ok(Arc::new(VectorIndex::default()));
        };
        if let Ok(mut guard) = self.cache.lock() {
            let hit = guard.as_ref().is_some_and(|hit| {
                hit.character == character_id && hit.chat == chat_id && hit.stamp == stamp
            });
            if hit && let Some(entry) = guard.take() {
                return Ok(entry.index);
            }
        }
        let text = fs::read_to_string(&path)?;
        Ok(Arc::new(parse_index(&text)?))
    }

    pub fn load(&self, character_id: &str, chat_id: &str) -> Result<VectorIndex, ServiceError> {
        let path = self.index_path(character_id, chat_id);
        // 直接读、NotFound 当空索引：并发重建索引时不会因为 rename 窗口报错。
        match fs::read_to_string(&path) {
            Ok(text) => parse_index(&text),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(VectorIndex::default()),
            Err(err) => Err(err.into()),
        }
    }

    /// 全量重写。格式是「header 行 + 每条 entry 一行」，之后可以继续 append。
    pub fn save(
        &self,
        character_id: &str,
        chat_id: &str,
        index: &VectorIndex,
    ) -> Result<(), ServiceError> {
        let path = self.index_path(character_id, chat_id);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        // 直接写进字节缓冲，不走「先 to_string 再拷一遍」：
        // 每条能省一次 String 分配和一次内存拷贝，5000 条时占整份写的一成多。
        let mut body: Vec<u8> = Vec::with_capacity(64 + index.entries.len() * 512);
        body.extend_from_slice(b"{\"format\":\"");
        body.extend_from_slice(FORMAT_TAG.as_bytes());
        body.extend_from_slice(b"\",\"model\":");
        serde_json::to_writer(&mut body, &index.model)?;
        body.extend_from_slice(b"}\n");
        for entry in &index.entries {
            serde_json::to_writer(&mut body, entry)?;
            body.push(b'\n');
        }
        // 唯一临时名，避免并发写同一个索引时互相删掉对方的临时文件。
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = path.with_extension(format!("{}.{seq}.tmp", std::process::id()));
        fs::write(&tmp, &body)?;
        if let Err(err) = fs::rename(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            return Err(err.into());
        }
        // 内容已变：旧缓存立刻失效，下次读取按新指纹重建。
        if let Ok(mut guard) = self.cache.lock() {
            *guard = None;
        }
        Ok(())
    }

    /// 只追加 `added`，不重写已有内容。
    ///
    /// 文件不存在、还是老格式、或末尾被写断时退回全量重写，保证格式始终一致。
    /// 传 `&Arc` 而不是所有权，是为了不在这里 drop 掉一份可能还是唯一的索引；
    /// 传切片而不是下标，是为了调用方不必说明「新增的到底是哪几条」。
    pub fn append_shared(
        &self,
        character_id: &str,
        chat_id: &str,
        index: &Arc<VectorIndex>,
        added: &[VectorEntry],
    ) -> Result<(), ServiceError> {
        let path = self.index_path(character_id, chat_id);
        let (format_ok, tail_ok) = inspect_tail(&path);
        if !format_ok {
            return self.save_shared(character_id, chat_id, Arc::clone(index));
        }
        let mut body: Vec<u8> = Vec::with_capacity(added.len() * 512 + 1);
        if !tail_ok {
            // 上次写到一半被杀，补一个换行把那半行隔离掉，读的时候会跳过它。
            body.push(b'\n');
        }
        for entry in added {
            serde_json::to_writer(&mut body, entry)?;
            body.push(b'\n');
        }
        let mut file = fs::OpenOptions::new().append(true).open(&path)?;
        file.write_all(&body)?;
        drop(file);
        self.remember(character_id, chat_id, Arc::clone(index));
        Ok(())
    }

    /// 已持有 `Arc` 的写入：落盘时顺手把同一份索引留在缓存里，写完不必再读一次。
    pub fn save_shared(
        &self,
        character_id: &str,
        chat_id: &str,
        index: Arc<VectorIndex>,
    ) -> Result<(), ServiceError> {
        self.save(character_id, chat_id, &index)?;
        self.remember(character_id, chat_id, index);
        Ok(())
    }

    pub fn clear(&self, character_id: &str, chat_id: &str) -> Result<(), ServiceError> {
        let path = self.index_path(character_id, chat_id);
        if path.exists() {
            fs::remove_file(path)?;
        }
        if let Ok(mut guard) = self.cache.lock() {
            *guard = None;
        }
        Ok(())
    }

    /// 以 `id` 为键覆盖同一条记忆，避免重复索引同一句。
    pub fn upsert(
        &self,
        character_id: &str,
        chat_id: &str,
        model: &str,
        entries: Vec<VectorEntry>,
    ) -> Result<VectorIndex, ServiceError> {
        let mut shared = self.take(character_id, chat_id)?;
        let index = Arc::make_mut(&mut shared);
        index.model = model.to_string();
        for entry in entries {
            if let Some(existing) = index.entries.iter_mut().find(|e| e.id == entry.id) {
                *existing = entry;
            } else {
                index.entries.push(entry);
            }
        }
        let snapshot = index.clone();
        self.save_shared(character_id, chat_id, shared)?;
        Ok(snapshot)
    }

    pub fn search(
        &self,
        character_id: &str,
        chat_id: &str,
        query: &[f32],
        top_k: usize,
    ) -> Result<Vec<VectorHit>, ServiceError> {
        let index = self.shared(character_id, chat_id)?;
        Ok(search_index(&index, query, top_k))
    }

    pub fn status(
        &self,
        character_id: &str,
        chat_id: &str,
    ) -> Result<(usize, String), ServiceError> {
        let index = self.shared(character_id, chat_id)?;
        Ok((index.entries.len(), index.model.clone()))
    }
}

pub fn search_index(index: &VectorIndex, query: &[f32], top_k: usize) -> Vec<VectorHit> {
    let mut hits: Vec<VectorHit> = index
        .entries
        .iter()
        .filter_map(|entry| {
            if entry.vector.len() != query.len() {
                return None;
            }
            let score = cosine(&entry.vector, query);
            if score <= 0.0 {
                return None;
            }
            Some(VectorHit {
                id: entry.id.clone(),
                text: entry.text.clone(),
                score,
                metadata: entry.metadata.clone(),
            })
        })
        .collect();
    hits.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hits.truncate(top_k.max(1));
    hits
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let mut dot = 0.0;
    let mut na = 0.0;
    let mut nb = 0.0;
    for (x, y) in a.iter().zip(b.iter()) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na <= 0.0 || nb <= 0.0 {
        return 0.0;
    }
    dot / (na.sqrt() * nb.sqrt())
}

/// 把长消息切成可索引的小段；保留段落边界，超长段再按字符切。
pub fn chunk_text(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(32);
    let mut chunks = Vec::new();
    for paragraph in text.split('\n') {
        let paragraph = paragraph.trim();
        if paragraph.is_empty() {
            continue;
        }
        if paragraph.chars().count() <= max_chars {
            chunks.push(paragraph.to_string());
            continue;
        }
        let mut current = String::new();
        for ch in paragraph.chars() {
            current.push(ch);
            if current.chars().count() >= max_chars {
                chunks.push(current.trim().to_string());
                current.clear();
            }
        }
        if !current.trim().is_empty() {
            chunks.push(current.trim().to_string());
        }
    }
    chunks
}

fn safe_id(input: &str) -> String {
    let trimmed = input.trim();
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if ch.is_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else if ch == ' ' {
            out.push('_');
        }
    }
    out.truncate(64);
    out.trim_matches('_').to_string()
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect::<String>() + "…"
}

// ---------------------------------------------------------------------------
// 本地 Intel AI PC 技能
// ---------------------------------------------------------------------------

/// 把 workspace 里的 `local-tts` / `local-txt2img` 技能桥接成服务端口。
///
/// 这里只调用技能自己的 `scripts/run.ps1`，不绕过它的 AIPC 检查，也不把
/// 模型输出伪装成在线服务结果。`aipc_supported()` 由启动方决定是否注册
/// 媒体工具；硬件不支持时应当明确报错，而不是挂一个必然 503 的工具。
pub struct LocalSkillMedia {
    skills_root: PathBuf,
    powershell: String,
    image_lock: tokio::sync::Mutex<()>,
}

impl LocalSkillMedia {
    pub fn new(skills_root: impl Into<PathBuf>) -> Result<Self, ServiceError> {
        let skills_root = skills_root.into();
        if !skills_root.is_dir() {
            return Err(ServiceError::Protocol(format!(
                "本地技能根目录不存在: {}",
                skills_root.display()
            )));
        }
        Ok(Self {
            skills_root,
            powershell: std::env::var("DIMWORLD_POWERSHELL").unwrap_or_else(|_| "pwsh".into()),
            image_lock: tokio::sync::Mutex::new(()),
        })
    }

    /// 读取技能自带的 `bin/platform.ps1 --is-aipc` 结果。
    ///
    /// 这是技能自己的硬件门槛；不要在调用方用 CPU 型号或环境变量绕过它。
    pub async fn aipc_supported(&self) -> Result<bool, ServiceError> {
        // TTS 和文生图是两套技能；只有两个官方门槛都通过才注册媒体工具。
        for skill in ["local-tts", "local-txt2img"] {
            if !self.skill_aipc_supported(skill).await? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// 单项技能的 AIPC 门槛。ASR / OCR / 图生图各自判断，避免一个技能
    /// 不可用就把整套本地能力全部关掉。
    pub async fn skill_aipc_supported(&self, skill: &str) -> Result<bool, ServiceError> {
        let platform = self
            .skills_root
            .join(skill)
            .join("bin")
            .join("platform.ps1");
        if !platform.is_file() {
            return Ok(false);
        }
        let output = tokio::process::Command::new(&self.powershell)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&platform)
            .arg("--is-aipc")
            .output()
            .await?;
        Ok(output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == "1")
    }

    async fn run_tts_script(&self, request: &TtsRequest) -> Result<PathBuf, ServiceError> {
        let output_path = temp_path("tts", "wav");
        let script = self
            .skills_root
            .join("local-tts")
            .join("scripts")
            .join("run.ps1");
        let mut command = tokio::process::Command::new(&self.powershell);
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&script)
            .arg("-UserPrompt")
            .arg(&request.text)
            .arg("--output")
            .arg(&output_path)
            .env("NO_COLOR", "1")
            .env("PYTHONIOENCODING", "utf-8");
        if let Some(voice) = request.voice.as_deref()
            && matches!(voice, "default" | "dongbei" | "sichuan")
        {
            command.arg("--voice").arg(voice);
        }
        let output = command.output().await?;
        if !output.status.success() {
            let _ = tokio::fs::remove_file(&output_path).await;
            return Err(ServiceError::Protocol(format!(
                "本地 TTS 失败（exit {}）: {}",
                output.status.code().unwrap_or(-1),
                command_tail(&output.stdout, &output.stderr)
            )));
        }
        if !output_path.is_file() {
            return Err(ServiceError::Protocol(
                "本地 TTS 返回成功但没有生成 WAV 文件".into(),
            ));
        }
        Ok(output_path)
    }

    async fn run_image_prompt_script(
        &self,
        skill: &str,
        prompt: &str,
        size: Option<&str>,
        source: Option<&Path>,
    ) -> Result<PathBuf, ServiceError> {
        let _guard = self.image_lock.lock().await;
        let started = std::time::SystemTime::now()
            .checked_sub(std::time::Duration::from_secs(2))
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        let script = self.skills_root.join(skill).join("scripts").join("run.ps1");
        if !script.is_file() {
            return Err(ServiceError::Protocol(format!(
                "本地技能缺少脚本: {}",
                script.display()
            )));
        }
        let mut command = tokio::process::Command::new(&self.powershell);
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&script);
        if let Some(source) = source {
            command.arg("-ImagePath").arg(source);
        }
        command
            .arg("-UserPrompt")
            .arg(prompt)
            .env("NO_COLOR", "1")
            .env("PYTHONIOENCODING", "utf-8");
        if source.is_none() {
            command.arg("-ImageSize").arg(size.unwrap_or("512x512"));
        }
        let output = command.output().await?;
        if !output.status.success() {
            return Err(ServiceError::Protocol(format!(
                "本地{skill}失败（exit {}）: {}",
                output.status.code().unwrap_or(-1),
                command_tail(&output.stdout, &output.stderr)
            )));
        }
        if let Some(path) = parse_generated_image_path(&output.stdout) {
            return Ok(path);
        }
        // 技能把 PNG 写到 `%USERPROFILE%\Pictures`；串行化后取本次新文件，
        // 避免依赖带 ANSI 颜色的中文 stdout。
        newest_png_after(started).ok_or_else(|| {
            ServiceError::Protocol(format!(
                "本地{skill}返回成功但找不到新 PNG: {}",
                command_tail(&output.stdout, &output.stderr)
            ))
        })
    }

    async fn run_image_script(&self, request: &ImageRequest) -> Result<PathBuf, ServiceError> {
        self.run_image_prompt_script(
            "local-txt2img",
            &request.prompt,
            request.size.as_deref(),
            None,
        )
        .await
    }

    async fn run_edit_script(&self, request: &ImageEditRequest) -> Result<PathBuf, ServiceError> {
        let extension = request
            .extension
            .trim_start_matches('.')
            .to_ascii_lowercase();
        if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp") {
            return Err(ServiceError::Protocol(
                "本地图片编辑只支持 png/jpg/jpeg/webp 源图".into(),
            ));
        }
        let source = temp_path("image-edit", &extension);
        tokio::fs::write(&source, &request.image).await?;
        let result = self
            .run_image_prompt_script(
                "local-img2img",
                &request.prompt,
                request.size.as_deref(),
                Some(&source),
            )
            .await;
        let _ = tokio::fs::remove_file(&source).await;
        result
    }

    async fn run_text_skill(
        &self,
        skill: &str,
        path: &Path,
        extra_args: &[String],
    ) -> Result<String, ServiceError> {
        let script = self.skills_root.join(skill).join("scripts").join("run.ps1");
        if !script.is_file() {
            return Err(ServiceError::Protocol(format!(
                "本地技能缺少脚本: {}",
                script.display()
            )));
        }
        let mut command = tokio::process::Command::new(&self.powershell);
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&script)
            .arg(path)
            .env("NO_COLOR", "1")
            .env("PYTHONIOENCODING", "utf-8");
        for arg in extra_args {
            command.arg(arg);
        }
        let output = command.output().await?;
        if !output.status.success() {
            return Err(ServiceError::Protocol(format!(
                "本地{skill}失败（exit {}）: {}",
                output.status.code().unwrap_or(-1),
                command_tail(&output.stdout, &output.stderr)
            )));
        }
        let text = clean_skill_text(&output.stdout);
        if text.trim().is_empty() {
            return Err(ServiceError::Protocol(format!(
                "本地{skill}返回成功但没有文本结果"
            )));
        }
        Ok(text)
    }

    async fn run_transcribe_script(
        &self,
        request: &TranscriptionRequest,
    ) -> Result<TranscriptionResult, ServiceError> {
        let mut args = Vec::new();
        if let Some(language) = request.language.as_deref()
            && !language.trim().is_empty()
        {
            args.push(language.trim().to_string());
        }
        let text = self
            .run_text_skill("local-asr", &request.path, &args)
            .await?;
        Ok(TranscriptionResult { text })
    }

    async fn run_ocr_script(&self, request: &OcrRequest) -> Result<OcrResult, ServiceError> {
        let text = self
            .run_text_skill("local-ocr-npu", &request.path, &[])
            .await?;
        Ok(OcrResult {
            text: parse_ocr_text(&text),
        })
    }
}

#[async_trait]
impl TtsPort for LocalSkillMedia {
    async fn synthesize(&self, request: TtsRequest) -> Result<AudioResult, ServiceError> {
        let path = self.run_tts_script(&request).await?;
        let bytes = tokio::fs::read(&path).await?;
        let _ = tokio::fs::remove_file(&path).await;
        Ok(AudioResult {
            bytes,
            // 技能固定输出 WAV；忽略调用方请求的 mp3 等格式，避免扩展名撒谎。
            mime: "audio/wav".into(),
        })
    }
}

#[async_trait]
impl ImagePort for LocalSkillMedia {
    async fn generate(&self, request: ImageRequest) -> Result<ImageResult, ServiceError> {
        let path = self.run_image_script(&request).await?;
        let bytes = tokio::fs::read(&path).await?;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(ServiceError::Protocol("本地文生图返回的不是 PNG".into()));
        }
        Ok(ImageResult {
            bytes: Some(bytes),
            url: None,
            revised_prompt: Some(request.prompt),
        })
    }

    async fn edit(&self, request: ImageEditRequest) -> Result<ImageResult, ServiceError> {
        let path = self.run_edit_script(&request).await?;
        let bytes = tokio::fs::read(&path).await?;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(ServiceError::Protocol("本地图生图返回的不是 PNG".into()));
        }
        Ok(ImageResult {
            bytes: Some(bytes),
            url: None,
            revised_prompt: Some(request.prompt),
        })
    }
}

#[async_trait]
impl TranscriptionPort for LocalSkillMedia {
    async fn transcribe(
        &self,
        request: TranscriptionRequest,
    ) -> Result<TranscriptionResult, ServiceError> {
        self.run_transcribe_script(&request).await
    }
}

#[async_trait]
impl OcrPort for LocalSkillMedia {
    async fn extract(&self, request: OcrRequest) -> Result<OcrResult, ServiceError> {
        self.run_ocr_script(&request).await
    }
}

// ---------------------------------------------------------------------------
// Windows 自带 SAPI 离线语音
// ---------------------------------------------------------------------------

/// Windows 10/11 自带的离线 TTS / ASR。它不依赖 Intel AIPC 技能，
/// 因此在没有 Intel GPU/NPU 的机器上也能给语音入口提供真实能力。
///
/// `SpeechTool.exe` 很小，直接嵌进主程序；首次使用时释放到临时目录。
/// 只支持 WAV 输入：浏览器录音会先在前端转成 16 kHz 单声道 WAV。
pub struct WindowsSpeechMedia {
    helper: PathBuf,
}

#[derive(Debug, Clone, Copy)]
pub struct WindowsSpeechCapabilities {
    pub tts: bool,
    pub asr: bool,
}

const WINDOWS_SPEECH_HELPER: &[u8] =
    include_bytes!("../../../tools/windows-speech/bin/SpeechTool.exe");

impl WindowsSpeechMedia {
    /// 释放到系统临时目录。部分 Windows 安全策略会禁止从 `%TEMP%`
    /// 启动 .NET Framework 程序，生产装配应优先用 [`Self::new_at`] 指定
    /// 数据目录或程序目录。
    pub fn new() -> Result<Self, ServiceError> {
        Self::new_at(std::env::temp_dir().join("dimworld-windows-speech"))
    }

    pub fn new_at(dir: impl Into<PathBuf>) -> Result<Self, ServiceError> {
        if !cfg!(windows) {
            return Err(ServiceError::Protocol(
                "Windows 离线语音只能在 Windows 上使用".into(),
            ));
        }
        let mut dir = dir.into();
        // .NET Framework 在部分 Windows 策略下拒绝从 %TEMP% 启动托管程序
        // （CLR 0x80131700）。隔离测试实例的数据目录通常就在 %TEMP% 下，
        // 因此把 helper 缓存迁到 LocalAppData，避免语音能力在测试环境静默消失。
        let temp = std::env::temp_dir();
        let dir_text = dir.to_string_lossy().to_ascii_lowercase();
        let temp_text = temp.to_string_lossy().to_ascii_lowercase();
        if dir_text.starts_with(&temp_text) {
            if let Some(base) = std::env::var_os("LOCALAPPDATA") {
                dir = PathBuf::from(base).join("Dimworld").join("windows-speech");
            } else if let Some(base) = std::env::var_os("ProgramData") {
                dir = PathBuf::from(base).join("Dimworld").join("windows-speech");
            }
        }
        fs::create_dir_all(&dir)?;
        let helper = dir.join("SpeechTool-20261206.exe");
        let needs_write = !helper.is_file()
            || fs::metadata(&helper)
                .map(|meta| meta.len() as usize != WINDOWS_SPEECH_HELPER.len())
                .unwrap_or(true);
        if needs_write {
            if helper.is_file() {
                let _ = fs::remove_file(&helper);
            }
            let temp = dir.join(format!("SpeechTool-20261206-{}.tmp", std::process::id()));
            fs::write(&temp, WINDOWS_SPEECH_HELPER)?;
            match fs::rename(&temp, &helper) {
                Ok(()) => {}
                Err(_error) if helper.is_file() => {
                    let _ = fs::remove_file(&temp);
                }
                Err(error) => {
                    let _ = fs::remove_file(&temp);
                    return Err(ServiceError::Io(error));
                }
            }
        }
        Ok(Self { helper })
    }

    fn command(&self) -> tokio::process::Command {
        let mut command = tokio::process::Command::new(&self.helper);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        command
    }

    pub async fn probe(&self) -> Result<WindowsSpeechCapabilities, ServiceError> {
        let output = self.command().arg("probe").output().await?;
        if !output.status.success() {
            return Err(ServiceError::Protocol(format!(
                "Windows 语音探测失败（exit {}）: {}",
                output.status.code().unwrap_or(-1),
                command_tail(&output.stdout, &output.stderr)
            )));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let read = |key: &str| {
            text.lines()
                .find_map(|line| line.strip_prefix(key).map(str::trim))
                .is_some_and(|value| value == "1")
        };
        Ok(WindowsSpeechCapabilities {
            tts: read("TTS="),
            asr: read("ASR="),
        })
    }

    fn language(language: Option<&str>) -> &'static str {
        match language
            .unwrap_or("Auto")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "english" | "en" | "en-us" | "en_us" => "en-US",
            _ => "zh-CN",
        }
    }

    async fn run(&self, args: &[&std::ffi::OsStr]) -> Result<std::process::Output, ServiceError> {
        let output = self.command().args(args).output().await?;
        if !output.status.success() {
            return Err(ServiceError::Protocol(format!(
                "Windows 离线语音失败（exit {}）: {}",
                output.status.code().unwrap_or(-1),
                command_tail(&output.stdout, &output.stderr)
            )));
        }
        Ok(output)
    }
}

#[async_trait]
impl TtsPort for WindowsSpeechMedia {
    async fn synthesize(&self, request: TtsRequest) -> Result<AudioResult, ServiceError> {
        if request.text.trim().is_empty() {
            return Err(ServiceError::Protocol("TTS 文本不能为空".into()));
        }
        let text_path = temp_path("windows-tts-text", "txt");
        let wav_path = temp_path("windows-tts", "wav");
        tokio::fs::write(&text_path, request.text.as_bytes()).await?;
        let voice = request.voice.clone().unwrap_or_default();
        let speed = format!("{:.3}", request.speed.clamp(0.25, 4.0));
        let args = [
            std::ffi::OsStr::new("tts"),
            text_path.as_os_str(),
            wav_path.as_os_str(),
            std::ffi::OsStr::new(&voice),
            std::ffi::OsStr::new(&speed),
        ];
        let result = self.run(&args).await;
        let _ = tokio::fs::remove_file(&text_path).await;
        result?;
        let bytes = tokio::fs::read(&wav_path).await?;
        let _ = tokio::fs::remove_file(&wav_path).await;
        if bytes.is_empty() {
            return Err(ServiceError::Protocol(
                "Windows 离线 TTS 返回成功但没有生成 WAV".into(),
            ));
        }
        Ok(AudioResult {
            bytes,
            mime: "audio/wav".into(),
        })
    }
}

#[async_trait]
impl TranscriptionPort for WindowsSpeechMedia {
    async fn transcribe(
        &self,
        request: TranscriptionRequest,
    ) -> Result<TranscriptionResult, ServiceError> {
        let extension = request
            .path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if extension != "wav" {
            return Err(ServiceError::Protocol(
                "Windows 离线识别只支持 WAV；浏览器端会先转成 16 kHz WAV".into(),
            ));
        }
        let text_path = temp_path("windows-asr", "txt");
        let language = Self::language(request.language.as_deref());
        let args = [
            std::ffi::OsStr::new("asr"),
            request.path.as_os_str(),
            text_path.as_os_str(),
            std::ffi::OsStr::new(language),
        ];
        let result = self.run(&args).await;
        let text = match result {
            Ok(_) => tokio::fs::read_to_string(&text_path)
                .await
                .unwrap_or_default(),
            Err(error) => {
                let _ = tokio::fs::remove_file(&text_path).await;
                return Err(error);
            }
        };
        let _ = tokio::fs::remove_file(&text_path).await;
        Ok(TranscriptionResult { text })
    }
}

#[async_trait]
impl StreamingAsrPort for WindowsSpeechMedia {
    async fn start_stream(&self, language: &str) -> Result<StreamingAsrSession, ServiceError> {
        let language = Self::language(Some(language));
        let mut child = self
            .command()
            .arg("stream")
            .arg(language)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| ServiceError::Protocol("Windows 流式识别缺少 stdin".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| ServiceError::Protocol("Windows 流式识别缺少 stdout".into()))?;
        let (tx, rx) = mpsc::channel(64);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            let mut done_sent = false;
            while let Ok(Some(line)) = lines.next_line().await {
                let (kind, text) = line.split_once('\t').unwrap_or((line.as_str(), ""));
                let event = match kind {
                    "PARTIAL" => StreamingAsrEvent::Partial(text.trim().to_string()),
                    "FINAL" => StreamingAsrEvent::Final(text.trim().to_string()),
                    "DONE" => {
                        done_sent = true;
                        let error = text.trim();
                        StreamingAsrEvent::Done((!error.is_empty()).then(|| error.to_string()))
                    }
                    _ => continue,
                };
                if tx.send(event).await.is_err() {
                    return;
                }
            }
            if !done_sent {
                let _ = tx.send(StreamingAsrEvent::Done(None)).await;
            }
        });
        Ok(StreamingAsrSession {
            child,
            stdin,
            events: rx,
        })
    }
}

fn newest_png_after(started: std::time::SystemTime) -> Option<PathBuf> {
    let pictures = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Pictures");
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    if let Ok(entries) = std::fs::read_dir(&pictures) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if !name.starts_with("image_") || !name.to_ascii_lowercase().ends_with(".png") {
                continue;
            }
            let Ok(modified) = entry.metadata().and_then(|m| m.modified()) else {
                continue;
            };
            if modified < started {
                continue;
            }
            if newest.as_ref().is_none_or(|(best, _)| modified > *best) {
                newest = Some((modified, path));
            }
        }
    }
    newest.map(|(_, path)| path)
}

/// 技能用 Write-Host 打横幅、Write-Output 打正文；这里只去掉 ANSI 和
/// Python 客户端常见的日志前缀，保留正文换行。
fn clean_skill_text(stdout: &[u8]) -> String {
    let text = strip_ansi(&String::from_utf8_lossy(stdout));
    let mut lines = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_end();
        if trimmed.trim().is_empty() {
            continue;
        }
        let lower = trimmed.trim_start().to_ascii_lowercase();
        if lower.starts_with("info:")
            || lower.starts_with("debug:")
            || lower.starts_with("warning:")
            || lower.starts_with("warn:")
        {
            continue;
        }
        lines.push(trimmed);
    }
    lines.join("\n").trim().to_string()
}

/// OCR 脚本把正文放在两条虚线之间，横幅和结尾统计在虚线外；
/// 没有虚线时退回清理后的全文。
fn parse_ocr_text(output: &str) -> String {
    let lines: Vec<&str> = output.lines().collect();
    let mut blocks = Vec::new();
    let mut current: Option<Vec<&str>> = None;
    for line in lines {
        let marker = line.trim();
        if marker.starts_with("---") && marker.chars().all(|ch| ch == '-') {
            if let Some(block) = current.take() {
                blocks.push(block.join("\n").trim().to_string());
            } else {
                current = Some(Vec::new());
            }
            continue;
        }
        if let Some(block) = current.as_mut() {
            block.push(line);
        }
    }
    if let Some(block) = current {
        blocks.push(block.join("\n").trim().to_string());
    }
    blocks.retain(|block| !block.is_empty());
    if blocks.is_empty() {
        return output.trim().to_string();
    }
    blocks.join("\n\n")
}

fn temp_path(label: &str, extension: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    std::env::temp_dir().join(format!(
        "dimworld-local-{label}-{}-{nanos}.{extension}",
        std::process::id()
    ))
}

fn command_tail(stdout: &[u8], stderr: &[u8]) -> String {
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(stdout),
        String::from_utf8_lossy(stderr)
    );
    let text = strip_ansi(&text);
    let text = text.trim();
    text.chars()
        .rev()
        .take(600)
        .collect::<String>()
        .chars()
        .rev()
        .collect()
}

fn strip_ansi(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if next.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        output.push(ch);
    }
    output
}

fn parse_generated_image_path(stdout: &[u8]) -> Option<PathBuf> {
    let text = strip_ansi(&String::from_utf8_lossy(stdout));
    for line in text.lines() {
        let line = line.trim();
        let value = line
            .strip_prefix("✅ 图片已生成:")
            .or_else(|| line.strip_prefix("图片已生成:"))
            .or_else(|| line.strip_prefix("图片已生成："))
            .or_else(|| line.strip_prefix("✅ 图片已编辑:"))
            .or_else(|| line.strip_prefix("图片已编辑:"))
            .or_else(|| line.strip_prefix("图片已编辑："))?;
        let value = value.trim();
        if !value.is_empty() {
            return Some(PathBuf::from(value));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_ansi_and_parses_local_image_path() {
        let stdout =
            b"\x1b[32m\xe2\x9c\x85 \xe5\x9b\xbe\xe7\x89\x87\xe5\xb7\xb2\xe7\x94\x9f\xe6\x88\x90: C:\\Users\\me\\Pictures\\image_1.png\x1b[0m\n";
        assert_eq!(
            parse_generated_image_path(stdout),
            Some(PathBuf::from("C:\\Users\\me\\Pictures\\image_1.png"))
        );
        assert_eq!(strip_ansi("\x1b[31mred\x1b[0m"), "red");
        let edited = "✅ 图片已编辑: C:\\Users\\me\\Pictures\\image_2.png\n";
        assert_eq!(
            parse_generated_image_path(edited.as_bytes()),
            Some(PathBuf::from("C:\\Users\\me\\Pictures\\image_2.png"))
        );
    }

    #[test]
    fn cleans_skill_logs_and_extracts_ocr_block() {
        let raw = "INFO: loading model\n正文第一行\n正文第二行\nWARN: slow\n";
        assert_eq!(clean_skill_text(raw.as_bytes()), "正文第一行\n正文第二行");
        let ocr = "\n[1/4] Checking environment...\n------------------------------------------------------------------------\n识别出的第一行\n识别出的第二行\n------------------------------------------------------------------------\n[OK] OCR complete | 1 image(s) | 2 line(s)\n";
        assert_eq!(parse_ocr_text(ocr), "识别出的第一行\n识别出的第二行");
        assert_eq!(parse_ocr_text("[no text found]"), "[no text found]");
    }

    #[tokio::test]
    #[ignore = "需要本机 Chrome 与一个正在监听的网页，默认不跑"]
    async fn cdp_browser_opens_and_snapshots_real_chrome() {
        let dir =
            std::env::temp_dir().join(format!("dimworld-cdp-browser-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let browser = CdpBrowser::new(dir.clone());
        let opened = browser
            .run(BrowserRequest {
                action: "open".into(),
                url: Some("http://127.0.0.1:8014".into()),
                selector: None,
                text: None,
                submit: false,
                path: None,
                expression: None,
                timeout_ms: Some(30_000),
            })
            .await
            .expect("打开页面");
        assert!(!opened.value["title"].as_str().unwrap_or("").is_empty());
        let snapshot = browser
            .run(BrowserRequest {
                action: "snapshot".into(),
                url: None,
                selector: None,
                text: None,
                submit: false,
                path: None,
                expression: None,
                timeout_ms: Some(30_000),
            })
            .await
            .expect("读取快照");
        assert!(
            !snapshot.value["elements"]
                .as_array()
                .map(|items| items.is_empty())
                .unwrap_or(true)
        );
        let _ = browser
            .run(BrowserRequest {
                action: "close".into(),
                url: None,
                selector: None,
                text: None,
                submit: false,
                path: None,
                expression: None,
                timeout_ms: Some(10_000),
            })
            .await;
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn accepts_partial_local_skill_sets() {
        let root = std::env::temp_dir().join(format!(
            "dimworld-local-media-partial-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("local-ocr-npu").join("scripts")).unwrap();
        std::fs::write(
            root.join("local-ocr-npu").join("scripts").join("run.ps1"),
            "",
        )
        .unwrap();
        let media = LocalSkillMedia::new(&root).expect("只装 OCR 技能也应允许启动");
        assert!(!media.skills_root.join("local-tts").exists());
        let missing = LocalSkillMedia::new(root.join("missing-root"))
            .err()
            .expect("不存在的根目录必须报错")
            .to_string();
        assert!(missing.contains("不存在"), "{missing}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn hash_embedding_is_normalized_and_deterministic() {
        let a = hash_embed("林间旅店 北境封锁", 128);
        let b = hash_embed("林间旅店 北境封锁", 128);
        assert_eq!(a, b);
        let norm = a.iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-5);
    }

    #[test]
    fn cosine_search_returns_related_chunk() {
        let index = VectorIndex {
            model: "hash".into(),
            entries: vec![
                VectorEntry {
                    id: "a".into(),
                    text: "北境封锁，旅店老板提到山路有雪".into(),
                    vector: hash_embed("北境封锁 山路 雪", 128),
                    metadata: json!({}),
                },
                VectorEntry {
                    id: "b".into(),
                    text: "厨房里烤着面包".into(),
                    vector: hash_embed("厨房 面包", 128),
                    metadata: json!({}),
                },
            ],
        };
        let query = hash_embed("北境 封锁", 128);
        let hits = search_index(&index, &query, 3);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].id, "a");
    }

    #[test]
    fn vector_store_roundtrip() {
        let root = std::env::temp_dir().join(format!("dimworld-vectors-{}", uuid::Uuid::new_v4()));
        let store = VectorStore::new(&root);
        let entry = VectorEntry {
            id: "m1".into(),
            text: "你好".into(),
            vector: vec![1.0, 0.0],
            metadata: json!({"message_index": 0}),
        };
        store
            .upsert("seraphina", "default", "test", vec![entry])
            .unwrap();
        let (count, model) = store.status("seraphina", "default").unwrap();
        assert_eq!(count, 1);
        assert_eq!(model, "test");
        let hits = store
            .search("seraphina", "default", &[1.0, 0.0], 2)
            .unwrap();
        assert_eq!(hits.len(), 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn chunks_long_paragraphs() {
        let chunks = chunk_text(
            "短段\n\n这是一段超过三十个字符的叙述，需要被切开以便进入向量索引。",
            18,
        );
        assert!(chunks.len() >= 2);
    }

    fn entry(id: &str, message_index: u64) -> VectorEntry {
        VectorEntry {
            id: id.into(),
            text: format!("第 {message_index} 条记忆"),
            vector: vec![1.0, 0.0],
            metadata: json!({ "message_index": message_index }),
        }
    }

    #[test]
    fn append_keeps_old_entries_and_reads_back() {
        let root = std::env::temp_dir().join(format!("dimworld-append-{}", uuid::Uuid::new_v4()));
        let store = VectorStore::new(&root);
        let first = Arc::new(VectorIndex {
            model: "hash".into(),
            entries: vec![entry("m0", 0), entry("m1", 1)],
        });
        store
            .append_shared("s", "c", &first, &first.entries)
            .unwrap();
        // 追加两条：文件里应该变成 4 条，且不重写已有 2 条。
        let second = Arc::new(VectorIndex {
            model: "hash".into(),
            entries: vec![
                entry("m0", 0),
                entry("m1", 1),
                entry("m2", 2),
                entry("m3", 3),
            ],
        });
        store
            .append_shared("s", "c", &second, &second.entries[2..])
            .unwrap();
        let (count, model) = store.status("s", "c").unwrap();
        assert_eq!(count, 4);
        assert_eq!(model, "hash");
        // 再读一次文件，确认不是只靠缓存。
        let reread = VectorStore::new(&root).load("s", "c").unwrap();
        assert_eq!(reread.entries.len(), 4);
        assert_eq!(reread.entries[3].id, "m3");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn old_single_object_index_still_loads() {
        let root = std::env::temp_dir().join(format!("dimworld-old-{}", uuid::Uuid::new_v4()));
        let store = VectorStore::new(&root);
        let path = store.index_path("s", "c");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // 老格式：整份一个 JSON 对象，没有格式标记。
        let legacy = serde_json::json!({
            "model": "legacy",
            "entries": [{"id": "m0", "text": "旧索引", "vector": [1.0, 0.0], "metadata": {}}]
        });
        fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let (count, model) = store.status("s", "c").unwrap();
        assert_eq!(count, 1);
        assert_eq!(model, "legacy");
        // 老格式上加追加：应退回全量重写，并升级成新格式。
        let upgraded = Arc::new(VectorIndex {
            model: "legacy".into(),
            entries: vec![entry("m0", 0), entry("m1", 1)],
        });
        store
            .append_shared("s", "c", &upgraded, &upgraded.entries[1..])
            .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("{\"format\":\"dimworld-vectors-v1\""));
        assert_eq!(store.load("s", "c").unwrap().entries.len(), 2);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn torn_last_line_is_skipped_not_fatal() {
        let root = std::env::temp_dir().join(format!("dimworld-torn-{}", uuid::Uuid::new_v4()));
        let store = VectorStore::new(&root);
        let path = store.index_path("s", "c");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut text = String::new();
        text.push_str("{\"format\":\"dimworld-vectors-v1\",\"model\":\"hash\"}\n");
        text.push_str(&serde_json::to_string(&entry("m0", 0)).unwrap());
        text.push('\n');
        // 模拟写到一半被杀：最后一行只有半截，且没有换行。
        text.push_str("{\"id\":\"m1\",\"text\":\"半");
        fs::write(&path, text).unwrap();
        let index = store.load("s", "c").unwrap();
        assert_eq!(index.entries.len(), 1);
        // 继续追加时应补一个换行，坏行被隔离，新条目仍可读。
        let next = Arc::new(VectorIndex {
            model: "hash".into(),
            entries: vec![entry("m0", 0), entry("m2", 2)],
        });
        store
            .append_shared("s", "c", &next, &next.entries[1..])
            .unwrap();
        let index = VectorStore::new(&root).load("s", "c").unwrap();
        assert_eq!(index.entries.len(), 2);
        assert_eq!(index.entries[1].id, "m2");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn duplicate_ids_collapse_and_last_wins() {
        let root = std::env::temp_dir().join(format!("dimworld-dup-{}", uuid::Uuid::new_v4()));
        let store = VectorStore::new(&root);
        let path = store.index_path("s", "c");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let old = VectorEntry {
            id: "m0-c0".into(),
            text: "旧版本".into(),
            vector: vec![1.0, 0.0],
            metadata: json!({ "message_index": 0 }),
        };
        let new = VectorEntry {
            id: "m0-c0".into(),
            text: "新版本".into(),
            vector: vec![1.0, 0.0],
            metadata: json!({ "message_index": 0 }),
        };
        let mut text = String::from("{\"format\":\"dimworld-vectors-v1\",\"model\":\"hash\"}\n");
        for entry in [&old, &new] {
            text.push_str(&serde_json::to_string(entry).unwrap());
            text.push('\n');
        }
        fs::write(&path, text).unwrap();

        let index = store.load("s", "c").unwrap();
        assert_eq!(index.entries.len(), 1, "重复 id 应该塌成一条");
        assert_eq!(index.entries[0].text, "新版本", "后者胜出");

        // 没有重复时顺序必须原样保留。
        let clean = VectorIndex {
            model: "hash".into(),
            entries: vec![entry("m2", 2), entry("m0", 0), entry("m1", 1)],
        };
        store.save("s", "c", &clean).unwrap();
        let back = store.load("s", "c").unwrap();
        assert_eq!(
            back.entries
                .iter()
                .map(|e| e.id.as_str())
                .collect::<Vec<_>>(),
            vec!["m2", "m0", "m1"]
        );
        let _ = fs::remove_dir_all(root);
    }
}
