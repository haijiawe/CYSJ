//! 角色表情差分：代码绘制 SVG、本地生图模型重绘、手动上传与持久化。
//!
//! 设计取舍：不引入 ComfyUI/IP-Adapter 这类重依赖，默认用一套确定性的
//! 二次元 chibi SVG 生成器保证「同一角色十张图构图、发型、配色一致」；
//! 需要更精细的立绘时，再走项目已有的 OpenAI 兼容 `/images/generations`
//! 端口重绘单张或多张，结果同样落本地 `media/expressions`。

use super::*;
use dimworld_domain::{
    CharacterCard, CharacterExpressions, EXPRESSION_EMOTIONS, ExpressionAsset, ExpressionPalette,
    expression_label, expression_prompt,
};
use dimworld_services::ImageEditRequest;

const MAX_UPLOAD_BYTES: usize = 8 * 1024 * 1024;
const SVG_SIZE: i32 = 512;

#[derive(Debug, Deserialize, Default)]
pub(crate) struct GenerateExpressionsRequest {
    /// 空数组 = 全部 10 个情绪。
    #[serde(default)]
    pub emotions: Vec<String>,
    /// `svg`（默认）、`image`（文生图）或 `image_edit`（基于参考立绘做表情编辑）。
    #[serde(default)]
    pub engine: String,
    /// 追加给生图模型的风格/服装提示；SVG 分支忽略。
    #[serde(default)]
    pub prompt: String,
    /// image_edit 时作为角色一致性基准的已有表情；为空则用角色主头像。
    #[serde(default)]
    pub reference_emotion: Option<String>,
    /// 可选：本次生成前先落到表情集的配色与发型。
    #[serde(default)]
    pub palette: Option<ExpressionPalette>,
    #[serde(default)]
    pub hair_style: Option<String>,
    /// false 时只补还没有图的情绪。
    #[serde(default)]
    pub overwrite: bool,
}

pub(crate) async fn list_all(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<Vec<CharacterExpressions>>, ApiError> {
    let cards = state
        .engine
        .store
        .list_characters()
        .map_err(ApiError::from_store)?;
    let mut out = Vec::with_capacity(cards.len());
    for card in cards {
        out.push(
            state
                .engine
                .store
                .load_expressions(&card.id)
                .map_err(ApiError::from_store)?,
        );
    }
    Ok(Json(out))
}

pub(crate) async fn get_expressions(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<CharacterExpressions>, ApiError> {
    require_character(&state, &id)?;
    Ok(Json(load_set(&state, &id)?))
}

pub(crate) async fn put_expressions(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(mut body): Json<CharacterExpressions>,
) -> Result<Json<CharacterExpressions>, ApiError> {
    let card = require_character(&state, &id)?;
    let safe = safe_id(&id);
    body.character_id = safe.clone();
    body.style = "anime-chibi".into();
    if !matches!(body.hair_style.as_str(), "bob" | "long" | "twin") {
        body.hair_style = "bob".into();
    }
    body.palette = normalize_palette(body.palette);
    let mut merged = CharacterExpressions::empty(&card.id);
    merged.hair_style = body.hair_style;
    merged.palette = body.palette;
    merged.style = body.style;
    for item in body.items {
        if let Some(asset) = normalize_asset(&safe, item) {
            merged.set_asset(asset);
        }
    }
    merged.updated_at_ms = current_time_ms();
    let saved = state
        .engine
        .store
        .save_expressions(&merged)
        .map_err(ApiError::from_store)?;
    Ok(Json(saved))
}

pub(crate) async fn generate_expressions(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<GenerateExpressionsRequest>,
) -> Result<Json<CharacterExpressions>, ApiError> {
    let card = require_character(&state, &id)?;
    let mut set = load_set(&state, &id)?;
    let mut style_changed = false;
    if let Some(palette) = body.palette.as_ref() {
        let normalized = normalize_palette(palette.clone());
        if normalized != set.palette {
            set.palette = normalized;
            style_changed = true;
        }
    }
    if let Some(style) = body.hair_style.as_deref()
        && matches!(style, "bob" | "long" | "twin")
        && style != set.hair_style
    {
        set.hair_style = style.to_string();
        style_changed = true;
    }
    let engine = match body.engine.trim() {
        "" | "svg" => "svg",
        "image" => "image",
        "image_edit" | "portrait" => "image_edit",
        other => {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("不支持的表情生成引擎：{other}"),
            ));
        }
    };
    let emotions = selected_emotions(&body.emotions)?;
    if engine != "svg" {
        require_extension(&state, "image")?;
        if state.services.image.is_none() {
            return Err(ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "未配置图像服务；先用 SVG 生成，或启动时加 --image-base",
            ));
        }
    }
    let reference = if engine == "image_edit" {
        Some(load_reference_image(
            &state,
            &card,
            &set,
            body.reference_emotion.as_deref(),
        )?)
    } else {
        None
    };
    let mut changed = false;
    for emotion in emotions {
        if !body.overwrite && set.asset(&emotion).is_some() {
            continue;
        }
        let saved = match engine {
            "svg" => {
                let svg = render_svg(&set, &emotion);
                save_asset_bytes(&state, &id, &emotion, "svg", svg.as_bytes())?
            }
            "image_edit" => {
                let (reference_bytes, extension) = reference
                    .as_ref()
                    .expect("image_edit requires reference image");
                let prompt = compose_edit_prompt(&card, &emotion, &body.prompt);
                let bytes =
                    edit_image_bytes(&state, reference_bytes.clone(), extension.clone(), prompt)
                        .await?;
                let ext = image_extension(&bytes)?;
                save_asset_bytes(&state, &id, &emotion, ext, &bytes)?
            }
            _ => {
                let prompt = compose_image_prompt(&card, &set, &emotion, &body.prompt);
                let bytes = generate_image_bytes(&state, prompt).await?;
                let ext = image_extension(&bytes)?;
                save_asset_bytes(&state, &id, &emotion, ext, &bytes)?
            }
        };
        let old_url = set.asset(&emotion).and_then(|asset| asset.url.clone());
        set.set_asset(ExpressionAsset {
            emotion: emotion.clone(),
            label: expression_label(&emotion).into(),
            url: Some(saved),
            source: if engine == "svg" {
                "svg"
            } else if engine == "image_edit" {
                "image_edit"
            } else {
                "image"
            }
            .into(),
            updated_at_ms: current_time_ms(),
        });
        remove_asset_file(&state, &id, old_url.as_deref());
        set.updated_at_ms = current_time_ms();
        state
            .engine
            .store
            .save_expressions(&set)
            .map_err(ApiError::from_store)?;
        changed = true;
    }
    if style_changed && !changed {
        set.updated_at_ms = current_time_ms();
        state
            .engine
            .store
            .save_expressions(&set)
            .map_err(ApiError::from_store)?;
        changed = true;
    }
    if changed {
        set = load_set(&state, &id)?;
    }
    Ok(Json(set))
}

