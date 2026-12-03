//! 用户侧的可配置素材：快捷回复、正则规则、persona、预设。

use super::*;

pub(crate) async fn list_quick_replies(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<Vec<QuickReply>>, ApiError> {
    require_extension(&state, "quick-replies")?;
    let items = state
        .engine
        .store
        .load_quick_replies()
        .map_err(ApiError::from_store)?;
    Ok(Json(items))
}

pub(crate) async fn save_quick_replies(
    State(state): State<Arc<ApiState>>,
    Json(items): Json<Vec<QuickReply>>,
) -> Result<Json<CountResponse>, ApiError> {
    require_extension(&state, "quick-replies")?;
    if items.len() > 100 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "快捷回复最多 100 条",
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for item in &items {
        if item.label.trim().is_empty() || item.message.trim().is_empty() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "快捷回复的标题和内容不能为空",
            ));
        }
        if item.id.trim().is_empty() {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "快捷回复缺少 id"));
        }
        if !seen.insert(item.id.as_str()) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("快捷回复 id 重复: {}", item.id),
            ));
        }
    }
    state
        .engine
        .store
        .save_quick_replies(&items)
        .map_err(ApiError::from_store)?;
    Ok(Json(CountResponse {
        ok: true,
        count: items.len(),
    }))
}

pub(crate) async fn list_regex_rules(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<Vec<RegexRule>>, ApiError> {
    require_extension(&state, "regex")?;
    let items = state
        .engine
        .store
        .load_regex_rules()
        .map_err(ApiError::from_store)?;
    Ok(Json(items))
}

pub(crate) async fn save_regex_rules(
    State(state): State<Arc<ApiState>>,
    Json(items): Json<Vec<RegexRule>>,
) -> Result<Json<CountResponse>, ApiError> {
    require_extension(&state, "regex")?;
    if items.len() > 200 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "正则规则最多 200 条",
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for item in &items {
        if item.id.trim().is_empty() || item.name.trim().is_empty() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "正则规则缺少 id 或名称",
            ));
        }
        if !seen.insert(item.id.as_str()) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("正则规则 id 重复: {}", item.id),
            ));
        }
        if item.pattern.chars().count() > 2000 || item.replacement.chars().count() > 2000 {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "正则或替换文本不能超过 2000 字符",
            ));
        }
        if item.pattern.is_empty() {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "正则不能为空"));
        }
        validate_regex(&item.pattern).map_err(|err| ApiError::new(StatusCode::BAD_REQUEST, err))?;
    }
    state
        .engine
        .store
        .save_regex_rules(&items)
        .map_err(ApiError::from_store)?;
    Ok(Json(CountResponse {
        ok: true,
        count: items.len(),
    }))
}

// ---------------------------------------------------------------------------
// Persona
// ---------------------------------------------------------------------------

pub(crate) async fn list_personas(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<Vec<Persona>>, ApiError> {
    let items = state
        .engine
        .store
        .load_personas()
        .map_err(ApiError::from_store)?;
    Ok(Json(items))
}

pub(crate) async fn save_personas(
    State(state): State<Arc<ApiState>>,
    Json(items): Json<Vec<Persona>>,
) -> Result<Json<CountResponse>, ApiError> {
    if items.len() > 20 {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Persona 最多 20 个"));
    }
    let mut seen = std::collections::HashSet::new();
    for item in &items {
        if item.id.trim().is_empty() || item.name.trim().is_empty() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "Persona 缺少 id 或名称",
            ));
        }
        if !seen.insert(item.id.as_str()) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("Persona id 重复: {}", item.id),
            ));
        }
        if item.description.chars().count() > 4000 {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "Persona 描述不能超过 4000 字符",
            ));
        }
    }
    state
        .engine
        .store
        .save_personas(&items)
        .map_err(ApiError::from_store)?;
    Ok(Json(CountResponse {
        ok: true,
        count: items.len(),
    }))
}

// ---------------------------------------------------------------------------
// 预设
// ---------------------------------------------------------------------------

pub(crate) async fn list_presets(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    let names = state
        .engine
        .store
        .list_presets()
        .map_err(ApiError::from_store)?;
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        let preset = state
            .engine
            .store
            .load_preset(&name)
            .map_err(ApiError::from_store)?;
        out.push(json!({
            "name": name,
            "temperature": preset.temperature,
            "top_p": preset.top_p,
            "max_context": preset.max_context,
            "max_tokens": preset.max_tokens,
        }));
    }
    Ok(Json(out))
}

pub(crate) async fn get_preset(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
) -> Result<Json<GenerationPreset>, ApiError> {
    let preset = state
        .engine
        .store
        .load_preset(&name)
        .map_err(ApiError::from_store)?;
    Ok(Json(preset))
}

#[derive(Debug, Deserialize)]
pub(crate) struct PresetCreate {
    name: String,
    preset: GenerationPreset,
}

pub(crate) async fn create_preset(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<PresetCreate>,
) -> Result<Json<PresetSavedResponse>, ApiError> {
    if body.name.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "预设名不能为空"));
    }
    // 新建不该悄悄覆盖同名预设：名字里的符号会被 safe_id 去掉，
    // 「我的预设!」和「我的预设」会落到同一个文件。PUT 才是覆盖语义。
    if state.engine.store.preset_exists(&body.name) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            format!(
                "预设「{}」已存在（名称里的符号落盘时会被去掉），换个名字或直接保存",
                safe_id(&body.name)
            ),
        ));
    }
    state
        .engine
        .store
        .save_preset(&body.name, &body.preset)
        .map_err(ApiError::from_store)?;
    Ok(Json(PresetSavedResponse {
        ok: true,
        name: safe_id(&body.name),
        preset: body.preset,
    }))
}

#[derive(Debug, Deserialize)]
pub(crate) struct PresetImport {
    #[serde(default)]
    name: String,
    /// context/instruct/sysprompt/openai/textgen 原始 JSON，或本项目完整预设。
    data: serde_json::Value,
}

pub(crate) async fn import_preset(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<PresetImport>,
) -> Result<Json<PresetSavedResponse>, ApiError> {
    let data = &body.data;
    if !data.is_object() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "预设 JSON 必须是对象",
        ));
    }
    let name = if body.name.trim().is_empty() {
        data.get("name")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or("导入预设")
            .to_string()
    } else {
        body.name.clone()
    };
    let preset: GenerationPreset = serde_json::from_value(data.clone()).map_err(|err| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            format!("预设 JSON 不符合当前格式：{err}"),
        )
    })?;
    state
        .engine
        .store
        .save_preset(&name, &preset)
        .map_err(ApiError::from_store)?;
    Ok(Json(PresetSavedResponse {
        ok: true,
        name: safe_id(&name),
        preset,
    }))
}

pub(crate) async fn save_preset(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
    Json(preset): Json<GenerationPreset>,
) -> Result<Json<GenerationPreset>, ApiError> {
    state
        .engine
        .store
        .save_preset(&name, &preset)
        .map_err(ApiError::from_store)?;
    Ok(Json(preset))
}

pub(crate) async fn delete_preset(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    state
        .engine
        .store
        .delete_preset(&name)
        .map_err(ApiError::from_store)?;
    Ok(Json(OkResponse::default()))
}
