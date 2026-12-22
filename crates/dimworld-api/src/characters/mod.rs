//! 角色资产：卡片 CRUD、头像、演员档案、导入导出、会话列表与搜索。

use super::*;
use dimworld_domain::ChatLineageNode;

pub(crate) async fn list_world_info(
    State(state): State<Arc<ApiState>>,
    Path(character): Path<String>,
) -> Result<Json<Vec<WorldInfoEntry>>, ApiError> {
    let entries = state
        .engine
        .world_info(&character)
        .map_err(ApiError::from_engine)?;
    Ok(Json(entries))
}

pub(crate) async fn update_character(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(mut card): Json<CharacterCard>,
) -> Result<Json<CharacterCard>, ApiError> {
    if card.name.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "角色名不能为空"));
    }
    card.id = id;
    let saved = state
        .engine
        .store
        .save_character_json(&card)
        .map_err(ApiError::from_store)?;
    Ok(Json(saved))
}

pub(crate) async fn create_character(
    State(state): State<Arc<ApiState>>,
    Json(card): Json<CharacterCard>,
) -> Result<Json<CharacterCard>, ApiError> {
    if card.name.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "角色名不能为空"));
    }
    let saved = state
        .engine
        .store
        .save_character_json(&card)
        .map_err(ApiError::from_store)?;
    Ok(Json(saved))
}

pub(crate) async fn delete_character(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    state
        .engine
        .store
        .delete_character(&id)
        .map_err(ApiError::from_store)?;
    // 聊天与记忆保留，方便重新导入同 id 角色卡后继续；actor 侧车属于
    // 角色卡配置，删卡时一并清掉，避免新卡继承旧身份。
    state
        .engine
        .store
        .delete_actor(&id)
        .map_err(ApiError::from_store)?;
    Ok(Json(OkResponse::default()))
}

pub(crate) async fn list_characters(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<Vec<CharacterSummary>>, ApiError> {
    // 一次请求要把所有角色卡读一遍、每张再 stat 两个头像文件；放在 async
    // 上下文里做会在角色多的时候占住 runtime 线程，交给 blocking 池。
    let out = state
        .blocking(|state| {
            let cards = state
                .engine
                .store
                .list_characters()
                .map_err(ApiError::from_store)?;
            let mut out: Vec<CharacterSummary> = cards.iter().map(CharacterSummary::from).collect();
            for summary in &mut out {
                summary.has_avatar = state.engine.store.has_character_avatar(&summary.id);
                summary.has_custom_avatar =
                    state.engine.store.has_custom_character_avatar(&summary.id);
                if let Ok(assets) = state.engine.store.list_character_assets(&summary.id) {
                    // 同分类可存多张；取最新上传的一张作为当前展示图。
                    summary.portrait_url = assets
                        .iter()
                        .rev()
                        .find(|item| item.kind == "portrait")
                        .map(|item| format!("api/characters/{}/assets/{}", summary.id, item.id));
                    summary.turnaround_url = assets
                        .iter()
                        .rev()
                        .find(|item| item.kind == "turnaround")
                        .map(|item| format!("api/characters/{}/assets/{}", summary.id, item.id));
                }
            }
            Ok(out)
        })
        .await?;
    Ok(Json(out))
}

pub(crate) async fn get_character(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<CharacterCard>, ApiError> {
    let card = state
        .engine
        .store
        .load_character(&id)
        .map_err(ApiError::from_store)?;
    Ok(Json(card))
}

pub(crate) fn default_actor(card: &CharacterCard) -> ActorProfile {
    ActorProfile {
        id: card.id.clone(),
        display_name: card.name.clone(),
        ..Default::default()
    }
}

pub(crate) async fn list_actors(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<Vec<ActorProfile>>, ApiError> {
    // 和角色列表同源：两次全量读 + 逐条比对，整段交给 blocking 池。
    let actors = state
        .blocking(|state| {
            let mut actors = state
                .engine
                .store
                .list_actors()
                .map_err(ApiError::from_store)?;
            let cards = state
                .engine
                .store
                .list_characters()
                .map_err(ApiError::from_store)?;
            for card in cards {
                if !actors.iter().any(|actor| actor.id == card.id) {
                    actors.push(default_actor(&card));
                }
            }
            actors.sort_by(|a, b| a.display_name.cmp(&b.display_name));
            Ok(actors)
        })
        .await?;
    Ok(Json(actors))
}

pub(crate) async fn get_actor(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<ActorProfile>, ApiError> {
    match state.engine.store.load_actor(&id) {
        Ok(actor) => Ok(Json(actor)),
        Err(StoreError::NotFound(_)) => {
            let card = state
                .engine
                .store
                .load_character(&id)
                .map_err(ApiError::from_store)?;
            Ok(Json(default_actor(&card)))
        }
        Err(err) => Err(ApiError::from_store(err)),
    }
}

pub(crate) async fn save_actor(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(mut actor): Json<ActorProfile>,
) -> Result<Json<ActorProfile>, ApiError> {
    actor.id = id;
    if actor.display_name.trim().is_empty()
        && let Ok(card) = state.engine.store.load_character(&actor.id)
    {
        actor.display_name = card.name;
    }
    let saved = state
        .engine
        .store
        .save_actor(&actor)
        .map_err(ApiError::from_store)?;
    Ok(Json(saved))
}

pub(crate) async fn get_avatar(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let avatar_path = state.engine.store.character_avatar_path(&id);
    if avatar_path.exists() {
        let bytes = std::fs::read(&avatar_path)
            .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        return Ok(([(header::CONTENT_TYPE, "image/png")], bytes));
    }
    let png_path = state
        .engine
        .store
        .characters_dir()
        .join(format!("{}.png", safe_id(&id)));
    let bytes = if png_path.exists() {
        std::fs::read(&png_path)
            .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    } else {
        state
            .engine
            .store
            .export_character_png(&id)
            .map_err(ApiError::from_store)?
    };
    Ok(([(header::CONTENT_TYPE, "image/png")], bytes))
}

/// 上传/替换角色主头像。前端会把常见图片转成 PNG；服务端只接受 PNG，
/// 避免在没有图像解码依赖的情况下把 JPEG/WebP 标成 `image/png` 发出去。
pub(crate) async fn put_avatar(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<OkResponse>, ApiError> {
    if body.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "头像内容为空"));
    }
    if body.len() > 8 * 1024 * 1024 {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "头像不能超过 8 MB",
        ));
    }
    state
        .engine
        .store
        .save_character_avatar(&id, &body)
        .map_err(ApiError::from_store)?;
    Ok(Json(OkResponse::default()))
}