pub(crate) async fn upload_expression(
    State(state): State<Arc<ApiState>>,
    Path((id, emotion)): Path<(String, String)>,
    body: Bytes,
) -> Result<Json<CharacterExpressions>, ApiError> {
    require_character(&state, &id)?;
    validate_emotion(&emotion)?;
    if body.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "上传内容为空"));
    }
    if body.len() > MAX_UPLOAD_BYTES {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "表情图不能超过 8 MB",
        ));
    }
    let ext = image_extension(&body)?;
    let mut set = load_set(&state, &id)?;
    let url = save_asset_bytes(&state, &id, &emotion, ext, &body)?;
    let old_url = set.asset(&emotion).and_then(|asset| asset.url.clone());
    set.set_asset(ExpressionAsset {
        emotion: emotion.clone(),
        label: expression_label(&emotion).into(),
        url: Some(url),
        source: "upload".into(),
        updated_at_ms: current_time_ms(),
    });
    remove_asset_file(&state, &id, old_url.as_deref());
    set.updated_at_ms = current_time_ms();
    let saved = state
        .engine
        .store
        .save_expressions(&set)
        .map_err(ApiError::from_store)?;
    Ok(Json(saved))
}

pub(crate) async fn delete_expression(
    State(state): State<Arc<ApiState>>,
    Path((id, emotion)): Path<(String, String)>,
) -> Result<Json<CharacterExpressions>, ApiError> {
    require_character(&state, &id)?;
    validate_emotion(&emotion)?;
    let mut set = load_set(&state, &id)?;
    let old_url = set.asset(&emotion).and_then(|asset| asset.url.clone());
    set.set_asset(ExpressionAsset {
        emotion: emotion.clone(),
        label: expression_label(&emotion).into(),
        url: None,
        source: String::new(),
        updated_at_ms: current_time_ms(),
    });
    remove_asset_file(&state, &id, old_url.as_deref());
    set.updated_at_ms = current_time_ms();
    let saved = state
        .engine
        .store
        .save_expressions(&set)
        .map_err(ApiError::from_store)?;
    Ok(Json(saved))
}

fn require_character(state: &ApiState, id: &str) -> Result<CharacterCard, ApiError> {
    state
        .engine
        .store
        .load_character(id)
        .map_err(ApiError::from_store)
}

fn load_set(state: &ApiState, id: &str) -> Result<CharacterExpressions, ApiError> {
    state
        .engine
        .store
        .load_expressions(id)
        .map_err(ApiError::from_store)
}

