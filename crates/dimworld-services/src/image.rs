//! 图像生成/编辑端口与后端：OpenAI、Pollinations、ComfyUI、路由。

use super::*;
use std::sync::Arc;
use async_trait::async_trait;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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
pub struct ComfyUiImage {
    client: reqwest::Client,
    base_url: String,
    checkpoint: Option<String>,
    workflow: Option<Value>,
    edit_workflow: Option<Value>,
    negative_prompt: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ComfyImageRef {
    filename: String,
    subfolder: String,
    kind: String,
}

impl ComfyUiImage {
    /// 连接并探测 ComfyUI。未显式给 checkpoint 且使用默认工作流时，会从
    /// `/object_info/CheckpointLoaderSimple` 读取第一个可用模型。
    pub async fn connect(
        base_url: impl Into<String>,
        checkpoint: Option<String>,
        workflow: Option<Value>,
        negative_prompt: Option<String>,
    ) -> Result<Self, ServiceError> {
        Self::connect_with_edit(base_url, checkpoint, workflow, None, negative_prompt).await
    }

    /// 同 [`Self::connect`]，额外提供图片编辑工作流；编辑工作流可使用
    /// `{{image}}` 引用已上传到 ComfyUI 的源图。
    pub async fn connect_with_edit(
        base_url: impl Into<String>,
        checkpoint: Option<String>,
        workflow: Option<Value>,
        edit_workflow: Option<Value>,
        negative_prompt: Option<String>,
    ) -> Result<Self, ServiceError> {
        let base_url = trim_base(&base_url.into());
        if base_url.is_empty() {
            return Err(ServiceError::Protocol("ComfyUI 地址不能为空".into()));
        }
        let client = client();
        let response = client
            .get(format!("{base_url}/system_stats"))
            .send()
            .await?;
        if !response.status().is_success() {
            let status = response.status().as_u16();
            let text = response.text().await.unwrap_or_default();
            return Err(ServiceError::Upstream(status, truncate(&text, 400)));
        }
        let mut checkpoint = checkpoint.and_then(|value| {
            let value = value.trim().to_string();
            (!value.is_empty()).then_some(value)
        });
        if checkpoint.is_none() && workflow.is_none() {
            checkpoint = Some(detect_comfy_checkpoint(&client, &base_url).await?);
        }
        Ok(Self {
            client,
            base_url,
            checkpoint,
            workflow,
            edit_workflow,
            negative_prompt: negative_prompt
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| "low quality, blurry, watermark, text".into()),
        })
    }

    fn checkpoint(&self) -> Result<&str, ServiceError> {
        self.checkpoint.as_deref().ok_or_else(|| {
            ServiceError::Protocol(
                "ComfyUI 没有配置 checkpoint；请传 --comfy-checkpoint 或在 workflow 里写死模型名"
                    .into(),
            )
        })
    }

    async fn queue(&self, workflow: Value) -> Result<String, ServiceError> {
        let body = json!({
            "prompt": workflow,
            "client_id": format!("dimworld-{}", std::process::id()),
        });
        let response = self
            .client
            .post(format!("{}/prompt", self.base_url))
            .json(&body)
            .send()
            .await?;
        let status = response.status().as_u16();
        let value: Value = response.json().await?;
        if !(200..300).contains(&(status as usize)) {
            return Err(ServiceError::Upstream(
                status,
                truncate(&value.to_string(), 800),
            ));
        }
        if let Some(err) = value.get("error") {
            return Err(ServiceError::Upstream(
                status,
                truncate(&err.to_string(), 800),
            ));
        }
        if let Some(node_errors) = value.get("node_errors")
            && node_errors.as_object().is_some_and(|map| !map.is_empty())
        {
            return Err(ServiceError::Upstream(
                status,
                truncate(&node_errors.to_string(), 800),
            ));
        }
        value
            .get("prompt_id")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .map(str::to_string)
            .ok_or_else(|| ServiceError::Protocol("ComfyUI 没有返回 prompt_id".into()))
    }

