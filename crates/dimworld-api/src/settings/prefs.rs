//! 用户侧的可配置素材：快捷回复、正则规则、persona。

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