fn normalize_palette(palette: ExpressionPalette) -> ExpressionPalette {
    let fallback = ExpressionPalette::default();
    ExpressionPalette {
        hair: normalize_color(&palette.hair, &fallback.hair),
        eye: normalize_color(&palette.eye, &fallback.eye),
        skin: normalize_color(&palette.skin, &fallback.skin),
        outfit: normalize_color(&palette.outfit, &fallback.outfit),
        accent: normalize_color(&palette.accent, &fallback.accent),
    }
}

fn normalize_color(value: &str, fallback: &str) -> String {
    let value = value.trim().to_ascii_lowercase();
    if value.len() == 7
        && value.starts_with('#')
        && value[1..].chars().all(|c| c.is_ascii_hexdigit())
    {
        value
    } else {
        fallback.to_string()
    }
}

fn normalize_asset(character_id: &str, item: ExpressionAsset) -> Option<ExpressionAsset> {
    if !EXPRESSION_EMOTIONS.contains(&item.emotion.as_str()) {
        return None;
    }
    let url = item.url?;
    let prefix = format!("media/expressions/{character_id}/");
    if !url.starts_with(&prefix)
        || url[prefix.len()..].contains('/')
        || url.contains("..")
        || url.contains('\\')
    {
        return None;
    }
    let source = match item.source.as_str() {
        "svg" | "image" | "image_edit" | "upload" => item.source,
        _ => "upload".into(),
    };
    Some(ExpressionAsset {
        emotion: item.emotion.clone(),
        label: expression_label(&item.emotion).into(),
        url: Some(url),
        source,
        updated_at_ms: item.updated_at_ms,
    })
}

fn selected_emotions(values: &[String]) -> Result<Vec<String>, ApiError> {
    if values.is_empty() {
        return Ok(EXPRESSION_EMOTIONS
            .iter()
            .map(|item| (*item).to_string())
            .collect());
    }
    let mut out = Vec::new();
    for value in values {
        validate_emotion(value)?;
        if !out.iter().any(|item| item == value) {
            out.push(value.clone());
        }
    }
    Ok(out)
}

fn validate_emotion(emotion: &str) -> Result<(), ApiError> {
    if EXPRESSION_EMOTIONS.contains(&emotion) {
        Ok(())
    } else {
        Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            format!("未知表情：{emotion}"),
        ))
    }
}

fn expression_dir(state: &ApiState, character_id: &str) -> PathBuf {
    state
        .engine
        .store
        .media_dir()
        .join("expressions")
        .join(safe_id(character_id))
}

fn save_asset_bytes(
    state: &ApiState,
    character_id: &str,
    emotion: &str,
    ext: &str,
    bytes: &[u8],
) -> Result<String, ApiError> {
    validate_emotion(emotion)?;
    let dir = expression_dir(state, character_id);
    std::fs::create_dir_all(&dir)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    let name = format!(
        "{emotion}-{}.{}",
        &uuid::Uuid::new_v4().simple().to_string()[..8],
        ext
    );
    let path = dir.join(&name);
    std::fs::write(&path, bytes)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    Ok(format!(
        "media/expressions/{}/{name}",
        safe_id(character_id)
    ))
}

fn remove_asset_file(state: &ApiState, character_id: &str, url: Option<&str>) {
    let Some(url) = url else { return };
    let prefix = format!("media/expressions/{}/", safe_id(character_id));
    let Some(name) = url.strip_prefix(&prefix) else {
        return;
    };
    if name.is_empty() || name.contains('/') || name.contains("..") || name.contains('\\') {
        return;
    }
    let path = expression_dir(state, character_id).join(name);
    let _ = std::fs::remove_file(path);
}

async fn generate_image_bytes(state: &ApiState, prompt: String) -> Result<Vec<u8>, ApiError> {
    let service = state
        .services
        .image
        .as_ref()
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "未配置图像服务"))?;
    let request = ImageRequest {
        prompt,
        size: Some("1024x1024".into()),
        model: Some(state.services.image_model.clone()),
        provider: None,
        response_format: Some("b64_json".into()),
    };
    let image = service
        .generate(request)
        .await
        .map_err(ApiError::from_service)?;
    image
        .bytes
        .ok_or_else(|| ApiError::new(StatusCode::BAD_GATEWAY, "图像服务没有返回可落盘的 b64 数据"))
}