    async fn wait_for_image(&self, prompt_id: &str) -> Result<ComfyImageRef, ServiceError> {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(600);
        loop {
            let response = self
                .client
                .get(format!("{}/history/{prompt_id}", self.base_url))
                .send()
                .await?;
            if response.status().is_success() {
                let value: Value = response.json().await?;
                if let Some(entry) = value.get(prompt_id) {
                    if entry
                        .pointer("/status/status_str")
                        .and_then(Value::as_str)
                        .is_some_and(|status| status == "error")
                    {
                        return Err(ServiceError::Protocol(format!(
                            "ComfyUI 执行失败: {}",
                            truncate(&entry.to_string(), 800)
                        )));
                    }
                    if let Some(image) = first_comfy_image(entry) {
                        return Ok(image);
                    }
                    if entry
                        .pointer("/status/completed")
                        .and_then(Value::as_bool)
                        .is_some_and(|completed| completed)
                    {
                        return Err(ServiceError::Protocol(
                            "ComfyUI 执行完成，但输出里没有图片".into(),
                        ));
                    }
                }
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(ServiceError::Protocol(format!(
                    "ComfyUI 出图超时（prompt_id={prompt_id}）"
                )));
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    }

    async fn download(&self, image: &ComfyImageRef) -> Result<Vec<u8>, ServiceError> {
        let response = self
            .client
            .get(format!("{}/view", self.base_url))
            .query(&[
                ("filename", image.filename.as_str()),
                ("subfolder", image.subfolder.as_str()),
                ("type", image.kind.as_str()),
            ])
            .send()
            .await?;
        if !response.status().is_success() {
            let status = response.status().as_u16();
            let text = response.text().await.unwrap_or_default();
            return Err(ServiceError::Upstream(status, truncate(&text, 400)));
        }
        let bytes = response.bytes().await?.to_vec();
        if bytes.is_empty() {
            return Err(ServiceError::Protocol("ComfyUI 返回了空图片".into()));
        }
        Ok(bytes)
    }

    async fn upload(&self, bytes: Vec<u8>, extension: &str) -> Result<String, ServiceError> {
        let extension = extension.trim_start_matches('.').to_ascii_lowercase();
        let (extension, mime) = match extension.as_str() {
            "jpg" | "jpeg" => ("jpg", "image/jpeg"),
            "webp" => ("webp", "image/webp"),
            "png" => ("png", "image/png"),
            _ => {
                return Err(ServiceError::Protocol(
                    "ComfyUI 图片编辑只支持 png/jpg/jpeg/webp 源图".into(),
                ));
            }
        };
        let part = reqwest::multipart::Part::bytes(bytes)
            .file_name(format!("dimworld-source.{extension}"))
            .mime_str(mime)
            .map_err(|error| ServiceError::Protocol(format!("构造图片上传失败: {error}")))?;
        let form = reqwest::multipart::Form::new()
            .part("image", part)
            .text("type", "input")
            .text("overwrite", "true");
        let response = self
            .client
            .post(format!("{}/upload/image", self.base_url))
            .multipart(form)
            .send()
            .await?;
        if !response.status().is_success() {
            let status = response.status().as_u16();
            let text = response.text().await.unwrap_or_default();
            return Err(ServiceError::Upstream(status, truncate(&text, 400)));
        }
        let value: Value = response.json().await?;
        let name = value
            .get("name")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| ServiceError::Protocol("ComfyUI 上传图片后没有返回 name".into()))?;
        let subfolder = value
            .get("subfolder")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim_matches('/');
        Ok(if subfolder.is_empty() {
            name.to_string()
        } else {
            format!("{subfolder}/{name}")
        })
    }
}

#[async_trait]
impl ImagePort for ComfyUiImage {
    async fn generate(&self, request: ImageRequest) -> Result<ImageResult, ServiceError> {
        let (width, height) = comfy_size(request.size.as_deref())?;
        let seed = comfy_seed();
        let checkpoint = self.checkpoint()?.to_string();
        let workflow = if let Some(template) = &self.workflow {
            let vars = vec![
                ("prompt", Value::String(request.prompt.clone())),
                ("negative", Value::String(self.negative_prompt.clone())),
                ("width", json!(width)),
                ("height", json!(height)),
                ("seed", json!(seed)),
                ("checkpoint", Value::String(checkpoint)),
            ];
            let workflow = apply_comfy_template(template.clone(), &vars);
            if contains_comfy_placeholder(&workflow) {
                return Err(ServiceError::Protocol(
                    "ComfyUI workflow 还有未解析的模板变量；只支持 prompt/negative/width/height/seed/checkpoint"
                        .into(),
                ));
            }
            workflow
        } else {
            comfy_txt2img_workflow(
                &request.prompt,
                &self.negative_prompt,
                width,
                height,
                seed,
                &checkpoint,
            )
        };
        let prompt_id = self.queue(workflow).await?;
        let image = self.wait_for_image(&prompt_id).await?;
        let bytes = self.download(&image).await?;
        Ok(ImageResult {
            bytes: Some(bytes),
            url: None,
            revised_prompt: None,
            backend: None,
        })
    }

