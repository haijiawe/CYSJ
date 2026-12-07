//! TTS、文件转写、流式 ASR、OCR 端口。

use super::*;
use std::path::PathBuf;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::process::{Child, ChildStdin};
use tokio::sync::mpsc;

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