async fn edit_image_bytes(
    state: &ApiState,
    image: Vec<u8>,
    extension: String,
    prompt: String,
) -> Result<Vec<u8>, ApiError> {
    let service = state
        .services
        .image
        .as_ref()
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "未配置图像服务"))?;
    let request = ImageEditRequest {
        image,
        extension,
        prompt,
        size: Some("1024x1024".into()),
        model: Some(state.services.image_model.clone()),
        provider: None,
    };
    let image = service
        .edit(request)
        .await
        .map_err(|err| {
            let message = err.to_string();
            if message.contains("不支持图片编辑") {
                ApiError::new(
                    StatusCode::NOT_IMPLEMENTED,
                    "当前图像服务不支持立绘编辑（image.edit）；请改用支持图片编辑的云端/ComfyUI 端点，或上传正式立绘",
                )
            } else {
                ApiError::from_service(err)
            }
        })?;
    image
        .bytes
        .ok_or_else(|| ApiError::new(StatusCode::BAD_GATEWAY, "图像服务没有返回可落盘的 b64 数据"))
}

fn load_reference_image(
    state: &ApiState,
    card: &CharacterCard,
    set: &CharacterExpressions,
    reference_emotion: Option<&str>,
) -> Result<(Vec<u8>, String), ApiError> {
    if let Some(emotion) = reference_emotion
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        validate_emotion(emotion)?;
        let url = set
            .asset(emotion)
            .and_then(|asset| asset.url.as_deref())
            .ok_or_else(|| {
                ApiError::new(
                    StatusCode::BAD_REQUEST,
                    format!("参考表情「{emotion}」还没有图；先生成或上传这张表情"),
                )
            })?;
        let prefix = format!("media/expressions/{}/", safe_id(&card.id));
        let name = url.strip_prefix(&prefix).ok_or_else(|| {
            ApiError::new(StatusCode::BAD_REQUEST, "参考表情路径不在角色表情目录内")
        })?;
        if name.is_empty() || name.contains('/') || name.contains("..") || name.contains('\\') {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "参考表情路径无效"));
        }
        let path = expression_dir(state, &card.id).join(name);
        let bytes = std::fs::read(&path).map_err(|error| {
            ApiError::new(
                StatusCode::NOT_FOUND,
                format!("参考表情文件读取失败：{error}"),
            )
        })?;
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("png")
            .to_string();
        if extension.eq_ignore_ascii_case("svg") {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "参考表情是 SVG 占位图，不能直接做立绘编辑；请先上传正式立绘或用模型生成一张 PNG 基准表情",
            ));
        }
        return Ok((bytes, extension));
    }
    let safe = safe_id(&card.id);
    let avatar = state.engine.store.character_avatar_path(&card.id);
    let card_png = state
        .engine
        .store
        .characters_dir()
        .join(format!("{safe}.png"));
    let bytes = if avatar.exists() {
        std::fs::read(&avatar)
            .map_err(|error| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?
    } else if card_png.exists() {
        std::fs::read(&card_png)
            .map_err(|error| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?
    } else {
        state
            .engine
            .store
            .export_character_png(&card.id)
            .map_err(ApiError::from_store)?
    };
    Ok((bytes, "png".into()))
}

fn compose_edit_prompt(card: &CharacterCard, emotion: &str, extra: &str) -> String {
    let description = clip(&card.description, 400);
    let extra = clip(extra.trim(), 400);
    let mut prompt = format!(
        "Anime character expression portrait, keep the exact same character identity, face shape, \
         hairstyle, hair color, eye color, outfit, framing, lighting and cel-shaded art style as the \
         reference image. Change only the facial expression to match: {}. Character: {}. Description: {}. \
         High quality, clean lineart, consistent character design, no text, no watermark.",
        expression_prompt(emotion),
        if card.name.trim().is_empty() {
            "unnamed character"
        } else {
            card.name.trim()
        },
        if description.is_empty() {
            "not specified"
        } else {
            &description
        },
    );
    if !extra.is_empty() {
        prompt.push_str(" Extra direction: ");
        prompt.push_str(&extra);
    }
    prompt
}

fn compose_image_prompt(
    card: &CharacterCard,
    set: &CharacterExpressions,
    emotion: &str,
    extra: &str,
) -> String {
    let description = clip(&card.description, 500);
    let personality = clip(&card.personality, 260);
    let extra = clip(extra.trim(), 500);
    let mut prompt = format!(
        "masterpiece, best quality, anime character expression icon, chibi bust portrait, \
         centered head and shoulders, clean lineart, cel shading, glossy vivid eyes, \
         consistent character design, no text, no watermark, simple clean background. \
         Character: {}. Description: {}. Personality: {}. Expression: {}. \
         Palette: hair {}, eyes {}, outfit {}, accent {}. Hair style: {}. \
         Japanese 2D anime, expressive face, same character as the reference design.",
        if card.name.trim().is_empty() {
            "unnamed character"
        } else {
            card.name.trim()
        },
        if description.is_empty() {
            "not specified"
        } else {
            &description
        },
        if personality.is_empty() {
            "not specified"
        } else {
            &personality
        },
        expression_prompt(emotion),
        set.palette.hair,
        set.palette.eye,
        set.palette.outfit,
        set.palette.accent,
        set.hair_style,
    );
    if !extra.is_empty() {
        prompt.push_str(" Extra direction: ");
        prompt.push_str(&extra);
    }
    prompt
}

fn clip(text: &str, limit: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= limit {
        text
    } else {
        text.chars().take(limit).collect::<String>() + "…"
    }
}

fn image_extension(bytes: &[u8]) -> Result<&'static str, ApiError> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        return Ok("png");
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Ok("jpg");
    }
    if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Ok("webp");
    }
    Err(ApiError::new(
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "只支持 PNG / JPEG / WebP 表情图",
    ))
}

