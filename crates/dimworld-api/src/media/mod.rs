//! 媒体能力：TTS、翻译、生图。

use super::*;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use dimworld_services::{StreamingAsrEvent, StreamingAsrPort, TranscriptionRequest};
use tokio::io::AsyncWriteExt;

/// 有些 TTS 端口（例如本地技能）只能返回 WAV，不能按请求格式转码。
/// 文件名必须以实际 mime 为准，避免出现 `.mp3` 里装 WAV 的假扩展名。
pub(crate) fn extension_for_mime(mime: &str, fallback: &str) -> String {
    match mime.split(';').next().unwrap_or_default().trim() {
        "audio/wav" | "audio/x-wav" | "audio/wave" => "wav".into(),
        "audio/mpeg" | "audio/mp3" => "mp3".into(),
        "audio/ogg" => "ogg".into(),
        "audio/aac" => "aac".into(),
        "audio/flac" | "audio/x-flac" => "flac".into(),
        "audio/webm" => "webm".into(),
        "audio/mp4" | "audio/m4a" | "audio/x-m4a" => "m4a".into(),
        _ => fallback.to_string(),
    }
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct AsrQuery {
    #[serde(default)]
    language: Option<String>,
}

/// 浏览器录音上传转写。请求体是原始音频字节，Content-Type 决定临时文件后缀；
/// 文件只用于一次本地/远端转写，返回前删除。
pub(crate) async fn asr(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<AsrQuery>,
    headers: axum::http::HeaderMap,
    body: Bytes,
) -> Result<Json<AsrResponse>, ApiError> {
    require_extension(&state, "asr")?;
    if body.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "录音内容为空"));
    }
    if body.len() > 16 * 1024 * 1024 {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "录音不能超过 16 MB",
        ));
    }
    let service = state
        .services
        .transcription
        .as_ref()
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "未配置语音转写服务"))?;
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/octet-stream");
    let ext = extension_for_mime(mime, "webm");
    let dir = state.engine.store.media_dir().join("asr");
    std::fs::create_dir_all(&dir)
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let name = format!("{}.{ext}", uuid::Uuid::new_v4());
    let path = dir.join(&name);
    std::fs::write(&path, &body)
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let language = query
        .language
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("Auto")
        .to_string();
    let result = service
        .transcribe(TranscriptionRequest {
            path: path.clone(),
            language: Some(language.clone()),
        })
        .await;
    let _ = std::fs::remove_file(&path);
    let result = result.map_err(ApiError::from_service)?;
    if result.text.trim().is_empty() {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "没有识别到语音内容",
        ));
    }
    Ok(Json(AsrResponse {
        text: result.text.trim().to_string(),
        language,
        bytes: body.len(),
    }))
}

/// 真流式语音识别：WebSocket 二进制帧是 16 kHz 单声道 s16le PCM，
/// 文本 `end` 表示这一句话结束。服务端把 PCM 直接写进 Windows SAPI
/// 的流式识别进程，并把 PARTIAL/FINAL 事件回推给浏览器。
pub(crate) async fn asr_stream(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<AsrQuery>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    require_extension(&state, "asr")?;
    let service =
        state.services.streaming_asr.clone().ok_or_else(|| {
            ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "未配置流式语音识别服务")
        })?;
    let language = query
        .language
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("Auto")
        .to_string();
    Ok(ws.on_upgrade(move |socket| async move {
        if let Err(error) = stream_asr_socket(socket, service, language).await {
            tracing::warn!(%error, "流式语音识别连接结束");
        }
    }))
}

async fn stream_asr_socket(
    mut socket: WebSocket,
    service: Arc<dyn StreamingAsrPort>,
    language: String,
) -> Result<(), String> {
    let session = service
        .start_stream(&language)
        .await
        .map_err(|error| error.to_string())?;
    let dimworld_services::StreamingAsrSession {
        mut child,
        stdin,
        mut events,
    } = session;
    let mut stdin = Some(stdin);
    let mut received = 0usize;
    tracing::info!("流式 ASR 会话开始");
    loop {
        tokio::select! {
            message = socket.recv() => {
                match message {
                    Some(Ok(Message::Binary(bytes))) => {
                        received += bytes.len();
                        if received > 32 * 1024 * 1024 {
                            send_stream_event(&mut socket, json!({
                                "type": "error",
                                "message": "流式音频超过 32 MB",
                            })).await?;
                            break;
                        }
                        if let Some(pipe) = stdin.as_mut()
                            && let Err(error) = pipe.write_all(&bytes).await
                        {
                            tracing::warn!(%error, "流式 ASR 写入失败");
                            break;
                        }
                    }
                    Some(Ok(Message::Text(text))) if text.as_str() == "end" => {
                        tracing::info!("流式 ASR 收到 end，共 {received} 字节");
                        if let Some(mut pipe) = stdin.take() {
                            // SAPI 需要看到句尾静音才会把最后一个短语定稿。
                            // 客户端在 VAD 判定停顿后立即 end，这里补 1 秒静音再关管道。
                            let _ = pipe.write_all(&[0u8; 32_000]).await;
                            let _ = pipe.flush().await;
                            let _ = pipe.shutdown().await;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => {
                        tracing::info!("流式 ASR 连接关闭，共 {received} 字节");
                        if let Some(mut pipe) = stdin.take() {
                            let _ = pipe.shutdown().await;
                        }
                        break;
                    }
                    Some(Ok(_)) => {}
                    Some(Err(error)) => return Err(error.to_string()),
                }
            }
            event = events.recv() => {
                let Some(event) = event else {
                    tracing::info!("流式 ASR 事件通道结束");
                    break;
                };
                tracing::info!(?event, "流式 ASR 事件");
                let (done, payload) = match event {
                    StreamingAsrEvent::Partial(text) => (false, json!({
                        "type": "partial",
                        "text": text,
                    })),
                    StreamingAsrEvent::Final(text) => (false, json!({
                        "type": "final",
                        "text": text,
                    })),
                    StreamingAsrEvent::Done(error) => (true, json!({
                        "type": "done",
                        "error": error,
                    })),
                };
                send_stream_event(&mut socket, payload).await?;
                if done {
                    break;
                }
            }
        }
    }
    let _ = child.kill().await;
    Ok(())
}

async fn send_stream_event(socket: &mut WebSocket, payload: Value) -> Result<(), String> {
    socket
        .send(Message::Text(payload.to_string().into()))
        .await
        .map_err(|error| error.to_string())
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
    // 不把 format 默认成 mp3：OpenAI TTS 自己会默认 mp3，而 Windows 离线
    // TTS 只产出 WAV。把用户请求的格式原样交给后端，落盘扩展名再按实际
    // 返回的 MIME 修正，避免“请求 mp3、实际 WAV”的假契约。
    let requested_format = request.format.clone().unwrap_or_else(|| "mp3".into());
    let ext: String = requested_format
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
        let name = format!(
            "{}.{}",
            uuid::Uuid::new_v4(),
            dimworld_services::image_extension(&bytes)
        );
        std::fs::write(dir.join(&name), &bytes)
            .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        return Ok(Json(ImageResponse {
            url: Some(format!("media/images/{name}")),
            remote: false,
            backend: image.backend,
            revised_prompt: image.revised_prompt,
        }));
    }
    Ok(Json(ImageResponse {
        url: image.url,
        remote: true,
        backend: image.backend,
        revised_prompt: image.revised_prompt,
    }))
}
