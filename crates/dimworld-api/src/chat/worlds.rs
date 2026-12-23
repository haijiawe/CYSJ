//! 世界书读写、列表与导出，以及群聊导出。

use super::*;

pub(crate) async fn get_world(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
) -> Result<Json<WorldInfoBook>, ApiError> {
    let book = state
        .engine
        .store
        .load_world(&name)
        .map_err(ApiError::from_store)?;
    Ok(Json(book))
}

pub(crate) async fn create_world(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
    Json(book): Json<WorldInfoBook>,
) -> Result<Json<WorldCreatedResponse>, ApiError> {
    // 同预设：POST 是新建，撞名要报错；PUT 才是覆盖。
    if state.engine.store.world_exists(&name) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            format!(
                "世界书「{}」已存在（名称里的符号落盘时会被去掉），换个名字或直接保存",
                safe_id(&name)
            ),
        ));
    }
    state
        .engine
        .store
        .save_world(&name, &book)
        .map_err(ApiError::from_store)?;
    Ok(Json(WorldCreatedResponse {
        ok: true,
        name: safe_id(&name),
        entries: book.entries.len(),
    }))
}

pub(crate) async fn save_world(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
    Json(book): Json<WorldInfoBook>,
) -> Result<Json<WorldSavedResponse>, ApiError> {
    state
        .engine
        .store
        .save_world(&name, &book)
        .map_err(ApiError::from_store)?;
    Ok(Json(WorldSavedResponse {
        ok: true,
        entries: book.entries.len(),
    }))
}

pub(crate) async fn delete_world(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    state
        .engine
        .store
        .delete_world(&name)
        .map_err(ApiError::from_store)?;
    state
        .engine
        .store
        .delete_world_memory(&name)
        .map_err(ApiError::from_store)?;
    Ok(Json(OkResponse::default()))
}

pub(crate) async fn export_world(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
) -> Result<Response, ApiError> {
    let book = state
        .engine
        .store
        .load_world(&name)
        .map_err(ApiError::from_store)?;
    let bytes = serde_json::to_vec_pretty(&book)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    Ok((
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        bytes,
    )
        .into_response())
}

pub(crate) async fn export_group(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let group = state
        .engine
        .store
        .load_group(&id)
        .map_err(ApiError::from_store)?;
    let value = serde_json::to_value(&group)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    let bytes = serde_json::to_vec_pretty(&value)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    Ok((
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        bytes,
    )
        .into_response())
}

pub(crate) async fn list_worlds(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(state.engine.store.worlds_dir())
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    {
        let path = entry
            .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
            .path();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        {
            let (entries, profile) = state
                .engine
                .store
                .load_world(stem)
                .map(|book| (book.entries.len(), book.profile))
                .unwrap_or_default();
            out.push(json!({
                "name": stem,
                "entries": entries,
                "genre": profile.genre,
                "summary": profile.summary,
                "era": profile.era,
                "tone": profile.tone,
                "tags": profile.tags,
                "custom_fields": profile.custom_fields,
            }));
        }
    }
    out.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(Json(out))
}