    async fn edit(&self, request: ImageEditRequest) -> Result<ImageResult, ServiceError> {
        let (width, height) = comfy_size(request.size.as_deref())?;
        let seed = comfy_seed();
        let source = self.upload(request.image, &request.extension).await?;
        let workflow = if let Some(template) = &self.edit_workflow {
            let vars = vec![
                ("prompt", Value::String(request.prompt.clone())),
                ("negative", Value::String(self.negative_prompt.clone())),
                ("seed", json!(seed)),
                ("image", Value::String(source.clone())),
            ];
            let workflow = apply_comfy_template(template.clone(), &vars);
            if contains_comfy_placeholder(&workflow) {
                return Err(ServiceError::Protocol(
                    "ComfyUI 编辑 workflow 还有未解析的模板变量；只支持 prompt/negative/seed/image"
                        .into(),
                ));
            }
            workflow
        } else {
            let checkpoint = self.checkpoint()?.to_string();
            comfy_img2img_workflow(
                &source,
                &request.prompt,
                &self.negative_prompt,
                width,
                height,
                seed,
                &checkpoint,
            )
        };
        let prompt_id = self.queue(workflow).await?;
        let image = self.wait_for_image(&prompt_id).await?;
        let bytes = self.download(&image).await?;
        Ok(ImageResult {
            bytes: Some(bytes),
            url: None,
            revised_prompt: None,
            backend: None,
        })
    }
}

async fn detect_comfy_checkpoint(
    client: &reqwest::Client,
    base_url: &str,
) -> Result<String, ServiceError> {
    let response = client
        .get(format!("{base_url}/object_info/CheckpointLoaderSimple"))
        .send()
        .await?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let text = response.text().await.unwrap_or_default();
        return Err(ServiceError::Upstream(status, truncate(&text, 400)));
    }
    let value: Value = response.json().await?;
    let list = value
        .pointer("/CheckpointLoaderSimple/input/required/ckpt_name/0")
        .and_then(Value::as_array)
        .ok_or_else(|| ServiceError::Protocol("ComfyUI 没有返回 checkpoint 列表".into()))?;
    list.iter()
        .find_map(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            ServiceError::Protocol(
                "ComfyUI 没有可用 checkpoint；请把模型放进 models/checkpoints 后重启".into(),
            )
        })
}

fn comfy_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64
}

pub(crate) fn comfy_size(raw: Option<&str>) -> Result<(u64, u64), ServiceError> {
    let raw = raw.unwrap_or("1024x1024").trim().to_ascii_lowercase();
    if raw.is_empty() {
        return Ok((1024, 1024));
    }
    let normalized = raw.replace('×', "x");
    let (width, height) = match normalized.split_once('x') {
        Some((width, height)) => (width.trim(), height.trim()),
        None => (normalized.as_str(), normalized.as_str()),
    };
    let parse = |label: &str, value: &str| -> Result<u64, ServiceError> {
        value.parse::<u64>().map_err(|_| {
            ServiceError::Protocol(format!("ComfyUI 尺寸 {label} 不是整数: {value:?}"))
        })
    };
    let width = parse("width", width)?;
    let height = parse("height", height)?;
    if !(256..=2048).contains(&width) || !(256..=2048).contains(&height) {
        return Err(ServiceError::Protocol(
            "ComfyUI 尺寸必须在 256..2048 之间，例如 1024x1024".into(),
        ));
    }
    Ok((width / 8 * 8, height / 8 * 8))
}

fn first_comfy_image(entry: &Value) -> Option<ComfyImageRef> {
    let outputs = entry.get("outputs")?.as_object()?;
    for node in outputs.values() {
        let Some(images) = node.get("images").and_then(Value::as_array) else {
            continue;
        };
        for image in images {
            let Some(filename) = image.get("filename").and_then(Value::as_str) else {
                continue;
            };
            if filename.trim().is_empty() {
                continue;
            }
            return Some(ComfyImageRef {
                filename: filename.to_string(),
                subfolder: image
                    .get("subfolder")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                kind: image
                    .get("type")
                    .and_then(Value::as_str)
                    .filter(|value| !value.trim().is_empty())
                    .unwrap_or("output")
                    .to_string(),
            });
        }
    }
    None
}

