//! 媒体能力：TTS、翻译、生图。

use super::*;

/// 有些 TTS 端口（例如本地技能）只能返回 WAV，不能按请求格式转码。
/// 文件名必须以实际 mime 为准，避免出现 `.mp3` 里装 WAV 的假扩展名。
pub(crate) fn extension_for_mime(mime: &str, fallback: &str) -> String {
    match mime.split(';').next().unwrap_or_default().trim() {
        "audio/wav" | "audio/x-wav" | "audio/wave" => "wav".into(),
        "audio/mpeg" | "audio/mp3" => "mp3".into(),
        "audio/ogg" => "ogg".into(),
        "audio/aac" => "aac".into(),
        "audio/flac" | "audio/x-flac" => "flac".into(),
        _ => fallback.to_string(),
    }
}

pub(crate) async fn tts(
    State(state): State<Arc<ApiState>>,
    Json(mut request): Json<TtsRequest>,
) -> Result<Json<TtsResponse>, ApiError> {
    require_extension(&state, "tts")?;
    if request.text.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "TTS 文本不能为空"));
    }
    let service = state
        .services
        .tts
        .as_ref()
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "未配置 TTS 服务"))?;
    if request.voice.is_none() {
        request.voice = Some(state.services.tts_voice.clone());
    }
    let format = request.format.clone().unwrap_or_else(|| "mp3".into());
    let ext: String = format
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    if ext.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "TTS 格式非法"));
    }
    let audio = service
        .synthesize(request)
        .await
        .map_err(ApiError::from_service)?;
    let ext = extension_for_mime(&audio.mime, &ext);
    let dir = state.engine.store.media_dir().join("tts");
    std::fs::create_dir_all(&dir)
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let name = format!("{}.{ext}", uuid::Uuid::new_v4());
    std::fs::write(dir.join(&name), &audio.bytes)
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(TtsResponse {
        url: format!("media/tts/{name}"),
        mime: audio.mime,
        bytes: audio.bytes.len(),
    }))
}

#[derive(Debug, Deserialize)]
pub(crate) struct TranslateBody {
    text: String,
    #[serde(default)]
    target_language: String,
}

pub(crate) async fn translate(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<TranslateBody>,
) -> Result<Json<TranslateResponse>, ApiError> {
    require_extension(&state, "translate")?;
    let translated = state
        .engine
        .translate(&body.text, &body.target_language)
        .await
        .map_err(ApiError::from_engine)?;
    Ok(Json(TranslateResponse {
        text: translated,
        target_language: if body.target_language.trim().is_empty() {
            "简体中文".to_string()
        } else {
            body.target_language.trim().to_string()
        },
    }))
}

pub(crate) async fn generate_image(
    State(state): State<Arc<ApiState>>,
    Json(mut request): Json<ImageRequest>,
) -> Result<Json<ImageResponse>, ApiError> {
    require_extension(&state, "image")?;
    if request.prompt.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "图像提示词不能为空"));
    }
    let service = state
        .services
        .image
        .as_ref()
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "未配置图像服务"))?;
    if request.model.is_none() {
        request.model = Some(state.services.image_model.clone());
    }
    request.response_format = Some("b64_json".into());
    let image = service
        .generate(request)
        .await
        .map_err(ApiError::from_service)?;
    if let Some(bytes) = image.bytes {
        let dir = state.engine.store.media_dir().join("images");
        std::fs::create_dir_all(&dir)
            .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let name = format!("{}.png", uuid::Uuid::new_v4());
        std::fs::write(dir.join(&name), &bytes)
            .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        return Ok(Json(ImageResponse {
            url: Some(format!("media/images/{name}")),
            remote: false,
            revised_prompt: image.revised_prompt,
        }));
    }
    Ok(Json(ImageResponse {
        url: image.url,
        remote: true,
        revised_prompt: image.revised_prompt,
    }))
}
