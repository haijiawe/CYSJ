//! 图像生成/编辑端口与后端：OpenAI、Pollinations、ComfyUI、路由。

use super::*;
use async_trait::async_trait;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;

/// 根据图片文件头选择落盘扩展名，避免把免费云端的 JPEG 存成 `.png`
/// 后由静态文件服务发错 Content-Type。
pub fn image_extension(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        "png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "jpg"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "webp"
    } else {
        "png"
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
    /// `auto` / `local` / `cloud`；缺省时由路由器的默认模式决定。
    #[serde(default)]
    pub provider: Option<String>,
    /// `b64_json` 或 `url`；本地保存优先 b64。
    #[serde(default)]
    pub response_format: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ImageResult {
    pub bytes: Option<Vec<u8>>,
    pub url: Option<String>,
    pub revised_prompt: Option<String>,
    /// 实际出图后端：`local` 或 `cloud`；测试替身可为空。
    pub backend: Option<String>,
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
    /// `auto` / `local` / `cloud`；缺省时由路由器的默认模式决定。
    pub provider: Option<String>,
}

/// 图像后端选择。`Auto` 优先本地，本地不可用或失败时回退云端。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageBackend {
    Auto,
    Local,
    Cloud,
}

impl ImageBackend {
    pub fn parse(raw: Option<&str>) -> Result<Self, ServiceError> {
        match raw.unwrap_or("auto").trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Ok(Self::Auto),
            "local" | "本地" => Ok(Self::Local),
            "cloud" | "remote" | "云端" => Ok(Self::Cloud),
            other => Err(ServiceError::Protocol(format!(
                "未知图像后端 {other:?}；只支持 auto/local/cloud"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Local => "local",
            Self::Cloud => "cloud",
        }
    }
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

/// 无需 API Key 的免费云端文生图端点（Pollinations）。
///
/// 匿名层有速率限制，返回图片可能带 pollinations.ai 水印；它适合
/// “先让用户看到图”的零配置场景，不代替付费/本地的高质量后端。
pub struct PollinationsImage {
    client: reqwest::Client,
    base_url: String,
    model: String,
}

impl PollinationsImage {
    pub fn new(base_url: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            client: client(),
            base_url: trim_base(&base_url.into()),
            model: model.into(),
        }
    }

    pub(crate) fn model_name(&self, requested: Option<&str>) -> String {
        let raw = requested.unwrap_or(&self.model).trim();
        let name = raw.rsplit('/').next().unwrap_or(raw);
        if name.eq_ignore_ascii_case("turbo") {
            "turbo".into()
        } else {
            "sana".into()
        }
    }
}

pub(crate) fn pollinations_url(
    base_url: &str,
    prompt: &str,
    size: Option<&str>,
    model: &str,
) -> Result<reqwest::Url, ServiceError> {
    let (width, height) = comfy_size(size)?;
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64 % 2_147_483_647)
        .unwrap_or(42);
    let mut url = reqwest::Url::parse(&format!("{}/prompt/", trim_base(base_url)))
        .map_err(|error| ServiceError::Protocol(format!("免费图像端点地址无效: {error}")))?;
    url.path_segments_mut()
        .map_err(|_| ServiceError::Protocol("免费图像端点地址不能作为路径基址".into()))?
        .push(prompt);
    url.query_pairs_mut()
        .append_pair("width", &width.to_string())
        .append_pair("height", &height.to_string())
        .append_pair("model", model)
        .append_pair("nologo", "true")
        .append_pair("safe", "true")
        .append_pair("nofeed", "true")
        .append_pair("referrer", "dimworld")
        .append_pair("seed", &seed.to_string());
    Ok(url)
}

#[async_trait]
impl ImagePort for PollinationsImage {
    async fn generate(&self, request: ImageRequest) -> Result<ImageResult, ServiceError> {
        let model = self.model_name(request.model.as_deref());
        let url = pollinations_url(
            &self.base_url,
            &request.prompt,
            request.size.as_deref(),
            &model,
        )?;
        let response = tokio::time::timeout(
            std::time::Duration::from_secs(120),
            self.client.get(url).send(),
        )
        .await
        .map_err(|_| ServiceError::Protocol("免费图像服务超时（120 秒）".into()))??;
        if !response.status().is_success() {
            let status = response.status().as_u16();
            let text = response.text().await.unwrap_or_default();
            return Err(ServiceError::Upstream(status, truncate(&text, 400)));
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let bytes = response.bytes().await?.to_vec();
        if !content_type.starts_with("image/") {
            return Err(ServiceError::Protocol(format!(
                "免费图像服务没有返回图片（Content-Type: {content_type}）"
            )));
        }
        Ok(ImageResult {
            bytes: Some(bytes),
            url: None,
            revised_prompt: None,
            backend: Some("cloud".into()),
        })
    }

    async fn edit(&self, _request: ImageEditRequest) -> Result<ImageResult, ServiceError> {
        Err(ServiceError::Protocol(
            "免费云端生图只支持文生图；图生图请配置付费云端或本地 ComfyUI".into(),
        ))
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
        let mut image = parse_image_response(value)?;
        image.backend = Some("cloud".into());
        Ok(image)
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
        let mut image = parse_image_response(value)?;
        image.backend = Some("cloud".into());
        Ok(image)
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
            backend: None,
        });
    }
    if url.is_some() {
        return Ok(ImageResult {
            bytes: None,
            url,
            revised_prompt,
            backend: None,
        });
    }
    Err(ServiceError::Protocol(
        "图像响应既没有 b64_json 也没有 url".into(),
    ))
}

/// ComfyUI HTTP 后端。
///
/// 走 ComfyUI 自带的 `/prompt`、`/history`、`/view`、`/upload/image` 接口，
/// 不依赖 OpenAI 兼容层。默认文生图工作流使用标准 KSampler 节点；也可以用
/// `workflow` / `edit_workflow` 覆盖成宿主自己的 JSON 工作流，模板变量支持
/// `{{prompt}}`、`{{negative}}`、`{{width}}`、`{{height}}`、`{{seed}}`、
/// `{{checkpoint}}`、`{{image}}`。
#[path = "image_comfy.rs"]
mod comfy;
pub use comfy::ComfyUiImage;
pub(crate) use comfy::comfy_size;
#[cfg(test)]
pub(crate) use comfy::{apply_comfy_template, contains_comfy_placeholder};

#[path = "image_route.rs"]
mod route;
pub use route::RoutedImage;