fn comfy_txt2img_workflow(
    prompt: &str,
    negative: &str,
    width: u64,
    height: u64,
    seed: u64,
    checkpoint: &str,
) -> Value {
    json!({
        "3": {
            "class_type": "KSampler",
            "inputs": {
                "seed": seed,
                "steps": 24,
                "cfg": 7.0,
                "sampler_name": "euler",
                "scheduler": "normal",
                "denoise": 1.0,
                "model": ["4", 0],
                "positive": ["6", 0],
                "negative": ["7", 0],
                "latent_image": ["5", 0]
            }
        },
        "4": {
            "class_type": "CheckpointLoaderSimple",
            "inputs": {"ckpt_name": checkpoint}
        },
        "5": {
            "class_type": "EmptyLatentImage",
            "inputs": {"width": width, "height": height, "batch_size": 1}
        },
        "6": {
            "class_type": "CLIPTextEncode",
            "inputs": {"text": prompt, "clip": ["4", 1]}
        },
        "7": {
            "class_type": "CLIPTextEncode",
            "inputs": {"text": negative, "clip": ["4", 1]}
        },
        "8": {
            "class_type": "VAEDecode",
            "inputs": {"samples": ["3", 0], "vae": ["4", 2]}
        },
        "9": {
            "class_type": "SaveImage",
            "inputs": {"filename_prefix": "dimworld", "images": ["8", 0]}
        }
    })
}

fn comfy_img2img_workflow(
    source: &str,
    prompt: &str,
    negative: &str,
    width: u64,
    height: u64,
    seed: u64,
    checkpoint: &str,
) -> Value {
    json!({
        "3": {
            "class_type": "KSampler",
            "inputs": {
                "seed": seed,
                "steps": 24,
                "cfg": 7.0,
                "sampler_name": "euler",
                "scheduler": "normal",
                "denoise": 0.55,
                "model": ["4", 0],
                "positive": ["6", 0],
                "negative": ["7", 0],
                "latent_image": ["11", 0]
            }
        },
        "4": {
            "class_type": "CheckpointLoaderSimple",
            "inputs": {"ckpt_name": checkpoint}
        },
        "6": {
            "class_type": "CLIPTextEncode",
            "inputs": {"text": prompt, "clip": ["4", 1]}
        },
        "7": {
            "class_type": "CLIPTextEncode",
            "inputs": {"text": negative, "clip": ["4", 1]}
        },
        "8": {
            "class_type": "VAEDecode",
            "inputs": {"samples": ["3", 0], "vae": ["4", 2]}
        },
        "9": {
            "class_type": "SaveImage",
            "inputs": {"filename_prefix": "dimworld-edit", "images": ["8", 0]}
        },
        "10": {
            "class_type": "LoadImage",
            "inputs": {"image": source}
        },
        "11": {
            "class_type": "VAEEncode",
            "inputs": {"pixels": ["12", 0], "vae": ["4", 2]}
        },
        "12": {
            "class_type": "ImageScale",
            "inputs": {
                "image": ["10", 0],
                "upscale_method": "lanczos",
                "width": width,
                "height": height,
                "crop": "center"
            }
        }
    })
}

pub(crate) fn apply_comfy_template(value: Value, vars: &[(&str, Value)]) -> Value {
    match value {
        Value::String(text) => {
            if let Some(name) = text
                .strip_prefix("{{")
                .and_then(|value| value.strip_suffix("}}"))
                && let Some((_, value)) = vars.iter().find(|(key, _)| *key == name)
            {
                return value.clone();
            }
            let mut text = text;
            for (name, value) in vars {
                let replacement = match value {
                    Value::String(value) => value.clone(),
                    other => other.to_string(),
                };
                text = text.replace(&format!("{{{{{name}}}}}"), &replacement);
            }
            Value::String(text)
        }
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| apply_comfy_template(item, vars))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| (key, apply_comfy_template(value, vars)))
                .collect(),
        ),
        other => other,
    }
}

pub(crate) fn contains_comfy_placeholder(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains("{{") && text.contains("}}"),
        Value::Array(items) => items.iter().any(contains_comfy_placeholder),
        Value::Object(map) => map.values().any(contains_comfy_placeholder),
        _ => false,
    }
}

/// 本地优先、云端兜底的图像路由。
///
/// 显式 `provider=local|cloud` 时只走指定后端，失败不会偷偷换后端；
/// `auto`（或缺省）先试本地，本地报错且云端可用时才回退。这样既能让
/// 有 Intel AIPC 的机器用本地模型，也能让普通机器继续用云端。
pub struct RoutedImage {
    local: Option<Arc<dyn ImagePort>>,
    cloud: Option<Arc<dyn ImagePort>>,
    default_backend: ImageBackend,
}

