use super::*;

pub(super) struct ImageGenerateTool {
    pub(super) state: Arc<ApiState>,
}

#[async_trait]
impl Tool for ImageGenerateTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "image.generate",
            "用户要画图、生成插画/海报/头像/场景图时调用。prompt 写清主体、动作、风格、构图、光线、背景；默认 1024x1024。返回工具图片 URL 和 backend（local/cloud），页面会自动显示；生成后要说明本次实际后端，不要用文字假装已生成。",
            json!({
                "type": "object",
                "properties": {
                    "prompt": {"type": "string", "description": "具体画面描述：主体、动作、风格、构图、光线、背景"},
                    "size": {"type": "string", "description": "可选尺寸，如 1024x1024 或 1024x768；默认 1024x1024"},
                    "model": {"type": "string", "description": "可选模型名，默认使用服务端配置"},
                    "provider": {
                        "type": "string",
                        "enum": ["auto", "local", "cloud"],
                        "description": "可选出图后端：auto 优先本地、失败回退云端；local 只走本地；cloud 只走云端"
                    }
                },
                "required": ["prompt"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![ToolCapability::Network, ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let prompt = optional_text_arg(&arguments, "prompt")
            .ok_or_else(|| ToolError::InvalidArguments("prompt 不能为空".into()))?;
        crate::system::require_extension(&self.state, "image")
            .map_err(|err| ToolError::Failed(err.message().to_string()))?;
        let service = self
            .state
            .services
            .image
            .as_ref()
            .ok_or_else(|| ToolError::Failed("未配置图像服务".into()))?;
        let request = ImageRequest {
            prompt,
            size: optional_text_arg(&arguments, "size"),
            model: optional_text_arg(&arguments, "model")
                .or_else(|| Some(self.state.services.image_model.clone())),
            provider: optional_text_arg(&arguments, "provider"),
            response_format: Some("b64_json".into()),
        };
        let image = service
            .generate(request)
            .await
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        if let Some(bytes) = image.bytes {
            let dir = self.state.engine.store.media_dir().join("images");
            std::fs::create_dir_all(&dir)
                .map_err(|err| ToolError::Failed(format!("创建图片目录失败: {err}")))?;
            let name = format!(
                "{}.{}",
                uuid::Uuid::new_v4(),
                dimworld_services::image_extension(&bytes)
            );
            std::fs::write(dir.join(&name), &bytes)
                .map_err(|err| ToolError::Failed(format!("保存图片失败: {err}")))?;
            return Ok(json!({
                "url": format!("media/images/{name}"),
                "remote": false,
                "backend": image.backend,
                "bytes": bytes.len(),
                "revised_prompt": image.revised_prompt
            }));
        }
        Ok(json!({
            "url": image.url,
            "remote": true,
            "backend": image.backend,
            "revised_prompt": image.revised_prompt
        }))
    }
}

pub(super) struct TtsSpeakTool {
    pub(super) state: Arc<ApiState>,
}

#[async_trait]
impl Tool for TtsSpeakTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "tts.speak",
            "把文本合成为语音并保存到媒体目录；返回可访问的 media/tts URL。需要服务端配置 TTS 服务。",
            json!({
                "type": "object",
                "properties": {
                    "text": {"type": "string", "description": "要朗读的文本"},
                    "voice": {"type": "string", "description": "可选音色，默认使用服务端配置"},
                    "format": {"type": "string", "description": "可选格式：mp3/opus/aac/flac/wav/pcm，默认 mp3"},
                    "speed": {"type": "number", "minimum": 0.25, "maximum": 4.0}
                },
                "required": ["text"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![ToolCapability::Network, ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let text = optional_text_arg(&arguments, "text")
            .ok_or_else(|| ToolError::InvalidArguments("text 不能为空".into()))?;
        crate::system::require_extension(&self.state, "tts")
            .map_err(|err| ToolError::Failed(err.message().to_string()))?;
        let service = self
            .state
            .services
            .tts
            .as_ref()
            .ok_or_else(|| ToolError::Failed("未配置 TTS 服务".into()))?;
        let format = optional_text_arg(&arguments, "format").unwrap_or_else(|| "mp3".into());
        let ext: String = format
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if ext.is_empty() {
            return Err(ToolError::InvalidArguments("format 非法".into()));
        }
        let request = TtsRequest {
            text,
            voice: optional_text_arg(&arguments, "voice")
                .or_else(|| Some(self.state.services.tts_voice.clone())),
            format: Some(format),
            speed: arguments
                .get("speed")
                .and_then(Value::as_f64)
                .unwrap_or(1.0)
                .clamp(0.25, 4.0) as f32,
            model: None,
        };
        let audio = service
            .synthesize(request)
            .await
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let ext = crate::media::extension_for_mime(&audio.mime, &ext);
        let dir = self.state.engine.store.media_dir().join("tts");
        std::fs::create_dir_all(&dir)
            .map_err(|err| ToolError::Failed(format!("创建语音目录失败: {err}")))?;
        let name = format!("{}.{ext}", uuid::Uuid::new_v4());
        std::fs::write(dir.join(&name), &audio.bytes)
            .map_err(|err| ToolError::Failed(format!("保存语音失败: {err}")))?;
        Ok(json!({
            "url": format!("media/tts/{name}"),
            "mime": audio.mime,
            "bytes": audio.bytes.len()
        }))
    }
}

pub(super) struct TranslateTool {
    pub(super) state: Arc<ApiState>,
}

#[async_trait]
impl Tool for TranslateTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "translate",
            "用当前模型翻译文本，只返回译文，不写聊天；适合把台词、设定或草稿转成目标语言。",
            json!({
                "type": "object",
                "properties": {
                    "text": {"type": "string", "description": "要翻译的文本"},
                    "target_language": {"type": "string", "description": "目标语言，默认简体中文"}
                },
                "required": ["text"]
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let text = optional_text_arg(&arguments, "text")
            .ok_or_else(|| ToolError::InvalidArguments("text 不能为空".into()))?;
        if text.chars().count() > 20_000 {
            return Err(ToolError::InvalidArguments(
                "text 过长，单次最多 20000 字符".into(),
            ));
        }
        crate::system::require_extension(&self.state, "translate")
            .map_err(|err| ToolError::Failed(err.message().to_string()))?;
        let target_language =
            optional_text_arg(&arguments, "target_language").unwrap_or_else(|| "简体中文".into());
        let translated = self
            .state
            .engine
            .translate(&text, &target_language)
            .await
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        Ok(json!({
            "text": translated,
            "target_language": target_language,
            "chars": translated.chars().count()
        }))
    }
}

pub(super) struct ImageEditTool {
    pub(super) state: Arc<ApiState>,
    pub(super) workspace: Workspace,
}

#[async_trait]
impl Tool for ImageEditTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "image.edit",
            "用户要改图、换风格、局部重绘时调用。path 是 Agent 工作区内源图的相对路径，只支持 png/jpg/jpeg/webp；返回工具图片 URL 和 backend（local/cloud），页面会自动显示；生成后要说明本次实际后端。",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "相对 Agent 工作区的源图路径（png/jpg/jpeg/webp）"},
                    "prompt": {"type": "string", "description": "编辑要求，例如“改成水彩风格，保留人物构图”"},
                    "size": {"type": "string", "description": "可选输出尺寸，如 1024x1024"},
                    "model": {"type": "string", "description": "可选模型名"},
                    "provider": {
                        "type": "string",
                        "enum": ["auto", "local", "cloud"],
                        "description": "可选出图后端：auto 优先本地、失败回退云端；local 只走本地；cloud 只走云端"
                    }
                },
                "required": ["path", "prompt"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![
            ToolCapability::Network,
            ToolCapability::Filesystem,
        ])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let raw_path = optional_text_arg(&arguments, "path")
            .ok_or_else(|| ToolError::InvalidArguments("path 不能为空".into()))?;
        let prompt = optional_text_arg(&arguments, "prompt")
            .ok_or_else(|| ToolError::InvalidArguments("prompt 不能为空".into()))?;
        crate::system::require_extension(&self.state, "image")
            .map_err(|err| ToolError::Failed(err.message().to_string()))?;
        let path = workspace_file(&self.workspace, &raw_path)?;
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp") {
            return Err(ToolError::InvalidArguments(
                "image.edit 只支持 png/jpg/jpeg/webp 源图".into(),
            ));
        }
        let metadata = std::fs::metadata(&path)
            .map_err(|err| ToolError::Failed(format!("读取源图信息失败: {err}")))?;
        if metadata.len() > 20 * 1024 * 1024 {
            return Err(ToolError::InvalidArguments(
                "源图超过 20MB，无法编辑".into(),
            ));
        }
        let image = std::fs::read(&path)
            .map_err(|err| ToolError::Failed(format!("读取源图失败: {err}")))?;
        let service = self
            .state
            .services
            .image
            .as_ref()
            .ok_or_else(|| ToolError::Failed("未配置图像服务".into()))?;
        let edited = service
            .edit(ImageEditRequest {
                image,
                extension,
                prompt: prompt.clone(),
                size: optional_text_arg(&arguments, "size"),
                model: optional_text_arg(&arguments, "model")
                    .or_else(|| Some(self.state.services.image_model.clone())),
                provider: optional_text_arg(&arguments, "provider"),
            })
            .await
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        if let Some(bytes) = edited.bytes {
            let dir = self.state.engine.store.media_dir().join("images");
            std::fs::create_dir_all(&dir)
                .map_err(|err| ToolError::Failed(format!("创建图片目录失败: {err}")))?;
            let name = format!(
                "{}.{}",
                uuid::Uuid::new_v4(),
                dimworld_services::image_extension(&bytes)
            );
            std::fs::write(dir.join(&name), &bytes)
                .map_err(|err| ToolError::Failed(format!("保存图片失败: {err}")))?;
            return Ok(json!({
                "url": format!("media/images/{name}"),
                "remote": false,
                "backend": edited.backend,
                "source": self.workspace.display(&path),
                "bytes": bytes.len(),
                "revised_prompt": edited.revised_prompt
            }));
        }
        Ok(json!({
            "url": edited.url,
            "remote": true,
            "backend": edited.backend,
            "source": self.workspace.display(&path),
            "revised_prompt": edited.revised_prompt
        }))
    }
}