/// 删除自定义头像，回到角色卡自带的 PNG/占位图。
pub(crate) async fn delete_avatar(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    state
        .engine
        .store
        .delete_character_avatar(&id)
        .map_err(ApiError::from_store)?;
    Ok(Json(OkResponse::default()))
}

fn character_asset_summary(
    character_id: &str,
    meta: dimworld_domain::CharacterAssetMeta,
) -> CharacterAssetSummary {
    let url = format!("api/characters/{character_id}/assets/{}", meta.id);
    CharacterAssetSummary {
        id: meta.id,
        kind: meta.kind,
        label: meta.label,
        bytes: meta.bytes,
        updated_at_ms: meta.updated_at_ms,
        url,
    }
}

/// 角色立绘资产列表（主立绘 / 三视图 / 表情差分 / 其他参考）。
pub(crate) async fn list_character_assets(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<CharacterAssetsResponse>, ApiError> {
    let list_id = id.clone();
    let assets = state
        .blocking(move |state| {
            state
                .engine
                .store
                .list_character_assets(&list_id)
                .map_err(ApiError::from_store)
        })
        .await?;
    Ok(Json(CharacterAssetsResponse {
        assets: assets
            .into_iter()
            .map(|meta| character_asset_summary(&id, meta))
            .collect(),
    }))
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct CharacterAssetUploadQuery {
    #[serde(default)]
    kind: String,
    #[serde(default)]
    label: String,
}

/// 上传一张角色立绘 PNG；`?kind=portrait|turnaround|expression|other&label=...`。
pub(crate) async fn upload_character_asset(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Query(query): Query<CharacterAssetUploadQuery>,
    body: Bytes,
) -> Result<Json<CharacterAssetSummary>, ApiError> {
    if body.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "立绘内容为空"));
    }
    if body.len() > 12 * 1024 * 1024 {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "立绘不能超过 12 MB",
        ));
    }
    let kind = query.kind.trim();
    if !dimworld_domain::is_character_asset_kind(kind) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "kind 必须是 portrait / turnaround / expression / other",
        ));
    }
    let label = if query.label.trim().is_empty() {
        dimworld_domain::character_asset_kind_label(kind).to_string()
    } else {
        query.label.trim().to_string()
    };
    let saved = {
        let save_id = id.clone();
        let save_kind = kind.to_string();
        let save_label = label.clone();
        let save_body = body.clone();
        state
            .blocking(move |state| {
                state
                    .engine
                    .store
                    .save_character_asset(&save_id, &save_kind, &save_label, &save_body)
                    .map_err(ApiError::from_store)
            })
            .await?
    };
    Ok(Json(character_asset_summary(&id, saved)))
}

