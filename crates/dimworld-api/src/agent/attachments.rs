//! 输入框附件：上传、预览、删除。
//!
//! 文件落在 Agent 工作区内的 `_attachments/<id>/<name>`，因为文件工具的
//! 沙箱以工作区为根：只有放在这里，Agent 才能用相对路径真的读到用户
//! 刚附上的东西。每个附件目录带一份 `meta.json`，删除和预览都按 id 反查
//! 真实文件名，不信任前端回传的路径。

use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

use crate::{ApiError, ApiState};

pub const MAX_ATTACHMENT_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_ATTACHMENTS_PER_RUN: usize = 12;
const ATTACHMENT_ROOT: &str = "_attachments";
const META_FILE: &str = "meta.json";
const MAX_NAME_CHARS: usize = 120;

/// 一个已入库的附件。`path` 是相对 Agent 工作区的路径。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct AttachmentView {
    pub id: String,
    pub name: String,
    pub path: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// `image` / `text` / `pdf` / `audio` / `video` / `file`
    pub kind: String,
}

#[derive(Debug, Deserialize)]
pub struct UploadQuery {
    #[serde(default)]
    pub name: Option<String>,
}

/// 运行请求里只带 id；名字、路径、大小一律由服务端按 id 反查。
#[derive(Debug, Deserialize)]
pub struct AttachmentRefInput {
    #[serde(default)]
    pub id: Option<String>,
}

pub(crate) async fn upload_attachment(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<UploadQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<AttachmentView>, ApiError> {
    if body.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "附件是空的"));
    }
    if body.len() > MAX_ATTACHMENT_BYTES {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!("单个附件最多 {}", human_size(MAX_ATTACHMENT_BYTES as u64)),
        ));
    }
    let raw_name = query.name.unwrap_or_else(|| "attachment.bin".into());
    let name = safe_file_name(&raw_name)?;
    let declared = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| {
            !value.is_empty()
                && value != "application/octet-stream"
                && !value.contains('\n')
                && !value.contains('\r')
        });
    let media_type = declared.or_else(|| guess_media_type(&name));
    let kind = attachment_kind(media_type.as_deref(), &name).to_string();
    let id = uuid::Uuid::new_v4().to_string();
    let dir = attachment_dir(&state, &id)?;
    tokio::fs::create_dir_all(&dir).await.map_err(io_error)?;
    tokio::fs::write(dir.join(&name), &body)
        .await
        .map_err(io_error)?;
    let view = AttachmentView {
        id: id.clone(),
        name: name.clone(),
        path: format!("{ATTACHMENT_ROOT}/{id}/{name}"),
        size: body.len() as u64,
        media_type,
        kind,
    };
    let meta = serde_json::to_vec_pretty(&view)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    tokio::fs::write(dir.join(META_FILE), meta)
        .await
        .map_err(io_error)?;
    Ok(Json(view))
}

pub(crate) async fn delete_attachment(
    State(state): State<Arc<ApiState>>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let dir = attachment_dir(&state, &id)?;
    match tokio::fs::remove_dir_all(&dir).await {
        Ok(()) => Ok(Json(serde_json::json!({ "ok": true }))),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            Ok(Json(serde_json::json!({ "ok": true })))
        }
        Err(err) => Err(io_error(err)),
    }
}

/// 原样回读附件，供输入框里的图片缩略图与“打开文件”预览。
pub(crate) async fn read_attachment(
    State(state): State<Arc<ApiState>>,
    AxumPath(id): AxumPath<String>,
) -> Result<Response, ApiError> {
    let dir = attachment_dir(&state, &id)?;
    let meta = read_meta(&dir).await?;
    let bytes = tokio::fs::read(dir.join(&meta.name))
        .await
        .map_err(io_error)?;
    let content_type = meta
        .media_type
        .clone()
        .unwrap_or_else(|| "application/octet-stream".into());
    let active_content = matches!(
        content_type
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "text/html"
            | "application/xhtml+xml"
            | "image/svg+xml"
            | "text/xml"
            | "application/xml"
            | "text/javascript"
            | "application/javascript"
    );
    let mut response_headers = HeaderMap::new();
    response_headers.insert(
        header::CONTENT_TYPE,
        content_type
            .parse()
            .unwrap_or_else(|_| header::HeaderValue::from_static("application/octet-stream")),
    );
    response_headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("private, max-age=3600"),
    );
    response_headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        header::HeaderValue::from_static("nosniff"),
    );
    if active_content {
        // 上传内容可能带脚本：不要在应用同源里直接渲染，强制当附件下载。
        response_headers.insert(
            header::CONTENT_DISPOSITION,
            header::HeaderValue::from_static("attachment"),
        );
        response_headers.insert(
            header::CONTENT_SECURITY_POLICY,
            header::HeaderValue::from_static("default-src 'none'; sandbox"),
        );
    }
    Ok((response_headers, bytes).into_response())
}

/// 按 id 查已入库的附件；运行开始前用它把前端引用换成真实路径。
pub(crate) async fn lookup_attachment(
    state: &Arc<ApiState>,
    id: &str,
) -> Result<AttachmentView, ApiError> {
    let dir = attachment_dir(state, id)?;
    read_meta(&dir).await
}