pub(super) struct AsrTranscribeTool {
    pub(super) state: Arc<ApiState>,
    pub(super) workspace: Workspace,
}

#[async_trait]
impl Tool for AsrTranscribeTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "asr.transcribe",
            "把 Agent 工作区内的音频或视频转成文字；需要本机 Intel AIPC 本地 ASR 技能通过门槛。",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "相对 Agent 工作区的音频/视频路径"},
                    "language": {"type": "string", "description": "可选语言：Auto/Chinese/English"}
                },
                "required": ["path"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let raw_path = optional_text_arg(&arguments, "path")
            .ok_or_else(|| ToolError::InvalidArguments("path 不能为空".into()))?;
        crate::system::require_extension(&self.state, "asr")
            .map_err(|err| ToolError::Failed(err.message().to_string()))?;
        let path = workspace_file(&self.workspace, &raw_path)?;
        let metadata = std::fs::metadata(&path)
            .map_err(|err| ToolError::Failed(format!("读取音频信息失败: {err}")))?;
        if metadata.len() > 500 * 1024 * 1024 {
            return Err(ToolError::InvalidArguments(
                "音频/视频超过 500MB，无法转写".into(),
            ));
        }
        let service = self
            .state
            .services
            .transcription
            .as_ref()
            .ok_or_else(|| ToolError::Failed("未配置本地 ASR".into()))?;
        let result = service
            .transcribe(TranscriptionRequest {
                path: path.clone(),
                language: optional_text_arg(&arguments, "language"),
            })
            .await
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let text: String = result.text.chars().take(100_000).collect();
        Ok(json!({
            "text": text,
            "source": self.workspace.display(&path),
            "chars": result.text.chars().count()
        }))
    }
}