impl RoutedImage {
    pub fn new(
        local: Option<Arc<dyn ImagePort>>,
        cloud: Option<Arc<dyn ImagePort>>,
        default_backend: ImageBackend,
    ) -> Result<Self, ServiceError> {
        if local.is_none() && cloud.is_none() {
            return Err(ServiceError::Protocol(
                "图像路由器至少需要一个本地或云端后端".into(),
            ));
        }
        Ok(Self {
            local,
            cloud,
            default_backend,
        })
    }

    pub fn local_available(&self) -> bool {
        self.local.is_some()
    }

    pub fn cloud_available(&self) -> bool {
        self.cloud.is_some()
    }

    pub fn default_backend(&self) -> ImageBackend {
        self.default_backend
    }

    fn mode(&self, requested: Option<&str>) -> Result<ImageBackend, ServiceError> {
        match requested {
            Some(raw) if !raw.trim().is_empty() => ImageBackend::parse(Some(raw)),
            _ => Ok(self.default_backend),
        }
    }

    fn local_port(&self) -> Result<Arc<dyn ImagePort>, ServiceError> {
        self.local
            .as_ref()
            .map(Arc::clone)
            .ok_or_else(|| ServiceError::Unavailable("本地图像服务不可用".into()))
    }

    fn cloud_port(&self) -> Result<Arc<dyn ImagePort>, ServiceError> {
        self.cloud
            .as_ref()
            .map(Arc::clone)
            .ok_or_else(|| ServiceError::Unavailable("云端图像服务未配置".into()))
    }
}

#[async_trait]
impl ImagePort for RoutedImage {
    async fn generate(&self, request: ImageRequest) -> Result<ImageResult, ServiceError> {
        let mode = self.mode(request.provider.as_deref())?;
        match mode {
            ImageBackend::Local => {
                let mut result = self.local_port()?.generate(request).await?;
                result.backend = Some("local".into());
                Ok(result)
            }
            ImageBackend::Cloud => {
                let mut result = self.cloud_port()?.generate(request).await?;
                result.backend = Some("cloud".into());
                Ok(result)
            }
            ImageBackend::Auto => {
                if self.local.is_some() {
                    let local = self.local_port()?;
                    match local.generate(request.clone()).await {
                        Ok(mut result) => {
                            result.backend = Some("local".into());
                            return Ok(result);
                        }
                        Err(local_error) if self.cloud.is_some() => {
                            let mut result = self.cloud_port()?.generate(request).await?;
                            result.backend = Some("cloud".into());
                            let prior = result.revised_prompt.take();
                            result.revised_prompt = Some(match prior {
                                Some(prompt) => {
                                    format!("{prompt}（本地失败后回退云端：{local_error}）")
                                }
                                None => format!("本地失败后回退云端：{local_error}"),
                            });
                            return Ok(result);
                        }
                        Err(error) => return Err(error),
                    }
                }
                let mut result = self.cloud_port()?.generate(request).await?;
                result.backend = Some("cloud".into());
                Ok(result)
            }
        }
    }

    async fn edit(&self, request: ImageEditRequest) -> Result<ImageResult, ServiceError> {
        let mode = self.mode(request.provider.as_deref())?;
        match mode {
            ImageBackend::Local => {
                let mut result = self.local_port()?.edit(request).await?;
                result.backend = Some("local".into());
                Ok(result)
            }
            ImageBackend::Cloud => {
                let mut result = self.cloud_port()?.edit(request).await?;
                result.backend = Some("cloud".into());
                Ok(result)
            }
            ImageBackend::Auto => {
                if self.local.is_some() {
                    let local = self.local_port()?;
                    match local.edit(request.clone()).await {
                        Ok(mut result) => {
                            result.backend = Some("local".into());
                            return Ok(result);
                        }
                        Err(local_error) if self.cloud.is_some() => {
                            let mut result = self.cloud_port()?.edit(request).await?;
                            result.backend = Some("cloud".into());
                            if let Some(prompt) = result.revised_prompt.as_mut() {
                                prompt.push_str(&format!("（本地失败后回退云端：{local_error}）"));
                            } else {
                                result.revised_prompt =
                                    Some(format!("本地失败后回退云端：{local_error}"));
                            }
                            return Ok(result);
                        }
                        Err(error) => return Err(error),
                    }
                }
                let mut result = self.cloud_port()?.edit(request).await?;
                result.backend = Some("cloud".into());
                Ok(result)
            }
        }
    }
}
