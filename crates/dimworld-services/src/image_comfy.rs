//! ComfyUI 本地图像后端：模型探测、工作流模板与生成/编辑调用。

use super::*;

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

#[path = "image_comfy_workflow.rs"]
mod workflow;
pub(crate) use workflow::*;