pub(super) struct OcrExtractTool {
    pub(super) state: Arc<ApiState>,
    pub(super) workspace: Workspace,
}

#[async_trait]
impl Tool for OcrExtractTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "ocr.extract",
            "识别 Agent 工作区内图片或 PDF 的文字；需要本机 Intel AIPC 本地 OCR 技能通过门槛。",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "相对 Agent 工作区的图片/PDF 路径"}
                },
                "required": ["path"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let raw_path = optional_text_arg(&arguments, "path")
            .ok_or_else(|| ToolError::InvalidArguments("path 不能为空".into()))?;
        crate::system::require_extension(&self.state, "ocr")
            .map_err(|err| ToolError::Failed(err.message().to_string()))?;
        let path = workspace_file(&self.workspace, &raw_path)?;
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(
            extension.as_str(),
            "png" | "jpg" | "jpeg" | "bmp" | "tif" | "tiff" | "pdf"
        ) {
            return Err(ToolError::InvalidArguments(
                "ocr.extract 只支持 png/jpg/jpeg/bmp/tif/tiff/pdf".into(),
            ));
        }
        let metadata = std::fs::metadata(&path)
            .map_err(|err| ToolError::Failed(format!("读取图片信息失败: {err}")))?;
        if metadata.len() > 100 * 1024 * 1024 {
            return Err(ToolError::InvalidArguments(
                "图片/PDF 超过 100MB，无法识别".into(),
            ));
        }
        let service = self
            .state
            .services
            .ocr
            .as_ref()
            .ok_or_else(|| ToolError::Failed("未配置本地 OCR".into()))?;
        let result = service
            .extract(OcrRequest { path: path.clone() })
            .await
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let text: String = result.text.chars().take(100_000).collect();
        Ok(json!({
            "text": text,
            "source": self.workspace.display(&path),
            "chars": result.text.chars().count()
        }))
    }
}

