//! 共享服务层：TTS、图像、向量记忆。
//!
//! 这些能力和聊天协议解耦：上层只依赖端口 trait，默认实现走 OpenAI 兼容端点，
//! 换厂商时替换实现即可。翻译不在这里，它复用 [`dimworld_llm::ModelPort`]，
//! 因为“把一段话翻译成另一种语言”本质仍是一次模型调用。
//!
//! 向量索引采用本地 JSON + 余弦相似度。它适合单机几千条消息；
//! 数据量再大时替换 [`VectorStore`] 的持久化即可，调用方不用改。

mod audio;
mod browser;
mod error;
mod image;
mod local;
mod memory;
mod speech;

pub use audio::{
    AudioResult, OcrPort, OcrRequest, OcrResult, OpenAiTts, StreamingAsrEvent, StreamingAsrPort,
    StreamingAsrSession, TranscriptionPort, TranscriptionRequest, TranscriptionResult, TtsPort,
    TtsRequest,
};
pub use browser::{BrowserPort, BrowserRequest, BrowserResult, CdpBrowser};
pub use error::ServiceError;
pub use image::{
    ComfyUiImage, ImageBackend, ImageEditRequest, ImagePort, ImageRequest, ImageResult,
    OpenAiImage, PollinationsImage, RoutedImage, image_extension,
};
pub use local::LocalSkillMedia;
pub use memory::{
    EmbeddingPort, EmbeddingRequest, HashEmbedding, OpenAiEmbedding, VectorEntry, VectorHit,
    VectorIndex, VectorStore, chunk_text, cosine, search_index,
};
pub use speech::{WindowsSpeechCapabilities, WindowsSpeechMedia};

pub(crate) fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(20))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

/// 解析外部命令/脚本的超时配置；非法值回退默认，过小/过大值夹到边界。
pub(crate) fn parse_timeout_secs(
    raw: Option<&str>,
    default: u64,
    min: u64,
    max: u64,
) -> std::time::Duration {
    let secs = raw
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(default)
        .clamp(min, max);
    std::time::Duration::from_secs(secs)
}

pub(crate) fn env_timeout_secs(
    name: &str,
    default: u64,
    min: u64,
    max: u64,
) -> std::time::Duration {
    let raw = std::env::var(name).ok();
    parse_timeout_secs(raw.as_deref(), default, min, max)
}

/// 带总超时的子进程执行；超时会 kill_on_drop 掉子进程并以 ServiceError::Timeout 返回。
pub(crate) async fn command_output_with_timeout(
    command: &mut tokio::process::Command,
    timeout: std::time::Duration,
    label: &str,
) -> Result<std::process::Output, ServiceError> {
    command.kill_on_drop(true);
    match tokio::time::timeout(timeout, command.output()).await {
        Ok(result) => result.map_err(ServiceError::Io),
        Err(_) => Err(ServiceError::Timeout(format!(
            "{label}超时（{} 秒）",
            timeout.as_secs()
        ))),
    }
}

pub(crate) fn trim_base(base_url: &str) -> String {
    base_url.trim_end_matches('/').to_string()
}

pub(crate) fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect::<String>() + "…"
}

use std::path::PathBuf;

pub(crate) fn newest_png_after(started: std::time::SystemTime) -> Option<PathBuf> {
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
pub(crate) fn clean_skill_text(stdout: &[u8]) -> String {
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
pub(crate) fn parse_ocr_text(output: &str) -> String {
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

pub(crate) fn temp_path(label: &str, extension: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    std::env::temp_dir().join(format!(
        "dimworld-local-{label}-{}-{nanos}.{extension}",
        std::process::id()
    ))
}

pub(crate) fn command_tail(stdout: &[u8], stderr: &[u8]) -> String {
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

pub(crate) fn strip_ansi(input: &str) -> String {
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

pub(crate) fn parse_generated_image_path(stdout: &[u8]) -> Option<PathBuf> {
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
mod tests;
