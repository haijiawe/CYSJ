//! 场景状态：state

use super::*;

pub(super) const EXTRACT_TIMEOUT: Duration = Duration::from_secs(45);

/// 地点别名：模型常把“大钟楼齿轮室”缩成“齿轮室”。只要一个是另一个的
/// 子串，就按同一地点处理，避免回到旧地点时被误判成新地点。
pub(crate) fn same_place(left: &str, right: &str) -> bool {
    dimworld_domain::same_place(left, right)
}

#[derive(Debug, Clone)]
pub(crate) enum ChatTarget {
    Character(String),
    Group(String),
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ExtractStateRequest {
    #[serde(default)]
    pub(super) limit: Option<usize>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct SceneImageRequest {
    /// 额外画面要求；为空时完全按场景状态构图。
    #[serde(default)]
    pub(super) prompt: Option<String>,
}

pub(crate) fn load_chat(
    state: &ApiState,
    target: ChatTarget,
    chat_id: &str,
) -> Result<ChatFile, ApiError> {
    match target {
        ChatTarget::Character(character) => state
            .engine
            .store
            .load_chat(&character, chat_id)
            .map_err(ApiError::from_store),
        ChatTarget::Group(group) => state
            .engine
            .store
            .load_group_chat(&group, chat_id)
            .map_err(ApiError::from_store),
    }
}

pub(crate) fn save_chat(
    state: &ApiState,
    target: ChatTarget,
    chat_id: &str,
    chat: &ChatFile,
) -> Result<(), ApiError> {
    match target {
        ChatTarget::Character(character) => state
            .engine
            .store
            .save_chat(&character, chat_id, chat)
            .map_err(ApiError::from_store),
        ChatTarget::Group(group) => state
            .engine
            .store
            .save_group_chat(&group, chat_id, chat)
            .map_err(ApiError::from_store),
    }
}

pub(super) fn response(chat: &ChatFile) -> ChatStateResponse {
    let mut scene = chat.scene_state().unwrap_or_default();
    // 旧会话里可能还留着时间/天气，返回前清掉：叙事面只保留地点、在场、
    // 最近事件和备注，别让旧字段重新出现在任何界面。
    scene.day = None;
    scene.time_of_day.clear();
    scene.weather.clear();
    scene.location_weather.clear();
    scene.clock_minutes = 0;
    // 场景快照的 present 长期由状态更新模型决定，导演已经算出了真实在场名单时
    // 用它兜底，避免后台“在场角色”一直空着。
    if scene.present.is_empty() {
        scene.present = crate::director::present_names(chat);
    }
    ChatStateResponse {
        scene,
        beliefs: chat.actor_beliefs(),
        causal: crate::continuity::SceneLedger::load(chat)
            .map(|ledger| ledger.causal_json())
            .unwrap_or_default(),
        offscreen: crate::director::offscreen_json(chat),
        plans: crate::continuity::SceneLedger::load(chat)
            .map(|ledger| ledger.plans_json())
            .unwrap_or_default(),
        relationship_log: chat.relationship_log(),
    }
}

/// 读当前快照。没有写过时返回空场景，不报 404。
pub(crate) async fn get_character_state(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
) -> Result<Json<ChatStateResponse>, ApiError> {
    let chat = load_chat(&state, ChatTarget::Character(character), &chat_id)?;
    Ok(Json(response(&chat)))
}

pub(crate) async fn put_character_state(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
    Json(body): Json<ChatStateUpdate>,
) -> Result<Json<ChatStateResponse>, ApiError> {
    let mut chat = load_chat(&state, ChatTarget::Character(character.clone()), &chat_id)?;
    apply_update(&mut chat, body)?;
    save_chat(&state, ChatTarget::Character(character), &chat_id, &chat)?;
    Ok(Json(response(&chat)))
}

pub(crate) async fn get_group_state(
    State(state): State<Arc<ApiState>>,
    Path((group, chat_id)): Path<(String, String)>,
) -> Result<Json<ChatStateResponse>, ApiError> {
    let chat = load_chat(&state, ChatTarget::Group(group), &chat_id)?;
    Ok(Json(response(&chat)))
}

pub(crate) async fn put_group_state(
    State(state): State<Arc<ApiState>>,
    Path((group, chat_id)): Path<(String, String)>,
    Json(body): Json<ChatStateUpdate>,
) -> Result<Json<ChatStateResponse>, ApiError> {
    let mut chat = load_chat(&state, ChatTarget::Group(group.clone()), &chat_id)?;
    apply_update(&mut chat, body)?;
    save_chat(&state, ChatTarget::Group(group), &chat_id, &chat)?;
    Ok(Json(response(&chat)))
}

pub(super) fn scene_image_prompt(scene: &SceneState, extra: Option<&str>) -> String {
    let mut parts = Vec::new();
    if !scene.location.trim().is_empty() {
        parts.push(format!("地点：{}", scene.location.trim()));
    }
    if !scene.present.is_empty() {
        parts.push(format!("在场：{}", scene.present.join("、")));
    }
    if !scene.recent_events.is_empty() {
        parts.push(format!("最近发生：{}", scene.recent_events.join("；")));
    }
    if !scene.notes.trim().is_empty() {
        parts.push(format!("补充：{}", scene.notes.trim()));
    }
    if let Some(extra) = extra.map(str::trim).filter(|value| !value.is_empty()) {
        parts.push(format!("画面要求：{extra}"));
    }
    format!(
        "二次元动画场景插画，{}。电影感构图，环境光与氛围一致，不出现文字、水印或现代 UI。",
        if parts.is_empty() {
            "一个安静的角色扮演场景".to_string()
        } else {
            parts.join("；")
        }
    )
}

pub(super) async fn generate_scene_image(
    state: &Arc<ApiState>,
    target: ChatTarget,
    chat_id: &str,
    body: SceneImageRequest,
) -> Result<Json<Value>, ApiError> {
    let mut chat = load_chat(state, target.clone(), chat_id)?;
    let scene = chat.scene_state().unwrap_or_default();
    let prompt = scene_image_prompt(&scene, body.prompt.as_deref());
    let image = state
        .services
        .image
        .as_ref()
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "未配置图像服务"))?;
    let result = image
        .generate(ImageRequest {
            prompt: prompt.clone(),
            size: Some("1024x1024".into()),
            model: Some(state.services.image_model.clone()),
            provider: None,
            response_format: Some("b64_json".into()),
        })
        .await
        .map_err(|err| ApiError::new(StatusCode::BAD_GATEWAY, err.to_string()))?;
    let url = if let Some(bytes) = result.bytes {
        let dir = state.engine.store.media_dir().join("scenes");
        std::fs::create_dir_all(&dir).map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("创建场景图目录失败: {err}"),
            )
        })?;
        let name = format!(
            "{}.{}",
            uuid::Uuid::new_v4(),
            dimworld_services::image_extension(&bytes)
        );
        std::fs::write(dir.join(&name), &bytes).map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("保存场景图失败: {err}"),
            )
        })?;
        format!("media/scenes/{name}")
    } else {
        result
            .url
            .ok_or_else(|| ApiError::new(StatusCode::BAD_GATEWAY, "图像服务没有返回图片"))?
    };
    let mut next = scene;
    next.image_url = Some(url.clone());
    next.updated_at_ms = dimworld_store::current_time_ms();
    chat.set_scene_state(&next);
    save_chat(state, target, chat_id, &chat)?;
    Ok(Json(json!({
        "url": url,
        "prompt": prompt,
        "scene": next,
    })))
}

pub(crate) async fn generate_character_scene_image(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
    Json(body): Json<SceneImageRequest>,
) -> Result<Json<Value>, ApiError> {
    generate_scene_image(&state, ChatTarget::Character(character), &chat_id, body).await
}

pub(crate) async fn generate_group_scene_image(
    State(state): State<Arc<ApiState>>,
    Path((group, chat_id)): Path<(String, String)>,
    Json(body): Json<SceneImageRequest>,
) -> Result<Json<Value>, ApiError> {
    generate_scene_image(&state, ChatTarget::Group(group), &chat_id, body).await
}
