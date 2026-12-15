//! 本地 Intel AI PC 技能桥接。

use super::*;
use async_trait::async_trait;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// 本地 Intel AI PC 技能
// ---------------------------------------------------------------------------

/// 把 workspace 里的 `local-tts` / `local-txt2img` 技能桥接成服务端口。
///
/// 这里只调用技能自己的 `scripts/run.ps1`，不绕过它的 AIPC 检查，也不把
/// 模型输出伪装成在线服务结果。`aipc_supported()` 由启动方决定是否注册
/// 媒体工具；硬件不支持时应当明确报错，而不是挂一个必然 503 的工具。
pub struct LocalSkillMedia {
    pub(crate) skills_root: PathBuf,
    powershell: String,
    timeout: std::time::Duration,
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
            timeout: env_timeout_secs("DIMWORLD_LOCAL_SKILL_TIMEOUT_SECS", 600, 5, 7200),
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
        let mut command = tokio::process::Command::new(&self.powershell);
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&platform)
            .arg("--is-aipc");
        let label = format!("本地技能 {skill} AIPC 探测");
        let output = command_output_with_timeout(&mut command, self.timeout, &label).await?;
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
        let output = command_output_with_timeout(&mut command, self.timeout, "本地 TTS").await?;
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
        let label = format!("本地{skill}");
        let output = command_output_with_timeout(&mut command, self.timeout, &label).await?;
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
        let label = format!("本地{skill}");
        let output = command_output_with_timeout(&mut command, self.timeout, &label).await?;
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
            backend: Some("local".into()),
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
            backend: Some("local".into()),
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