// ── SVG 绘制 ─────────────────────────────────────────────────────────

/// 代码绘制的 512×512 二次元 chibi 表情。纯本地、确定性、无外部字体/图片。
pub(crate) fn render_svg(set: &CharacterExpressions, emotion: &str) -> String {
    let p = &set.palette;
    let dark = "rgb(53,42,51)";
    let skin_shadow = "rgb(239,198,184)";
    let hair_shadow = "rgb(0,0,0)";
    let blush = matches!(emotion, "shy" | "laugh");
    let back_hair = hair_back(&set.hair_style, &p.hair);
    let (left_eye, right_eye) = eyes(emotion, p);
    let (left_brow, right_brow) = brows(emotion, dark);
    let mouth = mouth(emotion, dark);
    let extras = extras(emotion, p);
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{SVG_SIZE}" height="{SVG_SIZE}" viewBox="0 0 {SVG_SIZE} {SVG_SIZE}" role="img" aria-label="{label}">
  <g stroke-linecap="round" stroke-linejoin="round">
    {back_hair}
    <path d="M94 512 C98 430 148 390 208 378 L304 378 C364 390 414 430 418 512 Z" fill="{outfit}"/>
    <path d="M208 378 L256 438 L304 378 C286 404 226 404 208 378 Z" fill="{skin_shadow}"/>
    <rect x="230" y="322" width="52" height="78" rx="24" fill="{skin}"/>
    <ellipse cx="256" cy="242" rx="128" ry="138" fill="{skin}"/>
    <ellipse cx="130" cy="250" rx="18" ry="24" fill="{skin}"/>
    <ellipse cx="382" cy="250" rx="18" ry="24" fill="{skin}"/>
    <path d="M124 214 C126 118 188 76 256 76 C324 76 386 118 388 214 C360 170 334 154 306 146 C292 186 276 206 260 216 C242 184 222 160 202 148 C184 180 158 202 124 214 Z" fill="{hair}"/>
    <path d="M128 200 C118 256 120 314 140 354 C114 334 102 294 104 238 Z" fill="{hair}"/>
    <path d="M384 200 C394 256 392 314 372 354 C398 334 410 294 408 238 Z" fill="{hair}"/>
    <path d="M150 118 C190 84 236 74 256 74 C226 96 202 126 190 160 C172 146 158 134 150 118 Z" fill="{hair_shadow}" opacity=".13"/>
    <path d="M358 118 C322 84 278 74 256 74 C286 96 310 126 322 160 C338 146 350 134 358 118 Z" fill="{hair_shadow}" opacity=".10"/>
    {left_brow}
    {right_brow}
    {left_eye}
    {right_eye}
    <path d="M256 272 Q250 282 258 286" fill="none" stroke="{skin_shadow}" stroke-width="5"/>
    {blush}
    {mouth}
    {extras}
  </g>
</svg>"##,
        label = expression_label(emotion),
        outfit = p.outfit,
        skin = p.skin,
        skin_shadow = skin_shadow,
        hair = p.hair,
        hair_shadow = hair_shadow,
        blush = if blush {
            format!(
                r#"<ellipse cx="166" cy="292" rx="24" ry="10" fill="{}" opacity=".38"/><ellipse cx="346" cy="292" rx="24" ry="10" fill="{}" opacity=".38"/>"#,
                p.accent, p.accent
            )
        } else {
            String::new()
        },
    )
}