/// 读取一张角色立绘原始 PNG。
pub(crate) async fn get_character_asset(
    State(state): State<Arc<ApiState>>,
    Path((id, asset_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    let read_id = id.clone();
    let read_asset_id = asset_id.clone();
    let bytes = state
        .blocking(move |state| {
            state
                .engine
                .store
                .read_character_asset(&read_id, &read_asset_id)
                .map_err(ApiError::from_store)
        })
        .await?;
    Ok(([(header::CONTENT_TYPE, "image/png")], bytes))
}

/// 删除一张角色立绘资产。
pub(crate) async fn delete_character_asset(
    State(state): State<Arc<ApiState>>,
    Path((id, asset_id)): Path<(String, String)>,
) -> Result<Json<OkResponse>, ApiError> {
    state
        .engine
        .store
        .delete_character_asset(&id, &asset_id)
        .map_err(ApiError::from_store)?;
    Ok(Json(OkResponse::default()))
}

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

pub(crate) async fn list_chats(
    State(state): State<Arc<ApiState>>,
    Path(character): Path<String>,
) -> Result<Json<Vec<String>>, ApiError> {
    // 要扫会话目录并读 header，放到 blocking 池，避免大目录卡住 runtime 线程。
    let chats = state
        .blocking(move |state| {
            state
                .engine
                .store
                .list_chats(&character)
                .map_err(ApiError::from_store)
        })
        .await?;
    Ok(Json(chats))
}

/// 会话的分支谱系：主会话 + 所有从它分出去的检查点，供前端画检查点链。
pub(crate) async fn chat_lineage(
    State(state): State<Arc<ApiState>>,
    Path(character): Path<String>,
) -> Result<Json<Vec<ChatLineageNode>>, ApiError> {
    let nodes = state
        .blocking(move |state| {
            state
                .engine
                .store
                .chat_lineage(&character)
                .map_err(ApiError::from_store)
        })
        .await?;
    Ok(Json(nodes))
}

#[derive(Debug, Deserialize)]
pub(crate) struct ChatSearchQuery {
    q: Option<String>,
    limit: Option<usize>,
}

pub(crate) async fn search_chats(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<ChatSearchQuery>,
) -> Result<Json<Vec<ChatSearchHit>>, ApiError> {
    let q = query.q.unwrap_or_default();
    if q.trim().is_empty() {
        return Ok(Json(Vec::new()));
    }
    let limit = query.limit.unwrap_or(30);
    let started = std::time::Instant::now();
    // 搜索要遍历所有会话正文（有 mtime 缓存兜底，但首次仍是 O(全部)），
    // 放到 blocking 池，别让一次搜索把整个 runtime 卡住。
    let result = state
        .blocking(move |state| {
            state
                .engine
                .store
                .search_chats(&q, limit)
                .map_err(ApiError::from_store)
        })
        .await;
    dimworld_agent::metrics::observe("chat.search", started.elapsed(), result.is_ok());
    Ok(Json(result?))
}

pub(crate) async fn recent_chats(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<ChatSearchQuery>,
) -> Result<Json<Vec<ChatSearchHit>>, ApiError> {
    let limit = query.limit.unwrap_or(20);
    let started = std::time::Instant::now();
    let result = state
        .blocking(move |state| {
            state
                .engine
                .store
                .recent_chats(limit)
                .map_err(ApiError::from_store)
        })
        .await;
    dimworld_agent::metrics::observe("chat.recent", started.elapsed(), result.is_ok());
    Ok(Json(result?))
}
