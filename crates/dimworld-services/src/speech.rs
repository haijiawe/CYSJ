//! Windows 自带 SAPI 离线语音。

use super::*;
use async_trait::async_trait;
use std::fs;
use std::path::PathBuf;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;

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

const SPEECH_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const SPEECH_COMMAND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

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
        let command = tokio::process::Command::new(&self.helper);
        #[cfg(windows)]
        let mut command = command;
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        command
    }

    pub async fn probe(&self) -> Result<WindowsSpeechCapabilities, ServiceError> {
        let mut command = self.command();
        command.arg("probe");
        let output =
            command_output_with_timeout(&mut command, SPEECH_PROBE_TIMEOUT, "Windows 语音探测")
                .await?;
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
        let mut command = self.command();
        command.args(args);
        let output =
            command_output_with_timeout(&mut command, SPEECH_COMMAND_TIMEOUT, "Windows 离线语音")
                .await?;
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