fn hair_back(style: &str, color: &str) -> String {
    match style {
        "long" => format!(
            r#"<path d="M112 252 C104 138 170 66 256 66 C342 66 408 138 400 252 L432 474 C398 456 372 430 360 398 L352 252 C330 190 292 156 256 156 C220 156 182 190 160 252 L152 398 C140 430 114 456 80 474 Z" fill="{color}"/>"#
        ),
        "twin" => format!(
            r#"<path d="M118 254 C110 142 174 70 256 70 C338 70 402 142 394 254 L386 352 C360 322 344 292 340 258 L172 258 C168 292 152 322 126 352 Z" fill="{color}"/>
  <ellipse cx="100" cy="318" rx="42" ry="108" fill="{color}" transform="rotate(-16 100 318)"/>
  <ellipse cx="412" cy="318" rx="42" ry="108" fill="{color}" transform="rotate(16 412 318)"/>
  <path d="M88 236 C96 286 98 344 90 400" fill="none" stroke="rgb(0,0,0)" stroke-width="8" opacity=".08"/>
  <path d="M424 236 C416 286 414 344 422 400" fill="none" stroke="rgb(0,0,0)" stroke-width="8" opacity=".08"/>"#
        ),
        _ => format!(
            r#"<path d="M116 254 C108 140 174 68 256 68 C338 68 404 140 396 254 L406 382 C380 360 360 334 352 304 L344 250 C322 190 290 160 256 160 C222 160 190 190 168 250 L160 304 C152 334 132 360 106 382 Z" fill="{color}"/>"#
        ),
    }
}

fn eyes(emotion: &str, p: &ExpressionPalette) -> (String, String) {
    match emotion {
        "smile" => (closed_eye(202, 250, true), closed_eye(310, 250, true)),
        "laugh" => (closed_eye(202, 252, true), closed_eye(310, 252, true)),
        "sleepy" => (closed_eye(202, 250, false), closed_eye(310, 250, false)),
        "shy" => (
            open_eye(202, 252, p, -12, 6, 0.9),
            open_eye(310, 252, p, -12, 6, 0.9),
        ),
        "sad" => (
            open_eye(202, 252, p, 0, 8, 0.96),
            open_eye(310, 252, p, 0, 8, 0.96),
        ),
        "angry" => (
            open_eye(202, 250, p, 0, 0, 0.9),
            open_eye(310, 250, p, 0, 0, 0.9),
        ),
        "surprised" => (
            open_eye(202, 248, p, 0, -2, 1.08),
            open_eye(310, 248, p, 0, -2, 1.08),
        ),
        "thinking" => (
            open_eye(202, 252, p, -10, -8, 0.92),
            open_eye(310, 252, p, 8, -8, 0.92),
        ),
        "smug" => (half_lidded_eye(202, 250, p), half_lidded_eye(310, 250, p)),
        _ => (
            open_eye(202, 250, p, 0, 0, 1.0),
            open_eye(310, 250, p, 0, 0, 1.0),
        ),
    }
}

fn open_eye(
    cx: i32,
    cy: i32,
    p: &ExpressionPalette,
    pupil_dx: i32,
    pupil_dy: i32,
    scale: f32,
) -> String {
    let rx = (35.0 * scale) as i32;
    let ry = (43.0 * scale) as i32;
    let iris_rx = (23.0 * scale) as i32;
    let iris_ry = (30.0 * scale) as i32;
    format!(
        r#"<g>
      <ellipse cx="{cx}" cy="{cy}" rx="{rx}" ry="{ry}" fill="rgb(255,250,247)"/>
      <ellipse cx="{}" cy="{}" rx="{iris_rx}" ry="{iris_ry}" fill="{}"/>
      <ellipse cx="{}" cy="{}" rx="{}" ry="{}" fill="rgb(35,32,44)"/>
      <circle cx="{}" cy="{}" r="{}" fill="rgb(255,255,255)" opacity=".9"/>
      <circle cx="{}" cy="{}" r="{}" fill="rgb(255,255,255)" opacity=".55"/>
      <path d="M{} {} Q{} {} {} {}" fill="none" stroke="rgb(58,43,50)" stroke-width="7"/>
    </g>"#,
        cx + pupil_dx,
        cy + pupil_dy,
        p.eye,
        cx + pupil_dx,
        cy + pupil_dy + 2,
        (9.0 * scale) as i32,
        (16.0 * scale) as i32,
        cx + pupil_dx - 8,
        cy + pupil_dy - 8,
        (7.0 * scale).max(3.0) as i32,
        cx + pupil_dx + 7,
        cy + pupil_dy + 8,
        (4.0 * scale).max(2.0) as i32,
        cx - rx,
        cy - ry / 3,
        cx,
        cy - ry - 2,
        cx + rx,
        cy - ry / 3,
    )
}