async fn browser_current_url(
    service: &dyn dimworld_services::BrowserPort,
) -> Result<String, ToolError> {
    let result = service
        .run(dimworld_services::BrowserRequest {
            action: "eval".into(),
            expression: Some("location.href".into()),
            timeout_ms: Some(10_000),
            ..Default::default()
        })
        .await
        .map_err(|error| ToolError::Failed(format!("读取浏览器当前地址失败：{error}")))?;
    let raw = result
        .value
        .get("url")
        .and_then(Value::as_str)
        .or_else(|| result.value.get("value").and_then(Value::as_str))
        .unwrap_or_default()
        .trim();
    if raw.is_empty() {
        return Err(ToolError::Failed("浏览器没有返回当前地址".into()));
    }
    Ok(raw.to_string())
}

pub(crate) async fn ensure_browser_url_allowed(raw: &str) -> Result<(), ToolError> {
    let raw = raw.trim();
    // about:blank 和 Chrome 自己的错误页不承载外部内容；其余页面必须和
    // web.fetch 使用同一套公网地址校验。
    if raw == "about:blank" || raw.starts_with("chrome-error://") {
        return Ok(());
    }
    let parsed = url::Url::parse(raw)
        .map_err(|error| ToolError::Failed(format!("浏览器当前地址无效：{error}")))?;
    crate::agent_general::ensure_public_url(&parsed).await
}

async fn reset_browser_to_blank(service: &dyn dimworld_services::BrowserPort) {
    let _ = service
        .run(dimworld_services::BrowserRequest {
            action: "open".into(),
            url: Some("about:blank".into()),
            timeout_ms: Some(10_000),
            ..Default::default()
        })
        .await;
}

pub(crate) async fn guard_browser_current_page(
    _state: &ApiState,
    service: &dyn dimworld_services::BrowserPort,
    allow_local: bool,
) -> Result<(), ToolError> {
    // 页面内置浏览器允许用户在本机调试时打开回环地址；Agent 工具不继承
    // 这个信任，始终只读公网，避免网页提示注入把工具变成内网读取器。
    if allow_local {
        return Ok(());
    }
    let current = browser_current_url(service).await?;
    ensure_browser_url_allowed(&current).await
}

pub(crate) async fn guard_browser_result(
    _state: &ApiState,
    service: &dyn dimworld_services::BrowserPort,
    value: &Value,
    allow_local: bool,
) -> Result<(), ToolError> {
    if allow_local {
        return Ok(());
    }
    if let Some(raw) = value.get("url").and_then(Value::as_str)
        && let Err(error) = ensure_browser_url_allowed(raw).await
    {
        // 页面可能被 302/JS 带到了本机；先脱离该页面，再拒绝把内容
        // 交给 Agent，避免提示注入继续读取本机接口。
        reset_browser_to_blank(service).await;
        return Err(error);
    }
    Ok(())
}
