//! 角色与会话的导入导出接口。

use super::*;

pub(crate) async fn import_character(
    State(state): State<Arc<ApiState>>,
    body: Bytes,
) -> Result<Json<ImportResponse>, ApiError> {
    if body.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "请求体为空"));
    }
    let card = state
        .engine
        .store
        .import_png(&body, None)
        .map_err(ApiError::from_store)?;
    Ok(Json(ImportResponse {
        id: card.id,
        name: card.name,
    }))
}

/// 批量导入角色 JSON（支持单张、数组或 `{"characters":[...]}`）。
/// 角色卡 V2/V3 结构；同名卡按名称生成 id，已有同 id 会覆盖。
pub(crate) async fn import_character_json(
    State(state): State<Arc<ApiState>>,
    Json(value): Json<serde_json::Value>,
) -> Result<Json<CharacterImportResponse>, ApiError> {
    let values: Vec<serde_json::Value> =
        if let Some(list) = value.get("characters").and_then(|v| v.as_array()) {
            list.clone()
        } else if let Some(list) = value.as_array() {
            list.clone()
        } else {
            vec![value]
        };
    if values.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "没有可导入的角色"));
    }
    let mut imported: Vec<ImportResponse> = Vec::new();
    for item in values {
        let card = CharacterCard::from_card_json(&item);
        if card.name.trim().is_empty() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "角色卡缺少 name/data.name",
            ));
        }
        let saved = state
            .engine
            .store
            .save_character_json(&card)
            .map_err(ApiError::from_store)?;
        imported.push(ImportResponse {
            id: saved.id,
            name: saved.name,
        });
    }
    Ok(Json(CharacterImportResponse {
        count: imported.len(),
        imported,
    }))
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct ExportQuery {
    format: Option<String>,
}

pub(crate) async fn export_character(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Query(query): Query<ExportQuery>,
) -> Result<Response, ApiError> {
    if query.format.as_deref() == Some("png") {
        let bytes = state
            .engine
            .store
            .export_character_png(&id)
            .map_err(ApiError::from_store)?;
        return Ok(([(header::CONTENT_TYPE, "image/png")], bytes).into_response());
    }
    let card = state
        .engine
        .store
        .load_character(&id)
        .map_err(ApiError::from_store)?;
    let bytes = serde_json::to_vec_pretty(&card.to_card_json())
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    Ok((
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        bytes,
    )
        .into_response())
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct ImportQuery {
    #[serde(default)]
    overwrite: bool,
}

pub(crate) async fn export_chat(
    State(state): State<Arc<ApiState>>,
    Path((character, chat)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let bytes = state
        .engine
        .store
        .export_chat_bytes(&character, &chat)
        .map_err(ApiError::from_store)?;
    Ok((
        [(header::CONTENT_TYPE, "application/x-ndjson; charset=utf-8")],
        bytes,
    )
        .into_response())
}

pub(crate) async fn import_chat(
    State(state): State<Arc<ApiState>>,
    Path((character, chat)): Path<(String, String)>,
    Query(query): Query<ImportQuery>,
    body: Bytes,
) -> Result<Json<ChatWriteResponse>, ApiError> {
    if body.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "请求体为空"));
    }
    let imported = state
        .engine
        .store
        .import_chat_bytes(&character, &chat, &body, query.overwrite)
        .map_err(ApiError::from_store)?;
    invalidate_chat_vectors(&state, &character, &chat);
    Ok(Json(ChatWriteResponse {
        ok: true,
        messages: imported.messages.len(),
    }))
}

pub(crate) async fn export_group_chat(
    State(state): State<Arc<ApiState>>,
    Path((id, chat)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let bytes = state
        .engine
        .store
        .export_group_chat_bytes(&id, &chat)
        .map_err(ApiError::from_store)?;
    Ok((
        [(header::CONTENT_TYPE, "application/x-ndjson; charset=utf-8")],
        bytes,
    )
        .into_response())
}

pub(crate) async fn import_group_chat(
    State(state): State<Arc<ApiState>>,
    Path((id, chat)): Path<(String, String)>,
    Query(query): Query<ImportQuery>,
    body: Bytes,
) -> Result<Json<ChatWriteResponse>, ApiError> {
    if body.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "请求体为空"));
    }
    let imported = state
        .engine
        .store
        .import_group_chat_bytes(&id, &chat, &body, query.overwrite)
        .map_err(ApiError::from_store)?;
    invalidate_group_chat_vectors(&state, &id, &chat);
    Ok(Json(ChatWriteResponse {
        ok: true,
        messages: imported.messages.len(),
    }))
}