fn half_lidded_eye(cx: i32, cy: i32, p: &ExpressionPalette) -> String {
    let left = cx - 36;
    let right = cx + 36;
    let top = cy - 4;
    let eye_cy = cy + 2;
    format!(
        r##"<g>
      <path d="M{left} {top} Q{cx} {top_curve} {right} {top} Q{cx} {bottom_curve} {left} {top} Z" fill="rgb(255,250,247)"/>
      <ellipse cx="{cx}" cy="{eye_cy}" rx="20" ry="22" fill="{eye}"/>
      <ellipse cx="{cx}" cy="{eye_cy}" rx="8" ry="13" fill="rgb(35,32,44)"/>
      <circle cx="{highlight_x}" cy="{highlight_y}" r="4" fill="rgb(255,255,255)" opacity=".85"/>
      <path d="M{left} {top} Q{cx} {lid_curve} {right} {top}" fill="none" stroke="rgb(58,43,50)" stroke-width="7"/>
    </g>"##,
        top_curve = cy - 24,
        bottom_curve = cy + 24,
        eye = p.eye,
        highlight_x = cx - 7,
        highlight_y = cy - 4,
        lid_curve = cy - 27,
    )
}

fn closed_eye(cx: i32, cy: i32, happy: bool) -> String {
    let control_y = if happy { cy - 28 } else { cy + 28 };
    format!(
        r#"<path d="M{} {cy} Q{cx} {control_y} {} {cy}" fill="none" stroke="rgb(58,43,50)" stroke-width="8"/>"#,
        cx - 36,
        cx + 36
    )
}

fn brows(emotion: &str, dark: &str) -> (String, String) {
    match emotion {
        "angry" => (
            format!(
                r#"<path d="M164 198 L236 218" fill="none" stroke="{dark}" stroke-width="9"/>"#
            ),
            format!(
                r#"<path d="M348 198 L276 218" fill="none" stroke="{dark}" stroke-width="9"/>"#
            ),
        ),
        "sad" => (
            format!(
                r#"<path d="M166 212 Q202 194 236 208" fill="none" stroke="{dark}" stroke-width="8"/>"#
            ),
            format!(
                r#"<path d="M346 212 Q310 194 276 208" fill="none" stroke="{dark}" stroke-width="8"/>"#
            ),
        ),
        "surprised" => (
            format!(
                r#"<path d="M166 192 Q202 174 236 192" fill="none" stroke="{dark}" stroke-width="8"/>"#
            ),
            format!(
                r#"<path d="M346 192 Q310 174 276 192" fill="none" stroke="{dark}" stroke-width="8"/>"#
            ),
        ),
        "thinking" => (
            format!(
                r#"<path d="M166 202 Q202 188 236 200" fill="none" stroke="{dark}" stroke-width="8"/>"#
            ),
            format!(
                r#"<path d="M346 208 Q310 196 276 204" fill="none" stroke="{dark}" stroke-width="6"/>"#
            ),
        ),
        "smug" => (
            format!(
                r#"<path d="M166 204 Q202 194 236 204" fill="none" stroke="{dark}" stroke-width="8"/>"#
            ),
            format!(
                r#"<path d="M346 198 Q310 186 276 200" fill="none" stroke="{dark}" stroke-width="8"/>"#
            ),
        ),
        _ => (
            format!(
                r#"<path d="M166 204 Q202 192 236 204" fill="none" stroke="{dark}" stroke-width="8"/>"#
            ),
            format!(
                r#"<path d="M346 204 Q310 192 276 204" fill="none" stroke="{dark}" stroke-width="8"/>"#
            ),
        ),
    }
}

fn mouth(emotion: &str, dark: &str) -> String {
    match emotion {
        "smile" => format!(
            r#"<path d="M230 304 Q256 336 282 304" fill="none" stroke="{dark}" stroke-width="7"/>"#
        ),
        "laugh" => format!(
            r#"<path d="M226 300 Q256 354 286 300 Q256 318 226 300 Z" fill="rgb(125,48,64)" stroke="{dark}" stroke-width="5"/><path d="M242 326 Q256 338 270 326" fill="none" stroke="rgb(255,154,168)" stroke-width="6"/>"#
        ),
        "shy" => format!(
            r#"<path d="M240 312 Q248 306 256 312 T272 312" fill="none" stroke="{dark}" stroke-width="6"/>"#
        ),
        "sad" => format!(
            r#"<path d="M238 322 Q256 306 274 322" fill="none" stroke="{dark}" stroke-width="7"/>"#
        ),
        "angry" => format!(
            r#"<path d="M234 322 Q256 302 278 322" fill="none" stroke="{dark}" stroke-width="8"/>"#
        ),
        "surprised" => format!(
            r#"<ellipse cx="256" cy="316" rx="15" ry="21" fill="rgb(110,42,56)" stroke="{dark}" stroke-width="5"/>"#
        ),
        "thinking" => format!(
            r#"<path d="M244 312 Q256 320 270 306" fill="none" stroke="{dark}" stroke-width="6"/>"#
        ),
        "sleepy" => format!(
            r#"<ellipse cx="256" cy="314" rx="11" ry="9" fill="rgb(110,42,56)" stroke="{dark}" stroke-width="4"/>"#
        ),
        "smug" => format!(
            r#"<path d="M236 310 Q258 326 280 302" fill="none" stroke="{dark}" stroke-width="7"/>"#
        ),
        _ => format!(
            r#"<path d="M240 312 Q256 318 272 312" fill="none" stroke="{dark}" stroke-width="6"/>"#
        ),
    }
}