/// 把附件清单写进 system，让 Agent 知道文件在哪、该怎么读。
pub(crate) fn attachments_system_block(items: &[AttachmentView]) -> Option<String> {
    if items.is_empty() {
        return None;
    }
    let mut lines = vec![
        "【用户附件】".to_string(),
        format!(
            "本轮用户随消息附上了 {} 个文件，已放进你的工作区。需要内容时，用文件工具按下面的相对路径读取：",
            items.len()
        ),
    ];
    for item in items {
        let kind = match item.kind.as_str() {
            "image" => "图片",
            "text" => "文本",
            "pdf" => "PDF",
            "audio" => "音频",
            "video" => "视频",
            _ => "文件",
        };
        lines.push(format!(
            "- {}（{}，{}）：{}",
            item.name,
            kind,
            human_size(item.size),
            item.path
        ));
    }
    lines.push(
        "图片只有路径、没有像素描述；读不到图时就如实说“已收到图片，路径在…”，不要凭空描述画面内容。"
            .to_string(),
    );
    Some(lines.join("\n"))
}

fn attachment_dir(state: &ApiState, id: &str) -> Result<PathBuf, ApiError> {
    let id = id.trim();
    if !valid_id(id) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "附件 id 不合法"));
    }
    Ok(state.agent_workspace.join(ATTACHMENT_ROOT).join(id))
}

async fn read_meta(dir: &FsPath) -> Result<AttachmentView, ApiError> {
    let raw = tokio::fs::read(dir.join(META_FILE)).await.map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            ApiError::new(StatusCode::NOT_FOUND, "附件不存在或已清理")
        } else {
            io_error(err)
        }
    })?;
    serde_json::from_slice(&raw)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))
}

fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id
            .chars()
            .all(|value| value.is_ascii_hexdigit() || value == '-')
}

/// 文件名只保留末段，去掉控制字符和路径分隔符；中文名照常保留。
fn safe_file_name(raw: &str) -> Result<String, ApiError> {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("attachment.bin")
        .trim();
    let cleaned: String = base
        .chars()
        .filter(|value| !value.is_control() && *value != '\u{0}')
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').trim();
    let mut name = if cleaned.is_empty() {
        "attachment.bin".to_string()
    } else {
        cleaned.to_string()
    };
    if name.chars().count() > MAX_NAME_CHARS {
        let head: String = name.chars().take(MAX_NAME_CHARS).collect();
        name = head;
    }
    if name.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "附件名不能为空"));
    }
    Ok(name)
}

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, ext)| ext.trim().to_ascii_lowercase())
        .unwrap_or_default()
}

fn guess_media_type(name: &str) -> Option<String> {
    let ext = extension(name);
    let value = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "txt" | "log" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "csv" => "text/csv",
        "json" => "application/json",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" | "cjs" => "text/javascript",
        "ts" | "tsx" => "text/plain",
        "rs" | "py" | "go" | "java" | "c" | "h" | "cpp" | "sh" | "toml" | "yaml" | "yml" => {
            "text/plain"
        }
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        _ => return None,
    };
    Some(value.to_string())
}

fn attachment_kind(media_type: Option<&str>, name: &str) -> &'static str {
    if let Some(value) = media_type {
        if value.starts_with("image/") {
            return "image";
        }
        if value == "application/pdf" {
            return "pdf";
        }
        if value.starts_with("audio/") {
            return "audio";
        }
        if value.starts_with("video/") {
            return "video";
        }
        if value.starts_with("text/")
            || value == "application/json"
            || value.ends_with("+json")
            || value.ends_with("+xml")
        {
            return "text";
        }
    }
    let ext = extension(name);
    if matches!(
        ext.as_str(),
        "md" | "markdown"
            | "txt"
            | "log"
            | "csv"
            | "json"
            | "yaml"
            | "yml"
            | "toml"
            | "rs"
            | "py"
            | "ts"
            | "tsx"
            | "js"
            | "html"
            | "css"
            | "sh"
            | "go"
            | "java"
            | "c"
            | "h"
            | "cpp"
    ) {
        return "text";
    }
    if matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg"
    ) {
        return "image";
    }
    "file"
}

fn human_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn io_error(err: std::io::Error) -> ApiError {
    ApiError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("附件读写失败: {err}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_name_strips_paths() {
        assert_eq!(safe_file_name("../../etc/passwd").unwrap(), "passwd");
        assert_eq!(safe_file_name("C:\\temp\\a.md").unwrap(), "a.md");
        assert_eq!(safe_file_name("  ..  ").unwrap(), "attachment.bin");
        assert_eq!(safe_file_name("季度报告.md").unwrap(), "季度报告.md");
    }

    #[test]
    fn ids_must_be_uuid_shaped() {
        assert!(valid_id("8f4b0c7a-1d2e-4b3c-9a0f-1234567890ab"));
        assert!(!valid_id("../x"));
        assert!(!valid_id(""));
        assert!(!valid_id("8f4b0c7a1d2e4b3c9a0f1234567890ab"));
    }

    #[test]
    fn kinds_follow_media_type_and_extension() {
        assert_eq!(attachment_kind(Some("image/png"), "x.bin"), "image");
        assert_eq!(attachment_kind(None, "报告.md"), "text");
        assert_eq!(
            attachment_kind(Some("application/octet-stream"), "a.csv"),
            "text"
        );
        assert_eq!(attachment_kind(None, "a.zip"), "file");
    }

    #[test]
    fn system_block_lists_each_path() {
        let items = vec![AttachmentView {
            id: "id".into(),
            name: "笔记.md".into(),
            path: "_attachments/id/笔记.md".into(),
            size: 2048,
            media_type: Some("text/markdown".into()),
            kind: "text".into(),
        }];
        let block = attachments_system_block(&items).expect("block");
        assert!(block.contains("笔记.md"));
        assert!(block.contains("_attachments/id/笔记.md"));
        assert!(block.contains("2.0 KB"));
        assert!(attachments_system_block(&[]).is_none());
    }
}