fn extras(emotion: &str, p: &ExpressionPalette) -> String {
    match emotion {
        "sad" => r#"<path d="M218 286 C212 306 210 326 218 338" fill="none" stroke="rgb(117,200,255)" stroke-width="9" opacity=".85"/><ellipse cx="218" cy="342" rx="8" ry="12" fill="rgb(117,200,255)" opacity=".85"/>"#.to_string(),
        "angry" => format!(
            r#"<path d="M370 162 L392 184 M392 162 L370 184" stroke="{accent}" stroke-width="9"/>"#,
            accent = p.accent
        ),
        "surprised" => r#"<path d="M388 176 C388 190 380 198 374 204 C386 204 398 198 398 188 C398 182 394 178 388 176 Z" fill="rgb(142,216,255)" opacity=".9"/>"#.to_string(),
        "sleepy" => r#"<path d="M366 160 L398 160 L366 194 L398 194" fill="none" stroke="rgb(159,184,216)" stroke-width="8"/><path d="M386 120 L410 120 L386 146 L410 146" fill="none" stroke="rgb(159,184,216)" stroke-width="5" opacity=".7"/>"#.to_string(),
        "thinking" => r#"<circle cx="350" cy="156" r="7" fill="rgb(200,184,216)"/><circle cx="372" cy="140" r="5" fill="rgb(200,184,216)"/><circle cx="390" cy="126" r="3" fill="rgb(200,184,216)"/>"#.to_string(),
        "shy" => format!(
            r#"<path d="M126 300 Q108 292 104 306 Q116 310 126 300" fill="{accent}" opacity=".55"/><path d="M386 300 Q404 292 408 306 Q396 310 386 300" fill="{accent}" opacity=".55"/>"#,
            accent = p.accent
        ),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> CharacterExpressions {
        CharacterExpressions::empty("lyra")
    }

    #[test]
    fn every_emotion_renders_a_complete_svg() {
        for emotion in EXPRESSION_EMOTIONS {
            let svg = render_svg(&sample(), emotion);
            assert!(svg.starts_with("<svg"), "{emotion}");
            assert!(svg.ends_with("</svg>"), "{emotion}");
            assert!(svg.contains("viewBox=\"0 0 512 512\""), "{emotion}");
            assert!(!svg.contains("<image"), "{emotion} 不应依赖外部图片");
            assert!(!svg.contains("href=\"http"), "{emotion} 不应依赖外部资源");
        }
    }

    #[test]
    fn expressions_are_visually_distinct() {
        let mut seen = std::collections::HashSet::new();
        for emotion in EXPRESSION_EMOTIONS {
            let svg = render_svg(&sample(), emotion);
            assert!(seen.insert(svg), "{emotion} 与其它表情完全相同");
        }
    }

    #[test]
    fn palettes_are_stable_and_valid_hex() {
        let a = ExpressionPalette::for_seed("lyra");
        let b = ExpressionPalette::for_seed("lyra");
        assert_eq!(a, b);
        for value in [&a.hair, &a.eye, &a.skin, &a.outfit, &a.accent] {
            assert!(normalize_color(value, "rgb(1,2,3)") == *value);
        }
        assert_eq!(
            normalize_color("red", "rgb(255,255,255)"),
            "rgb(255,255,255)"
        );
        assert_eq!(normalize_color("#ABCDEF", "rgb(255,255,255)"), "#abcdef");
    }

    #[test]
    fn image_prompt_contains_character_and_expression() {
        let card = CharacterCard {
            name: "Lyra".into(),
            description: "银发精灵弓手".into(),
            ..Default::default()
        };
        let prompt = compose_image_prompt(&card, &sample(), "shy", "white background");
        assert!(prompt.contains("Lyra"));
        assert!(prompt.contains("银发精灵弓手"));
        assert!(prompt.contains("shy expression"));
        assert!(prompt.contains("white background"));
    }

    #[test]
    fn image_bytes_must_have_a_known_signature() {
        assert!(image_extension(b"not an image").is_err());
        assert_eq!(
            image_extension(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1]).unwrap(),
            "png"
        );
        assert_eq!(image_extension(&[0xff, 0xd8, 0xff, 1]).unwrap(), "jpg");
    }
}
